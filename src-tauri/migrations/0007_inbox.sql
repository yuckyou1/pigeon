CREATE TABLE inbox_settings (
    account_id INTEGER PRIMARY KEY,
    revision INTEGER NOT NULL DEFAULT 1,
    history_days INTEGER NOT NULL CHECK(history_days BETWEEN 7 AND 365),
    poll_minutes INTEGER NOT NULL CHECK(poll_minutes=0 OR poll_minutes BETWEEN 2 AND 120),
    generation INTEGER NOT NULL DEFAULT 0,
    account_revision INTEGER,
    server_key TEXT,
    state TEXT NOT NULL DEFAULT 'idle' CHECK(state IN ('idle','syncing','healthy','failed','cancelled','coverage_review')),
    last_success_ms INTEGER,
    run_started_ms INTEGER,
    next_poll_ms INTEGER NOT NULL DEFAULT 0,
    failure TEXT
) STRICT;

CREATE TABLE inbox_mailboxes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES inbox_settings(account_id),
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('inbound','sent')),
    tracked INTEGER NOT NULL CHECK(tracked IN (0,1)),
    uid_validity INTEGER,
    last_uid INTEGER NOT NULL DEFAULT 0 CHECK(last_uid>=0),
    high_water INTEGER,
    coverage_from_ms INTEGER,
    backfill_until INTEGER NOT NULL DEFAULT 0,
    reset_pending INTEGER NOT NULL DEFAULT 0 CHECK(reset_pending IN (0,1)),
    finished_generation INTEGER,
    UNIQUE(account_id,name)
) STRICT;
CREATE INDEX inbox_active_mailboxes ON inbox_mailboxes(account_id,tracked,id);

CREATE TABLE inbox_mailbox_epochs (
    mailbox_id INTEGER NOT NULL REFERENCES inbox_mailboxes(id),
    server_key TEXT NOT NULL,
    uid_validity INTEGER NOT NULL,
    observed_at_ms INTEGER NOT NULL,
    superseded_at_ms INTEGER,
    PRIMARY KEY(mailbox_id,server_key,uid_validity)
) WITHOUT ROWID, STRICT;

CREATE TABLE inbox_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES inbox_settings(account_id),
    content_key TEXT NOT NULL CHECK(length(content_key)=64),
    message_id TEXT,
    sender_key TEXT,
    subject TEXT NOT NULL,
    received_ms INTEGER NOT NULL,
    observed_ms INTEGER NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('inbound','sent')),
    payload TEXT NOT NULL CHECK(json_valid(payload)),
    classification TEXT NOT NULL,
    confidence TEXT NOT NULL CHECK(confidence IN ('confirmed','probable','ambiguous','unrelated')),
    outgoing_job_id INTEGER REFERENCES delivery_jobs(id),
    reason TEXT NOT NULL,
    reviewed INTEGER NOT NULL DEFAULT 0 CHECK(reviewed IN (0,1)),
    UNIQUE(account_id,content_key)
) STRICT;
CREATE INDEX inbox_message_page ON inbox_messages(account_id,id DESC);
CREATE INDEX inbox_message_class_page ON inbox_messages(account_id,classification,id DESC);
CREATE INDEX inbox_linked_message ON inbox_messages(outgoing_job_id,id) WHERE outgoing_job_id IS NOT NULL;
CREATE INDEX inbox_message_identifier ON inbox_messages(account_id,message_id) WHERE message_id IS NOT NULL;
CREATE INDEX inbox_provider_thread ON inbox_messages(account_id,json_extract(payload,'$.providerThread'))
    WHERE outgoing_job_id IS NOT NULL;

CREATE TABLE inbox_conversations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL,
    root_job_id INTEGER NOT NULL UNIQUE REFERENCES delivery_jobs(id),
    created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX inbox_conversation_account ON inbox_conversations(account_id,id DESC);

CREATE TABLE inbox_conversation_jobs (
    job_id INTEGER PRIMARY KEY REFERENCES delivery_jobs(id),
    conversation_id INTEGER NOT NULL REFERENCES inbox_conversations(id)
) STRICT;
CREATE INDEX inbox_conversation_outgoing ON inbox_conversation_jobs(conversation_id,job_id);

CREATE TABLE inbox_conversation_messages (
    message_id INTEGER PRIMARY KEY REFERENCES inbox_messages(id),
    conversation_id INTEGER NOT NULL REFERENCES inbox_conversations(id)
) STRICT;
CREATE INDEX inbox_conversation_incoming ON inbox_conversation_messages(conversation_id,message_id DESC);

CREATE TABLE inbox_followup_signals (
    conversation_id INTEGER NOT NULL REFERENCES inbox_conversations(id),
    message_id INTEGER NOT NULL REFERENCES inbox_messages(id),
    kind TEXT NOT NULL CHECK(kind IN ('reply','bounce','opt_out','review')),
    occurred_ms INTEGER NOT NULL,
    resolved INTEGER NOT NULL DEFAULT 0 CHECK(resolved IN (0,1)),
    PRIMARY KEY(conversation_id,message_id,kind)
) WITHOUT ROWID, STRICT;

CREATE TABLE inbox_observations (
    mailbox_id INTEGER NOT NULL,
    server_key TEXT NOT NULL,
    uid_validity INTEGER NOT NULL,
    uid INTEGER NOT NULL CHECK(uid>0),
    message_id INTEGER NOT NULL REFERENCES inbox_messages(id),
    FOREIGN KEY(mailbox_id,server_key,uid_validity) REFERENCES inbox_mailbox_epochs(mailbox_id,server_key,uid_validity),
    PRIMARY KEY(mailbox_id,server_key,uid_validity,uid)
) WITHOUT ROWID, STRICT;

CREATE TABLE inbox_correlations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL REFERENCES inbox_messages(id),
    job_id INTEGER REFERENCES delivery_jobs(id),
    classification TEXT NOT NULL,
    confidence TEXT NOT NULL,
    evidence TEXT NOT NULL,
    actor TEXT NOT NULL CHECK(actor IN ('sync','operator')),
    occurred_at_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX inbox_correlation_message ON inbox_correlations(message_id,id);

CREATE TABLE inbox_delivery_notices (
    message_id INTEGER PRIMARY KEY REFERENCES inbox_messages(id),
    job_id INTEGER NOT NULL REFERENCES delivery_jobs(id),
    disposition TEXT NOT NULL CHECK(disposition IN ('permanent','temporary')),
    status TEXT NOT NULL,
    occurred_at_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE inbox_opt_outs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER UNIQUE REFERENCES inbox_messages(id),
    email_key TEXT NOT NULL,
    source TEXT NOT NULL CHECK(source IN ('reply','operator')),
    occurred_at_ms INTEGER NOT NULL
) STRICT;
