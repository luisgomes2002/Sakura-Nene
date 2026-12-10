//! O `AnnouncementMessenger` de verdade.

use poise::serenity_prelude::{self as serenity, ChannelId, GuildId, MessageId, UserId};

use super::messages;
use crate::announcement::domain::{Announcement, TeamMember};
use crate::announcement::service::AnnouncementMessenger;
use crate::discord::messenger::Discord;
use crate::request::service::Failure;

/// O máximo por chamada da API.
const MEMBERS_PER_PAGE: u64 = 1000;

fn channel(channel_id: i64) -> ChannelId {
    ChannelId::new(channel_id as u64)
}

fn failure(error: serenity::Error) -> Failure {
    Failure(error.to_string())
}

fn member(m: &serenity::Member) -> TeamMember {
    TeamMember {
        id: m.user.id.get() as i64,
        bot: m.user.bot,
        roles: m.roles.iter().map(|role| role.get() as i64).collect(),
    }
}

impl AnnouncementMessenger for Discord {
    /// Exige o *Server Members Intent* ligado no Developer Portal.
    async fn members(&self) -> Result<Vec<TeamMember>, Failure> {
        let server = GuildId::new(self.config.server_id as u64);
        let mut everyone = Vec::new();
        let mut after = None;
        loop {
            let page = server
                .members(self.http.as_ref(), Some(MEMBERS_PER_PAGE), after)
                .await
                .map_err(failure)?;
            everyone.extend(page.iter().map(member));
            if (page.len() as u64) < MEMBERS_PER_PAGE {
                return Ok(everyone);
            }
            after = page.last().map(|m| m.user.id);
        }
    }

    async fn publish(&self, announcement: &Announcement, channel_id: i64) -> Result<i64, Failure> {
        let message = messages::card(announcement, &self.config.areas);
        let sent_message = channel(channel_id)
            .send_message(self.http.as_ref(), message)
            .await
            .map_err(failure)?;
        Ok(sent_message.id.get() as i64)
    }

    async fn update(
        &self,
        announcement: &Announcement,
        channel_id: i64,
        message_id: i64,
    ) -> Result<(), Failure> {
        let edit = messages::card_edit(announcement, &self.config.areas);
        channel(channel_id)
            .edit_message(self.http.as_ref(), MessageId::new(message_id as u64), edit)
            .await
            .map_err(failure)?;
        Ok(())
    }

    async fn delete(&self, channel_id: i64, message_id: i64) -> Result<(), Failure> {
        channel(channel_id)
            .delete_message(self.http.as_ref(), MessageId::new(message_id as u64))
            .await
            .map_err(failure)
    }

    async fn nudge(
        &self,
        announcement: &Announcement,
        user_id: i64,
        channel_id: i64,
        message_id: i64,
    ) -> Result<(), Failure> {
        let link = format!(
            "https://discord.com/channels/{}/{channel_id}/{message_id}",
            announcement.server_id
        );
        UserId::new(user_id as u64)
            .direct_message(self.http.as_ref(), messages::nudge(announcement, &link))
            .await
            .map_err(failure)?;
        Ok(())
    }
}
