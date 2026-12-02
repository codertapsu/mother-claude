//! Cron expressions: five fields — minute, hour, day of month, month, day of
//! week — read in this computer's local time.
//!
//! Each field is `*`, a number, a range `a-b`, a step `*/n`, `a-b/n` or
//! `a/n` (from `a` to the field's end), or a list of those (`1,15,30-35`).
//! Months take `jan`…`dec`, days `sun`…`sat` (0 and 7 are both Sunday).
//! The macros `@hourly`, `@daily` (`@midnight`), `@weekly`, `@monthly` and
//! `@yearly` (`@annually`) stand for their usual expressions. As in Vixie
//! cron, when both the day of month and the day of week are restricted
//! (neither is `*`), a day that matches either one runs.
//!
//! Local time has gaps and repeats: a time a clock change skips (spring
//! forward) does not run that day, and one it repeats (fall back) runs once,
//! the first time.

use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, NaiveDate, NaiveTime, TimeZone, Timelike,
};

/// How far ahead the next run is looked for.
const HORIZON_DAYS: i64 = 5 * 366 + 1;

/// A parsed expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cron {
    minutes: u64,
    hours: u32,
    days: u32,
    months: u16,
    weekdays: u8,
    days_any: bool,
    weekdays_any: bool,
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// One field's allowed values as a bit set (bit `v` for value `v`), and
/// whether it was `*`.
fn field(src: &str, name: &str, lo: u32, hi: u32, names: &[&str]) -> Result<(u64, bool), String> {
    let value = |s: &str| -> Result<u32, String> {
        let s = s.trim();
        if let Some(i) = names.iter().position(|n| s.eq_ignore_ascii_case(n)) {
            // Names count from the field's first value (`jan` is 1, `sun` 0).
            return Ok(i as u32 + lo);
        }
        let v: u32 = s
            .parse()
            .map_err(|_| format!("“{s}” isn't a number or a name in the {name} field."))?;
        // Day of week: 7 is Sunday too.
        let top = if name == "day of week" { 7 } else { hi };
        if v < lo || v > top {
            return Err(format!("{v} is outside the {name} field ({lo}–{top})."));
        }
        Ok(v)
    };
    let mut bits = 0u64;
    let mut any = false;
    for part in src.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(format!("The {name} field has an empty entry."));
        }
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => {
                let step: u32 = s
                    .trim()
                    .parse()
                    .map_err(|_| format!("“{s}” isn't a step in the {name} field."))?;
                if step == 0 {
                    return Err(format!("A step of 0 in the {name} field never runs."));
                }
                (r.trim(), step)
            }
            None => (part, 1),
        };
        let (from, to) = if range == "*" {
            if step == 1 && src.trim() == "*" {
                any = true;
            }
            (lo, hi)
        } else if let Some((a, b)) = range.split_once('-') {
            let (a, b) = (value(a)?, value(b)?);
            if a > b {
                return Err(format!(
                    "The range {a}-{b} in the {name} field runs backwards."
                ));
            }
            (a, b)
        } else {
            let a = value(range)?;
            // `a/n`: from `a` to the field's end.
            (a, if part.contains('/') { hi.max(a) } else { a })
        };
        let mut v = from;
        while v <= to {
            // Sunday is 0, also when written 7.
            let bit = if name == "day of week" && v == 7 {
                0
            } else {
                v
            };
            bits |= 1 << bit;
            v += step;
        }
    }
    Ok((bits, any))
}

impl Cron {
    /// Reads an expression, or says what is wrong with it.
    pub fn parse(expr: &str) -> Result<Cron, String> {
        let expr = expr.trim();
        let expr = match expr.to_ascii_lowercase().as_str() {
            "@hourly" => "0 * * * *".to_string(),
            "@daily" | "@midnight" => "0 0 * * *".to_string(),
            "@weekly" => "0 0 * * 0".to_string(),
            "@monthly" => "0 0 1 * *".to_string(),
            "@yearly" | "@annually" => "0 0 1 1 *".to_string(),
            _ => expr.to_string(),
        };
        let parts: Vec<&str> = expr.split_whitespace().collect();
        if parts.len() != 5 {
            return Err(
                "A cron expression has five fields: minute, hour, day of month, month and day \
                 of week (for example 0 9 * * 1-5)."
                    .into(),
            );
        }
        let (minutes, _) = field(parts[0], "minute", 0, 59, &[])?;
        let (hours, _) = field(parts[1], "hour", 0, 23, &[])?;
        let (days, days_any) = field(parts[2], "day of month", 1, 31, &[])?;
        let (months, _) = field(parts[3], "month", 1, 12, &MONTHS)?;
        let (weekdays, weekdays_any) = field(parts[4], "day of week", 0, 6, &WEEKDAYS)?;
        Ok(Cron {
            minutes,
            hours: hours as u32,
            days: days as u32,
            months: months as u16,
            weekdays: weekdays as u8,
            days_any,
            weekdays_any,
        })
    }

    /// A run at `hour:minute` every day, or on `weekdays` (0 is Sunday).
    pub fn at(hour: u32, minute: u32, weekdays: Option<&[u8]>) -> Cron {
        let weekdays_bits = weekdays
            .map(|d| d.iter().fold(0u8, |acc, d| acc | (1 << (d % 7))))
            .unwrap_or(0x7f);
        Cron {
            minutes: 1 << minute.min(59),
            hours: 1 << hour.min(23),
            days: u32::MAX,
            months: u16::MAX,
            weekdays: weekdays_bits,
            days_any: true,
            weekdays_any: weekdays.is_none(),
        }
    }

    /// A day runs: its month, then its day of month or day of week (either,
    /// when both are restricted).
    fn day_matches(&self, d: NaiveDate) -> bool {
        if self.months & (1 << d.month()) == 0 {
            return false;
        }
        let dom = self.days & (1 << d.day()) != 0;
        let dow = self.weekdays & (1 << d.weekday().num_days_from_sunday()) != 0;
        match (self.days_any, self.weekdays_any) {
            (true, true) => true,
            (true, false) => dow,
            (false, true) => dom,
            (false, false) => dom || dow,
        }
    }

    /// The first run strictly after `after`, in local time (`None`: none in
    /// the next five years, as `0 0 30 2 *`).
    pub fn next_after<Tz: TimeZone>(&self, after: &DateTime<Tz>) -> Option<DateTime<Tz>> {
        let tz = after.timezone();
        let start = after.naive_local() + Duration::minutes(1);
        let first_day = start.date();
        let (start_h, start_m) = (start.hour(), start.minute());
        for offset in 0..HORIZON_DAYS {
            let day = first_day + Duration::days(offset);
            if !self.day_matches(day) {
                continue;
            }
            for h in 0..24u32 {
                if self.hours & (1 << h) == 0 || (offset == 0 && h < start_h) {
                    continue;
                }
                for m in 0..60u32 {
                    if self.minutes & (1 << m) == 0 || (offset == 0 && h == start_h && m < start_m)
                    {
                        continue;
                    }
                    let Some(time) = NaiveTime::from_hms_opt(h, m, 0) else {
                        continue;
                    };
                    let candidate = match tz.from_local_datetime(&day.and_time(time)) {
                        LocalResult::Single(t) => t,
                        // A repeated time runs once, the first time.
                        LocalResult::Ambiguous(first, _) => first,
                        // A skipped time doesn't run.
                        LocalResult::None => continue,
                    };
                    if candidate > *after {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }
}

/// The next run of `cron` after `after_ms` (epoch ms), in this computer's
/// local time.
pub fn next_local(cron: &Cron, after_ms: i64) -> Option<i64> {
    let after = Local.timestamp_millis_opt(after_ms).single()?;
    cron.next_after(&after).map(|t| t.timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, Utc};

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn next(expr: &str, after: &str) -> String {
        Cron::parse(expr)
            .unwrap()
            .next_after(&utc(after))
            .map(|t| t.to_rfc3339())
            .unwrap_or_default()
    }

    #[test]
    fn it_reads_the_five_fields() {
        // Weekdays at 9:00.
        assert_eq!(
            next("0 9 * * 1-5", "2026-12-05T10:00:00Z"),
            "2026-12-07T09:00:00+00:00",
            "Saturday: Monday next"
        );
        assert_eq!(
            next("0 9 * * 1-5", "2026-12-07T08:59:30Z"),
            "2026-12-07T09:00:00+00:00"
        );
        assert_eq!(
            next("0 9 * * 1-5", "2026-12-07T09:00:00Z"),
            "2026-12-08T09:00:00+00:00",
            "strictly after"
        );
        // Every 30 minutes.
        assert_eq!(
            next("*/30 * * * *", "2026-12-07T09:10:00Z"),
            "2026-12-07T09:30:00+00:00"
        );
        // Lists, ranges, steps from a value, names.
        assert_eq!(
            next("15,45 8-10 * * *", "2026-12-07T10:46:00Z"),
            "2026-12-08T08:15:00+00:00"
        );
        assert_eq!(
            next("5/20 * * * *", "2026-12-07T09:30:00Z"),
            "2026-12-07T09:45:00+00:00"
        );
        assert_eq!(
            next("0 12 1 jan,jul *", "2026-12-07T00:00:00Z"),
            "2027-01-01T12:00:00+00:00"
        );
        assert_eq!(
            next("0 18 * * fri", "2026-12-07T00:00:00Z"),
            "2026-12-11T18:00:00+00:00"
        );
        // Sunday is 0 and 7.
        assert_eq!(
            next("0 6 * * 7", "2026-12-07T00:00:00Z"),
            next("0 6 * * 0", "2026-12-07T00:00:00Z")
        );
        // Day of month or day of week, when both are given: the 13th or a
        // Friday.
        assert_eq!(
            next("0 0 13 * 5", "2026-12-07T00:00:00Z"),
            "2026-12-11T00:00:00+00:00"
        );
        // Macros.
        assert_eq!(
            next("@daily", "2026-12-07T10:00:00Z"),
            "2026-12-08T00:00:00+00:00"
        );
        assert_eq!(
            next("@hourly", "2026-12-07T10:00:00Z"),
            "2026-12-07T11:00:00+00:00"
        );
        // Never in five years.
        assert_eq!(next("0 0 30 2 *", "2026-12-07T00:00:00Z"), "");
        // Leap day.
        assert_eq!(
            next("0 0 29 2 *", "2026-12-07T00:00:00Z"),
            "2028-02-29T00:00:00+00:00"
        );
    }

    #[test]
    fn it_says_what_is_wrong() {
        for (expr, says) in [
            ("0 9 * *", "five fields"),
            ("61 * * * *", "outside the minute field"),
            ("0 24 * * *", "outside the hour field"),
            ("0 0 0 * *", "outside the day of month field"),
            ("0 0 * 13 *", "outside the month field"),
            ("0 0 * * 8", "outside the day of week field"),
            ("*/0 * * * *", "step of 0"),
            ("0 10-8 * * *", "runs backwards"),
            ("x * * * *", "isn't a number"),
            ("1,,2 * * * *", "empty entry"),
        ] {
            let err = Cron::parse(expr).unwrap_err();
            assert!(err.contains(says), "{expr}: {err}");
        }
    }

    #[test]
    fn daily_and_weekly_run_at_their_local_time() {
        let plus7 = FixedOffset::east_opt(7 * 3600).unwrap();
        let after = plus7.with_ymd_and_hms(2026, 12, 7, 8, 0, 0).unwrap();
        let t = Cron::parse("30 8 * * *")
            .unwrap()
            .next_after(&after)
            .unwrap();
        assert_eq!(t.to_rfc3339(), "2026-12-07T08:30:00+07:00", "local time");
        // `at`: daily and weekly.
        let daily = Cron::at(9, 0, None);
        assert_eq!(
            daily.next_after(&after).unwrap().to_rfc3339(),
            "2026-12-07T09:00:00+07:00"
        );
        let weekly = Cron::at(9, 0, Some(&[6]));
        assert_eq!(
            weekly.next_after(&after).unwrap().to_rfc3339(),
            "2026-12-12T09:00:00+07:00",
            "Saturday"
        );
    }
}
