CREATE TABLE catalog_map_aliases(id INTEGER PRIMARY KEY AUTOINCREMENT,map_id INTEGER NOT NULL REFERENCES catalog_maps(id) ON DELETE CASCADE,
ordinal INTEGER NOT NULL,name TEXT NOT NULL,UNIQUE(map_id,ordinal),UNIQUE(map_id,name));
CREATE INDEX catalog_map_aliases_name ON catalog_map_aliases(name);
PRAGMA user_version=4;
