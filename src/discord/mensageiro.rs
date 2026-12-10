//! O `Mensageiro` de verdade.

use std::sync::Arc;

use poise::serenity_prelude::{self as serenity, ChannelId, CreateMessage, MessageId, UserId};

use super::mensagens;
use crate::config::Config;
use crate::pedido::dominio::{Aviso, Pedido};
use crate::pedido::servico::{Alvo, Falha, Mensageiro};

pub struct Discord {
    pub http: Arc<serenity::Http>,
    pub config: Config,
}

impl Discord {
    /// Nome e cargo da área. Se ela saiu da configuração: a chave gravada e nenhum cargo.
    fn area<'a>(&'a self, pedido: &'a Pedido) -> (&'a str, Option<i64>) {
        match self.config.area(&pedido.area) {
            Some(area) => (&area.nome, Some(area.cargo_id)),
            None => (&pedido.area, None),
        }
    }

    async fn no_canal(&self, pedido: &Pedido, mensagem: CreateMessage) -> Result<i64, Falha> {
        let enviada = canal(pedido)
            .send_message(self.http.as_ref(), mensagem)
            .await
            .map_err(falha)?;
        Ok(enviada.id.get() as i64)
    }

    async fn direta(&self, usuario_id: i64, mensagem: CreateMessage) -> Result<(), Falha> {
        UserId::new(usuario_id as u64)
            .direct_message(self.http.as_ref(), mensagem)
            .await
            .map_err(falha)?;
        Ok(())
    }
}

fn canal(pedido: &Pedido) -> ChannelId {
    ChannelId::new(pedido.canal_id as u64)
}

fn falha(erro: serenity::Error) -> Falha {
    Falha(erro.to_string())
}

impl Mensageiro for Discord {
    async fn publicar(&self, pedido: &Pedido) -> Result<i64, Falha> {
        let (nome, cargo) = self.area(pedido);
        self.no_canal(pedido, mensagens::cartao(pedido, nome, cargo))
            .await
    }

    async fn atualizar_cartao(&self, pedido: &Pedido) -> Result<(), Falha> {
        let Some(mensagem_id) = pedido.mensagem_id else {
            return Ok(());
        };
        let (nome, _) = self.area(pedido);
        canal(pedido)
            .edit_message(
                self.http.as_ref(),
                MessageId::new(mensagem_id as u64),
                mensagens::edicao_do_cartao(pedido, nome),
            )
            .await
            .map_err(falha)?;
        Ok(())
    }

    async fn avisar(&self, usuario_id: i64, aviso: Aviso, pedido: &Pedido) -> Result<(), Falha> {
        self.direta(usuario_id, mensagens::mensagem_direta(aviso, pedido))
            .await
    }

    async fn lembrar_pessoa(&self, usuario_id: i64, pedido: &Pedido) -> Result<(), Falha> {
        self.direta(usuario_id, mensagens::lembrete_direto(pedido))
            .await
    }

    async fn lembrar_canal(&self, alvo: Alvo, pedido: &Pedido) -> Result<(), Falha> {
        let (_, cargo) = self.area(pedido);
        self.no_canal(pedido, mensagens::lembrete_no_canal(pedido, alvo, cargo))
            .await?;
        Ok(())
    }
}
