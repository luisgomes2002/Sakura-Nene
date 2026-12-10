# /announcement

Status: approved by Luis on 2026-12-10
Branch: feature/announcement

## Why

A equipe do Murasaki manda comunicados por WhatsApp e e-mail e não tem como saber quem ainda não viu.

## Goals

- Enviar um comunicado para toda a equipe ou para algumas áreas.
- Cada pessoa confirma a leitura com um botão.
- Quem enviou sabe quem falta e pode cobrar.

## Non-goals

- Reuniões (spec própria).
- Dados pessoais, senhas e acessos.
- Editar um comunicado, anexos, comentários, agendamento e relatórios.
- Lembrete automático.
- Escolher pessoas específicas: o destino é sempre todos ou áreas.

## Decisions (from Luis)

- O comando é em inglês (`/announcement`). Botões e mensagens continuam em português.
- Destino: todos ou algumas áreas.
- Qualquer pessoa da equipe pode enviar.
- Para todos, o comunicado vai para o canal de avisos que já existe. Para áreas, vai para o canal de cada uma.
- Só quem enviou e os administradores veem quem falta ler. O cartão mostra a contagem para todos.
- Não há lembrete automático: um botão **Cobrar** manda mensagem direta a quem falta.

## Builder's calls (agent decided; the human can override)

- Há `/announcement new` e `/announcement list`.
- "Todos" é quem tem o cargo de pelo menos uma área. Bots e quem enviou não contam.
- A lista de destinatários é fixada no envio. Quem ganha o cargo depois não entra; quem sai do servidor deixa de ser contado.
- O cartão menciona os cargos das áreas de destino, nunca `@everyone`.
- Quem enviou ou um administrador pode **Cancelar** um comunicado enviado por engano.
- **Cobrar** só pode ser usado uma vez a cada 24 horas por comunicado.
- Limites: título 100 caracteres, texto 1500, e 5 comunicados por pessoa a cada 24 horas, contando os cancelados.
- O histórico não é apagado automaticamente nesta versão.

## Behavior

Um comunicado está **Ativo** ou **Cancelado**. Cancelado é final.

- **Li** registra a leitura uma única vez. Clicar de novo só informa que já estava registrado. Não há como desmarcar.
- Quem pertence a duas áreas de destino conta uma vez, e o clique em qualquer um dos cartões vale.
- A contagem aparece em todos os cartões como "8 de 12 leram".
- **Cobrar** manda mensagem direta, com o título e o link do cartão, a cada pessoa que falta. A resposta diz quantas receberam e quais estão com mensagem direta bloqueada.
- Cancelar marca os cartões como "Cancelado" e remove os botões.

### Erros que a pessoa vê (só ela)

- Sem cargo de área ao enviar: "Só a equipe pode enviar comunicados."
- **Li** de quem não é destinatário: "Este comunicado não foi enviado para você."
- Ninguém para receber: "Não há ninguém nas áreas escolhidas." Nada é publicado.
- Limite diário atingido: informa o limite.
- **Cobrar** antes de 24 horas: informa quando poderá cobrar de novo.
- **Quem falta** ou **Cancelar** sem permissão: diz quem pode.
- Comunicado já cancelado: informa e atualiza o cartão.
- Falha ao publicar: informa o erro e devolve o texto digitado.

## Commands and buttons

- `/announcement new`: responde, só para quem chamou, com um menu de seleção múltipla ("Todos" e as áreas). Escolher abre um formulário com título e texto, com o aviso "Não coloque senhas ou dados pessoais". Se "Todos" for marcado junto com áreas, vale "Todos".
- O cartão mostra número, título, texto, quem enviou, destino e contagem, com os botões **Li** e **Quem falta**.
- **Quem falta**: resposta visível só para quem clicou, com a lista paginada e os botões **Cobrar** e **Cancelar**.
- `/announcement list`: visível só para quem chamou. Mostra os comunicados ativos que a pessoa enviou, do mais novo para o mais antigo, com a contagem e o acesso a **Quem falta**.

## Access

| Ação | Quem |
| --- | --- |
| `/announcement new`, `/announcement list` | quem tem o cargo de uma área |
| Li | destinatário do comunicado |
| Quem falta, Cobrar, Cancelar | quem enviou ou um administrador |

A permissão é conferida a cada clique.

## Data

- `comunicados`: número, servidor, destino, título, texto, id de quem enviou, estado, última cobrança, criação e atualização.
- `comunicado_cartoes`: comunicado, canal e mensagem de cada cartão.
- `comunicado_destinatarios`: comunicado, id da pessoa e data da leitura.

Dados guardados sobre pessoas: apenas ids do Discord.

`config.toml` ganha `canal_avisos_id`. O `config.example.toml` é atualizado junto.

## Discord requirements

- **Server Members Intent** (privilegiada): precisa ser ligada no Developer Portal. Sem ela o bot conecta, mas não consegue enviar comunicados.
- No canal de avisos e nos canais das áreas: ver canal, enviar mensagens, inserir links e ler histórico.
- Os cargos das áreas precisam ser mencionáveis.
- Toda a equipe precisa enxergar o canal de avisos.
- Textos digitados pelas pessoas nunca mencionam ninguém.

## Consistency

O banco é a fonte da verdade. Mensagens saem depois do commit.

| Escrita dupla | Se falhar no meio |
| --- | --- |
| Criar: banco e cartões | Se algum envio falhar, os cartões já publicados são apagados, o comunicado é removido e a pessoa vê o erro. Se o bot cair, ao voltar ele publica os cartões que faltam. Pode sobrar um cartão repetido, cujos botões continuam corretos. |
| Li: banco e contagem nos cartões | A contagem fica antiga até o próximo clique. |
| Cancelar: banco e cartões | O cartão continua com botões. O próximo clique informa o cancelamento e o atualiza. |
| Cobrar: marca e mensagens diretas | Marca antes de enviar, para dois cliques não cobrarem duas vezes. Uma queda no meio deixa pessoas sem cobrança até poder cobrar de novo. |

## Open questions

Nenhuma.

## Mudanças depois da aprovação

- 2026-12-10, aprovado por Luis com o plano: sem o Server Members Intent o bot conecta, e só o envio de comunicados falha.
