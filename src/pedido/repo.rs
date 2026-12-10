//! Acesso ao SQLite. Cada mudança é um único comando, para dois cliques não vencerem juntos.

use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqliteRow};
use sqlx::Row;

use super::dominio::{Estado, Mudanca, Pedido, LIMITE_ABERTOS};
use super::entrada::{hoje, Entrada};

pub const ITENS_POR_PAGINA: i64 = 5;

pub struct NovoPedido {
    pub servidor_id: i64,
    pub area: String,
    pub canal_id: i64,
    pub solicitante_id: i64,
    pub entrada: Entrada,
    pub lembrar_em: Option<DateTime<Utc>>,
    pub criado_em: DateTime<Utc>,
}

#[derive(Clone)]
pub struct Repo {
    pool: SqlitePool,
}

impl Repo {
    pub async fn abrir(caminho: &str) -> sqlx::Result<Repo> {
        let opcoes = SqliteConnectOptions::new()
            .filename(caminho)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePool::connect_with(opcoes).await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Repo { pool })
    }

    /// O mesmo banco guarda os comunicados.
    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// `None` quando a pessoa já está no limite de pedidos não encerrados.
    pub async fn inserir(&self, novo: &NovoPedido) -> sqlx::Result<Option<Pedido>> {
        let linha = sqlx::query(
            "INSERT INTO pedidos (servidor_id, area, titulo, descricao, prazo, solicitante_id,
                                  canal_id, lembrar_em, criado_em, atualizado_em)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9
             WHERE (SELECT COUNT(*) FROM pedidos
                    WHERE solicitante_id = ?6 AND estado IN ('aberto', 'andamento')) < ?10
             RETURNING *",
        )
        .bind(novo.servidor_id)
        .bind(&novo.area)
        .bind(&novo.entrada.titulo)
        .bind(&novo.entrada.descricao)
        .bind(novo.entrada.prazo)
        .bind(novo.solicitante_id)
        .bind(novo.canal_id)
        .bind(novo.lembrar_em.map(|momento| momento.timestamp()))
        .bind(novo.criado_em.timestamp())
        .bind(LIMITE_ABERTOS)
        .fetch_optional(&self.pool)
        .await?;
        linha.as_ref().map(ler_pedido).transpose()
    }

    pub async fn buscar(&self, id: i64) -> sqlx::Result<Option<Pedido>> {
        let linha = sqlx::query("SELECT * FROM pedidos WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        linha.as_ref().map(ler_pedido).transpose()
    }

    /// `None` quando o pedido já não está no estado em que a mudança foi decidida.
    pub async fn aplicar(
        &self,
        id: i64,
        mudanca: &Mudanca,
        agora: DateTime<Utc>,
    ) -> sqlx::Result<Option<Pedido>> {
        let linha = sqlx::query(
            "UPDATE pedidos
             SET estado = ?, responsavel_id = ?, motivo_recusa = ?, atualizado_em = ?
             WHERE id = ? AND estado = ? AND responsavel_id IS ?
             RETURNING *",
        )
        .bind(mudanca.para.codigo())
        .bind(mudanca.responsavel_depois)
        .bind(&mudanca.motivo)
        .bind(agora.timestamp())
        .bind(id)
        .bind(mudanca.de.codigo())
        .bind(mudanca.responsavel_antes)
        .fetch_optional(&self.pool)
        .await?;
        linha.as_ref().map(ler_pedido).transpose()
    }

    pub async fn gravar_cartao(&self, id: i64, mensagem_id: i64) -> sqlx::Result<()> {
        sqlx::query("UPDATE pedidos SET mensagem_id = ? WHERE id = ?")
            .bind(mensagem_id)
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn remover_sem_cartao(&self, id: i64) -> sqlx::Result<()> {
        sqlx::query("DELETE FROM pedidos WHERE id = ? AND mensagem_id IS NULL")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Não encerrados que a pessoa abriu ou pegou. O `bool` diz se há próxima página.
    pub async fn listar(
        &self,
        servidor_id: i64,
        usuario_id: i64,
        pagina: u32,
    ) -> sqlx::Result<(Vec<Pedido>, bool)> {
        // Pede um a mais para saber se há próxima página.
        let linhas = sqlx::query(
            "SELECT * FROM pedidos
             WHERE servidor_id = ?1 AND estado IN ('aberto', 'andamento')
               AND (solicitante_id = ?2 OR responsavel_id = ?2)
             ORDER BY id DESC LIMIT ?3 OFFSET ?4",
        )
        .bind(servidor_id)
        .bind(usuario_id)
        .bind(ITENS_POR_PAGINA + 1)
        .bind(i64::from(pagina) * ITENS_POR_PAGINA)
        .fetch_all(&self.pool)
        .await?;
        let mut pedidos = ler_pedidos(&linhas)?;
        let tem_proxima = pedidos.len() as i64 > ITENS_POR_PAGINA;
        pedidos.truncate(ITENS_POR_PAGINA as usize);
        Ok((pedidos, tem_proxima))
    }

    pub async fn sem_cartao(&self, criados_antes: DateTime<Utc>) -> sqlx::Result<Vec<Pedido>> {
        let linhas = sqlx::query(
            "SELECT * FROM pedidos
             WHERE mensagem_id IS NULL AND estado IN ('aberto', 'andamento') AND criado_em < ?
             ORDER BY id",
        )
        .bind(criados_antes.timestamp())
        .fetch_all(&self.pool)
        .await?;
        ler_pedidos(&linhas)
    }

    pub async fn lembretes_vencidos(&self, agora: DateTime<Utc>) -> sqlx::Result<Vec<Pedido>> {
        let linhas = sqlx::query(
            "SELECT * FROM pedidos
             WHERE lembrete_enviado_em IS NULL AND lembrar_em <= ?
               AND estado IN ('aberto', 'andamento') AND prazo >= ?
             ORDER BY id",
        )
        .bind(agora.timestamp())
        .bind(hoje(agora))
        .fetch_all(&self.pool)
        .await?;
        ler_pedidos(&linhas)
    }

    pub async fn marcar_lembrado(&self, id: i64, agora: DateTime<Utc>) -> sqlx::Result<()> {
        sqlx::query("UPDATE pedidos SET lembrete_enviado_em = ? WHERE id = ?")
            .bind(agora.timestamp())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

fn ler_pedidos(linhas: &[SqliteRow]) -> sqlx::Result<Vec<Pedido>> {
    linhas.iter().map(ler_pedido).collect()
}

fn ler_pedido(linha: &SqliteRow) -> sqlx::Result<Pedido> {
    let codigo: String = linha.try_get("estado")?;
    let estado = Estado::de_codigo(&codigo)
        .ok_or_else(|| sqlx::Error::Decode(format!("estado desconhecido: {codigo}").into()))?;
    Ok(Pedido {
        id: linha.try_get("id")?,
        servidor_id: linha.try_get("servidor_id")?,
        area: linha.try_get("area")?,
        titulo: linha.try_get("titulo")?,
        descricao: linha.try_get("descricao")?,
        prazo: linha.try_get("prazo")?,
        estado,
        solicitante_id: linha.try_get("solicitante_id")?,
        responsavel_id: linha.try_get("responsavel_id")?,
        motivo_recusa: linha.try_get("motivo_recusa")?,
        canal_id: linha.try_get("canal_id")?,
        mensagem_id: linha.try_get("mensagem_id")?,
    })
}
