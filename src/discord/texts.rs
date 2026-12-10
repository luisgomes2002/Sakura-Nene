//! Respostas curtas, visíveis só para quem agiu.

use crate::request::domain::{Denied, Request, OPEN_LIMIT};
use crate::request::service::{ActionError, CreateError};

pub const TEAM_ONLY_OPEN: &str = "Só a equipe pode abrir pedidos.";
pub const TEAM_ONLY_VIEW: &str = "Só a equipe pode ver os pedidos.";

pub const INTERNAL_ERROR: &str = "Algo deu errado do meu lado. Tente de novo.";

pub fn action_error_text(error: &ActionError, area_name: &str) -> String {
    let denied = match error {
        ActionError::Missing => return "Esse pedido não existe mais.".to_owned(),
        ActionError::Database(_) => return INTERNAL_ERROR.to_owned(),
        ActionError::Denied(denied) => denied,
    };
    match denied {
        Denied::AreaOnly => format!("Só quem é de {area_name} pode fazer isso."),
        Denied::AssigneeOnly => "Só quem pegou o pedido pode fazer isso.".to_owned(),
        Denied::AssigneeOrAdminOnly => {
            "Só quem pegou o pedido ou um administrador pode soltá-lo.".to_owned()
        }
        Denied::RequesterOnly => "Só quem pediu pode cancelar.".to_owned(),
        Denied::StateChanged(state) => {
            format!("Esse pedido já mudou. Estado atual: {}.", state.label())
        }
    }
}

pub fn create_error_text(error: &CreateError) -> String {
    match error {
        CreateError::NotInTeam => TEAM_ONLY_OPEN.to_owned(),
        CreateError::Limit => {
            format!("Você já tem {OPEN_LIMIT} pedidos em aberto. Conclua ou cancele algum antes.")
        }
        CreateError::Publishing => {
            "Não consegui publicar no canal da área, então o pedido não foi \
                                  criado. Avise um administrador."
                .to_owned()
        }
        CreateError::Database(_) => INTERNAL_ERROR.to_owned(),
    }
}

pub fn confirmation_text(request: &Request, dm_delivered: bool) -> String {
    let id = request.id;
    if dm_delivered {
        format!("Pedido #{id} enviado. Mandei os detalhes por mensagem direta.")
    } else {
        format!(
            "Pedido #{id} enviado, mas não consegui te mandar mensagem direta. \
             Acompanhe ou cancele com `/request list`."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::domain::State;

    fn request() -> Request {
        Request {
            id: 12,
            server_id: 1,
            area: "rh".into(),
            title: "t".into(),
            description: "d".into(),
            deadline: None,
            state: State::Open,
            requester_id: 1,
            assignee_id: None,
            decline_reason: None,
            channel_id: 2,
            message_id: None,
        }
    }

    #[test]
    fn each_denial_says_who_can() {
        let cases = [
            (Denied::AreaOnly, "RH"),
            (Denied::AssigneeOnly, "quem pegou"),
            (Denied::AssigneeOrAdminOnly, "administrador"),
            (Denied::RequesterOnly, "quem pediu"),
            (Denied::StateChanged(State::Done), "Feito"),
        ];
        for (denied, snippet) in cases {
            let text = action_error_text(&ActionError::Denied(denied), "RH");
            assert!(text.contains(snippet), "{text}");
        }
    }

    #[test]
    fn limit_reply_says_10() {
        assert!(create_error_text(&CreateError::Limit).contains("10"));
        assert_eq!(create_error_text(&CreateError::NotInTeam), TEAM_ONLY_OPEN);
    }

    #[test]
    fn database_error_leaks_no_detail() {
        let error = ActionError::Database(sqlx::Error::Protocol("senha=123".into()));
        assert!(!action_error_text(&error, "RH").contains("123"));
    }

    #[test]
    fn confirmation_warns_when_dm_is_blocked() {
        assert!(confirmation_text(&request(), true).contains("#12"));
        assert!(!confirmation_text(&request(), true).contains("/request list"));
        assert!(confirmation_text(&request(), false).contains("/request list"));
    }
}
