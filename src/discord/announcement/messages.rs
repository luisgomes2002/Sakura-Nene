//! O que os comunicados mostram. Texto digitado vai sempre em embed, sem menções.

use poise::serenity_prelude::{
    ButtonStyle, CreateActionRow, CreateButton, CreateEmbed, CreateInputText, CreateMessage,
    CreateModal, CreateSelectMenu, CreateSelectMenuKind, CreateSelectMenuOption, EditMessage,
    InputTextStyle, RoleId,
};
use poise::CreateReply;

use super::ids::Id;
use crate::announcement::domain::{Announcement, Audience, State, EVERYONE};
use crate::announcement::input::{MAX_TEXT, MAX_TITLE};
use crate::config::Area;
use crate::discord::messages::no_mentions;

pub const FIELD_TITLE: &str = "titulo";
pub const FIELD_TEXT: &str = "texto";
pub const PEOPLE_PER_PAGE: usize = 20;

pub fn audience_menu(areas: &[Area]) -> CreateReply {
    let mut choices = vec![CreateSelectMenuOption::new("Todos", EVERYONE)];
    choices.extend(
        areas
            .iter()
            .map(|area| CreateSelectMenuOption::new(&area.name, &area.key)),
    );
    let maximum = choices.len() as u8;
    let menu = CreateSelectMenu::new(
        Id::Audience.text(),
        CreateSelectMenuKind::String { options: choices },
    )
    .placeholder("Escolha quem recebe")
    .min_values(1)
    .max_values(maximum);
    CreateReply::default()
        .content("Para quem é o comunicado?")
        .components(vec![CreateActionRow::SelectMenu(menu)])
        .ephemeral(true)
}

pub fn form(audience: &Audience) -> CreateModal {
    let title = CreateInputText::new(InputTextStyle::Short, "Título", FIELD_TITLE)
        .max_length(MAX_TITLE as u16);
    let text = CreateInputText::new(InputTextStyle::Paragraph, "Texto", FIELD_TEXT)
        .max_length(MAX_TEXT as u16)
        .placeholder("Não coloque senhas ou dados pessoais.");
    CreateModal::new(
        Id::Form(audience.code()).text(),
        "Comunicado (sem dados pessoais)",
    )
    .components([title, text].map(CreateActionRow::InputText).to_vec())
}

pub fn card(announcement: &Announcement, areas: &[Area]) -> CreateMessage {
    let roles: Vec<RoleId> = announcement
        .audience
        .areas(areas)
        .map(|area| RoleId::new(area.role_id as u64))
        .collect();
    let mentions: String = roles.iter().map(|id| format!("<@&{id}> ")).collect();
    CreateMessage::new()
        .content(format!("{mentions}Comunicado"))
        .embed(card_embed(announcement, areas))
        .components(card_buttons(announcement))
        .allowed_mentions(no_mentions().roles(roles))
}

pub fn card_edit(announcement: &Announcement, areas: &[Area]) -> EditMessage {
    EditMessage::new()
        .embed(card_embed(announcement, areas))
        .components(card_buttons(announcement))
        .allowed_mentions(no_mentions())
}

pub fn nudge(announcement: &Announcement, link: &str) -> CreateMessage {
    CreateMessage::new()
        .content(format!(
            "Você ainda não confirmou a leitura do comunicado #{}. Abra e clique em **Li**: {link}",
            announcement.id
        ))
        .embed(CreateEmbed::new().title(card_title(announcement)))
        .allowed_mentions(no_mentions())
}

pub fn missing(announcement: &Announcement, pending: &[i64], page: u32) -> CreateReply {
    let base = CreateReply::default()
        .ephemeral(true)
        .allowed_mentions(no_mentions());
    let page_count = pending.len().div_ceil(PEOPLE_PER_PAGE).max(1);
    let page = (page as usize).min(page_count - 1);
    let names: Vec<String> = pending
        .iter()
        .skip(page * PEOPLE_PER_PAGE)
        .take(PEOPLE_PER_PAGE)
        .map(|id| format!("<@{id}>"))
        .collect();
    let body = if pending.is_empty() {
        "Todos já leram.".to_owned()
    } else {
        names.join("\n")
    };
    let embed = CreateEmbed::new()
        .title(format!(
            "Quem falta ler o #{} ({})",
            announcement.id,
            pending.len()
        ))
        .description(body);
    base.embed(embed)
        .components(missing_buttons(announcement, pending, page, page_count))
}

pub fn list(items: &[Announcement], areas: &[Area], page: u32, has_next: bool) -> CreateReply {
    let reply = CreateReply::default()
        .ephemeral(true)
        .allowed_mentions(no_mentions())
        .components(list_buttons(items, page, has_next));
    if items.is_empty() {
        return reply.content("Você não tem comunicados ativos.");
    }
    let embed = items.iter().fold(
        CreateEmbed::new().title("Seus comunicados ativos"),
        |embed, c| {
            embed.field(
                card_title(c),
                format!("{} · {}", audience_label(c, areas), reads(c)),
                false,
            )
        },
    );
    reply.embed(embed)
}

pub fn return_text(reason: &str, title: &str, text: &str) -> CreateReply {
    let typed = CreateEmbed::new()
        .title("O que você digitou")
        .description(format!("**Título**\n{title}\n\n**Texto**\n{text}"));
    CreateReply::default()
        .content(reason)
        .embed(typed)
        .ephemeral(true)
        .allowed_mentions(no_mentions())
}

fn card_title(announcement: &Announcement) -> String {
    format!("#{} · {}", announcement.id, announcement.title)
}

/// "Todos" ou os nomes das áreas. Área que saiu da configuração aparece pela chave.
fn audience_label(announcement: &Announcement, areas: &[Area]) -> String {
    let Audience::Areas(keys) = &announcement.audience else {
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

fn reads(announcement: &Announcement) -> String {
    format!(
        "{} de {} leram",
        announcement.read_count, announcement.total
    )
}

fn card_embed(announcement: &Announcement, areas: &[Area]) -> CreateEmbed {
    let embed = CreateEmbed::new()
        .title(card_title(announcement))
        .description(&announcement.text)
        .field(
            "Enviado por",
            format!("<@{}>", announcement.author_id),
            true,
        )
        .field("Para", audience_label(announcement, areas), true)
        .field("Leituras", reads(announcement), true);
    match announcement.state {
        State::Active => embed,
        State::Cancelled => embed.field("Estado", "Cancelado", true),
    }
}

fn button(id: Id, label: impl Into<String>, style: ButtonStyle) -> CreateButton {
    CreateButton::new(id.text()).label(label).style(style)
}

fn rows(groups: [Vec<CreateButton>; 2]) -> Vec<CreateActionRow> {
    groups
        .into_iter()
        .filter(|row| !row.is_empty())
        .map(CreateActionRow::Buttons)
        .collect()
}

fn card_buttons(announcement: &Announcement) -> Vec<CreateActionRow> {
    if announcement.state == State::Cancelled {
        return vec![];
    }
    let id = announcement.id;
    vec![CreateActionRow::Buttons(vec![
        button(Id::Read(id), "Li", ButtonStyle::Primary),
        button(Id::ShowMissing(id), "Quem falta", ButtonStyle::Secondary),
    ])]
}

fn missing_buttons(
    announcement: &Announcement,
    pending: &[i64],
    page: usize,
    page_count: usize,
) -> Vec<CreateActionRow> {
    let id = announcement.id;
    let go_to = |page: usize, label| {
        let target_id = Id::MissingPage {
            id,
            page: page as u32,
        };
        button(target_id, label, ButtonStyle::Secondary)
    };
    let mut navigation = Vec::new();
    if page > 0 {
        navigation.push(go_to(page - 1, "Anterior"));
    }
    if page + 1 < page_count {
        navigation.push(go_to(page + 1, "Próxima"));
    }
    let mut actions = Vec::new();
    if announcement.state == State::Active {
        if !pending.is_empty() {
            actions.push(button(Id::Nudge(id), "Cobrar", ButtonStyle::Primary));
        }
        actions.push(button(Id::Cancel(id), "Cancelar", ButtonStyle::Danger));
    }
    rows([navigation, actions])
}

fn list_buttons(items: &[Announcement], page: u32, has_next: bool) -> Vec<CreateActionRow> {
    let view: Vec<CreateButton> = items
        .iter()
        .map(|c| {
            let label = format!("Quem falta #{}", c.id);
            button(Id::ShowMissing(c.id), label, ButtonStyle::Secondary)
        })
        .collect();
    let mut navigation = Vec::new();
    if page > 0 {
        let id = Id::List(page - 1);
        navigation.push(button(id, "Anterior", ButtonStyle::Secondary));
    }
    if has_next {
        let id = Id::List(page + 1);
        navigation.push(button(id, "Próxima", ButtonStyle::Secondary));
    }
    rows([view, navigation])
}

#[cfg(test)]
mod tests {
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

    fn announcement(audience: Audience, state: State) -> Announcement {
        Announcement {
            id: 12,
            server_id: 1,
            audience,
            title: DANGEROUS.into(),
            text: DANGEROUS.into(),
            author_id: 1,
            state,
            nudged_at: None,
            read_count: 8,
            total: 12,
        }
    }

    fn for_hr() -> Announcement {
        announcement(Audience::Areas(vec!["rh".into()]), State::Active)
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

    #[test]
    fn menu_has_everyone_and_areas() {
        let json = reply(audience_menu(&areas()));
        let menu = &json["components"][0]["components"][0];
        assert_eq!(menu["custom_id"], "comunicado:destino");
        assert_eq!(
            (&menu["min_values"], &menu["max_values"]),
            (&json!(1), &json!(3))
        );
        let values: Vec<&str> = menu["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["value"].as_str().unwrap())
            .collect();
        assert_eq!(values, ["*", "rh", "suporte"]);
        assert_eq!(json["flags"], 64, "só para quem chamou");
    }

    #[test]
    fn form_carries_audience_and_limits() {
        let modal = form(&Audience::Areas(vec!["rh".into(), "suporte".into()]));
        let json = json_of(CreateInteractionResponse::Modal(modal));
        assert_eq!(json["data"]["custom_id"], "comunicado:form:rh,suporte");
        let field = |i: usize| json["data"]["components"][i]["components"][0].clone();
        assert_eq!(field(0)["max_length"], 100);
        assert_eq!(field(1)["max_length"], 1500);
    }

    #[test]
    fn card_mentions_only_audience_roles() {
        let json = json_of(card(&for_hr(), &areas()));
        assert_eq!(mentions(&json), (json!(["10"]), json!([])));
        assert!(json["content"].as_str().unwrap().contains("<@&10>"));
        let everyone = announcement(Audience::Everyone, State::Active);
        let json = json_of(card(&everyone, &areas()));
        assert_eq!(mentions(&json), (json!(["10", "20"]), json!([])));
    }

    #[test]
    fn everyone_in_text_does_not_notify() {
        let json = json_of(card(&for_hr(), &areas()));
        let content = json["content"].as_str().unwrap();
        assert!(!content.contains("@everyone") && !content.contains("999"));
        assert_eq!(json["embeds"][0]["description"], DANGEROUS);
        assert!(json.to_string().contains("8 de 12 leram"));
        assert_eq!(buttons(&json), ["comunicado:li:12", "comunicado:ver:12"]);
    }

    #[test]
    fn edit_nudge_and_lists_do_not_mention() {
        let c = for_hr();
        let nothing = (json!([]), json!([]));
        assert_eq!(mentions(&json_of(card_edit(&c, &areas()))), nothing);
        let nudged = json_of(nudge(&c, "https://discord.com/channels/1/2/3"));
        assert_eq!(mentions(&nudged), nothing);
        assert!(nudged["content"]
            .as_str()
            .unwrap()
            .contains("/channels/1/2/3"));
        assert_eq!(mentions(&reply(missing(&c, &[2], 0))), nothing);
        let items = [c];
        assert_eq!(mentions(&reply(list(&items, &areas(), 0, false))), nothing);
    }

    #[test]
    fn cancelled_card_has_no_buttons() {
        let c = announcement(Audience::Everyone, State::Cancelled);
        let json = json_of(card_edit(&c, &areas()));
        assert_eq!(json["components"], json!([]));
        assert!(json.to_string().contains("Cancelado"));
        assert!(buttons(&reply(missing(&c, &[2], 0))).is_empty());
    }

    #[test]
    fn missing_page_of_20_fits_in_2000() {
        let many: Vec<i64> = (0..45).map(|i| i64::MAX - i).collect();
        let json = reply(missing(&for_hr(), &many, 1));
        let text = json["embeds"][0]["description"].as_str().unwrap();
        assert_eq!(text.matches("<@").count(), 20);
        assert!(text.chars().count() <= 2000);
        assert_eq!(
            buttons(&json),
            [
                "comunicado:faltam:12:0",
                "comunicado:faltam:12:2",
                "comunicado:cobrar:12",
                "comunicado:cancelar:12"
            ]
        );
        // Página que deixou de existir mostra a última.
        let ending = reply(missing(&for_hr(), &many, 9));
        let text = ending["embeds"][0]["description"].as_str().unwrap();
        assert_eq!(text.matches("<@").count(), 5);
    }

    #[test]
    fn nobody_missing_offers_no_nudge() {
        let json = reply(missing(&for_hr(), &[], 0));
        assert_eq!(buttons(&json), ["comunicado:cancelar:12"]);
        assert!(json.to_string().contains("Todos já leram"));
    }

    #[test]
    fn list_has_missing_button_and_pages() {
        let items = [for_hr()];
        let json = reply(list(&items, &areas(), 1, true));
        assert_eq!(
            buttons(&json),
            [
                "comunicado:ver:12",
                "comunicado:lista:0",
                "comunicado:lista:2"
            ]
        );
        let empty_list = reply(list(&[], &areas(), 0, false));
        assert!(empty_list["content"].as_str().unwrap().contains("não tem"));
    }

    #[test]
    fn returned_text_uses_embed() {
        let json = reply(return_text("Erro.", DANGEROUS, DANGEROUS));
        assert_eq!(json["content"], "Erro.");
        assert!(json["embeds"][0]["description"]
            .as_str()
            .unwrap()
            .contains(DANGEROUS));
        assert_eq!(mentions(&json), (json!([]), json!([])));
    }
}
