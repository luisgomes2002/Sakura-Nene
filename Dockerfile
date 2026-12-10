# syntax=docker/dockerfile:1
FROM rust:1.95-slim-bookworm AS build
WORKDIR /app
# Limita a compilação para o computador continuar utilizável.
ARG JOBS=4
ENV CARGO_BUILD_JOBS=$JOBS
COPY Cargo.toml Cargo.lock build.rs ./
COPY migrations migrations
COPY src src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked && cp target/release/sakura-nene /usr/local/bin/sakura-nene

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 sakura \
    && install -d -o sakura /dados
COPY --from=build /usr/local/bin/sakura-nene /usr/local/bin/sakura-nene
USER sakura
# O bot lê config/config.toml e grava o banco a partir da pasta atual.
WORKDIR /dados
CMD ["sakura-nene"]
