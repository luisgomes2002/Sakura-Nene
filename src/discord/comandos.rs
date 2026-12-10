//! `/pedido novo` e `/pedido lista`.

use poise::serenity_prelude as serenity;
use poise::CreateReply;

use super::{mensagens, textos, Dados, Erro};
use crate::pedido::dominio::e_da_equipe;
use crate::pedido::servico::{self, ErroListar};

type Contexto<'a> = poise::Context<'a, Dados, Erro>;

pub fn comando_pedido() -> poise::Command<Dados, Erro> {
    pedido()
}

/// Cargos do membro. Vazio fora de um servidor.
pub fn cargos(membro: Option<&serenity::Member>) -> Vec<i64> {
    membro
        .map(|m| m.roles.iter().map(|cargo| cargo.get() as i64).collect())
        .unwrap_or_default()
}

fn do_servidor(dados: &Dados, servidor: Option<serenity::GuildId>) -> bool {
    servidor.is_some_and(|id| id.get() as i64 == dados.config.servidor_id)
}

fn so_para_voce(texto: impl Into<String>) -> CreateReply {
    CreateReply::default().content(texto).ephemeral(true)
}

/// Pedidos entre as áreas
#[poise::command(
    slash_command,
    guild_only,
    subcommands("novo", "lista"),
    subcommand_required
)]
async fn pedido(_ctx: Contexto<'_>) -> Result<(), Erro> {
    Ok(())
}

/// Abre um pedido para uma área
#[poise::command(slash_command, guild_only)]
async fn novo(
    ctx: Contexto<'_>,
    #[description = "Área que vai atender"]
    #[autocomplete = "sugerir_areas"]
    area: String,
) -> Result<(), Erro> {
    let poise::Context::Application(app) = ctx else {
        return Ok(());
    };
    let dados = ctx.data();
    let cargos = cargos(app.interaction.member.as_deref());
    if !do_servidor(dados, ctx.guild_id()) || !e_da_equipe(&cargos, &dados.config.areas) {
        ctx.send(so_para_voce(textos::SO_EQUIPE_ABRE)).await?;
        return Ok(());
    }
    let Some(area) = dados.config.area(&area) else {
        ctx.send(so_para_voce("Escolha uma área da lista.")).await?;
        return Ok(());
    };
    // O formulário precisa ser a primeira resposta da interação.
    let formulario = serenity::CreateInteractionResponse::Modal(mensagens::formulario_novo(area));
    app.interaction
        .create_response(ctx.serenity_context(), formulario)
        .await?;
    Ok(())
}

/// Seus pedidos em aberto
#[poise::command(slash_command, guild_only)]
async fn lista(ctx: Contexto<'_>) -> Result<(), Erro> {
    let poise::Context::Application(app) = ctx else {
        return Ok(());
    };
    let dados = ctx.data();
    if !do_servidor(dados, ctx.guild_id()) {
        ctx.send(so_para_voce(textos::SO_EQUIPE_VE)).await?;
        return Ok(());
    }
    let usuario = ctx.author().id.get() as i64;
    let resultado = servico::listar(
        &dados.repo,
        &dados.config.areas,
        &cargos(app.interaction.member.as_deref()),
        dados.config.servidor_id,
        usuario,
        0,
    )
    .await;
    let resposta = match resultado {
        Ok((itens, tem_proxima)) => {
            mensagens::lista(&itens, &dados.config.areas, usuario, 0, tem_proxima)
        }
        Err(ErroListar::ForaDaEquipe) => so_para_voce(textos::SO_EQUIPE_VE),
        Err(ErroListar::Banco(erro)) => return Err(erro.into()),
    };
    ctx.send(resposta).await?;
    Ok(())
}

async fn sugerir_areas(ctx: Contexto<'_>, digitado: &str) -> serenity::CreateAutocompleteResponse {
    let digitado = digitado.to_lowercase();
    let sugestoes = ctx
        .data()
        .config
        .areas
        .iter()
        .filter(|area| area.nome.to_lowercase().contains(&digitado))
        .map(|area| serenity::AutocompleteChoice::new(area.nome.clone(), area.chave.clone()))
        .collect();
    serenity::CreateAutocompleteResponse::new().set_choices(sugestoes)
}
