//! Monta o que o bot mostra. Texto digitado vai sempre em embed, sem menções.

use poise::serenity_prelude::{
    ButtonStyle, CreateActionRow, CreateAllowedMentions, CreateButton, CreateEmbed,
    CreateEmbedFooter, CreateInputText, CreateMessage, CreateModal, EditMessage, InputTextStyle,
    RoleId, UserId,
};
use poise::CreateReply;

use super::ids::Id;
use crate::config::Area;
use crate::pedido::dominio::{Aviso, Estado, Pedido};
use crate::pedido::entrada::{ErroEntrada, MAX_DESCRICAO, MAX_MOTIVO, MAX_TITULO};
use crate::pedido::servico::Alvo;

pub const CAMPO_TITULO: &str = "titulo";
pub const CAMPO_DESCRICAO: &str = "descricao";
pub const CAMPO_PRAZO: &str = "prazo";
pub const CAMPO_MOTIVO: &str = "motivo";
const TAMANHO_DA_DATA: u16 = 10;

pub fn cartao(pedido: &Pedido, nome_area: &str, cargo_id: Option<i64>) -> CreateMessage {
    let (mencao, permitidas) = mencionar_cargo(cargo_id);
    CreateMessage::new()
        .content(format!("{mencao}Pedido para {nome_area}"))
        .embed(ficha(pedido).footer(CreateEmbedFooter::new(nome_area)))
        .components(botoes_do_cartao(pedido))
        .allowed_mentions(permitidas)
}

/// Editar não muda o texto da menção nem notifica ninguém.
pub fn edicao_do_cartao(pedido: &Pedido, nome_area: &str) -> EditMessage {
    EditMessage::new()
        .embed(ficha(pedido).footer(CreateEmbedFooter::new(nome_area)))
        .components(botoes_do_cartao(pedido))
        .allowed_mentions(sem_mencoes())
}

pub fn mensagem_direta(aviso: Aviso, pedido: &Pedido) -> CreateMessage {
    let numero = pedido.id;
    let texto = match aviso {
        Aviso::Confirmacao => format!("Seu pedido #{numero} foi enviado."),
        Aviso::Pego => format!("Alguém pegou o seu pedido #{numero}."),
        Aviso::Solto => format!("O pedido #{numero} voltou a ficar disponível."),
        Aviso::Feito => format!("O seu pedido #{numero} foi concluído."),
        Aviso::Recusado => format!("O seu pedido #{numero} foi recusado."),
        Aviso::CanceladoComResponsavel => {
            format!("O pedido #{numero}, que você tinha pegado, foi cancelado.")
        }
    };
    let botoes = match aviso {
        Aviso::Confirmacao => vec![CreateActionRow::Buttons(vec![botao(
            Id::Cancelar(numero),
            "Cancelar",
            ButtonStyle::Danger,
        )])],
        _ => vec![],
    };
    CreateMessage::new()
        .content(texto)
        .embed(ficha(pedido))
        .components(botoes)
        .allowed_mentions(sem_mencoes())
}

pub fn lembrete_direto(pedido: &Pedido) -> CreateMessage {
    CreateMessage::new()
        .content(format!(
            "Lembrete: o pedido #{}, que você pegou, vence em {}.",
            pedido.id,
            data(pedido)
        ))
        .embed(ficha(pedido))
        .allowed_mentions(sem_mencoes())
}

pub fn lembrete_no_canal(pedido: &Pedido, alvo: Alvo, cargo_id: Option<i64>) -> CreateMessage {
    let (mencao, permitidas) = match alvo {
        Alvo::Cargo => mencionar_cargo(cargo_id),
        Alvo::Pessoa(id) => (
            format!("<@{id}> "),
            sem_mencoes().users(vec![UserId::new(id as u64)]),
        ),
    };
    CreateMessage::new()
        .content(format!(
            "{mencao}Lembrete: o pedido #{} vence em {}.",
            pedido.id,
            data(pedido)
        ))
        .embed(ficha(pedido))
        .allowed_mentions(permitidas)
}

pub fn lista(
    itens: &[Pedido],
    areas: &[Area],
    usuario_id: i64,
    pagina: u32,
    tem_proxima: bool,
) -> CreateReply {
    let resposta = CreateReply::default()
        .ephemeral(true)
        .allowed_mentions(sem_mencoes())
        .components(botoes_da_lista(itens, usuario_id, pagina, tem_proxima));
    if itens.is_empty() {
        return resposta.content("Você não tem pedidos em aberto.");
    }
    let embed = itens.iter().fold(
        CreateEmbed::new().title("Seus pedidos em aberto"),
        |embed, pedido| {
            embed.field(
                format!("#{} · {}", pedido.id, pedido.titulo),
                resumo(pedido, areas, usuario_id),
                false,
            )
        },
    );
    resposta.embed(embed)
}

pub fn formulario_novo(area: &Area) -> CreateModal {
    let titulo = campo(
        InputTextStyle::Short,
        "Título",
        CAMPO_TITULO,
        MAX_TITULO as u16,
    );
    let descricao = campo(
        InputTextStyle::Paragraph,
        "Descrição",
        CAMPO_DESCRICAO,
        MAX_DESCRICAO as u16,
    )
    .placeholder("Não coloque senhas ou dados pessoais.");
    let prazo = campo(
        InputTextStyle::Short,
        "Prazo (opcional)",
        CAMPO_PRAZO,
        TAMANHO_DA_DATA,
    )
    .placeholder("DD/MM/AAAA")
    .required(false);
    CreateModal::new(
        Id::FormNovo(area.chave.clone()).texto(),
        "Novo pedido (sem dados pessoais)",
    )
    .components(
        [titulo, descricao, prazo]
            .map(CreateActionRow::InputText)
            .to_vec(),
    )
}

pub fn formulario_recusar(id: i64) -> CreateModal {
    let motivo = campo(
        InputTextStyle::Paragraph,
        "Motivo",
        CAMPO_MOTIVO,
        MAX_MOTIVO as u16,
    );
    CreateModal::new(Id::FormRecusar(id).texto(), format!("Recusar pedido #{id}"))
        .components(vec![CreateActionRow::InputText(motivo)])
}

/// Devolve o texto digitado junto do erro, para a pessoa não o perder.
pub fn devolver_texto(motivo: &str, titulo: &str, descricao: &str, prazo: &str) -> CreateReply {
    let mut texto = format!("**Título**\n{titulo}\n\n**Descrição**\n{descricao}");
    if !prazo.trim().is_empty() {
        texto = format!("{texto}\n\n**Prazo**\n{prazo}");
    }
    let digitado = CreateEmbed::new()
        .title("O que você digitou")
        .description(texto);
    CreateReply::default()
        .content(motivo)
        .embed(digitado)
        .ephemeral(true)
        .allowed_mentions(sem_mencoes())
}

pub fn erro_de_entrada(
    erro: &ErroEntrada,
    titulo: &str,
    descricao: &str,
    prazo: &str,
) -> CreateReply {
    devolver_texto(&texto_do_erro_de_entrada(erro), titulo, descricao, prazo)
}

pub fn texto_do_erro_de_entrada(erro: &ErroEntrada) -> String {
    match erro {
        ErroEntrada::Vazio(campo) => format!("O campo {campo} é obrigatório."),
        ErroEntrada::Longo(campo, maximo) => {
            format!("O campo {campo} aceita no máximo {maximo} caracteres.")
        }
        ErroEntrada::PrazoInvalido => {
            "Prazo inválido. Use DD/MM/AAAA, como 25/01/2027, ou deixe em branco.".to_owned()
        }
        ErroEntrada::PrazoPassado => {
            "O prazo já passou. Use hoje ou uma data futura, em DD/MM/AAAA.".to_owned()
        }
    }
}

/// `parse` vazio: nada é notificado, a não ser o que for liberado depois.
pub(super) fn sem_mencoes() -> CreateAllowedMentions {
    CreateAllowedMentions::new()
}

fn mencionar_cargo(cargo_id: Option<i64>) -> (String, CreateAllowedMentions) {
    match cargo_id {
        Some(id) => (
            format!("<@&{id}> "),
            sem_mencoes().roles(vec![RoleId::new(id as u64)]),
        ),
        None => (String::new(), sem_mencoes()),
    }
}

fn data(pedido: &Pedido) -> String {
    pedido.prazo.map_or_else(
        || "sem prazo".to_owned(),
        |d| d.format("%d/%m/%Y").to_string(),
    )
}

fn ficha(pedido: &Pedido) -> CreateEmbed {
    let mut embed = CreateEmbed::new()
        .title(format!("#{} · {}", pedido.id, pedido.titulo))
        .description(&pedido.descricao)
        .field("Pedido por", format!("<@{}>", pedido.solicitante_id), true)
        .field("Prazo", data(pedido), true)
        .field("Estado", pedido.estado.rotulo(), true);
    if let Some(id) = pedido.responsavel_id {
        embed = embed.field("Responsável", format!("<@{id}>"), true);
    }
    if let Some(motivo) = &pedido.motivo_recusa {
        embed = embed.field("Motivo da recusa", motivo, false);
    }
    embed
}

fn resumo(pedido: &Pedido, areas: &[Area], usuario_id: i64) -> String {
    let area = areas
        .iter()
        .find(|a| a.chave == pedido.area)
        .map_or(pedido.area.as_str(), |a| a.nome.as_str());
    let papel = if pedido.solicitante_id == usuario_id {
        "você pediu"
    } else {
        "você pegou"
    };
    format!(
        "{area} · {} · {} · {papel}",
        pedido.estado.rotulo(),
        data(pedido)
    )
}

fn botao(id: Id, rotulo: impl Into<String>, estilo: ButtonStyle) -> CreateButton {
    CreateButton::new(id.texto()).label(rotulo).style(estilo)
}

fn botoes_do_cartao(pedido: &Pedido) -> Vec<CreateActionRow> {
    let id = pedido.id;
    let botoes = match pedido.estado {
        Estado::Aberto => vec![
            botao(Id::Peguei(id), "Peguei", ButtonStyle::Primary),
            botao(Id::Recusar(id), "Recusar", ButtonStyle::Secondary),
        ],
        Estado::EmAndamento => vec![
            botao(Id::Feito(id), "Feito", ButtonStyle::Success),
            botao(Id::Soltar(id), "Soltar", ButtonStyle::Secondary),
        ],
        Estado::Feito | Estado::Recusado | Estado::Cancelado => return vec![],
    };
    vec![CreateActionRow::Buttons(botoes)]
}

fn botoes_da_lista(
    itens: &[Pedido],
    usuario_id: i64,
    pagina: u32,
    tem_proxima: bool,
) -> Vec<CreateActionRow> {
    let cancelar: Vec<CreateButton> = itens
        .iter()
        .filter(|p| p.solicitante_id == usuario_id)
        .map(|p| {
            let id = Id::CancelarNaLista { id: p.id, pagina };
            botao(id, format!("Cancelar #{}", p.id), ButtonStyle::Danger)
        })
        .collect();
    let mut navegar = Vec::new();
    if pagina > 0 {
        let id = Id::Pagina(pagina - 1);
        navegar.push(botao(id, "Anterior", ButtonStyle::Secondary));
    }
    if tem_proxima {
        let id = Id::Pagina(pagina + 1);
        navegar.push(botao(id, "Próxima", ButtonStyle::Secondary));
    }
    [cancelar, navegar]
        .into_iter()
        .filter(|linha| !linha.is_empty())
        .map(CreateActionRow::Buttons)
        .collect()
}

fn campo(estilo: InputTextStyle, rotulo: &str, id: &str, maximo: u16) -> CreateInputText {
    CreateInputText::new(estilo, rotulo, id).max_length(maximo)
}
