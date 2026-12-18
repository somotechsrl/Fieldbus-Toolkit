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

/// A public GitHub repository with one release of the Modbus maps in format 2.
fn github(maps: serde_json::Value) -> String {
    github_v2(maps, json!({}))
}

/// A public GitHub repository whose release carries only the format 1 bundle.
fn github_v1_only(maps: serde_json::Value) -> String {
    use sha2::{Digest, Sha256};
    let data = serde_json::to_vec(&json!({"schema_version":1,"maps":maps})).unwrap();
    let sha256 = hex::encode(Sha256::digest(&data));
    let manifest = serde_json::to_vec(&json!({"schema_version":1,"version":&sha256[..16],"sha256":sha256,
        "size":data.len(),"map_count":maps.as_array().unwrap().len(),"bundle":"catalog.json"})).unwrap();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.server_addr());
    let release = serde_json::to_vec(&json!({"tag_name":"v2026.12.16","html_url":"https://github.com/somotechsrl/Modbus-Maps/releases/v2026.12.16",
        "published_at":"2026-12-16T10:00:00Z","assets":[{"name":"manifest.json","browser_download_url":format!("{base}/assets/1")},
        {"name":"catalog.json","browser_download_url":format!("{base}/assets/2")}]})).unwrap();
    thread::spawn(move || {
        for request in server.incoming_requests() {
            assert!(!request.headers().iter().any(|header| header.field.equiv("Authorization")), "no credentials are sent");
            let body = match request.url() {
                "/releases/latest" => Some(release.clone()),
                "/assets/1" => Some(manifest.clone()),
                "/assets/2" => Some(data.clone()),
                _ => None,
            };
            let _ = match body {
                Some(body) => request.respond(tiny_http::Response::from_data(body)),
                None => request.respond(tiny_http::Response::empty(404)),
            };
        }
    });
    base
}

#[test]
fn modbus_maps_are_checked_imported_and_kept_across_restarts() {
    let map = |name: &str, registers: &str| json!({"name":name,"firm":"Contrel","model":name,"status":"executable",
        "reads":[{"function":3,"registers":registers}]});
    let base = github(json!([map("contrel-emm", "4096:78 4240:4"), map("contrel-prova", "0:10")]));
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start_in(folder.path(), &[("FIELDBUS_MAPS_REPOSITORY", &base), ("FIELDBUS_RELEASES_REPOSITORY", &base)]);
    let (_, status) = server.api("/api/maps", None);
    assert_eq!((status["active"]["source"].as_str(), status["repository"].as_str()), (Some("embedded"), Some("somotechsrl/Modbus-Maps")));
    // New versions: the program release and maps different from the active ones (embedded here).
    let (_, updates) = server.api("/api/updates", None);
    assert_eq!((updates["app"].as_str(), updates["maps"].as_str()), (Some("2026.12.17"), Some("v2026.12.17")), "{updates}");

    let (code, check) = server.api("/api/maps/check", Some(json!({})));
    assert_eq!(code, 200, "{check}");
    assert_eq!(check["remote"]["maps"], 2);
    let changes = check["changes"].as_array().unwrap();
    let change = |name: &str| changes.iter().find(|row| row["name"] == name).map(|row| row["change"].clone());
    assert_eq!((change("contrel-emm"), change("contrel-prova")), (Some(json!("changed")), Some(json!("added"))));
    assert_eq!(change("contrel-ctt4"), Some(json!("removed")));
    assert_eq!(server.api("/api/maps/import", Some(json!({"version":"0000"}))).0, 400);
    let (code, status) = server.api("/api/maps/import", Some(json!({"version":check["remote"]["version"]})));
    assert_eq!((code, status["active"]["source"].as_str(), status["active"]["maps"].as_u64()), (200, Some("github"), Some(2)));
    let (_, catalog) = server.api("/api/catalog", None);
    let names: Vec<_> = catalog["drivers"].as_array().unwrap().iter().map(|item| item["name"].as_str().unwrap().to_owned()).collect();
    assert!(names.contains(&"contrel-prova".into()) && !names.contains(&"contrel-ctt4".into()));
    assert!(names.contains(&"modbus-generic".into()) && names.contains(&"aurora-proprietary".into()));
    let (code, saved) = server.api("/api/save", Some(json!({"name":"Prova","config":{"driver":"contrel-prova","units":"1"}})));
    assert_eq!(code, 200, "{saved}");
    drop(server);

    let server = Server::start_in(folder.path(), &[("FIELDBUS_MAPS_REPOSITORY", &base), ("FIELDBUS_RELEASES_REPOSITORY", "http://127.0.0.1:9")]);
    let (_, status) = server.api("/api/maps", None);
    assert_eq!((status["active"]["source"].as_str(), status["active"]["tag"].as_str()), (Some("github"), Some("v2026.12.17")));
    let (code, updates) = server.api("/api/updates", None);
    assert_eq!((code, &updates["app"], &updates["maps"]), (200, &json!(null), &json!(null)), "imported maps are current, offline is silent");
    assert_eq!(server.api("/api/profile?id=1", None).1["registers"], "0:10");
    let (_, status) = server.api("/api/maps/embedded", Some(json!({})));
    assert_eq!(status["active"]["source"], "embedded");
    let (_, catalog) = server.api("/api/catalog", None);
    assert!(catalog["drivers"].as_array().unwrap().iter().any(|item| item["name"] == "contrel-ctt4"));
}

#[test]
fn releases_without_format_two_are_refused() {
    let base = github_v1_only(json!([{"name":"contrel-emm","firm":"Contrel","model":"EMM","status":"executable",
        "modbus":{"function":3,"registers":"4096:2"}}]));
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start_in(folder.path(), &[("FIELDBUS_MAPS_REPOSITORY", &base)]);
    let (code, check) = server.api("/api/maps/check", Some(json!({})));
    assert_ne!(code, 200, "{check}");
    assert!(check["error"].as_str().unwrap_or_default().contains("formato 2"), "{check}");
    assert_eq!(server.api("/api/maps", None).1["active"]["source"], "embedded");
}

#[test]
fn quick_check_reads_the_linked_map() {
    let full = json!({"name":"acme-full","firm":"Acme","model":"M","status":"active","check":"acme-full-check",
        "reads":[{"function":3,"registers":"0:40"}]});
    let quick = json!({"name":"acme-full-check","firm":"Acme","model":"M (verifica)","status":"active","role":"check",
        "reads":[{"function":4,"registers":"100:2"}],"decoder":{"kind":"meter","fields":[
            {"name":"power","regs":[100,101],"type":"ulong","factor":1,"unit":"W"}]}});
    let base = github(json!([full, quick]));
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start_in(folder.path(), &[("FIELDBUS_MAPS_REPOSITORY", &base)]);
    let (_, check) = server.api("/api/maps/check", Some(json!({})));
    assert_eq!(server.api("/api/maps/import", Some(json!({"version":check["remote"]["version"]}))).0, 200);
    let (_, catalog) = server.api("/api/catalog", None);
    let entry = catalog["drivers"].as_array().unwrap().iter().find(|item| item["name"] == "acme-full").unwrap().clone();
    assert_eq!(entry["check"], "acme-full-check");

    // The form sends the full map; the quick check reads the linked map only.
    let (port, device) = tcp_device(false);
    let (status, started) = server.api("/api/start", Some(json!({"driver":"acme-full","transport":"tcp","host":"127.0.0.1",
        "port":port,"units":"5","function":3,"registers":"0:40","budget_s":5,"quick":1})));
    assert_eq!(status, 200, "{started}");
    let state = server.wait();
    assert_eq!((state["state"].as_str(), state["config"]["check"].as_str()), (Some("done"), Some("acme-full-check")), "{state}");
    let frames = device.join().unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!((frames[0][7], u16::from_be_bytes([frames[0][8], frames[0][9]]), u16::from_be_bytes([frames[0][10], frames[0][11]])), (4, 100, 2));
    let (_, csv) = server.request("GET", "/api/export", None, &[("X-Toolkit-Token", &server.token)]);
    assert!(String::from_utf8_lossy(&csv).contains("power"), "decoded with the quick-check map");

    // Profiles keep the full registers and the flag; drivers without a link refuse it.
    let (code, saved) = server.api("/api/save", Some(json!({"name":"Rapido","config":{"driver":"acme-full","units":"5",
        "function":3,"registers":"0:40","quick":1}})));
    assert_eq!(code, 200, "{saved}");
    let (_, profile) = server.api(&format!("/api/profile?id={}", saved["id"]), None);
    assert_eq!((profile["registers"].as_str(), profile["function"].as_u64(), profile["quick"].as_u64()), (Some("0:40"), Some(3), Some(1)));
    let (status, refused) = server.api("/api/start", Some(json!({"driver":"modbus-generic","transport":"tcp","host":"127.0.0.1",
        "port":port,"quick":1})));
    assert_eq!(status, 400, "{refused}");
    assert!(refused["error"].as_str().unwrap().contains("check rapido"), "{refused}");
}

/// A public GitHub repository whose release carries both formats and the English vocabulary.
fn github_v2(maps: serde_json::Value, english: serde_json::Value) -> String {
    use sha2::{Digest, Sha256};
    let italian = json!({"schema_version":1,"language":"it","description":"v","rules":[],
        "fields":[{"name":"power_active","unit":"W","class":"Potenza","description":"Potenza attiva"}],
        "patterns":[{"name":"digital_output_{n}","unit":null,"class":"Ingressi e uscite","description":"Uscita digitale n"}],
        "writes":[],"write_patterns":[]});
    let data = serde_json::to_vec(&json!({"schema_version":2,"vocabulary":italian,"maps":maps})).unwrap();
    let sha256 = hex::encode(Sha256::digest(&data));
    let manifest = serde_json::to_vec(&json!({"schema_version":2,"version":&sha256[..16],"sha256":sha256,
        "size":data.len(),"map_count":maps.as_array().unwrap().len(),"bundle":"catalog-v2.json"})).unwrap();
    let english = serde_json::to_vec(&english).unwrap();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.server_addr());
    // The format 1 assets answer 404: only format 2 may be used.
    let release = serde_json::to_vec(&json!({"tag_name":"v2026.12.17","html_url":"https://github.com/somotechsrl/Modbus-Maps/releases/v2026.12.17",
        "published_at":"2026-12-17T10:00:00Z","assets":[{"name":"manifest.json","browser_download_url":format!("{base}/missing")},
        {"name":"catalog.json","browser_download_url":format!("{base}/missing")},
        {"name":"manifest-v2.json","browser_download_url":format!("{base}/assets/1")},
        {"name":"catalog-v2.json","browser_download_url":format!("{base}/assets/2")},
        {"name":"fields_en.json","browser_download_url":format!("{base}/assets/3")}]})).unwrap();
    thread::spawn(move || {
        for request in server.incoming_requests() {
            assert!(!request.headers().iter().any(|header| header.field.equiv("Authorization")), "no credentials are sent");
            let body = match request.url() {
                "/releases/latest" => Some(release.clone()),
                "/assets/1" => Some(manifest.clone()),
                "/assets/2" => Some(data.clone()),
                "/assets/3" => Some(english.clone()),
                _ => None,
            };
            let _ = match body {
                Some(body) => request.respond(tiny_http::Response::from_data(body)),
                None => request.respond(tiny_http::Response::empty(404)),
            };
        }
    });
    base
}

#[test]
fn format_two_maps_read_every_function_and_explain_fields() {
    let map = json!({"name":"acme-m1","directory":"acme/m1","family":"acme","firm":"Acme","model":"M1","description":"Prova","status":"active",
        "source":"Acme M1","reads":[{"function":3,"registers":"100:2"},{"function":1,"registers":"0:4"}],
        "decoder":{"kind":"meter","model":"M1","fields":[
            {"name":"power_active","function":3,"regs":[100,101],"type":"ulong","factor":1,"unit":"W"},
            {"name":"digital_output_1","function":1,"regs":[0],"type":"bool","factor":1,"unit":null}]},
        "writes":[{"name":"reset_energy","function":6,"regs":[200],"type":"unsigned","factor":1,"unit":null,"description":"Azzera"}]});
    let english = json!({"schema_version":1,"language":"en","description":"v","rules":[],
        "fields":[{"name":"power_active","unit":"W","class":"Power","description":"Active power"}],
        "patterns":[{"name":"digital_output_{n}","unit":null,"class":"Inputs and outputs","description":"Digital output n"}],
        "writes":[],"write_patterns":[]});
    let base = github_v2(json!([map]), english);
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start_in(folder.path(), &[("FIELDBUS_MAPS_REPOSITORY", &base), ("FIELDBUS_RELEASES_REPOSITORY", "http://127.0.0.1:9")]);
    let (code, check) = server.api("/api/maps/check", Some(json!({})));
    assert_eq!(code, 200, "{check}");
    assert_eq!((check["remote"]["maps"].as_u64(), check["remote"]["writes"].as_u64(), check["remote"]["vocabulary"].as_u64()), (Some(1), Some(1), Some(2)));
    assert_eq!(server.api("/api/maps/import", Some(json!({"version":check["remote"]["version"]}))).0, 200);
    let (_, catalog) = server.api("/api/catalog", None);
    let entry = catalog["drivers"].as_array().unwrap().iter().find(|item| item["name"] == "acme-m1").unwrap().clone();
    assert_eq!(entry["modbus"]["reads"].as_array().unwrap().len(), 2);
    assert!(entry.get("writes").is_none() && entry["modbus"].get("writes").is_none(), "writes are never offered");
    assert_eq!(catalog["vocabulary"][0]["texts"]["en"]["description"], "Active power");

    // The form shows the first read; the test reads both functions on one connection.
    let (port, device) = tcp_device(false);
    let (status, started) = server.api("/api/start", Some(json!({"driver":"acme-m1","transport":"tcp","host":"127.0.0.1",
        "port":port,"units":"7","function":3,"registers":"100:2","budget_s":5})));
    assert_eq!(status, 200, "{started}");
    let state = server.wait();
    assert_eq!(state["state"], "done", "{state}");
    let frames = device.join().unwrap();
    let requests: Vec<_> = frames.iter().map(|frame| (frame[7], u16::from_be_bytes([frame[8], frame[9]]), u16::from_be_bytes([frame[10], frame[11]]))).collect();
    assert_eq!(requests, [(3, 100, 2), (1, 0, 4)]);
    let result = state["events"].as_array().unwrap().iter().find(|event| event["kind"] == "result").unwrap().clone();
    let value = |field: &str| result["values"].as_array().unwrap().iter().find(|row| row["field"] == field).map(|row| row["value"].clone());
    assert_eq!((value("power_active"), value("digital_output_1")), (Some(json!(100u64 << 16 | 101)), Some(json!(true))), "{result}");

    // A different function in the form is a custom single read.
    let (port, device) = tcp_device(false);
    let (status, _) = server.api("/api/start", Some(json!({"driver":"acme-m1","transport":"tcp","host":"127.0.0.1",
        "port":port,"units":"7","function":4,"registers":"0:2","budget_s":5})));
    assert_eq!(status, 200);
    server.wait();
    assert_eq!(device.join().unwrap().len(), 1);
}

#[test]
fn missing_releases_are_reported() {
    let folder = tempfile::tempdir().unwrap();
    let empty = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", empty.server_addr());
    thread::spawn(move || for request in empty.incoming_requests() {
        let _ = request.respond(tiny_http::Response::empty(404));
    });
    let server = Server::start_in(folder.path(), &[("FIELDBUS_MAPS_REPOSITORY", &base)]);
    let (code, error) = server.api("/api/maps/check", Some(json!({})));
    assert_eq!(code, 400);
    assert_eq!(error["error"], "Nessuna release pubblicata su GitHub");
}

#[test]
fn manual_is_served_only_when_installed() {
    let server = Server::start();
    let (status, body) = server.request("GET", "/manuale", None, &[]);
    assert_eq!(status, 404, "the development build has no installed manual");
    assert!(String::from_utf8_lossy(&body).contains("Manuale non installato"));
}

#[test]
fn messages_follow_the_requested_language() {
    let server = Server::start();
    let (status, body) = server.request("GET", "/i18n.json", None, &[]);
    assert_eq!(status, 200, "the catalogs load before the session");
    let catalogs: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(catalogs["source"], "it");
    let codes: Vec<&str> = catalogs["languages"].as_array().unwrap().iter().map(|language| language["code"].as_str().unwrap()).collect();
    assert_eq!(codes[0], "it");
    assert!(codes.contains(&"en"));
    assert_eq!(catalogs["messages"]["en"]["Avvia test"], "Start test");
    let (_, body) = server.request("GET", "/manuale?lang=en", None, &[]);
    assert!(String::from_utf8_lossy(&body).contains("Manual not installed"));
    let (_, body) = server.request("GET", "/api/catalog", None, &[("X-Toolkit-Lang", "en")]);
    assert!(String::from_utf8_lossy(&body).contains("Invalid local session"));
    let english = [("X-Toolkit-Token", server.token.as_str()), ("X-Toolkit-Lang", "en")];
    let (status, body) = server.request("POST", "/api/save", Some(&json!({"name":"X","config":{"driver":"nessuno"}})), &english);
    assert_eq!(status, 400);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"], "Driver not available");
    let unknown = [("X-Toolkit-Token", server.token.as_str()), ("X-Toolkit-Lang", "zz")];
    let (_, body) = server.request("POST", "/api/save", Some(&json!({"name":"X","config":{"driver":"nessuno"}})), &unknown);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"], "Driver non disponibile", "unknown languages fall back to Italian");
}

#[test]
fn english_export_translates_headers_units_and_errors() {
    let server = Server::start();
    let (port, device) = tcp_device(false);
    let (status, started) = server.api("/api/start", Some(json!({"driver":"modbus-generic","transport":"tcp","host":"127.0.0.1",
        "port":port,"units":"5","registers":"10:3","budget_s":5})));
    assert_eq!(status, 200, "{started}");
    assert_eq!(server.wait()["state"], "done");
    device.join().unwrap();
    let (_, csv) = server.request("GET", "/api/export", None, &[("X-Toolkit-Token", &server.token), ("X-Toolkit-Lang", "en")]);
    let csv = String::from_utf8(csv).unwrap();
    assert!(csv.starts_with("\u{feff}Address,Field,Value,Unit,Error"), "{csv}");
    assert!(csv.contains(",register,"), "{csv}");
    let (_, state) = server.request("GET", "/api/state?cursor=0", None, &[("X-Toolkit-Token", &server.token), ("X-Toolkit-Lang", "en")]);
    let state: serde_json::Value = serde_json::from_slice(&state).unwrap();
    assert_eq!(state["message"], "Test completed; port released", "{state}");
}
