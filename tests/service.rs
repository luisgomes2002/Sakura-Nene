use std::sync::Mutex;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use sakura_nene::config::Area;
use sakura_nene::request::domain::{Action, Actor, Denied, Notice, Request, State};
use sakura_nene::request::input::Input;
use sakura_nene::request::repo::{NewRequest, Repo};
use sakura_nene::request::service::*;
use tempfile::TempDir;

const SERVER: i64 = 100;
const HR_ROLE: i64 = 10;
const ANA: i64 = 1;
const BIA: i64 = 2;

#[derive(Clone, Debug, PartialEq)]
enum Sent {
    Published(i64),
    Card(i64, State),
    Notice(i64, Notice),
    RemindedPerson(i64),
    RemindedChannel(Target),
}

#[derive(Default)]
struct Fake {
    sent: Mutex<Vec<Sent>>,
    fail_publish: bool,
    fail_card: bool,
    fail_dm: bool,
}

impl Fake {
    fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }

    fn log_failure(&self, failure: bool, sending: Sent) -> Result<(), Failure> {
        if failure {
            return Err(Failure("falhou de propósito".into()));
        }
        self.sent.lock().unwrap().push(sending);
        Ok(())
    }
}

impl Messenger for Fake {
    async fn publish(&self, request: &Request) -> Result<i64, Failure> {
        self.log_failure(self.fail_publish, Sent::Published(request.id))?;
        Ok(500 + request.id)
    }
    async fn update_card(&self, request: &Request) -> Result<(), Failure> {
        self.log_failure(self.fail_card, Sent::Card(request.id, request.state))
    }
    async fn notify(&self, user: i64, notice: Notice, _: &Request) -> Result<(), Failure> {
        self.log_failure(self.fail_dm, Sent::Notice(user, notice))
    }
    async fn remind_person(&self, user: i64, _: &Request) -> Result<(), Failure> {
        self.log_failure(self.fail_dm, Sent::RemindedPerson(user))
    }
    async fn remind_channel(&self, target: Target, _: &Request) -> Result<(), Failure> {
        self.log_failure(self.fail_publish, Sent::RemindedChannel(target))
    }
}

async fn database() -> (TempDir, Repo) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("teste.db");
    let repo = Repo::open(path.to_str().unwrap()).await.unwrap();
    (folder, repo)
}

fn now() -> DateTime<Utc> {
    "2026-12-09T15:00:00Z".parse().unwrap()
}

fn areas() -> Vec<Area> {
    vec![Area {
        key: "rh".into(),
        name: "RH".into(),
        role_id: HR_ROLE,
        channel_id: 200,
    }]
}

fn new_item() -> NewRequest {
    NewRequest {
        server_id: SERVER,
        area: "rh".into(),
        channel_id: 200,
        requester_id: ANA,
        input: Input {
            title: "t".into(),
            description: "d".into(),
            deadline: None,
        },
        remind_at: None,
        created_at: now(),
    }
}

async fn created(repo: &Repo, fake: &Fake) -> Request {
    let (request, _) = create(repo, fake, &areas(), &[HR_ROLE], new_item())
        .await
        .unwrap();
    fake.sent();
    request
}

fn from_area(id: i64) -> Actor {
    Actor {
        id,
        in_area: true,
        admin: false,
    }
}

async fn action(
    repo: &Repo,
    fake: &Fake,
    id: i64,
    action: Action,
    actor: Actor,
) -> Result<Request, ActionError> {
    act(repo, fake, Some(SERVER), id, action, actor, now()).await
}

async fn state(repo: &Repo, id: i64) -> State {
    repo.find(id).await.unwrap().unwrap().state
}

#[tokio::test]
async fn create_publishes_and_saves_card() {
    let (_folder, repo) = database().await;
    let fake = Fake::default();
    let (request, dm) = create(&repo, &fake, &areas(), &[HR_ROLE], new_item())
        .await
        .unwrap();
    assert!(dm);
    assert_eq!(request.message_id, Some(500 + request.id));
    assert_eq!(repo.find(request.id).await.unwrap(), Some(request.clone()));
    assert_eq!(
        fake.sent(),
        vec![
            Sent::Published(request.id),
            Sent::Notice(ANA, Notice::Confirmation)
        ]
    );
}

#[tokio::test]
async fn publish_failure_removes_request() {
    let (_folder, repo) = database().await;
    let fake = Fake {
        fail_publish: true,
        ..Default::default()
    };
    let error = create(&repo, &fake, &areas(), &[HR_ROLE], new_item())
        .await
        .unwrap_err();
    assert!(matches!(error, CreateError::Publishing));
    assert!(repo.list(SERVER, ANA, 0).await.unwrap().0.is_empty());
    assert!(fake.sent().is_empty());
}

#[tokio::test]
async fn blocked_dm_keeps_request_and_returns_false() {
    let (_folder, repo) = database().await;
    let fake = Fake {
        fail_dm: true,
        ..Default::default()
    };
    let (request, dm) = create(&repo, &fake, &areas(), &[HR_ROLE], new_item())
        .await
        .unwrap();
    assert!(!dm);
    assert_eq!(state(&repo, request.id).await, State::Open);
}

#[tokio::test]
async fn limit_publishes_nothing() {
    let (_folder, repo) = database().await;
    let fake = Fake::default();
    for _ in 0..10 {
        created(&repo, &fake).await;
    }
    let error = create(&repo, &fake, &areas(), &[HR_ROLE], new_item())
        .await
        .unwrap_err();
    assert!(matches!(error, CreateError::Limit));
    assert!(fake.sent().is_empty());
}

#[tokio::test]
async fn outsider_cannot_create_or_publish() {
    let (_folder, repo) = database().await;
    let fake = Fake::default();
    let error = create(&repo, &fake, &areas(), &[999], new_item())
        .await
        .unwrap_err();
    assert!(matches!(error, CreateError::NotInTeam));
    assert!(repo.list(SERVER, ANA, 0).await.unwrap().0.is_empty());
    assert!(fake.sent().is_empty());
}

#[tokio::test]
async fn outsider_cannot_list() {
    let (_folder, repo) = database().await;
    let error = list(&repo, &areas(), &[], SERVER, ANA, 0)
        .await
        .unwrap_err();
    assert!(matches!(error, ListError::NotInTeam));
    let (items, _) = list(&repo, &areas(), &[HR_ROLE], SERVER, ANA, 0)
        .await
        .unwrap();
    assert!(items.is_empty());
}

#[tokio::test]
async fn denied_action_saves_and_sends_nothing() {
    let (_folder, repo) = database().await;
    let fake = Fake::default();
    let request = created(&repo, &fake).await;
    let outside = Actor {
        id: BIA,
        in_area: false,
        admin: false,
    };
    let error = action(&repo, &fake, request.id, Action::Claim, outside)
        .await
        .unwrap_err();
    assert!(matches!(error, ActionError::Denied(Denied::AreaOnly)));
    assert_eq!(state(&repo, request.id).await, State::Open);
    assert!(fake.sent().is_empty());
}

#[tokio::test]
async fn other_server_is_missing() {
    let (_folder, repo) = database().await;
    let fake = Fake::default();
    let request = created(&repo, &fake).await;
    for (server, id) in [(Some(999), request.id), (Some(SERVER), 999)] {
        let error = act(
            &repo,
            &fake,
            server,
            id,
            Action::Claim,
            from_area(BIA),
            now(),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, ActionError::Missing));
    }
    assert_eq!(state(&repo, request.id).await, State::Open);
    assert!(fake.sent().is_empty());
}

#[tokio::test]
async fn dm_only_allows_cancel() {
    let (_folder, repo) = database().await;
    let fake = Fake::default();
    let request = created(&repo, &fake).await;
    let error = act(
        &repo,
        &fake,
        None,
        request.id,
        Action::Claim,
        from_area(BIA),
        now(),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, ActionError::Missing));
    let owner = Actor {
        id: ANA,
        in_area: false,
        admin: false,
    };
    let cancelled = act(&repo, &fake, None, request.id, Action::Cancel, owner, now())
        .await
        .unwrap();
    assert_eq!(cancelled.state, State::Cancelled);
}

#[tokio::test]
async fn late_click_updates_card() {
    let (_folder, repo) = database().await;
    let fake = Fake::default();
    let request = created(&repo, &fake).await;
    action(&repo, &fake, request.id, Action::Claim, from_area(BIA))
        .await
        .unwrap();
    fake.sent();
    let error = action(&repo, &fake, request.id, Action::Claim, from_area(3))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ActionError::Denied(Denied::StateChanged(State::InProgress))
    ));
    assert_eq!(fake.sent(), vec![Sent::Card(request.id, State::InProgress)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn simultaneous_claim_has_one_winner() {
    let (_folder, repo) = database().await;
    let fake = std::sync::Arc::new(Fake::default());
    let request = created(&repo, &fake).await;
    let tasks: Vec<_> = (10..30)
        .map(|who| {
            let (repo, fake) = (repo.clone(), fake.clone());
            let id = request.id;
            tokio::spawn(
                async move { action(&repo, &fake, id, Action::Claim, from_area(who)).await },
            )
        })
        .collect();
    let mut winner_count = 0;
    for task in tasks {
        match task.await.unwrap() {
            Ok(_) => winner_count += 1,
            Err(error) => assert!(
                matches!(
                    error,
                    ActionError::Denied(Denied::StateChanged(State::InProgress))
                ),
                "{error:?}"
            ),
        }
    }
    assert_eq!(winner_count, 1);
}

#[tokio::test]
async fn card_or_dm_failure_keeps_state() {
    let (_folder, repo) = database().await;
    let request = created(&repo, &Fake::default()).await;
    let broken = Fake {
        fail_card: true,
        fail_dm: true,
        ..Default::default()
    };
    let claimed = action(&repo, &broken, request.id, Action::Claim, from_area(BIA))
        .await
        .unwrap();
    assert_eq!(claimed.state, State::InProgress);
    assert_eq!(state(&repo, request.id).await, State::InProgress);
}

#[tokio::test]
async fn each_change_sends_the_right_notices() {
    let (_folder, repo) = database().await;
    let fake = Fake::default();
    let request = created(&repo, &fake).await;
    let steps = [
        (Action::Claim, BIA, State::InProgress, Notice::Claimed),
        (Action::Release, BIA, State::Open, Notice::Released),
        (Action::Claim, BIA, State::InProgress, Notice::Claimed),
        (Action::Done, BIA, State::Done, Notice::Done),
    ];
    for (step, who, to, notice) in steps {
        action(&repo, &fake, request.id, step, from_area(who))
            .await
            .unwrap();
        assert_eq!(
            fake.sent(),
            vec![Sent::Card(request.id, to), Sent::Notice(ANA, notice)]
        );
    }
}

fn with_reminder() -> NewRequest {
    let mut request = new_item();
    request.input.deadline = NaiveDate::from_ymd_opt(2026, 12, 20);
    request.remind_at = Some(now() + Duration::hours(1));
    request
}

async fn created_with_reminder(repo: &Repo) -> Request {
    let fake = Fake::default();
    let (request, _) = create(repo, &fake, &areas(), &[HR_ROLE], with_reminder())
        .await
        .unwrap();
    request
}

fn on_time() -> DateTime<Utc> {
    now() + Duration::hours(2)
}

async fn reminders(repo: &Repo, fake: &Fake, when: DateTime<Utc>) -> Vec<Sent> {
    send_reminders(repo, fake, when, &mut Memory::default())
        .await
        .unwrap();
    fake.sent()
}

#[tokio::test]
async fn republishes_request_without_card() {
    let (_folder, repo) = database().await;
    // Uma queda depois de gravar e antes de publicar.
    let unpublished = repo.insert(&new_item()).await.unwrap().unwrap();
    let fake = Fake::default();
    republish_pending(
        &repo,
        &fake,
        now() + Duration::seconds(1),
        &mut Memory::default(),
    )
    .await
    .unwrap();
    assert_eq!(fake.sent(), vec![Sent::Published(unpublished.id)]);
    let saved = repo.find(unpublished.id).await.unwrap().unwrap();
    assert_eq!(saved.message_id, Some(500 + unpublished.id));
    republish_pending(
        &repo,
        &fake,
        now() + Duration::seconds(1),
        &mut Memory::default(),
    )
    .await
    .unwrap();
    assert!(fake.sent().is_empty());
}

#[tokio::test]
async fn republish_failure_keeps_request() {
    let (_folder, repo) = database().await;
    let unpublished = repo.insert(&new_item()).await.unwrap().unwrap();
    let fake = Fake {
        fail_publish: true,
        ..Default::default()
    };
    republish_pending(
        &repo,
        &fake,
        now() + Duration::seconds(1),
        &mut Memory::default(),
    )
    .await
    .unwrap();
    assert_eq!(state(&repo, unpublished.id).await, State::Open);
}

#[tokio::test]
async fn open_reminds_the_role() {
    let (_folder, repo) = database().await;
    created_with_reminder(&repo).await;
    let fake = Fake::default();
    assert!(reminders(&repo, &fake, now()).await.is_empty());
    assert_eq!(
        reminders(&repo, &fake, on_time()).await,
        vec![Sent::RemindedChannel(Target::Role)]
    );
}

#[tokio::test]
async fn in_progress_reminds_assignee() {
    let (_folder, repo) = database().await;
    let request = created_with_reminder(&repo).await;
    let fake = Fake::default();
    action(&repo, &fake, request.id, Action::Claim, from_area(BIA))
        .await
        .unwrap();
    fake.sent();
    assert_eq!(
        reminders(&repo, &fake, on_time()).await,
        vec![Sent::RemindedPerson(BIA)]
    );
}

#[tokio::test]
async fn blocked_dm_uses_the_channel() {
    let (_folder, repo) = database().await;
    let request = created_with_reminder(&repo).await;
    action(
        &repo,
        &Fake::default(),
        request.id,
        Action::Claim,
        from_area(BIA),
    )
    .await
    .unwrap();
    let fake = Fake {
        fail_dm: true,
        ..Default::default()
    };
    assert_eq!(
        reminders(&repo, &fake, on_time()).await,
        vec![Sent::RemindedChannel(Target::Person(BIA))]
    );
}

#[tokio::test]
async fn reminds_only_once() {
    let (_folder, repo) = database().await;
    created_with_reminder(&repo).await;
    let fake = Fake::default();
    assert_eq!(reminders(&repo, &fake, on_time()).await.len(), 1);
    assert!(reminders(&repo, &fake, on_time()).await.is_empty());
}

#[tokio::test]
async fn send_failure_tries_again() {
    let (_folder, repo) = database().await;
    created_with_reminder(&repo).await;
    let broken = Fake {
        fail_publish: true,
        ..Default::default()
    };
    assert!(reminders(&repo, &broken, on_time()).await.is_empty());
    assert_eq!(reminders(&repo, &Fake::default(), on_time()).await.len(), 1);
}

#[tokio::test]
async fn sends_late_if_deadline_not_passed() {
    let (_folder, repo) = database().await;
    created_with_reminder(&repo).await;
    let fake = Fake::default();
    // Bot desligado por dias: no dia do prazo ainda envia.
    let in_time = "2026-12-20T20:00:00Z".parse().unwrap();
    assert_eq!(reminders(&repo, &fake, in_time).await.len(), 1);

    created_with_reminder(&repo).await;
    let after = "2026-12-21T12:00:00Z".parse().unwrap();
    assert!(reminders(&repo, &fake, after).await.is_empty());
}

/// Faz o SQLite recusar uma gravação, como com o disco cheio.
async fn sabotage(folder: &TempDir, command: &'static str) {
    let url = format!("sqlite://{}", folder.path().join("teste.db").display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::query(command).execute(&pool).await.unwrap();
    pool.close().await;
}

#[tokio::test]
async fn failure_marking_does_not_repeat_reminder() {
    let (folder, repo) = database().await;
    created_with_reminder(&repo).await;
    created_with_reminder(&repo).await;
    sabotage(
        &folder,
        "CREATE TRIGGER falha BEFORE UPDATE OF lembrete_enviado_em ON pedidos
         BEGIN SELECT RAISE(ABORT, 'disco cheio'); END",
    )
    .await;
    let fake = Fake::default();
    let mut memory = Memory::default();
    for _ in 0..3 {
        send_reminders(&repo, &fake, on_time(), &mut memory)
            .await
            .unwrap();
    }
    // Um por pedido: a falha do primeiro não bloqueia o segundo nem repete.
    assert_eq!(fake.sent().len(), 2);

    sabotage(&folder, "DROP TRIGGER falha").await;
    send_reminders(&repo, &fake, on_time(), &mut memory)
        .await
        .unwrap();
    assert!(fake.sent().is_empty());
    assert!(repo.due_reminders(on_time()).await.unwrap().is_empty());
}

#[tokio::test]
async fn failure_saving_card_does_not_republish() {
    let (folder, repo) = database().await;
    repo.insert(&new_item()).await.unwrap().unwrap();
    repo.insert(&new_item()).await.unwrap().unwrap();
    sabotage(
        &folder,
        "CREATE TRIGGER falha BEFORE UPDATE OF mensagem_id ON pedidos
         BEGIN SELECT RAISE(ABORT, 'disco cheio'); END",
    )
    .await;
    let fake = Fake::default();
    let mut memory = Memory::default();
    let after = now() + Duration::seconds(1);
    for _ in 0..3 {
        republish_pending(&repo, &fake, after, &mut memory)
            .await
            .unwrap();
    }
    assert_eq!(fake.sent().len(), 2);

    sabotage(&folder, "DROP TRIGGER falha").await;
    republish_pending(&repo, &fake, after, &mut memory)
        .await
        .unwrap();
    assert!(fake.sent().is_empty());
    assert!(repo.without_card(after).await.unwrap().is_empty());
}
