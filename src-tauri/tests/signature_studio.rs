use std::{collections::BTreeSet, fs, path::Path};

use base64::{Engine, engine::general_purpose::STANDARD};
use pigeon_core::{
    attachments,
    campaigns::{self, Audience, Content, Draft, SignatureMode},
    personalization::{Body, Source},
    sequences::{self, DelayUnit, Step},
    signature_studio::{
        self, BrandDetails, BrandProfile, Design, Field, Font, Image, Layout, Preset,
        StudioSignature,
    },
    storage::Profile,
    templates::{self, Signature, TemplateDraft},
};
use serde_json::json;

fn source(subject: &str, message: &str) -> Source {
    Source {
        subject: subject.into(),
        body: Body {
            rich: json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":message}]}]}),
            plain: None,
        },
        fallbacks: Default::default(),
    }
}

fn design(preset: Preset, brand_id: Option<i64>, name: &str) -> Design {
    Design {
        brand_id,
        preset,
        layout: Layout::Preset,
        font: Font::Preset,
        fields: [
            (Field::Name, name.into()),
            (Field::Email, "sender@example.test".into()),
        ]
        .into_iter()
        .collect(),
        hidden: BTreeSet::new(),
        logo: None,
        avatar: None,
        accent: String::new(),
        links: Vec::new(),
        show_logo: true,
        show_social: true,
        separator: true,
    }
}

fn signature(name: &str, design: Design, is_default: bool) -> StudioSignature {
    StudioSignature {
        signature: Signature {
            id: None,
            revision: None,
            account_id: 1,
            name: name.into(),
            body: Body::default(),
            is_default,
        },
        design: Some(design),
    }
}

fn fixture(root: &Path) -> Profile {
    let mut profile = Profile::open(root).unwrap();
    profile.connection_mut().execute_batch(
        "INSERT INTO email_accounts(id,display_name,sender_email,sender_name,reply_to,preset)
            VALUES(1,'Test mailbox','sender@example.test','Example Sender','','custom');
         INSERT INTO email_endpoints(account_id,protocol,host,port,security,username,credential_slot)
            VALUES(1,'smtp','127.0.0.1',465,'tls','sender@example.test','synthetic-slot');
         INSERT INTO contacts(id,email,email_key,first_name,last_name,organization,created_at_ms,updated_at_ms)
            VALUES(1,'person@example.test','person@example.test','आशा','शर्मा','A and B',0,0);"
    ).unwrap();
    profile
}

#[test]
fn profile_edits_and_signature_deletion_leave_frozen_image_and_signature_intact() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = fixture(root.path());
    let db = profile.connection_mut();
    let png = root.path().join("logo.png");
    fs::write(&png, STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jx+QAAAAASUVORK5CYII=").unwrap()).unwrap();
    let asset = attachments::import_file(db, root.path(), &png).unwrap();
    let mut brand = signature_studio::save_brand(
        db,
        root.path(),
        BrandProfile {
            id: None,
            revision: None,
            name: "Example Branding".into(),
            details: BrandDetails {
                fields: [
                    (Field::Company, "Example & Company".into()),
                    (Field::Website, "https://example.test".into()),
                ]
                .into_iter()
                .collect(),
                logo: Some(Image {
                    digest: asset.digest.clone(),
                    alt: "Example logo".into(),
                    width: 60,
                    height: 60,
                }),
                accent: "#224466".into(),
                secondary: "#374151".into(),
                links: Vec::new(),
            },
        },
    )
    .unwrap();
    let saved = signature_studio::save(
        db,
        root.path(),
        signature(
            "Account default",
            design(Preset::Corporate, brand.id, "Corporate Sender"),
            true,
        ),
    )
    .unwrap();
    assert_eq!(signature_studio::studio_signatures(db).unwrap().len(), 1);
    let draft = Draft {
        name: "Synthetic outreach".into(),
        step: 5,
        template_version_id: None,
        content: Content {
            account_id: Some(1),
            source: source("Hello {{full_name}}", "From {{sender_company}}"),
            ..Content::default()
        },
        audience: Audience {
            contacts: vec![1],
            ..Audience::default()
        },
        attachments: Vec::new(),
    };
    let campaign = campaigns::save(db, None, None, draft).unwrap();
    let validation = campaigns::validate(db, root.path(), campaign.id, campaign.revision).unwrap();
    assert!(validation.ready, "{:?}", validation.errors);
    let frozen = campaigns::finalize(
        db,
        root.path(),
        campaign.id,
        campaign.revision,
        &validation.digest,
    )
    .unwrap();
    let initial = campaigns::preview(db, root.path(), campaign.id, 0, Some(frozen.id)).unwrap();
    assert_eq!(initial.rendered.subject, "Hello आशा शर्मा");
    assert!(initial.rendered.html.contains("Example &amp; Company"));
    assert!(initial.rendered.signature_html.contains("<table"));
    assert!(initial.rendered.signature_html.contains("src=\"cid:"));
    assert!(initial.rendered.signature_html.contains(&asset.digest));
    assert_eq!(
        frozen.frozen.attachment_references()[0].digest,
        asset.digest
    );

    brand
        .details
        .fields
        .insert(Field::Company, "Updated Brand".into());
    brand.details.logo = None;
    let updated = signature_studio::save_brand(db, root.path(), brand).unwrap();
    assert!(
        signature_studio::delete_brand(db, updated.id.unwrap(), updated.revision.unwrap()).is_err()
    );
    templates::delete_signature(
        db,
        saved.signature.id.unwrap(),
        saved.signature.revision.unwrap(),
    )
    .unwrap();
    signature_studio::delete_brand(db, updated.id.unwrap(), updated.revision.unwrap()).unwrap();
    db.execute(
        "UPDATE attachment_blobs SET touched_at_ms=0 WHERE digest=?1",
        [&asset.digest],
    )
    .unwrap();
    assert_eq!(attachments::cleanup(db, root.path()).unwrap(), 0);
    let after = campaigns::preview(db, root.path(), campaign.id, 0, Some(frozen.id)).unwrap();
    assert_eq!(after.rendered, initial.rendered);
    drop(profile);
    let mut reopened = Profile::open(root.path()).unwrap();
    assert_eq!(
        campaigns::preview(
            reopened.connection_mut(),
            root.path(),
            campaign.id,
            0,
            Some(frozen.id)
        )
        .unwrap()
        .rendered,
        initial.rendered
    );
}

#[test]
fn five_presets_are_distinct_and_sequence_signature_policy_is_frozen() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = fixture(root.path());
    let db = profile.connection_mut();
    let mut styles = BTreeSet::new();
    for preset in [
        Preset::Executive,
        Preset::Corporate,
        Preset::Modern,
        Preset::Classic,
        Preset::Compact,
    ] {
        let mut variant = design(preset, None, "Example Sender");
        variant.fields.insert(Field::Title, "Engineer".into());
        variant.fields.insert(Field::Company, "Fixture & Co".into());
        assert!(
            styles.insert(
                signature_studio::preview(db, signature("Preview", variant, false), None)
                    .unwrap()
                    .signature_html
            )
        );
    }
    let default = signature_studio::save(
        db,
        root.path(),
        signature(
            "Default",
            design(Preset::Executive, None, "Initial default"),
            true,
        ),
    )
    .unwrap();
    let mut override_signature = signature_studio::save(
        db,
        root.path(),
        signature(
            "Step override",
            design(Preset::Modern, None, "Follow-up override"),
            false,
        ),
    )
    .unwrap();
    let template = templates::save(
        db,
        None,
        None,
        TemplateDraft {
            name: "No signature template".into(),
            category: String::new(),
            tags: Vec::new(),
            source: source("A message", "Hello {{full_name}}"),
            signature_id: None,
            no_signature: true,
            attachments: Vec::new(),
        },
    )
    .unwrap();
    let version = templates::create_version(db, template.id, template.revision, None)
        .unwrap()
        .versions[0]
        .id;
    let campaign = campaigns::save(
        db,
        None,
        None,
        Draft {
            name: "Synthetic outreach".into(),
            step: 5,
            template_version_id: Some(version),
            content: Content {
                account_id: Some(1),
                signature_id: default.signature.id,
                signature_mode: SignatureMode::Override,
                source: source("Initial", "Hello"),
                ..Content::default()
            },
            audience: Audience {
                contacts: vec![1],
                ..Audience::default()
            },
            attachments: Vec::new(),
        },
    )
    .unwrap();
    let validation = campaigns::validate(db, root.path(), campaign.id, campaign.revision).unwrap();
    assert!(validation.ready);
    let frozen = campaigns::finalize(
        db,
        root.path(),
        campaign.id,
        campaign.revision,
        &validation.digest,
    )
    .unwrap();
    let step = Step {
        template_version_id: version,
        days: 1,
        unit: DelayUnit::Business,
        use_attachments: false,
        signature_mode: SignatureMode::Inherit,
        signature_id: None,
    };
    let draft = sequences::Draft {
        name: "Synthetic sequence".into(),
        description: String::new(),
        opt_out_instruction: String::new(),
        steps: vec![
            step.clone(),
            Step {
                signature_mode: SignatureMode::Override,
                signature_id: override_signature.signature.id,
                ..step
            },
        ],
    };
    let journey = sequences::journey(db, campaign.id, frozen.id, 0, draft.clone()).unwrap();
    assert!(
        journey[0]
            .content
            .signature_plain
            .contains("Initial default")
    );
    assert_eq!(journey[1].content.signature_plain, "");
    assert!(
        journey[2]
            .content
            .signature_plain
            .contains("Follow-up override")
    );
    assert!(journey[2].content.plain.contains("आशा शर्मा"));
    let saved = sequences::save(db, None, None, draft, 0).unwrap();
    let version = sequences::publish(db, root.path(), saved.id, saved.revision, 0).unwrap();
    let before = sequences::review(db, root.path(), campaign.id, frozen.id, version).unwrap();
    override_signature
        .design
        .as_mut()
        .unwrap()
        .fields
        .insert(Field::Name, "Edited later".into());
    signature_studio::save(db, root.path(), override_signature).unwrap();
    let after = sequences::review(db, root.path(), campaign.id, frozen.id, version).unwrap();
    assert_eq!(after.digest, before.digest);
}
