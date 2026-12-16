use anyhow::{Context, Result};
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

/// Exclusive advisory lock, released by the kernel when the process ends.
///
/// TIOCEXCL is not used: it outlives a killed worker while another descriptor
/// keeps the TTY alive, blocking the next test on the same port.
#[cfg(unix)]
pub fn lock(fd: std::os::fd::RawFd) -> Result<()> {
    if unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EWOULDBLOCK) {
            anyhow::bail!("Porta seriale già in uso da un altro processo");
        }
        return Err(error).context("Blocco porta seriale non riuscito");
    }
    Ok(())
}

/// Opens and locks a device for a helper that uses its own descriptor.
#[cfg(unix)]
pub fn lock_device(device: &str) -> Result<std::fs::File> {
    use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
    let file = std::fs::OpenOptions::new().read(true).write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK).open(device)?;
    lock(file.as_raw_fd())?;
    Ok(file)
}

pub fn open(settings: Settings<'_>) -> Result<Box<dyn Stream>> {
    let builder = serialport::new(settings.device, settings.baudrate)
        .data_bits(if settings.bits == 7 { DataBits::Seven } else { DataBits::Eight })
        .parity(match settings.parity { "E" => Parity::Even, "O" => Parity::Odd, _ => Parity::None })
        .stop_bits(if settings.stopbits == 2 { StopBits::Two } else { StopBits::One })
        .timeout(settings.timeout)
        .preserve_dtr_on_open();
    #[cfg(unix)]
    let builder = builder.exclusive(false);
    let mut channel = builder.open_native()?;
    #[cfg(unix)]
    lock(std::os::fd::AsRawFd::as_raw_fd(&channel))?;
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
