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

# --- Stage 1b: packaged apps + their web WASM bundles ----------------------
# The `id` web surface discovers its apps from a directory on disk
# (`id serve --apps-dir` / ID_APPS_DIR; crates/id-cli
# resolve_default_apps_root): app manifests drive the apps list,
# /v1/apps/{app}/manifest and the native executor behind
# /native/{app} + /embed/{app}, and each app's compiled
# web/<app>-web.wasm is read from the same tree by
# /static/<app>-web.wasm. The first deployment shipped ONLY the
# binary, so the served node discovered zero apps: the apps list
# was empty, every app page 404'd, the native semantic view was
# dead and no WASM bundle existed. This stage builds every packaged
# app's browser bundle with the repo's own builder
# (pkgs/id/examples/roc-web-wasm/build-apps.sh; pinned Roc nightly
# from pkgs/id/nix/roc-version + roc.nix, zig 0.16 per
# pkgs/id/nix-common.nix, binaryen + wasm-tools as in the nix dev
# shell) and the runtime stage ships the whole apps tree.
FROM debian:bookworm-slim AS apps
WORKDIR /src
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl xz-utils gcc libc6-dev binaryen \
 && rm -rf /var/lib/apt/lists/*
# Pinned Roc nightly (pkgs/id/nix/roc.nix records this URL + hash).
RUN curl -fsSL -o /tmp/roc.tar.gz \
      "https://github.com/roc-lang/nightlies/releases/download/nightly-2026-10-04-130536d/roc_nightly-linux_x86_64-2026-10-04-130536d.tar.gz" \
 && echo "893c86d2da0a4c390cbdbd4258ce45d686e5ec15b42eeeb811fd1ac44537714f  /tmp/roc.tar.gz" | sha256sum -c - \
 && mkdir -p /opt/roc && tar -xzf /tmp/roc.tar.gz -C /opt/roc --strip-components=1 \
 && rm /tmp/roc.tar.gz
# Zig 0.16 (builds the roc-web-wasm browser host; nix-common.nix pin).
RUN curl -fsSL -o /tmp/zig.tar.xz \
      "https://ziglang.org/download/0.16.0/zig-x86_64-linux-0.16.0.tar.xz" \
 && mkdir -p /opt/zig && tar -xJf /tmp/zig.tar.xz -C /opt/zig --strip-components=1 \
 && rm /tmp/zig.tar.xz
# wasm-tools (the apps' build.sh strips/validates with it).
RUN curl -fsSL -o /tmp/wasm-tools.tar.gz \
      "https://github.com/bytecodealliance/wasm-tools/releases/download/v1.240.0/wasm-tools-1.240.0-x86_64-linux.tar.gz" \
 && mkdir -p /opt/wasm-tools && tar -xzf /tmp/wasm-tools.tar.gz -C /opt/wasm-tools --strip-components=1 \
 && rm /tmp/wasm-tools.tar.gz
COPY pkgs/id/ ./
# A single broken app must not sink the whole image: build all,
# then require the load-bearing bundles to exist.
RUN export PATH="/opt/roc:/opt/zig:/opt/wasm-tools:$PATH" \
      ROC=/opt/roc/roc ZIG=/opt/zig/zig \
      WASM_TOOLS=/opt/wasm-tools/wasm-tools WASM_OPT=/usr/bin/wasm-opt \
 && (bash examples/roc-web-wasm/build-apps.sh || true) \
 && ls apps/*/web/*-web.wasm | wc -l \
 && test -f apps/default-view/web/default-view-web.wasm \
 && test -f apps/checkers/web/checkers-web.wasm \
 && test -f apps/graph-explorer/web/graph-explorer-web.wasm

# --- Stage 2: Rust binary ---------------------------------------------------
FROM rust:bookworm AS build
WORKDIR /src
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake pkg-config perl \
 && rm -rf /var/lib/apt/lists/*
COPY pkgs/id/ ./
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
# The packaged apps tree (manifests, program sources, compiled web
# WASM bundles) from the apps stage. ID_APPS_DIR is the discovery
# root both for `id serve`'s app discovery and for id-web's
# on-disk *-web.wasm delivery; the entrypoint also passes it
# explicitly as --apps-dir.
COPY --from=apps /src/apps /apps
ENV PATH=/usr/local/bin:/usr/bin:/bin \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
    ID_APPS_DIR=/apps
EXPOSE 8080
# Own node identity and data dir under /data (never a copy of any
# operator node's data). ID_WEB_TOKEN comes from the container env
# (the Worker passes its ID_WEB_TOKEN secret through, src/index.ts).
# --web-cookie-secure declares the Worker's HTTPS termination in
# front, which the web security layer's Origin check requires
# (pkgs/id WEB.md, security layer #8892).
ENTRYPOINT ["/usr/local/bin/id", "--data-dir", "/data", "serve", "--web", \
  "--bind", "0.0.0.0", "--port", "8080", "--web-cookie-secure", "--no-mdns", \
  "--apps-dir", "/apps"]
