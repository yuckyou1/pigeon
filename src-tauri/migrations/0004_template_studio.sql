CREATE TABLE attachment_blobs (
    digest TEXT PRIMARY KEY NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
    bytes INTEGER NOT NULL CHECK(bytes BETWEEN 1 AND 26214400),
    media_type TEXT NOT NULL,
    original_name TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    touched_at_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE attachment_limits (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    file_bytes INTEGER NOT NULL CHECK(file_bytes BETWEEN 1048576 AND 26214400),
    message_bytes INTEGER NOT NULL CHECK(message_bytes BETWEEN 1048576 AND 41943040)
) STRICT;
INSERT INTO attachment_limits VALUES(1,10485760,20971520);

CREATE TABLE signatures (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES email_accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    is_default INTEGER NOT NULL DEFAULT 0 CHECK(is_default IN (0,1)),
    revision INTEGER NOT NULL DEFAULT 1,
    UNIQUE(account_id,name)
) STRICT;
CREATE UNIQUE INDEX signature_default ON signatures(account_id) WHERE is_default=1;

CREATE TABLE templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(tags)),
    draft TEXT NOT NULL CHECK(json_valid(draft)),
    signature_id INTEGER REFERENCES signatures(id) ON DELETE SET NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
    revision INTEGER NOT NULL DEFAULT 1,
    updated_at_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE template_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    template_id INTEGER NOT NULL REFERENCES templates(id) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    source TEXT NOT NULL CHECK(json_valid(source)),
    signature_id INTEGER,
    renderer_version INTEGER NOT NULL,
    created_at_ms INTEGER NOT NULL,
    sealed INTEGER NOT NULL DEFAULT 0 CHECK(sealed IN (0,1)),
    UNIQUE(template_id,version)
) STRICT;
CREATE TRIGGER template_versions_immutable BEFORE UPDATE ON template_versions WHEN old.sealed=1
BEGIN SELECT RAISE(ABORT,'immutable template version'); END;

CREATE TABLE template_draft_attachments (
    template_id INTEGER NOT NULL REFERENCES templates(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position >= 0),
    digest TEXT NOT NULL REFERENCES attachment_blobs(digest),
    display_name TEXT NOT NULL,
    PRIMARY KEY(template_id,position),
    UNIQUE(template_id,digest)
) STRICT;
CREATE INDEX template_draft_blob ON template_draft_attachments(digest);

CREATE TABLE template_attachments (
    version_id INTEGER NOT NULL REFERENCES template_versions(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position >= 0),
    digest TEXT NOT NULL REFERENCES attachment_blobs(digest),
    display_name TEXT NOT NULL,
    PRIMARY KEY(version_id,position),
    UNIQUE(version_id,digest)
) STRICT;
CREATE INDEX template_version_blob ON template_attachments(digest);
CREATE TRIGGER template_attachments_immutable BEFORE UPDATE ON template_attachments
BEGIN SELECT RAISE(ABORT,'immutable template attachment'); END;
CREATE TRIGGER template_attachments_sealed BEFORE INSERT ON template_attachments
WHEN EXISTS(SELECT 1 FROM template_versions WHERE id=new.version_id AND sealed=1)
BEGIN SELECT RAISE(ABORT,'immutable template attachments'); END;
CREATE TRIGGER template_attachments_no_delete BEFORE DELETE ON template_attachments
WHEN EXISTS(SELECT 1 FROM template_versions WHERE id=old.version_id AND sealed=1)
BEGIN SELECT RAISE(ABORT,'immutable template attachments'); END;
