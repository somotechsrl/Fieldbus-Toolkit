use crate::{modbus::crc, tables::*, Channel};
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};
use std::{thread, time::Duration};

#[derive(Default)]
pub struct Reading {
    pub values: Map<String, Value>,
    pub errors: Vec<String>,
}

#[derive(Clone, Copy)]
pub struct Retry {
    pub count: u8,
    pub delay: Duration,
}

impl Retry {
    pub fn run<T>(self, mut operation: impl FnMut() -> Result<T>) -> Result<T> {
        for _ in 0..self.count {
            if let Ok(value) = operation() {
                return Ok(value);
            }
            thread::sleep(self.delay);
        }
        operation()
    }
}

fn aurora_exchange(wire: &mut dyn Channel, unit: u8, command: u8, parameter: u8) -> Result<[u8; 8]> {
    let mut request = [unit, command, parameter, 0, 0, 0, 0, 0, 0, 0];
    let checksum = crc(&request[..8], 0x8408) ^ 0xffff;
    request[8..].copy_from_slice(&checksum.to_le_bytes());
    wire.clear_input()?;
    wire.send(&request)?;
    let mut window = [0; 8];
    let mut seen = 0;
    loop {
        window.rotate_left(1);
        if let Err(error) = wire.receive(&mut window[7..]) {
            if seen >= 8 {
                bail!("comando {command}: CRC risposta non valido ({error})");
            }
            bail!("comando {command}: risposta assente ({error})");
        }
        seen += 1;
        if seen < 8 || window[6..] != (crc(&window[..6], 0x8408) ^ 0xffff).to_le_bytes() {
            continue;
        }
        if !matches!(command, 52 | 63) && window[0] != 0 {
            bail!("comando {command}: stato trasmissione {}", window[0]);
        }
        return Ok(window);
    }
}

pub fn aurora(wire: &mut dyn Channel, unit: u8, retry: Retry) -> Reading {
    let mut reading = Reading::default();
    let mut exchange = |command, parameter| retry.run(|| aurora_exchange(wire, unit, command, parameter));
    match exchange(50, 0) {
        Ok(frame) => {
            for (name, value) in ["State.Global", "State.Inverter", "State.DcDc1", "State.DcDc2", "Alarm.Code"]
                .into_iter().zip(&frame[1..6]) {
                reading.values.insert(name.into(), json!(value));
            }
        }
        Err(error) => reading.errors.push(error.to_string()),
    }
    let mut measurements = false;
    for &(index, name) in AURORA_MEASURES {
        match exchange(59, index) {
            Ok(frame) => {
                let value = f32::from_be_bytes(frame[2..6].try_into().unwrap());
                reading.values.insert(name.into(), json!(value));
                measurements = true;
            }
            Err(error) => {
                reading.errors.push(format!("indice DSP {index} ({name}) · {error}"));
                if !measurements {
                    break;
                }
            }
        }
    }
    if measurements {
        for &(period, name) in AURORA_ENERGY {
            match exchange(78, period) {
                Ok(frame) => {
                    let value = u32::from_be_bytes(frame[2..6].try_into().unwrap());
                    reading.values.insert(name.into(), json!(value));
                }
                Err(error) => reading.errors.push(format!("periodo energia {period} ({name}) · {error}")),
            }
        }
    }
    for (command, name) in [(63, "Serial"), (52, "PartNumber")] {
        if command == 52 && reading.values.is_empty() {
            break;
        }
        match exchange(command, 0) {
            Ok(frame) => {
                let identity = std::str::from_utf8(&frame[..6]).unwrap_or("");
                let value = if command == 52 { identity.trim_matches('-') } else { identity };
                if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                    reading.errors.push(format!("comando {command}: identità Aurora non valida"));
                } else {
                    reading.values.insert(name.into(), json!(value));
                }
            }
            Err(error) => reading.errors.push(error.to_string()),
        }
    }
    if !reading.values.is_empty() {
        for (command, names) in [
            (58, ["Version.Model", "Version.Grid", "Version.Transformer", "Version.Source"]),
            (86, ["Alarm.History.1", "Alarm.History.2", "Alarm.History.3", "Alarm.History.4"]),
        ] {
            match exchange(command, 0) {
                Ok(frame) => {
                    for (name, value) in names.into_iter().zip(&frame[2..6]) {
                        reading.values.insert(name.into(), json!(value));
                    }
                }
                Err(error) => reading.errors.push(error.to_string()),
            }
        }
    }
    reading.values.insert("Address".into(), json!(unit));
    reading
}

fn bcc(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, &byte| sum ^ byte)
}

pub fn refusol(wire: &mut dyn Channel, unit: u8) -> Reading {
    let mut reading = Reading::default();
    for &(pnu, index, name, float, factor) in REFUSOL_MAP {
        let pke = pnu | if index == 0 { 0x1000 } else { 0x6000 };
        let mut request = [0; 24];
        request[..3].copy_from_slice(&[2, 22, unit]);
        request[3..5].copy_from_slice(&pke.to_be_bytes());
        request[5..7].copy_from_slice(&index.to_be_bytes());
        request[23] = bcc(&request[..23]);
        let mut reply = [0; 24];
        let response = wire.send(&request).and_then(|_| wire.receive(&mut reply));
        if let Err(error) = response {
            reading.errors.push(format!("nessuna risposta valida a PNU {pnu}/{index}: {error}"));
            break;
        }
        if reply[..3] != request[..3] || reply[23] != bcc(&reply[..23]) {
            reading.errors.push(format!("nessuna risposta valida a PNU {pnu}/{index}"));
            break;
        }
        let bytes = reply[7..11].try_into().unwrap();
        let value = if float { f64::from(f32::from_be_bytes(bytes)) } else { f64::from(i32::from_be_bytes(bytes)) };
        reading.values.insert(name.into(), json!(value * factor));
    }
    reading
}
