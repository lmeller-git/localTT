# syntax=docker/dockerfile:1

# Build the headless server and the browser client, then ship only the runtime
# pieces.

ARG RUST_VERSION=1.99
ARG DEBIAN_RELEASE=bookworm

FROM rust:${RUST_VERSION}-${DEBIAN_RELEASE} AS builder

WORKDIR /app

RUN rustup target add wasm32-unknown-unknown \
    && cargo install trunk --locked

COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/root/.cache/trunk \
    --mount=type=cache,target=/app/web/target \
    cd web && trunk build --release

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --locked --release -p localtt-server --bin localtt \
    && strip target/release/localtt \
    && cp target/release/localtt /usr/local/bin/localtt

# The free rules are not in the repository; this downloads and converts them.
RUN localtt packs build srd2014 --data /tmp/content --out /usr/local/share/localtt/reference

FROM debian:${DEBIAN_RELEASE}-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /data \
        --shell /usr/sbin/nologin localtt

COPY --from=builder /usr/local/bin/localtt /usr/local/bin/localtt

# The server looks for the rules in ../share/localtt/reference
# next to its own directory.
COPY --from=builder /usr/local/share/localtt/reference /usr/local/share/localtt/reference

COPY --from=builder /app/web/dist /usr/local/share/localtt/web
COPY docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh

RUN chmod 0755 /usr/local/bin/docker-entrypoint.sh

VOLUME ["/data"]
EXPOSE 8787
USER localtt

ENV LOCALTT_DATA_DIR=/data \
    LOCALTT_WEB_DIR=/usr/local/share/localtt/web \
    LOCALTT_BIND=0.0.0.0:8787

ENTRYPOINT ["/usr/local/bin/docker-entrypoint.sh"]
