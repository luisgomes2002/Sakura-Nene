//! O que a pessoa digita no formulário.

pub const MAX_TITLE: usize = 100;
pub const MAX_TEXT: usize = 1500;

#[derive(Debug, PartialEq, Eq)]
pub struct Input {
    pub title: String,
    pub text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    Empty(&'static str),
    TooLong(&'static str, usize),
}

pub fn parse_input(title: &str, text: &str) -> Result<Input, InputError> {
    Ok(Input {
        title: field("título", title, MAX_TITLE)?,
        text: field("texto", text, MAX_TEXT)?,
    })
}

fn field(name: &'static str, value: &str, maximum: usize) -> Result<String, InputError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(InputError::Empty(name));
    }
    if value.chars().count() > maximum {
        return Err(InputError::TooLong(name, maximum));
    }
    Ok(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_100_and_1500_in_characters() {
        let (title, text) = ("é".repeat(100), "ã".repeat(1500));
        assert!(parse_input(&title, &text).is_ok());
        assert_eq!(
            parse_input(&format!("{title}é"), &text),
            Err(InputError::TooLong("título", 100))
        );
        assert_eq!(
            parse_input(&title, &format!("{text}ã")),
            Err(InputError::TooLong("texto", 1500))
        );
    }

    #[test]
    fn only_spaces_is_empty() {
        assert_eq!(parse_input("  ", "x"), Err(InputError::Empty("título")));
        assert_eq!(parse_input("t", " \n "), Err(InputError::Empty("texto")));
    }
}
