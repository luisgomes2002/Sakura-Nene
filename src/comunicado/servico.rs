//! Casos de uso. O banco é a fonte da verdade; o Discord vem depois do que foi gravado.

use std::collections::{HashMap, HashSet};
use std::future::Future;

use chrono::{DateTime, Utc};
use tracing::warn;

use super::dominio::{
    canais, destinatarios, Ator, Comunicado, Destinatario, Destino, Membro, Negado,
};
use super::entrada::Entrada;
use super::repo::{Comunicados, Novo};
use crate::config::Area;
use crate::pedido::dominio::e_da_equipe;
use crate::pedido::servico::Falha;

/// Teto para o redesenho não correr atrás de cliques sem fim.
const MAXIMO_DE_REDESENHOS: usize = 3;

/// Tudo o que os comunicados pedem ao Discord.
pub trait MensageiroDeComunicado: Send + Sync {
    /// Todos os membros do servidor. Erro se a leitura não vier completa.
    fn membros(&self) -> impl Future<Output = Result<Vec<Membro>, Falha>> + Send;
    fn publicar(
        &self,
        comunicado: &Comunicado,
        canal_id: i64,
    ) -> impl Future<Output = Result<i64, Falha>> + Send;
    fn atualizar(
        &self,
        comunicado: &Comunicado,
        canal_id: i64,
        mensagem_id: i64,
    ) -> impl Future<Output = Result<(), Falha>> + Send;
    fn apagar(
        &self,
        canal_id: i64,
        mensagem_id: i64,
    ) -> impl Future<Output = Result<(), Falha>> + Send;
    fn cobrar(
        &self,
        comunicado: &Comunicado,
        usuario_id: i64,
        canal_id: i64,
        mensagem_id: i64,
    ) -> impl Future<Output = Result<(), Falha>> + Send;
}

/// O que a pessoa pediu para enviar.
pub struct Envio {
    pub servidor_id: i64,
    pub autor_id: i64,
    pub cargos: Vec<i64>,
    pub destino: Destino,
    pub entrada: Entrada,
    pub agora: DateTime<Utc>,
}

#[derive(Debug)]
pub enum ErroEnviar {
    ForaDaEquipe,
    SemNinguem,
    Limite,
    Membros,
    Publicacao,
    Banco(sqlx::Error),
}

#[derive(Debug)]
pub enum ErroAcao {
    Inexistente,
    Negado(Negado),
    Membros,
    Banco(sqlx::Error),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Leitura {
    Registrada,
    JaEstava,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cobranca {
    pub avisados: usize,
    pub bloqueados: Vec<i64>,
    /// Quem ficou de fora porque o cartão do canal ainda não foi gravado.
    pub sem_cartao: usize,
}

pub async fn enviar<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    areas: &[Area],
    canal_avisos_id: i64,
    envio: Envio,
) -> Result<Comunicado, ErroEnviar> {
    if !e_da_equipe(&envio.cargos, areas) {
        return Err(ErroEnviar::ForaDaEquipe);
    }
    let membros = mensageiro.membros().await.map_err(|Falha(erro)| {
        warn!(%erro, "não li os membros");
        ErroEnviar::Membros
    })?;
    let pessoas = destinatarios(
        &envio.destino,
        &membros,
        areas,
        canal_avisos_id,
        envio.autor_id,
    );
    if pessoas.is_empty() {
        return Err(ErroEnviar::SemNinguem);
    }
    let novo = Novo {
        servidor_id: envio.servidor_id,
        canais: canais(&envio.destino, areas, canal_avisos_id),
        destino: envio.destino,
        autor_id: envio.autor_id,
        entrada: envio.entrada,
        destinatarios: pessoas,
        criado_em: envio.agora,
    };
    let comunicado = repo
        .inserir(&novo)
        .await
        .map_err(ErroEnviar::Banco)?
        .ok_or(ErroEnviar::Limite)?;
    publicar_todos(repo, mensageiro, &comunicado, &novo.canais).await?;
    Ok(comunicado)
}

pub async fn ler<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    servidor_id: i64,
    id: i64,
    usuario_id: i64,
    agora: DateTime<Utc>,
) -> Result<Leitura, ErroAcao> {
    let comunicado = buscar(repo, servidor_id, id).await?;
    let e_destinatario = repo
        .e_destinatario(id, usuario_id)
        .await
        .map_err(ErroAcao::Banco)?;
    if let Err(negado) = comunicado.pode_ler(e_destinatario) {
        return Err(negar(repo, mensageiro, &comunicado, negado).await);
    }
    let primeira = repo
        .marcar_lido(id, usuario_id, agora)
        .await
        .map_err(ErroAcao::Banco)?;
    let atual = buscar(repo, servidor_id, id).await?;
    if primeira {
        atualizar(repo, mensageiro, &atual).await;
        return Ok(Leitura::Registrada);
    }
    // Cancelado entre a leitura e a gravação, ou já tinha lido.
    match atual.pode_ler(true) {
        Ok(()) => Ok(Leitura::JaEstava),
        Err(negado) => Err(negar(repo, mensageiro, &atual, negado).await),
    }
}

/// O comunicado e os ids de quem ainda não leu.
pub async fn quem_falta<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    servidor_id: i64,
    id: i64,
    ator: Ator,
) -> Result<(Comunicado, Vec<i64>), ErroAcao> {
    let mut comunicado = buscar(repo, servidor_id, id).await?;
    comunicado.pode_gerir(&ator).map_err(ErroAcao::Negado)?;
    // Sem a lista de membros, mostra o que está gravado.
    if let Some(membros) = ler_membros(mensageiro).await {
        comunicado = retirar_quem_saiu(repo, mensageiro, comunicado, &membros).await?;
    }
    let faltam = repo.pendentes(id).await.map_err(ErroAcao::Banco)?;
    let ids = faltam.iter().map(|pessoa| pessoa.usuario_id).collect();
    Ok((comunicado, ids))
}

pub async fn cobrar<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    servidor_id: i64,
    id: i64,
    ator: Ator,
    agora: DateTime<Utc>,
) -> Result<Cobranca, ErroAcao> {
    let comunicado = buscar(repo, servidor_id, id).await?;
    if let Err(negado) = comunicado.pode_cobrar(&ator, agora) {
        return Err(negar(repo, mensageiro, &comunicado, negado).await);
    }
    let membros = ler_membros(mensageiro).await.ok_or(ErroAcao::Membros)?;
    let comunicado = retirar_quem_saiu(repo, mensageiro, comunicado, &membros).await?;
    let faltam = repo.pendentes(id).await.map_err(ErroAcao::Banco)?;
    if faltam.is_empty() {
        return Ok(Cobranca::default());
    }
    // Sem cartão publicado não há para onde apontar: a republicação resolve.
    let cartoes = repo.cartoes(id).await.map_err(ErroAcao::Banco)?;
    let total = faltam.len();
    let alcancaveis: Vec<(Destinatario, i64)> = faltam
        .into_iter()
        .filter_map(|pessoa| {
            let cartao = cartoes.iter().find(|c| c.canal_id == pessoa.canal_id)?;
            Some((pessoa, cartao.mensagem_id?))
        })
        .collect();
    let mut feita = Cobranca {
        sem_cartao: total - alcancaveis.len(),
        ..Cobranca::default()
    };
    if alcancaveis.is_empty() {
        return Ok(feita);
    }
    // Marca antes de enviar: dois cliques não cobram duas vezes.
    let ganhou = repo
        .marcar_cobranca(id, agora)
        .await
        .map_err(ErroAcao::Banco)?;
    if !ganhou {
        let atual = buscar(repo, servidor_id, id).await?;
        let negado = atual.pode_cobrar(&ator, agora).err();
        let negado = negado.unwrap_or(Negado::CobrarDepois(agora));
        return Err(negar(repo, mensageiro, &atual, negado).await);
    }
    for (pessoa, mensagem_id) in alcancaveis {
        let envio = mensageiro.cobrar(&comunicado, pessoa.usuario_id, pessoa.canal_id, mensagem_id);
        if registrar(id, "cobrança", envio.await) {
            feita.avisados += 1;
        } else {
            feita.bloqueados.push(pessoa.usuario_id);
        }
    }
    Ok(feita)
}

pub async fn cancelar<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    servidor_id: i64,
    id: i64,
    ator: Ator,
    agora: DateTime<Utc>,
) -> Result<Comunicado, ErroAcao> {
    let comunicado = buscar(repo, servidor_id, id).await?;
    if let Err(negado) = comunicado.pode_cancelar(&ator) {
        return Err(negar(repo, mensageiro, &comunicado, negado).await);
    }
    let cancelou = repo.cancelar(id, agora).await.map_err(ErroAcao::Banco)?;
    let atual = buscar(repo, servidor_id, id).await?;
    atualizar(repo, mensageiro, &atual).await;
    if !cancelou {
        return Err(ErroAcao::Negado(Negado::Cancelado));
    }
    Ok(atual)
}

pub async fn listar(
    repo: &Comunicados,
    areas: &[Area],
    cargos: &[i64],
    servidor_id: i64,
    autor_id: i64,
    pagina: u32,
) -> Result<(Vec<Comunicado>, bool), ErroEnviar> {
    if !e_da_equipe(cargos, areas) {
        return Err(ErroEnviar::ForaDaEquipe);
    }
    repo.listar(servidor_id, autor_id, pagina)
        .await
        .map_err(ErroEnviar::Banco)
}

/// Publica os cartões que uma queda deixou para trás. Nunca remove o comunicado.
/// `publicados`: (comunicado, canal) → mensagem enviada que o banco não conseguiu gravar.
pub async fn republicar_pendentes<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    criados_antes: DateTime<Utc>,
    publicados: &mut HashMap<(i64, i64), i64>,
) -> sqlx::Result<()> {
    for (comunicado, canal_id) in repo.sem_cartao(criados_antes).await? {
        let chave = (comunicado.id, canal_id);
        let mensagem_id = match publicados.get(&chave) {
            Some(&publicada) => publicada,
            None => match mensageiro.publicar(&comunicado, canal_id).await {
                Ok(publicada) => publicada,
                Err(Falha(erro)) => {
                    warn!(comunicado = comunicado.id, %erro, "não republiquei o cartão");
                    continue;
                }
            },
        };
        // Uma falha aqui não pode parar os outros cartões.
        match repo
            .gravar_cartao(comunicado.id, canal_id, mensagem_id)
            .await
        {
            Ok(()) => {
                publicados.remove(&chave);
            }
            Err(erro) => {
                warn!(comunicado = comunicado.id, %erro, "não gravei o cartão");
                publicados.insert(chave, mensagem_id);
            }
        }
    }
    Ok(())
}

async fn publicar_todos<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    comunicado: &Comunicado,
    canais: &[i64],
) -> Result<(), ErroEnviar> {
    let id = comunicado.id;
    let mut publicados = Vec::new();
    for &canal_id in canais {
        match mensageiro.publicar(comunicado, canal_id).await {
            Ok(mensagem_id) => publicados.push((canal_id, mensagem_id)),
            Err(Falha(erro)) => {
                warn!(comunicado = id, %erro, "não publiquei o cartão");
                for (canal, mensagem) in publicados {
                    registrar(id, "apagar", mensageiro.apagar(canal, mensagem).await);
                }
                repo.remover(id).await.map_err(ErroEnviar::Banco)?;
                return Err(ErroEnviar::Publicacao);
            }
        }
        // O cartão já está no canal: se isto falhar, a republicação ao iniciar repara.
        let (canal, mensagem) = publicados[publicados.len() - 1];
        if let Err(erro) = repo.gravar_cartao(id, canal, mensagem).await {
            warn!(comunicado = id, %erro, "não gravei o cartão");
        }
    }
    Ok(())
}

/// Registra a falha de um envio, que nunca desfaz o que foi gravado.
fn registrar(comunicado: i64, o_que: &str, resultado: Result<(), Falha>) -> bool {
    match resultado {
        Ok(()) => true,
        Err(Falha(erro)) => {
            warn!(comunicado, o_que, %erro, "envio falhou");
            false
        }
    }
}

/// De outro servidor é como se não existisse.
async fn buscar(repo: &Comunicados, servidor_id: i64, id: i64) -> Result<Comunicado, ErroAcao> {
    repo.buscar(id)
        .await
        .map_err(ErroAcao::Banco)?
        .filter(|c| c.servidor_id == servidor_id)
        .ok_or(ErroAcao::Inexistente)
}

/// Redesenha os cartões publicados. Se o comunicado mudou enquanto eram editados, redesenha de
/// novo: duas leituras juntas não podem deixar a contagem antiga.
async fn atualizar<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    comunicado: &Comunicado,
) {
    let mut mostrado = comunicado.clone();
    for _ in 0..MAXIMO_DE_REDESENHOS {
        redesenhar(repo, mensageiro, &mostrado).await;
        let Ok(Some(atual)) = repo.buscar(mostrado.id).await else {
            return;
        };
        let retrato = |c: &Comunicado| (c.lidos, c.total, c.estado);
        if retrato(&atual) == retrato(&mostrado) {
            return;
        }
        mostrado = atual;
    }
}

async fn redesenhar<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    comunicado: &Comunicado,
) {
    let id = comunicado.id;
    let cartoes = match repo.cartoes(id).await {
        Ok(cartoes) => cartoes,
        Err(erro) => {
            warn!(comunicado = id, %erro, "não li os cartões");
            return;
        }
    };
    for cartao in cartoes {
        let Some(mensagem_id) = cartao.mensagem_id else {
            continue;
        };
        let envio = mensageiro.atualizar(comunicado, cartao.canal_id, mensagem_id);
        registrar(id, "cartão", envio.await);
    }
}

/// Um clique em comunicado cancelado também corrige os cartões.
async fn negar<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    comunicado: &Comunicado,
    negado: Negado,
) -> ErroAcao {
    if negado == Negado::Cancelado {
        atualizar(repo, mensageiro, comunicado).await;
    }
    ErroAcao::Negado(negado)
}

/// `None` se falhou ou veio vazia: nos dois casos não dá para saber quem saiu.
async fn ler_membros<M: MensageiroDeComunicado>(mensageiro: &M) -> Option<Vec<Membro>> {
    match mensageiro.membros().await {
        Ok(membros) => Some(membros).filter(|lista| !lista.is_empty()),
        Err(Falha(erro)) => {
            warn!(%erro, "não li os membros");
            None
        }
    }
}

async fn retirar_quem_saiu<M: MensageiroDeComunicado>(
    repo: &Comunicados,
    mensageiro: &M,
    comunicado: Comunicado,
    membros: &[Membro],
) -> Result<Comunicado, ErroAcao> {
    let presentes: HashSet<i64> = membros.iter().map(|membro| membro.id).collect();
    let pendentes = repo
        .pendentes(comunicado.id)
        .await
        .map_err(ErroAcao::Banco)?;
    let sairam: Vec<i64> = pendentes
        .iter()
        .map(|pessoa| pessoa.usuario_id)
        .filter(|usuario| !presentes.contains(usuario))
        .collect();
    if sairam.is_empty() {
        return Ok(comunicado);
    }
    repo.retirar_pendentes(comunicado.id, &sairam)
        .await
        .map_err(ErroAcao::Banco)?;
    let atual = buscar(repo, comunicado.servidor_id, comunicado.id).await?;
    atualizar(repo, mensageiro, &atual).await;
    Ok(atual)
}
