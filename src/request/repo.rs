//! Acesso ao SQLite. Cada mudança é um único comando, para dois cliques não vencerem juntos.

use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqliteRow};
use sqlx::Row;

use super::domain::{Change, Request, State, OPEN_LIMIT};
use super::input::{today, Input};

pub const ITEMS_PER_PAGE: i64 = 5;

pub struct NewRequest {
    pub server_id: i64,
    pub area: String,
    pub channel_id: i64,
    pub requester_id: i64,
    pub input: Input,
    pub remind_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct Repo {
    pool: SqlitePool,
}

impl Repo {
    pub async fn open(path: &str) -> sqlx::Result<Repo> {
        let choices = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePool::connect_with(choices).await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Repo { pool })
    }

    /// O mesmo banco guarda os comunicados.
    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// `None` quando a pessoa já está no limite de pedidos não encerrados.
    pub async fn insert(&self, new_item: &NewRequest) -> sqlx::Result<Option<Request>> {
        let row = sqlx::query(
            "INSERT INTO pedidos (servidor_id, area, titulo, descricao, prazo, solicitante_id,
                                  canal_id, lembrar_em, criado_em, atualizado_em)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9
             WHERE (SELECT COUNT(*) FROM pedidos
                    WHERE solicitante_id = ?6 AND estado IN ('aberto', 'andamento')) < ?10
             RETURNING *",
        )
        .bind(new_item.server_id)
        .bind(&new_item.area)
        .bind(&new_item.input.title)
        .bind(&new_item.input.description)
        .bind(new_item.input.deadline)
        .bind(new_item.requester_id)
        .bind(new_item.channel_id)
        .bind(new_item.remind_at.map(|moment| moment.timestamp()))
        .bind(new_item.created_at.timestamp())
        .bind(OPEN_LIMIT)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(read_request).transpose()
    }

    pub async fn find(&self, id: i64) -> sqlx::Result<Option<Request>> {
        let row = sqlx::query("SELECT * FROM pedidos WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(read_request).transpose()
    }

    /// `None` quando o pedido já não está no estado em que a mudança foi decidida.
    pub async fn apply(
        &self,
        id: i64,
        change: &Change,
        now: DateTime<Utc>,
    ) -> sqlx::Result<Option<Request>> {
        let row = sqlx::query(
            "UPDATE pedidos
             SET estado = ?, responsavel_id = ?, motivo_recusa = ?, atualizado_em = ?
             WHERE id = ? AND estado = ? AND responsavel_id IS ?
             RETURNING *",
        )
        .bind(change.to.code())
        .bind(change.assignee_after)
        .bind(&change.reason)
        .bind(now.timestamp())
        .bind(id)
        .bind(change.from.code())
        .bind(change.assignee_before)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(read_request).transpose()
    }

    pub async fn save_card(&self, id: i64, message_id: i64) -> sqlx::Result<()> {
        sqlx::query("UPDATE pedidos SET mensagem_id = ? WHERE id = ?")
            .bind(message_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn remove_without_card(&self, id: i64) -> sqlx::Result<()> {
        sqlx::query("DELETE FROM pedidos WHERE id = ? AND mensagem_id IS NULL")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Não encerrados que a pessoa abriu ou pegou. O `bool` diz se há próxima página.
    pub async fn list(
        &self,
        server_id: i64,
        user_id: i64,
        page: u32,
    ) -> sqlx::Result<(Vec<Request>, bool)> {
        // Pede um a mais para saber se há próxima página.
        let rows = sqlx::query(
            "SELECT * FROM pedidos
             WHERE servidor_id = ?1 AND estado IN ('aberto', 'andamento')
               AND (solicitante_id = ?2 OR responsavel_id = ?2)
             ORDER BY id DESC LIMIT ?3 OFFSET ?4",
        )
        .bind(server_id)
        .bind(user_id)
        .bind(ITEMS_PER_PAGE + 1)
        .bind(i64::from(page) * ITEMS_PER_PAGE)
        .fetch_all(&self.pool)
        .await?;
        let mut requests = read_requests(&rows)?;
        let has_next = requests.len() as i64 > ITEMS_PER_PAGE;
        requests.truncate(ITEMS_PER_PAGE as usize);
        Ok((requests, has_next))
    }

    pub async fn without_card(&self, created_before: DateTime<Utc>) -> sqlx::Result<Vec<Request>> {
        let rows = sqlx::query(
            "SELECT * FROM pedidos
             WHERE mensagem_id IS NULL AND estado IN ('aberto', 'andamento') AND criado_em < ?
             ORDER BY id",
        )
        .bind(created_before.timestamp())
        .fetch_all(&self.pool)
        .await?;
        read_requests(&rows)
    }

    pub async fn due_reminders(&self, now: DateTime<Utc>) -> sqlx::Result<Vec<Request>> {
        let rows = sqlx::query(
            "SELECT * FROM pedidos
             WHERE lembrete_enviado_em IS NULL AND lembrar_em <= ?
               AND estado IN ('aberto', 'andamento') AND prazo >= ?
             ORDER BY id",
        )
        .bind(now.timestamp())
        .bind(today(now))
        .fetch_all(&self.pool)
        .await?;
        read_requests(&rows)
    }

    pub async fn mark_reminded(&self, id: i64, now: DateTime<Utc>) -> sqlx::Result<()> {
        sqlx::query("UPDATE pedidos SET lembrete_enviado_em = ? WHERE id = ?")
            .bind(now.timestamp())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

fn read_requests(rows: &[SqliteRow]) -> sqlx::Result<Vec<Request>> {
    rows.iter().map(read_request).collect()
}

fn read_request(row: &SqliteRow) -> sqlx::Result<Request> {
    let code: String = row.try_get("estado")?;
    let state = State::from_code(&code)
        .ok_or_else(|| sqlx::Error::Decode(format!("estado desconhecido: {code}").into()))?;
    Ok(Request {
        id: row.try_get("id")?,
        server_id: row.try_get("servidor_id")?,
        area: row.try_get("area")?,
        title: row.try_get("titulo")?,
        description: row.try_get("descricao")?,
        deadline: row.try_get("prazo")?,
        state,
        requester_id: row.try_get("solicitante_id")?,
        assignee_id: row.try_get("responsavel_id")?,
        decline_reason: row.try_get("motivo_recusa")?,
        channel_id: row.try_get("canal_id")?,
        message_id: row.try_get("mensagem_id")?,
    })
}
