# Roc Chat Example

A minimal chat client built on `pf.Key`, `pf.RocCap`, and `pf.RocJson` using
the `chat.say` and `chat.history` capabilities.

- Type a line and press enter to send it with `chat.say`.
- Type `hist` and press enter to ask for the newest eight lines.
- `view` (and `layout`) renders plain text `chat seen=<seen> last=<last> input=<line>`,
  `records` emits `{"seen": N}`, and `wants` emits `{"v":1,"requests":[...]}`
  with no subscriptions.

## Build

```bash
./build.sh
```

`build.sh` sources `../roc-toolchain.sh` (enforcing `../../nix/roc-version`),
builds the shared freestanding Zig host in `../roc-world/build-host.sh`,
compiles `main.roc` with `--target=wasm32 --wasm-memory=8454144`, shrinks with
`wasm-opt -Os --all-features` and `wasm-tools strip` (keeping `name` for
Wasmtime trap traces, targeting `<= 400 KB`), and validates `roc-chat.wasm`
with `wasm-tools validate`. The resulting import-free module exports all 16
[Plaza ABI v1](../roc-world/ABI.md) `plaza_*` symbols (including
`plaza_compiler_dialect_version` and `plaza_state_codec_version`) plus `memory`.

## Run

```bash
id serve --data-dir ./data --world --world-admin-token "$ADMIN" \
  --world-module "$PWD/examples/roc-chat/roc-chat.wasm" \
  --world-cap chat.say --world-cap chat.history \
  --world-ssh-port 2223 --web --port 8787
```

Grants for `chat.say` and `chat.history` are needed; `chat.history` requires
the `chat` scope, so spectators cannot read logs.

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` examples are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `10`–`360` min).
