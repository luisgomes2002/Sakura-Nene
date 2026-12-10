//! Regras dos comunicados: quem recebe e quem pode fazer o quê.

use std::collections::HashSet;

use chrono::{DateTime, TimeDelta, Utc};

use crate::config::Area;

pub const DAILY_LIMIT: i64 = 5;
/// Em segundos.
pub const NUDGE_INTERVAL: i64 = 24 * 60 * 60;
/// Valor que representa "Todos". Não é uma chave de área válida.
pub const EVERYONE: &str = "*";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audience {
    Everyone,
    Areas(Vec<String>),
}

impl Audience {
    /// `None` quando a escolha é vazia ou tem uma área que não existe.
    pub fn from_choice(values: &[String], areas: &[Area]) -> Option<Audience> {
        if values.iter().any(|v| v == EVERYONE) {
            return Some(Audience::Everyone);
        }
        let known = values
            .iter()
            .all(|v| areas.iter().any(|area| &area.key == v));
        (!values.is_empty() && known).then(|| Audience::Areas(values.to_vec()))
    }

    pub fn code(&self) -> String {
        match self {
            Audience::Everyone => EVERYONE.to_owned(),
            Audience::Areas(keys) => keys.join(","),
        }
    }

    pub fn from_code(code: &str) -> Audience {
        if code == EVERYONE {
            return Audience::Everyone;
        }
        Audience::Areas(code.split(',').map(str::to_owned).collect())
    }

    /// As áreas configuradas que o destino alcança.
    pub fn areas<'a>(&'a self, areas: &'a [Area]) -> impl Iterator<Item = &'a Area> {
        areas.iter().filter(move |area| match self {
            Audience::Everyone => true,
            Audience::Areas(keys) => keys.contains(&area.key),
        })
    }
}

#[derive(Clone, Debug)]
pub struct TeamMember {
    pub id: i64,
    pub bot: bool,
    pub roles: Vec<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recipient {
    pub user_id: i64,
    /// Canal do cartão que a pessoa enxerga.
    pub channel_id: i64,
}

pub fn recipients(
    audience: &Audience,
    members: &[TeamMember],
    areas: &[Area],
    announcements_channel_id: i64,
    author_id: i64,
) -> Vec<Recipient> {
    let mut seen = HashSet::new();
    members
        .iter()
        .filter(|member| !member.bot && member.id != author_id && seen.insert(member.id))
        .filter_map(|member| {
            let area = audience
                .areas(areas)
                .find(|area| member.roles.contains(&area.role_id))?;
            let channel_id = match audience {
                Audience::Everyone => announcements_channel_id,
                Audience::Areas(_) => area.channel_id,
            };
            Some(Recipient {
                user_id: member.id,
                channel_id,
            })
        })
        .collect()
}

/// Onde o cartão é publicado, sem repetir.
pub fn channels(audience: &Audience, areas: &[Area], announcements_channel_id: i64) -> Vec<i64> {
    if *audience == Audience::Everyone {
        return vec![announcements_channel_id];
    }
    let mut seen = HashSet::new();
    audience
        .areas(areas)
        .map(|area| area.channel_id)
        .filter(|channel| seen.insert(*channel))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Cancelled,
}

impl State {
    pub fn code(self) -> &'static str {
        match self {
            State::Active => "ativo",
            State::Cancelled => "cancelado",
        }
    }

    pub fn from_code(code: &str) -> Option<State> {
        [State::Active, State::Cancelled]
            .into_iter()
            .find(|state| state.code() == code)
    }
}

#[derive(Clone, Debug)]
pub struct Announcement {
    pub id: i64,
    pub server_id: i64,
    pub audience: Audience,
    pub title: String,
    pub text: String,
    pub author_id: i64,
    pub state: State,
    pub nudged_at: Option<DateTime<Utc>>,
    pub read_count: i64,
    pub total: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Actor {
    pub id: i64,
    pub admin: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    AuthorOrAdminOnly,
    Cancelled,
    NotRecipient,
    NudgeLater(DateTime<Utc>),
}

impl Announcement {
    /// Ver quem falta, mesmo depois de cancelado.
    pub fn can_manage(&self, actor: &Actor) -> Result<(), Denied> {
        if actor.admin || actor.id == self.author_id {
            return Ok(());
        }
        Err(Denied::AuthorOrAdminOnly)
    }

    pub fn can_cancel(&self, actor: &Actor) -> Result<(), Denied> {
        self.can_manage(actor)?;
        self.ensure_active()
    }

    pub fn can_nudge(&self, actor: &Actor, now: DateTime<Utc>) -> Result<(), Denied> {
        self.can_cancel(actor)?;
        let allowed_at = self
            .nudged_at
            .map(|before| before + TimeDelta::seconds(NUDGE_INTERVAL));
        match allowed_at {
            Some(when) if now < when => Err(Denied::NudgeLater(when)),
            _ => Ok(()),
        }
    }

    pub fn can_read(&self, is_recipient: bool) -> Result<(), Denied> {
        self.ensure_active()?;
        if is_recipient {
            return Ok(());
        }
        Err(Denied::NotRecipient)
    }

    fn ensure_active(&self) -> Result<(), Denied> {
        match self.state {
            State::Active => Ok(()),
            State::Cancelled => Err(Denied::Cancelled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(key: &str, role_id: i64, channel_id: i64) -> Area {
        Area {
            key: key.into(),
            name: key.into(),
            role_id,
            channel_id,
        }
    }

    fn areas() -> Vec<Area> {
        vec![area("rh", 10, 100), area("suporte", 20, 200)]
    }

    fn member(id: i64, roles: &[i64]) -> TeamMember {
        TeamMember {
            id,
            bot: false,
            roles: roles.to_vec(),
        }
    }

    fn choice(values: &[&str]) -> Option<Audience> {
        let values: Vec<String> = values.iter().map(|v| (*v).to_owned()).collect();
        Audience::from_choice(&values, &areas())
    }

    fn ids(recipients: &[Recipient]) -> Vec<i64> {
        recipients.iter().map(|d| d.user_id).collect()
    }

    fn announcement() -> Announcement {
        Announcement {
            id: 1,
            server_id: 1,
            audience: Audience::Everyone,
            title: "t".into(),
            text: "x".into(),
            author_id: 7,
            state: State::Active,
            nudged_at: None,
            read_count: 0,
            total: 1,
        }
    }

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

    #[test]
    fn everyone_beats_areas() {
        assert_eq!(choice(&["rh", EVERYONE]), Some(Audience::Everyone));
        assert_eq!(choice(&["rh"]), Some(Audience::Areas(vec!["rh".into()])));
    }

    #[test]
    fn unknown_or_empty_choice_is_none() {
        assert_eq!(choice(&[]), None);
        assert_eq!(choice(&["rh", "x"]), None);
    }

    #[test]
    fn audience_round_trips_through_code() {
        for audience in [Audience::Everyone, choice(&["rh", "suporte"]).unwrap()] {
            assert_eq!(Audience::from_code(&audience.code()), audience);
        }
        assert_eq!(Audience::Everyone.code(), "*");
    }

    #[test]
    fn everyone_is_area_roles_without_bots_or_author() {
        let robot = TeamMember {
            bot: true,
            ..member(2, &[10])
        };
        let members = [member(1, &[10]), robot, member(7, &[10]), member(3, &[99])];
        let list = recipients(&Audience::Everyone, &members, &areas(), 500, 7);
        assert_eq!(
            list,
            [Recipient {
                user_id: 1,
                channel_id: 500
            }]
        );
    }

    #[test]
    fn person_in_two_areas_counts_once() {
        let audience = choice(&["rh", "suporte"]).unwrap();
        let list = recipients(&audience, &[member(1, &[10, 20])], &areas(), 500, 7);
        assert_eq!(ids(&list), [1]);
    }

    #[test]
    fn recipient_channel_is_their_area() {
        let audience = choice(&["suporte"]).unwrap();
        let members = [member(1, &[10]), member(2, &[10, 20])];
        let list = recipients(&audience, &members, &areas(), 500, 7);
        assert_eq!(
            list,
            [Recipient {
                user_id: 2,
                channel_id: 200
            }]
        );
    }

    #[test]
    fn one_channel_per_area_without_repeats() {
        assert_eq!(channels(&Audience::Everyone, &areas(), 500), [500]);
        let same_channel_areas = [area("a", 1, 100), area("b", 2, 100)];
        let audience = Audience::Areas(vec!["a".into(), "b".into()]);
        assert_eq!(channels(&audience, &same_channel_areas, 500), [100]);
    }

    #[test]
    fn only_author_or_admin_manages() {
        let c = announcement();
        assert_eq!(c.can_manage(&AUTHOR), Ok(()));
        assert_eq!(c.can_manage(&ADMIN), Ok(()));
        assert_eq!(c.can_manage(&OTHER), Err(Denied::AuthorOrAdminOnly));
        assert_eq!(c.can_cancel(&OTHER), Err(Denied::AuthorOrAdminOnly));
        assert_eq!(c.can_nudge(&OTHER, now()), Err(Denied::AuthorOrAdminOnly));
    }

    #[test]
    fn cancelled_cannot_cancel_nudge_or_read() {
        let c = Announcement {
            state: State::Cancelled,
            ..announcement()
        };
        assert_eq!(c.can_manage(&AUTHOR), Ok(()));
        assert_eq!(c.can_cancel(&AUTHOR), Err(Denied::Cancelled));
        assert_eq!(c.can_nudge(&AUTHOR, now()), Err(Denied::Cancelled));
        assert_eq!(c.can_read(true), Err(Denied::Cancelled));
    }

    #[test]
    fn nudge_only_after_24h() {
        let c = Announcement {
            nudged_at: Some(now()),
            ..announcement()
        };
        let allowed_at = now() + TimeDelta::hours(24);
        assert_eq!(
            c.can_nudge(&AUTHOR, allowed_at - TimeDelta::seconds(1)),
            Err(Denied::NudgeLater(allowed_at))
        );
        assert_eq!(c.can_nudge(&AUTHOR, allowed_at), Ok(()));
    }

    #[test]
    fn non_recipient_cannot_read() {
        assert_eq!(announcement().can_read(false), Err(Denied::NotRecipient));
        assert_eq!(announcement().can_read(true), Ok(()));
    }
}
