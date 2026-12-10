use std::sync::Mutex;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use sakura_nene::config::Area;
use sakura_nene::pedido::dominio::{Acao, Ator, Aviso, Estado, Negado, Pedido};
use sakura_nene::pedido::entrada::Entrada;
use sakura_nene::pedido::repo::{NovoPedido, Repo};
use sakura_nene::pedido::servico::*;
use tempfile::TempDir;

const SERVIDOR: i64 = 100;
const CARGO_RH: i64 = 10;
const ANA: i64 = 1;
const BIA: i64 = 2;

#[derive(Clone, Debug, PartialEq)]
enum Envio {
    Publicou(i64),
    Cartao(i64, Estado),
    Aviso(i64, Aviso),
    LembrouPessoa(i64),
    LembrouCanal(Alvo),
}

#[derive(Default)]
struct Falso {
    envios: Mutex<Vec<Envio>>,
    falha_publicar: bool,
    falha_cartao: bool,
    falha_dm: bool,
}

impl Falso {
    fn envios(&self) -> Vec<Envio> {
        std::mem::take(&mut *self.envios.lock().unwrap())
    }

    fn registrar(&self, falha: bool, envio: Envio) -> Result<(), Falha> {
        if falha {
            return Err(Falha("falhou de propósito".into()));
        }
        self.envios.lock().unwrap().push(envio);
        Ok(())
    }
}

impl Mensageiro for Falso {
    async fn publicar(&self, pedido: &Pedido) -> Result<i64, Falha> {
        self.registrar(self.falha_publicar, Envio::Publicou(pedido.id))?;
        Ok(500 + pedido.id)
    }
    async fn atualizar_cartao(&self, pedido: &Pedido) -> Result<(), Falha> {
        self.registrar(self.falha_cartao, Envio::Cartao(pedido.id, pedido.estado))
    }
    async fn avisar(&self, usuario: i64, aviso: Aviso, _: &Pedido) -> Result<(), Falha> {
        self.registrar(self.falha_dm, Envio::Aviso(usuario, aviso))
    }
    async fn lembrar_pessoa(&self, usuario: i64, _: &Pedido) -> Result<(), Falha> {
        self.registrar(self.falha_dm, Envio::LembrouPessoa(usuario))
    }
    async fn lembrar_canal(&self, alvo: Alvo, _: &Pedido) -> Result<(), Falha> {
        self.registrar(self.falha_publicar, Envio::LembrouCanal(alvo))
    }
}

async fn banco() -> (TempDir, Repo) {
    let pasta = tempfile::tempdir().unwrap();
    let caminho = pasta.path().join("teste.db");
    let repo = Repo::abrir(caminho.to_str().unwrap()).await.unwrap();
    (pasta, repo)
}

fn agora() -> DateTime<Utc> {
    "2026-12-09T15:00:00Z".parse().unwrap()
}

fn areas() -> Vec<Area> {
    vec![Area {
        chave: "rh".into(),
        nome: "RH".into(),
        cargo_id: CARGO_RH,
        canal_id: 200,
    }]
}

fn novo() -> NovoPedido {
    NovoPedido {
        servidor_id: SERVIDOR,
        area: "rh".into(),
        canal_id: 200,
        solicitante_id: ANA,
        entrada: Entrada {
            titulo: "t".into(),
            descricao: "d".into(),
            prazo: None,
        },
        lembrar_em: None,
        criado_em: agora(),
    }
}

async fn criado(repo: &Repo, falso: &Falso) -> Pedido {
    let (pedido, _) = criar(repo, falso, &areas(), &[CARGO_RH], novo())
        .await
        .unwrap();
    falso.envios();
    pedido
}

fn da_area(id: i64) -> Ator {
    Ator {
        id,
        na_area: true,
        admin: false,
    }
}

async fn acao(
    repo: &Repo,
    falso: &Falso,
    id: i64,
    acao: Acao,
    ator: Ator,
) -> Result<Pedido, ErroAcao> {
    agir(repo, falso, Some(SERVIDOR), id, acao, ator, agora()).await
}

async fn estado(repo: &Repo, id: i64) -> Estado {
    repo.buscar(id).await.unwrap().unwrap().estado
}

#[tokio::test]
async fn criar_publica_e_grava_cartao() {
    let (_pasta, repo) = banco().await;
    let falso = Falso::default();
    let (pedido, dm) = criar(&repo, &falso, &areas(), &[CARGO_RH], novo())
        .await
        .unwrap();
    assert!(dm);
    assert_eq!(pedido.mensagem_id, Some(500 + pedido.id));
    assert_eq!(repo.buscar(pedido.id).await.unwrap(), Some(pedido.clone()));
    assert_eq!(
        falso.envios(),
        vec![
            Envio::Publicou(pedido.id),
            Envio::Aviso(ANA, Aviso::Confirmacao)
        ]
    );
}

#[tokio::test]
async fn falha_ao_publicar_remove_o_pedido() {
    let (_pasta, repo) = banco().await;
    let falso = Falso {
        falha_publicar: true,
        ..Default::default()
    };
    let erro = criar(&repo, &falso, &areas(), &[CARGO_RH], novo())
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroCriar::Publicacao));
    assert!(repo.listar(SERVIDOR, ANA, 0).await.unwrap().0.is_empty());
    assert!(falso.envios().is_empty());
}

#[tokio::test]
async fn dm_bloqueada_mantem_o_pedido_e_devolve_false() {
    let (_pasta, repo) = banco().await;
    let falso = Falso {
        falha_dm: true,
        ..Default::default()
    };
    let (pedido, dm) = criar(&repo, &falso, &areas(), &[CARGO_RH], novo())
        .await
        .unwrap();
    assert!(!dm);
    assert_eq!(estado(&repo, pedido.id).await, Estado::Aberto);
}

#[tokio::test]
async fn limite_nao_publica() {
    let (_pasta, repo) = banco().await;
    let falso = Falso::default();
    for _ in 0..10 {
        criado(&repo, &falso).await;
    }
    let erro = criar(&repo, &falso, &areas(), &[CARGO_RH], novo())
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroCriar::Limite));
    assert!(falso.envios().is_empty());
}

#[tokio::test]
async fn fora_da_equipe_nao_cria_nem_publica() {
    let (_pasta, repo) = banco().await;
    let falso = Falso::default();
    let erro = criar(&repo, &falso, &areas(), &[999], novo())
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroCriar::ForaDaEquipe));
    assert!(repo.listar(SERVIDOR, ANA, 0).await.unwrap().0.is_empty());
    assert!(falso.envios().is_empty());
}

#[tokio::test]
async fn fora_da_equipe_nao_lista() {
    let (_pasta, repo) = banco().await;
    let erro = listar(&repo, &areas(), &[], SERVIDOR, ANA, 0)
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroListar::ForaDaEquipe));
    let (itens, _) = listar(&repo, &areas(), &[CARGO_RH], SERVIDOR, ANA, 0)
        .await
        .unwrap();
    assert!(itens.is_empty());
}

#[tokio::test]
async fn acao_negada_nao_grava_nem_envia() {
    let (_pasta, repo) = banco().await;
    let falso = Falso::default();
    let pedido = criado(&repo, &falso).await;
    let fora = Ator {
        id: BIA,
        na_area: false,
        admin: false,
    };
    let erro = acao(&repo, &falso, pedido.id, Acao::Peguei, fora)
        .await
        .unwrap_err();
    assert!(matches!(erro, ErroAcao::Negado(Negado::SoArea)));
    assert_eq!(estado(&repo, pedido.id).await, Estado::Aberto);
    assert!(falso.envios().is_empty());
}

#[tokio::test]
async fn outro_servidor_e_inexistente() {
    let (_pasta, repo) = banco().await;
    let falso = Falso::default();
    let pedido = criado(&repo, &falso).await;
    for (servidor, id) in [(Some(999), pedido.id), (Some(SERVIDOR), 999)] {
        let erro = agir(
            &repo,
            &falso,
            servidor,
            id,
            Acao::Peguei,
            da_area(BIA),
            agora(),
        )
        .await
        .unwrap_err();
        assert!(matches!(erro, ErroAcao::Inexistente));
    }
    assert_eq!(estado(&repo, pedido.id).await, Estado::Aberto);
    assert!(falso.envios().is_empty());
}

#[tokio::test]
async fn dm_so_permite_cancelar() {
    let (_pasta, repo) = banco().await;
    let falso = Falso::default();
    let pedido = criado(&repo, &falso).await;
    let erro = agir(
        &repo,
        &falso,
        None,
        pedido.id,
        Acao::Peguei,
        da_area(BIA),
        agora(),
    )
    .await
    .unwrap_err();
    assert!(matches!(erro, ErroAcao::Inexistente));
    let dona = Ator {
        id: ANA,
        na_area: false,
        admin: false,
    };
    let cancelado = agir(
        &repo,
        &falso,
        None,
        pedido.id,
        Acao::Cancelar,
        dona,
        agora(),
    )
    .await
    .unwrap();
    assert_eq!(cancelado.estado, Estado::Cancelado);
}

#[tokio::test]
async fn clique_atrasado_atualiza_o_cartao() {
    let (_pasta, repo) = banco().await;
    let falso = Falso::default();
    let pedido = criado(&repo, &falso).await;
    acao(&repo, &falso, pedido.id, Acao::Peguei, da_area(BIA))
        .await
        .unwrap();
    falso.envios();
    let erro = acao(&repo, &falso, pedido.id, Acao::Peguei, da_area(3))
        .await
        .unwrap_err();
    assert!(matches!(
        erro,
        ErroAcao::Negado(Negado::EstadoMudou(Estado::EmAndamento))
    ));
    assert_eq!(
        falso.envios(),
        vec![Envio::Cartao(pedido.id, Estado::EmAndamento)]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn peguei_simultaneo_tem_um_vencedor() {
    let (_pasta, repo) = banco().await;
    let falso = std::sync::Arc::new(Falso::default());
    let pedido = criado(&repo, &falso).await;
    let tarefas: Vec<_> = (10..30)
        .map(|quem| {
            let (repo, falso) = (repo.clone(), falso.clone());
            let id = pedido.id;
            tokio::spawn(async move { acao(&repo, &falso, id, Acao::Peguei, da_area(quem)).await })
        })
        .collect();
    let mut vencedores = 0;
    for tarefa in tarefas {
        match tarefa.await.unwrap() {
            Ok(_) => vencedores += 1,
            Err(erro) => assert!(
                matches!(
                    erro,
                    ErroAcao::Negado(Negado::EstadoMudou(Estado::EmAndamento))
                ),
                "{erro:?}"
            ),
        }
    }
    assert_eq!(vencedores, 1);
}

#[tokio::test]
async fn falha_no_cartao_ou_na_dm_mantem_o_estado() {
    let (_pasta, repo) = banco().await;
    let pedido = criado(&repo, &Falso::default()).await;
    let quebrado = Falso {
        falha_cartao: true,
        falha_dm: true,
        ..Default::default()
    };
    let pego = acao(&repo, &quebrado, pedido.id, Acao::Peguei, da_area(BIA))
        .await
        .unwrap();
    assert_eq!(pego.estado, Estado::EmAndamento);
    assert_eq!(estado(&repo, pedido.id).await, Estado::EmAndamento);
}

#[tokio::test]
async fn cada_mudanca_envia_os_avisos_certos() {
    let (_pasta, repo) = banco().await;
    let falso = Falso::default();
    let pedido = criado(&repo, &falso).await;
    let passos = [
        (Acao::Peguei, BIA, Estado::EmAndamento, Aviso::Pego),
        (Acao::Soltar, BIA, Estado::Aberto, Aviso::Solto),
        (Acao::Peguei, BIA, Estado::EmAndamento, Aviso::Pego),
        (Acao::Feito, BIA, Estado::Feito, Aviso::Feito),
    ];
    for (passo, quem, para, aviso) in passos {
        acao(&repo, &falso, pedido.id, passo, da_area(quem))
            .await
            .unwrap();
        assert_eq!(
            falso.envios(),
            vec![Envio::Cartao(pedido.id, para), Envio::Aviso(ANA, aviso)]
        );
    }
}

fn com_lembrete() -> NovoPedido {
    let mut pedido = novo();
    pedido.entrada.prazo = NaiveDate::from_ymd_opt(2026, 12, 20);
    pedido.lembrar_em = Some(agora() + Duration::hours(1));
    pedido
}

async fn criado_com_lembrete(repo: &Repo) -> Pedido {
    let falso = Falso::default();
    let (pedido, _) = criar(repo, &falso, &areas(), &[CARGO_RH], com_lembrete())
        .await
        .unwrap();
    pedido
}

fn na_hora() -> DateTime<Utc> {
    agora() + Duration::hours(2)
}

async fn lembretes(repo: &Repo, falso: &Falso, quando: DateTime<Utc>) -> Vec<Envio> {
    enviar_lembretes(repo, falso, quando, &mut Memoria::default())
        .await
        .unwrap();
    falso.envios()
}

#[tokio::test]
async fn republica_pedido_sem_cartao() {
    let (_pasta, repo) = banco().await;
    // Uma queda depois de gravar e antes de publicar.
    let pendente = repo.inserir(&novo()).await.unwrap().unwrap();
    let falso = Falso::default();
    republicar_pendentes(
        &repo,
        &falso,
        agora() + Duration::seconds(1),
        &mut Memoria::default(),
    )
    .await
    .unwrap();
    assert_eq!(falso.envios(), vec![Envio::Publicou(pendente.id)]);
    let gravado = repo.buscar(pendente.id).await.unwrap().unwrap();
    assert_eq!(gravado.mensagem_id, Some(500 + pendente.id));
    republicar_pendentes(
        &repo,
        &falso,
        agora() + Duration::seconds(1),
        &mut Memoria::default(),
    )
    .await
    .unwrap();
    assert!(falso.envios().is_empty());
}

#[tokio::test]
async fn falha_ao_republicar_mantem_o_pedido() {
    let (_pasta, repo) = banco().await;
    let pendente = repo.inserir(&novo()).await.unwrap().unwrap();
    let falso = Falso {
        falha_publicar: true,
        ..Default::default()
    };
    republicar_pendentes(
        &repo,
        &falso,
        agora() + Duration::seconds(1),
        &mut Memoria::default(),
    )
    .await
    .unwrap();
    assert_eq!(estado(&repo, pendente.id).await, Estado::Aberto);
}

#[tokio::test]
async fn aberto_lembra_o_cargo() {
    let (_pasta, repo) = banco().await;
    criado_com_lembrete(&repo).await;
    let falso = Falso::default();
    assert!(lembretes(&repo, &falso, agora()).await.is_empty());
    assert_eq!(
        lembretes(&repo, &falso, na_hora()).await,
        vec![Envio::LembrouCanal(Alvo::Cargo)]
    );
}

#[tokio::test]
async fn em_andamento_lembra_o_responsavel() {
    let (_pasta, repo) = banco().await;
    let pedido = criado_com_lembrete(&repo).await;
    let falso = Falso::default();
    acao(&repo, &falso, pedido.id, Acao::Peguei, da_area(BIA))
        .await
        .unwrap();
    falso.envios();
    assert_eq!(
        lembretes(&repo, &falso, na_hora()).await,
        vec![Envio::LembrouPessoa(BIA)]
    );
}

#[tokio::test]
async fn dm_bloqueada_usa_o_canal() {
    let (_pasta, repo) = banco().await;
    let pedido = criado_com_lembrete(&repo).await;
    acao(
        &repo,
        &Falso::default(),
        pedido.id,
        Acao::Peguei,
        da_area(BIA),
    )
    .await
    .unwrap();
    let falso = Falso {
        falha_dm: true,
        ..Default::default()
    };
    assert_eq!(
        lembretes(&repo, &falso, na_hora()).await,
        vec![Envio::LembrouCanal(Alvo::Pessoa(BIA))]
    );
}

#[tokio::test]
async fn lembra_uma_vez_so() {
    let (_pasta, repo) = banco().await;
    criado_com_lembrete(&repo).await;
    let falso = Falso::default();
    assert_eq!(lembretes(&repo, &falso, na_hora()).await.len(), 1);
    assert!(lembretes(&repo, &falso, na_hora()).await.is_empty());
}

#[tokio::test]
async fn falha_no_envio_tenta_de_novo() {
    let (_pasta, repo) = banco().await;
    criado_com_lembrete(&repo).await;
    let quebrado = Falso {
        falha_publicar: true,
        ..Default::default()
    };
    assert!(lembretes(&repo, &quebrado, na_hora()).await.is_empty());
    assert_eq!(
        lembretes(&repo, &Falso::default(), na_hora()).await.len(),
        1
    );
}

#[tokio::test]
async fn envia_atrasado_se_o_prazo_nao_passou() {
    let (_pasta, repo) = banco().await;
    criado_com_lembrete(&repo).await;
    let falso = Falso::default();
    // Bot desligado por dias: no dia do prazo ainda envia.
    let no_prazo = "2026-12-20T20:00:00Z".parse().unwrap();
    assert_eq!(lembretes(&repo, &falso, no_prazo).await.len(), 1);

    criado_com_lembrete(&repo).await;
    let depois = "2026-12-21T12:00:00Z".parse().unwrap();
    assert!(lembretes(&repo, &falso, depois).await.is_empty());
}

/// Faz o SQLite recusar uma gravação, como com o disco cheio.
async fn sabotar(pasta: &TempDir, comando: &'static str) {
    let url = format!("sqlite://{}", pasta.path().join("teste.db").display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::query(comando).execute(&pool).await.unwrap();
    pool.close().await;
}

#[tokio::test]
async fn falha_ao_marcar_nao_repete_o_lembrete() {
    let (pasta, repo) = banco().await;
    criado_com_lembrete(&repo).await;
    criado_com_lembrete(&repo).await;
    sabotar(
        &pasta,
        "CREATE TRIGGER falha BEFORE UPDATE OF lembrete_enviado_em ON pedidos
         BEGIN SELECT RAISE(ABORT, 'disco cheio'); END",
    )
    .await;
    let falso = Falso::default();
    let mut memoria = Memoria::default();
    for _ in 0..3 {
        enviar_lembretes(&repo, &falso, na_hora(), &mut memoria)
            .await
            .unwrap();
    }
    // Um por pedido: a falha do primeiro não bloqueia o segundo nem repete.
    assert_eq!(falso.envios().len(), 2);

    sabotar(&pasta, "DROP TRIGGER falha").await;
    enviar_lembretes(&repo, &falso, na_hora(), &mut memoria)
        .await
        .unwrap();
    assert!(falso.envios().is_empty());
    assert!(repo.lembretes_vencidos(na_hora()).await.unwrap().is_empty());
}

#[tokio::test]
async fn falha_ao_gravar_o_cartao_nao_republica() {
    let (pasta, repo) = banco().await;
    repo.inserir(&novo()).await.unwrap().unwrap();
    repo.inserir(&novo()).await.unwrap().unwrap();
    sabotar(
        &pasta,
        "CREATE TRIGGER falha BEFORE UPDATE OF mensagem_id ON pedidos
         BEGIN SELECT RAISE(ABORT, 'disco cheio'); END",
    )
    .await;
    let falso = Falso::default();
    let mut memoria = Memoria::default();
    let depois = agora() + Duration::seconds(1);
    for _ in 0..3 {
        republicar_pendentes(&repo, &falso, depois, &mut memoria)
            .await
            .unwrap();
    }
    assert_eq!(falso.envios().len(), 2);

    sabotar(&pasta, "DROP TRIGGER falha").await;
    republicar_pendentes(&repo, &falso, depois, &mut memoria)
        .await
        .unwrap();
    assert!(falso.envios().is_empty());
    assert!(repo.sem_cartao(depois).await.unwrap().is_empty());
}
