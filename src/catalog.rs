//! Driver catalog: the embedded copy of the shared catalog, optionally updated at
//! runtime with a Modbus map bundle from the releases of the public GitHub
//! repository Modbus-Maps, downloaded without credentials.
//!
//! The bundle has the format distributed to the dataloggers (`export_modbus_bundle`):
//! `manifest.json` `{schema_version, version, sha256, size, map_count}` and
//! `catalog.json` `{schema_version, maps:[{name, directory, family, firm, model,
//! description, modbus, status}]}`.  Maps are merged with the embedded drivers as
//! the NoWireOS runtimes do: a remote map replaces the `modbus` keys of the
//! embedded driver with the same name, remote-only maps are added, embedded Modbus
//! maps missing from the bundle are dropped unless a saved profile uses them.
//! Proprietary protocols always come from the embedded catalog.
//!
//! One map, one definition: former names of a map are its `aliases`.  The bundle
//! still carries a compatibility entry per alias (`alias_of`, an identical copy for
//! consumers that do not resolve aliases); they are verified and folded into the
//! canonical map, and every lookup by name goes through [`find`].
use crate::VERSION;
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env,
    io::Read,
    sync::{Arc, LazyLock, RwLock},
    time::Duration,
};

/// Public repository of the Modbus maps (releases with manifest.json and catalog.json).
pub const REPOSITORY_NAME: &str = "somotechsrl/Modbus-Maps";
const REPOSITORY: &str = "https://api.github.com/repos/somotechsrl/Modbus-Maps";
const MAX_BUNDLE: u64 = 8 << 20;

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
        info: json!({"source":"embedded","version":VERSION,"tag":null,"imported_at":null,"maps":maps}) }
}

/// Former names of a map.
pub fn aliases(map: &Value) -> impl Iterator<Item = &str> {
    map["aliases"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// The entry of a name: the map with that name, or the map that has it as alias.
pub fn find<'a>(drivers: &'a [Value], name: &str) -> Option<&'a Value> {
    drivers.iter().find(|item| item["name"] == name)
        .or_else(|| drivers.iter().find(|item| aliases(item).any(|alias| alias == name)))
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
            for key in ["directory", "family", "firm", "model", "description", "check", "aliases"] {
                if !map[key].is_null() {
                    entry[key] = map[key].clone();
                }
            }
            for (key, value) in map["modbus"].as_object().into_iter().flatten() {
                entry["modbus"][key] = value.clone();
            }
            drivers.push(entry);
        } else if find(remote, name).is_some() {
            // A former name of a remote map: resolved to it, not kept as a duplicate.
        } else if configured.iter().any(|configured| configured == name) {
            let mut entry = item.clone();
            entry["status"] = json!("orphaned");
            drivers.push(entry);
        }
    }
    for map in remote.iter().filter(|map| !EMBEDDED.iter().any(|item| item["name"] == map["name"])) {
        let mut entry = json!({"name":map["name"],"directory":map["directory"],"family":map["family"],
            "firm":map["firm"],"model":map["model"],"description":map["description"],"check":map["check"],"aliases":map["aliases"],"protocol":"Modbus",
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

/// Differences between the active maps and a bundle: one row per changed map; an
/// active map that became an alias names its canonical map (`target`).
pub fn compare(active: &[Value], remote: &[Value]) -> Vec<Value> {
    let label = |map: &Value, change: &str| json!({"name":map["name"],"firm":map["firm"],"model":map["model"],"change":change});
    let mut changes = Vec::new();
    for map in remote {
        match active.iter().find(|item| item["name"] == map["name"]) {
            None => changes.push(label(map, "added")),
            Some(item) if ["firm", "model", "description", "check", "aliases"].iter().any(|key| !map[key].is_null() && item[key] != map[key])
                || map["modbus"].as_object().into_iter().flatten().any(|(key, value)| !same(key, &item["modbus"][key], value)) =>
                changes.push(label(map, "changed")),
            Some(_) => (),
        }
    }
    for item in active.iter().filter(|item| !remote.iter().any(|map| map["name"] == item["name"])) {
        match find(remote, item["name"].as_str().unwrap_or_default()) {
            Some(map) => changes.push({ let mut row = label(item, "alias"); row["target"] = map["name"].clone(); row }),
            None => changes.push(label(item, "removed")),
        }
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

/// Map names and aliases: lowercase letters, digits and dashes.
fn map_name(value: &Value) -> Option<&str> {
    text(value, 64).filter(|name| !name.is_empty()
        && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'))
}

/// Compatibility entry of an alias: the canonical map under the former name.
fn same_definition(entry: &Value, map: &Value) -> bool {
    let strip = |value: &Value| {
        let mut value = value.clone();
        for key in ["name", "directory", "aliases", ALIAS_OF] {
            value.as_object_mut().map(|object| object.remove(key));
        }
        value
    };
    strip(entry) == strip(map)
}

const ALIAS_OF: &str = "alias_of";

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
    let (mut maps, mut extensions, mut compatibility, mut names) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for map in all {
        let name = map_name(&map["name"]).context("Nome mappa non valido")?;
        ensure!(!names.contains(&name), "Mappa duplicata: {name}");
        names.push(name);
        if !map[ALIAS_OF].is_null() {
            compatibility.push(map);
            continue;
        }
        if let Some(aliases) = map.get("aliases") {
            let aliases = aliases.as_array().filter(|aliases| !aliases.is_empty() && aliases.len() <= 64)
                .context(format!("Mappa {name}: alias non validi"))?;
            for (index, alias) in aliases.iter().enumerate() {
                ensure!(map_name(alias).is_some_and(|alias| alias != name) && !aliases[..index].contains(alias),
                    "Mappa {name}: alias non validi");
            }
        }
        if extension(map) {
            extensions.push(map);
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
    // Aliases: unique names, never the name of a map; each compatibility entry is an
    // identical copy of the map that declares it, and is folded into that map.
    let canonical: Vec<&Value> = maps.iter().chain(extensions.iter().copied()).collect();
    let mut owners: Vec<&str> = Vec::new();
    for map in &canonical {
        for alias in aliases(map) {
            ensure!(!canonical.iter().any(|item| item["name"] == alias) && !owners.contains(&alias),
                "Alias {alias} già usato da un'altra mappa");
            owners.push(alias);
        }
    }
    for entry in compatibility {
        let name = entry["name"].as_str().unwrap_or_default();
        let map = map_name(&entry[ALIAS_OF]).and_then(|target| canonical.iter().find(|map| map["name"] == target))
            .filter(|map| aliases(map).any(|alias| alias == name))
            .with_context(|| format!("Alias {name}: mappa canonica non valida"))?;
        ensure!(same_definition(entry, map), "Alias {name}: definizione diversa da {target}",
            target = map["name"].as_str().unwrap_or_default());
    }
    let extensions = extensions.iter().filter_map(|map| map["name"].as_str().map(str::to_owned)).collect();
    // Quick-check links name another map of the same bundle, without chains.
    for map in &maps {
        if map["check"].is_null() {
            continue;
        }
        let name = map["name"].as_str().unwrap_or_default();
        let target = text(&map["check"], 64).and_then(|check| maps.iter().find(|item| item["name"] == check && item["name"] != map["name"]));
        ensure!(target.is_some_and(|target| target["check"].is_null()), "Mappa {name}: mappa di check rapido non valida");
    }
    Ok((version.to_string(), sha256, maps, extensions))
}

/// API address of the Modbus-Maps repository (overridable for tests).
pub fn repository() -> String {
    env::var("FIELDBUS_MAPS_REPOSITORY").unwrap_or_else(|_| REPOSITORY.into())
}

/// Anonymous client for the public GitHub repositories (no credentials are ever sent).
pub fn github(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(timeout).user_agent(&format!("Fieldbus-Toolkit/{VERSION}")).build()
}

fn get(agent: &ureq::Agent, url: &str, accept: &str) -> Result<ureq::Response, ureq::Error> {
    agent.get(url).set("Accept", accept).set("X-GitHub-Api-Version", "2022-11-28").call()
}

/// The latest release of a public repository, given by its API address.
pub fn latest_release(agent: &ureq::Agent, repository: &str) -> Result<Value> {
    match get(agent, &format!("{repository}/releases/latest"), "application/vnd.github+json") {
        Ok(response) => serde_json::from_reader(response.into_reader().take(MAX_BUNDLE)).context("Risposta GitHub non leggibile"),
        Err(ureq::Error::Status(404, _)) => bail!("Nessuna release pubblicata su GitHub"),
        Err(ureq::Error::Status(403 | 429, _)) => bail!("GitHub ha limitato temporaneamente le richieste: riprovare più tardi"),
        Err(ureq::Error::Status(status, _)) => bail!("GitHub ha risposto con lo stato {status}"),
        Err(error) => bail!("GitHub non raggiungibile: {}", error.kind()),
    }
}

/// Text of a release field, as shown to the user.
pub fn release_text<'a>(release: &'a Value, key: &str) -> &'a str {
    text(&release[key], if key == "tag_name" { 120 } else { 500 }).unwrap_or_default()
}

/// Download and verify the latest release (explicit user action only).
pub fn fetch() -> Result<Bundle> {
    let agent = github(Duration::from_secs(30));
    let release = latest_release(&agent, &repository())?;
    let asset = |name: &str| -> Result<Vec<u8>> {
        let url = release["assets"].as_array().into_iter().flatten().find(|asset| asset["name"] == name)
            .and_then(|asset| asset["browser_download_url"].as_str())
            .with_context(|| format!("Release senza {name}"))?;
        let mut data = Vec::new();
        get(&agent, url, "application/octet-stream").map_err(|error| anyhow::anyhow!("Download {name}: {}", error.kind()))?
            .into_reader().take(MAX_BUNDLE + 1).read_to_end(&mut data)?;
        ensure!((data.len() as u64) <= MAX_BUNDLE, "{name} troppo grande");
        Ok(data)
    };
    let manifest: Value = serde_json::from_slice(&asset("manifest.json")?).context("Manifest non leggibile")?;
    let (version, sha256, maps, extensions) = verify(&manifest, &asset("catalog.json")?)?;
    Ok(Bundle { version, sha256, maps, extensions,
        tag: release_text(&release, "tag_name").into(), url: release_text(&release, "html_url").into(),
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
    fn quick_check_links_stay_inside_the_bundle() {
        let linked = |check: &str| { let mut full = map("contrel-emm", "4096:2"); full["check"] = json!(check); full };
        let (manifest, data) = bundle(vec![linked("contrel-emm-check"), map("contrel-emm-check", "4096:2")]);
        let (_, _, maps, _) = verify(&manifest, &data).unwrap();
        let catalog = merge(&maps, &[], json!({}));
        let emm = catalog.drivers.iter().find(|item| item["name"] == "contrel-emm").unwrap();
        assert_eq!(emm["check"], "contrel-emm-check");
        let mut chained = map("contrel-emm-check", "4096:2");
        chained["check"] = json!("contrel-emm");
        for maps in [vec![linked("missing")], vec![linked("contrel-emm")], vec![linked("contrel-emm-check"), chained],
                     vec![linked("Bad Name"), map("contrel-emm-check", "4096:2")]] {
            let (manifest, data) = bundle(maps.clone());
            assert!(verify(&manifest, &data).is_err(), "{maps:?}");
        }
    }

    #[test]
    fn aliases_are_folded_into_one_definition() {
        let mut canonical = map("contrel-ema-n", "4096:2");
        canonical["aliases"] = json!(["contrel-ema", "eteco-ema"]);
        // Compatibility entry as published by Modbus-Maps: the same definition under the former name.
        let compatibility = |name: &str| {
            let mut entry = canonical.clone();
            entry.as_object_mut().unwrap().remove("aliases");
            entry["name"] = json!(name);
            entry["directory"] = json!(format!("contrel/{name}"));
            entry["alias_of"] = json!("contrel-ema-n");
            entry
        };
        let (manifest, data) = bundle(vec![compatibility("contrel-ema"), canonical.clone(), compatibility("eteco-ema")]);
        let (_, _, remote, _) = verify(&manifest, &data).unwrap();
        assert_eq!(remote, [canonical.clone()], "one map, one definition");
        // Embedded maps that became aliases are neither duplicated nor orphaned, even if configured.
        let catalog = merge(&remote, &["contrel-ema".into()], json!({}));
        assert!(!catalog.drivers.iter().any(|item| item["name"] == "contrel-ema" || item["name"] == "eteco-ema"));
        for name in ["contrel-ema-n", "contrel-ema", "eteco-ema"] {
            assert_eq!(find(&catalog.drivers, name).unwrap()["name"], "contrel-ema-n", "{name}");
        }
        assert!(find(&catalog.drivers, "contrel-missing").is_none());
        let changes = compare(&maps(&embedded()), &remote);
        let row = changes.iter().find(|row| row["name"] == "contrel-ema").unwrap();
        assert_eq!((row["change"].as_str(), row["target"].as_str()), (Some("alias"), Some("contrel-ema-n")));
        assert!(compare(&maps(&catalog), &remote).is_empty());
        let mut different = compatibility("contrel-ema");
        different["modbus"]["registers"] = json!("4096:4");
        let mut repeated = canonical.clone();
        repeated["aliases"] = json!(["contrel-ema", "contrel-ema"]);
        let mut own = canonical.clone();
        own["aliases"] = json!(["contrel-ema-n"]);
        let mut shared = map("contrel-ems-new", "1");
        shared["aliases"] = json!(["eteco-ema"]);
        let mut unknown = compatibility("contrel-ema");
        unknown["alias_of"] = json!("contrel-missing");
        for maps in [vec![canonical.clone(), different], vec![canonical.clone(), compatibility("undeclared")],
                     vec![canonical.clone(), unknown], vec![repeated], vec![own], vec![canonical.clone(), shared],
                     vec![canonical.clone(), map("eteco-ema", "1")]] {
            let (manifest, data) = bundle(maps.clone());
            assert!(verify(&manifest, &data).is_err(), "{maps:?}");
        }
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
