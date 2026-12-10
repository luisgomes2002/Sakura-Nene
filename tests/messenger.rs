//! As chamadas reais ao Discord, contra o falso.

mod common;

use chrono::{DateTime, Utc};
use common::*;
use sakura_nene::announcement::domain::{Announcement, State as AnnouncementState};
use sakura_nene::announcement::service::AnnouncementMessenger;
use sakura_nene::audience::Audience;
use sakura_nene::discord::messenger::Discord;
use sakura_nene::meeting::domain::{Meeting, State as MeetingState};
use sakura_nene::meeting::service::MeetingMessenger;
use serde_json::Value;

async fn discord(members: Vec<(u64, u64)>) -> (Discord, Received) {
    let (http, received) = client_with_members(members).await;
    let discord = Discord {
        http,
        config: config(),
    };
    (discord, received)
}

fn lines(received: &Received) -> Vec<String> {
    std::mem::take(&mut *received.lock().unwrap())
        .into_iter()
        .map(|(line, _)| line)
        .collect()
}

fn announcement() -> Announcement {
    Announcement {
        id: 1,
        server_id: 100,
        audience: Audience::Everyone,
        title: "t".into(),
        text: "x".into(),
        author_id: 1,
        state: AnnouncementState::Active,
        nudged_at: None,
        read_count: 0,
        total: 1,
    }
}

fn meeting() -> Meeting {
    Meeting {
        id: 1,
        server_id: 100,
        audience: Audience::Everyone,
        title: "t".into(),
        location: None,
        starts_at: DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap(),
        author_id: 1,
        state: MeetingState::Scheduled,
        going: vec![],
        not_going: 0,
        unanswered: 1,
    }
}

#[tokio::test]
async fn members_are_read_in_pages_until_the_last() {
    let many: Vec<(u64, u64)> = (1..=1001).map(|id| (id, 10)).collect();
    let (discord, received) = discord(many).await;
    let members = AnnouncementMessenger::members(&discord).await.unwrap();
    assert_eq!(members.len(), 1001);
    assert_eq!(members[1000].id, 1001);
    assert_eq!(members[0].roles, [10]);
    let calls = lines(&received);
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[1].contains("after=1000"), "{calls:?}");
}

#[tokio::test]
async fn publish_edit_and_delete_use_the_right_calls() {
    let (discord, received) = discord(vec![]).await;
    let sent = AnnouncementMessenger::publish(&discord, &announcement(), 900)
        .await
        .unwrap();
    assert!(sent > 5000, "o id vem da resposta");
    AnnouncementMessenger::update(&discord, &announcement(), 900, sent)
        .await
        .unwrap();
    AnnouncementMessenger::delete(&discord, 900, sent)
        .await
        .unwrap();
    let calls = lines(&received);
    let expected = [
        "POST ".to_owned(),
        "PATCH ".to_owned(),
        "DELETE ".to_owned(),
    ];
    for (call, method) in calls.iter().zip(expected) {
        assert!(call.starts_with(&method), "{calls:?}");
        assert!(call.contains("/channels/900/messages"), "{calls:?}");
    }
    assert_eq!(calls.len(), 3);
}

fn direct_message(received: &Received) -> Value {
    let sent = std::mem::take(&mut *received.lock().unwrap());
    assert!(sent[0].0.ends_with("/users/@me/channels"), "{sent:?}");
    assert!(sent[1].0.ends_with("/channels/7000/messages"), "{sent:?}");
    sent[1].1.clone()
}

#[tokio::test]
async fn nudge_and_reminder_go_by_dm_with_the_card_link() {
    let (discord, received) = discord(vec![]).await;
    discord.nudge(&announcement(), 2, 900, 55).await.unwrap();
    let body = direct_message(&received);
    assert!(body.to_string().contains("/channels/100/900/55"), "{body}");

    discord.remind(&meeting(), 2, 200, Some(56)).await.unwrap();
    let body = direct_message(&received);
    assert!(body.to_string().contains("/channels/100/200/56"), "{body}");

    discord.notify_cancelled(&meeting(), 2).await.unwrap();
    let body = direct_message(&received);
    assert!(body.to_string().contains("cancelada"), "{body}");
}

#[tokio::test]
async fn meeting_cards_are_published_and_closed_without_buttons() {
    let (discord, received) = discord(vec![]).await;
    let sent = MeetingMessenger::publish(&discord, &meeting(), 200)
        .await
        .unwrap();
    MeetingMessenger::update(&discord, &meeting(), 200, sent, true)
        .await
        .unwrap();
    let calls = std::mem::take(&mut *received.lock().unwrap());
    assert_eq!(calls[1].1["components"], serde_json::json!([]));
}
