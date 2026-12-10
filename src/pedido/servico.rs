//! Casos de uso. O banco é a fonte da verdade; o Discord vem depois do que foi gravado.

use std::collections::{HashMap, HashSet};
use std::future::Future;

use chrono::{DateTime, Utc};
use tracing::warn;

use super::dominio::{avisos, decidir, e_da_equipe, Acao, Ator, Aviso, Negado, Pedido};
use super::repo::{NovoPedido, Repo};
use crate::config::Area;

#[derive(Debug)]
pub struct Falha(pub String);

/// Quem o lembrete publicado no canal da área menciona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alvo {
    Cargo,
    Pessoa(i64),
}

/// Tudo o que o bot manda pelo Discord.
pub trait Mensageiro: Send + Sync {
    /// Publica o cartão no canal e devolve o id da mensagem.
    fn publicar(&self, pedido: &Pedido) -> impl Future<Output = Result<i64, Falha>> + Send;
    fn atualizar_cartao(&self, pedido: &Pedido) -> impl Future<Output = Result<(), Falha>> + Send;
    fn avisar(
        &self,
        usuario_id: i64,
        aviso: Aviso,
        pedido: &Pedido,
    ) -> impl Future<Output = Result<(), Falha>> + Send;
    fn lembrar_pessoa(
        &self,
        usuario_id: i64,
        pedido: &Pedido,
    ) -> impl Future<Output = Result<(), Falha>> + Send;
    fn lembrar_canal(
        &self,
        alvo: Alvo,
        pedido: &Pedido,
    ) -> impl Future<Output = Result<(), Falha>> + Send;
}

#[derive(Debug)]
pub enum ErroCriar {
    ForaDaEquipe,
    Limite,
    Publicacao,
    Banco(sqlx::Error),
}

#[derive(Debug)]
pub enum ErroListar {
    ForaDaEquipe,
    Banco(sqlx::Error),
}

#[derive(Debug)]
pub enum ErroAcao {
    Inexistente,
    Negado(Negado),
    Banco(sqlx::Error),
}

/// Devolve o pedido e se a mensagem direta de confirmação chegou.
pub async fn criar<M: Mensageiro>(
    repo: &Repo,
    mensageiro: &M,
    areas: &[Area],
    cargos: &[i64],
    novo: NovoPedido,
) -> Result<(Pedido, bool), ErroCriar> {
    if !e_da_equipe(cargos, areas) {
        return Err(ErroCriar::ForaDaEquipe);
    }
    let mut pedido = repo
        .inserir(&novo)
        .await
        .map_err(ErroCriar::Banco)?
        .ok_or(ErroCriar::Limite)?;

    let mensagem_id = publicar_ou_remover(repo, mensageiro, &pedido).await?;
    pedido.mensagem_id = Some(mensagem_id);
    // O cartão já está no canal: se isto falhar, a republicação ao iniciar repara.
    if let Err(erro) = repo.gravar_cartao(pedido.id, mensagem_id).await {
        warn!(pedido = pedido.id, %erro, "não gravei o cartão");
    }

    let confirmacao = mensageiro.avisar(pedido.solicitante_id, Aviso::Confirmacao, &pedido);
    let dm_entregue = registrar(pedido.id, "confirmação", confirmacao.await);
    Ok((pedido, dm_entregue))
}

async fn publicar_ou_remover<M: Mensageiro>(
    repo: &Repo,
    mensageiro: &M,
    pedido: &Pedido,
) -> Result<i64, ErroCriar> {
    match mensageiro.publicar(pedido).await {
        Ok(mensagem_id) => Ok(mensagem_id),
        Err(Falha(erro)) => {
            warn!(pedido = pedido.id, %erro, "não publiquei o cartão");
            repo.remover_sem_cartao(pedido.id)
                .await
                .map_err(ErroCriar::Banco)?;
            Err(ErroCriar::Publicacao)
        }
    }
}

/// Registra a falha de um envio, que nunca desfaz o que foi gravado.
fn registrar(pedido: i64, o_que: &str, resultado: Result<(), Falha>) -> bool {
    match resultado {
        Ok(()) => true,
        Err(Falha(erro)) => {
            warn!(pedido, o_que, %erro, "envio falhou");
            false
        }
    }
}

/// `servidor_id` é `None` quando o clique veio de uma mensagem direta.
pub async fn agir<M: Mensageiro>(
    repo: &Repo,
    mensageiro: &M,
    servidor_id: Option<i64>,
    id: i64,
    acao: Acao,
    ator: Ator,
    agora: DateTime<Utc>,
) -> Result<Pedido, ErroAcao> {
    // Em mensagem direta não há cargos: só quem pediu pode cancelar.
    if servidor_id.is_none() && acao != Acao::Cancelar {
        return Err(ErroAcao::Inexistente);
    }
    let antes = buscar(repo, id).await?;
    if servidor_id.is_some_and(|servidor| servidor != antes.servidor_id) {
        return Err(ErroAcao::Inexistente);
    }

    let mudanca = match decidir(&antes, &acao, &ator) {
        Ok(mudanca) => mudanca,
        Err(negado @ Negado::EstadoMudou(_)) => {
            atualizar(mensageiro, &antes).await;
            return Err(ErroAcao::Negado(negado));
        }
        Err(negado) => return Err(ErroAcao::Negado(negado)),
    };

    let Some(depois) = repo
        .aplicar(id, &mudanca, agora)
        .await
        .map_err(ErroAcao::Banco)?
    else {
        // Outro clique venceu entre a leitura e a gravação.
        let atual = buscar(repo, id).await?;
        atualizar(mensageiro, &atual).await;
        return Err(ErroAcao::Negado(Negado::EstadoMudou(atual.estado)));
    };

    atualizar(mensageiro, &depois).await;
    for (usuario, aviso) in avisos(&antes, &mudanca) {
        let envio = mensageiro.avisar(usuario, aviso, &depois);
        registrar(id, "aviso", envio.await);
    }
    Ok(depois)
}

async fn buscar(repo: &Repo, id: i64) -> Result<Pedido, ErroAcao> {
    repo.buscar(id)
        .await
        .map_err(ErroAcao::Banco)?
        .ok_or(ErroAcao::Inexistente)
}

async fn atualizar<M: Mensageiro>(mensageiro: &M, pedido: &Pedido) {
    registrar(
        pedido.id,
        "cartão",
        mensageiro.atualizar_cartao(pedido).await,
    );
}

pub async fn listar(
    repo: &Repo,
    areas: &[Area],
    cargos: &[i64],
    servidor_id: i64,
    usuario_id: i64,
    pagina: u32,
) -> Result<(Vec<Pedido>, bool), ErroListar> {
    if !e_da_equipe(cargos, areas) {
        return Err(ErroListar::ForaDaEquipe);
    }
    repo.listar(servidor_id, usuario_id, pagina)
        .await
        .map_err(ErroListar::Banco)
}

/// O que já foi enviado mas o banco não conseguiu registrar. Sem isto, a rotina reenviaria a cada
/// minuto enquanto a gravação falhasse.
#[derive(Default)]
pub struct Memoria {
    /// Pedido → mensagem do cartão já publicado.
    cartoes: HashMap<i64, i64>,
    lembrados: HashSet<i64>,
}

/// Publica os cartões que uma queda deixou para trás. Nunca remove o pedido.
pub async fn republicar_pendentes<M: Mensageiro>(
    repo: &Repo,
    mensageiro: &M,
    criados_antes: DateTime<Utc>,
    memoria: &mut Memoria,
) -> sqlx::Result<()> {
    for pedido in repo.sem_cartao(criados_antes).await? {
        let mensagem_id = match memoria.cartoes.get(&pedido.id) {
            Some(&publicada) => publicada,
            None => match mensageiro.publicar(&pedido).await {
                Ok(publicada) => publicada,
                Err(Falha(erro)) => {
                    warn!(pedido = pedido.id, %erro, "não republiquei o cartão");
                    continue;
                }
            },
        };
        // Uma falha aqui não pode parar os outros pedidos.
        match repo.gravar_cartao(pedido.id, mensagem_id).await {
            Ok(()) => {
                memoria.cartoes.remove(&pedido.id);
            }
            Err(erro) => {
                warn!(pedido = pedido.id, %erro, "não gravei o cartão");
                memoria.cartoes.insert(pedido.id, mensagem_id);
            }
        }
    }
    Ok(())
}

/// Marca só depois de enviar: uma queda no meio pode repetir um lembrete, mas não o perde.
pub async fn enviar_lembretes<M: Mensageiro>(
    repo: &Repo,
    mensageiro: &M,
    agora: DateTime<Utc>,
    memoria: &mut Memoria,
) -> sqlx::Result<()> {
    for pedido in repo.lembretes_vencidos(agora).await? {
        let ja_enviado = memoria.lembrados.contains(&pedido.id);
        if !ja_enviado && !lembrar(mensageiro, &pedido).await {
            continue;
        }
        match repo.marcar_lembrado(pedido.id, agora).await {
            Ok(()) => {
                memoria.lembrados.remove(&pedido.id);
            }
            Err(erro) => {
                warn!(pedido = pedido.id, %erro, "não marquei o lembrete");
                memoria.lembrados.insert(pedido.id);
            }
        }
    }
    Ok(())
}

async fn lembrar<M: Mensageiro>(mensageiro: &M, pedido: &Pedido) -> bool {
    let Some(responsavel) = pedido.responsavel_id else {
        let envio = mensageiro.lembrar_canal(Alvo::Cargo, pedido).await;
        return registrar(pedido.id, "lembrete", envio);
    };
    let direto = mensageiro.lembrar_pessoa(responsavel, pedido).await;
    if registrar(pedido.id, "lembrete direto", direto) {
        return true;
    }
    let no_canal = mensageiro
        .lembrar_canal(Alvo::Pessoa(responsavel), pedido)
        .await;
    registrar(pedido.id, "lembrete no canal", no_canal)
}
