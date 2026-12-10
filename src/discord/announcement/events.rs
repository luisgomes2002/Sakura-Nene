//! Menu, botões e formulário dos comunicados.

use std::sync::Arc;

use chrono::Utc;
use poise::serenity_prelude::{
    ComponentInteraction, ComponentInteractionDataKind, CreateInteractionResponse,
    CreateInteractionResponseFollowup, EditInteractionResponse, Http, Member, Message,
    ModalInteraction,
};
use poise::CreateReply;

use super::ids::Id;
use super::{messages, texts};
use crate::announcement::domain::{Actor, Audience, Denied};
use crate::announcement::input::{parse_input, InputError};
use crate::announcement::repo::Announcements;
use crate::announcement::service::{self, ActionError, Draft, Reading, SendError};
use crate::discord::commands::roles;
use crate::discord::events::{refuse_click, reply_to_click, value, OTHER_SERVER};
use crate::discord::messenger::Discord;
use crate::discord::{BotData, BotError};
use crate::request::domain::is_team_member;

/// O que os botões de um comunicado precisam para chamar a regra.
struct Click<'a> {
    http: &'a Arc<Http>,
    data: &'a BotData,
    interaction: &'a ComponentInteraction,
    repo: Announcements,
    discord: Discord,
}

impl Click<'_> {
    fn user(&self) -> i64 {
        self.interaction.user.id.get() as i64
    }

    fn server(&self) -> i64 {
        self.data.config.server_id
    }

    fn actor(&self) -> Actor {
        Actor {
            id: self.user(),
            admin: admin(self.interaction.member.as_ref()),
        }
    }

    async fn acknowledge(&self) -> Result<(), BotError> {
        self.interaction
            .create_response(self.http, CreateInteractionResponse::Acknowledge)
            .await?;
        Ok(())
    }

    async fn respond(&self, text: impl Into<String>) -> Result<(), BotError> {
        reply_to_click(self.http, self.interaction, text).await
    }

    async fn failed(&self, error: &ActionError) -> Result<(), BotError> {
        if let ActionError::Database(detail) = error {
            tracing::error!(error = %detail, "não tratei o clique no comunicado");
        }
        self.respond(texts::action_error_text(error)).await
    }
}

fn admin(member: Option<&Member>) -> bool {
    member
        .and_then(|m| m.permissions)
        .is_some_and(|p| p.administrator())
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
    let click = Click {
        http,
        data,
        interaction,
        repo: Announcements::new_item(&data.repo),
        discord: Discord {
            http: http.clone(),
            config: data.config.clone(),
        },
    };
    match id {
        Id::Audience => open_form(&click).await,
        Id::Read(id) => mark_read(&click, id).await,
        Id::ShowMissing(id) => show_missing(&click, id).await,
        Id::MissingPage { id, page } => missing_page(&click, id, page).await,
        Id::Nudge(id) => nudge(&click, id).await,
        Id::Cancel(id) => cancel(&click, id).await,
        Id::List(page) => list_page(&click, page).await,
        Id::Form(_) => Ok(()),
    }
}

/// O formulário precisa ser a primeira resposta da escolha no menu.
async fn open_form(click: &Click<'_>) -> Result<(), BotError> {
    let areas = &click.data.config.areas;
    let roles = roles(click.interaction.member.as_ref());
    if !is_team_member(&roles, areas) {
        let text = texts::TEAM_ONLY_SEND;
        return refuse_click(click.http, click.interaction, text).await;
    }
    let ComponentInteractionDataKind::StringSelect { values } = &click.interaction.data.kind else {
        return Ok(());
    };
    let Some(audience) = Audience::from_choice(values, areas) else {
        let text = "Essa área não existe mais. Use o comando de novo.";
        return refuse_click(click.http, click.interaction, text).await;
    };
    let form = CreateInteractionResponse::Modal(messages::form(&audience));
    click.interaction.create_response(click.http, form).await?;
    Ok(())
}

/// Um cartão repetido (queda durante a publicação) não é o gravado: redesenha o que foi clicado.
/// Só para **Li**, que existe apenas em cartões.
async fn redraw_duplicate(click: &Click<'_>, id: i64, clicked: &Message) {
    let (Ok(Some(announcement)), Ok(cards)) =
        (click.repo.find(id).await, click.repo.cards(id).await)
    else {
        return;
    };
    let channel = clicked.channel_id.get() as i64;
    let message = Some(clicked.id.get() as i64);
    let duplicate = cards
        .iter()
        .any(|c| c.channel_id == channel && c.message_id != message);
    if !duplicate || announcement.server_id != click.server() {
        return;
    }
    let edit = messages::card_edit(&announcement, &click.data.config.areas);
    if let Err(error) = clicked
        .channel_id
        .edit_message(click.http, clicked.id, edit)
        .await
    {
        tracing::warn!(announcement = id, %error, "não atualizei o cartão repetido");
    }
}

async fn mark_read(click: &Click<'_>, id: i64) -> Result<(), BotError> {
    click.acknowledge().await?;
    let result = service::confirm_read(
        &click.repo,
        &click.discord,
        click.server(),
        id,
        click.user(),
        Utc::now(),
    )
    .await;
    redraw_duplicate(click, id, &click.interaction.message).await;
    match result {
        Ok(Reading::Recorded) => click.respond("Leitura registrada.").await,
        Ok(Reading::AlreadyRead) => click.respond("Sua leitura já estava registrada.").await,
        Err(error) => click.failed(&error).await,
    }
}

async fn who_is_missing(click: &Click<'_>, id: i64, page: u32) -> Result<CreateReply, ActionError> {
    let (announcement, missing) = service::who_is_missing(
        &click.repo,
        &click.discord,
        click.server(),
        id,
        click.actor(),
    )
    .await?;
    Ok(messages::missing(&announcement, &missing, page))
}

/// Resposta nova, só para quem clicou: o cartão não muda.
async fn show_missing(click: &Click<'_>, id: i64) -> Result<(), BotError> {
    click.acknowledge().await?;
    match who_is_missing(click, id, 0).await {
        Ok(reply) => {
            let followup =
                reply.to_slash_followup_response(CreateInteractionResponseFollowup::new());
            click
                .interaction
                .create_followup(click.http, followup)
                .await?;
            Ok(())
        }
        Err(error) => click.failed(&error).await,
    }
}

async fn missing_page(click: &Click<'_>, id: i64, page: u32) -> Result<(), BotError> {
    click.acknowledge().await?;
    match who_is_missing(click, id, page).await {
        Ok(reply) => {
            let edit = reply.to_slash_initial_response_edit(EditInteractionResponse::new());
            click.interaction.edit_response(click.http, edit).await?;
            Ok(())
        }
        Err(error) => click.failed(&error).await,
    }
}

async fn nudge(click: &Click<'_>, id: i64) -> Result<(), BotError> {
    click.acknowledge().await?;
    let result = service::nudge(
        &click.repo,
        &click.discord,
        click.server(),
        id,
        click.actor(),
        Utc::now(),
    )
    .await;
    match result {
        Ok(outcome) => click.respond(texts::nudge_text(&outcome)).await,
        Err(error) => failed_on_missing_view(click, &error).await,
    }
}

async fn cancel(click: &Click<'_>, id: i64) -> Result<(), BotError> {
    click.acknowledge().await?;
    let result = service::cancel(
        &click.repo,
        &click.discord,
        click.server(),
        id,
        click.actor(),
        Utc::now(),
    )
    .await;
    match result {
        Ok(_) => {
            remove_buttons(click).await?;
            click.respond(format!("Comunicado #{id} cancelado.")).await
        }
        Err(error) => failed_on_missing_view(click, &error).await,
    }
}

async fn remove_buttons(click: &Click<'_>) -> Result<(), BotError> {
    let no_buttons = EditInteractionResponse::new().components(vec![]);
    click
        .interaction
        .edit_response(click.http, no_buttons)
        .await?;
    Ok(())
}

/// Na mensagem de **Quem falta**, um comunicado já cancelado perde os botões.
async fn failed_on_missing_view(click: &Click<'_>, error: &ActionError) -> Result<(), BotError> {
    if matches!(error, ActionError::Denied(Denied::Cancelled)) {
        remove_buttons(click).await?;
    }
    click.failed(error).await
}

async fn list_page(click: &Click<'_>, page: u32) -> Result<(), BotError> {
    click.acknowledge().await?;
    let result = service::list(
        &click.repo,
        &click.data.config.areas,
        &roles(click.interaction.member.as_ref()),
        click.server(),
        click.user(),
        page,
    )
    .await;
    let (items, has_next) = match result {
        Ok(parsed) => parsed,
        Err(SendError::Database(error)) => return Err(error.into()),
        Err(_) => return click.respond(texts::TEAM_ONLY_VIEW).await,
    };
    let reply = messages::list(&items, &click.data.config.areas, page, has_next);
    let edit = reply.to_slash_initial_response_edit(EditInteractionResponse::new());
    // A mensagem de lista vazia tem texto; as outras precisam apagá-lo.
    let edit = if items.is_empty() {
        edit
    } else {
        edit.content("")
    };
    click.interaction.edit_response(click.http, edit).await?;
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
        send(http, data, form, &audience).await
    } else {
        CreateReply::default().content(OTHER_SERVER)
    };
    let followup = reply
        .ephemeral(true)
        .to_slash_followup_response(CreateInteractionResponseFollowup::new());
    form.create_followup(http, followup).await?;
    Ok(())
}

async fn send(
    http: &Arc<Http>,
    data: &BotData,
    form: &ModalInteraction,
    code: &str,
) -> CreateReply {
    let title = value(form, messages::FIELD_TITLE);
    let text = value(form, messages::FIELD_TEXT);
    let give_back = |reason: &str| messages::return_text(reason, title, text);
    let choice: Vec<String> = code.split(',').map(str::to_owned).collect();
    let Some(audience) = Audience::from_choice(&choice, &data.config.areas) else {
        return give_back("Essa área não existe mais.");
    };
    let input = match parse_input(title, text) {
        Ok(input) => input,
        Err(InputError::Empty(field)) => {
            return give_back(&format!("O campo {field} é obrigatório."))
        }
        Err(InputError::TooLong(field, maximum)) => {
            return give_back(&format!(
                "O campo {field} aceita no máximo {maximum} caracteres."
            ))
        }
    };
    let sending = Draft {
        server_id: data.config.server_id,
        author_id: form.user.id.get() as i64,
        roles: roles(form.member.as_ref()),
        audience,
        input,
        now: Utc::now(),
    };
    let discord = Discord {
        http: http.clone(),
        config: data.config.clone(),
    };
    let result = service::send(
        &Announcements::new_item(&data.repo),
        &discord,
        &data.config.areas,
        data.config.announcements_channel_id,
        sending,
    )
    .await;
    match result {
        Ok(announcement) => CreateReply::default().content(format!(
            "Comunicado #{} enviado para {} pessoa(s).",
            announcement.id, announcement.total
        )),
        Err(error) => {
            if let SendError::Database(detail) = &error {
                tracing::error!(error = %detail, "não enviei o comunicado");
            }
            give_back(&texts::send_error_text(&error))
        }
    }
}
