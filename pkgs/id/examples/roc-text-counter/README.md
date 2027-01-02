# Roc text counter world

The no-Screen legacy-text world program used by `id`'s multiplayer service.
Unlike `../roc-counter`, it imports no platform modules at all: `view` and
`layout` return the plain UTF-8 text `count=N`, which the host presents as-is
rather than as a screen document. The host owns the authoritative state; guests
send exact `inc` (without trimming, unlike `../roc-counter` which calls
`RocText.trim`), and every participant sees the returned `count=N` presentation
over either Iroh or WebSocket. It also demonstrates the `records` export
(structured data mirroring).

This example is deliberately minimal: it exists so the legacy text
presentation path — a world that never imports `Screen` — stays covered
end-to-end over the browser websocket (issue #3181), including compilation
under a capability ceiling that excludes `Screen`.

## Build

Requires Zig 0.16 and the Roc nightly that generated
`../roc-world/host/src/roc_platform_abi.zig` (currently
nightly-2026-10-04-130536d). From this directory:

```sh
ROC=/path/to/roc ZIG=zig ./build.sh
```

The world platform lives once in `../roc-world` and is shared by every example
app (see `../roc-world/README.md`). The checked-in `roc_platform_abi.zig` there
is generated Roc ABI code; keep the compiler build pinned when regenerating.
`build.sh` sources `../roc-toolchain.sh` (enforcing the pinned Roc nightly in
`../../nix/roc-version`), builds the freestanding Zig host, compiles `main.roc`
with `--target=wasm32 --wasm-memory=8454144`, shrinks the output with
`wasm-opt -Os --all-features` and `wasm-tools strip` (keeping the `name` section
for Wasmtime trap traces, targeting `<= 1 MiB`), and validates the import-free
module with `wasm-tools validate`. The resulting module exports all 16
[Plaza ABI v1](../roc-world/ABI.md) `plaza_*` symbols (including
`plaza_compiler_dialect_version` and `plaza_state_codec_version`) plus `memory`;
[`main.roc`](main.roc) declares `wants = |_model| "{}"` (requesting no host
capabilities) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol).

## Run a hosted world

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module text-counter.wasm
```

Each server offers one named world (`--world-name`, default `lobby`), stored
under `.id-worlds/<name>/`; run several servers to offer several worlds.

Or leave out `--world-module` and install a compiled module while the world is
running:

```sh
id world install HOST_NODE text-counter.wasm --admin-token "$WORLD_ADMIN" --addr HOST_IP:PORT
```

`id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada` prints a
guest capability. Join with `id world join HOST_NODE --capability TOKEN`; type
`/input 696e63` to increment and ordinary lines to chat. The browser view at
`http://localhost:PORT/world` uses the same session protocol.

The program also publishes structured records (`records : Model -> Str`):

```sh
id world records HOST_NODE --capability TOKEN      # {"count": N}
id world mirror HOST_NODE --capability TOKEN --follow        # live replica
id world mirror HOST_NODE --capability TOKEN --dir ./replica # durable replica
```

`records` reads the host's current set; `mirror` replicates it peer-to-peer
over iroh-docs, so a replica keeps receiving changes. Records are bounded
(<= 4096 keys, keys <= 256 bytes without control characters, values <= 8 KiB,
1 MiB total) and are recomputed from the program, never stored as a second
source of truth.

The module has no Wasm imports. The host applies fuel, memory, module-size and
message-size limits. A trap fails closed: that world program is marked
unhealthy and must be reinstalled. A non-ephemeral world keeps its installed
module and journal under `.id-worlds/lobby/`, so state survives restarts by
deterministic replay.

## Platform Boundary & Scheduled CI

- **Sibling platform boundary**: Targets the 16-export Wasm32
  [Plaza ABI v1](../roc-world/ABI.md) (`plaza_*` + `memory` via
  [`../roc-world/platform.roc`](../roc-world/platform.roc)), distinct from
  the 14-export browser contract in
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (`web_*`) and the
  3-callback native `x64musl` and `arm64musl` stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc).
- **Scheduled CI coverage**: Tracked in the
  [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and run
  via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
  (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with
  `5`–`60` minute per-job timeouts).
