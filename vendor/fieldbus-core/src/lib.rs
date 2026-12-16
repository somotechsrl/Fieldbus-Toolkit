//! Shared read-only fieldbus engine. Application code supplies connection settings.
pub mod legacy;
pub mod modbus;
pub mod serial;
mod tables;

use anyhow::{bail, Context, Result};
use std::io;

pub trait Channel {
    fn send(&mut self, data: &[u8]) -> io::Result<()>;
    fn receive(&mut self, data: &mut [u8]) -> io::Result<()>;
    fn clear_input(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub address: u16,
    pub count: u16,
}

pub fn units(expression: &str, low: u8, high: u8) -> Result<Vec<u8>> {
    let expression = expression.trim().replace(' ', "");
    let parse = |value: &str| -> Result<u8> {
        if value.is_empty() || !value.bytes().all(|n| n.is_ascii_digit()) {
            bail!("Sintassi indirizzi non valida");
        }
        let number = value.parse().context("Indirizzo fuori intervallo")?;
        if !(low..=high).contains(&number) {
            bail!("Gli indirizzi devono essere compresi tra {low} e {high}");
        }
        Ok(number)
    };
    let mut result = Vec::new();
    for token in expression.split(',') {
        let (first, last) = match token.split_once('-') {
            Some((first, last)) => (parse(first)?, parse(last)?),
            None => {
                let number = parse(token)?;
                (number, number)
            }
        };
        if first > last {
            bail!("Intervallo indirizzi decrescente");
        }
        for number in first..=last {
            if !result.contains(&number) {
                result.push(number);
            }
        }
    }
    Ok(result)
}

pub fn blocks(expression: &str, merge: bool) -> Result<Vec<Block>> {
    let mut result: Vec<Block> = Vec::new();
    for item in expression.split_whitespace() {
        let (address, count) = item.split_once(':').unwrap_or((item, "1"));
        let address: u16 = address.parse().context("Indirizzo registro fuori intervallo")?;
        let count: u16 = count.parse().context("Quantità registri non valida")?;
        if !(1..=125).contains(&count) || u32::from(address) + u32::from(count) > 65536 {
            bail!("Indirizzo o quantità registri fuori intervallo");
        }
        if let Some(previous) = result.last_mut().filter(|previous| {
            merge && u32::from(previous.address) + u32::from(previous.count) == u32::from(address)
                && previous.count + count <= 125
        }) {
            previous.count += count;
        } else {
            result.push(Block { address, count });
        }
    }
    if result.is_empty() {
        bail!("Mappa registri non valida");
    }
    Ok(result)
}
