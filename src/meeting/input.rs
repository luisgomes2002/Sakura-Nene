//! O que a pessoa digita no formulário da reunião.

use chrono::{DateTime, Months, NaiveDate, NaiveTime, Utc};

use crate::request::input::TIMEZONE;

pub const MAX_TITLE: usize = 100;
pub const MAX_LOCATION: usize = 200;

#[derive(Debug, PartialEq, Eq)]
pub struct Input {
    pub title: String,
    pub location: Option<String>,
    pub starts_at: DateTime<Utc>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    Empty(&'static str),
    TooLong(&'static str, usize),
    InvalidDate,
    InvalidTime,
    Past,
    TooFar,
}

pub fn parse_input(
    title: &str,
    date: &str,
    time: &str,
    location: &str,
    now: DateTime<Utc>,
) -> Result<Input, InputError> {
    let title = limited("título", title, MAX_TITLE)?.ok_or(InputError::Empty("título"))?;
    Ok(Input {
        title,
        location: limited("local", location, MAX_LOCATION)?,
        starts_at: start(date, time, now)?,
    })
}

/// `None` quando só há espaços.
fn limited(name: &'static str, value: &str, maximum: usize) -> Result<Option<String>, InputError> {
    let value = value.trim();
    if value.chars().count() > maximum {
        return Err(InputError::TooLong(name, maximum));
    }
    Ok((!value.is_empty()).then(|| value.to_owned()))
}

fn start(date: &str, time: &str, now: DateTime<Utc>) -> Result<DateTime<Utc>, InputError> {
    let date = date.trim();
    // O chrono aceitaria um ano com 2 dígitos.
    let full_year = date.rsplit('/').next().is_some_and(|year| year.len() == 4);
    let date = NaiveDate::parse_from_str(date, "%d/%m/%Y")
        .ok()
        .filter(|_| full_year)
        .ok_or(InputError::InvalidDate)?;
    let time =
        NaiveTime::parse_from_str(time.trim(), "%H:%M").map_err(|_| InputError::InvalidTime)?;
    let starts_at = date
        .and_time(time)
        .and_local_timezone(TIMEZONE)
        .earliest()
        .ok_or(InputError::InvalidTime)?
        .with_timezone(&Utc);
    if starts_at <= now {
        return Err(InputError::Past);
    }
    let limit = now.checked_add_months(Months::new(12));
    if limit.is_some_and(|limit| starts_at > limit) {
        return Err(InputError::TooFar);
    }
    Ok(starts_at)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    /// 10/12/2026, 12:00 em São Paulo.
    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 10, 15, 0, 0).unwrap()
    }

    fn when(date: &str, time: &str) -> Result<DateTime<Utc>, InputError> {
        parse_input("t", date, time, "", now()).map(|input| input.starts_at)
    }

    #[test]
    fn time_is_read_in_sao_paulo() {
        let expected = Utc.with_ymd_and_hms(2026, 12, 11, 17, 0, 0).unwrap();
        assert_eq!(when("11/12/2026", "14:00"), Ok(expected));
        assert_eq!(when(" 11/12/2026 ", " 14:00 "), Ok(expected));
    }

    #[test]
    fn date_31_02_and_hour_25_are_invalid() {
        for date in ["31/02/2027", "11-12-2026", "11/12/26", ""] {
            assert_eq!(when(date, "14:00"), Err(InputError::InvalidDate), "{date}");
        }
        for time in ["25:00", "14h", "14", ""] {
            assert_eq!(
                when("11/12/2026", time),
                Err(InputError::InvalidTime),
                "{time}"
            );
        }
    }

    #[test]
    fn past_and_over_one_year_are_refused() {
        assert_eq!(when("10/12/2026", "12:00"), Err(InputError::Past));
        assert!(when("10/12/2026", "12:01").is_ok());
        assert!(when("10/12/2027", "12:00").is_ok());
        assert_eq!(when("10/12/2027", "12:01"), Err(InputError::TooFar));
    }

    #[test]
    fn location_is_optional() {
        let read = |location| parse_input("t", "11/12/2026", "14:00", location, now());
        assert_eq!(read("  ").unwrap().location, None);
        assert_eq!(read(" sala 1 ").unwrap().location, Some("sala 1".into()));
    }

    #[test]
    fn limits_in_characters() {
        let read = |title: &str, location: &str| {
            parse_input(title, "11/12/2026", "14:00", location, now())
        };
        let (title, location) = ("é".repeat(100), "ã".repeat(200));
        assert!(read(&title, &location).is_ok());
        assert_eq!(
            read(&format!("{title}é"), ""),
            Err(InputError::TooLong("título", 100))
        );
        assert_eq!(
            read("t", &format!("{location}ã")),
            Err(InputError::TooLong("local", 200))
        );
        assert_eq!(read("   ", ""), Err(InputError::Empty("título")));
    }
}
