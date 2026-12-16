#![cfg_attr(windows, windows_subsystem = "windows")]

mod adapters;
mod api;
mod catalog;
mod config;
mod i18n;
mod jobs;
mod process_tree;
mod sma;
mod store;
mod updates;
mod worker;

use anyhow::{bail, Context, Result};
use serde_json::json;
use store::Store;
use std::{env, path::PathBuf, process::ExitCode};

pub const VERSION: &str = env!("TOOLKIT_VERSION");

fn main() -> ExitCode {
    #[cfg(unix)]
    unsafe { libc::umask(0o077) };
    if env::args().nth(1).as_deref() == Some("--worker") {
        match worker::main() {
            Ok(()) => return ExitCode::SUCCESS,
            Err(error) => {
                let _ = worker::emit(json!({"kind":"error","message":format!("{error:#}")}));
                return ExitCode::FAILURE;
            }
        }
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let mut port = 0;
    let mut open_browser = true;
    let mut path = None;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--version" => {
                println!("{VERSION}");
                return Ok(());
            }
            "--help" | "-h" => {
                println!("Fieldbus Toolkit — diagnostica locale USB/RS485\n\n--version        Mostra la versione\n--no-browser     Avvia senza aprire il browser\n--port PORTA     Seleziona la porta HTTP locale\n--store FILE     Seleziona il database dei profili\n--self-test      Verifica catalogo e SQLite");
                return Ok(());
            }
            "--no-browser" => open_browser = false,
            "--port" => port = args.next().context("Specificare la porta HTTP")?.parse()?,
            "--store" => path = Some(PathBuf::from(args.next().context("Specificare il database profili")?)),
            "--self-test" => return self_test(),
            _ => bail!("Opzione sconosciuta: {argument}"),
        }
    }
    let path = match path { Some(path) => path, None => Store::default_path()? };
    api::serve(open_browser, port, Store::open(&path)?)
}

fn self_test() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let store = Store::open(&folder.path().join("profiles.sqlite3"))?;
    let id = store.save("Test", &json!({"driver":"aurora-proprietary","device":"COM1","units":"1-3"}))?;
    anyhow::ensure!(store.get(id)?["units"] == "1,2,3", "Profili SQLite");
    anyhow::ensure!(catalog::current().drivers.len() >= 60, "Catalogo driver");
    println!("Fieldbus Toolkit self-test OK");
    Ok(())
}
