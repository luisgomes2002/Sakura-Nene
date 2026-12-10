//! Respostas curtas, vistas só por quem agiu.

use crate::announcement::domain::{Denied, DAILY_LIMIT};
use crate::announcement::service::{ActionError, Nudge, SendError};
use crate::discord::texts::INTERNAL_ERROR;

pub const TEAM_ONLY_SEND: &str = "Só a equipe pode enviar comunicados.";
pub const TEAM_ONLY_VIEW: &str = "Só a equipe pode ver os comunicados.";

/// Quantos nomes cabem com folga numa resposta.
const MAX_BLOCKED_NAMES: usize = 50;

pub fn send_error_text(error: &SendError) -> String {
    let text = match error {
        SendError::NotInTeam => TEAM_ONLY_SEND,
        SendError::NoRecipients => "Não há ninguém nas áreas escolhidas.",
        SendError::Limit => {
            return format!(
                "Você já enviou {DAILY_LIMIT} comunicados nas últimas 24 horas. \
                 Tente mais tarde."
            )
        }
        SendError::Members => {
            "Não consegui ver quem está no servidor. Avise um administrador: o Server Members \
             Intent precisa estar ligado."
        }
        SendError::Publishing => {
            "Não consegui publicar o comunicado. Avise um administrador: o bot precisa ver o canal \
             e enviar mensagens nele."
        }
        SendError::Database(_) => INTERNAL_ERROR,
    };
    text.to_owned()
}

pub fn action_error_text(error: &ActionError) -> String {
    let text = match error {
        ActionError::Missing => "Esse comunicado não existe.",
        ActionError::Denied(Denied::AuthorOrAdminOnly) => {
            "Só quem enviou ou um administrador pode fazer isso."
        }
        ActionError::Denied(Denied::Cancelled) => "Este comunicado foi cancelado.",
        ActionError::Denied(Denied::NotRecipient) => "Este comunicado não foi enviado para você.",
        ActionError::Denied(Denied::NudgeLater(when)) => {
            return format!(
                "Já houve uma cobrança. Dá para cobrar de novo em <t:{}:f>.",
                when.timestamp()
            )
        }
        ActionError::Members => "Não consegui ver quem está no servidor. Nada foi enviado.",
        ActionError::Database(_) => INTERNAL_ERROR,
    };
    text.to_owned()
}

pub fn nudge_text(nudge: &Nudge) -> String {
    let Nudge {
        notified,
        blocked,
        without_card,
    } = nudge;
    if *notified == 0 && blocked.is_empty() && *without_card == 0 {
        return "Ninguém para cobrar agora.".to_owned();
    }
    let mut text = format!("Cobrança enviada para {notified} pessoa(s).");
    if *without_card > 0 {
        text = format!(
            "{text}\n{without_card} pessoa(s) ficaram de fora: o cartão do canal delas ainda não \
             foi registrado. Avise um administrador para reiniciar o bot."
        );
    }
    if blocked.is_empty() {
        return text;
    }
    let names: Vec<String> = blocked
        .iter()
        .take(MAX_BLOCKED_NAMES)
        .map(|id| format!("<@{id}>"))
        .collect();
    let rest = blocked.len().saturating_sub(MAX_BLOCKED_NAMES);
    let rest = if rest > 0 {
        format!(" e mais {rest}")
    } else {
        String::new()
    };
    format!(
        "{text}\nCom mensagem direta bloqueada: {}{rest}.",
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    fn from(denied: Denied) -> String {
        action_error_text(&ActionError::Denied(denied))
    }

    #[test]
    fn each_denial_says_why() {
        assert!(from(Denied::AuthorOrAdminOnly).contains("quem enviou ou um administrador"));
        assert!(from(Denied::Cancelled).contains("cancelado"));
        assert!(from(Denied::NotRecipient).contains("não foi enviado para você"));
    }

    #[test]
    fn nudge_later_shows_the_time() {
        let when = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        assert!(from(Denied::NudgeLater(when)).contains("<t:1800000000:f>"));
    }

    #[test]
    fn limit_reply_says_5() {
        assert!(send_error_text(&SendError::Limit).contains('5'));
    }

    #[test]
    fn nudge_reply_lists_blocked_within_2000() {
        let outcome = Nudge {
            notified: 3,
            blocked: (0..300).map(|i| i64::MAX - i).collect(),
            without_card: 0,
        };
        let text = nudge_text(&outcome);
        assert!(text.contains('3') && text.contains("bloqueada"));
        assert!(text.contains("e mais 250"), "{text}");
        assert!(text.chars().count() <= 2000);
        assert!(nudge_text(&Nudge::default()).contains("Ninguém"));
        let unpublished = Nudge {
            without_card: 2,
            ..Nudge::default()
        };
        let text = nudge_text(&unpublished);
        assert!(text.contains('2') && !text.contains("Ninguém"), "{text}");
    }
}
