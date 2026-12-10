//! Casos de uso. O banco é a fonte da verdade; o Discord vem depois do que foi gravado.

use std::collections::{HashMap, HashSet};
use std::future::Future;

use chrono::{DateTime, Utc};
use tracing::warn;

use super::domain::{
    channels, recipients, Actor, Announcement, Audience, Denied, Recipient, TeamMember,
};
use super::input::Input;
use super::repo::{Announcements, NewAnnouncement};
use crate::config::Area;
use crate::request::domain::is_team_member;
use crate::request::service::Failure;

/// Teto para o redesenho não correr atrás de cliques sem fim.
const MAX_REDRAWS: usize = 3;

/// Tudo o que os comunicados pedem ao Discord.
pub trait AnnouncementMessenger: Send + Sync {
    /// Todos os membros do servidor. Erro se a leitura não vier completa.
    fn members(&self) -> impl Future<Output = Result<Vec<TeamMember>, Failure>> + Send;
    fn publish(
        &self,
        announcement: &Announcement,
        channel_id: i64,
    ) -> impl Future<Output = Result<i64, Failure>> + Send;
    fn update(
        &self,
        announcement: &Announcement,
        channel_id: i64,
        message_id: i64,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
    fn delete(
        &self,
        channel_id: i64,
        message_id: i64,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
    fn nudge(
        &self,
        announcement: &Announcement,
        user_id: i64,
        channel_id: i64,
        message_id: i64,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
}

/// O que a pessoa pediu para enviar.
pub struct Draft {
    pub server_id: i64,
    pub author_id: i64,
    pub roles: Vec<i64>,
    pub audience: Audience,
    pub input: Input,
    pub now: DateTime<Utc>,
}

#[derive(Debug)]
pub enum SendError {
    NotInTeam,
    NoRecipients,
    Limit,
    Members,
    Publishing,
    Database(sqlx::Error),
}

#[derive(Debug)]
pub enum ActionError {
    Missing,
    Denied(Denied),
    Members,
    Database(sqlx::Error),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reading {
    Recorded,
    AlreadyRead,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Nudge {
    pub notified: usize,
    pub blocked: Vec<i64>,
    /// Quem ficou de fora porque o cartão do canal ainda não foi gravado.
    pub without_card: usize,
}

pub async fn send<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    areas: &[Area],
    announcements_channel_id: i64,
    draft: Draft,
) -> Result<Announcement, SendError> {
    if !is_team_member(&draft.roles, areas) {
        return Err(SendError::NotInTeam);
    }
    let members = messenger.members().await.map_err(|Failure(error)| {
        warn!(%error, "não li os membros");
        SendError::Members
    })?;
    let people = recipients(
        &draft.audience,
        &members,
        areas,
        announcements_channel_id,
        draft.author_id,
    );
    if people.is_empty() {
        return Err(SendError::NoRecipients);
    }
    let new_item = NewAnnouncement {
        server_id: draft.server_id,
        channels: channels(&draft.audience, areas, announcements_channel_id),
        audience: draft.audience,
        author_id: draft.author_id,
        input: draft.input,
        recipients: people,
        created_at: draft.now,
    };
    let announcement = repo
        .insert(&new_item)
        .await
        .map_err(SendError::Database)?
        .ok_or(SendError::Limit)?;
    publish_all(repo, messenger, &announcement, &new_item.channels).await?;
    Ok(announcement)
}

pub async fn confirm_read<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    server_id: i64,
    id: i64,
    user_id: i64,
    now: DateTime<Utc>,
) -> Result<Reading, ActionError> {
    let announcement = find(repo, server_id, id).await?;
    let is_recipient = repo
        .is_recipient(id, user_id)
        .await
        .map_err(ActionError::Database)?;
    if let Err(denied) = announcement.can_read(is_recipient) {
        return Err(deny(repo, messenger, &announcement, denied).await);
    }
    let first = repo
        .mark_as_read(id, user_id, now)
        .await
        .map_err(ActionError::Database)?;
    let current = find(repo, server_id, id).await?;
    if first {
        update(repo, messenger, &current).await;
        return Ok(Reading::Recorded);
    }
    // Cancelado entre a leitura e a gravação, ou já tinha lido.
    match current.can_read(true) {
        Ok(()) => Ok(Reading::AlreadyRead),
        Err(denied) => Err(deny(repo, messenger, &current, denied).await),
    }
}

/// O comunicado e os ids de quem ainda não leu.
pub async fn who_is_missing<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    server_id: i64,
    id: i64,
    actor: Actor,
) -> Result<(Announcement, Vec<i64>), ActionError> {
    let mut announcement = find(repo, server_id, id).await?;
    announcement
        .can_manage(&actor)
        .map_err(ActionError::Denied)?;
    // Sem a lista de membros, mostra o que está gravado.
    if let Some(members) = load_members(messenger).await {
        announcement = drop_who_left(repo, messenger, announcement, &members).await?;
    }
    let missing = repo.pending(id).await.map_err(ActionError::Database)?;
    let ids = missing.iter().map(|person| person.user_id).collect();
    Ok((announcement, ids))
}

pub async fn nudge<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    server_id: i64,
    id: i64,
    actor: Actor,
    now: DateTime<Utc>,
) -> Result<Nudge, ActionError> {
    let announcement = find(repo, server_id, id).await?;
    if let Err(denied) = announcement.can_nudge(&actor, now) {
        return Err(deny(repo, messenger, &announcement, denied).await);
    }
    let members = load_members(messenger).await.ok_or(ActionError::Members)?;
    let announcement = drop_who_left(repo, messenger, announcement, &members).await?;
    let missing = repo.pending(id).await.map_err(ActionError::Database)?;
    if missing.is_empty() {
        return Ok(Nudge::default());
    }
    // Sem cartão publicado não há para onde apontar: a republicação resolve.
    let cards = repo.cards(id).await.map_err(ActionError::Database)?;
    let total = missing.len();
    let reachable: Vec<(Recipient, i64)> = missing
        .into_iter()
        .filter_map(|person| {
            let card = cards.iter().find(|c| c.channel_id == person.channel_id)?;
            Some((person, card.message_id?))
        })
        .collect();
    let mut outcome = Nudge {
        without_card: total - reachable.len(),
        ..Nudge::default()
    };
    if reachable.is_empty() {
        return Ok(outcome);
    }
    // Marca antes de enviar: dois cliques não cobram duas vezes.
    let won = repo
        .mark_nudged(id, now)
        .await
        .map_err(ActionError::Database)?;
    if !won {
        let current = find(repo, server_id, id).await?;
        let denied = current.can_nudge(&actor, now).err();
        let denied = denied.unwrap_or(Denied::NudgeLater(now));
        return Err(deny(repo, messenger, &current, denied).await);
    }
    for (person, message_id) in reachable {
        let sending = messenger.nudge(&announcement, person.user_id, person.channel_id, message_id);
        if log_failure(id, "cobrança", sending.await) {
            outcome.notified += 1;
        } else {
            outcome.blocked.push(person.user_id);
        }
    }
    Ok(outcome)
}

pub async fn cancel<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    server_id: i64,
    id: i64,
    actor: Actor,
    now: DateTime<Utc>,
) -> Result<Announcement, ActionError> {
    let announcement = find(repo, server_id, id).await?;
    if let Err(denied) = announcement.can_cancel(&actor) {
        return Err(deny(repo, messenger, &announcement, denied).await);
    }
    let cancelled = repo.cancel(id, now).await.map_err(ActionError::Database)?;
    let current = find(repo, server_id, id).await?;
    update(repo, messenger, &current).await;
    if !cancelled {
        return Err(ActionError::Denied(Denied::Cancelled));
    }
    Ok(current)
}

pub async fn list(
    repo: &Announcements,
    areas: &[Area],
    roles: &[i64],
    server_id: i64,
    author_id: i64,
    page: u32,
) -> Result<(Vec<Announcement>, bool), SendError> {
    if !is_team_member(roles, areas) {
        return Err(SendError::NotInTeam);
    }
    repo.list(server_id, author_id, page)
        .await
        .map_err(SendError::Database)
}

/// Publica os cartões que uma queda deixou para trás. Nunca remove o comunicado.
/// `publicados`: (comunicado, canal) → mensagem enviada que o banco não conseguiu gravar.
pub async fn republish_pending<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    created_before: DateTime<Utc>,
    published: &mut HashMap<(i64, i64), i64>,
) -> sqlx::Result<()> {
    for (announcement, channel_id) in repo.without_card(created_before).await? {
        let key = (announcement.id, channel_id);
        let message_id = match published.get(&key) {
            Some(&published_id) => published_id,
            None => match messenger.publish(&announcement, channel_id).await {
                Ok(published_id) => published_id,
                Err(Failure(error)) => {
                    warn!(announcement = announcement.id, %error, "não republiquei o cartão");
                    continue;
                }
            },
        };
        // Uma falha aqui não pode parar os outros cartões.
        match repo
            .save_card(announcement.id, channel_id, message_id)
            .await
        {
            Ok(()) => {
                published.remove(&key);
            }
            Err(error) => {
                warn!(announcement = announcement.id, %error, "não gravei o cartão");
                published.insert(key, message_id);
            }
        }
    }
    Ok(())
}

async fn publish_all<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    announcement: &Announcement,
    channels: &[i64],
) -> Result<(), SendError> {
    let id = announcement.id;
    let mut published = Vec::new();
    for &channel_id in channels {
        match messenger.publish(announcement, channel_id).await {
            Ok(message_id) => published.push((channel_id, message_id)),
            Err(Failure(error)) => {
                warn!(announcement = id, %error, "não publiquei o cartão");
                for (channel, message) in published {
                    log_failure(id, "apagar", messenger.delete(channel, message).await);
                }
                repo.remove(id).await.map_err(SendError::Database)?;
                return Err(SendError::Publishing);
            }
        }
        // O cartão já está no canal: se isto falhar, a republicação ao iniciar repara.
        let (channel, message) = published[published.len() - 1];
        if let Err(error) = repo.save_card(id, channel, message).await {
            warn!(announcement = id, %error, "não gravei o cartão");
        }
    }
    Ok(())
}

/// Registra a falha de um envio, que nunca desfaz o que foi gravado.
fn log_failure(announcement: i64, what: &str, result: Result<(), Failure>) -> bool {
    match result {
        Ok(()) => true,
        Err(Failure(error)) => {
            warn!(announcement, what, %error, "envio falhou");
            false
        }
    }
}

/// De outro servidor é como se não existisse.
async fn find(repo: &Announcements, server_id: i64, id: i64) -> Result<Announcement, ActionError> {
    repo.find(id)
        .await
        .map_err(ActionError::Database)?
        .filter(|c| c.server_id == server_id)
        .ok_or(ActionError::Missing)
}

/// Redesenha os cartões publicados. Se o comunicado mudou enquanto eram editados, redesenha de
/// novo: duas leituras juntas não podem deixar a contagem antiga.
async fn update<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    announcement: &Announcement,
) {
    let mut shown = announcement.clone();
    for _ in 0..MAX_REDRAWS {
        redraw(repo, messenger, &shown).await;
        let Ok(Some(current)) = repo.find(shown.id).await else {
            return;
        };
        let snapshot = |c: &Announcement| (c.read_count, c.total, c.state);
        if snapshot(&current) == snapshot(&shown) {
            return;
        }
        shown = current;
    }
}

async fn redraw<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    announcement: &Announcement,
) {
    let id = announcement.id;
    let cards = match repo.cards(id).await {
        Ok(cards) => cards,
        Err(error) => {
            warn!(announcement = id, %error, "não li os cartões");
            return;
        }
    };
    for card in cards {
        let Some(message_id) = card.message_id else {
            continue;
        };
        let sending = messenger.update(announcement, card.channel_id, message_id);
        log_failure(id, "cartão", sending.await);
    }
}

/// Um clique em comunicado cancelado também corrige os cartões.
async fn deny<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    announcement: &Announcement,
    denied: Denied,
) -> ActionError {
    if denied == Denied::Cancelled {
        update(repo, messenger, announcement).await;
    }
    ActionError::Denied(denied)
}

/// `None` se falhou ou veio vazia: nos dois casos não dá para saber quem saiu.
async fn load_members<M: AnnouncementMessenger>(messenger: &M) -> Option<Vec<TeamMember>> {
    match messenger.members().await {
        Ok(members) => Some(members).filter(|list| !list.is_empty()),
        Err(Failure(error)) => {
            warn!(%error, "não li os membros");
            None
        }
    }
}

async fn drop_who_left<M: AnnouncementMessenger>(
    repo: &Announcements,
    messenger: &M,
    announcement: Announcement,
    members: &[TeamMember],
) -> Result<Announcement, ActionError> {
    let present: HashSet<i64> = members.iter().map(|member| member.id).collect();
    let pending = repo
        .pending(announcement.id)
        .await
        .map_err(ActionError::Database)?;
    let gone: Vec<i64> = pending
        .iter()
        .map(|person| person.user_id)
        .filter(|user| !present.contains(user))
        .collect();
    if gone.is_empty() {
        return Ok(announcement);
    }
    repo.drop_pending(announcement.id, &gone)
        .await
        .map_err(ActionError::Database)?;
    let current = find(repo, announcement.server_id, announcement.id).await?;
    update(repo, messenger, &current).await;
    Ok(current)
}
