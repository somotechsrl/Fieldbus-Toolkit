use crate::{adapters, config::Config, worker};
use anyhow::{bail, Context, Result};
use fieldbus_core::legacy::Reading;
use serde_json::json;
use std::{env, fs, path::PathBuf, process::Command};

fn native_dir() -> Result<PathBuf> {
    let binary = env::current_exe()?;
    let adjacent = binary.parent().context("Percorso eseguibile non disponibile")?.join("native");
    if adjacent.is_dir() {
        return Ok(adjacent);
    }
    Ok(PathBuf::from("build/native").join(if cfg!(windows) { "windows" } else { "linux" }))
}

pub fn run(config: &Config, protocol: &str) -> Result<()> {
    worker::emit(json!({"kind":"capabilities","raw_trace":false}))?;
    worker::emit(json!({"kind":"log","message":"SMA tramite YASDI: la libreria non espone una traccia TX/RX dei singoli byte."}))?;
    let native = native_dir()?.canonicalize().context("Componente SMA mancante: reinstallare il pacchetto completo del toolkit")?;
    let helper = native.join(if cfg!(windows) { "nowireos-yasdi.exe" } else { "nowireos-yasdi" });
    if !helper.is_file() {
        bail!("Componente SMA mancante: reinstallare il pacchetto completo del toolkit");
    }
    adapters::verify(config, false)?;
    // The helper opens its own descriptor; this lock stays held for its lifetime.
    #[cfg(unix)]
    let _lock = fieldbus_core::serial::lock_device(&config.device)?;
    let own_folder;
    let folder = if let Some(path) = env::var_os("TOOLKIT_WORKER_TMP") {
        PathBuf::from(path)
    } else {
        own_folder = tempfile::tempdir()?;
        own_folder.path().to_owned()
    };
    let ini = folder.join("yasdi.ini");
    let device = if cfg!(windows) && config.device.to_ascii_uppercase().starts_with("COM") {
        format!(r"\\.\{}", config.device)
    } else {
        config.device.clone()
    };
    let timeout = config.timeout_ms.div_ceil(1000);
    let tries = u32::from(config.retries) + 1;
    let protocols = if protocol == "smanet" { "SMANet" } else { "SMANet,SunnyNet" };
    fs::write(&ini, format!(
        "[DriverModules]\nDriver0=yasdi_drv_serial\n[Master]\nReadParamChanTimeout={timeout}\nReadParamChanRetry={tries}\n\
         ReadSpotChanTimeout={timeout}\nReadSpotChanRetry={tries}\nDetectionTimeout={timeout}\n[Misc]\nDebugOutput=/dev/stderr\n\
         [COM1]\nDevice={device}\nMedia=RS485\nBaudrate={}\nProtocol={protocols}\n", config.baudrate))?;
    let mut command = Command::new(helper);
    command.current_dir(&folder).arg(&ini).arg(config.expected.to_string());
    #[cfg(unix)]
    command.env("LD_LIBRARY_PATH", &native);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let output = command.output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut readings = Vec::new();
    let mut current = None;
    for line in stdout.lines() {
        let parts: Vec<_> = line.split('|').collect();
        match parts.as_slice() {
            ["DEVICE", serial, name, model, ..] => {
                let serial = if serial.is_empty() { "unknown" } else { serial };
                if let Some(reading) = current.take() {
                    readings.push(reading);
                }
                let mut reading = Reading::default();
                reading.values.insert("Serial".into(), json!(serial));
                reading.values.insert("Device".into(), json!(name));
                reading.values.insert("Model".into(), json!(model));
                current = Some((format!("{protocol}:{}:{}:{serial}", config.device, config.baudrate), reading));
            }
            ["VALUE", name, raw, ..] => {
                if let Some((_, reading)) = &mut current {
                    let mut key = String::new();
                    for character in name.chars() {
                        if character.is_ascii_alphanumeric() || "_.-".contains(character) {
                            key.push(character);
                        } else if !key.ends_with('_') {
                            key.push('_');
                        }
                    }
                    let key = key.trim_matches('_');
                    let key = if key.is_empty() { "value" } else { key };
                    let value = raw.parse::<f64>().map_or_else(|_| json!(raw), number);
                    reading.values.insert(key.into(), value);
                }
            }
            ["ERROR", message, ..] => {
                if let Some((_, reading)) = current.as_mut().or_else(|| readings.last_mut()) {
                    reading.errors.push(message.to_string());
                }
            }
            ["END", ..] => {
                if let Some(reading) = current.take() {
                    readings.push(reading);
                }
            }
            _ => (),
        }
    }
    readings.extend(current);
    if !output.status.success() {
        let message = stderr.lines().last().filter(|line| !line.is_empty()).map(str::to_owned)
            .unwrap_or_else(|| format!("YASDI terminato con {}", output.status));
        if let Some((_, reading)) = readings.last_mut() {
            reading.errors.push(message);
        } else {
            bail!("{message}");
        }
    }
    for (unit, reading) in readings {
        worker::reading(json!(unit), reading)?;
    }
    Ok(())
}

/// Integral readings stay integers, as YASDI prints them, without a decimal suffix.
fn number(value: f64) -> serde_json::Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn integral_values_have_no_decimal_suffix() {
        assert_eq!(super::number(1234.0).to_string(), "1234");
        assert_eq!(super::number(-2.0).to_string(), "-2");
        assert_eq!(super::number(12.5).to_string(), "12.5");
        assert!(super::number(f64::NAN).is_null());
    }
}
