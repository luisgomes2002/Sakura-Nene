//! Tabelas dos comunicados. Cada mudança de estado é um único comando condicional.

use chrono::{DateTime, Utc};
use sqlx::sqlite::{SqlitePool, SqliteRow};
use sqlx::{QueryBuilder, Row};

use super::dominio::{
    Comunicado, Destinatario, Destino, Estado, INTERVALO_DE_COBRANCA, LIMITE_DIARIO,
};
use super::entrada::Entrada;
use crate::pedido::repo::Repo;

pub const ITENS_POR_PAGINA: i64 = 5;
/// O limite diário vale para as últimas 24 horas.
const INTERVALO_DO_LIMITE: i64 = 24 * 60 * 60;

/// Um comunicado com quantos leram e quantos deveriam. Macro para o SQL continuar literal.
macro_rules! com_contagens {
    () => {
        "SELECT c.*,
                (SELECT COUNT(lido_em) FROM comunicado_destinatarios
                 WHERE comunicado_id = c.id) AS lidos,
                (SELECT COUNT(*) FROM comunicado_destinatarios
                 WHERE comunicado_id = c.id) AS total
         FROM comunicados c"
    };
}

pub struct Novo {
    pub servidor_id: i64,
    pub destino: Destino,
    pub autor_id: i64,
    pub entrada: Entrada,
    pub canais: Vec<i64>,
    pub destinatarios: Vec<Destinatario>,
    pub criado_em: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cartao {
    pub canal_id: i64,
    pub mensagem_id: Option<i64>,
}

#[derive(Clone)]
pub struct Comunicados {
    pool: SqlitePool,
}

impl Comunicados {
    pub fn novo(repo: &Repo) -> Comunicados {
        Comunicados {
            pool: repo.pool().clone(),
        }
    }

    /// `None` quando a pessoa já está no limite diário.
    pub async fn inserir(&self, novo: &Novo) -> sqlx::Result<Option<Comunicado>> {
        let mut transacao = self.pool.begin().await?;
        let id: Option<i64> = sqlx::query_scalar(
            "INSERT INTO comunicados (servidor_id, destino, titulo, texto, autor_id,
                                      criado_em, atualizado_em)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?6
             WHERE (SELECT COUNT(*) FROM comunicados
                    WHERE autor_id = ?5 AND criado_em > ?6 - ?7) < ?8
             RETURNING id",
        )
        .bind(novo.servidor_id)
        .bind(novo.destino.codigo())
        .bind(&novo.entrada.titulo)
        .bind(&novo.entrada.texto)
        .bind(novo.autor_id)
        .bind(novo.criado_em.timestamp())
        .bind(INTERVALO_DO_LIMITE)
        .bind(LIMITE_DIARIO)
        .fetch_optional(&mut *transacao)
        .await?;
        let Some(id) = id else {
            return Ok(None);
        };
        QueryBuilder::new("INSERT INTO comunicado_cartoes (comunicado_id, canal_id) ")
            .push_values(&novo.canais, |mut linha, canal| {
                linha.push_bind(id).push_bind(*canal);
            })
            .build()
            .execute(&mut *transacao)
            .await?;
        QueryBuilder::new(
            "INSERT INTO comunicado_destinatarios (comunicado_id, usuario_id, canal_id) ",
        )
        .push_values(&novo.destinatarios, |mut linha, pessoa| {
            linha
                .push_bind(id)
                .push_bind(pessoa.usuario_id)
                .push_bind(pessoa.canal_id);
        })
        .build()
        .execute(&mut *transacao)
        .await?;
        transacao.commit().await?;
        self.buscar(id).await
    }

    pub async fn buscar(&self, id: i64) -> sqlx::Result<Option<Comunicado>> {
        let linha = sqlx::query(concat!(com_contagens!(), " WHERE c.id = ?"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        linha.as_ref().map(ler_comunicado).transpose()
    }

    pub async fn cartoes(&self, id: i64) -> sqlx::Result<Vec<Cartao>> {
        let linhas = sqlx::query(
            "SELECT canal_id, mensagem_id FROM comunicado_cartoes
             WHERE comunicado_id = ? ORDER BY canal_id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        linhas
            .iter()
            .map(|linha| {
                Ok(Cartao {
                    canal_id: linha.try_get("canal_id")?,
                    mensagem_id: linha.try_get("mensagem_id")?,
                })
            })
            .collect()
    }

    pub async fn gravar_cartao(
        &self,
        id: i64,
        canal_id: i64,
        mensagem_id: i64,
    ) -> sqlx::Result<()> {
        sqlx::query(
            "UPDATE comunicado_cartoes SET mensagem_id = ?
             WHERE comunicado_id = ? AND canal_id = ?",
        )
        .bind(mensagem_id)
        .bind(id)
        .bind(canal_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn remover(&self, id: i64) -> sqlx::Result<()> {
        sqlx::query("DELETE FROM comunicados WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn e_destinatario(&self, id: i64, usuario_id: i64) -> sqlx::Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM comunicado_destinatarios
                            WHERE comunicado_id = ? AND usuario_id = ?)",
        )
        .bind(id)
        .bind(usuario_id)
        .fetch_one(&self.pool)
        .await
    }

    /// `true` só na primeira leitura de um comunicado ativo.
    pub async fn marcar_lido(
        &self,
        id: i64,
        usuario_id: i64,
        agora: DateTime<Utc>,
    ) -> sqlx::Result<bool> {
        let feito = sqlx::query(
            "UPDATE comunicado_destinatarios SET lido_em = ?1
             WHERE comunicado_id = ?2 AND usuario_id = ?3 AND lido_em IS NULL
               AND EXISTS (SELECT 1 FROM comunicados WHERE id = ?2 AND estado = 'ativo')",
        )
        .bind(agora.timestamp())
        .bind(id)
        .bind(usuario_id)
        .execute(&self.pool)
        .await?;
        Ok(feito.rows_affected() > 0)
    }

    pub async fn pendentes(&self, id: i64) -> sqlx::Result<Vec<Destinatario>> {
        let linhas = sqlx::query(
            "SELECT usuario_id, canal_id FROM comunicado_destinatarios
             WHERE comunicado_id = ? AND lido_em IS NULL ORDER BY usuario_id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await?;
        linhas
            .iter()
            .map(|linha| {
                Ok(Destinatario {
                    usuario_id: linha.try_get("usuario_id")?,
                    canal_id: linha.try_get("canal_id")?,
                })
            })
            .collect()
    }

    pub async fn retirar_pendentes(&self, id: i64, usuarios: &[i64]) -> sqlx::Result<()> {
        if usuarios.is_empty() {
            return Ok(());
        }
        let mut consulta = QueryBuilder::new(
            "DELETE FROM comunicado_destinatarios WHERE lido_em IS NULL AND comunicado_id = ",
        );
        consulta.push_bind(id).push(" AND usuario_id IN (");
        let mut lista = consulta.separated(", ");
        for usuario in usuarios {
            lista.push_bind(*usuario);
        }
        lista.push_unseparated(")");
        consulta.build().execute(&self.pool).await?;
        Ok(())
    }

    /// `true` para quem ganhou o direito de cobrar agora.
    pub async fn marcar_cobranca(&self, id: i64, agora: DateTime<Utc>) -> sqlx::Result<bool> {
        let feito = sqlx::query(
            "UPDATE comunicados SET cobrado_em = ?1, atualizado_em = ?1
             WHERE id = ?2 AND estado = 'ativo'
               AND (cobrado_em IS NULL OR cobrado_em <= ?1 - ?3)",
        )
        .bind(agora.timestamp())
        .bind(id)
        .bind(INTERVALO_DE_COBRANCA)
        .execute(&self.pool)
        .await?;
        Ok(feito.rows_affected() > 0)
    }

    pub async fn cancelar(&self, id: i64, agora: DateTime<Utc>) -> sqlx::Result<bool> {
        let feito = sqlx::query(
            "UPDATE comunicados SET estado = 'cancelado', atualizado_em = ?
             WHERE id = ? AND estado = 'ativo'",
        )
        .bind(agora.timestamp())
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(feito.rows_affected() > 0)
    }

    /// Ativos que a pessoa enviou. O `bool` diz se há próxima página.
    pub async fn listar(
        &self,
        servidor_id: i64,
        autor_id: i64,
        pagina: u32,
    ) -> sqlx::Result<(Vec<Comunicado>, bool)> {
        // Pede um a mais para saber se há próxima página.
        let linhas = sqlx::query(concat!(
            com_contagens!(),
            " WHERE c.servidor_id = ? AND c.autor_id = ? AND c.estado = 'ativo'
              ORDER BY c.id DESC LIMIT ? OFFSET ?"
        ))
        .bind(servidor_id)
        .bind(autor_id)
        .bind(ITENS_POR_PAGINA + 1)
        .bind(i64::from(pagina) * ITENS_POR_PAGINA)
        .fetch_all(&self.pool)
        .await?;
        let mut itens = linhas
            .iter()
            .map(ler_comunicado)
            .collect::<sqlx::Result<Vec<_>>>()?;
        let tem_proxima = itens.len() as i64 > ITENS_POR_PAGINA;
        itens.truncate(ITENS_POR_PAGINA as usize);
        Ok((itens, tem_proxima))
    }

    /// Cartões que faltam publicar, com o canal de cada um.
    pub async fn sem_cartao(
        &self,
        criados_antes: DateTime<Utc>,
    ) -> sqlx::Result<Vec<(Comunicado, i64)>> {
        let linhas = sqlx::query(concat!(
            "SELECT t.*, k.canal_id AS canal_do_cartao FROM (",
            com_contagens!(),
            " WHERE c.estado = 'ativo' AND c.criado_em < ?) AS t
              JOIN comunicado_cartoes k ON k.comunicado_id = t.id
              WHERE k.mensagem_id IS NULL ORDER BY t.id, k.canal_id"
        ))
        .bind(criados_antes.timestamp())
        .fetch_all(&self.pool)
        .await?;
        linhas
            .iter()
            .map(|linha| Ok((ler_comunicado(linha)?, linha.try_get("canal_do_cartao")?)))
            .collect()
    }
}

fn ler_comunicado(linha: &SqliteRow) -> sqlx::Result<Comunicado> {
    let codigo: String = linha.try_get("estado")?;
    let estado = Estado::de_codigo(&codigo)
        .ok_or_else(|| sqlx::Error::Decode(format!("estado desconhecido: {codigo}").into()))?;
    let destino: String = linha.try_get("destino")?;
    let cobrado_em: Option<i64> = linha.try_get("cobrado_em")?;
    Ok(Comunicado {
        id: linha.try_get("id")?,
        servidor_id: linha.try_get("servidor_id")?,
        destino: Destino::de_codigo(&destino),
        titulo: linha.try_get("titulo")?,
        texto: linha.try_get("texto")?,
        autor_id: linha.try_get("autor_id")?,
        estado,
        cobrado_em: cobrado_em.and_then(|segundos| DateTime::from_timestamp(segundos, 0)),
        lidos: linha.try_get("lidos")?,
        total: linha.try_get("total")?,
    })
}
