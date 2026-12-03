// SPDX-License-Identifier: MIT
//! The month calendar: a Monday-first grid, and what falls on each day of it.
//!
//! ```text
//!   MON TUE WED THU FRI SAT SUN
//!   30   1   2   3   4   5   6     <- weeks run into the months around it
//!    7   8 ...
//! ```
//! A day lists each reminder once (its first time that day) and every to-do due on it.

use crate::model::{Reminder, ScheduleType, Step, local, new_id};
use crate::parser::{ParseResult, parse_time_of_day};
use crate::schedule::{DEFAULT_STEP_SECONDS, next_at_time_from, reminder_from_parse};
use crate::todo::{Status, Todo, TodoDraft};
use chrono::{DateTime, Datelike, Duration, Local, Months, NaiveDate, NaiveTime};
use fancy_regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const DAYS_PER_WEEK: usize = 7;

/// "<title> at <time>" in the day box: "Dentist at 3pm", "Call at 14:30".
static AT_TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(.*\S)\s+at\s+([0-9]{1,2}(?::[0-9]{2})?\s*(?:[ap]m)?)$").expect("valid regex")
});

/// What the calendar's day box adds.
#[derive(Clone, Debug, PartialEq)]
pub enum DayDraft {
    /// "Dentist at 3pm": a one-time reminder at that time on the day.
    Reminder(Reminder),
    /// Anything else: a to-do due that day.
    Todo(TodoDraft),
}

/// Bounds one reminder's walk through a range, in case a schedule never advances.
const MAX_DAYS_SCANNED: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Reminder,
    Todo(Status),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayEntry {
    /// The reminder's or to-do's id, for editing it from the calendar.
    pub id: String,
    /// Reminders have a time; to-dos are due on the day as a whole.
    pub time: Option<NaiveTime>,
    pub title: String,
    pub kind: EntryKind,
}

pub fn month_start(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap_or(day)
}

/// The first of the previous or next month.
pub fn shift_month(first: NaiveDate, step: Step) -> NaiveDate {
    let one = Months::new(1);
    let moved = match step {
        Step::Back => first.checked_sub_months(one),
        Step::Forward => first.checked_add_months(one),
    };
    month_start(moved.unwrap_or(first))
}

/// Whole weeks covering the month of `first`, Monday first: 4 to 6 rows.
pub fn month_weeks(first: NaiveDate) -> Vec<[NaiveDate; DAYS_PER_WEEK]> {
    let first = month_start(first);
    let lead = first.weekday().num_days_from_monday() as i64;
    let mut day = first - Duration::days(lead);

    let mut weeks = Vec::new();
    while weeks.is_empty() || (day.month() == first.month() && day.year() == first.year()) {
        weeks.push(std::array::from_fn(|i| day + Duration::days(i as i64)));
        day += Duration::days(DAYS_PER_WEEK as i64);
    }
    weeks
}

fn midnight(day: NaiveDate) -> DateTime<Local> {
    local(day, NaiveTime::MIN)
}

fn step_seconds(r: &Reminder) -> i64 {
    if r.interval_seconds > 0 {
        r.interval_seconds as i64
    } else {
        DEFAULT_STEP_SECONDS as i64
    }
}

/// The first time this reminder fires at or after `from`, given it next fires at `t`.
fn first_at_or_after(r: &Reminder, t: DateTime<Local>, from: DateTime<Local>) -> DateTime<Local> {
    if t >= from {
        return t;
    }
    match r.schedule_type {
        // Jump whole periods at once: an every-minute reminder must not loop per firing.
        ScheduleType::Relative => {
            let step = step_seconds(r);
            let periods = ((from - t).num_seconds() + step - 1) / step;
            t + Duration::seconds(periods * step)
        }
        ScheduleType::AtTimeOfDay => next_at_time_from(
            r.time_of_day.unwrap_or(t.time()),
            from - Duration::seconds(1),
            r.repeat_weekdays_mask,
        ),
    }
}

/// Each day in `from..=to` this reminder fires on, with its first time that day.
/// Switched-off reminders never fire, so they have none.
pub fn reminder_days(r: &Reminder, from: NaiveDate, to: NaiveDate) -> Vec<DateTime<Local>> {
    if r.paused || r.next.date_naive() > to {
        return Vec::new();
    }
    if !r.repeating {
        let day = r.next.date_naive();
        return if day >= from {
            vec![r.next]
        } else {
            Vec::new()
        };
    }

    let mut out = Vec::new();
    let mut t = first_at_or_after(r, r.next, midnight(from));
    for _ in 0..MAX_DAYS_SCANNED {
        let day = t.date_naive();
        if day > to {
            break;
        }
        out.push(t);

        // On to the first firing of a later day.
        t = first_at_or_after(r, t, midnight(day + Duration::days(1)));
    }
    out
}

/// What falls on each day of `from..=to`: reminders by time, then to-dos due that day.
pub fn entries_by_day(
    reminders: &[Reminder],
    todos: &[Todo],
    from: NaiveDate,
    to: NaiveDate,
) -> BTreeMap<NaiveDate, Vec<DayEntry>> {
    let mut days: BTreeMap<NaiveDate, Vec<DayEntry>> = BTreeMap::new();

    for r in reminders {
        for t in reminder_days(r, from, to) {
            days.entry(t.date_naive()).or_default().push(DayEntry {
                id: r.id.clone(),
                time: Some(t.time()),
                title: r.title.clone(),
                kind: EntryKind::Reminder,
            });
        }
    }
    for list in days.values_mut() {
        list.sort_by_key(|e| e.time);
    }

    for t in todos {
        let Some(due) = t.due.filter(|d| (from..=to).contains(d)) else {
            continue;
        };
        days.entry(due).or_default().push(DayEntry {
            id: t.id.clone(),
            time: None,
            title: t.title.clone(),
            kind: EntryKind::Todo(t.status),
        });
    }
    days
}

/// Reads the day box. "Dentist at 3pm" is a reminder on `day` (it must still be ahead);
/// "Pay rent", or "Lunch at Joe's" with no time after "at", is a to-do due that day.
pub fn parse_day_input(
    input: &str,
    day: NaiveDate,
    now: DateTime<Local>,
) -> Result<DayDraft, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("Type a to-do, or a reminder like \"Dentist at 3pm\".".into());
    }

    let Some(c) = AT_TIME.captures(text).ok().flatten() else {
        return Ok(DayDraft::Todo(TodoDraft {
            title: text.to_string(),
            due: Some(day),
        }));
    };
    let title = c.get(1).map_or("", |m| m.as_str()).trim();
    let time = parse_time_of_day(c.get(2).map_or("", |m| m.as_str()))?;
    if local(day, time) <= now {
        return Err("That time has already passed on this day.".into());
    }

    // Same path as typed input, so it's stored exactly like "Dentist on Dec 4 3pm".
    let parsed = ParseResult {
        title: title.to_string(),
        time_of_day: Some(time),
        date: Some(day),
        ..Default::default()
    };
    let mut r = reminder_from_parse(&parsed, now);
    r.id = new_id();
    Ok(DayDraft::Reminder(r))
}
