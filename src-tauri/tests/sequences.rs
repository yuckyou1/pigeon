use std::{fs, path::Path, time::Instant};

use pigeon_core::{
    campaigns::{self, Audience, Content, Draft, SignatureMode},
    contacts::{DataError, DataResult},
    delivery::{self, Claim, Confirmation, Outcome, transport},
    inbox::{
        self,
        imap::{InboxSource, PartKind, RawMessage, RawPart, Selection},
    },
    personalization::{Body, Source},
    sequences::{self, Action, Approval, Change, DelayUnit, EnrollmentQuery, Step},
    storage::Profile,
    templates::{self, TemplateDraft},
};
use rusqlite::{Connection, params};
use serde_json::json;
use zeroize::Zeroizing;

fn at(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}
fn monday() -> i64 {
    at("2026-12-07T12:00:00Z")
}
fn owner() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn source(subject: &str, body: &str) -> Source {
    Source {
        subject: subject.into(),
        body: Body {
            plain: Some(body.into()),
            rich: json!({
                "type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":body}]}]
            }),
        },
        ..Source::default()
    }
}

fn create_account(db: &Connection) -> i64 {
    db.execute(
        "INSERT INTO email_accounts(display_name,sender_email,sender_name,reply_to,preset)
        VALUES('Fixture sender','outbound@example.test','Fixture','inbound@example.test','custom')",
        [],
    )
    .unwrap();
    let account = db.last_insert_rowid();
    db.execute("INSERT INTO email_endpoints(account_id,protocol,host,port,security,username,credential_slot)
        VALUES(?1,'smtp','localhost',465,'tls','outbound@example.test',?2),
        (?1,'imap','localhost',993,'tls','inbound@example.test',?3)",
        params![account, format!("synthetic-smtp-{account}"), format!("synthetic-imap-{account}")]).unwrap();
    account
}

struct Fixture {
    account: i64,
    campaign: i64,
    revision: i64,
    definition: i64,
    approval: Approval,
}

fn prepare(db: &mut Connection, root: &Path, count: u32) -> Fixture {
    let account = create_account(db);
    db.execute("WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<?1)
        INSERT INTO contacts(email,email_key,first_name,organization,created_at_ms,updated_at_ms)
        SELECT printf('office%05d@example.test',n),printf('office%05d@example.test',n),'आशा','Fixture school '||n,0,0 FROM numbers",
        [count]).unwrap();
    let campaign = campaigns::save(
        db,
        None,
        None,
        Draft {
            name: "Synthetic sequence campaign".into(),
            step: 6,
            template_version_id: None,
            attachments: vec![],
            audience: Audience {
                organization: "Fixture school".into(),
                ..Audience::default()
            },
            content: Content {
                account_id: Some(account),
                source: source("Proposal {{organization}}", "Initial for {{organization}}"),
                ..Content::default()
            },
        },
    )
    .unwrap();
    let validation = campaigns::validate(db, root, campaign.id, campaign.revision).unwrap();
    assert!(validation.ready);
    let revision =
        campaigns::finalize(db, root, campaign.id, campaign.revision, &validation.digest).unwrap();
    let template = templates::save(
        db,
        None,
        None,
        TemplateDraft {
            name: "Fixture follow-up".into(),
            category: String::new(),
            tags: vec![],
            signature_id: None,
            no_signature: false,
            attachments: vec![],
            source: source("Follow-up template", "Follow-up for {{organization}}"),
        },
    )
    .unwrap();
    let template = templates::create_version(db, template.id, template.revision, None)
        .unwrap()
        .versions[0]
        .id;
    let draft = sequences::Draft {
        name: "Synthetic sequence".into(),
        description: String::new(),
        opt_out_instruction: "Reply unsubscribe to opt out.".into(),
        steps: vec![
            Step {
                template_version_id: template,
                days: 1,
                unit: DelayUnit::Business,
                use_attachments: false,
                signature_mode: SignatureMode::Inherit,
                signature_id: None,
            },
            Step {
                template_version_id: template,
                days: 2,
                unit: DelayUnit::Calendar,
                use_attachments: false,
                signature_mode: SignatureMode::Inherit,
                signature_id: None,
            },
        ],
    };
    let record = sequences::save(db, None, None, draft, monday()).unwrap();
    let version = sequences::publish(db, root, record.id, record.revision, monday()).unwrap();
    assert_eq!(
        sequences::publish(db, root, record.id, record.revision, monday()).unwrap(),
        version
    );
    let review = sequences::review(db, root, campaign.id, revision.id, version).unwrap();
    Fixture {
        account,
        campaign: campaign.id,
        revision: revision.id,
        definition: record.id,
        approval: Approval {
            version_id: version,
            digest: review.digest,
            confirmed: true,
        },
    }
}

fn launch(db: &mut Connection, root: &Path, fixture: &Fixture) -> i64 {
    let review =
        delivery::launch_preview(db, fixture.campaign, fixture.revision, monday(), true).unwrap();
    let confirm = Confirmation {
        campaign_id: fixture.campaign,
        revision_id: fixture.revision,
        confirmation_key: owner(),
        previous_execution: review.previous_execution,
        eligible: review.eligible,
        digest: review.digest,
        responsible_use: true,
        confirm_repeat: false,
    };
    let id = delivery::launch_with_sequence(
        db,
        &confirm,
        monday(),
        true,
        Some((root, &fixture.approval)),
    )
    .unwrap();
    assert_eq!(
        delivery::launch_with_sequence(
            db,
            &confirm,
            monday(),
            true,
            Some((root, &fixture.approval))
        )
        .unwrap(),
        id
    );
    assert!(delivery::launch(db, &confirm, monday(), true).is_err());
    id
}

fn claim(db: &mut Connection, now: i64) -> Claim {
    delivery::claim(db, &owner(), now).unwrap().unwrap()
}

fn accept(db: &mut Connection, claim: &Claim, now: i64) {
    assert!(delivery::begin_submission(db, claim, now, 1000, 0).unwrap());
    delivery::finish(
        db,
        claim,
        &Outcome::Accepted {
            code: 250,
            queue_id: None,
        },
        now,
    )
    .unwrap();
}

fn next(db: &Connection, ordinal: u16) -> (i64, i64, String) {
    db.query_row("SELECT j.id,j.due_ms,j.message_id FROM sequence_followups f JOIN delivery_jobs j ON j.id=f.job_id
        WHERE f.ordinal=?1 ORDER BY j.id LIMIT 1", [ordinal], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap()
}

struct Mailbox(Vec<RawMessage>);
impl InboxSource for Mailbox {
    fn examine(&mut self, _: &str) -> DataResult<Selection> {
        Ok(Selection {
            validity: 4,
            highest_uid: self.0.last().map_or(0, |m| m.uid),
        })
    }
    fn search(&mut self, first: u32, last: u32, _: Option<i64>) -> DataResult<Vec<u32>> {
        Ok(self
            .0
            .iter()
            .map(|m| m.uid)
            .filter(|uid| (first..=last).contains(uid))
            .collect())
    }
    fn fetch(&mut self, uid: u32) -> DataResult<RawMessage> {
        let index = self
            .0
            .iter()
            .position(|m| m.uid == uid)
            .ok_or(DataError::Mailbox)?;
        let empty = RawMessage {
            uid,
            received_ms: 0,
            provider_thread: None,
            attachment_count: 0,
            header: vec![],
            parts: vec![],
        };
        Ok(std::mem::replace(&mut self.0[index], empty))
    }
}

fn refresh(
    db: &mut Connection,
    account: i64,
    now: i64,
    messages: Vec<RawMessage>,
) -> inbox::Status {
    inbox::synchronize(
        db,
        account,
        1,
        "synthetic-server",
        || Ok(Mailbox(messages)),
        || Ok(now),
    )
    .unwrap()
}

fn inbound(
    uid: u32,
    now: i64,
    sender: &str,
    subject: &str,
    headers: &str,
    body: &str,
) -> RawMessage {
    RawMessage { uid, received_ms: now, provider_thread: None, attachment_count: 0,
        header: format!("From: {sender}\r\nTo: inbound@example.test\r\nMessage-ID: <inbound-{uid}@example.test>\r\nSubject: {subject}\r\n{headers}\r\n").into_bytes(),
        parts: vec![RawPart { kind: PartKind::Plain, bytes: body.as_bytes().to_vec(), encoding: "8bit",
            charset: "utf-8".into(), truncated: false }] }
}

struct Vault;
impl pigeon_core::accounts::CredentialStore for Vault {
    fn put(&self, _: &str, _: &str) -> DataResult<()> {
        Ok(())
    }
    fn get(&self, _: &str) -> DataResult<Option<Zeroizing<String>>> {
        Ok(Some(Zeroizing::new("synthetic-password".into())))
    }
    fn remove(&self, _: &str) -> DataResult<()> {
        Ok(())
    }
}

#[test]
fn approved_steps_use_durable_queue_fresh_inbox_and_threaded_mime() {
    let temp = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    let fixture = prepare(db, temp.path(), 1);
    launch(db, temp.path(), &fixture);
    let immutable = db.execute(
        "UPDATE sequence_step_snapshots SET snapshot='{}' WHERE version_id=?1",
        [fixture.approval.version_id],
    );
    assert!(immutable.is_err());
    delivery::set_suspended(db, false, true, monday()).unwrap();
    let initial = claim(db, monday());
    accept(db, &initial, monday() + 60_000);
    let (followup, due, message) = next(db, 1);
    assert_eq!(due, at("2026-12-08T12:01:00Z"));
    assert!(delivery::claim(db, &owner(), due - 1).unwrap().is_none());
    assert_eq!(
        refresh(db, fixture.account, due - 61_000, vec![]).state,
        "healthy"
    );
    let held = claim(db, due);
    assert_eq!(held.job_id, followup);
    assert!(!delivery::begin_submission(db, &held, due, 1024, 0).unwrap());
    assert!(delivery::claim(db, &owner(), due + 1).unwrap().is_none());
    let now = due + 30_000;
    let next_claim = claim(db, now);
    assert_eq!(next_claim.message_id, message);
    assert_eq!(refresh(db, fixture.account, now, vec![]).state, "healthy");
    let loaded = transport::material(db, &Vault, &next_claim, temp.path()).unwrap();
    let thread = loaded.thread.as_ref().unwrap();
    assert_eq!(thread.parent, initial.message_id);
    assert_eq!(
        thread.references.as_slice(),
        std::slice::from_ref(&initial.message_id)
    );
    let wire = transport::compose_with_thread(
        &next_claim,
        &loaded.content,
        temp.path(),
        &loaded.limits,
        Some(thread),
    )
    .unwrap();
    let wire = String::from_utf8(wire.bytes().to_vec()).unwrap();
    assert!(wire.contains(&format!("In-Reply-To: {}", initial.message_id)));
    assert!(wire.contains(&format!("References: {}", initial.message_id)));
    assert!(wire.contains("Subject: Re: Proposal Fixture school 1"));
    assert_eq!(wire.matches("\r\nTo: ").count(), 1);
    accept(db, &next_claim, now);
    let (last, last_due, _) = next(db, 2);
    assert_eq!(last_due, at("2026-12-10T12:01:30Z"));
    let last_claim = claim(db, last_due);
    assert_eq!(last_claim.job_id, last);
    refresh(db, fixture.account, last_due, vec![]);
    let headers = transport::material(db, &Vault, &last_claim, temp.path())
        .unwrap()
        .thread
        .unwrap();
    assert_eq!(headers.parent, message);
    assert_eq!(headers.references, [initial.message_id, message]);
    accept(db, &last_claim, last_due);
    assert_eq!(
        sequences::counts(db, fixture.definition, last_due).unwrap()["completed"],
        1
    );
    assert_eq!(
        sequences::metrics(db, fixture.campaign)
            .unwrap()
            .follow_ups_accepted,
        2
    );
}

#[test]
fn reply_suppression_and_emergency_are_rechecked_after_claim() {
    let temp = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    let fixture = prepare(db, temp.path(), 1);
    launch(db, temp.path(), &fixture);
    delivery::set_suspended(db, false, true, monday()).unwrap();
    let first = claim(db, monday());
    accept(db, &first, monday());
    let (_, due, _) = next(db, 1);
    let sending = claim(db, due);
    let msg = inbound(
        1,
        due,
        "alternate@example.test",
        "Re: Proposal",
        &format!("In-Reply-To: {}\r\n", first.message_id),
        "Thank you.",
    );
    assert_eq!(
        refresh(db, fixture.account, due, vec![msg]).state,
        "healthy"
    );
    assert!(!delivery::begin_submission(db, &sending, due, 1000, 0).unwrap());
    assert_eq!(
        sequences::counts(db, fixture.definition, due).unwrap()["replied"],
        1
    );
    assert_eq!(
        sequences::metrics(db, fixture.campaign)
            .unwrap()
            .human_replies,
        1
    );
    let reservations: u32 = db
        .query_row("SELECT count(*) FROM delivery_reservations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(reservations, 1);
    delivery::set_suspended(db, true, true, due).unwrap();
    drop(profile);
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    delivery::recover(db, due).unwrap();
    inbox::recover(db).unwrap();
    assert!(delivery::control(db).unwrap().suspended);
    assert!(delivery::claim(db, &owner(), due + 1000).unwrap().is_none());
}

#[test]
fn suppression_emergency_and_uncertainty_prevent_late_followups() {
    let temp = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    let fixture = prepare(db, temp.path(), 2);
    launch(db, temp.path(), &fixture);
    delivery::set_suspended(db, false, true, monday()).unwrap();
    let one = claim(db, monday());
    accept(db, &one, monday());
    let two = claim(db, monday() + 121_000);
    accept(db, &two, monday() + 121_000);

    let (_, due, _) = next(db, 1);
    let waiting = claim(db, due);
    refresh(db, fixture.account, due, vec![]);
    pigeon_core::suppression::add(db, &waiting.email_key, "Fixture suppression after claim")
        .unwrap();
    assert!(!delivery::begin_submission(db, &waiting, due, 1000, 0).unwrap());
    let later = due + 121_000;
    let held = claim(db, later);
    refresh(db, fixture.account, later, vec![]);
    delivery::set_suspended(db, true, true, later).unwrap();
    assert!(!delivery::begin_submission(db, &held, later, 1000, 0).unwrap());
    delivery::set_suspended(db, false, true, later).unwrap();
    let uncertain = claim(db, later);
    assert_eq!(uncertain.job_id, held.job_id);
    refresh(db, fixture.account, later, vec![]);
    assert!(delivery::begin_submission(db, &uncertain, later, 1000, 0).unwrap());
    delivery::finish(
        db,
        &uncertain,
        &Outcome::Uncertain {
            reason: "fixture_final_reply_lost",
        },
        later,
    )
    .unwrap();
    let counts = sequences::counts(db, fixture.definition, later).unwrap();
    assert_eq!(counts["cancelled"], 1);
    assert_eq!(counts["review_required"], 1);
    let jobs: u32 = db
        .query_row(
            "SELECT count(*) FROM sequence_followups WHERE ordinal=2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(jobs, 0);
    assert!(
        delivery::claim(db, &owner(), later + 86_400_000)
            .unwrap()
            .is_none()
    );
}

#[test]
fn sequence_pause_skip_reschedule_and_stop_are_version_guarded() {
    let temp = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    let fixture = prepare(db, temp.path(), 1);
    launch(db, temp.path(), &fixture);
    delivery::set_suspended(db, false, true, monday()).unwrap();
    let first = claim(db, monday());
    accept(db, &first, monday());
    let (first_job, due, _) = next(db, 1);
    let enrollment = |db: &Connection| {
        sequences::enrollments(
            db,
            EnrollmentQuery {
                sequence_id: Some(fixture.definition),
                initial_job_id: None,
                after: None,
                search: String::new(),
            },
            monday(),
        )
        .unwrap()
        .remove(0)
    };
    let edit = |db: &mut Connection, action, at_ms| {
        let row = enrollment(db);
        sequences::change(
            db,
            Change {
                id: row.id,
                expected: row.revision,
                action,
                at_ms,
                confirmed: true,
            },
            monday(),
        )
        .unwrap();
    };
    edit(db, Action::Pause, None);
    assert!(delivery::claim(db, &owner(), due).unwrap().is_none());
    edit(db, Action::Resume, None);
    edit(db, Action::Reschedule, Some(due + 120_000));
    assert_eq!(next(db, 1).1, due + 120_000);
    edit(db, Action::Skip, None);
    assert_eq!(
        db.query_row(
            "SELECT state FROM delivery_jobs WHERE id=?1",
            [first_job],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "cancelled"
    );
    assert_eq!(enrollment(db).ordinal, 2);
    edit(db, Action::Stop, None);
    assert_eq!(enrollment(db).state, "cancelled");
}

#[test]
fn dsn_opt_out_automatic_and_ambiguous_signals_are_independent() {
    let temp = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    let fixture = prepare(db, temp.path(), 5);
    launch(db, temp.path(), &fixture);
    delivery::set_suspended(db, false, true, monday()).unwrap();
    let sent = (0..5)
        .map(|i| {
            let now = monday() + i * 121_000;
            let job = claim(db, now);
            accept(db, &job, now);
            job
        })
        .collect::<Vec<_>>();
    let now = monday() + 700_000;
    let direct = |i: usize| format!("In-Reply-To: {}\r\n", sent[i].message_id);
    let auto = inbound(
        1,
        now,
        &sent[0].email_key,
        "Out of office",
        &(direct(0) + "Auto-Submitted: auto-replied\r\n"),
        "Away.",
    );
    let unclear = inbound(
        2,
        now,
        &sent[1].email_key,
        "Re: Proposal",
        "",
        "A reply without headers.",
    );
    let opt = inbound(
        3,
        now,
        &sent[2].email_key,
        "Re: Proposal",
        &direct(2),
        "unsubscribe",
    );
    let mut bounce = inbound(
        4,
        now,
        "mailer-daemon@example.test",
        "Undelivered",
        "Content-Type: multipart/report; report-type=delivery-status; boundary=dsn\r\n",
        "Undelivered",
    );
    bounce.parts.extend([
        RawPart { kind: PartKind::DeliveryStatus, bytes: format!("Reporting-MTA: dns; example.test\r\n\r\nFinal-Recipient: rfc822; {}\r\nAction: failed\r\nStatus: 5.1.1\r\n", sent[3].email_key).into_bytes(),
            encoding: "8bit", charset: "utf-8".into(), truncated: false },
        RawPart { kind: PartKind::OriginalHeaders, bytes: format!("Message-ID: {}\r\n\r\n", sent[3].message_id).into_bytes(),
            encoding: "8bit", charset: "utf-8".into(), truncated: false },
    ]);
    let automatic = inbound(
        5,
        now,
        &sent[4].email_key,
        "Receipt",
        &(direct(4) + "Auto-Submitted: auto-generated\r\n"),
        "Received.",
    );
    refresh(
        db,
        fixture.account,
        now,
        vec![auto, unclear, opt, bounce, automatic],
    );
    let counts = sequences::counts(db, fixture.definition, now).unwrap();
    assert_eq!(counts["review_required"], 2);
    assert_eq!(counts["opted_out"], 1);
    assert_eq!(counts["bounced"], 1);
    assert_eq!(counts["waiting"], 1);
    let metrics = sequences::metrics(db, fixture.campaign).unwrap();
    assert_eq!(
        (
            metrics.automatic_replies,
            metrics.human_replies,
            metrics.bounces,
            metrics.opt_outs
        ),
        (2, 0, 1, 1)
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM suppressions", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        2
    );
    let second_account = create_account(db);
    refresh(
        db,
        second_account,
        now,
        vec![inbound(
            1,
            now,
            &sent[4].email_key,
            "Forged thread",
            &direct(4),
            "unsubscribe",
        )],
    );
    let cross: String = db
        .query_row(
            "SELECT classification FROM inbox_messages WHERE account_id=?1",
            [second_account],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cross, "unrelated");
}

#[test]
#[ignore = "explicit synthetic benchmark of 100 to 50,000 enrollments"]
fn benchmark_sequence_lifecycle() {
    let count: u32 = std::env::var("PIGEON_SEQUENCE_BENCH_COUNT")
        .unwrap()
        .parse()
        .unwrap();
    assert!([100, 1000, 10000, 50000].contains(&count));
    let temp = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    let fixture = prepare(db, temp.path(), count);
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    let before = fs::metadata(temp.path().join("workspace.sqlite3"))
        .unwrap()
        .len();
    let start = Instant::now();
    let execution = launch(db, temp.path(), &fixture);
    let create = start.elapsed();
    delivery::set_suspended(db, false, true, monday()).unwrap();
    let initial = claim(db, monday());
    assert!(delivery::begin_submission(db, &initial, monday(), 1000, 0).unwrap());
    let start = Instant::now();
    delivery::finish(
        db,
        &initial,
        &Outcome::Accepted {
            code: 250,
            queue_id: None,
        },
        monday(),
    )
    .unwrap();
    let queue = start.elapsed();
    let (pending, due, _) = next(db, 1);
    let start = Instant::now();
    let mut due_step = db.prepare_cached(
        "SELECT pending.id FROM delivery_executions e JOIN delivery_jobs pending ON pending.execution_id=e.id
         JOIN sequence_followups f ON f.job_id=pending.id JOIN sequence_enrollments n ON n.id=f.enrollment_id
         WHERE e.sequence_parent_id=?1 AND pending.due_ms<=?2 AND pending.state IN ('queued','scheduled','retry_wait')
           AND n.state IN ('waiting','follow_up_due','active') ORDER BY pending.due_ms,pending.id LIMIT 1",
    ).unwrap();
    for _ in 0..100 {
        assert_eq!(
            due_step
                .query_row(params![execution, due], |row| row.get::<_, i64>(0))
                .unwrap(),
            pending
        );
    }
    drop(due_step);
    let due_query = start.elapsed() / 100;
    let start = Instant::now();
    for _ in 0..100 {
        let pages = sequences::enrollments(
            db,
            EnrollmentQuery {
                sequence_id: Some(fixture.definition),
                initial_job_id: None,
                after: None,
                search: String::new(),
            },
            due,
        )
        .unwrap();
        assert_eq!(pages.len(), 51);
    }
    let due_page = start.elapsed() / 100;
    let sync_started = Instant::now();
    let mailbox = (1..=72)
        .map(|uid| {
            inbound(
                uid,
                due,
                "unrelated@example.test",
                "Synthetic message",
                "",
                "Fixture only",
            )
        })
        .collect();
    let result = refresh(db, fixture.account, due, mailbox);
    assert_eq!(result.state, "healthy");
    let incremental = sync_started.elapsed();
    let start = Instant::now();
    let reply = inbound(
        73,
        due,
        &initial.email_key,
        "Re: Proposal",
        &format!("References: {}\r\n", initial.message_id),
        "Received.",
    );
    let placeholders = (1..=72).map(|uid| {
        inbound(
            uid,
            due,
            "unrelated@example.test",
            "Synthetic message",
            "",
            "Fixture only",
        )
    });
    refresh(
        db,
        fixture.account,
        due,
        placeholders.chain(std::iter::once(reply)).collect(),
    );
    let correlation = start.elapsed();
    let start = Instant::now();
    for _ in 0..100 {
        assert_eq!(
            inbox::messages(
                db,
                inbox::InboxQuery {
                    account_id: fixture.account,
                    before: None,
                    search: String::new(),
                    campaign_id: None,
                    classification: None
                }
            )
            .unwrap()
            .len(),
            51
        );
    }
    let page = start.elapsed() / 100;
    let start = Instant::now();
    delivery::execution_action(
        db,
        execution,
        "active",
        delivery::ExecutionAction::Cancel,
        due,
    )
    .unwrap();
    let cancel = start.elapsed();
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    let after = fs::metadata(temp.path().join("workspace.sqlite3"))
        .unwrap()
        .len();
    println!(
        "enrollments={count} launch_ms={:.3} due_query_ms={:.3} enrollment_page_ms={:.3} inbox_72_ms={:.3} reply_ms={:.3} inbox_page_ms={:.3} cancel_ms={:.3} step_queue_ms={:.3} growth_bytes={}",
        create.as_secs_f64() * 1000.0,
        due_query.as_secs_f64() * 1000.0,
        due_page.as_secs_f64() * 1000.0,
        incremental.as_secs_f64() * 1000.0,
        correlation.as_secs_f64() * 1000.0,
        page.as_secs_f64() * 1000.0,
        cancel.as_secs_f64() * 1000.0,
        queue.as_secs_f64() * 1000.0,
        after.saturating_sub(before)
    );
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::GetCurrentProcess,
        };
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let success = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
        assert_ne!(success, 0);
        println!(
            "enrollments={count} peak_working_set_mib={:.2}",
            counters.PeakWorkingSetSize as f64 / 1048576.0
        );
    }
}
