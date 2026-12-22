# `roc-gopher` — Standalone RFC 1436 Gopher Roc platform

Serves pure Roc apps emitting `Ui.render_json` or plain text natively over RFC 1436 TCP (`id-platform-gopher`) with canonical `i`/`0`/`1`/`7`/`h` menus terminated by `.\r\n`, plus `/compat/gopher/*` semantic HTML gateway.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-gopher/demo.roc
```

## Platform contract and Gopher host details

Verified against `platform.roc`, `demo.roc`, and `pkgs/id/crates/id-platform-gopher/src/lib.rs`:

- **Platform interface (`platform.roc`)**: requires `program` with 8 callbacks
  (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`),
  provides `roc_*` host hooks, and targets `x64musl` and `wasm32` from
  `../roc-world/targets/` with all 14 `plaza_*` Wasm exports (`plaza_abi_version`,
  `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`,
  `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`,
  `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, `plaza_error_len`).
- **Demo app (`demo.roc`)**: `Model : { count : U64 }` increments on `ev == "inc"`,
  renders a `Ui.render_json` semantic document with a `/next` link and `inc`
  action, emits `records` JSON `{"platform":"roc-gopher","count":<N>}`,
  returns `"{}"` for `wants`, and resets to `{ count: 0 }` in `restore`.
- **Host Gopher server (`id-platform-gopher`)**: dispatches registered drivers via
  `GopherRegistry` and `GopherAppDriver::handle_selector(selector, query)` (supporting
  tab-separated type-7 queries), encodes plain-text documents through
  `dot_stuff_gopher_text` (RFC 1436 §3.6 leading-dot doubling, strict `\r\n`
  line endings, control-byte stripping except `\t`, and `.\r\n` termination), and
  serves the `/compat/gopher/{app}/{*selector}` semantic HTML gateway.
