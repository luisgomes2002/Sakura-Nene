//! Respostas curtas, vistas só por quem agiu.

use crate::comunicado::dominio::{Negado, LIMITE_DIARIO};
use crate::comunicado::servico::{Cobranca, ErroAcao, ErroEnviar};
use crate::discord::textos::ERRO_INTERNO;

pub const SO_EQUIPE_ENVIA: &str = "Só a equipe pode enviar comunicados.";
pub const SO_EQUIPE_VE: &str = "Só a equipe pode ver os comunicados.";

/// Quantos nomes cabem com folga numa resposta.
const MAXIMO_DE_BLOQUEADOS: usize = 50;

pub fn texto_do_erro_de_envio(erro: &ErroEnviar) -> String {
    let texto = match erro {
        ErroEnviar::ForaDaEquipe => SO_EQUIPE_ENVIA,
        ErroEnviar::SemNinguem => "Não há ninguém nas áreas escolhidas.",
        ErroEnviar::Limite => {
            return format!(
                "Você já enviou {LIMITE_DIARIO} comunicados nas últimas 24 horas. \
                 Tente mais tarde."
            )
        }
        ErroEnviar::Membros => {
            "Não consegui ver quem está no servidor. Avise um administrador: o Server Members \
             Intent precisa estar ligado."
        }
        ErroEnviar::Publicacao => {
            "Não consegui publicar o comunicado. Avise um administrador: o bot precisa ver o canal \
             e enviar mensagens nele."
        }
        ErroEnviar::Banco(_) => ERRO_INTERNO,
    };
    texto.to_owned()
}

pub fn texto_do_erro_de_acao(erro: &ErroAcao) -> String {
    let texto = match erro {
        ErroAcao::Inexistente => "Esse comunicado não existe.",
        ErroAcao::Negado(Negado::SoAutorOuAdmin) => {
            "Só quem enviou ou um administrador pode fazer isso."
        }
        ErroAcao::Negado(Negado::Cancelado) => "Este comunicado foi cancelado.",
        ErroAcao::Negado(Negado::NaoEDestinatario) => "Este comunicado não foi enviado para você.",
        ErroAcao::Negado(Negado::CobrarDepois(quando)) => {
            return format!(
                "Já houve uma cobrança. Dá para cobrar de novo em <t:{}:f>.",
                quando.timestamp()
            )
        }
        ErroAcao::Membros => "Não consegui ver quem está no servidor. Nada foi enviado.",
        ErroAcao::Banco(_) => ERRO_INTERNO,
    };
    texto.to_owned()
}

pub fn texto_da_cobranca(cobranca: &Cobranca) -> String {
    let Cobranca {
        avisados,
        bloqueados,
        sem_cartao,
    } = cobranca;
    if *avisados == 0 && bloqueados.is_empty() && *sem_cartao == 0 {
        return "Ninguém para cobrar agora.".to_owned();
    }
    let mut texto = format!("Cobrança enviada para {avisados} pessoa(s).");
    if *sem_cartao > 0 {
        texto = format!(
            "{texto}\n{sem_cartao} pessoa(s) ficaram de fora: o cartão do canal delas ainda não \
             foi registrado. Avise um administrador para reiniciar o bot."
        );
    }
    if bloqueados.is_empty() {
        return texto;
    }
    let nomes: Vec<String> = bloqueados
        .iter()
        .take(MAXIMO_DE_BLOQUEADOS)
        .map(|id| format!("<@{id}>"))
        .collect();
    let resto = bloqueados.len().saturating_sub(MAXIMO_DE_BLOQUEADOS);
    let resto = if resto > 0 {
        format!(" e mais {resto}")
    } else {
        String::new()
    };
    format!(
        "{texto}\nCom mensagem direta bloqueada: {}{resto}.",
        nomes.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    fn de(negado: Negado) -> String {
        texto_do_erro_de_acao(&ErroAcao::Negado(negado))
    }

    #[test]
    fn cada_negacao_diz_o_motivo() {
        assert!(de(Negado::SoAutorOuAdmin).contains("quem enviou ou um administrador"));
        assert!(de(Negado::Cancelado).contains("cancelado"));
        assert!(de(Negado::NaoEDestinatario).contains("não foi enviado para você"));
    }

    #[test]
    fn cobrar_depois_mostra_o_horario() {
        let quando = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        assert!(de(Negado::CobrarDepois(quando)).contains("<t:1800000000:f>"));
    }

    #[test]
    fn limite_informa_5() {
        assert!(texto_do_erro_de_envio(&ErroEnviar::Limite).contains('5'));
    }

    #[test]
    fn cobranca_lista_bloqueados_sem_estourar_2000() {
        let feita = Cobranca {
            avisados: 3,
            bloqueados: (0..300).map(|i| i64::MAX - i).collect(),
            sem_cartao: 0,
        };
        let texto = texto_da_cobranca(&feita);
        assert!(texto.contains('3') && texto.contains("bloqueada"));
        assert!(texto.contains("e mais 250"), "{texto}");
        assert!(texto.chars().count() <= 2000);
        assert!(texto_da_cobranca(&Cobranca::default()).contains("Ninguém"));
        let pendente = Cobranca {
            sem_cartao: 2,
            ..Cobranca::default()
        };
        let texto = texto_da_cobranca(&pendente);
        assert!(texto.contains('2') && !texto.contains("Ninguém"), "{texto}");
    }
}
