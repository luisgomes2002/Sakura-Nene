//! Para quem vai algo enviado à equipe: usado por comunicados e reuniões.

use std::collections::HashSet;

use crate::config::Area;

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
