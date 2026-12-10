//! Cliques e formulários. Chegam por aqui mesmo depois de reiniciar, sem coletores em memória.

use std::sync::Arc;

use chrono::Utc;
use poise::serenity_prelude::{
    ActionRowComponent, ComponentInteraction, Context, CreateInteractionResponse,
    CreateInteractionResponseFollowup, CreateInteractionResponseMessage, EditInteractionResponse,
    FullEvent, Http, Interaction, Message, ModalInteraction,
};
use poise::CreateReply;

use super::comandos::cargos;
use super::comunicado;
use super::ids::Id;
use super::mensageiro::Discord;
use super::{mensagens, textos, Dados, Erro};
use crate::pedido::dominio::{self, Acao, Ator, Negado, Pedido};
use crate::pedido::entrada::{self, ler_entrada, ler_motivo};
use crate::pedido::repo::NovoPedido;
use crate::pedido::servico::{self, ErroAcao, ErroCriar, ErroListar, Mensageiro};

pub(super) const OUTRO_SERVIDOR: &str = "Não atendo este servidor.";

pub async fn tratar(ctx: &Context, evento: &FullEvent, dados: &Dados) -> Result<(), Erro> {
    let FullEvent::InteractionCreate { interaction } = evento else {
        return Ok(());
    };
    tratar_interacao(&ctx.http, interaction, dados).await
}

/// Separado de [`tratar`] para ser testado contra um Discord falso.
pub async fn tratar_interacao(
    http: &Arc<Http>,
    interaction: &Interaction,
    dados: &Dados,
) -> Result<(), Erro> {
    let resultado = match interaction {
        Interaction::Component(clique) => tratar_clique(http, dados, clique).await,
        Interaction::Modal(formulario) => tratar_formulario(http, dados, formulario).await,
        _ => Ok(()),
    };
    if let Err(erro) = resultado {
        tracing::error!(%erro, "falha ao tratar um clique ou formulário");
        avisar_falha(http, interaction).await;
    }
    Ok(())
}

/// Ninguém pode ficar sem resposta. Como o erro pode ter vindo antes ou depois da primeira
/// resposta, tenta como primeira e, se o Discord recusar, como seguimento.
async fn avisar_falha(http: &Arc<Http>, interaction: &Interaction) {
    let primeira = CreateInteractionResponse::Message(
        CreateInteractionResponseMessage::new()
            .content(textos::ERRO_INTERNO)
            .ephemeral(true),
    );
    let seguimento = CreateInteractionResponseFollowup::new()
        .content(textos::ERRO_INTERNO)
        .ephemeral(true);
    let envio = match interaction {
        Interaction::Component(clique) => match clique.create_response(http, primeira).await {
            Ok(()) => Ok(()),
            Err(_) => clique.create_followup(http, seguimento).await.map(drop),
        },
        Interaction::Modal(formulario) => match formulario.create_response(http, primeira).await {
            Ok(()) => Ok(()),
            Err(_) => formulario.create_followup(http, seguimento).await.map(drop),
        },
        _ => Ok(()),
    };
    if let Err(erro) = envio {
        tracing::warn!(%erro, "não consegui avisar a pessoa");
    }
}

fn mensageiro(http: &Arc<Http>, dados: &Dados) -> Discord {
    Discord {
        http: http.clone(),
        config: dados.config.clone(),
    }
}

async fn tratar_clique(
    http: &Arc<Http>,
    dados: &Dados,
    clique: &ComponentInteraction,
) -> Result<(), Erro> {
    if let Some(id) = comunicado::ids::Id::ler(&clique.data.custom_id) {
        return comunicado::eventos::tratar_clique(http, dados, clique, id).await;
    }
    let Some(id) = Id::ler(&clique.data.custom_id) else {
        return Ok(());
    };
    let servidor = clique.guild_id.map(|g| g.get() as i64);
    if servidor.is_some_and(|s| s != dados.config.servidor_id) {
        return recusar_clique(http, clique, OUTRO_SERVIDOR).await;
    }
    match id {
        Id::Peguei(id) => agir_no_cartao(http, dados, clique, id, Acao::Peguei).await,
        Id::Feito(id) => agir_no_cartao(http, dados, clique, id, Acao::Feito).await,
        Id::Soltar(id) => agir_no_cartao(http, dados, clique, id, Acao::Soltar).await,
        Id::Recusar(id) => pedir_motivo(http, dados, clique, id).await,
        Id::Cancelar(id) => cancelar_na_dm(http, dados, clique, id).await,
        Id::CancelarNaLista { id, pagina } => {
            cancelar_na_lista(http, dados, clique, id, pagina).await
        }
        Id::Pagina(pagina) => mudar_pagina(http, dados, clique, pagina).await,
        Id::FormNovo(_) | Id::FormRecusar(_) => Ok(()),
    }
}

/// Quem está agindo, em relação a um pedido.
async fn ator_do_pedido(
    dados: &Dados,
    id: i64,
    usuario_id: i64,
    membro: Option<&poise::serenity_prelude::Member>,
) -> Result<(Ator, Option<Pedido>), Erro> {
    let pedido = dados.repo.buscar(id).await?;
    let cargo_da_area = pedido
        .as_ref()
        .and_then(|p| dados.config.area(&p.area))
        .map(|area| area.cargo_id);
    let admin = membro
        .and_then(|m| m.permissions)
        .is_some_and(|p| p.administrator());
    let ator = dominio::ator(usuario_id, &cargos(membro), admin, cargo_da_area);
    Ok((ator, pedido))
}

fn nome_da_area<'a>(dados: &'a Dados, pedido: Option<&'a Pedido>) -> &'a str {
    let Some(pedido) = pedido else {
        return "outra área";
    };
    dados
        .config
        .area(&pedido.area)
        .map_or(pedido.area.as_str(), |area| area.nome.as_str())
}

/// Um cartão repetido (queda durante a publicação) não é o gravado: redesenha o que foi clicado.
async fn redesenhar_repetido(http: &Arc<Http>, dados: &Dados, id: i64, clicada: &Message) {
    let Ok(Some(pedido)) = dados.repo.buscar(id).await else {
        return;
    };
    let mesmo_canal = clicada.channel_id.get() as i64 == pedido.canal_id;
    let gravada = pedido.mensagem_id == Some(clicada.id.get() as i64);
    if !mesmo_canal || gravada {
        return;
    }
    let nome = nome_da_area(dados, Some(&pedido));
    let edicao = mensagens::edicao_do_cartao(&pedido, nome);
    if let Err(erro) = clicada
        .channel_id
        .edit_message(http, clicada.id, edicao)
        .await
    {
        tracing::warn!(pedido = id, %erro, "não atualizei o cartão repetido");
    }
}

async fn agir_no_cartao(
    http: &Arc<Http>,
    dados: &Dados,
    clique: &ComponentInteraction,
    id: i64,
    acao: Acao,
) -> Result<(), Erro> {
    clique
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    let usuario = clique.user.id.get() as i64;
    let (ator, pedido) = ator_do_pedido(dados, id, usuario, clique.member.as_ref()).await?;
    let resultado = servico::agir(
        &dados.repo,
        &mensageiro(http, dados),
        clique.guild_id.map(|g| g.get() as i64),
        id,
        acao,
        ator,
        Utc::now(),
    )
    .await;
    redesenhar_repetido(http, dados, id, &clique.message).await;
    if let Err(erro) = resultado {
        let texto = textos::texto_do_erro_de_acao(&erro, nome_da_area(dados, pedido.as_ref()));
        responder_clique(http, clique, texto).await?;
    }
    Ok(())
}

/// Confere antes de abrir o formulário, para ninguém digitar um motivo à toa.
async fn pedir_motivo(
    http: &Arc<Http>,
    dados: &Dados,
    clique: &ComponentInteraction,
    id: i64,
) -> Result<(), Erro> {
    let usuario = clique.user.id.get() as i64;
    let (ator, pedido) = ator_do_pedido(dados, id, usuario, clique.member.as_ref()).await?;
    let servidor = clique.guild_id.map(|g| g.get() as i64);
    let Some(pedido) = pedido.filter(|p| servidor == Some(p.servidor_id)) else {
        let texto = textos::texto_do_erro_de_acao(&ErroAcao::Inexistente, "");
        return recusar_clique(http, clique, &texto).await;
    };
    let ensaio = Acao::Recusar {
        motivo: String::new(),
    };
    let Err(negado) = dominio::decidir(&pedido, &ensaio, &ator) else {
        let formulario = CreateInteractionResponse::Modal(mensagens::formulario_recusar(id));
        clique.create_response(http, formulario).await?;
        return Ok(());
    };
    let texto = textos::texto_do_erro_de_acao(
        &ErroAcao::Negado(negado),
        nome_da_area(dados, Some(&pedido)),
    );
    recusar_clique(http, clique, &texto).await?;
    if matches!(negado, Negado::EstadoMudou(_)) {
        if let Err(erro) = mensageiro(http, dados).atualizar_cartao(&pedido).await {
            tracing::warn!(pedido = id, erro = %erro.0, "não atualizei o cartão");
        }
        redesenhar_repetido(http, dados, id, &clique.message).await;
    }
    Ok(())
}

/// Cancela com um ator sem cargos: só vale para quem pediu.
async fn cancelar(
    http: &Arc<Http>,
    dados: &Dados,
    clique: &ComponentInteraction,
    id: i64,
) -> Result<Pedido, ErroAcao> {
    let ator = Ator {
        id: clique.user.id.get() as i64,
        na_area: false,
        admin: false,
    };
    servico::agir(
        &dados.repo,
        &mensageiro(http, dados),
        clique.guild_id.map(|g| g.get() as i64),
        id,
        Acao::Cancelar,
        ator,
        Utc::now(),
    )
    .await
}

async fn cancelar_na_dm(
    http: &Arc<Http>,
    dados: &Dados,
    clique: &ComponentInteraction,
    id: i64,
) -> Result<(), Erro> {
    clique
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    let (texto, tirar_botao) = match cancelar(http, dados, clique, id).await {
        Ok(_) => (format!("Pedido #{id} cancelado."), true),
        Err(erro) => {
            let encerrado =
                matches!(erro, ErroAcao::Negado(Negado::EstadoMudou(e)) if e.encerrado());
            (textos::texto_do_erro_de_acao(&erro, ""), encerrado)
        }
    };
    if tirar_botao {
        let sem_botoes = EditInteractionResponse::new().components(vec![]);
        clique.edit_response(http, sem_botoes).await?;
    }
    responder_clique(http, clique, texto).await
}

/// Redesenha a página da lista na própria mensagem.
async fn mostrar_pagina(
    http: &Arc<Http>,
    dados: &Dados,
    clique: &ComponentInteraction,
    mut pagina: u32,
) -> Result<(), Erro> {
    let usuario = clique.user.id.get() as i64;
    let cargos = cargos(clique.member.as_ref());
    loop {
        let resultado = servico::listar(
            &dados.repo,
            &dados.config.areas,
            &cargos,
            dados.config.servidor_id,
            usuario,
            pagina,
        )
        .await;
        let (itens, tem_proxima) = match resultado {
            Ok(pagina_lida) => pagina_lida,
            Err(ErroListar::ForaDaEquipe) => {
                return responder_clique(http, clique, textos::SO_EQUIPE_VE).await;
            }
            Err(ErroListar::Banco(erro)) => return Err(erro.into()),
        };
        // A página esvaziou (último item cancelado): volta uma.
        if itens.is_empty() && pagina > 0 {
            pagina -= 1;
            continue;
        }
        let resposta = mensagens::lista(&itens, &dados.config.areas, usuario, pagina, tem_proxima);
        let edicao = resposta.to_slash_initial_response_edit(EditInteractionResponse::new());
        // A mensagem de lista vazia tem texto; as outras precisam apagá-lo.
        let edicao = if itens.is_empty() {
            edicao
        } else {
            edicao.content("")
        };
        clique.edit_response(http, edicao).await?;
        return Ok(());
    }
}

async fn mudar_pagina(
    http: &Arc<Http>,
    dados: &Dados,
    clique: &ComponentInteraction,
    pagina: u32,
) -> Result<(), Erro> {
    clique
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    mostrar_pagina(http, dados, clique, pagina).await
}

async fn cancelar_na_lista(
    http: &Arc<Http>,
    dados: &Dados,
    clique: &ComponentInteraction,
    id: i64,
    pagina: u32,
) -> Result<(), Erro> {
    clique
        .create_response(http, CreateInteractionResponse::Acknowledge)
        .await?;
    let texto = match cancelar(http, dados, clique, id).await {
        Ok(_) => format!("Pedido #{id} cancelado."),
        Err(erro) => textos::texto_do_erro_de_acao(&erro, ""),
    };
    mostrar_pagina(http, dados, clique, pagina).await?;
    responder_clique(http, clique, texto).await
}

/// Primeira resposta de um clique que não vai adiante.
pub(super) async fn recusar_clique(
    http: &Arc<Http>,
    clique: &ComponentInteraction,
    texto: &str,
) -> Result<(), Erro> {
    let mensagem = CreateInteractionResponseMessage::new()
        .content(texto)
        .ephemeral(true);
    clique
        .create_response(http, CreateInteractionResponse::Message(mensagem))
        .await?;
    Ok(())
}

/// Resposta depois de um clique já reconhecido.
pub(super) async fn responder_clique(
    http: &Arc<Http>,
    clique: &ComponentInteraction,
    texto: impl Into<String>,
) -> Result<(), Erro> {
    let mensagem = CreateInteractionResponseFollowup::new()
        .content(texto)
        .ephemeral(true)
        .allowed_mentions(mensagens::sem_mencoes());
    clique.create_followup(http, mensagem).await?;
    Ok(())
}

pub(super) fn valor<'a>(formulario: &'a ModalInteraction, campo: &str) -> &'a str {
    formulario
        .data
        .components
        .iter()
        .flat_map(|linha| &linha.components)
        .find_map(|componente| match componente {
            ActionRowComponent::InputText(texto) if texto.custom_id == campo => {
                texto.value.as_deref()
            }
            _ => None,
        })
        .unwrap_or("")
}

async fn tratar_formulario(
    http: &Arc<Http>,
    dados: &Dados,
    formulario: &ModalInteraction,
) -> Result<(), Erro> {
    if let Some(id) = comunicado::ids::Id::ler(&formulario.data.custom_id) {
        adiar(http, formulario).await?;
        return comunicado::eventos::tratar_formulario(http, dados, formulario, id).await;
    }
    let Some(id) = Id::ler(&formulario.data.custom_id) else {
        return Ok(());
    };
    adiar(http, formulario).await?;
    let servidor = formulario.guild_id.map(|g| g.get() as i64);
    let resposta = if servidor != Some(dados.config.servidor_id) {
        CreateReply::default().content(OUTRO_SERVIDOR)
    } else {
        match id {
            Id::FormNovo(area) => enviar_pedido(http, dados, formulario, &area).await,
            Id::FormRecusar(id) => enviar_recusa(http, dados, formulario, id).await?,
            _ => return Ok(()),
        }
    };
    let seguimento = resposta
        .ephemeral(true)
        .to_slash_followup_response(CreateInteractionResponseFollowup::new());
    formulario.create_followup(http, seguimento).await?;
    Ok(())
}

async fn adiar(http: &Arc<Http>, formulario: &ModalInteraction) -> Result<(), Erro> {
    let so_dela = CreateInteractionResponseMessage::new().ephemeral(true);
    formulario
        .create_response(http, CreateInteractionResponse::Defer(so_dela))
        .await?;
    Ok(())
}

async fn enviar_pedido(
    http: &Arc<Http>,
    dados: &Dados,
    formulario: &ModalInteraction,
    chave: &str,
) -> CreateReply {
    let titulo = valor(formulario, mensagens::CAMPO_TITULO);
    let descricao = valor(formulario, mensagens::CAMPO_DESCRICAO);
    let prazo = valor(formulario, mensagens::CAMPO_PRAZO);
    let Some(area) = dados.config.area(chave) else {
        return mensagens::devolver_texto("Essa área não existe mais.", titulo, descricao, prazo);
    };
    let agora = Utc::now();
    let lida = match ler_entrada(titulo, descricao, prazo, agora) {
        Ok(lida) => lida,
        Err(erro) => return mensagens::erro_de_entrada(&erro, titulo, descricao, prazo),
    };
    let novo = NovoPedido {
        servidor_id: dados.config.servidor_id,
        area: area.chave.clone(),
        canal_id: area.canal_id,
        solicitante_id: formulario.user.id.get() as i64,
        lembrar_em: lida.prazo.and_then(|p| entrada::lembrar_em(p, agora)),
        entrada: lida,
        criado_em: agora,
    };
    let resultado = servico::criar(
        &dados.repo,
        &mensageiro(http, dados),
        &dados.config.areas,
        &cargos(formulario.member.as_ref()),
        novo,
    )
    .await;
    match resultado {
        Ok((pedido, dm)) => {
            CreateReply::default().content(textos::texto_da_confirmacao(&pedido, dm))
        }
        Err(erro) => {
            if let ErroCriar::Banco(detalhe) = &erro {
                tracing::error!(erro = %detalhe, "não criei o pedido");
            }
            let motivo = textos::texto_do_erro_de_criar(&erro);
            mensagens::devolver_texto(&motivo, titulo, descricao, prazo)
        }
    }
}

async fn enviar_recusa(
    http: &Arc<Http>,
    dados: &Dados,
    formulario: &ModalInteraction,
    id: i64,
) -> Result<CreateReply, Erro> {
    let motivo = match ler_motivo(valor(formulario, mensagens::CAMPO_MOTIVO)) {
        Ok(motivo) => motivo,
        Err(erro) => {
            let texto = mensagens::texto_do_erro_de_entrada(&erro);
            return Ok(CreateReply::default().content(texto));
        }
    };
    let usuario = formulario.user.id.get() as i64;
    let (ator, pedido) = ator_do_pedido(dados, id, usuario, formulario.member.as_ref()).await?;
    let resultado = servico::agir(
        &dados.repo,
        &mensageiro(http, dados),
        formulario.guild_id.map(|g| g.get() as i64),
        id,
        Acao::Recusar { motivo },
        ator,
        Utc::now(),
    )
    .await;
    if let Some(clicada) = &formulario.message {
        redesenhar_repetido(http, dados, id, clicada).await;
    }
    let texto = match resultado {
        Ok(_) => format!("Pedido #{id} recusado."),
        Err(erro) => textos::texto_do_erro_de_acao(&erro, nome_da_area(dados, pedido.as_ref())),
    };
    Ok(CreateReply::default().content(texto))
}
