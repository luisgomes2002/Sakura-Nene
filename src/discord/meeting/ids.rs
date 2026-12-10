//! `custom_id` do menu, dos botões e do formulário das reuniões.

pub const PREFIX: &str = "reuniao:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Audience,
    Form(String),
    Going(i64),
    NotGoing(i64),
    Cancel(i64),
    List(u32),
}

impl Id {
    pub fn text(&self) -> String {
        match self {
            Id::Audience => format!("{PREFIX}destino"),
            Id::Form(audience) => format!("{PREFIX}form:{audience}"),
            Id::Going(id) => format!("{PREFIX}vou:{id}"),
            Id::NotGoing(id) => format!("{PREFIX}nao:{id}"),
            Id::Cancel(id) => format!("{PREFIX}cancelar:{id}"),
            Id::List(page) => format!("{PREFIX}lista:{page}"),
        }
    }

    pub fn parse(text: &str) -> Option<Id> {
        let parts: Vec<&str> = text.strip_prefix(PREFIX)?.split(':').collect();
        let id = match parts.as_slice() {
            ["destino"] => Id::Audience,
            ["form", audience] => Id::Form((*audience).to_owned()),
            ["vou", id] => Id::Going(id.parse().ok()?),
            ["nao", id] => Id::NotGoing(id.parse().ok()?),
            ["cancelar", id] => Id::Cancel(id.parse().ok()?),
            ["lista", page] => Id::List(page.parse().ok()?),
            _ => return None,
        };
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_fit_in_100() {
        let ids = [
            Id::Audience,
            Id::Form("*".into()),
            Id::Form("a".repeat(84)),
            Id::Going(i64::MAX),
            Id::NotGoing(i64::MAX),
            Id::Cancel(i64::MAX),
            Id::List(u32::MAX),
        ];
        for id in ids {
            let text = id.text();
            assert!(text.len() <= 100, "{text}");
            assert!(text.starts_with(PREFIX), "{text}");
            assert_eq!(Id::parse(&text), Some(id));
        }
        for invalid in ["comunicado:li:1", "reuniao:vou:x", "reuniao:outro"] {
            assert_eq!(Id::parse(invalid), None);
        }
    }
}
