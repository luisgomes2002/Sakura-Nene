//! Uma volta da rotina de cada minuto, com tudo o que ela precisa fazer.

mod common;

use chrono::{DateTime, TimeDelta, Utc};
use common::*;
use sakura_nene::announcement::input as announcement_input;
use sakura_nene::announcement::repo::{Announcements, NewAnnouncement};
use sakura_nene::audience::{Audience, Recipient};
use sakura_nene::discord::messenger::Discord;
use sakura_nene::discord::routine::Routine;
use sakura_nene::discord::BotData;
use sakura_nene::meeting::input as meeting_input;
use sakura_nene::meeting::repo::{Meetings, NewMeeting};
use sakura_nene::request::input as request_input;
use sakura_nene::request::repo::NewRequest;

const PERSON: Recipient = Recipient {
    user_id: 2,
    channel_id: 200,
};

/// Um de cada, gravado há duas horas e sem cartão, como depois de uma queda.
async fn left_behind(data: &BotData, now: DateTime<Utc>) {
    let created_at = now - TimeDelta::hours(2);
    let request = NewRequest {
        server_id: 100,
        area: "rh".into(),
        channel_id: 200,
        requester_id: 1,
        input: request_input::Input {
            title: "t".into(),
            description: "d".into(),
            deadline: Some(request_input::today(now) + chrono::Days::new(1)),
        },
        remind_at: Some(now - TimeDelta::minutes(1)),
        created_at,
    };
    data.repo.insert(&request).await.unwrap().unwrap();
    let announcement = NewAnnouncement {
        server_id: 100,
        audience: Audience::Everyone,
        author_id: 1,
        input: announcement_input::Input {
            title: "t".into(),
            text: "x".into(),
        },
        channels: vec![900],
        recipients: vec![PERSON],
        created_at,
    };
    Announcements::new(&data.repo)
        .insert(&announcement)
        .await
        .unwrap()
        .unwrap();
    let meeting = NewMeeting {
        server_id: 100,
        audience: Audience::Areas(vec!["rh".into()]),
        author_id: 1,
        input: meeting_input::Input {
            title: "t".into(),
            location: None,
            starts_at: now + TimeDelta::minutes(30),
        },
        channels: vec![200],
        guests: vec![PERSON],
        created_at,
    };
    Meetings::new(&data.repo)
        .insert(&meeting)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn one_tick_republishes_and_reminds_everything_once() {
    let (_folder, data) = data().await;
    let (http, received) = client().await;
    let now = Utc::now();
    left_behind(&data, now).await;
    let discord = Discord {
        http,
        config: config(),
    };
    let mut routine = Routine::new(data.repo.clone(), discord, now);

    routine.tick(now).await;
    let sent = std::mem::take(&mut *received.lock().unwrap());
    // Canal 200: cartão do pedido, lembrete do pedido e cartão da reunião.
    assert_eq!(posted_in(&sent, 200), 3, "{sent:?}");
    assert_eq!(posted_in(&sent, 900), 1, "cartão do comunicado");
    assert_eq!(posted_in(&sent, 7000), 1, "lembrete da reunião");

    routine.tick(now).await;
    assert!(received.lock().unwrap().is_empty(), "nada se repete");
}
