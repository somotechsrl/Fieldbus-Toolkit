CREATE TABLE map_catalogs(id INTEGER PRIMARY KEY AUTOINCREMENT,version TEXT NOT NULL UNIQUE,sha256 TEXT NOT NULL CHECK(length(sha256)=64),
release_tag TEXT NOT NULL,release_url TEXT NOT NULL,published_at TEXT NOT NULL,imported_at TEXT NOT NULL,active INTEGER NOT NULL CHECK(active IN (0,1)));
CREATE UNIQUE INDEX map_catalogs_active ON map_catalogs(active) WHERE active=1;
CREATE TABLE catalog_maps(id INTEGER PRIMARY KEY AUTOINCREMENT,catalog_id INTEGER NOT NULL REFERENCES map_catalogs(id) ON DELETE CASCADE,
name TEXT NOT NULL,directory TEXT,family TEXT,firm TEXT NOT NULL,model TEXT NOT NULL,description TEXT,status TEXT,
function INTEGER NOT NULL CHECK(function BETWEEN 1 AND 4),extent TEXT CHECK(extent IN ('auto')),source TEXT,UNIQUE(catalog_id,name));
CREATE TABLE catalog_blocks(id INTEGER PRIMARY KEY AUTOINCREMENT,map_id INTEGER NOT NULL REFERENCES catalog_maps(id) ON DELETE CASCADE,
ordinal INTEGER NOT NULL,address INTEGER NOT NULL CHECK(address BETWEEN 0 AND 65535),quantity INTEGER NOT NULL CHECK(quantity BETWEEN 1 AND 125),UNIQUE(map_id,ordinal));
CREATE TABLE map_decoders(id INTEGER PRIMARY KEY AUTOINCREMENT,map_id INTEGER NOT NULL UNIQUE REFERENCES catalog_maps(id) ON DELETE CASCADE,
kind TEXT,class_name TEXT,model TEXT,rated_power_w REAL);
CREATE TABLE decoder_fields(id INTEGER PRIMARY KEY AUTOINCREMENT,decoder_id INTEGER NOT NULL REFERENCES map_decoders(id) ON DELETE CASCADE,
ordinal INTEGER NOT NULL,name TEXT NOT NULL,output TEXT,type TEXT NOT NULL,factor REAL NOT NULL,unit TEXT,UNIQUE(decoder_id,ordinal));
CREATE TABLE decoder_registers(id INTEGER PRIMARY KEY AUTOINCREMENT,field_id INTEGER NOT NULL REFERENCES decoder_fields(id) ON DELETE CASCADE,
ordinal INTEGER NOT NULL,address INTEGER NOT NULL CHECK(address BETWEEN 0 AND 65535),UNIQUE(field_id,ordinal));
PRAGMA user_version=2;
