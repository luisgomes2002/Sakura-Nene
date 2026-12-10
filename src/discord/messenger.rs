//! O `Messenger` de verdade.

use std::sync::Arc;

use poise::serenity_prelude::{self as serenity, ChannelId, CreateMessage, MessageId, UserId};

use super::messages;
use crate::config::Config;
use crate::request::domain::{Notice, Request};
use crate::request::service::{Failure, Messenger, Target};

pub struct Discord {
    pub http: Arc<serenity::Http>,
    pub config: Config,
}

impl Discord {
    /// Nome e cargo da área. Se ela saiu da configuração: a chave gravada e nenhum cargo.
    fn area<'a>(&'a self, request: &'a Request) -> (&'a str, Option<i64>) {
        match self.config.area(&request.area) {
            Some(area) => (&area.name, Some(area.role_id)),
            None => (&request.area, None),
        }
    }

    async fn in_channel(&self, request: &Request, message: CreateMessage) -> Result<i64, Failure> {
        let sent_message = channel(request)
            .send_message(self.http.as_ref(), message)
            .await
            .map_err(failure)?;
        Ok(sent_message.id.get() as i64)
    }

    async fn direct_message_to(&self, user_id: i64, message: CreateMessage) -> Result<(), Failure> {
        UserId::new(user_id as u64)
            .direct_message(self.http.as_ref(), message)
            .await
            .map_err(failure)?;
        Ok(())
    }
}

fn channel(request: &Request) -> ChannelId {
    ChannelId::new(request.channel_id as u64)
}

fn failure(error: serenity::Error) -> Failure {
    Failure(error.to_string())
}

impl Messenger for Discord {
    async fn publish(&self, request: &Request) -> Result<i64, Failure> {
        let (name, role) = self.area(request);
        self.in_channel(request, messages::card(request, name, role))
            .await
    }

    async fn update_card(&self, request: &Request) -> Result<(), Failure> {
        let Some(message_id) = request.message_id else {
            return Ok(());
        };
        let (name, _) = self.area(request);
        channel(request)
            .edit_message(
                self.http.as_ref(),
                MessageId::new(message_id as u64),
                messages::card_edit(request, name),
            )
            .await
            .map_err(failure)?;
        Ok(())
    }

    async fn notify(&self, user_id: i64, notice: Notice, request: &Request) -> Result<(), Failure> {
        self.direct_message_to(user_id, messages::direct_notice(notice, request))
            .await
    }

    async fn remind_person(&self, user_id: i64, request: &Request) -> Result<(), Failure> {
        self.direct_message_to(user_id, messages::direct_reminder(request))
            .await
    }

    async fn remind_channel(&self, target: Target, request: &Request) -> Result<(), Failure> {
        let (_, role) = self.area(request);
        self.in_channel(request, messages::channel_reminder(request, target, role))
            .await?;
        Ok(())
    }
}
