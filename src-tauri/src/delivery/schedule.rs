use jiff::{
    Span, Timestamp,
    civil::Date,
    tz::{TimeZone, TimeZoneDatabase},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{
    campaigns::{Rate, Schedule},
    contacts::{DataError, DataResult},
};

const HOUR_MS: i64 = 3_600_000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub schedule: Schedule,
    pub rate: Rate,
    pub start_ms: Option<i64>,
    pub message_limit: u64,
}

fn zone(name: &str) -> DataResult<TimeZone> {
    TimeZoneDatabase::bundled()
        .get(name)
        .map_err(|_| DataError::InvalidField)
}

fn civil_point(date: Date, minute: u16, tz: &TimeZone, end: bool) -> DataResult<i64> {
    let time = date.at((minute / 60) as i8, (minute % 60) as i8, 0, 0);
    let instant = tz.to_ambiguous_timestamp(time);
    // Opening a repeated window early and closing it late preserves the allowed local clock range.
    // For a spring gap, a late opening avoids authorizing an instant before the configured time.
    let result = if end {
        instant.later()
    } else {
        instant.compatible()
    };
    result
        .map(|t| t.as_millisecond())
        .map_err(|_| DataError::InvalidField)
}

fn minute(time: &str) -> DataResult<u16> {
    let (h, m) = time.split_once(':').ok_or(DataError::InvalidField)?;
    let h = h.parse::<u16>().map_err(|_| DataError::InvalidField)?;
    let m = m.parse::<u16>().map_err(|_| DataError::InvalidField)?;
    if h >= 24 || m >= 60 {
        return Err(DataError::InvalidField);
    }
    Ok(h * 60 + m)
}

fn when(instant: i64, tz: &TimeZone) -> DataResult<Date> {
    Ok(Timestamp::from_millisecond(instant)
        .map_err(|_| DataError::InvalidField)?
        .to_zoned_datetime(tz.clone())
        .date())
}

pub fn next_window(policy: &Policy, not_before: i64) -> DataResult<i64> {
    let candidate = not_before.max(policy.start_ms.unwrap_or(not_before));
    let tz = zone(&policy.schedule.timezone)?;
    let today = when(candidate, &tz)?;
    let opens = minute(&policy.schedule.opens)?;
    let closes = minute(&policy.schedule.closes)?;
    if opens >= closes {
        return Err(DataError::InvalidField);
    }
    for offset in 0..=14 {
        let date = today
            .checked_add(Span::new().days(offset))
            .map_err(|_| DataError::InvalidField)?;
        if !policy
            .schedule
            .days
            .contains(&(date.weekday().to_monday_one_offset() as u8))
        {
            continue;
        }
        let start = civil_point(date, opens, &tz, false)?;
        let end = civil_point(date, closes, &tz, true)?;
        if candidate.max(start) < end {
            return Ok(candidate.max(start));
        }
    }
    Err(DataError::InvalidField)
}

pub fn current_rate(db: &Connection, id: i64, frozen: &Rate) -> DataResult<Rate> {
    let current = db.query_row("SELECT daily,hourly,interval_seconds FROM account_preparation_limits WHERE account_id=?1",
        [id],|row| Ok(Rate {daily:row.get(0)?,hourly:row.get(1)?,interval_seconds:row.get(2)?})).optional()?
        .unwrap_or(Rate {daily:20,hourly:10,interval_seconds:120});
    Ok(Rate {
        daily: current.daily.min(frozen.daily),
        hourly: current.hourly.min(frozen.hourly),
        interval_seconds: current.interval_seconds.max(frozen.interval_seconds),
    })
}

pub fn next_available(db: &Connection, account: i64, policy: &Policy, now: i64) -> DataResult<i64> {
    let (timezone, last, cooldown): (String, Option<i64>, i64) = db.query_row(
        "SELECT timezone,last_submission_ms,cooldown_ms FROM delivery_accounts WHERE account_id=?1",
        [account],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let rate = current_rate(db, account, &policy.rate)?;
    let tz = zone(&timezone)?;
    let today = when(now, &tz)?;
    let day = civil_point(today, 0, &tz, false)?;
    let tomorrow = today
        .checked_add(Span::new().days(1))
        .map_err(|_| DataError::InvalidField)?;
    let next_day = civil_point(tomorrow, 0, &tz, false)?;
    let daily = db.query_row(
        "SELECT count(*) FROM delivery_reservations WHERE account_id=?1 AND reservation_ms>=?2 AND reservation_ms<?3",
        params![account,day,next_day],|row| row.get::<_,i64>(0),
    )?;
    let hour = db.query_row(
        "SELECT reservation_ms FROM delivery_reservations WHERE account_id=?1 AND reservation_ms>?2
         ORDER BY reservation_ms DESC LIMIT 1 OFFSET ?3",
        params![account,now.saturating_sub(HOUR_MS),rate.hourly.saturating_sub(1)],|row| row.get::<_,i64>(0),
    ).optional()?;
    let due = now
        .max(cooldown)
        .max(
            last.map(|at| at.saturating_add(i64::from(rate.interval_seconds) * 1000))
                .unwrap_or(now),
        )
        .max(if daily >= i64::from(rate.daily) {
            next_day
        } else {
            now
        })
        .max(hour.map(|at| at.saturating_add(HOUR_MS)).unwrap_or(now));
    next_window(policy, due)
}
