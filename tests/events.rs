//! Interações de verdade contra um Discord falso que só anota o que recebeu.

mod common;

use common::{button, click, client, config, data};

use poise::serenity_prelude::{Interaction, Permissions};
use sakura_nene::announcement::domain::{Audience, Recipient};
use sakura_nene::announcement::input::Input;
use sakura_nene::announcement::repo::{Announcements, NewAnnouncement};
use sakura_nene::discord::{events, BotData};
use sakura_nene::meeting::domain::State;
use sakura_nene::meeting::input as meeting_input;
use sakura_nene::meeting::repo::{Meetings, NewMeeting};
use sakura_nene::request::repo::Repo;
use serde_json::{json, Value};

fn decline_submission() -> Interaction {
    serde_json::from_value(json!({
        "id": "900", "application_id": "1", "type": 5, "token": "tok", "version": 1,
        "guild_id": "100", "channel_id": "200", "locale": "pt-BR", "entitlements": [], "attachment_size_limit": 10000000,
        "member": {
            "user": {"id": "2", "username": "bia", "discriminator": "0", "avatar": null},
            "roles": ["10"], "joined_at": "2026-01-01T00:00:00Z", "deaf": false,
            "mute": false, "flags": 0, "permissions": "0"
        },
        "data": {
            "custom_id": "pedido:form-recusar:1",
            "components": [{"type": 1, "components": [
                {"type": 4, "custom_id": "motivo", "value": "sem tempo"}
            ]}]
        }
    }))
    .unwrap()
}

#[tokio::test]
async fn outsider_does_not_get_the_form() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let menu = json!({"custom_id": "comunicado:destino", "component_type": 3, "values": ["*"]});

    let _ = events::handle_interaction(&http, &click("100", "99", "1", menu.clone()), &data).await;
    let (_, body) = received.lock().unwrap().last().unwrap().clone();
    assert_eq!(body["type"], 4, "mensagem, não formulário: {body}");
    assert!(body["data"]["content"]
        .as_str()
        .unwrap()
        .contains("Só a equipe"));

    received.lock().unwrap().clear();
    let _ = events::handle_interaction(&http, &click("100", "10", "1", menu), &data).await;
    let (_, body) = received.lock().unwrap().last().unwrap().clone();
    assert_eq!(body["type"], 9, "formulário: {body}");
    assert_eq!(body["data"]["custom_id"], "comunicado:form:*");
}

/// Cancelar de novo não pode deixar os botões na mensagem de quem falta.
#[tokio::test]
async fn cancelling_again_removes_buttons() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let repo = with_announcement(&data).await;
    repo.cancel(1, chrono::Utc::now()).await.unwrap();

    let cancel = click("100", "10", "300", button("comunicado:cancelar:1"));
    let _ = events::handle_interaction(&http, &as_admin(cancel), &data).await;

    let received = received.lock().unwrap();
    assert!(
        received.iter().any(|(path, body)| {
            path.ends_with("/messages/@original") && body["components"] == json!([])
        }),
        "{received:?}"
    );
}

/// Um comunicado para `rh`, com o cartão na mensagem 300 e a pessoa 2 como destinatária.
async fn with_announcement(data: &BotData) -> Announcements {
    let repo = Announcements::new(&data.repo);
    let new_item = NewAnnouncement {
        server_id: 100,
        audience: Audience::Areas(vec!["rh".into()]),
        author_id: 1,
        input: Input {
            title: "t".into(),
            text: "x".into(),
        },
        channels: vec![200],
        recipients: vec![Recipient {
            user_id: 2,
            channel_id: 200,
        }],
        created_at: chrono::Utc::now(),
    };
    repo.insert(&new_item).await.unwrap().unwrap();
    repo.save_card(1, 200, 300).await.unwrap();
    repo
}

#[tokio::test]
async fn read_from_other_server_is_refused() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let repo = with_announcement(&data).await;

    let mark_read = click("555", "10", "300", button("comunicado:li:1"));
    let _ = events::handle_interaction(&http, &mark_read, &data).await;

    assert_eq!(repo.find(1).await.unwrap().unwrap().read_count, 0);
    let (_, body) = received.lock().unwrap().last().unwrap().clone();
    assert!(body["data"]["content"]
        .as_str()
        .unwrap()
        .contains("Não atendo"));
}

#[tokio::test]
async fn read_on_duplicate_card_redraws_it() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let repo = with_announcement(&data).await;

    let mark_read = click("100", "10", "301", button("comunicado:li:1"));
    let _ = events::handle_interaction(&http, &mark_read, &data).await;

    assert_eq!(repo.find(1).await.unwrap().unwrap().read_count, 1);
    let paths: Vec<String> = received
        .lock()
        .unwrap()
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    for message in ["300", "301"] {
        let ending = format!("/channels/200/messages/{message}");
        assert!(paths.iter().any(|c| c.ends_with(&ending)), "{paths:?}");
    }
}

#[tokio::test]
async fn missing_list_only_for_author_or_admin() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    with_announcement(&data).await;
    let followups = || -> Vec<Value> {
        let mut received = received.lock().unwrap();
        received
            .drain(..)
            .filter(|(path, _)| path.contains("/webhooks/"))
            .map(|(_, body)| body)
            .collect()
    };

    // A pessoa 2 não enviou o comunicado 1 e não é administradora.
    let view = click("100", "10", "300", button("comunicado:ver:1"));
    let _ = events::handle_interaction(&http, &view, &data).await;
    let refusal = followups()[0].clone();
    assert!(refusal["content"]
        .as_str()
        .unwrap()
        .contains("Só quem enviou"));
    assert_eq!(refusal["embeds"], json!([]), "{refusal}");
    assert_eq!(refusal["allowed_mentions"]["parse"], json!([]), "{refusal}");

    let admin_click = as_admin(view);
    let _ = events::handle_interaction(&http, &admin_click, &data).await;
    let list = followups()[0].clone();
    assert_eq!(list["flags"], json!(64), "só para quem clicou");
    assert!(list.to_string().contains("Quem falta ler"), "{list}");
}

fn as_admin(mut interaction: Interaction) -> Interaction {
    if let Interaction::Component(click) = &mut interaction {
        if let Some(member) = &mut click.member {
            member.permissions = Some(Permissions::ADMINISTRATOR);
        }
    }
    interaction
}

#[tokio::test]
async fn outsider_does_not_get_the_meeting_form() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let menu = json!({"custom_id": "reuniao:destino", "component_type": 3, "values": ["*"]});

    let outsider = click("100", "99", "1", menu.clone());
    let _ = events::handle_interaction(&http, &outsider, &data).await;
    let (_, body) = received.lock().unwrap().last().unwrap().clone();
    assert_eq!(body["type"], 4, "mensagem, não formulário: {body}");

    received.lock().unwrap().clear();
    let _ = events::handle_interaction(&http, &click("100", "10", "1", menu), &data).await;
    let (_, body) = received.lock().unwrap().last().unwrap().clone();
    assert_eq!(body["data"]["custom_id"], "reuniao:form:*");
}

/// Reunião para `rh`, marcada pela pessoa 1, com a pessoa 2 convidada e o cartão na mensagem 300.
async fn with_meeting(data: &BotData) -> Meetings {
    let repo = Meetings::new(&data.repo);
    let now = chrono::Utc::now();
    let guest = |user_id| Recipient {
        user_id,
        channel_id: 200,
    };
    let new = NewMeeting {
        server_id: 100,
        audience: Audience::Areas(vec!["rh".into()]),
        author_id: 1,
        input: meeting_input::Input {
            title: "t".into(),
            location: None,
            starts_at: now + chrono::TimeDelta::hours(2),
        },
        channels: vec![200],
        guests: vec![guest(1), guest(2)],
        created_at: now,
    };
    repo.insert(&new).await.unwrap().unwrap();
    repo.save_card(1, 200, 300).await.unwrap();
    repo
}

#[tokio::test]
async fn answer_from_other_server_is_refused() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let repo = with_meeting(&data).await;

    let going = click("555", "10", "300", button("reuniao:vou:1"));
    let _ = events::handle_interaction(&http, &going, &data).await;
    assert_eq!(repo.find(1).await.unwrap().unwrap().going, [1]);

    // O Discord falso só aceita uma primeira resposta por interação.
    received.lock().unwrap().clear();
    let going = click("100", "10", "300", button("reuniao:vou:1"));
    let _ = events::handle_interaction(&http, &going, &data).await;
    assert_eq!(repo.find(1).await.unwrap().unwrap().going, [1, 2]);
}

#[tokio::test]
async fn only_author_or_admin_cancels_by_button() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let repo = with_meeting(&data).await;

    let cancel = click("100", "10", "300", button("reuniao:cancelar:1"));
    let _ = events::handle_interaction(&http, &cancel, &data).await;
    let state = repo.find(1).await.unwrap().unwrap().state;
    assert_eq!(state, State::Scheduled);

    received.lock().unwrap().clear();
    let _ = events::handle_interaction(&http, &as_admin(cancel), &data).await;
    let state = repo.find(1).await.unwrap().unwrap().state;
    assert_eq!(state, State::Cancelled);
}

#[tokio::test]
async fn error_after_a_form_still_answers_the_person() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("teste.db");
    let repo = Repo::open(file.to_str().unwrap()).await.unwrap();
    // Banco quebrado: qualquer leitura de pedido falha.
    let url = format!("sqlite://{}", file.display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::query("ALTER TABLE pedidos RENAME TO sumiu")
        .execute(&pool)
        .await
        .unwrap();

    let (http, received) = client().await;
    let data = BotData {
        config: config(),
        repo,
    };

    let _ = events::handle_interaction(&http, &decline_submission(), &data).await;

    let received = received.lock().unwrap();
    let (path, body) = received.last().expect("nada chegou ao Discord falso");
    assert!(path.contains("/webhooks/1/tok"), "{received:?}");
    assert!(body["content"]
        .as_str()
        .unwrap()
        .contains("Algo deu errado"));
    assert_eq!(body["flags"], json!(64), "só para quem agiu");
}
