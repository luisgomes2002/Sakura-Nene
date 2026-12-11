# Sakura Nene

Bot de Discord em Rust para a comunicação da equipe do Murasaki Languages, entre técnicos, RH, conteúdo e demais áreas. Este arquivo é a fonte das regras para qualquer pessoa ou agente. Se uma regra mudar, altere aqui.

## Estado atual

`/request` (antes `/pedido`), `/announcement` (antes `/aviso`) e `/meeting` (reuniões) estão implementados (specs e planos em `docs/`).

## Escopo da primeira versão

- `/request`: uma área pede algo a outra, com responsável e botões "peguei" e "feito".
- `/announcement`: comunicado com botão "li", para saber quem ainda não viu.
- `/meeting`: reuniões com confirmação de presença e lembrete.

Fora do escopo por enquanto: GitHub, daily, ausências, onboarding e feedback anônimo.

## O que não passa pelo bot

Dados pessoais, senhas e acessos são passados por outros meios. O bot serve para pedidos, avisos, conversas e lembretes, para reduzir o uso de WhatsApp e e-mail.

## Stack

- Rust, `poise` (sobre `serenity`) e `tokio`.
- SQLite para os dados, com `sqlx`. Migrações em `migrations/`, nunca editadas depois de mescladas e sempre com quebra de linha LF (`.gitattributes`).
- O bot roda em Docker (`compose.yaml`). O banco fica num volume nomeado; segredos nunca entram na imagem (`.dockerignore` libera só o necessário).
- Segredos em `.env` (`BOT_TOKEN`), nunca no Git, em logs ou em respostas.

## Arquitetura

- **Nomes no código sempre em inglês:** variáveis, funções, tipos, módulos e testes. Mensagens e botões que a pessoa vê continuam em português.
- **Regra de negócio separada do Discord.** Estados de um pedido, quem pode fazer o quê e quando lembrar são funções e tipos testáveis sem token nem rede.
- Os comandos e botões só leem a interação, chamam a regra e respondem.
- O acesso ao banco fica atrás de um módulo próprio.
- `src/request/`, `src/announcement/` e `src/meeting/` (regras, banco e casos de uso) não conhecem o Discord e falam com ele pelas traits `Messenger`, `AnnouncementMessenger` e `MeetingMessenger`; o destino e os destinatários comuns ficam em `src/audience.rs`; `src/discord/` traduz interações e monta mensagens.

## Checks (todos rodam no PC)

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

- **A prova é rodar no PC.** Antes do merge, os três rodam nesta máquina sobre o commit final, e o PR traz o resultado (quantos passaram e quantos falharam). Vermelho aqui, ou check que não pôde rodar sem dizer qual e por quê, não é mesclado.
- O GitHub Actions (`.github/workflows/ci.yml`) roda os mesmos três em cada PR e em cada push na `develop` e na `main`, com a versão do Rust lida do `Dockerfile`, mas os minutos podem acabar: o CI é um sinal a mais, nunca substitui rodar no PC. CI vermelho com o PC verde se investiga antes do merge, não se ignora.
- Testes de qualquer tipo rodam localmente. Se precisarem de um serviço, use um container descartável, nunca um banco real.
- O que só dá para verificar num servidor Discord de verdade vira **teste manual pendente**, listado no PR para um humano rodar antes do merge.

- Mudou o `Dockerfile` ou apareceu alerta de vulnerabilidade: `docker scout quickview` na imagem. A imagem final não deve ter nenhuma crítica nem alta.
- **Todo problema achado vira uma barreira.** Bug, achado de review ou teste instável: deixe um teste ou checagem que o pegaria de novo, ou diga por que não dá. Teste que falha e passa sozinho não se resolve rodando de novo: ache a causa.
- Todo arquivo de texto é UTF-8 sem BOM.

## Versão (SemVer)

A versão `MAJOR.MINOR.PATCH` fica no `Cargo.toml` (e no `Cargo.lock`).

- **PATCH** para correção; **MINOR** para feature ou mudança visível compatível; **MAJOR** para quebra (dados sem migração). Antes da 1.0.0, quebra também sobe só o MINOR.
- PRs para a `develop` **não** mexem na versão. Ela sobe uma vez por release, num PR `chore/release-<versão>` para a `develop`, antes do PR `develop → main`. O hotfix sobe o PATCH no próprio PR.
- O PR de release diz de qual versão para qual e por quê, e se a atualização exige ação de quem roda o bot (configuração ou intent novos). A tag `vX.Y.Z` é criada por um humano, depois do merge na `main`.

## Git

- Duas branches longas: **`develop`** (a padrão do repositório, onde entra o dia a dia) e **`main`** (o que foi lançado). Nunca commitar direto em nenhuma das duas, nunca force-push.
- Uma branch por tarefa, saída de `origin/develop`, com PR para a `develop`: `feature/<slug>`, `fix/<slug>` ou `chore/<slug>`.
- **Hotfix** (`hotfix/<slug>`): só para bug urgente que não pode esperar o que já está na `develop`. Sai de `origin/main`, PR para a `main`, com teste de regressão e o PATCH. Depois do merge, a `main` volta para a `develop` num PR.
- **Release:** PR `develop → main`, mesclado com **Create a merge commit**, nunca squash nem rebase (senão as duas branches divergem a cada release).
- Agentes commitam e fazem push só na própria branch e só quando pedido. **Quem faz o merge é um humano.**
- Commits curtos no imperativo, com escopo quando ajudar (`pedido: add claim button`).
- O progresso de um build fica em `.sakura/work/<slug>/` (fora do Git).

## Tarefas e tempo (Sagyou)

Projeto **Sakura NE NE** no Sagyou. Antes de começar qualquer trabalho (spec, plano, build, fix, chore):

1. Ache a task ou crie uma.
2. Ligue o cronômetro dela.
3. Ao terminar, pare o cronômetro. A task é concluída quando o trabalho está entregue; o que depende de um humano vira outra task.

Tempo que passou sem cronômetro é somado por estimativa, dizendo que é estimativa. O PR cita a task.

## Fluxo de trabalho

| Etapa | Saída | Portão | Skill |
| --- | --- | --- | --- |
| 1. Spec | `docs/specs/YYYY-MM-DD-<slug>.md` | um humano aprova | `sakura-spec` |
| 2. Plano | `docs/plans/YYYY-MM-DD-<slug>.md` | um humano aprova | `sakura-plan` |
| 3. Build | commits em `feature/<slug>` | teste falhando primeiro | `sakura-build` |
| 4. Review | achados corrigidos ou registrados | nada Critical/Important aberto | `sakura-review` |
| 5. PR | PR para `develop` | um humano faz o merge | `sakura-pr` |
| 6. Release | PR `develop → main` e a tag `vX.Y.Z` | um humano faz o merge e cria a tag | nenhuma (agente nunca) |

- Bug: `sakura-fix`, depois etapas 4 e 5.
- How-to: `sakura-data` (banco) e `sakura-discord` (comandos, botões, permissões, lembretes).

## Agentes

| Agente | Função |
| --- | --- |
| `sakura-plan-checker` | Lê spec e plano e devolve o que travaria quem vai implementar. |
| `sakura-implementer` | Implementa uma task de um plano aprovado. |
| `sakura-reviewer` | Revisa a branch inteira. Só leitura. |
| `sakura-security-reviewer` | Ataca permissões, menções, dados pessoais e segredos. Só leitura. |
| `sakura-test-runner` | Roda os checks e devolve só as falhas. |
