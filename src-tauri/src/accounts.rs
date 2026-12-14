mod credentials;
pub use credentials::{CredentialStore, NativeCredentials};

use crate::contacts::{self, DataError, DataResult, NOW};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Smtp,
    Imap,
}
impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Self::Smtp => "smtp",
            Self::Imap => "imap",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    Tls,
    StartTls,
}
impl Security {
    fn name(self) -> &'static str {
        match self {
            Self::Tls => "tls",
            Self::StartTls => "start_tls",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountInput {
    pub id: Option<i64>,
    pub revision: Option<i64>,
    pub display_name: String,
    pub sender_email: String,
    pub sender_name: String,
    pub reply_to: String,
    pub preset: String,
    pub smtp: Endpoint,
    pub imap: Endpoint,
    pub smtp_password: Option<Zeroizing<String>>,
    pub imap_password: Option<Zeroizing<String>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointView {
    #[serde(flatten)]
    pub endpoint: Endpoint,
    pub has_credential: bool,
    pub health: String,
    pub last_verified_at_ms: Option<i64>,
    pub last_test_at_ms: Option<i64>,
    pub failure: Option<String>,
    pub capabilities: Vec<String>,
}

struct EndpointRecord {
    view: EndpointView,
    slot: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub id: i64,
    pub revision: i64,
    pub display_name: String,
    pub sender_email: String,
    pub sender_name: String,
    pub reply_to: String,
    pub preset: String,
    pub default_sender: bool,
    pub smtp: EndpointView,
    pub imap: EndpointView,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsView {
    pub accounts: Vec<AccountView>,
    pub cleanup_pending: u32,
}

pub fn accounts_list(db: &Connection) -> DataResult<AccountsView> {
    let mut query=db.prepare_cached("SELECT id,revision,display_name,sender_email,sender_name,reply_to,preset,default_sender FROM email_accounts ORDER BY default_sender DESC,display_name COLLATE NOCASE,id")?;
    let mut records = query.query([])?;
    let mut accounts = Vec::new();
    while let Some(row) = records.next()? {
        let id = row.get(0)?;
        accounts.push(AccountView {
            id,
            revision: row.get(1)?,
            display_name: row.get(2)?,
            sender_email: row.get(3)?,
            sender_name: row.get(4)?,
            reply_to: row.get(5)?,
            preset: row.get(6)?,
            default_sender: row.get(7)?,
            smtp: endpoint(db, id, Protocol::Smtp)?.view,
            imap: endpoint(db, id, Protocol::Imap)?.view,
        });
    }
    let cleanup_pending = db.query_row("SELECT count(*) FROM credential_cleanup", [], |row| {
        row.get(0)
    })?;
    Ok(AccountsView {
        accounts,
        cleanup_pending,
    })
}

fn endpoint(db: &Connection, id: i64, protocol: Protocol) -> DataResult<EndpointRecord> {
    Ok(db.prepare_cached("SELECT host,port,security,username,credential_slot,health,last_verified_at_ms,last_test_at_ms,failure,capabilities FROM email_endpoints WHERE account_id=?1 AND protocol=?2")?
        .query_row(params![id,protocol.name()],|row|{
            let security=if row.get::<_,String>(2)?=="tls" {Security::Tls}else{Security::StartTls};
            let slot:Option<String>=row.get(4)?;
            let capabilities:String=row.get(9)?;
            Ok(EndpointRecord{view:EndpointView{endpoint:Endpoint{host:row.get(0)?,port:row.get(1)?,security,username:row.get(3)?},
                has_credential:slot.is_some(),health:row.get(5)?,last_verified_at_ms:row.get(6)?,last_test_at_ms:row.get(7)?,
                failure:row.get(8)?,capabilities:capabilities.split_whitespace().map(str::to_owned).collect()},slot})
        })?)
}

pub(crate) fn smtp_configuration(db: &Connection, id: i64) -> DataResult<EndpointView> {
    Ok(endpoint(db, id, Protocol::Smtp)?.view)
}

fn line(value: &str, limit: usize) -> DataResult<String> {
    let value = contacts::clean(value, limit)?;
    if value.chars().any(char::is_control) {
        return Err(DataError::InvalidField);
    }
    Ok(value)
}
fn validate_endpoint(endpoint: &mut Endpoint) -> DataResult<()> {
    endpoint.host = line(&endpoint.host, 253)?;
    if endpoint.host.parse::<IpAddr>().is_err() {
        endpoint.host = idna::domain_to_ascii_strict(&endpoint.host)
            .map_err(|_| DataError::InvalidField)?
            .to_ascii_lowercase();
        if endpoint.host.split('.').any(|part| {
            part.is_empty()
                || part.len() > 63
                || part.starts_with('-')
                || part.ends_with('-')
                || !part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        }) {
            return Err(DataError::InvalidField);
        }
    }
    endpoint.username = line(&endpoint.username, 256)?;
    if endpoint.port == 0 || endpoint.username.is_empty() {
        return Err(DataError::InvalidField);
    }
    Ok(())
}
fn validate(input: &mut AccountInput) -> DataResult<()> {
    input.display_name = line(&input.display_name, 128)?;
    input.sender_name = line(&input.sender_name, 128)?;
    input.sender_email = line(&input.sender_email, 254)?;
    input.reply_to = line(&input.reply_to, 254)?;
    if input.display_name.is_empty()
        || !matches!(
            input.preset.as_str(),
            "gmail" | "outlook" | "zoho" | "cpanel" | "custom"
        )
    {
        return Err(DataError::InvalidField);
    }
    contacts::email_key(&input.sender_email)?;
    if !input.reply_to.is_empty() {
        contacts::email_key(&input.reply_to)?;
    }
    validate_endpoint(&mut input.smtp)?;
    validate_endpoint(&mut input.imap)?;
    for password in [&input.smtp_password, &input.imap_password]
        .into_iter()
        .flatten()
    {
        if password.is_empty() || password.len() > 1024 || password.chars().any(char::is_control) {
            return Err(DataError::InvalidField);
        }
    }
    Ok(())
}

fn queue_cleanup(db: &Connection, slot: &str) -> DataResult<()> {
    db.prepare_cached("INSERT INTO credential_cleanup(slot) VALUES(?1) ON CONFLICT DO NOTHING")?
        .execute([slot])?;
    Ok(())
}

pub fn cleanup(db: &Connection, store: &impl CredentialStore) -> DataResult<u32> {
    let slots = db
        .prepare_cached("SELECT slot FROM credential_cleanup ORDER BY slot LIMIT 200")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for slot in slots {
        // Never delete a live slot, even if the workspace database has inconsistent records.
        let live: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM email_endpoints WHERE credential_slot=?1)",
            [&slot],
            |row| row.get(0),
        )?;
        if !live && store.remove(&slot).is_ok() {
            db.prepare_cached("DELETE FROM credential_cleanup WHERE slot=?1")?
                .execute([&slot])?;
        }
    }
    Ok(
        db.query_row("SELECT count(*) FROM credential_cleanup", [], |row| {
            row.get(0)
        })?,
    )
}

struct SlotChange<'a> {
    prior: Option<String>,
    next: Option<String>,
    password: Option<&'a str>,
    changed: bool,
}
fn slot_change<'a>(
    prior: Option<EndpointRecord>,
    next: &Endpoint,
    password: Option<&'a Zeroizing<String>>,
) -> SlotChange<'a> {
    let same = prior
        .as_ref()
        .is_some_and(|prior| prior.view.endpoint == *next);
    let prior = prior.and_then(|prior| prior.slot);
    let slot = if password.is_some() {
        Some(Uuid::new_v4().to_string())
    } else if same {
        prior.clone()
    } else {
        None
    };
    SlotChange {
        prior,
        next: slot,
        password: password.map(|value| value.as_str()),
        changed: !same || password.is_some(),
    }
}

pub fn save(
    db: &mut Connection,
    store: &impl CredentialStore,
    mut input: AccountInput,
) -> DataResult<i64> {
    validate(&mut input)?;
    let history = match (input.id, input.revision) {
        (Some(id), Some(expected)) => {
            let revision: i64 = db.query_row(
                "SELECT revision FROM email_accounts WHERE id=?1",
                [id],
                |row| row.get(0),
            )?;
            if revision != expected {
                return Err(DataError::Conflict);
            }
            (
                Some(endpoint(db, id, Protocol::Smtp)?),
                Some(endpoint(db, id, Protocol::Imap)?),
            )
        }
        (None, None) => {
            let count: i64 =
                db.query_row("SELECT count(*) FROM email_accounts", [], |row| row.get(0))?;
            if count >= 100 {
                return Err(DataError::FileLimit);
            }
            (None, None)
        }
        _ => return Err(DataError::InvalidInput),
    };
    let smtp = slot_change(history.0, &input.smtp, input.smtp_password.as_ref());
    let imap = slot_change(history.1, &input.imap, input.imap_password.as_ref());
    let changes = [
        (Protocol::Smtp, &input.smtp, &smtp),
        (Protocol::Imap, &input.imap, &imap),
    ];
    // Journal provisional slots before touching the OS store. An interrupted save leaves a recoverable orphan.
    let stage = db.transaction()?;
    for (_, _, change) in &changes {
        if let (Some(slot), Some(_)) = (&change.next, change.password) {
            queue_cleanup(&stage, slot)?;
        }
    }
    stage.commit()?;
    let result = (|| {
        for (_, _, change) in &changes {
            if let (Some(slot), Some(password)) = (&change.next, change.password) {
                store.put(slot, password)?;
            }
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = if let Some(id) = input.id {
            if tx.execute("UPDATE email_accounts SET display_name=?1,sender_email=?2,sender_name=?3,reply_to=?4,preset=?5,revision=revision+1 WHERE id=?6 AND revision=?7",
                params![input.display_name,input.sender_email,input.sender_name,input.reply_to,input.preset,id,input.revision])?!=1 {return Err(DataError::Conflict);}
            id
        } else {
            tx.query_row("INSERT INTO email_accounts(display_name,sender_email,sender_name,reply_to,preset,default_sender)
                VALUES(?1,?2,?3,?4,?5,NOT EXISTS(SELECT 1 FROM email_accounts)) RETURNING id",
                params![input.display_name,input.sender_email,input.sender_name,input.reply_to,input.preset],|row|row.get(0))?
        };
        for (protocol, setting, change) in &changes {
            tx.execute("INSERT INTO email_endpoints(account_id,protocol,host,port,security,username,credential_slot)
                VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(account_id,protocol) DO UPDATE SET
                host=excluded.host,port=excluded.port,security=excluded.security,username=excluded.username,credential_slot=excluded.credential_slot,
                health=CASE WHEN ?8 THEN 'configured' ELSE health END,
                last_verified_at_ms=CASE WHEN ?8 THEN NULL ELSE last_verified_at_ms END,
                last_test_at_ms=CASE WHEN ?8 THEN NULL ELSE last_test_at_ms END,
                failure=CASE WHEN ?8 THEN NULL ELSE failure END,capabilities=CASE WHEN ?8 THEN '' ELSE capabilities END",
                params![id,protocol.name(),setting.host,setting.port,setting.security.name(),setting.username,change.next,change.changed])?;
            if let Some(slot) = &change.next {
                tx.execute("DELETE FROM credential_cleanup WHERE slot=?1", [slot])?;
            }
            if let Some(prior) = &change.prior
                && change.next.as_ref() != Some(prior)
            {
                queue_cleanup(&tx, prior)?;
            }
        }
        tx.commit()?;
        Ok(id)
    })();
    // A locked OS store leaves the cleanup journal intact. Metadata never refers to an unconfirmed write.
    let _ = cleanup(db, store);
    result
}

pub fn remove(
    db: &mut Connection,
    store: &impl CredentialStore,
    id: i64,
    revision: i64,
    confirmed: bool,
) -> DataResult<u32> {
    if !confirmed {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (smtp, imap) = (
        endpoint(&tx, id, Protocol::Smtp)?.slot,
        endpoint(&tx, id, Protocol::Imap)?.slot,
    );
    for slot in [smtp, imap].into_iter().flatten() {
        queue_cleanup(&tx, &slot)?;
    }
    if tx.execute(
        "DELETE FROM email_accounts WHERE id=?1 AND revision=?2",
        params![id, revision],
    )? != 1
    {
        return Err(DataError::Conflict);
    }
    tx.execute(
        "UPDATE email_accounts SET default_sender=1 WHERE id=(SELECT min(id) FROM email_accounts)
        AND NOT EXISTS(SELECT 1 FROM email_accounts WHERE default_sender=1)",
        [],
    )?;
    tx.commit()?;
    cleanup(db, store)
}

pub fn set_default(db: &mut Connection, id: i64) -> DataResult<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE email_accounts SET default_sender=0 WHERE default_sender=1",
        [],
    )?;
    if tx.execute(
        "UPDATE email_accounts SET default_sender=1 WHERE id=?1",
        [id],
    )? != 1
    {
        return Err(DataError::NotFound);
    }
    tx.commit()?;
    Ok(())
}

pub struct Verification {
    pub endpoint: Endpoint,
    pub password: DataResult<Zeroizing<String>>,
    pub revision: i64,
}
pub fn verification(
    db: &Connection,
    store: &impl CredentialStore,
    id: i64,
    protocol: Protocol,
) -> DataResult<Verification> {
    let revision = db.query_row(
        "SELECT revision FROM email_accounts WHERE id=?1",
        [id],
        |row| row.get(0),
    )?;
    let current = endpoint(db, id, protocol)?;
    let password = current
        .slot
        .as_deref()
        .ok_or(DataError::CredentialRequired)
        .and_then(|slot| store.get(slot)?.ok_or(DataError::CredentialRequired));
    Ok(Verification {
        endpoint: current.view.endpoint,
        password,
        revision,
    })
}

fn error_code(error: DataError) -> &'static str {
    match error {
        DataError::Dns => "dns",
        DataError::Connect => "connect",
        DataError::Timeout => "timeout",
        DataError::Tls => "tls",
        DataError::UpgradeRequired => "upgrade_required",
        DataError::Authentication => "authentication",
        DataError::Mailbox => "mailbox",
        DataError::CredentialRequired => "credential_required",
        DataError::CredentialUnavailable => "credential_unavailable",
        _ => "protocol",
    }
}
pub fn record_test(
    db: &Connection,
    id: i64,
    protocol: Protocol,
    revision: i64,
    result: DataResult<Vec<String>>,
) -> DataResult<EndpointView> {
    let (health, error, capabilities) = match result {
        Ok(capabilities) => ("verified", None, capabilities.join(" ")),
        Err(error @ (DataError::CredentialRequired | DataError::CredentialUnavailable)) => {
            ("unknown", Some(error_code(error)), String::new())
        }
        Err(error) => ("failed", Some(error_code(error)), String::new()),
    };
    if db.execute(&format!("UPDATE email_endpoints SET health=?1,failure=?2,capabilities=?3,last_test_at_ms={NOW},
        last_verified_at_ms=CASE WHEN ?1='verified' THEN {NOW} ELSE last_verified_at_ms END WHERE account_id=?4 AND protocol=?5
        AND EXISTS(SELECT 1 FROM email_accounts WHERE id=?4 AND revision=?6)"),params![health,error,capabilities,id,protocol.name(),revision])?!=1 {
        return Err(DataError::Conflict);
    }
    Ok(endpoint(db, id, protocol)?.view)
}
