//! O que as reuniões mostram. Texto digitado vai sempre em embed, sem menções.

use poise::serenity_prelude::{
    ButtonStyle, CreateActionRow, CreateButton, CreateEmbed, CreateInputText, CreateMessage,
    CreateModal, EditMessage, InputTextStyle, RoleId,
};
use poise::CreateReply;

use super::ids::Id;
use crate::audience::Audience;
use crate::config::Area;
use crate::discord::messages::{
    audience_label, audience_menu as shared_audience_menu, no_mentions,
};
use crate::meeting::domain::{Answer, Meeting, State};
use crate::meeting::input::{MAX_LOCATION, MAX_TITLE};
use crate::meeting::repo::Listed;

pub const FIELD_TITLE: &str = "titulo";
pub const FIELD_DATE: &str = "data";
pub const FIELD_TIME: &str = "hora";
pub const FIELD_LOCATION: &str = "local";
const MAX_NAMES: usize = 40;
const DATE_LENGTH: u16 = 10;
const TIME_LENGTH: u16 = 5;

pub fn audience_menu(areas: &[Area]) -> CreateReply {
    shared_audience_menu(Id::Audience.text(), "Para quem é a reunião?", areas)
}

pub fn form(audience: &Audience) -> CreateModal {
    let title = input("Título", FIELD_TITLE, MAX_TITLE as u16);
    let date = input("Data", FIELD_DATE, DATE_LENGTH).placeholder("DD/MM/AAAA");
    let time = input("Hora (de Brasília)", FIELD_TIME, TIME_LENGTH).placeholder("HH:MM");
    let location = input(
        "Local ou link (opcional)",
        FIELD_LOCATION,
        MAX_LOCATION as u16,
    )
    .placeholder("Não coloque senhas ou dados pessoais.")
    .required(false);
    CreateModal::new(
        Id::Form(audience.code()).text(),
        "Reunião (sem dados pessoais)",
    )
    .components(
        [title, date, time, location]
            .map(CreateActionRow::InputText)
            .to_vec(),
    )
}

pub fn card(meeting: &Meeting, areas: &[Area]) -> CreateMessage {
    let roles: Vec<RoleId> = meeting
        .audience
        .areas(areas)
        .map(|area| RoleId::new(area.role_id as u64))
        .collect();
    let mentions: String = roles.iter().map(|id| format!("<@&{id}> ")).collect();
    CreateMessage::new()
        .content(format!("{mentions}Reunião"))
        .embed(card_embed(meeting, areas))
        .components(card_buttons(meeting.id))
        .allowed_mentions(no_mentions().roles(roles))
}

pub fn card_edit(meeting: &Meeting, areas: &[Area], closed: bool) -> EditMessage {
    let buttons = if closed {
        vec![]
    } else {
        card_buttons(meeting.id)
    };
    EditMessage::new()
        .embed(card_embed(meeting, areas))
        .components(buttons)
        .allowed_mentions(no_mentions())
}

pub fn cancelled_notice(meeting: &Meeting) -> CreateMessage {
    CreateMessage::new()
        .content(format!(
            "A reunião #{}, de {}, foi cancelada.",
            meeting.id,
            when(meeting, 'F')
        ))
        .embed(CreateEmbed::new().title(card_title(meeting)))
        .allowed_mentions(no_mentions())
}

pub fn reminder(meeting: &Meeting, link: Option<&str>) -> CreateMessage {
    let mut content = format!(
        "Lembrete: a reunião #{} começa {}.",
        meeting.id,
        when(meeting, 'R')
    );
    if let Some(link) = link {
        content = format!("{content} {link}");
    }
    let mut embed = CreateEmbed::new().title(card_title(meeting));
    if let Some(location) = &meeting.location {
        embed = embed.field("Local", plain_links(location), false);
    }
    CreateMessage::new()
        .content(content)
        .embed(embed)
        .allowed_mentions(no_mentions())
}

pub fn list(items: &[Listed], server_id: i64, page: u32, has_next: bool) -> CreateReply {
    let reply = CreateReply::default()
        .ephemeral(true)
        .allowed_mentions(no_mentions())
        .components(list_buttons(page, has_next));
    if items.is_empty() {
        return reply.content("Você não tem reuniões marcadas.");
    }
    let embed = items.iter().fold(
        CreateEmbed::new().title("Suas próximas reuniões"),
        |embed, item| embed.field(card_title(&item.meeting), list_line(item, server_id), false),
    );
    reply.embed(embed)
}

pub fn return_text(
    reason: &str,
    title: &str,
    date: &str,
    time: &str,
    location: &str,
) -> CreateReply {
    let typed = CreateEmbed::new()
        .title("O que você digitou")
        .description(format!(
            "**Título**\n{title}\n\n**Data**\n{date}\n\n**Hora**\n{time}\n\n**Local**\n{location}"
        ));
    CreateReply::default()
        .content(reason)
        .embed(typed)
        .ephemeral(true)
        .allowed_mentions(no_mentions())
}

fn input(label: &str, id: &str, maximum: u16) -> CreateInputText {
    CreateInputText::new(InputTextStyle::Short, label, id).max_length(maximum)
}

fn card_title(meeting: &Meeting) -> String {
    format!("#{} · {}", meeting.id, meeting.title)
}

/// Sem `[texto](endereço)`: o link mostrado é sempre o que abre.
fn plain_links(text: &str) -> String {
    text.replace('[', "\\[").replace(']', "\\]")
}

/// Horário do Discord: cada pessoa vê no próprio fuso.
fn when(meeting: &Meeting, style: char) -> String {
    format!("<t:{}:{style}>", meeting.starts_at.timestamp())
}

fn going_names(going: &[i64]) -> String {
    if going.is_empty() {
        return "Ninguém ainda".to_owned();
    }
    let names: Vec<String> = going
        .iter()
        .take(MAX_NAMES)
        .map(|id| format!("<@{id}>"))
        .collect();
    let rest = going.len().saturating_sub(MAX_NAMES);
    if rest == 0 {
        return names.join(", ");
    }
    format!("{} e mais {rest}", names.join(", "))
}

fn card_embed(meeting: &Meeting, areas: &[Area]) -> CreateEmbed {
    let mut embed =
        CreateEmbed::new()
            .title(card_title(meeting))
            .field("Quando", when(meeting, 'F'), false);
    if let Some(location) = &meeting.location {
        embed = embed.field("Local", plain_links(location), false);
    }
    let answers = format!(
        "{} vão · {} não vão · {} sem resposta",
        meeting.going.len(),
        meeting.not_going,
        meeting.unanswered
    );
    embed = embed
        .field("Marcada por", format!("<@{}>", meeting.author_id), true)
        .field("Para", audience_label(&meeting.audience, areas), true)
        .field("Respostas", answers, false)
        .field("Quem vai", going_names(&meeting.going), false);
    match meeting.state {
        State::Scheduled => embed,
        State::Cancelled => embed.field("Estado", "Cancelada", true),
    }
}

fn button(id: Id, label: &str, style: ButtonStyle) -> CreateButton {
    CreateButton::new(id.text()).label(label).style(style)
}

fn card_buttons(id: i64) -> Vec<CreateActionRow> {
    vec![CreateActionRow::Buttons(vec![
        button(Id::Going(id), "Vou", ButtonStyle::Success),
        button(Id::NotGoing(id), "Não vou", ButtonStyle::Secondary),
        button(Id::Cancel(id), "Cancelar", ButtonStyle::Danger),
    ])]
}

fn list_line(item: &Listed, server_id: i64) -> String {
    let answer = match item.answer {
        Some(Answer::Yes) => "você vai",
        Some(Answer::No) => "você não vai",
        None => "sem resposta",
    };
    let line = format!("{} · {answer}", when(&item.meeting, 'f'));
    match item.message_id {
        Some(message) => format!(
            "{line} · https://discord.com/channels/{server_id}/{}/{message}",
            item.channel_id
        ),
        None => line,
    }
}

fn list_buttons(page: u32, has_next: bool) -> Vec<CreateActionRow> {
    let mut navigation = Vec::new();
    if page > 0 {
        let id = Id::List(page - 1);
        navigation.push(button(id, "Anterior", ButtonStyle::Secondary));
    }
    if has_next {
        let id = Id::List(page + 1);
        navigation.push(button(id, "Próxima", ButtonStyle::Secondary));
    }
    if navigation.is_empty() {
        return vec![];
    }
    vec![CreateActionRow::Buttons(navigation)]
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;
    use poise::serenity_prelude::{CreateInteractionResponse, CreateInteractionResponseMessage};
    use serde::Serialize;
    use serde_json::{json, Value};

    use super::*;

    const DANGEROUS: &str = "@everyone @here <@&999> <@888>";

    fn areas() -> Vec<Area> {
        let area = |key: &str, role_id, channel_id| Area {
            key: key.into(),
            name: key.to_uppercase(),
            role_id,
            channel_id,
        };
        vec![area("rh", 10, 100), area("suporte", 20, 200)]
    }

    fn meeting() -> Meeting {
        Meeting {
            id: 12,
            server_id: 1,
            audience: Audience::Areas(vec!["rh".into()]),
            title: DANGEROUS.into(),
            location: Some(DANGEROUS.into()),
            starts_at: DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
            author_id: 1,
            state: State::Scheduled,
            going: vec![1, 2],
            not_going: 3,
            unanswered: 4,
        }
    }

    fn json_of(value: impl Serialize) -> Value {
        serde_json::to_value(value).unwrap()
    }

    fn reply(reply: CreateReply) -> Value {
        json_of(reply.to_slash_initial_response(CreateInteractionResponseMessage::new()))
    }

    fn mentions(json: &Value) -> (Value, Value) {
        let allowed = &json["allowed_mentions"];
        assert_eq!(allowed["parse"], json!([]), "{json}");
        let list = |key: &str| match allowed[key].clone() {
            Value::Null => json!([]),
            list => list,
        };
        (list("roles"), list("users"))
    }

    fn buttons(json: &Value) -> Vec<String> {
        json["components"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|row| row["components"].as_array().unwrap())
            .map(|button| button["custom_id"].as_str().unwrap().to_owned())
            .collect()
    }

    fn field<'a>(json: &'a Value, name: &str) -> &'a str {
        json["embeds"][0]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|field| field["name"] == name)
            .and_then(|field| field["value"].as_str())
            .unwrap_or_else(|| panic!("sem o campo {name}: {json}"))
    }

    #[test]
    fn form_has_four_fields_with_limits() {
        let modal = form(&Audience::Everyone);
        let json = json_of(CreateInteractionResponse::Modal(modal));
        assert_eq!(json["data"]["custom_id"], "reuniao:form:*");
        let input = |i: usize| json["data"]["components"][i]["components"][0].clone();
        let limits: Vec<Value> = (0..4).map(|i| input(i)["max_length"].clone()).collect();
        assert_eq!(limits, [json!(100), json!(10), json!(5), json!(200)]);
        assert_eq!(input(3)["required"], false);
        assert_eq!(
            input(3)["placeholder"],
            "Não coloque senhas ou dados pessoais."
        );
    }

    #[test]
    fn card_mentions_only_audience_roles() {
        let json = json_of(card(&meeting(), &areas()));
        assert_eq!(mentions(&json), (json!(["10"]), json!([])));
        assert_eq!(
            buttons(&json),
            ["reuniao:vou:12", "reuniao:nao:12", "reuniao:cancelar:12"]
        );
        assert_eq!(field(&json, "Quando"), "<t:1800000000:F>");
        assert_eq!(field(&json, "Para"), "RH");
        assert_eq!(
            field(&json, "Respostas"),
            "2 vão · 3 não vão · 4 sem resposta"
        );
        assert_eq!(field(&json, "Quem vai"), "<@1>, <@2>");
    }

    #[test]
    fn everyone_in_title_or_location_does_not_notify() {
        let json = json_of(card(&meeting(), &areas()));
        let content = json["content"].as_str().unwrap();
        assert!(!content.contains("@everyone") && !content.contains("999"));
        assert_eq!(field(&json, "Local"), DANGEROUS);
    }

    #[test]
    fn edit_reminder_notice_and_list_do_not_mention() {
        let nothing = (json!([]), json!([]));
        let edit = json_of(card_edit(&meeting(), &areas(), false));
        assert_eq!(mentions(&edit), nothing);
        let reminded = json_of(reminder(&meeting(), Some("https://x/1/2/3")));
        assert_eq!(mentions(&reminded), nothing);
        assert!(reminded["content"]
            .as_str()
            .unwrap()
            .contains("https://x/1/2/3"));
        assert_eq!(mentions(&json_of(cancelled_notice(&meeting()))), nothing);
        let returned = reply(return_text("Erro.", DANGEROUS, "d", "h", DANGEROUS));
        assert_eq!(mentions(&returned), nothing);
        assert_eq!(returned["content"], "Erro.");
    }

    #[test]
    fn location_cannot_disguise_a_link() {
        let disguised = Meeting {
            location: Some("[https://meet.exemplo](https://outro.exemplo)".into()),
            ..meeting()
        };
        let escaped = "\\[https://meet.exemplo\\](https://outro.exemplo)";
        let json = json_of(card(&disguised, &areas()));
        assert_eq!(field(&json, "Local"), escaped);
        let json = json_of(reminder(&disguised, None));
        assert_eq!(field(&json, "Local"), escaped);
        let plain = Meeting {
            location: Some("https://meet.exemplo/a_b".into()),
            ..meeting()
        };
        let json = json_of(card(&plain, &areas()));
        assert_eq!(field(&json, "Local"), "https://meet.exemplo/a_b");
    }

    #[test]
    fn closed_card_has_no_buttons() {
        let edit = json_of(card_edit(&meeting(), &areas(), true));
        assert_eq!(edit["components"], json!([]));
        let cancelled = Meeting {
            state: State::Cancelled,
            ..meeting()
        };
        let edit = json_of(card_edit(&cancelled, &areas(), true));
        assert_eq!(field(&edit, "Estado"), "Cancelada");
    }

    #[test]
    fn card_lists_40_names_then_more_within_1024() {
        let crowded = Meeting {
            going: (0..55).map(|i| i64::MAX - i).collect(),
            ..meeting()
        };
        let json = json_of(card(&crowded, &areas()));
        let names = field(&json, "Quem vai");
        assert_eq!(names.matches("<@").count(), 40);
        assert!(names.ends_with("e mais 15"), "{names}");
        assert!(names.chars().count() <= 1024, "{}", names.chars().count());
    }

    #[test]
    fn list_shows_answer_and_link() {
        let item = Listed {
            meeting: meeting(),
            answer: Some(Answer::No),
            channel_id: 100,
            message_id: Some(7),
        };
        let json = reply(list(&[item], 1, 1, true));
        let value = json["embeds"][0]["fields"][0]["value"].as_str().unwrap();
        assert!(value.contains("você não vai"), "{value}");
        assert!(value.contains("https://discord.com/channels/1/100/7"));
        assert_eq!(buttons(&json), ["reuniao:lista:0", "reuniao:lista:2"]);
        let empty = reply(list(&[], 1, 0, false));
        assert!(empty["content"].as_str().unwrap().contains("não tem"));
    }
}
