//! Shared helpers for integration tests: simulated devices and process I/O.
#![allow(dead_code)]

use serde_json::Value;
use std::{
    io::{Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    process::{Child, Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex},
    thread::{self, JoinHandle},
    time::Duration,
};

pub const BINARY: &str = env!("CARGO_BIN_EXE_Fieldbus-Toolkit");

pub fn crc(bytes: &[u8], polynomial: u16) -> u16 {
    bytes.iter().fold(0xffff, |mut crc, &byte| {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ polynomial } else { crc >> 1 };
        }
        crc
    })
}

/// Register N answers N: a reply that proves the requested addresses were read.
pub fn modbus_body(unit: u8, function: u8, address: u16, count: u16) -> Vec<u8> {
    let mut body = vec![unit, function];
    if function <= 2 {
        let size = usize::from(count).div_ceil(8);
        body.push(size as u8);
        body.extend(std::iter::repeat(0b0000_0101).take(size));
    } else {
        body.push((count * 2) as u8);
        body.extend((0..count).flat_map(|offset| (address + offset).to_be_bytes()));
    }
    body
}

pub fn rtu_frame(mut body: Vec<u8>) -> Vec<u8> {
    body.extend(crc(&body, 0xa001).to_le_bytes());
    body
}

/// A pseudo-terminal whose master side is served by a simulated device.
pub struct Pty {
    pub master: OwnedFd,
    pub slave: OwnedFd,
    pub path: String,
    pub requests: Arc<Mutex<Vec<Vec<u8>>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Pty {
    /// `frame` returns the length of a complete request at the start of the buffer, if any.
    pub fn serve(frame: fn(&[u8]) -> Option<usize>, respond: fn(&[u8]) -> Vec<u8>) -> Self {
        let (mut master, mut slave) = (0, 0);
        assert_eq!(unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), std::ptr::null()) }, 0);
        let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        let path = std::fs::read_link(format!("/proc/self/fd/{}", slave.as_raw_fd())).unwrap().to_string_lossy().into_owned();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let fd = master.as_raw_fd();
        let (log, done) = (requests.clone(), stop.clone());
        let thread = thread::spawn(move || {
            let mut buffer = Vec::new();
            while !done.load(Ordering::Relaxed) {
                let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                if unsafe { libc::poll(&mut poll, 1, 20) } <= 0 || poll.revents & libc::POLLIN == 0 {
                    continue;
                }
                let mut chunk = [0u8; 4096];
                let size = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
                if size <= 0 {
                    continue;
                }
                buffer.extend_from_slice(&chunk[..size as usize]);
                while let Some(size) = frame(&buffer) {
                    let request: Vec<u8> = buffer.drain(..size).collect();
                    let reply = respond(&request);
                    log.lock().unwrap().push(request);
                    if !reply.is_empty() {
                        unsafe { libc::write(fd, reply.as_ptr().cast(), reply.len()) };
                    }
                }
            }
        });
        Self { master, slave, path, requests, stop, thread: Some(thread) }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn fixed(size: usize) -> fn(&[u8]) -> Option<usize> {
    match size {
        8 => |buffer| (buffer.len() >= 8).then_some(8),
        10 => |buffer| (buffer.len() >= 10).then_some(10),
        24 => |buffer| (buffer.len() >= 24).then_some(24),
        _ => unreachable!(),
    }
}

pub fn spawn_worker(config: &Value) -> Child {
    let mut child = Command::new(BINARY).arg("--worker").stdin(Stdio::piped()).stdout(Stdio::piped())
        .stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(config.to_string().as_bytes()).unwrap();
    child
}

/// Runs one worker to completion and returns its JSON events.
pub fn run_worker(config: &Value) -> Vec<Value> {
    let child = spawn_worker(config);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

pub fn results(events: &[Value]) -> Vec<&Value> {
    events.iter().filter(|event| event["kind"] == "result").collect()
}

/// The application server, started on a free port with its own profile database.
pub struct Server {
    pub child: Child,
    pub address: String,
    pub token: String,
    _folder: Option<tempfile::TempDir>,
}

impl Server {
    pub fn start() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut server = Self::start_in(folder.path(), &[]);
        server._folder = Some(folder);
        server
    }

    /// Start on an existing data folder, with extra environment variables.
    pub fn start_in(folder: &std::path::Path, variables: &[(&str, &str)]) -> Self {
        let mut command = Command::new(BINARY);
        command.args(["--no-browser", "--store"]).arg(folder.join("p.sqlite3")).env_remove("FIELDBUS_MAPS_KEY");
        for (key, value) in variables {
            command.env(key, value);
        }
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        let mut line = Vec::new();
        let mut stdout = child.stdout.take().unwrap();
        let mut byte = [0];
        while stdout.read(&mut byte).unwrap() == 1 && byte[0] != b'\n' {
            line.push(byte[0]);
        }
        let line = String::from_utf8(line).unwrap();
        let url = line.strip_prefix("READY http://").expect(&line);
        let (address, token) = url.split_once("/#").unwrap();
        Self { child, address: address.into(), token: token.into(), _folder: None }
    }

    pub fn request(&self, method: &str, path: &str, body: Option<&Value>, headers: &[(&str, &str)]) -> (u16, Vec<u8>) {
        let mut stream = std::net::TcpStream::connect(&self.address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let body = body.map(Value::to_string).unwrap_or_default();
        let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n", self.address, body.len());
        if method == "POST" {
            request.push_str("Content-Type: application/json\r\n");
        }
        for (key, value) in headers {
            request.push_str(&format!("{key}: {value}\r\n"));
        }
        stream.write_all(format!("{request}\r\n{body}").as_bytes()).unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        let split = response.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
        let status = std::str::from_utf8(&response[9..12]).unwrap().parse().unwrap();
        let head = String::from_utf8_lossy(&response[..split]).to_lowercase();
        let mut body = response[split + 4..].to_vec();
        if head.contains("transfer-encoding: chunked") {
            // Large responses (the catalog) are sent in chunks.
            let (mut data, mut rest) = (Vec::new(), &body[..]);
            loop {
                let line = rest.windows(2).position(|window| window == b"\r\n").unwrap();
                let size = usize::from_str_radix(std::str::from_utf8(&rest[..line]).unwrap().trim(), 16).unwrap();
                if size == 0 {
                    break;
                }
                data.extend(&rest[line + 2..line + 2 + size]);
                rest = &rest[line + 4 + size..];
            }
            body = data;
        }
        (status, body)
    }

    pub fn api(&self, path: &str, body: Option<Value>) -> (u16, Value) {
        let method = if body.is_some() { "POST" } else { "GET" };
        let (status, data) = self.request(method, path, body.as_ref(), &[("X-Toolkit-Token", &self.token)]);
        (status, serde_json::from_slice(&data).unwrap_or(Value::Null))
    }

    /// Polls until the current job leaves the running state.
    pub fn wait(&self) -> Value {
        for _ in 0..400 {
            let (_, state) = self.api("/api/state?cursor=0", None);
            if state["state"] != "running" {
                return state;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("job still running");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A Modbus TCP device answering every request on one connection, or staying silent.
pub fn tcp_device(silent: bool) -> (u16, JoinHandle<Vec<Vec<u8>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let thread = thread::spawn(move || {
        let mut frames = Vec::new();
        listener.set_nonblocking(false).unwrap();
        let Ok((mut connection, _)) = listener.accept() else { return frames };
        connection.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut header = [0u8; 12];
        while connection.read_exact(&mut header).is_ok() {
            frames.push(header.to_vec());
            if silent {
                continue;
            }
            let address = u16::from_be_bytes([header[8], header[9]]);
            let count = u16::from_be_bytes([header[10], header[11]]);
            let body = modbus_body(header[6], header[7], address, count);
            let mut reply = header[..4].to_vec();
            reply.extend((body.len() as u16).to_be_bytes());
            reply.extend(body);
            if connection.write_all(&reply).is_err() {
                break;
            }
        }
        frames
    });
    (port, thread)
}
