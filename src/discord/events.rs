//! Cliques e formulários. Chegam por aqui mesmo depois de reiniciar, sem coletores em memória.

use std::sync::Arc;

use chrono::Utc;
use poise::serenity_prelude::{
    ActionRowComponent, ComponentInteraction, Context, CreateInteractionResponse,
    CreateInteractionResponseFollowup, CreateInteractionResponseMessage, EditInteractionResponse,
    FullEvent, Http, Interaction, Message, ModalInteraction,
};
use poise::CreateReply;

use super::announcement;
use super::commands::roles;
use super::ids::Id;
use super::meeting;
use super::messenger::Discord;
use super::{messages, texts, BotData, BotError};
use crate::request::domain::{self, Action, Actor, Denied, Request};
use crate::request::input::{self, parse_input, parse_reason};
use crate::request::repo::NewRequest;
use crate::request::service::{self, ActionError, CreateError, ListError, Messenger};

pub(super) const OTHER_SERVER: &str = "Não atendo este servidor.";

pub async fn handle(ctx: &Context, event: &FullEvent, data: &BotData) -> Result<(), BotError> {
    let FullEvent::InteractionCreate { interaction } = event else {
        return Ok(());
    };
    handle_interaction(&ctx.http, interaction, data).await
}

/// Separado de [`tratar`] para ser testado contra um Discord falso.
pub async fn handle_interaction(
    http: &Arc<Http>,
    interaction: &Interaction,
    data: &BotData,
) -> Result<(), BotError> {
    let result = match interaction {
        Interaction::Component(click) => handle_click(http, data, click).await,
        Interaction::Modal(form) => handle_form(http, data, form).await,
        _ => Ok(()),
    };
    if let Err(error) = result {
        tracing::error!(%error, "falha ao tratar um clique ou formulário");
        report_failure(http, interaction).await;
    }
    Ok(())
}

/// Ninguém pode ficar sem resposta. Como o erro pode ter vindo antes ou depois da primeira
/// resposta, tenta como primeira e, se o Discord recusar, como seguimento.
async fn report_failure(http: &Arc<Http>, interaction: &Interaction) {
    let first = CreateInteractionResponse::Message(
        CreateInteractionResponseMessage::new()
            .content(texts::INTERNAL_ERROR)
            .ephemeral(true),
    );
    let followup = CreateInteractionResponseFollowup::new()
        .content(texts::INTERNAL_ERROR)
        .ephemeral(true);
    let sending = match interaction {
        Interaction::Component(click) => match click.create_response(http, first).await {
            Ok(()) => Ok(()),
            Err(_) => click.create_followup(http, followup).await.map(drop),
        },
        Interaction::Modal(form) => match form.create_response(http, first).await {
            Ok(()) => Ok(()),
            Err(_) => form.create_followup(http, followup).await.map(drop),
        },
        _ => Ok(()),
    };
    if let Err(error) = sending {
        tracing::warn!(%error, "não consegui avisar a pessoa");
    }
}

fn messenger(http: &Arc<Http>, data: &BotData) -> Discord {
    Discord {
        http: http.clone(),
        config: data.config.clone(),
    }
}

async fn handle_click(
    http: &Arc<Http>,
    data: &BotData,
    click: &ComponentInteraction,
) -> Result<(), BotError> {
    if let Some(id) = announcement::ids::Id::parse(&click.data.custom_id) {
        return announcement::events::handle_click(http, data, click, id).await;
    }
    if let Some(id) = meeting::ids::Id::parse(&click.data.custom_id) {
        return meeting::events::handle_click(http, data, click, id).await;
    }
    let Some(id) = Id::parse(&click.data.custom_id) else {
        return Ok(());
    };
    let server = click.guild_id.map(|g| g.get() as i64);
    if server.is_some_and(|s| s != data.config.server_id) {
        return refuse_click(http, click, OTHER_SERVER).await;
    }
    match id {
        Id::Claim(id) => act_on_card(http, data, click, id, Action::Claim).await,
        Id::Done(id) => act_on_card(http, data, click, id, Action::Done).await,
        Id::Release(id) => act_on_card(http, data, click, id, Action::Release).await,
        Id::Decline(id) => ask_reason(http, data, click, id).await,
        Id::Cancel(id) => cancel_from_dm(http, data, click, id).await,
        Id::CancelFromList { id, page } => cancel_from_list(http, data, click, id, page).await,
        Id::Page(page) => change_page(http, data, click, page).await,
        Id::NewForm(_) | Id::DeclineForm(_) => Ok(()),
    }
}

/// Quem está agindo, em relação a um pedido.
async fn request_actor(
    data: &BotData,
    id: i64,
    user_id: i64,
    member: Option<&poise::serenity_prelude::Member>,
) -> Result<(Actor, Option<Request>), BotError> {
    let request = data.repo.find(id).await?;
    let area_role = request
        .as_ref()
        .and_then(|p| data.config.area(&p.area))
        .map(|area| area.role_id);
    let admin = member
        .and_then(|m| m.permissions)
        .is_some_and(|p| p.administrator());
    let actor = domain::actor(user_id, &roles(member), admin, area_role);
    Ok((actor, request))
}

fn area_name_of<'a>(data: &'a BotData, request: Option<&'a Request>) -> &'a str {
    let Some(request) = request else {
        return "outra área";
    };
    data.config
        .area(&request.area)
        .map_or(request.area.as_str(), |area| area.name.as_str())
}

/// Um cartão repetido (queda durante a publicação) não é o gravado: redesenha o que foi clicado.
async fn redraw_duplicate(http: &Arc<Http>, data: &BotData, id: i64, clicked: &Message) {
    let Ok(Some(request)) = data.repo.find(id).await else {
        return;
    };
    let same_channel = clicked.channel_id.get() as i64 == request.channel_id;
    let stored = request.message_id == Some(clicked.id.get() as i64);
    if !same_channel || stored {
        return;
    }
    let name = area_name_of(data, Some(&request));
    let edit = messages::card_edit(&request, name);
    if let Err(error) = clicked
        .channel_id
        .edit_message(http, clicked.id, edit)
        .await
    {
        tracing::warn!(request = id, %error, "não atualizei o cartão repetido");
    }
}

async fn act_on_card(
    http: &Arc<Http>,
    data: &BotData,
    click: &ComponentInteraction,
    id: i64,
    action: Action,
) -> Result<(), BotError> {
    click
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    let user = click.user.id.get() as i64;
    let (actor, request) = request_actor(data, id, user, click.member.as_ref()).await?;
    let result = service::act(
        &data.repo,
        &messenger(http, data),
        click.guild_id.map(|g| g.get() as i64),
        id,
        action,
        actor,
        Utc::now(),
    )
    .await;
    redraw_duplicate(http, data, id, &click.message).await;
    if let Err(error) = result {
        let text = texts::action_error_text(&error, area_name_of(data, request.as_ref()));
        reply_to_click(http, click, text).await?;
    }
    Ok(())
}

/// Confere antes de abrir o formulário, para ninguém digitar um motivo à toa.
async fn ask_reason(
    http: &Arc<Http>,
    data: &BotData,
    click: &ComponentInteraction,
    id: i64,
) -> Result<(), BotError> {
    let user = click.user.id.get() as i64;
    let (actor, request) = request_actor(data, id, user, click.member.as_ref()).await?;
    let server = click.guild_id.map(|g| g.get() as i64);
    let Some(request) = request.filter(|p| server == Some(p.server_id)) else {
        let text = texts::action_error_text(&ActionError::Missing, "");
        return refuse_click(http, click, &text).await;
    };
    let trial = Action::Decline {
        reason: String::new(),
    };
    let Err(denied) = domain::decide(&request, &trial, &actor) else {
        let form = CreateInteractionResponse::Modal(messages::decline_form(id));
        click.create_response(http, form).await?;
        return Ok(());
    };
    let text = texts::action_error_text(
        &ActionError::Denied(denied),
        area_name_of(data, Some(&request)),
    );
    refuse_click(http, click, &text).await?;
    if matches!(denied, Denied::StateChanged(_)) {
        if let Err(error) = messenger(http, data).update_card(&request).await {
            tracing::warn!(request = id, error = %error.0, "não atualizei o cartão");
        }
        redraw_duplicate(http, data, id, &click.message).await;
    }
    Ok(())
}

/// Cancela com um ator sem cargos: só vale para quem pediu.
async fn cancel(
    http: &Arc<Http>,
    data: &BotData,
    click: &ComponentInteraction,
    id: i64,
) -> Result<Request, ActionError> {
    let actor = Actor {
        id: click.user.id.get() as i64,
        in_area: false,
        admin: false,
    };
    service::act(
        &data.repo,
        &messenger(http, data),
        click.guild_id.map(|g| g.get() as i64),
        id,
        Action::Cancel,
        actor,
        Utc::now(),
    )
    .await
}

async fn cancel_from_dm(
    http: &Arc<Http>,
    data: &BotData,
    click: &ComponentInteraction,
    id: i64,
) -> Result<(), BotError> {
    click
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    let (text, remove_button) = match cancel(http, data, click, id).await {
        Ok(_) => (format!("Pedido #{id} cancelado."), true),
        Err(error) => {
            let closed =
                matches!(error, ActionError::Denied(Denied::StateChanged(e)) if e.closed());
            (texts::action_error_text(&error, ""), closed)
        }
    };
    if remove_button {
        let no_buttons = EditInteractionResponse::new().components(vec![]);
        click.edit_response(http, no_buttons).await?;
    }
    reply_to_click(http, click, text).await
}

/// Redesenha a página da lista na própria mensagem.
async fn show_page(
    http: &Arc<Http>,
    data: &BotData,
    click: &ComponentInteraction,
    mut page: u32,
) -> Result<(), BotError> {
    let user = click.user.id.get() as i64;
    let roles = roles(click.member.as_ref());
    loop {
        let result = service::list(
            &data.repo,
            &data.config.areas,
            &roles,
            data.config.server_id,
            user,
            page,
        )
        .await;
        let (items, has_next) = match result {
            Ok(loaded_page) => loaded_page,
            Err(ListError::NotInTeam) => {
                return reply_to_click(http, click, texts::TEAM_ONLY_VIEW).await;
            }
            Err(ListError::Database(error)) => return Err(error.into()),
        };
        // A página esvaziou (último item cancelado): volta uma.
        if items.is_empty() && page > 0 {
            page -= 1;
            continue;
        }
        let reply = messages::list(&items, &data.config.areas, user, page, has_next);
        let edit = reply.to_slash_initial_response_edit(EditInteractionResponse::new());
        // A mensagem de lista vazia tem texto; as outras precisam apagá-lo.
        let edit = if items.is_empty() {
            edit
        } else {
            edit.content("")
        };
        click.edit_response(http, edit).await?;
        return Ok(());
    }
}

async fn change_page(
    http: &Arc<Http>,
    data: &BotData,
    click: &ComponentInteraction,
    page: u32,
) -> Result<(), BotError> {
    click
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    show_page(http, data, click, page).await
}

async fn cancel_from_list(
    http: &Arc<Http>,
    data: &BotData,
    click: &ComponentInteraction,
    id: i64,
    page: u32,
) -> Result<(), BotError> {
    click
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    let text = match cancel(http, data, click, id).await {
        Ok(_) => format!("Pedido #{id} cancelado."),
        Err(error) => texts::action_error_text(&error, ""),
    };
    show_page(http, data, click, page).await?;
    reply_to_click(http, click, text).await
}

/// Primeira resposta de um clique que não vai adiante.
pub(super) async fn refuse_click(
    http: &Arc<Http>,
    click: &ComponentInteraction,
    text: &str,
) -> Result<(), BotError> {
    let message = CreateInteractionResponseMessage::new()
        .content(text)
        .ephemeral(true);
    click
        .create_response(http, CreateInteractionResponse::Message(message))
        .await?;
    Ok(())
}

/// Resposta depois de um clique já reconhecido.
pub(super) async fn reply_to_click(
    http: &Arc<Http>,
    click: &ComponentInteraction,
    text: impl Into<String>,
) -> Result<(), BotError> {
    let message = CreateInteractionResponseFollowup::new()
        .content(text)
        .ephemeral(true)
        .allowed_mentions(messages::no_mentions());
    click.create_followup(http, message).await?;
    Ok(())
}

pub(super) fn value<'a>(form: &'a ModalInteraction, field: &str) -> &'a str {
    form.data
        .components
        .iter()
        .flat_map(|row| &row.components)
        .find_map(|component| match component {
            ActionRowComponent::InputText(text) if text.custom_id == field => text.value.as_deref(),
            _ => None,
        })
        .unwrap_or("")
}

async fn handle_form(
    http: &Arc<Http>,
    data: &BotData,
    form: &ModalInteraction,
) -> Result<(), BotError> {
    if let Some(id) = announcement::ids::Id::parse(&form.data.custom_id) {
        defer_form(http, form).await?;
        return announcement::events::handle_form(http, data, form, id).await;
    }
    if let Some(id) = meeting::ids::Id::parse(&form.data.custom_id) {
        defer_form(http, form).await?;
        return meeting::events::handle_form(http, data, form, id).await;
    }
    let Some(id) = Id::parse(&form.data.custom_id) else {
        return Ok(());
    };
    defer_form(http, form).await?;
    let server = form.guild_id.map(|g| g.get() as i64);
    let reply = if server != Some(data.config.server_id) {
        CreateReply::default().content(OTHER_SERVER)
    } else {
        match id {
            Id::NewForm(area) => submit_request(http, data, form, &area).await,
            Id::DeclineForm(id) => submit_decline(http, data, form, id).await?,
            _ => return Ok(()),
        }
    };
    let followup = reply
        .ephemeral(true)
        .to_slash_followup_response(CreateInteractionResponseFollowup::new());
    form.create_followup(http, followup).await?;
    Ok(())
}

async fn defer_form(http: &Arc<Http>, form: &ModalInteraction) -> Result<(), BotError> {
    let only_them = CreateInteractionResponseMessage::new().ephemeral(true);
    form.create_response(http, CreateInteractionResponse::Defer(only_them))
        .await?;
    Ok(())
}

async fn submit_request(
    http: &Arc<Http>,
    data: &BotData,
    form: &ModalInteraction,
    key: &str,
) -> CreateReply {
    let title = value(form, messages::FIELD_TITLE);
    let description = value(form, messages::FIELD_DESCRIPTION);
    let deadline = value(form, messages::FIELD_DEADLINE);
    let Some(area) = data.config.area(key) else {
        return messages::return_text("Essa área não existe mais.", title, description, deadline);
    };
    let now = Utc::now();
    let parsed = match parse_input(title, description, deadline, now) {
        Ok(parsed) => parsed,
        Err(error) => return messages::input_error(&error, title, description, deadline),
    };
    let new_item = NewRequest {
        server_id: data.config.server_id,
        area: area.key.clone(),
        channel_id: area.channel_id,
        requester_id: form.user.id.get() as i64,
        remind_at: parsed.deadline.and_then(|p| input::remind_at(p, now)),
        input: parsed,
        created_at: now,
    };
    let result = service::create(
        &data.repo,
        &messenger(http, data),
        &data.config.areas,
        &roles(form.member.as_ref()),
        new_item,
    )
    .await;
    match result {
        Ok((request, dm)) => CreateReply::default().content(texts::confirmation_text(&request, dm)),
        Err(error) => {
            if let CreateError::Database(detail) = &error {
                tracing::error!(error = %detail, "não criei o pedido");
            }
            let reason = texts::create_error_text(&error);
            messages::return_text(&reason, title, description, deadline)
        }
    }
}

async fn submit_decline(
    http: &Arc<Http>,
    data: &BotData,
    form: &ModalInteraction,
    id: i64,
) -> Result<CreateReply, BotError> {
    let reason = match parse_reason(value(form, messages::FIELD_REASON)) {
        Ok(reason) => reason,
        Err(error) => {
            let text = messages::input_error_text(&error);
            return Ok(CreateReply::default().content(text));
        }
    };
    let user = form.user.id.get() as i64;
    let (actor, request) = request_actor(data, id, user, form.member.as_ref()).await?;
    let result = service::act(
        &data.repo,
        &messenger(http, data),
        form.guild_id.map(|g| g.get() as i64),
        id,
        Action::Decline { reason },
        actor,
        Utc::now(),
    )
    .await;
    if let Some(clicked) = &form.message {
        redraw_duplicate(http, data, id, clicked).await;
    }
    let text = match result {
        Ok(_) => format!("Pedido #{id} recusado."),
        Err(error) => texts::action_error_text(&error, area_name_of(data, request.as_ref())),
    };
    Ok(CreateReply::default().content(text))
}
