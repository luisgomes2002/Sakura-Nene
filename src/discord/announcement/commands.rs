//! `/announcement new` e `/announcement list`.

use poise::serenity_prelude as serenity;
use poise::CreateReply;

use super::{messages, texts};
use crate::announcement::repo::Announcements;
use crate::announcement::service::{self, SendError};
use crate::discord::commands::roles;
use crate::discord::{BotData, BotError};
use crate::request::domain::is_team_member;

type CommandContext<'a> = poise::Context<'a, BotData, BotError>;

pub fn announcement_command() -> poise::Command<BotData, BotError> {
    announcement()
}

fn is_our_server(data: &BotData, server: Option<serenity::GuildId>) -> bool {
    server.is_some_and(|id| id.get() as i64 == data.config.server_id)
}

fn only_for_you(text: impl Into<String>) -> CreateReply {
    CreateReply::default().content(text).ephemeral(true)
}

/// Announcements to the team
#[poise::command(
    slash_command,
    rename = "announcement",
    guild_only,
    subcommands("open_new", "list"),
    subcommand_required
)]
async fn announcement(_ctx: CommandContext<'_>) -> Result<(), BotError> {
    Ok(())
}

/// Send an announcement to everyone or to some teams
#[poise::command(slash_command, rename = "new", guild_only)]
async fn open_new(ctx: CommandContext<'_>) -> Result<(), BotError> {
    let poise::Context::Application(app) = ctx else {
        return Ok(());
    };
    let data = ctx.data();
    let roles = roles(app.interaction.member.as_deref());
    if !is_our_server(data, ctx.guild_id()) || !is_team_member(&roles, &data.config.areas) {
        ctx.send(only_for_you(texts::TEAM_ONLY_SEND)).await?;
        return Ok(());
    }
    ctx.send(messages::audience_menu(&data.config.areas))
        .await?;
    Ok(())
}

/// Announcements you sent
#[poise::command(slash_command, rename = "list", guild_only)]
async fn list(ctx: CommandContext<'_>) -> Result<(), BotError> {
    let poise::Context::Application(app) = ctx else {
        return Ok(());
    };
    let data = ctx.data();
    if !is_our_server(data, ctx.guild_id()) {
        ctx.send(only_for_you(texts::TEAM_ONLY_VIEW)).await?;
        return Ok(());
    }
    let result = service::list(
        &Announcements::new_item(&data.repo),
        &data.config.areas,
        &roles(app.interaction.member.as_deref()),
        data.config.server_id,
        ctx.author().id.get() as i64,
        0,
    )
    .await;
    let reply = match result {
        Ok((items, has_next)) => messages::list(&items, &data.config.areas, 0, has_next),
        Err(SendError::Database(error)) => return Err(error.into()),
        Err(_) => only_for_you(texts::TEAM_ONLY_VIEW),
    };
    ctx.send(reply).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_in_english() {
        let command = announcement_command();
        assert_eq!(command.name, "announcement");
        let names: Vec<&str> = command
            .subcommands
            .iter()
            .map(|c| c.name.as_ref())
            .collect();
        assert_eq!(names, ["new", "list"]);
    }
}
