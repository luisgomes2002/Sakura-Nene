//! O que roda ao iniciar e a cada minuto: cartões que faltaram e lembretes vencidos.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};

use super::messenger::Discord;
use crate::announcement::repo::Announcements;
use crate::announcement::service as announcement;
use crate::meeting::repo::Meetings;
use crate::meeting::service as meeting;
use crate::request::repo::Repo;
use crate::request::service::{self as request, Memory};

pub struct Routine {
    discord: Discord,
    /// Só o que foi criado antes disto é republicado, para não correr contra um envio em curso.
    started_at: DateTime<Utc>,
    requests: Repo,
    announcements: Announcements,
    meetings: Meetings,
    memory: Memory,
    published_cards: HashMap<(i64, i64), i64>,
    published_meetings: HashMap<(i64, i64), i64>,
    reminded_guests: HashSet<(i64, i64)>,
}

impl Routine {
    pub fn new(repo: Repo, discord: Discord, started_at: DateTime<Utc>) -> Routine {
        Routine {
            discord,
            started_at,
            announcements: Announcements::new(&repo),
            meetings: Meetings::new(&repo),
            requests: repo,
            memory: Memory::default(),
            published_cards: HashMap::new(),
            published_meetings: HashMap::new(),
            reminded_guests: HashSet::new(),
        }
    }

    /// Uma volta. A falha de uma parte não impede as outras.
    pub async fn tick(&mut self, now: DateTime<Utc>) {
        self.requests(now).await;
        self.announcements().await;
        self.meetings(now).await;
    }

    async fn requests(&mut self, now: DateTime<Utc>) {
        let republishing = request::republish_pending(
            &self.requests,
            &self.discord,
            self.started_at,
            &mut self.memory,
        );
        if let Err(error) = republishing.await {
            tracing::error!(%error, "não li os pedidos sem cartão");
        }
        let reminding =
            request::send_reminders(&self.requests, &self.discord, now, &mut self.memory);
        if let Err(error) = reminding.await {
            tracing::error!(%error, "não li os lembretes");
        }
    }

    async fn announcements(&mut self) {
        let republishing = announcement::republish_pending(
            &self.announcements,
            &self.discord,
            self.started_at,
            &mut self.published_cards,
        );
        if let Err(error) = republishing.await {
            tracing::error!(%error, "não li os comunicados sem cartão");
        }
    }

    async fn meetings(&mut self, now: DateTime<Utc>) {
        let republishing = meeting::republish_pending(
            &self.meetings,
            &self.discord,
            self.started_at,
            now,
            &mut self.published_meetings,
        );
        if let Err(error) = republishing.await {
            tracing::error!(%error, "não li as reuniões sem cartão");
        }
        let reminding = meeting::send_reminders(
            &self.meetings,
            &self.discord,
            now,
            &mut self.reminded_guests,
        );
        if let Err(error) = reminding.await {
            tracing::error!(%error, "não li os lembretes de reunião");
        }
    }
}
