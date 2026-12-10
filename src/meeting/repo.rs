//! Tabelas das reuniões. Cada mudança é um único comando condicional.

use chrono::{DateTime, Utc};
use sqlx::sqlite::{SqlitePool, SqliteRow};
use sqlx::{QueryBuilder, Row};

use super::domain::{Answer, Meeting, State, DAILY_LIMIT, REMINDER_LEAD, UPCOMING_LIMIT};
use super::input::Input;
use crate::audience::{Audience, Recipient};
use crate::request::repo::Repo;

pub const ITEMS_PER_PAGE: i64 = 5;
/// O limite diário vale para as últimas 24 horas.
const LIMIT_WINDOW: i64 = 24 * 60 * 60;

/// Uma reunião com quem vai e as contagens. Macro para o SQL continuar literal.
macro_rules! with_counts {
    () => {
        "SELECT r.*,
                (SELECT group_concat(usuario_id) FROM reuniao_convidados
                 WHERE reuniao_id = r.id AND resposta = 'vou') AS vao,
                (SELECT COUNT(*) FROM reuniao_convidados
                 WHERE reuniao_id = r.id AND resposta = 'nao') AS nao_vao,
                (SELECT COUNT(*) FROM reuniao_convidados
                 WHERE reuniao_id = r.id AND resposta IS NULL) AS sem_resposta
         FROM reunioes r"
    };
}

pub struct NewMeeting {
    pub server_id: i64,
    pub audience: Audience,
    pub author_id: i64,
    pub input: Input,
    pub channels: Vec<i64>,
    pub guests: Vec<Recipient>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub channel_id: i64,
    pub message_id: Option<i64>,
}

/// Um lembrete que ainda não foi tentado.
pub struct Reminder {
    pub meeting: Meeting,
    pub user_id: i64,
    pub channel_id: i64,
    pub message_id: Option<i64>,
}

/// Uma linha de `/meeting list`.
pub struct Listed {
    pub meeting: Meeting,
    pub answer: Option<Answer>,
    pub channel_id: i64,
    pub message_id: Option<i64>,
}

#[derive(Clone)]
pub struct Meetings {
    pool: SqlitePool,
}

impl Meetings {
    pub fn new(repo: &Repo) -> Meetings {
        Meetings {
            pool: repo.pool().clone(),
        }
    }

    /// `None` quando a pessoa já está em um dos limites. Quem marca começa como "vou".
    pub async fn insert(&self, new: &NewMeeting) -> sqlx::Result<Option<Meeting>> {
        let mut transaction = self.pool.begin().await?;
        let id: Option<i64> = sqlx::query_scalar(
            "INSERT INTO reunioes (servidor_id, destino, titulo, local, inicio, autor_id,
                                   criado_em, atualizado_em)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7
             WHERE (SELECT COUNT(*) FROM reunioes
                    WHERE autor_id = ?6 AND estado = 'marcada' AND inicio > ?7) < ?8
               AND (SELECT COUNT(*) FROM reunioes
                    WHERE autor_id = ?6 AND criado_em > ?7 - ?9) < ?10
             RETURNING id",
        )
        .bind(new.server_id)
        .bind(new.audience.code())
        .bind(&new.input.title)
        .bind(&new.input.location)
        .bind(new.input.starts_at.timestamp())
        .bind(new.author_id)
        .bind(new.created_at.timestamp())
        .bind(UPCOMING_LIMIT)
        .bind(LIMIT_WINDOW)
        .bind(DAILY_LIMIT)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(id) = id else {
            return Ok(None);
        };
        QueryBuilder::new("INSERT INTO reuniao_cartoes (reuniao_id, canal_id) ")
            .push_values(&new.channels, |mut row, channel| {
                row.push_bind(id).push_bind(*channel);
            })
            .build()
            .execute(&mut *transaction)
            .await?;
        QueryBuilder::new(
            "INSERT INTO reuniao_convidados (reuniao_id, usuario_id, canal_id, resposta) ",
        )
        .push_values(&new.guests, |mut row, guest| {
            let answer = (guest.user_id == new.author_id).then(|| Answer::Yes.code());
            row.push_bind(id)
                .push_bind(guest.user_id)
                .push_bind(guest.channel_id)
                .push_bind(answer);
        })
        .build()
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        self.find(id).await
    }

    pub async fn find(&self, id: i64) -> sqlx::Result<Option<Meeting>> {
        let row = sqlx::query(concat!(with_counts!(), " WHERE r.id = ?"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(read_meeting).transpose()
    }

    pub async fn cards(&self, id: i64) -> sqlx::Result<Vec<Card>> {
        let rows = sqlx::query(
            "SELECT canal_id, mensagem_id FROM reuniao_cartoes
             WHERE reuniao_id = ? ORDER BY canal_id",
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
            "UPDATE reuniao_cartoes SET mensagem_id = ? WHERE reuniao_id = ? AND canal_id = ?",
        )
        .bind(message_id)
        .bind(id)
        .bind(channel_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn remove(&self, id: i64) -> sqlx::Result<()> {
        sqlx::query("DELETE FROM reunioes WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn is_guest(&self, id: i64, user_id: i64) -> sqlx::Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM reuniao_convidados
                            WHERE reuniao_id = ? AND usuario_id = ?)",
        )
        .bind(id)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
    }

    /// `true` se a resposta mudou. Só em reunião marcada que não começou.
    pub async fn answer(
        &self,
        id: i64,
        user_id: i64,
        answer: Answer,
        now: DateTime<Utc>,
    ) -> sqlx::Result<bool> {
        let done = sqlx::query(
            "UPDATE reuniao_convidados SET resposta = ?1
             WHERE reuniao_id = ?2 AND usuario_id = ?3 AND resposta IS NOT ?1
               AND EXISTS (SELECT 1 FROM reunioes
                           WHERE id = ?2 AND estado = 'marcada' AND inicio > ?4)",
        )
        .bind(answer.code())
        .bind(id)
        .bind(user_id)
        .bind(now.timestamp())
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn cancel(&self, id: i64, now: DateTime<Utc>) -> sqlx::Result<bool> {
        let done = sqlx::query(
            "UPDATE reunioes SET estado = 'cancelada', atualizado_em = ?1
             WHERE id = ?2 AND estado = 'marcada' AND inicio > ?1",
        )
        .bind(now.timestamp())
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Quem confirmou ou não respondeu.
    pub async fn to_notify(&self, id: i64) -> sqlx::Result<Vec<i64>> {
        sqlx::query_scalar(
            "SELECT usuario_id FROM reuniao_convidados
             WHERE reuniao_id = ? AND resposta IS NOT 'nao' ORDER BY usuario_id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
    }

    /// Futuras e marcadas em que a pessoa é convidada. O `bool` diz se há próxima página.
    pub async fn list(
        &self,
        server_id: i64,
        user_id: i64,
        now: DateTime<Utc>,
        page: u32,
    ) -> sqlx::Result<(Vec<Listed>, bool)> {
        // Pede um a mais para saber se há próxima página.
        let rows = sqlx::query(concat!(
            "SELECT t.*, g.resposta, g.canal_id AS canal, k.mensagem_id AS mensagem FROM (",
            with_counts!(),
            " WHERE r.servidor_id = ?1 AND r.estado = 'marcada' AND r.inicio > ?2) AS t
              JOIN reuniao_convidados g ON g.reuniao_id = t.id AND g.usuario_id = ?3
              LEFT JOIN reuniao_cartoes k ON k.reuniao_id = t.id AND k.canal_id = g.canal_id
              ORDER BY t.inicio, t.id LIMIT ?4 OFFSET ?5"
        ))
        .bind(server_id)
        .bind(now.timestamp())
        .bind(user_id)
        .bind(ITEMS_PER_PAGE + 1)
        .bind(i64::from(page) * ITEMS_PER_PAGE)
        .fetch_all(&self.pool)
        .await?;
        let mut items = rows
            .iter()
            .map(|row| {
                let answer: Option<String> = row.try_get("resposta")?;
                Ok(Listed {
                    meeting: read_meeting(row)?,
                    answer: answer.as_deref().and_then(Answer::from_code),
                    channel_id: row.try_get("canal")?,
                    message_id: row.try_get("mensagem")?,
                })
            })
            .collect::<sqlx::Result<Vec<_>>>()?;
        let has_next = items.len() as i64 > ITEMS_PER_PAGE;
        items.truncate(ITEMS_PER_PAGE as usize);
        Ok((items, has_next))
    }

    pub async fn due_reminders(&self, now: DateTime<Utc>) -> sqlx::Result<Vec<Reminder>> {
        // Reunião criada já dentro da última hora não tem lembrete.
        let rows = sqlx::query(concat!(
            "SELECT t.*, g.usuario_id AS convidado, g.canal_id AS canal,
                    k.mensagem_id AS mensagem FROM (",
            with_counts!(),
            " WHERE r.estado = 'marcada' AND r.inicio > ?1 AND r.inicio - ?2 <= ?1
                AND r.criado_em <= r.inicio - ?2) AS t
              JOIN reuniao_convidados g ON g.reuniao_id = t.id
              LEFT JOIN reuniao_cartoes k ON k.reuniao_id = t.id AND k.canal_id = g.canal_id
              WHERE g.lembrete_em IS NULL AND g.resposta IS NOT 'nao'
              ORDER BY t.id, g.usuario_id"
        ))
        .bind(now.timestamp())
        .bind(REMINDER_LEAD)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Reminder {
                    meeting: read_meeting(row)?,
                    user_id: row.try_get("convidado")?,
                    channel_id: row.try_get("canal")?,
                    message_id: row.try_get("mensagem")?,
                })
            })
            .collect()
    }

    pub async fn mark_reminded(
        &self,
        id: i64,
        user_id: i64,
        now: DateTime<Utc>,
    ) -> sqlx::Result<()> {
        sqlx::query(
            "UPDATE reuniao_convidados SET lembrete_em = ?
             WHERE reuniao_id = ? AND usuario_id = ?",
        )
        .bind(now.timestamp())
        .bind(id)
        .bind(user_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Cartões que faltam publicar de reuniões que ainda vão acontecer.
    pub async fn without_card(
        &self,
        created_before: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> sqlx::Result<Vec<(Meeting, i64)>> {
        let rows = sqlx::query(concat!(
            "SELECT t.*, k.canal_id AS canal FROM (",
            with_counts!(),
            " WHERE r.estado = 'marcada' AND r.criado_em < ? AND r.inicio > ?) AS t
              JOIN reuniao_cartoes k ON k.reuniao_id = t.id
              WHERE k.mensagem_id IS NULL ORDER BY t.id, k.canal_id"
        ))
        .bind(created_before.timestamp())
        .bind(now.timestamp())
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| Ok((read_meeting(row)?, row.try_get("canal")?)))
            .collect()
    }
}

fn read_meeting(row: &SqliteRow) -> sqlx::Result<Meeting> {
    let unknown = |what: &str| sqlx::Error::Decode(format!("{what} desconhecido").into());
    let code: String = row.try_get("estado")?;
    let audience: String = row.try_get("destino")?;
    let starts_at: i64 = row.try_get("inicio")?;
    let going: Option<String> = row.try_get("vao")?;
    let mut going: Vec<i64> = going
        .iter()
        .flat_map(|ids| ids.split(','))
        .filter_map(|id| id.parse().ok())
        .collect();
    going.sort_unstable();
    Ok(Meeting {
        id: row.try_get("id")?,
        server_id: row.try_get("servidor_id")?,
        audience: Audience::from_code(&audience),
        title: row.try_get("titulo")?,
        location: row.try_get("local")?,
        starts_at: DateTime::from_timestamp(starts_at, 0).ok_or_else(|| unknown("início"))?,
        author_id: row.try_get("autor_id")?,
        state: State::from_code(&code).ok_or_else(|| unknown("estado"))?,
        going,
        not_going: row.try_get("nao_vao")?,
        unanswered: row.try_get("sem_resposta")?,
    })
}
