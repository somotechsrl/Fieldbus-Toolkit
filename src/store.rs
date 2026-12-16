use crate::config::{Config, CATALOG};
use anyhow::{bail, Context, Result};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, TransactionBehavior, types::Value as SqlValue};
use serde_json::{json, Map, Value};
use std::{env, fs, path::{Path, PathBuf}, time::Duration};

const FIELDS: &[&str] = &["transport", "device", "host", "baudrate", "bits", "parity", "stopbits",
    "timeout_ms", "budget_s", "retries", "retry_delay_ms", "expected", "port", "function", "rts", "dtr",
    "adapter_fingerprint"];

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
            0 => transaction.execute_batch(include_str!("schema.sql"))?,
            1 => (),
            _ => bail!("Versione del database profili non supportata: {version}"),
        }
        for entry in CATALOG.iter() {
            let field = |key: &str| entry[key].as_str().unwrap_or("");
            transaction.execute("INSERT OR IGNORE INTO drivers(name,firm,model,protocol) VALUES(?,?,?,?)",
                params![field("name"), field("firm"), field("model"), field("protocol")])?;
        }
        transaction.commit()?;
        Ok(store)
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
        let config = Config::parse(data, false)?;
        let units = config.unit_ids()?;
        let blocks = config.register_blocks(false)?;
        let fields: Map<String, Value> = serde_json::to_value(&config)?.as_object().unwrap().clone();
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
        Connection::open(&path).unwrap().pragma_update(None, "user_version", 2).unwrap();
        assert!(Store::open(&path).is_err());
    }
}
