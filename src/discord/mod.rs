pub mod announcement;
pub mod commands;
pub mod events;
pub mod ids;
pub mod meeting;
pub mod messages;
pub mod messenger;
pub mod routine;
pub mod texts;

#[cfg(test)]
mod message_tests;

use crate::config::Config;
use crate::request::repo::Repo;

pub type BotError = Box<dyn std::error::Error + Send + Sync>;

/// O que comandos e eventos enxergam.
pub struct BotData {
    pub config: Config,
    pub repo: Repo,
}
