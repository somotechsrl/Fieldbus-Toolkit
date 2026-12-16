//! The real worker process against simulated devices on pseudo-terminals and TCP.
#![cfg(unix)]
mod common;

use common::*;
use serde_json::{json, Value};
use std::{thread, time::{Duration, Instant}};

fn serial(driver: &str, pty: &Pty, extra: Value) -> Value {
    let mut config = json!({"driver":driver,"device":pty.path,"units":"1-2","timeout_ms":200,"registers":"10:3"});
    config.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    config
}

fn modbus_rtu(request: &[u8]) -> Vec<u8> {
    let address = u16::from_be_bytes([request[2], request[3]]);
    let count = u16::from_be_bytes([request[4], request[5]]);
    rtu_frame(modbus_body(request[0], request[1], address, count))
}

#[test]
fn modbus_rtu_sends_valid_frames_and_reads_each_unit() {
    let pty = Pty::serve(fixed(8), modbus_rtu);
    let events = run_worker(&serial("modbus-generic", &pty, json!({"registers":"10:3 13:2"})));
    let rows = results(&events);
    assert_eq!(rows.iter().map(|row| row["unit"].clone()).collect::<Vec<_>>(), [json!(1), json!(2)]);
    for row in &rows {
        assert_eq!(row["error"], "");
        let values: Vec<_> = row["registers"].as_array().unwrap().iter().map(|entry| entry["value"].clone()).collect();
        assert_eq!(values, [json!(10), json!(11), json!(12), json!(13), json!(14)]);
    }
    let requests = pty.requests.lock().unwrap();
    assert_eq!(requests.len(), 2, "adjacent blocks are merged into one read per unit");
    assert!(requests.iter().all(|request| crc(&request[..6], 0xa001).to_le_bytes() == request[6..]));
    assert!(events.iter().any(|event| event["kind"] == "frame" && event["direction"] == "TX"));
    assert!(events.iter().any(|event| event["kind"] == "frame" && event["direction"] == "RX"));
}

fn aurora_noisy(request: &[u8]) -> Vec<u8> {
    let body: [u8; 6] = match request[1] {
        50 => [0, 6, 2, 2, 2, 0],
        59 => { let [a, b, c, d] = 230.5f32.to_be_bytes(); [0, 6, a, b, c, d] }
        63 => *b"001234",
        52 => *b"-3M44-",
        _ => { let [a, b, c, d] = 1234u32.to_be_bytes(); [0, 6, a, b, c, d] }
    };
    let mut reply = vec![0x55, 0x7e];
    reply.extend_from_slice(request);
    reply.extend(body);
    reply.extend((crc(&body, 0x8408) ^ 0xffff).to_le_bytes());
    reply
}

#[test]
fn aurora_recovers_echo_and_noise_for_each_address() {
    let pty = Pty::serve(fixed(10), aurora_noisy);
    let events = run_worker(&serial("aurora-proprietary", &pty, json!({})));
    let rows = results(&events);
    assert_eq!(rows.len(), 2);
    for (unit, row) in [1, 2].into_iter().zip(&rows) {
        assert_eq!(row["unit"], unit);
        assert_eq!(row["error"], "", "{row}");
        let pac = row["values"].as_array().unwrap().iter().find(|value| value["field"] == "Pac").unwrap();
        assert_eq!(pac["value"], 230.5);
    }
}

#[test]
fn refusol_uses_8e1_frames_with_bcc() {
    fn reply(request: &[u8]) -> Vec<u8> {
        let mut reply = request.to_vec();
        reply[7..11].copy_from_slice(&1.5f32.to_be_bytes());
        reply[23] = reply[..23].iter().fold(0, |sum, byte| sum ^ byte);
        reply
    }
    let pty = Pty::serve(fixed(24), reply);
    let catalog: Value = serde_json::from_str(include_str!("../fieldbus_toolkit/catalog.json")).unwrap();
    let driver = catalog["drivers"].as_array().unwrap().iter()
        .find(|item| item["legacy"]["protocol"] == "refusol").unwrap()["name"].as_str().unwrap().to_owned();
    let config = serial(&driver, &pty, json!({"parity":"E","units":"0,31"}));
    let events = run_worker(&config);
    let rows = results(&events);
    assert_eq!(rows.iter().map(|row| row["unit"].clone()).collect::<Vec<_>>(), [json!(0), json!(31)]);
    assert!(rows.iter().all(|row| row["error"] == ""), "{rows:?}");
}

#[test]
fn modbus_ascii_uses_lrc() {
    fn frame(buffer: &[u8]) -> Option<usize> {
        buffer.windows(2).position(|window| window == b"\r\n").map(|end| end + 2)
    }
    fn reply(request: &[u8]) -> Vec<u8> {
        let start = request.iter().position(|&byte| byte == b':').unwrap();
        let packet = hex::decode(&request[start + 1..request.len() - 2]).unwrap();
        assert_eq!(packet.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte)), 0);
        let mut body = modbus_body(packet[0], packet[1], u16::from_be_bytes([packet[2], packet[3]]), u16::from_be_bytes([packet[4], packet[5]]));
        body.push(0u8.wrapping_sub(body.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte))));
        format!(":{}\r\n", hex::encode_upper(body)).into_bytes()
    }
    let pty = Pty::serve(frame, reply);
    let events = run_worker(&serial("modbus-generic", &pty, json!({"transport":"ascii","units":"7"})));
    let rows = results(&events);
    assert_eq!(rows[0]["error"], "", "{events:?}");
    assert_eq!(rows[0]["registers"].as_array().unwrap().len(), 3);
}

#[test]
fn tcp_reads_every_function_with_a_wire_trace() {
    for function in 1..=4u8 {
        let (port, device) = tcp_device(false);
        let events = run_worker(&json!({"driver":"modbus-generic","transport":"tcp","host":"127.0.0.1","port":port,
            "units":"7","registers":"10:3","function":function,"timeout_ms":500}));
        let frames = device.join().unwrap();
        assert_eq!(frames[0][7], function);
        let values: Vec<_> = results(&events)[0]["registers"].as_array().unwrap().iter().map(|entry| entry["value"].clone()).collect();
        let expected = if function < 3 { vec![json!(true), json!(false), json!(true)] } else { vec![json!(10), json!(11), json!(12)] };
        assert_eq!(values, expected, "function {function}");
    }
}

/// `extent: auto` (Higeco GWC): the 2000-register map is an upper bound and the
/// first "illegal data address" marks the end of the area, found by bisection.
#[test]
fn device_area_ends_at_the_first_illegal_address() {
    let (port, device) = tcp_area(false, 310);
    let events = run_worker(&json!({"driver":"higeco-gwc","transport":"tcp","host":"127.0.0.1","port":port,
        "units":"1","timeout_ms":500}));
    let frames = device.join().unwrap();
    let rows = results(&events);
    assert_eq!(rows[0]["error"], "", "{:?}", rows[0]);
    let registers = rows[0]["registers"].as_array().unwrap();
    assert_eq!(registers.len(), 310);
    assert_eq!(registers.last().unwrap()["address"], 309);
    // 3 windows, then bisection inside the third one; nothing after the end of the area.
    let starts: Vec<_> = frames.iter().map(|frame| u16::from_be_bytes([frame[8], frame[9]])).collect();
    assert!(starts.iter().all(|&start| start <= 250), "{starts:?}");
    assert!(frames.len() <= 3 + 7, "{}", frames.len());
}

#[test]
fn errors_are_reported_per_address_and_block() {
    let pty = Pty::serve(fixed(8), |request| {
        if request[0] == 2 { rtu_frame(vec![2, 0x83, 2]) } else { modbus_rtu(request) }
    });
    let events = run_worker(&serial("modbus-generic", &pty, json!({"units":"1-3"})));
    let rows = results(&events);
    assert_eq!(rows.iter().map(|row| row["error"] != "").collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(rows[1]["diagnostics"][0]["blocks"][0]["address"], 10);
    assert!(rows[1]["error"].as_str().unwrap().contains("Eccezione Modbus 2"));
}

/// A killed worker must not leave the port blocked for the next test.
#[test]
fn port_is_locked_while_in_use_and_released_when_killed() {
    let pty = Pty::serve(fixed(8), |_| Vec::new());
    let mut worker = spawn_worker(&serial("modbus-generic", &pty, json!({"units":"1-247","timeout_ms":1000})));
    let started = Instant::now();
    while fieldbus_core::serial::lock_device(&pty.path).is_ok() {
        assert!(started.elapsed() < Duration::from_secs(5), "the worker never locked the port");
        thread::sleep(Duration::from_millis(20));
    }
    worker.kill().unwrap();
    worker.wait().unwrap();
    let lock = fieldbus_core::serial::lock_device(&pty.path).expect("port released after SIGKILL");
    drop(lock);
    let reopened = fieldbus_core::serial::open(fieldbus_core::serial::Settings {
        device: &pty.path, baudrate: 9600, bits: 8, parity: "N", stopbits: 1,
        timeout: Duration::from_millis(100), rts: "auto", dtr: "auto",
    });
    assert!(reopened.is_ok(), "{:?}", reopened.err());
}
