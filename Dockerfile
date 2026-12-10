# syntax=docker/dockerfile:1
# Debian 13 nas duas etapas: o programa compilado precisa da mesma versão da biblioteca C.
FROM rust:1.100.1-slim-trixie AS build
WORKDIR /app
# Limita a compilação para o computador continuar utilizável.
ARG JOBS=4
ENV CARGO_BUILD_JOBS=$JOBS
COPY Cargo.toml Cargo.lock build.rs ./
COPY migrations migrations
COPY src src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=sakura-target-trixie,target=/app/target \
    cargo build --release --locked && cp target/release/sakura-nene /usr/local/bin/sakura-nene \
    && mkdir /dados

# Sem terminal nem gerenciador de pacotes: só o necessário para rodar o programa.
FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /usr/local/bin/sakura-nene /usr/local/bin/sakura-nene
# O mesmo número de usuário de antes, para um banco já criado continuar gravável.
COPY --from=build --chown=10001:10001 /dados /dados
USER 10001:10001
# O bot lê config/config.toml e grava o banco a partir da pasta atual.
WORKDIR /dados
ENTRYPOINT []
CMD ["/usr/local/bin/sakura-nene"]
