//! The tools of an agent, by topic.

mod answer;
mod attack;
mod cast;
mod change_hp;
mod chat;
mod check;
mod end_turn;
mod give;
mod growth;
mod look;
mod reference;
mod roll;
mod short;
pub(super) mod spend_turn;
mod use_up;
mod wait;

pub(super) use chat::{Said, said};
pub(super) use look::{clock, people_by_name, things_by_name};
