CREATE TABLE contacts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    email TEXT NOT NULL,
    email_key TEXT NOT NULL UNIQUE,
    first_name TEXT NOT NULL DEFAULT '',
    last_name TEXT NOT NULL DEFAULT '',
    organization TEXT NOT NULL DEFAULT '',
    job_title TEXT NOT NULL DEFAULT '',
    website TEXT NOT NULL DEFAULT '',
    phone TEXT NOT NULL DEFAULT '',
    location TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0)
) STRICT;
CREATE INDEX contacts_name ON contacts(last_name COLLATE NOCASE, first_name COLLATE NOCASE, id);
CREATE INDEX contacts_organization ON contacts(organization COLLATE NOCASE, id);
CREATE INDEX contacts_updated ON contacts(updated_at_ms, id);

CREATE VIRTUAL TABLE contact_search USING fts5(
    email, first_name, last_name, organization, job_title, phone, location,
    content='contacts', content_rowid='id', tokenize="unicode61 categories 'L* N* Co M*'"
);
CREATE TRIGGER contact_search_insert AFTER INSERT ON contacts BEGIN
    INSERT INTO contact_search(rowid,email,first_name,last_name,organization,job_title,phone,location)
    VALUES(new.id,new.email,new.first_name,new.last_name,new.organization,new.job_title,new.phone,new.location);
END;
CREATE TRIGGER contact_search_delete AFTER DELETE ON contacts BEGIN
    INSERT INTO contact_search(contact_search,rowid,email,first_name,last_name,organization,job_title,phone,location)
    VALUES('delete',old.id,old.email,old.first_name,old.last_name,old.organization,old.job_title,old.phone,old.location);
END;
CREATE TRIGGER contact_search_update AFTER UPDATE OF email,first_name,last_name,organization,job_title,phone,location ON contacts BEGIN
    INSERT INTO contact_search(contact_search,rowid,email,first_name,last_name,organization,job_title,phone,location)
    VALUES('delete',old.id,old.email,old.first_name,old.last_name,old.organization,old.job_title,old.phone,old.location);
    INSERT INTO contact_search(rowid,email,first_name,last_name,organization,job_title,phone,location)
    VALUES(new.id,new.email,new.first_name,new.last_name,new.organization,new.job_title,new.phone,new.location);
END;

CREATE TABLE contact_lists (id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT NOT NULL, label_key TEXT NOT NULL UNIQUE) STRICT;
CREATE TABLE contact_tags (id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT NOT NULL, label_key TEXT NOT NULL UNIQUE) STRICT;
CREATE TABLE list_members (
    list_id INTEGER NOT NULL REFERENCES contact_lists(id) ON DELETE CASCADE,
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    PRIMARY KEY(list_id,contact_id)
) STRICT;
CREATE INDEX list_members_contact ON list_members(contact_id,list_id);
CREATE TABLE tag_members (
    tag_id INTEGER NOT NULL REFERENCES contact_tags(id) ON DELETE CASCADE,
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    PRIMARY KEY(tag_id,contact_id)
) STRICT;
CREATE INDEX tag_members_contact ON tag_members(contact_id,tag_id);
CREATE TABLE custom_fields (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    field_key TEXT NOT NULL UNIQUE DEFAULT('cf_' || lower(hex(randomblob(12)))),
    label TEXT NOT NULL, label_key TEXT NOT NULL UNIQUE,
    field_type TEXT NOT NULL CHECK (field_type IN ('text','number','date','boolean','url'))
) STRICT;
CREATE TABLE custom_values (
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    field_id INTEGER NOT NULL REFERENCES custom_fields(id) ON DELETE CASCADE,
    value TEXT NOT NULL,
    PRIMARY KEY(contact_id,field_id)
) STRICT;
CREATE INDEX custom_values_field ON custom_values(field_id);
CREATE TABLE contact_events (
    id INTEGER PRIMARY KEY,
    contact_id INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('created','edited','imported','list_assigned','tag_assigned','suppressed','suppression_removed')),
    occurred_at_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX contact_events_contact ON contact_events(contact_id, id DESC);
CREATE TABLE suppressions (
    email_key TEXT PRIMARY KEY NOT NULL,
    email TEXT NOT NULL,
    reason TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('manual','import')),
    added_at_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX suppressions_time ON suppressions(added_at_ms DESC,email_key);
CREATE TABLE import_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    file_name TEXT NOT NULL,
    format TEXT NOT NULL CHECK (format IN ('csv','xlsx')),
    created INTEGER NOT NULL, updated INTEGER NOT NULL, duplicates INTEGER NOT NULL,
    invalid INTEGER NOT NULL, suppressed INTEGER NOT NULL, failed INTEGER NOT NULL,
    committed_at_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE import_issues (
    session_id TEXT NOT NULL REFERENCES import_sessions(id) ON DELETE CASCADE,
    row_number INTEGER NOT NULL, reason TEXT NOT NULL,
    PRIMARY KEY(session_id,row_number)
) STRICT;
