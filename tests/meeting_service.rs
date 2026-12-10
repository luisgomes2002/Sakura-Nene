//! Casos de uso das reuniões, com um Discord falso.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use chrono::{DateTime, TimeDelta, Utc};
use sakura_nene::announcement::domain::Actor;
use sakura_nene::audience::{Audience, Recipient, TeamMember};
use sakura_nene::config::Area;
use sakura_nene::meeting::domain::{Answer, Denied, Meeting, State};
use sakura_nene::meeting::input::Input;
use sakura_nene::meeting::repo::{Meetings, NewMeeting};
use sakura_nene::meeting::service::*;
use sakura_nene::request::repo::Repo;
use sakura_nene::request::service::Failure;
use tempfile::TempDir;

const AUTHOR: i64 = 1;
const BIA: i64 = 2;
const CAIO: i64 = 3;
const OWNER: Actor = Actor {
    id: AUTHOR,
    admin: false,
};
const OTHER: Actor = Actor {
    id: BIA,
    admin: false,
};

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Published(i64),
    /// Canal e se saiu sem botões.
    Updated(i64, bool),
    Deleted(i64, i64),
    ToldCancelled(i64),
    Reminded(i64),
}

#[derive(Default)]
struct Fake {
    actions: Mutex<Vec<Action>>,
    members: Option<Vec<TeamMember>>,
    broken_channel: Option<i64>,
    edit_fails: bool,
    dm_blocked: Option<i64>,
}

impl Fake {
    fn team() -> Fake {
        let member = |id, role| TeamMember {
            id,
            bot: false,
            roles: vec![role],
        };
        Fake {
            members: Some(vec![member(AUTHOR, 10), member(BIA, 10), member(CAIO, 20)]),
            ..Fake::default()
        }
    }

    fn record(&self, action: Action) {
        self.actions.lock().unwrap().push(action);
    }

    fn take_actions(&self) -> Vec<Action> {
        std::mem::take(&mut *self.actions.lock().unwrap())
    }

    fn direct(&self, user: i64, action: Action) -> Result<(), Failure> {
        if self.dm_blocked == Some(user) {
            return Err(Failure("bloqueada".into()));
        }
        self.record(action);
        Ok(())
    }
}

impl MeetingMessenger for Fake {
    async fn members(&self) -> Result<Vec<TeamMember>, Failure> {
        self.members
            .clone()
            .ok_or_else(|| Failure("sem intent".into()))
    }

    async fn publish(&self, _: &Meeting, channel: i64) -> Result<i64, Failure> {
        if self.broken_channel == Some(channel) {
            return Err(Failure("sem permissão".into()));
        }
        self.record(Action::Published(channel));
        Ok(channel + 1)
    }

    async fn update(&self, _: &Meeting, channel: i64, _: i64, closed: bool) -> Result<(), Failure> {
        if self.edit_fails {
            return Err(Failure("apagada".into()));
        }
        self.record(Action::Updated(channel, closed));
        Ok(())
    }

    async fn delete(&self, channel: i64, message: i64) -> Result<(), Failure> {
        self.record(Action::Deleted(channel, message));
        Ok(())
    }

    async fn notify_cancelled(&self, _: &Meeting, user: i64) -> Result<(), Failure> {
        self.direct(user, Action::ToldCancelled(user))
    }

    async fn remind(&self, _: &Meeting, user: i64, _: i64, _: Option<i64>) -> Result<(), Failure> {
        self.direct(user, Action::Reminded(user))
    }
}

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

fn areas() -> Vec<Area> {
    let area = |key: &str, role_id, channel_id| Area {
        key: key.into(),
        name: key.into(),
        role_id,
        channel_id,
    };
    vec![area("rh", 10, 100), area("suporte", 20, 200)]
}

fn two_areas() -> Audience {
    Audience::Areas(vec!["rh".into(), "suporte".into()])
}

fn input() -> Input {
    Input {
        title: "t".into(),
        location: None,
        starts_at: hours(2),
    }
}

fn draft() -> Draft {
    Draft {
        server_id: 1,
        author_id: AUTHOR,
        roles: vec![10],
        audience: two_areas(),
        input: input(),
        now: now(),
    }
}

async fn dispatch(
    repo: &Meetings,
    fake: &Fake,
    draft: Draft,
) -> Result<(Meeting, usize), CreateError> {
    create(repo, fake, &areas(), 500, draft).await
}

/// Reunião das duas áreas já marcada, com o histórico do falso zerado.
async fn scheduled(repo: &Meetings, fake: &Fake) -> i64 {
    let id = dispatch(repo, fake, draft()).await.unwrap().0.id;
    fake.take_actions();
    id
}

async fn find(repo: &Meetings, id: i64) -> Meeting {
    repo.find(id).await.unwrap().unwrap()
}

#[tokio::test]
async fn creates_one_card_per_area() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let (meeting, invited) = dispatch(&repo, &fake, draft()).await.unwrap();
    assert_eq!(invited, 3);
    assert_eq!(meeting.going, [AUTHOR]);
    assert_eq!(
        fake.take_actions(),
        [Action::Published(100), Action::Published(200)]
    );
    let saved: Vec<Option<i64>> = repo
        .cards(meeting.id)
        .await
        .unwrap()
        .iter()
        .map(|c| c.message_id)
        .collect();
    assert_eq!(saved, [Some(101), Some(201)]);
}

#[tokio::test]
async fn outsider_cannot_create_or_list() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let outsider = Draft {
        roles: vec![99],
        ..draft()
    };
    let error = dispatch(&repo, &fake, outsider).await;
    assert!(matches!(error, Err(CreateError::NotInTeam)));
    assert!(fake.take_actions().is_empty());
    let listed = list(&repo, &areas(), &[99], 1, AUTHOR, now(), 0).await;
    assert!(matches!(listed, Err(CreateError::NotInTeam)));
}

#[tokio::test]
async fn no_guests_or_no_members_saves_nothing() {
    let (_folder, repo) = database().await;
    let alone = Fake {
        members: Some(vec![]),
        ..Fake::default()
    };
    let error = dispatch(&repo, &alone, draft()).await;
    assert!(matches!(error, Err(CreateError::NoGuests)));
    let blind = Fake::default();
    let error = dispatch(&repo, &blind, draft()).await;
    assert!(matches!(error, Err(CreateError::Members)));
    assert!(blind.take_actions().is_empty());
    assert!(repo.find(1).await.unwrap().is_none());
}

#[tokio::test]
async fn second_card_failure_deletes_first_and_record() {
    let (_folder, repo) = database().await;
    let fake = Fake {
        broken_channel: Some(200),
        ..Fake::team()
    };
    let error = dispatch(&repo, &fake, draft()).await;
    assert!(matches!(error, Err(CreateError::Publishing)));
    assert_eq!(
        fake.take_actions(),
        [Action::Published(100), Action::Deleted(100, 101)]
    );
    assert!(repo.find(1).await.unwrap().is_none());
}

const OPEN_CARDS: [Action; 2] = [Action::Updated(100, false), Action::Updated(200, false)];
const CLOSED_CARDS: [Action; 2] = [Action::Updated(100, true), Action::Updated(200, true)];

#[tokio::test]
async fn every_answer_click_redraws_the_cards() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let id = scheduled(&repo, &fake).await;
    let first = answer(&repo, &fake, 1, id, BIA, Answer::Yes, now()).await;
    assert!(first.unwrap());
    assert_eq!(fake.take_actions(), OPEN_CARDS);
    let again = answer(&repo, &fake, 1, id, BIA, Answer::Yes, now()).await;
    assert!(!again.unwrap());
    assert_eq!(fake.take_actions(), OPEN_CARDS);
}

#[tokio::test]
async fn edit_failure_keeps_the_answer() {
    let (_folder, repo) = database().await;
    let fake = Fake {
        edit_fails: true,
        ..Fake::team()
    };
    let id = scheduled(&repo, &fake).await;
    answer(&repo, &fake, 1, id, BIA, Answer::No, now())
        .await
        .unwrap();
    assert_eq!(find(&repo, id).await.not_going, 1);
}

#[tokio::test]
async fn non_guest_changes_nothing() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let id = scheduled(&repo, &fake).await;
    let error = answer(&repo, &fake, 1, id, 99, Answer::Yes, now()).await;
    assert!(matches!(
        error,
        Err(ActionError::Denied(Denied::NotInvited))
    ));
    assert_eq!(find(&repo, id).await.going, [AUTHOR]);
    assert!(fake.take_actions().is_empty());
}

#[tokio::test]
async fn late_click_closes_the_cards() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let id = scheduled(&repo, &fake).await;
    let error = answer(&repo, &fake, 1, id, BIA, Answer::Yes, hours(2)).await;
    assert!(matches!(error, Err(ActionError::Denied(Denied::Started))));
    assert_eq!(fake.take_actions(), CLOSED_CARDS);
    let error = cancel(&repo, &fake, 1, id, OWNER, hours(2)).await;
    assert!(matches!(error, Err(ActionError::Denied(Denied::Started))));
    assert_eq!(find(&repo, id).await.state, State::Scheduled);
}

#[tokio::test]
async fn others_cannot_cancel_and_nobody_is_told() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let id = scheduled(&repo, &fake).await;
    let error = cancel(&repo, &fake, 1, id, OTHER, now()).await;
    assert!(matches!(
        error,
        Err(ActionError::Denied(Denied::AuthorOrAdminOnly))
    ));
    assert_eq!(find(&repo, id).await.state, State::Scheduled);
    assert!(fake.take_actions().is_empty());
}

#[tokio::test]
async fn cancel_tells_going_and_unanswered_except_who_cancelled() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let id = scheduled(&repo, &fake).await;
    answer(&repo, &fake, 1, id, BIA, Answer::No, now())
        .await
        .unwrap();
    fake.take_actions();
    cancel(&repo, &fake, 1, id, OWNER, now()).await.unwrap();
    let mut expected = CLOSED_CARDS.to_vec();
    expected.push(Action::ToldCancelled(CAIO));
    assert_eq!(fake.take_actions(), expected);
}

#[tokio::test]
async fn blocked_dm_does_not_stop_the_others() {
    let (_folder, repo) = database().await;
    let fake = Fake {
        dm_blocked: Some(BIA),
        ..Fake::team()
    };
    let id = scheduled(&repo, &fake).await;
    cancel(&repo, &fake, 1, id, OWNER, now()).await.unwrap();
    assert!(fake.take_actions().contains(&Action::ToldCancelled(CAIO)));
}

async fn reminders(repo: &Meetings, fake: &Fake, memory: &mut HashSet<(i64, i64)>) -> Vec<Action> {
    send_reminders(repo, fake, hours(1), memory).await.unwrap();
    fake.take_actions()
}

#[tokio::test]
async fn reminds_each_guest_once() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    scheduled(&repo, &fake).await;
    let mut memory = HashSet::new();
    assert_eq!(
        reminders(&repo, &fake, &mut memory).await,
        [
            Action::Reminded(AUTHOR),
            Action::Reminded(BIA),
            Action::Reminded(CAIO)
        ]
    );
    assert!(reminders(&repo, &fake, &mut memory).await.is_empty());
}

#[tokio::test]
async fn failed_reminder_is_not_retried() {
    let (_folder, repo) = database().await;
    let fake = Fake {
        dm_blocked: Some(BIA),
        ..Fake::team()
    };
    scheduled(&repo, &fake).await;
    let mut memory = HashSet::new();
    assert_eq!(reminders(&repo, &fake, &mut memory).await.len(), 2);
    let unblocked = Fake::team();
    assert!(reminders(&repo, &unblocked, &mut memory).await.is_empty());
}

#[tokio::test]
async fn failure_marking_does_not_repeat_reminder() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("teste.db");
    let repo = Meetings::new(&Repo::open(path.to_str().unwrap()).await.unwrap());
    let fake = Fake::team();
    scheduled(&repo, &fake).await;
    // Qualquer gravação do lembrete falha.
    let url = format!("sqlite://{}", path.display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::query(
        "CREATE TRIGGER sem_marca BEFORE UPDATE OF lembrete_em ON reuniao_convidados
         BEGIN SELECT RAISE(ABORT, 'disco cheio'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut memory = HashSet::new();
    assert_eq!(reminders(&repo, &fake, &mut memory).await.len(), 3);
    assert!(reminders(&repo, &fake, &mut memory).await.is_empty());
}

#[tokio::test]
async fn republishes_missing_card() {
    let (_folder, repo) = database().await;
    // Como uma queda antes de publicar: gravada, sem nenhum cartão.
    let new = NewMeeting {
        server_id: 1,
        audience: two_areas(),
        author_id: AUTHOR,
        input: input(),
        channels: vec![100, 200],
        guests: vec![Recipient {
            user_id: BIA,
            channel_id: 100,
        }],
        created_at: now(),
    };
    let id = repo.insert(&new).await.unwrap().unwrap().id;
    let broken = Fake {
        broken_channel: Some(200),
        ..Fake::default()
    };
    let before = now() + TimeDelta::seconds(1);
    let mut published = HashMap::new();
    republish_pending(&repo, &broken, before, now(), &mut published)
        .await
        .unwrap();
    assert_eq!(broken.take_actions(), [Action::Published(100)]);
    assert!(repo.find(id).await.unwrap().is_some());
    let fake = Fake::default();
    republish_pending(&repo, &fake, before, now(), &mut published)
        .await
        .unwrap();
    assert_eq!(fake.take_actions(), [Action::Published(200)]);
}

#[tokio::test]
async fn other_server_is_missing() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let id = scheduled(&repo, &fake).await;
    let error = answer(&repo, &fake, 2, id, BIA, Answer::Yes, now()).await;
    assert!(matches!(error, Err(ActionError::Missing)));
    let error = cancel(&repo, &fake, 2, id, OWNER, now()).await;
    assert!(matches!(error, Err(ActionError::Missing)));
    assert_eq!(find(&repo, id).await.state, State::Scheduled);
}

#[tokio::test]
async fn answer_on_a_cancelled_meeting_closes_the_cards() {
    let (_folder, repo) = database().await;
    let fake = Fake::team();
    let id = scheduled(&repo, &fake).await;
    repo.cancel(id, now()).await.unwrap();
    let error = answer(&repo, &fake, 1, id, BIA, Answer::Yes, now()).await;
    assert!(matches!(error, Err(ActionError::Denied(Denied::Cancelled))));
    assert_eq!(fake.take_actions(), CLOSED_CARDS);
}
