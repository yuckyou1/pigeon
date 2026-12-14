use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    time::{Duration, Instant, SystemTime},
};

use pigeon_core::{
    attachments::{self, Attachment, Limits},
    campaigns::{self, Audience, Content, Draft, Rate, ReplyMode, SignatureMode},
    contacts::{DataError, NOW},
    personalization::{self, Body, Context, Source},
    storage::Profile,
    templates::{self, Signature, TemplateDraft},
};
use rusqlite::{Connection, params};
use serde_json::json;

fn body(value: &str) -> Body {
    Body {
        rich: json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":value}]}]}),
        plain: None,
    }
}

fn source() -> Source {
    Source {
        subject: "Proposal for {{organization}}".into(),
        body: body("नमस्ते {{first_name | default: \"there\"}}!"),
        fallbacks: Context::new(),
    }
}

fn template() -> TemplateDraft {
    TemplateDraft {
        name: "School introduction".into(),
        category: "Proposal".into(),
        tags: vec!["Schools".into()],
        source: source(),
        signature_id: None,
        no_signature: false,
        attachments: Vec::new(),
    }
}

fn profile(root: &Path) -> Profile {
    Profile::open(root).unwrap()
}

fn fixture_account(db: &Connection) -> i64 {
    db.execute(
        "INSERT INTO email_accounts(display_name,sender_email,sender_name,reply_to,preset)
        VALUES('Fixture','sender@example.test','Fixture Sender','reply@example.test','custom')",
        [],
    )
    .unwrap();
    let id = db.last_insert_rowid();
    db.execute("INSERT INTO email_endpoints(account_id,protocol,host,port,security,username,credential_slot)
        VALUES(?1,'smtp','localhost',465,'tls','fixture','synthetic-slot-reference')",[id]).unwrap();
    id
}

fn campaign(account_id: i64) -> Draft {
    Draft {
        name: "Synthetic outreach".into(),
        step: 1,
        template_version_id: None,
        attachments: Vec::new(),
        content: Content {
            account_id: Some(account_id),
            source: source(),
            ..Content::default()
        },
        audience: Audience::default(),
    }
}

fn sample_contact(db: &Connection, name: &str, organization: &str, email: &str) -> i64 {
    db.execute(
        "INSERT INTO contacts(email,email_key,first_name,organization,created_at_ms,updated_at_ms)
        VALUES(?1,?1,?2,?3,0,0)",
        params![email, name, organization],
    )
    .unwrap();
    db.last_insert_rowid()
}

#[test]
fn professional_document_supports_safe_styles_tables_and_legacy_rendering() {
    let known = BTreeSet::from(["first_name".to_owned()]);
    let context = Context::from([("first_name".to_owned(), "आशा & परिवार".to_owned())]);
    let source = Source {
        subject: "A note for {{first_name}}".into(),
        body: Body {
            rich: json!({"type":"doc","content":[
                {"type":"blockquote","content":[{"type":"paragraph","attrs":{"indent":2},"content":[
                    {"type":"text","text":"Hi {{first_name}}","marks":[
                        {"type":"strike"},
                        {"type":"textStyle","attrs":{"fontFamily":"Georgia","fontSize":"18px","color":"#205070"}},
                        {"type":"highlight","attrs":{"color":"#f0f0a0"}}
                    ]}
                ]}]},
                {"type":"horizontalRule"}
            ]}),
            plain: None,
        },
        ..Source::default()
    };
    let digest = "2".repeat(64);
    let signature = Body {
        rich: json!({"type":"doc","content":[{"type":"emailTable","attrs":{"accent":"#abc"},"content":[
            {"type":"tableRow","content":[{"type":"tableCell","attrs":{"padding":8,"width":200},"content":[
                {"type":"paragraph","content":[{"type":"inlineImage","attrs":{"digest":digest,"alt":"Company & logo","width":80,"height":40}}]},
                {"type":"paragraph","content":[{"type":"text","text":"Call our team","marks":[{"type":"link","attrs":{"href":"tel:+123456789"}}]}]}
            ]}]}
        ]}]}),
        plain: None,
    };
    let compiled = personalization::compile(&source, Some(&signature), &known).unwrap();
    assert_eq!(compiled.inline_images(), &BTreeSet::from([digest.clone()]));
    let rendered = compiled.render(&context);
    assert!(rendered.issues.is_empty());
    assert!(rendered.html.contains("margin-left:48px;"));
    assert!(
        rendered
            .html
            .contains("font-family:Georgia,serif;font-size:18px;color:#205070;")
    );
    assert!(rendered.html.contains("background-color:#f0f0a0;"));
    assert!(rendered.html.contains("आशा &amp; परिवार"));
    assert!(rendered.signature_html.contains("role=\"presentation\""));
    assert!(
        rendered
            .signature_html
            .contains("alt=\"Company &amp; logo\"")
    );
    assert!(rendered.signature_html.contains("href=\"tel:+123456789\""));
    assert!(rendered.plain.contains("[Image: Company & logo]"));
    assert!(personalization::compile_at_version(&source, Some(&signature), &known, 1).is_err());

    let legacy = Source {
        subject: "Legacy".into(),
        body: body("Hello {{first_name}}"),
        ..Source::default()
    };
    let old = personalization::compile_at_version(&legacy, None, &known, 1)
        .unwrap()
        .render(&context);
    assert_eq!(old.html, "<p>Hello आशा &amp; परिवार</p>");
    assert_eq!(
        old,
        personalization::compile(&legacy, None, &known)
            .unwrap()
            .render(&context)
    );

    let mut invalid_style = source.clone();
    invalid_style.body.rich["content"][0]["content"][0]["content"][0]["marks"][1]["attrs"]["fontFamily"] =
        json!("Unknown font; unsupported property");
    assert_eq!(
        personalization::compile(&invalid_style, None, &known).err(),
        Some(DataError::InvalidField)
    );
}

#[test]
fn professional_renderer_preserves_plain_only_delivery_and_formatted_signatures() {
    let mut source = Source {
        subject: "A text-only message".into(),
        ..Source::default()
    };
    source.body.plain = Some("A line with < and &\nA second line".into());
    let known = BTreeSet::new();
    let rendered = personalization::compile(&source, None, &known)
        .unwrap()
        .render(&Context::new());
    assert!(rendered.issues.is_empty());
    assert_eq!(rendered.plain, "A line with < and &\nA second line");
    assert!(rendered.html.is_empty());
    let compiled =
        personalization::compile(&source, Some(&body("Sender signature")), &known).unwrap();
    let with_signature = compiled.render(&Context::new());
    assert_eq!(
        with_signature.html,
        "<p>A line with &lt; and &amp;<br>A second line</p><p>Sender signature</p>"
    );
}

#[test]
fn professional_preflight_blocks_a_missing_inline_asset_before_freeze() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let sender = fixture_account(db);
    sample_contact(db, "Ash", "Fixture school", "office@example.test");
    let mut draft = campaign(sender);
    draft.audience.organization = "Fixture school".into();
    draft.content.source.body.rich["content"].as_array_mut().unwrap().push(json!({
        "type": "inlineImage", "attrs": { "digest": "1".repeat(64), "alt": "Fixture logo", "width": 120, "height": 90 }
    }));
    let saved = campaigns::save(db, None, None, draft).unwrap();
    let validation = campaigns::validate(db, root.path(), saved.id, saved.revision).unwrap();
    assert!(!validation.ready);
    assert!(
        validation
            .errors
            .iter()
            .any(|issue| issue.code == "inline_image_missing")
    );
    assert!(
        campaigns::finalize(
            db,
            root.path(),
            saved.id,
            saved.revision,
            &validation.digest
        )
        .is_err()
    );
}

fn suppression(db: &Connection, address: &str) {
    db.execute(
        "INSERT INTO suppressions(email_key,email,reason,source,added_at_ms)
        VALUES(?1,?1,'Fixture','manual',0)",
        [address],
    )
    .unwrap();
}

#[test]
fn standard_custom_sender_unicode_and_fallbacks_render_deterministically() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    db.execute("INSERT INTO custom_fields(label,label_key,field_type) VALUES('District','district','text')",[]).unwrap();
    let field = personalization::variables(db)
        .unwrap()
        .into_iter()
        .find(|var| var.label == "District")
        .unwrap();
    let id = sample_contact(db, "", "शिक्षा <a>", "office@example.test");
    db.execute("INSERT INTO custom_values(contact_id,field_id,value) VALUES(?1,1,'काठमाडौं & {{never_evaluate}}')",[id]).unwrap();
    let account_id = fixture_account(db);
    let mut source = source();
    source.body = body(&format!(
        "नमस्ते {{{{first_name | default: \"साथी\"}}}}, {{{{{}}}}} from {{{{sender_name}}}}",
        field.key
    ));
    let rendered = templates::preview(db, &source, None, Some(id), Some(account_id)).unwrap();
    assert_eq!(rendered.subject, "Proposal for शिक्षा <a>");
    assert!(rendered.html.contains("काठमाडौं &amp; {{never_evaluate}}"));
    assert_eq!(
        rendered.plain,
        "नमस्ते साथी, काठमाडौं & {{never_evaluate}} from Fixture Sender"
    );
    assert!(rendered.issues.is_empty());
    assert_eq!(
        rendered,
        templates::preview(db, &source, None, Some(id), Some(account_id)).unwrap()
    );
    db.execute("UPDATE custom_fields SET label='New name' WHERE id=1", [])
        .unwrap();
    assert_eq!(
        rendered,
        templates::preview(db, &source, None, Some(id), Some(account_id)).unwrap()
    );
}

#[test]
fn variable_diagnostics_and_header_injection_are_bounded() {
    let known = BTreeSet::from(["organization".into(), "first_name".into()]);
    let mut source = source();
    source.body = body("{{unknown}} {{first_name}} {{first_name | execute: \"unsafe\"}}");
    let program = personalization::compile(&source, None, &known).unwrap();
    let rendered = program.render(&Context::from([(
        "organization".into(),
        "school\r\nBcc: x@y.test".into(),
    )]));
    for code in [
        "unknown_variable",
        "missing_variable",
        "malformed_variable",
        "invalid_subject",
    ] {
        assert!(
            rendered.issues.iter().any(|issue| issue.code == code),
            "{code}"
        );
    }
    assert!(rendered.subject.is_empty());
    source.subject = "Literal\r\nBcc: bad@example.test".into();
    assert!(personalization::compile(&source, None, &known).is_err());
    source.subject = "{{organization}}".into();
    source.body = body(&"{{organization}}".repeat(201));
    assert_eq!(
        personalization::compile(&source, None, &known).err(),
        Some(DataError::FileLimit)
    );
    source.body = body(&"{{organization}}".repeat(199));
    let rendered = personalization::compile(&source, None, &known)
        .unwrap()
        .render(&Context::from([("organization".into(), "<".repeat(1024))]));
    assert!(
        rendered
            .issues
            .iter()
            .any(|issue| issue.code == "render_limit")
    );
    assert!(rendered.html.len() <= 128 * 1024);
}

#[test]
fn rich_schema_discards_inert_attributes_and_rejects_active_nodes_and_urls() {
    let mut source = source();
    source.subject = "Safe".into();
    let known = BTreeSet::new();
    source.body.rich = json!({"type":"doc","content":[{"type":"paragraph","attrs":{"onclick":"alert(1)","style":"background:url(https://remote.invalid)","textAlign":"center"},
        "content":[{"type":"text","text":"<script>alert(1)</script>","marks":[{"type":"bold"}]}]}]});
    let render = personalization::compile(&source, None, &known)
        .unwrap()
        .render(&Context::new());
    assert_eq!(
        render.html,
        "<p align=\"center\"><strong>&lt;script&gt;alert(1)&lt;/script&gt;</strong></p>"
    );
    for kind in ["script", "iframe", "image", "form"] {
        source.body.rich = json!({"type":"doc","content":[{"type":kind,"attrs":{"src":"https://remote.invalid"}}]});
        assert_eq!(
            personalization::compile(&source, None, &known).err(),
            Some(DataError::InvalidField)
        );
    }
    for href in [
        "javascript:alert(1)",
        "data:text/html,test",
        "//remote.invalid",
        "file:///C:/private",
        "https://user:password@remote.invalid",
        "mailto:x@example.test?bcc=y@example.test",
        "https://{{website}}",
    ] {
        assert!(!personalization::safe_link(href), "{href}");
    }
    assert!(personalization::safe_link(
        "https://example.test/proposal?x=1&y=2"
    ));
    assert!(personalization::safe_link("mailto:office@example.test"));
}

#[test]
fn template_draft_versions_restore_and_deletion_survive_restart() {
    let root = tempfile::tempdir().unwrap();
    let (id, attachment);
    {
        let mut profile = profile(root.path());
        let db = profile.connection_mut();
        let file = root.path().join("proposal.txt");
        fs::write(&file, "Synthetic proposal").unwrap();
        let asset = attachments::import_file(db, root.path(), &file).unwrap();
        attachment = Attachment {
            digest: asset.digest,
            display_name: "proposal.txt".into(),
        };
        let mut input = template();
        input.attachments.push(attachment.clone());
        let draft = templates::save(db, None, None, input).unwrap();
        id = draft.id;
        let first = templates::create_version(db, id, draft.revision, None).unwrap();
        let version = first.versions[0].id;
        assert!(
            db.execute(
                "UPDATE template_versions SET source='{}' WHERE id=?1",
                [version]
            )
            .is_err()
        );
        assert!(
            db.execute(
                "DELETE FROM template_attachments WHERE version_id=?1",
                [version]
            )
            .is_err()
        );
        let mut edited = first.draft;
        edited.name = "Renamed proposal".into();
        edited.source.subject = "Revised subject".into();
        let saved = templates::save(db, Some(id), Some(first.revision), edited).unwrap();
        let restored = templates::create_version(db, id, saved.revision, Some(version)).unwrap();
        assert_eq!(restored.versions[0].version, 2);
        assert_eq!(restored.draft.source, source());
        assert_eq!(templates::version(db, version).unwrap().source, source());
        let duplicate = templates::duplicate(db, id).unwrap();
        assert_ne!(duplicate.id, id);
        templates::delete(db, duplicate.id, duplicate.revision).unwrap();
        templates::archive(db, id, restored.revision, true).unwrap();
    }
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let matching = templates::list(db, "renamed", true, 0).unwrap();
    assert_eq!(matching.len(), 1);
    let saved = templates::detail(db, id).unwrap();
    assert_eq!(saved.draft.attachments, vec![attachment]);
    assert_eq!(saved.versions.len(), 2);
    templates::delete(db, id, saved.revision).unwrap();
    assert!(templates::detail(db, id).is_err());
}

#[test]
fn managed_files_keep_verified_copies_and_cleanup_only_unreferenced_blobs() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let original = root.path().join("source.pdf");
    fs::write(&original, b"%PDF-1.4\nSynthetic notice\n%%EOF").unwrap();
    let receipt = attachments::import_file(db, root.path(), &original).unwrap();
    assert_eq!(
        receipt.digest,
        attachments::import_file(db, root.path(), &original)
            .unwrap()
            .digest
    );
    assert_eq!(receipt.media_type, "application/pdf");
    fs::remove_file(&original).unwrap();
    attachments::verify(root.path(), &receipt).unwrap();
    let second = root.path().join("unused.txt");
    fs::write(&second, "Synthetic unused").unwrap();
    let unused = attachments::import_file(db, root.path(), &second).unwrap();
    let mut draft = template();
    draft.attachments.push(Attachment {
        digest: receipt.digest.clone(),
        display_name: "proposal.pdf".into(),
    });
    templates::save(db, None, None, draft).unwrap();
    db.execute("UPDATE attachment_blobs SET touched_at_ms=0", [])
        .unwrap();
    let managed = root.path().join("attachments").join(&unused.digest);
    fs::OpenOptions::new()
        .write(true)
        .open(&managed)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(172800))
        .unwrap();
    assert_eq!(attachments::cleanup(db, root.path()).unwrap(), 1);
    assert!(!managed.exists());
    attachments::verify(root.path(), &receipt).unwrap();
    let managed = root.path().join("attachments").join(&receipt.digest);
    fs::write(&managed, b"%PDF-1.4\nChanged").unwrap();
    assert!(attachments::verify(root.path(), &receipt).is_err());
    fs::remove_file(managed).unwrap();
    assert_eq!(
        attachments::verify(root.path(), &receipt),
        Err(DataError::FileAccess)
    );
}

#[test]
fn attachment_type_size_and_path_traversal_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let executable = root.path().join("unsafe.exe");
    fs::write(&executable, b"%PDF-1.4").unwrap();
    assert_eq!(
        attachments::import_file(db, root.path(), &executable).err(),
        Some(DataError::UnsupportedFile)
    );
    let fake = root.path().join("fake.pdf");
    fs::write(&fake, b"MZ synthetic executable signature").unwrap();
    assert_eq!(
        attachments::import_file(db, root.path(), &fake).err(),
        Some(DataError::UnsupportedFile)
    );
    let leaf = root.path().file_name().unwrap();
    let traversing = root.path().join("..").join(leaf).join("fake.pdf");
    assert_eq!(
        attachments::import_file(db, root.path(), &traversing).err(),
        Some(DataError::FileAccess)
    );
    assert_eq!(
        attachments::asset(db, "../fake.pdf").err(),
        Some(DataError::InvalidInput)
    );
    attachments::set_limits(
        db,
        Limits {
            file_bytes: 1_048_576,
            message_bytes: 2_097_152,
        },
    )
    .unwrap();
    let too_big = fs::File::create(root.path().join("large.txt")).unwrap();
    too_big.set_len(1_048_577).unwrap();
    assert_eq!(
        attachments::import_file(db, root.path(), &root.path().join("large.txt")).err(),
        Some(DataError::FileLimit)
    );
    assert!(attachments::mime_bytes(1500) > 2000);
}

#[test]
#[cfg(windows)]
fn managed_attachment_import_rejects_a_parent_junction() {
    let temporary = tempfile::tempdir().unwrap();
    let target = temporary.path().join("ordinary");
    let junction = temporary.path().join("junction");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("synthetic.pdf"), b"%PDF-1.4\n%%EOF\n").unwrap();
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path $env:PIGEON_TEST_JUNCTION -Target $env:PIGEON_TEST_TARGET | Out-Null"])
        .env("PIGEON_TEST_JUNCTION", &junction)
        .env("PIGEON_TEST_TARGET", &target)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let workspace = tempfile::tempdir().unwrap();
    let mut profile = profile(workspace.path());
    let db = profile.connection_mut();
    assert!(matches!(
        attachments::import_file(db, workspace.path(), &junction.join("synthetic.pdf")),
        Err(DataError::FileAccess)
    ));
    assert!(attachments::import_file(db, workspace.path(), &target.join("synthetic.pdf")).is_ok());
}

#[test]
fn audience_reports_overlap_suppression_invalid_and_manual_exclusions() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let first = sample_contact(db, "Asha", "Nepal Schools", "office@example.test");
    let second = sample_contact(db, "Ravi", "Nepal Schools", "admin@example.test");
    let third = sample_contact(db, "Sam", "Other", "bad-address");
    suppression(db, "admin@example.test");
    db.execute_batch("INSERT INTO contact_lists(id,label,label_key) VALUES(1,'First','first'),(2,'Second','second');
        INSERT INTO contact_tags(id,label,label_key) VALUES(1,'School','school');").unwrap();
    db.execute(
        "INSERT INTO list_members(list_id,contact_id) VALUES(1,?1),(2,?1),(2,?2)",
        params![first, second],
    )
    .unwrap();
    db.execute(
        "INSERT INTO tag_members(tag_id,contact_id) VALUES(1,?1)",
        [second],
    )
    .unwrap();
    let result = campaigns::audience_page(
        db,
        Audience {
            lists: vec![1, 2],
            tags: vec![1],
            contacts: vec![third],
            exclusions: vec![third],
            organization: "Nepal".into(),
            ..Audience::default()
        },
        0,
    )
    .unwrap();
    assert_eq!(
        (
            result.counts.selected,
            result.counts.unique,
            result.counts.duplicates
        ),
        (7, 3, 4)
    );
    assert_eq!(
        (
            result.counts.eligible,
            result.counts.suppressed,
            result.counts.invalid,
            result.counts.excluded
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(result.recipients[2].reasons.len(), 2);
}

#[test]
fn preflight_inspects_errors_and_rechecks_sources_before_atomic_finalization() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let account_id = fixture_account(db);
    let first = sample_contact(db, "Asha", "", "one@example.test");
    let second = sample_contact(db, "Ravi", "Triveni", "two@example.test");
    let mut draft = campaign(account_id);
    draft.audience.contacts = vec![first, second];
    draft.content.schedule.timezone = "Invalid/Zone".into();
    draft.content.schedule.opens = "17:00".into();
    draft.content.reply_mode = ReplyMode::Override;
    draft.content.reply_to = "invalid".into();
    let record = campaigns::save(db, None, None, draft).unwrap();
    let result = campaigns::validate(db, root.path(), record.id, record.revision).unwrap();
    assert!(!result.ready);
    for code in [
        "invalid_timezone",
        "invalid_business_hours",
        "invalid_reply_to",
        "recipient_content_errors",
    ] {
        assert!(
            result.errors.iter().any(|issue| issue.code == code),
            "{code}"
        );
    }
    assert_eq!(
        campaigns::validation_page(db, record.id, record.revision, 0, true)
            .unwrap()
            .len(),
        1
    );
    let mut draft = record.draft;
    draft
        .content
        .source
        .fallbacks
        .insert("organization".into(), "School office".into());
    draft.content.schedule.timezone = "Asia/Kathmandu".into();
    draft.content.schedule.opens = "09:00".into();
    draft.content.reply_mode = ReplyMode::Inherit;
    let record = campaigns::save(db, Some(record.id), Some(record.revision), draft).unwrap();
    let clean = campaigns::validate(db, root.path(), record.id, record.revision).unwrap();
    assert!(clean.ready);
    suppression(db, "one@example.test");
    assert_eq!(
        campaigns::finalize(db, root.path(), record.id, record.revision, &clean.digest).err(),
        Some(DataError::PreviewRequired)
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM campaign_revisions", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM campaign_recipients", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    let clean = campaigns::validate(db, root.path(), record.id, record.revision).unwrap();
    assert!(clean.ready);
    assert_eq!(clean.counts.eligible, 1);
    let prepared =
        campaigns::finalize(db, root.path(), record.id, record.revision, &clean.digest).unwrap();
    assert_eq!(
        campaigns::finalize(db, root.path(), record.id, record.revision, &clean.digest)
            .unwrap()
            .id,
        prepared.id
    );
}

#[test]
fn prepared_messages_preserve_template_signature_attachment_and_recipient_snapshots() {
    let root = tempfile::tempdir().unwrap();
    let (campaign_id, revision_id, rendered);
    {
        let mut profile = profile(root.path());
        let db = profile.connection_mut();
        let sender = fixture_account(db);
        let contact = sample_contact(db, "Asha", "School", "one@example.test");
        let signature = templates::save_signature(
            db,
            Signature {
                id: None,
                revision: None,
                account_id: sender,
                name: "Closing".into(),
                body: body("Best regards, {{sender_name}}"),
                is_default: true,
            },
        )
        .unwrap();
        let file = root.path().join("proposal.pdf");
        fs::write(&file, b"%PDF-1.4\nSynthetic\n%%EOF").unwrap();
        let asset = attachments::import_file(db, root.path(), &file).unwrap();
        let mut draft = template();
        draft.signature_id = signature.id;
        draft.attachments.push(Attachment {
            digest: asset.digest.clone(),
            display_name: "proposal.pdf".into(),
        });
        let t = templates::save(db, None, None, draft).unwrap();
        let t = templates::create_version(db, t.id, t.revision, None).unwrap();
        let mut draft = campaign(sender);
        draft.audience.contacts = vec![contact];
        draft.template_version_id = Some(t.versions[0].id);
        draft.attachments = t.draft.attachments.clone();
        draft.content.source.subject = "Campaign for {{organization}}".into();
        draft.content.signature_mode = SignatureMode::Inherit;
        campaigns::set_account_rate(
            db,
            sender,
            Rate {
                daily: 12,
                hourly: 3,
                interval_seconds: 180,
            },
        )
        .unwrap();
        let record = campaigns::save(db, None, None, draft).unwrap();
        assert_eq!(
            templates::delete(db, t.id, t.revision),
            Err(DataError::Conflict)
        );
        let clean = campaigns::validate(db, root.path(), record.id, record.revision).unwrap();
        assert!(clean.ready, "{:?}", clean.errors);
        let preview = campaigns::preview(db, root.path(), record.id, 0, None).unwrap();
        assert_eq!(preview.rendered.subject, "Campaign for School");
        assert!(
            preview
                .rendered
                .plain
                .ends_with("Best regards, Fixture Sender")
        );
        let ready = campaigns::finalize(db, root.path(), record.id, record.revision, &clean.digest)
            .unwrap();
        assert_eq!(ready.frozen.effective_rate.daily, 12);
        campaign_id = record.id;
        revision_id = ready.id;
        rendered = preview.rendered;
        assert!(
            !serde_json::to_string(&ready)
                .unwrap()
                .contains("synthetic-slot-reference")
        );
        let mut edited = t.draft;
        edited.source.subject = "Edited template".into();
        templates::save(db, Some(t.id), Some(t.revision), edited).unwrap();
        db.execute(
            "UPDATE contacts SET organization='Edited organization' WHERE id=?1",
            [contact],
        )
        .unwrap();
        templates::delete_signature(db, signature.id.unwrap(), signature.revision.unwrap())
            .unwrap();
        fs::remove_file(file).unwrap();
        attachments::verify(root.path(), &asset).unwrap();
        assert!(
            db.execute(
                "UPDATE campaign_recipients SET eligible=0 WHERE revision_id=?1",
                [revision_id]
            )
            .is_err()
        );
        assert!(
            db.execute("DELETE FROM campaign_revisions WHERE id=?1", [revision_id])
                .is_err()
        );
        let next = campaigns::new_draft(db, record.id, record.revision).unwrap();
        assert!(next.editable);
        assert_eq!(next.revisions.len(), 1);
    }
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let frozen = campaigns::preview(db, root.path(), campaign_id, 0, Some(revision_id)).unwrap();
    assert_eq!(frozen.rendered, rendered);
    assert_eq!(frozen.recipient.organization, "School");
    assert_eq!(frozen.assets.len(), 1);
    assert!(
        !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='send_jobs')",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap()
    );
}

#[test]
fn corrupted_attachment_blocks_preflight_and_preserves_previous_revision() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let account = fixture_account(db);
    let id = sample_contact(db, "Sam", "School", "recipient@example.test");
    let mut draft = campaign(account);
    draft.audience.contacts.push(id);
    let path = root.path().join("spec.txt");
    fs::write(&path, "Synthetic").unwrap();
    let copy = attachments::import_file(db, root.path(), &path).unwrap();
    draft.attachments.push(Attachment {
        digest: copy.digest.clone(),
        display_name: "spec.txt".into(),
    });
    let record = campaigns::save(db, None, None, draft).unwrap();
    let result = campaigns::validate(db, root.path(), record.id, record.revision).unwrap();
    assert!(result.ready);
    fs::write(
        root.path().join("attachments").join(copy.digest),
        "corrupted",
    )
    .unwrap();
    assert_eq!(
        campaigns::finalize(db, root.path(), record.id, record.revision, &result.digest).err(),
        Some(DataError::PreviewRequired)
    );
    let checked = campaigns::validate(db, root.path(), record.id, record.revision).unwrap();
    assert!(
        checked
            .errors
            .iter()
            .any(|issue| issue.code == "attachment_unavailable")
    );
}

#[test]
#[ignore = "explicit benchmark on reference hardware"]
fn benchmark_preparation() {
    let count = std::env::var("PIGEON_BENCH_COUNT")
        .unwrap_or_else(|_| "100".into())
        .parse::<i64>()
        .unwrap();
    assert!([100, 1000, 10000, 50000].contains(&count));
    let root = tempfile::tempdir().unwrap();
    let mut profile = profile(root.path());
    let db = profile.connection_mut();
    let account = fixture_account(db);
    db.execute(&format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?1)
        INSERT INTO contacts(email,email_key,first_name,organization,created_at_ms,updated_at_ms)
        SELECT printf('office%05d@example.test',i),printf('office%05d@example.test',i),'आशा','School '||i,{NOW},{NOW} FROM n"),[count]).unwrap();
    db.execute_batch("INSERT INTO contact_lists(id,label,label_key) VALUES(1,'Schools','schools'),(2,'Cohort','cohort');
        INSERT INTO list_members(list_id,contact_id) SELECT 1,id FROM contacts;
        INSERT INTO list_members(list_id,contact_id) SELECT 2,id FROM contacts WHERE id%2=0;
        INSERT INTO suppressions(email_key,email,reason,source,added_at_ms) SELECT email_key,email,'Fixture','manual',0 FROM contacts WHERE id%10=0;
        PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    let sqlite = root.path().join("workspace.sqlite3");
    let base = fs::metadata(&sqlite).unwrap().len();
    let mut draft = campaign(account);
    draft.audience.lists = vec![1, 2];
    let record = campaigns::save(db, None, None, draft).unwrap();
    let start = Instant::now();
    let validation = campaigns::validate(db, root.path(), record.id, record.revision).unwrap();
    let validation_ms = start.elapsed().as_secs_f64() * 1000.;
    assert!(validation.ready);
    assert_eq!(validation.counts.unique, count as usize);
    let start = Instant::now();
    let prepared = campaigns::finalize(
        db,
        root.path(),
        record.id,
        record.revision,
        &validation.digest,
    )
    .unwrap();
    let finalization_ms = start.elapsed().as_secs_f64() * 1000.;
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    let growth = fs::metadata(&sqlite).unwrap().len() - base;
    assert_eq!(
        prepared.validation.counts.eligible,
        (count - count / 10) as usize
    );
    println!(
        "recipients={count} selection_ms={:.2} dedup_ms={:.2} eligibility_ms={:.2} render_ms={:.2} validate_ms={validation_ms:.2} finalize_ms={finalization_ms:.2} growth_bytes={growth}",
        validation.timings.selection_ms,
        validation.timings.deduplication_ms,
        validation.timings.eligibility_ms,
        validation.timings.personalization_ms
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
        // SAFETY: Pass the process pseudo-handle and the live writable counter structure.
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
