//! Validação do que a pessoa digita e as contas de data.

use chrono::{DateTime, Days, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;

pub const FUSO: Tz = chrono_tz::America::Sao_Paulo;
pub const MAX_TITULO: usize = 100;
pub const MAX_DESCRICAO: usize = 1000;
pub const MAX_MOTIVO: usize = 300;
const HORA_DO_LEMBRETE: u32 = 9;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    pub titulo: String,
    pub descricao: String,
    pub prazo: Option<NaiveDate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErroEntrada {
    Vazio(&'static str),
    Longo(&'static str, usize),
    PrazoInvalido,
    PrazoPassado,
}

/// A data de hoje no fuso da equipe.
pub fn hoje(agora: DateTime<Utc>) -> NaiveDate {
    agora.with_timezone(&FUSO).date_naive()
}

pub fn ler_entrada(
    titulo: &str,
    descricao: &str,
    prazo: &str,
    agora: DateTime<Utc>,
) -> Result<Entrada, ErroEntrada> {
    Ok(Entrada {
        titulo: ler_texto("título", titulo, MAX_TITULO)?,
        descricao: ler_texto("descrição", descricao, MAX_DESCRICAO)?,
        prazo: ler_prazo(prazo, hoje(agora))?,
    })
}

pub fn ler_motivo(motivo: &str) -> Result<String, ErroEntrada> {
    ler_texto("motivo", motivo, MAX_MOTIVO)
}

fn ler_texto(campo: &'static str, texto: &str, maximo: usize) -> Result<String, ErroEntrada> {
    let texto = texto.trim();
    if texto.is_empty() {
        return Err(ErroEntrada::Vazio(campo));
    }
    if texto.chars().count() > maximo {
        return Err(ErroEntrada::Longo(campo, maximo));
    }
    Ok(texto.to_owned())
}

fn ler_prazo(texto: &str, hoje: NaiveDate) -> Result<Option<NaiveDate>, ErroEntrada> {
    let texto = texto.trim();
    if texto.is_empty() {
        return Ok(None);
    }
    let prazo = ler_data(texto).ok_or(ErroEntrada::PrazoInvalido)?;
    if prazo < hoje {
        return Err(ErroEntrada::PrazoPassado);
    }
    Ok(Some(prazo))
}

/// `DD/MM/AAAA`, com o ano de quatro dígitos.
fn ler_data(texto: &str) -> Option<NaiveDate> {
    let ano_completo = texto.rsplit('/').next()?.len() == 4;
    if !ano_completo {
        return None;
    }
    NaiveDate::parse_from_str(texto, "%d/%m/%Y").ok()
}

/// 09:00 da véspera. `None` se esse horário já passou.
pub fn lembrar_em(prazo: NaiveDate, agora: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let vespera = prazo.checked_sub_days(Days::new(1))?;
    let local = vespera.and_hms_opt(HORA_DO_LEMBRETE, 0, 0)?;
    let momento = FUSO
        .from_local_datetime(&local)
        .earliest()?
        .with_timezone(&Utc);
    (momento > agora).then_some(momento)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(texto: &str) -> DateTime<Utc> {
        texto.parse().unwrap()
    }

    fn dia(a: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(a, m, d).unwrap()
    }

    fn agora() -> DateTime<Utc> {
        utc("2026-12-09T15:00:00Z")
    }

    #[test]
    fn aceita_sem_prazo() {
        let entrada = ler_entrada(" Título ", " Texto ", "  ", agora()).unwrap();
        assert_eq!(entrada.titulo, "Título");
        assert_eq!(entrada.descricao, "Texto");
        assert_eq!(entrada.prazo, None);
    }

    #[test]
    fn limites_100_1000_300_em_caracteres() {
        let titulo = "é".repeat(100);
        let descricao = "ç".repeat(1000);
        assert!(ler_entrada(&titulo, &descricao, "", agora()).is_ok());
        assert_eq!(
            ler_entrada(&"é".repeat(101), "d", "", agora()),
            Err(ErroEntrada::Longo("título", 100))
        );
        assert_eq!(
            ler_entrada("t", &"ç".repeat(1001), "", agora()),
            Err(ErroEntrada::Longo("descrição", 1000))
        );
        assert!(ler_motivo(&"ã".repeat(300)).is_ok());
        assert_eq!(
            ler_motivo(&"ã".repeat(301)),
            Err(ErroEntrada::Longo("motivo", 300))
        );
    }

    #[test]
    fn so_espacos_e_vazio() {
        assert_eq!(
            ler_entrada("   ", "d", "", agora()),
            Err(ErroEntrada::Vazio("título"))
        );
        assert_eq!(
            ler_entrada("t", " \n ", "", agora()),
            Err(ErroEntrada::Vazio("descrição"))
        );
        assert_eq!(ler_motivo(" "), Err(ErroEntrada::Vazio("motivo")));
    }

    #[test]
    fn prazo_31_02_invalido() {
        for texto in ["31/02/2027", "2027-01-10", "10/01", "10/01/27", "amanhã"] {
            assert_eq!(
                ler_entrada("t", "d", texto, agora()),
                Err(ErroEntrada::PrazoInvalido),
                "{texto}"
            );
        }
    }

    #[test]
    fn prazo_ontem_recusado_e_hoje_aceito() {
        assert_eq!(
            ler_entrada("t", "d", "08/12/2026", agora()),
            Err(ErroEntrada::PrazoPassado)
        );
        let entrada = ler_entrada("t", "d", "09/12/2026", agora()).unwrap();
        assert_eq!(entrada.prazo, Some(dia(2026, 12, 9)));
    }

    #[test]
    fn hoje_usa_sao_paulo() {
        assert_eq!(hoje(utc("2026-12-10T02:00:00Z")), dia(2026, 12, 9));
        assert_eq!(hoje(utc("2026-12-10T03:00:00Z")), dia(2026, 12, 10));
    }

    #[test]
    fn lembrete_09h_da_vespera() {
        assert_eq!(
            lembrar_em(dia(2026, 12, 20), agora()),
            Some(utc("2026-12-19T12:00:00Z"))
        );
    }

    #[test]
    fn sem_lembrete_se_o_horario_passou() {
        // Prazo amanhã: a véspera é hoje e as 09:00 (12:00 UTC) já passaram.
        assert_eq!(lembrar_em(dia(2026, 12, 10), agora()), None);
        assert_eq!(lembrar_em(dia(2026, 12, 9), agora()), None);
        assert!(lembrar_em(dia(2026, 12, 10), utc("2026-12-09T11:59:00Z")).is_some());
    }
}
