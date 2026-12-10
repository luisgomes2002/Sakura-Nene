//! Casos de uso dos comunicados, com um Discord falso.

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::{DateTime, TimeDelta, Utc};
use sakura_nene::comunicado::dominio::{Ator, Comunicado, Destino, Estado, Membro, Negado};
use sakura_nene::comunicado::entrada::Entrada;
use sakura_nene::comunicado::repo::Comunicados;
use sakura_nene::comunicado::servico::*;
use sakura_nene::config::Area;
use sakura_nene::pedido::repo::Repo;
use sakura_nene::pedido::servico::Falha;
use tempfile::TempDir;

const AUTORA: i64 = 1;
const BIA: i64 = 2;
const CAIO: i64 = 3;
const AVISOS: i64 = 500;
const DONA: Ator = Ator {
    id: AUTORA,
    admin: false,
};
const OUTRA: Ator = Ator {
    id: BIA,
    admin: false,
};

#[derive(Clone, Debug, PartialEq)]
enum Acao {
    Publicou(i64),
    Atualizou(i64, i64, Estado),
    Apagou(i64, i64),
    Cobrou(i64, i64, i64),
}

#[derive(Default)]
struct Falso {
    acoes: Mutex<Vec<Acao>>,
    /// `None`: a leitura de membros falha.
    membros: Mutex<Option<Vec<Membro>>>,
    canal_quebrado: Option<i64>,
    edicao_falha: bool,
    dm_bloqueada: Option<i64>,
    /// Contagem de leituras de cada edição.
    contagens: Mutex<Vec<i64>>,
    /// Alguém clica em Li enquanto o primeiro cartão é editado.
    li_durante_edicao: Mutex<Option<(Comunicados, i64, i64)>>,
    /// Outro Cobrar vence enquanto os membros são lidos.
    cobranca_durante_leitura: Mutex<Option<(Comunicados, i64)>>,
}

impl Falso {
    fn equipe() -> Falso {
        let falso = Falso::default();
        falso.com_membros(&[(AUTORA, 10), (BIA, 10), (CAIO, 20)]);
        falso
    }

    fn com_membros(&self, membros: &[(i64, i64)]) {
        let lista = membros
            .iter()
            .map(|&(id, cargo)| Membro {
                id,
                bot: false,
                cargos: vec![cargo],
            })
            .collect();
        *self.membros.lock().unwrap() = Some(lista);
    }

    fn sem_leitura(&self) {
        *self.membros.lock().unwrap() = None;
    }

    fn anotar(&self, acao: Acao) {
        self.acoes.lock().unwrap().push(acao);
    }

    /// O que foi feito desde a última chamada.
    fn novidades(&self) -> Vec<Acao> {
        std::mem::take(&mut *self.acoes.lock().unwrap())
    }
}

impl MensageiroDeComunicado for Falso {
    async fn membros(&self) -> Result<Vec<Membro>, Falha> {
        let rival = self.cobranca_durante_leitura.lock().unwrap().take();
        if let Some((repo, id)) = rival {
            repo.marcar_cobranca(id, agora()).await.unwrap();
        }
        self.membros
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| Falha("sem intent".into()))
    }

    async fn publicar(&self, _: &Comunicado, canal: i64) -> Result<i64, Falha> {
        if self.canal_quebrado == Some(canal) {
            return Err(Falha("sem permissão".into()));
        }
        self.anotar(Acao::Publicou(canal));
        Ok(canal + 1)
    }

    async fn atualizar(&self, c: &Comunicado, canal: i64, mensagem: i64) -> Result<(), Falha> {
        if self.edicao_falha {
            return Err(Falha("apagada".into()));
        }
        self.anotar(Acao::Atualizou(canal, mensagem, c.estado));
        self.contagens.lock().unwrap().push(c.lidos);
        let outro = self.li_durante_edicao.lock().unwrap().take();
        if let Some((repo, id, usuario)) = outro {
            repo.marcar_lido(id, usuario, agora()).await.unwrap();
        }
        Ok(())
    }

    async fn apagar(&self, canal: i64, mensagem: i64) -> Result<(), Falha> {
        self.anotar(Acao::Apagou(canal, mensagem));
        Ok(())
    }

    async fn cobrar(
        &self,
        _: &Comunicado,
        usuario: i64,
        canal: i64,
        mensagem: i64,
    ) -> Result<(), Falha> {
        if self.dm_bloqueada == Some(usuario) {
            return Err(Falha("bloqueada".into()));
        }
        self.anotar(Acao::Cobrou(usuario, canal, mensagem));
        Ok(())
    }
}

async fn banco() -> (TempDir, Repo, Comunicados) {
    let pasta = tempfile::tempdir().unwrap();
    let caminho = pasta.path().join("teste.db");
    let repo = Repo::abrir(caminho.to_str().unwrap()).await.unwrap();
    let comunicados = Comunicados::novo(&repo);
    (pasta, repo, comunicados)
}

fn agora() -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000, 0).unwrap()
}

fn areas() -> Vec<Area> {
    let area = |chave: &str, cargo_id, canal_id| Area {
        chave: chave.into(),
        nome: chave.into(),
        cargo_id,
        canal_id,
    };
    vec![area("rh", 10, 100), area("suporte", 20, 200)]
}

fn envio(destino: Destino) -> Envio {
    Envio {
        servidor_id: 1,
        autor_id: AUTORA,
        cargos: vec![10],
        destino,
        entrada: Entrada {
            titulo: "t".into(),
            texto: "x".into(),
        },
        agora: agora(),
    }
}

fn duas_areas() -> Destino {
    Destino::Areas(vec!["rh".into(), "suporte".into()])
}

async fn mandar(repo: &Comunicados, falso: &Falso, envio: Envio) -> Result<Comunicado, ErroEnviar> {
    enviar(repo, falso, &areas(), AVISOS, envio).await
}

/// Um comunicado já enviado às duas áreas, com o histórico do falso zerado.
async fn enviado(repo: &Comunicados, falso: &Falso) -> i64 {
    let id = mandar(repo, falso, envio(duas_areas())).await.unwrap().id;
    falso.novidades();
    id
}

async fn buscar(repo: &Comunicados, id: i64) -> Comunicado {
    repo.buscar(id).await.unwrap().unwrap()
}

#[tokio::test]
async fn envia_um_cartao_por_area() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let c = mandar(&repo, &falso, envio(duas_areas())).await.unwrap();
    assert_eq!(c.total, 2);
    assert_eq!(
        falso.novidades(),
        [Acao::Publicou(100), Acao::Publicou(200)]
    );
    let gravados: Vec<Option<i64>> = repo
        .cartoes(c.id)
        .await
        .unwrap()
        .iter()
        .map(|k| k.mensagem_id)
        .collect();
    assert_eq!(gravados, [Some(101), Some(201)]);
}

#[tokio::test]
async fn todos_vai_so_para_o_canal_de_avisos() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    mandar(&repo, &falso, envio(Destino::Todos)).await.unwrap();
    assert_eq!(falso.novidades(), [Acao::Publicou(AVISOS)]);
}

#[tokio::test]
async fn fora_da_equipe_nao_publica_nem_lista() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let de_fora = Envio {
        cargos: vec![99],
        ..envio(Destino::Todos)
    };
    let erro = mandar(&repo, &falso, de_fora).await;
    assert!(matches!(erro, Err(ErroEnviar::ForaDaEquipe)));
    assert!(falso.novidades().is_empty());
    let lista = listar(&repo, &areas(), &[99], 1, AUTORA, 0).await;
    assert!(matches!(lista, Err(ErroEnviar::ForaDaEquipe)));
}

#[tokio::test]
async fn sem_ninguem_ou_sem_membros_nada_e_gravado_nem_publicado() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::default();
    falso.com_membros(&[(AUTORA, 10)]);
    let vazio = mandar(&repo, &falso, envio(Destino::Todos)).await;
    assert!(matches!(vazio, Err(ErroEnviar::SemNinguem)));
    falso.sem_leitura();
    let sem_leitura = mandar(&repo, &falso, envio(Destino::Todos)).await;
    assert!(matches!(sem_leitura, Err(ErroEnviar::Membros)));
    assert!(falso.novidades().is_empty());
    assert!(repo.buscar(1).await.unwrap().is_none());
}

#[tokio::test]
async fn falha_no_segundo_cartao_apaga_o_primeiro_e_o_registro() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso {
        canal_quebrado: Some(200),
        ..Falso::equipe()
    };
    let erro = mandar(&repo, &falso, envio(duas_areas())).await;
    assert!(matches!(erro, Err(ErroEnviar::Publicacao)));
    assert_eq!(
        falso.novidades(),
        [Acao::Publicou(100), Acao::Apagou(100, 101)]
    );
    assert!(repo.buscar(1).await.unwrap().is_none());
}

#[tokio::test]
async fn li_atualiza_todos_os_cartoes_uma_vez() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    let primeira = ler(&repo, &falso, 1, id, BIA, agora()).await.unwrap();
    assert_eq!(primeira, Leitura::Registrada);
    assert_eq!(
        falso.novidades(),
        [
            Acao::Atualizou(100, 101, Estado::Ativo),
            Acao::Atualizou(200, 201, Estado::Ativo)
        ]
    );
    let segunda = ler(&repo, &falso, 1, id, BIA, agora()).await.unwrap();
    assert_eq!(segunda, Leitura::JaEstava);
    assert!(falso.novidades().is_empty());
}

#[tokio::test]
async fn falha_na_edicao_mantem_a_leitura() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso {
        edicao_falha: true,
        ..Falso::equipe()
    };
    let id = enviado(&repo, &falso).await;
    ler(&repo, &falso, 1, id, BIA, agora()).await.unwrap();
    assert_eq!(buscar(&repo, id).await.lidos, 1);
}

#[tokio::test]
async fn li_de_fora_nao_grava() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    let erro = ler(&repo, &falso, 1, id, 99, agora()).await;
    assert!(matches!(
        erro,
        Err(ErroAcao::Negado(Negado::NaoEDestinatario))
    ));
    assert_eq!(buscar(&repo, id).await.lidos, 0);
}

#[tokio::test]
async fn quem_nao_e_autor_nem_admin_nao_ve_cobra_ou_cancela() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    let negado = |erro: Option<ErroAcao>| {
        assert!(matches!(
            erro,
            Some(ErroAcao::Negado(Negado::SoAutorOuAdmin))
        ))
    };
    negado(quem_falta(&repo, &falso, 1, id, OUTRA).await.err());
    negado(cobrar(&repo, &falso, 1, id, OUTRA, agora()).await.err());
    negado(cancelar(&repo, &falso, 1, id, OUTRA, agora()).await.err());
    let c = buscar(&repo, id).await;
    assert_eq!((c.estado, c.cobrado_em), (Estado::Ativo, None));
    assert!(falso.novidades().is_empty());
}

#[tokio::test]
async fn outro_servidor_e_inexistente() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    let leitura = ler(&repo, &falso, 2, id, BIA, agora()).await;
    assert!(matches!(leitura, Err(ErroAcao::Inexistente)));
    let cancelamento = cancelar(&repo, &falso, 2, id, DONA, agora()).await;
    assert!(matches!(cancelamento, Err(ErroAcao::Inexistente)));
    assert_eq!(buscar(&repo, id).await.estado, Estado::Ativo);
}

#[tokio::test]
async fn quem_saiu_e_retirado() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    falso.com_membros(&[(AUTORA, 10), (BIA, 10)]);
    let (c, faltam) = quem_falta(&repo, &falso, 1, id, DONA).await.unwrap();
    assert_eq!((faltam, c.total), (vec![BIA], 1));
    assert_eq!(falso.novidades().len(), 2, "a contagem nos cartões muda");
}

#[tokio::test]
async fn leitura_de_membros_vazia_ou_com_erro_nao_retira() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    falso.com_membros(&[]);
    let (_, faltam) = quem_falta(&repo, &falso, 1, id, DONA).await.unwrap();
    assert_eq!(faltam, [BIA, CAIO]);
    falso.sem_leitura();
    let (c, faltam) = quem_falta(&repo, &falso, 1, id, DONA).await.unwrap();
    assert_eq!((faltam, c.total), (vec![BIA, CAIO], 2));
}

#[tokio::test]
async fn falha_de_membros_em_cobrar_nao_envia_nem_gasta() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    falso.sem_leitura();
    let erro = cobrar(&repo, &falso, 1, id, DONA, agora()).await;
    assert!(matches!(erro, Err(ErroAcao::Membros)));
    assert!(falso.novidades().is_empty());
    assert_eq!(buscar(&repo, id).await.cobrado_em, None);
}

#[tokio::test]
async fn cobrar_envia_so_a_quem_falta_e_conta_bloqueados() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso {
        dm_bloqueada: Some(BIA),
        ..Falso::equipe()
    };
    let id = enviado(&repo, &falso).await;
    let feita = cobrar(&repo, &falso, 1, id, DONA, agora()).await.unwrap();
    assert_eq!(
        feita,
        Cobranca {
            avisados: 1,
            bloqueados: vec![BIA],
            sem_cartao: 0,
        }
    );
    assert_eq!(falso.novidades(), [Acao::Cobrou(CAIO, 200, 201)]);

    let cedo = agora() + TimeDelta::hours(1);
    let erro = cobrar(&repo, &falso, 1, id, DONA, cedo).await;
    assert!(matches!(
        erro,
        Err(ErroAcao::Negado(Negado::CobrarDepois(_)))
    ));
    assert!(falso.novidades().is_empty());
}

#[tokio::test]
async fn cobrar_sem_pendentes_nao_gasta() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    for pessoa in [BIA, CAIO] {
        ler(&repo, &falso, 1, id, pessoa, agora()).await.unwrap();
    }
    let feita = cobrar(&repo, &falso, 1, id, DONA, agora()).await.unwrap();
    assert_eq!(feita, Cobranca::default());
    assert_eq!(buscar(&repo, id).await.cobrado_em, None);
}

#[tokio::test]
async fn cancelar_atualiza_os_cartoes_e_clique_atrasado_tambem() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    let atualizados = [
        Acao::Atualizou(100, 101, Estado::Cancelado),
        Acao::Atualizou(200, 201, Estado::Cancelado),
    ];
    cancelar(&repo, &falso, 1, id, DONA, agora()).await.unwrap();
    assert_eq!(falso.novidades(), atualizados);
    let erro = ler(&repo, &falso, 1, id, BIA, agora()).await;
    assert!(matches!(erro, Err(ErroAcao::Negado(Negado::Cancelado))));
    assert_eq!(falso.novidades(), atualizados);
}

#[tokio::test]
async fn republica_cartao_que_faltou() {
    let (_pasta, _, repo) = banco().await;
    // Como uma queda antes de publicar: gravado, sem nenhum cartão.
    let novo = sakura_nene::comunicado::repo::Novo {
        servidor_id: 1,
        destino: duas_areas(),
        autor_id: AUTORA,
        entrada: Entrada {
            titulo: "t".into(),
            texto: "x".into(),
        },
        canais: vec![100, 200],
        destinatarios: vec![sakura_nene::comunicado::dominio::Destinatario {
            usuario_id: BIA,
            canal_id: 100,
        }],
        criado_em: agora(),
    };
    let id = repo.inserir(&novo).await.unwrap().unwrap().id;
    let quebrado = Falso {
        canal_quebrado: Some(200),
        ..Falso::default()
    };
    let depois = agora() + TimeDelta::seconds(1);
    let mut publicados = HashMap::new();
    republicar_pendentes(&repo, &quebrado, depois, &mut publicados)
        .await
        .unwrap();
    assert_eq!(quebrado.novidades(), [Acao::Publicou(100)]);
    assert!(repo.buscar(id).await.unwrap().is_some());

    let falso = Falso::default();
    republicar_pendentes(&repo, &falso, depois, &mut publicados)
        .await
        .unwrap();
    assert_eq!(falso.novidades(), [Acao::Publicou(200)]);
}

#[tokio::test]
async fn leitura_simultanea_nao_deixa_a_contagem_antiga() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    *falso.li_durante_edicao.lock().unwrap() = Some((repo.clone(), id, CAIO));
    ler(&repo, &falso, 1, id, BIA, agora()).await.unwrap();
    assert_eq!(falso.contagens.lock().unwrap().last(), Some(&2));
}

#[tokio::test]
async fn quem_perde_a_corrida_do_cobrar_nao_envia() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let id = enviado(&repo, &falso).await;
    *falso.cobranca_durante_leitura.lock().unwrap() = Some((repo.clone(), id));
    let erro = cobrar(&repo, &falso, 1, id, DONA, agora()).await;
    assert!(matches!(
        erro,
        Err(ErroAcao::Negado(Negado::CobrarDepois(_)))
    ));
    assert!(falso.novidades().is_empty());
}

#[tokio::test]
async fn sem_cartao_gravado_nao_gasta_a_cobranca() {
    let (_pasta, _, repo) = banco().await;
    let falso = Falso::equipe();
    let novo = sakura_nene::comunicado::repo::Novo {
        servidor_id: 1,
        destino: duas_areas(),
        autor_id: AUTORA,
        entrada: Entrada {
            titulo: "t".into(),
            texto: "x".into(),
        },
        canais: vec![100],
        destinatarios: vec![sakura_nene::comunicado::dominio::Destinatario {
            usuario_id: BIA,
            canal_id: 100,
        }],
        criado_em: agora(),
    };
    let id = repo.inserir(&novo).await.unwrap().unwrap().id;
    let feita = cobrar(&repo, &falso, 1, id, DONA, agora()).await.unwrap();
    assert_eq!((feita.avisados, feita.sem_cartao), (0, 1));
    assert!(falso.novidades().is_empty());
    assert_eq!(buscar(&repo, id).await.cobrado_em, None);
}
