//! Banco dos comunicados, com as migrações reais num arquivo temporário.

use chrono::{DateTime, TimeDelta, Utc};
use sakura_nene::announcement::domain::{Audience, Recipient, State};
use sakura_nene::announcement::input::Input;
use sakura_nene::announcement::repo::{Announcements, Card, NewAnnouncement};
use sakura_nene::request::repo::Repo;
use tempfile::TempDir;

const ANA: i64 = 1;

async fn database() -> (TempDir, Announcements) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("teste.db");
    let repo = Repo::open(path.to_str().unwrap()).await.unwrap();
    (folder, Announcements::new_item(&repo))
}

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000, 0).unwrap()
}

fn new_item(author_id: i64, created_at: DateTime<Utc>) -> NewAnnouncement {
    let person = |user_id| Recipient {
        user_id,
        channel_id: 100,
    };
    NewAnnouncement {
        server_id: 1,
        audience: Audience::Areas(vec!["rh".into(), "suporte".into()]),
        author_id,
        input: Input {
            title: "t".into(),
            text: "x".into(),
        },
        channels: vec![100, 200],
        recipients: vec![person(11), person(12), person(13)],
        created_at,
    }
}

async fn insert(repo: &Announcements) -> i64 {
    repo.insert(&new_item(ANA, now()))
        .await
        .unwrap()
        .unwrap()
        .id
}

#[tokio::test]
async fn inserts_with_cards_and_recipients() {
    let (_folder, repo) = database().await;
    let id = insert(&repo).await;
    let c = repo.find(id).await.unwrap().unwrap();
    assert_eq!((c.read_count, c.total, c.state), (0, 3, State::Active));
    assert_eq!(c.audience, new_item(ANA, now()).audience);
    let without = |channel_id| Card {
        channel_id,
        message_id: None,
    };
    assert_eq!(repo.cards(id).await.unwrap(), [without(100), without(200)]);
    repo.save_card(id, 200, 7).await.unwrap();
    assert_eq!(repo.cards(id).await.unwrap()[1].message_id, Some(7));
    assert!(repo.is_recipient(id, 11).await.unwrap());
    assert!(!repo.is_recipient(id, 99).await.unwrap());
}

#[tokio::test]
async fn sixth_in_24h_refused_even_with_cancelled() {
    let (_folder, repo) = database().await;
    for _ in 0..5 {
        let id = insert(&repo).await;
        assert!(repo.cancel(id, now()).await.unwrap());
    }
    let almost = now() + TimeDelta::hours(24) - TimeDelta::seconds(1);
    assert!(repo.insert(&new_item(ANA, almost)).await.unwrap().is_none());
    assert!(repo.insert(&new_item(2, almost)).await.unwrap().is_some());
    let after = now() + TimeDelta::hours(24);
    assert!(repo.insert(&new_item(ANA, after)).await.unwrap().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn parallel_inserts_respect_the_limit() {
    let (_folder, repo) = database().await;
    let tasks: Vec<_> = (0..20)
        .map(|_| {
            let repo = repo.clone();
            tokio::spawn(async move { repo.insert(&new_item(ANA, now())).await.unwrap() })
        })
        .collect();
    let mut created_count = 0;
    for task in tasks {
        created_count += usize::from(task.await.unwrap().is_some());
    }
    assert_eq!(created_count, 5);
}

#[tokio::test]
async fn reading_twice_counts_once() {
    let (_folder, repo) = database().await;
    let id = insert(&repo).await;
    assert!(repo.mark_as_read(id, 11, now()).await.unwrap());
    assert!(!repo.mark_as_read(id, 11, now()).await.unwrap());
    assert!(!repo.mark_as_read(id, 99, now()).await.unwrap());
    assert_eq!(repo.find(id).await.unwrap().unwrap().read_count, 1);
    let missing: Vec<i64> = repo
        .pending(id)
        .await
        .unwrap()
        .iter()
        .map(|d| d.user_id)
        .collect();
    assert_eq!(missing, [12, 13]);
}

#[tokio::test]
async fn cancelled_takes_no_read_or_nudge() {
    let (_folder, repo) = database().await;
    let id = insert(&repo).await;
    assert!(repo.cancel(id, now()).await.unwrap());
    assert!(!repo.cancel(id, now()).await.unwrap());
    assert!(!repo.mark_as_read(id, 11, now()).await.unwrap());
    assert!(!repo.mark_nudged(id, now()).await.unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn parallel_nudges_one_wins() {
    let (_folder, repo) = database().await;
    let id = insert(&repo).await;
    let tasks: Vec<_> = (0..20)
        .map(|_| {
            let repo = repo.clone();
            tokio::spawn(async move { repo.mark_nudged(id, now()).await.unwrap() })
        })
        .collect();
    let mut winners = 0;
    for task in tasks {
        winners += usize::from(task.await.unwrap());
    }
    assert_eq!(winners, 1);
    let after = now() + TimeDelta::hours(24);
    assert!(repo.mark_nudged(id, after).await.unwrap());
    let c = repo.find(id).await.unwrap().unwrap();
    assert_eq!(c.nudged_at, Some(after));
}

#[tokio::test]
async fn remove_deletes_cards_and_recipients() {
    let (_folder, repo) = database().await;
    let id = insert(&repo).await;
    repo.remove(id).await.unwrap();
    assert!(repo.find(id).await.unwrap().is_none());
    assert!(repo.cards(id).await.unwrap().is_empty());
    assert!(repo.pending(id).await.unwrap().is_empty());
    assert!(insert(&repo).await > id, "número não é reusado");
}

#[tokio::test]
async fn dropping_pending_keeps_who_read() {
    let (_folder, repo) = database().await;
    let id = insert(&repo).await;
    repo.mark_as_read(id, 11, now()).await.unwrap();
    repo.drop_pending(id, &[]).await.unwrap();
    repo.drop_pending(id, &[11, 12]).await.unwrap();
    let c = repo.find(id).await.unwrap().unwrap();
    assert_eq!((c.read_count, c.total), (1, 2));
}

#[tokio::test]
async fn lists_only_my_active_with_counts_in_pages_of_5() {
    let (_folder, repo) = database().await;
    let mut mine = Vec::new();
    for day in 0..7 {
        let when = now() + TimeDelta::days(day);
        mine.push(repo.insert(&new_item(ANA, when)).await.unwrap().unwrap().id);
    }
    repo.insert(&new_item(2, now())).await.unwrap();
    repo.cancel(mine[0], now()).await.unwrap();
    repo.mark_as_read(mine[6], 11, now()).await.unwrap();

    let (first, has_next) = repo.list(1, ANA, 0).await.unwrap();
    assert!(has_next);
    assert_eq!(first.len(), 5);
    assert_eq!(
        (first[0].id, first[0].read_count, first[0].total),
        (mine[6], 1, 3)
    );
    let (second, has_next) = repo.list(1, ANA, 1).await.unwrap();
    assert!(!has_next);
    assert_eq!(second.iter().map(|c| c.id).collect::<Vec<_>>(), [mine[1]]);
    assert!(repo.list(2, ANA, 0).await.unwrap().0.is_empty());
}

#[tokio::test]
async fn without_card_returns_only_missing_of_old_active() {
    let (_folder, repo) = database().await;
    let id = insert(&repo).await;
    repo.save_card(id, 100, 7).await.unwrap();
    let cancelled = insert(&repo).await;
    repo.cancel(cancelled, now()).await.unwrap();
    let after = now() + TimeDelta::seconds(1);
    let missing: Vec<(i64, i64)> = repo
        .without_card(after)
        .await
        .unwrap()
        .iter()
        .map(|(c, channel)| (c.id, *channel))
        .collect();
    assert_eq!(missing, [(id, 200)]);
    assert!(repo.without_card(now()).await.unwrap().is_empty());
}
