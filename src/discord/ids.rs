//! `custom_id` de botões e formulários. É o que permite um clique funcionar depois de reiniciar.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Claim(i64),
    Decline(i64),
    Done(i64),
    Release(i64),
    Cancel(i64),
    CancelFromList { id: i64, page: u32 },
    Page(u32),
    NewForm(String),
    DeclineForm(i64),
}

impl Id {
    pub fn text(&self) -> String {
        match self {
            Id::Claim(id) => format!("pedido:peguei:{id}"),
            Id::Decline(id) => format!("pedido:recusar:{id}"),
            Id::Done(id) => format!("pedido:feito:{id}"),
            Id::Release(id) => format!("pedido:soltar:{id}"),
            Id::Cancel(id) => format!("pedido:cancelar:{id}"),
            Id::CancelFromList { id, page } => format!("pedido:cancelar-lista:{id}:{page}"),
            Id::Page(page) => format!("pedido:pagina:{page}"),
            Id::NewForm(area) => format!("pedido:form-novo:{area}"),
            Id::DeclineForm(id) => format!("pedido:form-recusar:{id}"),
        }
    }

    pub fn parse(text: &str) -> Option<Id> {
        let parts: Vec<&str> = text.split(':').collect();
        let id = match parts.as_slice() {
            ["pedido", "peguei", id] => Id::Claim(id.parse().ok()?),
            ["pedido", "recusar", id] => Id::Decline(id.parse().ok()?),
            ["pedido", "feito", id] => Id::Done(id.parse().ok()?),
            ["pedido", "soltar", id] => Id::Release(id.parse().ok()?),
            ["pedido", "cancelar", id] => Id::Cancel(id.parse().ok()?),
            ["pedido", "cancelar-lista", id, page] => Id::CancelFromList {
                id: id.parse().ok()?,
                page: page.parse().ok()?,
            },
            ["pedido", "pagina", page] => Id::Page(page.parse().ok()?),
            ["pedido", "form-novo", area] => Id::NewForm((*area).to_owned()),
            ["pedido", "form-recusar", id] => Id::DeclineForm(id.parse().ok()?),
            _ => return None,
        };
        Some(id)
    }
}
