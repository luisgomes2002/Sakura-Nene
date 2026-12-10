use poise::serenity_prelude as serenity;
use sakura_nene::config::Config;
use sakura_nene::discord::{comandos, eventos, Dados, Erro};
use sakura_nene::pedido::repo::Repo;

#[tokio::main]
async fn main() -> Result<(), Erro> {
    tracing_subscriber::fmt::init();
    dotenvy::dotenv().ok();
    let config = Config::ler(&std::fs::read_to_string("config.toml")?)?;
    let token = std::env::var("BOT_TOKEN").map_err(|_| "defina BOT_TOKEN no .env")?;
    let repo = Repo::abrir(&config.banco).await?;
    let dados = Dados { config, repo };

    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: vec![comandos::comando_pedido()],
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
        .setup(|ctx, ready, framework| {
            Box::pin(async move {
                let servidor = serenity::GuildId::new(dados.config.servidor_id as u64);
                poise::builtins::register_in_guild(ctx, &framework.options().commands, servidor)
                    .await?;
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

/// O padrão do poise mostra o erro à pessoa, o que pode expor detalhes internos.
async fn registrar_erro(erro: poise::FrameworkError<'_, Dados, Erro>) {
    tracing::error!(%erro, "falha ao tratar uma interação");
    if let Some(ctx) = erro.ctx() {
        let resposta = poise::CreateReply::default()
            .content("Algo deu errado do meu lado. Tente de novo.")
            .ephemeral(true);
        if let Err(falha) = ctx.send(resposta).await {
            tracing::warn!(erro = %falha, "não consegui avisar a pessoa");
        }
    }
}
