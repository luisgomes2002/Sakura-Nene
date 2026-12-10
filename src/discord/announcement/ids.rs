//! `custom_id` do menu, dos botões e do formulário dos comunicados.

pub const PREFIX: &str = "comunicado:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Audience,
    Form(String),
    Read(i64),
    /// Abre a lista de quem falta numa resposta nova.
    ShowMissing(i64),
    /// Troca a página na própria resposta.
    MissingPage {
        id: i64,
        page: u32,
    },
    Nudge(i64),
    Cancel(i64),
    List(u32),
}

impl Id {
    pub fn text(&self) -> String {
        match self {
            Id::Audience => format!("{PREFIX}destino"),
            Id::Form(audience) => format!("{PREFIX}form:{audience}"),
            Id::Read(id) => format!("{PREFIX}li:{id}"),
            Id::ShowMissing(id) => format!("{PREFIX}ver:{id}"),
            Id::MissingPage { id, page } => format!("{PREFIX}faltam:{id}:{page}"),
            Id::Nudge(id) => format!("{PREFIX}cobrar:{id}"),
            Id::Cancel(id) => format!("{PREFIX}cancelar:{id}"),
            Id::List(page) => format!("{PREFIX}lista:{page}"),
        }
    }

    pub fn parse(text: &str) -> Option<Id> {
        let parts: Vec<&str> = text.strip_prefix(PREFIX)?.split(':').collect();
        let id = match parts.as_slice() {
            ["destino"] => Id::Audience,
            ["form", audience] => Id::Form((*audience).to_owned()),
            ["li", id] => Id::Read(id.parse().ok()?),
            ["ver", id] => Id::ShowMissing(id.parse().ok()?),
            ["faltam", id, page] => Id::MissingPage {
                id: id.parse().ok()?,
                page: page.parse().ok()?,
            },
            ["cobrar", id] => Id::Nudge(id.parse().ok()?),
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
            Id::Read(i64::MAX),
            Id::ShowMissing(i64::MAX),
            Id::MissingPage {
                id: i64::MAX,
                page: u32::MAX,
            },
            Id::Nudge(i64::MAX),
            Id::Cancel(i64::MAX),
            Id::List(u32::MAX),
        ];
        for id in ids {
            let text = id.text();
            assert!(text.len() <= 100, "{text}");
            assert!(text.starts_with(PREFIX), "{text}");
            assert_eq!(Id::parse(&text), Some(id));
        }
        for invalid in ["pedido:feito:1", "comunicado:li:x", "comunicado:outro"] {
            assert_eq!(Id::parse(invalid), None);
        }
    }
}
