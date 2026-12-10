//! Menu, botões e formulário das reuniões.

use std::sync::Arc;

use chrono::Utc;
use poise::serenity_prelude::{
    ComponentInteraction, ComponentInteractionDataKind, CreateInteractionResponse,
    CreateInteractionResponseFollowup, EditInteractionResponse, Http, ModalInteraction,
};
use poise::CreateReply;

use super::ids::Id;
use super::{messages, texts};
use crate::announcement::domain::Actor;
use crate::audience::Audience;
use crate::discord::commands::roles;
use crate::discord::events::{refuse_click, reply_to_click, value, OTHER_SERVER};
use crate::discord::messenger::Discord;
use crate::discord::{BotData, BotError};
use crate::meeting::domain::Answer;
use crate::meeting::input::parse_input;
use crate::meeting::repo::Meetings;
use crate::meeting::service::{self, ActionError, CreateError, Draft};
use crate::request::domain::is_team_member;

fn messenger(http: &Arc<Http>, data: &BotData) -> Discord {
    Discord {
        http: http.clone(),
        config: data.config.clone(),
    }
}

pub async fn handle_click(
    http: &Arc<Http>,
    data: &BotData,
    interaction: &ComponentInteraction,
    id: Id,
) -> Result<(), BotError> {
    let server = interaction.guild_id.map(|g| g.get() as i64);
    if server != Some(data.config.server_id) {
        return refuse_click(http, interaction, OTHER_SERVER).await;
    }
    match id {
        Id::Audience => open_form(http, data, interaction).await,
        Id::Going(id) => answer(http, data, interaction, id, Answer::Yes).await,
        Id::NotGoing(id) => answer(http, data, interaction, id, Answer::No).await,
        Id::Cancel(id) => cancel(http, data, interaction, id).await,
        Id::List(page) => list_page(http, data, interaction, page).await,
        Id::Form(_) => Ok(()),
    }
}

/// O formulário precisa ser a primeira resposta da escolha no menu.
async fn open_form(
    http: &Arc<Http>,
    data: &BotData,
    interaction: &ComponentInteraction,
) -> Result<(), BotError> {
    let areas = &data.config.areas;
    if !is_team_member(&roles(interaction.member.as_ref()), areas) {
        return refuse_click(http, interaction, texts::TEAM_ONLY_CREATE).await;
    }
    let ComponentInteractionDataKind::StringSelect { values } = &interaction.data.kind else {
        return Ok(());
    };
    let Some(audience) = Audience::from_choice(values, areas) else {
        let text = "Essa área não existe mais. Use o comando de novo.";
        return refuse_click(http, interaction, text).await;
    };
    let form = CreateInteractionResponse::Modal(messages::form(&audience));
    interaction.create_response(http, form).await?;
    Ok(())
}

async fn acknowledge(http: &Arc<Http>, interaction: &ComponentInteraction) -> Result<(), BotError> {
    interaction
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    Ok(())
}

/// Um cartão repetido (queda durante a publicação) não é o gravado: redesenha o que foi clicado.
async fn redraw_duplicate(
    http: &Arc<Http>,
    data: &BotData,
    interaction: &ComponentInteraction,
    id: i64,
) {
    let repo = Meetings::new(&data.repo);
    let (Ok(Some(meeting)), Ok(cards)) = (repo.find(id).await, repo.cards(id).await) else {
        return;
    };
    let clicked = &interaction.message;
    let channel = clicked.channel_id.get() as i64;
    let message = Some(clicked.id.get() as i64);
    let duplicate = cards
        .iter()
        .any(|c| c.channel_id == channel && c.message_id != message);
    if !duplicate || meeting.server_id != data.config.server_id {
        return;
    }
    let closed = meeting.is_open(Utc::now()).is_err();
    let edit = messages::card_edit(&meeting, &data.config.areas, closed);
    if let Err(error) = clicked
        .channel_id
        .edit_message(http, clicked.id, edit)
        .await
    {
        tracing::warn!(meeting = id, %error, "não atualizei o cartão repetido");
    }
}

async fn failed(
    http: &Arc<Http>,
    interaction: &ComponentInteraction,
    error: &ActionError,
) -> Result<(), BotError> {
    if let ActionError::Database(detail) = error {
        tracing::error!(error = %detail, "não tratei o clique na reunião");
    }
    reply_to_click(http, interaction, texts::action_error_text(error)).await
}

async fn answer(
    http: &Arc<Http>,
    data: &BotData,
    interaction: &ComponentInteraction,
    id: i64,
    answer: Answer,
) -> Result<(), BotError> {
    acknowledge(http, interaction).await?;
    let result = service::answer(
        &Meetings::new(&data.repo),
        &messenger(http, data),
        data.config.server_id,
        id,
        interaction.user.id.get() as i64,
        answer,
        Utc::now(),
    )
    .await;
    redraw_duplicate(http, data, interaction, id).await;
    let text = match (result, answer) {
        (Ok(false), _) => "Sua resposta já era essa.",
        (Ok(true), Answer::Yes) => "Presença confirmada.",
        (Ok(true), Answer::No) => "Anotado: você não vai.",
        (Err(error), _) => return failed(http, interaction, &error).await,
    };
    reply_to_click(http, interaction, text).await
}

async fn cancel(
    http: &Arc<Http>,
    data: &BotData,
    interaction: &ComponentInteraction,
    id: i64,
) -> Result<(), BotError> {
    acknowledge(http, interaction).await?;
    let admin = interaction
        .member
        .as_ref()
        .and_then(|m| m.permissions)
        .is_some_and(|p| p.administrator());
    let actor = Actor {
        id: interaction.user.id.get() as i64,
        admin,
    };
    let result = service::cancel(
        &Meetings::new(&data.repo),
        &messenger(http, data),
        data.config.server_id,
        id,
        actor,
        Utc::now(),
    )
    .await;
    redraw_duplicate(http, data, interaction, id).await;
    match result {
        Ok(_) => reply_to_click(http, interaction, format!("Reunião #{id} cancelada.")).await,
        Err(error) => failed(http, interaction, &error).await,
    }
}

async fn list_page(
    http: &Arc<Http>,
    data: &BotData,
    interaction: &ComponentInteraction,
    page: u32,
) -> Result<(), BotError> {
    acknowledge(http, interaction).await?;
    let server_id = data.config.server_id;
    let result = service::list(
        &Meetings::new(&data.repo),
        &data.config.areas,
        &roles(interaction.member.as_ref()),
        server_id,
        interaction.user.id.get() as i64,
        Utc::now(),
        page,
    )
    .await;
    let (items, has_next) = match result {
        Ok(loaded) => loaded,
        Err(CreateError::Database(error)) => return Err(error.into()),
        Err(_) => return reply_to_click(http, interaction, texts::TEAM_ONLY_VIEW).await,
    };
    let reply = messages::list(&items, server_id, page, has_next);
    let edit = reply.to_slash_initial_response_edit(EditInteractionResponse::new());
    // A mensagem de lista vazia tem texto; as outras precisam apagá-lo.
    let edit = if items.is_empty() {
        edit
    } else {
        edit.content("")
    };
    interaction.edit_response(http, edit).await?;
    Ok(())
}

/// A interação já foi adiada por quem chamou.
pub async fn handle_form(
    http: &Arc<Http>,
    data: &BotData,
    form: &ModalInteraction,
    id: Id,
) -> Result<(), BotError> {
    let Id::Form(audience) = id else {
        return Ok(());
    };
    let server = form.guild_id.map(|g| g.get() as i64);
    let reply = if server == Some(data.config.server_id) {
        create(http, data, form, &audience).await
    } else {
        CreateReply::default().content(OTHER_SERVER)
    };
    let followup = reply
        .ephemeral(true)
        .to_slash_followup_response(CreateInteractionResponseFollowup::new());
    form.create_followup(http, followup).await?;
    Ok(())
}

async fn create(
    http: &Arc<Http>,
    data: &BotData,
    form: &ModalInteraction,
    code: &str,
) -> CreateReply {
    let title = value(form, messages::FIELD_TITLE);
    let date = value(form, messages::FIELD_DATE);
    let time = value(form, messages::FIELD_TIME);
    let location = value(form, messages::FIELD_LOCATION);
    let give_back = |reason: &str| messages::return_text(reason, title, date, time, location);
    let choice: Vec<String> = code.split(',').map(str::to_owned).collect();
    let Some(audience) = Audience::from_choice(&choice, &data.config.areas) else {
        return give_back("Essa área não existe mais.");
    };
    let now = Utc::now();
    let input = match parse_input(title, date, time, location, now) {
        Ok(input) => input,
        Err(error) => return give_back(&texts::input_error_text(&error)),
    };
    let draft = Draft {
        server_id: data.config.server_id,
        author_id: form.user.id.get() as i64,
        roles: roles(form.member.as_ref()),
        audience,
        input,
        now,
    };
    let result = service::create(
        &Meetings::new(&data.repo),
        &messenger(http, data),
        &data.config.areas,
        data.config.announcements_channel_id,
        draft,
    )
    .await;
    match result {
        Ok((meeting, invited)) => CreateReply::default().content(format!(
            "Reunião #{} marcada, com {invited} convidado(s).",
            meeting.id
        )),
        Err(error) => {
            if let CreateError::Database(detail) = &error {
                tracing::error!(error = %detail, "não marquei a reunião");
            }
            give_back(&texts::create_error_text(&error))
        }
    }
}
