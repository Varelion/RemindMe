// SPDX-License-Identifier: MIT
//! The Calendar tab: a month grid of reminders and dated to-dos, and the picked day's list.
//!
//! ```text
//!   Previous  December 2026  Next             Today
//!   MON  TUE  WED  THU  FRI  SAT  SUN     | Wednesday, December 2
//!   30    1   [2]   3    4    5    6      | 7:00 AM  Stand up
//!         Rent       ...                  | To-do    Pay rent
//! ```

use super::todos::TodoMsg;
use super::{App, Message, elide};
use crate::theme::{self as th, ButtonKind, pt};
use chrono::{Datelike, Local, NaiveDate};
use iced::widget::text::Span;
use iced::widget::{
    Column, button, checkbox, column, container, rich_text, row, scrollable, space, span, text,
    text_input,
};
use iced::{Alignment, Element, Font, Length, Task};
use remindme::calendar::{self, DayDraft, DayEntry, EntryKind};
use remindme::model::Step;
use remindme::time_format::{format_clock_time, hm_time};
use remindme::todo::Status;

const WEEKDAY_CAPS: [&str; 7] = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
const DAY_LIST_WIDTH: f32 = 320.0;
const DAY_INPUT_ID: &str = "calendar-day-input";
const GRID_GAP: f32 = 4.0;
/// Titles a day cell shows before "+N more".
const CELL_TITLES: usize = 2;
const CELL_TITLE_CHARS: usize = 16;
const ENTRY_WHEN_WIDTH: f32 = 72.0;

#[derive(Clone, Debug)]
pub enum CalendarMsg {
    Month(Step),
    Today,
    Pick(NaiveDate),
    /// The add box under the picked day's list.
    Input(String),
    Add,
}

fn input_focus() -> Task<Message> {
    iced::widget::operation::focus(DAY_INPUT_ID)
}

impl App {
    pub(super) fn on_calendar(&mut self, m: CalendarMsg) -> Task<Message> {
        match m {
            CalendarMsg::Month(step) => self.month = calendar::shift_month(self.month, step),
            CalendarMsg::Today => {
                let today = Local::now().date_naive();
                self.month = calendar::month_start(today);
                self.pick(today);
            }
            // A day from the next or previous month opens that month.
            CalendarMsg::Pick(day) => {
                self.month = calendar::month_start(day);
                self.pick(day);
                return input_focus();
            }
            CalendarMsg::Input(v) => {
                self.day_input = v;
                self.day_error = None;
            }
            CalendarMsg::Add => return self.add_on_day(),
        }
        Task::none()
    }

    /// A new day: an error about the old one no longer applies.
    fn pick(&mut self, day: NaiveDate) {
        self.picked_day = day;
        self.day_error = None;
    }

    /// "Dentist at 3pm" adds a reminder on the picked day; anything else a to-do due then.
    fn add_on_day(&mut self) -> Task<Message> {
        if self.day_input.trim().is_empty() {
            return input_focus();
        }

        match calendar::parse_day_input(&self.day_input, self.picked_day, Local::now()) {
            // Inline, so the text can be fixed in place; typing clears it.
            Err(e) => {
                self.day_error = Some(e);
                input_focus()
            }
            Ok(DayDraft::Todo(draft)) => {
                self.day_input.clear();
                let add = Task::done(Message::Todo(TodoMsg::AddDraft(draft)));
                Task::batch([add, input_focus()])
            }
            Ok(DayDraft::Reminder(r)) => {
                self.day_input.clear();
                let close = self.upsert(r);
                Task::batch([close, self.commit(), input_focus()])
            }
        }
    }

    pub(super) fn calendar_view(&self, compact: bool) -> Element<'_, Message> {
        let p = self.palette;
        let nav = |label: &'static str, m: CalendarMsg| {
            button(text(label).size(pt(10.0)))
                .padding([6, 12])
                .style(th::button_style(p, ButtonKind::Normal))
                .on_press(Message::Calendar(m))
        };
        let header = row![
            nav("Previous", CalendarMsg::Month(Step::Back)),
            text(self.month.format("%B %Y").to_string())
                .size(pt(13.0))
                .font(th::SEMIBOLD),
            nav("Next", CalendarMsg::Month(Step::Forward)),
            iced::widget::space::horizontal(),
            nav("Today", CalendarMsg::Today),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let month = self.month_grid().width(Length::Fill).height(Length::Fill);
        let body: Element<'_, Message> = if compact {
            column![
                month.height(Length::FillPortion(3)),
                self.day_list().height(Length::FillPortion(2))
            ]
            .spacing(12)
            .into()
        } else {
            row![month, self.day_list().width(DAY_LIST_WIDTH)]
                .spacing(16)
                .into()
        };
        column![header, body].spacing(12).into()
    }

    fn month_grid(&self) -> Column<'_, Message> {
        let p = self.palette;
        let today = self.now.date_naive();
        let weeks = calendar::month_weeks(self.month);
        let (Some(first), Some(last)) = (weeks.first(), weeks.last()) else {
            return column![];
        };
        let entries =
            calendar::entries_by_day(&self.store.items, self.todos.items(), first[0], last[6]);

        let caps = row(WEEKDAY_CAPS.map(|d| {
            text(d)
                .size(pt(8.0))
                .font(th::BOLD)
                .color(p.muted)
                .width(Length::FillPortion(1))
                .into()
        }))
        .spacing(GRID_GAP);

        let rows = weeks.iter().map(|week| {
            row(week.iter().map(|day| {
                let list = entries.get(day).map(Vec::as_slice).unwrap_or_default();
                self.day_cell(*day, list, today)
            }))
            .spacing(GRID_GAP)
            .height(Length::FillPortion(1))
            .into()
        });
        column![
            caps,
            Column::with_children(rows)
                .spacing(GRID_GAP)
                .height(Length::Fill)
        ]
        .spacing(6)
    }

    /// Day number (bold and underlined for today), then the first titles and "+N more".
    fn day_cell(
        &self,
        day: NaiveDate,
        entries: &[DayEntry],
        today: NaiveDate,
    ) -> Element<'_, Message> {
        let p = self.palette;
        let in_month = day.month() == self.month.month();
        let is_today = day == today;
        let number = rich_text![
            span::<(), Font>(day.day().to_string())
                .font(if is_today { th::BOLD } else { Font::DEFAULT })
                .underline(is_today)
                .color(if in_month { p.text } else { p.muted })
        ]
        .size(pt(10.0));

        let mut cell = column![number].spacing(2);
        for e in entries.iter().take(CELL_TITLES) {
            cell = cell.push(
                rich_text![
                    span::<(), Font>(elide(&e.title, CELL_TITLE_CHARS))
                        .strikethrough(e.kind == EntryKind::Todo(Status::Done))
                ]
                .size(pt(8.0))
                .color(p.muted),
            );
        }
        if entries.len() > CELL_TITLES {
            cell = cell.push(
                text(format!("+{} more", entries.len() - CELL_TITLES))
                    .size(pt(8.0))
                    .color(p.muted),
            );
        }

        let kind = if day == self.picked_day {
            ButtonKind::DayPicked
        } else {
            ButtonKind::Day
        };
        button(cell)
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .padding([4, 6])
            .style(th::button_style(p, kind))
            .on_press(Message::Calendar(CalendarMsg::Pick(day)))
            .into()
    }

    /// Everything on the picked day: reminders with their time, then to-dos.
    fn day_list(&self) -> iced::widget::Container<'_, Message> {
        let p = self.palette;
        let day = self.picked_day;
        let entries = calendar::entries_by_day(&self.store.items, self.todos.items(), day, day)
            .remove(&day)
            .unwrap_or_default();

        let body: Element<'_, Message> = if entries.is_empty() {
            text("Nothing on this day.")
                .size(pt(10.0))
                .color(p.muted)
                .into()
        } else {
            Column::with_children(entries.into_iter().map(|e| self.entry_row(e)))
                .spacing(6)
                .into()
        };

        let input = text_input(
            &format!("Add to {}…", day.format("%b %-d")),
            &self.day_input,
        )
        .id(DAY_INPUT_ID)
        .on_input(|v| Message::Calendar(CalendarMsg::Input(v)))
        .on_submit(Message::Calendar(CalendarMsg::Add))
        .size(pt(10.0))
        .padding([6, 8])
        .style(th::input_style(p));
        let hint: Element<'_, Message> = match &self.day_error {
            Some(e) => text(e.clone()).size(pt(9.0)).color(p.danger).into(),
            None => rich_text(self.day_preview())
                .size(pt(9.0))
                .color(p.muted)
                .into(),
        };

        container(
            column![
                text(day.format("%A, %B %-d").to_string())
                    .size(pt(11.0))
                    .font(th::SEMIBOLD),
                scrollable(body)
                    .style(th::scroll_style(p))
                    .height(Length::Fill),
                input,
                hint,
            ]
            .spacing(10),
        )
        .padding(12)
        .style(th::panel(p.surface, Some(p.border), 8.0))
    }

    /// What Enter in the day box would add, or how to use it while it's empty.
    fn day_preview(&self) -> Vec<Span<'static, (), Font>> {
        let draft = calendar::parse_day_input(&self.day_input, self.picked_day, self.now);
        match draft {
            Ok(DayDraft::Reminder(r)) => vec![
                span("Adds reminder "),
                span(r.title).font(th::BOLD),
                span(format!("  ·  {}", format_clock_time(&r.next))),
            ],
            Ok(DayDraft::Todo(t)) => vec![span("Adds to-do "), span(t.title).font(th::BOLD)],
            Err(_) if self.day_input.trim().is_empty() => vec![span(
                "\"Dentist at 3pm\" adds a reminder; anything else, a to-do.",
            )],
            Err(e) => vec![span(e)],
        }
    }

    /// Time (or a to-do's tick box) and title, then Edit and Delete under it.
    fn entry_row(&self, e: DayEntry) -> Element<'_, Message> {
        let p = self.palette;
        let done = e.kind == EntryKind::Todo(Status::Done);
        let lead: Element<'_, Message> = match e.kind {
            EntryKind::Reminder => text(e.time.map(hm_time).unwrap_or_default())
                .size(pt(10.0))
                .color(p.muted)
                .into(),
            EntryKind::Todo(status) => {
                let id = e.id.clone();
                checkbox(done)
                    .label(if status == Status::Todo {
                        "To-do"
                    } else {
                        status.label()
                    })
                    .size(14)
                    .text_size(pt(10.0))
                    .style(th::checkbox_style(p, true))
                    .on_toggle(move |v| Message::Todo(TodoMsg::Check(id.clone(), v)))
                    .into()
            }
        };

        // Repeating reminders show on many days; Edit and Delete act on the reminder itself.
        let (edit, delete) = match e.kind {
            EntryKind::Reminder => (Message::Edit(e.id.clone()), Message::Delete(e.id)),
            EntryKind::Todo(_) => (
                Message::Todo(TodoMsg::Edit(e.id.clone())),
                Message::Todo(TodoMsg::Delete(e.id)),
            ),
        };
        let action = |label: &'static str, kind: ButtonKind, m: Message| {
            button(text(label).size(pt(9.0)))
                .padding([3, 8])
                .style(th::button_style(p, kind))
                .on_press(m)
        };

        let title = rich_text![
            span::<(), Font>(e.title)
                .strikethrough(done)
                .color(if done { p.muted } else { p.text })
        ]
        .size(pt(10.0))
        .width(Length::Fill);
        column![
            row![container(lead).width(ENTRY_WHEN_WIDTH), title].spacing(8),
            row![
                space::horizontal(),
                action("Edit", ButtonKind::RowAction, edit),
                action("Delete", ButtonKind::RowDanger, delete),
            ]
            .spacing(2),
        ]
        .spacing(2)
        .into()
    }
}
