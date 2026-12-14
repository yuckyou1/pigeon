use std::collections::HashSet;

use mail_parser::{MessageParser, TextList};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    contacts::email_key,
    inbox::imap::{HEADER_CAP, PartKind, RawMessage, RawPart},
};

const DISPLAY_CAP: usize = 48 * 1024;
const MAX_HEADERS: usize = 192;
const MAX_THREAD_IDS: usize = 20;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payload {
    pub sender_name: String,
    pub sender: Option<String>,
    pub to: Vec<String>,
    pub plain: String,
    pub html: String,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
    pub original_id: Option<String>,
    pub provider_thread: Option<String>,
    pub automatic: bool,
    pub out_of_office: bool,
    pub explicit_opt_out: bool,
    pub report: bool,
    pub notice: Option<Notice>,
    pub malformed: bool,
    pub coverage_gap: bool,
    pub attachment_count: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Notice {
    pub email: String,
    pub code: String,
    pub permanent: bool,
    pub address_failure: bool,
}

#[derive(Debug)]
pub struct Parsed {
    pub key: String,
    pub message_id: Option<String>,
    pub subject: String,
    pub received_ms: i64,
    pub payload: Payload,
}

fn parser() -> MessageParser {
    MessageParser::new()
        .max_depth(8)
        .max_parts(80)
        .max_encoded_nesting(0)
}

fn trim_bytes(text: &str, cap: usize) -> String {
    let end = text.floor_char_boundary(text.len().min(cap));
    text[..end].to_owned()
}

fn label(text: &str, cap: usize) -> String {
    trim_bytes(
        &text
            .chars()
            .filter(|ch| !ch.is_control())
            .collect::<String>(),
        cap,
    )
}

pub fn message_id(value: &str) -> Option<String> {
    let value = value
        .trim()
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(value.trim());
    let (local, domain) = value.split_once('@')?;
    if value.len() <= 254
        && !local.is_empty()
        && !domain.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_graphic() && !matches!(byte, b'<' | b'>' | b'(' | b')' | b'"' | b'\\')
        })
        && !domain.contains('@')
    {
        Some(format!("<{local}@{}>", domain.to_ascii_lowercase()))
    } else {
        None
    }
}

fn ids(list: Option<TextList<'_>>) -> Vec<String> {
    list.into_iter()
        .flat_map(|list| list.iter())
        .filter_map(message_id)
        .take(MAX_THREAD_IDS + 1)
        .collect()
}

fn decode(part: &RawPart, ty: &str) -> Option<String> {
    let prefix = format!(
        "Content-Type: {ty}; charset={}\r\nContent-Transfer-Encoding: {}\r\n\r\n",
        part.charset, part.encoding
    );
    let mut bytes = prefix.into_bytes();
    bytes.extend_from_slice(&part.bytes);
    let parsed = parser().parse(&bytes)?;
    let text = if ty == "text/html" {
        parsed.body_html(0)?
    } else {
        parsed.body_text(0)?
    };
    Some(trim_bytes(&text, DISPLAY_CAP))
}

pub fn sanitize_html(source: &str) -> String {
    let tags = HashSet::from([
        "p",
        "br",
        "strong",
        "b",
        "em",
        "i",
        "u",
        "div",
        "span",
        "ul",
        "ol",
        "li",
        "blockquote",
        "pre",
        "code",
        "hr",
        "h1",
        "h2",
        "h3",
        "h4",
        "table",
        "thead",
        "tbody",
        "tr",
        "th",
        "td",
    ]);
    let html = ammonia::Builder::new()
        .tags(tags)
        .tag_attributes(Default::default())
        .generic_attributes(HashSet::new())
        .link_rel(None)
        .clean(source)
        .to_string();
    if html.len() > DISPLAY_CAP {
        String::new()
    } else {
        html
    }
}

fn notice(bytes: &[u8]) -> Option<Notice> {
    let raw = std::str::from_utf8(bytes).ok()?.replace("\r\n", "\n");
    let mut recipients = raw.split("\n\n").filter(|block| {
        block.lines().any(|line| {
            line.get(..16)
                .is_some_and(|name| name.eq_ignore_ascii_case("Final-Recipient:"))
        })
    });
    let fields = recipients.next()?;
    if recipients.next().is_some() {
        return None;
    }
    let (mut final_address, mut original, mut action, mut status) = (None, None, None, None);
    for line in fields.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let target = match name.to_ascii_lowercase().as_str() {
            "final-recipient" => &mut final_address,
            "original-recipient" => &mut original,
            "action" => &mut action,
            "status" => &mut status,
            _ => continue,
        };
        if target.replace(value).is_some() {
            return None;
        }
    }
    let address = |value: &str| -> Option<String> {
        let (kind, address) = value.split_once(';')?;
        kind.trim()
            .eq_ignore_ascii_case("rfc822")
            .then(|| email_key(address.trim().trim_matches(['<', '>'])).ok())
            .flatten()
    };
    let final_address = address(final_address?)?;
    if original.is_some_and(|value| address(value).as_ref() != Some(&final_address)) {
        return None;
    }
    let code = status?;
    let components: Vec<&str> = code.split('.').collect();
    if components.len() != 3
        || components[1..].iter().any(|item| {
            !(1..=3).contains(&item.len()) || !item.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let permanent = match (action?.to_ascii_lowercase().as_str(), components[0]) {
        ("failed", "5") => true,
        ("delayed", "4") => false,
        _ => return None,
    };
    Some(Notice {
        email: final_address,
        code: code.to_owned(),
        permanent,
        address_failure: matches!(code, "5.1.1" | "5.1.2" | "5.1.3" | "5.1.6" | "5.2.1"),
    })
}

fn is_opt_out(text: &str) -> bool {
    let request = text
        .split("\n\n")
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    matches!(
        request.trim_end_matches(['.', '!']),
        "unsubscribe"
            | "please unsubscribe me"
            | "remove me from your mailing list"
            | "please stop emailing me"
            | "do not contact me again"
    )
}

pub fn parse(raw: &RawMessage) -> Parsed {
    let mut hash = Sha256::new();
    hash.update(&raw.header);
    for part in &raw.parts {
        hash.update((part.kind as u8).to_be_bytes());
        hash.update((part.bytes.len() as u64).to_be_bytes());
        hash.update(&part.bytes);
    }
    let mut output = Parsed {
        key: crate::storage::digest_hex(&hash.finalize()),
        message_id: None,
        subject: String::new(),
        received_ms: raw.received_ms,
        payload: Payload {
            malformed: true,
            coverage_gap: true,
            attachment_count: raw.attachment_count,
            ..Payload::default()
        },
    };
    if raw.header.len() > HEADER_CAP
        || !raw.header.ends_with(b"\r\n\r\n")
        || raw.header.contains(&0)
        || raw.header.split(|&b| b == b'\n').count() > MAX_HEADERS
    {
        return output;
    }
    let Some(header) = parser().parse_headers(&raw.header) else {
        return output;
    };
    let fields = header.headers();
    let raw_field = |name: &str| -> Option<String> {
        let mut matches = fields
            .iter()
            .filter(|field| field.raw_name().eq_ignore_ascii_case(name));
        let value = matches.next()?.raw_value();
        if matches.next().is_some() || value.len() > 200 {
            return None;
        }
        Some(String::from_utf8_lossy(value).trim().to_ascii_lowercase())
    };
    let duplicate = [
        "From",
        "To",
        "In-Reply-To",
        "References",
        "Message-ID",
        "Content-Type",
        "Auto-Submitted",
    ]
    .iter()
    .any(|name| {
        fields
            .iter()
            .filter(|field| field.raw_name().eq_ignore_ascii_case(name))
            .nth(1)
            .is_some()
    });
    output.subject = label(header.subject().unwrap_or_default(), 1024);
    output.message_id = header.message_id().and_then(message_id);
    let payload = &mut output.payload;
    payload.coverage_gap = false;
    if let Some(from) = header.from() {
        let mut addresses = from.mailboxes();
        if let Some(sender) = addresses.next()
            && addresses.next().is_none()
        {
            payload.sender = sender.address().and_then(|address| email_key(address).ok());
            payload.sender_name = label(sender.name().unwrap_or_default(), 256);
        }
    }
    if let Some(to) = header.to() {
        payload.to = to
            .mailboxes()
            .take(20)
            .filter_map(|address| email_key(address.address()?).ok())
            .collect();
    }
    payload.in_reply_to = ids(header.in_reply_to());
    payload.references = ids(header.references());
    let incomplete_thread =
        payload.in_reply_to.len() > MAX_THREAD_IDS || payload.references.len() > MAX_THREAD_IDS;
    payload.in_reply_to.truncate(MAX_THREAD_IDS);
    payload.references.truncate(MAX_THREAD_IDS);
    payload.provider_thread = raw
        .provider_thread
        .as_deref()
        .map(|value| label(value, 128));
    // A bounded prefix alone cannot rule out a second candidate. Mark the inbound
    // snapshot incomplete so follow-ups are held even if the missing ID is the only match.
    payload.coverage_gap = incomplete_thread;
    payload.malformed = duplicate || incomplete_thread || payload.sender.is_none();
    payload.report = header.content_type().is_some_and(|content| {
        content.ctype().eq_ignore_ascii_case("multipart")
            && content
                .subtype()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("report"))
            && content
                .attribute("report-type")
                .is_some_and(|value| value.eq_ignore_ascii_case("delivery-status"))
    });
    let auto = raw_field("Auto-Submitted");
    payload.automatic = auto.as_deref().is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim() != "no")
    }) || raw_field("X-Autoreply").is_some()
        || raw_field("X-Autorespond").is_some();
    let out_of_office_subject = [
        "out of office",
        "automatic reply: out of office",
        "away from the office",
    ]
    .iter()
    .any(|text| output.subject.to_ascii_lowercase().starts_with(text));
    payload.out_of_office = payload.automatic
        && (out_of_office_subject
            || raw_field("X-Auto-Response-Type").as_deref() == Some("out-of-office"));
    for part in &raw.parts {
        match part.kind {
            PartKind::Plain => {
                if let Some(text) = decode(part, "text/plain") {
                    payload.explicit_opt_out = !part.truncated
                        && !payload.automatic
                        && is_opt_out(&text.replace("\r\n", "\n"));
                    payload.plain = text;
                }
            }
            PartKind::Html => {
                if let Some(html) = decode(part, "text/html") {
                    payload.html = sanitize_html(&html);
                }
            }
            PartKind::DeliveryStatus if payload.report && !part.truncated => {
                payload.notice = notice(&part.bytes)
            }
            PartKind::OriginalHeaders if payload.report && !part.truncated => {
                payload.original_id = parser()
                    .parse_headers(&part.bytes)
                    .and_then(|message| message.message_id().and_then(message_id));
            }
            _ => (),
        }
    }
    output
}
