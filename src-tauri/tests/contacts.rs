use pigeon_core::{contacts::*, storage::Profile};
use rusqlite::Connection;

fn input(email: &str, name: &str) -> ContactInput {
    ContactInput {
        id: None,
        revision: None,
        email: email.into(),
        fields: Fields {
            first_name: name.into(),
            ..Default::default()
        },
        values: vec![],
    }
}

fn label(db: &Connection, kind: CatalogKind, label: &str, field_type: Option<&str>) -> i64 {
    catalog_save(
        db,
        CatalogInput {
            kind,
            id: None,
            label: label.into(),
            field_type: field_type.map(str::to_owned),
        },
    )
    .unwrap()
}

fn query(search: &str) -> ContactQuery {
    ContactQuery {
        search: search.into(),
        offset: 0,
        limit: 50,
        list_id: None,
        tag_id: None,
        suppressed: None,
        sort: Sort::Name,
        descending: false,
    }
}

#[test]
fn original_address_and_deterministic_comparison_key() {
    assert_eq!(
        email_key(" Casey+School.Name@BÜCHER.example ").unwrap(),
        "casey+school.name@xn--bcher-kva.example"
    );
    for bad in [
        "x..y@example.test",
        "A <x@example.test>",
        "x@y",
        "ñ@example.test",
        "x@example.test\r\nx@example.test",
    ] {
        assert_eq!(email_key(bad), Err(DataError::InvalidEmail));
    }
    assert_ne!(
        email_key("sam.lee+school@example.test"),
        email_key("samlee@example.test")
    );
}

#[test]
fn creates_updates_deletes_and_updates_search_index() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let initial = contact_save(db, input("School+office@Example.test", "काठमाडौँ")).unwrap();
    assert_eq!(initial.row.email, "School+office@Example.test");
    assert!(matches!(
        contact_save(db, input("school+office@example.test", "Duplicate")),
        Err(DataError::Conflict)
    ));
    assert_eq!(contact_list(db, query("काठ")).unwrap().total, 1);
    let mut update = input("School+office@Example.test", "Janaki");
    update.id = Some(initial.row.id);
    update.revision = Some(initial.row.revision);
    let edited = contact_save(db, update).unwrap();
    assert!(edited.row.revision > initial.row.revision);
    assert_eq!(contact_list(db, query("काठ")).unwrap().total, 0);
    assert_eq!(contact_list(db, query("jan")).unwrap().total, 1);
    assert_eq!(
        contact_delete(db, initial.row.id, initial.row.revision),
        Err(DataError::Conflict)
    );
    contact_delete(db, edited.row.id, edited.row.revision).unwrap();
    assert!(matches!(
        contact_detail(db, edited.row.id),
        Err(DataError::NotFound)
    ));
    assert_eq!(contact_list(db, query("jan")).unwrap().total, 0);
}

#[test]
fn list_tag_and_custom_values_persist_with_stable_field_key() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let list = label(db, CatalogKind::List, "Schools — Kathmandu", None);
    let tag = label(db, CatalogKind::Tag, "School", None);
    let field = label(db, CatalogKind::Field, "Pupils", Some("number"));
    let stable = catalog(db).unwrap().fields.remove(0).field_key;
    catalog_save(
        db,
        CatalogInput {
            kind: CatalogKind::Field,
            id: Some(field),
            label: "Pupil count".into(),
            field_type: None,
        },
    )
    .unwrap();
    assert_eq!(catalog(db).unwrap().fields.remove(0).field_key, stable);
    let mut school = input("school@example.test", "Himal");
    school.values.push(CustomValue {
        field_id: field,
        value: "340".into(),
    });
    let school = contact_save(db, school).unwrap();
    contacts_assign(db, vec![school.row.id], Some(list), vec![tag]).unwrap();
    assert_eq!(catalog(db).unwrap().lists[0].count, 1);
    drop(profile);
    let mut reopened = Profile::open(root.path()).unwrap();
    let db = reopened.connection_mut();
    let detail = contact_detail(db, school.row.id).unwrap();
    assert_eq!(detail.list_ids, [list]);
    assert_eq!(detail.tag_ids, [tag]);
    assert_eq!(detail.values[0].value, "340");
    assert_eq!(detail.events.len(), 3);
    catalog_delete(db, CatalogKind::List, list).unwrap();
    assert!(
        contact_detail(db, school.row.id)
            .unwrap()
            .list_ids
            .is_empty()
    );
}

#[test]
fn indexed_search_filters_pages_and_sorts() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let list = label(db, CatalogKind::List, "Schools", None);
    for n in 0..11 {
        let row = contact_save(
            db,
            input(&format!("school{n:02}@example.test"), "Himal Academy"),
        )
        .unwrap();
        if n >= 3 {
            contacts_assign(db, vec![row.row.id], Some(list), vec![]).unwrap();
        }
    }
    let mut filters = query("him");
    filters.list_id = Some(list);
    filters.limit = 3;
    filters.offset = 3;
    filters.sort = Sort::Email;
    let result = contact_list(db, filters).unwrap();
    assert_eq!(result.total, 8);
    assert_eq!(result.rows[0].email, "school06@example.test");
}

#[test]
fn failed_value_and_bulk_assignment_roll_back() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let list = label(db, CatalogKind::List, "Schools", None);
    let flag = label(db, CatalogKind::Field, "Enrolled", Some("boolean"));
    let mut invalid = input("rollback@example.test", "Broken");
    invalid.values.push(CustomValue {
        field_id: flag,
        value: "maybe".into(),
    });
    assert!(matches!(
        contact_save(db, invalid),
        Err(DataError::InvalidField)
    ));
    assert_eq!(contact_list(db, query("")).unwrap().total, 0);
    let row = contact_save(db, input("valid@example.test", "Valid")).unwrap();
    assert!(contacts_assign(db, vec![row.row.id, i64::MAX], Some(list), vec![]).is_err());
    assert!(contact_detail(db, row.row.id).unwrap().list_ids.is_empty());
}

#[test]
fn typed_fields_validate_dates_numbers_and_safe_urls() {
    assert_eq!(typed_value("boolean", " YES ").unwrap(), "true");
    assert!(typed_value("date", "2024-02-29").is_ok());
    assert!(typed_value("date", "2026-02-29").is_err());
    assert!(typed_value("number", "NaN").is_err());
    assert!(typed_value("url", "javascript:alert(1)").is_err());
    assert!(typed_value("url", "https://example.test").is_ok());
}
