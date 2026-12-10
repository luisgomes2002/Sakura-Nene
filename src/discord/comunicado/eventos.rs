//! Menu, botões e formulário dos comunicados.

use std::sync::Arc;

use chrono::Utc;
use poise::serenity_prelude::{
    ComponentInteraction, ComponentInteractionDataKind, CreateInteractionResponse,
    CreateInteractionResponseFollowup, EditInteractionResponse, Http, Member, Message,
    ModalInteraction,
};
use poise::CreateReply;

use super::ids::Id;
use super::{mensagens, textos};
use crate::comunicado::dominio::{Ator, Destino, Negado};
use crate::comunicado::entrada::{ler_entrada, ErroEntrada};
use crate::comunicado::repo::Comunicados;
use crate::comunicado::servico::{self, Envio, ErroAcao, ErroEnviar, Leitura};
use crate::discord::comandos::cargos;
use crate::discord::eventos::{recusar_clique, responder_clique, valor, OUTRO_SERVIDOR};
use crate::discord::mensageiro::Discord;
use crate::discord::{Dados, Erro};
use crate::pedido::dominio::e_da_equipe;

/// O que os botões de um comunicado precisam para chamar a regra.
struct Clique<'a> {
    http: &'a Arc<Http>,
    dados: &'a Dados,
    interacao: &'a ComponentInteraction,
    repo: Comunicados,
    discord: Discord,
}

impl Clique<'_> {
    fn usuario(&self) -> i64 {
        self.interacao.user.id.get() as i64
    }

    fn servidor(&self) -> i64 {
        self.dados.config.servidor_id
    }

    fn ator(&self) -> Ator {
        Ator {
            id: self.usuario(),
            admin: admin(self.interacao.member.as_ref()),
        }
    }

    async fn reconhecer(&self) -> Result<(), Erro> {
        self.interacao
            .create_response(self.http, CreateInteractionResponse::Acknowledge)
            .await?;
        Ok(())
    }

    async fn responder(&self, texto: impl Into<String>) -> Result<(), Erro> {
        responder_clique(self.http, self.interacao, texto).await
    }

    async fn falhou(&self, erro: &ErroAcao) -> Result<(), Erro> {
        if let ErroAcao::Banco(detalhe) = erro {
            tracing::error!(erro = %detalhe, "não tratei o clique no comunicado");
        }
        self.responder(textos::texto_do_erro_de_acao(erro)).await
    }
}

fn admin(membro: Option<&Member>) -> bool {
    membro
        .and_then(|m| m.permissions)
        .is_some_and(|p| p.administrator())
}

pub async fn tratar_clique(
    http: &Arc<Http>,
    dados: &Dados,
    interacao: &ComponentInteraction,
    id: Id,
) -> Result<(), Erro> {
    let servidor = interacao.guild_id.map(|g| g.get() as i64);
    if servidor != Some(dados.config.servidor_id) {
        return recusar_clique(http, interacao, OUTRO_SERVIDOR).await;
    }
    let clique = Clique {
        http,
        dados,
        interacao,
        repo: Comunicados::novo(&dados.repo),
        discord: Discord {
            http: http.clone(),
            config: dados.config.clone(),
        },
    };
    match id {
        Id::Destino => abrir_formulario(&clique).await,
        Id::Li(id) => li(&clique, id).await,
        Id::VerFaltam(id) => ver_faltam(&clique, id).await,
        Id::PaginaFaltam { id, pagina } => pagina_de_faltam(&clique, id, pagina).await,
        Id::Cobrar(id) => cobrar(&clique, id).await,
        Id::Cancelar(id) => cancelar(&clique, id).await,
        Id::Lista(pagina) => pagina_da_lista(&clique, pagina).await,
        Id::Form(_) => Ok(()),
    }
}

/// O formulário precisa ser a primeira resposta da escolha no menu.
async fn abrir_formulario(clique: &Clique<'_>) -> Result<(), Erro> {
    let areas = &clique.dados.config.areas;
    let cargos = cargos(clique.interacao.member.as_ref());
    if !e_da_equipe(&cargos, areas) {
        let texto = textos::SO_EQUIPE_ENVIA;
        return recusar_clique(clique.http, clique.interacao, texto).await;
    }
    let ComponentInteractionDataKind::StringSelect { values } = &clique.interacao.data.kind else {
        return Ok(());
    };
    let Some(destino) = Destino::de_escolha(values, areas) else {
        let texto = "Essa área não existe mais. Use o comando de novo.";
        return recusar_clique(clique.http, clique.interacao, texto).await;
    };
    let formulario = CreateInteractionResponse::Modal(mensagens::formulario(&destino));
    clique
        .interacao
        .create_response(clique.http, formulario)
        .await?;
    Ok(())
}

/// Um cartão repetido (queda durante a publicação) não é o gravado: redesenha o que foi clicado.
/// Só para **Li**, que existe apenas em cartões.
async fn redesenhar_repetido(clique: &Clique<'_>, id: i64, clicada: &Message) {
    let (Ok(Some(comunicado)), Ok(cartoes)) =
        (clique.repo.buscar(id).await, clique.repo.cartoes(id).await)
    else {
        return;
    };
    let canal = clicada.channel_id.get() as i64;
    let mensagem = Some(clicada.id.get() as i64);
    let repetido = cartoes
        .iter()
        .any(|c| c.canal_id == canal && c.mensagem_id != mensagem);
    if !repetido || comunicado.servidor_id != clique.servidor() {
        return;
    }
    let edicao = mensagens::edicao_do_cartao(&comunicado, &clique.dados.config.areas);
    if let Err(erro) = clicada
        .channel_id
        .edit_message(clique.http, clicada.id, edicao)
        .await
    {
        tracing::warn!(comunicado = id, %erro, "não atualizei o cartão repetido");
    }
}

async fn li(clique: &Clique<'_>, id: i64) -> Result<(), Erro> {
    clique.reconhecer().await?;
    let resultado = servico::ler(
        &clique.repo,
        &clique.discord,
        clique.servidor(),
        id,
        clique.usuario(),
        Utc::now(),
    )
    .await;
    redesenhar_repetido(clique, id, &clique.interacao.message).await;
    match resultado {
        Ok(Leitura::Registrada) => clique.responder("Leitura registrada.").await,
        Ok(Leitura::JaEstava) => clique.responder("Sua leitura já estava registrada.").await,
        Err(erro) => clique.falhou(&erro).await,
    }
}

async fn quem_falta(clique: &Clique<'_>, id: i64, pagina: u32) -> Result<CreateReply, ErroAcao> {
    let (comunicado, faltam) = servico::quem_falta(
        &clique.repo,
        &clique.discord,
        clique.servidor(),
        id,
        clique.ator(),
    )
    .await?;
    Ok(mensagens::faltam(&comunicado, &faltam, pagina))
}

/// Resposta nova, só para quem clicou: o cartão não muda.
async fn ver_faltam(clique: &Clique<'_>, id: i64) -> Result<(), Erro> {
    clique.reconhecer().await?;
    match quem_falta(clique, id, 0).await {
        Ok(resposta) => {
            let seguimento =
                resposta.to_slash_followup_response(CreateInteractionResponseFollowup::new());
            clique
                .interacao
                .create_followup(clique.http, seguimento)
                .await?;
            Ok(())
        }
        Err(erro) => clique.falhou(&erro).await,
    }
}

async fn pagina_de_faltam(clique: &Clique<'_>, id: i64, pagina: u32) -> Result<(), Erro> {
    clique.reconhecer().await?;
    match quem_falta(clique, id, pagina).await {
        Ok(resposta) => {
            let edicao = resposta.to_slash_initial_response_edit(EditInteractionResponse::new());
            clique.interacao.edit_response(clique.http, edicao).await?;
            Ok(())
        }
        Err(erro) => clique.falhou(&erro).await,
    }
}

async fn cobrar(clique: &Clique<'_>, id: i64) -> Result<(), Erro> {
    clique.reconhecer().await?;
    let resultado = servico::cobrar(
        &clique.repo,
        &clique.discord,
        clique.servidor(),
        id,
        clique.ator(),
        Utc::now(),
    )
    .await;
    match resultado {
        Ok(feita) => clique.responder(textos::texto_da_cobranca(&feita)).await,
        Err(erro) => falhou_em_quem_falta(clique, &erro).await,
    }
}

async fn cancelar(clique: &Clique<'_>, id: i64) -> Result<(), Erro> {
    clique.reconhecer().await?;
    let resultado = servico::cancelar(
        &clique.repo,
        &clique.discord,
        clique.servidor(),
        id,
        clique.ator(),
        Utc::now(),
    )
    .await;
    match resultado {
        Ok(_) => {
            tirar_botoes(clique).await?;
            clique
                .responder(format!("Comunicado #{id} cancelado."))
                .await
        }
        Err(erro) => falhou_em_quem_falta(clique, &erro).await,
    }
}

async fn tirar_botoes(clique: &Clique<'_>) -> Result<(), Erro> {
    let sem_botoes = EditInteractionResponse::new().components(vec![]);
    clique
        .interacao
        .edit_response(clique.http, sem_botoes)
        .await?;
    Ok(())
}

/// Na mensagem de **Quem falta**, um comunicado já cancelado perde os botões.
async fn falhou_em_quem_falta(clique: &Clique<'_>, erro: &ErroAcao) -> Result<(), Erro> {
    if matches!(erro, ErroAcao::Negado(Negado::Cancelado)) {
        tirar_botoes(clique).await?;
    }
    clique.falhou(erro).await
}

async fn pagina_da_lista(clique: &Clique<'_>, pagina: u32) -> Result<(), Erro> {
    clique.reconhecer().await?;
    let resultado = servico::listar(
        &clique.repo,
        &clique.dados.config.areas,
        &cargos(clique.interacao.member.as_ref()),
        clique.servidor(),
        clique.usuario(),
        pagina,
    )
    .await;
    let (itens, tem_proxima) = match resultado {
        Ok(lida) => lida,
        Err(ErroEnviar::Banco(erro)) => return Err(erro.into()),
        Err(_) => return clique.responder(textos::SO_EQUIPE_VE).await,
    };
    let resposta = mensagens::lista(&itens, &clique.dados.config.areas, pagina, tem_proxima);
    let edicao = resposta.to_slash_initial_response_edit(EditInteractionResponse::new());
    // A mensagem de lista vazia tem texto; as outras precisam apagá-lo.
    let edicao = if itens.is_empty() {
        edicao
    } else {
        edicao.content("")
    };
    clique.interacao.edit_response(clique.http, edicao).await?;
    Ok(())
}

/// A interação já foi adiada por quem chamou.
pub async fn tratar_formulario(
    http: &Arc<Http>,
    dados: &Dados,
    formulario: &ModalInteraction,
    id: Id,
) -> Result<(), Erro> {
    let Id::Form(destino) = id else {
        return Ok(());
    };
    let servidor = formulario.guild_id.map(|g| g.get() as i64);
    let resposta = if servidor == Some(dados.config.servidor_id) {
        enviar(http, dados, formulario, &destino).await
    } else {
        CreateReply::default().content(OUTRO_SERVIDOR)
    };
    let seguimento = resposta
        .ephemeral(true)
        .to_slash_followup_response(CreateInteractionResponseFollowup::new());
    formulario.create_followup(http, seguimento).await?;
    Ok(())
}

async fn enviar(
    http: &Arc<Http>,
    dados: &Dados,
    formulario: &ModalInteraction,
    codigo: &str,
) -> CreateReply {
    let titulo = valor(formulario, mensagens::CAMPO_TITULO);
    let texto = valor(formulario, mensagens::CAMPO_TEXTO);
    let devolver = |motivo: &str| mensagens::devolver_texto(motivo, titulo, texto);
    let escolha: Vec<String> = codigo.split(',').map(str::to_owned).collect();
    let Some(destino) = Destino::de_escolha(&escolha, &dados.config.areas) else {
        return devolver("Essa área não existe mais.");
    };
    let entrada = match ler_entrada(titulo, texto) {
        Ok(entrada) => entrada,
        Err(ErroEntrada::Vazio(campo)) => {
            return devolver(&format!("O campo {campo} é obrigatório."))
        }
        Err(ErroEntrada::Longo(campo, maximo)) => {
            return devolver(&format!(
                "O campo {campo} aceita no máximo {maximo} caracteres."
            ))
        }
    };
    let envio = Envio {
        servidor_id: dados.config.servidor_id,
        autor_id: formulario.user.id.get() as i64,
        cargos: cargos(formulario.member.as_ref()),
        destino,
        entrada,
        agora: Utc::now(),
    };
    let discord = Discord {
        http: http.clone(),
        config: dados.config.clone(),
    };
    let resultado = servico::enviar(
        &Comunicados::novo(&dados.repo),
        &discord,
        &dados.config.areas,
        dados.config.canal_avisos_id,
        envio,
    )
    .await;
    match resultado {
        Ok(comunicado) => CreateReply::default().content(format!(
            "Comunicado #{} enviado para {} pessoa(s).",
            comunicado.id, comunicado.total
        )),
        Err(erro) => {
            if let ErroEnviar::Banco(detalhe) = &erro {
                tracing::error!(erro = %detalhe, "não enviei o comunicado");
            }
            devolver(&textos::texto_do_erro_de_envio(&erro))
        }
    }
}
