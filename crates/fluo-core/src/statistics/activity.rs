use super::StatsOptions;
use crate::Result;
use rusqlite::Connection;
use serde::Serialize;

#[derive(Default, Serialize)]
pub struct Activity {
    count: u64,
    chars: u64,
    lines: u64,
    average_seconds: u64,
    speed: u64,
    first_month: [i32; 2],
    months: Vec<u64>,
    weekdays: [u64; 7],
}

fn month_index(yyyymm: i32) -> i32 {
    (yyyymm / 100) * 12 + yyyymm % 100 - 1
}

fn average(seconds: u64, count: u64) -> u64 {
    if count == 0 {
        return 0;
    }
    let mean = seconds as f64 / count as f64;
    if mean < 60.0 {
        mean.round_ties_even() as u64
    } else {
        ((mean / 60.0).round_ties_even() * 60.0) as u64
    }
}

impl Activity {
    fn new(current: i32, months: i64) -> Self {
        let span = months.clamp(1, 60) as i32;
        let first = month_index(current) + 1 - span;
        Self {
            first_month: [first / 12, first % 12 + 1],
            months: vec![0; span as usize],
            ..Self::default()
        }
    }

    fn record_day(&mut self, local_day: i32, seconds: u64) {
        // SQLite %w is Sunday first. The charts start on Monday.
        let weekday = ((local_day % 10 + 6) % 7) as usize;
        self.weekdays[weekday] = self.weekdays[weekday].saturating_add(seconds);
        let [year, month] = self.first_month;
        let index = month_index(local_day / 10) - (year * 12 + month - 1);
        if let Some(total) = self.months.get_mut(index as usize) {
            *total = total.saturating_add(seconds);
        }
    }
}

pub(super) fn load(db: &Connection, options: &StatsOptions) -> Result<Activity> {
    let current = db.query_row(
        "SELECT CAST(strftime('%Y%m','now','localtime') AS INTEGER)",
        [],
        |row| row.get(0),
    )?;
    let mut activity = Activity::new(current, options.months);
    // Drop fractional seconds before SQLite can round 23:59:59.9999999 into
    // tomorrow. Preserve the UTC suffix or explicit offset for the local day.
    let mut query = db.prepare(
        "SELECT s.duration_seconds, s.chars_read, s.lines_read,
                CAST(strftime('%Y%m%w',
                    CASE WHEN substr(s.start_utc,20,1)='.'
                         THEN substr(s.start_utc,1,19) || ltrim(substr(s.start_utc,21),'0123456789')
                         ELSE s.start_utc END, 'localtime') AS INTEGER)
         FROM sessions s JOIN games g ON g.id=s.game_id
         WHERE ?1 OR g.hidden=0",
    )?;
    let mut rows = query.query([options.include_hidden])?;
    let mut total = 0u64;
    let mut tracked = 0u64;
    while let Some(row) = rows.next()? {
        let seconds = row.get::<_, i64>(0)?.max(0) as u64;
        let chars = row.get::<_, i64>(1)?.max(0) as u64;
        let lines = row.get::<_, i64>(2)?.max(0) as u64;
        activity.count += 1;
        activity.chars = activity.chars.saturating_add(chars);
        activity.lines = activity.lines.saturating_add(lines);
        total = total.saturating_add(seconds);
        if chars > 0 {
            tracked = tracked.saturating_add(seconds);
        }
        // Unparseable legacy timestamps still contribute to the totals.
        if let Some(day) = row.get(3)? {
            activity.record_day(day, seconds);
        }
    }
    activity.average_seconds = average(total, activity.count);
    if tracked >= 30 {
        activity.speed = (activity.chars as f64 * 3600.0 / tracked as f64).round_ties_even() as u64;
    }
    Ok(activity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_window_crosses_years_and_weekdays_cover_all_time() {
        let mut report = Activity::new(202601, 3);
        report.record_day(2025123, 3600);
        report.record_day(2026011, 1200);
        report.record_day(2025090, 60);
        assert_eq!(report.first_month, [2025, 11]);
        assert_eq!(report.months, [0, 3600, 1200]);
        assert_eq!(report.weekdays, [1200, 0, 3600, 0, 0, 0, 60]);
    }

    #[test]
    fn short_averages_keep_seconds_and_midpoints_round_to_even() {
        assert_eq!(average(0, 0), 0);
        assert_eq!(average(1, 1), 1);
        assert_eq!(average(60, 2), 30);
        assert_eq!(average(59, 1), 59);
        assert_eq!(average(60, 1), 60);
        assert_eq!(average(150, 1), 120);
        assert_eq!(average(210, 1), 240);
    }
}
