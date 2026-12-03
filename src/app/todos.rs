// SPDX-License-Identifier: MIT
//! The To-do and Board tabs: the same to-dos as a checklist and as three columns.
//!
//! ```text
//!   To-do tab                        Board tab
//!   [ ] Pay rent      Due Friday     TO DO 1      | DOING 0 | DONE 1
//!   [x] ~~Buy milk~~                 Pay rent     |         | ~~Buy milk~~
//!                                    Doing ->     |         | <- Doing
//! ```

use super::{App, Message, Modal};
use crate::theme::{self as th, ButtonKind, Palette, pt};
use chrono::{Local, NaiveDate};
use iced::widget::text::Span;
use iced::widget::{
    Column, Text, button, checkbox, column, container, rich_text, row, scrollable, space, span,
    text, text_input,
};
use iced::{Alignment, Element, Font, Length, Padding, Task};
use remindme::model::Step;
use remindme::todo::{self, Status, Todo, TodoDraft};

const INPUT_ID: &str = "todo-input";
const COL_DUE: f32 = 150.0;
const BOARD_GAP: f32 = 12.0;

#[derive(Clone, Debug)]
pub enum TodoMsg {
    Input(String),
    Add,
    /// The checklist box: checked moves it to Done, unchecked back to To do.
    Check(String, bool),
    Shift(String, Step),
    Delete(String),
    ClearDone,
    DeleteConfirmed,
    /// The overlay's own add box, kept apart from the main window's.
    OverlayInput(String),
    OverlayAdd,
    /// A to-do read elsewhere (the calendar's day box), ready to add.
    AddDraft(TodoDraft),
    /// Opens the edit dialog.
    Edit(String),
    EditTitle(String),
    EditDue(String),
    EditSave,
}

pub(super) fn input_focus() -> Task<Message> {
    iced::widget::operation::focus(INPUT_ID)
}

/// A 1px hairline between rows and cards.
fn rule<'a>(p: Palette) -> Element<'a, Message> {
    container(space().height(1))
        .width(Length::Fill)
        .style(th::panel(p.rule, None, 0.0))
        .into()
}

impl App {
    // ---------- update ----------

    pub(super) fn on_todo(&mut self, m: TodoMsg) -> Task<Message> {
        match m {
            TodoMsg::Input(v) => {
                self.todo_input = v;
                self.todo_error = None;
            }
            TodoMsg::Add => return self.add_todo(),
            TodoMsg::OverlayInput(v) => self.overlay_todo_input = v,
            TodoMsg::OverlayAdd => return self.add_overlay_todo(),
            TodoMsg::Check(id, done) => {
                let status = if done { Status::Done } else { Status::Todo };
                if self.todos.set_status(&id, status) {
                    self.save_todos();
                }
            }
            TodoMsg::Shift(id, step) => {
                if self.todos.shift(&id, step) {
                    self.save_todos();
                }
            }
            TodoMsg::Delete(id) => {
                let Some(t) = self.todos.find(&id) else {
                    return Task::none();
                };
                let what = format!("\"{}\"", t.title);
                return self.show_modal(Modal::ConfirmTodoDelete {
                    ids: vec![id],
                    what,
                });
            }
            TodoMsg::ClearDone => {
                let ids: Vec<String> = self
                    .todos
                    .with_status(Status::Done)
                    .map(|t| t.id.clone())
                    .collect();
                let what = match ids.len() {
                    0 => return Task::none(),
                    1 => "the finished to-do".to_string(),
                    n => format!("all {n} finished to-dos"),
                };
                return self.show_modal(Modal::ConfirmTodoDelete { ids, what });
            }
            TodoMsg::DeleteConfirmed => {
                if let Some(Modal::ConfirmTodoDelete { ids, .. }) = self.modal.take() {
                    self.todos.remove(&ids);
                    self.save_todos();
                }
            }
            TodoMsg::AddDraft(draft) => {
                self.todos.add(draft);
                self.save_todos();
            }
            TodoMsg::Edit(id) => {
                let Some(t) = self.todos.find(&id) else {
                    return Task::none();
                };
                let form = Modal::EditTodo {
                    title: t.title.clone(),
                    due: todo::due_field_text(t.due),
                    error: None,
                    id,
                };
                return self.show_modal(form);
            }
            TodoMsg::EditTitle(v) => self.with_todo_edit(|title, _| *title = v),
            TodoMsg::EditDue(v) => self.with_todo_edit(|_, due| *due = v),
            TodoMsg::EditSave => self.save_todo_edit(),
        }
        Task::none()
    }

    /// Changes the open edit dialog's title or due field, clearing its error.
    fn with_todo_edit(&mut self, f: impl FnOnce(&mut String, &mut String)) {
        if let Some(Modal::EditTodo {
            title, due, error, ..
        }) = &mut self.modal
        {
            f(title, due);
            *error = None;
        }
    }

    /// Validates before closing, so a typo in the date doesn't lose the title edit.
    fn save_todo_edit(&mut self) {
        let Some(Modal::EditTodo {
            id,
            title,
            due,
            error,
        }) = &mut self.modal
        else {
            return;
        };

        match todo::parse_todo_edit(title, due, Local::now().date_naive()) {
            Err(e) => *error = Some(e),
            Ok(draft) => {
                let id = std::mem::take(id);
                self.modal = None;

                // Deleted while the dialog was open: nothing left to change.
                if self.todos.edit(&id, draft) {
                    self.save_todos();
                }
            }
        }
    }

    fn add_todo(&mut self) -> Task<Message> {
        if self.todo_input.trim().is_empty() {
            return input_focus();
        }

        // Inline error instead of a dialog, so the text can be fixed in place; typing clears it.
        match todo::parse_todo_input(&self.todo_input, Local::now().date_naive()) {
            Err(e) => self.todo_error = Some(e),
            Ok(draft) => {
                self.todos.add(draft);
                self.todo_input.clear();
                self.save_todos();
            }
        }
        input_focus()
    }

    /// The overlay's add box. Only an empty box fails to parse, and then there's nothing to add.
    fn add_overlay_todo(&mut self) -> Task<Message> {
        let today = Local::now().date_naive();
        let Ok(draft) = todo::parse_todo_input(&self.overlay_todo_input, today) else {
            return Task::none();
        };
        self.todos.add(draft);
        self.overlay_todo_input.clear();
        self.save_todos();
        super::overlay_todos::input_focus()
    }

    /// A failed save shows once no dialog is open (see `show_pending_save_error`).
    fn save_todos(&mut self) {
        if let Err(body) = self.todos.save() {
            self.pending_save_error = Some(body);
        }
    }

    // ---------- To-do tab ----------

    pub(super) fn todo_list_view(&self) -> Element<'_, Message> {
        let p = self.palette;
        let today = self.now.date_naive();

        // Open items first, finished ones crossed out at the bottom.
        let open = self
            .todos
            .items()
            .iter()
            .filter(|t| t.status != Status::Done);
        let done = self.todos.with_status(Status::Done);
        let list: Element<'_, Message> = if self.todos.items().is_empty() {
            self.todo_empty()
        } else {
            let rows = Column::with_children(open.chain(done).map(|t| self.todo_row(t, today)));
            container(
                scrollable(rows)
                    .style(th::scroll_style(p))
                    .height(Length::Fill),
            )
            .style(th::panel(p.surface, Some(p.border), 8.0))
            .padding(1)
            .into()
        };

        let mut body = column![list].spacing(10).height(Length::Fill);
        let done_count = self.todos.with_status(Status::Done).count();
        if done_count > 0 {
            let clear = button(text(format!("Clear done ({done_count})")).size(pt(10.0)))
                .padding([5, 10])
                .style(th::button_style(p, ButtonKind::RowAction))
                .on_press(Message::Todo(TodoMsg::ClearDone));
            body = body.push(row![space::horizontal(), clear]);
        }
        body.push(self.todo_dock()).into()
    }

    fn todo_empty(&self) -> Element<'_, Message> {
        container(
            column![
                text("Nothing to do").size(pt(11.0)).font(th::SEMIBOLD),
                text("Type a to-do below and press Enter.\nPay rent due Friday  ·  Call the bank  ·  Send report by Dec 12")
                    .color(self.palette.muted)
                    .align_x(Alignment::Center),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .into()
    }

    fn todo_row<'a>(&self, t: &'a Todo, today: NaiveDate) -> Element<'a, Message> {
        let p = self.palette;
        let id = t.id.clone();
        let tick = checkbox(t.status == Status::Done)
            .size(16)
            .style(th::checkbox_style(p, false))
            .on_toggle(move |v| Message::Todo(TodoMsg::Check(id.clone(), v)));

        let mut info = column![self.todo_title(t)].spacing(2).width(Length::Fill);
        if t.status == Status::Doing {
            info = info.push(text("Doing").size(pt(10.0)).color(p.muted));
        }

        let cells = row![
            tick,
            info,
            self.due_label(t, today)
                .width(COL_DUE)
                .align_x(Alignment::End),
            self.edit_button(t),
            self.delete_button(t),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .padding(Padding {
            top: 10.0,
            right: 8.0,
            bottom: 10.0,
            left: 16.0,
        });
        column![cells, rule(p)].into()
    }

    /// The title, crossed out and muted once done.
    fn todo_title<'a>(&self, t: &'a Todo) -> Element<'a, Message> {
        let p = self.palette;
        let done = t.status == Status::Done;
        rich_text![
            span::<(), Font>(t.title.as_str())
                .strikethrough(done)
                .color(if done { p.muted } else { p.text })
                .font(th::SEMIBOLD)
        ]
        .size(pt(11.0))
        .into()
    }

    /// "Due Friday" in Slate; due or overdue and still open in Due Amber.
    fn due_label<'a>(&self, t: &Todo, today: NaiveDate) -> Text<'a> {
        let p = self.palette;
        let Some(due) = t.due else {
            return text("");
        };
        let hot = todo::is_due(t, today);
        text(todo::due_text(due, today))
            .size(pt(10.0))
            .font(if hot { th::SEMIBOLD } else { Font::DEFAULT })
            .color(if hot { p.due_text } else { p.muted })
    }

    fn edit_button<'a>(&self, t: &Todo) -> Element<'a, Message> {
        button(text("Edit").size(pt(10.0)))
            .padding([5, 10])
            .style(th::button_style(self.palette, ButtonKind::RowAction))
            .on_press(Message::Todo(TodoMsg::Edit(t.id.clone())))
            .into()
    }

    fn delete_button<'a>(&self, t: &Todo) -> Element<'a, Message> {
        button(text("Delete").size(pt(10.0)))
            .padding([5, 10])
            .style(th::button_style(self.palette, ButtonKind::RowDanger))
            .on_press(Message::Todo(TodoMsg::Delete(t.id.clone())))
            .into()
    }

    /// Input, Add button and the "Adds ..." preview, shared by both tabs.
    fn todo_dock(&self) -> Element<'_, Message> {
        let p = self.palette;
        let input = text_input(
            "What needs doing? e.g. Pay rent due Friday",
            &self.todo_input,
        )
        .id(INPUT_ID)
        .on_input(|v| Message::Todo(TodoMsg::Input(v)))
        .on_submit(Message::Todo(TodoMsg::Add))
        .padding([7, 10])
        .style(th::input_style(p));
        let add = button(text("Add").font(th::SEMIBOLD))
            .padding([8, 20])
            .style(th::button_style(p, ButtonKind::Primary))
            .on_press(Message::Todo(TodoMsg::Add));

        let hint: Element<'_, Message> = match &self.todo_error {
            Some(e) => text(e.clone()).size(pt(9.0)).color(p.danger).into(),
            None => rich_text(self.todo_preview())
                .size(pt(9.0))
                .color(p.muted)
                .into(),
        };
        column![space().height(4), row![input, add].spacing(8), hint]
            .spacing(10)
            .into()
    }

    /// "Adds **Pay rent** · Due Friday", or how to give a date while the box is empty.
    fn todo_preview(&self) -> Vec<Span<'static, (), Font>> {
        let today = self.now.date_naive();
        let Ok(draft) = todo::parse_todo_input(&self.todo_input, today) else {
            return vec![span(
                "End with \"due Friday\" or \"by Dec 12\" to give it a date.",
            )];
        };
        let when = draft
            .due
            .map_or_else(|| "No date".to_string(), |d| todo::due_text(d, today));
        vec![
            span("Adds "),
            span(draft.title).font(th::BOLD),
            span(format!("  ·  {when}")),
        ]
    }

    // ---------- Board tab ----------

    pub(super) fn kanban_view(&self) -> Element<'_, Message> {
        let today = self.now.date_naive();
        let columns = Status::ALL
            .into_iter()
            .map(|s| self.kanban_column(s, today));
        column![
            row(columns).spacing(BOARD_GAP).height(Length::Fill),
            self.todo_dock()
        ]
        .spacing(10)
        .height(Length::Fill)
        .into()
    }

    fn kanban_column(&self, status: Status, today: NaiveDate) -> Element<'_, Message> {
        let p = self.palette;
        let cards: Vec<&Todo> = self.todos.with_status(status).collect();
        let caps = |s: String| text(s).size(pt(8.0)).font(th::BOLD).color(p.muted);
        let header = row![
            caps(status.label().to_uppercase()),
            caps(cards.len().to_string())
        ]
        .spacing(6)
        .padding(Padding {
            left: 4.0,
            ..Padding::ZERO
        });

        let body: Element<'_, Message> = if cards.is_empty() {
            container(text("Nothing here").size(pt(10.0)).color(p.muted))
                .center(Length::Fill)
                .into()
        } else {
            scrollable(Column::with_children(
                cards.into_iter().map(|t| self.kanban_card(t, today)),
            ))
            .style(th::scroll_style(p))
            .height(Length::Fill)
            .into()
        };
        let panel = container(body)
            .style(th::panel(p.surface, Some(p.border), 8.0))
            .padding(1)
            .width(Length::Fill)
            .height(Length::Fill);

        column![header, panel]
            .spacing(6)
            .width(Length::FillPortion(1))
            .into()
    }

    /// Title and Delete, the due date, then buttons naming the column each one moves to.
    fn kanban_card<'a>(&self, t: &'a Todo, today: NaiveDate) -> Element<'a, Message> {
        let p = self.palette;
        let mut info = column![self.todo_title(t)].spacing(4).width(Length::Fill);
        if t.due.is_some() {
            info = info.push(self.due_label(t, today));
        }

        let shift = |label: String, step: Step| {
            button(text(label).size(pt(10.0)))
                .padding([5, 10])
                .style(th::button_style(p, ButtonKind::RowAction))
                .on_press(Message::Todo(TodoMsg::Shift(t.id.clone(), step)))
        };
        let mut moves = row![].spacing(2);
        if let Some(back) = t.status.neighbour(Step::Back) {
            moves = moves.push(shift(format!("← {}", back.label()), Step::Back));
        }
        moves = moves.push(space::horizontal());
        if let Some(next) = t.status.neighbour(Step::Forward) {
            moves = moves.push(shift(format!("{} →", next.label()), Step::Forward));
        }

        let card = column![
            row![info, self.edit_button(t), self.delete_button(t)].spacing(2),
            moves.align_y(Alignment::Center)
        ]
        .spacing(6);
        column![
            container(card).padding(Padding {
                top: 10.0,
                right: 6.0,
                bottom: 6.0,
                left: 12.0,
            }),
            rule(p)
        ]
        .into()
    }
}
