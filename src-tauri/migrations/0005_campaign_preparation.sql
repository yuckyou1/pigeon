CREATE TABLE account_preparation_limits (
    account_id INTEGER PRIMARY KEY REFERENCES email_accounts(id) ON DELETE CASCADE,
    daily INTEGER NOT NULL CHECK(daily BETWEEN 1 AND 1000),
    hourly INTEGER NOT NULL CHECK(hourly BETWEEN 1 AND daily),
    interval_seconds INTEGER NOT NULL CHECK(interval_seconds BETWEEN 15 AND 86400)
) STRICT;

CREATE TABLE campaigns (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    body TEXT NOT NULL CHECK(json_valid(body)),
    template_version_id INTEGER REFERENCES template_versions(id),
    revision INTEGER NOT NULL DEFAULT 1,
    editable INTEGER NOT NULL DEFAULT 1 CHECK(editable IN (0,1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
    step INTEGER NOT NULL CHECK(step BETWEEN 1 AND 6),
    updated_at_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE campaign_audiences (
    campaign_id INTEGER PRIMARY KEY REFERENCES campaigns(id) ON DELETE CASCADE,
    selection TEXT NOT NULL CHECK(json_valid(selection))
) STRICT;

CREATE TABLE campaign_draft_attachments (
    campaign_id INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position >= 0),
    digest TEXT NOT NULL REFERENCES attachment_blobs(digest),
    display_name TEXT NOT NULL,
    PRIMARY KEY(campaign_id,position),
    UNIQUE(campaign_id,digest)
) STRICT;
CREATE INDEX campaign_draft_blob ON campaign_draft_attachments(digest);

CREATE TABLE campaign_validation_results (
    campaign_id INTEGER PRIMARY KEY REFERENCES campaigns(id) ON DELETE CASCADE,
    draft_revision INTEGER NOT NULL,
    digest TEXT NOT NULL CHECK(length(digest)=64),
    ready INTEGER NOT NULL CHECK(ready IN (0,1)),
    result TEXT NOT NULL CHECK(json_valid(result)),
    validated_at_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE campaign_validation_recipients (
    campaign_id INTEGER NOT NULL REFERENCES campaign_validation_results(campaign_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position >= 0),
    result TEXT NOT NULL CHECK(json_valid(result)),
    eligible INTEGER NOT NULL CHECK(eligible IN (0,1)),
    has_issues INTEGER NOT NULL CHECK(has_issues IN (0,1)),
    PRIMARY KEY(campaign_id,position)
) STRICT;
CREATE INDEX campaign_recipient_issues ON campaign_validation_recipients(campaign_id,has_issues,position);

CREATE TABLE campaign_revisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    campaign_id INTEGER NOT NULL REFERENCES campaigns(id),
    version INTEGER NOT NULL,
    draft_revision INTEGER NOT NULL,
    template_version_id INTEGER REFERENCES template_versions(id),
    renderer_version INTEGER NOT NULL,
    digest TEXT NOT NULL CHECK(length(digest)=64),
    frozen TEXT NOT NULL CHECK(json_valid(frozen)),
    validation TEXT NOT NULL CHECK(json_valid(validation)),
    validated_at_ms INTEGER NOT NULL,
    prepared_at_ms INTEGER NOT NULL,
    sealed INTEGER NOT NULL DEFAULT 0 CHECK(sealed IN (0,1)),
    UNIQUE(campaign_id,version),
    UNIQUE(campaign_id,draft_revision)
) STRICT;

CREATE TABLE campaign_recipients (
    revision_id INTEGER NOT NULL REFERENCES campaign_revisions(id),
    position INTEGER NOT NULL CHECK(position >= 0),
    email_key TEXT NOT NULL,
    eligible INTEGER NOT NULL CHECK(eligible IN (0,1)),
    summary TEXT NOT NULL CHECK(json_valid(summary)),
    render_context TEXT NOT NULL CHECK(json_valid(render_context)),
    PRIMARY KEY(revision_id,position)
) STRICT;
CREATE UNIQUE INDEX campaign_eligible_recipient ON campaign_recipients(revision_id,email_key) WHERE eligible=1;

CREATE TABLE campaign_revision_attachments (
    revision_id INTEGER NOT NULL REFERENCES campaign_revisions(id),
    position INTEGER NOT NULL CHECK(position >= 0),
    digest TEXT NOT NULL REFERENCES attachment_blobs(digest),
    display_name TEXT NOT NULL,
    PRIMARY KEY(revision_id,position),
    UNIQUE(revision_id,digest)
) STRICT;
CREATE INDEX campaign_revision_blob ON campaign_revision_attachments(digest);

CREATE TRIGGER campaign_revision_immutable BEFORE UPDATE ON campaign_revisions WHEN old.sealed=1
BEGIN SELECT RAISE(ABORT,'immutable campaign revision'); END;
CREATE TRIGGER campaign_revision_no_delete BEFORE DELETE ON campaign_revisions
BEGIN SELECT RAISE(ABORT,'immutable campaign revision'); END;
CREATE TRIGGER campaign_recipient_immutable BEFORE UPDATE ON campaign_recipients
BEGIN SELECT RAISE(ABORT,'immutable recipient'); END;
CREATE TRIGGER campaign_recipient_no_delete BEFORE DELETE ON campaign_recipients
BEGIN SELECT RAISE(ABORT,'immutable recipient'); END;
CREATE TRIGGER campaign_recipient_sealed BEFORE INSERT ON campaign_recipients
WHEN EXISTS(SELECT 1 FROM campaign_revisions WHERE id=new.revision_id AND sealed=1)
BEGIN SELECT RAISE(ABORT,'immutable campaign audience'); END;
CREATE TRIGGER campaign_attachment_immutable BEFORE UPDATE ON campaign_revision_attachments
BEGIN SELECT RAISE(ABORT,'immutable campaign attachment'); END;
CREATE TRIGGER campaign_attachment_no_delete BEFORE DELETE ON campaign_revision_attachments
BEGIN SELECT RAISE(ABORT,'immutable campaign attachment'); END;
CREATE TRIGGER campaign_attachment_sealed BEFORE INSERT ON campaign_revision_attachments
WHEN EXISTS(SELECT 1 FROM campaign_revisions WHERE id=new.revision_id AND sealed=1)
BEGIN SELECT RAISE(ABORT,'immutable campaign attachments'); END;
