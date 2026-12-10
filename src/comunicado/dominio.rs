//! Regras dos comunicados: quem recebe e quem pode fazer o quê.

use std::collections::HashSet;

use chrono::{DateTime, TimeDelta, Utc};

use crate::config::Area;

pub const LIMITE_DIARIO: i64 = 5;
/// Em segundos.
pub const INTERVALO_DE_COBRANCA: i64 = 24 * 60 * 60;
/// Valor que representa "Todos". Não é uma chave de área válida.
pub const TODOS: &str = "*";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destino {
    Todos,
    Areas(Vec<String>),
}

impl Destino {
    /// `None` quando a escolha é vazia ou tem uma área que não existe.
    pub fn de_escolha(valores: &[String], areas: &[Area]) -> Option<Destino> {
        if valores.iter().any(|v| v == TODOS) {
            return Some(Destino::Todos);
        }
        let conhecidas = valores
            .iter()
            .all(|v| areas.iter().any(|area| &area.chave == v));
        (!valores.is_empty() && conhecidas).then(|| Destino::Areas(valores.to_vec()))
    }

    pub fn codigo(&self) -> String {
        match self {
            Destino::Todos => TODOS.to_owned(),
            Destino::Areas(chaves) => chaves.join(","),
        }
    }

    pub fn de_codigo(codigo: &str) -> Destino {
        if codigo == TODOS {
            return Destino::Todos;
        }
        Destino::Areas(codigo.split(',').map(str::to_owned).collect())
    }

    /// As áreas configuradas que o destino alcança.
    pub fn areas<'a>(&'a self, areas: &'a [Area]) -> impl Iterator<Item = &'a Area> {
        areas.iter().filter(move |area| match self {
            Destino::Todos => true,
            Destino::Areas(chaves) => chaves.contains(&area.chave),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Membro {
    pub id: i64,
    pub bot: bool,
    pub cargos: Vec<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Destinatario {
    pub usuario_id: i64,
    /// Canal do cartão que a pessoa enxerga.
    pub canal_id: i64,
}

pub fn destinatarios(
    destino: &Destino,
    membros: &[Membro],
    areas: &[Area],
    canal_avisos_id: i64,
    autor_id: i64,
) -> Vec<Destinatario> {
    let mut vistos = HashSet::new();
    membros
        .iter()
        .filter(|membro| !membro.bot && membro.id != autor_id && vistos.insert(membro.id))
        .filter_map(|membro| {
            let area = destino
                .areas(areas)
                .find(|area| membro.cargos.contains(&area.cargo_id))?;
            let canal_id = match destino {
                Destino::Todos => canal_avisos_id,
                Destino::Areas(_) => area.canal_id,
            };
            Some(Destinatario {
                usuario_id: membro.id,
                canal_id,
            })
        })
        .collect()
}

/// Onde o cartão é publicado, sem repetir.
pub fn canais(destino: &Destino, areas: &[Area], canal_avisos_id: i64) -> Vec<i64> {
    if *destino == Destino::Todos {
        return vec![canal_avisos_id];
    }
    let mut vistos = HashSet::new();
    destino
        .areas(areas)
        .map(|area| area.canal_id)
        .filter(|canal| vistos.insert(*canal))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    Ativo,
    Cancelado,
}

impl Estado {
    pub fn codigo(self) -> &'static str {
        match self {
            Estado::Ativo => "ativo",
            Estado::Cancelado => "cancelado",
        }
    }

    pub fn de_codigo(codigo: &str) -> Option<Estado> {
        [Estado::Ativo, Estado::Cancelado]
            .into_iter()
            .find(|estado| estado.codigo() == codigo)
    }
}

#[derive(Clone, Debug)]
pub struct Comunicado {
    pub id: i64,
    pub servidor_id: i64,
    pub destino: Destino,
    pub titulo: String,
    pub texto: String,
    pub autor_id: i64,
    pub estado: Estado,
    pub cobrado_em: Option<DateTime<Utc>>,
    pub lidos: i64,
    pub total: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Ator {
    pub id: i64,
    pub admin: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Negado {
    SoAutorOuAdmin,
    Cancelado,
    NaoEDestinatario,
    CobrarDepois(DateTime<Utc>),
}

impl Comunicado {
    /// Ver quem falta, mesmo depois de cancelado.
    pub fn pode_gerir(&self, ator: &Ator) -> Result<(), Negado> {
        if ator.admin || ator.id == self.autor_id {
            return Ok(());
        }
        Err(Negado::SoAutorOuAdmin)
    }

    pub fn pode_cancelar(&self, ator: &Ator) -> Result<(), Negado> {
        self.pode_gerir(ator)?;
        self.ativo()
    }

    pub fn pode_cobrar(&self, ator: &Ator, agora: DateTime<Utc>) -> Result<(), Negado> {
        self.pode_cancelar(ator)?;
        let liberado = self
            .cobrado_em
            .map(|antes| antes + TimeDelta::seconds(INTERVALO_DE_COBRANCA));
        match liberado {
            Some(quando) if agora < quando => Err(Negado::CobrarDepois(quando)),
            _ => Ok(()),
        }
    }

    pub fn pode_ler(&self, e_destinatario: bool) -> Result<(), Negado> {
        self.ativo()?;
        if e_destinatario {
            return Ok(());
        }
        Err(Negado::NaoEDestinatario)
    }

    fn ativo(&self) -> Result<(), Negado> {
        match self.estado {
            Estado::Ativo => Ok(()),
            Estado::Cancelado => Err(Negado::Cancelado),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(chave: &str, cargo_id: i64, canal_id: i64) -> Area {
        Area {
            chave: chave.into(),
            nome: chave.into(),
            cargo_id,
            canal_id,
        }
    }

    fn areas() -> Vec<Area> {
        vec![area("rh", 10, 100), area("suporte", 20, 200)]
    }

    fn membro(id: i64, cargos: &[i64]) -> Membro {
        Membro {
            id,
            bot: false,
            cargos: cargos.to_vec(),
        }
    }

    fn escolha(valores: &[&str]) -> Option<Destino> {
        let valores: Vec<String> = valores.iter().map(|v| (*v).to_owned()).collect();
        Destino::de_escolha(&valores, &areas())
    }

    fn ids(destinatarios: &[Destinatario]) -> Vec<i64> {
        destinatarios.iter().map(|d| d.usuario_id).collect()
    }

    fn comunicado() -> Comunicado {
        Comunicado {
            id: 1,
            servidor_id: 1,
            destino: Destino::Todos,
            titulo: "t".into(),
            texto: "x".into(),
            autor_id: 7,
            estado: Estado::Ativo,
            cobrado_em: None,
            lidos: 0,
            total: 1,
        }
    }

    const AUTOR: Ator = Ator {
        id: 7,
        admin: false,
    };
    const ADMIN: Ator = Ator { id: 8, admin: true };
    const OUTRO: Ator = Ator {
        id: 9,
        admin: false,
    };

    fn agora() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).unwrap()
    }

    #[test]
    fn todos_vence_areas() {
        assert_eq!(escolha(&["rh", TODOS]), Some(Destino::Todos));
        assert_eq!(escolha(&["rh"]), Some(Destino::Areas(vec!["rh".into()])));
    }

    #[test]
    fn escolha_desconhecida_ou_vazia_e_none() {
        assert_eq!(escolha(&[]), None);
        assert_eq!(escolha(&["rh", "x"]), None);
    }

    #[test]
    fn destino_vai_e_volta_do_codigo() {
        for destino in [Destino::Todos, escolha(&["rh", "suporte"]).unwrap()] {
            assert_eq!(Destino::de_codigo(&destino.codigo()), destino);
        }
        assert_eq!(Destino::Todos.codigo(), "*");
    }

    #[test]
    fn todos_e_quem_tem_cargo_de_area_sem_bots_e_sem_autor() {
        let robo = Membro {
            bot: true,
            ..membro(2, &[10])
        };
        let membros = [membro(1, &[10]), robo, membro(7, &[10]), membro(3, &[99])];
        let lista = destinatarios(&Destino::Todos, &membros, &areas(), 500, 7);
        assert_eq!(
            lista,
            [Destinatario {
                usuario_id: 1,
                canal_id: 500
            }]
        );
    }

    #[test]
    fn pessoa_de_duas_areas_conta_uma_vez() {
        let destino = escolha(&["rh", "suporte"]).unwrap();
        let lista = destinatarios(&destino, &[membro(1, &[10, 20])], &areas(), 500, 7);
        assert_eq!(ids(&lista), [1]);
    }

    #[test]
    fn canal_do_destinatario_e_o_da_area_dele() {
        let destino = escolha(&["suporte"]).unwrap();
        let membros = [membro(1, &[10]), membro(2, &[10, 20])];
        let lista = destinatarios(&destino, &membros, &areas(), 500, 7);
        assert_eq!(
            lista,
            [Destinatario {
                usuario_id: 2,
                canal_id: 200
            }]
        );
    }

    #[test]
    fn um_canal_por_area_sem_repetir() {
        assert_eq!(canais(&Destino::Todos, &areas(), 500), [500]);
        let mesmas = [area("a", 1, 100), area("b", 2, 100)];
        let destino = Destino::Areas(vec!["a".into(), "b".into()]);
        assert_eq!(canais(&destino, &mesmas, 500), [100]);
    }

    #[test]
    fn so_autor_ou_admin_gere() {
        let c = comunicado();
        assert_eq!(c.pode_gerir(&AUTOR), Ok(()));
        assert_eq!(c.pode_gerir(&ADMIN), Ok(()));
        assert_eq!(c.pode_gerir(&OUTRO), Err(Negado::SoAutorOuAdmin));
        assert_eq!(c.pode_cancelar(&OUTRO), Err(Negado::SoAutorOuAdmin));
        assert_eq!(c.pode_cobrar(&OUTRO, agora()), Err(Negado::SoAutorOuAdmin));
    }

    #[test]
    fn cancelado_nao_cancela_nem_cobra_nem_le() {
        let c = Comunicado {
            estado: Estado::Cancelado,
            ..comunicado()
        };
        assert_eq!(c.pode_gerir(&AUTOR), Ok(()));
        assert_eq!(c.pode_cancelar(&AUTOR), Err(Negado::Cancelado));
        assert_eq!(c.pode_cobrar(&AUTOR, agora()), Err(Negado::Cancelado));
        assert_eq!(c.pode_ler(true), Err(Negado::Cancelado));
    }

    #[test]
    fn cobrar_so_depois_de_24h() {
        let c = Comunicado {
            cobrado_em: Some(agora()),
            ..comunicado()
        };
        let liberado = agora() + TimeDelta::hours(24);
        assert_eq!(
            c.pode_cobrar(&AUTOR, liberado - TimeDelta::seconds(1)),
            Err(Negado::CobrarDepois(liberado))
        );
        assert_eq!(c.pode_cobrar(&AUTOR, liberado), Ok(()));
    }

    #[test]
    fn nao_destinatario_nao_le() {
        assert_eq!(comunicado().pode_ler(false), Err(Negado::NaoEDestinatario));
        assert_eq!(comunicado().pode_ler(true), Ok(()));
    }
}
