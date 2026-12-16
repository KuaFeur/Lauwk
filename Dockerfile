# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS wasm-builder
WORKDIR /build
COPY crypto-prototype ./crypto-prototype
RUN rustup target add wasm32-unknown-unknown \
    && cargo install wasm-pack --locked \
    && mkdir -p web/crypto-pkg \
    && cd crypto-prototype \
    && wasm-pack build --target web --out-dir ../web/crypto-pkg --out-name lauwk_crypto_prototype --release

FROM rust:1-bookworm AS app-builder
WORKDIR /build
COPY Cargo.toml ./
COPY migrations ./migrations
COPY src ./src
COPY web ./web
COPY --from=wasm-builder /build/web/crypto-pkg ./web/crypto-pkg
COPY assets ./assets
RUN cargo build --release

FROM debian:bookworm-slim AS redis-builder
ARG REDIS_VERSION=8.12.2
ARG REDIS_SHA256=29541480b7c953f555e18f0405fa3444a4df60e0140fcbfb7064d151b528d29a
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl build-essential libssl-dev pkg-config \
    && curl -fsSL -o /tmp/redis.tar.gz "https://github.com/redis/redis/releases/download/${REDIS_VERSION}/redis-full-${REDIS_VERSION}.tar.gz" \
    && echo "${REDIS_SHA256}  /tmp/redis.tar.gz" | sha256sum -c - \
    && mkdir -p /usr/src/redis \
    && tar -xzf /tmp/redis.tar.gz --strip-components=1 -C /usr/src/redis \
    && make -C /usr/src/redis/src -j"$(nproc)" BUILD_TLS=yes MALLOC=libc redis-server redis-cli \
    && install -d /out/bin \
    && install -m 0755 /usr/src/redis/src/redis-server /usr/src/redis/src/redis-cli /out/bin/ \
    && rm -rf /var/lib/apt/lists/* /tmp/redis.tar.gz /usr/src/redis

FROM debian:bookworm-slim AS runtime
ARG POSTGRES_MAJOR=19
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl gnupg gosu passwd postgresql-common coturn \
    && printf '%s\n' 'create_main_cluster = false' > /etc/postgresql-common/createcluster.conf \
    && install -d /usr/share/keyrings \
    && curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc | gpg --dearmor -o /usr/share/keyrings/postgresql.gpg \
    && echo "deb [signed-by=/usr/share/keyrings/postgresql.gpg] https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" > /etc/apt/sources.list.d/pgdg.list \
    && apt-get update \
    && apt-get install -y --no-install-recommends "postgresql-${POSTGRES_MAJOR}" "postgresql-client-${POSTGRES_MAJOR}" libssl3 \
    && useradd --create-home --home-dir /home/container --shell /bin/bash container \
    && rm -rf /var/lib/apt/lists/*

COPY --from=app-builder /build/target/release/lauwk /usr/local/bin/lauwk
COPY --from=redis-builder /out/bin/redis-server /usr/local/bin/redis-server
COPY --from=redis-builder /out/bin/redis-cli /usr/local/bin/redis-cli
COPY scripts/entrypoint.sh /usr/local/bin/entrypoint.sh
COPY scripts/healthcheck.sh /usr/local/bin/healthcheck.sh
RUN chmod 0755 /usr/local/bin/entrypoint.sh /usr/local/bin/healthcheck.sh \
    && mkdir -p /home/container/.lauwk \
    && chown -R container:container /home/container \
    && chmod 0755 /home/container

ENV PORT=6410 \
    POSTGRES_USER=lauwk \
    POSTGRES_DB=lauwk \
    POSTGRES_PORT=5432 \
    REDIS_PORT=6379 \
    DATA_DIR=/home/container/.lauwk \
    RUST_LOG=lauwk=info,tower_http=info
ENV USER=container HOME=/home/container
USER container
WORKDIR /home/container
EXPOSE 6410 3478/udp 3478/tcp 49160-49200/udp
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --retries=3 CMD ["/usr/local/bin/healthcheck.sh"]
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
