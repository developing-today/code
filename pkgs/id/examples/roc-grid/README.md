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

## Callback & Wire Contracts

Verified line-by-line against [`main.roc`](main.roc):

- **`init` / `update`** ([`main.roc`](main.roc):17-26): `init` ignores `_seed` and constructs `RocGrid.new(4, 3, 46)` (`'.'`). `update` ignores `_pid` (no guest-side `pid == 0` guard): any participant sending exact `"set"` writes `65` (`'A'`) at `(1, 1)` when `RocGrid.in_bounds(model.grid, 1, 1)` holds; all other inputs return `model` unchanged.
- **`view` / `layout`** ([`main.roc`](main.roc):28-46): `view` builds `Screen.boxed(Screen.new(24, 6), 0, 0, 7, 5, "grid")`, draws the 4×3 grid at `(1, 1)` with `{ fg: 2, bg: 0, bold: Bool.True }` (`glyph` falls back to `"?"` on non-UTF-8 bytes), probes `(1, 1)` and out-of-bounds `(9, 9)` with fallback `63` (`'?'`), writes `"cells=<count('.')> at11=<byte> out=<63>"` at `(0, 5)` with `{ fg: 0, bg: 0, bold: Bool.False }`, and emits `Screen.render_json(...)`. `layout` delegates identically to `view`, ignoring `_width` and `_height`.
- **`records` / `wants`** ([`main.roc`](main.roc):48-52): both return `"{}"` unconditionally.
- **`snapshot` / `restore`** ([`main.roc`](main.roc):54-64): `snapshot` converts `RocGrid.bytes(model.grid)` via `Str.from_utf8` (falling back to `""` on invalid UTF-8); `restore` reconstructs the 4×3 board via `RocGrid.from_cells(4, 3, Str.to_utf8(text), 46)`, padding short inputs with `'.'` (`46`) and truncating longer inputs to 12 bytes.

## Host ABI & Platform Contract

- `main.roc` binds [`../roc-world/platform.roc`](../roc-world/platform.roc),
  implementing the 8-callback `program` record (`init`, `update`, `view`,
  `layout`, `records`, `wants`, `snapshot`, `restore`) and importing
  `pf.RocGrid` and `pf.Screen` from the 9 exposed platform modules.
- Compiles to an import-free `wasm32` module conforming to
  [Plaza ABI v1](../roc-world/ABI.md): linear `memory` plus all 16 `plaza_*`
  exports, including the three v1 startup getters (`plaza_abi_version() -> 1`,
  `plaza_compiler_dialect_version() -> 1` for `roc-v1`, and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`).
- `wants` returns `"{}"` (requesting no host capabilities under
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol));
  `snapshot`/`restore` implement total `utf8-text-v1` persistence via
  `RocGrid.bytes` and `RocGrid.from_cells(4, 3, Str.to_utf8(text), 46)`.
- Distinct from the capability-free `wasm32` sibling platform
  [`../roc-world/platform-pure.roc`](../roc-world/platform-pure.roc) (7
  callbacks, 15 `plaza_*` exports omitting `plaza_wants`, while retaining all
  three v1 startup getters), the Web Wasm contract in
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (14 `web_*` exports plus
  `memory`, `web_abi_version() -> 1`), and the native `x64musl` and `arm64musl` 3-callback stdio
  platform in [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc).
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running `./build.sh`.

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` examples are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md) (and patch exchanges follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)):

- [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`60` min).
