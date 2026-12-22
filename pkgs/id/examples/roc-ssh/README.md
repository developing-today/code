# `roc-ssh` — Standalone multi-app SSH Roc platform

Serves pure Roc apps over SSH (`id-worlds::world_ssh`) with per-app user routing (`<app>@host`, or `line:<app>@host` for a zero-ESC line-oriented session that ignores `ID_DISPLAY`), `ID_DISPLAY=auto|alternate|primary|text` (defaults to `auto` when unset; unknown values are rejected), and `WorldSurface::Semantic` terminal lowering.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-ssh/demo.roc
```
## ABI contract

[`platform.roc`](platform.roc) shares `inputs_dir: "../roc-world/targets/"` (native `libhost.a` and Wasm32 `host.wasm`) and the eight `roc_*` host callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`) with the Plaza guest ABI v1 host, while apps import shared modules (`Ui`, `Screen`, `Key`, `Line`, `RocJson`, `Term`, etc.) from [`../roc-world/package.roc`](../roc-world/package.roc).

Currently, `targets.wasm32.exports` in [`platform.roc`](platform.roc) exports the 14 core Plaza ABI v1 functions (`plaza_abi_version`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, `plaza_error_len`) and omits the two optional paired guest-profile getters (`plaza_compiler_dialect_version`, `plaza_state_codec_version`) defined in [`../roc-world/ABI.md`](../roc-world/ABI.md). As a result, Wasm32 builds from this platform are currently admitted under the legacy unprofiled rule in `id-worlds::sandbox`.
