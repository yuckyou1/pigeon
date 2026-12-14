use pigeon_core::{
    contacts::{self, DataError},
    imports::{self, Existing, ImportFile, Plan, Progress, Table, WorkbookOptions},
    storage::Profile,
};
use std::{
    io::{Cursor, Write},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

fn plan() -> Plan {
    Plan {
        mapping: vec!["email".into(), "organization".into()],
        existing: Existing::Skip,
        update_fields: vec![],
        list_id: None,
        new_list: None,
        tag_ids: vec![],
    }
}
fn load(name: &str, bytes: &[u8]) -> (ImportFile, Table) {
    let file = ImportFile::identify(name, bytes).unwrap();
    let table = Table::load(&file, bytes, WorkbookOptions::default()).unwrap();
    (file, table)
}
fn xlsx(sheet: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, contents) in [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Schools" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        ("xl/worksheets/sheet1.xml", sheet),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(contents.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn unicode_csv_counts_and_error_report_are_deterministic() {
    let bytes="Email;School Name\nfirst@example.test;काठमाडौँ\nFIRST@example.test;Duplicate\nbad;Invalid\n;Missing\nblocked@example.test;Suppressed\nmalformed-only-column\n".as_bytes();
    let (file, table) = load("schools.csv", bytes);
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    db.execute("INSERT INTO suppressions VALUES ('blocked@example.test','blocked@example.test','Requested','manual',0)",[]).unwrap();
    let mut options = plan();
    options.new_list = Some("Schools — Kathmandu".into());
    let preview = imports::preview(db, &table, &options).unwrap();
    assert_eq!(
        (
            preview.total,
            preview.ready,
            preview.duplicate_file,
            preview.invalid_email,
            preview.missing_email,
            preview.suppressed,
            preview.failed
        ),
        (6, 1, 1, 1, 1, 1, 1)
    );
    let committed =
        imports::commit(db, "unicode", &file, &table, &options, &Progress::default()).unwrap();
    assert_eq!(
        (
            committed.created,
            committed.updated,
            committed.duplicates,
            committed.invalid,
            committed.suppressed,
            committed.failed
        ),
        (1, 0, 1, 2, 1, 1)
    );
    assert_eq!(contacts::catalog(db).unwrap().lists[0].count, 1);
    assert_eq!(
        imports::commit(db, "unicode", &file, &table, &options, &Progress::default())
            .unwrap()
            .created,
        1
    );
    let errors = String::from_utf8(imports::error_report(db, "unicode").unwrap()).unwrap();
    assert!(
        errors.contains("4,invalid_email")
            && errors.contains("6,suppressed")
            && !errors.contains('@')
    );
}

#[test]
fn csv_bom_delimiters_encodings_and_ambiguous_headers() {
    let source = "Email\tCompany\none@example.test\tनेपाली\n";
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(source.encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(
        load("tab.csv", &bytes).1.samples()[0],
        ["one@example.test", "नेपाली"]
    );
    let bytes = b"Email,Company\ncaf@example.test,Caf\xe9\n";
    let file = ImportFile::identify("legacy.csv", bytes).unwrap();
    assert!(matches!(
        Table::load(&file, bytes, WorkbookOptions::default()),
        Err(DataError::MalformedFile)
    ));
    let options = serde_json::from_value(serde_json::json!({"encoding":"windows1252"})).unwrap();
    assert_eq!(
        Table::load(&file, bytes, options).unwrap().samples()[0][1],
        "Café"
    );
    assert_eq!(
        imports::suggestions(&["Email".into(), "Email address".into(), "School Name".into()]),
        ["", "", "organization"]
    );
}

#[test]
fn xlsx_read_and_formula_rejection() {
    let bytes = xlsx(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:B3"/><sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>Email</t></is></c><c r="B1" t="inlineStr"><is><t>School Name</t></is></c></row>
    <row r="2"><c r="A2" t="inlineStr"><is><t>office@example.test</t></is></c><c r="B2" t="inlineStr"><is><t>काठमाडौँ</t></is></c></row>
    <row r="3"><c r="A3" t="inlineStr"><is><t>formula@example.test</t></is></c><c r="B3"><f>1+1</f><v>2</v></c></row></sheetData></worksheet>"#,
    );
    let (file, table) = load("school.xlsx", &bytes);
    assert_eq!(file.sheets, ["Schools"]);
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let receipt = imports::commit(
        profile.connection_mut(),
        "xlsx",
        &file,
        &table,
        &plan(),
        &Progress::default(),
    )
    .unwrap();
    assert_eq!((receipt.created, receipt.invalid), (1, 1));
    let errors =
        String::from_utf8(imports::error_report(profile.connection_mut(), "xlsx").unwrap())
            .unwrap();
    assert!(errors.contains("3,formula"));
}

#[test]
fn malformed_and_oversized_spreadsheets_are_rejected_or_classified_before_commit() {
    let rejected: &[&[u8]] = &[
        b"Email,School\r\none@example.test,\"Incomplete",
        b"Email,School\r\none@example.test,\"Quoted\"suffix\r\n",
        b"\xff\xfe\x41",
        b"Email,School\r\none@example.test,\0School\r\n",
    ];
    for bytes in rejected {
        let file = ImportFile::identify("schools.csv", bytes).unwrap();
        assert!(matches!(
            Table::load(&file, bytes, WorkbookOptions::default()),
            Err(DataError::MalformedFile)
        ));
    }
    for bytes in [
        "Field,".repeat(101),
        "Email,School\n".to_owned() + &"one@example.test,School\n".repeat(imports::MAX_ROWS + 1),
    ] {
        let file = ImportFile::identify("schools.csv", bytes.as_bytes()).unwrap();
        assert!(matches!(
            Table::load(&file, bytes.as_bytes(), WorkbookOptions::default()),
            Err(DataError::FileLimit)
        ));
    }
    let directory = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(directory.path()).unwrap();
    let csv = format!("Email,School\none@example.test,{}\n", "S".repeat(8_193));
    let (_, table) = load("schools.csv", csv.as_bytes());
    assert_eq!(
        imports::preview(profile.connection_mut(), &table, &plan())
            .unwrap()
            .ready,
        0
    );
    assert_eq!(
        imports::suggestions(&["Email".into(), "Email".into()]),
        ["", ""]
    );

    let workbook = xlsx(r#"<worksheet><dimension ref="A1:B2"/><sheetData/></worksheet>"#);
    for length in [0, 8, workbook.len() / 2, workbook.len() - 22] {
        assert!(ImportFile::identify("schools.xlsx", &workbook[..length]).is_err());
    }
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    archive
        .start_file(
            "xl/worksheets/sheet1.xml",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
    std::io::copy(
        &mut std::io::Read::take(std::io::repeat(b' '), 32 * 1024 * 1024 + 1),
        &mut archive,
    )
    .unwrap();
    let oversized = archive.finish().unwrap().into_inner();
    assert!(matches!(
        ImportFile::identify("schools.xlsx", &oversized),
        Err(DataError::FileLimit)
    ));
}

#[test]
fn bounds_malformed_xlsx_large_rectangles_and_formula_export() {
    assert!(matches!(
        ImportFile::identify("bad.xlsx", b"not a zip"),
        Err(DataError::MalformedFile)
    ));
    assert!(matches!(
        ImportFile::identify("bad.xlsm", b""),
        Err(DataError::UnsupportedFile)
    ));
    let over = vec![b'x'; imports::MAX_BYTES + 1];
    assert!(matches!(
        ImportFile::identify("large.csv", &over),
        Err(DataError::FileLimit)
    ));
    let worksheet = xlsx(r#"<worksheet><dimension ref="A1:XFD1048576"/><sheetData/></worksheet>"#);
    assert!(matches!(
        ImportFile::identify("large.xlsx", &worksheet),
        Err(DataError::FileLimit)
    ));
    for value in ["=1+2", "  @SUM(A1)", "\t+7", "\rtext", "＠1"] {
        assert!(imports::csv_safe(value).starts_with('\''));
    }
}

#[test]
fn fills_blanks_and_only_overwrites_selected_fields() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let (file, table) = load("schools.csv", b"Email,Company\noffice@example.test,First\n");
    assert_eq!(
        imports::commit(db, "initial", &file, &table, &plan(), &Progress::default())
            .unwrap()
            .created,
        1
    );
    let (file, table) = load(
        "schools.csv",
        b"Email,Company\nOffice@example.test,Second\n",
    );
    let mut options = plan();
    options.existing = Existing::FillMissing;
    assert_eq!(
        imports::commit(db, "fill", &file, &table, &options, &Progress::default())
            .unwrap()
            .duplicates,
        1
    );
    options.existing = Existing::UpdateSelected;
    options.update_fields = vec!["organization".into()];
    assert_eq!(
        imports::commit(db, "update", &file, &table, &options, &Progress::default())
            .unwrap()
            .updated,
        1
    );
    let row = db
        .query_row("SELECT email,organization FROM contacts", [], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap();
    assert_eq!(row, ("office@example.test".into(), "Second".into()));
}

fn dataset(count: usize) -> Vec<u8> {
    let mut data = String::from("Email,Organization\n");
    for i in 0..count {
        use std::fmt::Write;
        writeln!(data, "school{i:05}@example.test,School {i:05}").unwrap();
    }
    data.into_bytes()
}

#[test]
fn cancellation_and_failed_assignment_roll_back_contacts_and_new_list() {
    let bytes = dataset(10_000);
    let (file, table) = load("schools.csv", &bytes);
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let mut options = plan();
    options.new_list = Some("Rollback School List".into());
    let progress = Progress::default();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while progress.processed.load(Ordering::Relaxed) < 3 && Instant::now() < deadline {
                std::thread::yield_now();
            }
            progress.cancelled.store(true, Ordering::Relaxed);
        });
        assert!(matches!(
            imports::commit(db, "cancelled", &file, &table, &options, &progress),
            Err(DataError::Cancelled)
        ));
    });
    options.tag_ids.push(i64::MAX);
    assert!(
        imports::commit(
            db,
            "invalid-tag",
            &file,
            &table,
            &options,
            &Progress::default()
        )
        .is_err()
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM contacts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(contacts::catalog(db).unwrap().lists.is_empty());
    assert!(imports::receipt(db, "cancelled").unwrap().is_none());
}

#[test]
#[ignore = "explicit benchmark on reference hardware"]
fn benchmark_import() {
    let count = std::env::var("PIGEON_BENCH_ROWS")
        .unwrap_or_else(|_| "100".into())
        .parse()
        .unwrap();
    let bytes = dataset(count);
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let mut timer = Instant::now();
    let (file, table) = load("school-benchmark.csv", &bytes);
    let parse_ms = timer.elapsed().as_secs_f64() * 1000.;
    timer = Instant::now();
    let options = plan();
    assert_eq!(imports::preview(db, &table, &options).unwrap().ready, count);
    let preview_ms = timer.elapsed().as_secs_f64() * 1000.;
    timer = Instant::now();
    assert_eq!(
        imports::commit(
            db,
            "benchmark",
            &file,
            &table,
            &options,
            &Progress::default()
        )
        .unwrap()
        .created as usize,
        count
    );
    let commit_ms = timer.elapsed().as_secs_f64() * 1000.;
    let query = |search: &str, offset: u32| {
        let start = Instant::now();
        let result = contacts::contact_list(
            db,
            contacts::ContactQuery {
                search: search.into(),
                offset,
                limit: 50,
                list_id: None,
                tag_id: None,
                suppressed: None,
                sort: contacts::Sort::Email,
                descending: false,
            },
        )
        .unwrap();
        assert!(!result.rows.is_empty());
        start.elapsed().as_secs_f64() * 1000.
    };
    let median = |search: &str, offset: u32| {
        let mut measurements = (0..7).map(|_| query(search, offset)).collect::<Vec<_>>();
        measurements.sort_by(f64::total_cmp);
        measurements[3]
    };
    println!(
        "rows={count} parse_ms={parse_ms:.2} preview_ms={preview_ms:.2} commit_ms={commit_ms:.2} search_p50_ms={:.2} page_p50_ms={:.2}",
        median("school000", 0),
        median("", (count / 2) as u32)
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
        // SAFETY: Pass a live writable structure and the current process pseudo-handle.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
        assert_ne!(ok, 0);
        println!(
            "rows={count} peak_working_set_mib={:.2}",
            counters.PeakWorkingSetSize as f64 / (1024.0 * 1024.0)
        );
    }
}
