//! Driver catalog: the Modbus maps of a format 2 bundle of the public GitHub
//! repository Modbus-Maps (embedded in the program from a release, see
//! `tools/refresh-modbus-maps.py`, or imported at runtime from the latest one,
//! downloaded without credentials) on the drivers of the shared NoWireOS catalog,
//! which supplies the generic configuration, the proprietary protocols and the
//! engine attributes of known maps (e.g. the SunSpec protocol).
//!
//! Only format 2 is used: `manifest-v2.json` (`{schema_version, version, sha256,
//! size, map_count}`) and `catalog-v2.json` (`reads`, `decoder`, `writes` and the
//! common field `vocabulary`), with the optional English vocabulary
//! `fields_en.json`.  The format 1 assets a release may still carry
//! (`manifest.json`, `catalog.json`) are ignored, and a release without format 2
//! is refused.  Maps are turned by [`normalize`] into one internal form, also used
//! for the embedded drivers: `modbus.reads` lists every read (one per function) and `modbus.function`,
//! `modbus.registers`, `modbus.extent` repeat the first one for the form.  Writes are
//! validated and dropped: the Toolkit only reads.
//!
//! A bundle is merged with the known drivers (the shared catalog with the embedded
//! bundle applied) as the NoWireOS runtimes do: a map replaces the `modbus` section
//! of the driver with the same name, new maps are added, known Modbus maps missing
//! from the bundle are dropped unless a saved profile uses them.  Proprietary
//! protocols always come from the shared catalog.
//!
//! One map, one definition: former names of a map are its `aliases`.  Compatibility
//! entries of an alias (`alias_of`, an identical copy) are verified and folded into
//! the canonical map, and every lookup by name goes through [`find`].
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

/// Public repository of the Modbus maps.
pub const REPOSITORY_NAME: &str = "somotechsrl/Modbus-Maps";
const REPOSITORY: &str = "https://api.github.com/repos/somotechsrl/Modbus-Maps";
const MAX_BUNDLE: u64 = 8 << 20;

pub struct Catalog {
    pub drivers: Vec<Value>,
    /// Origin of the Modbus maps: `{source, version, tag, imported_at, maps}`.
    pub info: Value,
    /// Common field names: `{name, pattern, unit, texts:{<language>:{class, description}}}`.
    pub vocabulary: Vec<Value>,
}

/// Drivers of the shared catalog: generic configuration, proprietary protocols and
/// the engine attributes of its Modbus maps.
static SHARED: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let source: Value = serde_json::from_str(include_str!("../fieldbus_toolkit/catalog.json"))
        .expect("catalogo incluso");
    let generic = json!({"name":"modbus-generic","firm":"Generico","model":"Registri / bit",
        "protocol":"Modbus","kind":"modbus","modbus":{"function":3,"registers":"0:10"}});
    std::iter::once(generic).chain(source["drivers"].as_array().unwrap().iter().filter(|item| {
        (modbus_map(item) && !extension(item))
            || matches!(item["legacy"]["protocol"].as_str(), Some("aurora" | "refusol" | "smanet" | "smadata"))
    }).map(|item| if modbus_map(item) { with_reads(item.clone()) } else { item.clone() })).collect()
});

/// The format 2 bundle embedded in the program, checked as an import.
pub static BUNDLED: LazyLock<Bundle> = LazyLock::new(|| {
    let manifest: Value = serde_json::from_slice(include_bytes!("../vendor/modbus-maps/manifest-v2.json")).expect("manifest incluso");
    let release: Value = serde_json::from_slice(include_bytes!("../vendor/modbus-maps/release.json")).expect("release inclusa");
    let verified = verify(&manifest, include_bytes!("../vendor/modbus-maps/catalog-v2.json"),
        Some(include_bytes!("../vendor/modbus-maps/fields_en.json"))).expect("mappe incluse");
    Bundle { verified, tag: release_text(&release, "tag").into(), url: release_text(&release, "html_url").into(),
        published_at: text(&release["published_at"], 40).unwrap_or_default().into() }
});

/// Every known driver: the shared catalog with the embedded bundle applied, its
/// maps missing from the bundle included (still used by saved profiles).
static KNOWN: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let remote = &BUNDLED.verified.maps;
    let mut drivers: Vec<Value> = SHARED.iter().map(|item| match remote.iter().find(|map| map["name"] == item["name"]) {
        Some(map) if modbus_map(item) => apply(item, map),
        _ => item.clone(),
    }).collect();
    drivers.extend(remote.iter().filter(|map| !SHARED.iter().any(|item| item["name"] == map["name"])).map(added));
    drivers
});

static ACTIVE: LazyLock<RwLock<Arc<Catalog>>> = LazyLock::new(|| RwLock::new(Arc::new(embedded())));

/// A known driver with the definition of a map (internal form).
fn apply(item: &Value, map: &Value) -> Value {
    let mut entry = item.clone();
    for key in ["directory", "family", "firm", "model", "description"] {
        if !map[key].is_null() {
            entry[key] = map[key].clone();
        }
    }
    let object = entry.as_object_mut().unwrap();
    for key in ["role", "check", "aliases"] {
        match &map[key] {
            Value::Null => object.remove(key),
            value => object.insert(key.into(), value.clone()),
        };
    }
    entry["modbus"] = map["modbus"].clone();
    entry
}

/// The driver of a map without a known driver.
fn added(map: &Value) -> Value {
    let mut entry = json!({"name":map["name"],"directory":map["directory"],"family":map["family"],
        "firm":map["firm"],"model":map["model"],"description":map["description"],"role":map["role"],"check":map["check"],"aliases":map["aliases"],"protocol":"Modbus",
        "kind":"modbus","executable":true,"modbus":map["modbus"]});
    entry.as_object_mut().unwrap().retain(|_, value| !value.is_null());
    entry
}

/// An executable Modbus map of the catalog (not the generic configuration).
fn modbus_map(item: &Value) -> bool {
    item["kind"] == "modbus" && item["executable"] == true && item["modbus"].is_object()
}

/// A map that needs engine code (a decoder layout) rather than data only.
pub fn extension(item: &Value) -> bool {
    !item["modbus"]["decoder"]["layout"].is_null() || !item["decoder"]["layout"].is_null()
}

/// Internal form of a single-read embedded driver (`modbus` section): `modbus.reads` added.
fn with_reads(mut item: Value) -> Value {
    let modbus = &item["modbus"];
    let mut read = json!({"function":modbus["function"],"registers":modbus["registers"],"extent":modbus["extent"]});
    read.as_object_mut().unwrap().retain(|_, value| !value.is_null());
    item["modbus"]["reads"] = json!([read]);
    item
}

/// Internal form of a format 2 map (`reads`, `decoder`, `writes` at the top level).
/// Returns the map and its number of writes, dropped.
pub fn normalize(map: &Value, name: &str) -> Result<(Value, usize)> {
    known(map, &["name", "directory", "family", "firm", "model", "description", "status", "role", "check", "aliases",
        "source", "reads", "decoder", "writes"], name)?;
    let reads = map["reads"].as_array().filter(|reads| !reads.is_empty() && reads.len() <= 4)
        .with_context(|| format!("Mappa {name}: letture non valide"))?;
    for read in reads {
        known(read, &["function", "registers", "extent"], name)?;
    }
    let writes = match &map["writes"] {
        Value::Null => 0,
        Value::Array(writes) if writes.iter().all(Value::is_object) => writes.len(),
        _ => bail!("Mappa {name}: scritture non valide"),
    };
    let mut entry = map.clone();
    let object = entry.as_object_mut().unwrap();
    for key in ["reads", "decoder", "source", "writes"] {
        object.remove(key);
    }
    let first = &reads[0];
    let mut modbus = json!({"function":first["function"],"registers":first["registers"],"extent":first["extent"],
        "source":map["source"],"decoder":map["decoder"],"reads":reads});
    modbus.as_object_mut().unwrap().retain(|_, value| !value.is_null());
    entry["modbus"] = modbus;
    Ok((entry, writes))
}

/// The embedded bundle; `configured` keeps the known maps used by saved profiles.
pub fn embedded_with(configured: &[String]) -> Catalog {
    let bundle = &*BUNDLED;
    let info = json!({"source":"embedded","version":bundle.verified.version,"tag":bundle.tag,"url":bundle.url,
        "published_at":bundle.published_at,"imported_at":null,"maps":bundle.verified.maps.len()});
    merge(&bundle.verified.maps, configured, info, bundle.verified.vocabulary.clone())
}

pub fn embedded() -> Catalog {
    embedded_with(&[])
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

/// Worker side: the shared drivers with the driver entry resolved by the server.
pub fn install_entry(entry: Value) {
    let mut catalog = Catalog { drivers: SHARED.clone(), info: Value::Null, vocabulary: Vec::new() };
    catalog.drivers.retain(|item| item["name"] != entry["name"]);
    catalog.drivers.push(entry);
    install(catalog);
}

/// Known drivers with the maps of a bundle (internal form) applied, see the module documentation.
pub fn merge(remote: &[Value], configured: &[String], info: Value, vocabulary: Vec<Value>) -> Catalog {
    let mut drivers = Vec::new();
    for item in KNOWN.iter() {
        if !modbus_map(item) {
            drivers.push(item.clone());
            continue;
        }
        let name = item["name"].as_str().unwrap_or_default();
        if let Some(map) = remote.iter().find(|map| map["name"] == name) {
            drivers.push(apply(item, map));
        } else if find(remote, name).is_some() {
            // A former name of a remote map: resolved to it, not kept as a duplicate.
        } else if configured.iter().any(|configured| configured == name) {
            let mut entry = item.clone();
            entry["status"] = json!("orphaned");
            drivers.push(entry);
        }
    }
    drivers.extend(remote.iter().filter(|map| !KNOWN.iter().any(|item| item["name"] == map["name"])).map(added));
    Catalog { drivers, info, vocabulary }
}

/// The Modbus maps of a catalog in internal form, for comparisons.
pub fn maps(catalog: &Catalog) -> Vec<Value> {
    catalog.drivers.iter().filter(|item| modbus_map(item) && item["name"] != "modbus-generic").cloned().collect()
}

/// Register expressions are equal when they read the same windows; so are lists of reads.
fn same(key: &str, left: &Value, right: &Value) -> bool {
    let windows = |value: &Value| value.as_str().and_then(|text| fieldbus_core::blocks(text, true).ok());
    let same_reads = |left: &Value, right: &Value| match (left.as_array(), right.as_array()) {
        (Some(left), Some(right)) => left.len() == right.len() && left.iter().zip(right).all(|(left, right)|
            left["function"] == right["function"] && left["extent"] == right["extent"]
                && same("registers", &left["registers"], &right["registers"])),
        _ => false,
    };
    left == right || (key == "registers" && windows(left).is_some() && windows(left) == windows(right))
        || (key == "reads" && same_reads(left, right))
}

/// Differences between the active maps and a bundle: one row per changed map; an
/// active map that became an alias names its canonical map (`target`).
pub fn compare(active: &[Value], remote: &[Value]) -> Vec<Value> {
    let label = |map: &Value, change: &str| json!({"name":map["name"],"firm":map["firm"],"model":map["model"],"change":change});
    let mut changes = Vec::new();
    for map in remote {
        match active.iter().find(|item| item["name"] == map["name"]) {
            None => changes.push(label(map, "added")),
            Some(item) if ["firm", "model", "description", "role", "check", "aliases"].iter().any(|key| !map[key].is_null() && item[key] != map[key])
                || map["modbus"].as_object().into_iter().flatten().any(|(key, value)| !same(key, &item["modbus"][key], value))
                || item["modbus"].as_object().into_iter().flatten().any(|(key, _)| map["modbus"][key].is_null()) =>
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

/// A verified bundle: maps in internal form, extensions left out, writes counted and dropped.
#[derive(Debug)]
pub struct Verified {
    pub version: String,
    pub sha256: String,
    pub maps: Vec<Value>,
    pub extensions: Vec<String>,
    pub vocabulary: Vec<Value>,
    pub writes: usize,
}

/// A downloaded and verified bundle.
pub struct Bundle {
    pub verified: Verified,
    pub tag: String,
    pub url: String,
    pub published_at: String,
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

/// Check a map in internal form against the engine.
fn check_map(map: &Value, name: &str) -> Result<()> {
    for key in ["firm", "model"] {
        ensure!(text(&map[key], 120).is_some_and(|value| !value.is_empty()), "Mappa {name}: {key} non valido");
    }
    for key in ["directory", "family", "description", "status"] {
        ensure!(map[key].is_null() || text(&map[key], 500).is_some(), "Mappa {name}: {key} non valido");
    }
    // Format 2 marks quick-check maps explicitly; the only role is "check".
    ensure!(map["role"].is_null() || map["role"] == "check", "Mappa {name}: role non valido");
    let modbus = &map["modbus"];
    ensure!(modbus["source"].is_null() || text(&modbus["source"], 500).is_some(), "Mappa {name}: source non valido");
    let reads = modbus["reads"].as_array().with_context(|| format!("Mappa {name}: letture non valide"))?;
    let mut functions = Vec::new();
    for read in reads {
        let function = read["function"].as_u64().filter(|function| (1..=4).contains(function))
            .with_context(|| format!("Mappa {name}: funzione non di lettura"))?;
        ensure!(!functions.contains(&function), "Mappa {name}: letture non valide");
        functions.push(function);
        fieldbus_core::blocks(read["registers"].as_str().unwrap_or_default(), true).with_context(|| format!("Mappa {name}"))?;
        ensure!(read["extent"].is_null() || read["extent"] == "auto", "Mappa {name}: estensione area non supportata");
    }
    let decoder = &modbus["decoder"];
    if decoder.is_null() {
        return Ok(());
    }
    known(decoder, &["kind", "class_name", "model", "rated_power_w", "fields"], name)?;
    for key in ["kind", "class_name", "model"] {
        ensure!(decoder[key].is_null() || text(&decoder[key], 120).is_some(), "Mappa {name}: decoder non valido");
    }
    ensure!(decoder["rated_power_w"].is_null() || decoder["rated_power_w"].is_number(), "Mappa {name}: decoder non valido");
    for field in decoder["fields"].as_array().into_iter().flatten() {
        known(field, &["name", "function", "regs", "output", "type", "factor", "unit"], name)?;
        ensure!(field["output"].is_null() || text(&field["output"], 120).is_some(), "Mappa {name}: campo decoder non valido");
        // With more reads every field names the function of its read.
        let function = field["function"].as_u64().or_else(|| (functions.len() == 1).then_some(functions[0]));
        ensure!(function.is_some_and(|function| functions.contains(&function)), "Mappa {name}: campo decoder non valido");
        ensure!(text(&field["name"], 120).is_some() && text(&field["type"], 32).is_some()
            && field["factor"].is_number() && (field["unit"].is_null() || text(&field["unit"], 32).is_some())
            && field["regs"].as_array().is_some_and(|regs| !regs.is_empty() && regs.len() <= 64
                && regs.iter().all(|address| address.as_u64().is_some_and(|address| address <= 65535))),
            "Mappa {name}: campo decoder non valido");
    }
    Ok(())
}

/// The field vocabulary of a format 2 bundle, with the texts of an aligned translation.
fn vocabulary(source: &Value, translation: Option<&Value>) -> Result<Vec<Value>> {
    let terms = |vocabulary: &Value| -> Option<Vec<(Value, bool)>> {
        let list = |key: &str, pattern: bool| vocabulary[key].as_array().map(|items| items.iter().map(|item| (item.clone(), pattern)).collect::<Vec<_>>());
        Some([list("fields", false)?, list("patterns", true)?].concat())
    };
    fn language(vocabulary: &Value) -> Option<&str> {
        text(&vocabulary["language"], 8).filter(|code| code.len() == 2 && code.bytes().all(|byte| byte.is_ascii_lowercase()))
    }
    let base = terms(source).context("Vocabolario dei campi non valido")?;
    let code = language(source).context("Vocabolario dei campi non valido")?;
    // A translation is used only if it lists the same names and units in the same order.
    let translated = translation.and_then(|other| Some((language(other)?, terms(other)?)))
        .filter(|(other, items)| *other != code && items.len() == base.len()
            && items.iter().zip(&base).all(|((item, _), (term, _))| item["name"] == term["name"] && item["unit"] == term["unit"]));
    let mut result = Vec::new();
    for (index, (term, pattern)) in base.iter().enumerate() {
        let valid = |item: &Value| item.as_object().is_some_and(|object| object.keys().all(|key| ["name", "unit", "class", "description"].contains(&key.as_str())))
            && text(&item["class"], 120).is_some() && text(&item["description"], 500).is_some();
        ensure!(valid(term) && text(&term["name"], 120).is_some_and(|name| !name.is_empty())
            && (term["unit"].is_null() || text(&term["unit"], 32).is_some()), "Vocabolario dei campi non valido");
        let mut texts = json!({code: {"class":term["class"],"description":term["description"]}});
        if let Some((other, items)) = &translated {
            let item = &items[index].0;
            if valid(item) {
                texts[*other] = json!({"class":item["class"],"description":item["description"]});
            }
        }
        result.push(json!({"name":term["name"],"pattern":pattern,"unit":term["unit"],"texts":texts}));
    }
    Ok(result)
}

/// Check a bundle against its manifest and the engine; extensions are left out.
/// `translation` is the optional second language of the vocabulary.
pub fn verify(manifest: &Value, data: &[u8], translation: Option<&[u8]>) -> Result<Verified> {
    ensure!(manifest["schema_version"].as_u64() == Some(2), "Versione del manifest non supportata: serve il formato 2");
    let sha256 = hex::encode(Sha256::digest(data));
    ensure!(manifest["size"].as_u64() == Some(data.len() as u64), "Dimensione del pacchetto mappe diversa dal manifest");
    ensure!(manifest["sha256"].as_str() == Some(&sha256), "SHA-256 del pacchetto mappe diverso dal manifest");
    let version = text(&manifest["version"], 64).context("Versione del pacchetto mappe non valida")?;
    ensure!(sha256.starts_with(version) && version.len() >= 12, "Versione del pacchetto mappe non corrispondente allo SHA-256");
    let bundle: Value = serde_json::from_slice(data).context("Pacchetto mappe non leggibile")?;
    ensure!(bundle["schema_version"].as_u64() == Some(2), "Versione del pacchetto mappe non supportata");
    let all = bundle["maps"].as_array().context("Pacchetto mappe senza mappe")?;
    ensure!(manifest["map_count"].as_u64() == Some(all.len() as u64), "Numero di mappe diverso dal manifest");
    let (mut maps, mut extensions, mut compatibility, mut names, mut writes) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), 0);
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
        let (entry, dropped) = normalize(map, name)?;
        check_map(&entry, name)?;
        writes += dropped;
        maps.push(entry);
    }
    // Aliases: unique names, never the name of a map; each compatibility entry is an
    // identical copy of the map that declares it, and is folded into that map.
    let mut owners: Vec<&str> = Vec::new();
    for map in all.iter().filter(|map| map[ALIAS_OF].is_null()) {
        for alias in aliases(map) {
            ensure!(!all.iter().any(|item| item["name"] == alias && item[ALIAS_OF].is_null()) && !owners.contains(&alias),
                "Alias {alias} già usato da un'altra mappa");
            owners.push(alias);
        }
    }
    for entry in compatibility {
        let name = entry["name"].as_str().unwrap_or_default();
        let map = map_name(&entry[ALIAS_OF]).and_then(|target| all.iter().find(|map| map["name"] == target && map[ALIAS_OF].is_null()))
            .filter(|map| aliases(map).any(|alias| alias == name))
            .with_context(|| format!("Alias {name}: mappa canonica non valida"))?;
        ensure!(same_definition(entry, map), "Alias {name}: definizione diversa da {target}",
            target = map["name"].as_str().unwrap_or_default());
    }
    let extensions = extensions.iter().filter_map(|map| map["name"].as_str().map(str::to_owned)).collect();
    // Quick-check links name another map of the same bundle, without chains;
    // the target carries role "check" and a map with a role has no link.
    for map in &maps {
        let name = map["name"].as_str().unwrap_or_default();
        if map["check"].is_null() {
            continue;
        }
        ensure!(map["role"].is_null(), "Mappa {name}: una mappa di check rapido non ha a sua volta un check");
        let target = text(&map["check"], 64).and_then(|check| maps.iter().find(|item| item["name"] == check && item["name"] != map["name"]));
        ensure!(target.is_some_and(|target| target["check"].is_null() && target["role"] == "check"),
            "Mappa {name}: mappa di check rapido non valida");
    }
    let translation = translation.and_then(|data| serde_json::from_slice::<Value>(data).ok());
    let vocabulary = vocabulary(&bundle["vocabulary"], translation.as_ref())?;
    Ok(Verified { version: version.to_string(), sha256, maps, extensions, vocabulary, writes })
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
    let present = |name: &str| release["assets"].as_array().into_iter().flatten().any(|asset| asset["name"] == name);
    // Format 2 only, with the optional English vocabulary; format 1 assets are ignored.
    ensure!(present("manifest-v2.json") && present("catalog-v2.json"), "Release senza mappe in formato 2");
    let translation = present("fields_en.json").then(|| asset("fields_en.json")).transpose()?;
    let manifest: Value = serde_json::from_slice(&asset("manifest-v2.json")?).context("Manifest non leggibile")?;
    let verified = verify(&manifest, &asset("catalog-v2.json")?, translation.as_deref())?;
    Ok(Bundle { verified, tag: release_text(&release, "tag_name").into(), url: release_text(&release, "html_url").into(),
        published_at: text(&release["published_at"], 40).unwrap_or_default().into() })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn bundle(maps: Vec<Value>) -> (Value, Vec<u8>) {
        bundle_v2_maps(&maps)
    }

    /// A format 2 map with one read.
    pub fn map(name: &str, registers: &str) -> Value {
        json!({"name":name,"directory":format!("contrel/{name}"),"family":"contrel","firm":"Contrel","model":name.to_uppercase(),
            "description":"Prova","status":"executable","reads":[{"function":3,"registers":registers}],
            "decoder":{"kind":"meter","fields":[{"name":"v","regs":[4096,4097],"output":"Uac","type":"ulong","factor":0.001,"unit":"V"}]}})
    }

    /// The internal form of a format 2 map.
    fn internal(map: &Value) -> Value {
        normalize(map, map["name"].as_str().unwrap()).unwrap().0
    }

    #[test]
    fn the_embedded_maps_are_the_bundled_format_two_release() {
        let bundle = &*BUNDLED;
        let release: Value = serde_json::from_slice(include_bytes!("../vendor/modbus-maps/release.json")).unwrap();
        assert_eq!((bundle.tag.as_str(), bundle.verified.version.as_str()), (release["tag"].as_str().unwrap(), release["version"].as_str().unwrap()));
        let catalog = embedded();
        assert_eq!((catalog.info["source"].as_str(), catalog.info["tag"].as_str()), (Some("embedded"), Some(bundle.tag.as_str())));
        assert!(!catalog.vocabulary.is_empty() && catalog.vocabulary.iter().any(|term| term["texts"].get("en").is_some()));
        // Every Modbus map comes from the bundle; nothing else is offered.
        assert!(compare(&maps(&catalog), &bundle.verified.maps).is_empty());
        assert_eq!(maps(&catalog).len(), bundle.verified.maps.len());
        // Engine attributes of the shared catalog stay with the bundled definition.
        let sunspec = find(&catalog.drivers, "sma-sunspec").unwrap();
        assert!(sunspec["protocol"].as_str().unwrap().starts_with("SunSpec"));
        assert_eq!(sunspec["modbus"], find(&bundle.verified.maps, "sma-sunspec").unwrap()["modbus"]);
        for name in ["modbus-generic", "aurora-proprietary"] {
            assert!(find(&catalog.drivers, name).is_some(), "{name}");
        }
        // A shared map missing from the bundle stays only for saved profiles.
        let old = SHARED.iter().filter(|item| modbus_map(item) && item["name"] != "modbus-generic")
            .find(|item| find(&bundle.verified.maps, item["name"].as_str().unwrap()).is_none()).unwrap()["name"].as_str().unwrap().to_owned();
        assert!(find(&catalog.drivers, &old).is_none());
        assert_eq!(find(&embedded_with(&[old.clone()]).drivers, &old).unwrap()["status"], "orphaned");
    }

    #[test]
    fn format_one_bundles_are_refused() {
        let item = json!({"name":"contrel-emm","firm":"Contrel","model":"EMM","modbus":{"function":3,"registers":"4096:2"}});
        let data = serde_json::to_vec(&json!({"schema_version":1,"maps":[item]})).unwrap();
        let sha256 = hex::encode(Sha256::digest(&data));
        let manifest = json!({"schema_version":1,"version":&sha256[..16],"sha256":sha256,"size":data.len(),"map_count":1});
        assert!(verify(&manifest, &data, None).unwrap_err().to_string().contains("formato 2"));
        // A format 1 map inside a format 2 bundle is refused too.
        let (manifest, data) = bundle_v2_maps(&[item]);
        assert!(verify(&manifest, &data, None).is_err());
    }

    /// A format 2 bundle: one map with two reads, a write and a two-term vocabulary,
    /// with the aligned English set.
    pub fn bundle_v2() -> (Value, Vec<u8>, Vec<u8>) {
        let vocabulary = |language: &str, power: &str, coil: &str| json!({"schema_version":1,"language":language,"description":"v","rules":[],
            "fields":[{"name":"power_active","unit":"W","class":"P","description":power}],
            "patterns":[{"name":"digital_output_{n}","unit":null,"class":"D","description":coil}],"writes":[],"write_patterns":[]});
        let map = json!({"name":"acme-m1","directory":"acme/m1","family":"acme","firm":"Acme","model":"M1","description":"Prova","status":"active",
            "source":"Acme M1","reads":[{"function":3,"registers":"100:2"},{"function":1,"registers":"0:4"}],
            "decoder":{"kind":"meter","model":"M1","fields":[
                {"name":"power_active","function":3,"regs":[100,101],"type":"ulong","factor":1,"unit":"W"},
                {"name":"digital_output_1","function":1,"regs":[0],"type":"bool","factor":1,"unit":null}]},
            "writes":[{"name":"reset_energy","function":6,"regs":[200],"type":"unsigned","factor":1,"unit":null,"description":"Azzera"}]});
        let data = serde_json::to_vec(&json!({"schema_version":2,"vocabulary":vocabulary("it","Potenza attiva","Uscita digitale n"),"maps":[map]})).unwrap();
        let sha256 = hex::encode(Sha256::digest(&data));
        let manifest = json!({"schema_version":2,"version":&sha256[..16],"sha256":sha256,"size":data.len(),"map_count":1,"bundle":"catalog-v2.json"});
        (manifest, data, serde_json::to_vec(&vocabulary("en", "Active power", "Digital output n")).unwrap())
    }

    /// A format 2 bundle of maps, without vocabulary terms.
    pub fn bundle_v2_maps(maps: &[Value]) -> (Value, Vec<u8>) {
        let vocabulary = json!({"schema_version":1,"language":"it","description":"v","rules":[],"fields":[],"patterns":[],"writes":[],"write_patterns":[]});
        let data = serde_json::to_vec(&json!({"schema_version":2,"vocabulary":vocabulary,"maps":maps})).unwrap();
        let sha256 = hex::encode(Sha256::digest(&data));
        (json!({"schema_version":2,"version":&sha256[..16],"sha256":sha256,"size":data.len(),"map_count":maps.len()}), data)
    }

    /// A full format 2 map linked to its quick-check map, marked with role "check".
    pub fn check_pair() -> [Value; 2] {
        let map = |name: &str| json!({"name":name,"directory":format!("abb/{name}"),"family":"abb","firm":"ABB","model":"PRO-33",
            "status":"active","reads":[{"function":3,"registers":"3:16"}],
            "decoder":{"kind":"inverter","fields":[{"name":"power_active","regs":[7],"type":"signed","factor":100,"unit":"W"}]}});
        let (mut full, mut check) = (map("abb-pro33"), map("abb-pro33-check"));
        full["check"] = json!("abb-pro33-check");
        check["role"] = json!("check");
        [full, check]
    }

    #[test]
    fn format_two_quick_check_maps_carry_their_role() {
        let (manifest, data) = bundle_v2_maps(&check_pair());
        let verified = verify(&manifest, &data, None).unwrap();
        assert_eq!(verified.maps[1]["role"], "check");
        let catalog = merge(&verified.maps, &[], json!({}), Vec::new());
        assert_eq!(find(&catalog.drivers, "abb-pro33-check").unwrap()["role"], "check");
        assert!(compare(&maps(&catalog), &verified.maps).is_empty());
        let mut changed = verified.maps.clone();
        changed[1].as_object_mut().unwrap().remove("role");
        assert_eq!(compare(&changed, &verified.maps)[0]["change"], "changed");
        for (label, change) in [
            ("unknown role", &(|maps: &mut [Value; 2]| maps[1]["role"] = json!("telemetry")) as &dyn Fn(&mut [Value; 2])),
            ("check target without role", &|maps: &mut [Value; 2]| { maps[1].as_object_mut().unwrap().remove("role"); }),
            ("map with role and check", &|maps: &mut [Value; 2]| maps[0]["role"] = json!("check")),
        ] {
            let mut maps = check_pair();
            change(&mut maps);
            let (manifest, data) = bundle_v2_maps(&maps);
            assert!(verify(&manifest, &data, None).is_err(), "{label}");
        }
    }

    #[test]
    fn format_two_maps_keep_every_read_and_drop_writes() {
        let (manifest, data, english) = bundle_v2();
        let verified = verify(&manifest, &data, Some(&english)).unwrap();
        let map = &verified.maps[0];
        assert_eq!((map["modbus"]["function"].as_u64(), map["modbus"]["registers"].as_str()), (Some(3), Some("100:2")));
        assert_eq!(map["modbus"]["reads"], json!([{"function":3,"registers":"100:2"},{"function":1,"registers":"0:4"}]));
        assert!(map.get("writes").is_none() && map["modbus"].get("writes").is_none(), "the Toolkit only reads");
        assert_eq!(verified.writes, 1);
        assert_eq!(verified.vocabulary[1], json!({"name":"digital_output_{n}","pattern":true,"unit":null,
            "texts":{"it":{"class":"D","description":"Uscita digitale n"},"en":{"class":"D","description":"Digital output n"}}}));
        // A translation that is not aligned is left out; the bundle stays valid.
        let mut other: Value = serde_json::from_slice(&english).unwrap();
        other["fields"][0]["unit"] = json!("kW");
        let verified = verify(&manifest, &data, Some(&serde_json::to_vec(&other).unwrap())).unwrap();
        assert!(verified.vocabulary.iter().all(|term| term["texts"].get("en").is_none()));
        // Embedded and remote maps compare in the same internal form.
        let catalog = merge(&verified.maps, &[], json!({}), verified.vocabulary.clone());
        assert!(compare(&maps(&catalog), &verified.maps).is_empty());
        let bundle: Value = serde_json::from_slice(&data).unwrap();
        let mutate = |change: &dyn Fn(&mut Value)| {
            let mut bundle = bundle.clone();
            change(&mut bundle["maps"][0]);
            let data = serde_json::to_vec(&bundle).unwrap();
            let sha256 = hex::encode(Sha256::digest(&data));
            verify(&json!({"schema_version":2,"version":&sha256[..16],"sha256":sha256,"size":data.len(),"map_count":1}), &data, None)
        };
        assert!(mutate(&|_| ()).is_ok());
        for (label, change) in [
            ("field without function", &(|map: &mut Value| { map["decoder"]["fields"][0].as_object_mut().unwrap().remove("function"); }) as &dyn Fn(&mut Value)),
            ("field on a function not read", &|map: &mut Value| map["decoder"]["fields"][0]["function"] = json!(4)),
            ("two reads with one function", &|map: &mut Value| map["reads"][1]["function"] = json!(3)),
            ("write function in reads", &|map: &mut Value| map["reads"][1]["function"] = json!(6)),
            ("no reads", &|map: &mut Value| map["reads"] = json!([])),
            ("unknown key", &|map: &mut Value| map["word_order"] = json!("big")),
            ("unknown read key", &|map: &mut Value| map["reads"][0]["count"] = json!(2)),
            ("writes not a list", &|map: &mut Value| map["writes"] = json!({})),
            ("format one section", &|map: &mut Value| map["modbus"] = json!({})),
        ] {
            assert!(mutate(change).is_err(), "{label}");
        }
    }

    #[test]
    fn bundles_are_checked_against_manifest_and_engine() {
        let (manifest, data) = bundle(vec![map("contrel-new", "4096:2"), map("contrel-emm", "4096:78")]);
        let verified = verify(&manifest, &data, None).unwrap();
        let (version, _, maps, extensions) = (verified.version, verified.sha256, verified.maps, verified.extensions);
        assert_eq!((version.len(), maps.len(), extensions.len()), (16, 2, 0));
        let mut wrong = manifest.clone();
        wrong["sha256"] = json!("0".repeat(64));
        assert!(verify(&wrong, &data, None).is_err());
        let mut unknown = map("x", "1");
        unknown["word_order"] = json!("big");
        for bad in [map("Bad Name", "1"), map("x", "0:0"), unknown,
            json!({"name":"x","firm":"F","model":"M","reads":[{"function":6,"registers":"1"}]})] {
            let (manifest, data) = bundle(vec![bad.clone()]);
            assert!(verify(&manifest, &data, None).is_err(), "{bad}");
        }
        let (manifest, data) = bundle(vec![map("a", "1"), map("a", "2")]);
        assert!(verify(&manifest, &data, None).unwrap_err().to_string().contains("duplicata"));
        let mut layout = map("higeco-gwc", "0:2000");
        layout["decoder"] = json!({"layout":{"type":"higeco-gwc"}});
        let (manifest, data) = bundle(vec![layout, map("b", "1")]);
        let verified = verify(&manifest, &data, None).unwrap();
        let (_, _, maps, extensions) = (verified.version, verified.sha256, verified.maps, verified.extensions);
        assert_eq!((maps.len(), extensions), (1, vec!["higeco-gwc".to_string()]));
    }

    #[test]
    fn quick_check_links_stay_inside_the_bundle() {
        let linked = |check: &str| { let mut full = map("contrel-emm", "4096:2"); full["check"] = json!(check); full };
        let quick = || { let mut quick = map("contrel-emm-check", "4096:2"); quick["role"] = json!("check"); quick };
        let (manifest, data) = bundle(vec![linked("contrel-emm-check"), quick()]);
        let verified = verify(&manifest, &data, None).unwrap();
        let (_, _, maps, _) = (verified.version, verified.sha256, verified.maps, verified.extensions);
        let catalog = merge(&maps, &[], json!({}), Vec::new());
        let emm = catalog.drivers.iter().find(|item| item["name"] == "contrel-emm").unwrap();
        assert_eq!(emm["check"], "contrel-emm-check");
        let mut chained = quick();
        chained["check"] = json!("contrel-emm");
        for maps in [vec![linked("missing")], vec![linked("contrel-emm")], vec![linked("contrel-emm-check"), chained],
                     vec![linked("Bad Name"), quick()]] {
            let (manifest, data) = bundle(maps.clone());
            assert!(verify(&manifest, &data, None).is_err(), "{maps:?}");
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
        let verified = verify(&manifest, &data, None).unwrap();
        let (_, _, remote, _) = (verified.version, verified.sha256, verified.maps, verified.extensions);
        assert_eq!(remote, [internal(&canonical)], "one map, one definition");
        // Embedded maps that became aliases are neither duplicated nor orphaned, even if configured.
        let catalog = merge(&remote, &["contrel-ema".into()], json!({}), Vec::new());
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
        different["reads"][0]["registers"] = json!("4096:4");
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
            assert!(verify(&manifest, &data, None).is_err(), "{maps:?}");
        }
    }

    #[test]
    fn remote_maps_are_merged_as_on_the_dataloggers() {
        let embedded_maps = maps(&embedded()).len();
        let remote = vec![internal(&map("contrel-emm", "4096:78")), internal(&map("contrel-new", "100:2"))];
        let catalog = merge(&remote, &["contrel-ctt4".into()], json!({}), Vec::new());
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
