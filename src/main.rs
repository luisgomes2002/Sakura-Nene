use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Utc};
use poise::serenity_prelude as serenity;
use sakura_nene::comunicado::repo::Comunicados;
use sakura_nene::comunicado::servico::republicar_pendentes as republicar_comunicados;
use sakura_nene::config::Config;
use sakura_nene::discord::mensageiro::Discord;
use sakura_nene::discord::{comandos, comunicado, eventos, textos, Dados, Erro};
use sakura_nene::pedido::repo::Repo;
use sakura_nene::pedido::servico::{enviar_lembretes, republicar_pendentes, Memoria};

#[tokio::main]
async fn main() -> Result<(), Erro> {
    tracing_subscriber::fmt::init();
    dotenvy::dotenv().ok();
    let config = Config::do_arquivo(Path::new("config/config.toml"))?;
    let token = std::env::var("BOT_TOKEN").map_err(|_| "defina BOT_TOKEN no .env")?;
    let repo = Repo::abrir(&config.banco).await?;
    let dados = Dados { config, repo };
    let inicio = Utc::now();

    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: vec![
                comandos::comando_pedido(),
                comunicado::comandos::comando_comunicado(),
            ],
            event_handler: |framework, evento| {
                Box::pin(eventos::tratar(
                    framework.serenity_context,
                    evento,
                    framework.user_data,
                ))
            },
            on_error: |erro| Box::pin(registrar_erro(erro)),
            ..Default::default()
        })
        .setup(move |ctx, ready, framework| {
            Box::pin(async move {
                let servidor = serenity::GuildId::new(dados.config.servidor_id as u64);
                poise::builtins::register_in_guild(ctx, &framework.options().commands, servidor)
                    .await?;
                let discord = Discord {
                    http: ctx.http.clone(),
                    config: dados.config.clone(),
                };
                tokio::spawn(rotina(dados.repo.clone(), discord, inicio));
                tracing::info!(bot = %ready.user.name, "no ar");
                Ok(dados)
            })
        })
        .build();

    serenity::ClientBuilder::new(token, serenity::GatewayIntents::non_privileged())
        .framework(framework)
        .await?
        .start()
        .await?;
    Ok(())
}

/// Ao iniciar e a cada minuto: cartões que faltaram e lembretes vencidos.
async fn rotina(repo: Repo, discord: Discord, inicio: DateTime<Utc>) {
    let mut relogio = tokio::time::interval(Duration::from_secs(60));
    let mut memoria = Memoria::default();
    let comunicados = Comunicados::novo(&repo);
    let mut cartoes_publicados = HashMap::new();
    loop {
        relogio.tick().await;
        if let Err(erro) = republicar_pendentes(&repo, &discord, inicio, &mut memoria).await {
            tracing::error!(%erro, "não li os pedidos sem cartão");
        }
        if let Err(erro) = enviar_lembretes(&repo, &discord, Utc::now(), &mut memoria).await {
            tracing::error!(%erro, "não li os lembretes");
        }
        let republicacao =
            republicar_comunicados(&comunicados, &discord, inicio, &mut cartoes_publicados);
        if let Err(erro) = republicacao.await {
            tracing::error!(%erro, "não li os comunicados sem cartão");
        }
    }
}

/// O padrão do poise mostra o erro à pessoa, o que pode expor detalhes internos.
async fn registrar_erro(erro: poise::FrameworkError<'_, Dados, Erro>) {
    tracing::error!(%erro, "falha ao tratar uma interação");
    if let Some(ctx) = erro.ctx() {
        let resposta = poise::CreateReply::default()
            .content(textos::ERRO_INTERNO)
            .ephemeral(true);
        if let Err(falha) = ctx.send(resposta).await {
            tracing::warn!(erro = %falha, "não consegui avisar a pessoa");
        }
    }
}
