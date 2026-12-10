CREATE TABLE reunioes (
    -- AUTOINCREMENT: um número removido nunca é reusado, senão um cartão antigo apontaria para outra reunião.
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    servidor_id   INTEGER NOT NULL,
    destino       TEXT    NOT NULL,
    titulo        TEXT    NOT NULL,
    local         TEXT,
    inicio        INTEGER NOT NULL,
    autor_id      INTEGER NOT NULL,
    estado        TEXT    NOT NULL DEFAULT 'marcada' CHECK (estado IN ('marcada', 'cancelada')),
    criado_em     INTEGER NOT NULL,
    atualizado_em INTEGER NOT NULL
);

CREATE INDEX reunioes_autor ON reunioes (autor_id, estado, inicio);
CREATE INDEX reunioes_inicio ON reunioes (estado, inicio);

CREATE TABLE reuniao_cartoes (
    reuniao_id  INTEGER NOT NULL REFERENCES reunioes (id) ON DELETE CASCADE,
    canal_id    INTEGER NOT NULL,
    mensagem_id INTEGER,
    PRIMARY KEY (reuniao_id, canal_id)
);

CREATE TABLE reuniao_convidados (
    reuniao_id  INTEGER NOT NULL REFERENCES reunioes (id) ON DELETE CASCADE,
    usuario_id  INTEGER NOT NULL,
    canal_id    INTEGER NOT NULL,
    resposta    TEXT CHECK (resposta IN ('vou', 'nao')),
    lembrete_em INTEGER,
    PRIMARY KEY (reuniao_id, usuario_id)
);

CREATE INDEX reuniao_convidados_usuario ON reuniao_convidados (usuario_id);
