# Roc Mind Map Example

A playable mind-map world for `mind-map/same-label-distinct-nodes` (#13609).
Nodes are distinguished by stable ID, so two nodes can share the label
"Archive". A typed cross-link (`related`) keeps pointing at its node through
reparent and rename. A reparent that would put a node under its own descendant
is refused and leaves the tree unchanged. Positions never change.

Inputs are JSON commands:

- `{"kind":"AddCrossLink","source":"U","target":"V"}` links U to V (`linked`).
- `{"kind":"Reparent","id":"U","new_parent":"Q"}` moves U under Q (`moved`).
- `{"kind":"Rename","id":"U","name":"Inbox"}` relabels U (`renamed`).
- `{"kind":"Reparent","id":"Q","new_parent":"U"}` is refused (`refused-cycle`):
  Q would land under its own descendant U, so the tree is unchanged.

`records` publishes the domain state (`root`, `nodes` with `id`/`name`/`parent`/`position`,
`cross_links`, and the last `outcome`); `snapshot` is the same document, so a
snapshot restored into a fresh instance compares byte-identical through the
regular host. The view draws the nodes on a portable screen with the last
outcome and the link list.

## Build

```bash
./build.sh
```

[`main.roc`](main.roc) imports `pf.RocJson` and `pf.Screen` on [`../roc-world/platform.roc`](../roc-world/platform.roc),
ignores host events (participant 0), and emits `wants = |_model| "{}"`
([`main.roc`](main.roc):140-141; no subscriptions or runtime capability requests under
[`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
and [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)). [`build.sh`](build.sh) sources
[`../roc-toolchain.sh`](../roc-toolchain.sh) (enforcing `../../nix/roc-version`), builds
[`../roc-world/build-host.sh`](../roc-world/build-host.sh), compiles `main.roc` with
`--target=wasm32 --wasm-memory=8454144`, shrinks with
`wasm-opt -Os --all-features` and `wasm-tools strip` (keeping the `name`
section so Wasmtime trap traces resolve), and validates `mind-map.wasm` with
`wasm-tools validate`. The resulting import-free module exports all 16
[Plaza ABI v1](../roc-world/ABI.md) `plaza_*` symbols (including
`plaza_abi_version() -> 1` and paired profile getters
`plaza_compiler_dialect_version() -> 1` for `roc-v1` and
`plaza_state_codec_version() -> 1` for `utf8-text-v1`) plus `memory`.

## Run

```bash
id serve --data-dir ./data --world --world-admin-token "$ADMIN" \
  --world-module "$PWD/examples/roc-mind-map/mind-map.wasm" \
  --world-ssh-port 2223 --web --port 8787
```

Join with SSH or the web page and send an input such as
`{"kind":"Rename","id":"U","name":"Inbox"}` to relabel U.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC) plus manual `workflow_dispatch`.
- [`id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC) plus manual `workflow_dispatch`.
