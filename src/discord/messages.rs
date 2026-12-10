//! Monta o que o bot mostra. Texto digitado vai sempre em embed, sem menções.

use poise::serenity_prelude::{
    ButtonStyle, CreateActionRow, CreateAllowedMentions, CreateButton, CreateEmbed,
    CreateEmbedFooter, CreateInputText, CreateMessage, CreateModal, CreateSelectMenu,
    CreateSelectMenuKind, CreateSelectMenuOption, EditMessage, InputTextStyle, RoleId, UserId,
};
use poise::CreateReply;

use super::ids::Id;
use crate::audience::{Audience, EVERYONE};
use crate::config::Area;
use crate::request::domain::{Notice, Request, State};
use crate::request::input::{InputError, MAX_DESCRIPTION, MAX_REASON, MAX_TITLE};
use crate::request::service::Target;

pub const FIELD_TITLE: &str = "titulo";
pub const FIELD_DESCRIPTION: &str = "descricao";
pub const FIELD_DEADLINE: &str = "prazo";
pub const FIELD_REASON: &str = "motivo";
const DATE_LENGTH: u16 = 10;

pub fn card(request: &Request, area_name: &str, role_id: Option<i64>) -> CreateMessage {
    let (mention, allowed) = mention_role(role_id);
    CreateMessage::new()
        .content(format!("{mention}Pedido para {area_name}"))
        .embed(card_embed(request).footer(CreateEmbedFooter::new(area_name)))
        .components(card_buttons(request))
        .allowed_mentions(allowed)
}

/// Editar não muda o texto da menção nem notifica ninguém.
pub fn card_edit(request: &Request, area_name: &str) -> EditMessage {
    EditMessage::new()
        .embed(card_embed(request).footer(CreateEmbedFooter::new(area_name)))
        .components(card_buttons(request))
        .allowed_mentions(no_mentions())
}

pub fn direct_notice(notice: Notice, request: &Request) -> CreateMessage {
    let number = request.id;
    let text = match notice {
        Notice::Confirmation => format!("Seu pedido #{number} foi enviado."),
        Notice::Claimed => format!("Alguém pegou o seu pedido #{number}."),
        Notice::Released => format!("O pedido #{number} voltou a ficar disponível."),
        Notice::Done => format!("O seu pedido #{number} foi concluído."),
        Notice::Declined => format!("O seu pedido #{number} foi recusado."),
        Notice::CancelledWithAssignee => {
            format!("O pedido #{number}, que você tinha pegado, foi cancelado.")
        }
    };
    let buttons = match notice {
        Notice::Confirmation => vec![CreateActionRow::Buttons(vec![button(
            Id::Cancel(number),
            "Cancelar",
            ButtonStyle::Danger,
        )])],
        _ => vec![],
    };
    CreateMessage::new()
        .content(text)
        .embed(card_embed(request))
        .components(buttons)
        .allowed_mentions(no_mentions())
}

pub fn direct_reminder(request: &Request) -> CreateMessage {
    CreateMessage::new()
        .content(format!(
            "Lembrete: o pedido #{}, que você pegou, vence em {}.",
            request.id,
            date(request)
        ))
        .embed(card_embed(request))
        .allowed_mentions(no_mentions())
}

pub fn channel_reminder(request: &Request, target: Target, role_id: Option<i64>) -> CreateMessage {
    let (mention, allowed) = match target {
        Target::Role => mention_role(role_id),
        Target::Person(id) => (
            format!("<@{id}> "),
            no_mentions().users(vec![UserId::new(id as u64)]),
        ),
    };
    CreateMessage::new()
        .content(format!(
            "{mention}Lembrete: o pedido #{} vence em {}.",
            request.id,
            date(request)
        ))
        .embed(card_embed(request))
        .allowed_mentions(allowed)
}

pub fn list(
    items: &[Request],
    areas: &[Area],
    user_id: i64,
    page: u32,
    has_next: bool,
) -> CreateReply {
    let reply = CreateReply::default()
        .ephemeral(true)
        .allowed_mentions(no_mentions())
        .components(list_buttons(items, user_id, page, has_next));
    if items.is_empty() {
        return reply.content("Você não tem pedidos em aberto.");
    }
    let embed = items.iter().fold(
        CreateEmbed::new().title("Seus pedidos em aberto"),
        |embed, request| {
            embed.field(
                format!("#{} · {}", request.id, request.title),
                summary(request, areas, user_id),
                false,
            )
        },
    );
    reply.embed(embed)
}

pub fn new_form(area: &Area) -> CreateModal {
    let title = field(
        InputTextStyle::Short,
        "Título",
        FIELD_TITLE,
        MAX_TITLE as u16,
    );
    let description = field(
        InputTextStyle::Paragraph,
        "Descrição",
        FIELD_DESCRIPTION,
        MAX_DESCRIPTION as u16,
    )
    .placeholder("Não coloque senhas ou dados pessoais.");
    let deadline = field(
        InputTextStyle::Short,
        "Prazo (opcional)",
        FIELD_DEADLINE,
        DATE_LENGTH,
    )
    .placeholder("DD/MM/AAAA")
    .required(false);
    CreateModal::new(
        Id::NewForm(area.key.clone()).text(),
        "Novo pedido (sem dados pessoais)",
    )
    .components(
        [title, description, deadline]
            .map(CreateActionRow::InputText)
            .to_vec(),
    )
}

pub fn decline_form(id: i64) -> CreateModal {
    let reason = field(
        InputTextStyle::Paragraph,
        "Motivo",
        FIELD_REASON,
        MAX_REASON as u16,
    );
    CreateModal::new(Id::DeclineForm(id).text(), format!("Recusar pedido #{id}"))
        .components(vec![CreateActionRow::InputText(reason)])
}

/// Devolve o texto digitado junto do erro, para a pessoa não o perder.
pub fn return_text(reason: &str, title: &str, description: &str, deadline: &str) -> CreateReply {
    let mut text = format!("**Título**\n{title}\n\n**Descrição**\n{description}");
    if !deadline.trim().is_empty() {
        text = format!("{text}\n\n**Prazo**\n{deadline}");
    }
    let typed = CreateEmbed::new()
        .title("O que você digitou")
        .description(text);
    CreateReply::default()
        .content(reason)
        .embed(typed)
        .ephemeral(true)
        .allowed_mentions(no_mentions())
}

pub fn input_error(
    error: &InputError,
    title: &str,
    description: &str,
    deadline: &str,
) -> CreateReply {
    return_text(&input_error_text(error), title, description, deadline)
}

pub fn input_error_text(error: &InputError) -> String {
    match error {
        InputError::Empty(field) => format!("O campo {field} é obrigatório."),
        InputError::TooLong(field, maximum) => {
            format!("O campo {field} aceita no máximo {maximum} caracteres.")
        }
        InputError::InvalidDeadline => {
            "Prazo inválido. Use DD/MM/AAAA, como 25/01/2027, ou deixe em branco.".to_owned()
        }
        InputError::PastDeadline => {
            "O prazo já passou. Use hoje ou uma data futura, em DD/MM/AAAA.".to_owned()
        }
    }
}

/// Menu de destino, com "Todos" e as áreas. Visível só para quem chamou.
pub(super) fn audience_menu(custom_id: String, question: &str, areas: &[Area]) -> CreateReply {
    let mut choices = vec![CreateSelectMenuOption::new("Todos", EVERYONE)];
    choices.extend(
        areas
            .iter()
            .map(|area| CreateSelectMenuOption::new(&area.name, &area.key)),
    );
    let maximum = choices.len() as u8;
    let menu = CreateSelectMenu::new(custom_id, CreateSelectMenuKind::String { options: choices })
        .placeholder("Escolha quem recebe")
        .min_values(1)
        .max_values(maximum);
    CreateReply::default()
        .content(question)
        .components(vec![CreateActionRow::SelectMenu(menu)])
        .ephemeral(true)
}

/// "Todos" ou os nomes das áreas. Área que saiu da configuração aparece pela chave.
pub(super) fn audience_label(audience: &Audience, areas: &[Area]) -> String {
    let Audience::Areas(keys) = audience else {
        return "Todos".to_owned();
    };
    let names: Vec<&str> = keys
        .iter()
        .map(|key| {
            areas
                .iter()
                .find(|area| &area.key == key)
                .map_or(key.as_str(), |area| area.name.as_str())
        })
        .collect();
    names.join(", ")
}

/// `parse` vazio: nada é notificado, a não ser o que for liberado depois.
pub(super) fn no_mentions() -> CreateAllowedMentions {
    CreateAllowedMentions::new()
}

fn mention_role(role_id: Option<i64>) -> (String, CreateAllowedMentions) {
    match role_id {
        Some(id) => (
            format!("<@&{id}> "),
            no_mentions().roles(vec![RoleId::new(id as u64)]),
        ),
        None => (String::new(), no_mentions()),
    }
}

fn date(request: &Request) -> String {
    request.deadline.map_or_else(
        || "sem prazo".to_owned(),
        |d| d.format("%d/%m/%Y").to_string(),
    )
}

fn card_embed(request: &Request) -> CreateEmbed {
    let mut embed = CreateEmbed::new()
        .title(format!("#{} · {}", request.id, request.title))
        .description(&request.description)
        .field("Pedido por", format!("<@{}>", request.requester_id), true)
        .field("Prazo", date(request), true)
        .field("Estado", request.state.label(), true);
    if let Some(id) = request.assignee_id {
        embed = embed.field("Responsável", format!("<@{id}>"), true);
    }
    if let Some(reason) = &request.decline_reason {
        embed = embed.field("Motivo da recusa", reason, false);
    }
    embed
}

fn summary(request: &Request, areas: &[Area], user_id: i64) -> String {
    let area = areas
        .iter()
        .find(|a| a.key == request.area)
        .map_or(request.area.as_str(), |a| a.name.as_str());
    let part = if request.requester_id == user_id {
        "você pediu"
    } else {
        "você pegou"
    };
    format!(
        "{area} · {} · {} · {part}",
        request.state.label(),
        date(request)
    )
}

fn button(id: Id, label: impl Into<String>, style: ButtonStyle) -> CreateButton {
    CreateButton::new(id.text()).label(label).style(style)
}

fn card_buttons(request: &Request) -> Vec<CreateActionRow> {
    let id = request.id;
    let buttons = match request.state {
        State::Open => vec![
            button(Id::Claim(id), "Peguei", ButtonStyle::Primary),
            button(Id::Decline(id), "Recusar", ButtonStyle::Secondary),
        ],
        State::InProgress => vec![
            button(Id::Done(id), "Feito", ButtonStyle::Success),
            button(Id::Release(id), "Soltar", ButtonStyle::Secondary),
        ],
        State::Done | State::Declined | State::Cancelled => return vec![],
    };
    vec![CreateActionRow::Buttons(buttons)]
}

fn list_buttons(
    items: &[Request],
    user_id: i64,
    page: u32,
    has_next: bool,
) -> Vec<CreateActionRow> {
    let cancel: Vec<CreateButton> = items
        .iter()
        .filter(|p| p.requester_id == user_id)
        .map(|p| {
            let id = Id::CancelFromList { id: p.id, page };
            button(id, format!("Cancelar #{}", p.id), ButtonStyle::Danger)
        })
        .collect();
    let mut navigation = Vec::new();
    if page > 0 {
        let id = Id::Page(page - 1);
        navigation.push(button(id, "Anterior", ButtonStyle::Secondary));
    }
    if has_next {
        let id = Id::Page(page + 1);
        navigation.push(button(id, "Próxima", ButtonStyle::Secondary));
    }
    [cancel, navigation]
        .into_iter()
        .filter(|row| !row.is_empty())
        .map(CreateActionRow::Buttons)
        .collect()
}

fn field(style: InputTextStyle, label: &str, id: &str, maximum: u16) -> CreateInputText {
    CreateInputText::new(style, label, id).max_length(maximum)
}
