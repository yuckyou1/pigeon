CREATE TABLE email_accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    display_name TEXT NOT NULL,
    sender_email TEXT NOT NULL,
    sender_name TEXT NOT NULL,
    reply_to TEXT NOT NULL,
    preset TEXT NOT NULL CHECK(preset IN ('custom','gmail','outlook','zoho','cpanel')),
    default_sender INTEGER NOT NULL DEFAULT 0 CHECK(default_sender IN (0,1)),
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE UNIQUE INDEX one_default_sender ON email_accounts(default_sender) WHERE default_sender=1;
CREATE TABLE email_endpoints (
    account_id INTEGER NOT NULL REFERENCES email_accounts(id) ON DELETE CASCADE,
    protocol TEXT NOT NULL CHECK(protocol IN ('smtp','imap')),
    host TEXT NOT NULL,
    port INTEGER NOT NULL CHECK(port BETWEEN 1 AND 65535),
    security TEXT NOT NULL CHECK(security IN ('tls','start_tls')),
    username TEXT NOT NULL,
    credential_slot TEXT UNIQUE,
    health TEXT NOT NULL DEFAULT 'configured' CHECK(health IN ('configured','verified','failed','unknown')),
    last_verified_at_ms INTEGER,
    last_test_at_ms INTEGER,
    failure TEXT,
    capabilities TEXT NOT NULL DEFAULT '',
    PRIMARY KEY(account_id,protocol)
) STRICT;
CREATE TABLE credential_cleanup (
    slot TEXT PRIMARY KEY NOT NULL
) STRICT;
