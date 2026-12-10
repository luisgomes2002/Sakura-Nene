CREATE TABLE pedidos (
    -- AUTOINCREMENT: um número removido nunca é reusado, senão um cartão antigo apontaria para outro pedido.
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    servidor_id         INTEGER NOT NULL,
    area                TEXT    NOT NULL,
    titulo              TEXT    NOT NULL,
    descricao           TEXT    NOT NULL,
    prazo               TEXT,
    estado              TEXT    NOT NULL DEFAULT 'aberto'
                        CHECK (estado IN ('aberto', 'andamento', 'feito', 'recusado', 'cancelado')),
    solicitante_id      INTEGER NOT NULL,
    responsavel_id      INTEGER,
    motivo_recusa       TEXT,
    canal_id            INTEGER NOT NULL,
    mensagem_id         INTEGER,
    lembrar_em          INTEGER,
    lembrete_enviado_em INTEGER,
    criado_em           INTEGER NOT NULL,
    atualizado_em       INTEGER NOT NULL
);

CREATE INDEX pedidos_solicitante ON pedidos (solicitante_id, estado);
CREATE INDEX pedidos_responsavel ON pedidos (responsavel_id, estado);
CREATE INDEX pedidos_lembrete ON pedidos (lembrar_em) WHERE lembrete_enviado_em IS NULL;
