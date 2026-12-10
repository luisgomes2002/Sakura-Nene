use chrono::NaiveDate;
use poise::serenity_prelude::CreateInteractionResponseMessage;
use poise::CreateReply;
use serde::Serialize;
use serde_json::{json, Value};

use super::ids::Id;
use super::messages::*;
use crate::config::Area;
use crate::request::domain::{Notice, Request, State};
use crate::request::input::InputError;
use crate::request::service::Target;

const DANGEROUS: &str = "@everyone @here <@&999> <@888>";

fn request(state: State) -> Request {
    Request {
        id: 12,
        server_id: 100,
        area: "rh".into(),
        title: DANGEROUS.into(),
        description: DANGEROUS.into(),
        deadline: NaiveDate::from_ymd_opt(2026, 12, 20),
        state,
        requester_id: 1,
        assignee_id: (state == State::InProgress).then_some(2),
        decline_reason: (state == State::Declined).then(|| DANGEROUS.into()),
        channel_id: 200,
        message_id: Some(300),
    }
}

fn area() -> Area {
    Area {
        key: "rh".into(),
        name: "RH".into(),
        role_id: 10,
        channel_id: 200,
    }
}

fn json_of(value: impl Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

fn json_of_reply(reply: CreateReply) -> Value {
    json_of(reply.to_slash_initial_response(CreateInteractionResponseMessage::new()))
}

fn list_of(json: &Value, key: &str) -> Vec<String> {
    json["allowed_mentions"][key]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

/// (cargos, pessoas) que a mensagem pode notificar.
fn mentions(json: &Value) -> (Vec<String>, Vec<String>) {
    assert_eq!(json["allowed_mentions"]["parse"], json!([]), "{json}");
    (list_of(json, "roles"), list_of(json, "users"))
}

fn content(json: &Value) -> &str {
    json["content"].as_str().unwrap_or("")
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

fn nobody() -> (Vec<String>, Vec<String>) {
    (vec![], vec![])
}

#[test]
fn ids_round_trip_and_fit_in_100() {
    let maximum = i64::MAX;
    let ids = [
        Id::Claim(maximum),
        Id::Decline(maximum),
        Id::Done(maximum),
        Id::Release(maximum),
        Id::Cancel(maximum),
        Id::CancelFromList {
            id: maximum,
            page: u32::MAX,
        },
        Id::Page(u32::MAX),
        Id::NewForm("a".repeat(30)),
        Id::DeclineForm(maximum),
    ];
    for id in ids {
        assert!(id.text().len() <= 100, "{id:?}");
        assert_eq!(Id::parse(&id.text()), Some(id));
    }
    assert_eq!(Id::Claim(12).text(), "pedido:peguei:12");
}

#[test]
fn unknown_id_is_none() {
    for text in [
        "",
        "pedido",
        "test-button",
        "pedido:apagar:1",
        "pedido:peguei:x",
        "pedido:peguei:1:2",
        "aviso:peguei:1",
        "pedido:cancelar-lista:1",
    ] {
        assert_eq!(Id::parse(text), None, "{text}");
    }
}

#[test]
fn card_mentions_only_the_area_role() {
    let json = json_of(card(&request(State::Open), "RH", Some(10)));
    assert_eq!(mentions(&json), (vec!["10".into()], vec![]));
    assert!(content(&json).contains("<@&10>"));

    let no_role = json_of(card(&request(State::Open), "rh", None));
    assert_eq!(mentions(&no_role), nobody());
    assert!(!content(&no_role).contains("<@"));
}

#[test]
fn everyone_in_text_stays_out_of_content_and_mentions() {
    let p = request(State::Declined);
    let messages = [
        json_of(card(&p, "RH", Some(10))),
        json_of(card_edit(&p, "RH")),
        json_of(direct_notice(Notice::Declined, &p)),
        json_of(direct_reminder(&p)),
        json_of(channel_reminder(&p, Target::Role, Some(10))),
        json_of_reply(list(std::slice::from_ref(&p), &[area()], 1, 0, false)),
    ];
    for json in messages {
        assert!(!content(&json).contains("@everyone"), "{json}");
        assert!(!content(&json).contains("999"), "{json}");
        let (roles, people) = mentions(&json);
        assert!(!roles.contains(&"999".to_owned()), "{json}");
        assert!(!people.contains(&"888".to_owned()), "{json}");
    }
}

#[test]
fn buttons_per_state() {
    let cases = [
        (State::Open, vec!["pedido:peguei:12", "pedido:recusar:12"]),
        (
            State::InProgress,
            vec!["pedido:feito:12", "pedido:soltar:12"],
        ),
        (State::Done, vec![]),
        (State::Declined, vec![]),
        (State::Cancelled, vec![]),
    ];
    for (state, expected) in cases {
        let json = json_of(card_edit(&request(state), "RH"));
        assert_eq!(buttons(&json), expected, "{state:?}");
        // A lista vazia precisa ir no JSON para os botões antigos sumirem.
        assert!(json["components"].is_array(), "{state:?}");
    }
}

#[test]
fn list_only_cancels_mine() {
    let my_item = request(State::Open);
    let mut from_other = request(State::InProgress);
    from_other.id = 13;
    from_other.requester_id = 2;
    from_other.assignee_id = Some(1);
    let json = json_of_reply(list(&[my_item, from_other], &[area()], 1, 1, true));
    assert_eq!(
        buttons(&json),
        [
            "pedido:cancelar-lista:12:1",
            "pedido:pagina:0",
            "pedido:pagina:2"
        ]
    );
    assert_eq!(json["flags"], json!(64), "visível só para quem chamou");

    let empty_list = json_of_reply(list(&[], &[area()], 1, 0, false));
    assert!(content(&empty_list).contains("não tem pedidos"));
    assert!(buttons(&empty_list).is_empty());
}

#[test]
fn confirmation_has_cancel() {
    let json = json_of(direct_notice(Notice::Confirmation, &request(State::Open)));
    assert_eq!(buttons(&json), ["pedido:cancelar:12"]);
    let other = json_of(direct_notice(Notice::Claimed, &request(State::InProgress)));
    assert!(buttons(&other).is_empty());
}

#[test]
fn channel_reminder_mentions_only_target() {
    let p = request(State::Open);
    let role = json_of(channel_reminder(&p, Target::Role, Some(10)));
    assert_eq!(mentions(&role), (vec!["10".into()], vec![]));
    assert!(content(&role).contains("20/12/2026"));
    let person = json_of(channel_reminder(&p, Target::Person(2), Some(10)));
    assert_eq!(mentions(&person), (vec![], vec!["2".into()]));
    let removed_area = json_of(channel_reminder(&p, Target::Role, None));
    assert_eq!(mentions(&removed_area), nobody());
}

#[test]
fn input_error_returns_text_in_embed_without_mentions() {
    let description = "d".repeat(1000);
    let json = json_of_reply(input_error(
        &InputError::InvalidDeadline,
        DANGEROUS,
        &description,
        "31/02/2027",
    ));
    assert!(content(&json).contains("DD/MM/AAAA"));
    assert!(content(&json).chars().count() <= 2000);
    assert!(!content(&json).contains("@everyone"));
    let typed = json["embeds"][0]["description"].as_str().unwrap();
    assert!(typed.contains(DANGEROUS) && typed.contains(&description));
    assert!(
        typed.contains("31/02/2027"),
        "o prazo digitado também volta"
    );
    assert_eq!(mentions(&json), nobody());
    assert_eq!(json["flags"], json!(64));
}

#[test]
fn forms_limit_size_and_warn_about_personal_data() {
    let new_item = json_of(new_form(&area()));
    assert_eq!(new_item["custom_id"], "pedido:form-novo:rh");
    assert!(new_item["title"]
        .as_str()
        .unwrap()
        .contains("sem dados pessoais"));
    assert!(new_item["title"].as_str().unwrap().chars().count() <= 45);
    let fields: Vec<&Value> = new_item["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["components"][0])
        .collect();
    let limits: Vec<_> = fields
        .iter()
        .map(|c| c["max_length"].as_u64().unwrap())
        .collect();
    assert_eq!(limits, [100, 1000, 10]);
    assert!(fields[1]["placeholder"]
        .as_str()
        .unwrap()
        .contains("dados pessoais"));
    assert_eq!(fields[2]["required"], json!(false));

    let decline = json_of(decline_form(12));
    assert_eq!(decline["custom_id"], "pedido:form-recusar:12");
    assert_eq!(decline["components"][0]["components"][0]["max_length"], 300);
}
