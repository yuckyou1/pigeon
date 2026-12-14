CREATE TABLE brand_profiles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    revision INTEGER NOT NULL DEFAULT 1,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE,
    design TEXT NOT NULL CHECK(json_valid(design))
) STRICT;

CREATE TABLE brand_profile_assets (
    brand_id INTEGER NOT NULL REFERENCES brand_profiles(id) ON DELETE CASCADE,
    digest TEXT NOT NULL REFERENCES attachment_blobs(digest),
    PRIMARY KEY(brand_id,digest)
) STRICT;
CREATE INDEX brand_profile_asset_digest ON brand_profile_assets(digest);

CREATE TABLE signature_designs (
    signature_id INTEGER PRIMARY KEY REFERENCES signatures(id) ON DELETE CASCADE,
    brand_id INTEGER REFERENCES brand_profiles(id) ON DELETE RESTRICT,
    design TEXT NOT NULL CHECK(json_valid(design))
) STRICT;
CREATE INDEX signature_design_brand ON signature_designs(brand_id);

CREATE TABLE signature_design_assets (
    signature_id INTEGER NOT NULL REFERENCES signatures(id) ON DELETE CASCADE,
    digest TEXT NOT NULL REFERENCES attachment_blobs(digest),
    PRIMARY KEY(signature_id,digest)
) STRICT;
CREATE INDEX signature_design_asset_digest ON signature_design_assets(digest);

CREATE TABLE sequence_step_assets (
    version_id INTEGER NOT NULL,
    ordinal INTEGER NOT NULL,
    digest TEXT NOT NULL REFERENCES attachment_blobs(digest),
    PRIMARY KEY(version_id,ordinal,digest),
    FOREIGN KEY(version_id,ordinal) REFERENCES sequence_step_snapshots(version_id,ordinal)
) STRICT;
CREATE INDEX sequence_step_asset_digest ON sequence_step_assets(digest);

ALTER TABLE templates ADD COLUMN no_signature INTEGER NOT NULL DEFAULT 0 CHECK(no_signature IN (0,1));
ALTER TABLE template_versions ADD COLUMN no_signature INTEGER NOT NULL DEFAULT 0 CHECK(no_signature IN (0,1));
