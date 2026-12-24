# `roc-ssh` — Standalone multi-app SSH Roc platform

Serves pure Roc apps over SSH (`id-worlds::world_ssh`) with per-app user routing (`<app>@host`, or `line:<app>@host` for a zero-ESC line-oriented session that ignores `ID_DISPLAY`), `ID_DISPLAY=auto|alternate|primary|text` (defaults to `auto` when unset; unknown values are rejected), and `WorldSurface::Semantic` terminal lowering.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-ssh/demo.roc
```

## ABI contract

[`platform.roc`](platform.roc) shares `inputs_dir: "../roc-world/targets/"` (native `libhost.a` and Wasm32 `host.wasm`) and the eight `roc_*` host callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`) with the Plaza guest ABI v1 host, while apps import shared modules (`Ui`, `Screen`, `Key`, `Line`, `RocJson`, `Term`, etc.) from [`../roc-world/package.roc`](../roc-world/package.roc).

`targets.wasm32.exports` in [`platform.roc`](platform.roc) exports all 16 Plaza ABI v1 functions defined in [`../roc-world/ABI.md`](../roc-world/ABI.md): `plaza_abi_version`, the paired guest-profile getters (`plaza_compiler_dialect_version` -> `1` for `roc-v1`, `plaza_state_codec_version` -> `1` for `utf8-text-v1`), `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, and `plaza_error_len`. Wasm32 builds from this platform are therefore admitted as profiled `roc-v1` / `utf8-text-v1` guests in `id-worlds::sandbox`.
