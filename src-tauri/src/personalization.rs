//! A versioned, allowlisted email renderer. Personalization only interpolates text.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::contacts::{self, DataError, DataResult};

pub const VERSION: i64 = 2;
const MAX_BODY: usize = 128 * 1024;
const MAX_SOURCE: usize = 128 * 1024;
const MAX_SUBJECT: usize = 512;
const MAX_VARIABLES: usize = 200;
const MAX_NODES: usize = 4096;
const STANDARD: &[(&str, &str, &str)] = &[
    ("first_name", "First name", "Recipient given name"),
    ("last_name", "Last name", "Recipient family name"),
    ("full_name", "Full name", "Recipient given and family name"),
    ("email", "Email address", "Recipient delivery address"),
    (
        "organization",
        "Organization",
        "Recipient organization or school",
    ),
    ("job_title", "Job title", "Recipient role"),
    ("website", "Website", "Recipient website as text"),
    ("location", "Location", "Recipient city or region"),
    ("phone", "Phone", "Recipient telephone number"),
    (
        "sender_name",
        "Sender name",
        "Display name from the selected account",
    ),
    (
        "sender_email",
        "Sender email",
        "Address from the selected account",
    ),
    (
        "sender_company",
        "Sender company",
        "Company from the sender’s branding profile",
    ),
    ("reply_to", "Reply-to", "Reply address for this message"),
];

pub type Context = BTreeMap<String, String>;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Variable {
    pub key: String,
    pub label: String,
    pub description: String,
}

pub fn variables(db: &rusqlite::Connection) -> DataResult<Vec<Variable>> {
    let mut result: Vec<_> = STANDARD
        .iter()
        .map(|(key, label, description)| Variable {
            key: (*key).into(),
            label: (*label).into(),
            description: (*description).into(),
        })
        .collect();
    result.extend(
        db.prepare("SELECT field_key,label FROM custom_fields ORDER BY label,id")?
            .query_map([], |r| {
                Ok(Variable {
                    key: r.get(0)?,
                    label: r.get(1)?,
                    description: "Contact custom field".into(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?,
    );
    Ok(result)
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Body {
    pub rich: Value,
    pub plain: Option<String>,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            rich: serde_json::json!({"type":"doc","content":[{"type":"paragraph"}]}),
            plain: None,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Source {
    pub subject: String,
    pub body: Body,
    #[serde(default)]
    pub fallbacks: Context,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

impl Issue {
    pub fn new(code: &str) -> Self {
        Self {
            code: code.into(),
            field: None,
        }
    }

    pub fn field(code: &str, field: &str) -> Self {
        Self {
            code: code.into(),
            field: Some(field.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rendered {
    pub subject: String,
    pub html: String,
    pub plain: String,
    pub signature_html: String,
    pub signature_plain: String,
    pub issues: Vec<Issue>,
}

#[derive(Clone, Debug)]
enum Part {
    Constant(String),
    Text(String),
    Variable {
        key: String,
        fallback: Option<String>,
    },
}

pub struct Compiled {
    subject: Vec<Part>,
    body: CompiledBody,
    signature: CompiledBody,
    fallbacks: Context,
    version: i64,
    inline_images: BTreeSet<String>,
    pub keys: BTreeSet<String>,
    pub issues: BTreeSet<Issue>,
}

#[derive(Default)]
struct CompiledBody {
    html: Vec<Part>,
    plain: Vec<Part>,
    has_rich_content: bool,
}

struct Compiler<'a> {
    keys: BTreeSet<String>,
    issues: BTreeSet<Issue>,
    known: &'a BTreeSet<String>,
    nodes: usize,
    tokens: usize,
    version: i64,
    inline_images: BTreeSet<String>,
}

const CID_PREFIX: &str = "pigeon-";
const CID_SUFFIX: &str = "@inline.pigeon";

pub(crate) fn preview_image_id(digest: &str) -> String {
    format!("{CID_PREFIX}{digest}{CID_SUFFIX}")
}

pub(crate) fn preview_image_digest(id: &str) -> Option<&str> {
    let digest = id.strip_prefix(CID_PREFIX)?.strip_suffix(CID_SUFFIX)?;
    crate::attachments::digest_valid(digest).then_some(digest)
}

pub fn header_valid(value: &str, limit: usize) -> bool {
    value.len() <= limit
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

fn key_valid(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 48
        && key.as_bytes()[0].is_ascii_lowercase()
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub fn safe_link(value: &str) -> bool {
    if value.trim() != value || !header_valid(value, 2048) || value.contains(['{', '}', '\\']) {
        return false;
    }
    let Ok(url) = url::Url::parse(value) else {
        return false;
    };
    match url.scheme() {
        "http" | "https" => url.has_host() && url.username().is_empty() && url.password().is_none(),
        "mailto" => {
            url.query().is_none()
                && url.fragment().is_none()
                && !url.path().contains('%')
                && contacts::email_key(url.path()).is_ok()
        }
        _ => false,
    }
}

fn safe_phone_link(value: &str) -> bool {
    let Some(number) = value.strip_prefix("tel:") else {
        return false;
    };
    let digits = number.strip_prefix('+').unwrap_or(number);
    (3..=15).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
}

fn color(value: &Value) -> DataResult<Option<&str>> {
    if value.is_null() {
        return Ok(None);
    }
    let hex = value.as_str().ok_or(DataError::InvalidField)?;
    let digits = hex.strip_prefix('#').ok_or(DataError::InvalidField)?;
    if !matches!(digits.len(), 3 | 6) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(DataError::InvalidField);
    }
    Ok(Some(hex))
}

fn email_font(value: &str) -> Option<&'static str> {
    Some(match value {
        "Arial" => "Arial,sans-serif",
        "Helvetica" => "Helvetica,Arial,sans-serif",
        "Verdana" => "Verdana,sans-serif",
        "Tahoma" => "Tahoma,sans-serif",
        "Trebuchet MS" => "'Trebuchet MS',sans-serif",
        "Segoe UI" => "'Segoe UI',sans-serif",
        "Georgia" => "Georgia,serif",
        "Times New Roman" => "'Times New Roman',serif",
        "Courier New" => "'Courier New',monospace",
        "sans-serif" => "sans-serif",
        "serif" => "serif",
        "monospace" => "monospace",
        _ => return None,
    })
}

fn font_size(value: &Value) -> DataResult<Option<u8>> {
    if value.is_null() {
        return Ok(None);
    }
    let pixels = value
        .as_str()
        .and_then(|s| s.strip_suffix("px"))
        .filter(|n| n.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| (8..=48).contains(n))
        .ok_or(DataError::InvalidField)?;
    Ok(Some(pixels))
}

fn bounded_attr(value: &Value, range: std::ops::RangeInclusive<u64>) -> DataResult<Option<u64>> {
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_u64()
        .filter(|value| range.contains(value))
        .map(Some)
        .ok_or(DataError::InvalidField)
}

fn expression(source: &str) -> Option<(&str, Option<String>)> {
    let (key, fallback) = match source.split_once('|') {
        Some((key, tail)) => {
            let (op, value) = tail.split_once(':')?;
            if op.trim() != "default" {
                return None;
            }
            let value: String = serde_json::from_str(value.trim()).ok()?;
            if !header_valid(&value, 1024) {
                return None;
            }
            (key.trim(), Some(value))
        }
        None => (source.trim(), None),
    };
    key_valid(key).then_some((key, fallback))
}

impl Compiler<'_> {
    fn text(&mut self, text: &str) -> DataResult<Vec<Part>> {
        let mut text = text;
        let mut parts = Vec::new();
        while let Some((prefix, rest)) = text.split_once("{{") {
            if !prefix.is_empty() {
                parts.push(Part::Text(prefix.into()));
            }
            self.tokens += 1;
            if self.tokens > MAX_VARIABLES {
                return Err(DataError::FileLimit);
            }
            match rest.split_once("}}") {
                Some((token, tail)) => {
                    if let Some((key, fallback)) = expression(token) {
                        self.keys.insert(key.into());
                        if !self.known.contains(key) {
                            self.issues.insert(Issue::field("unknown_variable", key));
                        }
                        parts.push(Part::Variable {
                            key: key.into(),
                            fallback,
                        });
                    } else {
                        self.issues.insert(Issue::new("malformed_variable"));
                        parts.push(Part::Text(format!("{{{{{token}}}}}")));
                    }
                    text = tail;
                }
                None => {
                    self.issues.insert(Issue::new("malformed_variable"));
                    parts.push(Part::Text(format!("{{{{{rest}")));
                    text = "";
                }
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text.into()));
        }
        Ok(parts)
    }

    fn body(&mut self, body: &Body) -> DataResult<CompiledBody> {
        if serde_json::to_vec(&body.rich)
            .map_err(|_| DataError::InvalidField)?
            .len()
            > MAX_SOURCE
            || body
                .plain
                .as_ref()
                .is_some_and(|p| p.len() > MAX_SOURCE || p.contains('\0'))
        {
            return Err(DataError::FileLimit);
        }
        let mut compiled = CompiledBody::default();
        self.node(&body.rich, "root", 0, 0, &mut compiled)?;
        if let Some(plain) = &body.plain {
            compiled.plain = self.text(&plain.replace("\r\n", "\n").replace('\r', "\n"))?;
        }
        Ok(compiled)
    }

    fn node(
        &mut self,
        node: &Value,
        parent: &str,
        depth: usize,
        position: usize,
        out: &mut CompiledBody,
    ) -> DataResult<()> {
        self.nodes += 1;
        if depth > 20 || self.nodes > MAX_NODES {
            return Err(DataError::FileLimit);
        }
        let kind = node["type"].as_str().ok_or(DataError::InvalidField)?;
        let existing = matches!(
            (parent, kind),
            ("root", "doc")
                | (
                    "doc" | "listItem",
                    "paragraph" | "heading" | "bulletList" | "orderedList"
                )
                | ("bulletList" | "orderedList", "listItem")
                | ("paragraph" | "heading", "text" | "hardBreak")
        );
        let extended = self.version >= 2
            && matches!(
                (parent, kind),
                (
                    "doc" | "listItem" | "blockquote" | "tableCell",
                    "blockquote" | "horizontalRule" | "inlineImage"
                ) | ("doc", "emailTable")
                    | ("emailTable", "tableRow")
                    | ("tableRow", "tableCell")
                    | (
                        "blockquote" | "tableCell",
                        "paragraph" | "heading" | "bulletList" | "orderedList"
                    )
                    | ("paragraph" | "heading", "inlineImage")
            );
        if !existing && !extended {
            return Err(DataError::InvalidField);
        }
        if kind == "text" {
            return self.rich_text(node, out);
        }
        if kind == "hardBreak" {
            out.html.push(Part::Constant("<br>".into()));
            out.plain.push(Part::Constant("\n".into()));
            return Ok(());
        }
        if kind == "inlineImage" {
            return self.inline_image(&node["attrs"], out);
        }
        if kind == "horizontalRule" {
            out.html.push(Part::Constant("<hr>".into()));
            out.plain.push(Part::Constant("\n---\n\n".into()));
            return Ok(());
        }
        let tag = match kind {
            "doc" => "",
            "paragraph" => "p",
            "heading" => match node["attrs"]["level"].as_u64() {
                Some(1) => "h1",
                Some(2) => "h2",
                Some(3) => "h3",
                _ => return Err(DataError::InvalidField),
            },
            "bulletList" => "ul",
            "orderedList" => "ol",
            "listItem" => "li",
            "blockquote" => "blockquote",
            "emailTable" => "table",
            "tableRow" => "tr",
            "tableCell" => "td",
            _ => return Err(DataError::InvalidField),
        };
        if kind == "listItem" {
            out.plain.push(Part::Constant(if parent == "orderedList" {
                format!("{}. ", position + 1)
            } else {
                "• ".into()
            }));
        }
        if kind == "blockquote" {
            out.plain.push(Part::Constant("> ".into()));
        }
        if !tag.is_empty() {
            let align = match node["attrs"]["textAlign"].as_str() {
                Some("center") if kind == "paragraph" || kind == "heading" => " align=\"center\"",
                Some("right") if kind == "paragraph" || kind == "heading" => " align=\"right\"",
                _ => "",
            };
            let attr = if self.version >= 2 {
                self.block_attributes(kind, &node["attrs"], out)?
            } else {
                String::new()
            };
            out.html
                .push(Part::Constant(format!("<{tag}{align}{attr}>")));
        }
        if let Some(children) = node.get("content") {
            let offset = if self.version >= 2 && kind == "orderedList" {
                bounded_attr(&node["attrs"]["start"], 1..=999)?.unwrap_or(1) as usize - 1
            } else {
                0
            };
            for (index, child) in children
                .as_array()
                .ok_or(DataError::InvalidField)?
                .iter()
                .enumerate()
            {
                self.node(child, kind, depth + 1, index + offset, out)?;
            }
        }
        if !tag.is_empty() {
            out.html.push(Part::Constant(format!("</{tag}>")));
        }
        if matches!(kind, "paragraph" | "heading" | "bulletList" | "orderedList") {
            out.plain.push(Part::Constant(
                if parent == "listItem" { "\n" } else { "\n\n" }.into(),
            ));
        }
        Ok(())
    }

    fn block_attributes(
        &self,
        kind: &str,
        attrs: &Value,
        out: &mut CompiledBody,
    ) -> DataResult<String> {
        let mut style = String::new();
        let mut extra = String::new();
        match kind {
            "paragraph" | "heading" => {
                if let Some(indent) = bounded_attr(&attrs["indent"], 0..=4)?.filter(|n| *n > 0) {
                    let _ = write!(style, "margin-left:{}px;", indent * 24);
                    out.plain.push(Part::Constant("  ".repeat(indent as usize)));
                }
            }
            "orderedList" => {
                if let Some(start) = bounded_attr(&attrs["start"], 1..=999)?.filter(|n| *n != 1) {
                    let _ = write!(extra, " start=\"{start}\"");
                }
            }
            "blockquote" => style.push_str("border-left:2px solid #777;padding-left:12px;"),
            "emailTable" => {
                extra.push_str(
                    " role=\"presentation\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\"",
                );
                style.push_str("border-collapse:collapse;max-width:100%;");
                if let Some(accent) = color(&attrs["accent"])? {
                    let _ = write!(style, "border-left:3px solid {accent};");
                }
            }
            "tableCell" => {
                extra.push_str(" valign=\"top\"");
                if let Some(width) = bounded_attr(&attrs["width"], 1..=600)? {
                    let _ = write!(extra, " width=\"{width}\"");
                }
                if let Some(padding) = bounded_attr(&attrs["padding"], 0..=16)? {
                    let _ = write!(style, "padding:{padding}px;");
                }
            }
            _ => {}
        }
        if !style.is_empty() {
            let _ = write!(extra, " style=\"{style}\"");
        }
        Ok(extra)
    }

    fn inline_image(&mut self, attrs: &Value, out: &mut CompiledBody) -> DataResult<()> {
        let digest = attrs["digest"]
            .as_str()
            .filter(|value| crate::attachments::digest_valid(value))
            .ok_or(DataError::InvalidField)?;
        let alt = attrs["alt"]
            .as_str()
            .filter(|text| !text.trim().is_empty() && header_valid(text, 256))
            .ok_or(DataError::InvalidField)?;
        let width = bounded_attr(&attrs["width"], 1..=1200)?.ok_or(DataError::InvalidField)?;
        let height = bounded_attr(&attrs["height"], 1..=1200)?.ok_or(DataError::InvalidField)?;
        self.inline_images.insert(digest.to_owned());
        if self.inline_images.len() > crate::attachments::MAX_COUNT {
            return Err(DataError::FileLimit);
        }
        let cid = preview_image_id(digest);
        let mut escaped = String::new();
        escape(alt, &mut escaped);
        out.html.push(Part::Constant(format!(
            "<img src=\"cid:{cid}\" width=\"{width}\" height=\"{height}\" alt=\"{escaped}\" style=\"max-width:100%;height:auto;border:0;\">"
        )));
        out.plain.push(Part::Constant(format!("[Image: {alt}]")));
        out.has_rich_content = true;
        Ok(())
    }

    fn rich_text(&mut self, node: &Value, out: &mut CompiledBody) -> DataResult<()> {
        let text = node["text"].as_str().ok_or(DataError::InvalidField)?;
        if text.contains('\0') {
            return Err(DataError::InvalidField);
        }
        out.has_rich_content |= !text.trim().is_empty();
        let mut tags = Vec::new();
        let version = self.version;
        let mut seen = BTreeSet::new();
        if let Some(marks) = node.get("marks") {
            let marks = marks
                .as_array()
                .filter(|m| m.len() <= if version == 1 { 4 } else { 7 })
                .ok_or(DataError::InvalidField)?;
            for mark in marks {
                let mark_type = mark["type"].as_str().ok_or(DataError::InvalidField)?;
                if !seen.insert(mark_type) {
                    return Err(DataError::InvalidField);
                }
                let (tag, open) = match mark_type {
                    "bold" => ("strong", "<strong>".into()),
                    "italic" => ("em", "<em>".into()),
                    "underline" => ("u", "<u>".into()),
                    "link" => {
                        let href = mark["attrs"]["href"]
                            .as_str()
                            .ok_or(DataError::InvalidField)?;
                        if !(safe_link(href) || version >= 2 && safe_phone_link(href)) {
                            return Err(DataError::InvalidField);
                        }
                        let mut escaped = String::new();
                        escape(href, &mut escaped);
                        ("a", format!("<a href=\"{escaped}\">"))
                    }
                    "strike" if version >= 2 => ("s", "<s>".into()),
                    "textStyle" if version >= 2 => {
                        let attrs = &mark["attrs"];
                        let mut style = String::new();
                        if !attrs["fontFamily"].is_null() {
                            let family = attrs["fontFamily"]
                                .as_str()
                                .and_then(email_font)
                                .ok_or(DataError::InvalidField)?;
                            let _ = write!(style, "font-family:{family};");
                        }
                        if let Some(pixels) = font_size(&attrs["fontSize"])? {
                            let _ = write!(style, "font-size:{pixels}px;");
                        }
                        if let Some(hex) = color(&attrs["color"])? {
                            let _ = write!(style, "color:{hex};");
                        }
                        if style.is_empty() {
                            continue;
                        }
                        ("span", format!("<span style=\"{style}\">"))
                    }
                    "highlight" if version >= 2 => {
                        let hex = color(&mark["attrs"]["color"])?.unwrap_or("#fff1a8");
                        ("span", format!("<span style=\"background-color:{hex};\">"))
                    }
                    _ => return Err(DataError::InvalidField),
                };
                tags.push(tag);
                out.html.push(Part::Constant(open));
            }
        }
        let parts = self.text(text)?;
        out.plain.extend(parts.iter().cloned());
        out.html.extend(parts);
        for tag in tags.into_iter().rev() {
            out.html.push(Part::Constant(format!("</{tag}>")));
        }
        Ok(())
    }
}

pub fn compile(
    source: &Source,
    signature: Option<&Body>,
    known: &BTreeSet<String>,
) -> DataResult<Compiled> {
    compile_at_version(source, signature, known, VERSION)
}

pub fn supported_version(version: i64) -> bool {
    matches!(version, 1 | VERSION)
}

pub fn compile_at_version(
    source: &Source,
    signature: Option<&Body>,
    known: &BTreeSet<String>,
    version: i64,
) -> DataResult<Compiled> {
    if !supported_version(version) {
        return Err(DataError::Unavailable);
    }
    if !header_valid(&source.subject, 2048) || source.fallbacks.len() > MAX_VARIABLES {
        return Err(DataError::InvalidField);
    }
    let mut compiler = Compiler {
        keys: BTreeSet::new(),
        issues: BTreeSet::new(),
        known,
        nodes: 0,
        tokens: 0,
        version,
        inline_images: BTreeSet::new(),
    };
    for (key, value) in &source.fallbacks {
        if !key_valid(key) || !header_valid(value, 1024) {
            return Err(DataError::InvalidField);
        }
        if !known.contains(key) {
            compiler
                .issues
                .insert(Issue::field("unknown_fallback", key));
        }
    }
    let subject = compiler.text(&source.subject)?;
    let body = compiler.body(&source.body)?;
    let signature = match signature {
        Some(body) => compiler.body(body)?,
        None => CompiledBody::default(),
    };
    Ok(Compiled {
        subject,
        body,
        signature,
        fallbacks: source.fallbacks.clone(),
        version,
        inline_images: compiler.inline_images,
        keys: compiler.keys,
        issues: compiler.issues,
    })
}

fn escape(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
}

fn append_plain_as_html(plain: &str, out: &mut String) {
    if plain.trim().is_empty() {
        return;
    }
    out.push_str("<p>");
    for (index, line) in plain.split('\n').enumerate() {
        if index != 0 {
            out.push_str("<br>");
        }
        escape(line, out);
    }
    out.push_str("</p>");
}

impl Compiled {
    pub(crate) fn renderer_version(&self) -> i64 {
        self.version
    }

    pub fn inline_images(&self) -> &BTreeSet<String> {
        &self.inline_images
    }

    fn write(
        &self,
        parts: &[Part],
        context: &Context,
        html: bool,
        max: usize,
        issues: &mut BTreeSet<Issue>,
    ) -> String {
        let mut out = String::new();
        for part in parts {
            let value = match part {
                Part::Constant(s) => {
                    out.push_str(s);
                    if out.len() > max {
                        issues.insert(Issue::new("render_limit"));
                        return String::new();
                    }
                    continue;
                }
                Part::Text(s) => s.as_str(),
                Part::Variable { key, fallback } => match context
                    .get(key)
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| fallback.as_ref().filter(|s| !s.trim().is_empty()))
                    .or_else(|| self.fallbacks.get(key).filter(|s| !s.trim().is_empty()))
                {
                    Some(value) => value,
                    None => {
                        issues.insert(Issue::field("missing_variable", key));
                        let _ = write!(out, "{{{{{key}}}}}");
                        continue;
                    }
                },
            };
            if html {
                escape(value, &mut out);
            } else {
                out.push_str(value);
            }
            if out.len() > max {
                issues.insert(Issue::new("render_limit"));
                return String::new();
            }
        }
        out
    }

    pub fn render(&self, context: &Context) -> Rendered {
        let mut issues = self.issues.clone();
        let mut subject = self.write(&self.subject, context, false, MAX_SUBJECT, &mut issues);
        if !header_valid(&subject, MAX_SUBJECT) || subject.trim().is_empty() {
            issues.insert(Issue::new("invalid_subject"));
            subject.clear();
        }
        let mut html = self.write(&self.body.html, context, true, MAX_BODY, &mut issues);
        let mut plain = self.write(&self.body.plain, context, false, MAX_BODY, &mut issues);
        let mut signature_html =
            self.write(&self.signature.html, context, true, MAX_BODY, &mut issues);
        let mut signature_plain =
            self.write(&self.signature.plain, context, false, MAX_BODY, &mut issues);
        if self
            .body
            .plain
            .last()
            .is_some_and(|part| matches!(part, Part::Constant(_)))
        {
            plain.truncate(plain.trim_end().len());
        }
        if self
            .signature
            .plain
            .last()
            .is_some_and(|part| matches!(part, Part::Constant(_)))
        {
            signature_plain.truncate(signature_plain.trim_end().len());
        }
        if plain.trim().is_empty() {
            issues.insert(Issue::new("empty_plain_body"));
        }
        if plain.contains('\0') || signature_plain.contains('\0') {
            issues.insert(Issue::new("invalid_body"));
        }
        if self.version >= 2 {
            if !self.body.has_rich_content && !plain.trim().is_empty() {
                html.clear();
                if self.signature.has_rich_content {
                    append_plain_as_html(&plain, &mut html);
                }
            }
            if !self.signature.has_rich_content {
                signature_html.clear();
                if !html.is_empty() {
                    append_plain_as_html(&signature_plain, &mut signature_html);
                }
            }
        }
        if !signature_html.is_empty() {
            html.push_str(&signature_html);
        }
        if !signature_plain.is_empty() {
            plain.push_str("\n\n");
            plain.push_str(&signature_plain);
        }
        if html.len() > MAX_BODY || plain.len() > MAX_BODY {
            issues.insert(Issue::new("render_limit"));
            html.clear();
            plain.clear();
        }
        Rendered {
            subject,
            html,
            plain,
            signature_html,
            signature_plain,
            issues: issues.into_iter().collect(),
        }
    }
}
