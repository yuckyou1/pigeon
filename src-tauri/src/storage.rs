use std::{
    fmt::Write,
    fs::{self, File, OpenOptions, TryLockError},
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, ErrorCode, TransactionBehavior, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

const MINIMUM_WAL_SQLITE: i32 = 3_051_003;
const DATABASE_NAME: &str = "workspace.sqlite3";
const BOOTSTRAP: Migration = Migration {
    version: 1,
    name: "workspace",
    sql: include_str!("../migrations/0001_workspace.sql"),
};
const MIGRATIONS: &[Migration] = &[
    BOOTSTRAP,
    Migration {
        version: 2,
        name: "contacts",
        sql: include_str!("../migrations/0002_contacts.sql"),
    },
    Migration {
        version: 3,
        name: "email_accounts",
        sql: include_str!("../migrations/0003_email_accounts.sql"),
    },
    Migration {
        version: 4,
        name: "template_studio",
        sql: include_str!("../migrations/0004_template_studio.sql"),
    },
    Migration {
        version: 5,
        name: "campaign_preparation",
        sql: include_str!("../migrations/0005_campaign_preparation.sql"),
    },
    Migration {
        version: 6,
        name: "delivery",
        sql: include_str!("../migrations/0006_delivery.sql"),
    },
    Migration {
        version: 7,
        name: "inbox",
        sql: include_str!("../migrations/0007_inbox.sql"),
    },
    Migration {
        version: 8,
        name: "sequences",
        sql: include_str!("../migrations/0008_sequences.sql"),
    },
    Migration {
        version: 9,
        name: "operations",
        sql: include_str!("../migrations/0009_operations.sql"),
    },
    Migration {
        version: 10,
        name: "signature_studio",
        sql: include_str!("../migrations/0010_signature_studio.sql"),
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageError {
    ProfileInUse,
    StorageUnavailable,
    StorageBusy,
    DatabaseCorrupt,
    FutureSchema,
    SchemaMismatch,
    MigrationFailed,
    StorageFailure,
}

impl From<rusqlite::Error> for StorageError {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::StorageBusy,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Self::DatabaseCorrupt,
            Some(ErrorCode::CannotOpen | ErrorCode::ReadOnly | ErrorCode::DiskFull) => {
                Self::StorageUnavailable
            }
            _ => Self::StorageFailure,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

pub struct Profile {
    connection: Connection,
    schema_version: i64,
    root: PathBuf,
    // Drop the connection before releasing ownership of the profile.
    _lock: File,
}

impl Profile {
    pub fn open(root: &Path) -> Result<Self, StorageError> {
        Self::open_with_migrations(root, MIGRATIONS)
    }

    fn open_with_migrations(root: &Path, migrations: &[Migration]) -> Result<Self, StorageError> {
        if rusqlite::version_number() < MINIMUM_WAL_SQLITE {
            return Err(StorageError::StorageUnavailable);
        }
        fs::create_dir_all(root).map_err(|_| StorageError::StorageUnavailable)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("workspace.lock"))
            .map_err(|_| StorageError::StorageUnavailable)?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => StorageError::ProfileInUse,
            TryLockError::Error(_) => StorageError::StorageUnavailable,
        })?;

        let mut connection = Connection::open(root.join(DATABASE_NAME))?;
        connection.busy_timeout(Duration::from_millis(800))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        let check: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        if check != "ok" {
            return Err(StorageError::DatabaseCorrupt);
        }

        let schema_version = migrate(&mut connection, migrations)?;
        let mode: String =
            connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        if mode != "wal" {
            return Err(StorageError::StorageUnavailable);
        }
        Ok(Self {
            connection,
            schema_version,
            root: root.to_owned(),
            _lock: lock,
        })
    }

    pub fn schema_version(&self) -> i64 {
        self.schema_version
    }

    pub fn data_directory(&self) -> &Path {
        &self.root
    }

    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }

    pub fn theme(&self) -> Result<Theme, StorageError> {
        read_theme(&self.connection)
    }

    pub fn set_theme(&self, theme: Theme) -> Result<Theme, StorageError> {
        let rows = self.connection.execute(
            "UPDATE workspace_preferences
             SET theme = ?1, updated_at_ms = CAST(unixepoch('subsec') * 1000 AS INTEGER)
             WHERE id = 1",
            [theme.name()],
        )?;
        if rows != 1 {
            return Err(StorageError::SchemaMismatch);
        }
        Ok(theme)
    }
}

fn read_theme(connection: &Connection) -> Result<Theme, StorageError> {
    let theme: String = connection
        .query_row(
            "SELECT theme FROM workspace_preferences WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .map_err(|error| match StorageError::from(error) {
            StorageError::StorageFailure => StorageError::SchemaMismatch,
            known => known,
        })?;
    Theme::parse(&theme).ok_or(StorageError::SchemaMismatch)
}

#[derive(Clone, Copy)]
struct Migration {
    version: i64,
    name: &'static str,
    sql: &'static str,
}

impl Migration {
    fn checksum(self) -> String {
        // Treat Git's Windows newline conversion and canonical LF as the same migration.
        let source = self.sql.replace("\r\n", "\n");
        digest_hex(&Sha256::digest(source.as_bytes()))
    }
}

pub(crate) fn digest_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(hex, "{byte:02x}").expect("writing to a String is infallible");
    }
    hex
}

fn migrate(connection: &mut Connection, migrations: &[Migration]) -> Result<i64, StorageError> {
    let last_version = migrations
        .last()
        .ok_or(StorageError::SchemaMismatch)?
        .version;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let has_history: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'schema_migrations')",
        [],
        |row| row.get(0),
    )?;

    let applied = if has_history {
        let mut statement = transaction
            .prepare("SELECT version, name, checksum FROM schema_migrations ORDER BY version")
            .map_err(|_| StorageError::SchemaMismatch)?;
        let records = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| StorageError::SchemaMismatch)?;
        if records.last().is_some_and(|record| record.0 > last_version) {
            return Err(StorageError::FutureSchema);
        }
        if records.is_empty() || records.len() > migrations.len() {
            return Err(StorageError::SchemaMismatch);
        }
        for ((version, name, checksum), expected) in records.iter().zip(migrations) {
            if *version != expected.version
                || name != expected.name
                || *checksum != expected.checksum()
            {
                return Err(StorageError::SchemaMismatch);
            }
        }
        records.len()
    } else {
        let empty: bool = transaction.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*')",
            [],
            |row| row.get(0),
        )?;
        if !empty {
            return Err(StorageError::SchemaMismatch);
        }
        0
    };

    for migration in &migrations[applied..] {
        transaction
            .execute_batch(migration.sql)
            .map_err(|_| StorageError::MigrationFailed)?;
        transaction
            .execute(
                "INSERT INTO schema_migrations (version, name, checksum, applied_at_ms)
                 VALUES (?1, ?2, ?3, CAST(unixepoch('subsec') * 1000 AS INTEGER))",
                params![migration.version, migration.name, migration.checksum()],
            )
            .map_err(|_| StorageError::MigrationFailed)?;
    }
    read_theme(&transaction)?;
    transaction.commit()?;
    Ok(last_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_checksum_is_stable_across_git_line_endings() {
        let lf = Migration {
            sql: "SELECT 1;\n",
            ..BOOTSTRAP
        };
        let crlf = Migration {
            sql: "SELECT 1;\r\n",
            ..BOOTSTRAP
        };
        assert_eq!(lf.checksum(), crlf.checksum());
        assert_ne!(lf.checksum(), BOOTSTRAP.checksum());
    }

    #[test]
    fn upgrades_a_phase_one_profile_without_resetting_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = Profile::open_with_migrations(dir.path(), &[BOOTSTRAP]).unwrap();
        legacy.set_theme(Theme::Dark).unwrap();
        drop(legacy);
        let mut current = Profile::open(dir.path()).unwrap();
        assert!(current.schema_version() >= 2);
        assert_eq!(current.theme(), Ok(Theme::Dark));
        let contacts: u32 = current
            .connection_mut()
            .query_row("SELECT count(*) FROM contacts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(contacts, 0);
    }

    #[test]
    fn upgrades_release_schema_nine_with_existing_signature_and_template() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = Profile::open_with_migrations(dir.path(), &MIGRATIONS[..9]).unwrap();
        legacy.set_theme(Theme::Dark).unwrap();
        let body = r#"{"rich":{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Existing signature"}]}]},"plain":null}"#;
        let source = format!(r#"{{"subject":"Existing template","body":{body},"fallbacks":{{}}}}"#);
        legacy.connection.execute_batch("INSERT INTO email_accounts(id,display_name,sender_email,sender_name,reply_to,preset)
            VALUES(1,'Fixture','sender@example.test','Fixture Sender','','custom');
            INSERT INTO email_endpoints(account_id,protocol,host,port,security,username,credential_slot)
            VALUES(1,'smtp','localhost',465,'tls','sender@example.test','synthetic-slot-reference');").unwrap();
        legacy.connection.execute("INSERT INTO signatures(id,account_id,name,body,is_default) VALUES(1,1,'Existing',?1,1)", [body]).unwrap();
        legacy.connection.execute("INSERT INTO templates(id,name,draft,signature_id,updated_at_ms) VALUES(1,'Existing',?1,1,1)", [&source]).unwrap();
        legacy.connection.execute("INSERT INTO template_versions(id,template_id,version,source,signature_id,renderer_version,created_at_ms,sealed)
            VALUES(1,1,1,?1,1,1,1,1)", [&source]).unwrap();
        drop(legacy);

        for _ in 0..2 {
            let current = Profile::open(dir.path()).unwrap();
            assert_eq!(current.schema_version(), 10);
            assert_eq!(current.theme(), Ok(Theme::Dark));
            let db = &current.connection;
            let signature = crate::templates::signature(db, 1).unwrap().unwrap();
            assert!(signature.is_default);
            assert_eq!(signature.body, serde_json::from_str(body).unwrap());
            let template = crate::templates::version(db, 1).unwrap();
            assert_eq!(template.signature_id, Some(1));
            assert!(!template.no_signature);
            assert_eq!(template.source.subject, "Existing template");
            assert_eq!(
                db.query_row(
                    "SELECT credential_slot FROM email_endpoints WHERE account_id=1",
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                "synthetic-slot-reference"
            );
            assert!(crate::signature_studio::brands(db).unwrap().is_empty());
        }
    }

    #[test]
    fn rollback_preserves_existing_preference_and_migration_history() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::open_with_migrations(dir.path(), &[BOOTSTRAP]).unwrap();
        profile.set_theme(Theme::Dark).unwrap();
        drop(profile);

        let failing = Migration {
            version: 2,
            name: "broken",
            sql: "UPDATE workspace_preferences SET theme='light';
                  CREATE TABLE migration_probe (id INTEGER PRIMARY KEY) STRICT;
                  SELECT * FROM missing_table;",
        };
        assert!(matches!(
            Profile::open_with_migrations(dir.path(), &[BOOTSTRAP, failing]),
            Err(StorageError::MigrationFailed)
        ));
        let recovered = Profile::open_with_migrations(dir.path(), &[BOOTSTRAP]).unwrap();
        assert_eq!(recovered.theme(), Ok(Theme::Dark));
        let connection = &recovered.connection;
        let count: i64 = connection
            .query_row("SELECT count(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        let probe: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='migration_probe')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        assert!(!probe);
    }

    #[test]
    fn initializes_each_connection_for_durable_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let profile = Profile::open(dir.path()).unwrap();
        let connection = &profile.connection;
        let wal: String = connection
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        let foreign_keys: bool = connection
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        let synchronous: i32 = connection
            .pragma_query_value(None, "synchronous", |row| row.get(0))
            .unwrap();
        assert_eq!(wal, "wal");
        assert!(foreign_keys);
        assert_eq!(synchronous, 2);
        assert!(rusqlite::version_number() >= MINIMUM_WAL_SQLITE);
    }
}
