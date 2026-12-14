CREATE TABLE lead_stages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    code TEXT UNIQUE,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE,
    position INTEGER NOT NULL CHECK(position BETWEEN 1 AND 1000)
) STRICT;
INSERT INTO lead_stages(code,name,position) VALUES
 ('new','New',10),('contacted','Contacted',20),('replied','Replied',30),
 ('interested','Interested',40),('meeting','Meeting scheduled',50),
 ('proposal','Proposal under review',60),('negotiation','Negotiation',70),
 ('converted','Converted',80),('not_interested','Not interested',90),
 ('lost','Closed lost',100),('do_not_contact','Do not contact',110);
CREATE TRIGGER lead_stage_identity BEFORE UPDATE OF code ON lead_stages
 BEGIN SELECT RAISE(ABORT,'stable stage identity'); END;
CREATE TRIGGER lead_stage_safety BEFORE UPDATE ON lead_stages WHEN old.code='do_not_contact'
 BEGIN SELECT RAISE(ABORT,'protected safety stage'); END;
CREATE TRIGGER lead_stage_seeded BEFORE DELETE ON lead_stages WHEN old.code IS NOT NULL
 BEGIN SELECT RAISE(ABORT,'retained stage'); END;

CREATE TABLE leads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    contact_id INTEGER REFERENCES contacts(id) ON DELETE SET NULL,
    email_key TEXT NOT NULL,
    manual_name TEXT NOT NULL DEFAULT '',
    manual_organization TEXT NOT NULL DEFAULT '',
    title TEXT NOT NULL,
    opportunity_key TEXT NOT NULL,
    campaign_id INTEGER REFERENCES campaigns(id) ON DELETE RESTRICT,
    stage_id INTEGER NOT NULL REFERENCES lead_stages(id),
    review_required INTEGER NOT NULL DEFAULT 0 CHECK(review_required IN (0,1)),
    created_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE UNIQUE INDEX lead_opportunity ON leads(email_key,coalesce(campaign_id,0),opportunity_key);
CREATE INDEX lead_contact ON leads(contact_id);
CREATE INDEX lead_updated ON leads(updated_ms DESC,id DESC);
CREATE INDEX lead_stage_updated ON leads(stage_id,updated_ms DESC,id DESC);
CREATE INDEX lead_created ON leads(created_ms);

CREATE TABLE lead_stage_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    lead_id INTEGER NOT NULL REFERENCES leads(id),
    from_stage_id INTEGER REFERENCES lead_stages(id),
    to_stage_id INTEGER NOT NULL REFERENCES lead_stages(id),
    changed_ms INTEGER NOT NULL,
    source TEXT NOT NULL CHECK(source IN ('operator','confirmed_reply'))
) STRICT;
CREATE INDEX lead_history_page ON lead_stage_history(lead_id,id DESC);
CREATE INDEX lead_history_trends ON lead_stage_history(to_stage_id,changed_ms,lead_id);
CREATE TABLE lead_notes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    lead_id INTEGER NOT NULL REFERENCES leads(id),
    body TEXT NOT NULL,
    created_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX lead_notes_page ON lead_notes(lead_id,id DESC);
CREATE TABLE lead_activity (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    lead_id INTEGER NOT NULL REFERENCES leads(id),
    kind TEXT NOT NULL,
    occurred_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX lead_activity_page ON lead_activity(lead_id,id DESC);
CREATE INDEX lead_activity_recent ON lead_activity(occurred_ms DESC,id DESC);

CREATE TABLE lead_attributions (
    lead_id INTEGER NOT NULL REFERENCES leads(id),
    campaign_id INTEGER NOT NULL REFERENCES campaigns(id),
    source TEXT NOT NULL CHECK(source IN ('campaign','conversation','confirmed_reply')),
    linked_ms INTEGER NOT NULL,
    PRIMARY KEY(lead_id,campaign_id)
) STRICT;
CREATE INDEX lead_attribution_campaign ON lead_attributions(campaign_id,lead_id);
CREATE TABLE lead_conversations (
    lead_id INTEGER NOT NULL REFERENCES leads(id),
    conversation_id INTEGER NOT NULL REFERENCES inbox_conversations(id),
    PRIMARY KEY(lead_id,conversation_id)
) STRICT;
CREATE TABLE opportunity_values (
    lead_id INTEGER NOT NULL REFERENCES leads(id),
    kind TEXT NOT NULL CHECK(kind IN ('estimated','confirmed','received')),
    currency TEXT NOT NULL CHECK(currency IN ('NPR','USD','GBP','EUR','AUD')),
    minor INTEGER NOT NULL CHECK(minor BETWEEN 0 AND 100000000000),
    PRIMARY KEY(lead_id,kind)
) STRICT;

CREATE TABLE crm_tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    lead_id INTEGER REFERENCES leads(id),
    contact_id INTEGER REFERENCES contacts(id) ON DELETE SET NULL,
    kind TEXT NOT NULL CHECK(kind IN ('call','review_reply','quotation','information','arrange_meeting','manual_follow_up','custom')),
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    due_date TEXT NOT NULL,
    due_time TEXT,
    timezone TEXT NOT NULL,
    due_ms INTEGER NOT NULL,
    priority TEXT NOT NULL CHECK(priority IN ('low','normal','high')),
    status TEXT NOT NULL CHECK(status IN ('open','completed','cancelled')),
    completed_ms INTEGER,
    reminder INTEGER NOT NULL CHECK(reminder IN (0,1)),
    remind_ms INTEGER NOT NULL,
    reminded_ms INTEGER,
    created_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX crm_task_due ON crm_tasks(status,due_ms,id);
CREATE INDEX crm_task_lead ON crm_tasks(lead_id,status,due_ms,id);
CREATE INDEX crm_task_completion ON crm_tasks(status,completed_ms DESC,id DESC);
CREATE INDEX crm_task_reminder ON crm_tasks(remind_ms,id) WHERE status='open' AND reminder=1 AND reminded_ms IS NULL;

CREATE TABLE crm_meetings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    calendar_uid TEXT NOT NULL UNIQUE DEFAULT (lower(hex(randomblob(16)))),
    lead_id INTEGER NOT NULL REFERENCES leads(id),
    title TEXT NOT NULL,
    date TEXT NOT NULL,
    time TEXT NOT NULL,
    timezone TEXT NOT NULL,
    starts_ms INTEGER NOT NULL,
    duration_minutes INTEGER NOT NULL CHECK(duration_minutes BETWEEN 5 AND 1440),
    location TEXT NOT NULL,
    notes TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('scheduled','completed','cancelled','rescheduled')),
    created_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX crm_meeting_schedule ON crm_meetings(starts_ms,id);
CREATE INDEX crm_meeting_lead ON crm_meetings(lead_id,starts_ms,id);
CREATE TABLE crm_saved_views (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE,
    configuration TEXT NOT NULL CHECK(json_valid(configuration))
) STRICT;
CREATE TABLE operations_preferences (
    id INTEGER PRIMARY KEY CHECK(id=1),
    timezone TEXT NOT NULL DEFAULT 'UTC',
    currency TEXT NOT NULL DEFAULT 'NPR' CHECK(currency IN ('NPR','USD','GBP','EUR','AUD')),
    date_format TEXT NOT NULL DEFAULT 'locale' CHECK(date_format IN ('locale','iso')),
    reminders INTEGER NOT NULL DEFAULT 1 CHECK(reminders IN (0,1)),
    auto_reply_leads INTEGER NOT NULL DEFAULT 0 CHECK(auto_reply_leads IN (0,1)),
    compact_cards INTEGER NOT NULL DEFAULT 1 CHECK(compact_cards IN (0,1)),
    lead_view TEXT NOT NULL DEFAULT 'board' CHECK(lead_view IN ('board','table')),
    sending_daily INTEGER NOT NULL DEFAULT 30 CHECK(sending_daily BETWEEN 1 AND 1000),
    sending_hourly INTEGER NOT NULL DEFAULT 10 CHECK(sending_hourly BETWEEN 1 AND sending_daily),
    sending_interval INTEGER NOT NULL DEFAULT 60 CHECK(sending_interval BETWEEN 15 AND 86400),
    inbox_days INTEGER NOT NULL DEFAULT 30 CHECK(inbox_days BETWEEN 7 AND 365),
    inbox_poll INTEGER NOT NULL DEFAULT 0 CHECK(inbox_poll=0 OR inbox_poll BETWEEN 2 AND 120),
    sequence_days INTEGER NOT NULL DEFAULT 4 CHECK(sequence_days BETWEEN 1 AND 30),
    sequence_unit TEXT NOT NULL DEFAULT 'business' CHECK(sequence_unit IN ('calendar','business'))
) STRICT;
INSERT INTO operations_preferences(id) VALUES(1);

CREATE INDEX operations_accepted ON delivery_jobs(accepted_at_ms,execution_id,email_key) WHERE accepted_at_ms IS NOT NULL;
CREATE INDEX operations_delivery_address ON delivery_jobs(email_key,accepted_at_ms) WHERE accepted_at_ms IS NOT NULL;
CREATE INDEX operations_delivery_account ON delivery_jobs(email_key,account_id,execution_id);
CREATE INDEX operations_inbox_events ON inbox_messages(classification,confidence,received_ms,outgoing_job_id);
CREATE INDEX operations_reply_review ON inbox_messages(classification,received_ms DESC,id DESC) WHERE reviewed=0;
CREATE INDEX operations_opt_out ON inbox_opt_outs(occurred_at_ms,email_key);
