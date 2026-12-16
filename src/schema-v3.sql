ALTER TABLE catalog_maps ADD COLUMN check_map_id INTEGER REFERENCES catalog_maps(id) ON DELETE SET NULL;
CREATE INDEX catalog_maps_check ON catalog_maps(check_map_id);
ALTER TABLE profiles ADD COLUMN quick INTEGER NOT NULL DEFAULT 0 CHECK(quick IN (0,1));
PRAGMA user_version=3;
