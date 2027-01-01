# Roc Web WASM Platform (`roc-web-wasm`)

A standalone, browser-native WebAssembly platform for pure Roc interactive apps.

Unlike [`../roc-world/`](../roc-world/README.md) (which compiles apps to Plaza
ABI modules hosted inside `id serve` / Wasmtime for CLI, SSH, and WebSocket
sessions), `roc-web-wasm` compiles the **exact same generic Roc game packages**
directly to standalone, import-free `wasm32` modules that run client-side in any
modern browser (or Node.js) with zero server required.

## Generic App Architecture

Each packaged app under `pkgs/id/apps/` separates its pure Roc game logic from
its platform bindings:

```text
pkgs/id/examples/roc-world/package.roc   # Pure Roc library package (Screen, Key, RocJson, Term, ...)
pkgs/id/examples/roc-world/platform.roc  # Platform 1: Plaza / `id` CLI & server (`plaza_*` ABI)
pkgs/id/examples/roc-web-wasm/platform.roc # Platform 2: Standalone browser WASM (`web_*` ABI)

pkgs/id/apps/<game>/
  game/
    main.roc      # Pure Roc package (`package [Game] { lib: ".../roc-world/package.roc" }`)
    Game.roc      # 100% platform-agnostic game logic + `expect` tests
  program/
    main.roc      # Thin `roc-world` entrypoint (~10 lines)
    build.sh      # Builds `<game>.wasm` for `id serve` / CLI
  web/
    main.roc      # Thin `roc-web-wasm` entrypoint (~10 lines)
    build.sh      # Builds `<game>-web.wasm` for standalone browser execution
```

`build-apps.sh`, the web contract and the per-app tests shard the same
`pkgs/id/apps/*/web/main.roc` entries in C-locale order. Direct HTML hosts
are outside this Wasm contract. Each Roc entry must have a `web/build.sh`
and produce a fresh nonempty bundle. Pass `--shard K/N` to build every
`N`th app from index `K`, or pass explicit app IDs. `ID_WEB_BUILD_SECONDS`
sets the per-app timeout (default `3600` seconds). `ID_WEB_BUILD_JOBS`
sets concurrency (default the number of CPUs).
Representative starter apps wired to both platforms include:

- `pkgs/id/apps/chess`
- `pkgs/id/apps/checkers`
- `pkgs/id/apps/space-invaders`
- `pkgs/id/apps/tic-tac-toe`

## Build & Verify

With the pinned Roc nightly (`pkgs/id/nix/roc-version`), Zig (`pkgs/id/nix/zig-version`),
`wasm-opt`, and `wasm-tools` on `PATH` (for example via `nix develop ./pkgs/id`):

```bash
# 1. Build the freestanding wasm32 host + discovered apps (or pass specific app IDs) and stage into web/apps/
bash pkgs/id/examples/roc-web-wasm/build-apps.sh chess checkers space-invaders tic-tac-toe

# 2. Run the end-to-end Node.js smoke suite against the built *-web.wasm modules
node pkgs/id/examples/roc-web-wasm/test/smoke.mjs
```

## Run in a Browser

Serve the `web/` directory over any static HTTP server (browsers require HTTP
for `fetch()` of `.wasm` files):

```bash
python3 -m http.server 8080 --directory pkgs/id/examples/roc-web-wasm/web
# Open http://localhost:8080/
```

The unified browser launcher (`web/index.html`, `web/app.mjs`, `web/runtime.mjs`,
`web/renderer.mjs`, `web/embed.mjs`, `web/midway.mjs`, and
`web/hosting-persistence-client.mjs`) registers **126** apps in `APP_CATALOG`
across **7** category tabs (`All Apps`, `Games`, `Social`, `Knowledge`,
`Viewers & Tools`, `Protocol Viewers`, and `Meta / Layout & Default View`) and
supports **5** workspace layout presets (`single`, `split_h`, `split_v`,
`quarters`, and `id_default_home`). It renders both `Screen` JSON v1 documents
(with xterm-256 colours) and plain-text views, drives `time.tick:<ms>`
subscriptions, supports 1-player vs AI and 2-player hot-seat modes via `players`
events, manages background sessions via `WasmSessionPool`, and persists
snapshots to `localStorage`. Four companion ESM modules under `web/` support
hosted and live-session workflows: `web/hosting-console.mjs` (`/hosting-console`
browser controller), `web/live-controls.mjs` (5-bit input mask sampler),
`web/live-session.mjs` (DOM-free `WebWasmApp` session driver), and
`web/run-replay.mjs` (`id.run/v1` replay recorder and verifier).

## ABI

See [ABI.md](ABI.md) for the `web_*` v1 host/guest contract exported by
`host/src/host.zig`.

## Compare independent browser builds

Run the selected command from `pkgs/id` in a Linux Fleet checkout.

```sh
bash examples/roc-web-wasm/rebuild-owned.sh core-graph
bash examples/roc-web-wasm/rebuild-owned.sh checklist
bash examples/roc-web-wasm/rebuild-owned.sh connect-four
bash examples/roc-web-wasm/rebuild-owned.sh notes-wall
bash examples/roc-web-wasm/rebuild-owned.sh asteroids
bash examples/roc-web-wasm/rebuild-owned.sh space-invaders
```

The original `rebuild-checklist.sh` calls the same Checklist recipe.
To retain the host and module, append a new directory to the command.
An existing directory is refused. Use the pinned Roc nightly,
Zig 0.16.0, Binaryen 125 and wasm-tools 1.239.0. Record the tool binaries,
source revision and printed SHA-256 values with the result.

The command uses separate source roots and Zig caches. It compiles the
host with `zig build --release=small` so an absolute checkout path does
not enter the input object. It warms the second Roc cache deliberately.
Each app uses `--no-cache` for the final compiler invocation. Connect Four
uses `-Oz` to stay within its existing size limit. Both builds run the
app's optimizer, validation and any declared size checks. The command
compares the full host objects and final modules before copying either file.

This comparison is specific to the release host and toolchain above. The
general catalog can still use a development host or a previously built host.
Preserve each previously authorized artifact under its original digest.
A different host, compiler option or module needs its own build record.
The comparison grants no execution permission.

For Core Graph, keep the release pair and the candidate catalog digest
as separate records. From `pkgs/id-explorer`, set `ID_OWNED_CORE` to the
absolute path of the retained module and `ID_OWNED_CORE_SHA256` to the
expected digest from an independent build. Run
`node --test test/builtin-assets.test.mjs` to exercise shared boot art,
a late read, withdrawal and replay under that identity. A mismatch with
the catalog still prevents promotion of that module as the catalog entry.

When checking the two score validators, stage the retained modules and
their own SHA-256 values in a private copy of the player catalog. Run
`test/score-release-matrix.mjs` and `test/score-release-browser.mjs` in
`pkgs/id-explorer` with the remaining validator modules, release assets
and Chromium present. Keep those results separate from previously issued
receipts. Even identical terminal scores cannot make a different binary
eligible to verify an old release.

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` examples are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
