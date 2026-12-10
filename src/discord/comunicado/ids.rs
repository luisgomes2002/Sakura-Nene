//! `custom_id` do menu, dos botões e do formulário dos comunicados.

pub const PREFIXO: &str = "comunicado:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Destino,
    Form(String),
    Li(i64),
    /// Abre a lista de quem falta numa resposta nova.
    VerFaltam(i64),
    /// Troca a página na própria resposta.
    PaginaFaltam {
        id: i64,
        pagina: u32,
    },
    Cobrar(i64),
    Cancelar(i64),
    Lista(u32),
}

impl Id {
    pub fn texto(&self) -> String {
        match self {
            Id::Destino => format!("{PREFIXO}destino"),
            Id::Form(destino) => format!("{PREFIXO}form:{destino}"),
            Id::Li(id) => format!("{PREFIXO}li:{id}"),
            Id::VerFaltam(id) => format!("{PREFIXO}ver:{id}"),
            Id::PaginaFaltam { id, pagina } => format!("{PREFIXO}faltam:{id}:{pagina}"),
            Id::Cobrar(id) => format!("{PREFIXO}cobrar:{id}"),
            Id::Cancelar(id) => format!("{PREFIXO}cancelar:{id}"),
            Id::Lista(pagina) => format!("{PREFIXO}lista:{pagina}"),
        }
    }

    pub fn ler(texto: &str) -> Option<Id> {
        let partes: Vec<&str> = texto.strip_prefix(PREFIXO)?.split(':').collect();
        let id = match partes.as_slice() {
            ["destino"] => Id::Destino,
            ["form", destino] => Id::Form((*destino).to_owned()),
            ["li", id] => Id::Li(id.parse().ok()?),
            ["ver", id] => Id::VerFaltam(id.parse().ok()?),
            ["faltam", id, pagina] => Id::PaginaFaltam {
                id: id.parse().ok()?,
                pagina: pagina.parse().ok()?,
            },
            ["cobrar", id] => Id::Cobrar(id.parse().ok()?),
            ["cancelar", id] => Id::Cancelar(id.parse().ok()?),
            ["lista", pagina] => Id::Lista(pagina.parse().ok()?),
            _ => return None,
        };
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_vao_e_voltam_e_cabem_em_100() {
        let ids = [
            Id::Destino,
            Id::Form("*".into()),
            Id::Form("a".repeat(84)),
            Id::Li(i64::MAX),
            Id::VerFaltam(i64::MAX),
            Id::PaginaFaltam {
                id: i64::MAX,
                pagina: u32::MAX,
            },
            Id::Cobrar(i64::MAX),
            Id::Cancelar(i64::MAX),
            Id::Lista(u32::MAX),
        ];
        for id in ids {
            let texto = id.texto();
            assert!(texto.len() <= 100, "{texto}");
            assert!(texto.starts_with(PREFIXO), "{texto}");
            assert_eq!(Id::ler(&texto), Some(id));
        }
        for invalido in ["pedido:feito:1", "comunicado:li:x", "comunicado:outro"] {
            assert_eq!(Id::ler(invalido), None);
        }
    }
}
