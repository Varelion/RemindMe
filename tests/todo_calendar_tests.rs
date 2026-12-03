// SPDX-License-Identifier: MIT
//! To-do parsing, board moves and storage; the calendar's month grid and day entries.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveTime, Weekday};
use remindme::calendar::{self, EntryKind};
use remindme::model::{Reminder, ScheduleType, Step, local};
use remindme::parser::parse_due_date;
use remindme::todo::{self, Status, TodoDraft, TodoStore};

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn time(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap()
}

fn draft(title: &str) -> TodoDraft {
    TodoDraft {
        title: title.into(),
        due: None,
    }
}

// ---- input ----

#[test]
fn due_suffix_becomes_a_date() {
    // 2026-12-02 is a Wednesday.
    let today = date(2026, 12, 2);
    let t = todo::parse_todo_input("Pay rent due Friday", today).unwrap();
    assert_eq!(t.title, "Pay rent");
    assert_eq!(t.due, Some(date(2026, 12, 4)));

    let t = todo::parse_todo_input("Send card by Oct 24", today).unwrap();
    assert_eq!(
        t.due,
        Some(date(2027, 10, 24)),
        "past month/day rolls to next year"
    );

    let t = todo::parse_todo_input("Ship it due tomorrow", today).unwrap();
    assert_eq!(t.due, Some(date(2026, 12, 3)));
}

#[test]
fn non_date_suffix_stays_in_the_title() {
    let today = date(2026, 12, 2);
    let t = todo::parse_todo_input("Read a book by Tolkien", today).unwrap();
    assert_eq!(t.title, "Read a book by Tolkien");
    assert_eq!(t.due, None);
    assert!(todo::parse_todo_input("   ", today).is_err());
}

#[test]
fn due_date_must_be_the_whole_text() {
    let today = date(2026, 12, 2);
    assert_eq!(parse_due_date("2027-01-05", today), Some(date(2027, 1, 5)));
    assert_eq!(parse_due_date("Dec 2", today), Some(today), "today counts");
    assert_eq!(parse_due_date("Friday 6pm", today), None);
}

#[test]
fn due_text_reads_naturally() {
    let today = date(2026, 12, 2);
    assert_eq!(todo::due_text(today, today), "Due today");
    assert_eq!(todo::due_text(date(2026, 12, 3), today), "Due tomorrow");
    assert_eq!(todo::due_text(date(2026, 12, 4), today), "Due Friday");
    assert_eq!(
        todo::due_text(date(2026, 11, 30), today),
        "Overdue · Nov 30"
    );
    assert_eq!(todo::due_text(date(2027, 1, 20), today), "Due Jan 20, 2027");
}

// ---- board ----

#[test]
fn shifting_walks_the_columns_and_stops_at_the_edges() {
    let mut s = TodoStore::new();
    let id = s.add(draft("Task"));
    assert!(!s.shift(&id, Step::Back), "already in the first column");
    assert!(s.shift(&id, Step::Forward));
    assert_eq!(s.find(&id).unwrap().status, Status::Doing);
    assert!(s.shift(&id, Step::Forward));
    assert!(!s.shift(&id, Step::Forward), "already in the last column");
    assert_eq!(s.find(&id).unwrap().status, Status::Done);
}

#[test]
fn a_moved_item_lands_at_the_end_of_its_column() {
    let mut s = TodoStore::new();
    let a = s.add(draft("A"));
    let b = s.add(draft("B"));
    s.set_status(&b, Status::Done);
    s.set_status(&a, Status::Done);
    let done: Vec<_> = s
        .with_status(Status::Done)
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(done, ["B", "A"]);
}

// ---- storage ----

#[test]
fn todos_round_trip_through_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("todos.json");
    let mut s = TodoStore::with_path(&path);
    let id = s.add(TodoDraft {
        title: "Pay rent".into(),
        due: Some(date(2026, 12, 4)),
    });
    s.add(draft("Buy milk"));
    s.set_status(&id, Status::Doing);
    s.save().unwrap();

    let mut loaded = TodoStore::with_path(&path);
    loaded.load().unwrap();
    assert_eq!(loaded.items(), s.items());
}

#[test]
fn corrupt_todos_file_is_kept_and_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("todos.json");
    std::fs::write(&path, "{ nope").unwrap();
    let mut s = TodoStore::with_path(&path);

    assert!(s.load().is_err());
    let backups: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("todos.json.corrupt-")
        })
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(
        std::fs::read_to_string(backups[0].path()).unwrap(),
        "{ nope"
    );
}

// ---- calendar ----

#[test]
fn month_grid_starts_monday_and_covers_the_month() {
    let weeks = calendar::month_weeks(date(2026, 12, 1));
    assert_eq!(weeks[0][0], date(2026, 11, 30));
    assert!(weeks.iter().all(|w| w[0].weekday() == Weekday::Mon));
    assert_eq!(weeks.len(), 5);
    assert_eq!(weeks.last().unwrap()[6], date(2027, 1, 3));

    // February 2027 starts on a Monday: exactly four weeks.
    assert_eq!(calendar::month_weeks(date(2027, 2, 14)).len(), 4);
}

#[test]
fn shifting_months_wraps_the_year() {
    assert_eq!(
        calendar::shift_month(date(2026, 12, 1), Step::Forward),
        date(2027, 1, 1)
    );
    assert_eq!(
        calendar::shift_month(date(2027, 1, 1), Step::Back),
        date(2026, 12, 1)
    );
}

#[test]
fn a_daily_reminder_lands_once_on_every_day() {
    let r = Reminder {
        title: "Stand up".into(),
        next: local(date(2026, 12, 2), time(7, 0)),
        schedule_type: ScheduleType::AtTimeOfDay,
        time_of_day: Some(time(7, 0)),
        repeating: true,
        ..Default::default()
    };
    let days = calendar::reminder_days(&r, date(2026, 12, 1), date(2026, 12, 7));
    assert_eq!(days.len(), 6, "Dec 2..=7");
    assert!(days.iter().all(|t| t.time() == time(7, 0)));
}

#[test]
fn a_frequent_reminder_shows_once_per_day() {
    let r = Reminder {
        title: "Water".into(),
        next: local(date(2026, 12, 2), time(9, 0)),
        schedule_type: ScheduleType::Relative,
        interval_seconds: 60,
        repeating: true,
        ..Default::default()
    };
    let days = calendar::reminder_days(&r, date(2026, 12, 3), date(2026, 12, 5));
    assert_eq!(days.len(), 3);
    assert_eq!(days[0], local(date(2026, 12, 3), time(0, 0)));
}

#[test]
fn paused_and_one_time_reminders() {
    let at = local(date(2026, 12, 9), time(18, 30));
    let mut r = Reminder {
        title: "Dentist".into(),
        next: at,
        ..Default::default()
    };
    assert_eq!(
        calendar::reminder_days(&r, date(2026, 12, 1), date(2026, 12, 31)),
        vec![at]
    );
    assert!(calendar::reminder_days(&r, date(2026, 12, 10), date(2026, 12, 31)).is_empty());

    r.paused = true;
    assert!(calendar::reminder_days(&r, date(2026, 12, 1), date(2026, 12, 31)).is_empty());
}

#[test]
fn a_day_lists_reminders_by_time_then_todos() {
    let day = Local::now().date_naive() + Duration::days(3);
    let one_time = |title: &str, h| Reminder {
        title: title.into(),
        next: local(day, time(h, 0)),
        ..Default::default()
    };
    let mut todos = TodoStore::new();
    todos.add(TodoDraft {
        title: "Pay rent".into(),
        due: Some(day),
    });

    let map = calendar::entries_by_day(
        &[one_time("Late", 20), one_time("Early", 8)],
        todos.items(),
        day,
        day,
    );
    let titles: Vec<_> = map[&day].iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Early", "Late", "Pay rent"]);
    assert_eq!(map[&day][2].kind, EntryKind::Todo(Status::Todo));
}

// ---- calendar day box and to-do edits ----

#[test]
fn day_box_with_a_time_adds_a_reminder_on_that_day() {
    let day = Local::now().date_naive() + Duration::days(2);
    let now = Local::now();
    let calendar::DayDraft::Reminder(r) =
        calendar::parse_day_input("Dentist at 3:30pm", day, now).unwrap()
    else {
        panic!("expected a reminder");
    };
    assert_eq!(r.title, "Dentist");
    assert_eq!(r.next, local(day, time(15, 30)));
    assert!(!r.repeating);
    assert!(!r.id.is_empty());
}

#[test]
fn day_box_without_a_time_adds_a_todo_due_that_day() {
    let day = date(2026, 12, 4);
    let now = Local::now();
    for input in ["Pay rent", "Lunch at Joe's"] {
        let draft = calendar::parse_day_input(input, day, now).unwrap();
        assert_eq!(
            draft,
            calendar::DayDraft::Todo(TodoDraft {
                title: input.into(),
                due: Some(day)
            })
        );
    }
}

#[test]
fn day_box_refuses_a_time_already_gone() {
    let yesterday = Local::now().date_naive() - Duration::days(1);
    assert!(calendar::parse_day_input("Call at 9am", yesterday, Local::now()).is_err());
    assert!(calendar::parse_day_input("  ", yesterday, Local::now()).is_err());
}

#[test]
fn todo_edit_keeps_status_and_reads_its_own_due_text() {
    let today = date(2026, 12, 2);
    let mut s = TodoStore::new();
    let id = s.add(draft("Pay rent"));
    s.set_status(&id, Status::Doing);

    // A past due date written by the dialog reads back as the same day, not next year.
    let field = todo::due_field_text(Some(date(2026, 11, 30)));
    let edit = todo::parse_todo_edit("  Pay   rent now ", &field, today).unwrap();
    assert!(s.edit(&id, edit));

    let t = s.find(&id).unwrap();
    assert_eq!(t.title, "Pay rent now");
    assert_eq!(t.due, Some(date(2026, 11, 30)));
    assert_eq!(t.status, Status::Doing);
}

#[test]
fn todo_edit_rejects_bad_input() {
    let today = date(2026, 12, 2);
    assert!(todo::parse_todo_edit("", "", today).is_err());
    assert!(todo::parse_todo_edit("Task", "someday", today).is_err());
    assert_eq!(todo::parse_todo_edit("Task", " ", today).unwrap().due, None);
}
