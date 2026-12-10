//! Um Discord falso em HTTP: anota o que recebeu e responde como o de verdade.

#![allow(dead_code)] // cada arquivo de teste usa uma parte

use std::sync::{Arc, Mutex};

use poise::serenity_prelude::{ApplicationId, Http, HttpBuilder, Interaction};
use sakura_nene::config::Config;
use sakura_nene::discord::{events, BotData};
use sakura_nene::request::repo::Repo;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// (`"MÉTODO caminho"`, corpo).
pub type Received = Arc<Mutex<Vec<(String, Value)>>>;

/// Servidor 100, canal de avisos 900, área `rh` com cargo 10 e canal 200.
pub fn config() -> Config {
    Config::parse(
        "servidor_id = 100\nbanco = \"x.db\"\ncanal_avisos_id = 900\n[[areas]]\nchave = \"rh\"\n\
         nome = \"RH\"\ncargo_id = 10\ncanal_id = 200\n",
    )
    .unwrap()
}

pub async fn data() -> (TempDir, BotData) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("teste.db");
    let repo = Repo::open(file.to_str().unwrap()).await.unwrap();
    let data = BotData {
        config: config(),
        repo,
    };
    (folder, data)
}

pub async fn client() -> (Arc<Http>, Received) {
    client_with_members(vec![]).await
}

/// `members`: (id, cargo) que a leitura de membros devolve.
pub async fn client_with_members(members: Vec<(u64, u64)>) -> (Arc<Http>, Received) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let received: Received = Arc::default();
    let copy = received.clone();
    let members = Arc::new(members);
    tokio::spawn(async move {
        loop {
            let (connection, _) = listener.accept().await.unwrap();
            tokio::spawn(serve(connection, copy.clone(), members.clone()));
        }
    });
    let http = Arc::new(
        HttpBuilder::new("token-de-teste")
            .application_id(ApplicationId::new(1))
            .proxy(address)
            .ratelimiter_disabled(true)
            .build(),
    );
    (http, received)
}

async fn serve(mut connection: TcpStream, received: Received, members: Arc<Vec<(u64, u64)>>) {
    let Some((method, path, body)) = read_request(&mut connection).await else {
        return;
    };
    let (status, reply) = {
        let mut received = received.lock().unwrap();
        let line = format!("{method} {path}");
        // O Discord aceita uma única primeira resposta por interação.
        let repeated = path.ends_with("/callback") && received.iter().any(|(l, _)| l == &line);
        received.push((line, body));
        if repeated {
            ("400 Bad Request", String::new())
        } else {
            answer(&method, &path, received.len(), &members)
        }
    };
    let response = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
         connection: close\r\n\r\n{reply}",
        reply.len()
    );
    let _ = connection.write_all(response.as_bytes()).await;
}

async fn read_request(connection: &mut TcpStream) -> Option<(String, String, Value)> {
    let mut buffer = Vec::new();
    loop {
        let mut chunk = [0u8; 4096];
        let n = connection.read(&mut chunk).await.unwrap_or(0);
        buffer.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buffer).into_owned();
        let Some((header, body)) = text.split_once("\r\n\r\n") else {
            if n == 0 {
                return None;
            }
            continue;
        };
        let length = header
            .lines()
            .find_map(|l| {
                l.to_lowercase()
                    .strip_prefix("content-length:")
                    .and_then(|v| v.trim().parse::<usize>().ok())
            })
            .unwrap_or(0);
        if body.len() < length && n > 0 {
            continue;
        }
        let mut words = header.split_whitespace();
        let method = words.next()?.to_owned();
        let path = words.next()?.to_owned();
        return Some((
            method,
            path,
            serde_json::from_str(body).unwrap_or(Value::Null),
        ));
    }
}

fn user(id: u64) -> Value {
    json!({"id": id.to_string(), "username": "u", "discriminator": "0", "avatar": null})
}

fn message(id: usize, channel: &str) -> String {
    json!({
        "id": id.to_string(), "channel_id": channel, "author": user(1), "content": "",
        "timestamp": "2026-01-01T00:00:00Z", "edited_timestamp": null, "tts": false,
        "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
        "embeds": [], "pinned": false, "type": 0
    })
    .to_string()
}

/// Página de membros: respeita `limit` e `after`.
fn member_page(path: &str, members: &[(u64, u64)]) -> String {
    let parameter = |name: &str| {
        path.split(['?', '&'])
            .find_map(|part| part.strip_prefix(name)?.parse::<u64>().ok())
    };
    let after = parameter("after=").unwrap_or(0);
    let limit = parameter("limit=").unwrap_or(1000) as usize;
    let page: Vec<Value> = members
        .iter()
        .filter(|(id, _)| *id > after)
        .take(limit)
        .map(|&(id, role)| {
            json!({
                "user": user(id), "roles": [role.to_string()], "guild_id": "100",
                "joined_at": "2026-01-01T00:00:00Z", "deaf": false, "mute": false, "flags": 0
            })
        })
        .collect();
    Value::Array(page).to_string()
}

fn answer(
    method: &str,
    path: &str,
    sequence: usize,
    members: &[(u64, u64)],
) -> (&'static str, String) {
    let parts: Vec<&str> = path.split('?').next().unwrap_or("").split('/').collect();
    let id = 5000 + sequence;
    let body = match (method, parts.as_slice()) {
        ("GET", [.., "members"]) => member_page(path, members),
        ("POST", [.., "users", "@me", "channels"]) => {
            json!({"id": "7000", "type": 1, "recipients": [user(2)], "last_message_id": null})
                .to_string()
        }
        ("POST" | "PATCH", [.., "channels", channel, "messages"]) => message(id, channel),
        ("PATCH", [.., "channels", channel, "messages", _]) => message(id, channel),
        ("POST" | "PATCH", _) if path.contains("/webhooks/") => message(id, "200"),
        _ => return ("204 No Content", String::new()),
    };
    ("200 OK", body)
}

fn member(roles: &str) -> Value {
    json!({
        "user": user(2), "roles": [roles], "joined_at": "2026-01-01T00:00:00Z",
        "deaf": false, "mute": false, "flags": 0, "permissions": "0"
    })
}

fn envelope(kind: u8, data: Value) -> Value {
    json!({
        "id": "900", "application_id": "1", "type": kind, "token": "tok", "version": 1,
        "channel_id": "200", "locale": "pt-BR", "entitlements": [],
        "attachment_size_limit": 10000000, "data": data
    })
}

fn component(message_id: &str, data: Value) -> Value {
    let mut value = envelope(3, data);
    value["message"] = serde_json::from_str(&message(1, "200")).unwrap();
    value["message"]["id"] = json!(message_id);
    value
}

/// Clique num botão ou escolha num menu, no canal 200, pela pessoa 2 com o cargo `role`.
pub fn click(server: &str, role: &str, message_id: &str, data: Value) -> Interaction {
    let mut value = component(message_id, data);
    value["guild_id"] = json!(server);
    value["member"] = member(role);
    serde_json::from_value(value).unwrap()
}

/// Clique numa mensagem direta: sem servidor e sem cargos.
pub fn dm_click(custom_id: &str) -> Interaction {
    let mut value = component("1", button(custom_id));
    value["user"] = user(2);
    serde_json::from_value(value).unwrap()
}

pub fn button(custom_id: &str) -> Value {
    json!({"custom_id": custom_id, "component_type": 2})
}

/// Envio de um formulário pela pessoa 2, com o cargo `role`.
pub fn form(role: &str, custom_id: &str, fields: &[(&str, &str)]) -> Interaction {
    let rows: Vec<Value> = fields
        .iter()
        .map(|(id, value)| {
            json!({"type": 1, "components": [{"type": 4, "custom_id": id, "value": value}]})
        })
        .collect();
    let mut value = envelope(5, json!({"custom_id": custom_id, "components": rows}));
    value["guild_id"] = json!("100");
    value["member"] = member(role);
    serde_json::from_value(value).unwrap()
}

/// Faz a interação e devolve só o que ela mandou ao Discord.
pub async fn perform(
    http: &Arc<Http>,
    received: &Received,
    data: &BotData,
    interaction: &Interaction,
) -> Vec<(String, Value)> {
    // O falso só aceita uma primeira resposta por interação.
    received.lock().unwrap().clear();
    events::handle_interaction(http, interaction, data)
        .await
        .unwrap();
    std::mem::take(&mut *received.lock().unwrap())
}

/// O texto das respostas que só a pessoa vê.
pub fn replies(sent: &[(String, Value)]) -> String {
    sent.iter()
        .filter(|(line, _)| line.contains("/webhooks/"))
        .filter_map(|(_, body)| body["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn posted_in(sent: &[(String, Value)], channel: u64) -> usize {
    let end = format!("/channels/{channel}/messages");
    sent.iter()
        .filter(|(line, _)| line.starts_with("POST ") && line.ends_with(&end))
        .count()
}
