//! O `MeetingMessenger` de verdade.

use poise::serenity_prelude::{self as serenity, ChannelId, MessageId, UserId};

use super::messages;
use crate::announcement::service::AnnouncementMessenger;
use crate::audience::TeamMember;
use crate::discord::messenger::Discord;
use crate::meeting::domain::Meeting;
use crate::meeting::service::MeetingMessenger;
use crate::request::service::Failure;

fn channel(channel_id: i64) -> ChannelId {
    ChannelId::new(channel_id as u64)
}

fn failure(error: serenity::Error) -> Failure {
    Failure(error.to_string())
}

impl Discord {
    async fn direct_to(
        &self,
        user_id: i64,
        message: serenity::CreateMessage,
    ) -> Result<(), Failure> {
        UserId::new(user_id as u64)
            .direct_message(self.http.as_ref(), message)
            .await
            .map_err(failure)?;
        Ok(())
    }
}

impl MeetingMessenger for Discord {
    /// A mesma leitura dos comunicados.
    async fn members(&self) -> Result<Vec<TeamMember>, Failure> {
        AnnouncementMessenger::members(self).await
    }

    async fn publish(&self, meeting: &Meeting, channel_id: i64) -> Result<i64, Failure> {
        let message = messages::card(meeting, &self.config.areas);
        let sent = channel(channel_id)
            .send_message(self.http.as_ref(), message)
            .await
            .map_err(failure)?;
        Ok(sent.id.get() as i64)
    }

    async fn update(
        &self,
        meeting: &Meeting,
        channel_id: i64,
        message_id: i64,
        closed: bool,
    ) -> Result<(), Failure> {
        let edit = messages::card_edit(meeting, &self.config.areas, closed);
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

    async fn notify_cancelled(&self, meeting: &Meeting, user_id: i64) -> Result<(), Failure> {
        self.direct_to(user_id, messages::cancelled_notice(meeting))
            .await
    }

    async fn remind(
        &self,
        meeting: &Meeting,
        user_id: i64,
        channel_id: i64,
        message_id: Option<i64>,
    ) -> Result<(), Failure> {
        let link = message_id.map(|message| {
            format!(
                "https://discord.com/channels/{}/{channel_id}/{message}",
                meeting.server_id
            )
        });
        self.direct_to(user_id, messages::reminder(meeting, link.as_deref()))
            .await
    }
}
