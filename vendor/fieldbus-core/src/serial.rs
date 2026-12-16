use anyhow::Result;
use serialport::{ClearBuffer, DataBits, Parity, SerialPort, SerialPortInfo, StopBits};
use std::{io::{self, Read, Write}, time::Duration};

pub struct Settings<'a> {
    pub device: &'a str,
    pub baudrate: u32,
    pub bits: u8,
    pub parity: &'a str,
    pub stopbits: u8,
    pub timeout: Duration,
    pub rts: &'a str,
    pub dtr: &'a str,
}

pub trait Stream: Read + Write + Send {
    fn set_read_duration(&mut self, timeout: Duration) -> io::Result<()>;
    fn clear_input(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn ports() -> Result<Vec<SerialPortInfo>> {
    Ok(serialport::available_ports()?)
}
pub use serialport::SerialPortType;

pub fn open(settings: Settings<'_>) -> Result<Box<dyn Stream>> {
    let builder = serialport::new(settings.device, settings.baudrate)
        .data_bits(if settings.bits == 7 { DataBits::Seven } else { DataBits::Eight })
        .parity(match settings.parity { "E" => Parity::Even, "O" => Parity::Odd, _ => Parity::None })
        .stop_bits(if settings.stopbits == 2 { StopBits::Two } else { StopBits::One })
        .timeout(settings.timeout)
        .preserve_dtr_on_open();
    let mut channel = builder.open_native()?;
    if settings.rts != "auto" {
        channel.write_request_to_send(settings.rts == "on")?;
    }
    if settings.dtr != "auto" {
        channel.write_data_terminal_ready(settings.dtr == "on")?;
    }
    Ok(Box::new(Serial(channel)))
}

#[cfg(unix)]
type NativePort = serialport::TTYPort;
#[cfg(windows)]
type NativePort = serialport::COMPort;

struct Serial(NativePort);

impl Read for Serial {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}
impl Write for Serial {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.write(buffer)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
impl Stream for Serial {
    fn set_read_duration(&mut self, timeout: Duration) -> io::Result<()> {
        Ok(self.0.set_timeout(timeout)?)
    }
    fn clear_input(&mut self) -> io::Result<()> {
        Ok(self.0.clear(ClearBuffer::Input)?)
    }
}

impl Stream for std::net::TcpStream {
    fn set_read_duration(&mut self, timeout: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(timeout))
    }
}
