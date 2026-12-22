# `roc-telnet` — Standalone RFC 854/857/858/1073/1091 Telnet Roc platform

Serves pure Roc apps natively over Telnet (`id-worlds::world_telnet`) with IAC `ECHO`/`SGA`/`NAWS`/`TTYPE` negotiation, ANSI or zero-ESC NVT line mode, and the `#13929 Q4` non-loopback plaintext security gate.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-telnet/demo.roc
```

## Platform contract and host security gate

Verified against `platform.roc`, `demo.roc`, and `pkgs/id/crates/id-worlds/src/world_telnet.rs`:

- **Platform interface (`platform.roc`)**: requires `program` with 8 callbacks
  (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`),
  provides `roc_*` host hooks, and targets `x64musl` and `wasm32` from
  `../roc-world/targets/` with all 14 `plaza_*` Wasm exports (`plaza_abi_version`,
  `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`,
  `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`,
  `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, `plaza_error_len`).
- **Demo app (`demo.roc`)**: `Model : { count : U64 }` increments on `ev == "inc"`,
  renders a `Ui.render_json` semantic document with a `/next` link and `inc`
  action, emits `records` JSON `{"platform":"roc-telnet","count":<N>}`,
  returns `"{}"` for `wants`, and resets to `{ count: 0 }` in `restore`.
- **Host Telnet server (`id-worlds::world_telnet`)**: negotiates `OPT_ECHO` (1),
  `OPT_SGA` (3), `OPT_TTYPE` (24), and `OPT_NAWS` (31) via IAC bytes (`IAC = 255`,
  `WILL = 251`, `WONT = 252`, `DO = 253`, `DONT = 254`, `SB = 250`, `SE = 240`).
  `TelnetSecurityPolicy::check_peer` rejects non-loopback peers by default unless
  `allow_encrypted_overlay_plaintext` is explicitly set to `true`.
