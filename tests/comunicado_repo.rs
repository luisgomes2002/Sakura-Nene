//! Banco dos comunicados, com as migrações reais num arquivo temporário.

use chrono::{DateTime, TimeDelta, Utc};
use sakura_nene::comunicado::dominio::{Destinatario, Destino, Estado};
use sakura_nene::comunicado::entrada::Entrada;
use sakura_nene::comunicado::repo::{Cartao, Comunicados, Novo};
use sakura_nene::pedido::repo::Repo;
use tempfile::TempDir;

const ANA: i64 = 1;

async fn banco() -> (TempDir, Comunicados) {
    let pasta = tempfile::tempdir().unwrap();
    let caminho = pasta.path().join("teste.db");
    let repo = Repo::abrir(caminho.to_str().unwrap()).await.unwrap();
    (pasta, Comunicados::novo(&repo))
}

fn agora() -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000, 0).unwrap()
}

fn novo(autor_id: i64, criado_em: DateTime<Utc>) -> Novo {
    let pessoa = |usuario_id| Destinatario {
        usuario_id,
        canal_id: 100,
    };
    Novo {
        servidor_id: 1,
        destino: Destino::Areas(vec!["rh".into(), "suporte".into()]),
        autor_id,
        entrada: Entrada {
            titulo: "t".into(),
            texto: "x".into(),
        },
        canais: vec![100, 200],
        destinatarios: vec![pessoa(11), pessoa(12), pessoa(13)],
        criado_em,
    }
}

async fn inserir(repo: &Comunicados) -> i64 {
    repo.inserir(&novo(ANA, agora())).await.unwrap().unwrap().id
}

#[tokio::test]
async fn insere_com_cartoes_e_destinatarios() {
    let (_pasta, repo) = banco().await;
    let id = inserir(&repo).await;
    let c = repo.buscar(id).await.unwrap().unwrap();
    assert_eq!((c.lidos, c.total, c.estado), (0, 3, Estado::Ativo));
    assert_eq!(c.destino, novo(ANA, agora()).destino);
    let sem = |canal_id| Cartao {
        canal_id,
        mensagem_id: None,
    };
    assert_eq!(repo.cartoes(id).await.unwrap(), [sem(100), sem(200)]);
    repo.gravar_cartao(id, 200, 7).await.unwrap();
    assert_eq!(repo.cartoes(id).await.unwrap()[1].mensagem_id, Some(7));
    assert!(repo.e_destinatario(id, 11).await.unwrap());
    assert!(!repo.e_destinatario(id, 99).await.unwrap());
}

#[tokio::test]
async fn sexto_em_24h_e_recusado_mesmo_com_cancelados() {
    let (_pasta, repo) = banco().await;
    for _ in 0..5 {
        let id = inserir(&repo).await;
        assert!(repo.cancelar(id, agora()).await.unwrap());
    }
    let quase = agora() + TimeDelta::hours(24) - TimeDelta::seconds(1);
    assert!(repo.inserir(&novo(ANA, quase)).await.unwrap().is_none());
    assert!(repo.inserir(&novo(2, quase)).await.unwrap().is_some());
    let depois = agora() + TimeDelta::hours(24);
    assert!(repo.inserir(&novo(ANA, depois)).await.unwrap().is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn inserir_em_paralelo_nao_passa_do_limite() {
    let (_pasta, repo) = banco().await;
    let tarefas: Vec<_> = (0..20)
        .map(|_| {
            let repo = repo.clone();
            tokio::spawn(async move { repo.inserir(&novo(ANA, agora())).await.unwrap() })
        })
        .collect();
    let mut criados = 0;
    for tarefa in tarefas {
        criados += usize::from(tarefa.await.unwrap().is_some());
    }
    assert_eq!(criados, 5);
}

#[tokio::test]
async fn ler_duas_vezes_conta_uma() {
    let (_pasta, repo) = banco().await;
    let id = inserir(&repo).await;
    assert!(repo.marcar_lido(id, 11, agora()).await.unwrap());
    assert!(!repo.marcar_lido(id, 11, agora()).await.unwrap());
    assert!(!repo.marcar_lido(id, 99, agora()).await.unwrap());
    assert_eq!(repo.buscar(id).await.unwrap().unwrap().lidos, 1);
    let faltam: Vec<i64> = repo
        .pendentes(id)
        .await
        .unwrap()
        .iter()
        .map(|d| d.usuario_id)
        .collect();
    assert_eq!(faltam, [12, 13]);
}

#[tokio::test]
async fn cancelado_nao_aceita_leitura_nem_cobranca() {
    let (_pasta, repo) = banco().await;
    let id = inserir(&repo).await;
    assert!(repo.cancelar(id, agora()).await.unwrap());
    assert!(!repo.cancelar(id, agora()).await.unwrap());
    assert!(!repo.marcar_lido(id, 11, agora()).await.unwrap());
    assert!(!repo.marcar_cobranca(id, agora()).await.unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn cobrancas_em_paralelo_uma_vence() {
    let (_pasta, repo) = banco().await;
    let id = inserir(&repo).await;
    let tarefas: Vec<_> = (0..20)
        .map(|_| {
            let repo = repo.clone();
            tokio::spawn(async move { repo.marcar_cobranca(id, agora()).await.unwrap() })
        })
        .collect();
    let mut venceram = 0;
    for tarefa in tarefas {
        venceram += usize::from(tarefa.await.unwrap());
    }
    assert_eq!(venceram, 1);
    let depois = agora() + TimeDelta::hours(24);
    assert!(repo.marcar_cobranca(id, depois).await.unwrap());
    let c = repo.buscar(id).await.unwrap().unwrap();
    assert_eq!(c.cobrado_em, Some(depois));
}

#[tokio::test]
async fn remover_apaga_cartoes_e_destinatarios() {
    let (_pasta, repo) = banco().await;
    let id = inserir(&repo).await;
    repo.remover(id).await.unwrap();
    assert!(repo.buscar(id).await.unwrap().is_none());
    assert!(repo.cartoes(id).await.unwrap().is_empty());
    assert!(repo.pendentes(id).await.unwrap().is_empty());
    assert!(inserir(&repo).await > id, "número não é reusado");
}

#[tokio::test]
async fn retirar_pendentes_nao_apaga_quem_leu() {
    let (_pasta, repo) = banco().await;
    let id = inserir(&repo).await;
    repo.marcar_lido(id, 11, agora()).await.unwrap();
    repo.retirar_pendentes(id, &[]).await.unwrap();
    repo.retirar_pendentes(id, &[11, 12]).await.unwrap();
    let c = repo.buscar(id).await.unwrap().unwrap();
    assert_eq!((c.lidos, c.total), (1, 2));
}

#[tokio::test]
async fn lista_so_meus_ativos_com_contagem_e_paginas_de_5() {
    let (_pasta, repo) = banco().await;
    let mut meus = Vec::new();
    for dia in 0..7 {
        let quando = agora() + TimeDelta::days(dia);
        meus.push(repo.inserir(&novo(ANA, quando)).await.unwrap().unwrap().id);
    }
    repo.inserir(&novo(2, agora())).await.unwrap();
    repo.cancelar(meus[0], agora()).await.unwrap();
    repo.marcar_lido(meus[6], 11, agora()).await.unwrap();

    let (primeira, tem_proxima) = repo.listar(1, ANA, 0).await.unwrap();
    assert!(tem_proxima);
    assert_eq!(primeira.len(), 5);
    assert_eq!(
        (primeira[0].id, primeira[0].lidos, primeira[0].total),
        (meus[6], 1, 3)
    );
    let (segunda, tem_proxima) = repo.listar(1, ANA, 1).await.unwrap();
    assert!(!tem_proxima);
    assert_eq!(segunda.iter().map(|c| c.id).collect::<Vec<_>>(), [meus[1]]);
    assert!(repo.listar(2, ANA, 0).await.unwrap().0.is_empty());
}

#[tokio::test]
async fn sem_cartao_so_traz_o_que_falta_de_ativos_antigos() {
    let (_pasta, repo) = banco().await;
    let id = inserir(&repo).await;
    repo.gravar_cartao(id, 100, 7).await.unwrap();
    let cancelado = inserir(&repo).await;
    repo.cancelar(cancelado, agora()).await.unwrap();
    let depois = agora() + TimeDelta::seconds(1);
    let faltam: Vec<(i64, i64)> = repo
        .sem_cartao(depois)
        .await
        .unwrap()
        .iter()
        .map(|(c, canal)| (c.id, *canal))
        .collect();
    assert_eq!(faltam, [(id, 200)]);
    assert!(repo.sem_cartao(agora()).await.unwrap().is_empty());
}
