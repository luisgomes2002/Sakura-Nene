//! O `MensageiroDeComunicado` de verdade.

use poise::serenity_prelude::{self as serenity, ChannelId, GuildId, MessageId, UserId};

use super::mensagens;
use crate::comunicado::dominio::{Comunicado, Membro};
use crate::comunicado::servico::MensageiroDeComunicado;
use crate::discord::mensageiro::Discord;
use crate::pedido::servico::Falha;

/// O máximo por chamada da API.
const MEMBROS_POR_PAGINA: u64 = 1000;

fn canal(canal_id: i64) -> ChannelId {
    ChannelId::new(canal_id as u64)
}

fn falha(erro: serenity::Error) -> Falha {
    Falha(erro.to_string())
}

fn membro(m: &serenity::Member) -> Membro {
    Membro {
        id: m.user.id.get() as i64,
        bot: m.user.bot,
        cargos: m.roles.iter().map(|cargo| cargo.get() as i64).collect(),
    }
}

impl MensageiroDeComunicado for Discord {
    /// Exige o *Server Members Intent* ligado no Developer Portal.
    async fn membros(&self) -> Result<Vec<Membro>, Falha> {
        let servidor = GuildId::new(self.config.servidor_id as u64);
        let mut todos = Vec::new();
        let mut depois = None;
        loop {
            let pagina = servidor
                .members(self.http.as_ref(), Some(MEMBROS_POR_PAGINA), depois)
                .await
                .map_err(falha)?;
            todos.extend(pagina.iter().map(membro));
            if (pagina.len() as u64) < MEMBROS_POR_PAGINA {
                return Ok(todos);
            }
            depois = pagina.last().map(|m| m.user.id);
        }
    }

    async fn publicar(&self, comunicado: &Comunicado, canal_id: i64) -> Result<i64, Falha> {
        let mensagem = mensagens::cartao(comunicado, &self.config.areas);
        let enviada = canal(canal_id)
            .send_message(self.http.as_ref(), mensagem)
            .await
            .map_err(falha)?;
        Ok(enviada.id.get() as i64)
    }

    async fn atualizar(
        &self,
        comunicado: &Comunicado,
        canal_id: i64,
        mensagem_id: i64,
    ) -> Result<(), Falha> {
        let edicao = mensagens::edicao_do_cartao(comunicado, &self.config.areas);
        canal(canal_id)
            .edit_message(
                self.http.as_ref(),
                MessageId::new(mensagem_id as u64),
                edicao,
            )
            .await
            .map_err(falha)?;
        Ok(())
    }

    async fn apagar(&self, canal_id: i64, mensagem_id: i64) -> Result<(), Falha> {
        canal(canal_id)
            .delete_message(self.http.as_ref(), MessageId::new(mensagem_id as u64))
            .await
            .map_err(falha)
    }

    async fn cobrar(
        &self,
        comunicado: &Comunicado,
        usuario_id: i64,
        canal_id: i64,
        mensagem_id: i64,
    ) -> Result<(), Falha> {
        let link = format!(
            "https://discord.com/channels/{}/{canal_id}/{mensagem_id}",
            comunicado.servidor_id
        );
        UserId::new(usuario_id as u64)
            .direct_message(self.http.as_ref(), mensagens::cobranca(comunicado, &link))
            .await
            .map_err(falha)?;
        Ok(())
    }
}
