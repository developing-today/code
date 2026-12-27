# Roc Grid Example

A minimal world program built on `pf.RocGrid` (the platform's bounds-checked
row-major byte grid) and `pf.Screen` (`Screen.put_grid` + `Screen.render_json`).

The model holds a 4x3 grid filled with `.` (ASCII `46`). An exact `set` input
writes `A` (ASCII `65`) at `(1, 1)` when in bounds. `view` (and `layout`)
renders a boxed 24x6 portable screen JSON document with a status row reporting
`cells=<untouched> at11=<byte> out=<fallback=63>`; `records` and `wants` return
`"{}"`, and `snapshot`/`restore` serialize the 12-byte grid directly.

## Build

```bash
./build.sh
```

`build.sh` sources `../roc-toolchain.sh` (enforcing `../../nix/roc-version`),
builds `../roc-world/build-host.sh`, compiles `main.roc` with
`--target=wasm32 --wasm-memory=8454144`, shrinks with
`wasm-opt -Os --all-features` and `wasm-tools strip` (keeping `name` for
Wasmtime trap traces, targeting `<= 400 KB`), and validates `roc-grid.wasm`
with `wasm-tools validate`. The resulting import-free module exports all 16
[Plaza ABI v1](../roc-world/ABI.md) `plaza_*` symbols (including
`plaza_compiler_dialect_version` and `plaza_state_codec_version`) plus `memory`.

## Run

```bash
id serve --data-dir ./data --world --world-admin-token "$ADMIN" \
  --world-module "$PWD/examples/roc-grid/roc-grid.wasm" \
  --world-ssh-port 2223 --web --port 8787
```

Join with SSH or the web page and send the input `set` to claim the centre.

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` examples are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `10`–`360` min).
