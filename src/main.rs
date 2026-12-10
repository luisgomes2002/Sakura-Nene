use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Utc};
use poise::serenity_prelude as serenity;
use sakura_nene::announcement::repo::Announcements;
use sakura_nene::announcement::service::republish_pending as republish_announcements;
use sakura_nene::config::Config;
use sakura_nene::discord::messenger::Discord;
use sakura_nene::discord::{announcement, commands, events, meeting, texts, BotData, BotError};
use sakura_nene::meeting::repo::Meetings;
use sakura_nene::meeting::service::{
    republish_pending as republish_meetings, send_reminders as send_meeting_reminders,
};
use sakura_nene::request::repo::Repo;
use sakura_nene::request::service::{republish_pending, send_reminders, Memory};

#[tokio::main]
async fn main() -> Result<(), BotError> {
    tracing_subscriber::fmt::init();
    dotenvy::dotenv().ok();
    let config = Config::from_file(Path::new("config/config.toml"))?;
    let token = std::env::var("BOT_TOKEN").map_err(|_| "defina BOT_TOKEN no .env")?;
    let repo = Repo::open(&config.database).await?;
    let data = BotData { config, repo };
    let started_at = Utc::now();

    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: vec![
                commands::request_command(),
                announcement::commands::announcement_command(),
                meeting::commands::meeting_command(),
            ],
            event_handler: |framework, event| {
                Box::pin(events::handle(
                    framework.serenity_context,
                    event,
                    framework.user_data,
                ))
            },
            on_error: |error| Box::pin(log_error(error)),
            ..Default::default()
        })
        .setup(move |ctx, ready, framework| {
            Box::pin(async move {
                let server = serenity::GuildId::new(data.config.server_id as u64);
                poise::builtins::register_in_guild(ctx, &framework.options().commands, server)
                    .await?;
                let discord = Discord {
                    http: ctx.http.clone(),
                    config: data.config.clone(),
                };
                tokio::spawn(routine(data.repo.clone(), discord, started_at));
                tracing::info!(bot = %ready.user.name, "no ar");
                Ok(data)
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
async fn routine(repo: Repo, discord: Discord, started_at: DateTime<Utc>) {
    let mut clock = tokio::time::interval(Duration::from_secs(60));
    let mut memory = Memory::default();
    let announcements = Announcements::new_item(&repo);
    let mut published_cards = HashMap::new();
    let meetings = Meetings::new(&repo);
    let mut published_meetings = HashMap::new();
    let mut reminded_guests = HashSet::new();
    loop {
        clock.tick().await;
        if let Err(error) = republish_pending(&repo, &discord, started_at, &mut memory).await {
            tracing::error!(%error, "não li os pedidos sem cartão");
        }
        if let Err(error) = send_reminders(&repo, &discord, Utc::now(), &mut memory).await {
            tracing::error!(%error, "não li os lembretes");
        }
        let republishing =
            republish_announcements(&announcements, &discord, started_at, &mut published_cards);
        if let Err(error) = republishing.await {
            tracing::error!(%error, "não li os comunicados sem cartão");
        }
        let reminding =
            send_meeting_reminders(&meetings, &discord, Utc::now(), &mut reminded_guests);
        if let Err(error) = reminding.await {
            tracing::error!(%error, "não li os lembretes de reunião");
        }
        let republishing = republish_meetings(
            &meetings,
            &discord,
            started_at,
            Utc::now(),
            &mut published_meetings,
        );
        if let Err(error) = republishing.await {
            tracing::error!(%error, "não li as reuniões sem cartão");
        }
    }
}

/// O padrão do poise mostra o erro à pessoa, o que pode expor detalhes internos.
async fn log_error(error: poise::FrameworkError<'_, BotData, BotError>) {
    tracing::error!(%error, "falha ao tratar uma interação");
    if let Some(ctx) = error.ctx() {
        let reply = poise::CreateReply::default()
            .content(texts::INTERNAL_ERROR)
            .ephemeral(true);
        if let Err(failure) = ctx.send(reply).await {
            tracing::warn!(error = %failure, "não consegui avisar a pessoa");
        }
    }
}
