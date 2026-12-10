# Sakura Nene

Bot de Discord da equipe do Murasaki Languages, para pedidos entre áreas, avisos e lembretes.

**Não coloque senhas, acessos ou dados pessoais no bot.** Isso é passado por outros meios.

## O que já funciona

| Comando | O que faz |
| --- | --- |
| `/request new` | Abre um pedido para uma área, com título, descrição e prazo opcional |
| `/request list` | Mostra os pedidos em aberto que você abriu ou pegou |

O pedido aparece no canal da área, com os botões **Peguei** e **Recusar**, depois **Feito** e **Soltar**. Quem pediu recebe as mudanças por mensagem direta e pode **Cancelar**. Com prazo, o bot lembra às 09:00 da véspera (horário de São Paulo).

## Como rodar

O bot roda em Docker. Precisa só do [Docker Desktop](https://www.docker.com/products/docker-desktop/) (ou Docker com Compose).

### 1. Criar o bot no Discord

1. Em <https://discord.com/developers/applications>, **New Application**.
2. Em **Bot**, gere o token em **Reset Token**. Ele é uma senha: não envie a ninguém.
3. Em **Installation** (ou **OAuth2 → URL Generator**), marque os escopos `bot` e `applications.commands` e use o link para convidar o bot ao servidor.

Não é preciso ativar nenhuma *Privileged Gateway Intent*.

### 2. Preparar o servidor

Para cada área (Técnicos, RH, Financeiro, Marketing, Suporte, Conteúdo):

1. Crie um cargo e marque **Permitir que qualquer pessoa @mencione este cargo**.
2. Crie um canal privado visível para esse cargo.
3. Adicione o bot ao canal com: **Ver canal**, **Enviar mensagens**, **Inserir links** e **Ler histórico de mensagens**.

Quem não tiver o cargo de pelo menos uma área não consegue usar `/request`.

### 3. Configurar

Crie o arquivo `.env`:

```
BOT_TOKEN=cole-o-token-aqui
```

Copie `config.example.toml` para `config/config.toml` e troque os números pelos ids do seu servidor, cargos e canais. Para copiar ids, ative **Configurações → Avançado → Modo de desenvolvedor**.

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

Os testes não precisam de Discord nem de token. As regras do projeto estão no [AGENTS.md](AGENTS.md); a especificação do `/request`, em [docs/specs](docs/specs).
