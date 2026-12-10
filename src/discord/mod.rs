pub mod comandos;
pub mod comunicado;
pub mod eventos;
pub mod ids;
pub mod mensageiro;
pub mod mensagens;
pub mod textos;

#[cfg(test)]
mod testes_mensagens;

use crate::config::Config;
use crate::pedido::repo::Repo;

pub type Erro = Box<dyn std::error::Error + Send + Sync>;

/// O que comandos e eventos enxergam.
pub struct Dados {
    pub config: Config,
    pub repo: Repo,
}
