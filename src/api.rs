use crate::{adapters, catalog::{self, Bundle}, config::Config, i18n, jobs::Jobs, store::Store, VERSION};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    process::{Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex},
    thread,
    time::Duration,
};
use subtle::ConstantTimeEq;
use tiny_http::{Header, Method, Request, Response, Server};

struct Body {
    status: u16,
    content: &'static str,
    bytes: Vec<u8>,
}

impl Body {
    fn text(content: &'static str, text: impl Into<Vec<u8>>) -> Self {
        Self { status: 200, content, bytes: text.into() }
    }

    fn json(value: Value) -> Self {
        Self::text("application/json", value.to_string())
    }

    fn error(status: u16, error: impl Into<String>) -> Self {
        Self { status, ..Self::json(json!({"error":error.into()})) }
    }

    /// Errors are written in Italian by the program and translated here, once.
    fn localized(mut self, lang: &str) -> Self {
        if self.status >= 400 && self.content == "application/json" {
            if let Ok(mut value) = serde_json::from_slice::<Value>(&self.bytes) {
                i18n::localize(lang, &mut value);
                self.bytes = value.to_string().into_bytes();
            }
        }
        self
    }

    fn send(self, request: Request) {
        let mut response = Response::from_data(self.bytes).with_status_code(self.status);
        for (key, value) in [
            ("Content-Type", format!("{}; charset=utf-8", self.content)),
            ("Cache-Control", "no-store".into()), ("X-Content-Type-Options", "nosniff".into()),
            ("X-Frame-Options", "DENY".into()), ("Referrer-Policy", "no-referrer".into()),
        ] {
            response.add_header(Header::from_bytes(key, value).expect("HTTP header"));
        }
        let _ = request.respond(response);
    }
}

pub fn serve(open_browser: bool, port: u16, store: Store) -> Result<()> {
    store.activate()?;
    let server = Arc::new(Server::http(("127.0.0.1", port)).map_err(|error| anyhow::anyhow!("{error}"))?);
    let mut token = [0; 32];
    getrandom::getrandom(&mut token).map_err(|error| anyhow::anyhow!("{error}"))?;
    let address = server.server_addr().to_string();
    let app = Arc::new(App { token: hex::encode(token), origin: format!("http://{address}"), address,
        jobs: Jobs::default(), store, checked: Mutex::new(None), closing: AtomicBool::new(false) });
    let url = format!("{}/#{}", app.origin, app.token);
    if open_browser {
        open_url(&url)?;
    } else {
        println!("READY {url}");
        io::stdout().flush()?;
    }
    while !app.closing.load(Ordering::Acquire) {
        if let Some(mut request) = server.recv_timeout(Duration::from_millis(100))? {
            let lang = language(&request);
            let body = app.handle(&mut request, lang).unwrap_or_else(|error| Body::error(400, format!("{error:#}")));
            body.localized(lang).send(request);
        }
    }
    app.jobs.stop();
    app.jobs.wait();
    Ok(())
}

/// The installed user manual (`Fieldbus-Toolkit-manual-<code>.html`) next to the
/// executable (Windows, ZIP) or in the package documentation folder (Linux): the
/// requested language, else the source language, else any installed manual.
fn manual(lang: &str) -> Body {
    let mut folders: Vec<std::path::PathBuf> = std::env::current_exe().ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf)).into_iter().collect();
    folders.push("/usr/share/doc/fieldbus-toolkit".into());
    manual_in(&folders, lang)
}

fn manual_in(folders: &[std::path::PathBuf], lang: &str) -> Body {
    const PREFIX: &str = "Fieldbus-Toolkit-manual-";
    let mut candidates: Vec<std::path::PathBuf> = [lang, i18n::SOURCE].iter()
        .flat_map(|code| folders.iter().map(move |folder| folder.join(format!("{PREFIX}{code}.html")))).collect();
    for folder in folders {
        let mut others: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().filter_map(|entry| entry.ok()).map(|entry| entry.path())
            .filter(|path| path.file_name().and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(".html"))).collect();
        others.sort();
        candidates.extend(others);
    }
    match candidates.iter().find_map(|path| std::fs::read(path).ok()) {
        Some(bytes) => Body::text("text/html", bytes),
        None => Body::error(404, "Manuale non installato"),
    }
}

/// The language of a request: `?lang=` (links), else `X-Toolkit-Lang` (API calls).
fn language(request: &Request) -> &'static str {
    let query = request.url().split_once('?').map_or("", |(_, query)| query);
    let requested = query.split('&').filter_map(|token| token.split_once('=')).find_map(|(name, value)| (name == "lang").then_some(value));
    i18n::code(requested.or_else(|| header(request, "X-Toolkit-Lang")))
}

fn open_url(url: &str) -> Result<()> {
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(unix)]
    let mut command = Command::new("xdg-open");
    let mut child = command.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

struct App {
    token: String,
    address: String,
    origin: String,
    store: Store,
    jobs: Jobs,
    /// Last bundle downloaded and verified by «Aggiorna DB Modbus», waiting for confirmation.
    checked: Mutex<Option<Bundle>>,
    closing: AtomicBool,
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    let mut values = request.headers().iter().filter(|header| header.field.equiv(name));
    match (values.next(), values.next()) {
        (Some(header), None) => Some(header.value.as_str()),
        _ => None,
    }
}

impl App {
    fn authorized(&self, request: &Request) -> bool {
        let origins = request.headers().iter().filter(|header| header.field.equiv("Origin"));
        header(request, "Host") == Some(&self.address)
            && header(request, "X-Toolkit-Token").is_some_and(|token| self.token.as_bytes().ct_eq(token.as_bytes()).into())
            && (origins.count() == 0 || header(request, "Origin") == Some(&self.origin))
    }

    fn handle(&self, request: &mut Request, lang: &str) -> Result<Body> {
        let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
        if request.method() == &Method::Get {
            match path {
                "/" => return Ok(Body::text("text/html", include_str!("../fieldbus_toolkit/web/index.html"))),
                "/app.js" => return Ok(Body::text("text/javascript", include_str!("../fieldbus_toolkit/web/app.js"))),
                "/style.css" => return Ok(Body::text("text/css", include_str!("../fieldbus_toolkit/web/style.css"))),
                "/studiorizzi-logo.png" => return Ok(Body::text("image/png", &include_bytes!("../fieldbus_toolkit/web/studiorizzi-logo.png")[..])),
                "/manuale" => return Ok(manual(lang)),
                "/i18n.json" => return Ok(Body::json(i18n::catalogs())),
                "/favicon.svg" => return Ok(Body::text("image/svg+xml", include_str!("../packaging/icon/fieldbus-toolkit.svg"))),
                _ => (),
            }
        }
        if !self.authorized(request) {
            return Ok(Body::error(403, "Sessione locale non valida"));
        }
        let parameter = |key| query.split('&').filter_map(|token| token.split_once('='))
            .find_map(|(name, value)| (name == key).then_some(value));
        if request.method() == &Method::Get {
            Ok(match path {
                "/api/catalog" => {
                    let catalog = catalog::current();
                    Body::json(json!({"drivers":catalog.drivers,"vocabulary":catalog.vocabulary,"version":VERSION,"maps":self.maps()}))
                }
                "/api/maps" => Body::json(self.maps()),
                "/api/updates" => Body::json(crate::updates::check(&catalog::current().info)),
                "/api/ports" => Body::json(json!({"ports":adapters::ports()?})),
                "/api/state" => {
                    let mut state = self.jobs.snapshot(parameter("cursor").unwrap_or("0").parse()?);
                    i18n::localize(lang, &mut state);
                    Body::json(state)
                }
                "/api/profiles" => Body::json(json!({"profiles":self.store.list()?})),
                "/api/profile" => {
                    // A profile saved on a former name opens on the canonical map.
                    let mut profile = self.store.get(parameter("id").context("Profilo non specificato")?.parse()?)?;
                    let catalog = catalog::current();
                    if let Some(entry) = profile["driver"].as_str().and_then(|name| catalog::find(&catalog.drivers, name)) {
                        profile["driver"] = entry["name"].clone();
                    }
                    Body::json(profile)
                }
                "/api/log" => Body::text("text/plain", self.jobs.events().into_iter()
                    .map(|mut event| { i18n::localize(lang, &mut event); event.to_string() }).collect::<Vec<_>>().join("\n")),
                "/api/export" => Body::text("text/csv", self.export(lang)?),
                _ => Body::error(404, "Percorso non trovato"),
            })
        } else if request.method() == &Method::Post {
            let path = path.to_owned();
            let size = request.body_length().filter(|size| (1..=65536).contains(size)).context("Dimensione richiesta non valida")?;
            if header(request, "Content-Type") != Some("application/json") {
                bail!("Formato richiesta non valido");
            }
            let mut body = Vec::with_capacity(size);
            request.as_reader().take(size as u64).read_to_end(&mut body)?;
            let data: Value = serde_json::from_slice(&body).context("Richiesta JSON non valida")?;
            if !data.is_object() {
                bail!("Richiesta JSON non valida");
            }
            Ok(match path.as_str() {
                "/api/start" => {
                    let config = Config::parse(&data, true)?;
                    adapters::verify(&config, true)?;
                    Body::json(json!({"job":self.jobs.start(config)?}))
                }
                "/api/stop" => {
                    self.jobs.stop();
                    Body::json(json!({"ok":true}))
                }
                "/api/save" => Body::json(json!({"id":self.store.save(data["name"].as_str().context("Nome profilo non valido")?, &data["config"])?})),
                "/api/delete" => {
                    let id = data["id"].as_i64().or_else(|| data["id"].as_str()?.parse().ok()).context("Profilo non valido")?;
                    self.store.delete(id)?;
                    Body::json(json!({"ok":true}))
                }
                "/api/maps/check" => {
                    let bundle = catalog::fetch()?;
                    let verified = &bundle.verified;
                    let changes = catalog::compare(&catalog::maps(&catalog::current()), &verified.maps);
                    let remote = json!({"version":verified.version,"tag":bundle.tag,"url":bundle.url,"published_at":bundle.published_at,
                        "maps":verified.maps.len(),"extensions":verified.extensions,"writes":verified.writes,"vocabulary":verified.vocabulary.len()});
                    *self.checked.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(bundle);
                    Body::json(json!({"maps":self.maps(),"remote":remote,"changes":changes}))
                }
                "/api/maps/import" => {
                    let mut checked = self.checked.lock().unwrap_or_else(|poison| poison.into_inner());
                    let bundle = checked.as_ref().filter(|bundle| data["version"] == bundle.verified.version.as_str())
                        .context("Verificare di nuovo le mappe su GitHub prima di importarle")?;
                    self.store.import(bundle)?;
                    *checked = None;
                    drop(checked);
                    self.store.activate()?;
                    Body::json(self.maps())
                }
                "/api/maps/embedded" => {
                    self.store.use_embedded()?;
                    self.store.activate()?;
                    Body::json(self.maps())
                }
                "/api/shutdown" => {
                    self.closing.store(true, Ordering::Release);
                    Body::json(json!({"ok":true}))
                }
                _ => Body::error(404, "Percorso non trovato"),
            })
        } else {
            Ok(Body::error(405, "Metodo non supportato"))
        }
    }

    /// Origin of the active Modbus maps.
    fn maps(&self) -> Value {
        let catalog = catalog::current();
        json!({"active":catalog.info,
            "repository":catalog::REPOSITORY_NAME,"embedded":catalog::maps(&catalog::embedded()).len()})
    }

    fn export(&self, lang: &str) -> Result<Vec<u8>> {
        let mut writer = csv::WriterBuilder::new().terminator(csv::Terminator::CRLF).from_writer(vec![0xef, 0xbb, 0xbf]);
        writer.write_record(["Indirizzo", "Campo", "Valore", "Unità", "Errore"].map(|title| i18n::text(lang, title).unwrap_or(title)))?;
        for mut event in self.jobs.events().into_iter().filter(|event| event["kind"] == "result") {
            i18n::localize(lang, &mut event);
            let default = vec![Value::Null];
            let values = event["values"].as_array().filter(|values| !values.is_empty()).unwrap_or(&default);
            for row in values {
                // Raw values carry the unit «registro» or «bit», words of the catalog.
                let unit = row["unit"].as_str().map(|unit| Value::from(i18n::text(lang, unit).unwrap_or(unit)));
                writer.write_record([&event["unit"], &row["field"], &row["value"], unit.as_ref().unwrap_or(&row["unit"]), &event["error"]].map(csv_cell))?;
            }
        }
        Ok(writer.into_inner()?)
    }
}

fn csv_cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) if text.trim_start_matches([' ', '\t', '\r', '\n']).starts_with(['=', '+', '-', '@']) => format!("'{text}"),
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_follows_the_language_with_fallbacks() {
        let folder = tempfile::tempdir().unwrap();
        let folders = [folder.path().to_path_buf()];
        let served = |lang| { let body = manual_in(&folders, lang).localized(lang); (body.status, String::from_utf8(body.bytes).unwrap()) };
        assert_eq!(served("en"), (404, r#"{"error":"Manual not installed"}"#.into()));
        assert_eq!(served("it"), (404, r#"{"error":"Manuale non installato"}"#.into()));
        std::fs::write(folder.path().join("Fieldbus-Toolkit-manual-xx.html"), "xx").unwrap();
        assert_eq!(served("en").1, "xx", "any installed manual");
        std::fs::write(folder.path().join("Fieldbus-Toolkit-manual-it.html"), "it").unwrap();
        assert_eq!(served("en").1, "it", "the source language first");
        std::fs::write(folder.path().join("Fieldbus-Toolkit-manual-en.html"), "en").unwrap();
        assert_eq!((served("en").1, served("it").1), ("en".into(), "it".into()));
    }

    #[test]
    fn csv_cells_cannot_start_formulas() {
        assert_eq!(csv_cell(&json!("=SUM(A1)")), "'=SUM(A1)");
        assert_eq!(csv_cell(&json!(" \t@x")), "' \t@x");
        assert_eq!(csv_cell(&json!("-3")), "'-3");
        assert_eq!(csv_cell(&json!(-3)), "-3");
        assert_eq!(csv_cell(&json!(12.5)), "12.5");
        assert_eq!(csv_cell(&Value::Null), "");
        assert_eq!(csv_cell(&json!("Pac")), "Pac");
    }
}
