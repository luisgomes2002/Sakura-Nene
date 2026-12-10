//! Banco das reuniões, com as migrações reais num arquivo temporário.

use chrono::{DateTime, TimeDelta, Utc};
use sakura_nene::audience::{Audience, Recipient};
use sakura_nene::meeting::domain::{Answer, State};
use sakura_nene::meeting::input::Input;
use sakura_nene::meeting::repo::{Meetings, NewMeeting};
use sakura_nene::request::repo::Repo;
use tempfile::TempDir;

const AUTHOR: i64 = 1;
const BIA: i64 = 2;
const CAIO: i64 = 3;

async fn database() -> (TempDir, Meetings) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("teste.db");
    let repo = Repo::open(path.to_str().unwrap()).await.unwrap();
    (folder, Meetings::new(&repo))
}

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000, 0).unwrap()
}

fn hours(n: i64) -> DateTime<Utc> {
    now() + TimeDelta::hours(n)
}

fn minutes(n: i64) -> TimeDelta {
    TimeDelta::minutes(n)
}

fn new_meeting(starts_at: DateTime<Utc>) -> NewMeeting {
    let guest = |user_id| Recipient {
        user_id,
        channel_id: 100,
    };
    NewMeeting {
        server_id: 1,
        audience: Audience::Areas(vec!["rh".into()]),
        author_id: AUTHOR,
        input: Input {
            title: "t".into(),
            location: Some("sala".into()),
            starts_at,
        },
        channels: vec![100],
        guests: vec![guest(AUTHOR), guest(BIA), guest(CAIO)],
        created_at: now(),
    }
}

async fn insert(repo: &Meetings, starts_at: DateTime<Utc>) -> i64 {
    repo.insert(&new_meeting(starts_at))
        .await
        .unwrap()
        .unwrap()
        .id
}

#[tokio::test]
async fn inserts_with_author_going() {
    let (_folder, repo) = database().await;
    let id = insert(&repo, hours(2)).await;
    let m = repo.find(id).await.unwrap().unwrap();
    assert_eq!(
        (m.going.as_slice(), m.not_going, m.unanswered),
        (&[AUTHOR][..], 0, 2)
    );
    assert_eq!(m.state, State::Scheduled);
    assert_eq!(m.starts_at, hours(2));
    assert_eq!(m.location.as_deref(), Some("sala"));
    assert!(repo.is_guest(id, BIA).await.unwrap());
    assert!(!repo.is_guest(id, 99).await.unwrap());
    repo.save_card(id, 100, 7).await.unwrap();
    assert_eq!(repo.cards(id).await.unwrap()[0].message_id, Some(7));
}

fn days(n: i64) -> DateTime<Utc> {
    now() + TimeDelta::days(n)
}

/// Criada no dia `created`, começando no dia `starts`.
async fn on_day(repo: &Meetings, created: i64, starts: i64) -> Option<i64> {
    let new = NewMeeting {
        created_at: days(created),
        ..new_meeting(days(starts))
    };
    repo.insert(&new).await.unwrap().map(|meeting| meeting.id)
}

#[tokio::test]
async fn eleventh_upcoming_is_refused_and_past_or_cancelled_free_a_slot() {
    let (_folder, repo) = database().await;
    assert!(on_day(&repo, 0, 3).await.is_some());
    // Cinco por dia, para o limite diário não entrar na conta.
    for created in [0, 0, 0, 0, 1, 1, 1, 1, 1] {
        assert!(on_day(&repo, created, 30).await.is_some());
    }
    assert!(on_day(&repo, 2, 30).await.is_none());
    // No dia 4 a primeira já começou.
    let freed = on_day(&repo, 4, 30).await.unwrap();
    assert!(on_day(&repo, 4, 30).await.is_none());
    assert!(repo.cancel(freed, days(4)).await.unwrap());
    assert!(on_day(&repo, 4, 30).await.is_some());
}

#[tokio::test]
async fn sixth_in_24h_is_refused_even_with_cancelled() {
    let (_folder, repo) = database().await;
    for _ in 0..5 {
        let id = insert(&repo, days(3)).await;
        assert!(repo.cancel(id, now()).await.unwrap());
    }
    let almost = NewMeeting {
        created_at: days(1) - TimeDelta::seconds(1),
        ..new_meeting(days(3))
    };
    assert!(repo.insert(&almost).await.unwrap().is_none());
    let other = NewMeeting {
        author_id: BIA,
        ..almost
    };
    assert!(repo.insert(&other).await.unwrap().is_some());
    assert!(on_day(&repo, 1, 3).await.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn parallel_inserts_respect_the_limit() {
    let (_folder, repo) = database().await;
    let tasks: Vec<_> = (0..30)
        .map(|_| {
            let repo = repo.clone();
            tokio::spawn(async move { repo.insert(&new_meeting(hours(2))).await.unwrap() })
        })
        .collect();
    let mut created = 0;
    for task in tasks {
        created += usize::from(task.await.unwrap().is_some());
    }
    assert_eq!(created, 5, "limite diário");
}

#[tokio::test]
async fn answer_can_change_and_repeating_changes_nothing() {
    let (_folder, repo) = database().await;
    let id = insert(&repo, hours(2)).await;
    assert!(repo.answer(id, BIA, Answer::Yes, now()).await.unwrap());
    assert!(!repo.answer(id, BIA, Answer::Yes, now()).await.unwrap());
    assert!(repo.answer(id, BIA, Answer::No, now()).await.unwrap());
    assert!(!repo.answer(id, 99, Answer::Yes, now()).await.unwrap());
    let m = repo.find(id).await.unwrap().unwrap();
    assert_eq!((m.going.len(), m.not_going, m.unanswered), (1, 1, 1));
}

#[tokio::test]
async fn started_or_cancelled_takes_no_answer_or_cancel() {
    let (_folder, repo) = database().await;
    let id = insert(&repo, hours(2)).await;
    assert!(!repo.answer(id, BIA, Answer::Yes, hours(2)).await.unwrap());
    assert!(!repo.cancel(id, hours(2)).await.unwrap());
    assert!(repo.cancel(id, now()).await.unwrap());
    assert!(!repo.cancel(id, now()).await.unwrap());
    assert!(!repo.answer(id, BIA, Answer::Yes, now()).await.unwrap());
}

#[tokio::test]
async fn to_notify_skips_who_is_not_going() {
    let (_folder, repo) = database().await;
    let id = insert(&repo, hours(2)).await;
    repo.answer(id, BIA, Answer::No, now()).await.unwrap();
    assert_eq!(repo.to_notify(id).await.unwrap(), [AUTHOR, CAIO]);
}

async fn due(repo: &Meetings, when: DateTime<Utc>) -> Vec<i64> {
    repo.due_reminders(when)
        .await
        .unwrap()
        .iter()
        .map(|reminder| reminder.user_id)
        .collect()
}

#[tokio::test]
async fn reminders_only_in_the_last_hour_before_start() {
    let (_folder, repo) = database().await;
    let id = insert(&repo, hours(3)).await;
    repo.save_card(id, 100, 7).await.unwrap();
    assert!(due(&repo, hours(2) - minutes(1)).await.is_empty());
    assert_eq!(due(&repo, hours(2)).await, [AUTHOR, BIA, CAIO]);
    // Bot desligado na hora: ao voltar no meio da janela, ainda envia.
    assert_eq!(due(&repo, hours(2) + minutes(30)).await.len(), 3);
    assert!(due(&repo, hours(3)).await.is_empty());
    let reminder = repo.due_reminders(hours(2)).await.unwrap().remove(0);
    assert_eq!((reminder.channel_id, reminder.message_id), (100, Some(7)));
    assert_eq!(reminder.meeting.id, id);
}

#[tokio::test]
async fn no_reminder_if_created_within_the_hour() {
    let (_folder, repo) = database().await;
    insert(&repo, now() + minutes(59)).await;
    assert!(due(&repo, now() + minutes(1)).await.is_empty());
}

#[tokio::test]
async fn no_reminder_for_not_going_cancelled_or_already_reminded() {
    let (_folder, repo) = database().await;
    let id = insert(&repo, hours(2)).await;
    repo.answer(id, BIA, Answer::No, now()).await.unwrap();
    repo.mark_reminded(id, CAIO, hours(1)).await.unwrap();
    assert_eq!(due(&repo, hours(1)).await, [AUTHOR]);
    repo.cancel(id, now()).await.unwrap();
    assert!(due(&repo, hours(1)).await.is_empty());
}

#[tokio::test]
async fn lists_upcoming_i_am_invited_to_soonest_first_in_pages_of_5() {
    let (_folder, repo) = database().await;
    let mut ids = Vec::new();
    for hour in [9, 8, 7, 6, 5, 4, 3] {
        // Cada uma de um autor, para não bater no limite diário.
        let new = NewMeeting {
            author_id: 100 + hour,
            ..new_meeting(hours(hour))
        };
        ids.push(repo.insert(&new).await.unwrap().unwrap().id);
    }
    repo.cancel(ids[0], now()).await.unwrap();
    repo.save_card(ids[6], 100, 7).await.unwrap();
    repo.answer(ids[6], BIA, Answer::No, now()).await.unwrap();

    let (first, has_next) = repo.list(1, BIA, now(), 0).await.unwrap();
    assert!(has_next);
    assert_eq!(first.len(), 5);
    assert_eq!(first[0].meeting.id, ids[6]);
    assert_eq!(
        (first[0].answer, first[0].channel_id, first[0].message_id),
        (Some(Answer::No), 100, Some(7))
    );
    let (second, has_next) = repo.list(1, BIA, now(), 1).await.unwrap();
    assert!(!has_next);
    assert_eq!(
        second.iter().map(|l| l.meeting.id).collect::<Vec<_>>(),
        [ids[1]]
    );
    assert!(repo.list(1, 99, now(), 0).await.unwrap().0.is_empty());
    assert!(repo.list(2, BIA, now(), 0).await.unwrap().0.is_empty());
    assert!(repo.list(1, BIA, hours(10), 0).await.unwrap().0.is_empty());
}

#[tokio::test]
async fn remove_deletes_cards_and_guests() {
    let (_folder, repo) = database().await;
    let id = insert(&repo, hours(2)).await;
    repo.remove(id).await.unwrap();
    assert!(repo.find(id).await.unwrap().is_none());
    assert!(repo.cards(id).await.unwrap().is_empty());
    assert!(!repo.is_guest(id, BIA).await.unwrap());
}

#[tokio::test]
async fn without_card_skips_cancelled_and_started() {
    let (_folder, repo) = database().await;
    let id = insert(&repo, hours(2)).await;
    let cancelled = insert(&repo, hours(2)).await;
    repo.cancel(cancelled, now()).await.unwrap();
    let before = now() + TimeDelta::seconds(1);
    let missing: Vec<(i64, i64)> = repo
        .without_card(before, now())
        .await
        .unwrap()
        .iter()
        .map(|(m, channel)| (m.id, *channel))
        .collect();
    assert_eq!(missing, [(id, 100)]);
    assert!(repo
        .without_card(before, hours(2))
        .await
        .unwrap()
        .is_empty());
    assert!(repo.without_card(now(), now()).await.unwrap().is_empty());
}
