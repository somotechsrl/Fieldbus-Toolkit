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

fn decode(config: &Config, words: &BTreeMap<u16, Value>) -> Vec<Value> {
    let driver = config.driver();
    let fields = driver["modbus"]["decoder"]["fields"].as_array();
    if let Some(fields) = fields.filter(|_| driver["modbus"]["function"] == config.function) {
        let decoded: Vec<_> = fields.iter().filter_map(|field| {
            let raw = field["regs"].as_array()?.iter().map(|address| {
                let address = u16::try_from(address.as_u64()?).ok()?;
                u16::try_from(words.get(&address)?.as_u64()?).ok()
            }).collect::<Option<Vec<_>>>()?;
            let value = if field["type"] == "string" {
                let text: String = raw.into_iter().flat_map(u16::to_be_bytes)
                    .map(|byte| if byte.is_ascii() { char::from(byte) } else { '\u{fffd}' }).collect();
                json!(text.trim_matches(['\0', ' ']))
            } else {
                let integer = raw.into_iter().fold(0u128, |value, word| (value << 16) | u128::from(word));
                let factor = &field["factor"];
                // Integer factors keep integer readings, as the catalog defines them.
                match if factor.is_null() { Some(1) } else { factor.as_i64() } {
                    Some(factor) => i128::try_from(integer).ok().and_then(|value| value.checked_mul(i128::from(factor)))
                        .and_then(|value| i64::try_from(value).ok()).map_or_else(|| json!(integer as f64 * factor as f64), |value| json!(value)),
                    None => json!(integer as f64 * factor.as_f64().unwrap_or(1.)),
                }
            };
            Some(json!({"field":field["output"].as_str().filter(|name| !name.is_empty()).unwrap_or(field["name"].as_str()?),
                "value":value,"unit":field["unit"].as_str().unwrap_or("")}))
        }).collect();
        if !decoded.is_empty() {
            return decoded;
        }
    }
    let unit = if config.function < 3 { "bit" } else { "registro" };
    words.iter().map(|(address, value)| json!({"field":address.to_string(),"value":value,"unit":unit})).collect()
}

fn run_modbus(config: &Config, frames: &mut Frames, retry: Retry) -> Result<()> {
    let transport = match config.transport.as_str() {
        "rtu" => Transport::Rtu,
        "ascii" => Transport::Ascii,
        "tcp" => Transport::Tcp,
        _ => bail!("Trasporto non valido"),
    };
    let blocks = config.register_blocks(true)?;
    let mut transaction = 0u16;
    for unit in config.unit_ids()? {
        let mut words = BTreeMap::new();
        let mut errors = Vec::new();
        let mut wire = None;
        let windows = read_area(&blocks, config.auto_extent(), |block| retry.run_unless(|| {
            if wire.is_none() {
                wire = Some(connect(config)?);
            }
            transaction = transaction.wrapping_add(1);
            let mut tracer = Wire { stream: wire.take(), frames: &mut *frames, timeout: config.timeout(),
                deadline: Instant::now(), received: Vec::new() };
            let response = modbus::read(&mut tracer, transport, transaction, unit, config.function, block);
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
                Ok(values) => words.extend(values.into_iter().enumerate().map(|(offset, value)| (block.address + offset as u16, value))),
                Err(error) => errors.push((Some(block), format!("{error:#}"))),
            }
        }
        if config.driver()["protocol"].as_str().is_some_and(|protocol| protocol.starts_with("SunSpec")) {
            if let Some((&start, first)) = words.first_key_value() {
                let next = start.checked_add(1).and_then(|next| words.get(&next)).and_then(Value::as_u64);
                if (first.as_u64(), next) != (Some(0x5375), Some(0x6E53)) {
                    errors.push((None, "Firma SunSpec assente alla base selezionata: verificare la mappa del dispositivo".into()));
                }
            }
        }
        let decoded = decode(config, &words);
        let registers = words.into_iter().map(|(address, value)| json!({"address":address,"value":value})).collect();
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
    fn decoder_uses_catalog_scaling_only_for_its_function() {
        let mut config = Config::parse(&json!({"driver":"goodwe-gw30k-mt","device":"x"}), true).unwrap();
        let fields = config.driver()["modbus"]["decoder"]["fields"].as_array().unwrap();
        let words: BTreeMap<u16, Value> = fields.iter().flat_map(|field| field["regs"].as_array().unwrap().iter()
            .map(|address| (address.as_u64().unwrap() as u16, json!(0x4142)))).collect();
        let decoded = decode(&config, &words);
        assert_eq!(decoded.len(), fields.len());
        for (field, row) in fields.iter().zip(&decoded) {
            if field["type"] != "string" && field["factor"].as_i64().unwrap_or(1) == 1 && field["factor"].as_f64().unwrap_or(1.) == 1. {
                assert!(row["value"].is_i64(), "{row}");
            }
        }
        config.function = 4;
        assert!(decode(&config, &words).iter().all(|row| row["unit"] == "registro"));
    }
}
