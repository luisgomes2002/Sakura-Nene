use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use serde::Deserialize;

/// O menu de destino do comunicado tem 25 opções, e uma é "Todos".
const MAX_AREAS: usize = 24;
/// O destino vai no `custom_id` do formulário (100 caracteres, menos o prefixo).
const MAX_KEYS_LENGTH: usize = 84;

#[derive(Clone, Debug, Deserialize)]
pub struct Area {
    #[serde(rename = "chave")]
    pub key: String,
    #[serde(rename = "nome")]
    pub name: String,
    #[serde(rename = "cargo_id")]
    pub role_id: i64,
    #[serde(rename = "canal_id")]
    pub channel_id: i64,
}

impl Area {
    fn validate(&self) -> Result<(), ConfigError> {
        let valid_key = (1..=30).contains(&self.key.len())
            && self
                .key
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !valid_key {
            return Err(ConfigError(format!(
                "chave inválida: \"{}\" (use a-z, 0-9 e hífen, até 30)",
                self.key
            )));
        }
        if self.role_id <= 0 || self.channel_id <= 0 {
            return Err(ConfigError(format!(
                "ids da área {} não preenchidos",
                self.key
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Config {
    #[serde(rename = "servidor_id")]
    pub server_id: i64,
    #[serde(rename = "banco")]
    pub database: String,
    #[serde(rename = "canal_avisos_id")]
    pub announcements_channel_id: i64,
    pub areas: Vec<Area>,
}

pub struct ConfigError(pub String);

impl fmt::Debug for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "config.toml: {}", self.0)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn from_file(path: &Path) -> Result<Config, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            ConfigError(format!(
                "não consegui ler {} ({error}). Copie config.example.toml para config/config.toml \
                 e preencha.",
                path.display()
            ))
        })?;
        Config::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Config, ConfigError> {
        let config: Config = toml::from_str(text).map_err(|e| ConfigError(e.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if self.server_id <= 0 {
            return Err(ConfigError("servidor_id deve ser o id do servidor".into()));
        }
        if self.areas.is_empty() || self.areas.len() > MAX_AREAS {
            return Err(ConfigError(format!("defina de 1 a {MAX_AREAS} áreas")));
        }
        if self.announcements_channel_id <= 0 {
            return Err(ConfigError(
                "canal_avisos_id deve ser o id do canal de avisos".into(),
            ));
        }
        let commas = self.areas.len() - 1;
        let keys_length: usize = self.areas.iter().map(|area| area.key.len()).sum();
        if keys_length + commas > MAX_KEYS_LENGTH {
            return Err(ConfigError(
                "as chaves das áreas, somadas, são longas demais: encurte-as".into(),
            ));
        }
        let mut keys = HashSet::new();
        for area in &self.areas {
            area.validate()?;
            if !keys.insert(area.key.as_str()) {
                return Err(ConfigError(format!("área repetida: {}", area.key)));
            }
        }
        Ok(())
    }

    pub fn area(&self, key: &str) -> Option<&Area> {
        self.areas.iter().find(|area| area.key == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(key: &str, role: i64, channel: i64) -> String {
        format!(
            "[[areas]]\nchave = \"{key}\"\nnome = \"N\"\ncargo_id = {role}\ncanal_id = {channel}\n"
        )
    }

    fn text(areas: &[String]) -> String {
        format!(
            "servidor_id = 1\nbanco = \"x.db\"\ncanal_avisos_id = 9\n{}",
            areas.concat()
        )
    }

    #[test]
    fn missing_file_says_what_to_do() {
        let folder = tempfile::tempdir().unwrap();
        let error = Config::from_file(&folder.path().join("config.toml"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("config.example.toml"), "{error}");
        assert!(error.contains("config/config.toml"), "{error}");
    }

    #[test]
    fn reads_valid_config() {
        let config = Config::parse(&text(&[area("rh", 2, 3)])).unwrap();
        assert_eq!(config.server_id, 1);
        assert_eq!(config.area("rh").unwrap().role_id, 2);
        assert!(config.area("outra").is_none());
    }

    #[test]
    fn rejects_repeated_key() {
        let areas = [area("rh", 2, 3), area("rh", 4, 5)];
        assert!(Config::parse(&text(&areas)).is_err());
    }

    #[test]
    fn rejects_key_outside_a_z_0_9_hyphen_or_longer_than_30() {
        for key in ["", "RH", "r h", "r:h", "conteúdo", &"a".repeat(31)] {
            assert!(Config::parse(&text(&[area(key, 2, 3)])).is_err(), "{key}");
        }
        assert!(Config::parse(&text(&[area(&"a".repeat(30), 2, 3)])).is_ok());
    }

    #[test]
    fn rejects_zero_id() {
        assert!(Config::parse(&text(&[area("rh", 0, 3)])).is_err());
        assert!(Config::parse(&text(&[area("rh", 2, 0)])).is_err());
        let no_server = text(&[area("rh", 2, 3)]).replace("servidor_id = 1", "servidor_id = 0");
        assert!(Config::parse(&no_server).is_err());
    }

    #[test]
    fn rejects_zero_areas_or_more_than_24() {
        let empty_list = "servidor_id = 1\nbanco = \"x.db\"\ncanal_avisos_id = 9\nareas = []\n";
        assert!(Config::parse(empty_list).is_err());
        let many_areas: Vec<String> = (0..25).map(|i| area(&format!("{i}"), 2, 3)).collect();
        assert!(Config::parse(&text(&many_areas)).is_err());
        assert!(Config::parse(&text(&many_areas[..24])).is_ok());
    }

    #[test]
    fn rejects_keys_too_long_together() {
        // 3 chaves de 27 e 2 vírgulas = 83; a quarta passa de 84.
        let long_areas: Vec<String> = ["a", "b", "c", "d"]
            .iter()
            .map(|l| area(&l.repeat(27), 2, 3))
            .collect();
        assert!(Config::parse(&text(&long_areas[..3])).is_ok());
        assert!(Config::parse(&text(&long_areas)).is_err());
    }

    #[test]
    fn rejects_missing_announcements_channel() {
        let complete = text(&[area("rh", 2, 3)]);
        let without = complete.replace("canal_avisos_id = 9\n", "");
        let error = Config::parse(&without).unwrap_err().to_string();
        assert!(error.contains("canal_avisos_id"), "{error}");
        let zero = complete.replace("canal_avisos_id = 9", "canal_avisos_id = 0");
        assert!(Config::parse(&zero).is_err());
    }

    #[test]
    fn repository_example_has_six_areas() {
        let config = Config::parse(include_str!("../config.example.toml")).unwrap();
        for key in [
            "tecnicos",
            "rh",
            "financeiro",
            "marketing",
            "suporte",
            "conteudo",
        ] {
            assert!(config.area(key).is_some(), "{key}");
        }
    }
}
