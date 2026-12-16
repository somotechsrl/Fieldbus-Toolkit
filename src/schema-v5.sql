CREATE TABLE catalog_reads(id INTEGER PRIMARY KEY AUTOINCREMENT,map_id INTEGER NOT NULL REFERENCES catalog_maps(id) ON DELETE CASCADE,
ordinal INTEGER NOT NULL,function INTEGER NOT NULL CHECK(function BETWEEN 1 AND 4),extent TEXT CHECK(extent IN ('auto')),
UNIQUE(map_id,ordinal),UNIQUE(map_id,function));
INSERT INTO catalog_reads(map_id,ordinal,function,extent) SELECT id,0,function,extent FROM catalog_maps ORDER BY id;
CREATE TABLE read_blocks(id INTEGER PRIMARY KEY AUTOINCREMENT,read_id INTEGER NOT NULL REFERENCES catalog_reads(id) ON DELETE CASCADE,
ordinal INTEGER NOT NULL,address INTEGER NOT NULL CHECK(address BETWEEN 0 AND 65535),quantity INTEGER NOT NULL CHECK(quantity BETWEEN 1 AND 125),UNIQUE(read_id,ordinal));
INSERT INTO read_blocks(read_id,ordinal,address,quantity) SELECT r.id,b.ordinal,b.address,b.quantity FROM catalog_blocks b JOIN catalog_reads r ON r.map_id=b.map_id ORDER BY b.id;
DROP TABLE catalog_blocks;
ALTER TABLE catalog_maps DROP COLUMN function;
ALTER TABLE catalog_maps DROP COLUMN extent;
ALTER TABLE decoder_fields ADD COLUMN function INTEGER CHECK(function BETWEEN 1 AND 4);
CREATE TABLE vocabulary_terms(id INTEGER PRIMARY KEY AUTOINCREMENT,catalog_id INTEGER NOT NULL REFERENCES map_catalogs(id) ON DELETE CASCADE,
ordinal INTEGER NOT NULL,name TEXT NOT NULL,pattern INTEGER NOT NULL CHECK(pattern IN (0,1)),unit TEXT,UNIQUE(catalog_id,ordinal),UNIQUE(catalog_id,name));
CREATE TABLE vocabulary_texts(id INTEGER PRIMARY KEY AUTOINCREMENT,term_id INTEGER NOT NULL REFERENCES vocabulary_terms(id) ON DELETE CASCADE,
language TEXT NOT NULL CHECK(length(language)=2),class TEXT NOT NULL,description TEXT NOT NULL,UNIQUE(term_id,language));
PRAGMA user_version=5;
