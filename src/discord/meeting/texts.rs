//! Respostas curtas, vistas só por quem agiu.

use crate::discord::texts::INTERNAL_ERROR;
use crate::meeting::domain::{Denied, DAILY_LIMIT, UPCOMING_LIMIT};
use crate::meeting::input::InputError;
use crate::meeting::service::{ActionError, CreateError};

pub const TEAM_ONLY_CREATE: &str = "Só a equipe pode marcar reuniões.";
pub const TEAM_ONLY_VIEW: &str = "Só a equipe pode ver as reuniões.";

pub fn create_error_text(error: &CreateError) -> String {
    let text = match error {
        CreateError::NotInTeam => TEAM_ONLY_CREATE,
        CreateError::NoGuests => "Não há ninguém nas áreas escolhidas.",
        CreateError::Limit => {
            return format!(
                "Limite atingido: até {UPCOMING_LIMIT} reuniões marcadas pela frente e \
                 {DAILY_LIMIT} criadas a cada 24 horas."
            )
        }
        CreateError::Members => {
            "Não consegui ver quem está no servidor. Avise um administrador: o Server Members \
             Intent precisa estar ligado."
        }
        CreateError::Publishing => {
            "Não consegui publicar a reunião. Avise um administrador: o bot precisa ver o canal e \
             enviar mensagens nele."
        }
        CreateError::Database(_) => INTERNAL_ERROR,
    };
    text.to_owned()
}

pub fn action_error_text(error: &ActionError) -> String {
    let text = match error {
        ActionError::Missing => "Essa reunião não existe.",
        ActionError::Denied(Denied::AuthorOrAdminOnly) => {
            "Só quem marcou ou um administrador pode cancelar."
        }
        ActionError::Denied(Denied::Cancelled) => "Esta reunião foi cancelada.",
        ActionError::Denied(Denied::Started) => "A reunião já começou.",
        ActionError::Denied(Denied::NotInvited) => "Você não foi convidado para esta reunião.",
        ActionError::Database(_) => INTERNAL_ERROR,
    };
    text.to_owned()
}

pub fn input_error_text(error: &InputError) -> String {
    match error {
        InputError::Empty(field) => format!("O campo {field} é obrigatório."),
        InputError::TooLong(field, maximum) => {
            format!("O campo {field} aceita no máximo {maximum} caracteres.")
        }
        InputError::InvalidDate => "Data inválida. Use DD/MM/AAAA, como 25/01/2027.".to_owned(),
        InputError::InvalidTime => "Hora inválida. Use HH:MM, como 14:30.".to_owned(),
        InputError::Past => "Esse horário já passou. Escolha um no futuro.".to_owned(),
        InputError::TooFar => "A reunião pode ser marcada no máximo para daqui a 1 ano.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(denied: Denied) -> String {
        action_error_text(&ActionError::Denied(denied))
    }

    #[test]
    fn each_denial_says_why() {
        assert!(from(Denied::AuthorOrAdminOnly).contains("quem marcou ou um administrador"));
        assert!(from(Denied::Cancelled).contains("cancelada"));
        assert!(from(Denied::Started).contains("já começou"));
        assert!(from(Denied::NotInvited).contains("não foi convidado"));
    }

    #[test]
    fn limit_reply_says_both_limits() {
        let text = create_error_text(&CreateError::Limit);
        assert!(text.contains("10") && text.contains("5 "), "{text}");
    }

    #[test]
    fn input_errors_explain_the_format() {
        assert!(input_error_text(&InputError::InvalidDate).contains("DD/MM/AAAA"));
        assert!(input_error_text(&InputError::InvalidTime).contains("HH:MM"));
    }
}
