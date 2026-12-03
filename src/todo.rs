// SPDX-License-Identifier: MIT
//! To-dos: one set of items shown as a checklist and as a three-column board.
//!
//! Stored apart from reminders in `Documents/RemindMe/todos.json`, so `reminders.json`
//! stays byte-compatible with older versions of the app.
//!
//! ```text
//!   checklist view            board view
//!   [ ] Pay rent        <->   TO DO   | DOING   | DONE
//!   [x] ~~Buy milk~~          Pay rent|         | Buy milk
//! ```
//! Checking an item moves it to Done; unchecking moves it back to To do.

use crate::model::{Step, new_id};
use crate::parser;
use crate::store::documents_app_dir;
use chrono::{Datelike, NaiveDate};
use fancy_regex::Regex;
use serde_json::{Map, Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const STORAGE_VERSION: i64 = 1;
const STORAGE_FILE_NAME: &str = "todos.json";
const DATE_FORMAT: &str = "%Y-%m-%d";
const DUE_FIELD_FORMAT: &str = "%b %-d, %Y";

/// "<title> due <date>" or "<title> by <date>".
static DUE_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(.*\S)\s+(?:due|by)\s+(.+)$").expect("valid regex"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Todo,
    Doing,
    Done,
}

impl Status {
    /// Board columns, left to right.
    pub const ALL: [Status; 3] = [Status::Todo, Status::Doing, Status::Done];

    pub fn label(self) -> &'static str {
        match self {
            Status::Todo => "To do",
            Status::Doing => "Doing",
            Status::Done => "Done",
        }
    }

    /// The neighbouring column, or None at either edge of the board.
    pub fn neighbour(self, step: Step) -> Option<Status> {
        let i = Self::ALL.iter().position(|s| *s == self)?;
        match step {
            Step::Back => i.checked_sub(1).map(|j| Self::ALL[j]),
            Step::Forward => Self::ALL.get(i + 1).copied(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Status::Todo => "todo",
            Status::Doing => "doing",
            Status::Done => "done",
        }
    }

    fn from_key(key: &str) -> Option<Status> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Todo {
    pub id: String,
    pub title: String,
    pub status: Status,
    pub due: Option<NaiveDate>,
}

/// What the input box understood, before it becomes a to-do.
#[derive(Clone, Debug, PartialEq)]
pub struct TodoDraft {
    pub title: String,
    pub due: Option<NaiveDate>,
}

/// "Pay rent due Friday" -> title "Pay rent", due next Friday.
/// A suffix that isn't a date stays in the title: "Read book by Tolkien".
pub fn parse_todo_input(input: &str, today: NaiveDate) -> Result<TodoDraft, String> {
    let text = input.trim();
    if text.is_empty() {
        return Err("Type what needs doing, e.g. \"Pay rent due Friday\".".into());
    }

    let split = DUE_SUFFIX.captures(text).ok().flatten().and_then(|c| {
        let title = c.get(1)?.as_str().trim();
        let due = parser::parse_due_date(c.get(2)?.as_str(), today)?;
        Some(TodoDraft {
            title: title.to_string(),
            due: Some(due),
        })
    });

    Ok(split.unwrap_or_else(|| TodoDraft {
        title: text.to_string(),
        due: None,
    }))
}

/// Due date as a short phrase: "Due today", "Due Friday", "Overdue · Oct 2".
pub fn due_text(due: NaiveDate, today: NaiveDate) -> String {
    let days = (due - today).num_days();
    let date = if due.year() == today.year() {
        due.format("%b %-d").to_string()
    } else {
        due.format("%b %-d, %Y").to_string()
    };
    match days {
        ..0 => format!("Overdue · {date}"),
        0 => "Due today".into(),
        1 => "Due tomorrow".into(),
        2..=6 => format!("Due {}", due.format("%A")),
        _ => format!("Due {date}"),
    }
}

/// The edit dialog's due field, written with its year so it reads back as the same day:
/// "Nov 30, 2026". Empty for no date.
pub fn due_field_text(due: Option<NaiveDate>) -> String {
    due.map(|d| d.format(DUE_FIELD_FORMAT).to_string())
        .unwrap_or_default()
}

/// The edit dialog: title plus a due field that may be empty (no date) or any date
/// the input box understands ("Friday", "Dec 12", "2026-12-12").
pub fn parse_todo_edit(title: &str, due: &str, today: NaiveDate) -> Result<TodoDraft, String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err("The title is empty.".into());
    }

    let due = due.trim();
    if due.is_empty() {
        return Ok(TodoDraft { title, due: None });
    }
    let date = parser::parse_due_date(due, today)
        .ok_or("Couldn't read that date. Try \"Friday\", \"Dec 12\" or leave it empty.")?;
    Ok(TodoDraft {
        title,
        due: Some(date),
    })
}

/// Due today or earlier and not finished.
pub fn is_due(t: &Todo, today: NaiveDate) -> bool {
    t.status != Status::Done && t.due.is_some_and(|d| d <= today)
}

fn todo_to_json(t: &Todo) -> Value {
    let mut v = json!({ "id": t.id, "title": t.title, "status": t.status.key() });
    if let Some(d) = t.due {
        v["due"] = d.format(DATE_FORMAT).to_string().into();
    }
    v
}

fn todo_from_json(v: &Value) -> Option<Todo> {
    let o: &Map<String, Value> = v.as_object()?;
    let text = |key: &str| o.get(key).and_then(Value::as_str).unwrap_or_default();
    let t = Todo {
        id: text("id").to_string(),
        title: text("title").trim().to_string(),
        status: Status::from_key(text("status")).unwrap_or(Status::Todo),
        due: NaiveDate::parse_from_str(text("due"), DATE_FORMAT).ok(),
    };
    (!t.id.is_empty() && !t.title.is_empty()).then_some(t)
}

/// `todos.json` -> `todos.json.<tag>-<unix secs>` beside it.
fn side_path(path: &Path, tag: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{tag}-{}", chrono::Utc::now().timestamp()));
    PathBuf::from(name)
}

#[derive(Default)]
pub struct TodoStore {
    path_override: Option<PathBuf>,
    /// Set when a file we couldn't read or back up is still on disk; save() then refuses to overwrite it.
    save_blocked: bool,
    items: Vec<Todo>,
}

impl TodoStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_path(path: impl Into<PathBuf>) -> Self {
        Self {
            path_override: Some(path.into()),
            ..Default::default()
        }
    }

    pub fn path(&self) -> PathBuf {
        self.path_override.clone().unwrap_or_else(|| {
            documents_app_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(STORAGE_FILE_NAME)
        })
    }

    /// All to-dos in insertion order; a moved item goes to the end.
    pub fn items(&self) -> &[Todo] {
        &self.items
    }

    pub fn with_status(&self, status: Status) -> impl Iterator<Item = &Todo> {
        self.items.iter().filter(move |t| t.status == status)
    }

    pub fn find(&self, id: &str) -> Option<&Todo> {
        self.items.iter().find(|t| t.id == id)
    }

    pub fn add(&mut self, draft: TodoDraft) -> String {
        let id = new_id();
        self.items.push(Todo {
            id: id.clone(),
            title: draft.title,
            status: Status::Todo,
            due: draft.due,
        });
        id
    }

    /// Moves the item to `status`, at the end of that column. False if nothing changed.
    pub fn set_status(&mut self, id: &str, status: Status) -> bool {
        let Some(i) = self.items.iter().position(|t| t.id == id) else {
            return false;
        };
        if self.items[i].status == status {
            return false;
        }

        let mut t = self.items.remove(i);
        t.status = status;
        self.items.push(t);
        true
    }

    /// Moves the item one board column back or forward. False at the edge.
    pub fn shift(&mut self, id: &str, step: Step) -> bool {
        let Some(next) = self.find(id).and_then(|t| t.status.neighbour(step)) else {
            return false;
        };
        self.set_status(id, next)
    }

    /// New title and due date; status and place in its column stay. False if it's gone.
    pub fn edit(&mut self, id: &str, draft: TodoDraft) -> bool {
        let Some(t) = self.items.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        t.title = draft.title;
        t.due = draft.due;
        true
    }

    pub fn remove(&mut self, ids: &[String]) {
        self.items.retain(|t| !ids.contains(&t.id));
    }

    pub fn load(&mut self) -> Result<(), String> {
        self.items.clear();
        self.save_blocked = false;
        let path = self.path();
        if !path.exists() {
            return Ok(()); // first run
        }

        // Notepad and PowerShell 5 save UTF-8 with a BOM, which serde_json rejects.
        let parsed = fs::read(&path)
            .map_err(|e| format!("Failed to read to-dos file: {e}"))
            .and_then(|bytes| {
                match serde_json::from_slice::<Value>(
                    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes),
                ) {
                    Ok(Value::Object(root)) => Ok(root),
                    _ => Err("To-dos file is corrupted (not a JSON object).".to_string()),
                }
            });

        // Unreadable: move it aside so the next save can't overwrite it with an empty list.
        let root = match parsed {
            Ok(root) => root,
            Err(why) => {
                let backup = side_path(&path, "corrupt");
                let kept = fs::rename(&path, &backup).is_ok() || fs::copy(&path, &backup).is_ok();
                self.save_blocked = !kept;
                return Err(if kept {
                    format!("{why}\nThe original was kept as {}", backup.display())
                } else {
                    format!("{why}\nCould not back it up, so changes will not be saved.")
                });
            }
        };

        let list = root.get("todos");
        let mut dropped = usize::from(list.is_some_and(|v| !v.is_array()));
        if let Some(arr) = list.and_then(Value::as_array) {
            self.items = arr.iter().filter_map(todo_from_json).collect();
            dropped += arr.len() - self.items.len();
        }

        // Entries or fields the next save would drop: keep a copy of the original first.
        let newer = root
            .get("version")
            .and_then(Value::as_i64)
            .is_some_and(|v| v > STORAGE_VERSION);
        if (dropped > 0 || newer)
            && let Err(e) = fs::copy(&path, side_path(&path, "bak"))
        {
            self.save_blocked = true;
            return Err(format!(
                "The to-dos file has entries this version can't read and could not be backed up ({e}), so changes will not be saved."
            ));
        }
        Ok(())
    }

    pub fn save(&self) -> Result<(), String> {
        if self.save_blocked {
            return Err("Not saving to-dos: the existing file could not be read or backed up, and saving would overwrite it.".into());
        }
        let path = self.path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let root = json!({
            "version": STORAGE_VERSION,
            "todos": self.items.iter().map(todo_to_json).collect::<Vec<_>>(),
        });
        let mut text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
        text.push('\n');

        // Write, flush to disk, then rename, so a crash mid-save never leaves a truncated file.
        let tmp = path.with_extension("json.tmp");
        fs::File::create(&tmp)
            .and_then(|mut f| {
                f.write_all(text.as_bytes())?;
                f.sync_all()
            })
            .and_then(|_| fs::rename(&tmp, &path))
            .map_err(|e| {
                let _ = fs::remove_file(&tmp);
                format!("Failed to write to-dos file: {e}")
            })
    }
}
