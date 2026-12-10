//! Tabelas dos comunicados. Cada mudança de estado é um único comando condicional.

use chrono::{DateTime, Utc};
use sqlx::sqlite::{SqlitePool, SqliteRow};
use sqlx::{QueryBuilder, Row};

use super::domain::{Announcement, Audience, Recipient, State, DAILY_LIMIT, NUDGE_INTERVAL};
use super::input::Input;
use crate::request::repo::Repo;

pub const ITEMS_PER_PAGE: i64 = 5;
/// O limite diário vale para as últimas 24 horas.
const LIMIT_WINDOW: i64 = 24 * 60 * 60;

/// Um comunicado com quantos leram e quantos deveriam. Macro para o SQL continuar literal.
macro_rules! with_counts {
    () => {
        "SELECT c.*,
                (SELECT COUNT(lido_em) FROM comunicado_destinatarios
                 WHERE comunicado_id = c.id) AS lidos,
                (SELECT COUNT(*) FROM comunicado_destinatarios
                 WHERE comunicado_id = c.id) AS total
         FROM comunicados c"
    };
}

pub struct NewAnnouncement {
    pub server_id: i64,
    pub audience: Audience,
    pub author_id: i64,
    pub input: Input,
    pub channels: Vec<i64>,
    pub recipients: Vec<Recipient>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub channel_id: i64,
    pub message_id: Option<i64>,
}

#[derive(Clone)]
pub struct Announcements {
    pool: SqlitePool,
}

impl Announcements {
    pub fn new_item(repo: &Repo) -> Announcements {
        Announcements {
            pool: repo.pool().clone(),
        }
    }

    /// `None` quando a pessoa já está no limite diário.
    pub async fn insert(&self, new_item: &NewAnnouncement) -> sqlx::Result<Option<Announcement>> {
        let mut transaction = self.pool.begin().await?;
        let id: Option<i64> = sqlx::query_scalar(
            "INSERT INTO comunicados (servidor_id, destino, titulo, texto, autor_id,
                                      criado_em, atualizado_em)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?6
             WHERE (SELECT COUNT(*) FROM comunicados
                    WHERE autor_id = ?5 AND criado_em > ?6 - ?7) < ?8
             RETURNING id",
        )
        .bind(new_item.server_id)
        .bind(new_item.audience.code())
        .bind(&new_item.input.title)
        .bind(&new_item.input.text)
        .bind(new_item.author_id)
        .bind(new_item.created_at.timestamp())
        .bind(LIMIT_WINDOW)
        .bind(DAILY_LIMIT)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(id) = id else {
            return Ok(None);
        };
        QueryBuilder::new("INSERT INTO comunicado_cartoes (comunicado_id, canal_id) ")
            .push_values(&new_item.channels, |mut row, channel| {
                row.push_bind(id).push_bind(*channel);
            })
            .build()
            .execute(&mut *transaction)
            .await?;
        QueryBuilder::new(
            "INSERT INTO comunicado_destinatarios (comunicado_id, usuario_id, canal_id) ",
        )
        .push_values(&new_item.recipients, |mut row, person| {
            row.push_bind(id)
                .push_bind(person.user_id)
                .push_bind(person.channel_id);
        })
        .build()
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        self.find(id).await
    }

    pub async fn find(&self, id: i64) -> sqlx::Result<Option<Announcement>> {
        let row = sqlx::query(concat!(with_counts!(), " WHERE c.id = ?"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(read_announcement).transpose()
    }

    pub async fn cards(&self, id: i64) -> sqlx::Result<Vec<Card>> {
        let rows = sqlx::query(
            "SELECT canal_id, mensagem_id FROM comunicado_cartoes
             WHERE comunicado_id = ? ORDER BY canal_id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Card {
                    channel_id: row.try_get("canal_id")?,
                    message_id: row.try_get("mensagem_id")?,
                })
            })
            .collect()
    }

    pub async fn save_card(&self, id: i64, channel_id: i64, message_id: i64) -> sqlx::Result<()> {
        sqlx::query(
            "UPDATE comunicado_cartoes SET mensagem_id = ?
             WHERE comunicado_id = ? AND canal_id = ?",
        )
        .bind(message_id)
        .bind(id)
        .bind(channel_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn remove(&self, id: i64) -> sqlx::Result<()> {
        sqlx::query("DELETE FROM comunicados WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn is_recipient(&self, id: i64, user_id: i64) -> sqlx::Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM comunicado_destinatarios
                            WHERE comunicado_id = ? AND usuario_id = ?)",
        )
        .bind(id)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
    }

    /// `true` só na primeira leitura de um comunicado ativo.
    pub async fn mark_as_read(
        &self,
        id: i64,
        user_id: i64,
        now: DateTime<Utc>,
    ) -> sqlx::Result<bool> {
        let done = sqlx::query(
            "UPDATE comunicado_destinatarios SET lido_em = ?1
             WHERE comunicado_id = ?2 AND usuario_id = ?3 AND lido_em IS NULL
               AND EXISTS (SELECT 1 FROM comunicados WHERE id = ?2 AND estado = 'ativo')",
        )
        .bind(now.timestamp())
        .bind(id)
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn pending(&self, id: i64) -> sqlx::Result<Vec<Recipient>> {
        let rows = sqlx::query(
            "SELECT usuario_id, canal_id FROM comunicado_destinatarios
             WHERE comunicado_id = ? AND lido_em IS NULL ORDER BY usuario_id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Recipient {
                    user_id: row.try_get("usuario_id")?,
                    channel_id: row.try_get("canal_id")?,
                })
            })
            .collect()
    }

    pub async fn drop_pending(&self, id: i64, users: &[i64]) -> sqlx::Result<()> {
        if users.is_empty() {
            return Ok(());
        }
        let mut builder = QueryBuilder::new(
            "DELETE FROM comunicado_destinatarios WHERE lido_em IS NULL AND comunicado_id = ",
        );
        builder.push_bind(id).push(" AND usuario_id IN (");
        let mut list = builder.separated(", ");
        for user in users {
            list.push_bind(*user);
        }
        list.push_unseparated(")");
        builder.build().execute(&self.pool).await?;
        Ok(())
    }

    /// `true` para quem ganhou o direito de cobrar agora.
    pub async fn mark_nudged(&self, id: i64, now: DateTime<Utc>) -> sqlx::Result<bool> {
        let done = sqlx::query(
            "UPDATE comunicados SET cobrado_em = ?1, atualizado_em = ?1
             WHERE id = ?2 AND estado = 'ativo'
               AND (cobrado_em IS NULL OR cobrado_em <= ?1 - ?3)",
        )
        .bind(now.timestamp())
        .bind(id)
        .bind(NUDGE_INTERVAL)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn cancel(&self, id: i64, now: DateTime<Utc>) -> sqlx::Result<bool> {
        let done = sqlx::query(
            "UPDATE comunicados SET estado = 'cancelado', atualizado_em = ?
             WHERE id = ? AND estado = 'ativo'",
        )
        .bind(now.timestamp())
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Ativos que a pessoa enviou. O `bool` diz se há próxima página.
    pub async fn list(
        &self,
        server_id: i64,
        author_id: i64,
        page: u32,
    ) -> sqlx::Result<(Vec<Announcement>, bool)> {
        // Pede um a mais para saber se há próxima página.
        let rows = sqlx::query(concat!(
            with_counts!(),
            " WHERE c.servidor_id = ? AND c.autor_id = ? AND c.estado = 'ativo'
              ORDER BY c.id DESC LIMIT ? OFFSET ?"
        ))
        .bind(server_id)
        .bind(author_id)
        .bind(ITEMS_PER_PAGE + 1)
        .bind(i64::from(page) * ITEMS_PER_PAGE)
        .fetch_all(&self.pool)
        .await?;
        let mut items = rows
            .iter()
            .map(read_announcement)
            .collect::<sqlx::Result<Vec<_>>>()?;
        let has_next = items.len() as i64 > ITEMS_PER_PAGE;
        items.truncate(ITEMS_PER_PAGE as usize);
        Ok((items, has_next))
    }

    /// Cartões que faltam publicar, com o canal de cada um.
    pub async fn without_card(
        &self,
        created_before: DateTime<Utc>,
    ) -> sqlx::Result<Vec<(Announcement, i64)>> {
        let rows = sqlx::query(concat!(
            "SELECT t.*, k.canal_id AS canal_do_cartao FROM (",
            with_counts!(),
            " WHERE c.estado = 'ativo' AND c.criado_em < ?) AS t
              JOIN comunicado_cartoes k ON k.comunicado_id = t.id
              WHERE k.mensagem_id IS NULL ORDER BY t.id, k.canal_id"
        ))
        .bind(created_before.timestamp())
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| Ok((read_announcement(row)?, row.try_get("canal_do_cartao")?)))
            .collect()
    }
}

fn read_announcement(row: &SqliteRow) -> sqlx::Result<Announcement> {
    let code: String = row.try_get("estado")?;
    let state = State::from_code(&code)
        .ok_or_else(|| sqlx::Error::Decode(format!("estado desconhecido: {code}").into()))?;
    let audience: String = row.try_get("destino")?;
    let nudged_at: Option<i64> = row.try_get("cobrado_em")?;
    Ok(Announcement {
        id: row.try_get("id")?,
        server_id: row.try_get("servidor_id")?,
        audience: Audience::from_code(&audience),
        title: row.try_get("titulo")?,
        text: row.try_get("texto")?,
        author_id: row.try_get("autor_id")?,
        state,
        nudged_at: nudged_at.and_then(|seconds| DateTime::from_timestamp(seconds, 0)),
        read_count: row.try_get("lidos")?,
        total: row.try_get("total")?,
    })
}
