//! The HTTP server and job manager, exercised as an operator's browser would.
mod common;

use common::*;
use serde_json::json;
use std::{thread, time::{Duration, Instant}};

#[test]
fn local_session_is_required() {
    let server = Server::start();
    assert_eq!(server.request("GET", "/", None, &[]).0, 200);
    let (status, icon) = server.request("GET", "/favicon.svg", None, &[]);
    assert!(status == 200 && icon.starts_with(b"<svg"));
    let (status, logo) = server.request("GET", "/studiorizzi-logo.png", None, &[]);
    assert!(status == 200 && logo.starts_with(b"\x89PNG"));
    assert_eq!(server.request("GET", "/api/catalog", None, &[]).0, 403);
    assert_eq!(server.request("GET", "/api/catalog", None, &[("X-Toolkit-Token", "wrong")]).0, 403);
    let token = server.token.clone();
    let evil = [("X-Toolkit-Token", token.as_str()), ("Origin", "http://evil.example")];
    assert_eq!(server.request("POST", "/api/stop", Some(&json!({})), &evil).0, 403);
    let (status, catalog) = server.api("/api/catalog", None);
    assert_eq!(status, 200);
    assert!(catalog["drivers"].as_array().unwrap().len() >= 60);
    assert_eq!(catalog["version"], env!("TOOLKIT_VERSION"));
}

#[test]
fn profiles_roundtrip_through_the_api() {
    let server = Server::start();
    let (status, saved) = server.api("/api/save", Some(json!({"name":"Banco","config":{"driver":"modbus-generic","units":"1-3,7","registers":"0:2 2:3"}})));
    assert_eq!(status, 200, "{saved}");
    let (_, profile) = server.api(&format!("/api/profile?id={}", saved["id"]), None);
    assert_eq!((profile["units"].as_str(), profile["registers"].as_str()), (Some("1,2,3,7"), Some("0:2 2:3")));
    let (status, _) = server.api("/api/save", Some(json!({"name":"X","config":{"driver":"modbus-generic","function":16}})));
    assert_eq!(status, 400);
    let (_, list) = server.api("/api/profiles", None);
    assert_eq!(list["profiles"].as_array().unwrap().len(), 1);
    assert_eq!(server.api("/api/delete", Some(json!({"id":saved["id"]}))).0, 200);
}

#[test]
fn tcp_job_completes_and_exports_csv() {
    let server = Server::start();
    let (port, device) = tcp_device(false);
    let (status, started) = server.api("/api/start", Some(json!({"driver":"modbus-generic","transport":"tcp","host":"127.0.0.1",
        "port":port,"units":"5","registers":"10:3 13:2","budget_s":5})));
    assert_eq!(status, 200, "{started}");
    let state = server.wait();
    assert_eq!(state["state"], "done", "{state}");
    assert_eq!(device.join().unwrap().len(), 1);
    let (_, csv) = server.request("GET", "/api/export", None, &[("X-Toolkit-Token", &server.token)]);
    assert!(csv.starts_with(b"\xef\xbb\xbf"));
    assert_eq!(csv.split(|&byte| byte == b'\n').filter(|line| !line.is_empty()).count(), 6);
}

#[test]
fn serial_start_requires_an_enumerated_adapter() {
    let server = Server::start();
    let (status, error) = server.api("/api/start", Some(json!({"driver":"modbus-generic","device":"/dev/null"})));
    assert_eq!(status, 400, "{error}");
}

#[test]
fn budget_and_stop_end_the_worker() {
    let server = Server::start();
    let (port, _device) = tcp_device(true);
    let started = Instant::now();
    server.api("/api/start", Some(json!({"driver":"modbus-generic","transport":"tcp","host":"127.0.0.1","port":port,
        "units":"1-247","timeout_ms":5000,"budget_s":1})));
    assert_eq!(server.wait()["state"], "timeout");
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());

    let (port, _device) = tcp_device(true);
    server.api("/api/start", Some(json!({"driver":"modbus-generic","transport":"tcp","host":"127.0.0.1","port":port,
        "units":"1-247","timeout_ms":5000,"budget_s":60})));
    thread::sleep(Duration::from_millis(200));
    let stopping = Instant::now();
    server.api("/api/stop", Some(json!({})));
    assert_eq!(server.wait()["state"], "cancelled");
    assert!(stopping.elapsed() < Duration::from_secs(2));
}

#[test]
fn shutdown_stops_the_process() {
    let mut server = Server::start();
    assert_eq!(server.api("/api/shutdown", Some(json!({}))).0, 200);
    let started = Instant::now();
    while server.child.try_wait().unwrap().is_none() {
        assert!(started.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(20));
    }
}
