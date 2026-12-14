use std::{
    env, fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use pigeon_core::storage::{Profile, StorageError, Theme};
use rusqlite::Connection;

fn open_db(root: &Path) -> Connection {
    Connection::open(root.join("workspace.sqlite3")).unwrap()
}

#[test]
fn cold_start_and_reopen_preserve_applied_migrations_and_the_preference() {
    let root = tempfile::tempdir().unwrap();
    let profile = Profile::open(root.path()).unwrap();
    let schema_version = profile.schema_version();
    assert!(schema_version >= 1);
    assert_eq!(profile.theme(), Ok(Theme::System));
    profile.set_theme(Theme::Dark).unwrap();
    drop(profile);

    let reopened = Profile::open(root.path()).unwrap();
    assert_eq!(reopened.theme(), Ok(Theme::Dark));
    let db = open_db(root.path());
    let count: i64 = db
        .query_row("SELECT count(*) FROM schema_migrations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, schema_version);
}

#[test]
fn concurrent_profile_owner_cannot_open_a_writer() {
    let root = tempfile::tempdir().unwrap();
    let first = Profile::open(root.path()).unwrap();
    assert!(matches!(
        Profile::open(root.path()),
        Err(StorageError::ProfileInUse)
    ));
    assert_eq!(first.set_theme(Theme::Light), Ok(Theme::Light));
    drop(first);
    assert_eq!(
        Profile::open(root.path()).unwrap().theme(),
        Ok(Theme::Light)
    );
}

#[test]
fn corrupt_database_remains_untouched() {
    let root = tempfile::tempdir().unwrap();
    let corrupt = root.path().join("workspace.sqlite3");
    let original = b"This is an intentionally invalid database fixture.";
    fs::write(&corrupt, original).unwrap();
    assert!(matches!(
        Profile::open(root.path()),
        Err(StorageError::DatabaseCorrupt)
    ));
    assert_eq!(fs::read(corrupt).unwrap(), original);
}

#[test]
fn future_schema_is_preserved_for_newer_application() {
    let root = tempfile::tempdir().unwrap();
    drop(Profile::open(root.path()).unwrap());
    let db = open_db(root.path());
    db.execute(
        "INSERT INTO schema_migrations VALUES (99,'later','synthetic',0)",
        [],
    )
    .unwrap();
    assert!(matches!(
        Profile::open(root.path()),
        Err(StorageError::FutureSchema)
    ));
    let version: i64 = db
        .query_row("SELECT max(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(version, 99);
}

#[test]
fn mismatched_checksum_requires_recovery() {
    let root = tempfile::tempdir().unwrap();
    drop(Profile::open(root.path()).unwrap());
    let db = open_db(root.path());
    db.execute("UPDATE schema_migrations SET checksum='changed'", [])
        .unwrap();
    assert!(matches!(
        Profile::open(root.path()),
        Err(StorageError::SchemaMismatch)
    ));
    let checksum: String = db
        .query_row("SELECT checksum FROM schema_migrations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(checksum, "changed");
}

#[test]
fn unavailable_profile_does_not_fall_back_to_another_directory() {
    let root = tempfile::tempdir().unwrap();
    let regular_file = root.path().join("file-instead-of-directory");
    fs::write(&regular_file, b"keep this").unwrap();
    assert!(matches!(
        Profile::open(&regular_file),
        Err(StorageError::StorageUnavailable)
    ));
    assert_eq!(fs::read(&regular_file).unwrap(), b"keep this");
}

#[test]
fn abrupt_process_exit_releases_lock_and_preserves_committed_theme() {
    const CHILD_PROFILE: &str = "PIGEON_SQLITE_TEST_CHILD_PROFILE";
    if let Some(root) = env::var_os(CHILD_PROFILE) {
        let root = Path::new(&root);
        let profile = Profile::open(root).unwrap();
        profile.set_theme(Theme::Dark).unwrap();
        fs::write(root.join("child-ready"), []).unwrap();
        // Keep the connection alive until the parent terminates the test process.
        thread::sleep(Duration::from_secs(30));
        drop(profile);
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let mut child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "abrupt_process_exit_releases_lock_and_preserves_committed_theme",
        ])
        .env(CHILD_PROFILE, root.path())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let marker = root.path().join("child-ready");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !marker.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(30));
    }
    let locked =
        marker.exists() && matches!(Profile::open(root.path()), Err(StorageError::ProfileInUse));
    let termination = child.kill();
    let _ = child.wait();
    assert!(
        locked,
        "the child did not obtain sole ownership of the profile"
    );
    termination.unwrap();
    assert_eq!(Profile::open(root.path()).unwrap().theme(), Ok(Theme::Dark));
}
