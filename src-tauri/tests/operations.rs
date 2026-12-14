use pigeon_core::{
    contacts::DataError,
    inbox::{self, DecisionInput},
    operations::{self as ops, agenda, analytics, backup, reports},
    storage::Profile,
};
use rusqlite::{Connection, params};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::Instant,
};

const AT: i64 = 1_796_645_400_000;
const ALPHA: &str = "alpha@example.test";
const BETA: &str = "beta@example.test";
const GAMMA: &str = "gamma@example.test";

fn input<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}
fn value<T: serde::Serialize>(result: T) -> Value {
    serde_json::to_value(result).unwrap()
}
fn db_count(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn fixture(db: &mut Connection) {
    let tx = db.transaction().unwrap();
    tx.execute_batch("INSERT INTO email_accounts(id,display_name,sender_email,sender_name,reply_to,preset)
        VALUES(1,'Fixture A','sender-a@example.test','','','custom'),(2,'Fixture B','sender-b@example.test','','','custom');
        INSERT INTO email_endpoints(account_id,protocol,host,port,security,username,credential_slot,health)
        VALUES(1,'smtp','mail.example.test',465,'tls','fake-user','fixture-slot-sensitive','verified');
        INSERT INTO inbox_settings(account_id,history_days,poll_minutes,state,last_success_ms) VALUES(1,30,5,'healthy',1),(2,30,0,'idle',NULL);
        INSERT INTO inbox_mailboxes(account_id,name,kind,tracked,uid_validity,last_uid,coverage_from_ms)
        VALUES(1,'INBOX','inbound',1,7,50,1);
        INSERT INTO delivery_accounts(account_id,timezone,health) VALUES(1,'UTC','healthy'),(2,'UTC','healthy');
        INSERT INTO campaigns(id,name,body,step,updated_at_ms) VALUES(1,'Fixture campaign','{}',6,1),(2,'Fixture campaign two','{}',6,1);").unwrap();
    for (id, email) in [ALPHA, BETA, GAMMA].into_iter().enumerate() {
        tx.execute("INSERT INTO contacts(id,email,email_key,first_name,organization,created_at_ms,updated_at_ms)
            VALUES(?1,?2,?2,'Prospect','=SUM(1,2)',?3,?3)",params![id as i64+1,email,AT]).unwrap();
    }
    for id in [1_i64, 2] {
        tx.execute("INSERT INTO campaign_revisions(id,campaign_id,version,draft_revision,renderer_version,digest,frozen,validation,validated_at_ms,prepared_at_ms)
            VALUES(?1,?1,1,1,1,printf('%064d',?1),'{}','{}',?2,?2)",params![id,AT]).unwrap();
        for (position, email) in [ALPHA, BETA, GAMMA].into_iter().enumerate() {
            tx.execute(
                "INSERT INTO campaign_recipients VALUES(?1,?2,?3,1,json_object('email',?3),'{}')",
                params![id, position as i64, email],
            )
            .unwrap();
        }
        tx.execute("UPDATE campaign_revisions SET sealed=1 WHERE id=?1", [id])
            .unwrap();
        tx.execute("INSERT INTO delivery_executions(id,campaign_id,revision_id,account_id,sequence,confirmation_key,confirmation_digest,config_fingerprint,
            policy,state,created_at_ms,updated_at_ms) VALUES(?1,?1,?1,?1,1,printf('%036d',?1),printf('%064d',?1),printf('%064d',?1),'{}','active',?2,?2)",
            params![id,AT]).unwrap();
    }
    tx.execute("INSERT INTO delivery_executions(id,campaign_id,revision_id,account_id,sequence,confirmation_key,confirmation_digest,config_fingerprint,
        policy,state,created_at_ms,updated_at_ms,sequence_parent_id,sequence_ordinal)
        VALUES(3,1,1,1,2,printf('%036d',3),printf('%064d',3),printf('%064d',3),'{}','complete',?1,?1,1,1)",[AT]).unwrap();
    for (id, execution, revision, position, email, state, accepted) in [
        (1, 1, 1, 0, ALPHA, "accepted", Some(AT)),
        (2, 1, 1, 1, BETA, "bounced", Some(AT)),
        (3, 1, 1, 2, GAMMA, "uncertain", None),
        (4, 3, 1, 0, ALPHA, "accepted", Some(AT + 1000)),
        (5, 2, 2, 0, ALPHA, "accepted", Some(AT)),
        (6, 2, 2, 1, BETA, "queued", None),
    ] {
        tx.execute("INSERT INTO delivery_jobs(id,execution_id,revision_id,account_id,position,email_key,message_id,state,due_ms,accepted_at_ms)
            VALUES(?1,?2,?3,?3,?4,?5,printf('fixture-%d@example.test',?1),?6,?7,?8)",
            params![id,execution,revision,position,email,state,AT,accepted]).unwrap();
    }
    tx.execute("INSERT INTO delivery_attempts(job_id,generation,owner,started_at_ms,submission_at_ms,finished_at_ms,outcome)
        VALUES(3,1,'synthetic',?1,?1,?1,'uncertain')",[AT]).unwrap();
    for (id, account, classification, confidence, job) in [
        (1, 1, "human_reply", "confirmed", Some(1)),
        (2, 1, "human_reply", "confirmed", Some(4)),
        (3, 1, "automatic_reply", "confirmed", Some(1)),
        (4, 1, "permanent_bounce", "confirmed", Some(2)),
        (5, 1, "human_reply", "ambiguous", Some(2)),
        (6, 1, "human_reply", "confirmed", Some(5)),
        (7, 1, "unrelated", "unrelated", None),
        (8, 1, "unrelated", "unrelated", None),
        (9, 1, "human_reply", "confirmed", Some(3)),
    ] {
        tx.execute("INSERT INTO inbox_messages(id,account_id,content_key,sender_key,subject,received_ms,observed_ms,origin,payload,classification,confidence,outgoing_job_id,reason)
            VALUES(?1,?2,printf('%064d',?1),?3,'Synthetic subject',?4,?4,'inbound',?5,?6,?7,?8,'fixture')",
            params![id,account,ALPHA,AT+2000,payload(),classification,confidence,job]).unwrap();
    }
    tx.execute_batch("INSERT INTO inbox_conversations(id,account_id,root_job_id,created_ms) VALUES(1,1,1,1),(2,2,5,1),(3,2,2,1);
        INSERT INTO inbox_conversation_jobs(job_id,conversation_id) VALUES(1,1),(4,1),(5,2);
        INSERT INTO inbox_conversation_messages(message_id,conversation_id) VALUES(1,1),(2,1);").unwrap();
    tx.execute(
        "INSERT INTO inbox_delivery_notices VALUES(4,2,'permanent','5.1.1',?1)",
        [AT + 2000],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO inbox_opt_outs(email_key,source,occurred_at_ms) VALUES(?1,'operator',?2)",
        params![BETA, AT + 2000],
    )
    .unwrap();
    tx.commit().unwrap();
}

fn payload() -> String {
    json!({"senderName":"Synthetic","sender":ALPHA,"to":[],"plain":"private-reply-fixture","html":"",
        "inReplyTo":[],"references":[],"originalId":null,"providerThread":null,"automatic":false,
        "outOfOffice":false,"explicitOptOut":false,"report":false,"notice":null,"malformed":false,
        "coverageGap":false,"attachmentCount":0}).to_string()
}

fn lead(
    db: &mut Connection,
    email: &str,
    title: &str,
    campaign: Option<i64>,
    conversation: Option<i64>,
) -> Value {
    value(
        ops::save_lead(
            db,
            input(
                json!({"email":email,"name":"","organization":"","title":title,
        "campaignId":campaign,"conversationId":conversation}),
            ),
        )
        .unwrap(),
    )
}

fn revision(item: &Value) -> ops::LeadRevision {
    input(
        item["lead"]
            .clone()
            .as_object()
            .map(|lead| json!({"id":lead["id"],"revision":lead["revision"]}))
            .unwrap(),
    )
}

#[test]
fn leads_edit_history_notes_money_and_suppression_persist_after_reopen() {
    let temporary = tempfile::tempdir().unwrap();
    {
        let mut profile = Profile::open(temporary.path()).unwrap();
        let db = profile.connection_mut();
        fixture(db);
        let original = lead(db, ALPHA, "School proposal", Some(1), Some(1));
        let id = original["lead"]["id"].as_i64().unwrap();
        assert_eq!(original["lead"]["contactId"], 1);
        assert_eq!(original["conversations"][0]["id"], 1);
        let duplicate = ops::save_lead(
            db,
            input(
                json!({"email":"ALPHA@example.test","name":"","organization":"",
            "title":"school proposal","campaignId":1}),
            ),
        );
        assert_eq!(duplicate.err(), Some(DataError::Conflict));
        assert_ne!(
            lead(db, ALPHA, "New opportunity", Some(1), None)["lead"]["id"],
            id
        );
        let edit = ops::save_lead(
            db,
            input(
                json!({"id":id,"revision":1,"email":"","name":"Potential copied name",
            "organization":"Duplicate text","title":"Updated school proposal"}),
            ),
        )
        .unwrap();
        assert_eq!(
            db_count(db, "SELECT length(manual_name) FROM leads WHERE id=1"),
            0
        );
        let edit = value(edit);
        ops::move_leads(db, vec![revision(&edit)], 4).unwrap();
        let interested = value(ops::lead_detail(db, id).unwrap());
        assert_eq!(interested["history"][0]["from"], "New");
        assert_eq!(interested["history"][0]["to"], "Interested");
        assert_eq!(
            db_count(
                db,
                "SELECT count(*) FROM delivery_jobs WHERE state='accepted'"
            ),
            3
        );
        let notes = value(ops::add_note(db, id, "Budget review\nnext week").unwrap());
        assert_eq!(notes["notes"][0]["body"], "Budget review\nnext week");
        assert_eq!(
            ops::set_value(db, id, "estimated", "NPR", Some("0.001")).err(),
            Some(DataError::InvalidField)
        );
        ops::set_value(db, id, "estimated", "NPR", Some("15001.23")).unwrap();
        ops::set_value(db, id, "confirmed", "USD", Some("19.1")).unwrap();
        ops::set_value(db, id, "received", "EUR", Some("9.00")).unwrap();
        assert!(ops::link_lead(db, id, Some(1), Some(2)).is_err());
        assert!(ops::link_lead(db, id, None, Some(3)).is_err());
        let linked = value(ops::link_lead(db, id, Some(2), None).unwrap());
        assert_eq!(linked["campaigns"].as_array().unwrap().len(), 2);
        ops::move_leads(db, vec![revision(&linked)], 11).unwrap();
        let stopped = value(ops::lead_detail(db, id).unwrap());
        ops::move_leads(db, vec![revision(&stopped)], 8).unwrap();
        assert!(ops::save_stage(db, Some(11), "Unsafe alias", 5).is_err());
        let filters = input(json!({"search":"' OR 1=1 --"}));
        assert_eq!(ops::leads(db, filters).unwrap().total, 0);
        assert_eq!(
            value(ops::board(db, Default::default()).unwrap())[7]["total"],
            1
        );
    }
    let mut profile = Profile::open(temporary.path()).unwrap();
    let result = value(ops::lead_detail(profile.connection_mut(), 1).unwrap());
    assert_eq!(result["lead"]["stage"], "Converted");
    assert_eq!(result["lead"]["suppressed"], true);
    assert_eq!(
        result["values"][0],
        json!({"kind":"confirmed","currency":"USD","minor":1910})
    );
    assert_eq!(result["values"][1]["minor"], 1_500_123);
    assert_eq!(result["values"][2]["currency"], "EUR");
    assert_eq!(result["notes"].as_array().unwrap().len(), 1);
}

#[test]
fn confirmed_reply_creation_is_opt_in_and_commercial_stages_are_manual() {
    let temporary = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temporary.path()).unwrap();
    let db = profile.connection_mut();
    fixture(db);
    let review = |message_id, job_id| DecisionInput {
        account_id: 1,
        message_id,
        job_id: Some(job_id),
        expected: "unrelated".into(),
        classification: "human_reply".into(),
        confirmed: true,
    };
    inbox::review(db, review(7, 1), AT).unwrap();
    assert_eq!(db_count(db, "SELECT count(*) FROM leads"), 0);
    let mut prefs = ops::preferences(db).unwrap();
    prefs.auto_reply_leads = true;
    ops::save_preferences(db, prefs).unwrap();
    assert_eq!(
        inbox::review(db, review(8, 5), AT).err(),
        Some(DataError::Conflict)
    );
    inbox::review(db, review(8, 1), AT).unwrap();
    let result = value(ops::lead_detail(db, 1).unwrap());
    assert_eq!(result["lead"]["stage"], "Replied");
    assert_eq!(result["lead"]["reviewRequired"], true);
    ops::move_leads(db, vec![revision(&result)], 4).unwrap();
    inbox::review(db, review(7, 1), AT).unwrap_err();
    assert_eq!(
        value(ops::lead_detail(db, 1).unwrap())["lead"]["stage"],
        "Interested"
    );
    assert_eq!(db_count(db, "SELECT count(*) FROM leads"), 1);
}

#[test]
fn agenda_handles_due_boundaries_reminders_rescheduling_and_ics() {
    let temporary = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temporary.path()).unwrap();
    let db = profile.connection_mut();
    lead(db, ALPHA, "Demo opportunity", None, None);
    let mut prefs = ops::preferences(db).unwrap();
    prefs.timezone = "Asia/Kathmandu".into();
    ops::save_preferences(db, prefs).unwrap();
    let task = json!({"leadId":1,"kind":"call","title":"Call school","description":"Manual only",
        "dueDate":"2026-12-20","timezone":"Asia/Kathmandu","priority":"high","status":"open","reminder":true});
    let saved = value(agenda::save_task(db, input(task.clone())).unwrap());
    let due = saved["dueMs"].as_i64().unwrap();
    assert_eq!(
        agenda::tasks(db, agenda::TaskGroup::Today, 0, due)
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        agenda::tasks(db, agenda::TaskGroup::Overdue, 0, due + 1)
            .unwrap()
            .total,
        1
    );
    let start = due - 86_399_999;
    assert!(agenda::due_reminders(db, start - 1).unwrap().is_empty());
    assert_eq!(agenda::due_reminders(db, start).unwrap().len(), 1);
    agenda::dismiss_reminder(db, 1, 1, start).unwrap();
    assert!(agenda::due_reminders(db, start).unwrap().is_empty());
    let mut completed = task;
    completed["id"] = 1.into();
    completed["revision"] = 1.into();
    completed["status"] = "completed".into();
    let saved = value(agenda::save_task(db, input(completed)).unwrap());
    assert!(saved["completedMs"].is_number());
    let long_title = format!("Discovery, demo; {}", "प".repeat(37));
    let mut meeting = json!({"leadId":1,"title":long_title,"date":"2026-12-20","time":"10:30","timezone":"Asia/Kathmandu",
        "durationMinutes":45,"location":"Meeting room","notes":"Line 1\r\nLine 2","status":"scheduled"});
    agenda::save_meeting(db, input(meeting.clone())).unwrap();
    let ics = String::from_utf8(agenda::ics(db, 1).unwrap()).unwrap();
    assert!(
        ics.contains("DTSTART:20261220T044500Z\r\n") && ics.contains("DTEND:20261220T053000Z\r\n")
    );
    assert!(
        ics.contains("SUMMARY:Discovery\\, demo\\; ")
            && ics.contains("DESCRIPTION:Line 1\\nLine 2")
    );
    assert!(ics.split("\r\n").all(|line| line.len() <= 75));
    meeting["id"] = 1.into();
    meeting["revision"] = 1.into();
    meeting["time"] = "11:30".into();
    assert_eq!(
        value(agenda::save_meeting(db, input(meeting.clone())).unwrap())["status"],
        "rescheduled"
    );
    meeting["revision"] = 2.into();
    meeting["status"] = "cancelled".into();
    agenda::save_meeting(db, input(meeting.clone())).unwrap();
    assert!(
        String::from_utf8(agenda::ics(db, 1).unwrap())
            .unwrap()
            .contains("STATUS:CANCELLED")
    );
    meeting["revision"] = 3.into();
    meeting["timezone"] = "America/New_York".into();
    meeting["date"] = "2026-03-08".into();
    meeting["time"] = "02:30".into();
    assert_eq!(
        agenda::save_meeting(db, input(meeting)).err(),
        Some(DataError::InvalidField)
    );
    assert_eq!(db_count(db, "SELECT count(*) FROM delivery_jobs"), 0);
}

#[test]
fn analytics_deduplicate_recipients_replies_and_campaign_attribution() {
    let temporary = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temporary.path()).unwrap();
    let db = profile.connection_mut();
    fixture(db);
    let a = lead(db, ALPHA, "Opportunity A", Some(1), None);
    let b = lead(db, ALPHA, "Opportunity B", Some(2), None);
    ops::link_lead(db, 2, Some(1), None).unwrap();
    ops::move_leads(db, vec![revision(&a), revision(&b)], 8).unwrap();
    ops::set_value(db, 1, "estimated", "NPR", Some("1.01")).unwrap();
    ops::set_value(db, 2, "estimated", "USD", Some("1.01")).unwrap();
    let campaigns = value(analytics::analytics(db, input(json!({"campaignId":1})), AT).unwrap());
    let c = &campaigns["counts"];
    assert_eq!(c["uniqueContacted"], 2);
    assert_eq!(c["acceptedInitial"], 2);
    assert_eq!(c["acceptedFollowUps"], 1);
    assert_eq!(c["humanRespondents"], 1);
    assert_eq!(c["automaticReplies"], 1);
    assert_eq!(c["uncertainSubmissions"], 1);
    assert_eq!(c["convertedLeads"], 2);
    assert_eq!(c["convertedRecipients"], 1);
    assert_eq!(c["replyRate"], 0.5);
    assert_eq!(c["conversionRate"], 0.5);
    assert_eq!(c["bounceRate"], 0.5);
    assert_eq!(c["optOutRate"], 0.5);
    assert_eq!(
        campaigns["values"],
        json!([{"kind":"estimated","currency":"NPR","minor":101},{"kind":"estimated","currency":"USD","minor":101}])
    );
    assert_eq!(
        value(analytics::analytics(db, input(json!({"accountId":2})), AT).unwrap())["counts"]["humanRespondents"],
        0
    );
    assert_eq!(
        value(
            analytics::analytics(
                db,
                input(json!({"from":"2030-01-01","through":"2030-01-02"})),
                AT
            )
            .unwrap()
        )["counts"]["replyRate"],
        Value::Null
    );
    let report = value(
        analytics::analytics(
            db,
            input(json!({"from":"2026-12-06","through":"2026-12-08","timezone":"Asia/Kathmandu"})),
            AT,
        )
        .unwrap(),
    );
    assert_eq!(report["trend"].as_array().unwrap().len(), 3);
    assert_eq!(
        report["trend"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["accepted"].as_i64().unwrap())
            .sum::<i64>(),
        4
    );
    let overview = value(analytics::overview(db, AT).unwrap());
    assert_eq!(overview["uncertain"][0]["id"], 3);
    assert_eq!(overview["accepted"].as_array().unwrap().len(), 4);
}

#[test]
fn all_reports_preview_and_stream_with_column_and_content_allowlists() {
    use calamine::{Reader, open_workbook_auto};
    let temporary = tempfile::tempdir().unwrap();
    let profile_path = temporary.path().join("profile");
    let mut profile = Profile::open(&profile_path).unwrap();
    let db = profile.connection_mut();
    fixture(db);
    lead(db, ALPHA, "Opportunity", Some(1), None);
    for definition in reports::definitions() {
        let kind = value(definition)["kind"].clone();
        let result = reports::preview(db, &input(json!({"kind":kind,"columns":[]})));
        assert!(result.is_ok(), "{kind}: {:?}", result.err());
    }
    let report = input(
        json!({"kind":"contacts","columns":["email","organization"],"from":"2026-12-01","through":"2026-12-31"}),
    );
    let csv = temporary.path().join("fixture.csv");
    let xlsx = temporary.path().join("fixture.xlsx");
    reports::publish(&csv, |file| {
        reports::write(db, &report, reports::Format::Csv, file)
    })
    .unwrap();
    reports::publish(&xlsx, |file| {
        reports::write(db, &report, reports::Format::Xlsx, file)
    })
    .unwrap();
    let bytes = fs::read_to_string(csv).unwrap();
    assert!(bytes.starts_with("email,organization"));
    assert!(bytes.contains("'=SUM(1,2)"));
    let mut book = open_workbook_auto(xlsx).unwrap();
    let sheet = book.worksheet_range("Pigeon report").unwrap();
    assert_eq!(sheet.get_size(), (4, 2));
    assert_eq!(sheet[(1, 1)].to_string(), "=SUM(1,2)");
    let replies =
        reports::preview(db, &input(json!({"kind":"human_replies","columns":[]}))).unwrap();
    assert_eq!(replies.rows.len(), 3);
    assert!(!value(replies).to_string().contains("private-reply-fixture"));
    let sensitive = reports::preview(
        db,
        &input(json!({"kind":"human_replies","columns":["id"],"includePrivate":true})),
    )
    .unwrap();
    assert!(
        value(sensitive)
            .to_string()
            .contains("private-reply-fixture")
    );
    for malicious in [
        json!({"kind":"contacts","columns":["credential_slot"]}),
        json!({"kind":"contacts","columns":["email; DROP TABLE contacts"]}),
        json!({"kind":"contacts","columns":["email"],"campaignId":1}),
        json!({"kind":"human_replies","columns":["private_plain_text"]}),
        json!({"kind":"contacts","columns":["email"],"from":"2026-01-01' OR 1=1"}),
    ] {
        assert!(reports::preview(db, &input(malicious)).is_err());
    }
    assert!(
        reports::selected_path(&profile_path.join("export.csv"), &profile_path, "csv").is_err()
    );
    assert!(
        reports::selected_path(&temporary.path().join("CON.csv"), &profile_path, "csv").is_err()
    );
    assert!(
        reports::selected_path(
            &profile_path.join("..").join("report.csv"),
            &profile_path,
            "csv"
        )
        .is_err()
    );
}

fn attach_fixture(db: &Connection, root: &Path) -> String {
    use sha2::{Digest, Sha256};
    let content = b"Synthetic attachment text";
    let hash = Sha256::digest(content)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    fs::create_dir_all(root.join("attachments")).unwrap();
    fs::write(root.join("attachments").join(&hash), content).unwrap();
    db.execute(
        "INSERT INTO attachment_blobs VALUES(?1,?2,'text/plain','fixture.txt',1,1)",
        params![hash, content.len() as i64],
    )
    .unwrap();
    hash
}

#[test]
fn backups_strip_slots_preserve_assets_and_suspend_every_restored_scheduler() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("source");
    let destination = temporary.path().join("destination");
    let chosen = temporary.path().join("workspace.pigeonbackup");
    let mut profile = Profile::open(&source).unwrap();
    let db = profile.connection_mut();
    fixture(db);
    lead(db, ALPHA, "Persisted opportunity", Some(1), Some(1));
    let digest = attach_fixture(db, &source);
    db.execute(
        "INSERT INTO credential_cleanup VALUES('fixture-removed-slot')",
        [],
    )
    .unwrap();
    backup::create(db, &source, &mut File::create(&chosen).unwrap()).unwrap();
    assert_eq!(
        db_count(
            db,
            "SELECT count(*) FROM email_endpoints WHERE credential_slot IS NOT NULL"
        ),
        1
    );
    let mut restored = Profile::open(&destination).unwrap();
    let db = restored.connection_mut();
    assert!(backup::restore(db, &destination, &chosen, false).is_err());
    db.execute("UPDATE dispatch_control SET suspended=0", [])
        .unwrap();
    assert_eq!(
        backup::restore(db, &destination, &chosen, true).err(),
        Some(DataError::Busy)
    );
    db.execute("UPDATE dispatch_control SET suspended=1", [])
        .unwrap();
    let result = backup::restore(db, &destination, &chosen, true).unwrap();
    assert!(destination.join(result.recovery_file).is_file());
    assert_eq!(result.attachments, 1);
    assert_eq!(
        fs::read(destination.join("attachments").join(digest)).unwrap(),
        b"Synthetic attachment text"
    );
    assert_eq!(db_count(db, "SELECT count(*) FROM leads"), 1);
    assert_eq!(db_count(db, "SELECT count(*) FROM contacts"), 3);
    assert_eq!(db_count(db, "SELECT count(*) FROM campaigns"), 2);
    assert_eq!(
        db_count(
            db,
            "SELECT count(*) FROM delivery_jobs WHERE state='accepted'"
        ),
        3
    );
    assert_eq!(
        db_count(
            db,
            "SELECT count(*) FROM delivery_jobs WHERE state='uncertain'"
        ),
        1
    );
    assert_eq!(
        db_count(
            db,
            "SELECT count(*) FROM delivery_executions WHERE state='active'"
        ),
        0
    );
    assert_eq!(db_count(db, "SELECT suspended FROM dispatch_control"), 1);
    assert_eq!(
        db_count(
            db,
            "SELECT count(*) FROM email_endpoints WHERE credential_slot IS NOT NULL OR health='verified'"
        ),
        0
    );
    assert_eq!(db_count(db, "SELECT count(*) FROM credential_cleanup"), 0);
    assert_eq!(
        db_count(
            db,
            "SELECT count(*) FROM inbox_settings WHERE poll_minutes>0 OR last_success_ms IS NOT NULL"
        ),
        0
    );
}

#[test]
fn backup_rejects_corruption_traversal_manifest_mismatch_and_preserves_current_workspace() {
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("profile");
    let chosen = temporary.path().join("workspace.pigeonbackup");
    let mut profile = Profile::open(&root).unwrap();
    let db = profile.connection_mut();
    lead(db, ALPHA, "Keep this", None, None);
    let digest = attach_fixture(db, &root);
    backup::create(db, &root, &mut File::create(&chosen).unwrap()).unwrap();
    let corrupt = temporary.path().join("bad.pigeonbackup");
    fs::write(&corrupt, b"not a ZIP").unwrap();
    assert!(backup::restore(db, &root, &corrupt, true).is_err());
    let mut commented = ZipWriter::new(File::create(&corrupt).unwrap());
    commented
        .set_comment("Not emitted by the V1 writer")
        .unwrap();
    commented.finish().unwrap();
    assert_eq!(
        backup::restore(db, &root, &corrupt, true).err(),
        Some(DataError::MalformedFile)
    );
    let mut truncated = fs::read(&chosen).unwrap();
    truncated.pop();
    fs::write(&corrupt, truncated).unwrap();
    assert_eq!(
        backup::restore(db, &root, &corrupt, true).err(),
        Some(DataError::MalformedFile)
    );
    for (name, contents) in [
        ("../escape", "x"),
        ("manifest.json", "{}"),
        ("assets/short", "x"),
    ] {
        let mut zip = ZipWriter::new(File::create(&corrupt).unwrap());
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(contents.as_bytes()).unwrap();
        zip.finish().unwrap();
        assert!(backup::restore(db, &root, &corrupt, true).is_err());
    }
    let mut good = ZipArchive::new(File::open(&chosen).unwrap()).unwrap();
    let mut entry = good.by_name("manifest.json").unwrap();
    let mut manifest: Value = serde_json::from_reader(&mut entry).unwrap();
    drop(entry);
    let mut bad_schema = manifest.clone();
    bad_schema["schemaVersion"] = 999.into();
    manifest["files"]["workspace.sqlite3"]["sha256"] = "0".repeat(64).into();
    for (metadata, expected) in [
        (bad_schema, DataError::UnsupportedFile),
        (manifest, DataError::MalformedFile),
    ] {
        let mut zip = ZipWriter::new(File::create(&corrupt).unwrap());
        for name in ["workspace.sqlite3", &format!("assets/{digest}")] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            std::io::copy(&mut good.by_name(name).unwrap(), &mut zip).unwrap();
        }
        zip.start_file("manifest.json", SimpleFileOptions::default())
            .unwrap();
        serde_json::to_writer(&mut zip, &metadata).unwrap();
        zip.finish().unwrap();
        assert_eq!(
            backup::restore(db, &root, &corrupt, true).err(),
            Some(expected)
        );
    }
    let mut zip = ZipWriter::new(File::create(&corrupt).unwrap());
    zip.start_file(
        format!("assets/{}", "0".repeat(64)),
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
    )
    .unwrap();
    std::io::copy(&mut std::io::repeat(0).take(26_214_401), &mut zip).unwrap();
    zip.finish().unwrap();
    assert_eq!(
        backup::restore(db, &root, &corrupt, true).err(),
        Some(DataError::FileLimit)
    );
    let mut zip = ZipWriter::new(File::create(&corrupt).unwrap());
    for index in 0..20_003 {
        zip.start_file(format!("assets/{index:064x}"), SimpleFileOptions::default())
            .unwrap();
    }
    zip.finish().unwrap();
    assert_eq!(
        backup::restore(db, &root, &corrupt, true).err(),
        Some(DataError::FileLimit)
    );
    assert!(!temporary.path().join("escape").exists());
    assert_eq!(db_count(db, "SELECT count(*) FROM leads"), 1);
    fs::write(
        root.join("attachments").join(&digest),
        b"damaged attachment",
    )
    .unwrap();
    assert!(backup::create(db, &root, &mut File::create(&corrupt).unwrap()).is_err());
    assert!(backup::restore(db, &root, &chosen, true).is_err());
    assert_eq!(db_count(db, "SELECT count(*) FROM leads"), 1);
}

#[test]
#[ignore = "explicit benchmark on synthetic workloads"]
fn benchmark_operations() {
    let count = std::env::var("PIGEON_OPS_BENCH_COUNT")
        .unwrap()
        .parse::<i64>()
        .unwrap();
    assert!([100, 1000, 10_000, 50_000].contains(&count));
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("profile");
    let mut profile = Profile::open(&root).unwrap();
    let db = profile.connection_mut();
    let before = fs::metadata(root.join("workspace.sqlite3")).unwrap().len();
    fixture(db);
    let tx = db.transaction().unwrap();
    tx.execute_batch("INSERT INTO campaigns(id,name,body,step,updated_at_ms) VALUES(3,'Scale fixture','{}',6,1);
        INSERT INTO campaign_revisions(id,campaign_id,version,draft_revision,renderer_version,digest,frozen,validation,validated_at_ms,prepared_at_ms)
        VALUES(3,3,1,1,1,printf('%064d',3),'{}','{}',1,1);
        INSERT INTO delivery_executions(id,campaign_id,revision_id,account_id,sequence,confirmation_key,confirmation_digest,config_fingerprint,
            policy,state,created_at_ms,updated_at_ms) VALUES(100,3,3,1,1,printf('%036d',100),printf('%064d',100),printf('%064d',100),'{}','active',1,1);").unwrap();
    tx.execute("WITH RECURSIVE entries(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM entries WHERE n<?1)
        INSERT INTO leads(id,email_key,manual_name,manual_organization,title,opportunity_key,campaign_id,stage_id,created_ms,updated_ms)
        SELECT n,printf('school-%06d@ops.example.test',n),'Fixture contact',printf('School %06d',n),
            printf('Opportunity %06d',n),'school outreach',3,(n%11)+1,?2,?2+n FROM entries",params![count,AT]).unwrap();
    tx.execute(
        "INSERT INTO lead_attributions SELECT id,3,'campaign',?1 FROM leads",
        [AT],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO lead_stage_history(lead_id,to_stage_id,changed_ms,source)
        SELECT id,stage_id,?1,'operator' FROM leads",
        [AT],
    )
    .unwrap();
    tx.execute("INSERT INTO opportunity_values SELECT id,'estimated',CASE id%2 WHEN 0 THEN 'NPR' ELSE 'USD' END,15000
        FROM leads WHERE id%3=0",[]).unwrap();
    tx.execute("INSERT INTO campaign_recipients SELECT 3,id-1,email_key,1,json_object('email',email_key),'{}' FROM leads",[]).unwrap();
    tx.execute("UPDATE campaign_revisions SET sealed=1 WHERE id=3", [])
        .unwrap();
    tx.execute("INSERT INTO delivery_jobs(id,execution_id,revision_id,account_id,position,email_key,message_id,state,due_ms,accepted_at_ms)
        SELECT id+1000,100,3,1,id-1,email_key,printf('scale-%d@ops.example.test',id),'accepted',?1,?1 FROM leads",[AT]).unwrap();
    tx.execute(
        "INSERT INTO inbox_conversations(id,account_id,root_job_id,created_ms)
        SELECT id+1000,1,id+1000,?1 FROM leads",
        [AT],
    )
    .unwrap();
    tx.execute("INSERT INTO inbox_conversation_jobs(job_id,conversation_id) SELECT id+1000,id+1000 FROM leads",[]).unwrap();
    tx.execute("INSERT INTO inbox_messages(id,account_id,content_key,sender_key,subject,received_ms,observed_ms,origin,payload,classification,confidence,outgoing_job_id,reason)
        SELECT id+1000,1,printf('%064d',id+1000),email_key,'Synthetic scale reply',?1,?1,'inbound',?2,
            CASE id%2 WHEN 0 THEN 'human_reply' ELSE 'automatic_reply' END,'confirmed',id+1000,'scale_fixture' FROM leads",
        params![AT+1,payload()]).unwrap();
    tx.execute("INSERT INTO inbox_conversation_messages(message_id,conversation_id) SELECT id+1000,id+1000 FROM leads",[]).unwrap();
    tx.commit().unwrap();
    drop(profile);
    let database_bytes = fs::metadata(root.join("workspace.sqlite3")).unwrap().len();
    let mut profile = Profile::open(&root).unwrap();
    let db = profile.connection_mut();
    let mut times = serde_json::Map::new();
    let mut measure = |name: &str, work: &mut dyn FnMut()| {
        let timer = Instant::now();
        work();
        times.insert(name.into(), json!(timer.elapsed().as_secs_f64() * 1000.0));
    };
    measure("lead_page_ms", &mut || {
        assert_eq!(
            ops::leads(db, input(json!({"offset":(count/2) as u32})))
                .unwrap()
                .rows
                .len(),
            40
        )
    });
    measure("kanban_ms", &mut || {
        assert_eq!(ops::board(db, Default::default()).unwrap().len(), 11)
    });
    let record = value(ops::lead_detail(db, 1).unwrap());
    measure("transition_ms", &mut || {
        ops::move_leads(db, vec![revision(&record)], 3).unwrap()
    });
    measure("search_ms", &mut || {
        assert_eq!(
            ops::leads(
                db,
                input(json!({"search":"school 000010","stageId":11,"campaignId":3}))
            )
            .unwrap()
            .total,
            1
        )
    });
    measure("overview_ms", &mut || {
        analytics::overview(db, AT).unwrap();
    });
    measure("campaign_analytics_ms", &mut || {
        let data = value(analytics::analytics(db, input(json!({"campaignId":3})), AT + 1).unwrap());
        assert_eq!(data["counts"]["uniqueContacted"], count);
    });
    measure("time_series_ms", &mut || {
        let data = value(
            analytics::analytics(
                db,
                input(json!({"campaignId":3,"accountId":1,"interval":"weekly",
            "from":"2026-12-01","through":"2026-12-31","timezone":"Asia/Kathmandu"})),
                AT,
            )
            .unwrap(),
        );
        assert_eq!(data["trend"].as_array().unwrap().len(), 5);
    });
    let report = input(json!({"kind":"leads","columns":[]}));
    for (ext, format, metric) in [
        ("csv", reports::Format::Csv, "csv_ms"),
        ("xlsx", reports::Format::Xlsx, "xlsx_ms"),
    ] {
        measure(metric, &mut || {
            assert_eq!(
                reports::write(
                    db,
                    &report,
                    format,
                    &mut File::create(temporary.path().join(ext)).unwrap()
                )
                .unwrap() as i64,
                count
            );
        });
    }
    attach_fixture(db, &root);
    let archive = temporary.path().join("scale.pigeonbackup");
    measure("backup_ms", &mut || {
        backup::create(db, &root, &mut File::create(&archive).unwrap()).unwrap();
    });
    let destination = temporary.path().join("restore");
    let mut restored = Profile::open(&destination).unwrap();
    measure("restore_ms", &mut || {
        backup::restore(restored.connection_mut(), &destination, &archive, true).unwrap();
    });
    assert_eq!(
        db_count(restored.connection_mut(), "SELECT count(*) FROM leads"),
        count
    );
    let mut p95 = serde_json::Map::new();
    if count == 50_000 {
        fn sample(mut run: impl FnMut()) -> f64 {
            run();
            let mut times = (0..20)
                .map(|_| {
                    let started = Instant::now();
                    run();
                    started.elapsed().as_secs_f64() * 1000.0
                })
                .collect::<Vec<_>>();
            times.sort_by(f64::total_cmp);
            times[18]
        }
        p95.insert(
            "leadPage".into(),
            json!(sample(|| {
                assert_eq!(
                    ops::leads(db, input(json!({"offset":25000})))
                        .unwrap()
                        .rows
                        .len(),
                    40
                );
            })),
        );
        p95.insert(
            "commonCampaignAnalytics".into(),
            json!(sample(|| {
                let result = value(
                    analytics::analytics(db, input(json!({"campaignId":3})), AT + 1).unwrap(),
                );
                assert_eq!(result["counts"]["uniqueContacted"], count);
                assert_eq!(result["counts"]["humanRespondents"], count / 2);
            })),
        );
        p95.insert(
            "overview".into(),
            json!(sample(|| {
                analytics::overview(db, AT).unwrap();
            })),
        );
        p95.insert(
            "inbox".into(),
            json!(sample(|| {
                assert_eq!(
                    inbox::messages(db, input(json!({"accountId":1,"search":""})))
                        .unwrap()
                        .len(),
                    51
                );
            })),
        );
        p95.insert(
            "campaignMonitor".into(),
            json!(sample(|| {
                assert_eq!(
                    pigeon_core::delivery::jobs(
                        db,
                        &pigeon_core::delivery::JobQuery {
                            execution_id: 100,
                            after_id: 26_000,
                            search: String::new(),
                            state: None
                        }
                    )
                    .unwrap()
                    .len(),
                    51
                );
            })),
        );
        let plans = [
            (
                "lead_page",
                "SELECT id FROM leads ORDER BY updated_ms DESC,id DESC LIMIT 40 OFFSET 25000",
            ),
            (
                "stage_page",
                "SELECT id FROM leads WHERE stage_id=4 ORDER BY updated_ms DESC,id DESC LIMIT 15",
            ),
            (
                "acceptances",
                "SELECT count(*) FROM delivery_jobs WHERE accepted_at_ms>=1796645400000 AND accepted_at_ms<1796731800000",
            ),
            (
                "reply_window",
                "SELECT count(*) FROM inbox_messages WHERE classification='human_reply' AND confidence='confirmed' AND received_ms>=1796645400000 AND received_ms<1796731800000",
            ),
        ];
        for (case, query) in plans {
            let mut plan = db.prepare(&format!("EXPLAIN QUERY PLAN {query}")).unwrap();
            let rows = plan
                .query_map([], |r| r.get::<_, String>(3))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            println!("PIGEON_PLAN {} {}", case, json!(rows));
        }
    }
    assert_eq!(
        db_count(
            restored.connection_mut(),
            "SELECT count(*) FROM inbox_conversations WHERE id>=1001"
        ),
        count
    );
    #[cfg(windows)]
    let peak_working_set = {
        use windows_sys::Win32::System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::GetCurrentProcess,
        };
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        let bytes = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        assert_ne!(
            unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut memory, bytes) },
            0
        );
        memory.PeakWorkingSetSize
    };
    #[cfg(not(windows))]
    let peak_working_set = 0usize;
    println!(
        "PIGEON_BENCH {}",
        json!({"leads":count,"newDeliveryJobs":count,"newConversations":count,
        "newMessages":count,"timingsMs":times,"databaseBytes":database_bytes,
        "databaseGrowthBytes":database_bytes-before,"archiveBytes":fs::metadata(archive).unwrap().len(),
        "peakWorkingSetBytes":peak_working_set,"p95Ms":p95,"p95Samples":if count==50_000 {20} else {0}})
    );
}
