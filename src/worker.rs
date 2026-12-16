use crate::{adapters, config::Config};
use anyhow::{bail, Context, Result};
use fieldbus_core::{
    legacy::{self, Reading, Retry},
    modbus::{self, Transport},
    serial::{self, Stream},
    read_area, Block, Channel,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

pub fn emit(event: Value) -> Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, &event)?;
    writeln!(output)?;
    output.flush()?;
    Ok(())
}

#[derive(Default)]
pub struct Frames {
    total: usize,
    started: Option<Instant>,
}

struct Wire<'a> {
    stream: Option<Box<dyn Stream>>,
    frames: &'a mut Frames,
    timeout: Duration,
    deadline: Instant,
    received: Vec<u8>,
}

impl Wire<'_> {
    fn packet(&mut self, direction: &str, data: &[u8]) {
        self.frames.total = self.frames.total.saturating_add(data.len());
        if self.frames.total < 1024 * 1024 {
            let start = self.frames.started.get_or_insert_with(Instant::now);
            let elapsed = (start.elapsed().as_secs_f64() * 100000.).round() / 100.;
            let bytes = data.iter().take(4096).map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ");
            let _ = emit(json!({"kind":"frame","direction":direction,"elapsed_ms":elapsed,"hex":bytes}));
        }
    }

    fn flush_trace(&mut self) {
        if !self.received.is_empty() {
            let received = std::mem::take(&mut self.received);
            self.packet("RX", &received);
        }
    }
}

impl Channel for Wire<'_> {
    fn send(&mut self, data: &[u8]) -> io::Result<()> {
        self.flush_trace();
        self.packet("TX", data);
        self.stream.as_mut().unwrap().write_all(data)?;
        self.deadline = Instant::now() + self.timeout;
        Ok(())
    }

    fn receive(&mut self, mut buffer: &mut [u8]) -> io::Result<()> {
        while !buffer.is_empty() {
            let remaining = self.deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "Timeout risposta"));
            }
            self.stream.as_mut().unwrap().set_read_duration(remaining.max(Duration::from_millis(1)))?;
            match self.stream.as_mut().unwrap().read(buffer) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Connessione chiusa")),
                Ok(size) => {
                    self.received.extend_from_slice(&buffer[..size]);
                    if self.received.len() >= 4096 {
                        self.flush_trace();
                    }
                    buffer = &mut buffer[size..];
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn clear_input(&mut self) -> io::Result<()> {
        self.stream.as_mut().unwrap().clear_input()
    }
}

impl Drop for Wire<'_> {
    fn drop(&mut self) {
        self.flush_trace();
    }
}

fn connect(config: &Config) -> Result<Box<dyn Stream>> {
    if config.transport == "tcp" {
        let stream = TcpStream::connect_timeout(&(config.host.parse::<std::net::IpAddr>()?, config.port).into(), config.timeout())?;
        stream.set_write_timeout(Some(config.timeout()))?;
        Ok(Box::new(stream))
    } else {
        adapters::verify(config, false)?;
        serial::open(serial::Settings {
            device: &config.device, baudrate: config.baudrate, bits: config.bits, parity: &config.parity,
            stopbits: config.stopbits, timeout: config.timeout(), rts: &config.rts, dtr: &config.dtr,
        })
    }
}

const PERMISSION_HINT: &str = "Verifica i permessi effettivi sulla porta seriale. Il pacchetto Linux assegna automaticamente l’accesso agli adattatori USB alla sessione desktop locale attiva tramite udev e systemd-logind. Se l’accesso resta negato, verifica che la regola sia installata e applicata alla porta. Per sessioni SSH o senza desktop controlla anche il gruppo della porta (spesso dialout) e i gruppi effettivi del processo: il solo login nell’applicazione non li aggiorna.";
const READ_HINT: &str = "Verifica i dettagli tecnici e i parametri del collegamento prima di ripetere la prova.";

/// Groups identical failures, keeping every original message and register block.
fn diagnostics(errors: &[(Option<Block>, String)]) -> Vec<Value> {
    let mut groups: Vec<Value> = Vec::new();
    for (block, message) in errors {
        let index = groups.iter().position(|entry| entry["message"] == *message).unwrap_or_else(|| {
            let lower = message.to_lowercase();
            let permission = ["permission denied", "errno 13", "access is denied", "accesso negato", "os error 5", "os error 13"]
                .iter().any(|text| lower.contains(text));
            let (code, title, hint) = if permission {
                ("permission", "Accesso alla porta negato", PERMISSION_HINT)
            } else {
                ("read", "Lettura non riuscita", READ_HINT)
            };
            groups.push(json!({"code":code,"title":title,"hint":hint,"message":message,"blocks":[]}));
            groups.len() - 1
        });
        if let Some(block) = block {
            groups[index]["blocks"].as_array_mut().unwrap().push(json!({"address":block.address,"count":block.count}));
        }
    }
    groups
}

pub fn result(unit: Value, values: Vec<Value>, registers: Vec<Value>, errors: Vec<(Option<Block>, String)>) -> Result<()> {
    let messages: Vec<_> = errors.iter().map(|(block, message)| match block {
        Some(block) => format!("Registro {}, quantità {}: {message}", block.address, block.count),
        None => message.clone(),
    }).collect();
    emit(json!({"kind":"result","unit":unit,"values":values,"registers":registers,
        "error":messages.join("; "),"diagnostics":diagnostics(&errors)}))
}

pub fn reading(unit: Value, reading: Reading) -> Result<()> {
    let values = reading.values.into_iter().map(|(field, value)| json!({"field":field,"value":value,"unit":""})).collect();
    result(unit, values, vec![], reading.errors.into_iter().map(|message| (None, message)).collect())
}

/// A decoded register value before scaling.
#[derive(Debug, PartialEq)]
enum Number {
    Integer(i128),
    Float(f64),
}

/// Value types of the catalog decoders, with the semantics of the server
/// postprocessor (IOTGate `modbus_postprocessor`) so that both show the same value.
/// `regs` lists the words in significance order, even when not contiguous.
fn number(kind: &str, words: &[u16]) -> Option<Number> {
    let need = |count: usize| (words.len() >= count).then(|| &words[..count]);
    let join = |words: &[u16]| words.iter().fold(0u64, |value, &word| (value << 16) | u64::from(word));
    let signed = |value: u64, bits: u32| {
        let value = i128::from(value);
        if value >= 1 << (bits - 1) { value - (1 << bits) } else { value }
    };
    Some(match kind {
        "unsigned" | "word" | "uword" | "ushort" => Number::Integer(need(1)?[0].into()),
        "signed" | "int" | "sword" | "sshort" => Number::Integer(signed(need(1)?[0].into(), 16)),
        "ulong" | "dword" | "long" | "sdword" | "slong" | "ulong_cdab" | "dword_cdab" | "long_cdab" | "slong_cdab" => {
            let pair = need(2)?;
            let value = if kind.ends_with("_cdab") { join(&[pair[1], pair[0]]) } else { join(pair) };
            Number::Integer(if matches!(kind, "long" | "sdword" | "slong" | "long_cdab" | "slong_cdab") {
                signed(value, 32)
            } else {
                value.into()
            })
        }
        "uint64" => Number::Integer(join(need(4)?).into()),
        "int64" => Number::Integer(signed(join(need(4)?), 64)),
        kind if kind.starts_with("float") => {
            let bytes: Vec<u8> = need(2)?.iter().flat_map(|word| word.to_be_bytes()).collect();
            // As in the server, the selected byte sequence is read little-endian:
            // an IEEE-754 value with the high word first is `float_dcba`.
            let order = match kind.strip_prefix("float_").unwrap_or("abcd") {
                "badc" => [1, 0, 3, 2],
                "cdab" => [2, 3, 0, 1],
                "dcba" => [3, 2, 1, 0],
                _ => [0, 1, 2, 3],
            };
            let value = f32::from_le_bytes(order.map(|index| bytes[index]));
            // Shortest f32 text: 49.9 stays 49.9 instead of 49.900001525878906.
            Number::Float(value.is_finite().then(|| value.to_string().parse().ok())??)
        }
        _ => return None,
    })
}

/// Integer readings with integer factors stay integers, as the catalog defines them.
fn scaled(value: Number, factor: &Value) -> Option<Value> {
    let factor_integer = if factor.is_null() { Some(1) } else { factor.as_i64() };
    let factor_float = factor_integer.map_or_else(|| factor.as_f64(), |factor| Some(factor as f64))?;
    let value = match (value, factor_integer) {
        (Number::Integer(value), Some(factor)) => value.checked_mul(factor.into())
            .and_then(|value| i64::try_from(value).ok()).map_or_else(|| json!(value as f64 * factor_float), |value| json!(value)),
        (Number::Integer(value), None) => json!(value as f64 * factor_float),
        (Number::Float(value), _) => json!(value * factor_float),
    };
    value.as_f64().is_some_and(f64::is_finite).then_some(value)
}

/// Decoded fields of the map, each read with the function of its read; raw words
/// (prefixed by the function when the test has more reads) when nothing decodes.
fn decode(config: &Config, words: &BTreeMap<(u8, u16), Value>) -> Vec<Value> {
    let driver = config.driver();
    let fields = driver["modbus"]["decoder"]["fields"].as_array();
    let primary = driver["modbus"]["function"].as_u64().and_then(|function| u8::try_from(function).ok());
    if let Some(fields) = fields.filter(|_| primary == Some(config.function)) {
        let decoded: Vec<_> = fields.iter().filter_map(|field| {
            let function = field["function"].as_u64().and_then(|function| u8::try_from(function).ok()).or(primary)?;
            let addresses = field["regs"].as_array()?.iter().map(|address| u16::try_from(address.as_u64()?).ok()).collect::<Option<Vec<_>>>()?;
            // Coils and discrete inputs (functions 1, 2) are single bits.
            if function < 3 {
                let bit = words.get(&(function, *addresses.first()?))?.as_bool()?;
                return Some(json!({"field":field["name"].as_str()?,"value":bit,"unit":field["unit"].as_str().unwrap_or("")}));
            }
            let raw = addresses.iter().map(|address| u16::try_from(words.get(&(function, *address))?.as_u64()?).ok()).collect::<Option<Vec<_>>>()?;
            let value = if matches!(field["type"].as_str(), Some("string" | "ascii")) {
                let text: String = raw.into_iter().flat_map(u16::to_be_bytes)
                    .map(|byte| if byte.is_ascii() { char::from(byte) } else { '\u{fffd}' }).collect();
                json!(text.trim_matches(['\0', ' ']))
            } else {
                scaled(number(field["type"].as_str()?, &raw)?, &field["factor"])?
            };
            Some(json!({"field":field["output"].as_str().filter(|name| !name.is_empty()).unwrap_or(field["name"].as_str()?),
                "value":value,"unit":field["unit"].as_str().unwrap_or("")}))
        }).collect();
        if !decoded.is_empty() {
            return decoded;
        }
    }
    let several = words.keys().any(|(function, _)| *function != config.function);
    words.iter().map(|((function, address), value)| json!({
        "field": if several { format!("FC{function} {address}") } else { address.to_string() },
        "value": value, "unit": if *function < 3 { "bit" } else { "registro" }})).collect()
}

fn run_modbus(config: &Config, frames: &mut Frames, retry: Retry) -> Result<()> {
    let transport = match config.transport.as_str() {
        "rtu" => Transport::Rtu,
        "ascii" => Transport::Ascii,
        "tcp" => Transport::Tcp,
        _ => bail!("Trasporto non valido"),
    };
    let reads = config.reads()?;
    let mut transaction = 0u16;
    for unit in config.unit_ids()? {
        let mut words = BTreeMap::new();
        let mut errors = Vec::new();
        let mut wire = None;
        // The reads of the map one after the other, on the same connection.
        for read in &reads {
            let windows = read_area(&read.blocks, read.auto, |block| retry.run_unless(|| {
                if wire.is_none() {
                    wire = Some(connect(config)?);
                }
                transaction = transaction.wrapping_add(1);
                let mut tracer = Wire { stream: wire.take(), frames: &mut *frames, timeout: config.timeout(),
                    deadline: Instant::now(), received: Vec::new() };
                let response = modbus::read(&mut tracer, transport, transaction, unit, read.function, block);
                tracer.flush_trace();
                // Reopen TCP after a failure so a delayed response cannot be read as the next reply;
                // an exception is a complete reply and keeps the connection.
                if transport != Transport::Tcp || response.as_ref().map_or_else(|error| error.is::<modbus::Exception>(), |_| true) {
                    wire = Some(tracer.into_stream());
                }
                response
            }, modbus::illegal_address), || ());
            for (block, outcome) in windows {
                match outcome {
                    Ok(values) => words.extend(values.into_iter().enumerate()
                        .map(|(offset, value)| ((read.function, block.address + offset as u16), value))),
                    Err(error) => errors.push((Some(block), format!("{error:#}"))),
                }
            }
        }
        if config.driver()["protocol"].as_str().is_some_and(|protocol| protocol.starts_with("SunSpec")) {
            let first = words.range((config.function, 0)..=(config.function, u16::MAX)).next().map(|(&(_, start), value)| (start, value.clone()));
            if let Some((start, first)) = first {
                let next = start.checked_add(1).and_then(|next| words.get(&(config.function, next))).and_then(Value::as_u64);
                if (first.as_u64(), next) != (Some(0x5375), Some(0x6E53)) {
                    errors.push((None, "Firma SunSpec assente alla base selezionata: verificare la mappa del dispositivo".into()));
                }
            }
        }
        let decoded = decode(config, &words);
        let registers = words.into_iter().map(|((function, address), value)| json!({"function":function,"address":address,"value":value})).collect();
        result(json!(unit), decoded, registers, errors)?;
    }
    Ok(())
}

impl Wire<'_> {
    fn into_stream(mut self) -> Box<dyn Stream> {
        self.flush_trace();
        // Wire owns a single temporary frame buffer. Drop is only used to emit its tail.
        self.stream.take().unwrap()
    }
}

pub fn run(config: Config) -> Result<()> {
    adapters::verify(&config, false)?;
    let mut frames = Frames::default();
    let retry = Retry { count: config.retries, delay: Duration::from_millis(config.retry_delay_ms) };
    match config.driver()["legacy"]["protocol"].as_str() {
        Some(protocol @ ("smanet" | "smadata")) => crate::sma::run(&config, protocol),
        Some(protocol @ ("aurora" | "refusol")) => {
            for unit in config.unit_ids()? {
                let mut outcome = Reading::default();
                for attempt in 0..=retry.count {
                    match connect(&config) {
                        Ok(stream) => {
                            let mut wire = Wire { stream: Some(stream), frames: &mut frames, timeout: config.timeout(),
                                deadline: Instant::now(), received: Vec::new() };
                            outcome = if protocol == "aurora" { legacy::aurora(&mut wire, unit, retry) }
                                else { legacy::refusol(&mut wire, unit) };
                        }
                        Err(error) => {
                            outcome.errors.push(format!("{error:#}"));
                            break;
                        }
                    }
                    if protocol == "aurora" || outcome.errors.is_empty() {
                        break;
                    }
                    if attempt < retry.count { std::thread::sleep(retry.delay); }
                }
                reading(json!(unit), outcome)?;
            }
            Ok(())
        }
        _ => run_modbus(&config, &mut frames, retry),
    }
}

pub fn main() -> Result<()> {
    let mut input = String::new();
    io::stdin().take(65537).read_to_string(&mut input)?;
    let data: Value = serde_json::from_str(&input).context("Configurazione worker non valida")?;
    if data["catalog_entry"].is_object() {
        crate::catalog::install_entry(data["catalog_entry"].clone());
    }
    run(Config::parse(&data, true)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_errors_are_grouped_with_all_blocks() {
        let denied = "Permission denied (os error 13)".to_string();
        let groups = diagnostics(&[
            (Some(Block { address: 768, count: 90 }), denied.clone()),
            (Some(Block { address: 512, count: 8 }), denied.clone()),
            (None, "Timeout risposta".into()),
        ]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0]["code"], "permission");
        assert_eq!(groups[0]["blocks"].as_array().unwrap().len(), 2);
        assert!(groups[0]["hint"].as_str().unwrap().contains("systemd-logind"));
        assert_eq!(groups[1]["code"], "read");
        assert_eq!(groups[1]["message"], "Timeout risposta");
    }

    #[test]
    fn windows_access_denied_is_a_permission_problem() {
        assert_eq!(diagnostics(&[(None, "Accesso negato. (os error 5)".into())])[0]["code"], "permission");
    }

    #[test]
    fn decoder_types_match_the_server_postprocessor() {
        use Number::*;
        assert_eq!(number("unsigned", &[0xFFFE]), Some(Integer(65534)));
        assert_eq!(number("signed", &[0xFFFE]), Some(Integer(-2)));
        assert_eq!(number("ulong", &[0xFFFF, 0xFFFE]), Some(Integer(0xFFFF_FFFE)));
        assert_eq!(number("slong", &[0xFFFF, 0xFFFE]), Some(Integer(-2)));
        assert_eq!(number("long_cdab", &[0xFFFE, 0xFFFF]), Some(Integer(-2)));
        assert_eq!(number("ulong_cdab", &[0x0002, 0x0001]), Some(Integer(0x0001_0002)));
        assert_eq!(number("uint64", &[0, 0, 1, 0]), Some(Integer(65536)));
        assert_eq!(number("int64", &[0xFFFF; 4]), Some(Integer(-1)));
        // IEEE-754 1.0 and 49.9 with the high word first are `float_dcba` in the server.
        assert_eq!(number("float_dcba", &[0x3F80, 0x0000]), Some(Float(1.0)));
        assert_eq!(number("float_dcba", &[0x4247, 0x999A]), Some(Float(49.9)));
        assert_eq!(number("float_badc", &[0x0000, 0x3F80]), Some(Float(1.0)));
        assert_eq!(number("float", &[0x0000, 0x803F]), Some(Float(1.0)));
        assert_eq!(number("float_cdab", &[0x803F, 0x0000]), Some(Float(1.0)));
        assert_eq!(number("float_dcba", &[0x7FC0, 0x0000]), None, "NaN");
        assert_eq!(number("slong", &[1]), None, "parola mancante");
        assert_eq!(number("bcd", &[1]), None, "tipo sconosciuto");
        assert_eq!(scaled(Integer(-2), &json!(10)), Some(json!(-20)));
        assert_eq!(scaled(Integer(-25), &json!(0.1)), Some(json!(-2.5)));
        assert_eq!(scaled(Float(49.9), &Value::Null), Some(json!(49.9)));
        assert_eq!(scaled(Float(1.5), &json!(1000)), Some(json!(1500.0)));
    }

    #[test]
    fn decoder_uses_catalog_scaling_only_for_its_function() {
        let mut config = Config::parse(&json!({"driver":"goodwe-gw30k-mt","device":"x"}), true).unwrap();
        let driver = config.driver();
        let fields = driver["modbus"]["decoder"]["fields"].as_array().unwrap();
        let words: BTreeMap<(u8, u16), Value> = fields.iter().flat_map(|field| field["regs"].as_array().unwrap().iter()
            .map(|address| ((3, address.as_u64().unwrap() as u16), json!(0x4142)))).collect();
        let decoded = decode(&config, &words);
        assert_eq!(decoded.len(), fields.len());
        for (field, row) in fields.iter().zip(&decoded) {
            if field["type"] != "string" && field["factor"].as_i64().unwrap_or(1) == 1 && field["factor"].as_f64().unwrap_or(1.) == 1. {
                assert!(row["value"].is_i64(), "{row}");
            }
        }
        config.function = 4;
        let raw = decode(&config, &words);
        assert!(raw.iter().all(|row| row["unit"] == "registro" && row["field"].as_str().unwrap().starts_with("FC3 ")), "{raw:?}");
    }
}
