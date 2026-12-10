//! `custom_id` de botões e formulários. É o que permite um clique funcionar depois de reiniciar.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Peguei(i64),
    Recusar(i64),
    Feito(i64),
    Soltar(i64),
    Cancelar(i64),
    CancelarNaLista { id: i64, pagina: u32 },
    Pagina(u32),
    FormNovo(String),
    FormRecusar(i64),
}

impl Id {
    pub fn texto(&self) -> String {
        match self {
            Id::Peguei(id) => format!("pedido:peguei:{id}"),
            Id::Recusar(id) => format!("pedido:recusar:{id}"),
            Id::Feito(id) => format!("pedido:feito:{id}"),
            Id::Soltar(id) => format!("pedido:soltar:{id}"),
            Id::Cancelar(id) => format!("pedido:cancelar:{id}"),
            Id::CancelarNaLista { id, pagina } => format!("pedido:cancelar-lista:{id}:{pagina}"),
            Id::Pagina(pagina) => format!("pedido:pagina:{pagina}"),
            Id::FormNovo(area) => format!("pedido:form-novo:{area}"),
            Id::FormRecusar(id) => format!("pedido:form-recusar:{id}"),
        }
    }

    pub fn ler(texto: &str) -> Option<Id> {
        let partes: Vec<&str> = texto.split(':').collect();
        let id = match partes.as_slice() {
            ["pedido", "peguei", id] => Id::Peguei(id.parse().ok()?),
            ["pedido", "recusar", id] => Id::Recusar(id.parse().ok()?),
            ["pedido", "feito", id] => Id::Feito(id.parse().ok()?),
            ["pedido", "soltar", id] => Id::Soltar(id.parse().ok()?),
            ["pedido", "cancelar", id] => Id::Cancelar(id.parse().ok()?),
            ["pedido", "cancelar-lista", id, pagina] => Id::CancelarNaLista {
                id: id.parse().ok()?,
                pagina: pagina.parse().ok()?,
            },
            ["pedido", "pagina", pagina] => Id::Pagina(pagina.parse().ok()?),
            ["pedido", "form-novo", area] => Id::FormNovo((*area).to_owned()),
            ["pedido", "form-recusar", id] => Id::FormRecusar(id.parse().ok()?),
            _ => return None,
        };
        Some(id)
    }
}
