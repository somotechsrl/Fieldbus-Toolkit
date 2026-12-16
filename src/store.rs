use crate::{catalog::{self, Bundle, Catalog}, config::Config};
use anyhow::{bail, Context, Result};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, TransactionBehavior, types::Value as SqlValue};
use serde_json::{json, Map, Value};
use std::{env, fs, path::{Path, PathBuf}, sync::Arc, time::Duration};

const FIELDS: &[&str] = &["transport", "device", "host", "baudrate", "bits", "parity", "stopbits",
    "timeout_ms", "budget_s", "retries", "retry_delay_ms", "expected", "port", "function", "rts", "dtr",
    "adapter_fingerprint", "quick"];

pub struct Store(PathBuf);

impl Store {
    pub fn default_path() -> Result<PathBuf> {
        let base = match env::var_os("LOCALAPPDATA") {
            Some(folder) => PathBuf::from(folder),
            None => PathBuf::from(env::var_os("HOME").context("Percorso profili non disponibile")?).join(".local/share"),
        };
        Ok(base.join("Fieldbus-Toolkit").join("profiles.sqlite3"))
    }

    pub fn open(path: &Path) -> Result<Self> {
        fs::create_dir_all(path.parent().context("Percorso profili non valido")?)?;
        let store = Self(path.into());
        let mut db = store.connect()?;
        let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: u32 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 => transaction.execute_batch(concat!(include_str!("schema.sql"), include_str!("schema-v2.sql"), include_str!("schema-v3.sql"),
                include_str!("schema-v4.sql")))?,
            1 => transaction.execute_batch(concat!(include_str!("schema-v2.sql"), include_str!("schema-v3.sql"), include_str!("schema-v4.sql")))?,
            2 => transaction.execute_batch(concat!(include_str!("schema-v3.sql"), include_str!("schema-v4.sql")))?,
            3 => transaction.execute_batch(include_str!("schema-v4.sql"))?,
            4 => (),
            _ => bail!("Versione del database profili non supportata: {version}"),
        }
        sync_drivers(&transaction, &catalog::current())?;
        transaction.commit()?;
        Ok(store)
    }

    /// Install the catalog selected in the database (imported maps or the embedded one).
    pub fn activate(&self) -> Result<Arc<Catalog>> {
        let mut db = self.connect()?;
        let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let catalog = match active_maps(&transaction)? {
            Some((info, maps)) => {
                let mut query = transaction.prepare("SELECT DISTINCT d.name FROM profiles p JOIN drivers d ON d.id=p.driver_id")?;
                let configured = query.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
                catalog::merge(&maps, &configured, info)
            }
            None => catalog::embedded(),
        };
        sync_drivers(&transaction, &catalog)?;
        transaction.commit()?;
        catalog::install(catalog);
        Ok(catalog::current())
    }

    /// Store a verified bundle as the active map catalog (previous imports are replaced).
    pub fn import(&self, bundle: &Bundle) -> Result<()> {
        let mut db = self.connect()?;
        let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute("DELETE FROM map_catalogs", [])?;
        let catalog: i64 = transaction.query_row("INSERT INTO map_catalogs(version,sha256,release_tag,release_url,published_at,imported_at,active)
            VALUES(?,?,?,?,?,strftime('%Y-%m-%dT%H:%M:%SZ','now'),1) RETURNING id",
            params![bundle.version, bundle.sha256, bundle.tag, bundle.url, bundle.published_at], |row| row.get(0))?;
        for map in &bundle.maps {
            let text = |value: &Value| value.as_str().map(str::to_owned);
            let modbus = &map["modbus"];
            let id: i64 = transaction.query_row("INSERT INTO catalog_maps(catalog_id,name,directory,family,firm,model,description,status,function,extent,source)
                VALUES(?,?,?,?,?,?,?,?,?,?,?) RETURNING id", params![catalog, text(&map["name"]), text(&map["directory"]), text(&map["family"]),
                text(&map["firm"]), text(&map["model"]), text(&map["description"]), text(&map["status"]), modbus["function"].as_u64(),
                text(&modbus["extent"]), text(&modbus["source"])], |row| row.get(0))?;
            for (ordinal, alias) in catalog::aliases(map).enumerate() {
                transaction.execute("INSERT INTO catalog_map_aliases(map_id,ordinal,name) VALUES(?,?,?)", params![id, ordinal, alias])?;
            }
            for (ordinal, block) in fieldbus_core::blocks(modbus["registers"].as_str().unwrap_or_default(), false)?.into_iter().enumerate() {
                transaction.execute("INSERT INTO catalog_blocks(map_id,ordinal,address,quantity) VALUES(?,?,?,?)",
                    params![id, ordinal, block.address, block.count])?;
            }
            let decoder = &modbus["decoder"];
            if decoder.is_null() {
                continue;
            }
            let decoder_id: i64 = transaction.query_row("INSERT INTO map_decoders(map_id,kind,class_name,model,rated_power_w) VALUES(?,?,?,?,?) RETURNING id",
                params![id, text(&decoder["kind"]), text(&decoder["class_name"]), text(&decoder["model"]), decoder["rated_power_w"].as_f64()],
                |row| row.get(0))?;
            for (ordinal, field) in decoder["fields"].as_array().into_iter().flatten().enumerate() {
                let field_id: i64 = transaction.query_row("INSERT INTO decoder_fields(decoder_id,ordinal,name,output,type,factor,unit) VALUES(?,?,?,?,?,?,?) RETURNING id",
                    params![decoder_id, ordinal, text(&field["name"]), text(&field["output"]), text(&field["type"]), field["factor"].as_f64(), text(&field["unit"])],
                    |row| row.get(0))?;
                for (ordinal, address) in field["regs"].as_array().into_iter().flatten().enumerate() {
                    transaction.execute("INSERT INTO decoder_registers(field_id,ordinal,address) VALUES(?,?,?)", params![field_id, ordinal, address.as_u64()])?;
                }
            }
        }
        // Quick-check links, resolved inside the same catalog once every map exists.
        for map in bundle.maps.iter().filter(|map| map["check"].is_string()) {
            transaction.execute("UPDATE catalog_maps SET check_map_id=(SELECT id FROM catalog_maps WHERE catalog_id=?1 AND name=?3)
                WHERE catalog_id=?1 AND name=?2", params![catalog, map["name"].as_str(), map["check"].as_str()])?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Go back to the maps embedded in the program (the import stays, inactive).
    pub fn use_embedded(&self) -> Result<()> {
        self.connect()?.execute("UPDATE map_catalogs SET active=0", [])?;
        Ok(())
    }

    fn connect(&self) -> Result<Connection> {
        let db = Connection::open(&self.0)?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.busy_timeout(Duration::from_secs(5))?;
        Ok(db)
    }

    pub fn list(&self) -> Result<Vec<Value>> {
        let db = self.connect()?;
        let mut statement = db.prepare("SELECT p.id,p.name,d.name FROM profiles p JOIN drivers d ON d.id=p.driver_id ORDER BY p.name")?;
        let rows = statement.query_map([], |row| Ok(json!({
            "id":row.get::<_, i64>(0)?, "name":row.get::<_, String>(1)?, "driver":row.get::<_, String>(2)?
        })))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get(&self, id: i64) -> Result<Value> {
        let mut db = self.connect()?;
        let transaction = db.transaction()?;
        let columns = FIELDS.iter().map(|field| format!("p.{field}")).collect::<Vec<_>>().join(",");
        let mut result = transaction.query_row(
            &format!("SELECT p.id,p.name,d.name,{columns} FROM profiles p JOIN drivers d ON d.id=p.driver_id WHERE p.id=?"),
            [id], |row| {
                let mut value = json!({"id": row.get::<_, i64>(0)?, "name": row.get::<_, String>(1)?, "driver": row.get::<_, String>(2)?});
                for (offset, field) in FIELDS.iter().enumerate() {
                    value[*field] = match row.get::<_, SqlValue>(offset + 3)? {
                        SqlValue::Integer(number) => json!(number),
                        SqlValue::Text(text) => json!(text),
                        _ => return Err(rusqlite::Error::InvalidQuery),
                    };
                }
                Ok(value)
            }).optional()?.context("Profilo non trovato")?;
        let units = {
            let mut query = transaction.prepare("SELECT unit FROM profile_units WHERE profile_id=? ORDER BY ordinal")?;
            let rows = query.query_map([id], |row| Ok(row.get::<_, u8>(0)?.to_string()))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let blocks = {
            let mut query = transaction.prepare("SELECT address,quantity FROM profile_blocks WHERE profile_id=? ORDER BY ordinal")?;
            let rows = query.query_map([id], |row| Ok(format!("{}:{}", row.get::<_, u16>(0)?, row.get::<_, u16>(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        result["units"] = json!(units.join(","));
        result["registers"] = json!(blocks.join(" "));
        Ok(result)
    }

    pub fn save(&self, name: &str, data: &Value) -> Result<i64> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 || name.chars().any(|character| character < ' ') {
            bail!("Nome profilo non valido");
        }
        // The profile keeps the form (function and registers of the driver) and the
        // quick-check flag; the quick-check map is resolved again at every test.
        let quick = Config::parse(data, false)?.quick;
        let mut form = data.clone();
        form["quick"] = json!(0);
        let config = Config::parse(&form, false)?;
        let units = config.unit_ids()?;
        let blocks = config.register_blocks(false)?;
        let mut fields: Map<String, Value> = serde_json::to_value(&config)?.as_object().unwrap().clone();
        fields.insert("quick".into(), json!(quick));
        let mut db = self.connect()?;
        let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let driver: i64 = transaction.query_row("SELECT id FROM drivers WHERE name=?", [&config.driver], |row| row.get(0))?;
        let mut parameters = vec![SqlValue::Text(name.into()), SqlValue::Integer(driver)];
        for field in FIELDS {
            let value = &fields[*field];
            parameters.push(match value {
                Value::Number(number) => SqlValue::Integer(number.as_i64().context("Numero profilo non valido")?),
                Value::String(text) => SqlValue::Text(text.clone()),
                _ => bail!("Campo profilo non valido: {field}"),
            });
        }
        let placeholders = vec!["?"; parameters.len()].join(",");
        let updates = FIELDS.iter().map(|field| format!("{field}=excluded.{field}")).collect::<Vec<_>>().join(",");
        let id: i64 = transaction.query_row(
            &format!("INSERT INTO profiles(name,driver_id,{}) VALUES({placeholders})
                      ON CONFLICT(name) DO UPDATE SET driver_id=excluded.driver_id,{updates} RETURNING id", FIELDS.join(",")),
            params_from_iter(parameters), |row| row.get(0))?;
        transaction.execute("DELETE FROM profile_units WHERE profile_id=?", [id])?;
        transaction.execute("DELETE FROM profile_blocks WHERE profile_id=?", [id])?;
        for (ordinal, unit) in units.into_iter().enumerate() {
            transaction.execute("INSERT INTO profile_units(profile_id,ordinal,unit) VALUES(?,?,?)",
                params![id, ordinal, unit])?;
        }
        for (ordinal, block) in blocks.into_iter().enumerate() {
            transaction.execute("INSERT INTO profile_blocks(profile_id,ordinal,address,quantity) VALUES(?,?,?,?)",
                params![id, ordinal, block.address, block.count])?;
        }
        transaction.commit()?;
        Ok(id)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.connect()?.execute("DELETE FROM profiles WHERE id=?", [id])?;
        Ok(())
    }
}

/// Keep the driver table aligned with the catalog: new drivers are added and changed
/// labels updated; drivers are never removed, saved profiles refer to them.
fn sync_drivers(transaction: &rusqlite::Transaction, catalog: &Catalog) -> Result<()> {
    for entry in &catalog.drivers {
        let field = |key: &str| entry[key].as_str().unwrap_or("");
        transaction.execute("INSERT INTO drivers(name,firm,model,protocol) VALUES(?,?,?,?)
            ON CONFLICT(name) DO UPDATE SET firm=excluded.firm,model=excluded.model,protocol=excluded.protocol",
            params![field("name"), field("firm"), field("model"), field("protocol")])?;
    }
    Ok(())
}

/// Integral numbers come back as integers, as the catalog writes them.
fn number(value: Option<f64>) -> Value {
    match value {
        Some(value) if value.fract() == 0.0 && value.abs() < 9e15 => json!(value as i64),
        Some(value) => json!(value),
        None => Value::Null,
    }
}

/// The active imported maps in bundle form, with the origin of the catalog.
fn active_maps(db: &Connection) -> Result<Option<(Value, Vec<Value>)>> {
    let Some((catalog, info)) = db.query_row("SELECT id,version,sha256,release_tag,release_url,published_at,imported_at FROM map_catalogs WHERE active=1",
        [], |row| Ok((row.get::<_, i64>(0)?, json!({"source":"github","version":row.get::<_, String>(1)?,"sha256":row.get::<_, String>(2)?,
            "tag":row.get::<_, String>(3)?,"url":row.get::<_, String>(4)?,"published_at":row.get::<_, String>(5)?,"imported_at":row.get::<_, String>(6)?})))
    ).optional()? else { return Ok(None) };
    let mut maps = Vec::new();
    let mut query = db.prepare("SELECT m.id,m.name,m.directory,m.family,m.firm,m.model,m.description,m.status,m.function,m.extent,m.source,
        d.id,d.kind,d.class_name,d.model,d.rated_power_w,c.name FROM catalog_maps m LEFT JOIN map_decoders d ON d.map_id=m.id
        LEFT JOIN catalog_maps c ON c.id=m.check_map_id WHERE m.catalog_id=? ORDER BY m.id")?;
    let mut blocks = db.prepare("SELECT address,quantity FROM catalog_blocks WHERE map_id=? ORDER BY ordinal")?;
    let mut aliases = db.prepare("SELECT name FROM catalog_map_aliases WHERE map_id=? ORDER BY ordinal")?;
    let mut fields = db.prepare("SELECT f.id,f.name,f.output,f.type,f.factor,f.unit FROM decoder_fields f WHERE f.decoder_id=? ORDER BY f.ordinal")?;
    let mut registers = db.prepare("SELECT address FROM decoder_registers WHERE field_id=? ORDER BY ordinal")?;
    let mut rows = query.query([catalog])?;
    while let Some(row) = rows.next()? {
        let text = |index: usize| -> rusqlite::Result<Value> { Ok(row.get::<_, Option<String>>(index)?.map_or(Value::Null, Value::String)) };
        let id: i64 = row.get(0)?;
        let windows = blocks.query_map([id], |row| Ok(format!("{}:{}", row.get::<_, u16>(0)?, row.get::<_, u16>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut map = json!({"name":text(1)?,"directory":text(2)?,"family":text(3)?,"firm":text(4)?,"model":text(5)?,"description":text(6)?,
            "status":text(7)?,"check":text(16)?,"aliases":aliases.query_map([id], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?,"modbus":{"function":row.get::<_, u8>(8)?,"registers":windows.join(" "),"extent":text(9)?,"source":text(10)?}});
        if let Some(decoder) = row.get::<_, Option<i64>>(11)? {
            let mut items = Vec::new();
            let mut field_rows = fields.query([decoder])?;
            while let Some(field) = field_rows.next()? {
                let field_text = |index: usize| -> rusqlite::Result<Value> { Ok(field.get::<_, Option<String>>(index)?.map_or(Value::Null, Value::String)) };
                let regs = registers.query_map([field.get::<_, i64>(0)?], |row| row.get::<_, u16>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
                let mut item = json!({"name":field_text(1)?,"regs":regs,"output":field_text(2)?,"type":field_text(3)?,
                    "factor":number(field.get(4)?),"unit":field_text(5)?});
                item.as_object_mut().unwrap().retain(|key, value| key == "unit" || !value.is_null());
                items.push(item);
            }
            let mut decoder = json!({"kind":text(12)?,"class_name":text(13)?,"model":text(14)?,"rated_power_w":number(row.get(15)?),"fields":items});
            decoder.as_object_mut().unwrap().retain(|_, value| !value.is_null());
            map["modbus"]["decoder"] = decoder;
        }
        map["modbus"].as_object_mut().unwrap().retain(|_, value| !value.is_null());
        if map["aliases"].as_array().is_some_and(Vec::is_empty) {
            map["aliases"] = Value::Null;
        }
        map.as_object_mut().unwrap().retain(|_, value| !value.is_null());
        maps.push(map);
    }
    let mut info = info;
    info["maps"] = json!(maps.len());
    Ok(Some((info, maps)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(&folder.path().join("profiles.sqlite3")).unwrap();
        (folder, store)
    }

    #[test]
    fn typed_children_roundtrip_and_ids_are_stable() {
        let (_folder, store) = store();
        let config = json!({"driver":"aurora-proprietary","device":"COM12","units":"1-3,13","registers":"0:2 10:3",
            "adapter_token":"a".repeat(64),"adapter_fingerprint":"b".repeat(64)});
        let id = store.save("Banco", &config).unwrap();
        let profile = store.get(id).unwrap();
        assert_eq!((profile["units"].as_str(), profile["registers"].as_str()), (Some("1,2,3,13"), Some("0:2 10:3")));
        assert_eq!(profile["adapter_fingerprint"], "b".repeat(64));
        assert!(profile.get("adapter_token").is_none(), "the per-session token is not persisted");
        assert_eq!(profile["quick"], 0);
        let mut changed = config.clone();
        changed["units"] = json!("13");
        assert_eq!(store.save("Banco", &changed).unwrap(), id);
        let db = store.connect().unwrap();
        let count = |table: &str| db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).unwrap();
        assert_eq!(count("profile_units"), 1);
        assert_eq!(db.prepare("PRAGMA foreign_key_check").unwrap().query([]).unwrap().next().unwrap().is_none(), true);
        let plan: String = db.query_row("EXPLAIN QUERY PLAN SELECT * FROM profiles WHERE id=?", [id], |row| row.get(3)).unwrap();
        assert!(plan.contains("PRIMARY KEY"), "{plan}");
        store.delete(id).unwrap();
        assert_eq!((count("profiles"), count("profile_units"), count("profile_blocks")), (0, 0, 0));
    }

    #[test]
    fn invalid_profile_leaves_previous_values() {
        let (_folder, store) = store();
        let id = store.save("Banco", &json!({"driver":"modbus-generic","units":"1"})).unwrap();
        assert!(store.save("Banco", &json!({"driver":"modbus-generic","units":"999"})).is_err());
        assert_eq!(store.get(id).unwrap()["units"], "1");
        for name in ["", " ", "a\nb", &"x".repeat(81)] {
            assert!(store.save(name, &json!({"driver":"modbus-generic"})).is_err(), "{name:?}");
        }
    }

    #[test]
    fn listing_joins_the_driver_name() {
        let (_folder, store) = store();
        store.save("B", &json!({"driver":"modbus-generic"})).unwrap();
        store.save("A", &json!({"driver":"aurora-proprietary"})).unwrap();
        let names: Vec<_> = store.list().unwrap().iter().map(|row| (row["name"].clone(), row["driver"].clone())).collect();
        assert_eq!(names, [(json!("A"), json!("aurora-proprietary")), (json!("B"), json!("modbus-generic"))]);
    }

    #[test]
    fn existing_database_is_reused_and_newer_schemas_refused() {
        let (folder, store) = store();
        let id = store.save("Banco", &json!({"driver":"modbus-generic","units":"5"})).unwrap();
        let path = folder.path().join("profiles.sqlite3");
        assert_eq!(Store::open(&path).unwrap().get(id).unwrap()["units"], "5");
        Connection::open(&path).unwrap().pragma_update(None, "user_version", 5).unwrap();
        assert!(Store::open(&path).is_err());
    }

    #[test]
    fn version_one_databases_are_migrated() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("profiles.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("schema.sql")).unwrap();
        db.execute("INSERT INTO drivers(name,firm,model,protocol) VALUES('modbus-generic','x','y','Modbus')", []).unwrap();
        drop(db);
        let store = Store::open(&path).unwrap();
        let db = store.connect().unwrap();
        assert_eq!(db.pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0)).unwrap(), 4);
        let quick: i64 = db.query_row("SELECT count(*) FROM pragma_table_info('profiles') WHERE name='quick'", [], |row| row.get(0)).unwrap();
        assert_eq!(quick, 1);
        let firm: String = db.query_row("SELECT firm FROM drivers WHERE name='modbus-generic'", [], |row| row.get(0)).unwrap();
        assert_eq!(firm, "Generico", "labels of existing drivers follow the catalog");
    }

    #[test]
    fn imported_maps_roundtrip_through_typed_tables() {
        let (_folder, store) = store();
        let mut first = catalog::tests::map("contrel-emm", "4096:78 4240:4");
        first["modbus"]["decoder"]["rated_power_w"] = json!(3000);
        first["check"] = json!("contrel-new");
        first["aliases"] = json!(["contrel-emm-pv", "contrel-emm-old"]);
        let mut second = catalog::tests::map("contrel-new", "0:130");
        second["modbus"]["extent"] = json!("auto");
        second["modbus"]["decoder"]["fields"][0]["factor"] = json!(10);
        second["modbus"]["decoder"]["fields"][0]["unit"] = Value::Null;
        let (manifest, data) = catalog::tests::bundle(vec![first.clone(), second.clone()]);
        let (version, sha256, maps, extensions) = catalog::verify(&manifest, &data).unwrap();
        let bundle = Bundle { version: version.clone(), sha256, maps, extensions, tag: "v1".into(), url: "u".into(), published_at: "p".into() };
        store.import(&bundle).unwrap();
        store.import(&bundle).unwrap();
        let db = store.connect().unwrap();
        let (info, maps) = active_maps(&db).unwrap().unwrap();
        assert_eq!((info["version"].as_str(), info["maps"].as_u64()), (Some(version.as_str()), Some(2)));
        assert_eq!(maps[0], first);
        second["modbus"]["registers"] = json!("0:125 125:5");
        assert_eq!(maps[1], second);
        assert!(catalog::compare(&maps, &bundle.maps).is_empty(), "equivalent register windows are not a change");
        let link: i64 = db.query_row("SELECT count(*) FROM catalog_maps m JOIN catalog_maps c ON c.id=m.check_map_id
            WHERE m.name='contrel-emm' AND c.name='contrel-new' AND c.catalog_id=m.catalog_id", [], |row| row.get(0)).unwrap();
        assert_eq!(link, 1, "the quick-check link is a foreign key inside the catalog");
        let aliases: i64 = db.query_row("SELECT count(*) FROM catalog_map_aliases a JOIN catalog_maps m ON m.id=a.map_id
            WHERE m.name='contrel-emm'", [], |row| row.get(0)).unwrap();
        assert_eq!(aliases, 2, "aliases are typed rows of their map");
        assert_eq!(db.prepare("PRAGMA foreign_key_check").unwrap().query([]).unwrap().next().unwrap().is_none(), true);
        let plan: String = db.query_row("EXPLAIN QUERY PLAN SELECT address,quantity FROM catalog_blocks WHERE map_id=? ORDER BY ordinal", [1],
            |row| row.get(3)).unwrap();
        assert!(plan.contains("INDEX"), "{plan}");
        store.use_embedded().unwrap();
        assert!(active_maps(&db).unwrap().is_none());
        let count: i64 = db.query_row("SELECT count(*) FROM decoder_registers", [], |row| row.get(0)).unwrap();
        assert_eq!(count, 4, "the inactive import is kept until the next one");
    }
}
