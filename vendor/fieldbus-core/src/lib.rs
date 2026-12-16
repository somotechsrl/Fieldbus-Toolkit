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

/// Expand address expressions such as `1-5,7,10-12` within `[low, high]`, in first
/// occurrence order without duplicates (`parse_unit_ids` of the shared engine).
pub fn units(expression: &str, low: u8, high: u8, label: &str) -> Result<Vec<u8>> {
    let expression = expression.trim().replace(' ', "");
    if expression.is_empty() {
        bail!("Indirizzo {label} non impostato");
    }
    if expression.len() > 2048 {
        bail!("Troppi indirizzi {label}");
    }
    let number = |value: &str| -> Option<u64> {
        (!value.is_empty() && value.bytes().all(|n| n.is_ascii_digit()))
            .then(|| value.parse().unwrap_or(u64::MAX))
    };
    let mut result = Vec::new();
    for token in expression.split(',') {
        if token.is_empty() {
            bail!("Sintassi indirizzi {label} non valida");
        }
        let (first, last) = if token.contains('-') {
            let parts: Vec<_> = token.split('-').map(number).collect();
            let [Some(first), Some(last)] = parts[..] else { bail!("Intervallo {label} non valido") };
            if first > last {
                bail!("Intervallo {label} decrescente non valido");
            }
            (first, last)
        } else {
            let value = number(token).with_context(|| format!("Sintassi indirizzi {label} non valida"))?;
            (value, value)
        };
        for value in first..=last {
            if !(u64::from(low)..=u64::from(high)).contains(&value) {
                bail!("Gli indirizzi {label} devono essere compresi tra {low} e {high}");
            }
            let value = value as u8;
            if !result.contains(&value) {
                result.push(value);
            }
        }
    }
    Ok(result)
}

/// Largest register window of one Modbus request.
pub const MAX_REQUEST_REGISTERS: u16 = 125;

/// Register windows of a map (`register_requests` of the shared engine): tokens
/// `first[:count]` longer than one request are split into 125-register windows;
/// with `merge`, adjacent windows are joined while they still fit one request.
pub fn blocks(expression: &str, merge: bool) -> Result<Vec<Block>> {
    let text = expression.trim();
    if text.is_empty() || text.len() > 4096 {
        bail!("Mappa Modbus vuota o troppo lunga");
    }
    let mut result: Vec<Block> = Vec::new();
    for token in text.split_whitespace() {
        let (first, size) = token.split_once(':').unwrap_or((token, "1"));
        let digits = |value: &str| !value.is_empty() && value.bytes().all(|n| n.is_ascii_digit());
        if !digits(first) || (token.contains(':') && !digits(size)) {
            bail!("Blocco registri non valido: {token}");
        }
        let (mut first, mut size) = (first.parse::<u64>().unwrap_or(u64::MAX), size.parse::<u64>().unwrap_or(u64::MAX));
        if first > 65535 || !(1..=65536 - first).contains(&size) {
            bail!("Blocco registri fuori intervallo: {token}");
        }
        while size > 0 {
            let count = size.min(u64::from(MAX_REQUEST_REGISTERS));
            let block = Block { address: first as u16, count: count as u16 };
            match result.last_mut().filter(|previous| merge
                && u32::from(previous.address) + u32::from(previous.count) == u32::from(block.address)
                && previous.count + block.count <= MAX_REQUEST_REGISTERS) {
                Some(previous) => previous.count += block.count,
                None => result.push(block),
            }
            first += count;
            size -= count;
        }
    }
    Ok(result)
}

/// One window of a unit area: its values, or the error that ended it.
pub type Window<T> = (Block, Result<T>);

/// Read the windows of one unit in order (`read_area` of the shared engine).
/// With `auto_extent` the windows are an upper bound of the device area: the first
/// "illegal data address" exception marks its end, located by bisection; the
/// readable prefix is kept and the following windows are skipped.
pub fn read_area<T>(windows: &[Block], auto_extent: bool, mut read: impl FnMut(Block) -> Result<T>,
                    mut between: impl FnMut()) -> Vec<Window<T>> {
    let mut results = Vec::new();
    let mut read_any = false;
    for (position, &block) in windows.iter().enumerate() {
        if position > 0 {
            between();
        }
        let outcome = read(block);
        match outcome {
            Err(error) if auto_extent && modbus::illegal_address(&error) => {
                let (mut low, mut high, mut best, mut error) = (0u16, block.count, None, error);
                while high - low > 1 {
                    let middle = (low + high) / 2;
                    match read(Block { address: block.address, count: middle }) {
                        Ok(values) => (best, low) = (Some(values), middle),
                        Err(probe) if modbus::illegal_address(&probe) => high = middle,
                        Err(probe) => {
                            (best, error) = (None, probe);
                            break;
                        }
                    }
                }
                if let Some(values) = best {
                    results.push((Block { address: block.address, count: low }, Ok(values)));
                } else if !(read_any && modbus::illegal_address(&error)) {
                    results.push((block, Err(error)));
                }
                break;
            }
            outcome => {
                read_any |= outcome.is_ok();
                results.push((block, outcome));
            }
        }
    }
    results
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
        assert_eq!(units("1-3,7,3", 1, 247, "Modbus").unwrap(), [1, 2, 3, 7]);
        assert_eq!(units(" 0 - 2 ", 0, 31, "USS Refusol").unwrap(), [0, 1, 2]);
        for bad in ["", "0", "248", "4-1", "1,,2", "a", "1-2-3", "-1", "999999", "1-99999999999999999999"] {
            assert!(units(bad, 1, 247, "Modbus").is_err(), "{bad:?}");
        }
        let message = |value: &str| units(value, 0, 31, "USS Refusol").unwrap_err().to_string();
        assert_eq!(message(""), "Indirizzo USS Refusol non impostato");
        assert_eq!(message("32"), "Gli indirizzi USS Refusol devono essere compresi tra 0 e 31");
        assert_eq!(message("3-1"), "Intervallo USS Refusol decrescente non valido");
        assert_eq!(message(&"1,".repeat(1100)), "Troppi indirizzi USS Refusol");
    }

    #[test]
    fn register_windows_split_long_tokens_and_merge_adjacent_ones() {
        let merged = blocks("10:3 13:2 100 0:125 125:1", true).unwrap();
        assert_eq!(merged, [Block { address: 10, count: 5 }, Block { address: 100, count: 1 },
            Block { address: 0, count: 125 }, Block { address: 125, count: 1 }]);
        assert_eq!(blocks("10:3 13:2", false).unwrap().len(), 2);
        assert_eq!(blocks("65535:1", true).unwrap(), [Block { address: 65535, count: 1 }]);
        // An area longer than one request becomes consecutive 125-register windows.
        let area = blocks("0:2000", true).unwrap();
        assert_eq!(area.len(), 16);
        assert!(area.iter().enumerate().all(|(index, block)| block.address == index as u16 * 125 && block.count == 125));
        assert_eq!(blocks("0:200 200:10", true).unwrap(),
            [Block { address: 0, count: 125 }, Block { address: 125, count: 85 }]);
        assert_eq!(blocks("65411:125", true).unwrap(), [Block { address: 65411, count: 125 }]);
        for bad in ["", "0:0", "65535:2", "-1:5", "1-3", "x:1", "1:", "65536", "0:65537"] {
            assert!(blocks(bad, true).is_err(), "{bad:?}");
        }
        assert_eq!(blocks("0:0", true).unwrap_err().to_string(), "Blocco registri fuori intervallo: 0:0");
        assert!(blocks(&"1 ".repeat(2100), true).is_err());
    }

    fn device_area(end: u16) -> impl FnMut(Block) -> Result<Vec<u16>> {
        move |block| {
            if u32::from(block.address) + u32::from(block.count) > u32::from(end) {
                Err(modbus::Exception(2).into())
            } else {
                Ok((block.address..block.address + block.count).collect())
            }
        }
    }

    #[test]
    fn auto_extent_finds_the_end_of_the_area_by_bisection() {
        let windows = blocks("0:2000", true).unwrap();
        let area = read_area(&windows, true, device_area(310), || ());
        let read: Vec<_> = area.iter().map(|(block, values)| (block.address, block.count, values.is_ok())).collect();
        assert_eq!(read, [(0, 125, true), (125, 125, true), (250, 60, true)]);
        // An area that ends exactly on a window boundary is not an error.
        let area = read_area(&windows, true, device_area(250), || ());
        assert_eq!(area.iter().map(|(block, _)| block.count).collect::<Vec<_>>(), [125, 125]);
        // Without auto extent the exception is an error and reading goes on.
        let area = read_area(&windows[..4], false, device_area(250), || ());
        assert_eq!(area.iter().filter(|(_, values)| values.is_err()).count(), 2);
        // Other errors stay errors and stop the bisection.
        let mut calls = 0;
        let area = read_area(&windows, true, |block| {
            calls += 1;
            if calls == 1 { device_area(10)(block) } else { anyhow::bail!("Timeout risposta") }
        }, || ());
        assert_eq!(area.len(), 1);
        assert_eq!(area[0].1.as_ref().unwrap_err().to_string(), "Timeout risposta");
    }
}
