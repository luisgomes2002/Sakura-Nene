# /announcement Implementation Plan

Status: approved by Luis on 2026-12-10
Spec: docs/specs/2026-12-10-announcement.md
Branch: feature/announcement

**Goal:** entregar `/announcement new`, `/announcement list` e os botões Li, Quem falta, Cobrar e Cancelar da spec.

**Architecture:** as regras ficam em `src/comunicado/`, sem conhecer o Discord, e falam com ele pela trait `MensageiroDeComunicado`. O mesmo banco do `/request` ganha três tabelas; `src/discord/` ganha um módulo `comunicado/` com ids, mensagens, comandos e eventos.

## Global Constraints

- Título até 100 caracteres, texto até 1500 (em caracteres), ambos obrigatórios.
- 5 comunicados por pessoa nas últimas 24 h, contando os cancelados. Cobrança a cada 24 h por comunicado.
- `/announcement list` mostra 5 por página; **Quem falta**, 20 pessoas por página. Páginas contam a partir de 0.
- Texto digitado vai em embeds. Menções permitidas: só os cargos das áreas de destino, e só ao publicar o cartão.
- Botões, menu e formulário são tratados no `event_handler` global, sem coletores em memória. `custom_id` começa com `comunicado:` e tem até 100 caracteres.
- Interação de outro servidor é recusada.
- Cartão para **Todos** menciona os cargos de todas as áreas configuradas (builder's call).
- Falha ao ler os membros em **Cobrar** devolve `ErroAcao::Membros`: nada é enviado e a cobrança de 24 h não é gasta (builder's call). Em **Quem falta**, mostra a lista gravada.
- Um cartão repetido (queda durante a publicação) é redesenhado quando clicado, como `redesenhar_repetido` no `/request`.
- Logs levam números e ids, nunca textos digitados.
- Os membros são lidos pela API (`GuildId::members`, páginas de 1000). O gateway continua em `non_privileged()`; o **Server Members Intent** é ligado só no Developer Portal. Sem ele, o bot conecta e apenas o envio falha, com mensagem de erro (builder's call; corrige a frase da spec "senão o bot não conecta").
- Quem saiu do servidor é retirado dos pendentes quando alguém usa **Quem falta** ou **Cobrar**, e só se a leitura de membros veio completa e não vazia (builder's call). Quem já leu continua contado.
- O destino vai no `custom_id` do formulário (`*` para todos, senão as chaves separadas por vírgula). Por isso a configuração aceita no máximo 24 áreas, e as chaves somadas com vírgulas até 84 caracteres (builder's call).
- `config.toml` ganha `canal_avisos_id` obrigatório: sem ele o bot não sobe, e o erro diz qual campo falta.
- No passo 2 de cada task, a assinatura existe com `todo!()`: o teste falha em `not yet implemented`.

## Consistency

O banco é a fonte da verdade; nada do Discord roda dentro de transação.

| Escrita dupla | Comportamento | Testado em |
| --- | --- | --- |
| Criar: banco e cartões | falha apaga os cartões publicados e o comunicado; queda no meio é reparada ao iniciar | Task 4 |
| Li: banco e cartões | falha na edição mantém a leitura | Task 4 |
| Cancelar: banco e cartões | clique posterior informa o cancelamento e atualiza o cartão | Task 4 |
| Cobrar: marca e mensagens diretas | marca antes de enviar; falha de uma pessoa não para as outras | Task 4 |

## Review Focus

1. Dois **Cobrar** ao mesmo tempo: só um envia. Tested in Task 3.
2. O segundo de três cartões falha ao publicar: nenhum cartão nem comunicado sobra. Tested in Task 4.
3. Leitura de membros falha: nada é publicado e ninguém é retirado dos pendentes. Tested in Task 4.
4. Título ou texto com `@everyone` ou `<@&id>`: ninguém é notificado. Tested in Task 5.
5. **Quem falta**, **Cobrar** ou **Cancelar** por quem não pode: nada muda e a lista não é mostrada. Tested in Task 4.

### Task 1: configuração e regras

**Files:** Create `src/comunicado/mod.rs`, `src/comunicado/dominio.rs`, `src/comunicado/entrada.rs`. Modify `src/lib.rs`, `src/config.rs`, `config.example.toml`, `tests/eventos.rs` (config de teste).

**Interfaces:** Consumes `Area`, `e_da_equipe`. Produces
```rust
// config.rs
pub struct Config { /* ... */ pub canal_avisos_id: i64 }

// dominio.rs
pub const LIMITE_DIARIO: i64 = 5;
pub const INTERVALO_DE_COBRANCA: i64 = 24 * 60 * 60; // segundos
pub enum Destino { Todos, Areas(Vec<String>) }
impl Destino {
    pub fn de_escolha(valores: &[String], areas: &[Area]) -> Option<Destino>; // "*" vence; vazio ou chave desconhecida = None
    pub fn codigo(&self) -> String;                    // "*" ou "rh,suporte"
    pub fn de_codigo(codigo: &str) -> Destino;
}
pub struct Membro { pub id: i64, pub bot: bool, pub cargos: Vec<i64> }
pub struct Destinatario { pub usuario_id: i64, pub canal_id: i64 } // canal do cartão que a pessoa enxerga
pub fn destinatarios(destino: &Destino, membros: &[Membro], areas: &[Area], canal_avisos_id: i64, autor_id: i64) -> Vec<Destinatario>;
pub fn canais(destino: &Destino, areas: &[Area], canal_avisos_id: i64) -> Vec<i64>; // sem repetir
pub enum Estado { Ativo, Cancelado }
pub struct Comunicado { pub id: i64, pub servidor_id: i64, pub destino: Destino, pub titulo: String,
    pub texto: String, pub autor_id: i64, pub estado: Estado, pub cobrado_em: Option<DateTime<Utc>>,
    pub lidos: i64, pub total: i64 }
pub struct Ator { pub id: i64, pub admin: bool }
pub enum Negado { SoAutorOuAdmin, Cancelado, NaoEDestinatario, CobrarDepois(DateTime<Utc>) }
impl Comunicado {
    pub fn pode_gerir(&self, ator: &Ator) -> Result<(), Negado>;      // Quem falta, mesmo cancelado
    pub fn pode_cancelar(&self, ator: &Ator) -> Result<(), Negado>;
    pub fn pode_cobrar(&self, ator: &Ator, agora: DateTime<Utc>) -> Result<(), Negado>;
    pub fn pode_ler(&self, e_destinatario: bool) -> Result<(), Negado>;
}

// entrada.rs
pub const MAX_TITULO: usize = 100;
pub const MAX_TEXTO: usize = 1500;
pub struct Entrada { pub titulo: String, pub texto: String }
pub enum ErroEntrada { Vazio(&'static str), Longo(&'static str, usize) }
pub fn ler_entrada(titulo: &str, texto: &str) -> Result<Entrada, ErroEntrada>;
```

- [ ] Step 1: testes `recusa_sem_canal_de_avisos`; `recusa_mais_de_24_areas_ou_chaves_longas_demais`; `todos_vence_areas`; `escolha_desconhecida_e_none`; `destino_vai_e_volta_do_codigo`; `todos_e_quem_tem_cargo_de_area_sem_bots_e_sem_autor`; `pessoa_de_duas_areas_conta_uma_vez`; `canal_do_destinatario_e_o_da_area_dele`; `so_autor_ou_admin_gere`; `cancelado_nao_cancela_nem_cobra`; `cobrar_so_depois_de_24h` (23h59 negado, 24h aceito); `nao_destinatario_nao_le`; `limites_100_e_1500_em_caracteres`; `so_espacos_e_vazio`.
- [ ] Step 2: `cargo test -- comunicado config`. Expected: FAIL em `todo!()`
- [ ] Step 3: implementar as funções e a validação da configuração. O teste existente `recusa_zero_areas_ou_mais_de_25` passa a `recusa_zero_areas_ou_mais_de_24`.
- [ ] Step 4: `cargo test`. Expected: PASS
- [ ] Step 5: commit `announcement: add rules and announcement channel config`

### Task 2: migração

**Files:** Create `migrations/0002_comunicados.sql`.

Decisões:
- `comunicados(id INTEGER PRIMARY KEY AUTOINCREMENT, servidor_id, destino, titulo, texto, autor_id, estado CHECK IN ('ativo','cancelado') DEFAULT 'ativo', cobrado_em, criado_em, atualizado_em)`, índice `(autor_id, criado_em)`.
- `comunicado_cartoes(comunicado_id REFERENCES comunicados ON DELETE CASCADE, canal_id, mensagem_id NULL, PRIMARY KEY (comunicado_id, canal_id))`.
- `comunicado_destinatarios(comunicado_id REFERENCES comunicados ON DELETE CASCADE, usuario_id, canal_id, lido_em NULL, PRIMARY KEY (comunicado_id, usuario_id))`.
- Horários em segundos UTC. Só acrescenta tabelas: o banco existente não muda.

- [ ] Step 1: escrever a migração (LF).
- [ ] Step 2: teste `migracao_cria_as_tabelas_de_comunicado` em `tests/repo.rs`, que consulta as três tabelas num banco novo (`sqlite_master`, por uma conexão `sqlx` própria).
- [ ] Step 3: `cargo test --test repo`. Expected: PASS (o `build.rs` existente já recompila quando `migrations/` muda)
- [ ] Step 4: commit `announcement: add tables`

### Task 3: banco

**Files:** Create `src/comunicado/repo.rs`, `tests/comunicado_repo.rs`. Modify `src/pedido/repo.rs` (expor `pub(crate) fn pool(&self)`).

**Interfaces:** Consumes Tasks 1 e 2. Produces
```rust
pub struct Novo { pub servidor_id: i64, pub destino: Destino, pub autor_id: i64, pub entrada: Entrada,
    pub canais: Vec<i64>, pub destinatarios: Vec<Destinatario>, pub criado_em: DateTime<Utc> }
pub struct Cartao { pub canal_id: i64, pub mensagem_id: Option<i64> }
#[derive(Clone)] pub struct Comunicados { /* pool do Repo */ }
impl Comunicados {
    pub fn novo(repo: &Repo) -> Comunicados;
    pub async fn inserir(&self, novo: &Novo) -> sqlx::Result<Option<Comunicado>>; // None = limite; uma transação
    pub async fn buscar(&self, id: i64) -> sqlx::Result<Option<Comunicado>>;
    pub async fn cartoes(&self, id: i64) -> sqlx::Result<Vec<Cartao>>;
    pub async fn gravar_cartao(&self, id: i64, canal_id: i64, mensagem_id: i64) -> sqlx::Result<()>;
    pub async fn remover(&self, id: i64) -> sqlx::Result<()>;
    pub async fn e_destinatario(&self, id: i64, usuario_id: i64) -> sqlx::Result<bool>;
    pub async fn marcar_lido(&self, id: i64, usuario_id: i64, agora: DateTime<Utc>) -> sqlx::Result<bool>; // true = primeira vez, só se ativo
    pub async fn pendentes(&self, id: i64) -> sqlx::Result<Vec<Destinatario>>; // ordem por usuario_id
    pub async fn retirar_pendentes(&self, id: i64, usuarios: &[i64]) -> sqlx::Result<()>;
    pub async fn marcar_cobranca(&self, id: i64, agora: DateTime<Utc>) -> sqlx::Result<bool>; // UPDATE condicional às 24 h e a 'ativo'
    pub async fn cancelar(&self, id: i64, agora: DateTime<Utc>) -> sqlx::Result<bool>; // só de 'ativo'
    pub async fn listar(&self, servidor_id: i64, autor_id: i64, pagina: u32) -> sqlx::Result<(Vec<Comunicado>, bool)>; // ativos, id DESC, contagens na mesma consulta
    pub async fn sem_cartao(&self, criados_antes: DateTime<Utc>) -> sqlx::Result<Vec<(Comunicado, i64 /* canal */)>>;
}
```

- [ ] Step 1: testes `insere_com_cartoes_e_destinatarios`; `sexto_em_24h_e_recusado_mesmo_com_cancelados`; `depois_de_24h_libera`; `inserir_em_paralelo_nao_passa_do_limite`; `ler_duas_vezes_conta_uma`; `cancelado_nao_aceita_leitura`; `cobrancas_em_paralelo_uma_vence` (20 tarefas); `remover_apaga_cartoes_e_destinatarios`; `retirar_pendentes_nao_apaga_quem_leu`; `lista_so_meus_ativos_com_contagem_e_paginas_de_5`.
- [ ] Step 2: `cargo test --test comunicado_repo`. Expected: FAIL em `todo!()`
- [ ] Step 3: implementar, sempre com parâmetros ligados e sem consulta dentro de laço (retirar usa uma transação).
- [ ] Step 4: `cargo test --test comunicado_repo`. Expected: PASS
- [ ] Step 5: commit `announcement: store announcements`

### Task 4: casos de uso e reparo

**Files:** Create `src/comunicado/servico.rs`, `tests/comunicado_servico.rs` (com o mensageiro falso).

**Interfaces:** Consumes Tasks 1 e 3, `pedido::servico::Falha`. Produces
```rust
pub trait MensageiroDeComunicado: Send + Sync {
    fn membros(&self) -> impl Future<Output = Result<Vec<Membro>, Falha>> + Send;
    fn publicar(&self, c: &Comunicado, canal_id: i64) -> impl Future<Output = Result<i64, Falha>> + Send;
    fn atualizar(&self, c: &Comunicado, canal_id: i64, mensagem_id: i64) -> impl Future<Output = Result<(), Falha>> + Send;
    fn apagar(&self, canal_id: i64, mensagem_id: i64) -> impl Future<Output = Result<(), Falha>> + Send;
    fn cobrar(&self, c: &Comunicado, usuario_id: i64, canal_id: i64, mensagem_id: i64) -> impl Future<Output = Result<(), Falha>> + Send;
}
pub struct Pedido { pub servidor_id: i64, pub autor_id: i64, pub cargos: Vec<i64>, pub destino: Destino, pub entrada: Entrada, pub agora: DateTime<Utc> }
pub enum ErroEnviar { ForaDaEquipe, SemNinguem, Limite, Membros, Publicacao, Banco(sqlx::Error) }
pub enum ErroAcao { Inexistente, Negado(Negado), Membros, Banco(sqlx::Error) }
pub enum Leitura { Registrada, JaEstava }
pub struct Cobranca { pub avisados: usize, pub bloqueados: Vec<i64> }
pub async fn enviar<M>(repo: &Comunicados, m: &M, areas: &[Area], canal_avisos_id: i64, pedido: Pedido) -> Result<Comunicado, ErroEnviar>;
pub async fn ler<M>(repo: &Comunicados, m: &M, servidor_id: i64, id: i64, usuario_id: i64, agora: DateTime<Utc>) -> Result<Leitura, ErroAcao>;
pub async fn quem_falta<M>(repo: &Comunicados, m: &M, servidor_id: i64, id: i64, ator: Ator) -> Result<(Comunicado, Vec<i64>), ErroAcao>;
pub async fn cobrar<M>(repo: &Comunicados, m: &M, servidor_id: i64, id: i64, ator: Ator, agora: DateTime<Utc>) -> Result<Cobranca, ErroAcao>; // sem pendentes: 0 avisados, sem gastar a cobrança
pub async fn cancelar<M>(repo: &Comunicados, m: &M, servidor_id: i64, id: i64, ator: Ator, agora: DateTime<Utc>) -> Result<Comunicado, ErroAcao>;
pub async fn listar(repo: &Comunicados, areas: &[Area], cargos: &[i64], servidor_id: i64, autor_id: i64, pagina: u32) -> Result<(Vec<Comunicado>, bool), ErroEnviar>;
pub async fn republicar_pendentes<M>(repo: &Comunicados, m: &M, criados_antes: DateTime<Utc>, publicados: &mut HashMap<(i64, i64), i64>) -> sqlx::Result<()>;
```

`SemNinguem` é decidido antes de gravar. Comunicado de outro servidor é `Inexistente`. Em `Negado::Cancelado`, os cartões são atualizados antes de devolver o erro. `quem_falta` com falha de membros devolve a lista gravada, sem retirar ninguém. `republicar_pendentes` nunca remove e lembra em `publicados` o que o banco não gravou, como no `/request`.

- [ ] Step 1: testes `envia_um_cartao_por_area`; `todos_vai_so_para_o_canal_de_avisos`; `fora_da_equipe_nao_publica`; `sem_ninguem_nada_e_gravado`; `falha_de_membros_nao_publica`; `falha_no_segundo_cartao_apaga_o_primeiro_e_o_registro`; `li_atualiza_todos_os_cartoes_uma_vez`; `falha_na_edicao_mantem_a_leitura`; `li_de_fora_nao_grava`; `quem_nao_e_autor_nem_admin_nao_ve_cobra_ou_cancela` (nada muda, nada enviado); `outro_servidor_e_inexistente`; `quem_saiu_e_retirado`; `falha_de_membros_em_quem_falta_nao_retira`; `falha_de_membros_em_cobrar_nao_envia_nem_gasta`; `fora_da_equipe_nao_lista`; `leitura_de_membros_vazia_nao_retira`; `cobrar_envia_so_a_quem_falta_e_conta_bloqueados`; `segunda_cobranca_em_24h_nao_envia`; `cobrar_sem_pendentes_nao_gasta`; `cancelar_atualiza_os_cartoes`; `clique_apos_cancelado_atualiza_o_cartao`; `republica_cartao_que_faltou`.
- [ ] Step 2: `cargo test --test comunicado_servico`. Expected: FAIL em `todo!()`
- [ ] Step 3: implementar.
- [ ] Step 4: `cargo test --test comunicado_servico`. Expected: PASS
- [ ] Step 5: commit `announcement: add use cases`

### Task 5: identificadores e mensagens

**Files:** Create `src/discord/comunicado/mod.rs`, `ids.rs`, `mensagens.rs`. Modify `src/discord/mod.rs`, `src/discord/mensagens.rs` (`sem_mencoes` passa a `pub(super)`).

**Interfaces:** Produces
```rust
pub enum Id { Destino, Form(String), Li(i64), VerFaltam(i64), PaginaFaltam { id: i64, pagina: u32 },
    Cobrar(i64), Cancelar(i64), Lista(u32) }
impl Id { pub fn texto(&self) -> String; pub fn ler(texto: &str) -> Option<Id>; } // "comunicado:li:12"
pub fn menu_de_destino(areas: &[Area]) -> CreateReply;          // "Todos" (valor "*") e as áreas, múltipla escolha
pub fn formulario(destino: &Destino) -> CreateModal;            // "Comunicado (sem dados pessoais)"
pub fn cartao(c: &Comunicado, areas: &[Area]) -> CreateMessage; // menciona os cargos do destino
pub fn edicao_do_cartao(c: &Comunicado, areas: &[Area]) -> EditMessage;
pub fn cobranca(c: &Comunicado, link: &str) -> CreateMessage;
pub fn faltam(c: &Comunicado, pendentes: &[i64], pagina: u32) -> CreateReply;
pub fn lista(itens: &[Comunicado], areas: &[Area], pagina: u32, tem_proxima: bool) -> CreateReply;
pub fn devolver_texto(motivo: &str, titulo: &str, texto: &str) -> CreateReply;
```

Cartão: número, título, texto, "Enviado por", "Para", "N de M leram"; botões **Li** e **Quem falta**; cancelado mostra "Cancelado" e nenhum botão. Em `faltam`, **Cobrar** e **Cancelar** só quando ativo. Na lista, um botão "Quem falta #n" por item.

- [ ] Step 1: testes sobre o JSON: `ids_vao_e_voltam_e_cabem_em_100`; `menu_tem_todos_e_as_areas`; `cartao_menciona_so_os_cargos_do_destino`; `texto_com_everyone_nao_notifica`; `edicao_e_cobranca_nao_mencionam`; `cartao_cancelado_sem_botoes`; `faltam_pagina_de_20_cabe_em_2000`; `devolver_texto_usa_embed`.
- [ ] Step 2: `cargo test discord::comunicado`. Expected: FAIL em `todo!()`
- [ ] Step 3: implementar.
- [ ] Step 4: `cargo test discord`. Expected: PASS
- [ ] Step 5: commit `announcement: build Discord messages`

### Task 6: comandos, cliques e envio

**Files:** Create `src/discord/comunicado/comandos.rs`, `eventos.rs`, `mensageiro.rs`, `textos.rs`. Modify `src/discord/eventos.rs` (encaminhar `comunicado:` e `ComponentInteractionDataKind::StringSelect`), `src/main.rs`, `tests/eventos.rs`.

**Interfaces:** Produces
```rust
pub fn comando_comunicado() -> poise::Command<Dados, Erro>; // "announcement", subcomandos "new" e "list", guild_only
pub async fn tratar_clique(http: &Arc<Http>, dados: &Dados, clique: &ComponentInteraction, id: Id) -> Result<(), Erro>;
pub async fn tratar_formulario(http: &Arc<Http>, dados: &Dados, form: &ModalInteraction, id: Id) -> Result<(), Erro>;
pub fn texto_do_erro_de_envio(erro: &ErroEnviar) -> String;
pub fn texto_do_erro_de_acao(erro: &ErroAcao) -> String;
pub fn texto_da_cobranca(c: &Cobranca) -> String;
```

Decisões: o menu abre o formulário como primeira resposta; os demais cliques e o formulário adiam (`defer`) antes de ir ao Discord. A equipe é conferida no comando, no menu, no envio e na lista. Depois de **Li** ou **Cancelar**, se a mensagem clicada não for o cartão gravado daquele canal, ela é redesenhada. Nome e descrição dos comandos em inglês; o resto em português. A rotina de 60 s também chama `republicar_pendentes` dos comunicados. `main.rs` registra os dois comandos.

- [ ] Step 1: testes `os_comandos_sao_em_ingles`; `cada_negacao_diz_quem_pode`; `limite_informa_5`; `cobrar_depois_mostra_o_horario` (`<t:UNIX:f>`); em `tests/eventos.rs`: `quem_nao_e_da_equipe_nao_abre_o_formulario`; `li_de_outro_servidor_e_recusado`; `li_em_cartao_repetido_redesenha_o_clicado`.
- [ ] Step 2: `cargo test`. Expected: FAIL em `todo!()`
- [ ] Step 3: implementar.
- [ ] Step 4: `cargo test` e `cargo clippy --all-targets -- -D warnings`. Expected: PASS
- [ ] Step 5: commit `announcement: add slash commands and buttons`

### Task 7: fechamento

**Files:** Modify `README.md` (comandos, Server Members Intent, `canal_avisos_id`, permissões no canal de avisos), `AGENTS.md` (estado atual; `/aviso` vira `/announcement`).

- [ ] Step 1: atualizar os documentos.
- [ ] Step 2: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`. Expected: tudo PASS
- [ ] Step 3: commit `docs: how to use announcements`
- [ ] Step 4: revisão (`sakura-review`) e PR (`sakura-pr`) citando a task do Sagyou, com os testes manuais abaixo.

**Testes manuais num servidor de teste (pendentes até um humano rodar):**
1. Ligar o Server Members Intent, preencher `canal_avisos_id` e subir.
2. Enviar para **Todos** e para duas áreas; conferir cartões e menções.
3. Com outra conta: **Li** duas vezes; conferir a contagem em todos os cartões.
4. **Quem falta**, **Cobrar** (duas vezes seguidas) e **Cancelar**. Uma segunda conta no mesmo canal não pode ver a resposta de **Quem falta**.
5. Com conta que não é autora nem administradora: clicar **Quem falta**.
6. Reiniciar o bot e clicar num cartão antigo.
7. Enviar 5 comunicados, conferir `/announcement list` e que o sexto é recusado.
