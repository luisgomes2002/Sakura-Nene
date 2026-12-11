# Sakura Nene

Bot de Discord da equipe do Murasaki Languages, para pedidos entre áreas, comunicados, reuniões e lembretes.

**Não coloque senhas, acessos ou dados pessoais no bot.** Isso é passado por outros meios.

## O que já funciona

| Comando | O que faz |
| --- | --- |
| `/request new` | Abre um pedido para uma área, com título, descrição e prazo opcional |
| `/request list` | Mostra os pedidos em aberto que você abriu ou pegou |
| `/announcement new` | Envia um comunicado para todos ou para algumas áreas |
| `/announcement list` | Mostra os comunicados ativos que você enviou |
| `/meeting new` | Marca uma reunião para todos ou para algumas áreas |
| `/meeting list` | Mostra as próximas reuniões em que você é convidado |

O pedido aparece no canal da área, com os botões **Peguei** e **Recusar**, depois **Feito** e **Soltar**. Quem pediu recebe as mudanças por mensagem direta e pode **Cancelar**. Com prazo, o bot lembra às 09:00 da véspera (horário de São Paulo).

O comunicado para todos sai no canal de avisos; para áreas, no canal de cada uma. Cada pessoa clica em **Li**, e o cartão mostra quantas leram. Em **Quem falta**, quem enviou (ou um administrador) vê os nomes, pode **Cobrar** por mensagem direta (uma vez a cada 24 horas) ou **Cancelar**. Cada pessoa envia até 5 comunicados a cada 24 horas.

A reunião tem título, data, hora (de Brasília) e local opcional, e sai nos mesmos canais dos comunicados. Os convidados respondem **Vou** ou **Não vou** até o início, e o cartão mostra quem vai. Uma hora antes, quem confirmou ou não respondeu recebe um lembrete. Quem marcou (ou um administrador) pode **Cancelar**. Cada pessoa tem até 10 reuniões marcadas pela frente e cria no máximo 5 a cada 24 horas, contando as canceladas.

## Como rodar

O bot roda em Docker. Precisa só do [Docker Desktop](https://www.docker.com/products/docker-desktop/) (ou Docker com Compose).

### 1. Criar o bot no Discord

1. Em <https://discord.com/developers/applications>, **New Application**.
2. Em **Bot**, gere o token em **Reset Token**. Ele é uma senha: não envie a ninguém.
3. Em **Installation** (ou **OAuth2 → URL Generator**), marque os escopos `bot` e `applications.commands` e use o link para convidar o bot ao servidor.

Em **Bot → Privileged Gateway Intents**, ligue o **Server Members Intent**. É por ele que o bot sabe quem deve receber um comunicado ou uma reunião. Sem ele o bot conecta, mas o envio falha.

### 2. Preparar o servidor

Para cada área (Técnicos, RH, Financeiro, Marketing, Suporte, Conteúdo):

1. Crie um cargo e marque **Permitir que qualquer pessoa @mencione este cargo**.
2. Crie um canal privado visível para esse cargo.
3. Adicione o bot ao canal com: **Ver canal**, **Enviar mensagens**, **Inserir links** e **Ler histórico de mensagens**.

No canal de avisos, que toda a equipe precisa enxergar, dê ao bot as mesmas quatro permissões.

Quem não tiver o cargo de pelo menos uma área não consegue usar `/request`, `/announcement` nem `/meeting`.

### 3. Configurar

Crie o arquivo `.env`:

```
BOT_TOKEN=cole-o-token-aqui
```

Copie `config.example.toml` para `config/config.toml` e troque os números pelos ids do seu servidor, cargos e canais, incluindo o `canal_avisos_id`. Quem já tinha um `config.toml` precisa acrescentar essa linha antes das `[[areas]]`, senão o bot não sobe. Para copiar ids, ative **Configurações → Avançado → Modo de desenvolvedor**.

`.env`, `config/config.toml` e o banco ficam fora do Git.

### 4. Rodar

Com o `.env` e o `config/config.toml` já criados:

```bash
docker compose up -d --build   # compila e sobe; a primeira vez leva alguns minutos
docker compose logs -f         # acompanhe até aparecer "no ar"
docker compose stop            # parar
```

Os comandos aparecem no servidor assim que o bot mostrar `no ar`. Mudou o `config/config.toml`? `docker compose restart`. Atualizou o código? `docker compose up -d --build`.

O contêiner volta sozinho depois de reiniciar o computador (com o Docker aberto). Se algo estiver errado (token, configuração), ele fica tentando de novo: confira os logs.

Os lembretes e os botões dependem do bot estar ligado. Se ele ficar desligado, ao voltar envia os lembretes cujo prazo ainda não passou.

#### Banco

Fica no volume `sakura-nene_dados` do Docker, não numa pasta do Windows. Para copiar:

```bash
docker compose stop
docker compose cp bot:/dados ./backup
docker compose start
```

Guarde os arquivos `sakura.db*` juntos: as mudanças recentes podem estar no `sakura.db-wal`.

**`docker compose down -v` apaga o banco.** Sem o `-v`, ele é mantido.

## Desenvolver

Para os checks, precisa do [Rust](https://rustup.rs) 1.94 ou mais novo:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

O dia a dia entra na branch `develop`; a `main` é o que foi lançado (regras no [AGENTS.md](AGENTS.md)). Os testes não precisam de Discord nem de token. Antes de cada merge eles rodam no PC, que é o que vale; o GitHub Actions também os roda em cada PR, como sinal a mais. As regras do projeto estão no [AGENTS.md](AGENTS.md); as especificações do `/request`, do `/announcement` e do `/meeting`, em [docs/specs](docs/specs).
