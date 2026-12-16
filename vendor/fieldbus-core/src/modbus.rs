use crate::{Block, Channel};
use anyhow::{bail, Result};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Rtu,
    Ascii,
    Tcp,
}

/// Exception reply of the device; the code is kept for the area reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exception(pub u8);

impl std::fmt::Display for Exception {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Eccezione Modbus {}", self.0)
    }
}

impl std::error::Error for Exception {}

/// "Illegal data address" (exception 2): the end of a device area.
pub fn illegal_address(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Exception>() == Some(&Exception(2))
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
        return Err(Exception(response[2]).into());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Device;

    fn registers(request: &[u8]) -> Vec<u8> {
        let (unit, function, count) = (request[0], request[1], u16::from_be_bytes([request[4], request[5]]));
        let address = u16::from_be_bytes([request[2], request[3]]);
        let mut body = vec![unit, function];
        if function <= 2 {
            body.push(u8::try_from(usize::from(count).div_ceil(8)).unwrap());
            body.extend((0..usize::from(count).div_ceil(8)).map(|_| 0b0000_0101u8));
        } else {
            body.push(u8::try_from(count * 2).unwrap());
            body.extend((0..count).flat_map(|offset| (address + offset).to_be_bytes()));
        }
        body
    }

    fn rtu(body: Vec<u8>) -> Vec<u8> {
        let mut frame = body;
        frame.extend(crc(&frame, 0xa001).to_le_bytes());
        frame
    }

    #[test]
    fn rtu_reads_registers_and_bits() {
        let mut device = Device::new(|request| {
            assert_eq!(crc(&request[..6], 0xa001).to_le_bytes(), request[6..]);
            rtu(registers(request))
        });
        let block = Block { address: 10, count: 3 };
        assert_eq!(read(&mut device, Transport::Rtu, 0, 7, 3, block).unwrap(), [json!(10), json!(11), json!(12)]);
        assert_eq!(device.sent[0][..6], [7, 3, 0, 10, 0, 3]);
        assert_eq!(read(&mut device, Transport::Rtu, 0, 7, 1, block).unwrap(), [json!(true), json!(false), json!(true)]);
    }

    #[test]
    fn rtu_reports_exceptions_crc_and_wrong_unit() {
        let block = Block { address: 0, count: 1 };
        let mut exception = Device::new(|_| rtu(vec![7, 0x83, 2]));
        assert_eq!(read(&mut exception, Transport::Rtu, 0, 7, 3, block).unwrap_err().to_string(), "Eccezione Modbus 2");
        assert!(illegal_address(&read(&mut Device::new(|_| rtu(vec![7, 0x83, 2])), Transport::Rtu, 0, 7, 3, block).unwrap_err()));
        assert!(!illegal_address(&read(&mut Device::new(|_| rtu(vec![7, 0x83, 3])), Transport::Rtu, 0, 7, 3, block).unwrap_err()));
        let mut corrupted = Device::new(|request| { let mut frame = rtu(registers(request)); frame[3] ^= 1; frame });
        assert!(read(&mut corrupted, Transport::Rtu, 0, 7, 3, block).unwrap_err().to_string().contains("CRC"));
        let mut other = Device::new(|request| { let mut body = registers(request); body[0] = 8; rtu(body) });
        assert!(read(&mut other, Transport::Rtu, 0, 7, 3, block).is_err());
        let mut silent = Device::new(|_| vec![]);
        assert!(read(&mut silent, Transport::Rtu, 0, 7, 3, block).is_err());
    }

    #[test]
    fn ascii_frames_use_lrc_and_skip_noise() {
        let mut device = Device::new(|request| {
            assert!(request.starts_with(b":") && request.ends_with(b"\r\n"));
            let packet = hex::decode(&request[1..request.len() - 2]).unwrap();
            assert_eq!(lrc(&packet), 0);
            let mut body = registers(&packet);
            body.push(lrc(&body));
            [b"\x00noise".as_slice(), format!(":{}\r\n", hex::encode_upper(body)).as_bytes()].concat()
        });
        let values = read(&mut device, Transport::Ascii, 0, 7, 4, Block { address: 10, count: 3 }).unwrap();
        assert_eq!(values, [json!(10), json!(11), json!(12)]);
    }

    #[test]
    fn tcp_checks_the_transaction_header() {
        let mut device = Device::new(|request| {
            let body = registers(&request[6..]);
            [&request[..4], &u16::try_from(body.len()).unwrap().to_be_bytes(), &body].concat()
        });
        let block = Block { address: 10, count: 2 };
        assert_eq!(read(&mut device, Transport::Tcp, 0x1234, 7, 3, block).unwrap(), [json!(10), json!(11)]);
        assert_eq!(device.sent[0][..6], [0x12, 0x34, 0, 0, 0, 6]);
        let mut stale = Device::new(|request| {
            let body = registers(&request[6..]);
            [&[0xff, 0xff, 0, 0][..], &u16::try_from(body.len()).unwrap().to_be_bytes(), &body].concat()
        });
        assert!(read(&mut stale, Transport::Tcp, 1, 7, 3, block).is_err());
    }

    #[test]
    fn write_functions_and_invalid_requests_are_never_sent() {
        let mut device = Device::new(|_| unreachable!());
        for (unit, function, block) in [(7, 5, Block { address: 0, count: 1 }), (7, 6, Block { address: 0, count: 1 }),
            (7, 16, Block { address: 0, count: 1 }), (0, 3, Block { address: 0, count: 1 }),
            (7, 3, Block { address: 0, count: 126 }), (7, 3, Block { address: 65535, count: 2 })] {
            assert!(read(&mut device, Transport::Rtu, 0, unit, function, block).is_err());
        }
        assert!(device.sent.is_empty());
    }
}
