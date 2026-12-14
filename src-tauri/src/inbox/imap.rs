use std::time::Duration;

use imap_proto::{
    AttributeValue, BodyContentCommon, BodyStructure, ContentEncoding, MailboxDatum,
    MessageSection, Response, ResponseCode, SectionPath,
};
use sha2::{Digest, Sha256};

use crate::{
    accounts::Endpoint,
    contacts::{DataError, DataResult},
    mail::{SecureImap, quote},
};

pub const UID_SPAN: u32 = 2048;
pub const HEADER_CAP: usize = 32 * 1024;
const PART_CAP: usize = 48 * 1024;
const MAX_MESSAGE: u32 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PartKind {
    Plain,
    Html,
    DeliveryStatus,
    OriginalHeaders,
}

pub struct RawPart {
    pub kind: PartKind,
    pub bytes: Vec<u8>,
    pub charset: String,
    pub encoding: &'static str,
    pub truncated: bool,
}

pub struct RawMessage {
    pub uid: u32,
    pub received_ms: i64,
    pub header: Vec<u8>,
    pub parts: Vec<RawPart>,
    pub provider_thread: Option<String>,
    pub attachment_count: u16,
}

#[derive(Clone, Copy)]
pub struct Selection {
    pub validity: u32,
    pub highest_uid: u32,
}

pub trait InboxSource {
    fn examine(&mut self, folder: &str) -> DataResult<Selection>;
    fn search(&mut self, first: u32, last: u32, since_ms: Option<i64>) -> DataResult<Vec<u32>>;
    fn fetch(&mut self, uid: u32) -> DataResult<RawMessage>;
}

pub fn server_key(endpoint: &Endpoint) -> DataResult<String> {
    let encoded = serde_json::to_vec(endpoint).map_err(|_| DataError::InvalidField)?;
    Ok(crate::storage::digest_hex(&Sha256::digest(encoded)))
}

pub struct ImapSource {
    connection: SecureImap,
    selected_validity: Option<u32>,
}

impl ImapSource {
    pub fn connect(endpoint: &Endpoint, password: &str, root: Option<&[u8]>) -> DataResult<Self> {
        Ok(Self {
            connection: SecureImap::connect(endpoint, password, root, Duration::from_secs(18))?,
            selected_validity: None,
        })
    }

    fn attributes(
        &mut self,
        uid: u32,
        attributes: &str,
        mut visit: impl FnMut(AttributeValue<'_>) -> DataResult<()>,
    ) -> DataResult<()> {
        let mut matched = false;
        let expected = self.selected_validity;
        self.connection
            .command(&format!("UID FETCH {uid} (UID {attributes})"), |answer| {
                check_epoch(&answer, expected)?;
                if let Response::Fetch(_, attrs) = answer
                    && attrs
                        .iter()
                        .any(|attr| matches!(attr, AttributeValue::Uid(value) if *value == uid))
                {
                    if matched
                        || attrs
                            .iter()
                            .filter(|attr| matches!(attr, AttributeValue::Uid(_)))
                            .count()
                            != 1
                    {
                        return Err(DataError::Protocol);
                    }
                    matched = true;
                    for attr in attrs {
                        visit(attr)?;
                    }
                }
                Ok(())
            })?;
        if !matched {
            // An expunge between SEARCH and FETCH invalidates this snapshot.
            return Err(DataError::Mailbox);
        }
        Ok(())
    }

    fn section(&mut self, uid: u32, requested: &PartSection, cap: usize) -> DataResult<Vec<u8>> {
        let mut body = None;
        self.attributes(
            uid,
            &format!("BODY.PEEK[{}]<0.{}>", requested.wire(), cap + 1),
            |attr| {
                if let AttributeValue::BodySection {
                    section,
                    index,
                    data,
                } = attr
                {
                    if body.is_some()
                        || index != Some(0)
                        || section.is_none_or(|section| !requested.matches(&section))
                    {
                        return Err(DataError::Protocol);
                    }
                    body = data.map(|v| v.into_owned());
                }
                Ok(())
            },
        )?;
        body.filter(|bytes| bytes.len() <= cap + 1)
            .ok_or(DataError::Protocol)
    }
}

impl InboxSource for ImapSource {
    fn examine(&mut self, folder: &str) -> DataResult<Selection> {
        if folder.is_empty()
            || folder.len() > 120
            || !folder.is_ascii()
            || folder.chars().any(char::is_control)
        {
            return Err(DataError::InvalidField);
        }
        let mut validity = None;
        let mut next = None;
        self.connection
            .command(&format!("EXAMINE {}", quote(folder).as_str()), |response| {
                match response {
                    Response::Data { outcome, .. } | Response::Done { outcome, .. } => {
                        match outcome.code {
                            Some(ResponseCode::UidValidity(value)) if value > 0 => {
                                validity = Some(value)
                            }
                            Some(ResponseCode::UidNext(value)) if value > 0 => next = Some(value),
                            Some(ResponseCode::ReadWrite | ResponseCode::UidNotSticky) => {
                                return Err(DataError::Mailbox);
                            }
                            _ => (),
                        }
                    }
                    _ => (),
                }
                Ok(())
            })?;
        let validity = validity.ok_or(DataError::Mailbox)?;
        let selection = Selection {
            validity,
            highest_uid: next.ok_or(DataError::Mailbox)? - 1,
        };
        self.selected_validity = Some(validity);
        Ok(selection)
    }

    fn search(&mut self, first: u32, last: u32, since_ms: Option<i64>) -> DataResult<Vec<u32>> {
        if first == 0 || last < first || last - first >= UID_SPAN {
            return Err(DataError::InvalidInput);
        }
        let mut command = format!("UID SEARCH UID {first}:{last}");
        if let Some(since) = since_ms {
            let utc = jiff::Timestamp::from_millisecond(since)
                .map_err(|_| DataError::InvalidField)?
                .to_zoned_datetime(jiff::tz::TimeZone::UTC);
            command.push_str(&format!(" SINCE {}", utc.strftime("%d-%b-%Y")));
        }
        let mut found = None;
        let expected = self.selected_validity;
        self.connection.command(&command, |response| {
            check_epoch(&response, expected)?;
            if let Response::MailboxData(MailboxDatum::Search(ids)) = response {
                if found.is_some() || ids.iter().any(|uid| !(first..=last).contains(uid)) {
                    return Err(DataError::Protocol);
                }
                found = Some(ids);
            }
            Ok(())
        })?;
        let mut found = found.ok_or(DataError::Protocol)?;
        found.sort_unstable();
        found.dedup();
        Ok(found)
    }

    fn fetch(&mut self, uid: u32) -> DataResult<RawMessage> {
        let mut received = None;
        let mut size = None;
        let mut header = None;
        let mut structure = None;
        let mut provider_thread = None;
        let thread = if self.connection.offers("OBJECTID") {
            " THREADID"
        } else if self.connection.offers("X-GM-EXT-1") {
            " X-GM-THRID"
        } else {
            ""
        };
        self.attributes(
            uid,
            &format!(
                "INTERNALDATE RFC822.SIZE BODYSTRUCTURE{thread} BODY.PEEK[HEADER]<0.{}>",
                HEADER_CAP + 1
            ),
            |attr| {
                match attr {
                    AttributeValue::InternalDate(value) => {
                        received = jiff::fmt::strtime::parse("%d-%b-%Y %H:%M:%S %z", value.trim())
                            .and_then(|date| date.to_timestamp())
                            .ok()
                            .map(|instant| instant.as_millisecond());
                    }
                    AttributeValue::Rfc822Size(value) => size = Some(value),
                    AttributeValue::BodySection {
                        section: Some(SectionPath::Full(MessageSection::Header)),
                        index: Some(0),
                        data: Some(value),
                    } => {
                        header = Some(value.into_owned());
                    }
                    AttributeValue::BodyStructure(value) => structure = Some(value.into_owned()),
                    AttributeValue::GmailThrId(value) => provider_thread = Some(value.to_string()),
                    AttributeValue::ThreadId(Some(value)) if value.len() <= 128 => {
                        provider_thread = Some(value.into_owned())
                    }
                    _ => (),
                }
                Ok(())
            },
        )?;
        let header = header
            .filter(|value| value.len() <= HEADER_CAP + 1)
            .ok_or(DataError::Protocol)?;
        let size = size.ok_or(DataError::Protocol)?;
        let received_ms = received.ok_or(DataError::Protocol)?;
        let mut parts = Vec::new();
        let mut plan = PartPlan::default();
        if let Some(structure) = structure {
            plan.walk(&structure, &[], false)?;
        } else {
            return Err(DataError::Protocol);
        }
        if size <= MAX_MESSAGE && header.len() <= HEADER_CAP {
            for item in plan.readable {
                let cap = match item.kind {
                    PartKind::DeliveryStatus | PartKind::OriginalHeaders => HEADER_CAP,
                    _ => PART_CAP,
                };
                let mut bytes = self.section(uid, &item.section, cap)?;
                let truncated = bytes.len() > cap;
                bytes.truncate(cap);
                parts.push(RawPart {
                    kind: item.kind,
                    bytes,
                    charset: item.charset,
                    encoding: item.encoding,
                    truncated,
                });
            }
        }
        Ok(RawMessage {
            uid,
            received_ms,
            header,
            parts,
            provider_thread,
            attachment_count: plan.attachments,
        })
    }
}

fn check_epoch(response: &Response<'_>, expected: Option<u32>) -> DataResult<()> {
    if let Response::Data { outcome, .. } | Response::Done { outcome, .. } = response
        && let Some(ResponseCode::UidValidity(validity)) = outcome.code
        && Some(validity) != expected
    {
        return Err(DataError::Mailbox);
    }
    Ok(())
}

enum PartSection {
    RootText,
    Leaf(Vec<u32>),
    EmbeddedHeader(Vec<u32>),
}

impl PartSection {
    fn wire(&self) -> String {
        match self {
            Self::RootText => "TEXT".into(),
            Self::Leaf(path) => part_path(path),
            Self::EmbeddedHeader(path) => format!("{}.HEADER", part_path(path)),
        }
    }

    fn matches(&self, section: &SectionPath) -> bool {
        match (self, section) {
            (Self::RootText, SectionPath::Full(MessageSection::Text)) => true,
            (Self::Leaf(path), SectionPath::Part(got, None))
            | (Self::EmbeddedHeader(path), SectionPath::Part(got, Some(MessageSection::Header))) => {
                path == got
            }
            _ => false,
        }
    }
}

fn part_path(path: &[u32]) -> String {
    path.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

struct ReadablePart {
    kind: PartKind,
    section: PartSection,
    charset: String,
    encoding: &'static str,
}

#[derive(Default)]
struct PartPlan {
    count: u16,
    attachments: u16,
    readable: Vec<ReadablePart>,
}

impl PartPlan {
    fn walk(&mut self, part: &BodyStructure<'_>, path: &[u32], dsn: bool) -> DataResult<()> {
        self.count += 1;
        if path.len() > 8 || self.count > 80 {
            return Err(DataError::FileLimit);
        }
        match part {
            BodyStructure::Multipart { common, bodies, .. } => {
                if common
                    .disposition
                    .as_ref()
                    .is_some_and(|part| !part.ty.eq_ignore_ascii_case("inline"))
                {
                    self.attachments += 1;
                    return Ok(());
                }
                let dsn = dsn
                    || (path.is_empty()
                        && common.ty.subtype.eq_ignore_ascii_case("report")
                        && parameter(common, "report-type")
                            .is_some_and(|kind| kind.eq_ignore_ascii_case("delivery-status")));
                for (index, body) in bodies.iter().enumerate() {
                    let mut child = path.to_vec();
                    child.push(index as u32 + 1);
                    self.walk(body, &child, dsn)?;
                }
            }
            BodyStructure::Text { common, other, .. }
            | BodyStructure::Basic { common, other, .. } => {
                let subtype = common.ty.subtype.to_ascii_lowercase();
                let kind = match (common.ty.ty.to_ascii_lowercase().as_str(), subtype.as_str()) {
                    ("text", "plain") => Some(PartKind::Plain),
                    ("text", "html") => Some(PartKind::Html),
                    ("message", "delivery-status") if dsn => Some(PartKind::DeliveryStatus),
                    ("text", "rfc822-headers") if dsn => Some(PartKind::OriginalHeaders),
                    _ => None,
                };
                let named_attachment = parameter(common, "name").is_some()
                    || common.disposition.as_ref().is_some_and(|part| {
                        !part.ty.eq_ignore_ascii_case("inline")
                            || part.params.as_ref().is_some_and(|params| {
                                params
                                    .iter()
                                    .any(|(name, _)| name.eq_ignore_ascii_case("filename"))
                            })
                    });
                if let Some(kind) = kind
                    && (!named_attachment
                        || matches!(kind, PartKind::DeliveryStatus | PartKind::OriginalHeaders))
                {
                    let charset = parameter(common, "charset")
                        .filter(|word| {
                            word.len() <= 48
                                && word.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric()
                                        || matches!(byte, b'-' | b'_' | b'.')
                                })
                        })
                        .unwrap_or("utf-8")
                        .to_owned();
                    let encoding = match other.transfer_encoding {
                        ContentEncoding::Base64 => "base64",
                        ContentEncoding::QuotedPrintable => "quoted-printable",
                        _ => "8bit",
                    };
                    let section = if path.is_empty() {
                        PartSection::RootText
                    } else {
                        PartSection::Leaf(path.to_vec())
                    };
                    self.push(ReadablePart {
                        kind,
                        section,
                        charset,
                        encoding,
                    });
                } else {
                    self.attachments += 1;
                }
            }
            BodyStructure::Message { .. } if dsn && !path.is_empty() => {
                self.push(ReadablePart {
                    kind: PartKind::OriginalHeaders,
                    section: PartSection::EmbeddedHeader(path.to_vec()),
                    charset: "utf-8".into(),
                    encoding: "8bit",
                });
            }
            BodyStructure::Message { .. } => self.attachments += 1,
        }
        Ok(())
    }

    fn push(&mut self, part: ReadablePart) {
        if self
            .readable
            .iter()
            .all(|readable| readable.kind != part.kind)
        {
            self.readable.push(part);
        }
    }
}

fn parameter<'a>(common: &'a BodyContentCommon<'_>, name: &str) -> Option<&'a str> {
    common
        .ty
        .params
        .as_ref()?
        .iter()
        .find(|(param, _)| param.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_ref())
}
