use chrono::NaiveDate;
use poise::serenity_prelude::CreateInteractionResponseMessage;
use poise::CreateReply;
use serde::Serialize;
use serde_json::{json, Value};

use super::ids::Id;
use super::mensagens::*;
use crate::config::Area;
use crate::pedido::dominio::{Aviso, Estado, Pedido};
use crate::pedido::entrada::ErroEntrada;
use crate::pedido::servico::Alvo;

const PERIGOSO: &str = "@everyone @here <@&999> <@888>";

fn pedido(estado: Estado) -> Pedido {
    Pedido {
        id: 12,
        servidor_id: 100,
        area: "rh".into(),
        titulo: PERIGOSO.into(),
        descricao: PERIGOSO.into(),
        prazo: NaiveDate::from_ymd_opt(2026, 12, 20),
        estado,
        solicitante_id: 1,
        responsavel_id: (estado == Estado::EmAndamento).then_some(2),
        motivo_recusa: (estado == Estado::Recusado).then(|| PERIGOSO.into()),
        canal_id: 200,
        mensagem_id: Some(300),
    }
}

fn area() -> Area {
    Area {
        chave: "rh".into(),
        nome: "RH".into(),
        cargo_id: 10,
        canal_id: 200,
    }
}

fn json_de(valor: impl Serialize) -> Value {
    serde_json::to_value(valor).unwrap()
}

fn json_da_resposta(resposta: CreateReply) -> Value {
    json_de(resposta.to_slash_initial_response(CreateInteractionResponseMessage::new()))
}

fn lista_de(json: &Value, chave: &str) -> Vec<String> {
    json["allowed_mentions"][chave]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

/// (cargos, pessoas) que a mensagem pode notificar.
fn mencoes(json: &Value) -> (Vec<String>, Vec<String>) {
    assert_eq!(json["allowed_mentions"]["parse"], json!([]), "{json}");
    (lista_de(json, "roles"), lista_de(json, "users"))
}

fn conteudo(json: &Value) -> &str {
    json["content"].as_str().unwrap_or("")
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

fn ninguem() -> (Vec<String>, Vec<String>) {
    (vec![], vec![])
}

#[test]
fn ids_vao_e_voltam_e_cabem_em_100() {
    let maximo = i64::MAX;
    let ids = [
        Id::Peguei(maximo),
        Id::Recusar(maximo),
        Id::Feito(maximo),
        Id::Soltar(maximo),
        Id::Cancelar(maximo),
        Id::CancelarNaLista {
            id: maximo,
            pagina: u32::MAX,
        },
        Id::Pagina(u32::MAX),
        Id::FormNovo("a".repeat(30)),
        Id::FormRecusar(maximo),
    ];
    for id in ids {
        assert!(id.texto().len() <= 100, "{id:?}");
        assert_eq!(Id::ler(&id.texto()), Some(id));
    }
    assert_eq!(Id::Peguei(12).texto(), "pedido:peguei:12");
}

#[test]
fn id_desconhecido_e_none() {
    for texto in [
        "",
        "pedido",
        "test-button",
        "pedido:apagar:1",
        "pedido:peguei:x",
        "pedido:peguei:1:2",
        "aviso:peguei:1",
        "pedido:cancelar-lista:1",
    ] {
        assert_eq!(Id::ler(texto), None, "{texto}");
    }
}

#[test]
fn cartao_menciona_so_o_cargo_da_area() {
    let json = json_de(cartao(&pedido(Estado::Aberto), "RH", Some(10)));
    assert_eq!(mencoes(&json), (vec!["10".into()], vec![]));
    assert!(conteudo(&json).contains("<@&10>"));

    let sem_cargo = json_de(cartao(&pedido(Estado::Aberto), "rh", None));
    assert_eq!(mencoes(&sem_cargo), ninguem());
    assert!(!conteudo(&sem_cargo).contains("<@"));
}

#[test]
fn texto_com_everyone_nao_entra_no_conteudo_nem_nas_mencoes() {
    let p = pedido(Estado::Recusado);
    let mensagens = [
        json_de(cartao(&p, "RH", Some(10))),
        json_de(edicao_do_cartao(&p, "RH")),
        json_de(mensagem_direta(Aviso::Recusado, &p)),
        json_de(lembrete_direto(&p)),
        json_de(lembrete_no_canal(&p, Alvo::Cargo, Some(10))),
        json_da_resposta(lista(std::slice::from_ref(&p), &[area()], 1, 0, false)),
    ];
    for json in mensagens {
        assert!(!conteudo(&json).contains("@everyone"), "{json}");
        assert!(!conteudo(&json).contains("999"), "{json}");
        let (cargos, pessoas) = mencoes(&json);
        assert!(!cargos.contains(&"999".to_owned()), "{json}");
        assert!(!pessoas.contains(&"888".to_owned()), "{json}");
    }
}

#[test]
fn botoes_por_estado() {
    let casos = [
        (
            Estado::Aberto,
            vec!["pedido:peguei:12", "pedido:recusar:12"],
        ),
        (
            Estado::EmAndamento,
            vec!["pedido:feito:12", "pedido:soltar:12"],
        ),
        (Estado::Feito, vec![]),
        (Estado::Recusado, vec![]),
        (Estado::Cancelado, vec![]),
    ];
    for (estado, esperado) in casos {
        let json = json_de(edicao_do_cartao(&pedido(estado), "RH"));
        assert_eq!(botoes(&json), esperado, "{estado:?}");
        // A lista vazia precisa ir no JSON para os botões antigos sumirem.
        assert!(json["components"].is_array(), "{estado:?}");
    }
}

#[test]
fn lista_so_cancela_o_que_e_meu() {
    let meu = pedido(Estado::Aberto);
    let mut de_outro = pedido(Estado::EmAndamento);
    de_outro.id = 13;
    de_outro.solicitante_id = 2;
    de_outro.responsavel_id = Some(1);
    let json = json_da_resposta(lista(&[meu, de_outro], &[area()], 1, 1, true));
    assert_eq!(
        botoes(&json),
        [
            "pedido:cancelar-lista:12:1",
            "pedido:pagina:0",
            "pedido:pagina:2"
        ]
    );
    assert_eq!(json["flags"], json!(64), "visível só para quem chamou");

    let vazia = json_da_resposta(lista(&[], &[area()], 1, 0, false));
    assert!(conteudo(&vazia).contains("não tem pedidos"));
    assert!(botoes(&vazia).is_empty());
}

#[test]
fn confirmacao_tem_cancelar() {
    let json = json_de(mensagem_direta(Aviso::Confirmacao, &pedido(Estado::Aberto)));
    assert_eq!(botoes(&json), ["pedido:cancelar:12"]);
    let outro = json_de(mensagem_direta(Aviso::Pego, &pedido(Estado::EmAndamento)));
    assert!(botoes(&outro).is_empty());
}

#[test]
fn lembrete_no_canal_menciona_so_o_alvo() {
    let p = pedido(Estado::Aberto);
    let cargo = json_de(lembrete_no_canal(&p, Alvo::Cargo, Some(10)));
    assert_eq!(mencoes(&cargo), (vec!["10".into()], vec![]));
    assert!(conteudo(&cargo).contains("20/12/2026"));
    let pessoa = json_de(lembrete_no_canal(&p, Alvo::Pessoa(2), Some(10)));
    assert_eq!(mencoes(&pessoa), (vec![], vec!["2".into()]));
    let removida = json_de(lembrete_no_canal(&p, Alvo::Cargo, None));
    assert_eq!(mencoes(&removida), ninguem());
}

#[test]
fn erro_de_entrada_devolve_o_texto_em_embed_sem_mencoes() {
    let descricao = "d".repeat(1000);
    let json = json_da_resposta(erro_de_entrada(
        &ErroEntrada::PrazoInvalido,
        PERIGOSO,
        &descricao,
        "31/02/2027",
    ));
    assert!(conteudo(&json).contains("DD/MM/AAAA"));
    assert!(conteudo(&json).chars().count() <= 2000);
    assert!(!conteudo(&json).contains("@everyone"));
    let digitado = json["embeds"][0]["description"].as_str().unwrap();
    assert!(digitado.contains(PERIGOSO) && digitado.contains(&descricao));
    assert!(
        digitado.contains("31/02/2027"),
        "o prazo digitado também volta"
    );
    assert_eq!(mencoes(&json), ninguem());
    assert_eq!(json["flags"], json!(64));
}

#[test]
fn formularios_limitam_o_tamanho_e_avisam_sobre_dados_pessoais() {
    let novo = json_de(formulario_novo(&area()));
    assert_eq!(novo["custom_id"], "pedido:form-novo:rh");
    assert!(novo["title"]
        .as_str()
        .unwrap()
        .contains("sem dados pessoais"));
    assert!(novo["title"].as_str().unwrap().chars().count() <= 45);
    let campos: Vec<&Value> = novo["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|linha| &linha["components"][0])
        .collect();
    let limites: Vec<_> = campos
        .iter()
        .map(|c| c["max_length"].as_u64().unwrap())
        .collect();
    assert_eq!(limites, [100, 1000, 10]);
    assert!(campos[1]["placeholder"]
        .as_str()
        .unwrap()
        .contains("dados pessoais"));
    assert_eq!(campos[2]["required"], json!(false));

    let recusar = json_de(formulario_recusar(12));
    assert_eq!(recusar["custom_id"], "pedido:form-recusar:12");
    assert_eq!(recusar["components"][0]["components"][0]["max_length"], 300);
}
