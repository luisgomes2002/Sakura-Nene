//! Comunicados e reuniões: envio dos formulários, cobrança e listas.

mod common;

use common::*;
use sakura_nene::announcement::repo::Announcements;
use sakura_nene::meeting::repo::Meetings;

/// A pessoa 2 envia; a 1 é da equipe e recebe.
const TEAM: [(u64, u64); 2] = [(1, 10), (2, 10)];

const TEXT: [(&str, &str); 2] = [("titulo", "t"), ("texto", "x")];

fn meeting_fields(date: &str) -> [(&str, &str); 4] {
    [
        ("titulo", "t"),
        ("data", date),
        ("hora", "10:00"),
        ("local", ""),
    ]
}

/// Daqui a 30 dias, no formato do formulário.
fn next_month() -> String {
    (chrono::Utc::now() + chrono::TimeDelta::days(30))
        .format("%d/%m/%Y")
        .to_string()
}

#[tokio::test]
async fn announcement_form_sends_to_the_announcements_channel() {
    let (_folder, data) = data().await;
    let (http, received) = client_with_members(TEAM.to_vec()).await;
    let submit = form("10", "comunicado:form:*", &TEXT);
    let sent = perform(&http, &received, &data, &submit).await;
    assert_eq!(posted_in(&sent, 900), 1, "{sent:?}");
    assert!(replies(&sent).contains("1 pessoa"), "{sent:?}");
    let repo = Announcements::new(&data.repo);
    assert_eq!(repo.find(1).await.unwrap().unwrap().total, 1);
}

#[tokio::test]
async fn announcement_form_from_outsider_sends_nothing() {
    let (_folder, data) = data().await;
    let (http, received) = client_with_members(TEAM.to_vec()).await;
    let submit = form("99", "comunicado:form:*", &TEXT);
    let sent = perform(&http, &received, &data, &submit).await;
    assert_eq!(posted_in(&sent, 900), 0);
    let repo = Announcements::new(&data.repo);
    assert!(repo.find(1).await.unwrap().is_none());
}

#[tokio::test]
async fn announcement_nudge_and_list_page_by_button() {
    let (_folder, data) = data().await;
    let (http, received) = client_with_members(TEAM.to_vec()).await;
    let submit = form("10", "comunicado:form:*", &TEXT);
    perform(&http, &received, &data, &submit).await;

    let nudge = click("100", "10", "1", button("comunicado:cobrar:1"));
    let sent = perform(&http, &received, &data, &nudge).await;
    assert_eq!(posted_in(&sent, 7000), 1, "mensagem direta: {sent:?}");
    assert!(replies(&sent).contains("1 pessoa"), "{sent:?}");

    let page = click("100", "10", "1", button("comunicado:lista:0"));
    let sent = perform(&http, &received, &data, &page).await;
    assert!(sent.iter().any(|(l, _)| l.ends_with("/messages/@original")));
}

#[tokio::test]
async fn meeting_form_schedules_and_publishes() {
    let (_folder, data) = data().await;
    let (http, received) = client_with_members(TEAM.to_vec()).await;
    let date = next_month();
    let submit = form("10", "reuniao:form:rh", &meeting_fields(&date));
    let sent = perform(&http, &received, &data, &submit).await;
    assert_eq!(posted_in(&sent, 200), 1, "{sent:?}");
    assert!(replies(&sent).contains("2 convidado"), "{sent:?}");
    let repo = Meetings::new(&data.repo);
    assert_eq!(repo.find(1).await.unwrap().unwrap().going, [2]);

    let page = click("100", "10", "1", button("reuniao:lista:0"));
    let sent = perform(&http, &received, &data, &page).await;
    assert!(sent.iter().any(|(l, _)| l.ends_with("/messages/@original")));
}

#[tokio::test]
async fn meeting_form_with_bad_date_schedules_nothing() {
    let (_folder, data) = data().await;
    let (http, received) = client_with_members(TEAM.to_vec()).await;
    let submit = form("10", "reuniao:form:rh", &meeting_fields("31/02/2099"));
    let sent = perform(&http, &received, &data, &submit).await;
    assert_eq!(posted_in(&sent, 200), 0);
    assert!(replies(&sent).contains("Data inválida"), "{sent:?}");
    let repo = Meetings::new(&data.repo);
    assert!(repo.find(1).await.unwrap().is_none());
}
