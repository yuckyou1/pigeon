CREATE TABLE dispatch_control (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    suspended INTEGER NOT NULL CHECK(suspended IN (0,1)),
    last_clock_ms INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO dispatch_control(singleton,suspended) VALUES(1,1);

CREATE TABLE delivery_accounts (
    account_id INTEGER PRIMARY KEY,
    timezone TEXT NOT NULL,
    paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN (0,1)),
    cooldown_ms INTEGER NOT NULL DEFAULT 0,
    last_submission_ms INTEGER,
    last_accepted_ms INTEGER,
    health TEXT NOT NULL DEFAULT 'configured'
) STRICT;

CREATE TABLE delivery_executions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    campaign_id INTEGER NOT NULL REFERENCES campaigns(id),
    revision_id INTEGER NOT NULL REFERENCES campaign_revisions(id),
    account_id INTEGER NOT NULL REFERENCES delivery_accounts(account_id),
    sequence INTEGER NOT NULL CHECK(sequence > 0),
    confirmation_key TEXT NOT NULL UNIQUE CHECK(length(confirmation_key)=36),
    confirmation_digest TEXT NOT NULL CHECK(length(confirmation_digest)=64),
    config_fingerprint TEXT NOT NULL CHECK(length(config_fingerprint)=64),
    policy TEXT NOT NULL CHECK(json_valid(policy)),
    state TEXT NOT NULL CHECK(state IN ('active','paused','cancelled','complete')),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    scheduler_after_ms INTEGER NOT NULL DEFAULT 0,
    UNIQUE(revision_id,sequence),
    UNIQUE(id,revision_id,account_id)
) STRICT;
CREATE INDEX delivery_execution_campaign ON delivery_executions(campaign_id,id DESC);
CREATE INDEX delivery_execution_ready ON delivery_executions(scheduler_after_ms,id) WHERE state='active';
CREATE UNIQUE INDEX delivery_execution_active ON delivery_executions(revision_id) WHERE state IN ('active','paused');

CREATE TABLE delivery_jobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    execution_id INTEGER NOT NULL,
    revision_id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    position INTEGER NOT NULL,
    email_key TEXT NOT NULL,
    message_id TEXT NOT NULL UNIQUE,
    state TEXT NOT NULL CHECK(state IN ('queued','scheduled','sending','accepted','retry_wait','failed','uncertain','suppressed','cancelled','bounced')),
    due_ms INTEGER NOT NULL,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    retry_count INTEGER NOT NULL DEFAULT 0,
    accepted_at_ms INTEGER,
    last_code INTEGER CHECK(last_code BETWEEN 200 AND 599),
    reason TEXT,
    FOREIGN KEY(execution_id,revision_id,account_id) REFERENCES delivery_executions(id,revision_id,account_id),
    FOREIGN KEY(revision_id,position) REFERENCES campaign_recipients(revision_id,position),
    UNIQUE(execution_id,position),
    UNIQUE(execution_id,email_key)
) STRICT;
CREATE INDEX delivery_job_due ON delivery_jobs(execution_id,due_ms,id) WHERE state IN ('queued','scheduled','retry_wait');
CREATE INDEX delivery_job_summary ON delivery_jobs(execution_id,state,id);
CREATE INDEX delivery_job_suppression ON delivery_jobs(email_key) WHERE state IN ('queued','scheduled','retry_wait');
CREATE UNIQUE INDEX delivery_job_account_owner ON delivery_jobs(account_id) WHERE state='sending';

CREATE TABLE delivery_attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id INTEGER NOT NULL REFERENCES delivery_jobs(id),
    generation INTEGER NOT NULL,
    owner TEXT NOT NULL,
    started_at_ms INTEGER NOT NULL,
    submission_at_ms INTEGER,
    finished_at_ms INTEGER,
    outcome TEXT CHECK(outcome IN ('accepted','retry_wait','failed','uncertain','suppressed','cancelled','released')),
    reason TEXT,
    smtp_code INTEGER CHECK(smtp_code BETWEEN 200 AND 599),
    provider_queue_id TEXT CHECK(length(provider_queue_id)<=80),
    UNIQUE(job_id,generation),
    CHECK((finished_at_ms IS NULL)=(outcome IS NULL))
) STRICT;
CREATE UNIQUE INDEX delivery_attempt_owned ON delivery_attempts(job_id) WHERE finished_at_ms IS NULL;
CREATE INDEX delivery_attempt_history ON delivery_attempts(job_id,id DESC);

CREATE TABLE delivery_reservations (
    attempt_id INTEGER PRIMARY KEY REFERENCES delivery_attempts(id),
    account_id INTEGER NOT NULL REFERENCES delivery_accounts(account_id),
    reservation_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX delivery_counter_window ON delivery_reservations(account_id,reservation_ms);

CREATE TABLE operational_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    occurred_at_ms INTEGER NOT NULL,
    severity TEXT NOT NULL CHECK(severity IN ('info','warning','error')),
    category TEXT NOT NULL CHECK(category IN ('campaign','job','account','dispatch','recovery')),
    code TEXT NOT NULL,
    campaign_id INTEGER,
    execution_id INTEGER,
    job_id INTEGER,
    account_id INTEGER,
    smtp_code INTEGER
) STRICT;
CREATE INDEX operational_event_category ON operational_events(category,id DESC);
INSERT INTO operational_events(occurred_at_ms,severity,category,code,campaign_id)
SELECT prepared_at_ms,'info','campaign','revision_prepared',campaign_id FROM campaign_revisions WHERE sealed=1 ORDER BY id;

CREATE TRIGGER delivery_job_identity BEFORE UPDATE OF execution_id,revision_id,account_id,position,email_key,message_id ON delivery_jobs
BEGIN SELECT RAISE(ABORT,'immutable delivery identity'); END;

CREATE TRIGGER delivery_job_transition BEFORE UPDATE OF state ON delivery_jobs
WHEN old.state<>new.state AND NOT (
    (old.state IN ('queued','scheduled','retry_wait') AND new.state IN ('scheduled','sending','suppressed','cancelled'))
    OR (old.state='sending' AND new.state IN ('queued','accepted','retry_wait','failed','uncertain','suppressed','cancelled'))
    OR (old.state IN ('failed','uncertain') AND new.state IN ('queued','accepted','cancelled'))
    OR (old.state='accepted' AND new.state='bounced')
)
BEGIN SELECT RAISE(ABORT,'invalid delivery transition'); END;

CREATE TRIGGER delivery_attempt_boundary BEFORE UPDATE OF submission_at_ms ON delivery_attempts
WHEN old.submission_at_ms IS NOT NULL OR old.finished_at_ms IS NOT NULL
BEGIN SELECT RAISE(ABORT,'immutable submission boundary'); END;

CREATE TRIGGER delivery_attempt_closed BEFORE UPDATE ON delivery_attempts WHEN old.finished_at_ms IS NOT NULL
BEGIN SELECT RAISE(ABORT,'immutable closed attempt'); END;

CREATE TRIGGER delivery_suppress_pending AFTER INSERT ON suppressions
BEGIN
    INSERT INTO operational_events(occurred_at_ms,severity,category,code,campaign_id,execution_id,job_id,account_id)
    SELECT new.added_at_ms,'warning','job','recipient_suppressed',e.campaign_id,j.execution_id,j.id,j.account_id
    FROM delivery_jobs j JOIN delivery_executions e ON e.id=j.execution_id
    WHERE j.email_key=new.email_key AND j.state IN ('queued','scheduled','retry_wait');
    UPDATE delivery_jobs SET state='suppressed',reason='recipient_suppressed'
    WHERE email_key=new.email_key AND state IN ('queued','scheduled','retry_wait');
END;
