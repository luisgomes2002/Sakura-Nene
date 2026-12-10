//! Interações de verdade contra um Discord falso que só anota o que recebeu.

use std::sync::{Arc, Mutex};

use poise::serenity_prelude::{ApplicationId, Http, HttpBuilder, Interaction, Permissions};
use sakura_nene::comunicado::dominio::{Destinatario, Destino};
use sakura_nene::comunicado::entrada::Entrada;
use sakura_nene::comunicado::repo::{Comunicados, Novo};
use sakura_nene::config::Config;
use sakura_nene::discord::{eventos, Dados};
use sakura_nene::pedido::repo::Repo;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

type Pedidos = Arc<Mutex<Vec<(String, Value)>>>;

/// Aceita uma resposta inicial por interação, como o Discord.
async fn discord_falso() -> (String, Pedidos) {
    let escuta = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endereco = format!("http://{}", escuta.local_addr().unwrap());
    let recebidos: Pedidos = Arc::default();
    let copia = recebidos.clone();
    tokio::spawn(async move {
        loop {
            let (mut conexao, _) = escuta.accept().await.unwrap();
            let recebidos = copia.clone();
            tokio::spawn(async move {
                let mut lido = Vec::new();
                loop {
                    let mut pedaco = [0u8; 4096];
                    let n = conexao.read(&mut pedaco).await.unwrap_or(0);
                    lido.extend_from_slice(&pedaco[..n]);
                    let texto = String::from_utf8_lossy(&lido).into_owned();
                    let Some((cabecalho, corpo)) = texto.split_once("\r\n\r\n") else {
                        if n == 0 {
                            return;
                        }
                        continue;
                    };
                    let tamanho = cabecalho
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if corpo.len() < tamanho && n > 0 {
                        continue;
                    }
                    let caminho = cabecalho.split_whitespace().nth(1).unwrap_or("").to_owned();
                    let valor = serde_json::from_str(corpo).unwrap_or(Value::Null);
                    let repetida = {
                        let mut recebidos = recebidos.lock().unwrap();
                        let repetida = caminho.ends_with("/callback")
                            && recebidos.iter().any(|(c, _)| c == &caminho);
                        recebidos.push((caminho, valor));
                        repetida
                    };
                    let status = if repetida {
                        "400 Bad Request"
                    } else {
                        "204 No Content"
                    };
                    let resposta = format!(
                        "HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                    );
                    let _ = conexao.write_all(resposta.as_bytes()).await;
                    return;
                }
            });
        }
    });
    (endereco, recebidos)
}

fn config() -> Config {
    Config::ler(
        "servidor_id = 100\nbanco = \"x.db\"\ncanal_avisos_id = 900\n[[areas]]\nchave = \"rh\"\nnome = \"RH\"\n\
         cargo_id = 10\ncanal_id = 200\n",
    )
    .unwrap()
}

fn envio_da_recusa() -> Interaction {
    serde_json::from_value(json!({
        "id": "900", "application_id": "1", "type": 5, "token": "tok", "version": 1,
        "guild_id": "100", "channel_id": "200", "locale": "pt-BR", "entitlements": [], "attachment_size_limit": 10000000,
        "member": {
            "user": {"id": "2", "username": "bia", "discriminator": "0", "avatar": null},
            "roles": ["10"], "joined_at": "2026-01-01T00:00:00Z", "deaf": false,
            "mute": false, "flags": 0, "permissions": "0"
        },
        "data": {
            "custom_id": "pedido:form-recusar:1",
            "components": [{"type": 1, "components": [
                {"type": 4, "custom_id": "motivo", "value": "sem tempo"}
            ]}]
        }
    }))
    .unwrap()
}

async fn cliente() -> (Arc<Http>, Pedidos) {
    let (endereco, recebidos) = discord_falso().await;
    let http = Arc::new(
        HttpBuilder::new("token-de-teste")
            .application_id(ApplicationId::new(1))
            .proxy(endereco)
            .ratelimiter_disabled(true)
            .build(),
    );
    (http, recebidos)
}

async fn dados() -> (tempfile::TempDir, Dados) {
    let pasta = tempfile::tempdir().unwrap();
    let arquivo = pasta.path().join("teste.db");
    let repo = Repo::abrir(arquivo.to_str().unwrap()).await.unwrap();
    let dados = Dados {
        config: config(),
        repo,
    };
    (pasta, dados)
}

/// Clique num botão ou escolha num menu, vindo do canal 200.
fn clique(servidor: &str, cargo: &str, mensagem: &str, data: Value) -> Interaction {
    let usuario = json!({"id": "2", "username": "bia", "discriminator": "0", "avatar": null});
    serde_json::from_value(json!({
        "id": "900", "application_id": "1", "type": 3, "token": "tok", "version": 1,
        "guild_id": servidor, "channel_id": "200", "locale": "pt-BR", "entitlements": [],
        "attachment_size_limit": 10000000, "chat_input_application_command": null,
        "member": {
            "user": usuario, "roles": [cargo], "joined_at": "2026-01-01T00:00:00Z",
            "deaf": false, "mute": false, "flags": 0, "permissions": "0"
        },
        "message": {
            "id": mensagem, "channel_id": "200", "author": usuario, "content": "",
            "timestamp": "2026-01-01T00:00:00Z", "edited_timestamp": null, "tts": false,
            "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
            "embeds": [], "pinned": false, "type": 0
        },
        "data": data
    }))
    .unwrap()
}

fn botao(custom_id: &str) -> Value {
    json!({"custom_id": custom_id, "component_type": 2})
}

#[tokio::test]
async fn quem_nao_e_da_equipe_nao_abre_o_formulario() {
    let (_pasta, dados) = dados().await;
    let (http, recebidos) = cliente().await;
    let menu = json!({"custom_id": "comunicado:destino", "component_type": 3, "values": ["*"]});

    let _ = eventos::tratar_interacao(&http, &clique("100", "99", "1", menu.clone()), &dados).await;
    let (_, corpo) = recebidos.lock().unwrap().last().unwrap().clone();
    assert_eq!(corpo["type"], 4, "mensagem, não formulário: {corpo}");
    assert!(corpo["data"]["content"]
        .as_str()
        .unwrap()
        .contains("Só a equipe"));

    recebidos.lock().unwrap().clear();
    let _ = eventos::tratar_interacao(&http, &clique("100", "10", "1", menu), &dados).await;
    let (_, corpo) = recebidos.lock().unwrap().last().unwrap().clone();
    assert_eq!(corpo["type"], 9, "formulário: {corpo}");
    assert_eq!(corpo["data"]["custom_id"], "comunicado:form:*");
}

/// Cancelar de novo não pode deixar os botões na mensagem de quem falta.
#[tokio::test]
async fn cancelar_ja_cancelado_tira_os_botoes() {
    let (_pasta, dados) = dados().await;
    let (http, recebidos) = cliente().await;
    let repo = com_comunicado(&dados).await;
    repo.cancelar(1, chrono::Utc::now()).await.unwrap();

    let cancelar = clique("100", "10", "300", botao("comunicado:cancelar:1"));
    let _ = eventos::tratar_interacao(&http, &como_administrador(cancelar), &dados).await;

    let recebidos = recebidos.lock().unwrap();
    assert!(
        recebidos.iter().any(|(caminho, corpo)| {
            caminho.ends_with("/messages/@original") && corpo["components"] == json!([])
        }),
        "{recebidos:?}"
    );
}

/// Um comunicado para `rh`, com o cartão na mensagem 300 e a pessoa 2 como destinatária.
async fn com_comunicado(dados: &Dados) -> Comunicados {
    let repo = Comunicados::novo(&dados.repo);
    let novo = Novo {
        servidor_id: 100,
        destino: Destino::Areas(vec!["rh".into()]),
        autor_id: 1,
        entrada: Entrada {
            titulo: "t".into(),
            texto: "x".into(),
        },
        canais: vec![200],
        destinatarios: vec![Destinatario {
            usuario_id: 2,
            canal_id: 200,
        }],
        criado_em: chrono::Utc::now(),
    };
    repo.inserir(&novo).await.unwrap().unwrap();
    repo.gravar_cartao(1, 200, 300).await.unwrap();
    repo
}

#[tokio::test]
async fn li_de_outro_servidor_e_recusado() {
    let (_pasta, dados) = dados().await;
    let (http, recebidos) = cliente().await;
    let repo = com_comunicado(&dados).await;

    let li = clique("555", "10", "300", botao("comunicado:li:1"));
    let _ = eventos::tratar_interacao(&http, &li, &dados).await;

    assert_eq!(repo.buscar(1).await.unwrap().unwrap().lidos, 0);
    let (_, corpo) = recebidos.lock().unwrap().last().unwrap().clone();
    assert!(corpo["data"]["content"]
        .as_str()
        .unwrap()
        .contains("Não atendo"));
}

#[tokio::test]
async fn li_em_cartao_repetido_redesenha_o_clicado() {
    let (_pasta, dados) = dados().await;
    let (http, recebidos) = cliente().await;
    let repo = com_comunicado(&dados).await;

    let li = clique("100", "10", "301", botao("comunicado:li:1"));
    let _ = eventos::tratar_interacao(&http, &li, &dados).await;

    assert_eq!(repo.buscar(1).await.unwrap().unwrap().lidos, 1);
    let caminhos: Vec<String> = recebidos
        .lock()
        .unwrap()
        .iter()
        .map(|(caminho, _)| caminho.clone())
        .collect();
    for mensagem in ["300", "301"] {
        let fim = format!("/channels/200/messages/{mensagem}");
        assert!(caminhos.iter().any(|c| c.ends_with(&fim)), "{caminhos:?}");
    }
}

#[tokio::test]
async fn quem_falta_so_para_autor_ou_administrador() {
    let (_pasta, dados) = dados().await;
    let (http, recebidos) = cliente().await;
    com_comunicado(&dados).await;
    let seguimentos = || -> Vec<Value> {
        let mut recebidos = recebidos.lock().unwrap();
        recebidos
            .drain(..)
            .filter(|(caminho, _)| caminho.contains("/webhooks/"))
            .map(|(_, corpo)| corpo)
            .collect()
    };

    // A pessoa 2 não enviou o comunicado 1 e não é administradora.
    let ver = clique("100", "10", "300", botao("comunicado:ver:1"));
    let _ = eventos::tratar_interacao(&http, &ver, &dados).await;
    let negada = seguimentos()[0].clone();
    assert!(negada["content"]
        .as_str()
        .unwrap()
        .contains("Só quem enviou"));
    assert_eq!(negada["embeds"], json!([]), "{negada}");
    assert_eq!(negada["allowed_mentions"]["parse"], json!([]), "{negada}");

    let como_admin = como_administrador(ver);
    let _ = eventos::tratar_interacao(&http, &como_admin, &dados).await;
    let lista = seguimentos()[0].clone();
    assert_eq!(lista["flags"], json!(64), "só para quem clicou");
    assert!(lista.to_string().contains("Quem falta ler"), "{lista}");
}

fn como_administrador(mut interacao: Interaction) -> Interaction {
    if let Interaction::Component(clique) = &mut interacao {
        if let Some(membro) = &mut clique.member {
            membro.permissions = Some(Permissions::ADMINISTRATOR);
        }
    }
    interacao
}

#[tokio::test]
async fn erro_depois_de_um_formulario_ainda_responde_a_pessoa() {
    let pasta = tempfile::tempdir().unwrap();
    let arquivo = pasta.path().join("teste.db");
    let repo = Repo::abrir(arquivo.to_str().unwrap()).await.unwrap();
    // Banco quebrado: qualquer leitura de pedido falha.
    let url = format!("sqlite://{}", arquivo.display());
    let pool = sqlx::SqlitePool::connect(&url).await.unwrap();
    sqlx::query("ALTER TABLE pedidos RENAME TO sumiu")
        .execute(&pool)
        .await
        .unwrap();

    let (endereco, recebidos) = discord_falso().await;
    let http = Arc::new(
        HttpBuilder::new("token-de-teste")
            .application_id(ApplicationId::new(1))
            .proxy(endereco)
            .ratelimiter_disabled(true)
            .build(),
    );
    let dados = Dados {
        config: config(),
        repo,
    };

    let _ = eventos::tratar_interacao(&http, &envio_da_recusa(), &dados).await;

    let recebidos = recebidos.lock().unwrap();
    let (caminho, corpo) = recebidos.last().expect("nada chegou ao Discord falso");
    assert!(caminho.contains("/webhooks/1/tok"), "{recebidos:?}");
    assert!(corpo["content"]
        .as_str()
        .unwrap()
        .contains("Algo deu errado"));
    assert_eq!(corpo["flags"], json!(64), "só para quem agiu");
}
