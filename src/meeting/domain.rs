//! Regras das reuniões: quem é convidado e quem pode fazer o quê, e até quando.

use chrono::{DateTime, Utc};

use crate::announcement::domain::Actor;
use crate::audience::{channels, recipients, Audience, Recipient, TeamMember};
use crate::config::Area;

pub const UPCOMING_LIMIT: i64 = 10;
/// Criadas por pessoa nas últimas 24 horas, contando as canceladas.
pub const DAILY_LIMIT: i64 = 5;
/// Em segundos.
pub const REMINDER_LEAD: i64 = 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Scheduled,
    Cancelled,
}

impl State {
    pub fn code(self) -> &'static str {
        match self {
            State::Scheduled => "marcada",
            State::Cancelled => "cancelada",
        }
    }

    pub fn from_code(code: &str) -> Option<State> {
        [State::Scheduled, State::Cancelled]
            .into_iter()
            .find(|state| state.code() == code)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
}

impl Answer {
    pub fn code(self) -> &'static str {
        match self {
            Answer::Yes => "vou",
            Answer::No => "nao",
        }
    }

    pub fn from_code(code: &str) -> Option<Answer> {
        [Answer::Yes, Answer::No]
            .into_iter()
            .find(|answer| answer.code() == code)
    }
}

#[derive(Clone, Debug)]
pub struct Meeting {
    pub id: i64,
    pub server_id: i64,
    pub audience: Audience,
    pub title: String,
    pub location: Option<String>,
    pub starts_at: DateTime<Utc>,
    pub author_id: i64,
    pub state: State,
    pub going: Vec<i64>,
    pub not_going: i64,
    pub unanswered: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    AuthorOrAdminOnly,
    Cancelled,
    Started,
    NotInvited,
}

impl Meeting {
    /// Ainda aceita respostas e cancelamento.
    pub fn is_open(&self, now: DateTime<Utc>) -> Result<(), Denied> {
        if self.state == State::Cancelled {
            return Err(Denied::Cancelled);
        }
        if now >= self.starts_at {
            return Err(Denied::Started);
        }
        Ok(())
    }

    pub fn can_answer(&self, is_guest: bool, now: DateTime<Utc>) -> Result<(), Denied> {
        self.is_open(now)?;
        if is_guest {
            return Ok(());
        }
        Err(Denied::NotInvited)
    }

    pub fn can_cancel(&self, actor: &Actor, now: DateTime<Utc>) -> Result<(), Denied> {
        self.is_open(now)?;
        if actor.admin || actor.id == self.author_id {
            return Ok(());
        }
        Err(Denied::AuthorOrAdminOnly)
    }
}

/// Quem recebeu o convite, com quem marcou incluído. Vazio se não há mais ninguém.
pub fn guests(
    audience: &Audience,
    members: &[TeamMember],
    areas: &[Area],
    announcements_channel_id: i64,
    author_id: i64,
) -> Vec<Recipient> {
    let mut list = recipients(
        audience,
        members,
        areas,
        announcements_channel_id,
        author_id,
    );
    if list.is_empty() {
        return list;
    }
    // O canal da área de quem marcou, se ela estiver no destino; senão, o primeiro.
    let own = members
        .iter()
        .find(|member| member.id == author_id)
        .and_then(|member| {
            audience
                .areas(areas)
                .find(|area| member.roles.contains(&area.role_id))
        })
        .filter(|_| *audience != Audience::Everyone)
        .map(|area| area.channel_id);
    let first = channels(audience, areas, announcements_channel_id)
        .first()
        .copied();
    if let Some(channel_id) = own.or(first) {
        list.push(Recipient {
            user_id: author_id,
            channel_id,
        });
    }
    list
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    const AUTHOR: Actor = Actor {
        id: 7,
        admin: false,
    };
    const ADMIN: Actor = Actor { id: 8, admin: true };
    const OTHER: Actor = Actor {
        id: 9,
        admin: false,
    };

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn meeting() -> Meeting {
        Meeting {
            id: 1,
            server_id: 1,
            audience: Audience::Everyone,
            title: "t".into(),
            location: None,
            starts_at: now() + TimeDelta::hours(2),
            author_id: 7,
            state: State::Scheduled,
            going: vec![7],
            not_going: 0,
            unanswered: 1,
        }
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

    fn member(id: i64, role: i64) -> TeamMember {
        TeamMember {
            id,
            bot: false,
            roles: vec![role],
        }
    }

    fn guest(user_id: i64, channel_id: i64) -> Recipient {
        Recipient {
            user_id,
            channel_id,
        }
    }

    #[test]
    fn author_is_a_guest() {
        let members = [member(7, 10), member(2, 10)];
        let list = guests(&Audience::Everyone, &members, &areas(), 500, 7);
        assert_eq!(list, [guest(2, 500), guest(7, 500)]);
        let hr = Audience::Areas(vec!["rh".into(), "suporte".into()]);
        let members = [member(7, 20), member(2, 10)];
        let list = guests(&hr, &members, &areas(), 500, 7);
        assert_eq!(list, [guest(2, 100), guest(7, 200)]);
    }

    #[test]
    fn author_outside_audience_uses_first_channel() {
        let support = Audience::Areas(vec!["suporte".into()]);
        let members = [member(7, 10), member(2, 20)];
        let list = guests(&support, &members, &areas(), 500, 7);
        assert_eq!(list, [guest(2, 200), guest(7, 200)]);
    }

    #[test]
    fn only_author_means_no_guests() {
        let members = [member(7, 10)];
        assert!(guests(&Audience::Everyone, &members, &areas(), 500, 7).is_empty());
    }

    #[test]
    fn non_guest_cannot_answer() {
        assert_eq!(meeting().can_answer(false, now()), Err(Denied::NotInvited));
        assert_eq!(meeting().can_answer(true, now()), Ok(()));
    }

    #[test]
    fn started_or_cancelled_takes_no_answer_or_cancel() {
        let start = meeting().starts_at;
        assert_eq!(meeting().is_open(start - TimeDelta::seconds(1)), Ok(()));
        assert_eq!(meeting().can_answer(true, start), Err(Denied::Started));
        assert_eq!(meeting().can_cancel(&AUTHOR, start), Err(Denied::Started));
        let cancelled = Meeting {
            state: State::Cancelled,
            ..meeting()
        };
        assert_eq!(cancelled.can_answer(true, now()), Err(Denied::Cancelled));
        assert_eq!(cancelled.can_cancel(&AUTHOR, start), Err(Denied::Cancelled));
        // Encerrada, qualquer clique diz isso, para o cartão ser atualizado.
        assert_eq!(cancelled.can_cancel(&OTHER, now()), Err(Denied::Cancelled));
        assert_eq!(meeting().can_cancel(&OTHER, start), Err(Denied::Started));
    }

    #[test]
    fn only_author_or_admin_cancels() {
        assert_eq!(meeting().can_cancel(&AUTHOR, now()), Ok(()));
        assert_eq!(meeting().can_cancel(&ADMIN, now()), Ok(()));
        assert_eq!(
            meeting().can_cancel(&OTHER, now()),
            Err(Denied::AuthorOrAdminOnly)
        );
    }
}
