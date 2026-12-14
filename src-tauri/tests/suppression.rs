use pigeon_core::{
    contacts::{self, ContactInput, DataError, Fields},
    imports::{self, Existing, ImportFile, Plan, Progress, Table, WorkbookOptions},
    storage::Profile,
    suppression,
};

fn contact(email: &str) -> ContactInput {
    ContactInput {
        id: None,
        revision: None,
        email: email.into(),
        fields: Fields::default(),
        values: vec![],
    }
}

#[test]
fn global_suppression_survives_edit_delete_and_reimport() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let original = contacts::contact_save(db, contact("leave@example.test")).unwrap();
    assert!(suppression::add(db, "LEAVE@example.test", "Requested opt-out").unwrap());
    let mut changed = contact("leave-new@example.test");
    changed.id = Some(original.row.id);
    changed.revision = Some(original.row.revision);
    let edited = contacts::contact_save(db, changed).unwrap();
    assert!(edited.row.suppressed);
    contacts::contact_delete(db, edited.row.id, edited.row.revision).unwrap();
    drop(profile);
    let mut reopened = Profile::open(root.path()).unwrap();
    let db = reopened.connection_mut();
    let bytes = b"email\nleave@example.test\nLEAVE-NEW@example.test\n";
    let file = ImportFile::identify("suppressed.csv", bytes).unwrap();
    let table = Table::load(&file, bytes, WorkbookOptions::default()).unwrap();
    let plan = Plan {
        mapping: vec!["email".into()],
        existing: Existing::Skip,
        update_fields: vec![],
        list_id: None,
        new_list: None,
        tag_ids: vec![],
    };
    let receipt = imports::commit(
        db,
        "suppression-test",
        &file,
        &table,
        &plan,
        &Progress::default(),
    )
    .unwrap();
    assert_eq!((receipt.created, receipt.suppressed), (0, 2));
    assert_eq!(
        suppression::remove(db, "leave@example.test", false),
        Err(DataError::InvalidInput)
    );
    assert!(contacts::is_suppressed(db, "leave@example.test").unwrap());
    suppression::remove(db, "leave@example.test", true).unwrap();
    assert!(
        !contacts::is_suppressed(db, "leave@example.test").unwrap()
            && contacts::is_suppressed(db, "leave-new@example.test").unwrap()
    );
}

#[test]
fn suppression_csv_export_neutralizes_formula_and_preserves_sources() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let file = suppression::parse_csv(
        b"email,reason\n+test@example.test,=1+1\nnot-email,invalid\n+TEST@example.test,duplicate\n",
    )
    .unwrap();
    let summary = suppression::import(db, file).unwrap();
    assert_eq!(
        (summary.added, summary.duplicates, summary.invalid),
        (1, 1, 1)
    );
    let page = suppression::list(
        db,
        suppression::Query {
            search: "TEST".into(),
            source: Some("import".into()),
            offset: 0,
            limit: 25,
        },
    )
    .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].reason, "=1+1");
    let export = String::from_utf8(suppression::export(db).unwrap()).unwrap();
    assert!(export.contains("'+test@example.test,'=1+1,import"));
}
