//! Respostas curtas, visíveis só para quem agiu.

use crate::pedido::dominio::{Negado, Pedido, LIMITE_ABERTOS};
use crate::pedido::servico::{ErroAcao, ErroCriar};

pub const SO_EQUIPE_ABRE: &str = "Só a equipe pode abrir pedidos.";
pub const SO_EQUIPE_VE: &str = "Só a equipe pode ver os pedidos.";

pub const ERRO_INTERNO: &str = "Algo deu errado do meu lado. Tente de novo.";

pub fn texto_do_erro_de_acao(erro: &ErroAcao, nome_area: &str) -> String {
    let negado = match erro {
        ErroAcao::Inexistente => return "Esse pedido não existe mais.".to_owned(),
        ErroAcao::Banco(_) => return ERRO_INTERNO.to_owned(),
        ErroAcao::Negado(negado) => negado,
    };
    match negado {
        Negado::SoArea => format!("Só quem é de {nome_area} pode fazer isso."),
        Negado::SoResponsavel => "Só quem pegou o pedido pode fazer isso.".to_owned(),
        Negado::SoResponsavelOuAdmin => {
            "Só quem pegou o pedido ou um administrador pode soltá-lo.".to_owned()
        }
        Negado::SoSolicitante => "Só quem pediu pode cancelar.".to_owned(),
        Negado::EstadoMudou(estado) => {
            format!("Esse pedido já mudou. Estado atual: {}.", estado.rotulo())
        }
    }
}

pub fn texto_do_erro_de_criar(erro: &ErroCriar) -> String {
    match erro {
        ErroCriar::ForaDaEquipe => SO_EQUIPE_ABRE.to_owned(),
        ErroCriar::Limite => format!(
            "Você já tem {LIMITE_ABERTOS} pedidos em aberto. Conclua ou cancele algum antes."
        ),
        ErroCriar::Publicacao => "Não consegui publicar no canal da área, então o pedido não foi \
                                  criado. Avise um administrador."
            .to_owned(),
        ErroCriar::Banco(_) => ERRO_INTERNO.to_owned(),
    }
}

pub fn texto_da_confirmacao(pedido: &Pedido, dm_entregue: bool) -> String {
    let id = pedido.id;
    if dm_entregue {
        format!("Pedido #{id} enviado. Mandei os detalhes por mensagem direta.")
    } else {
        format!(
            "Pedido #{id} enviado, mas não consegui te mandar mensagem direta. \
             Acompanhe ou cancele com `/pedido lista`."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pedido::dominio::Estado;

    fn pedido() -> Pedido {
        Pedido {
            id: 12,
            servidor_id: 1,
            area: "rh".into(),
            titulo: "t".into(),
            descricao: "d".into(),
            prazo: None,
            estado: Estado::Aberto,
            solicitante_id: 1,
            responsavel_id: None,
            motivo_recusa: None,
            canal_id: 2,
            mensagem_id: None,
        }
    }

    #[test]
    fn cada_negacao_diz_quem_pode() {
        let casos = [
            (Negado::SoArea, "RH"),
            (Negado::SoResponsavel, "quem pegou"),
            (Negado::SoResponsavelOuAdmin, "administrador"),
            (Negado::SoSolicitante, "quem pediu"),
            (Negado::EstadoMudou(Estado::Feito), "Feito"),
        ];
        for (negado, trecho) in casos {
            let texto = texto_do_erro_de_acao(&ErroAcao::Negado(negado), "RH");
            assert!(texto.contains(trecho), "{texto}");
        }
    }

    #[test]
    fn limite_informa_10() {
        assert!(texto_do_erro_de_criar(&ErroCriar::Limite).contains("10"));
        assert_eq!(
            texto_do_erro_de_criar(&ErroCriar::ForaDaEquipe),
            SO_EQUIPE_ABRE
        );
    }

    #[test]
    fn erro_de_banco_nao_vaza_detalhe() {
        let erro = ErroAcao::Banco(sqlx::Error::Protocol("senha=123".into()));
        assert!(!texto_do_erro_de_acao(&erro, "RH").contains("123"));
    }

    #[test]
    fn confirmacao_avisa_quando_a_dm_esta_bloqueada() {
        assert!(texto_da_confirmacao(&pedido(), true).contains("#12"));
        assert!(!texto_da_confirmacao(&pedido(), true).contains("/pedido lista"));
        assert!(texto_da_confirmacao(&pedido(), false).contains("/pedido lista"));
    }
}
