# id-explorer container image: the `id` binary with the web UI
# (`--features web`), built from pkgs/id and run as a Cloudflare
# Container behind the id-explorer Worker (see wrangler.jsonc).
#
# Build context is the REPO ROOT (the image needs pkgs/id):
#   docker build -f pkgs/id-explorer/Dockerfile -t id-explorer:v1 .
# CI builds and pushes this image (.github/workflows/id-explorer-deploy.yml);
# per house rule there are no sandbox/laptop builds.
#
# Image shape follows the Lab Ops Hub lesson (2026-10-25): absolute
# entrypoint path, explicit PATH, bash + coreutils present — the shape
# Cloudflare's container platform starts reliably.

# --- Stage 1: web assets (Bun) ---------------------------------------------
# The web build reaches outside web/: it imports pkgs/id/browser,
# reads pkgs/id/contract, and reads crates/id-web templates — so this
# stage mirrors the whole pkgs/id tree, like the Rust stage below.
FROM oven/bun:1.3 AS web
WORKDIR /src
COPY pkgs/id/ ./
WORKDIR /src/web
RUN bun install --frozen-lockfile
# The checkout may carry a stale host-built dist; rebuild from source.
RUN rm -rf dist && bun run build

# --- Stage 2: Rust binary ---------------------------------------------------
FROM rust:bookworm AS build
WORKDIR /src
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake pkg-config perl \
 && rm -rf /var/lib/apt/lists/*
COPY pkgs/id/ ./
# id-platform-html embeds this canonical repo module at compile time.
# From /src/crates/id-platform-html the include_str path reaches /id-explorer.
COPY pkgs/id-explorer/tables/table-enhance.mjs /id-explorer/tables/table-enhance.mjs
COPY --from=web /src/web/dist ./web/dist
# rustup reads pkgs/id/rust-toolchain.toml (channel 1.99.1) automatically.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p id --features web \
 && cp target/release/id /usr/local/bin/id

# --- Stage 3: runtime --------------------------------------------------------
FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates bash coreutils \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /data
COPY --from=build /usr/local/bin/id /usr/local/bin/id
ENV PATH=/usr/local/bin:/usr/bin:/bin \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
EXPOSE 8080
# Own node identity and data dir under /data (never a copy of any
# operator node's data). ID_WEB_TOKEN comes from the container env
# (the Worker passes its ID_WEB_TOKEN secret through, src/index.ts).
# --web-cookie-secure declares the Worker's HTTPS termination in
# front, which the web security layer's Origin check requires
# (pkgs/id WEB.md, security layer #8892).
ENTRYPOINT ["/usr/local/bin/id", "--data-dir", "/data", "serve", "--web", \
  "--bind", "0.0.0.0", "--port", "8080", "--web-cookie-secure", "--no-mdns"]
