//! `/request`: do clique ou formulário até o banco e o Discord.

mod common;

use chrono::Utc;
use common::*;
use sakura_nene::discord::BotData;
use sakura_nene::request::domain::State;
use sakura_nene::request::input::Input;
use sakura_nene::request::repo::NewRequest;

/// Pedido aberto para `rh` (cargo 10), com o cartão na mensagem 300.
async fn with_request(data: &BotData, requester_id: i64) {
    let new_item = NewRequest {
        server_id: 100,
        area: "rh".into(),
        channel_id: 200,
        requester_id,
        input: Input {
            title: "t".into(),
            description: "d".into(),
            deadline: None,
        },
        remind_at: None,
        created_at: Utc::now(),
    };
    let request = data.repo.insert(&new_item).await.unwrap().unwrap();
    data.repo.save_card(request.id, 300).await.unwrap();
}

async fn state(data: &BotData) -> State {
    data.repo.find(1).await.unwrap().unwrap().state
}

fn press(custom_id: &str) -> serde_json::Value {
    button(custom_id)
}

const NEW_FIELDS: [(&str, &str); 3] = [("titulo", "t"), ("descricao", "d"), ("prazo", "")];

#[tokio::test]
async fn new_form_creates_publishes_and_confirms() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let submit = form("10", "pedido:form-novo:rh", &NEW_FIELDS);
    let sent = perform(&http, &received, &data, &submit).await;
    assert_eq!(state(&data).await, State::Open);
    assert_eq!(posted_in(&sent, 200), 1, "{sent:?}");
    assert_eq!(posted_in(&sent, 7000), 1, "mensagem direta");
    assert!(replies(&sent).contains("#1"), "{sent:?}");
}

#[tokio::test]
async fn new_form_from_outsider_creates_nothing() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let submit = form("99", "pedido:form-novo:rh", &NEW_FIELDS);
    let sent = perform(&http, &received, &data, &submit).await;
    assert!(data.repo.find(1).await.unwrap().is_none());
    assert_eq!(posted_in(&sent, 200), 0);
    assert!(replies(&sent).contains("Só a equipe"), "{sent:?}");
}

#[tokio::test]
async fn new_form_with_bad_deadline_returns_the_text() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let fields = [("titulo", "t"), ("descricao", "d"), ("prazo", "31/02/2099")];
    let submit = form("10", "pedido:form-novo:rh", &fields);
    let sent = perform(&http, &received, &data, &submit).await;
    assert!(data.repo.find(1).await.unwrap().is_none());
    assert!(replies(&sent).contains("DD/MM/AAAA"), "{sent:?}");
    let echoed = sent.iter().any(|(_, body)| {
        body["embeds"][0]["description"]
            .as_str()
            .is_some_and(|text| text.contains("31/02/2099"))
    });
    assert!(echoed, "{sent:?}");
}

#[tokio::test]
async fn claim_release_and_done_by_button() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    with_request(&data, 1).await;
    for (custom_id, expected) in [
        ("pedido:peguei:1", State::InProgress),
        ("pedido:soltar:1", State::Open),
        ("pedido:peguei:1", State::InProgress),
        ("pedido:feito:1", State::Done),
    ] {
        let pressed = click("100", "10", "300", press(custom_id));
        perform(&http, &received, &data, &pressed).await;
        assert_eq!(state(&data).await, expected, "{custom_id}");
    }
}

#[tokio::test]
async fn claim_without_the_area_role_changes_nothing() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    with_request(&data, 1).await;
    let pressed = click("100", "99", "300", press("pedido:peguei:1"));
    let sent = perform(&http, &received, &data, &pressed).await;
    assert_eq!(state(&data).await, State::Open);
    assert!(replies(&sent).contains("RH"), "{sent:?}");
}

#[tokio::test]
async fn decline_asks_the_reason_then_declines() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    with_request(&data, 1).await;
    let pressed = click("100", "10", "300", press("pedido:recusar:1"));
    let sent = perform(&http, &received, &data, &pressed).await;
    assert_eq!(sent[0].1["data"]["custom_id"], "pedido:form-recusar:1");
    assert_eq!(state(&data).await, State::Open);

    let submit = form("10", "pedido:form-recusar:1", &[("motivo", "sem tempo")]);
    perform(&http, &received, &data, &submit).await;
    assert_eq!(state(&data).await, State::Declined);
}

#[tokio::test]
async fn requester_cancels_from_dm_and_others_cannot() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    // A pessoa 2 não pediu este.
    with_request(&data, 1).await;
    perform(&http, &received, &data, &dm_click("pedido:cancelar:1")).await;
    assert_eq!(state(&data).await, State::Open);

    with_request(&data, 2).await;
    perform(&http, &received, &data, &dm_click("pedido:cancelar:2")).await;
    let second = data.repo.find(2).await.unwrap().unwrap();
    assert_eq!(second.state, State::Cancelled);
}

#[tokio::test]
async fn cancel_from_list_and_page_change() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    with_request(&data, 2).await;
    let page = click("100", "10", "1", press("pedido:pagina:0"));
    let sent = perform(&http, &received, &data, &page).await;
    assert!(sent.iter().any(|(l, _)| l.ends_with("/messages/@original")));

    let pressed = click("100", "10", "1", press("pedido:cancelar-lista:1:0"));
    let sent = perform(&http, &received, &data, &pressed).await;
    assert_eq!(state(&data).await, State::Cancelled);
    assert!(replies(&sent).contains("cancelado"), "{sent:?}");
}
