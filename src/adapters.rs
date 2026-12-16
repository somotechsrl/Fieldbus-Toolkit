use crate::config::Config;
use anyhow::{bail, Result};
use fieldbus_core::serial::{ports as enumerate, SerialPortType};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const CELLULAR: &[&str] = &["modem", "quectel", "fibocom", "sierra wireless", "nmea", "qualcomm"];

fn digest(value: Value) -> String {
    hex::encode(Sha256::digest(value.to_string()))
}

pub fn ports() -> Result<Vec<Value>> {
    let mut result = Vec::new();
    #[cfg(windows)]
    let generation = registry_generation();

    let ports = enumerate()?;
    for port in ports.iter().cloned() {
        let SerialPortType::UsbPort(usb) = port.port_type else {
            continue;
        };
        let product = usb.product.unwrap_or_default();
        let manufacturer = usb.manufacturer.unwrap_or_default();
        let serial = usb.serial_number.unwrap_or_default();
        let label = format!("{product} {manufacturer}").to_lowercase();
        if CELLULAR.iter().any(|name| label.contains(name)) {
            continue;
        }

        #[cfg(unix)]
        let Some((device, instance, location)) = linux_identity(&port.port_name) else { continue };
        #[cfg(windows)]
        let (device, instance, location) = (port.port_name.clone(), json!(generation), port.port_name);

        let fingerprint = digest(json!([usb.vid, usb.pid, serial, usb.interface,
            if serial.is_empty() { &location } else { "" }]));
        let token = digest(json!([fingerprint, device, instance]));
        result.push(json!({"device":device,"description":product,"serial":serial,
            "vid":usb.vid,"pid":usb.pid,"manufacturer":manufacturer,"fingerprint":fingerprint,
            "token":token,"reliable":!serial.is_empty() && usb.interface.is_some()
        }));
    }

    #[cfg(target_os = "linux")]
    for path in std::fs::read_dir("/dev")?.flatten() {
        let filename = path.file_name();
        let name = filename.to_string_lossy();
        if !["ttyUSB", "ttyACM"].iter().any(|prefix| name.strip_prefix(prefix)
            .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit()))) {
            continue;
        }
        let path = path.path().to_string_lossy().into_owned();
        if ports.iter().any(|port| port.port_name == path && matches!(port.port_type, SerialPortType::UsbPort(_))) {
            continue;
        }
        if let Some((device, instance, _)) = linux_identity(&path) {
            if result.iter().any(|port| port["device"] == device) {
                continue;
            }
            // A node with no USB metadata needs explicit selection and has an instance token only.
            result.push(json!({"device":device,"description":"Porta seriale","serial":"",
                "vid":null,"pid":null,"manufacturer":"","fingerprint":"",
                "token":digest(json!([device, instance])),"reliable":false}));
        }
    }

    result.sort_by(|first, second| first["device"].as_str().cmp(&second["device"].as_str()));
    Ok(result)
}

#[cfg(unix)]
fn linux_identity(name: &str) -> Option<(String, Value, String)> {
    use std::{fs, os::unix::fs::{FileTypeExt, MetadataExt}, path::Path};
    let path = Path::new(name);
    let source = fs::canonicalize(Path::new("/sys/class/tty").join(path.file_name()?).join("device")).ok();
    // The serial enumeration can find a USB interface without exposing its kernel driver.
    const DRIVERS: &[&str] = &["option", "option1", "qcserial", "sierra", "sierra_net", "usb_wwan"];
    if source.as_ref().is_some_and(|source| source.ancestors().any(|entry| {
        fs::read_link(entry.join("driver")).ok().and_then(|path| path.file_name().map(|name| name.to_owned()))
            .and_then(|name| name.into_string().ok()).is_some_and(|driver| DRIVERS.contains(&driver.as_str()))
    })) {
        return None;
    }
    let metadata = fs::metadata(path).ok()?;
    if !metadata.file_type().is_char_device() {
        return None;
    }
    let link = fs::symlink_metadata(path).ok()?;
    let canonical = fs::canonicalize(path).ok()?;
    let mut aliases = fs::read_dir("/dev/serial/by-id").into_iter().flatten().flatten()
        .filter(|entry| fs::canonicalize(entry.path()).is_ok_and(|target| target == canonical));
    let alias = aliases.next();
    let device = if aliases.next().is_none() {
        alias.map(|entry| entry.path().to_string_lossy().into_owned()).unwrap_or_else(|| name.into())
    } else {
        name.into()
    };
    let location = source.map(|path| path.to_string_lossy().into_owned()).unwrap_or_else(|| name.into());
    let instance = json!([metadata.ino(), metadata.rdev(), metadata.ctime(), metadata.ctime_nsec(),
        link.ino(), link.ctime(), link.ctime_nsec(), location]);
    Some((device, instance, location))
}

#[cfg(windows)]
fn registry_generation() -> Option<u64> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryInfoKeyW, HKEY_LOCAL_MACHINE, KEY_READ,
    };
    let path: Vec<u16> = "HARDWARE\\DEVICEMAP\\SERIALCOMM\0".encode_utf16().collect();
    let mut handle = null_mut();
    let mut timestamp = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    // The registry key timestamp distinguishes repeated assignments of a COM name.
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut handle) != 0 {
            return None;
        }
        let status = RegQueryInfoKeyW(handle, null_mut(), null_mut(), null_mut(), null_mut(), null_mut(), null_mut(),
            null_mut(), null_mut(), null_mut(), null_mut(), &mut timestamp);
        RegCloseKey(handle);
        (status == 0).then(|| (u64::from(timestamp.dwHighDateTime) << 32) | u64::from(timestamp.dwLowDateTime))
    }
}

pub fn verify(config: &Config, required: bool) -> Result<()> {
    verify_with(config, required, ports)
}

fn verify_with(config: &Config, required: bool, ports: impl FnOnce() -> Result<Vec<Value>>) -> Result<()> {
    if config.transport == "tcp" {
        return Ok(());
    }
    if config.adapter_token.is_empty() {
        if required {
            bail!("Selezionare nuovamente un adattatore USB identificato");
        }
        return Ok(());
    }
    if !ports()?.iter().any(|port| port["device"] == config.device && port["token"] == config.adapter_token) {
        bail!("Adattatore rimosso o cambiato: aggiornare e selezionare la porta");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(token: &str) -> Config {
        Config::parse(&json!({"driver":"modbus-generic","device":"COM7","adapter_token":token}), true).unwrap()
    }

    #[test]
    fn replaced_or_removed_adapter_is_rejected() {
        let present = || Ok(vec![json!({"device":"COM7","token":"b".repeat(64)})]);
        assert!(verify_with(&config(&"a".repeat(64)), true, present).is_err());
        assert!(verify_with(&config(&"a".repeat(64)), true, || Ok(vec![])).is_err());
        assert!(verify_with(&config(&"b".repeat(64)), true, present).is_ok());
    }

    #[test]
    fn serial_start_requires_an_identified_adapter() {
        assert!(verify_with(&config(""), true, || unreachable!()).is_err());
        assert!(verify_with(&config(""), false, || unreachable!()).is_ok());
    }

    #[test]
    fn tcp_needs_no_adapter() {
        let tcp = Config::parse(&json!({"driver":"modbus-generic","transport":"tcp","host":"127.0.0.1"}), true).unwrap();
        assert!(verify_with(&tcp, true, || unreachable!()).is_ok());
    }
}
