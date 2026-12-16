ALTER TABLE catalog_maps ADD COLUMN role TEXT CHECK(role IN ('check'));
PRAGMA user_version=6;
