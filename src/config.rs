use anyhow::{bail, Context, Result};
use fieldbus_core::{blocks, units, Block};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{net::IpAddr, sync::LazyLock, time::Duration};

pub static CATALOG: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let source: Value = serde_json::from_str(include_str!("../fieldbus_toolkit/catalog.json"))
        .expect("catalogo incluso");
    let generic = json!({"name":"modbus-generic","firm":"Generico","model":"Registri / bit",
        "protocol":"Modbus","kind":"modbus","modbus":{"function":3,"registers":"0:10"}});
    std::iter::once(generic).chain(source["drivers"].as_array().unwrap().iter().filter(|item| {
        (item["kind"] == "modbus" && item["executable"] == true && item["modbus"].is_object())
            || matches!(item["legacy"]["protocol"].as_str(), Some("aurora" | "refusol" | "smanet" | "smadata"))
    }).cloned()).collect()
});

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Config {
    pub driver: String,
    pub transport: String,
    pub device: String,
    pub host: String,
    pub baudrate: u32,
    pub bits: u8,
    pub stopbits: u8,
    pub timeout_ms: u64,
    pub budget_s: u64,
    pub retries: u8,
    pub retry_delay_ms: u64,
    pub expected: u8,
    pub port: u16,
    pub function: u8,
    pub parity: String,
    pub units: String,
    pub registers: String,
    pub adapter_token: String,
    pub adapter_fingerprint: String,
    pub rts: String,
    pub dtr: String,
}

impl Config {
    pub fn parse(data: &Value, require_device: bool) -> Result<Self> {
        if !data.is_object() {
            bail!("Configurazione non valida");
        }
        let string = |key: &str, default: &str| match data.get(key) {
            Some(Value::String(value)) => value.clone(),
            Some(value) => value.to_string(),
            None => default.into(),
        };
        let driver = string("driver", "aurora-proprietary");
        let entry = CATALOG.iter().find(|item| item["name"] == driver).context("Driver non disponibile")?;
        let mut values = json!({"driver": driver});
        for (key, default, low, high) in [
            ("baudrate", 19200, 300, 115200), ("bits", 8, 7, 8), ("stopbits", 1, 1, 2),
            ("timeout_ms", 1000, 100, 10000), ("budget_s", 60, 1, 180), ("retries", 0, 0, 10),
            ("retry_delay_ms", 200, 0, 5000), ("expected", 1, 1, 128), ("port", 502, 1, 65535),
            ("function", 3, 1, 4),
        ] {
            let text = string(key, &default.to_string());
            if !text.bytes().all(|byte| byte.is_ascii_digit()) {
                bail!("Valore numerico non valido: {key}");
            }
            let value: u64 = text.parse().with_context(|| format!("Valore numerico non valido: {key}"))?;
            if !(low..=high).contains(&value) {
                bail!("Valore fuori intervallo: {key}");
            }
            values[key] = json!(value);
        }
        let legacy = entry["legacy"]["protocol"].as_str();
        let registers = string("registers", entry["modbus"]["registers"].as_str().unwrap_or("0:1"));
        for (key, value) in [
            ("device", string("device", "")), ("host", string("host", "")),
            ("transport", string("transport", "rtu")), ("units", string("units", "1")),
            ("parity", string("parity", "N").to_ascii_uppercase()),
            ("registers", registers.trim().into()), ("rts", string("rts", "auto")), ("dtr", string("dtr", "auto")),
            ("adapter_token", string("adapter_token", "")), ("adapter_fingerprint", string("adapter_fingerprint", "")),
        ] {
            values[key] = json!(value);
        }
        let mut config: Self = serde_json::from_value(values)?;
        if !matches!(config.parity.as_str(), "N" | "E" | "O") {
            bail!("Parità non valida");
        }
        if !matches!(config.transport.as_str(), "rtu" | "ascii" | "tcp") {
            bail!("Trasporto non valido");
        }
        if config.units.len() > 8192 || config.registers.len() > 8192 {
            bail!("Mappa troppo estesa");
        }
        let units = config.unit_ids()?;
        config.units = units.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
        let blocks = config.register_blocks(true)?;
        if blocks.len() > 256 || units.len() * blocks.iter().map(|block| usize::from(block.count)).sum::<usize>() > 100000 {
            bail!("Test troppo esteso: ridurre indirizzi o registri");
        }
        for identity in [&config.adapter_token, &config.adapter_fingerprint] {
            if !identity.is_empty() && (identity.len() != 64 || !identity.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))) {
                bail!("Identità adattatore non valida");
            }
        }
        if [&config.rts, &config.dtr].iter().any(|mode| !matches!(mode.as_str(), "auto" | "on" | "off")) {
            bail!("RTS/DTR non validi");
        }
        if let Some(protocol) = legacy {
            if config.transport != "rtu" {
                bail!("Il driver proprietario richiede la porta seriale");
            }
            let parity = if protocol == "refusol" { "E" } else { "N" };
            if (config.bits, config.parity.as_str(), config.stopbits) != (8, parity, 1) {
                bail!("Il driver richiede 8{parity}1");
            }
            if matches!(protocol, "smanet" | "smadata") && (config.rts != "auto" || config.dtr != "auto") {
                bail!("SMA gestisce RTS/DTR tramite YASDI: selezionare Predefinito");
            }
        }
        if config.transport == "tcp" {
            let address: IpAddr = config.host.parse().context("Inserire un indirizzo IP esplicito, senza URL")?;
            if address.is_multicast() || address.is_unspecified() {
                bail!("Destinazione TCP non valida");
            }
        } else if (require_device && config.device.is_empty()) || config.device.len() > 256
            || config.device.chars().any(|character| character < ' ') {
            bail!("Selezionare una porta seriale");
        }
        Ok(config)
    }

    pub fn driver(&self) -> &'static Value {
        CATALOG.iter().find(|item| item["name"] == self.driver).expect("driver validato")
    }
    pub fn unit_ids(&self) -> Result<Vec<u8>> {
        if self.driver()["legacy"]["protocol"] == "refusol" {
            units(&self.units, 0, 31)
        } else {
            units(&self.units, 1, 247)
        }
    }
    pub fn register_blocks(&self, merge: bool) -> Result<Vec<Block>> {
        blocks(&self.registers, merge)
    }
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}
