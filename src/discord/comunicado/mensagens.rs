//! O que os comunicados mostram. Texto digitado vai sempre em embed, sem menções.

use poise::serenity_prelude::{
    ButtonStyle, CreateActionRow, CreateButton, CreateEmbed, CreateInputText, CreateMessage,
    CreateModal, CreateSelectMenu, CreateSelectMenuKind, CreateSelectMenuOption, EditMessage,
    InputTextStyle, RoleId,
};
use poise::CreateReply;

use super::ids::Id;
use crate::comunicado::dominio::{Comunicado, Destino, Estado, TODOS};
use crate::comunicado::entrada::{MAX_TEXTO, MAX_TITULO};
use crate::config::Area;
use crate::discord::mensagens::sem_mencoes;

pub const CAMPO_TITULO: &str = "titulo";
pub const CAMPO_TEXTO: &str = "texto";
pub const PESSOAS_POR_PAGINA: usize = 20;

pub fn menu_de_destino(areas: &[Area]) -> CreateReply {
    let mut opcoes = vec![CreateSelectMenuOption::new("Todos", TODOS)];
    opcoes.extend(
        areas
            .iter()
            .map(|area| CreateSelectMenuOption::new(&area.nome, &area.chave)),
    );
    let maximo = opcoes.len() as u8;
    let menu = CreateSelectMenu::new(
        Id::Destino.texto(),
        CreateSelectMenuKind::String { options: opcoes },
    )
    .placeholder("Escolha quem recebe")
    .min_values(1)
    .max_values(maximo);
    CreateReply::default()
        .content("Para quem é o comunicado?")
        .components(vec![CreateActionRow::SelectMenu(menu)])
        .ephemeral(true)
}

pub fn formulario(destino: &Destino) -> CreateModal {
    let titulo = CreateInputText::new(InputTextStyle::Short, "Título", CAMPO_TITULO)
        .max_length(MAX_TITULO as u16);
    let texto = CreateInputText::new(InputTextStyle::Paragraph, "Texto", CAMPO_TEXTO)
        .max_length(MAX_TEXTO as u16)
        .placeholder("Não coloque senhas ou dados pessoais.");
    CreateModal::new(
        Id::Form(destino.codigo()).texto(),
        "Comunicado (sem dados pessoais)",
    )
    .components([titulo, texto].map(CreateActionRow::InputText).to_vec())
}

pub fn cartao(comunicado: &Comunicado, areas: &[Area]) -> CreateMessage {
    let cargos: Vec<RoleId> = comunicado
        .destino
        .areas(areas)
        .map(|area| RoleId::new(area.cargo_id as u64))
        .collect();
    let mencoes: String = cargos.iter().map(|id| format!("<@&{id}> ")).collect();
    CreateMessage::new()
        .content(format!("{mencoes}Comunicado"))
        .embed(ficha(comunicado, areas))
        .components(botoes_do_cartao(comunicado))
        .allowed_mentions(sem_mencoes().roles(cargos))
}

pub fn edicao_do_cartao(comunicado: &Comunicado, areas: &[Area]) -> EditMessage {
    EditMessage::new()
        .embed(ficha(comunicado, areas))
        .components(botoes_do_cartao(comunicado))
        .allowed_mentions(sem_mencoes())
}

pub fn cobranca(comunicado: &Comunicado, link: &str) -> CreateMessage {
    CreateMessage::new()
        .content(format!(
            "Você ainda não confirmou a leitura do comunicado #{}. Abra e clique em **Li**: {link}",
            comunicado.id
        ))
        .embed(CreateEmbed::new().title(titulo_do_cartao(comunicado)))
        .allowed_mentions(sem_mencoes())
}

pub fn faltam(comunicado: &Comunicado, pendentes: &[i64], pagina: u32) -> CreateReply {
    let base = CreateReply::default()
        .ephemeral(true)
        .allowed_mentions(sem_mencoes());
    let paginas = pendentes.len().div_ceil(PESSOAS_POR_PAGINA).max(1);
    let pagina = (pagina as usize).min(paginas - 1);
    let nomes: Vec<String> = pendentes
        .iter()
        .skip(pagina * PESSOAS_POR_PAGINA)
        .take(PESSOAS_POR_PAGINA)
        .map(|id| format!("<@{id}>"))
        .collect();
    let corpo = if pendentes.is_empty() {
        "Todos já leram.".to_owned()
    } else {
        nomes.join("\n")
    };
    let embed = CreateEmbed::new()
        .title(format!(
            "Quem falta ler o #{} ({})",
            comunicado.id,
            pendentes.len()
        ))
        .description(corpo);
    base.embed(embed)
        .components(botoes_de_quem_falta(comunicado, pendentes, pagina, paginas))
}

pub fn lista(itens: &[Comunicado], areas: &[Area], pagina: u32, tem_proxima: bool) -> CreateReply {
    let resposta = CreateReply::default()
        .ephemeral(true)
        .allowed_mentions(sem_mencoes())
        .components(botoes_da_lista(itens, pagina, tem_proxima));
    if itens.is_empty() {
        return resposta.content("Você não tem comunicados ativos.");
    }
    let embed = itens.iter().fold(
        CreateEmbed::new().title("Seus comunicados ativos"),
        |embed, c| {
            embed.field(
                titulo_do_cartao(c),
                format!("{} · {}", para(c, areas), leituras(c)),
                false,
            )
        },
    );
    resposta.embed(embed)
}

pub fn devolver_texto(motivo: &str, titulo: &str, texto: &str) -> CreateReply {
    let digitado = CreateEmbed::new()
        .title("O que você digitou")
        .description(format!("**Título**\n{titulo}\n\n**Texto**\n{texto}"));
    CreateReply::default()
        .content(motivo)
        .embed(digitado)
        .ephemeral(true)
        .allowed_mentions(sem_mencoes())
}

fn titulo_do_cartao(comunicado: &Comunicado) -> String {
    format!("#{} · {}", comunicado.id, comunicado.titulo)
}

/// "Todos" ou os nomes das áreas. Área que saiu da configuração aparece pela chave.
fn para(comunicado: &Comunicado, areas: &[Area]) -> String {
    let Destino::Areas(chaves) = &comunicado.destino else {
        return "Todos".to_owned();
    };
    let nomes: Vec<&str> = chaves
        .iter()
        .map(|chave| {
            areas
                .iter()
                .find(|area| &area.chave == chave)
                .map_or(chave.as_str(), |area| area.nome.as_str())
        })
        .collect();
    nomes.join(", ")
}

fn leituras(comunicado: &Comunicado) -> String {
    format!("{} de {} leram", comunicado.lidos, comunicado.total)
}

fn ficha(comunicado: &Comunicado, areas: &[Area]) -> CreateEmbed {
    let embed = CreateEmbed::new()
        .title(titulo_do_cartao(comunicado))
        .description(&comunicado.texto)
        .field("Enviado por", format!("<@{}>", comunicado.autor_id), true)
        .field("Para", para(comunicado, areas), true)
        .field("Leituras", leituras(comunicado), true);
    match comunicado.estado {
        Estado::Ativo => embed,
        Estado::Cancelado => embed.field("Estado", "Cancelado", true),
    }
}

fn botao(id: Id, rotulo: impl Into<String>, estilo: ButtonStyle) -> CreateButton {
    CreateButton::new(id.texto()).label(rotulo).style(estilo)
}

fn linhas(grupos: [Vec<CreateButton>; 2]) -> Vec<CreateActionRow> {
    grupos
        .into_iter()
        .filter(|linha| !linha.is_empty())
        .map(CreateActionRow::Buttons)
        .collect()
}

fn botoes_do_cartao(comunicado: &Comunicado) -> Vec<CreateActionRow> {
    if comunicado.estado == Estado::Cancelado {
        return vec![];
    }
    let id = comunicado.id;
    vec![CreateActionRow::Buttons(vec![
        botao(Id::Li(id), "Li", ButtonStyle::Primary),
        botao(Id::VerFaltam(id), "Quem falta", ButtonStyle::Secondary),
    ])]
}

fn botoes_de_quem_falta(
    comunicado: &Comunicado,
    pendentes: &[i64],
    pagina: usize,
    paginas: usize,
) -> Vec<CreateActionRow> {
    let id = comunicado.id;
    let ir = |pagina: usize, rotulo| {
        let destino = Id::PaginaFaltam {
            id,
            pagina: pagina as u32,
        };
        botao(destino, rotulo, ButtonStyle::Secondary)
    };
    let mut navegar = Vec::new();
    if pagina > 0 {
        navegar.push(ir(pagina - 1, "Anterior"));
    }
    if pagina + 1 < paginas {
        navegar.push(ir(pagina + 1, "Próxima"));
    }
    let mut acoes = Vec::new();
    if comunicado.estado == Estado::Ativo {
        if !pendentes.is_empty() {
            acoes.push(botao(Id::Cobrar(id), "Cobrar", ButtonStyle::Primary));
        }
        acoes.push(botao(Id::Cancelar(id), "Cancelar", ButtonStyle::Danger));
    }
    linhas([navegar, acoes])
}

fn botoes_da_lista(itens: &[Comunicado], pagina: u32, tem_proxima: bool) -> Vec<CreateActionRow> {
    let ver: Vec<CreateButton> = itens
        .iter()
        .map(|c| {
            let rotulo = format!("Quem falta #{}", c.id);
            botao(Id::VerFaltam(c.id), rotulo, ButtonStyle::Secondary)
        })
        .collect();
    let mut navegar = Vec::new();
    if pagina > 0 {
        let id = Id::Lista(pagina - 1);
        navegar.push(botao(id, "Anterior", ButtonStyle::Secondary));
    }
    if tem_proxima {
        let id = Id::Lista(pagina + 1);
        navegar.push(botao(id, "Próxima", ButtonStyle::Secondary));
    }
    linhas([ver, navegar])
}

#[cfg(test)]
mod tests {
    use poise::serenity_prelude::{CreateInteractionResponse, CreateInteractionResponseMessage};
    use serde::Serialize;
    use serde_json::{json, Value};

    use super::*;

    const PERIGOSO: &str = "@everyone @here <@&999> <@888>";

    fn areas() -> Vec<Area> {
        let area = |chave: &str, cargo_id, canal_id| Area {
            chave: chave.into(),
            nome: chave.to_uppercase(),
            cargo_id,
            canal_id,
        };
        vec![area("rh", 10, 100), area("suporte", 20, 200)]
    }

    fn comunicado(destino: Destino, estado: Estado) -> Comunicado {
        Comunicado {
            id: 12,
            servidor_id: 1,
            destino,
            titulo: PERIGOSO.into(),
            texto: PERIGOSO.into(),
            autor_id: 1,
            estado,
            cobrado_em: None,
            lidos: 8,
            total: 12,
        }
    }

    fn para_rh() -> Comunicado {
        comunicado(Destino::Areas(vec!["rh".into()]), Estado::Ativo)
    }

    fn json_de(valor: impl Serialize) -> Value {
        serde_json::to_value(valor).unwrap()
    }

    fn resposta(resposta: CreateReply) -> Value {
        json_de(resposta.to_slash_initial_response(CreateInteractionResponseMessage::new()))
    }

    fn mencoes(json: &Value) -> (Value, Value) {
        let permitidas = &json["allowed_mentions"];
        assert_eq!(permitidas["parse"], json!([]), "{json}");
        let lista = |chave: &str| match permitidas[chave].clone() {
            Value::Null => json!([]),
            lista => lista,
        };
        (lista("roles"), lista("users"))
    }

    fn botoes(json: &Value) -> Vec<String> {
        json["components"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|linha| linha["components"].as_array().unwrap())
            .map(|botao| botao["custom_id"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn menu_tem_todos_e_as_areas() {
        let json = resposta(menu_de_destino(&areas()));
        let menu = &json["components"][0]["components"][0];
        assert_eq!(menu["custom_id"], "comunicado:destino");
        assert_eq!(
            (&menu["min_values"], &menu["max_values"]),
            (&json!(1), &json!(3))
        );
        let valores: Vec<&str> = menu["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["value"].as_str().unwrap())
            .collect();
        assert_eq!(valores, ["*", "rh", "suporte"]);
        assert_eq!(json["flags"], 64, "só para quem chamou");
    }

    #[test]
    fn formulario_leva_o_destino_e_os_limites() {
        let modal = formulario(&Destino::Areas(vec!["rh".into(), "suporte".into()]));
        let json = json_de(CreateInteractionResponse::Modal(modal));
        assert_eq!(json["data"]["custom_id"], "comunicado:form:rh,suporte");
        let campo = |i: usize| json["data"]["components"][i]["components"][0].clone();
        assert_eq!(campo(0)["max_length"], 100);
        assert_eq!(campo(1)["max_length"], 1500);
    }

    #[test]
    fn cartao_menciona_so_os_cargos_do_destino() {
        let json = json_de(cartao(&para_rh(), &areas()));
        assert_eq!(mencoes(&json), (json!(["10"]), json!([])));
        assert!(json["content"].as_str().unwrap().contains("<@&10>"));
        let todos = comunicado(Destino::Todos, Estado::Ativo);
        let json = json_de(cartao(&todos, &areas()));
        assert_eq!(mencoes(&json), (json!(["10", "20"]), json!([])));
    }

    #[test]
    fn texto_com_everyone_nao_notifica() {
        let json = json_de(cartao(&para_rh(), &areas()));
        let conteudo = json["content"].as_str().unwrap();
        assert!(!conteudo.contains("@everyone") && !conteudo.contains("999"));
        assert_eq!(json["embeds"][0]["description"], PERIGOSO);
        assert!(json.to_string().contains("8 de 12 leram"));
        assert_eq!(botoes(&json), ["comunicado:li:12", "comunicado:ver:12"]);
    }

    #[test]
    fn edicao_cobranca_e_listas_nao_mencionam() {
        let c = para_rh();
        let nada = (json!([]), json!([]));
        assert_eq!(mencoes(&json_de(edicao_do_cartao(&c, &areas()))), nada);
        let cobrada = json_de(cobranca(&c, "https://discord.com/channels/1/2/3"));
        assert_eq!(mencoes(&cobrada), nada);
        assert!(cobrada["content"]
            .as_str()
            .unwrap()
            .contains("/channels/1/2/3"));
        assert_eq!(mencoes(&resposta(faltam(&c, &[2], 0))), nada);
        let itens = [c];
        assert_eq!(mencoes(&resposta(lista(&itens, &areas(), 0, false))), nada);
    }

    #[test]
    fn cartao_cancelado_sem_botoes() {
        let c = comunicado(Destino::Todos, Estado::Cancelado);
        let json = json_de(edicao_do_cartao(&c, &areas()));
        assert_eq!(json["components"], json!([]));
        assert!(json.to_string().contains("Cancelado"));
        assert!(botoes(&resposta(faltam(&c, &[2], 0))).is_empty());
    }

    #[test]
    fn faltam_pagina_de_20_cabe_em_2000() {
        let muitos: Vec<i64> = (0..45).map(|i| i64::MAX - i).collect();
        let json = resposta(faltam(&para_rh(), &muitos, 1));
        let texto = json["embeds"][0]["description"].as_str().unwrap();
        assert_eq!(texto.matches("<@").count(), 20);
        assert!(texto.chars().count() <= 2000);
        assert_eq!(
            botoes(&json),
            [
                "comunicado:faltam:12:0",
                "comunicado:faltam:12:2",
                "comunicado:cobrar:12",
                "comunicado:cancelar:12"
            ]
        );
        // Página que deixou de existir mostra a última.
        let fim = resposta(faltam(&para_rh(), &muitos, 9));
        let texto = fim["embeds"][0]["description"].as_str().unwrap();
        assert_eq!(texto.matches("<@").count(), 5);
    }

    #[test]
    fn sem_pendentes_nao_oferece_cobrar() {
        let json = resposta(faltam(&para_rh(), &[], 0));
        assert_eq!(botoes(&json), ["comunicado:cancelar:12"]);
        assert!(json.to_string().contains("Todos já leram"));
    }

    #[test]
    fn lista_tem_quem_falta_por_item_e_paginas() {
        let itens = [para_rh()];
        let json = resposta(lista(&itens, &areas(), 1, true));
        assert_eq!(
            botoes(&json),
            [
                "comunicado:ver:12",
                "comunicado:lista:0",
                "comunicado:lista:2"
            ]
        );
        let vazia = resposta(lista(&[], &areas(), 0, false));
        assert!(vazia["content"].as_str().unwrap().contains("não tem"));
    }

    #[test]
    fn devolver_texto_usa_embed() {
        let json = resposta(devolver_texto("Erro.", PERIGOSO, PERIGOSO));
        assert_eq!(json["content"], "Erro.");
        assert!(json["embeds"][0]["description"]
            .as_str()
            .unwrap()
            .contains(PERIGOSO));
        assert_eq!(mencoes(&json), (json!([]), json!([])));
    }
}
