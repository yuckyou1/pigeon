CREATE TABLE sequence_definitions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
    revision INTEGER NOT NULL DEFAULT 1,
    draft TEXT NOT NULL CHECK(json_valid(draft)),
    updated_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE sequence_versions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sequence_id INTEGER NOT NULL REFERENCES sequence_definitions(id),
    version INTEGER NOT NULL CHECK(version>0),
    draft_revision INTEGER NOT NULL,
    definition TEXT NOT NULL CHECK(json_valid(definition)),
    created_ms INTEGER NOT NULL,
    UNIQUE(sequence_id,version),
    UNIQUE(sequence_id,draft_revision)
) STRICT;

CREATE TABLE sequence_step_snapshots (
    version_id INTEGER NOT NULL REFERENCES sequence_versions(id),
    ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 3),
    template_version_id INTEGER NOT NULL REFERENCES template_versions(id),
    snapshot TEXT NOT NULL CHECK(json_valid(snapshot)),
    PRIMARY KEY(version_id,ordinal)
) WITHOUT ROWID, STRICT;

CREATE TRIGGER sequence_version_frozen BEFORE UPDATE ON sequence_versions
BEGIN SELECT RAISE(ABORT,'immutable sequence version'); END;
CREATE TRIGGER sequence_snapshot_frozen BEFORE UPDATE ON sequence_step_snapshots
BEGIN SELECT RAISE(ABORT,'immutable sequence step'); END;
CREATE TRIGGER sequence_version_retained BEFORE DELETE ON sequence_versions
BEGIN SELECT RAISE(ABORT,'retained sequence version'); END;
CREATE TRIGGER sequence_snapshot_retained BEFORE DELETE ON sequence_step_snapshots
BEGIN SELECT RAISE(ABORT,'retained sequence step'); END;

ALTER TABLE delivery_executions ADD COLUMN sequence_parent_id INTEGER REFERENCES delivery_executions(id);
ALTER TABLE delivery_executions ADD COLUMN sequence_ordinal INTEGER CHECK(sequence_ordinal BETWEEN 1 AND 3);
DROP INDEX delivery_execution_active;
CREATE UNIQUE INDEX delivery_execution_active ON delivery_executions(revision_id)
    WHERE state IN ('active','paused') AND sequence_parent_id IS NULL;
CREATE UNIQUE INDEX delivery_execution_sequence_step ON delivery_executions(sequence_parent_id,sequence_ordinal)
    WHERE sequence_parent_id IS NOT NULL;

CREATE TABLE sequence_runs (
    execution_id INTEGER PRIMARY KEY REFERENCES delivery_executions(id),
    version_id INTEGER NOT NULL REFERENCES sequence_versions(id),
    approval_digest TEXT NOT NULL CHECK(length(approval_digest)=64),
    enrolled_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE sequence_enrollments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    execution_id INTEGER NOT NULL REFERENCES sequence_runs(execution_id),
    initial_job_id INTEGER NOT NULL UNIQUE REFERENCES delivery_jobs(id),
    email_key TEXT NOT NULL,
    account_id INTEGER NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('pending_initial','active','waiting','follow_up_due','paused','review_required',
        'replied','bounced','opted_out','completed','cancelled')),
    ordinal INTEGER NOT NULL DEFAULT 0 CHECK(ordinal BETWEEN 0 AND 3),
    due_ms INTEGER,
    reason TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1,
    updated_ms INTEGER NOT NULL,
    UNIQUE(execution_id,email_key)
) STRICT;
CREATE INDEX sequence_enrollment_progress ON sequence_enrollments(execution_id,state,due_ms,id);
CREATE INDEX sequence_enrollment_account ON sequence_enrollments(account_id,state,id);
CREATE INDEX sequence_enrollment_address ON sequence_enrollments(email_key,state,id);

CREATE TABLE sequence_followups (
    enrollment_id INTEGER NOT NULL REFERENCES sequence_enrollments(id),
    ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 3),
    job_id INTEGER NOT NULL UNIQUE REFERENCES delivery_jobs(id),
    parent_job_id INTEGER NOT NULL REFERENCES delivery_jobs(id),
    accepted_parent_ms INTEGER NOT NULL,
    planned_ms INTEGER NOT NULL,
    created_ms INTEGER NOT NULL,
    PRIMARY KEY(enrollment_id,ordinal)
) WITHOUT ROWID, STRICT;

CREATE TABLE sequence_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    enrollment_id INTEGER NOT NULL REFERENCES sequence_enrollments(id),
    state TEXT NOT NULL,
    code TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    occurred_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX sequence_events_enrollment ON sequence_events(enrollment_id,id DESC);

CREATE TRIGGER sequence_event_insert AFTER INSERT ON sequence_enrollments
BEGIN
    INSERT INTO sequence_events(enrollment_id,state,code,ordinal,occurred_ms)
    VALUES(new.id,new.state,new.reason,new.ordinal,new.updated_ms);
END;

CREATE TRIGGER sequence_enrollment_terminal BEFORE UPDATE OF state ON sequence_enrollments
WHEN old.state IN ('replied','bounced','opted_out','completed','cancelled') AND old.state<>new.state
BEGIN SELECT RAISE(ABORT,'terminal sequence enrollment'); END;

CREATE TRIGGER sequence_event_update AFTER UPDATE ON sequence_enrollments
WHEN old.state<>new.state OR old.ordinal<>new.ordinal OR old.due_ms IS NOT new.due_ms OR old.reason<>new.reason
BEGIN
    INSERT INTO sequence_events(enrollment_id,state,code,ordinal,occurred_ms)
    VALUES(new.id,new.state,new.reason,new.ordinal,new.updated_ms);
END;

CREATE TRIGGER sequence_suppress AFTER INSERT ON suppressions
BEGIN
    UPDATE sequence_enrollments SET
        state=CASE WHEN EXISTS(SELECT 1 FROM inbox_opt_outs WHERE email_key=new.email_key) THEN 'opted_out' ELSE 'cancelled' END,
        reason='recipient_suppressed',due_ms=NULL,revision=revision+1,updated_ms=new.added_at_ms
    WHERE email_key=new.email_key AND state NOT IN ('replied','bounced','opted_out','completed','cancelled');
END;

CREATE TRIGGER sequence_cancel_parent AFTER UPDATE OF state ON delivery_executions
WHEN old.state<>'cancelled' AND new.state='cancelled' AND new.sequence_parent_id IS NULL
BEGIN
    UPDATE sequence_enrollments SET state='cancelled',reason='campaign_cancelled',due_ms=NULL,
        revision=revision+1,updated_ms=new.updated_at_ms
    WHERE execution_id=new.id AND state NOT IN ('replied','bounced','opted_out','completed','cancelled');
    UPDATE delivery_executions SET state='cancelled',updated_at_ms=new.updated_at_ms
    WHERE sequence_parent_id=new.id AND state<>'cancelled';
    UPDATE delivery_jobs SET state='cancelled',reason='campaign_cancelled'
    WHERE execution_id IN (SELECT id FROM delivery_executions WHERE sequence_parent_id=new.id)
        AND state IN ('queued','scheduled','retry_wait');
END;
