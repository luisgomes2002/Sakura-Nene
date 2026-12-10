use std::collections::HashSet;
use std::fmt;
use std::path::Path;

use serde::Deserialize;

/// Limite de sugestões do autocompletar do Discord.
const MAXIMO_DE_AREAS: usize = 25;

#[derive(Clone, Debug, Deserialize)]
pub struct Area {
    pub chave: String,
    pub nome: String,
    pub cargo_id: i64,
    pub canal_id: i64,
}

impl Area {
    fn validar(&self) -> Result<(), ErroConfig> {
        let chave_valida = (1..=30).contains(&self.chave.len())
            && self
                .chave
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !chave_valida {
            return Err(ErroConfig(format!(
                "chave inválida: \"{}\" (use a-z, 0-9 e hífen, até 30)",
                self.chave
            )));
        }
        if self.cargo_id <= 0 || self.canal_id <= 0 {
            return Err(ErroConfig(format!(
                "ids da área {} não preenchidos",
                self.chave
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Config {
    pub servidor_id: i64,
    pub banco: String,
    pub areas: Vec<Area>,
}

pub struct ErroConfig(pub String);

impl fmt::Debug for ErroConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for ErroConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "config.toml: {}", self.0)
    }
}

impl std::error::Error for ErroConfig {}

impl Config {
    pub fn do_arquivo(caminho: &Path) -> Result<Config, ErroConfig> {
        let texto = std::fs::read_to_string(caminho).map_err(|erro| {
            ErroConfig(format!(
                "não consegui ler {} ({erro}). Copie config.example.toml para config/config.toml \
                 e preencha.",
                caminho.display()
            ))
        })?;
        Config::ler(&texto)
    }

    pub fn ler(texto: &str) -> Result<Config, ErroConfig> {
        let config: Config = toml::from_str(texto).map_err(|e| ErroConfig(e.to_string()))?;
        config.validar()?;
        Ok(config)
    }

    fn validar(&self) -> Result<(), ErroConfig> {
        if self.servidor_id <= 0 {
            return Err(ErroConfig("servidor_id deve ser o id do servidor".into()));
        }
        if self.areas.is_empty() || self.areas.len() > MAXIMO_DE_AREAS {
            return Err(ErroConfig(format!("defina de 1 a {MAXIMO_DE_AREAS} áreas")));
        }
        let mut chaves = HashSet::new();
        for area in &self.areas {
            area.validar()?;
            if !chaves.insert(area.chave.as_str()) {
                return Err(ErroConfig(format!("área repetida: {}", area.chave)));
            }
        }
        Ok(())
    }

    pub fn area(&self, chave: &str) -> Option<&Area> {
        self.areas.iter().find(|area| area.chave == chave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(chave: &str, cargo: i64, canal: i64) -> String {
        format!(
            "[[areas]]\nchave = \"{chave}\"\nnome = \"N\"\ncargo_id = {cargo}\ncanal_id = {canal}\n"
        )
    }

    fn texto(areas: &[String]) -> String {
        format!("servidor_id = 1\nbanco = \"x.db\"\n{}", areas.concat())
    }

    #[test]
    fn arquivo_ausente_diz_o_que_fazer() {
        let pasta = tempfile::tempdir().unwrap();
        let erro = Config::do_arquivo(&pasta.path().join("config.toml"))
            .unwrap_err()
            .to_string();
        assert!(erro.contains("config.example.toml"), "{erro}");
        assert!(erro.contains("config/config.toml"), "{erro}");
    }

    #[test]
    fn le_config_valida() {
        let config = Config::ler(&texto(&[area("rh", 2, 3)])).unwrap();
        assert_eq!(config.servidor_id, 1);
        assert_eq!(config.area("rh").unwrap().cargo_id, 2);
        assert!(config.area("outra").is_none());
    }

    #[test]
    fn recusa_chave_repetida() {
        let areas = [area("rh", 2, 3), area("rh", 4, 5)];
        assert!(Config::ler(&texto(&areas)).is_err());
    }

    #[test]
    fn recusa_chave_fora_de_a_z_0_9_hifen_ou_maior_que_30() {
        for chave in ["", "RH", "r h", "r:h", "conteúdo", &"a".repeat(31)] {
            assert!(
                Config::ler(&texto(&[area(chave, 2, 3)])).is_err(),
                "{chave}"
            );
        }
        assert!(Config::ler(&texto(&[area(&"a".repeat(30), 2, 3)])).is_ok());
    }

    #[test]
    fn recusa_id_zero() {
        assert!(Config::ler(&texto(&[area("rh", 0, 3)])).is_err());
        assert!(Config::ler(&texto(&[area("rh", 2, 0)])).is_err());
        let sem_servidor = texto(&[area("rh", 2, 3)]).replace("servidor_id = 1", "servidor_id = 0");
        assert!(Config::ler(&sem_servidor).is_err());
    }

    #[test]
    fn recusa_zero_areas_ou_mais_de_25() {
        assert!(Config::ler("servidor_id = 1\nbanco = \"x.db\"\nareas = []\n").is_err());
        let muitas: Vec<String> = (0..26).map(|i| area(&format!("a{i}"), 2, 3)).collect();
        assert!(Config::ler(&texto(&muitas)).is_err());
        assert!(Config::ler(&texto(&muitas[..25])).is_ok());
    }

    #[test]
    fn exemplo_do_repositorio_tem_as_seis_areas() {
        let config = Config::ler(include_str!("../config.example.toml")).unwrap();
        for chave in [
            "tecnicos",
            "rh",
            "financeiro",
            "marketing",
            "suporte",
            "conteudo",
        ] {
            assert!(config.area(chave).is_some(), "{chave}");
        }
    }
}
