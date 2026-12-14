use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use pigeon_core::{
    accounts::{Endpoint, Security},
    contacts::DataError,
    inbox::{
        self,
        imap::{ImapSource, InboxSource, PartKind, RawMessage, RawPart, Selection},
        mime,
    },
    storage::Profile,
};
use rusqlite::Connection;
use serde_json::{Value, json};

const NOW: i64 = 1_796_645_400_000;
const PASSWORD: &str = "synthetic-controlled-imap-value";

fn account(db: &Connection) -> i64 {
    db.execute(
        "INSERT INTO email_accounts(display_name,sender_email,sender_name,reply_to,preset)
        VALUES('Inbox fixture','inbound@example.test','','','custom')",
        [],
    )
    .unwrap();
    db.last_insert_rowid()
}

fn raw(uid: u32, subject: &str) -> RawMessage {
    RawMessage { uid, received_ms: NOW, provider_thread: None, attachment_count: 0, parts: Vec::new(),
        header: format!("From: School <reply@example.test>\r\nTo: inbound@example.test\r\nSubject: {subject}\r\nMessage-ID: <m{uid}@example.test>\r\n\r\n").into_bytes() }
}

struct Fixture {
    epoch: u32,
    uids: Vec<u32>,
    fetch_failure: Option<u32>,
    arrival: Option<u32>,
}

impl InboxSource for Fixture {
    fn examine(&mut self, folder: &str) -> Result<Selection, DataError> {
        assert_eq!(folder, "INBOX");
        let highest_uid = self.uids.iter().copied().max().unwrap_or_default();
        if let Some(uid) = self.arrival.take() {
            self.uids.push(uid);
        }
        Ok(Selection {
            validity: self.epoch,
            highest_uid,
        })
    }
    fn search(
        &mut self,
        first: u32,
        last: u32,
        _since: Option<i64>,
    ) -> Result<Vec<u32>, DataError> {
        Ok(self
            .uids
            .iter()
            .copied()
            .filter(|uid| (first..=last).contains(uid))
            .collect())
    }
    fn fetch(&mut self, uid: u32) -> Result<RawMessage, DataError> {
        if self.fetch_failure == Some(uid) {
            return Err(DataError::Timeout);
        }
        Ok(raw(uid, "Synthetic inbox"))
    }
}

fn sync(
    db: &mut Connection,
    account: i64,
    epoch: u32,
    ids: Vec<u32>,
    stop_at: Option<u32>,
) -> inbox::Status {
    inbox::synchronize(
        db,
        account,
        1,
        "fixture-key",
        || {
            Ok(Fixture {
                epoch,
                uids: ids,
                fetch_failure: stop_at,
                arrival: None,
            })
        },
        || Ok(NOW),
    )
    .unwrap()
}

fn count(db: &Connection, table: &str) -> u32 {
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn bounded_checkpoint_commits_only_fully_processed_pages_and_survives_restart() {
    let temp = tempfile::tempdir().unwrap();
    let id = {
        let mut profile = Profile::open(temp.path()).unwrap();
        let db = profile.connection_mut();
        let id = account(db);
        let result = sync(db, id, 9, (1..=22).collect(), Some(14));
        assert_eq!(result.state, "failed");
        assert_eq!(result.folders[0].last_uid, 12);
        assert_eq!(count(db, "inbox_messages"), 12);
        id
    };
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    inbox::recover(db).unwrap();
    assert_eq!(inbox::status(db, id).unwrap().folders[0].last_uid, 12);
    let result = sync(db, id, 9, (1..=25).collect(), None);
    assert_eq!(result.state, "healthy");
    assert_eq!(result.folders[0].last_uid, 25);
    assert_eq!(count(db, "inbox_messages"), 25);
    assert_eq!(sync(db, id, 9, (1..=25).collect(), None).state, "healthy");
    assert_eq!(count(db, "inbox_observations"), 25);
}

#[test]
fn epoch_reset_rescans_without_duplicate_messages_and_requires_review() {
    let temp = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    let id = account(db);
    assert_eq!(sync(db, id, 1, vec![1, 2], None).state, "healthy");
    let result = sync(db, id, 2, vec![1, 2, 3], None);
    assert_eq!(result.state, "coverage_review");
    assert!(result.folders[0].reset_pending);
    assert_eq!(count(db, "inbox_mailbox_epochs"), 2);
    assert_eq!(count(db, "inbox_observations"), 5);
    assert_eq!(count(db, "inbox_messages"), 3);
    assert!(inbox::acknowledge_coverage(db, id, false).is_err());
    inbox::acknowledge_coverage(db, id, true).unwrap();
    assert_eq!(inbox::status(db, id).unwrap().state, "idle");
    assert_eq!(sync(db, id, 2, vec![1, 2, 3], None).state, "healthy");
    assert_eq!(sync(db, id, 1, vec![1, 2, 3], None).state, "failed");
}

#[test]
fn new_arrival_during_snapshot_defers_health_and_accounts_are_isolated() {
    let temp = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(temp.path()).unwrap();
    let db = profile.connection_mut();
    let one = account(db);
    let two = account(db);
    let result = inbox::synchronize(
        db,
        one,
        1,
        "fixture-key",
        || {
            Ok(Fixture {
                epoch: 10,
                uids: vec![1],
                fetch_failure: None,
                arrival: Some(2),
            })
        },
        || Ok(NOW),
    )
    .unwrap();
    assert_eq!(result.state, "idle");
    assert_eq!(result.folders[0].last_uid, 1);
    assert_eq!(result.folders[0].high_water, Some(2));
    assert_eq!(sync(db, one, 10, vec![1, 2], None).state, "healthy");
    assert_eq!(sync(db, two, 10, vec![1, 2], None).state, "healthy");
    assert_eq!(count(db, "inbox_messages"), 4);
}

#[test]
fn incoming_mime_bounds_header_and_metadata_and_strips_active_html() {
    let mut raw = raw(1, "=?UTF-8?B?4KSq4KWN4KSw4KS44KWN4KSk4KS+4KS1?=");
    raw.parts.push(RawPart { kind: PartKind::Html, bytes: b"<b>hello</b><script>window.__TAURI__</script><img src=https://outside.test/x><form><input></form><a href=javascript:alert(1)>go</a>".to_vec(),
        charset: "utf-8".into(), encoding: "8bit", truncated: false });
    raw.parts.push(RawPart {
        kind: PartKind::Plain,
        bytes: b"caf=E9".to_vec(),
        charset: "iso-8859-1".into(),
        encoding: "quoted-printable",
        truncated: false,
    });
    let parsed = mime::parse(&raw);
    assert_eq!(parsed.subject, "प्रस्ताव");
    assert_eq!(parsed.payload.plain, "café");
    assert_eq!(parsed.payload.html, "<b>hello</b>go");
    raw.header.resize(33 * 1024, b'x');
    let truncated = mime::parse(&raw);
    assert!(truncated.payload.malformed);
    assert!(truncated.payload.html.is_empty());
}

#[test]
fn malformed_mime_metadata_and_random_truncated_headers_have_bounded_results() {
    let mut message = raw(1, "Controlled malformed message");
    message.header.truncate(message.header.len() - 2);
    assert!(mime::parse(&message).payload.coverage_gap);
    message
        .header
        .extend_from_slice(b"Message-ID: <duplicate@example.test>\r\n\r\n");
    assert!(mime::parse(&message).payload.malformed);

    let mut message = raw(2, "Controlled part decoding");
    message.parts.push(RawPart {
        kind: PartKind::Plain,
        bytes: b"???".to_vec(),
        charset: "utf-8".into(),
        encoding: "base64",
        truncated: false,
    });
    let parsed = mime::parse(&message);
    assert!(!parsed.payload.explicit_opt_out);
    assert!(parsed.payload.notice.is_none());

    // Keep the corpus reproducible and independent of filesystem and network inputs.
    let mut state = 31u32;
    for length in 0..256 {
        message.header = (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect();
        let parsed = mime::parse(&message);
        assert!(parsed.subject.len() <= 1024 && !parsed.payload.explicit_opt_out);
        assert_eq!(parsed.key, mime::parse(&message).key);
    }
}

#[test]
fn long_valid_thread_headers_do_not_establish_complete_reply_coverage() {
    for name in ["In-Reply-To", "References"] {
        let mut message = raw(1, "Re: Synthetic thread");
        let original = message.header[..message.header.len() - 2].to_vec();
        let ids = (1..=21).map(|index| format!("<reply-{index}@example.test>"));
        for (count, must_review) in [(20, false), (21, true)] {
            let folded = ids.clone().take(count).collect::<Vec<_>>().join("\r\n ");
            message.header.clone_from(&original);
            message
                .header
                .extend_from_slice(format!("{name}: {folded}\r\n\r\n").as_bytes());
            let parsed = mime::parse(&message);
            assert_eq!(
                parsed.payload.in_reply_to.len() + parsed.payload.references.len(),
                20
            );
            assert_eq!(parsed.payload.malformed, must_review);
            assert_eq!(parsed.payload.coverage_gap, must_review);
        }
    }
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn loopback_imap_reads_uid_peek_over_verified_tls_and_classifies_network_failure() {
    let temp = tempfile::tempdir().unwrap();
    let entry = json!({
        "uid":1,
        "raw":"From: School <reply@example.test>\r\nTo: inbound@example.test\r\nSubject: Synthetic wire\r\nMessage-ID: <wire@example.test>\r\nContent-Type: multipart/mixed; boundary=fixture\r\n\r\n--fixture\r\nContent-Type: text/plain\r\n\r\nSynthetic body\r\n--fixture--\r\n",
        "structure":"((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"8BIT\" 14 1)(\"APPLICATION\" \"OCTET-STREAM\" (\"NAME\" \"../../fixture.exe\") NIL NIL \"BASE64\" 9881 NIL (\"ATTACHMENT\" (\"FILENAME\" \"../../fixture.exe\"))) \"MIXED\" (\"BOUNDARY\" \"fixture\") NIL)",
        "sections":{"1":"Synthetic body"}
    });
    let config = temp.path().join("mailbox.json");
    let settings = |rest: Option<(&str, Value)>, entries: Vec<Value>| {
        let mut settings = json!({"duplicateSearch":true,"mailboxes":{"INBOX":{"validity":42,"messages":entries}}});
        if let Some((key, value)) = rest {
            settings[key] = value;
        }
        fs::write(&config, serde_json::to_vec(&settings).unwrap()).unwrap();
    };
    settings(None, vec![entry.clone()]);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/controlled-inbox.mjs");
    let mut server = Server(
        Command::new("node")
            .arg(script)
            .arg(temp.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let port_file = temp.path().join("ports.json");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !port_file.exists() {
        assert!(Instant::now() < deadline && server.0.try_wait().unwrap().is_none());
        thread::sleep(Duration::from_millis(50));
    }
    let ports: Value = serde_json::from_slice(&fs::read(port_file).unwrap()).unwrap();
    let ca = fs::read(temp.path().join("ca.pem")).unwrap();
    let endpoint = Endpoint {
        host: "localhost".into(),
        port: ports["implicit"].as_u64().unwrap() as u16,
        security: Security::Tls,
        username: "inbound@example.test".into(),
    };
    assert!(matches!(
        ImapSource::connect(&endpoint, PASSWORD, None),
        Err(DataError::Tls)
    ));
    assert!(matches!(
        ImapSource::connect(&endpoint, "wrong-synthetic-password", Some(&ca)),
        Err(DataError::Authentication)
    ));
    let mut start_tls = endpoint.clone();
    start_tls.port = ports["startTls"].as_u64().unwrap() as u16;
    start_tls.security = Security::StartTls;
    let mut transport = ImapSource::connect(&start_tls, PASSWORD, Some(&ca)).unwrap();
    assert_eq!(transport.examine("INBOX").unwrap().validity, 42);
    drop(transport);
    let profile_dir = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(profile_dir.path()).unwrap();
    let db = profile.connection_mut();
    let id = account(db);
    let synchronizer = |db: &mut Connection| {
        inbox::synchronize(
            db,
            id,
            1,
            "synthetic-server",
            || ImapSource::connect(&endpoint, PASSWORD, Some(&ca)),
            || Ok(NOW),
        )
        .unwrap()
    };
    let result = synchronizer(db);
    assert_eq!(result.state, "healthy", "{:?}", result.failure);
    assert_eq!(result.folders[0].last_uid, 1);
    let subject: String = db
        .query_row("SELECT subject FROM inbox_messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(subject, "Synthetic wire");
    let payload: String = db
        .query_row("SELECT payload FROM inbox_messages", [], |r| r.get(0))
        .unwrap();
    let payload: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(payload["attachmentCount"], 1);
    assert_eq!(payload["plain"], "Synthetic body");
    assert!(!payload.to_string().contains("fixture.exe"));
    let mut second = entry.clone();
    second["uid"] = json!(2);
    second["raw"] = json!(
        "From: reply@example.test\r\nTo: inbound@example.test\r\nSubject: Re: Synthetic wire\r\n\r\nAdditional body"
    );
    settings(
        Some(("disconnectUid", json!(2))),
        vec![entry.clone(), second.clone()],
    );
    assert_eq!(synchronizer(db).state, "failed");
    assert_eq!(inbox::status(db, id).unwrap().folders[0].last_uid, 1);
    settings(None, vec![entry, second]);
    assert_eq!(synchronizer(db).state, "healthy");
    assert_eq!(count(db, "inbox_messages"), 2);
}
