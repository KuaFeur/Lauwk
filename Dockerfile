# syntax=docker/dockerfile:1
FROM rust:1-bookworm AS builder
WORKDIR /build
COPY Cargo.toml ./
COPY src ./src
COPY web ./web
COPY assets/lauwk-logo.svg ./assets/lauwk-logo.svg
RUN cargo build --release

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 lauwk \
    && useradd --system --uid 10001 --gid lauwk --no-create-home --shell /usr/sbin/nologin lauwk
COPY --from=builder /build/target/release/lauwk /usr/local/bin/lauwk
ENV PORT=1984
EXPOSE 1984
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/lauwk"]
