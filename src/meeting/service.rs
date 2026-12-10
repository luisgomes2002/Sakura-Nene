//! Casos de uso. O banco é a fonte da verdade; o Discord vem depois do que foi gravado.

use std::collections::{HashMap, HashSet};
use std::future::Future;

use chrono::{DateTime, Utc};
use tracing::warn;

use super::domain::{guests, Answer, Denied, Meeting};
use super::input::Input;
use super::repo::{Listed, Meetings, NewMeeting, Reminder};
use crate::announcement::domain::Actor;
use crate::audience::{channels, Audience, TeamMember};
use crate::config::Area;
use crate::request::domain::is_team_member;
use crate::request::service::Failure;

/// Teto para o redesenho não correr atrás de cliques sem fim.
const MAX_REDRAWS: usize = 3;

/// Tudo o que as reuniões pedem ao Discord.
pub trait MeetingMessenger: Send + Sync {
    fn members(&self) -> impl Future<Output = Result<Vec<TeamMember>, Failure>> + Send;
    fn publish(
        &self,
        meeting: &Meeting,
        channel_id: i64,
    ) -> impl Future<Output = Result<i64, Failure>> + Send;
    /// `closed`: cancelada ou já começada, sem botões.
    fn update(
        &self,
        meeting: &Meeting,
        channel_id: i64,
        message_id: i64,
        closed: bool,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
    fn delete(
        &self,
        channel_id: i64,
        message_id: i64,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
    fn notify_cancelled(
        &self,
        meeting: &Meeting,
        user_id: i64,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
    fn remind(
        &self,
        meeting: &Meeting,
        user_id: i64,
        channel_id: i64,
        message_id: Option<i64>,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
}

/// O que a pessoa pediu para marcar.
pub struct Draft {
    pub server_id: i64,
    pub author_id: i64,
    pub roles: Vec<i64>,
    pub audience: Audience,
    pub input: Input,
    pub now: DateTime<Utc>,
}

#[derive(Debug)]
pub enum CreateError {
    NotInTeam,
    NoGuests,
    Limit,
    Members,
    Publishing,
    Database(sqlx::Error),
}

#[derive(Debug)]
pub enum ActionError {
    Missing,
    Denied(Denied),
    Database(sqlx::Error),
}

/// Devolve a reunião e quantas pessoas foram convidadas, contando quem marcou.
pub async fn create<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    areas: &[Area],
    announcements_channel_id: i64,
    draft: Draft,
) -> Result<(Meeting, usize), CreateError> {
    if !is_team_member(&draft.roles, areas) {
        return Err(CreateError::NotInTeam);
    }
    let members = messenger.members().await.map_err(|Failure(error)| {
        warn!(%error, "não li os membros");
        CreateError::Members
    })?;
    let invited = guests(
        &draft.audience,
        &members,
        areas,
        announcements_channel_id,
        draft.author_id,
    );
    if invited.is_empty() {
        return Err(CreateError::NoGuests);
    }
    let new = NewMeeting {
        server_id: draft.server_id,
        channels: channels(&draft.audience, areas, announcements_channel_id),
        audience: draft.audience,
        author_id: draft.author_id,
        input: draft.input,
        guests: invited,
        created_at: draft.now,
    };
    let meeting = repo
        .insert(&new)
        .await
        .map_err(CreateError::Database)?
        .ok_or(CreateError::Limit)?;
    publish_all(repo, messenger, &meeting, &new.channels).await?;
    Ok((meeting, new.guests.len()))
}

/// `true` se a resposta mudou.
pub async fn answer<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    server_id: i64,
    id: i64,
    user_id: i64,
    answer: Answer,
    now: DateTime<Utc>,
) -> Result<bool, ActionError> {
    let meeting = find(repo, server_id, id).await?;
    let is_guest = repo
        .is_guest(id, user_id)
        .await
        .map_err(ActionError::Database)?;
    if let Err(denied) = meeting.can_answer(is_guest, now) {
        return Err(deny(repo, messenger, &meeting, denied, now).await);
    }
    let changed = repo
        .answer(id, user_id, answer, now)
        .await
        .map_err(ActionError::Database)?;
    let current = find(repo, server_id, id).await?;
    // Cancelada entre a leitura e a gravação.
    if let Err(denied) = current.is_open(now) {
        return Err(deny(repo, messenger, &current, denied, now).await);
    }
    // Mesmo repetido, o clique conserta um cartão antigo.
    update(repo, messenger, &current, now).await;
    Ok(changed)
}

pub async fn cancel<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    server_id: i64,
    id: i64,
    actor: Actor,
    now: DateTime<Utc>,
) -> Result<Meeting, ActionError> {
    let meeting = find(repo, server_id, id).await?;
    if let Err(denied) = meeting.can_cancel(&actor, now) {
        return Err(deny(repo, messenger, &meeting, denied, now).await);
    }
    let cancelled = repo.cancel(id, now).await.map_err(ActionError::Database)?;
    let current = find(repo, server_id, id).await?;
    update(repo, messenger, &current, now).await;
    if !cancelled {
        return Err(ActionError::Denied(Denied::Cancelled));
    }
    let people = repo.to_notify(id).await.map_err(ActionError::Database)?;
    for user_id in people.into_iter().filter(|user| *user != actor.id) {
        let sending = messenger.notify_cancelled(&current, user_id);
        log_failure(id, "cancelamento", sending.await);
    }
    Ok(current)
}

pub async fn list(
    repo: &Meetings,
    areas: &[Area],
    roles: &[i64],
    server_id: i64,
    user_id: i64,
    now: DateTime<Utc>,
    page: u32,
) -> Result<(Vec<Listed>, bool), CreateError> {
    if !is_team_member(roles, areas) {
        return Err(CreateError::NotInTeam);
    }
    repo.list(server_id, user_id, now, page)
        .await
        .map_err(CreateError::Database)
}

/// `reminded`: (reunião, pessoa) já tentados que o banco não conseguiu marcar.
pub async fn send_reminders<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    now: DateTime<Utc>,
    reminded: &mut HashSet<(i64, i64)>,
) -> sqlx::Result<()> {
    for reminder in repo.due_reminders(now).await? {
        let key = (reminder.meeting.id, reminder.user_id);
        if !reminded.contains(&key) {
            send_reminder(messenger, &reminder).await;
        }
        // Uma tentativa por pessoa: marca mesmo se o envio falhou.
        match repo.mark_reminded(key.0, key.1, now).await {
            Ok(()) => {
                reminded.remove(&key);
            }
            Err(error) => {
                warn!(meeting = key.0, %error, "não marquei o lembrete");
                reminded.insert(key);
            }
        }
    }
    Ok(())
}

/// Publica os cartões que uma queda deixou para trás. Nunca remove a reunião.
pub async fn republish_pending<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    created_before: DateTime<Utc>,
    now: DateTime<Utc>,
    published: &mut HashMap<(i64, i64), i64>,
) -> sqlx::Result<()> {
    for (meeting, channel_id) in repo.without_card(created_before, now).await? {
        let key = (meeting.id, channel_id);
        let message_id = match published.get(&key) {
            Some(&sent) => sent,
            None => match messenger.publish(&meeting, channel_id).await {
                Ok(sent) => sent,
                Err(Failure(error)) => {
                    warn!(meeting = meeting.id, %error, "não republiquei o cartão");
                    continue;
                }
            },
        };
        // Uma falha aqui não pode parar os outros cartões.
        match repo.save_card(meeting.id, channel_id, message_id).await {
            Ok(()) => {
                published.remove(&key);
            }
            Err(error) => {
                warn!(meeting = meeting.id, %error, "não gravei o cartão");
                published.insert(key, message_id);
            }
        }
    }
    Ok(())
}

async fn publish_all<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    meeting: &Meeting,
    channels: &[i64],
) -> Result<(), CreateError> {
    let id = meeting.id;
    let mut published = Vec::new();
    for &channel_id in channels {
        let message_id = match messenger.publish(meeting, channel_id).await {
            Ok(message_id) => message_id,
            Err(Failure(error)) => {
                warn!(meeting = id, %error, "não publiquei o cartão");
                for (channel, message) in published {
                    log_failure(id, "apagar", messenger.delete(channel, message).await);
                }
                repo.remove(id).await.map_err(CreateError::Database)?;
                return Err(CreateError::Publishing);
            }
        };
        published.push((channel_id, message_id));
        // O cartão já está no canal: se isto falhar, a republicação ao iniciar repara.
        if let Err(error) = repo.save_card(id, channel_id, message_id).await {
            warn!(meeting = id, %error, "não gravei o cartão");
        }
    }
    Ok(())
}

async fn send_reminder<M: MeetingMessenger>(messenger: &M, reminder: &Reminder) {
    let sending = messenger.remind(
        &reminder.meeting,
        reminder.user_id,
        reminder.channel_id,
        reminder.message_id,
    );
    log_failure(reminder.meeting.id, "lembrete", sending.await);
}

/// Registra a falha de um envio, que nunca desfaz o que foi gravado.
fn log_failure(meeting: i64, what: &str, result: Result<(), Failure>) {
    if let Err(Failure(error)) = result {
        warn!(meeting, what, %error, "envio falhou");
    }
}

/// De outro servidor é como se não existisse.
async fn find(repo: &Meetings, server_id: i64, id: i64) -> Result<Meeting, ActionError> {
    repo.find(id)
        .await
        .map_err(ActionError::Database)?
        .filter(|meeting| meeting.server_id == server_id)
        .ok_or(ActionError::Missing)
}

/// Clique em reunião encerrada também tira os botões dos cartões.
async fn deny<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    meeting: &Meeting,
    denied: Denied,
    now: DateTime<Utc>,
) -> ActionError {
    if matches!(denied, Denied::Cancelled | Denied::Started) {
        update(repo, messenger, meeting, now).await;
    }
    ActionError::Denied(denied)
}

/// Redesenha os cartões. Se a reunião mudou enquanto eram editados, redesenha de novo: duas
/// respostas juntas não podem deixar a contagem antiga.
async fn update<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    meeting: &Meeting,
    now: DateTime<Utc>,
) {
    let mut shown = meeting.clone();
    for _ in 0..MAX_REDRAWS {
        redraw(repo, messenger, &shown, now).await;
        let Ok(Some(current)) = repo.find(shown.id).await else {
            return;
        };
        let snapshot = |m: &Meeting| (m.going.clone(), m.not_going, m.unanswered, m.state);
        if snapshot(&current) == snapshot(&shown) {
            return;
        }
        shown = current;
    }
}

async fn redraw<M: MeetingMessenger>(
    repo: &Meetings,
    messenger: &M,
    meeting: &Meeting,
    now: DateTime<Utc>,
) {
    let id = meeting.id;
    let cards = match repo.cards(id).await {
        Ok(cards) => cards,
        Err(error) => {
            warn!(meeting = id, %error, "não li os cartões");
            return;
        }
    };
    let closed = meeting.is_open(now).is_err();
    for card in cards {
        let Some(message_id) = card.message_id else {
            continue;
        };
        let sending = messenger.update(meeting, card.channel_id, message_id, closed);
        log_failure(id, "cartão", sending.await);
    }
}
