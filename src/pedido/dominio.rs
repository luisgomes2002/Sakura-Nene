//! Regras do pedido: estados, permissões e quem é avisado. Não conhece o Discord.

use chrono::NaiveDate;

use crate::config::Area;

/// Pedidos não encerrados que uma pessoa pode ter ao mesmo tempo.
pub const LIMITE_ABERTOS: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    Aberto,
    EmAndamento,
    Feito,
    Recusado,
    Cancelado,
}

impl Estado {
    pub fn encerrado(self) -> bool {
        matches!(self, Estado::Feito | Estado::Recusado | Estado::Cancelado)
    }

    /// Valor gravado no banco.
    pub fn codigo(self) -> &'static str {
        match self {
            Estado::Aberto => "aberto",
            Estado::EmAndamento => "andamento",
            Estado::Feito => "feito",
            Estado::Recusado => "recusado",
            Estado::Cancelado => "cancelado",
        }
    }

    pub fn de_codigo(codigo: &str) -> Option<Estado> {
        [
            Estado::Aberto,
            Estado::EmAndamento,
            Estado::Feito,
            Estado::Recusado,
            Estado::Cancelado,
        ]
        .into_iter()
        .find(|estado| estado.codigo() == codigo)
    }

    /// Texto mostrado às pessoas.
    pub fn rotulo(self) -> &'static str {
        match self {
            Estado::Aberto => "Aberto",
            Estado::EmAndamento => "Em andamento",
            Estado::Feito => "Feito",
            Estado::Recusado => "Recusado",
            Estado::Cancelado => "Cancelado",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Acao {
    Peguei,
    Recusar { motivo: String },
    Feito,
    Soltar,
    Cancelar,
}

#[derive(Clone, Copy, Debug)]
pub struct Ator {
    pub id: i64,
    pub na_area: bool,
    pub admin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pedido {
    pub id: i64,
    pub servidor_id: i64,
    pub area: String,
    pub titulo: String,
    pub descricao: String,
    pub prazo: Option<NaiveDate>,
    pub estado: Estado,
    pub solicitante_id: i64,
    pub responsavel_id: Option<i64>,
    pub motivo_recusa: Option<String>,
    pub canal_id: i64,
    pub mensagem_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mudanca {
    pub de: Estado,
    pub para: Estado,
    pub responsavel_antes: Option<i64>,
    pub responsavel_depois: Option<i64>,
    pub motivo: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Negado {
    EstadoMudou(Estado),
    SoArea,
    SoResponsavel,
    SoResponsavelOuAdmin,
    SoSolicitante,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aviso {
    Confirmacao,
    Pego,
    Solto,
    Feito,
    Recusado,
    CanceladoComResponsavel,
}

/// Decide o que uma ação faz. O estado é conferido antes da permissão.
pub fn decidir(pedido: &Pedido, acao: &Acao, ator: &Ator) -> Result<Mudanca, Negado> {
    use Estado::{Aberto, EmAndamento};

    let responsavel = pedido.responsavel_id;
    let e_responsavel = responsavel == Some(ator.id);

    let (para, responsavel_depois) = match (pedido.estado, acao) {
        (Aberto, Acao::Peguei) => {
            exigir(ator.na_area, Negado::SoArea)?;
            (EmAndamento, Some(ator.id))
        }
        (Aberto, Acao::Recusar { .. }) => {
            exigir(ator.na_area, Negado::SoArea)?;
            (Estado::Recusado, None)
        }
        (EmAndamento, Acao::Feito) => {
            exigir(e_responsavel, Negado::SoResponsavel)?;
            (Estado::Feito, responsavel)
        }
        (EmAndamento, Acao::Soltar) => {
            exigir(e_responsavel || ator.admin, Negado::SoResponsavelOuAdmin)?;
            (Aberto, None)
        }
        (Aberto | EmAndamento, Acao::Cancelar) => {
            exigir(ator.id == pedido.solicitante_id, Negado::SoSolicitante)?;
            (Estado::Cancelado, responsavel)
        }
        (estado, _) => return Err(Negado::EstadoMudou(estado)),
    };

    let motivo = match acao {
        Acao::Recusar { motivo } => Some(motivo.clone()),
        _ => None,
    };
    Ok(Mudanca {
        de: pedido.estado,
        para,
        responsavel_antes: responsavel,
        responsavel_depois,
        motivo,
    })
}

fn exigir(permitido: bool, negado: Negado) -> Result<(), Negado> {
    if permitido {
        Ok(())
    } else {
        Err(negado)
    }
}

/// Quem recebe mensagem direta por causa de uma mudança.
pub fn avisos(pedido: &Pedido, mudanca: &Mudanca) -> Vec<(i64, Aviso)> {
    let ao_solicitante = |aviso| vec![(pedido.solicitante_id, aviso)];
    match mudanca.para {
        Estado::EmAndamento => ao_solicitante(Aviso::Pego),
        Estado::Aberto => ao_solicitante(Aviso::Solto),
        Estado::Feito => ao_solicitante(Aviso::Feito),
        Estado::Recusado => ao_solicitante(Aviso::Recusado),
        Estado::Cancelado => mudanca
            .responsavel_antes
            .map(|id| (id, Aviso::CanceladoComResponsavel))
            .into_iter()
            .collect(),
    }
}

pub fn e_da_equipe(cargos: &[i64], areas: &[Area]) -> bool {
    areas.iter().any(|area| cargos.contains(&area.cargo_id))
}

/// `cargo_da_area` é `None` quando a área saiu da configuração.
pub fn ator(id: i64, cargos: &[i64], admin: bool, cargo_da_area: Option<i64>) -> Ator {
    Ator {
        id,
        na_area: cargo_da_area.is_some_and(|cargo| cargos.contains(&cargo)),
        admin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLICITANTE: i64 = 1;
    const RESPONSAVEL: i64 = 2;
    const OUTRO: i64 = 3;

    fn pedido(estado: Estado) -> Pedido {
        let responsavel_id = (estado == Estado::EmAndamento).then_some(RESPONSAVEL);
        Pedido {
            id: 7,
            servidor_id: 100,
            area: "rh".into(),
            titulo: "t".into(),
            descricao: "d".into(),
            prazo: None,
            estado,
            solicitante_id: SOLICITANTE,
            responsavel_id,
            motivo_recusa: None,
            canal_id: 200,
            mensagem_id: Some(300),
        }
    }

    fn pessoa(id: i64, na_area: bool, admin: bool) -> Ator {
        Ator { id, na_area, admin }
    }

    fn recusar() -> Acao {
        Acao::Recusar { motivo: "m".into() }
    }

    fn todas_as_acoes() -> [Acao; 5] {
        [
            Acao::Peguei,
            recusar(),
            Acao::Feito,
            Acao::Soltar,
            Acao::Cancelar,
        ]
    }

    #[test]
    fn cada_linha_da_tabela_de_estados() {
        use Estado::*;
        let da_area = pessoa(RESPONSAVEL, true, false);
        let solicitante = pessoa(SOLICITANTE, false, false);
        let linhas = [
            (
                Aberto,
                Acao::Peguei,
                da_area,
                EmAndamento,
                Some(RESPONSAVEL),
            ),
            (Aberto, recusar(), da_area, Recusado, None),
            (EmAndamento, Acao::Feito, da_area, Feito, Some(RESPONSAVEL)),
            (EmAndamento, Acao::Soltar, da_area, Aberto, None),
            (Aberto, Acao::Cancelar, solicitante, Cancelado, None),
            (
                EmAndamento,
                Acao::Cancelar,
                solicitante,
                Cancelado,
                Some(RESPONSAVEL),
            ),
        ];
        for (de, acao, quem, para, responsavel) in linhas {
            let mudanca = decidir(&pedido(de), &acao, &quem).unwrap();
            assert_eq!((mudanca.de, mudanca.para), (de, para), "{acao:?}");
            assert_eq!(mudanca.responsavel_depois, responsavel, "{acao:?}");
        }
        let mudanca = decidir(&pedido(Aberto), &recusar(), &da_area).unwrap();
        assert_eq!(mudanca.motivo.as_deref(), Some("m"));
    }

    #[test]
    fn estado_final_nao_aceita_acao() {
        let tudo = pessoa(SOLICITANTE, true, true);
        for estado in [Estado::Feito, Estado::Recusado, Estado::Cancelado] {
            for acao in todas_as_acoes() {
                assert_eq!(
                    decidir(&pedido(estado), &acao, &tudo),
                    Err(Negado::EstadoMudou(estado))
                );
            }
        }
    }

    #[test]
    fn peguei_e_recusar_so_da_area() {
        let fora = pessoa(OUTRO, false, true);
        for acao in [Acao::Peguei, recusar()] {
            assert_eq!(
                decidir(&pedido(Estado::Aberto), &acao, &fora),
                Err(Negado::SoArea)
            );
        }
    }

    #[test]
    fn feito_so_responsavel_nem_admin() {
        let admin = pessoa(OUTRO, true, true);
        assert_eq!(
            decidir(&pedido(Estado::EmAndamento), &Acao::Feito, &admin),
            Err(Negado::SoResponsavel)
        );
    }

    #[test]
    fn soltar_responsavel_ou_admin() {
        let em_andamento = pedido(Estado::EmAndamento);
        let colega = pessoa(OUTRO, true, false);
        assert_eq!(
            decidir(&em_andamento, &Acao::Soltar, &colega),
            Err(Negado::SoResponsavelOuAdmin)
        );
        let admin = pessoa(OUTRO, false, true);
        assert!(decidir(&em_andamento, &Acao::Soltar, &admin).is_ok());
    }

    #[test]
    fn cancelar_so_solicitante_nem_admin() {
        let admin = pessoa(OUTRO, true, true);
        assert_eq!(
            decidir(&pedido(Estado::Aberto), &Acao::Cancelar, &admin),
            Err(Negado::SoSolicitante)
        );
    }

    #[test]
    fn avisos_por_mudanca() {
        let da_area = pessoa(RESPONSAVEL, true, false);
        let solicitante = pessoa(SOLICITANTE, false, false);
        let casos = [
            (
                Estado::Aberto,
                Acao::Peguei,
                da_area,
                vec![(SOLICITANTE, Aviso::Pego)],
            ),
            (
                Estado::Aberto,
                recusar(),
                da_area,
                vec![(SOLICITANTE, Aviso::Recusado)],
            ),
            (
                Estado::EmAndamento,
                Acao::Feito,
                da_area,
                vec![(SOLICITANTE, Aviso::Feito)],
            ),
            (
                Estado::EmAndamento,
                Acao::Soltar,
                da_area,
                vec![(SOLICITANTE, Aviso::Solto)],
            ),
            (
                Estado::EmAndamento,
                Acao::Cancelar,
                solicitante,
                vec![(RESPONSAVEL, Aviso::CanceladoComResponsavel)],
            ),
            (Estado::Aberto, Acao::Cancelar, solicitante, vec![]),
        ];
        for (estado, acao, quem, esperado) in casos {
            let antes = pedido(estado);
            let mudanca = decidir(&antes, &acao, &quem).unwrap();
            assert_eq!(avisos(&antes, &mudanca), esperado, "{acao:?}");
        }
    }

    fn area(cargo_id: i64) -> Area {
        Area {
            chave: format!("a{cargo_id}"),
            nome: "A".into(),
            cargo_id,
            canal_id: 1,
        }
    }

    #[test]
    fn sem_cargo_de_area_nao_e_da_equipe() {
        let areas = [area(10), area(20)];
        assert!(!e_da_equipe(&[], &areas));
        assert!(!e_da_equipe(&[99], &areas));
        assert!(e_da_equipe(&[99, 20], &areas));
    }

    #[test]
    fn cargo_de_outra_area_nao_da_na_area() {
        assert!(!ator(OUTRO, &[20], false, Some(10)).na_area);
        assert!(ator(OUTRO, &[20, 10], false, Some(10)).na_area);
        assert!(ator(OUTRO, &[], true, Some(10)).admin);
    }

    #[test]
    fn area_removida_ninguem_esta_na_area() {
        assert!(!ator(OUTRO, &[10, 20], false, None).na_area);
    }
}
