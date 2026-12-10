//! Casos de uso dos comunicados, com um Discord falso.

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::{DateTime, TimeDelta, Utc};
use sakura_nene::announcement::domain::{Actor, Announcement, Audience, Denied, State, TeamMember};
use sakura_nene::announcement::input::Input;
use sakura_nene::announcement::repo::Announcements;
use sakura_nene::announcement::service::*;
use sakura_nene::config::Area;
use sakura_nene::request::repo::Repo;
use sakura_nene::request::service::Failure;
use tempfile::TempDir;

const AUTHOR: i64 = 1;
const BIA: i64 = 2;
const CAIO: i64 = 3;
const ANNOUNCEMENTS: i64 = 500;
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
    Updated(i64, i64, State),
    Deleted(i64, i64),
    Nudged(i64, i64, i64),
}

#[derive(Default)]
struct Fake {
    actions: Mutex<Vec<Action>>,
    /// `None`: a leitura de membros falha.
    members: Mutex<Option<Vec<TeamMember>>>,
    broken_channel: Option<i64>,
    edit_fails: bool,
    dm_blocked: Option<i64>,
    /// Contagem de leituras de cada edição.
    counts: Mutex<Vec<i64>>,
    /// Alguém clica em Li enquanto o primeiro cartão é editado.
    read_during_edit: Mutex<Option<(Announcements, i64, i64)>>,
    /// Outro Cobrar vence enquanto os membros são lidos.
    nudge_during_listing: Mutex<Option<(Announcements, i64)>>,
}

impl Fake {
    fn team() -> Fake {
        let fake = Fake::default();
        fake.with_members(&[(AUTHOR, 10), (BIA, 10), (CAIO, 20)]);
        fake
    }

    fn with_members(&self, members: &[(i64, i64)]) {
        let list = members
            .iter()
            .map(|&(id, role)| TeamMember {
                id,
                bot: false,
                roles: vec![role],
            })
            .collect();
        *self.members.lock().unwrap() = Some(list);
    }

    fn break_member_listing(&self) {
        *self.members.lock().unwrap() = None;
    }

    fn record(&self, action: Action) {
        self.actions.lock().unwrap().push(action);
    }

    /// O que foi feito desde a última chamada.
    fn take_actions(&self) -> Vec<Action> {
        std::mem::take(&mut *self.actions.lock().unwrap())
    }
}

impl AnnouncementMessenger for Fake {
    async fn members(&self) -> Result<Vec<TeamMember>, Failure> {
        let rival = self.nudge_during_listing.lock().unwrap().take();
        if let Some((repo, id)) = rival {
            repo.mark_nudged(id, now()).await.unwrap();
        }
        self.members
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| Failure("sem intent".into()))
    }

    async fn publish(&self, _: &Announcement, channel: i64) -> Result<i64, Failure> {
        if self.broken_channel == Some(channel) {
            return Err(Failure("sem permissão".into()));
        }
        self.record(Action::Published(channel));
        Ok(channel + 1)
    }

    async fn update(&self, c: &Announcement, channel: i64, message: i64) -> Result<(), Failure> {
        if self.edit_fails {
            return Err(Failure("apagada".into()));
        }
        self.record(Action::Updated(channel, message, c.state));
        self.counts.lock().unwrap().push(c.read_count);
        let other = self.read_during_edit.lock().unwrap().take();
        if let Some((repo, id, user)) = other {
            repo.mark_as_read(id, user, now()).await.unwrap();
        }
        Ok(())
    }

    async fn delete(&self, channel: i64, message: i64) -> Result<(), Failure> {
        self.record(Action::Deleted(channel, message));
        Ok(())
    }

    async fn nudge(
        &self,
        _: &Announcement,
        user: i64,
        channel: i64,
        message: i64,
    ) -> Result<(), Failure> {
        if self.dm_blocked == Some(user) {
            return Err(Failure("bloqueada".into()));
        }
        self.record(Action::Nudged(user, channel, message));
        Ok(())
    }
}

async fn database() -> (TempDir, Repo, Announcements) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("teste.db");
    let repo = Repo::open(path.to_str().unwrap()).await.unwrap();
    let announcements = Announcements::new_item(&repo);
    (folder, repo, announcements)
}

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000, 0).unwrap()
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

fn draft(audience: Audience) -> Draft {
    Draft {
        server_id: 1,
        author_id: AUTHOR,
        roles: vec![10],
        audience,
        input: Input {
            title: "t".into(),
            text: "x".into(),
        },
        now: now(),
    }
}

fn two_areas() -> Audience {
    Audience::Areas(vec!["rh".into(), "suporte".into()])
}

async fn dispatch(
    repo: &Announcements,
    fake: &Fake,
    draft: Draft,
) -> Result<Announcement, SendError> {
    send(repo, fake, &areas(), ANNOUNCEMENTS, draft).await
}

/// Um comunicado já enviado às duas áreas, com o histórico do falso zerado.
async fn sent_id(repo: &Announcements, fake: &Fake) -> i64 {
    let id = dispatch(repo, fake, draft(two_areas())).await.unwrap().id;
    fake.take_actions();
    id
}

async fn find(repo: &Announcements, id: i64) -> Announcement {
    repo.find(id).await.unwrap().unwrap()
}

#[tokio::test]
async fn sends_one_card_per_area() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let c = dispatch(&repo, &fake, draft(two_areas())).await.unwrap();
    assert_eq!(c.total, 2);
    assert_eq!(
        fake.take_actions(),
        [Action::Published(100), Action::Published(200)]
    );
    let saved_ids: Vec<Option<i64>> = repo
        .cards(c.id)
        .await
        .unwrap()
        .iter()
        .map(|k| k.message_id)
        .collect();
    assert_eq!(saved_ids, [Some(101), Some(201)]);
}

#[tokio::test]
async fn everyone_goes_only_to_announcements_channel() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    dispatch(&repo, &fake, draft(Audience::Everyone))
        .await
        .unwrap();
    assert_eq!(fake.take_actions(), [Action::Published(ANNOUNCEMENTS)]);
}

#[tokio::test]
async fn outsider_cannot_publish_or_list() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let outsider = Draft {
        roles: vec![99],
        ..draft(Audience::Everyone)
    };
    let error = dispatch(&repo, &fake, outsider).await;
    assert!(matches!(error, Err(SendError::NotInTeam)));
    assert!(fake.take_actions().is_empty());
    let list = list(&repo, &areas(), &[99], 1, AUTHOR, 0).await;
    assert!(matches!(list, Err(SendError::NotInTeam)));
}

#[tokio::test]
async fn nobody_or_no_members_saves_and_publishes_nothing() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::default();
    fake.with_members(&[(AUTHOR, 10)]);
    let empty = dispatch(&repo, &fake, draft(Audience::Everyone)).await;
    assert!(matches!(empty, Err(SendError::NoRecipients)));
    fake.break_member_listing();
    let break_member_listing = dispatch(&repo, &fake, draft(Audience::Everyone)).await;
    assert!(matches!(break_member_listing, Err(SendError::Members)));
    assert!(fake.take_actions().is_empty());
    assert!(repo.find(1).await.unwrap().is_none());
}

#[tokio::test]
async fn second_card_failure_deletes_first_and_record() {
    let (_folder, _, repo) = database().await;
    let fake = Fake {
        broken_channel: Some(200),
        ..Fake::team()
    };
    let error = dispatch(&repo, &fake, draft(two_areas())).await;
    assert!(matches!(error, Err(SendError::Publishing)));
    assert_eq!(
        fake.take_actions(),
        [Action::Published(100), Action::Deleted(100, 101)]
    );
    assert!(repo.find(1).await.unwrap().is_none());
}

#[tokio::test]
async fn read_updates_every_card_once() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    let first = confirm_read(&repo, &fake, 1, id, BIA, now()).await.unwrap();
    assert_eq!(first, Reading::Recorded);
    assert_eq!(
        fake.take_actions(),
        [
            Action::Updated(100, 101, State::Active),
            Action::Updated(200, 201, State::Active)
        ]
    );
    let second = confirm_read(&repo, &fake, 1, id, BIA, now()).await.unwrap();
    assert_eq!(second, Reading::AlreadyRead);
    assert!(fake.take_actions().is_empty());
}

#[tokio::test]
async fn edit_failure_keeps_the_read() {
    let (_folder, _, repo) = database().await;
    let fake = Fake {
        edit_fails: true,
        ..Fake::team()
    };
    let id = sent_id(&repo, &fake).await;
    confirm_read(&repo, &fake, 1, id, BIA, now()).await.unwrap();
    assert_eq!(find(&repo, id).await.read_count, 1);
}

#[tokio::test]
async fn outsider_read_saves_nothing() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    let error = confirm_read(&repo, &fake, 1, id, 99, now()).await;
    assert!(matches!(
        error,
        Err(ActionError::Denied(Denied::NotRecipient))
    ));
    assert_eq!(find(&repo, id).await.read_count, 0);
}

#[tokio::test]
async fn others_cannot_view_nudge_or_cancel() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    let denied = |error: Option<ActionError>| {
        assert!(matches!(
            error,
            Some(ActionError::Denied(Denied::AuthorOrAdminOnly))
        ))
    };
    denied(who_is_missing(&repo, &fake, 1, id, OTHER).await.err());
    denied(nudge(&repo, &fake, 1, id, OTHER, now()).await.err());
    denied(cancel(&repo, &fake, 1, id, OTHER, now()).await.err());
    let c = find(&repo, id).await;
    assert_eq!((c.state, c.nudged_at), (State::Active, None));
    assert!(fake.take_actions().is_empty());
}

#[tokio::test]
async fn other_server_is_missing() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    let reading = confirm_read(&repo, &fake, 2, id, BIA, now()).await;
    assert!(matches!(reading, Err(ActionError::Missing)));
    let cancellation = cancel(&repo, &fake, 2, id, OWNER, now()).await;
    assert!(matches!(cancellation, Err(ActionError::Missing)));
    assert_eq!(find(&repo, id).await.state, State::Active);
}

#[tokio::test]
async fn who_left_is_dropped() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    fake.with_members(&[(AUTHOR, 10), (BIA, 10)]);
    let (c, missing) = who_is_missing(&repo, &fake, 1, id, OWNER).await.unwrap();
    assert_eq!((missing, c.total), (vec![BIA], 1));
    assert_eq!(fake.take_actions().len(), 2, "a contagem nos cartões muda");
}

#[tokio::test]
async fn empty_or_failed_member_listing_drops_nobody() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    fake.with_members(&[]);
    let (_, missing) = who_is_missing(&repo, &fake, 1, id, OWNER).await.unwrap();
    assert_eq!(missing, [BIA, CAIO]);
    fake.break_member_listing();
    let (c, missing) = who_is_missing(&repo, &fake, 1, id, OWNER).await.unwrap();
    assert_eq!((missing, c.total), (vec![BIA, CAIO], 2));
}

#[tokio::test]
async fn member_listing_failure_on_nudge_sends_and_spends_nothing() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    fake.break_member_listing();
    let error = nudge(&repo, &fake, 1, id, OWNER, now()).await;
    assert!(matches!(error, Err(ActionError::Members)));
    assert!(fake.take_actions().is_empty());
    assert_eq!(find(&repo, id).await.nudged_at, None);
}

#[tokio::test]
async fn nudge_reaches_only_missing_and_counts_blocked() {
    let (_folder, _, repo) = database().await;
    let fake = Fake {
        dm_blocked: Some(BIA),
        ..Fake::team()
    };
    let id = sent_id(&repo, &fake).await;
    let outcome = nudge(&repo, &fake, 1, id, OWNER, now()).await.unwrap();
    assert_eq!(
        outcome,
        Nudge {
            notified: 1,
            blocked: vec![BIA],
            without_card: 0,
        }
    );
    assert_eq!(fake.take_actions(), [Action::Nudged(CAIO, 200, 201)]);

    let early = now() + TimeDelta::hours(1);
    let error = nudge(&repo, &fake, 1, id, OWNER, early).await;
    assert!(matches!(
        error,
        Err(ActionError::Denied(Denied::NudgeLater(_)))
    ));
    assert!(fake.take_actions().is_empty());
}

#[tokio::test]
async fn nudge_with_nobody_missing_is_not_spent() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    for person in [BIA, CAIO] {
        confirm_read(&repo, &fake, 1, id, person, now())
            .await
            .unwrap();
    }
    let outcome = nudge(&repo, &fake, 1, id, OWNER, now()).await.unwrap();
    assert_eq!(outcome, Nudge::default());
    assert_eq!(find(&repo, id).await.nudged_at, None);
}

#[tokio::test]
async fn cancel_and_late_click_update_cards() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    let updated_cards = [
        Action::Updated(100, 101, State::Cancelled),
        Action::Updated(200, 201, State::Cancelled),
    ];
    cancel(&repo, &fake, 1, id, OWNER, now()).await.unwrap();
    assert_eq!(fake.take_actions(), updated_cards);
    let error = confirm_read(&repo, &fake, 1, id, BIA, now()).await;
    assert!(matches!(error, Err(ActionError::Denied(Denied::Cancelled))));
    assert_eq!(fake.take_actions(), updated_cards);
}

#[tokio::test]
async fn republishes_missing_card() {
    let (_folder, _, repo) = database().await;
    // Como uma queda antes de publicar: gravado, sem nenhum cartão.
    let new_item = sakura_nene::announcement::repo::NewAnnouncement {
        server_id: 1,
        audience: two_areas(),
        author_id: AUTHOR,
        input: Input {
            title: "t".into(),
            text: "x".into(),
        },
        channels: vec![100, 200],
        recipients: vec![sakura_nene::announcement::domain::Recipient {
            user_id: BIA,
            channel_id: 100,
        }],
        created_at: now(),
    };
    let id = repo.insert(&new_item).await.unwrap().unwrap().id;
    let broken = Fake {
        broken_channel: Some(200),
        ..Fake::default()
    };
    let after = now() + TimeDelta::seconds(1);
    let mut published = HashMap::new();
    republish_pending(&repo, &broken, after, &mut published)
        .await
        .unwrap();
    assert_eq!(broken.take_actions(), [Action::Published(100)]);
    assert!(repo.find(id).await.unwrap().is_some());

    let fake = Fake::default();
    republish_pending(&repo, &fake, after, &mut published)
        .await
        .unwrap();
    assert_eq!(fake.take_actions(), [Action::Published(200)]);
}

#[tokio::test]
async fn simultaneous_read_does_not_leave_old_count() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    *fake.read_during_edit.lock().unwrap() = Some((repo.clone(), id, CAIO));
    confirm_read(&repo, &fake, 1, id, BIA, now()).await.unwrap();
    assert_eq!(fake.counts.lock().unwrap().last(), Some(&2));
}

#[tokio::test]
async fn loser_of_nudge_race_sends_nothing() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let id = sent_id(&repo, &fake).await;
    *fake.nudge_during_listing.lock().unwrap() = Some((repo.clone(), id));
    let error = nudge(&repo, &fake, 1, id, OWNER, now()).await;
    assert!(matches!(
        error,
        Err(ActionError::Denied(Denied::NudgeLater(_)))
    ));
    assert!(fake.take_actions().is_empty());
}

#[tokio::test]
async fn no_saved_card_does_not_spend_the_nudge() {
    let (_folder, _, repo) = database().await;
    let fake = Fake::team();
    let new_item = sakura_nene::announcement::repo::NewAnnouncement {
        server_id: 1,
        audience: two_areas(),
        author_id: AUTHOR,
        input: Input {
            title: "t".into(),
            text: "x".into(),
        },
        channels: vec![100],
        recipients: vec![sakura_nene::announcement::domain::Recipient {
            user_id: BIA,
            channel_id: 100,
        }],
        created_at: now(),
    };
    let id = repo.insert(&new_item).await.unwrap().unwrap().id;
    let outcome = nudge(&repo, &fake, 1, id, OWNER, now()).await.unwrap();
    assert_eq!((outcome.notified, outcome.without_card), (0, 1));
    assert!(fake.take_actions().is_empty());
    assert_eq!(find(&repo, id).await.nudged_at, None);
}
