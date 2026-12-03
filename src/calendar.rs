// SPDX-License-Identifier: MIT
//! The month calendar: a Monday-first grid, and what falls on each day of it.
//!
//! ```text
//!   MON TUE WED THU FRI SAT SUN
//!   30   1   2   3   4   5   6     <- weeks run into the months around it
//!    7   8 ...
//! ```
//! A day lists each reminder once (its first time that day) and every to-do due on it.

use crate::model::{Reminder, ScheduleType, Step, local};
use crate::schedule::{DEFAULT_STEP_SECONDS, next_at_time_from};
use crate::todo::{Status, Todo};
use chrono::{DateTime, Datelike, Duration, Local, Months, NaiveDate, NaiveTime};
use std::collections::BTreeMap;

const DAYS_PER_WEEK: usize = 7;

/// Bounds one reminder's walk through a range, in case a schedule never advances.
const MAX_DAYS_SCANNED: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Reminder,
    Todo(Status),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayEntry {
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
            time: None,
            title: t.title.clone(),
            kind: EntryKind::Todo(t.status),
        });
    }
    days
}
