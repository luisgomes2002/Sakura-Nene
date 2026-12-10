//! `/request new` e `/request list`. Os nomes em inglês são só o que a pessoa digita.

use poise::serenity_prelude as serenity;
use poise::CreateReply;

use super::{messages, texts, BotData, BotError};
use crate::request::domain::is_team_member;
use crate::request::service::{self, ListError};

type CommandContext<'a> = poise::Context<'a, BotData, BotError>;

pub fn request_command() -> poise::Command<BotData, BotError> {
    request()
}

/// Cargos do membro. Vazio fora de um servidor.
pub fn roles(member: Option<&serenity::Member>) -> Vec<i64> {
    member
        .map(|m| m.roles.iter().map(|role| role.get() as i64).collect())
        .unwrap_or_default()
}

fn is_our_server(data: &BotData, server: Option<serenity::GuildId>) -> bool {
    server.is_some_and(|id| id.get() as i64 == data.config.server_id)
}

fn only_for_you(text: impl Into<String>) -> CreateReply {
    CreateReply::default().content(text).ephemeral(true)
}

/// Requests between teams
#[poise::command(
    slash_command,
    rename = "request",
    guild_only,
    subcommands("open_new", "list"),
    subcommand_required
)]
async fn request(_ctx: CommandContext<'_>) -> Result<(), BotError> {
    Ok(())
}

/// Open a request for a team
#[poise::command(slash_command, rename = "new", guild_only)]
async fn open_new(
    ctx: CommandContext<'_>,
    #[description = "Team that will handle it"]
    #[autocomplete = "suggest_areas"]
    area: String,
) -> Result<(), BotError> {
    let poise::Context::Application(app) = ctx else {
        return Ok(());
    };
    let data = ctx.data();
    let roles = roles(app.interaction.member.as_deref());
    if !is_our_server(data, ctx.guild_id()) || !is_team_member(&roles, &data.config.areas) {
        ctx.send(only_for_you(texts::TEAM_ONLY_OPEN)).await?;
        return Ok(());
    }
    let Some(area) = data.config.area(&area) else {
        ctx.send(only_for_you("Escolha uma área da lista.")).await?;
        return Ok(());
    };
    // O formulário precisa ser a primeira resposta da interação.
    let form = serenity::CreateInteractionResponse::Modal(messages::new_form(area));
    app.interaction
        .create_response(ctx.serenity_context(), form)
        .await?;
    Ok(())
}

/// Your open requests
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
    let user = ctx.author().id.get() as i64;
    let result = service::list(
        &data.repo,
        &data.config.areas,
        &roles(app.interaction.member.as_deref()),
        data.config.server_id,
        user,
        0,
    )
    .await;
    let reply = match result {
        Ok((items, has_next)) => messages::list(&items, &data.config.areas, user, 0, has_next),
        Err(ListError::NotInTeam) => only_for_you(texts::TEAM_ONLY_VIEW),
        Err(ListError::Database(error)) => return Err(error.into()),
    };
    ctx.send(reply).await?;
    Ok(())
}

async fn suggest_areas(
    ctx: CommandContext<'_>,
    typed: &str,
) -> serenity::CreateAutocompleteResponse {
    let typed = typed.to_lowercase();
    let suggestions = ctx
        .data()
        .config
        .areas
        .iter()
        .filter(|area| area.name.to_lowercase().contains(&typed))
        .map(|area| serenity::AutocompleteChoice::new(area.name.clone(), area.key.clone()))
        .collect();
    serenity::CreateAutocompleteResponse::new().set_choices(suggestions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_in_english() {
        let command = request_command();
        assert_eq!(command.name, "request");
        let names: Vec<&str> = command
            .subcommands
            .iter()
            .map(|c| c.name.as_ref())
            .collect();
        assert_eq!(names, ["new", "list"]);
        assert_eq!(command.subcommands[0].parameters[0].name, "area");
    }
}
