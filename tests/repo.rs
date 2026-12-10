use chrono::{DateTime, Duration, NaiveDate, Utc};
use sakura_nene::request::domain::{decide, Action, Actor, Request, State};
use sakura_nene::request::input::Input;
use sakura_nene::request::repo::{NewRequest, Repo};
use tempfile::TempDir;

const SERVER: i64 = 100;
const ANA: i64 = 1;
const BIA: i64 = 2;

async fn database() -> (TempDir, Repo) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("teste.db");
    let repo = Repo::open(path.to_str().unwrap()).await.unwrap();
    (folder, repo)
}

fn now() -> DateTime<Utc> {
    "2026-12-09T15:00:00Z".parse().unwrap()
}

fn new_item(requester_id: i64) -> NewRequest {
    NewRequest {
        server_id: SERVER,
        area: "rh".into(),
        channel_id: 200,
        requester_id,
        input: Input {
            title: "Título".into(),
            description: "Descrição".into(),
            deadline: NaiveDate::from_ymd_opt(2026, 12, 20),
        },
        remind_at: Some(now() + Duration::hours(1)),
        created_at: now(),
    }
}

async fn insert(repo: &Repo, requester: i64) -> Request {
    repo.insert(&new_item(requester)).await.unwrap().unwrap()
}

async fn act(repo: &Repo, request: &Request, action: Action, who: i64) -> Option<Request> {
    let actor = Actor {
        id: who,
        in_area: true,
        admin: false,
    };
    let change = decide(request, &action, &actor).unwrap();
    repo.apply(request.id, &change, now()).await.unwrap()
}

#[tokio::test]
async fn inserts_and_finds() {
    let (_folder, repo) = database().await;
    let created = insert(&repo, ANA).await;
    assert_eq!(created.state, State::Open);
    assert_eq!(created.deadline, NaiveDate::from_ymd_opt(2026, 12, 20));
    assert_eq!(created.message_id, None);
    assert_eq!(repo.find(created.id).await.unwrap(), Some(created.clone()));
    assert_eq!(repo.find(999).await.unwrap(), None);

    repo.save_card(created.id, 555).await.unwrap();
    let with_card = repo.find(created.id).await.unwrap().unwrap();
    assert_eq!(with_card.message_id, Some(555));
    repo.remove_without_card(created.id).await.unwrap();
    assert!(repo.find(created.id).await.unwrap().is_some());
}

#[tokio::test]
async fn eleventh_is_refused_and_closing_frees_a_slot() {
    let (_folder, repo) = database().await;
    let first_id = insert(&repo, ANA).await;
    for _ in 1..10 {
        insert(&repo, ANA).await;
    }
    assert!(repo.insert(&new_item(ANA)).await.unwrap().is_none());
    assert!(repo.insert(&new_item(BIA)).await.unwrap().is_some());

    act(&repo, &first_id, Action::Cancel, ANA).await.unwrap();
    assert!(repo.insert(&new_item(ANA)).await.unwrap().is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_inserts_respect_the_limit() {
    let (_folder, repo) = database().await;
    let tasks: Vec<_> = (0..30)
        .map(|_| {
            let repo = repo.clone();
            tokio::spawn(async move { repo.insert(&new_item(ANA)).await.unwrap() })
        })
        .collect();
    let mut created_count = 0;
    for task in tasks {
        created_count += usize::from(task.await.unwrap().is_some());
    }
    assert_eq!(created_count, 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_claims_in_parallel_one_wins() {
    let (_folder, repo) = database().await;
    let request = insert(&repo, ANA).await;
    let tasks: Vec<_> = (10..30)
        .map(|who| {
            let (repo, request) = (repo.clone(), request.clone());
            tokio::spawn(async move { act(&repo, &request, Action::Claim, who).await })
        })
        .collect();
    let mut winner_count = Vec::new();
    for task in tasks {
        winner_count.extend(task.await.unwrap());
    }
    assert_eq!(winner_count.len(), 1);
    let saved = repo.find(request.id).await.unwrap().unwrap();
    assert_eq!(saved.assignee_id, winner_count[0].assignee_id);
}

#[tokio::test]
async fn apply_with_stale_state_changes_nothing() {
    let (_folder, repo) = database().await;
    let open_request = insert(&repo, ANA).await;
    act(&repo, &open_request, Action::Claim, BIA).await.unwrap();
    let decline = Action::Decline {
        reason: "não".into(),
    };
    assert!(act(&repo, &open_request, decline, BIA).await.is_none());
    let saved = repo.find(open_request.id).await.unwrap().unwrap();
    assert_eq!(saved.state, State::InProgress);
    assert_eq!(saved.decline_reason, None);
}

#[tokio::test]
async fn removed_number_is_not_reused() {
    let (_folder, repo) = database().await;
    let removed_id = insert(&repo, ANA).await;
    repo.remove_without_card(removed_id.id).await.unwrap();
    assert_eq!(repo.find(removed_id.id).await.unwrap(), None);
    assert!(insert(&repo, ANA).await.id > removed_id.id);
}

#[tokio::test]
async fn lists_open_ones_i_asked_or_claimed_in_pages_of_5() {
    let (_folder, repo) = database().await;
    let from_bia = insert(&repo, BIA).await;
    act(&repo, &from_bia, Action::Claim, ANA).await.unwrap();
    let cancelled = insert(&repo, ANA).await;
    act(&repo, &cancelled, Action::Cancel, ANA).await.unwrap();
    for _ in 0..5 {
        insert(&repo, ANA).await;
    }
    insert(&repo, BIA).await;

    let (first, has_next) = repo.list(SERVER, ANA, 0).await.unwrap();
    assert_eq!(first.len(), 5);
    assert!(has_next);
    assert!(first[0].id > first[4].id);
    let (second, has_next) = repo.list(SERVER, ANA, 1).await.unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].id, from_bia.id);
    assert!(!has_next);
    assert!(repo.list(999, ANA, 0).await.unwrap().0.is_empty());
}

#[tokio::test]
async fn without_card_returns_only_old_open() {
    let (_folder, repo) = database().await;
    let unpublished = insert(&repo, ANA).await;
    let published = insert(&repo, ANA).await;
    repo.save_card(published.id, 1).await.unwrap();
    let cancelled = insert(&repo, ANA).await;
    act(&repo, &cancelled, Action::Cancel, ANA).await.unwrap();

    let after = now() + Duration::seconds(1);
    let ids: Vec<i64> = repo
        .without_card(after)
        .await
        .unwrap()
        .iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, vec![unpublished.id]);
    assert!(repo.without_card(now()).await.unwrap().is_empty());
}

#[tokio::test]
async fn reminders_skip_closed_sent_and_past_deadline() {
    let (_folder, repo) = database().await;
    let unpublished = insert(&repo, ANA).await;
    let sent_id = insert(&repo, ANA).await;
    repo.mark_reminded(sent_id.id, now()).await.unwrap();
    let cancelled = insert(&repo, ANA).await;
    act(&repo, &cancelled, Action::Cancel, ANA).await.unwrap();

    let on_time = now() + Duration::hours(2);
    let ids: Vec<i64> = repo
        .due_reminders(on_time)
        .await
        .unwrap()
        .iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, vec![unpublished.id]);
    assert!(repo.due_reminders(now()).await.unwrap().is_empty());
    let after_deadline = now() + Duration::days(30);
    assert!(repo.due_reminders(after_deadline).await.unwrap().is_empty());
}

#[tokio::test]
async fn migration_creates_announcement_tables() {
    let (folder, _repo) = database().await;
    let path = folder.path().join("teste.db");
    let url = format!("sqlite://{}", path.display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'comunicado%'
         ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        [
            "comunicado_cartoes",
            "comunicado_destinatarios",
            "comunicados"
        ]
    );
}

#[tokio::test]
async fn migration_creates_meeting_tables() {
    let (folder, _repo) = database().await;
    let url = format!("sqlite://{}", folder.path().join("teste.db").display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'reuni%'
         ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        ["reuniao_cartoes", "reuniao_convidados", "reunioes"]
    );
}
