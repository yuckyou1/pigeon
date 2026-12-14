use pigeon_core::{
    accounts::{
        self, AccountInput, CredentialStore, Endpoint, NativeCredentials, Protocol, Security,
    },
    contacts::{DataError, DataResult},
    storage::Profile,
};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use zeroize::Zeroizing;

const SMTP_FIXTURE: &str = "synthetic-outgoing-value-for-vault-test";
const IMAP_FIXTURE: &str = "synthetic-incoming-value-for-vault-test";

#[derive(Default)]
struct MemoryVault {
    values: Mutex<HashMap<String, String>>,
    offline: AtomicBool,
    block_delete: AtomicBool,
}
impl CredentialStore for MemoryVault {
    fn put(&self, slot: &str, password: &str) -> DataResult<()> {
        if self.offline.load(Ordering::Relaxed) {
            return Err(DataError::CredentialUnavailable);
        }
        self.values
            .lock()
            .unwrap()
            .insert(slot.into(), password.into());
        Ok(())
    }
    fn get(&self, slot: &str) -> DataResult<Option<Zeroizing<String>>> {
        if self.offline.load(Ordering::Relaxed) {
            return Err(DataError::CredentialUnavailable);
        }
        Ok(self
            .values
            .lock()
            .unwrap()
            .get(slot)
            .cloned()
            .map(Zeroizing::new))
    }
    fn remove(&self, slot: &str) -> DataResult<()> {
        if self.offline.load(Ordering::Relaxed) || self.block_delete.load(Ordering::Relaxed) {
            return Err(DataError::CredentialUnavailable);
        }
        self.values.lock().unwrap().remove(slot);
        Ok(())
    }
}

fn account() -> AccountInput {
    AccountInput {
        id: None,
        revision: None,
        display_name: "Synthetic school mailbox".into(),
        sender_email: "office@example.test".into(),
        sender_name: "School office".into(),
        reply_to: "replies@example.test".into(),
        preset: "custom".into(),
        smtp: Endpoint {
            host: "smtp.example.test".into(),
            port: 465,
            security: Security::Tls,
            username: "outbound@example.test".into(),
        },
        imap: Endpoint {
            host: "imap.example.test".into(),
            port: 993,
            security: Security::Tls,
            username: "inbound@example.test".into(),
        },
        smtp_password: Some(Zeroizing::new(SMTP_FIXTURE.into())),
        imap_password: Some(Zeroizing::new(IMAP_FIXTURE.into())),
    }
}

#[test]
fn account_metadata_credential_replacement_and_revocation_keep_secrets_outside_sqlite() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let vault = MemoryVault::default();
    let db = profile.connection_mut();
    let id = accounts::save(db, &vault, account()).unwrap();
    let first = accounts::accounts_list(db).unwrap().accounts.remove(0);
    assert!(first.default_sender && first.smtp.has_credential && first.imap.has_credential);
    assert_eq!(first.smtp.health, "configured");
    let mut edit = account();
    edit.id = Some(id);
    edit.revision = Some(first.revision);
    edit.smtp_password = Some(Zeroizing::new("synthetic-replacement".into()));
    edit.imap_password = None;
    accounts::save(db, &vault, edit).unwrap();
    let keys = vault.values.lock().unwrap();
    assert!(
        keys.values().any(|value| value == "synthetic-replacement")
            && keys.values().any(|value| value == IMAP_FIXTURE)
    );
    assert!(!keys.values().any(|value| value == SMTP_FIXTURE));
    drop(keys);
    let view = accounts::accounts_list(db).unwrap();
    let wire = serde_json::to_string(&view).unwrap();
    for secret in [
        SMTP_FIXTURE,
        IMAP_FIXTURE,
        "synthetic-replacement",
        "credential_slot",
    ] {
        assert!(!wire.contains(secret));
    }
    let revision = view.accounts[0].revision;
    assert_eq!(
        accounts::remove(db, &vault, id, revision, false),
        Err(DataError::InvalidInput)
    );
    assert_eq!(accounts::remove(db, &vault, id, revision, true), Ok(0));
    assert!(vault.values.lock().unwrap().is_empty());
    for name in ["workspace.sqlite3", "workspace.sqlite3-wal"] {
        let path = root.path().join(name);
        if path.exists() {
            let bytes = std::fs::read(path).unwrap();
            let database = String::from_utf8_lossy(&bytes);
            assert!(
                !database.contains(SMTP_FIXTURE)
                    && !database.contains(IMAP_FIXTURE)
                    && !database.contains("synthetic-replacement")
            );
        }
    }
}

#[test]
fn isolated_endpoints_and_stale_test_results() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let vault = MemoryVault::default();
    let id = accounts::save(db, &vault, account()).unwrap();
    let lookup = accounts::verification(db, &vault, id, Protocol::Smtp).unwrap();
    assert!(
        lookup
            .password
            .as_ref()
            .is_ok_and(|value| value.as_str() == SMTP_FIXTURE)
    );
    let saved = accounts::record_test(
        db,
        id,
        Protocol::Smtp,
        lookup.revision,
        Ok(vec!["AUTH".into()]),
    )
    .unwrap();
    assert_eq!(saved.health, "verified");
    assert!(saved.last_verified_at_ms.is_some());
    let failed = accounts::record_test(
        db,
        id,
        Protocol::Imap,
        lookup.revision,
        Err(DataError::Authentication),
    )
    .unwrap();
    assert_eq!(failed.health, "failed");
    assert_eq!(failed.failure.as_deref(), Some("authentication"));

    let mut edit = account();
    edit.id = Some(id);
    edit.revision = Some(lookup.revision);
    edit.smtp.host = "new.example.test".into();
    edit.smtp_password = None;
    edit.imap_password = None;
    accounts::save(db, &vault, edit).unwrap();
    let current = accounts::accounts_list(db).unwrap().accounts.remove(0);
    assert!(!current.smtp.has_credential && current.imap.has_credential);
    assert_eq!(current.smtp.health, "configured");
    assert!(current.smtp.last_verified_at_ms.is_none());
    assert!(matches!(
        accounts::record_test(db, id, Protocol::Smtp, lookup.revision, Ok(vec![])),
        Err(DataError::Conflict)
    ));
}

#[test]
fn unavailable_vault_recovery_and_default_sender() {
    let root = tempfile::tempdir().unwrap();
    let mut profile = Profile::open(root.path()).unwrap();
    let db = profile.connection_mut();
    let vault = MemoryVault::default();
    vault.offline.store(true, Ordering::Relaxed);
    assert_eq!(
        accounts::save(db, &vault, account()),
        Err(DataError::CredentialUnavailable)
    );
    let empty = accounts::accounts_list(db).unwrap();
    assert!(empty.accounts.is_empty() && empty.cleanup_pending > 0);
    vault.offline.store(false, Ordering::Relaxed);
    assert_eq!(accounts::cleanup(db, &vault), Ok(0));
    let first = accounts::save(db, &vault, account()).unwrap();
    let second = accounts::save(db, &vault, account()).unwrap();
    accounts::set_default(db, second).unwrap();
    let view = accounts::accounts_list(db).unwrap();
    assert_eq!(view.accounts[0].id, second);
    let rev = view.accounts[0].revision;
    vault.block_delete.store(true, Ordering::Relaxed);
    assert_eq!(accounts::remove(db, &vault, second, rev, true), Ok(2));
    assert_eq!(accounts::accounts_list(db).unwrap().accounts[0].id, first);
    vault.block_delete.store(false, Ordering::Relaxed);
    assert_eq!(accounts::cleanup(db, &vault), Ok(0));
    assert_eq!(vault.values.lock().unwrap().len(), 2);
}

#[test]
#[cfg(windows)]
fn windows_generic_credential_round_trip_and_delete() {
    let vault = NativeCredentials;
    let slot = uuid::Uuid::new_v4().to_string();
    struct Cleanup<'a>(&'a str);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = NativeCredentials.remove(self.0);
        }
    }
    let _cleanup = Cleanup(&slot);
    vault.put(&slot, SMTP_FIXTURE).unwrap();
    assert!(
        vault
            .get(&slot)
            .unwrap()
            .is_some_and(|value| value.as_str() == SMTP_FIXTURE)
    );
    vault.put(&slot, IMAP_FIXTURE).unwrap();
    assert!(
        vault
            .get(&slot)
            .unwrap()
            .is_some_and(|value| value.as_str() == IMAP_FIXTURE)
    );
    vault.remove(&slot).unwrap();
    assert!(vault.get(&slot).unwrap().is_none());
}
