use crate::{Block, Channel};
use anyhow::{bail, Result};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Rtu,
    Ascii,
    Tcp,
}

pub fn crc(bytes: &[u8], polynomial: u16) -> u16 {
    bytes.iter().fold(0xffffu16, |mut crc, byte| {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            let bit = crc & 1;
            crc >>= 1;
            if bit != 0 {
                crc ^= polynomial;
            }
        }
        crc
    })
}

fn lrc(bytes: &[u8]) -> u8 {
    0u8.wrapping_sub(bytes.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)))
}

pub fn read(
    wire: &mut dyn Channel,
    transport: Transport,
    transaction: u16,
    unit: u8,
    function: u8,
    block: Block,
) -> Result<Vec<Value>> {
    if !(1..=4).contains(&function) || !(1..=247).contains(&unit)
        || !(1..=125).contains(&block.count)
        || u32::from(block.address) + u32::from(block.count) > 65536
    {
        bail!("Funzione, indirizzo o quantità non valida");
    }
    let mut request = vec![unit, function];
    request.extend(block.address.to_be_bytes());
    request.extend(block.count.to_be_bytes());
    let expected = if function <= 2 { usize::from(block.count).div_ceil(8) } else { usize::from(block.count) * 2 };
    let response = match transport {
        Transport::Rtu => {
            wire.clear_input()?;
            request.extend(crc(&request, 0xa001).to_le_bytes());
            wire.send(&request)?;
            // Read a short header first so exception frames do not time out.
            let mut response = vec![0; 3];
            wire.receive(&mut response)?;
            let payload = if response[1] & 0x80 != 0 { 0 } else { usize::from(response[2]) };
            if payload > 250 {
                bail!("Lunghezza risposta Modbus RTU non valida");
            }
            response.resize(3 + payload + 2, 0);
            wire.receive(&mut response[3..])?;
            let payload_end = response.len() - 2;
            if response[payload_end..] != crc(&response[..payload_end], 0xa001).to_le_bytes() {
                bail!("CRC risposta Modbus non valido");
            }
            response.truncate(payload_end);
            response
        }
        Transport::Ascii => {
            wire.clear_input()?;
            request.push(lrc(&request));
            wire.send(format!(":{}\r\n", hex::encode_upper(request)).as_bytes())?;
            let mut byte = [0];
            let mut ascii = Vec::new();
            for _ in 0..520 {
                wire.receive(&mut byte)?;
                if byte[0] == b':' {
                    ascii.clear();
                    ascii.push(b':');
                } else if ascii.first() == Some(&b':') {
                    ascii.push(byte[0]);
                    if ascii.ends_with(b"\r\n") {
                        break;
                    }
                }
            }
            if ascii.len() < 5 || !ascii.ends_with(b"\r\n") {
                bail!("Trama Modbus ASCII non valida");
            }
            let mut response = hex::decode(&ascii[1..ascii.len() - 2])?;
            if lrc(&response) != 0 {
                bail!("LRC risposta Modbus non valido");
            }
            response.pop();
            response
        }
        Transport::Tcp => {
            let [high, low] = transaction.to_be_bytes();
            let mut packet = vec![high, low, 0, 0, 0, 6];
            packet.extend(request);
            wire.send(&packet)?;
            let mut header = [0; 6];
            wire.receive(&mut header)?;
            let length = usize::from(u16::from_be_bytes([header[4], header[5]]));
            if header[..4] != packet[..4] || !(3..=253).contains(&length) {
                bail!("Intestazione Modbus TCP non valida");
            }
            let mut response = vec![0; length];
            wire.receive(&mut response)?;
            response
        }
    };
    if response.len() < 3 || response[0] != unit {
        bail!("Indirizzo risposta Modbus non corrispondente");
    }
    if response[1] == (function | 0x80) {
        bail!("Eccezione Modbus {}", response[2]);
    }
    if response[1] != function || usize::from(response[2]) != expected || response.len() != expected + 3 {
        bail!("Funzione o quantità risposta Modbus non valida");
    }
    let payload = &response[3..];
    if function <= 2 {
        Ok((0..usize::from(block.count)).map(|index| json!(payload[index / 8] & (1 << (index % 8)) != 0)).collect())
    } else {
        Ok(payload.chunks_exact(2).map(|pair| json!(u16::from_be_bytes([pair[0], pair[1]]))).collect())
    }
}
