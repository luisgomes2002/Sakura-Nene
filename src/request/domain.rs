//! Regras do pedido: estados, permissões e quem é avisado. Não conhece o Discord.

use chrono::NaiveDate;

use crate::config::Area;

/// Pedidos não encerrados que uma pessoa pode ter ao mesmo tempo.
pub const OPEN_LIMIT: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Open,
    InProgress,
    Done,
    Declined,
    Cancelled,
}

impl State {
    pub fn closed(self) -> bool {
        matches!(self, State::Done | State::Declined | State::Cancelled)
    }

    /// Valor gravado no banco.
    pub fn code(self) -> &'static str {
        match self {
            State::Open => "aberto",
            State::InProgress => "andamento",
            State::Done => "feito",
            State::Declined => "recusado",
            State::Cancelled => "cancelado",
        }
    }

    pub fn from_code(code: &str) -> Option<State> {
        [
            State::Open,
            State::InProgress,
            State::Done,
            State::Declined,
            State::Cancelled,
        ]
        .into_iter()
        .find(|state| state.code() == code)
    }

    /// Texto mostrado às pessoas.
    pub fn label(self) -> &'static str {
        match self {
            State::Open => "Aberto",
            State::InProgress => "Em andamento",
            State::Done => "Feito",
            State::Declined => "Recusado",
            State::Cancelled => "Cancelado",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Claim,
    Decline { reason: String },
    Done,
    Release,
    Cancel,
}

#[derive(Clone, Copy, Debug)]
pub struct Actor {
    pub id: i64,
    pub in_area: bool,
    pub admin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: i64,
    pub server_id: i64,
    pub area: String,
    pub title: String,
    pub description: String,
    pub deadline: Option<NaiveDate>,
    pub state: State,
    pub requester_id: i64,
    pub assignee_id: Option<i64>,
    pub decline_reason: Option<String>,
    pub channel_id: i64,
    pub message_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub from: State,
    pub to: State,
    pub assignee_before: Option<i64>,
    pub assignee_after: Option<i64>,
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    StateChanged(State),
    AreaOnly,
    AssigneeOnly,
    AssigneeOrAdminOnly,
    RequesterOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Confirmation,
    Claimed,
    Released,
    Done,
    Declined,
    CancelledWithAssignee,
}

/// Decide o que uma ação faz. O estado é conferido antes da permissão.
pub fn decide(request: &Request, action: &Action, actor: &Actor) -> Result<Change, Denied> {
    use State::{InProgress, Open};

    let assignee = request.assignee_id;
    let is_assignee = assignee == Some(actor.id);

    let (to, assignee_after) = match (request.state, action) {
        (Open, Action::Claim) => {
            require(actor.in_area, Denied::AreaOnly)?;
            (InProgress, Some(actor.id))
        }
        (Open, Action::Decline { .. }) => {
            require(actor.in_area, Denied::AreaOnly)?;
            (State::Declined, None)
        }
        (InProgress, Action::Done) => {
            require(is_assignee, Denied::AssigneeOnly)?;
            (State::Done, assignee)
        }
        (InProgress, Action::Release) => {
            require(is_assignee || actor.admin, Denied::AssigneeOrAdminOnly)?;
            (Open, None)
        }
        (Open | InProgress, Action::Cancel) => {
            require(actor.id == request.requester_id, Denied::RequesterOnly)?;
            (State::Cancelled, assignee)
        }
        (state, _) => return Err(Denied::StateChanged(state)),
    };

    let reason = match action {
        Action::Decline { reason } => Some(reason.clone()),
        _ => None,
    };
    Ok(Change {
        from: request.state,
        to,
        assignee_before: assignee,
        assignee_after,
        reason,
    })
}

fn require(permitted: bool, denied: Denied) -> Result<(), Denied> {
    if permitted {
        Ok(())
    } else {
        Err(denied)
    }
}

/// Quem recebe mensagem direta por causa de uma mudança.
pub fn notices(request: &Request, change: &Change) -> Vec<(i64, Notice)> {
    let to_requester = |notice| vec![(request.requester_id, notice)];
    match change.to {
        State::InProgress => to_requester(Notice::Claimed),
        State::Open => to_requester(Notice::Released),
        State::Done => to_requester(Notice::Done),
        State::Declined => to_requester(Notice::Declined),
        State::Cancelled => change
            .assignee_before
            .map(|id| (id, Notice::CancelledWithAssignee))
            .into_iter()
            .collect(),
    }
}

pub fn is_team_member(roles: &[i64], areas: &[Area]) -> bool {
    areas.iter().any(|area| roles.contains(&area.role_id))
}

/// `cargo_da_area` é `None` quando a área saiu da configuração.
pub fn actor(id: i64, roles: &[i64], admin: bool, area_role: Option<i64>) -> Actor {
    Actor {
        id,
        in_area: area_role.is_some_and(|role| roles.contains(&role)),
        admin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUESTER: i64 = 1;
    const ASSIGNEE: i64 = 2;
    const OTHER: i64 = 3;

    fn request(state: State) -> Request {
        let assignee_id = (state == State::InProgress).then_some(ASSIGNEE);
        Request {
            id: 7,
            server_id: 100,
            area: "rh".into(),
            title: "t".into(),
            description: "d".into(),
            deadline: None,
            state,
            requester_id: REQUESTER,
            assignee_id,
            decline_reason: None,
            channel_id: 200,
            message_id: Some(300),
        }
    }

    fn person(id: i64, in_area: bool, admin: bool) -> Actor {
        Actor { id, in_area, admin }
    }

    fn decline() -> Action {
        Action::Decline { reason: "m".into() }
    }

    fn all_actions() -> [Action; 5] {
        [
            Action::Claim,
            decline(),
            Action::Done,
            Action::Release,
            Action::Cancel,
        ]
    }

    #[test]
    fn every_row_of_the_state_table() {
        use State::*;
        let from_area = person(ASSIGNEE, true, false);
        let requester = person(REQUESTER, false, false);
        let rows = [
            (Open, Action::Claim, from_area, InProgress, Some(ASSIGNEE)),
            (Open, decline(), from_area, Declined, None),
            (InProgress, Action::Done, from_area, Done, Some(ASSIGNEE)),
            (InProgress, Action::Release, from_area, Open, None),
            (Open, Action::Cancel, requester, Cancelled, None),
            (
                InProgress,
                Action::Cancel,
                requester,
                Cancelled,
                Some(ASSIGNEE),
            ),
        ];
        for (from, action, who, to, assignee) in rows {
            let change = decide(&request(from), &action, &who).unwrap();
            assert_eq!((change.from, change.to), (from, to), "{action:?}");
            assert_eq!(change.assignee_after, assignee, "{action:?}");
        }
        let change = decide(&request(Open), &decline(), &from_area).unwrap();
        assert_eq!(change.reason.as_deref(), Some("m"));
    }

    #[test]
    fn final_state_takes_no_action() {
        let everything = person(REQUESTER, true, true);
        for state in [State::Done, State::Declined, State::Cancelled] {
            for action in all_actions() {
                assert_eq!(
                    decide(&request(state), &action, &everything),
                    Err(Denied::StateChanged(state))
                );
            }
        }
    }

    #[test]
    fn claim_and_decline_only_from_area() {
        let outside = person(OTHER, false, true);
        for action in [Action::Claim, decline()] {
            assert_eq!(
                decide(&request(State::Open), &action, &outside),
                Err(Denied::AreaOnly)
            );
        }
    }

    #[test]
    fn only_assignee_finishes_not_even_admin() {
        let admin = person(OTHER, true, true);
        assert_eq!(
            decide(&request(State::InProgress), &Action::Done, &admin),
            Err(Denied::AssigneeOnly)
        );
    }

    #[test]
    fn assignee_or_admin_releases() {
        let in_progress = request(State::InProgress);
        let colleague = person(OTHER, true, false);
        assert_eq!(
            decide(&in_progress, &Action::Release, &colleague),
            Err(Denied::AssigneeOrAdminOnly)
        );
        let admin = person(OTHER, false, true);
        assert!(decide(&in_progress, &Action::Release, &admin).is_ok());
    }

    #[test]
    fn only_requester_cancels_not_even_admin() {
        let admin = person(OTHER, true, true);
        assert_eq!(
            decide(&request(State::Open), &Action::Cancel, &admin),
            Err(Denied::RequesterOnly)
        );
    }

    #[test]
    fn notices_per_change() {
        let from_area = person(ASSIGNEE, true, false);
        let requester = person(REQUESTER, false, false);
        let cases = [
            (
                State::Open,
                Action::Claim,
                from_area,
                vec![(REQUESTER, Notice::Claimed)],
            ),
            (
                State::Open,
                decline(),
                from_area,
                vec![(REQUESTER, Notice::Declined)],
            ),
            (
                State::InProgress,
                Action::Done,
                from_area,
                vec![(REQUESTER, Notice::Done)],
            ),
            (
                State::InProgress,
                Action::Release,
                from_area,
                vec![(REQUESTER, Notice::Released)],
            ),
            (
                State::InProgress,
                Action::Cancel,
                requester,
                vec![(ASSIGNEE, Notice::CancelledWithAssignee)],
            ),
            (State::Open, Action::Cancel, requester, vec![]),
        ];
        for (state, action, who, expected) in cases {
            let before = request(state);
            let change = decide(&before, &action, &who).unwrap();
            assert_eq!(notices(&before, &change), expected, "{action:?}");
        }
    }

    fn area(role_id: i64) -> Area {
        Area {
            key: format!("a{role_id}"),
            name: "A".into(),
            role_id,
            channel_id: 1,
        }
    }

    #[test]
    fn no_area_role_is_not_team() {
        let areas = [area(10), area(20)];
        assert!(!is_team_member(&[], &areas));
        assert!(!is_team_member(&[99], &areas));
        assert!(is_team_member(&[99, 20], &areas));
    }

    #[test]
    fn other_area_role_is_not_in_area() {
        assert!(!actor(OTHER, &[20], false, Some(10)).in_area);
        assert!(actor(OTHER, &[20, 10], false, Some(10)).in_area);
        assert!(actor(OTHER, &[], true, Some(10)).admin);
    }

    #[test]
    fn removed_area_has_no_one() {
        assert!(!actor(OTHER, &[10, 20], false, None).in_area);
    }
}
