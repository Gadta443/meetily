//! Resolve the free-text "Due" column of the notes into a calendar date.

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use regex::Regex;
use std::sync::OnceLock;

struct DueRx {
    iso: Regex,
    slash: Regex,
}

fn drx() -> &'static DueRx {
    static RX: OnceLock<DueRx> = OnceLock::new();
    RX.get_or_init(|| DueRx {
        iso: Regex::new(r"\b(\d{4})-(\d{1,2})-(\d{1,2})\b").expect("iso regex"),
        slash: Regex::new(r"\b(\d{1,2})/(\d{1,2})(?:/(\d{2,4}))?\b").expect("slash regex"),
    })
}

fn month_num(w: &str) -> Option<u32> {
    let v = match w {
        "january" | "jan" => 1,
        "february" | "feb" => 2,
        "march" | "mar" => 3,
        "april" | "apr" => 4,
        "may" => 5,
        "june" | "jun" => 6,
        "july" | "jul" => 7,
        "august" | "aug" => 8,
        "september" | "sep" | "sept" => 9,
        "october" | "oct" => 10,
        "november" | "nov" => 11,
        "december" | "dec" => 12,
        _ => return None,
    };
    Some(v)
}

fn weekday_of(w: &str) -> Option<Weekday> {
    let v = match w {
        "monday" | "mon" => Weekday::Mon,
        "tuesday" | "tue" | "tues" => Weekday::Tue,
        "wednesday" | "wed" => Weekday::Wed,
        "thursday" | "thu" | "thur" | "thurs" => Weekday::Thu,
        "friday" | "fri" => Weekday::Fri,
        "saturday" => Weekday::Sat,
        "sunday" => Weekday::Sun,
        _ => return None,
    };
    Some(v)
}

/// 1..=19 as cardinal or ordinal word, plus 20 and 30 (cardinal or ordinal).
fn small_word(w: &str) -> Option<u32> {
    let v = match w {
        "one" | "first" => 1,
        "two" | "second" => 2,
        "three" | "third" => 3,
        "four" | "fourth" => 4,
        "five" | "fifth" => 5,
        "six" | "sixth" => 6,
        "seven" | "seventh" => 7,
        "eight" | "eighth" => 8,
        "nine" | "ninth" => 9,
        "ten" | "tenth" => 10,
        "eleven" | "eleventh" => 11,
        "twelve" | "twelfth" => 12,
        "thirteen" | "thirteenth" => 13,
        "fourteen" | "fourteenth" => 14,
        "fifteen" | "fifteenth" => 15,
        "sixteen" | "sixteenth" => 16,
        "seventeen" | "seventeenth" => 17,
        "eighteen" | "eighteenth" => 18,
        "nineteen" | "nineteenth" => 19,
        "twenty" | "twentieth" => 20,
        "thirty" | "thirtieth" => 30,
        _ => return None,
    };
    Some(v)
}

/// Day of month starting at `tokens[i]`: returns (day, tokens used).
fn day_at(tokens: &[String], i: usize) -> Option<(u32, usize)> {
    let t = tokens.get(i)?;
    let digits = t
        .trim_end_matches("st")
        .trim_end_matches("nd")
        .trim_end_matches("rd")
        .trim_end_matches("th");
    if !digits.is_empty() && digits.len() <= 2 && digits.chars().all(|c| c.is_ascii_digit()) {
        let n: u32 = digits.parse().ok()?;
        return if (1..=31).contains(&n) { Some((n, 1)) } else { None };
    }
    let n = small_word(t)?;
    if (t == "twenty" || t == "thirty") && i + 1 < tokens.len() {
        if let Some(u) = small_word(&tokens[i + 1]) {
            if (1..=9).contains(&u) {
                let total = n + u;
                if total <= 31 {
                    return Some((total, 2));
                }
            }
        }
    }
    Some((n, 1))
}

/// Day of month that ends right before `tokens[end]` (used for "17 December").
fn day_before(tokens: &[String], end: usize) -> Option<u32> {
    if end >= 2 {
        if let Some((d, used)) = day_at(tokens, end - 2) {
            if used == 2 {
                return Some(d);
            }
        }
    }
    if end >= 1 {
        if let Some((d, 1)) = day_at(tokens, end - 1) {
            return Some(d);
        }
    }
    None
}

/// First occurrence of month/day on or after `base` (tries the next few years for Feb 29).
fn first_month_day(base: NaiveDate, month: u32, day: u32) -> Option<NaiveDate> {
    for add in 0..9 {
        if let Some(d) = NaiveDate::from_ymd_opt(base.year() + add, month, day) {
            if d >= base {
                return Some(d);
            }
        }
    }
    None
}

/// First date on or after `base` whose day of month is `day` (and weekday matches, if given).
fn first_with_day(base: NaiveDate, day: u32, wd: Option<Weekday>) -> Option<NaiveDate> {
    let mut y = base.year();
    let mut m = base.month();
    let mut fallback: Option<NaiveDate> = None;
    // The weekday only has to match within the next three months; otherwise the first date wins.
    for _ in 0..3 {
        if let Some(d) = NaiveDate::from_ymd_opt(y, m, day) {
            if d >= base {
                match wd {
                    Some(w) if d.weekday() != w => {
                        if fallback.is_none() {
                            fallback = Some(d);
                        }
                    }
                    _ => return Some(d),
                }
            }
        }
        if m == 12 {
            m = 1;
            y += 1;
        } else {
            m += 1;
        }
    }
    fallback
}

fn days_from_monday(d: NaiveDate) -> i64 {
    d.weekday().num_days_from_monday() as i64
}

fn next_weekday_after(date: NaiveDate, wd: Weekday) -> NaiveDate {
    let cur = days_from_monday(date);
    let target = wd.num_days_from_monday() as i64;
    let mut diff = (target - cur).rem_euclid(7);
    if diff == 0 {
        diff = 7;
    }
    date + Duration::days(diff)
}

fn last_day_of_month(date: NaiveDate) -> Option<NaiveDate> {
    let (y, m) = if date.month() == 12 { (date.year() + 1, 1) } else { (date.year(), date.month() + 1) };
    NaiveDate::from_ymd_opt(y, m, 1).map(|d| d - Duration::days(1))
}

fn ymd(y: i32, m: u32, d: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(y, m, d)
}

/// Resolve the due text written in the notes against the meeting date.
/// Returns None for "Not stated" or anything that cannot be understood.
pub fn resolve_due(due_text: &str, meeting_date: NaiveDate) -> Option<NaiveDate> {
    let lowered = due_text.to_lowercase().replace('\u{2019}', "'");
    let lowered = lowered.trim();
    if lowered.is_empty() || lowered == "not stated" || lowered == "none" || lowered == "n/a" {
        return None;
    }
    let base = meeting_date - Duration::days(7);

    // explicit numeric dates first (they contain punctuation the tokeniser would destroy)
    if let Some(c) = drx().iso.captures(lowered) {
        let y: i32 = c[1].parse().ok()?;
        let m: u32 = c[2].parse().ok()?;
        let d: u32 = c[3].parse().ok()?;
        return ymd(y, m, d);
    }
    if let Some(c) = drx().slash.captures(lowered) {
        let d: u32 = c[1].parse().ok()?;
        let m: u32 = c[2].parse().ok()?;
        if let Some(yy) = c.get(3) {
            let mut y: i32 = yy.as_str().parse().ok()?;
            if y < 100 {
                y += 2000;
            }
            return ymd(y, m, d);
        }
        return first_month_day(base, m, d);
    }

    // words only
    let cleaned: String = lowered
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let all: Vec<&str> = cleaned.split_whitespace().collect();
    let has = |w: &str| all.iter().any(|t| *t == w);

    if has("today") || has("tonight") {
        return Some(meeting_date);
    }
    if has("tomorrow") {
        return Some(meeting_date + Duration::days(1));
    }
    if has("end") && has("week") {
        let diff = (4 - days_from_monday(meeting_date)).rem_euclid(7);
        return Some(meeting_date + Duration::days(diff));
    }
    if has("end") && has("month") {
        return last_day_of_month(meeting_date);
    }
    if has("next") && has("week") {
        return Some(meeting_date + Duration::days(7 - days_from_monday(meeting_date)));
    }

    let tokens: Vec<String> = all
        .iter()
        .filter(|t| !matches!(**t, "the" | "of" | "on" | "by" | "before" | "until" | "due" | "this" | "no" | "later" | "than"))
        .map(|t| t.to_string())
        .collect();

    // month name with a day next to it
    for (i, t) in tokens.iter().enumerate() {
        let month = match month_num(t) {
            Some(m) => m,
            None => continue,
        };
        let mut explicit_year: Option<i32> = None;
        let mut day: Option<u32> = None;
        if let Some((d, used)) = day_at(&tokens, i + 1) {
            day = Some(d);
            if let Some(y) = tokens.get(i + 1 + used) {
                if y.len() == 4 && y.starts_with("20") {
                    explicit_year = y.parse().ok();
                }
            }
        }
        if day.is_none() {
            day = day_before(&tokens, i);
        }
        if let Some(d) = day {
            return match explicit_year {
                Some(y) => ymd(y, month, d),
                None => first_month_day(base, month, d),
            };
        }
    }

    let weekday = tokens.iter().find_map(|t| weekday_of(t));
    if let Some(wd) = weekday {
        // "Wednesday the third": a weekday plus a day of month
        let wd_pos = tokens.iter().position(|t| weekday_of(t).is_some()).unwrap_or(0);
        for i in (wd_pos + 1)..tokens.len() {
            if let Some((d, _)) = day_at(&tokens, i) {
                return first_with_day(base, d, Some(wd));
            }
        }
        let plain = next_weekday_after(meeting_date, wd);
        let is_next = tokens.iter().any(|t| t == "next");
        return Some(if is_next { plain + Duration::days(7) } else { plain });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    // 2026-11-28 is a Saturday.
    fn meeting() -> NaiveDate {
        d(2026, 11, 28)
    }

    #[test]
    fn relative_days() {
        assert_eq!(resolve_due("Today", meeting()), Some(d(2026, 11, 28)));
        assert_eq!(resolve_due("Tonight", meeting()), Some(d(2026, 11, 28)));
        assert_eq!(resolve_due("Tomorrow", meeting()), Some(d(2026, 11, 29)));
    }

    #[test]
    fn weekdays() {
        assert_eq!(resolve_due("Friday", meeting()), Some(d(2026, 12, 4)));
        assert_eq!(resolve_due("by Friday", meeting()), Some(d(2026, 12, 4)));
        assert_eq!(resolve_due("next Friday", meeting()), Some(d(2026, 12, 11)));
        assert_eq!(resolve_due("Monday", meeting()), Some(d(2026, 11, 30)));
    }

    #[test]
    fn end_of_periods() {
        // Saturday -> the coming Friday
        assert_eq!(resolve_due("end of the week", meeting()), Some(d(2026, 12, 4)));
        // Wednesday 2026-11-25 -> Friday 2026-11-27
        assert_eq!(resolve_due("End of week", d(2026, 11, 25)), Some(d(2026, 11, 27)));
        assert_eq!(resolve_due("end of the month", meeting()), Some(d(2026, 11, 30)));
        assert_eq!(resolve_due("end of month", d(2026, 12, 3)), Some(d(2026, 12, 31)));
    }

    #[test]
    fn next_week_is_following_monday() {
        assert_eq!(resolve_due("next week", meeting()), Some(d(2026, 11, 30)));
        // meeting on a Monday: a full week later
        assert_eq!(resolve_due("Next week", d(2026, 11, 30)), Some(d(2026, 12, 7)));
    }

    #[test]
    fn explicit_dates() {
        assert_eq!(resolve_due("December 17th", meeting()), Some(d(2026, 12, 17)));
        assert_eq!(resolve_due("17 December", meeting()), Some(d(2026, 12, 17)));
        assert_eq!(resolve_due("the seventeenth of December", meeting()), Some(d(2026, 12, 17)));
        assert_eq!(resolve_due("Dec 17", meeting()), Some(d(2026, 12, 17)));
        assert_eq!(resolve_due("17/12", meeting()), Some(d(2026, 12, 17)));
        assert_eq!(resolve_due("2026-12-17", meeting()), Some(d(2026, 12, 17)));
        assert_eq!(resolve_due("twenty first of December", meeting()), Some(d(2026, 12, 21)));
        assert_eq!(resolve_due("Monday, December 8th", meeting()), Some(d(2026, 12, 8)));
    }

    #[test]
    fn before_and_by() {
        assert_eq!(resolve_due("Before January 31st", meeting()), Some(d(2027, 1, 31)));
        assert_eq!(resolve_due("by December 17th", meeting()), Some(d(2026, 12, 17)));
        assert_eq!(resolve_due("before the thirty first of January", meeting()), Some(d(2027, 1, 31)));
    }

    #[test]
    fn weekday_with_day_of_month() {
        // 2026-12-03 is a Thursday, 2026-12-05 a Saturday
        assert_eq!(resolve_due("Thursday the third", meeting()), Some(d(2026, 12, 3)));
        assert_eq!(resolve_due("Saturday the fifth", meeting()), Some(d(2026, 12, 5)));
        // weekday that does not match: the date still wins
        assert_eq!(resolve_due("Wednesday the third", meeting()), Some(d(2026, 12, 3)));
    }

    #[test]
    fn year_rollover() {
        assert_eq!(resolve_due("January 5th", d(2026, 12, 20)), Some(d(2027, 1, 5)));
        // within 7 days before the meeting still counts as this year
        assert_eq!(resolve_due("December 15th", d(2026, 12, 20)), Some(d(2026, 12, 15)));
        assert_eq!(resolve_due("December 10th", d(2026, 12, 20)), Some(d(2027, 12, 10)));
    }

    #[test]
    fn unparseable() {
        assert_eq!(resolve_due("Not stated", meeting()), None);
        assert_eq!(resolve_due("", meeting()), None);
        assert_eq!(resolve_due("Next few days", meeting()), None);
        assert_eq!(resolve_due("Before launch (no fixed date)", meeting()), None);
    }
}
