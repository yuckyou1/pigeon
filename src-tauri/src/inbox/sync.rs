use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use super::{
    imap::{InboxSource, RawMessage, Selection, UID_SPAN},
    mime,
};
use crate::contacts::{DataError, DataResult, clean};

const DAY_MS: i64 = 86_400_000;
const MAX_MESSAGES: usize = 96;
const MAX_SEARCHES: usize = 40;
const PAGE: usize = 12;
pub const FRESH_MS: i64 = 60_000;

pub trait SyncStore {
    fn access<T>(
        &mut self,
        operation: impl FnOnce(&mut Connection) -> DataResult<T>,
    ) -> DataResult<T>;
}

impl SyncStore for Connection {
    fn access<T>(
        &mut self,
        operation: impl FnOnce(&mut Connection) -> DataResult<T>,
    ) -> DataResult<T> {
        operation(self)
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderInput {
    pub name: String,
    pub sent: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsInput {
    pub account_id: i64,
    pub expected: i64,
    pub history_days: u16,
    pub poll_minutes: u16,
    pub folders: Vec<FolderInput>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailboxView {
    pub name: String,
    pub sent: bool,
    pub uid_validity: Option<u32>,
    pub last_uid: u32,
    pub high_water: Option<u32>,
    pub reset_pending: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub revision: i64,
    pub state: String,
    pub failure: Option<String>,
    pub last_success_ms: Option<i64>,
    pub history_days: u16,
    pub poll_minutes: u16,
    pub folders: Vec<MailboxView>,
}

pub fn status(db: &Connection, account: i64) -> DataResult<Status> {
    let live = account_revision(db, account)?;
    let stored: Option<(Status, Option<i64>)> = db.query_row(
        "SELECT revision,state,failure,last_success_ms,history_days,poll_minutes,account_revision
         FROM inbox_settings WHERE account_id=?1",
        [account], |row| Ok((Status {
            revision: row.get(0)?, state: row.get(1)?, failure: row.get(2)?, last_success_ms: row.get(3)?,
            history_days: row.get(4)?, poll_minutes: row.get(5)?, folders: Vec::new(),
        }, row.get(6)?)),
    ).optional()?;
    let (mut status, checked) = if let Some(stored) = stored {
        stored
    } else {
        let (history_days, poll_minutes) = db.query_row(
            "SELECT inbox_days,inbox_poll FROM operations_preferences WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        (
            Status {
                revision: 0,
                state: "idle".into(),
                failure: None,
                last_success_ms: None,
                history_days,
                poll_minutes,
                folders: Vec::new(),
            },
            None,
        )
    };
    if checked.is_some_and(|revision| revision != live) {
        status.state = "idle".into();
        status.failure = Some("account_changed".into());
    }
    let mut folders = db.prepare_cached(
        "SELECT name,kind='sent',uid_validity,last_uid,high_water,reset_pending FROM inbox_mailboxes
         WHERE account_id=?1 AND tracked=1 ORDER BY kind,id",
    )?.query_map([account], |row| Ok(MailboxView {
        name: row.get(0)?, sent: row.get(1)?, uid_validity: row.get(2)?, last_uid: row.get(3)?,
        high_water: row.get(4)?, reset_pending: row.get(5)?,
    }))?.collect::<Result<Vec<_>, _>>()?;
    if folders.is_empty() {
        folders.push(MailboxView {
            name: "INBOX".into(),
            sent: false,
            uid_validity: None,
            last_uid: 0,
            high_water: None,
            reset_pending: false,
        });
    }
    status.folders = folders;
    Ok(status)
}

fn account_revision(db: &Connection, account: i64) -> DataResult<i64> {
    db.query_row(
        "SELECT revision FROM email_accounts WHERE id=?1",
        [account],
        |row| row.get(0),
    )
    .optional()?
    .ok_or(DataError::NotFound)
}

fn ensure_settings(db: &Connection, account: i64) -> DataResult<()> {
    if db.execute(
        "INSERT INTO inbox_settings(account_id,history_days,poll_minutes)
         SELECT ?1,inbox_days,inbox_poll FROM operations_preferences WHERE id=1 ON CONFLICT DO NOTHING",
        [account],
    )? != 0 {
        db.execute("INSERT INTO inbox_mailboxes(account_id,name,kind,tracked) VALUES(?1,'INBOX','inbound',1)", [account])?;
    }
    Ok(())
}

pub fn configure(db: &mut Connection, input: SettingsInput) -> DataResult<Status> {
    if !(7..=365).contains(&input.history_days)
        || (input.poll_minutes != 0 && !(2..=120).contains(&input.poll_minutes))
        || input.folders.is_empty()
        || input.folders.len() > 6
    {
        return Err(DataError::InvalidInput);
    }
    let mut folders = BTreeMap::new();
    for input in &input.folders {
        let mut folder = clean(&input.name, 120)?;
        if folder.is_empty() || !folder.is_ascii() {
            return Err(DataError::InvalidField);
        }
        if folder.eq_ignore_ascii_case("INBOX") {
            folder = "INBOX".into();
        }
        if folders
            .insert(folder, if input.sent { "sent" } else { "inbound" })
            .is_some()
        {
            return Err(DataError::Conflict);
        }
    }
    if folders.get("INBOX").copied() != Some("inbound") {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = status(&tx, input.account_id)?;
    if before.revision != input.expected {
        return Err(DataError::Conflict);
    }
    ensure_settings(&tx, input.account_id)?;
    let prior = before
        .folders
        .iter()
        .map(|folder| {
            (
                folder.name.clone(),
                if folder.sent { "sent" } else { "inbound" },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let scope_changed = prior != folders || before.history_days != input.history_days;
    tx.execute(
        "UPDATE inbox_settings SET revision=revision+1,history_days=?2,poll_minutes=?3,state='idle',
         generation=generation+1,next_poll_ms=0,last_success_ms=NULL,failure=NULL WHERE account_id=?1",
        params![input.account_id, input.history_days, input.poll_minutes],
    )?;
    if scope_changed {
        tx.execute(
            "UPDATE inbox_mailboxes SET tracked=0,reset_pending=CASE WHEN uid_validity IS NULL THEN reset_pending ELSE 1 END,
             uid_validity=NULL,last_uid=0,coverage_from_ms=NULL,high_water=NULL,finished_generation=NULL WHERE account_id=?1",
            [input.account_id],
        )?;
        for (folder, kind) in folders {
            tx.execute(
                "INSERT INTO inbox_mailboxes(account_id,name,kind,tracked) VALUES(?1,?2,?3,1)
                 ON CONFLICT(account_id,name) DO UPDATE SET kind=excluded.kind,tracked=1",
                params![input.account_id, folder, kind],
            )?;
        }
    }
    tx.commit()?;
    status(db, input.account_id)
}

pub fn recover(db: &Connection) -> DataResult<()> {
    db.execute(
        "UPDATE inbox_settings SET state=CASE WHEN state='coverage_review' THEN state ELSE 'idle' END,
         last_success_ms=NULL,generation=generation+1,next_poll_ms=0,run_started_ms=NULL",
        [],
    )?;
    Ok(())
}

pub fn cancel(db: &Connection, account: i64) -> DataResult<()> {
    db.execute(
        "UPDATE inbox_settings SET state='cancelled',generation=generation+1,last_success_ms=NULL,failure='operator_cancelled'
         WHERE account_id=?1 AND state='syncing'",
        [account],
    )?;
    Ok(())
}

pub fn acknowledge_coverage(db: &mut Connection, account: i64, confirmed: bool) -> DataResult<()> {
    if !confirmed {
        return Err(DataError::InvalidInput);
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if tx.execute(
        "UPDATE inbox_settings SET state='idle',last_success_ms=NULL,failure=NULL,next_poll_ms=0,generation=generation+1
         WHERE account_id=?1 AND state='coverage_review'",
        [account],
    )? != 1 { return Err(DataError::Conflict); }
    tx.execute(
        "UPDATE inbox_mailboxes SET reset_pending=0 WHERE account_id=?1 AND tracked=1",
        [account],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn polling_due(db: &Connection, now: i64) -> DataResult<Option<i64>> {
    Ok(db
        .query_row(
            "SELECT s.account_id FROM inbox_settings s JOIN email_accounts a ON a.id=s.account_id
         WHERE s.poll_minutes>0 AND s.state NOT IN ('syncing','cancelled') AND s.next_poll_ms<=?1
         ORDER BY s.next_poll_ms,s.account_id LIMIT 1",
            [now],
            |row| row.get(0),
        )
        .optional()?)
}

#[derive(Clone)]
struct Run {
    account: i64,
    generation: i64,
    account_revision: i64,
    server: String,
    history: u16,
    started: i64,
    folders: Vec<Folder>,
}

#[derive(Clone)]
struct Folder {
    id: i64,
    name: String,
    kind: String,
}

fn begin(
    db: &mut Connection,
    account: i64,
    expected: i64,
    server: &str,
    now: i64,
) -> DataResult<Run> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let live = account_revision(&tx, account)?;
    if live != expected {
        return Err(DataError::Conflict);
    }
    ensure_settings(&tx, account)?;
    let prior: Option<String> = tx.query_row(
        "SELECT server_key FROM inbox_settings WHERE account_id=?1",
        [account],
        |row| row.get(0),
    )?;
    let (generation, history) = tx.query_row(
        "UPDATE inbox_settings SET generation=generation+1,state='syncing',last_success_ms=NULL,run_started_ms=?2,
         account_revision=?3,server_key=?4,failure=NULL WHERE account_id=?1 AND state<>'syncing'
         RETURNING generation,history_days",
        params![account, now, expected, server], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?.ok_or(DataError::Busy)?;
    if prior.as_deref().is_some_and(|key| key != server) {
        tx.execute(
            "UPDATE inbox_mailboxes SET reset_pending=1,uid_validity=NULL,last_uid=0,high_water=NULL,
             coverage_from_ms=NULL,finished_generation=NULL WHERE account_id=?1 AND tracked=1", [account],
        )?;
    }
    let folders = tx.prepare_cached(
        "SELECT id,name,kind FROM inbox_mailboxes WHERE account_id=?1 AND tracked=1 ORDER BY kind,id",
    )?.query_map([account], |r| Ok(Folder { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    tx.commit()?;
    Ok(Run {
        account,
        generation,
        account_revision: expected,
        server: server.to_owned(),
        history,
        started: now,
        folders,
    })
}

fn current(db: &Connection, run: &Run) -> DataResult<()> {
    let active: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM inbox_settings s JOIN email_accounts a ON a.id=s.account_id
         WHERE s.account_id=?1 AND s.generation=?2 AND s.state='syncing' AND a.revision=?3)",
        params![run.account, run.generation, run.account_revision],
        |row| row.get(0),
    )?;
    if active {
        Ok(())
    } else {
        Err(DataError::Conflict)
    }
}

struct Cursor {
    last: u32,
    backfill: u32,
    since: i64,
}

fn select(
    db: &mut Connection,
    run: &Run,
    folder: &Folder,
    selected: Selection,
) -> DataResult<Cursor> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    current(&tx, run)?;
    let (epoch, last, backfill, since): (Option<u32>, u32, u32, Option<i64>) = tx.query_row(
        "SELECT uid_validity,last_uid,backfill_until,coverage_from_ms FROM inbox_mailboxes WHERE id=?1",
        [folder.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let (last, backfill, since) = if epoch == Some(selected.validity) {
        if last > selected.highest_uid {
            return Err(DataError::Mailbox);
        }
        (last, backfill, since.ok_or(DataError::Mailbox)?)
    } else {
        if let Some(old) = epoch {
            tx.execute(
                "UPDATE inbox_mailbox_epochs SET superseded_at_ms=?4 WHERE mailbox_id=?1 AND server_key=?2 AND uid_validity=?3",
                params![folder.id, run.server, old, run.started],
            )?;
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM inbox_mailbox_epochs WHERE mailbox_id=?1 AND server_key=?2 AND uid_validity=?3)",
                params![folder.id, run.server, selected.validity], |row| row.get::<_, bool>(0))? {
                return Err(DataError::Mailbox);
            }
        }
        tx.execute(
            "INSERT INTO inbox_mailbox_epochs(mailbox_id,server_key,uid_validity,observed_at_ms) VALUES(?1,?2,?3,?4)
             ON CONFLICT DO NOTHING",
            params![folder.id, run.server, selected.validity, run.started],
        )?;
        let since = run.started.div_euclid(DAY_MS) * DAY_MS - (i64::from(run.history) + 1) * DAY_MS;
        tx.execute(
            "UPDATE inbox_mailboxes SET uid_validity=?2,last_uid=0,finished_generation=NULL,coverage_from_ms=?3,backfill_until=?4,
             reset_pending=CASE WHEN uid_validity IS NULL THEN reset_pending ELSE 1 END WHERE id=?1",
            params![folder.id, selected.validity, since, selected.highest_uid],
        )?;
        (0, selected.highest_uid, since)
    };
    tx.execute(
        "UPDATE inbox_mailboxes SET high_water=?2,finished_generation=CASE WHEN last_uid=?2 THEN ?3 ELSE NULL END WHERE id=?1",
        params![folder.id, selected.highest_uid, run.generation],
    )?;
    tx.commit()?;
    Ok(Cursor {
        last,
        backfill,
        since,
    })
}

fn batch(
    db: &mut Connection,
    run: &Run,
    folder: &Folder,
    selection: Selection,
    cursor: (u32, u32),
    messages: &[(u32, mime::Parsed)],
    now: i64,
) -> DataResult<()> {
    let (expected, through) = cursor;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    current(&tx, run)?;
    if through <= expected || through > selection.highest_uid {
        return Err(DataError::Conflict);
    }
    for (uid, message) in messages {
        if *uid <= expected || *uid > through {
            return Err(DataError::Protocol);
        }
        store_message(&tx, run, folder, selection.validity, *uid, message, now)?;
    }
    if tx.execute(
        "UPDATE inbox_mailboxes SET last_uid=?4,finished_generation=CASE WHEN high_water=?4 THEN ?5 ELSE NULL END
         WHERE id=?1 AND uid_validity=?2 AND last_uid=?3",
        params![folder.id, selection.validity, expected, through, run.generation],
    )? != 1 { return Err(DataError::Conflict); }
    tx.commit()?;
    Ok(())
}

fn store_message(
    db: &Connection,
    run: &Run,
    folder: &Folder,
    validity: u32,
    uid: u32,
    message: &mime::Parsed,
    now: i64,
) -> DataResult<()> {
    let id = db.query_row(
        "INSERT INTO inbox_messages(account_id,content_key,message_id,sender_key,subject,received_ms,observed_ms,origin,payload,
         classification,confidence,reason)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'unrelated',?11)
         ON CONFLICT(account_id,content_key) DO NOTHING RETURNING id",
        params![run.account, message.key, message.message_id, message.payload.sender, message.subject, message.received_ms, now,
            folder.kind, serde_json::to_string(&message.payload).map_err(|_| DataError::InvalidField)?,
            if message.payload.malformed { "ambiguous" } else if folder.kind == "sent" { "provider_sent" } else { "unrelated" },
            if message.payload.malformed { "malformed_message" } else { "no_matching_thread" }],
        |row| row.get::<_, i64>(0),
    ).optional()?;
    let id = match id {
        Some(id) => {
            if folder.kind == "inbound" {
                super::classify(db, run.account, id, message, now)?;
            }
            id
        }
        None => {
            let (id, previous): (i64, String) = db.query_row(
                "SELECT id,origin FROM inbox_messages WHERE account_id=?1 AND content_key=?2",
                params![run.account, message.key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            if previous == "sent" && folder.kind == "inbound" {
                db.execute(
                    "UPDATE inbox_messages SET origin='inbound' WHERE id=?1",
                    [id],
                )?;
                super::classify(db, run.account, id, message, now)?;
            }
            id
        }
    };
    if folder.kind == "inbound" && message.payload.coverage_gap {
        db.execute(
            "UPDATE inbox_mailboxes SET reset_pending=1 WHERE id=?1",
            [folder.id],
        )?;
    }
    db.execute(
        "INSERT INTO inbox_observations(mailbox_id,server_key,uid_validity,uid,message_id) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT DO NOTHING",
        params![folder.id, run.server, validity, uid, id],
    )?;
    Ok(())
}

fn collect(
    store: &mut impl SyncStore,
    run: &Run,
    source: &mut impl InboxSource,
    now: &impl Fn() -> DataResult<i64>,
) -> DataResult<()> {
    let mut searches = 0;
    let mut messages = 0;
    let mut snapshots = Vec::new();
    for folder in &run.folders {
        store.access(|db| current(db, run))?;
        let selected = source.examine(&folder.name)?;
        let mut cursor = store.access(|db| select(db, run, folder, selected))?;
        while cursor.last < selected.highest_uid {
            if searches >= MAX_SEARCHES || messages >= MAX_MESSAGES {
                return Ok(());
            }
            store.access(|db| current(db, run))?;
            let first = cursor.last + 1;
            let mut last = cursor
                .last
                .saturating_add(UID_SPAN)
                .min(selected.highest_uid);
            let since = (first <= cursor.backfill).then_some(cursor.since);
            if since.is_some() {
                last = last.min(cursor.backfill);
            }
            let ids = source.search(first, last, since)?;
            if ids.iter().any(|id| !(first..=last).contains(id))
                || ids.windows(2).any(|pair| pair[0] >= pair[1])
            {
                return Err(DataError::Protocol);
            }
            searches += 1;
            let limit = (MAX_MESSAGES - messages).min(PAGE);
            let mut decoded = Vec::new();
            for uid in ids.iter().take(limit) {
                store.access(|db| current(db, run))?;
                let raw: RawMessage = source.fetch(*uid)?;
                if raw.uid != *uid {
                    return Err(DataError::Protocol);
                }
                decoded.push((*uid, mime::parse(&raw)));
            }
            let through = if ids.len() > limit {
                ids[limit - 1]
            } else {
                last
            };
            let at = now()?;
            store.access(|db| {
                batch(
                    db,
                    run,
                    folder,
                    selected,
                    (cursor.last, through),
                    &decoded,
                    at,
                )
            })?;
            messages += decoded.len();
            cursor.last = through;
        }
        snapshots.push((folder, selected));
    }
    for (folder, selected) in snapshots {
        store.access(|db| current(db, run))?;
        let final_epoch = source.examine(&folder.name)?;
        if final_epoch.validity != selected.validity
            || final_epoch.highest_uid < selected.highest_uid
        {
            return Err(DataError::Mailbox);
        }
        if final_epoch.highest_uid > selected.highest_uid {
            store.access(|db| {
                current(db, run)?;
                db.execute(
                    "UPDATE inbox_mailboxes SET finished_generation=NULL,high_water=?2 WHERE id=?1",
                    params![folder.id, final_epoch.highest_uid],
                )?;
                Ok(())
            })?;
        }
    }
    Ok(())
}

fn finish(
    db: &mut Connection,
    run: &Run,
    at: i64,
    problem: Option<DataError>,
) -> DataResult<Status> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if current(&tx, run).is_err() {
        tx.execute(
            "UPDATE inbox_settings SET state='idle',last_success_ms=NULL,failure='account_changed'
             WHERE account_id=?1 AND generation=?2 AND state='syncing'",
            params![run.account, run.generation],
        )?;
        tx.commit()?;
        return status(db, run.account);
    }
    let (incomplete, reset): (bool, bool) = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM inbox_mailboxes WHERE account_id=?1 AND tracked=1 AND finished_generation IS NOT ?2),
                EXISTS(SELECT 1 FROM inbox_mailboxes WHERE account_id=?1 AND tracked=1 AND reset_pending=1)",
        params![run.account, run.generation], |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let (state, failure) = match problem {
        Some(error) => (
            "failed",
            Some(match error {
                DataError::Authentication | DataError::CredentialRequired => {
                    "inbox_authentication_failed"
                }
                DataError::Tls | DataError::UpgradeRequired => "inbox_tls_failed",
                DataError::Timeout => "inbox_timed_out",
                DataError::Dns | DataError::Connect => "inbox_unreachable",
                DataError::FileLimit => "inbox_limits_exceeded",
                _ => "inbox_snapshot_incomplete",
            }),
        ),
        None if incomplete => ("idle", Some("inbox_backfill_pending")),
        None if reset => ("coverage_review", Some("mailbox_coverage_changed")),
        None => ("healthy", None),
    };
    tx.execute(
        "UPDATE inbox_settings SET state=?3,failure=?4,last_success_ms=CASE WHEN ?3='healthy' THEN ?5 END,
         next_poll_ms=?5+CASE WHEN ?3='idle' THEN 5000 ELSE max(2,poll_minutes)*60000 END WHERE account_id=?1 AND generation=?2",
        params![run.account, run.generation, state, failure, at],
    )?;
    if state == "coverage_review" {
        crate::sequences::hold_account_coverage(&tx, run.account, at)?;
    }
    tx.commit()?;
    status(db, run.account)
}

pub fn synchronize<S: InboxSource>(
    store: &mut impl SyncStore,
    account: i64,
    account_revision: i64,
    server_key: &str,
    open: impl FnOnce() -> DataResult<S>,
    now: impl Fn() -> DataResult<i64>,
) -> DataResult<Status> {
    let started = now()?;
    let run = store.access(|db| begin(db, account, account_revision, server_key, started))?;
    let problem = open()
        .and_then(|mut source| collect(store, &run, &mut source, &now))
        .err();
    let completed = now()?;
    store.access(|db| finish(db, &run, completed, problem))
}
