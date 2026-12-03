// SPDX-License-Identifier: MIT
//! RemindMe core: parsing, scheduling, storage, to-dos, calendar and update rules. No UI code lives here.

pub mod calendar;
pub mod edit;
pub mod greetings;
pub mod model;
pub mod parser;
pub mod schedule;
pub mod store;
pub mod text_fit;
pub mod time_format;
pub mod todo;
pub mod update;
pub mod weekday;

pub const APP_NAME: &str = "RemindMe";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
