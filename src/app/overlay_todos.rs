// SPDX-License-Identifier: MIT
//! The overlay's to-do section, under its reminders: tick off, move between columns, add.
//!
//! ```text
//!   | Stand up                 12:04 |   reminders (app.rs)
//!   |--------------------------------|
//!   | TO-DO  3                       |
//!   | [ ] Pay rent               →   |
//!   |     Due Friday                 |
//!   | [ ] Report             ←   →   |
//!   |     Doing                      |
//!   | [ Add a to-do…               ] |
//! ```
//! The overlay window hugs its content, so every part has a fixed height, summed in
//! `overlay_todos_height`. Change a height here and it changes there too.

use super::todos::TodoMsg;
use super::{App, Message, OVERLAY_WIDTH, elide};
use crate::theme::{self as th, ButtonKind, pt};
use iced::widget::{
    Column, button, checkbox, column, container, rich_text, row, space, span, text, text_input,
};
use iced::{Alignment, Element, Font, Length, Task};
use remindme::model::Step;
use remindme::todo::{self, Status, Todo};

const INPUT_ID: &str = "overlay-todo-input";
const MAX_ROWS: usize = 6;
const RULE_H: f32 = 1.0;
const HEADER_H: f32 = 26.0;
const ROW_H: f32 = 30.0;
/// A row with a second line ("Doing · Due Friday").
const ROW_META_H: f32 = 44.0;
const MORE_H: f32 = 22.0;
const INPUT_H: f32 = 40.0;
const TITLE_PX: f32 = 13.0;
const CHECK_PX: f32 = 13.0;
/// Panel padding, border, checkbox, gaps and two arrow buttons.
const ROW_CHROME_PX: f32 = 28.0 + 2.0 + CHECK_PX + 3.0 * 6.0 + 2.0 * 24.0;

impl App {
    /// Open to-dos first; done ones, crossed out, fill any rows left.
    fn overlay_todos(&self) -> impl Iterator<Item = &Todo> {
        let open = self
            .todos
            .items()
            .iter()
            .filter(|t| t.status != Status::Done);
        open.chain(self.todos.with_status(Status::Done))
            .take(MAX_ROWS)
    }

    fn hidden_open_todos(&self) -> usize {
        let open = self
            .todos
            .items()
            .iter()
            .filter(|t| t.status != Status::Done)
            .count();
        open.saturating_sub(MAX_ROWS)
    }

    /// "Doing · Due Friday"; empty for a plain To do item with no date.
    fn overlay_meta(&self, t: &Todo) -> String {
        let today = self.now.date_naive();
        let status = (t.status == Status::Doing).then(|| Status::Doing.label().to_string());
        let due = t.due.map(|d| todo::due_text(d, today));
        status
            .into_iter()
            .chain(due)
            .collect::<Vec<_>>()
            .join(" · ")
    }

    fn overlay_row_h(&self, t: &Todo) -> f32 {
        if self.overlay_meta(t).is_empty() {
            ROW_H
        } else {
            ROW_META_H
        }
    }

    /// Exact height of the section, rule above it included.
    pub(super) fn overlay_todos_height(&self) -> f32 {
        let rows: Vec<f32> = self
            .overlay_todos()
            .map(|t| self.overlay_row_h(t))
            .collect();
        let rules = rows.len().saturating_sub(1) as f32 * RULE_H;
        let more = if self.hidden_open_todos() > 0 {
            MORE_H
        } else {
            0.0
        };
        RULE_H + HEADER_H + rows.iter().sum::<f32>() + rules + more + INPUT_H
    }

    pub(super) fn overlay_todo_section(&self) -> Element<'_, Message> {
        let p = self.palette;
        let board_rule = || {
            container(space().height(RULE_H))
                .width(Length::Fill)
                .style(th::panel(p.board_raised, None, 0.0))
        };
        let caps = |s: String| text(s).size(pt(8.0)).font(th::BOLD).color(p.board_muted);

        let open = self
            .todos
            .items()
            .iter()
            .filter(|t| t.status != Status::Done)
            .count();
        let header = container(row![caps("TO-DO".into()), caps(open.to_string())].spacing(6))
            .height(HEADER_H)
            .align_y(Alignment::Center);

        let mut col = Column::new().push(board_rule()).push(header);
        for (i, t) in self.overlay_todos().enumerate() {
            if i > 0 {
                col = col.push(board_rule());
            }
            col = col.push(self.overlay_todo_row(t));
        }

        let hidden = self.hidden_open_todos();
        if hidden > 0 {
            col = col.push(
                container(
                    text(format!("+{hidden} more"))
                        .size(pt(8.0))
                        .color(p.board_muted),
                )
                .height(MORE_H)
                .align_y(Alignment::Center),
            );
        }

        let input = text_input("Add a to-do…", &self.overlay_todo_input)
            .id(INPUT_ID)
            .on_input(|v| Message::Todo(TodoMsg::OverlayInput(v)))
            .on_submit(Message::Todo(TodoMsg::OverlayAdd))
            .size(TITLE_PX)
            .padding([5, 8])
            .style(th::board_input_style(p));
        col.push(container(input).height(INPUT_H).align_y(Alignment::Center))
            .into()
    }

    fn overlay_todo_row<'a>(&self, t: &'a Todo) -> Element<'a, Message> {
        let p = self.palette;
        let done = t.status == Status::Done;
        let id = t.id.clone();
        let tick = checkbox(done)
            .size(CHECK_PX)
            .style(th::board_checkbox_style(p))
            .on_toggle(move |v| Message::Todo(TodoMsg::Check(id.clone(), v)));

        // One line, ellipsized to the room the arrows leave.
        let chars = ((OVERLAY_WIDTH - ROW_CHROME_PX) / (TITLE_PX * 0.55)) as usize;
        let title = rich_text![
            span::<(), Font>(elide(&t.title, chars))
                .strikethrough(done)
                .color(if done { p.board_muted } else { p.board_text })
        ]
        .size(TITLE_PX);
        let mut info = column![title].spacing(2).width(Length::Fill);
        let meta = self.overlay_meta(t);
        if !meta.is_empty() {
            info = info.push(text(meta).size(pt(8.0)).color(p.board_muted));
        }

        // Arrows move between board columns; the main window's Board tab names them.
        let arrow = |label: &'static str, step: Step| {
            button(text(label).size(pt(9.0)))
                .padding([1, 6])
                .style(th::button_style(p, ButtonKind::Board))
                .on_press(Message::Todo(TodoMsg::Shift(t.id.clone(), step)))
        };
        let mut cells = row![tick, info].spacing(6).align_y(Alignment::Center);
        if t.status.neighbour(Step::Back).is_some() {
            cells = cells.push(arrow("←", Step::Back));
        }
        if t.status.neighbour(Step::Forward).is_some() {
            cells = cells.push(arrow("→", Step::Forward));
        }

        container(cells)
            .height(self.overlay_row_h(t))
            .align_y(Alignment::Center)
            .into()
    }
}

pub(super) fn input_focus() -> Task<Message> {
    iced::widget::operation::focus(INPUT_ID)
}
