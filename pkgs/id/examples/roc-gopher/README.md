# `roc-gopher` — Standalone RFC 1436 Gopher Roc platform

Serves pure Roc apps emitting `Ui.render_json` or plain text natively over RFC 1436 TCP (`id-platform-gopher`) with canonical `i`/`0`/`1`/`7`/`h` menus terminated by `.\r\n`, plus `/compat/gopher/*` semantic HTML gateway.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-gopher/demo.roc
```

## ABI contract

[`platform.roc`](platform.roc) shares `inputs_dir: "../roc-world/targets/"` (native `libhost.a` and Wasm32 `host.wasm`) and the eight `roc_*` host callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`) with the Plaza guest ABI v1 host, while apps import shared modules (`Ui`, `Screen`, `Key`, `Line`, `RocJson`, `Term`, etc.) from [`../roc-world/package.roc`](../roc-world/package.roc).

`targets.wasm32.exports` in [`platform.roc`](platform.roc) exports all 16 Plaza ABI v1 functions defined in [`../roc-world/ABI.md`](../roc-world/ABI.md): `plaza_abi_version`, the paired guest-profile getters (`plaza_compiler_dialect_version` -> `1` for `roc-v1`, `plaza_state_codec_version` -> `1` for `utf8-text-v1`), `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, and `plaza_error_len`. Wasm32 builds from this platform are therefore admitted as profiled `roc-v1` / `utf8-text-v1` guests in `id-worlds::sandbox`.
