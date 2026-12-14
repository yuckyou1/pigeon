use std::{
    collections::BTreeSet,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use lettre::{
    Address, Message,
    message::{
        Attachment as MimeAttachment, Body, Mailbox, MultiPart, SinglePart,
        header::{ContentTransferEncoding, ContentType},
    },
    transport::smtp::{
        commands::{Data, Mail, Rcpt},
        extension::MailParameter,
    },
};

use crate::{
    accounts::{self, CredentialStore, Endpoint, Protocol},
    attachments::{self, Asset, Attachment},
    contacts::{self, DataError, DataResult},
    mail::{SecureSmtp, SmtpConnectError},
    personalization::{Rendered, header_valid, preview_image_digest, preview_image_id},
};

use super::{
    Claim, Outcome,
    activate::{allowed_target, synthetic_address},
};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

#[derive(Debug)]
pub struct Content {
    pub from_email: String,
    pub from_name: String,
    pub to: String,
    pub reply_to: String,
    pub rendered: Rendered,
    pub attachments: Vec<Attachment>,
    pub assets: Vec<Asset>,
}

pub struct WireMessage {
    bytes: Vec<u8>,
    sender: Address,
    recipient: Address,
    reply_to: Option<Address>,
    pub largest_file_bytes: u64,
}

impl WireMessage {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

pub struct Material {
    pub endpoint: Endpoint,
    pub password: Zeroizing<String>,
    pub account_revision: i64,
    pub limits: attachments::Limits,
    pub content: Content,
    pub thread: Option<ThreadHeaders>,
}

pub struct ThreadHeaders {
    pub parent: String,
    pub references: Vec<String>,
}

pub fn material(
    db: &Connection,
    store: &impl CredentialStore,
    claim: &Claim,
    root: &Path,
) -> DataResult<Material> {
    if super::activate::live_fingerprint(db, claim.account_id)? != claim.fingerprint {
        return Err(DataError::Conflict);
    }
    let credentials = accounts::verification(db, store, claim.account_id, Protocol::Smtp)?;
    let preview = crate::campaigns::preview(
        db,
        root,
        claim.campaign_id,
        claim.position as usize,
        Some(claim.revision_id),
    )?;
    let sender = preview.sender.ok_or(DataError::InvalidField)?;
    if sender.account_id != claim.account_id || !preview.recipient.eligible {
        return Err(DataError::InvalidField);
    }
    let prepared = crate::campaigns::prepared(db, claim.campaign_id, claim.revision_id)?;
    let followup = crate::sequences::content(db, claim.job_id, &prepared, claim.position as usize)?;
    let (rendered, attachments, assets, thread) = match followup {
        Some(message) => (
            message.rendered,
            message.attachments,
            message.assets,
            Some(ThreadHeaders {
                parent: message.parent,
                references: message.references,
            }),
        ),
        None => (
            preview.rendered,
            prepared.frozen.attachment_references(),
            preview.assets,
            None,
        ),
    };
    Ok(Material {
        endpoint: credentials.endpoint,
        password: credentials.password?,
        account_revision: credentials.revision,
        limits: attachments::limits(db)?,
        thread,
        content: Content {
            from_email: sender.email,
            from_name: sender.name,
            to: preview.recipient.email,
            reply_to: sender.reply_to,
            rendered,
            attachments,
            assets,
        },
    })
}

fn address(value: &str) -> DataResult<Address> {
    if !header_valid(value, 254) || value.trim() != value {
        return Err(DataError::InvalidEmail);
    }
    let normalized = contacts::email_key(value)?;
    let (_, domain) = normalized.split_once('@').ok_or(DataError::InvalidEmail)?;
    let (local, _) = value.split_once('@').ok_or(DataError::InvalidEmail)?;
    Address::new(local, domain).map_err(|_| DataError::InvalidEmail)
}

fn crlf(body: &str) -> String {
    body.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

fn text_part(kind: ContentType, value: &str) -> SinglePart {
    SinglePart::builder()
        .header(kind)
        .header(ContentTransferEncoding::Base64)
        .body(crlf(value))
}

fn inline_digests(html: &str) -> DataResult<BTreeSet<&str>> {
    html.split("<img ")
        .skip(1)
        .map(|tag| {
            tag.strip_prefix("src=\"cid:")
                .and_then(|tail| tail.split_once('"'))
                .and_then(|(id, _)| preview_image_digest(id))
                .ok_or(DataError::InvalidField)
        })
        .collect()
}

fn message_image_id(message_id: &str, digest: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(message_id.as_bytes());
    hash.update(digest.as_bytes());
    preview_image_id(&crate::storage::digest_hex(&hash.finalize()))
}

pub fn compose(
    claim: &Claim,
    content: &Content,
    root: &Path,
    limits: &attachments::Limits,
) -> DataResult<WireMessage> {
    compose_with_thread(claim, content, root, limits, None)
}

pub fn compose_with_thread(
    claim: &Claim,
    content: &Content,
    root: &Path,
    limits: &attachments::Limits,
    thread: Option<&ThreadHeaders>,
) -> DataResult<WireMessage> {
    if !header_valid(&content.from_name, 128)
        || !header_valid(&content.rendered.subject, 512)
        || content.rendered.subject.trim().is_empty()
        || !content.rendered.issues.is_empty()
    {
        return Err(DataError::InvalidField);
    }
    if content.assets.len() != content.attachments.len()
        || content.assets.len() > attachments::MAX_COUNT
    {
        return Err(DataError::InvalidField);
    }
    if contacts::email_key(&content.to)? != claim.email_key {
        return Err(DataError::InvalidEmail);
    }
    let sender = address(&content.from_email)?;
    let recipient = address(&content.to)?;
    let reply_to = (!content.reply_to.is_empty())
        .then(|| address(&content.reply_to))
        .transpose()?;
    let date = u64::try_from(claim.created_at_ms).map_err(|_| DataError::InvalidField)?;
    let date: SystemTime = UNIX_EPOCH
        .checked_add(Duration::from_millis(date))
        .ok_or(DataError::InvalidField)?;
    let mut builder = Message::builder()
        .from(Mailbox::new(
            (!content.from_name.is_empty()).then(|| content.from_name.clone()),
            sender.clone(),
        ))
        .to(Mailbox::new(None, recipient.clone()))
        .subject(&content.rendered.subject)
        .message_id(Some(claim.message_id.clone()))
        .date(date);
    if let Some(reply) = &reply_to {
        builder = builder.reply_to(Mailbox::new(None, reply.clone()));
    }
    if let Some(thread) = thread {
        let valid = |id: &String| crate::inbox::mime::message_id(id).as_ref() == Some(id);
        if !valid(&thread.parent)
            || thread.references.len() > 4
            || thread.references.last() != Some(&thread.parent)
            || !thread.references.iter().all(valid)
        {
            return Err(DataError::InvalidField);
        }
        builder = builder
            .in_reply_to(thread.parent.clone())
            .references(thread.references.join(" "));
    }
    let max = limits.message_bytes.min(claim.policy.message_limit);
    if attachments::estimate(
        &content.rendered.subject,
        &content.rendered.html,
        &content.rendered.plain,
        &content.assets,
    ) > max
    {
        return Err(DataError::FileLimit);
    }
    let mut html = content.rendered.html.clone();
    let mut images = inline_digests(&content.rendered.html)?;
    let mut references = BTreeSet::new();
    let mut inline = Vec::new();
    let mut regular = Vec::new();
    let mut largest_file_bytes = 0;
    for (reference, asset) in content.attachments.iter().zip(&content.assets) {
        if reference.digest != asset.digest
            || !header_valid(&reference.display_name, 168)
            || !references.insert(asset.digest.as_str())
        {
            return Err(DataError::InvalidField);
        }
        let as_inline = images.remove(asset.digest.as_str());
        let bytes = if as_inline {
            attachments::read_inline(root, asset, limits.file_bytes)?
        } else {
            attachments::read_verified(root, asset, limits.file_bytes)?
        };
        let media = ContentType::parse(&asset.media_type).map_err(|_| DataError::InvalidField)?;
        largest_file_bytes = largest_file_bytes.max(asset.bytes);
        let encoded = Body::new_with_encoding(bytes, ContentTransferEncoding::Base64)
            .map_err(|_| DataError::InvalidField)?;
        if as_inline {
            let preview_id = preview_image_id(&asset.digest);
            let actual_id = message_image_id(&claim.message_id, &asset.digest);
            html = html.replace(
                &format!("src=\"cid:{preview_id}\""),
                &format!("src=\"cid:{actual_id}\""),
            );
            inline.push(MimeAttachment::new_inline(actual_id).body(encoded, media));
        } else {
            regular.push(MimeAttachment::new(reference.display_name.clone()).body(encoded, media));
        }
    }
    if !images.is_empty() {
        return Err(DataError::NotFound);
    }
    let plain = text_part(ContentType::TEXT_PLAIN, &content.rendered.plain);
    let message = if html.is_empty() {
        if regular.is_empty() {
            builder.singlepart(plain)
        } else {
            let mixed = MultiPart::mixed().singlepart(plain);
            builder.multipart(regular.into_iter().fold(mixed, MultiPart::singlepart))
        }
    } else {
        let html = text_part(ContentType::TEXT_HTML, &html);
        let alternatives = MultiPart::alternative().singlepart(plain);
        let alternatives = if inline.is_empty() {
            alternatives.singlepart(html)
        } else {
            let boundary = uuid::Uuid::new_v4().simple();
            let media = ContentType::parse(&format!(
                "multipart/related; type=\"text/html\"; boundary=\"{boundary}\""
            ))
            .map_err(|_| DataError::InvalidField)?;
            let related = MultiPart::related().header(media).singlepart(html);
            alternatives.multipart(inline.into_iter().fold(related, MultiPart::singlepart))
        };
        if regular.is_empty() {
            builder.multipart(alternatives)
        } else {
            let mixed = MultiPart::mixed().multipart(alternatives);
            builder.multipart(regular.into_iter().fold(mixed, MultiPart::singlepart))
        }
    };
    let message = message.map_err(|_| DataError::InvalidField)?;
    if message.envelope().to().len() != 1 || message.envelope().to().first() != Some(&recipient) {
        return Err(DataError::InvalidEmail);
    }
    let bytes = message.formatted();
    if bytes.len() as u64 > max {
        return Err(DataError::FileLimit);
    }
    Ok(WireMessage {
        bytes,
        sender,
        recipient,
        reply_to,
        largest_file_bytes,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Connection,
    Auth,
    Sender,
    Recipient,
    Data,
    Final,
}

fn failed(reason: &'static str, code: Option<u16>, pause_account: bool) -> Outcome {
    Outcome::Failed {
        reason,
        code,
        pause_account,
    }
}

fn reply(stage: Stage, code: u16) -> Outcome {
    let account = matches!(stage, Stage::Connection | Stage::Auth | Stage::Sender);
    if (400..500).contains(&code) {
        Outcome::Retry {
            reason: "smtp_temporary_rejection",
            code: Some(code),
            account_cooldown: code == 421
                || code == 452
                || matches!(stage, Stage::Connection | Stage::Auth),
        }
    } else if (500..600).contains(&code) {
        let reason = match stage {
            Stage::Auth => "smtp_authentication",
            Stage::Recipient => "smtp_recipient_rejected",
            _ => "smtp_permanent_rejection",
        };
        failed(
            reason,
            Some(code),
            account || matches!(code, 530 | 535 | 538),
        )
    } else if stage == Stage::Final {
        Outcome::Uncertain {
            reason: "smtp_final_reply_invalid",
        }
    } else {
        failed("smtp_unexpected_response", None, account)
    }
}

fn wire(stage: Stage, failure: DataError) -> Outcome {
    match (stage, failure) {
        (Stage::Final, _) => Outcome::Uncertain {
            reason: "smtp_final_reply_unavailable",
        },
        (_, DataError::Tls) => failed("smtp_tls_validation", None, true),
        (_, DataError::UpgradeRequired) => failed("smtp_starttls_required", None, true),
        (Stage::Auth, DataError::Authentication | DataError::InvalidField) => {
            failed("smtp_authentication", None, true)
        }
        (_, DataError::InvalidInput | DataError::InvalidField) => {
            failed("smtp_configuration_invalid", None, true)
        }
        (_, DataError::Timeout) => Outcome::Retry {
            reason: "smtp_timeout_before_submission",
            code: None,
            account_cooldown: false,
        },
        _ => Outcome::Retry {
            reason: "smtp_connection_interrupted",
            code: None,
            account_cooldown: false,
        },
    }
}

fn queue_id(lines: &[String]) -> Option<String> {
    lines.iter().find_map(|line| {
        let index = line.to_ascii_lowercase().find("queued as ")?;
        let tail = line.get(index + 10..)?.trim();
        let token = tail.split_whitespace().next()?;
        ((1..=80).contains(&token.len())
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        .then(|| token.to_owned())
    })
}

pub enum Submission {
    Deferred,
    Finished(Outcome),
}

/// Authorization is recorded before any message bytes enter the TLS stream.
pub fn submit(
    endpoint: &Endpoint,
    password: &str,
    message: &WireMessage,
    test_root: Option<&[u8]>,
    authorize: impl FnOnce() -> DataResult<bool>,
) -> DataResult<Submission> {
    use Submission::Finished;
    if test_root.is_some()
        && (!allowed_target(endpoint, true)
            || !synthetic_address(message.sender.as_ref())
            || !synthetic_address(message.recipient.as_ref())
            || message
                .reply_to
                .as_ref()
                .is_some_and(|a| !synthetic_address(a.as_ref())))
    {
        return Ok(Finished(failed(
            "controlled_destination_required",
            None,
            true,
        )));
    }
    let mut smtp = match SecureSmtp::connect(endpoint, test_root, Duration::from_secs(8)) {
        Ok(connection) => connection,
        Err(SmtpConnectError::Wire(error)) => return Ok(Finished(wire(Stage::Connection, error))),
        Err(SmtpConnectError::Reply(code)) => return Ok(Finished(reply(Stage::Connection, code))),
    };
    smtp.deadline(Duration::from_secs(10));
    match smtp.authenticate(&endpoint.username, password) {
        Ok(235) => {}
        Ok(code) => return Ok(Finished(reply(Stage::Auth, code))),
        Err(error) => return Ok(Finished(wire(Stage::Auth, error))),
    }
    smtp.deadline(Duration::from_secs(10));
    let options = if let Some(limit) = smtp.size_cap() {
        if limit > 0 && message.bytes.len() as u64 > limit {
            return Ok(Finished(failed("smtp_server_message_limit", None, false)));
        }
        vec![MailParameter::Size(message.bytes.len())]
    } else {
        Vec::new()
    };
    match smtp.command(Mail::new(Some(message.sender.clone()), options)) {
        Ok(250) => {}
        Ok(code) => return Ok(Finished(reply(Stage::Sender, code))),
        Err(error) => return Ok(Finished(wire(Stage::Sender, error))),
    }
    match smtp.command(Rcpt::new(message.recipient.clone(), Vec::new())) {
        Ok(250..=252) => {}
        Ok(code) => return Ok(Finished(reply(Stage::Recipient, code))),
        Err(error) => return Ok(Finished(wire(Stage::Recipient, error))),
    }
    match smtp.command(Data) {
        Ok(354) => {}
        Ok(code) => return Ok(Finished(reply(Stage::Data, code))),
        Err(error) => return Ok(Finished(wire(Stage::Data, error))),
    }
    if !authorize()? {
        return Ok(Submission::Deferred);
    }
    smtp.deadline(Duration::from_secs(30));
    Ok(Finished(match smtp.submit(&message.bytes) {
        Ok((250, lines)) => Outcome::Accepted {
            code: 250,
            queue_id: queue_id(&lines),
        },
        Ok((code, _)) => reply(Stage::Final, code),
        Err(error) => wire(Stage::Final, error),
    }))
}
