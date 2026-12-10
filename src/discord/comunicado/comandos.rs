//! `/announcement new` e `/announcement list`.

use poise::serenity_prelude as serenity;
use poise::CreateReply;

use super::{mensagens, textos};
use crate::comunicado::repo::Comunicados;
use crate::comunicado::servico::{self, ErroEnviar};
use crate::discord::comandos::cargos;
use crate::discord::{Dados, Erro};
use crate::pedido::dominio::e_da_equipe;

type Contexto<'a> = poise::Context<'a, Dados, Erro>;

pub fn comando_comunicado() -> poise::Command<Dados, Erro> {
    comunicado()
}

fn do_servidor(dados: &Dados, servidor: Option<serenity::GuildId>) -> bool {
    servidor.is_some_and(|id| id.get() as i64 == dados.config.servidor_id)
}

fn so_para_voce(texto: impl Into<String>) -> CreateReply {
    CreateReply::default().content(texto).ephemeral(true)
}

/// Announcements to the team
#[poise::command(
    slash_command,
    rename = "announcement",
    guild_only,
    subcommands("novo", "lista"),
    subcommand_required
)]
async fn comunicado(_ctx: Contexto<'_>) -> Result<(), Erro> {
    Ok(())
}

/// Send an announcement to everyone or to some teams
#[poise::command(slash_command, rename = "new", guild_only)]
async fn novo(ctx: Contexto<'_>) -> Result<(), Erro> {
    let poise::Context::Application(app) = ctx else {
        return Ok(());
    };
    let dados = ctx.data();
    let cargos = cargos(app.interaction.member.as_deref());
    if !do_servidor(dados, ctx.guild_id()) || !e_da_equipe(&cargos, &dados.config.areas) {
        ctx.send(so_para_voce(textos::SO_EQUIPE_ENVIA)).await?;
        return Ok(());
    }
    ctx.send(mensagens::menu_de_destino(&dados.config.areas))
        .await?;
    Ok(())
}

/// Announcements you sent
#[poise::command(slash_command, rename = "list", guild_only)]
async fn lista(ctx: Contexto<'_>) -> Result<(), Erro> {
    let poise::Context::Application(app) = ctx else {
        return Ok(());
    };
    let dados = ctx.data();
    if !do_servidor(dados, ctx.guild_id()) {
        ctx.send(so_para_voce(textos::SO_EQUIPE_VE)).await?;
        return Ok(());
    }
    let resultado = servico::listar(
        &Comunicados::novo(&dados.repo),
        &dados.config.areas,
        &cargos(app.interaction.member.as_deref()),
        dados.config.servidor_id,
        ctx.author().id.get() as i64,
        0,
    )
    .await;
    let resposta = match resultado {
        Ok((itens, tem_proxima)) => mensagens::lista(&itens, &dados.config.areas, 0, tem_proxima),
        Err(ErroEnviar::Banco(erro)) => return Err(erro.into()),
        Err(_) => so_para_voce(textos::SO_EQUIPE_VE),
    };
    ctx.send(resposta).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_comandos_sao_em_ingles() {
        let comando = comando_comunicado();
        assert_eq!(comando.name, "announcement");
        let nomes: Vec<&str> = comando
            .subcommands
            .iter()
            .map(|c| c.name.as_ref())
            .collect();
        assert_eq!(nomes, ["new", "list"]);
    }
}
