# Roc Screen Example

A minimal example demonstrating the `id` portable screen presentation protocol (`pf.Screen`) and terminal key parsing (`pf.Key`).

The program maintains a counter that increments for each `+` key parsed by `Key.parse`, renders a bordered `"counter"` box via `Screen.render_json` (20x3 in `view`, reflowing width to 30 in `layout` when `width >= 30` while keeping height at 3 rows), publishes `{"count": N}` via `records`, returns `"{}"` for `wants` (declaring no host capabilities and shipping no `app.toml` manifest under [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)), and implements a total `utf8-text-v1` `I64` decimal round-trip in `snapshot`/`restore` (falling back to `{ count: 0 }` on parse error).

Adapters (SSH ANSI presenter, browser DOM presenter) render the structured screen contract natively without executing arbitrary markup.

## Build

```bash
./build.sh
```

`build.sh` sources `../roc-toolchain.sh` (enforcing `../../nix/roc-version`),
builds `../roc-world/build-host.sh`, compiles `main.roc` with
`--target=wasm32 --wasm-memory=8454144`, shrinks with
`wasm-opt -Os --all-features` and `wasm-tools strip` (keeping `name` for
Wasmtime trap traces, targeting `<= 400 KB`), and validates `roc-screen.wasm`
with `wasm-tools validate`. The resulting import-free module exports all 16
[Plaza ABI v1](../roc-world/ABI.md) `plaza_*` symbols (including
`plaza_compiler_dialect_version` and `plaza_state_codec_version`) plus `memory`.

## Run

From `pkgs/id/`:

```bash
id serve --data-dir ./data --world --world-admin-token "$ADMIN" \
  --world-module "$PWD/examples/roc-screen/roc-screen.wasm" \
  --world-ssh-port 2223 --web --port 8787
```

Join with SSH or web to see the styled box counter, and send `+` to increment.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
