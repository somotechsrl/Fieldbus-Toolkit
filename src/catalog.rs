//! Driver catalog: the embedded copy of the shared catalog, optionally updated at
//! runtime with a Modbus map bundle released in the private GitHub repository
//! Modbus-Maps, read with a read-only access key kept outside the program.
//!
//! The bundle has the format distributed to the dataloggers (`export_modbus_bundle`):
//! `manifest.json` `{schema_version, version, sha256, size, map_count}` and
//! `catalog.json` `{schema_version, maps:[{name, directory, family, firm, model,
//! description, modbus, status}]}`.  Maps are merged with the embedded drivers as
//! the NoWireOS runtimes do: a remote map replaces the `modbus` keys of the
//! embedded driver with the same name, remote-only maps are added, embedded Modbus
//! maps missing from the bundle are dropped unless a saved profile uses them.
//! Proprietary protocols always come from the embedded catalog.
use crate::VERSION;
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Read,
    path::Path,
    sync::{Arc, LazyLock, RwLock},
    time::Duration,
};

/// Private repository of the Modbus maps (releases with manifest.json and catalog.json).
pub const REPOSITORY_NAME: &str = "somotechsrl/Modbus-Maps";
const REPOSITORY: &str = "https://api.github.com/repos/somotechsrl/Modbus-Maps";
const MAX_BUNDLE: u64 = 8 << 20;
/// Environment variable that overrides the key file (e.g. for managed installations).
pub const KEY_VARIABLE: &str = "FIELDBUS_MAPS_KEY";

pub struct Catalog {
    pub drivers: Vec<Value>,
    /// Origin of the Modbus maps: `{source, version, tag, imported_at, maps}`.
    pub info: Value,
}

static EMBEDDED: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let source: Value = serde_json::from_str(include_str!("../fieldbus_toolkit/catalog.json"))
        .expect("catalogo incluso");
    let generic = json!({"name":"modbus-generic","firm":"Generico","model":"Registri / bit",
        "protocol":"Modbus","kind":"modbus","modbus":{"function":3,"registers":"0:10"}});
    std::iter::once(generic).chain(source["drivers"].as_array().unwrap().iter().filter(|item| {
        (modbus_map(item) && !extension(item))
            || matches!(item["legacy"]["protocol"].as_str(), Some("aurora" | "refusol" | "smanet" | "smadata"))
    }).cloned()).collect()
});

static ACTIVE: LazyLock<RwLock<Arc<Catalog>>> = LazyLock::new(|| RwLock::new(Arc::new(embedded())));

/// An executable Modbus map of the catalog (not the generic configuration).
fn modbus_map(item: &Value) -> bool {
    item["kind"] == "modbus" && item["executable"] == true && item["modbus"].is_object()
}

/// A map that needs engine code (a decoder layout) rather than data only.
pub fn extension(item: &Value) -> bool {
    !item["modbus"]["decoder"]["layout"].is_null()
}

pub fn embedded() -> Catalog {
    let maps = EMBEDDED.iter().filter(|item| modbus_map(item)).count();
    Catalog { drivers: EMBEDDED.clone(),
        info: json!({"source":"embedded","version":format!("incorporato {VERSION}"),"tag":null,"imported_at":null,"maps":maps}) }
}

pub fn current() -> Arc<Catalog> {
    ACTIVE.read().unwrap_or_else(|poison| poison.into_inner()).clone()
}

pub fn install(catalog: Catalog) {
    *ACTIVE.write().unwrap_or_else(|poison| poison.into_inner()) = Arc::new(catalog);
}

/// Worker side: the embedded catalog with the driver entry resolved by the server.
pub fn install_entry(entry: Value) {
    let mut catalog = embedded();
    catalog.drivers.retain(|item| item["name"] != entry["name"]);
    catalog.drivers.push(entry);
    install(catalog);
}

/// Embedded drivers with the remote maps applied (see the module documentation).
pub fn merge(remote: &[Value], configured: &[String], info: Value) -> Catalog {
    let mut drivers = Vec::new();
    for item in EMBEDDED.iter() {
        if !modbus_map(item) {
            drivers.push(item.clone());
            continue;
        }
        let name = item["name"].as_str().unwrap_or_default();
        if let Some(map) = remote.iter().find(|map| map["name"] == name) {
            let mut entry = item.clone();
            for key in ["directory", "family", "firm", "model", "description"] {
                if map[key].is_string() {
                    entry[key] = map[key].clone();
                }
            }
            for (key, value) in map["modbus"].as_object().into_iter().flatten() {
                entry["modbus"][key] = value.clone();
            }
            drivers.push(entry);
        } else if configured.iter().any(|configured| configured == name) {
            let mut entry = item.clone();
            entry["status"] = json!("orphaned");
            drivers.push(entry);
        }
    }
    for map in remote.iter().filter(|map| !EMBEDDED.iter().any(|item| item["name"] == map["name"])) {
        let mut entry = json!({"name":map["name"],"directory":map["directory"],"family":map["family"],
            "firm":map["firm"],"model":map["model"],"description":map["description"],"protocol":"Modbus",
            "kind":"modbus","executable":true,"modbus":map["modbus"]});
        entry.as_object_mut().unwrap().retain(|_, value| !value.is_null());
        drivers.push(entry);
    }
    Catalog { drivers, info }
}

/// The Modbus maps of a catalog in bundle form, for comparisons.
pub fn maps(catalog: &Catalog) -> Vec<Value> {
    catalog.drivers.iter().filter(|item| modbus_map(item) && item["name"] != "modbus-generic").cloned().collect()
}

/// Register expressions are equal when they read the same windows.
fn same(key: &str, left: &Value, right: &Value) -> bool {
    let windows = |value: &Value| value.as_str().and_then(|text| fieldbus_core::blocks(text, true).ok());
    left == right || (key == "registers" && windows(left).is_some() && windows(left) == windows(right))
}

/// Differences between the active maps and a bundle: one row per changed map.
pub fn compare(active: &[Value], remote: &[Value]) -> Vec<Value> {
    let label = |map: &Value, change: &str| json!({"name":map["name"],"firm":map["firm"],"model":map["model"],"change":change});
    let mut changes = Vec::new();
    for map in remote {
        match active.iter().find(|item| item["name"] == map["name"]) {
            None => changes.push(label(map, "added")),
            Some(item) if ["firm", "model", "description"].iter().any(|key| !map[key].is_null() && item[key] != map[key])
                || map["modbus"].as_object().into_iter().flatten().any(|(key, value)| !same(key, &item["modbus"][key], value)) =>
                changes.push(label(map, "changed")),
            Some(_) => (),
        }
    }
    for item in active.iter().filter(|item| !remote.iter().any(|map| map["name"] == item["name"])) {
        changes.push(label(item, "removed"));
    }
    changes.sort_by(|a, b| (a["firm"].as_str(), a["name"].as_str()).cmp(&(b["firm"].as_str(), b["name"].as_str())));
    changes
}

/// A downloaded and verified bundle.
pub struct Bundle {
    pub version: String,
    pub sha256: String,
    pub tag: String,
    pub url: String,
    pub published_at: String,
    pub maps: Vec<Value>,
    pub extensions: Vec<String>,
}

/// Keys the database stores: anything else would be lost, so it is refused.
fn known(value: &Value, keys: &[&str], name: &str) -> Result<()> {
    let object = value.as_object().with_context(|| format!("Mappa {name}: struttura non valida"))?;
    match object.keys().find(|key| !keys.contains(&key.as_str())) {
        Some(key) => bail!("Mappa {name}: chiave non supportata da questa versione: {key}"),
        None => Ok(()),
    }
}

fn text(value: &Value, limit: usize) -> Option<&str> {
    value.as_str().filter(|text| text.chars().count() <= limit && !text.chars().any(char::is_control))
}

/// Check a bundle against its manifest and the engine; extensions are left out.
pub fn verify(manifest: &Value, data: &[u8]) -> Result<(String, String, Vec<Value>, Vec<String>)> {
    ensure!(manifest["schema_version"] == 1, "Versione del manifest non supportata");
    let sha256 = hex::encode(Sha256::digest(data));
    ensure!(manifest["size"].as_u64() == Some(data.len() as u64), "Dimensione del pacchetto mappe diversa dal manifest");
    ensure!(manifest["sha256"].as_str() == Some(&sha256), "SHA-256 del pacchetto mappe diverso dal manifest");
    let version = text(&manifest["version"], 64).context("Versione del pacchetto mappe non valida")?;
    ensure!(sha256.starts_with(version) && version.len() >= 12, "Versione del pacchetto mappe non corrispondente allo SHA-256");
    let bundle: Value = serde_json::from_slice(data).context("Pacchetto mappe non leggibile")?;
    ensure!(bundle["schema_version"] == 1, "Versione del pacchetto mappe non supportata");
    let all = bundle["maps"].as_array().context("Pacchetto mappe senza mappe")?;
    ensure!(manifest["map_count"].as_u64() == Some(all.len() as u64), "Numero di mappe diverso dal manifest");
    let (mut maps, mut extensions) = (Vec::new(), Vec::new());
    for map in all {
        let name = text(&map["name"], 64).filter(|name| !name.is_empty()
            && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'))
            .context("Nome mappa non valido")?;
        ensure!(!maps.iter().any(|item: &Value| item["name"] == name) && !extensions.iter().any(|item| item == name),
            "Mappa duplicata: {name}");
        if extension(map) {
            extensions.push(name.to_string());
            continue;
        }
        for key in ["firm", "model"] {
            ensure!(text(&map[key], 120).is_some_and(|value| !value.is_empty()), "Mappa {name}: {key} non valido");
        }
        let modbus = &map["modbus"];
        known(modbus, &["function", "registers", "source", "extent", "decoder"], name)?;
        if !modbus["decoder"].is_null() {
            known(&modbus["decoder"], &["kind", "class_name", "model", "rated_power_w", "fields"], name)?;
            for key in ["kind", "class_name", "model"] {
                ensure!(modbus["decoder"][key].is_null() || text(&modbus["decoder"][key], 120).is_some(), "Mappa {name}: decoder non valido");
            }
            ensure!(modbus["decoder"]["rated_power_w"].is_null() || modbus["decoder"]["rated_power_w"].is_number(), "Mappa {name}: decoder non valido");
        }
        for key in ["directory", "family", "description", "status"] {
            ensure!(map[key].is_null() || text(&map[key], 500).is_some(), "Mappa {name}: {key} non valido");
        }
        ensure!(modbus["source"].is_null() || text(&modbus["source"], 500).is_some(), "Mappa {name}: source non valido");
        ensure!(modbus["function"].as_u64().is_some_and(|function| (1..=4).contains(&function)), "Mappa {name}: funzione non di lettura");
        fieldbus_core::blocks(modbus["registers"].as_str().unwrap_or_default(), true)
            .with_context(|| format!("Mappa {name}"))?;
        ensure!(modbus["extent"].is_null() || modbus["extent"] == "auto", "Mappa {name}: estensione area non supportata");
        if let Some(fields) = modbus["decoder"].get("fields") {
            for field in fields.as_array().context("Campi decoder non validi")? {
                known(field, &["name", "regs", "output", "type", "factor", "unit"], name)?;
                ensure!(field["output"].is_null() || text(&field["output"], 120).is_some(), "Mappa {name}: campo decoder non valido");
                ensure!(text(&field["name"], 120).is_some() && text(&field["type"], 32).is_some()
                    && field["factor"].is_number() && (field["unit"].is_null() || text(&field["unit"], 32).is_some())
                    && field["regs"].as_array().is_some_and(|regs| !regs.is_empty() && regs.len() <= 64
                        && regs.iter().all(|address| address.as_u64().is_some_and(|address| address <= 65535))),
                    "Mappa {name}: campo decoder non valido");
            }
        }
        maps.push(map.clone());
    }
    Ok((version.to_string(), sha256, maps, extensions))
}

fn repository() -> String {
    env::var("FIELDBUS_MAPS_REPOSITORY").unwrap_or_else(|_| REPOSITORY.into())
}

/// Read-only access key: the environment variable or the protected key file.
pub fn key(file: &Path) -> Option<(String, &'static str)> {
    let valid = |key: String| Some(key.trim().to_string()).filter(|key| valid_key(key));
    env::var(KEY_VARIABLE).ok().and_then(valid).map(|key| (key, "variabile"))
        .or_else(|| fs::read_to_string(file).ok().and_then(valid).map(|key| (key, "file")))
}

pub fn valid_key(key: &str) -> bool {
    (20..=255).contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Save (or remove, with an empty key) the access key; the file is readable by the user only.
pub fn save_key(file: &Path, key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        };
    }
    ensure!(valid_key(key), "Chiave di accesso non valida");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    use std::io::Write;
    options.open(file)?.write_all(key.as_bytes())?;
    Ok(())
}

/// Download and verify the latest release (explicit user action only).
pub fn fetch(key: &str) -> Result<Bundle> {
    // Authorization is never forwarded on redirects (asset downloads go to another host).
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30))
        .user_agent(&format!("Fieldbus-Toolkit/{VERSION}")).build();
    let authorization = format!("Bearer {key}");
    let get = |url: &str, accept: &str| agent.get(url).set("Accept", accept)
        .set("Authorization", &authorization).set("X-GitHub-Api-Version", "2022-11-28").call();
    let release: Value = match get(&format!("{}/releases/latest", repository()), "application/vnd.github+json") {
        Ok(response) => serde_json::from_reader(response.into_reader().take(MAX_BUNDLE)).context("Risposta GitHub non leggibile")?,
        Err(ureq::Error::Status(401, _)) => bail!("Chiave di accesso alle mappe Modbus non valida o scaduta"),
        Err(ureq::Error::Status(403 | 404, _)) =>
            bail!("Nessuna release di mappe Modbus accessibile: repository senza release o chiave senza accesso"),
        Err(ureq::Error::Status(status, _)) => bail!("GitHub ha risposto con lo stato {status}"),
        Err(error) => bail!("GitHub non raggiungibile: {}", error.kind()),
    };
    let asset = |name: &str| -> Result<Vec<u8>> {
        let url = release["assets"].as_array().into_iter().flatten().find(|asset| asset["name"] == name)
            .and_then(|asset| asset["url"].as_str())
            .with_context(|| format!("Release senza {name}"))?;
        let mut data = Vec::new();
        get(url, "application/octet-stream").map_err(|error| anyhow::anyhow!("Download {name}: {}", error.kind()))?
            .into_reader().take(MAX_BUNDLE + 1).read_to_end(&mut data)?;
        ensure!((data.len() as u64) <= MAX_BUNDLE, "{name} troppo grande");
        Ok(data)
    };
    let manifest: Value = serde_json::from_slice(&asset("manifest.json")?).context("Manifest non leggibile")?;
    let (version, sha256, maps, extensions) = verify(&manifest, &asset("catalog.json")?)?;
    Ok(Bundle { version, sha256, maps, extensions,
        tag: text(&release["tag_name"], 120).unwrap_or_default().into(),
        url: text(&release["html_url"], 500).unwrap_or_default().into(),
        published_at: text(&release["published_at"], 40).unwrap_or_default().into() })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn bundle(maps: Vec<Value>) -> (Value, Vec<u8>) {
        let data = serde_json::to_vec(&json!({"schema_version":1,"maps":maps})).unwrap();
        let sha256 = hex::encode(Sha256::digest(&data));
        (json!({"schema_version":1,"version":&sha256[..16],"sha256":sha256,"size":data.len(),"map_count":maps.len()}), data)
    }

    pub fn map(name: &str, registers: &str) -> Value {
        json!({"name":name,"directory":format!("contrel/{name}"),"family":"contrel","firm":"Contrel","model":name.to_uppercase(),
            "description":"Prova","status":"executable","modbus":{"function":3,"registers":registers,
            "decoder":{"kind":"meter","fields":[{"name":"v","regs":[4096,4097],"output":"Uac","type":"ulong","factor":0.001,"unit":"V"}]}}})
    }

    #[test]
    fn bundles_are_checked_against_manifest_and_engine() {
        let (manifest, data) = bundle(vec![map("contrel-new", "4096:2"), map("contrel-emm", "4096:78")]);
        let (version, _, maps, extensions) = verify(&manifest, &data).unwrap();
        assert_eq!((version.len(), maps.len(), extensions.len()), (16, 2, 0));
        let mut wrong = manifest.clone();
        wrong["sha256"] = json!("0".repeat(64));
        assert!(verify(&wrong, &data).is_err());
        let mut unknown = map("x", "1");
        unknown["modbus"]["word_order"] = json!("big");
        for bad in [map("Bad Name", "1"), map("x", "0:0"), unknown,
            json!({"name":"x","firm":"F","model":"M","modbus":{"function":6,"registers":"1"}})] {
            let (manifest, data) = bundle(vec![bad.clone()]);
            assert!(verify(&manifest, &data).is_err(), "{bad}");
        }
        let (manifest, data) = bundle(vec![map("a", "1"), map("a", "2")]);
        assert!(verify(&manifest, &data).unwrap_err().to_string().contains("duplicata"));
        let mut layout = map("higeco-gwc", "0:2000");
        layout["modbus"]["decoder"] = json!({"layout":{"type":"higeco-gwc"}});
        let (manifest, data) = bundle(vec![layout, map("b", "1")]);
        let (_, _, maps, extensions) = verify(&manifest, &data).unwrap();
        assert_eq!((maps.len(), extensions), (1, vec!["higeco-gwc".to_string()]));
    }

    #[test]
    fn access_keys_are_kept_in_a_private_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("maps.key");
        assert!(save_key(&file, "not a key").is_err());
        save_key(&file, &format!(" github_pat_{} ", "A1".repeat(20))).unwrap();
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        if env::var_os(KEY_VARIABLE).is_none() {
            assert_eq!(key(&file).unwrap(), (format!("github_pat_{}", "A1".repeat(20)), "file"));
        }
        save_key(&file, "").unwrap();
        save_key(&file, "").unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn remote_maps_are_merged_as_on_the_dataloggers() {
        let embedded_maps = maps(&embedded()).len();
        let remote = vec![map("contrel-emm", "4096:78"), map("contrel-new", "100:2")];
        let catalog = merge(&remote, &["contrel-ctt4".into()], json!({}));
        let emm = catalog.drivers.iter().find(|item| item["name"] == "contrel-emm").unwrap();
        assert_eq!(emm["modbus"]["registers"], "4096:78");
        assert_eq!(emm["protocol"], "Modbus");
        assert_eq!(catalog.drivers.iter().find(|item| item["name"] == "contrel-ctt4").unwrap()["status"], "orphaned");
        assert!(catalog.drivers.iter().any(|item| item["name"] == "contrel-new" && item["kind"] == "modbus"));
        assert!(!catalog.drivers.iter().any(|item| item["name"] == "contrel-ctt8"));
        for name in ["modbus-generic", "aurora-proprietary"] {
            assert!(catalog.drivers.iter().any(|item| item["name"] == name), "{name}");
        }
        let changes = compare(&maps(&embedded()), &remote);
        let count = |change: &str| changes.iter().filter(|row| row["change"] == change).count();
        assert_eq!((count("added"), count("changed"), count("removed")), (1, 1, embedded_maps - 1));
        assert!(compare(&maps(&catalog), &remote).iter().all(|row| row["change"] == "removed"));
    }
}
