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

/// Scripted channel for protocol tests: each request produces the reply bytes.
#[cfg(test)]
pub(crate) mod testing {
    use std::{collections::VecDeque, io};

    pub struct Device<F: FnMut(&[u8]) -> Vec<u8>> {
        pub respond: F,
        pub input: VecDeque<u8>,
        pub sent: Vec<Vec<u8>>,
    }

    impl<F: FnMut(&[u8]) -> Vec<u8>> Device<F> {
        pub fn new(respond: F) -> Self {
            Self { respond, input: VecDeque::new(), sent: Vec::new() }
        }
    }

    impl<F: FnMut(&[u8]) -> Vec<u8>> super::Channel for Device<F> {
        fn send(&mut self, data: &[u8]) -> io::Result<()> {
            self.sent.push(data.to_vec());
            let reply = (self.respond)(data);
            self.input.extend(reply);
            Ok(())
        }

        fn receive(&mut self, buffer: &mut [u8]) -> io::Result<()> {
            for byte in buffer {
                *byte = self.input.pop_front().ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Timeout risposta"))?;
            }
            Ok(())
        }

        fn clear_input(&mut self) -> io::Result<()> {
            self.input.clear();
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_expressions() {
        assert_eq!(units("1-3,7,3", 1, 247).unwrap(), [1, 2, 3, 7]);
        assert_eq!(units(" 0 - 2 ", 0, 31).unwrap(), [0, 1, 2]);
        for bad in ["", "0", "248", "4-1", "1,,2", "a", "1-2-3", "-1", "999999"] {
            assert!(units(bad, 1, 247).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn register_blocks_merge_adjacent_reads_up_to_125() {
        let merged = blocks("10:3 13:2 100 0:125 125:1", true).unwrap();
        assert_eq!(merged, [Block { address: 10, count: 5 }, Block { address: 100, count: 1 },
            Block { address: 0, count: 125 }, Block { address: 125, count: 1 }]);
        assert_eq!(blocks("10:3 13:2", false).unwrap().len(), 2);
        assert_eq!(blocks("65535:1", true).unwrap(), [Block { address: 65535, count: 1 }]);
        for bad in ["", "0:0", "0:126", "65535:2", "-1:5", "1-3", "x:1"] {
            assert!(blocks(bad, true).is_err(), "{bad:?}");
        }
    }
}
