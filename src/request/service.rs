//! Casos de uso. O banco é a fonte da verdade; o Discord vem depois do que foi gravado.

use std::collections::{HashMap, HashSet};
use std::future::Future;

use chrono::{DateTime, Utc};
use tracing::warn;

use super::domain::{decide, is_team_member, notices, Action, Actor, Denied, Notice, Request};
use super::repo::{NewRequest, Repo};
use crate::config::Area;

#[derive(Debug)]
pub struct Failure(pub String);

/// Quem o lembrete publicado no canal da área menciona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Role,
    Person(i64),
}

/// Tudo o que o bot manda pelo Discord.
pub trait Messenger: Send + Sync {
    /// Publica o cartão no canal e devolve o id da mensagem.
    fn publish(&self, request: &Request) -> impl Future<Output = Result<i64, Failure>> + Send;
    fn update_card(&self, request: &Request) -> impl Future<Output = Result<(), Failure>> + Send;
    fn notify(
        &self,
        user_id: i64,
        notice: Notice,
        request: &Request,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
    fn remind_person(
        &self,
        user_id: i64,
        request: &Request,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
    fn remind_channel(
        &self,
        target: Target,
        request: &Request,
    ) -> impl Future<Output = Result<(), Failure>> + Send;
}

#[derive(Debug)]
pub enum CreateError {
    NotInTeam,
    Limit,
    Publishing,
    Database(sqlx::Error),
}

#[derive(Debug)]
pub enum ListError {
    NotInTeam,
    Database(sqlx::Error),
}

#[derive(Debug)]
pub enum ActionError {
    Missing,
    Denied(Denied),
    Database(sqlx::Error),
}

/// Devolve o pedido e se a mensagem direta de confirmação chegou.
pub async fn create<M: Messenger>(
    repo: &Repo,
    messenger: &M,
    areas: &[Area],
    roles: &[i64],
    new_item: NewRequest,
) -> Result<(Request, bool), CreateError> {
    if !is_team_member(roles, areas) {
        return Err(CreateError::NotInTeam);
    }
    let mut request = repo
        .insert(&new_item)
        .await
        .map_err(CreateError::Database)?
        .ok_or(CreateError::Limit)?;

    let message_id = publish_or_remove(repo, messenger, &request).await?;
    request.message_id = Some(message_id);
    // O cartão já está no canal: se isto falhar, a republicação ao iniciar repara.
    if let Err(error) = repo.save_card(request.id, message_id).await {
        warn!(request = request.id, %error, "não gravei o cartão");
    }

    let confirmation = messenger.notify(request.requester_id, Notice::Confirmation, &request);
    let dm_delivered = log_failure(request.id, "confirmação", confirmation.await);
    Ok((request, dm_delivered))
}

async fn publish_or_remove<M: Messenger>(
    repo: &Repo,
    messenger: &M,
    request: &Request,
) -> Result<i64, CreateError> {
    match messenger.publish(request).await {
        Ok(message_id) => Ok(message_id),
        Err(Failure(error)) => {
            warn!(request = request.id, %error, "não publiquei o cartão");
            repo.remove_without_card(request.id)
                .await
                .map_err(CreateError::Database)?;
            Err(CreateError::Publishing)
        }
    }
}

/// Registra a falha de um envio, que nunca desfaz o que foi gravado.
fn log_failure(request: i64, what: &str, result: Result<(), Failure>) -> bool {
    match result {
        Ok(()) => true,
        Err(Failure(error)) => {
            warn!(request, what, %error, "envio falhou");
            false
        }
    }
}

/// `servidor_id` é `None` quando o clique veio de uma mensagem direta.
pub async fn act<M: Messenger>(
    repo: &Repo,
    messenger: &M,
    server_id: Option<i64>,
    id: i64,
    action: Action,
    actor: Actor,
    now: DateTime<Utc>,
) -> Result<Request, ActionError> {
    // Em mensagem direta não há cargos: só quem pediu pode cancelar.
    if server_id.is_none() && action != Action::Cancel {
        return Err(ActionError::Missing);
    }
    let before = find(repo, id).await?;
    if server_id.is_some_and(|server| server != before.server_id) {
        return Err(ActionError::Missing);
    }

    let change = match decide(&before, &action, &actor) {
        Ok(change) => change,
        Err(denied @ Denied::StateChanged(_)) => {
            update(messenger, &before).await;
            return Err(ActionError::Denied(denied));
        }
        Err(denied) => return Err(ActionError::Denied(denied)),
    };

    let Some(after) = repo
        .apply(id, &change, now)
        .await
        .map_err(ActionError::Database)?
    else {
        // Outro clique venceu entre a leitura e a gravação.
        let current = find(repo, id).await?;
        update(messenger, &current).await;
        return Err(ActionError::Denied(Denied::StateChanged(current.state)));
    };

    update(messenger, &after).await;
    for (user, notice) in notices(&before, &change) {
        let sending = messenger.notify(user, notice, &after);
        log_failure(id, "aviso", sending.await);
    }
    Ok(after)
}

async fn find(repo: &Repo, id: i64) -> Result<Request, ActionError> {
    repo.find(id)
        .await
        .map_err(ActionError::Database)?
        .ok_or(ActionError::Missing)
}

async fn update<M: Messenger>(messenger: &M, request: &Request) {
    log_failure(request.id, "cartão", messenger.update_card(request).await);
}

pub async fn list(
    repo: &Repo,
    areas: &[Area],
    roles: &[i64],
    server_id: i64,
    user_id: i64,
    page: u32,
) -> Result<(Vec<Request>, bool), ListError> {
    if !is_team_member(roles, areas) {
        return Err(ListError::NotInTeam);
    }
    repo.list(server_id, user_id, page)
        .await
        .map_err(ListError::Database)
}

/// O que já foi enviado mas o banco não conseguiu registrar. Sem isto, a rotina reenviaria a cada
/// minuto enquanto a gravação falhasse.
#[derive(Default)]
pub struct Memory {
    /// Pedido → mensagem do cartão já publicado.
    cards: HashMap<i64, i64>,
    reminded: HashSet<i64>,
}

/// Publica os cartões que uma queda deixou para trás. Nunca remove o pedido.
pub async fn republish_pending<M: Messenger>(
    repo: &Repo,
    messenger: &M,
    created_before: DateTime<Utc>,
    memory: &mut Memory,
) -> sqlx::Result<()> {
    for request in repo.without_card(created_before).await? {
        let message_id = match memory.cards.get(&request.id) {
            Some(&published_id) => published_id,
            None => match messenger.publish(&request).await {
                Ok(published_id) => published_id,
                Err(Failure(error)) => {
                    warn!(request = request.id, %error, "não republiquei o cartão");
                    continue;
                }
            },
        };
        // Uma falha aqui não pode parar os outros pedidos.
        match repo.save_card(request.id, message_id).await {
            Ok(()) => {
                memory.cards.remove(&request.id);
            }
            Err(error) => {
                warn!(request = request.id, %error, "não gravei o cartão");
                memory.cards.insert(request.id, message_id);
            }
        }
    }
    Ok(())
}

/// Marca só depois de enviar: uma queda no meio pode repetir um lembrete, mas não o perde.
pub async fn send_reminders<M: Messenger>(
    repo: &Repo,
    messenger: &M,
    now: DateTime<Utc>,
    memory: &mut Memory,
) -> sqlx::Result<()> {
    for request in repo.due_reminders(now).await? {
        let already_sent = memory.reminded.contains(&request.id);
        if !already_sent && !remind(messenger, &request).await {
            continue;
        }
        match repo.mark_reminded(request.id, now).await {
            Ok(()) => {
                memory.reminded.remove(&request.id);
            }
            Err(error) => {
                warn!(request = request.id, %error, "não marquei o lembrete");
                memory.reminded.insert(request.id);
            }
        }
    }
    Ok(())
}

async fn remind<M: Messenger>(messenger: &M, request: &Request) -> bool {
    let Some(assignee) = request.assignee_id else {
        let sending = messenger.remind_channel(Target::Role, request).await;
        return log_failure(request.id, "lembrete", sending);
    };
    let direct = messenger.remind_person(assignee, request).await;
    if log_failure(request.id, "lembrete direto", direct) {
        return true;
    }
    let in_channel = messenger
        .remind_channel(Target::Person(assignee), request)
        .await;
    log_failure(request.id, "lembrete no canal", in_channel)
}
