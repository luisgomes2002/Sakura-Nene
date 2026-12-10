use chrono::{DateTime, Duration, NaiveDate, Utc};
use sakura_nene::pedido::dominio::{decidir, Acao, Ator, Estado, Pedido};
use sakura_nene::pedido::entrada::Entrada;
use sakura_nene::pedido::repo::{NovoPedido, Repo};
use tempfile::TempDir;

const SERVIDOR: i64 = 100;
const ANA: i64 = 1;
const BIA: i64 = 2;

async fn banco() -> (TempDir, Repo) {
    let pasta = tempfile::tempdir().unwrap();
    let caminho = pasta.path().join("teste.db");
    let repo = Repo::abrir(caminho.to_str().unwrap()).await.unwrap();
    (pasta, repo)
}

fn agora() -> DateTime<Utc> {
    "2026-12-09T15:00:00Z".parse().unwrap()
}

fn novo(solicitante_id: i64) -> NovoPedido {
    NovoPedido {
        servidor_id: SERVIDOR,
        area: "rh".into(),
        canal_id: 200,
        solicitante_id,
        entrada: Entrada {
            titulo: "Título".into(),
            descricao: "Descrição".into(),
            prazo: NaiveDate::from_ymd_opt(2026, 12, 20),
        },
        lembrar_em: Some(agora() + Duration::hours(1)),
        criado_em: agora(),
    }
}

async fn inserir(repo: &Repo, solicitante: i64) -> Pedido {
    repo.inserir(&novo(solicitante)).await.unwrap().unwrap()
}

async fn agir(repo: &Repo, pedido: &Pedido, acao: Acao, quem: i64) -> Option<Pedido> {
    let ator = Ator {
        id: quem,
        na_area: true,
        admin: false,
    };
    let mudanca = decidir(pedido, &acao, &ator).unwrap();
    repo.aplicar(pedido.id, &mudanca, agora()).await.unwrap()
}

#[tokio::test]
async fn insere_e_busca() {
    let (_pasta, repo) = banco().await;
    let criado = inserir(&repo, ANA).await;
    assert_eq!(criado.estado, Estado::Aberto);
    assert_eq!(criado.prazo, NaiveDate::from_ymd_opt(2026, 12, 20));
    assert_eq!(criado.mensagem_id, None);
    assert_eq!(repo.buscar(criado.id).await.unwrap(), Some(criado.clone()));
    assert_eq!(repo.buscar(999).await.unwrap(), None);

    repo.gravar_cartao(criado.id, 555).await.unwrap();
    let com_cartao = repo.buscar(criado.id).await.unwrap().unwrap();
    assert_eq!(com_cartao.mensagem_id, Some(555));
    repo.remover_sem_cartao(criado.id).await.unwrap();
    assert!(repo.buscar(criado.id).await.unwrap().is_some());
}

#[tokio::test]
async fn decimo_primeiro_e_recusado_e_encerrado_libera_vaga() {
    let (_pasta, repo) = banco().await;
    let primeiro = inserir(&repo, ANA).await;
    for _ in 1..10 {
        inserir(&repo, ANA).await;
    }
    assert!(repo.inserir(&novo(ANA)).await.unwrap().is_none());
    assert!(repo.inserir(&novo(BIA)).await.unwrap().is_some());

    agir(&repo, &primeiro, Acao::Cancelar, ANA).await.unwrap();
    assert!(repo.inserir(&novo(ANA)).await.unwrap().is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn inserir_em_paralelo_nao_passa_do_limite() {
    let (_pasta, repo) = banco().await;
    let tarefas: Vec<_> = (0..30)
        .map(|_| {
            let repo = repo.clone();
            tokio::spawn(async move { repo.inserir(&novo(ANA)).await.unwrap() })
        })
        .collect();
    let mut criados = 0;
    for tarefa in tarefas {
        criados += usize::from(tarefa.await.unwrap().is_some());
    }
    assert_eq!(criados, 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dois_peguei_em_paralelo_um_vence() {
    let (_pasta, repo) = banco().await;
    let pedido = inserir(&repo, ANA).await;
    let tarefas: Vec<_> = (10..30)
        .map(|quem| {
            let (repo, pedido) = (repo.clone(), pedido.clone());
            tokio::spawn(async move { agir(&repo, &pedido, Acao::Peguei, quem).await })
        })
        .collect();
    let mut vencedores = Vec::new();
    for tarefa in tarefas {
        vencedores.extend(tarefa.await.unwrap());
    }
    assert_eq!(vencedores.len(), 1);
    let gravado = repo.buscar(pedido.id).await.unwrap().unwrap();
    assert_eq!(gravado.responsavel_id, vencedores[0].responsavel_id);
}

#[tokio::test]
async fn aplicar_com_estado_velho_nao_muda() {
    let (_pasta, repo) = banco().await;
    let aberto = inserir(&repo, ANA).await;
    agir(&repo, &aberto, Acao::Peguei, BIA).await.unwrap();
    let recusar = Acao::Recusar {
        motivo: "não".into(),
    };
    assert!(agir(&repo, &aberto, recusar, BIA).await.is_none());
    let gravado = repo.buscar(aberto.id).await.unwrap().unwrap();
    assert_eq!(gravado.estado, Estado::EmAndamento);
    assert_eq!(gravado.motivo_recusa, None);
}

#[tokio::test]
async fn numero_removido_nao_e_reusado() {
    let (_pasta, repo) = banco().await;
    let removido = inserir(&repo, ANA).await;
    repo.remover_sem_cartao(removido.id).await.unwrap();
    assert_eq!(repo.buscar(removido.id).await.unwrap(), None);
    assert!(inserir(&repo, ANA).await.id > removido.id);
}

#[tokio::test]
async fn lista_abertos_que_pedi_e_que_peguei_com_paginas_de_5() {
    let (_pasta, repo) = banco().await;
    let de_bia = inserir(&repo, BIA).await;
    agir(&repo, &de_bia, Acao::Peguei, ANA).await.unwrap();
    let cancelado = inserir(&repo, ANA).await;
    agir(&repo, &cancelado, Acao::Cancelar, ANA).await.unwrap();
    for _ in 0..5 {
        inserir(&repo, ANA).await;
    }
    inserir(&repo, BIA).await;

    let (primeira, tem_proxima) = repo.listar(SERVIDOR, ANA, 0).await.unwrap();
    assert_eq!(primeira.len(), 5);
    assert!(tem_proxima);
    assert!(primeira[0].id > primeira[4].id);
    let (segunda, tem_proxima) = repo.listar(SERVIDOR, ANA, 1).await.unwrap();
    assert_eq!(segunda.len(), 1);
    assert_eq!(segunda[0].id, de_bia.id);
    assert!(!tem_proxima);
    assert!(repo.listar(999, ANA, 0).await.unwrap().0.is_empty());
}

#[tokio::test]
async fn sem_cartao_so_traz_nao_encerrados_antigos() {
    let (_pasta, repo) = banco().await;
    let pendente = inserir(&repo, ANA).await;
    let publicado = inserir(&repo, ANA).await;
    repo.gravar_cartao(publicado.id, 1).await.unwrap();
    let cancelado = inserir(&repo, ANA).await;
    agir(&repo, &cancelado, Acao::Cancelar, ANA).await.unwrap();

    let depois = agora() + Duration::seconds(1);
    let ids: Vec<i64> = repo
        .sem_cartao(depois)
        .await
        .unwrap()
        .iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, vec![pendente.id]);
    assert!(repo.sem_cartao(agora()).await.unwrap().is_empty());
}

#[tokio::test]
async fn lembretes_ignoram_encerrado_enviado_e_prazo_passado() {
    let (_pasta, repo) = banco().await;
    let pendente = inserir(&repo, ANA).await;
    let enviado = inserir(&repo, ANA).await;
    repo.marcar_lembrado(enviado.id, agora()).await.unwrap();
    let cancelado = inserir(&repo, ANA).await;
    agir(&repo, &cancelado, Acao::Cancelar, ANA).await.unwrap();

    let na_hora = agora() + Duration::hours(2);
    let ids: Vec<i64> = repo
        .lembretes_vencidos(na_hora)
        .await
        .unwrap()
        .iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(ids, vec![pendente.id]);
    assert!(repo.lembretes_vencidos(agora()).await.unwrap().is_empty());
    let depois_do_prazo = agora() + Duration::days(30);
    assert!(repo
        .lembretes_vencidos(depois_do_prazo)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn migracao_cria_as_tabelas_de_comunicado() {
    let (pasta, _repo) = banco().await;
    let caminho = pasta.path().join("teste.db");
    let url = format!("sqlite://{}", caminho.display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    let tabelas: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'comunicado%'
         ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tabelas,
        [
            "comunicado_cartoes",
            "comunicado_destinatarios",
            "comunicados"
        ]
    );
}
