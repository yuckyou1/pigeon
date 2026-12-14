use super::RowStatus;
use crate::contacts::{DataError, DataResult};
use calamine::{Reader, Xlsx};
use quick_xml::{Reader as XmlReader, events::Event};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::{Cursor, Read},
};

pub const MAX_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_ROWS: usize = 50_000;
const MAX_COLUMNS: usize = 100;
const MAX_CELL: usize = 8192;
const MAX_RECTANGLE: usize = 2_000_000;
const MAX_PART: u64 = 32 * 1024 * 1024;
const MAX_EXPANDED: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Csv,
    Xlsx,
}
impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFile {
    pub name: String,
    pub size: usize,
    pub format: Format,
    pub sheets: Vec<String>,
}

impl ImportFile {
    pub fn identify(name: &str, bytes: &[u8]) -> DataResult<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(DataError::FileLimit);
        }
        let Some((_, extension)) = name.rsplit_once('.') else {
            return Err(DataError::UnsupportedFile);
        };
        let format = match extension.to_ascii_lowercase().as_str() {
            "csv" => Format::Csv,
            "xlsx" => Format::Xlsx,
            _ => return Err(DataError::UnsupportedFile),
        };
        let sheets = if format == Format::Xlsx {
            validate_zip(bytes)?;
            let workbook = Xlsx::new(Cursor::new(bytes)).map_err(|_| DataError::MalformedFile)?;
            let sheets = workbook.sheet_names();
            if sheets.is_empty() || sheets.len() > 64 {
                return Err(DataError::FileLimit);
            }
            sheets
        } else {
            vec![]
        };
        Ok(Self {
            name: name.chars().take(255).collect(),
            size: bytes.len(),
            format,
            sheets,
        })
    }
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    #[default]
    Auto,
    Windows1252,
}
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delimiter {
    #[default]
    Auto,
    Comma,
    Semicolon,
    Tab,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkbookOptions {
    pub sheet: Option<String>,
    #[serde(default)]
    pub encoding: Encoding,
    #[serde(default)]
    pub delimiter: Delimiter,
}

pub(crate) struct ImportRow {
    pub number: usize,
    pub cells: Vec<String>,
    pub issue: Option<RowStatus>,
}
pub struct Table {
    pub headers: Vec<String>,
    pub(crate) rows: Vec<ImportRow>,
    pub warnings: Vec<&'static str>,
}

impl Table {
    pub fn load(file: &ImportFile, bytes: &[u8], options: WorkbookOptions) -> DataResult<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(DataError::FileLimit);
        }
        match file.format {
            Format::Csv => parse_csv(bytes, options.encoding, options.delimiter),
            Format::Xlsx => {
                let sheet = options
                    .sheet
                    .as_deref()
                    .or_else(|| file.sheets.first().map(String::as_str))
                    .ok_or(DataError::MalformedFile)?;
                if !file.sheets.iter().any(|name| name == sheet) {
                    return Err(DataError::InvalidInput);
                }
                parse_xlsx(bytes, sheet)
            }
        }
    }
    pub fn count(&self) -> usize {
        self.rows.len()
    }
    pub fn samples(&self) -> Vec<Vec<String>> {
        self.rows
            .iter()
            .take(5)
            .map(|row| {
                row.cells
                    .iter()
                    .map(|value| value.chars().take(96).collect())
                    .collect()
            })
            .collect()
    }
}

fn decode(
    bytes: &[u8],
    mode: Encoding,
) -> DataResult<(std::borrow::Cow<'_, str>, Option<&'static str>)> {
    if matches!(mode, Encoding::Windows1252) {
        let (text, _, failed) = encoding_rs::WINDOWS_1252.decode(bytes);
        return if failed {
            Err(DataError::MalformedFile)
        } else {
            Ok((text, Some("Decoded as Windows-1252.")))
        };
    }
    if let Some((_, enc)) = [
        (&b"\xff\xfe"[..], encoding_rs::UTF_16LE),
        (&b"\xfe\xff"[..], encoding_rs::UTF_16BE),
    ]
    .into_iter()
    .find(|(bom, _)| bytes.starts_with(bom))
    {
        let text = enc
            .decode_without_bom_handling_and_without_replacement(&bytes[2..])
            .ok_or(DataError::MalformedFile)?;
        return Ok((text, Some("Decoded as UTF-16.")));
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    Ok((
        std::str::from_utf8(bytes)
            .map_err(|_| DataError::MalformedFile)?
            .into(),
        None,
    ))
}

fn delimiter_for(text: &str) -> u8 {
    b",;\t"
        .iter()
        .copied()
        .map(|delimiter| {
            let mut reader = csv::ReaderBuilder::new()
                .delimiter(delimiter)
                .flexible(true)
                .has_headers(false)
                .from_reader(text.as_bytes());
            let records: Vec<_> = reader
                .records()
                .take(10)
                .filter_map(Result::ok)
                .map(|row| row.len())
                .collect();
            let columns = records.first().copied().unwrap_or(0);
            let matching = records.iter().filter(|n| **n == columns).count();
            (
                if columns > 1 {
                    (matching, columns)
                } else {
                    (0, 0)
                },
                delimiter,
            )
        })
        .max_by_key(|(score, delimiter)| (*score, *delimiter == b','))
        .map(|(_, value)| value)
        .unwrap_or(b',')
}

fn parse_csv(bytes: &[u8], encoding: Encoding, delimiter: Delimiter) -> DataResult<Table> {
    let (text, encoding_warning) = decode(bytes, encoding)?;
    if text.contains('\0') {
        return Err(DataError::MalformedFile);
    }
    let delimiter = match delimiter {
        Delimiter::Auto => delimiter_for(&text),
        Delimiter::Comma => b',',
        Delimiter::Semicolon => b';',
        Delimiter::Tab => b'\t',
    };
    validate_csv_quotes(text.as_bytes(), delimiter)?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .has_headers(false)
        .from_reader(text.as_bytes());
    let mut records = reader.records();
    let header = records
        .next()
        .ok_or(DataError::MalformedFile)?
        .map_err(|_| DataError::MalformedFile)?;
    if header.is_empty() || header.len() > MAX_COLUMNS || header.iter().any(|cell| cell.len() > 256)
    {
        return Err(DataError::FileLimit);
    }
    let headers = header
        .iter()
        .map(|value| value.trim().to_owned())
        .collect::<Vec<_>>();
    let mut rows = Vec::new();
    for record in records {
        let record = record.map_err(|_| DataError::MalformedFile)?;
        let number = record.position().map_or(2, |value| value.line() as usize);
        if record.iter().all(|value| value.trim().is_empty()) {
            continue;
        }
        if rows.len() >= MAX_ROWS || record.len() > MAX_COLUMNS {
            return Err(DataError::FileLimit);
        }
        let issue = if record.len() != headers.len() {
            Some(RowStatus::Failed)
        } else if record.iter().any(|cell| cell.len() > MAX_CELL) {
            Some(RowStatus::InvalidField)
        } else {
            None
        };
        rows.push(ImportRow {
            number,
            cells: if issue.is_some() {
                vec![]
            } else {
                record.iter().map(str::to_owned).collect()
            },
            issue,
        });
    }
    let mut warnings = encoding_warning.into_iter().collect::<Vec<_>>();
    if delimiter == b';' {
        warnings.push("Using semicolon-separated columns.");
    }
    if delimiter == b'\t' {
        warnings.push("Using tab-separated columns.");
    }
    if rows.iter().any(|row| row.issue == Some(RowStatus::Failed)) {
        warnings.push("Rows with the wrong number of columns will be skipped.");
    }
    Ok(Table {
        headers,
        rows,
        warnings,
    })
}

fn validate_csv_quotes(text: &[u8], delimiter: u8) -> DataResult<()> {
    enum Field {
        Start,
        Bare,
        Quoted,
        Closed,
    }
    let mut field = Field::Start;
    let mut bytes = text.iter().copied().peekable();
    while let Some(value) = bytes.next() {
        field = match field {
            Field::Quoted if value == b'"' && bytes.peek() == Some(&b'"') => {
                bytes.next();
                Field::Quoted
            }
            Field::Quoted if value == b'"' => Field::Closed,
            Field::Quoted => Field::Quoted,
            _ if value == delimiter || matches!(value, b'\r' | b'\n') => Field::Start,
            Field::Start if value == b'"' => Field::Quoted,
            Field::Bare if value == b'"' => return Err(DataError::MalformedFile),
            Field::Closed => return Err(DataError::MalformedFile),
            Field::Start | Field::Bare => Field::Bare,
        };
    }
    if matches!(field, Field::Quoted) {
        Err(DataError::MalformedFile)
    } else {
        Ok(())
    }
}

fn cell_location(value: &[u8]) -> DataResult<(usize, usize)> {
    if value.len() > 12 {
        return Err(DataError::FileLimit);
    }
    let split = value
        .iter()
        .position(|byte| byte.is_ascii_digit())
        .ok_or(DataError::MalformedFile)?;
    if split == 0 || !value[..split].iter().all(|byte| byte.is_ascii_uppercase()) {
        return Err(DataError::MalformedFile);
    }
    let col = value[..split]
        .iter()
        .try_fold(0usize, |col, byte| {
            col.checked_mul(26)?.checked_add((byte - b'A' + 1) as usize)
        })
        .ok_or(DataError::FileLimit)?;
    let row = std::str::from_utf8(&value[split..])
        .ok()
        .and_then(|row| row.parse::<usize>().ok())
        .ok_or(DataError::MalformedFile)?;
    if col == 0 || row == 0 || col > MAX_COLUMNS || row > MAX_ROWS + 1 {
        return Err(DataError::FileLimit);
    }
    Ok((row, col))
}

fn validate_xml(bytes: &[u8], sheet: bool) -> DataResult<()> {
    let mut reader = XmlReader::from_reader(bytes);
    let mut depth = 0usize;
    let (mut top, mut left, mut bottom, mut right) = (usize::MAX, usize::MAX, 0usize, 0usize);
    loop {
        let event = reader.read_event().map_err(|_| DataError::MalformedFile)?;
        let start = match &event {
            Event::DocType(_) => return Err(DataError::MalformedFile),
            Event::Eof => break,
            Event::End(_) => {
                depth = depth.checked_sub(1).ok_or(DataError::MalformedFile)?;
                continue;
            }
            Event::Start(start) => {
                depth += 1;
                if depth > 128 {
                    return Err(DataError::FileLimit);
                }
                start
            }
            Event::Empty(start) => start,
            _ => continue,
        };
        if !sheet {
            continue;
        }
        match start.local_name().as_ref() {
            "c" | "dimension" => {
                let reference = start
                    .try_get_attribute(if start.local_name().as_ref() == "c" {
                        "r"
                    } else {
                        "ref"
                    })
                    .map_err(|_| DataError::MalformedFile)?
                    .ok_or(DataError::MalformedFile)?;
                for location in reference.value.split(':') {
                    let (row, col) = cell_location(location.as_bytes())?;
                    top = top.min(row);
                    left = left.min(col);
                    bottom = bottom.max(row);
                    right = right.max(col);
                }
                if (bottom - top + 1) * (right - left + 1) > MAX_RECTANGLE {
                    return Err(DataError::FileLimit);
                }
            }
            "row" => {
                if let Some(index) = start
                    .try_get_attribute("r")
                    .map_err(|_| DataError::MalformedFile)?
                {
                    let row = index
                        .value
                        .parse::<usize>()
                        .map_err(|_| DataError::MalformedFile)?;
                    if row == 0 || row > MAX_ROWS + 1 {
                        return Err(DataError::FileLimit);
                    }
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(DataError::MalformedFile);
    }
    Ok(())
}

fn validate_zip(bytes: &[u8]) -> DataResult<()> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| DataError::MalformedFile)?;
    if archive.len() > 512 {
        return Err(DataError::FileLimit);
    }
    let mut names = HashSet::new();
    let mut expanded = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|_| DataError::MalformedFile)?;
        let name = entry
            .name()
            .map_err(|_| DataError::MalformedFile)?
            .into_owned();
        if name.len() > 512
            || name.starts_with('/')
            || name.contains(['\\', ':'])
            || name.split('/').any(|part| part == ".." || part == ".")
            || !names.insert(name.clone())
        {
            return Err(DataError::MalformedFile);
        }
        let lowercase = name.to_ascii_lowercase();
        if lowercase.contains("vbaproject") || lowercase.starts_with("xl/externallinks/") {
            return Err(DataError::UnsupportedFile);
        }
        let size = entry.size();
        expanded = expanded.checked_add(size).ok_or(DataError::FileLimit)?;
        if size > MAX_PART || expanded > MAX_EXPANDED {
            return Err(DataError::FileLimit);
        }
        if lowercase.ends_with(".xml") || lowercase.ends_with(".rels") {
            let mut part = Vec::new();
            entry
                .by_ref()
                .take(MAX_PART + 1)
                .read_to_end(&mut part)
                .map_err(|_| DataError::MalformedFile)?;
            if part.len() as u64 != size {
                return Err(DataError::MalformedFile);
            }
            validate_xml(
                &part,
                lowercase.starts_with("xl/worksheets/") && lowercase.ends_with(".xml"),
            )?;
        }
    }
    Ok(())
}

fn parse_xlsx(bytes: &[u8], sheet: &str) -> DataResult<Table> {
    let mut workbook = Xlsx::new(Cursor::new(bytes)).map_err(|_| DataError::MalformedFile)?;
    let range = workbook
        .worksheet_range(sheet)
        .map_err(|_| DataError::MalformedFile)?;
    let formulas = workbook
        .worksheet_formula(sheet)
        .map_err(|_| DataError::MalformedFile)?;
    if range.height() > MAX_ROWS + 1
        || range.width() > MAX_COLUMNS
        || range.height() * range.width() > MAX_RECTANGLE
        || formulas.height() > MAX_ROWS + 1
        || formulas.width() > MAX_COLUMNS
    {
        return Err(DataError::FileLimit);
    }
    let (row_offset, _) = range.start().ok_or(DataError::MalformedFile)?;
    let mut lines = range.rows();
    let header = lines.next().ok_or(DataError::MalformedFile)?;
    if formulas
        .start()
        .is_some_and(|(start, _)| start == row_offset)
    {
        return Err(DataError::MalformedFile);
    }
    let headers = header.iter().map(ToString::to_string).collect::<Vec<_>>();
    if headers.iter().all(|value| value.trim().is_empty())
        || headers.iter().any(|value| value.len() > 256)
    {
        return Err(DataError::MalformedFile);
    }
    let formula_rows: HashSet<usize> = formulas
        .used_cells()
        .filter(|(_, _, value)| !value.is_empty())
        .map(|(row, _, _)| {
            formulas
                .start()
                .map_or(row, |(start, _)| start as usize + row)
        })
        .collect();
    let mut rows = Vec::new();
    for (index, line) in lines.enumerate() {
        let number = row_offset as usize + index + 2;
        let formula = formula_rows.contains(&(number - 1));
        if !formula
            && line
                .iter()
                .all(|value| matches!(value, calamine::Data::Empty))
        {
            continue;
        }
        let mut cells = line
            .iter()
            .map(|cell| match cell {
                calamine::Data::DateTime(value) if value.is_datetime() => {
                    let (year, month, day, _, _, _, _) = value.to_ymd_hms_milli();
                    format!("{year:04}-{month:02}-{day:02}")
                }
                _ => cell.to_string(),
            })
            .collect::<Vec<_>>();
        let issue = if formula {
            Some(RowStatus::Formula)
        } else if cells.iter().any(|value| value.len() > MAX_CELL)
            || line
                .iter()
                .any(|value| matches!(value, calamine::Data::Error(_)))
        {
            Some(RowStatus::InvalidField)
        } else {
            None
        };
        if issue.is_some() {
            cells.clear();
        }
        rows.push(ImportRow {
            number,
            cells,
            issue,
        });
    }
    let warnings = if formula_rows.is_empty() {
        vec![]
    } else {
        vec!["Rows containing spreadsheet formulas will be skipped."]
    };
    Ok(Table {
        headers,
        rows,
        warnings,
    })
}
