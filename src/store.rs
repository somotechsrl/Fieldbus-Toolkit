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
