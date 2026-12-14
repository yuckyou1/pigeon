use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use pigeon_core::{
    accounts::{Endpoint, Security},
    attachments::{self, Attachment},
    campaigns::{self, Audience, Content, Draft, Rate, Schedule},
    contacts::DataError,
    delivery::{
        self, Claim, Confirmation, ExecutionAction, JobQuery, Outcome, Resolution,
        schedule::{Policy, next_window},
        transport::{self, Submission},
    },
    personalization::{Body, Source},
    storage::Profile,
};
use rusqlite::{Connection, params};
use serde_json::json;

fn at(value: &str) -> i64 {
    value.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}
fn now() -> i64 {
    at("2026-12-07T12:00:00Z")
}
fn owner() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn contacts(db: &Connection, count: u32) {
    db.execute("WITH RECURSIVE numbers(n) AS(SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<?1)
        INSERT INTO contacts(email,email_key,first_name,organization,created_at_ms,updated_at_ms)
        SELECT printf('office%05d@example.test',n),printf('office%05d@example.test',n),'आशा','Fixture School '||n,0,0 FROM numbers",[count]).unwrap();
}

fn account(db: &Connection, port: u16) -> i64 {
    db.execute(
        "INSERT INTO email_accounts(display_name,sender_email,sender_name,reply_to,preset) VALUES
        ('Fixture sender','outbound@example.test','परीक्षण Sender','reply@example.test','custom')",
        [],
    )
    .unwrap();
    let id = db.last_insert_rowid();
    db.execute("INSERT INTO email_endpoints(account_id,protocol,host,port,security,username,credential_slot)
        VALUES(?1,'smtp','localhost',?2,'tls','outbound@example.test','synthetic-slot')",params![id,port]).unwrap();
    id
}

fn seal(
    db: &mut Connection,
    root: &Path,
    account: i64,
    attachments: Vec<Attachment>,
) -> (i64, i64) {
    let draft = Draft {
        name: "Fixture outreach".into(),
        step: 6,
        template_version_id: None,
        attachments,
        audience: Audience {
            organization: "Fixture School".into(),
            ..Audience::default()
        },
        content: Content {
            account_id: Some(account),
            source: Source {
                subject: "प्रस्ताव for {{organization}}".into(),
                body: Body {
                    rich: json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"नमस्ते {{first_name}}"}]}]}),
                    plain: Some("Plain: नमस्ते {{first_name}}".into()),
                },
                ..Source::default()
            },
            ..Content::default()
        },
    };
    let record = campaigns::save(db, None, None, draft).unwrap();
    let validation = campaigns::validate(db, root, record.id, record.revision).unwrap();
    assert!(validation.ready, "{:?}", validation.errors);
    let revision =
        campaigns::finalize(db, root, record.id, record.revision, &validation.digest).unwrap();
    (record.id, revision.id)
}

fn review(db: &Connection, keys: (i64, i64)) -> Confirmation {
    let plan = delivery::launch_preview(db, keys.0, keys.1, now(), true).unwrap();
    Confirmation {
        campaign_id: keys.0,
        revision_id: keys.1,
        confirmation_key: uuid::Uuid::new_v4().to_string(),
        digest: plan.digest,
        eligible: plan.eligible,
        previous_execution: plan.previous_execution,
        responsible_use: true,
        confirm_repeat: plan.previous_execution.is_some(),
    }
}

fn run(db: &mut Connection, path: &Path, count: u32) -> i64 {
    contacts(db, count);
    let sender = account(db, 465);
    let keys = seal(db, path, sender, vec![]);
    let input = review(db, keys);
    delivery::launch(db, &input, now(), true).unwrap()
}

fn job_state(db: &Connection, id: i64) -> String {
    db.query_row("SELECT state FROM delivery_jobs WHERE id=?1", [id], |r| {
        r.get(0)
    })
    .unwrap()
}

fn submit(db: &mut Connection, claim: &Claim, now: i64) {
    assert!(delivery::begin_submission(db, claim, now, 1024, 0).unwrap());
}

fn accepted() -> Outcome {
    Outcome::Accepted {
        code: 250,
        queue_id: Some("FIXTURE01".into()),
    }
}

#[test]
fn process_termination_at_delivery_boundaries_is_conservative() {
    const PROFILE: &str = "PIGEON_DELIVERY_CRASH_TEST_PROFILE";
    const BOUNDARY: &str = "PIGEON_DELIVERY_CRASH_TEST_BOUNDARY";
    if let Some(root) = std::env::var_os(PROFILE) {
        let root = Path::new(&root);
        let phase = std::env::var(BOUNDARY).unwrap();
        let mut profile = Profile::open(root).unwrap();
        let db = profile.connection_mut();
        let claim = delivery::claim(db, &owner(), now()).unwrap().unwrap();
        if phase != "claimed" {
            submit(db, &claim, now());
        }
        if phase == "accepted" {
            delivery::finish(db, &claim, &accepted(), now()).unwrap();
        }
        fs::write(root.join("boundary-ready"), claim.job_id.to_string()).unwrap();
        thread::sleep(Duration::from_secs(30));
        return;
    }

    for (phase, expected) in [
        ("claimed", "queued"),
        ("authorized", "uncertain"),
        ("accepted", "accepted"),
    ] {
        let root = tempfile::tempdir().unwrap();
        {
            let mut profile = Profile::open(root.path()).unwrap();
            let db = profile.connection_mut();
            run(db, root.path(), 1);
            delivery::set_suspended(db, false, true, now()).unwrap();
        }
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "process_termination_at_delivery_boundaries_is_conservative",
            ])
            .env(PROFILE, root.path())
            .env(BOUNDARY, phase)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let ready = root.path().join("boundary-ready");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        let marker = fs::read_to_string(ready);
        let terminated = child.kill();
        child.wait().unwrap();
        terminated.unwrap();
        let id = marker.unwrap().parse().unwrap();
        let mut reopened = Profile::open(root.path()).unwrap();
        let db = reopened.connection_mut();
        delivery::recover(db, now()).unwrap();
        assert!(delivery::control(db).unwrap().suspended);
        assert_eq!(job_state(db, id), expected, "{phase}");
        assert!(delivery::claim(db, &owner(), now()).unwrap().is_none());
        if phase != "claimed" {
            let later = now() + 600_000;
            delivery::set_suspended(db, false, true, later).unwrap();
            assert!(
                delivery::claim(db, &owner(), later).unwrap().is_none(),
                "{phase}"
            );
        }
    }
}

#[test]
fn transactional_launch_and_confirmation_key_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    contacts(db, 3);
    let account = account(db, 465);
    let keys = seal(db, dir.path(), account, vec![]);
    let mut input = review(db, keys);
    input.responsible_use = false;
    assert_eq!(
        delivery::launch(db, &input, now(), true).err(),
        Some(DataError::InvalidInput)
    );
    input.responsible_use = true;
    db.execute_batch(
        "CREATE TEMP TRIGGER injected_failure BEFORE INSERT ON delivery_jobs WHEN new.position=1
        BEGIN SELECT RAISE(ABORT,'fixture transaction failure'); END;",
    )
    .unwrap();
    assert!(delivery::launch(db, &input, now(), true).is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM delivery_executions", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM delivery_jobs", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER injected_failure").unwrap();
    let execution = delivery::launch(db, &input, now(), true).unwrap();
    assert_eq!(
        execution,
        delivery::launch(db, &input, now(), true).unwrap()
    );
    assert_eq!(
        db.query_row(
            "SELECT count(DISTINCT message_id) FROM delivery_jobs",
            [],
            |r| r.get::<_, u32>(0)
        )
        .unwrap(),
        3
    );
    let repeat = review(db, keys);
    assert_eq!(
        delivery::launch(db, &repeat, now(), true).err(),
        Some(DataError::Conflict)
    );
    let ids = delivery::jobs(
        db,
        &JobQuery {
            execution_id: execution,
            after_id: 0,
            search: String::new(),
            state: None,
        },
    )
    .unwrap();
    assert_eq!(ids.len(), 3);
    assert!(
        db.execute(
            "UPDATE delivery_jobs SET message_id='changed' WHERE id=?1",
            [ids[0].id]
        )
        .is_err()
    );
    assert!(
        db.execute(
            "UPDATE delivery_jobs SET state='accepted' WHERE id=?1",
            [ids[0].id]
        )
        .is_err()
    );
}

#[test]
fn launch_review_changes_and_campaign_reexecution_require_new_consent() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    contacts(db, 3);
    let account = account(db, 465);
    let keys = seal(db, dir.path(), account, vec![]);
    let old = review(db, keys);
    pigeon_core::suppression::add(db, "office00001@example.test", "fixture").unwrap();
    assert_eq!(
        delivery::launch(db, &old, now(), true).err(),
        Some(DataError::PreviewRequired)
    );
    let new = review(db, keys);
    assert_eq!(new.eligible, 2);
    let run = delivery::launch(db, &new, now(), true).unwrap();
    delivery::execution_action(db, run, "active", ExecutionAction::Cancel, now()).unwrap();
    let mut next = review(db, keys);
    assert_eq!(next.previous_execution, Some(run));
    next.confirm_repeat = false;
    assert_eq!(
        delivery::launch(db, &next, now(), true).err(),
        Some(DataError::InvalidInput)
    );
    next.confirm_repeat = true;
    assert_ne!(delivery::launch(db, &next, now(), true).unwrap(), run);
}

#[test]
fn ownership_pause_global_stop_and_late_suppression_are_checked_at_the_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    let run = run(db, dir.path(), 4);
    assert!(delivery::claim(db, &owner(), now()).unwrap().is_none());
    delivery::set_suspended(db, false, true, now()).unwrap();
    let first = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    assert!(delivery::claim(db, &owner(), now()).unwrap().is_none());
    let mut wrong = first.clone();
    wrong.owner = owner();
    assert!(delivery::begin_submission(db, &wrong, now(), 1, 0).is_err());
    pigeon_core::suppression::add(db, &first.email_key, "fixture").unwrap();
    assert!(!delivery::begin_submission(db, &first, now(), 1, 0).unwrap());
    assert_eq!(job_state(db, first.job_id), "suppressed");
    let second = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    delivery::execution_action(db, run, "active", ExecutionAction::Pause, now()).unwrap();
    assert!(!delivery::begin_submission(db, &second, now(), 1, 0).unwrap());
    assert_eq!(job_state(db, second.job_id), "queued");
    delivery::execution_action(db, run, "paused", ExecutionAction::Resume, now()).unwrap();
    let third = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    delivery::set_suspended(db, true, true, now()).unwrap();
    assert!(!delivery::begin_submission(db, &third, now(), 1, 0).unwrap());
    delivery::set_suspended(db, false, true, now()).unwrap();
    let cancelling = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    db.execute_batch(
        "CREATE TEMP TRIGGER fail_cancel BEFORE UPDATE ON delivery_jobs WHEN new.state='cancelled'
        BEGIN SELECT RAISE(ABORT,'fixture cancellation rollback'); END;",
    )
    .unwrap();
    assert!(delivery::execution_action(db, run, "active", ExecutionAction::Cancel, now()).is_err());
    db.execute_batch("DROP TRIGGER fail_cancel").unwrap();
    delivery::execution_action(db, run, "active", ExecutionAction::Cancel, now()).unwrap();
    assert!(!delivery::begin_submission(db, &cancelling, now(), 1, 0).unwrap());
    assert_eq!(job_state(db, cancelling.job_id), "cancelled");
    delivery::set_suspended(db, true, true, now()).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM delivery_reservations", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    );
    drop(profile);
    let mut profile = Profile::open(dir.path()).unwrap();
    assert!(
        delivery::control(profile.connection_mut())
            .unwrap()
            .suspended
    );
}

#[test]
fn persistence_failure_after_acceptance_recovers_as_uncertain_and_never_reclaims_it() {
    let dir = tempfile::tempdir().unwrap();
    let (accepted_job, uncertain_job, execution);
    {
        let mut profile = Profile::open(dir.path()).unwrap();
        let db = profile.connection_mut();
        execution = run(db, dir.path(), 3);
        delivery::set_suspended(db, false, true, now()).unwrap();
        let first = delivery::claim(db, &owner(), now()).unwrap().unwrap();
        db.execute_batch(
            "CREATE TEMP TRIGGER fail_rate_reservation BEFORE INSERT ON delivery_reservations
            BEGIN SELECT RAISE(ABORT,'fixture reservation rollback'); END;",
        )
        .unwrap();
        assert!(delivery::begin_submission(db, &first, now(), 1, 0).is_err());
        assert!(
            delivery::attempt_history(db, first.job_id, None).unwrap()[0]
                .submission_at_ms
                .is_none()
        );
        db.execute_batch("DROP TRIGGER fail_rate_reservation")
            .unwrap();
        submit(db, &first, now());
        delivery::finish(db, &first, &accepted(), now() + 1).unwrap();
        accepted_job = first.job_id;
        let later = now() + 121_000;
        let second = delivery::claim(db, &owner(), later).unwrap().unwrap();
        uncertain_job = second.job_id;
        submit(db, &second, later);
        db.execute_batch("CREATE TEMP TRIGGER fail_finish BEFORE UPDATE ON delivery_jobs WHEN new.state='accepted'
            BEGIN SELECT RAISE(ABORT,'fixture failure after final response'); END;").unwrap();
        assert!(delivery::finish(db, &second, &accepted(), later + 1).is_err());
        assert_eq!(job_state(db, second.job_id), "sending");
    }
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    assert_eq!(delivery::recover(db, now() + 122_000).unwrap(), (0, 1));
    assert_eq!(job_state(db, accepted_job), "accepted");
    assert_eq!(job_state(db, uncertain_job), "uncertain");
    assert!(delivery::control(db).unwrap().suspended);
    delivery::set_suspended(db, false, true, now() + 122_000).unwrap();
    assert!(
        delivery::claim(db, &owner(), now() + 130_000)
            .unwrap()
            .is_none(),
        "pacing survived restart"
    );
    let due = now() + 250_000;
    let third = delivery::claim(db, &owner(), due).unwrap().unwrap();
    assert_ne!(third.job_id, uncertain_job);
    delivery::defer(db, &third, due, "fixture_cancel").unwrap();
    delivery::execution_action(db, execution, "active", ExecutionAction::Cancel, due).unwrap();
    assert!(
        delivery::resolve(
            db,
            uncertain_job,
            "uncertain",
            Resolution::ResendUncertain,
            true,
            due
        )
        .is_err()
    );
    delivery::resolve(
        db,
        uncertain_job,
        "uncertain",
        Resolution::ConfirmAccepted,
        true,
        due,
    )
    .unwrap();
    assert_eq!(job_state(db, uncertain_job), "accepted");
    let history = delivery::attempt_history(db, uncertain_job, None).unwrap();
    assert_eq!(history[0].outcome.as_deref(), Some("uncertain"));
    assert!(history[0].submission_at_ms.is_some());
}

#[test]
fn reopens_pre_boundary_claims_and_preserves_clock_and_account_budgets() {
    let dir = tempfile::tempdir().unwrap();
    let (execution, claimed);
    {
        let mut profile = Profile::open(dir.path()).unwrap();
        let db = profile.connection_mut();
        execution = run(db, dir.path(), 3);
        delivery::set_suspended(db, false, true, now()).unwrap();
        claimed = delivery::claim(db, &owner(), now())
            .unwrap()
            .unwrap()
            .job_id;
    }
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    assert_eq!(delivery::recover(db, now()).unwrap(), (1, 0));
    delivery::set_suspended(db, false, true, now()).unwrap();
    let claim = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    assert_eq!(claim.job_id, claimed);
    assert_eq!(claim.generation, 2);
    submit(db, &claim, now());
    delivery::finish(db, &claim, &accepted(), now() + 1).unwrap();
    assert!(
        delivery::claim(db, &owner(), now() - 3000)
            .unwrap()
            .is_none()
    );
    assert!(delivery::control(db).unwrap().suspended);
    assert!(delivery::set_suspended(db, false, true, now() - 3000).is_err());
    delivery::set_suspended(db, false, true, now()).unwrap();
    assert!(
        delivery::claim(db, &owner(), now() + 1000)
            .unwrap()
            .is_none()
    );
    delivery::execution_action(
        db,
        execution,
        "active",
        ExecutionAction::Pause,
        now() + 1000,
    )
    .unwrap();
    drop(profile);
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    assert!(
        delivery::claim(db, &owner(), now() + 240000)
            .unwrap()
            .is_none()
    );
    let status: String = db
        .query_row(
            "SELECT state FROM delivery_executions WHERE id=?1",
            [execution],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "paused");
}

#[test]
fn retry_uses_definite_rejection_and_recipient_identity_remains_stable() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    run(db, dir.path(), 1);
    delivery::set_suspended(db, false, true, now()).unwrap();
    let first = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    submit(db, &first, now());
    let unproven = Outcome::Retry {
        reason: "fixture",
        code: None,
        account_cooldown: false,
    };
    assert!(delivery::finish(db, &first, &unproven, now() + 1).is_err());
    delivery::finish(
        db,
        &first,
        &Outcome::Retry {
            reason: "smtp_temporary_rejection",
            code: Some(451),
            account_cooldown: false,
        },
        now() + 1,
    )
    .unwrap();
    assert_eq!(job_state(db, first.job_id), "retry_wait");
    assert!(
        delivery::claim(db, &owner(), now() + 1000)
            .unwrap()
            .is_none()
    );
    let later = now() + 121_000;
    let retry = delivery::claim(db, &owner(), later).unwrap().unwrap();
    assert_eq!(retry.message_id, first.message_id);
    delivery::finish(
        db,
        &retry,
        &Outcome::Failed {
            reason: "smtp_recipient_rejected",
            code: Some(550),
            pause_account: false,
        },
        later,
    )
    .unwrap();
    assert!(
        delivery::claim(db, &owner(), later + 121_000)
            .unwrap()
            .is_none()
    );
    assert_eq!(job_state(db, retry.job_id), "failed");
}

#[test]
fn rolling_hour_and_local_day_budgets_are_shared_across_campaigns() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    contacts(db, 2);
    let account = account(db, 465);
    campaigns::set_account_rate(
        db,
        account,
        Rate {
            hourly: 1,
            daily: 2,
            interval_seconds: 15,
        },
    )
    .unwrap();
    let first = seal(db, dir.path(), account, vec![]);
    let second = seal(db, dir.path(), account, vec![]);
    for prepared in [first, second] {
        let input = review(db, prepared);
        delivery::launch(db, &input, now(), true).unwrap();
    }
    delivery::set_suspended(db, false, true, now()).unwrap();
    let first = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    submit(db, &first, now());
    delivery::finish(db, &first, &accepted(), now() + 1).unwrap();
    let policy = first.policy.clone();
    assert_eq!(
        delivery::schedule::next_available(db, account, &policy, now() + 1000).unwrap(),
        now() + 3_600_000
    );
    let later = now() + 3_600_000;
    let second = delivery::claim(db, &owner(), later).unwrap().unwrap();
    submit(db, &second, later);
    delivery::finish(db, &second, &accepted(), later + 1).unwrap();
    let open = at("2026-12-08T09:00:00Z");
    assert_eq!(
        delivery::schedule::next_available(db, account, &policy, later + 1).unwrap(),
        open
    );
    drop(profile);
    let mut profile = Profile::open(dir.path()).unwrap();
    assert!(
        delivery::claim(profile.connection_mut(), &owner(), open - 1)
            .unwrap()
            .is_none()
    );
    assert!(
        delivery::claim(profile.connection_mut(), &owner(), open)
            .unwrap()
            .is_some()
    );
}

#[test]
fn sending_windows_handle_dst_and_missed_weekday_cutoffs() {
    let mut policy = Policy {
        schedule: Schedule::default(),
        rate: Rate::default(),
        start_ms: None,
        message_limit: 20_000_000,
    };
    assert_eq!(
        next_window(&policy, at("2026-12-11T17:00:00Z")).unwrap(),
        at("2026-12-14T09:00:00Z")
    );
    policy.schedule.timezone = "America/New_York".into();
    policy.schedule.days = vec![7];
    policy.schedule.opens = "02:15".into();
    policy.schedule.closes = "04:00".into();
    assert_eq!(
        next_window(&policy, at("2026-03-08T06:30:00Z")).unwrap(),
        at("2026-03-08T07:15:00Z")
    );
    policy.schedule.opens = "01:00".into();
    policy.schedule.closes = "01:45".into();
    let fold = at("2026-11-01T06:20:00Z");
    assert_eq!(next_window(&policy, fold).unwrap(), fold);
}

#[test]
fn mime_uses_one_frozen_recipient_and_verifies_managed_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    let file = dir.path().join("प्रस्ताव.txt");
    fs::write(&file, "Fixture attachment").unwrap();
    let asset = attachments::import_file(db, dir.path(), &file).unwrap();
    contacts(db, 2);
    let sender = account(db, 465);
    let refs = vec![Attachment {
        digest: asset.digest.clone(),
        display_name: "प्रस्ताव.txt".into(),
    }];
    let keys = seal(db, dir.path(), sender, refs.clone());
    let input = review(db, keys);
    delivery::launch(db, &input, now(), true).unwrap();
    delivery::set_suspended(db, false, true, now()).unwrap();
    let claim = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    let preview = campaigns::preview(db, dir.path(), keys.0, 0, Some(keys.1)).unwrap();
    let content = transport::Content {
        from_email: "outbound@example.test".into(),
        from_name: "परीक्षण Sender".into(),
        to: preview.recipient.email,
        reply_to: "reply@example.test".into(),
        rendered: preview.rendered,
        attachments: refs,
        assets: preview.assets,
    };
    let limits = attachments::limits(db).unwrap();
    fs::remove_file(file).unwrap();
    let wire = transport::compose(&claim, &content, dir.path(), &limits).unwrap();
    let raw = String::from_utf8_lossy(wire.bytes());
    assert!(raw.contains("To: office00001@example.test\r\n"));
    assert!(!raw.contains("office00002@example.test"));
    assert!(raw.contains(&claim.message_id));
    assert!(raw.contains("Reply-To: reply@example.test"));
    assert!(raw.contains("multipart/alternative"));
    assert!(raw.contains("Rml4dHVyZSBhdHRhY2htZW50"));
    fs::write(dir.path().join("attachments").join(asset.digest), "corrupt").unwrap();
    assert!(transport::compose(&claim, &content, dir.path(), &limits).is_err());
}

#[test]
fn professional_mime_scopes_inline_images_and_preserves_regular_pdf_bytes() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use mail_parser::MessageParser;
    use pigeon_core::personalization::{self, Context};

    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    run(db, dir.path(), 1);
    delivery::set_suspended(db, false, true, now()).unwrap();
    let mut claim = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap();
    let pdf = b"%PDF-1.4\n% Synthetic file for MIME integrity\n%%EOF\n";
    let stored = |name: &str, bytes: &[u8]| {
        let file = dir.path().join(name);
        fs::write(&file, bytes).unwrap();
        attachments::import_file(db, dir.path(), &file).unwrap()
    };
    let image_asset = stored("inline.png", &png);
    let pdf_asset = stored("proposal.pdf", pdf);
    let source = Source {
        subject: "Proposal with attachments".into(),
        body: Body {
            rich: json!({"type":"doc","content":[
                {"type":"paragraph","content":[{"type":"text","text":"नमस्ते"}]},
                {"type":"inlineImage","attrs":{"digest":image_asset.digest,"alt":"Company logo","width":120,"height":120}}
            ]}),
            plain: None,
        },
        ..Source::default()
    };
    let rendered = personalization::compile(&source, None, &Default::default())
        .unwrap()
        .render(&Context::new());
    let assets = vec![image_asset, pdf_asset];
    let refs = assets
        .iter()
        .map(|asset| Attachment {
            digest: asset.digest.clone(),
            display_name: asset.original_name.clone(),
        })
        .collect();
    let mut content = transport::Content {
        from_email: "outbound@example.test".into(),
        from_name: "Fixture".into(),
        to: "office00001@example.test".into(),
        reply_to: String::new(),
        rendered,
        attachments: refs,
        assets,
    };
    let limits = attachments::limits(db).unwrap();
    assert!(
        attachments::inline_preview(db, dir.path(), &content.assets[0].digest)
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert!(attachments::inline_preview(db, dir.path(), &content.assets[1].digest).is_err());
    let wire = transport::compose(&claim, &content, dir.path(), &limits).unwrap();
    let parsed = MessageParser::default().parse(wire.bytes()).unwrap();
    let related = parsed
        .parts()
        .find(|part| part.is_content_type("multipart", "related"))
        .unwrap();
    assert_eq!(
        related.content_type().unwrap().attribute("type"),
        Some("text/html")
    );
    let image_parts: Vec<_> = parsed
        .parts()
        .filter(|part| part.is_content_type("image", "png"))
        .collect();
    assert_eq!(image_parts.len(), 1);
    let image = image_parts[0];
    let id = image.content_id().unwrap();
    assert!(
        parsed
            .body_html(0)
            .unwrap()
            .contains(&format!("src=\"cid:{id}\""))
    );
    assert!(
        parsed
            .body_text(0)
            .unwrap()
            .contains("[Image: Company logo]")
    );
    assert_eq!(image.decoded().as_ref(), png.as_slice());
    let regular = parsed
        .parts()
        .find(|part| part.is_content_type("application", "pdf"))
        .unwrap();
    assert_eq!(regular.content_id(), None);
    assert_eq!(regular.attachment_name(), Some("proposal.pdf"));
    assert_eq!(regular.decoded().as_ref(), pdf);

    claim.message_id = "<second-synthetic-message@example.test>".into();
    let other = transport::compose(&claim, &content, dir.path(), &limits).unwrap();
    let other = MessageParser::default().parse(other.bytes()).unwrap();
    assert_ne!(
        other
            .parts()
            .find(|part| part.is_content_type("image", "png"))
            .unwrap()
            .content_id(),
        Some(id)
    );

    content.attachments.remove(0);
    content.assets.remove(0);
    assert_eq!(
        transport::compose(&claim, &content, dir.path(), &limits).err(),
        Some(DataError::NotFound)
    );
    content.rendered.html.clear();
    content.rendered.plain = "Plain-format email".into();
    content.attachments.clear();
    content.assets.clear();
    let plain = transport::compose(&claim, &content, dir.path(), &limits).unwrap();
    let plain = MessageParser::default().parse(plain.bytes()).unwrap();
    assert!(
        !plain
            .parts()
            .any(|part| part.is_content_type("text", "html"))
    );
    assert_eq!(plain.body_text(0).as_deref(), Some("Plain-format email"));
}

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "explicit 100–50,000 recipient delivery benchmark"]
fn benchmark_delivery_queue() {
    let count = std::env::var("PIGEON_QUEUE_BENCH_COUNT")
        .unwrap_or_else(|_| "100".into())
        .parse::<u32>()
        .unwrap();
    assert!([100, 1000, 10000, 50000].contains(&count));
    let dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    contacts(db, count);
    let account = account(db, 465);
    let keys = seal(db, dir.path(), account, vec![]);
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    let path = dir.path().join("workspace.sqlite3");
    let baseline = fs::metadata(&path).unwrap().len();
    let input = review(db, keys);
    let start = Instant::now();
    let id = delivery::launch(db, &input, now(), true).unwrap();
    let queue_ms = start.elapsed().as_secs_f64() * 1000.;
    delivery::set_suspended(db, false, true, now()).unwrap();
    let start = Instant::now();
    let claim = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    let claim_ms = start.elapsed().as_secs_f64() * 1000.;
    let start = Instant::now();
    for _ in 0..100 {
        assert_eq!(
            delivery::schedule::next_available(db, account, &claim.policy, now()).unwrap(),
            now()
        );
    }
    let scheduler_ms = start.elapsed().as_secs_f64() * 10.;
    let start = Instant::now();
    for _ in 0..50 {
        let rows = delivery::jobs(
            db,
            &JobQuery {
                execution_id: id,
                after_id: i64::from(count - 50),
                search: String::new(),
                state: None,
            },
        )
        .unwrap();
        assert_eq!(rows.len(), 50);
    }
    let page_ms = start.elapsed().as_secs_f64() * 20.;
    submit(db, &claim, now());
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    let growth = fs::metadata(&path).unwrap().len() - baseline;
    drop(profile);
    let mut profile = Profile::open(dir.path()).unwrap();
    let db = profile.connection_mut();
    let start = Instant::now();
    assert_eq!(delivery::recover(db, now() + 5000).unwrap(), (0, 1));
    let recovery_ms = start.elapsed().as_secs_f64() * 1000.;
    println!(
        "recipients={count} queue_ms={queue_ms:.3} claim_ms={claim_ms:.3} scheduler_avg_ms={scheduler_ms:.3} monitor_page_avg_ms={page_ms:.3} recovery_ms={recovery_ms:.3} growth_bytes={growth}"
    );
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::GetCurrentProcess,
        };
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: size,
            ..Default::default()
        };
        // SAFETY: Current process pseudo-handle and live writable counter storage.
        assert_ne!(
            unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) },
            0
        );
        println!(
            "recipients={count} peak_working_set_mib={:.2}",
            counters.PeakWorkingSetSize as f64 / (1024. * 1024.)
        );
    }
}

#[test]
fn controlled_smtp_classifies_wire_phases_and_rejects_untrusted_tls() {
    let temp = tempfile::tempdir().unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/controlled-delivery.mjs");
    let mut child = Server(
        Command::new("node")
            .arg(script)
            .arg(temp.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let marker = temp.path().join("ports.json");
    let until = Instant::now() + Duration::from_secs(20);
    while !marker.exists() {
        assert!(Instant::now() < until && child.0.try_wait().unwrap().is_none());
        thread::sleep(Duration::from_millis(25));
    }
    let ports: serde_json::Value = serde_json::from_slice(&fs::read(marker).unwrap()).unwrap();
    let ca = fs::read(temp.path().join("ca.pem")).unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    run(db, temp.path(), 1);
    delivery::set_suspended(db, false, true, now()).unwrap();
    let mut claim = delivery::claim(db, &owner(), now()).unwrap().unwrap();
    let endpoint = |port: &str, security| Endpoint {
        host: "localhost".into(),
        port: ports[port].as_u64().unwrap() as u16,
        security,
        username: "outbound@example.test".into(),
    };
    let mut render = transport::Content {
        from_email: "outbound@example.test".into(),
        from_name: "Fixture".into(),
        to: String::new(),
        reply_to: String::new(),
        rendered: pigeon_core::personalization::Rendered {
            subject: "प्रस्ताव".into(),
            html: "<p>नमस्ते</p>".into(),
            plain: "नमस्ते".into(),
            signature_html: String::new(),
            signature_plain: String::new(),
            issues: vec![],
        },
        attachments: vec![],
        assets: vec![],
    };
    let limit = attachments::limits(db).unwrap();
    let prepare = |claim: &mut Claim, render: &mut transport::Content, local: &str| {
        render.to = format!("{local}@example.test");
        claim.email_key = render.to.clone();
        transport::compose(claim, render, temp.path(), &limit).unwrap()
    };
    let password = "synthetic-controlled-smtp-value";
    let wire = prepare(&mut claim, &mut render, "accepted");
    let smtp = endpoint("smtp", Security::Tls);
    let check = |result: Submission| match result {
        Submission::Finished(outcome) => outcome,
        Submission::Deferred => panic!("unexpected defer"),
    };
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut unavailable = smtp.clone();
    unavailable.port = listener.local_addr().unwrap().port();
    drop(listener);
    let result = transport::submit(&unavailable, password, &wire, Some(&ca), || {
        panic!("authorized without an SMTP connection")
    })
    .unwrap();
    assert!(matches!(check(result), Outcome::Retry { code: None, .. }));
    let result = transport::submit(&smtp, password, &wire, Some(&ca), || Ok(true)).unwrap();
    assert!(matches!(check(result), Outcome::Accepted { code: 250, .. }));
    let upgrade = endpoint("startTls", Security::StartTls);
    let result = transport::submit(&upgrade, password, &wire, Some(&ca), || Ok(false)).unwrap();
    assert!(matches!(result, Submission::Deferred));
    let result = transport::submit(&smtp, "wrong-synthetic-secret", &wire, Some(&ca), || {
        panic!("authorized after failed auth")
    })
    .unwrap();
    assert!(matches!(
        check(result),
        Outcome::Failed {
            code: Some(535),
            pause_account: true,
            ..
        }
    ));
    let result = transport::submit(&smtp, password, &wire, None, || {
        panic!("authorized on untrusted TLS")
    })
    .unwrap();
    assert!(matches!(
        check(result),
        Outcome::Failed {
            reason: "smtp_tls_validation",
            ..
        }
    ));
    let mut wrong = smtp.clone();
    wrong.host = "127.0.0.1".into();
    let result = transport::submit(&wrong, password, &wire, Some(&ca), || {
        panic!("authorized on wrong hostname")
    })
    .unwrap();
    assert!(matches!(
        check(result),
        Outcome::Failed {
            reason: "smtp_tls_validation",
            ..
        }
    ));
    let wire = prepare(&mut claim, &mut render, "temporary");
    let result = transport::submit(&smtp, password, &wire, Some(&ca), || Ok(true)).unwrap();
    assert!(matches!(
        check(result),
        Outcome::Retry {
            code: Some(451),
            ..
        }
    ));
    let result = transport::submit(&smtp, password, &wire, Some(&ca), || Ok(true)).unwrap();
    assert!(matches!(check(result), Outcome::Accepted { .. }));
    let wire = prepare(&mut claim, &mut render, "permanent");
    let result = transport::submit(&smtp, password, &wire, Some(&ca), || {
        panic!("authorization followed RCPT rejection")
    })
    .unwrap();
    assert!(matches!(
        check(result),
        Outcome::Failed {
            code: Some(550),
            pause_account: false,
            ..
        }
    ));
    let wire = prepare(&mut claim, &mut render, "drop-before");
    let result = transport::submit(&smtp, password, &wire, Some(&ca), || {
        panic!("authorization followed disconnected RCPT")
    })
    .unwrap();
    assert!(matches!(check(result), Outcome::Retry { code: None, .. }));
    let wire = prepare(&mut claim, &mut render, "drop-during");
    let result = transport::submit(&smtp, password, &wire, Some(&ca), || Ok(true)).unwrap();
    assert!(matches!(check(result), Outcome::Uncertain { .. }));
    let wire = prepare(&mut claim, &mut render, "uncertain");
    let result = transport::submit(&smtp, password, &wire, Some(&ca), || Ok(true)).unwrap();
    assert!(matches!(check(result), Outcome::Uncertain { .. }));
    let wire = prepare(&mut claim, &mut render, "delayed");
    let result = transport::submit(&smtp, password, &wire, Some(&ca), || Ok(true)).unwrap();
    assert!(matches!(check(result), Outcome::Uncertain { .. }));
    let silent = endpoint("silent", Security::StartTls);
    let result = transport::submit(&silent, password, &wire, Some(&ca), || {
        panic!("authorized without SMTP greeting")
    })
    .unwrap();
    assert!(matches!(check(result), Outcome::Retry { code: None, .. }));
}
