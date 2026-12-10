CREATE TABLE comunicados (
    -- AUTOINCREMENT: um número removido nunca é reusado, senão um cartão antigo apontaria para outro comunicado.
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    servidor_id   INTEGER NOT NULL,
    destino       TEXT    NOT NULL,
    titulo        TEXT    NOT NULL,
    texto         TEXT    NOT NULL,
    autor_id      INTEGER NOT NULL,
    estado        TEXT    NOT NULL DEFAULT 'ativo' CHECK (estado IN ('ativo', 'cancelado')),
    cobrado_em    INTEGER,
    criado_em     INTEGER NOT NULL,
    atualizado_em INTEGER NOT NULL
);

CREATE INDEX comunicados_autor ON comunicados (autor_id, criado_em);

CREATE TABLE comunicado_cartoes (
    comunicado_id INTEGER NOT NULL REFERENCES comunicados (id) ON DELETE CASCADE,
    canal_id      INTEGER NOT NULL,
    mensagem_id   INTEGER,
    PRIMARY KEY (comunicado_id, canal_id)
);

CREATE TABLE comunicado_destinatarios (
    comunicado_id INTEGER NOT NULL REFERENCES comunicados (id) ON DELETE CASCADE,
    usuario_id    INTEGER NOT NULL,
    canal_id      INTEGER NOT NULL,
    lido_em       INTEGER,
    PRIMARY KEY (comunicado_id, usuario_id)
);
