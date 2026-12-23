# `roc-telnet` — Standalone RFC 854/857/858/1073/1091 Telnet Roc platform

Serves pure Roc apps natively over Telnet (`id-worlds::world_telnet`) with IAC `ECHO`/`SGA`/`NAWS`/`TTYPE` negotiation, ANSI or zero-ESC NVT line mode, and the `#13929 Q4` non-loopback plaintext security gate.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-telnet/demo.roc
```
## ABI contract

[`platform.roc`](platform.roc) shares `inputs_dir: "../roc-world/targets/"` (native `libhost.a` and Wasm32 `host.wasm`) and the eight `roc_*` host callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`) with the Plaza guest ABI v1 host, while apps import shared modules (`Ui`, `Screen`, `Key`, `Line`, `RocJson`, `Term`, etc.) from [`../roc-world/package.roc`](../roc-world/package.roc).

Currently, `targets.wasm32.exports` in [`platform.roc`](platform.roc) exports the 14 core Plaza ABI v1 functions (`plaza_abi_version`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, `plaza_error_len`) and omits the two optional paired guest-profile getters (`plaza_compiler_dialect_version`, `plaza_state_codec_version`) defined in [`../roc-world/ABI.md`](../roc-world/ABI.md). As a result, Wasm32 builds from this platform are currently admitted under the legacy unprofiled rule in `id-worlds::sandbox`.
