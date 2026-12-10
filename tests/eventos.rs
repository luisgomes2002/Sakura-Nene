//! Interações de verdade contra um Discord falso que só anota o que recebeu.

use std::sync::{Arc, Mutex};

use poise::serenity_prelude::{ApplicationId, HttpBuilder, Interaction};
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
