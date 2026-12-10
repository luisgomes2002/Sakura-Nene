//! Validação do que a pessoa digita e as contas de data.

use chrono::{DateTime, Days, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;

pub const TIMEZONE: Tz = chrono_tz::America::Sao_Paulo;
pub const MAX_TITLE: usize = 100;
pub const MAX_DESCRIPTION: usize = 1000;
pub const MAX_REASON: usize = 300;
const REMINDER_HOUR: u32 = 9;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub title: String,
    pub description: String,
    pub deadline: Option<NaiveDate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    Empty(&'static str),
    TooLong(&'static str, usize),
    InvalidDeadline,
    PastDeadline,
}

/// A data de hoje no fuso da equipe.
pub fn today(now: DateTime<Utc>) -> NaiveDate {
    now.with_timezone(&TIMEZONE).date_naive()
}

pub fn parse_input(
    title: &str,
    description: &str,
    deadline: &str,
    now: DateTime<Utc>,
) -> Result<Input, InputError> {
    Ok(Input {
        title: parse_text("título", title, MAX_TITLE)?,
        description: parse_text("descrição", description, MAX_DESCRIPTION)?,
        deadline: parse_deadline(deadline, today(now))?,
    })
}

pub fn parse_reason(reason: &str) -> Result<String, InputError> {
    parse_text("motivo", reason, MAX_REASON)
}

fn parse_text(field: &'static str, text: &str, maximum: usize) -> Result<String, InputError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(InputError::Empty(field));
    }
    if text.chars().count() > maximum {
        return Err(InputError::TooLong(field, maximum));
    }
    Ok(text.to_owned())
}

fn parse_deadline(text: &str, today: NaiveDate) -> Result<Option<NaiveDate>, InputError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let deadline = parse_date(text).ok_or(InputError::InvalidDeadline)?;
    if deadline < today {
        return Err(InputError::PastDeadline);
    }
    Ok(Some(deadline))
}

/// `DD/MM/AAAA`, com o ano de quatro dígitos.
fn parse_date(text: &str) -> Option<NaiveDate> {
    let full_year = text.rsplit('/').next()?.len() == 4;
    if !full_year {
        return None;
    }
    NaiveDate::parse_from_str(text, "%d/%m/%Y").ok()
}

/// 09:00 da véspera. `None` se esse horário já passou.
pub fn remind_at(deadline: NaiveDate, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let eve = deadline.checked_sub_days(Days::new(1))?;
    let local = eve.and_hms_opt(REMINDER_HOUR, 0, 0)?;
    let moment = TIMEZONE
        .from_local_datetime(&local)
        .earliest()?
        .with_timezone(&Utc);
    (moment > now).then_some(moment)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    fn day(a: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(a, m, d).unwrap()
    }

    fn now() -> DateTime<Utc> {
        utc("2026-12-09T15:00:00Z")
    }

    #[test]
    fn accepts_no_deadline() {
        let input = parse_input(" Título ", " Texto ", "  ", now()).unwrap();
        assert_eq!(input.title, "Título");
        assert_eq!(input.description, "Texto");
        assert_eq!(input.deadline, None);
    }

    #[test]
    fn limits_100_1000_300_in_characters() {
        let title = "é".repeat(100);
        let description = "ç".repeat(1000);
        assert!(parse_input(&title, &description, "", now()).is_ok());
        assert_eq!(
            parse_input(&"é".repeat(101), "d", "", now()),
            Err(InputError::TooLong("título", 100))
        );
        assert_eq!(
            parse_input("t", &"ç".repeat(1001), "", now()),
            Err(InputError::TooLong("descrição", 1000))
        );
        assert!(parse_reason(&"ã".repeat(300)).is_ok());
        assert_eq!(
            parse_reason(&"ã".repeat(301)),
            Err(InputError::TooLong("motivo", 300))
        );
    }

    #[test]
    fn only_spaces_is_empty() {
        assert_eq!(
            parse_input("   ", "d", "", now()),
            Err(InputError::Empty("título"))
        );
        assert_eq!(
            parse_input("t", " \n ", "", now()),
            Err(InputError::Empty("descrição"))
        );
        assert_eq!(parse_reason(" "), Err(InputError::Empty("motivo")));
    }

    #[test]
    fn deadline_31_02_is_invalid() {
        for text in ["31/02/2027", "2027-01-10", "10/01", "10/01/27", "amanhã"] {
            assert_eq!(
                parse_input("t", "d", text, now()),
                Err(InputError::InvalidDeadline),
                "{text}"
            );
        }
    }

    #[test]
    fn yesterday_refused_today_accepted() {
        assert_eq!(
            parse_input("t", "d", "08/12/2026", now()),
            Err(InputError::PastDeadline)
        );
        let input = parse_input("t", "d", "09/12/2026", now()).unwrap();
        assert_eq!(input.deadline, Some(day(2026, 12, 9)));
    }

    #[test]
    fn today_uses_sao_paulo() {
        assert_eq!(today(utc("2026-12-10T02:00:00Z")), day(2026, 12, 9));
        assert_eq!(today(utc("2026-12-10T03:00:00Z")), day(2026, 12, 10));
    }

    #[test]
    fn reminder_at_9h_the_day_before() {
        assert_eq!(
            remind_at(day(2026, 12, 20), now()),
            Some(utc("2026-12-19T12:00:00Z"))
        );
    }

    #[test]
    fn no_reminder_if_time_passed() {
        // Prazo amanhã: a véspera é hoje e as 09:00 (12:00 UTC) já passaram.
        assert_eq!(remind_at(day(2026, 12, 10), now()), None);
        assert_eq!(remind_at(day(2026, 12, 9), now()), None);
        assert!(remind_at(day(2026, 12, 10), utc("2026-12-09T11:59:00Z")).is_some());
    }
}
