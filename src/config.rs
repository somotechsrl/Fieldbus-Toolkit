use anyhow::{bail, Context, Result};
use fieldbus_core::{blocks, units, Block};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use crate::catalog;
use std::{net::IpAddr, time::Duration};

/// One read of a test: a function code and its register (or bit) windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub function: u8,
    pub blocks: Vec<Block>,
    /// The last window is an upper bound of a device area (`extent = "auto"`).
    pub auto: bool,
}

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
    /// Quick check (0/1): read the quick-check map linked by the driver (`check`).
    #[serde(default)]
    pub quick: u8,
    /// Quick-check map resolved from the catalog; empty without quick check.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub check: String,
}

impl Config {
    pub fn parse(data: &Value, require_device: bool) -> Result<Self> {
        Self::parse_in(data, require_device, &catalog::current())
    }

    fn parse_in(data: &Value, require_device: bool, catalog: &catalog::Catalog) -> Result<Self> {
        if !data.is_object() {
            bail!("Configurazione non valida");
        }
        let string = |key: &str, default: &str| match data.get(key) {
            Some(Value::String(value)) => value.clone(),
            Some(value) => value.to_string(),
            None => default.into(),
        };
        // A former name (alias) of a map selects its canonical map.
        let entry = catalog::find(&catalog.drivers, &string("driver", "aurora-proprietary")).context("Driver non disponibile")?;
        let mut values = json!({"driver": entry["name"]});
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
        let quick = match string("quick", "0").as_str() {
            "0" | "false" => 0,
            "1" | "true" => 1,
            _ => bail!("Valore non valido: quick"),
        };
        let mut registers = string("registers", entry["modbus"]["registers"].as_str().unwrap_or("0:1"));
        let mut check = String::new();
        if quick == 1 {
            // The quick check reads the linked map as published: function and registers
            // come from that map, not from the form.
            let name = entry["check"].as_str().context("Nessuna mappa di check rapido per questo driver")?;
            let map = catalog::find(&catalog.drivers, name)
                .with_context(|| format!("Mappa di check rapido non disponibile: {name}"))?;
            values["function"] = map["modbus"]["function"].clone();
            registers = map["modbus"]["registers"].as_str().context("Mappa di check rapido senza registri")?.into();
            check = map["name"].as_str().unwrap_or(name).into();
        }
        values["quick"] = json!(quick);
        values["check"] = json!(check);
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
        let entry = catalog::find(&catalog.drivers, config.map()).cloned().unwrap_or_default();
        let reads = config.reads_of(&entry)?;
        let blocks: Vec<&Block> = reads.iter().flat_map(|read| &read.blocks).collect();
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

    /// The map the test reads: the quick-check map when requested, otherwise the driver.
    pub fn map(&self) -> &str {
        if self.check.is_empty() { &self.driver } else { &self.check }
    }
    /// The configuration the worker runs: the quick-check map as driver.
    pub fn effective(&self) -> Self {
        let mut config = self.clone();
        if !config.check.is_empty() {
            config.driver = std::mem::take(&mut config.check);
            config.quick = 0;
        }
        config
    }
    /// The catalog entry of the map read; Null if the active catalog no longer has it.
    pub fn driver(&self) -> Value {
        catalog::find(&catalog::current().drivers, self.map()).cloned().unwrap_or_default()
    }
    pub fn unit_ids(&self) -> Result<Vec<u8>> {
        if self.driver()["legacy"]["protocol"] == "refusol" {
            units(&self.units, 0, 31, "USS Refusol")
        } else {
            units(&self.units, 1, 247, "Modbus")
        }
    }
    pub fn register_blocks(&self, merge: bool) -> Result<Vec<Block>> {
        blocks(&self.registers, merge)
    }
    /// The reads of the test, see [`Config::reads_of`].
    pub fn reads(&self) -> Result<Vec<Read>> {
        self.reads_of(&self.driver())
    }
    /// The form read first (function and registers, possibly edited); when it keeps the
    /// function of the map's first read, the map's other reads follow as published.
    fn reads_of(&self, driver: &Value) -> Result<Vec<Read>> {
        let mut reads = vec![Read { function: self.function, blocks: self.register_blocks(true)?, auto: driver["modbus"]["extent"] == "auto" }];
        if driver["modbus"]["function"].as_u64() == Some(self.function.into()) {
            for read in driver["modbus"]["reads"].as_array().into_iter().flatten().skip(1) {
                let function = read["function"].as_u64().and_then(|function| u8::try_from(function).ok())
                    .filter(|function| (1..=4).contains(function) && reads.iter().all(|read| read.function != *function))
                    .context("Lettura della mappa non valida")?;
                reads.push(Read { function, blocks: blocks(read["registers"].as_str().unwrap_or_default(), true)?, auto: read["extent"] == "auto" });
            }
        }
        Ok(reads)
    }
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Value {
        json!({"driver":"modbus-generic","device":"COM1","units":"1-3,7,3","registers":"0:10"})
    }

    fn with(key: &str, value: Value) -> Value {
        let mut data = base();
        data[key] = value;
        data
    }

    #[test]
    fn unit_ranges_are_normalized_without_duplicates() {
        assert_eq!(Config::parse(&base(), true).unwrap().units, "1,2,3,7");
        assert_eq!(Config::parse(&with("units", json!(" 1 , 2-3")), true).unwrap().units, "1,2,3");
    }

    #[test]
    fn every_catalog_driver_has_a_valid_default_configuration() {
        for driver in catalog::current().drivers.iter() {
            let parity = if driver["legacy"]["protocol"] == "refusol" { "E" } else { "N" };
            let mut data = with("driver", driver["name"].clone());
            data["registers"] = driver["modbus"]["registers"].clone();
            if data["registers"].is_null() {
                data["registers"] = json!("0:1");
            }
            data["parity"] = json!(parity);
            data["units"] = json!("1");
            Config::parse(&data, true).unwrap_or_else(|error| panic!("{}: {error:#}", driver["name"]));
        }
    }

    #[test]
    fn long_blocks_are_split_and_extensions_are_not_offered() {
        let mut data = json!({"driver":"modbus-generic","transport":"tcp","host":"127.0.0.1","registers":"0:126"});
        let config = Config::parse(&data, true).unwrap();
        assert!(!config.reads().unwrap()[0].auto);
        assert_eq!(config.register_blocks(true).unwrap(), [Block { address: 0, count: 125 }, Block { address: 125, count: 1 }]);
        // Maps whose decoder needs a layout in code are extensions, left out of the catalog.
        assert!(catalog::current().drivers.iter().all(|driver| driver["modbus"]["decoder"]["layout"].is_null()));
        data["driver"] = json!("higeco-gwc");
        assert!(Config::parse(&data, true).is_err());
    }

    #[test]
    fn invalid_values_and_write_functions_are_refused() {
        for (key, value) in [
            ("units", json!("0")), ("units", json!("4-1")), ("units", json!("1,,2")), ("units", json!("248")),
            ("function", json!(16)), ("function", json!(6)), ("function", json!(5)),
            ("timeout_ms", json!(0)), ("budget_s", json!(181)), ("baudrate", json!(true)),
            ("baudrate", json!(-9600)), ("baudrate", json!(9600.5)),
            ("registers", json!("65535:2")), ("registers", json!("0:0")), ("registers", json!("-1:5")),
            ("registers", json!("0:65537")), ("registers", json!("")),
            ("device", json!("")), ("device", json!("COM1\n")), ("rts", json!("invalid")), ("parity", json!("X")),
            ("transport", json!("udp")), ("adapter_token", json!("abc")), ("adapter_token", json!("A".repeat(64))),
        ] {
            assert!(Config::parse(&with(key, value.clone()), true).is_err(), "{key}={value}");
        }
    }

    #[test]
    fn oversized_tests_are_refused() {
        let registers = (0..256).map(|block| format!("{}:1", block * 2)).collect::<Vec<_>>().join(" ");
        assert!(Config::parse(&with("registers", json!(registers)), true).is_ok());
        let registers = (0..257).map(|block| format!("{}:1", block * 2)).collect::<Vec<_>>().join(" ");
        assert!(Config::parse(&with("registers", json!(registers)), true).is_err());
        let mut data = with("units", json!("1-247"));
        data["registers"] = json!("0:125 125:125 250:125 375:125");
        assert!(Config::parse(&data, true).is_err());
    }

    #[test]
    fn proprietary_drivers_require_their_serial_framing() {
        let aurora = |extra: Value| {
            let mut data = json!({"driver":"aurora-proprietary","device":"COM1"});
            data.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            Config::parse(&data, true)
        };
        assert!(aurora(json!({})).is_ok());
        assert!(aurora(json!({"parity":"E"})).is_err());
        assert!(aurora(json!({"transport":"tcp","host":"127.0.0.1"})).is_err());
        let catalog = catalog::current();
        let refusol = catalog.drivers.iter().find(|item| item["legacy"]["protocol"] == "refusol").unwrap();
        let data = json!({"driver":refusol["name"],"device":"COM1","parity":"E","units":"0-31"});
        assert_eq!(Config::parse(&data, true).unwrap().unit_ids().unwrap().len(), 32);
        let sma = catalog.drivers.iter().find(|item| item["legacy"]["protocol"] == "smanet").unwrap();
        assert!(Config::parse(&json!({"driver":sma["name"],"device":"COM1","rts":"on"}), true).is_err());
    }

    #[test]
    fn tcp_accepts_only_explicit_unicast_addresses() {
        let tcp = |host: &str| Config::parse(&json!({"driver":"modbus-generic","transport":"tcp","host":host}), true);
        assert!(tcp("192.168.1.10").is_ok());
        assert!(tcp("::1").is_ok());
        for host in ["", "example.com", "http://192.168.1.10", "0.0.0.0", "224.0.0.1"] {
            assert!(tcp(host).is_err(), "{host}");
        }
    }

    #[test]
    fn quick_check_reads_the_linked_map() {
        let mut full = json!({"name":"acme-full","firm":"Acme","model":"M","protocol":"Modbus","kind":"modbus","executable":true,
            "check":"acme-full-check","modbus":{"function":3,"registers":"0:40"}});
        let quick = json!({"name":"acme-full-check","firm":"Acme","model":"M (verifica)","protocol":"Modbus","kind":"modbus",
            "executable":true,"modbus":{"function":4,"registers":"100:5"}});
        let mut catalog = catalog::embedded();
        catalog.drivers.extend([full.clone(), quick]);
        let data = json!({"driver":"acme-full","device":"COM1","registers":"0:40","function":3,"quick":true});
        let config = Config::parse_in(&data, true, &catalog).unwrap();
        assert_eq!((config.function, config.registers.as_str(), config.map()), (4, "100:5", "acme-full-check"));
        let worker = config.effective();
        assert_eq!((worker.driver.as_str(), worker.quick, worker.check.as_str()), ("acme-full-check", 0, ""));
        let again = Config::parse_in(&serde_json::to_value(&worker).unwrap(), true, &catalog).unwrap();
        assert_eq!((again.map(), again.function, again.registers.as_str()), ("acme-full-check", 4, "100:5"));
        // Without quick check the form is read as is; a driver without link refuses it.
        let plain = Config::parse_in(&json!({"driver":"acme-full","device":"COM1","quick":false}), true, &catalog).unwrap();
        assert_eq!((plain.map(), plain.registers.as_str()), ("acme-full", "0:40"));
        assert!(Config::parse_in(&with("quick", json!(true)), true, &catalog).is_err());
        assert!(Config::parse_in(&with("quick", json!("maybe")), true, &catalog).is_err());
        full["check"] = json!("missing-check");
        let mut catalog = catalog::embedded();
        catalog.drivers.push(full);
        assert!(Config::parse_in(&data, true, &catalog).is_err());
    }

    #[test]
    fn former_names_select_the_canonical_map() {
        let full = json!({"name":"acme-full","firm":"Acme","model":"M","protocol":"Modbus","kind":"modbus","executable":true,
            "aliases":["acme-old"],"check":"acme-full-check","modbus":{"function":3,"registers":"0:40"}});
        let quick = json!({"name":"acme-full-check","firm":"Acme","model":"M (verifica)","protocol":"Modbus","kind":"modbus",
            "executable":true,"aliases":["acme-old-check"],"modbus":{"function":4,"registers":"100:5"}});
        let mut catalog = catalog::embedded();
        catalog.drivers.extend([full, quick]);
        let config = Config::parse_in(&json!({"driver":"acme-old","device":"COM1","quick":true}), true, &catalog).unwrap();
        assert_eq!((config.driver.as_str(), config.map()), ("acme-full", "acme-full-check"));
        let full = catalog.drivers.len() - 2;
        catalog.drivers[full]["check"] = json!("acme-old-check");
        let config = Config::parse_in(&json!({"driver":"acme-full","device":"COM1","quick":true}), true, &catalog).unwrap();
        assert_eq!(config.map(), "acme-full-check", "a check link on a former name reads the canonical map");
    }

    #[test]
    fn profiles_may_omit_the_device() {
        assert!(Config::parse(&with("device", json!("")), false).is_ok());
    }
}
