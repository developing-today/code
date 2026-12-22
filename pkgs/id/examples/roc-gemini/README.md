# `roc-gemini` — Standalone TLS Gemini (`gemini://`) Roc platform

Serves pure Roc apps natively over TLS 1.2/1.3 (`id-platform-gemini`) as `20 text/gemini` Gemtext with `10`/`11` input prompts and TOFU certificate pinning, plus `/compat/gemini/*` semantic HTML gateway.

## Test the demo app

```bash
roc test pkgs/id/examples/roc-gemini/demo.roc
```

## Platform contract and Gemini host details

Verified against `platform.roc`, `demo.roc`, and `pkgs/id/crates/id-platform-gemini/src/lib.rs`:

- **Platform interface (`platform.roc`)**: requires `program` with 8 callbacks
  (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`),
  provides `roc_*` host hooks, and targets `x64musl` and `wasm32` from
  `../roc-world/targets/` with all 14 `plaza_*` Wasm exports (`plaza_abi_version`,
  `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`,
  `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`,
  `plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, `plaza_error_len`).
- **Demo app (`demo.roc`)**: `Model : { count : U64 }` increments on `ev == "inc"`,
  renders a `Ui.render_json` semantic document with a `/next` link and `inc`
  action, emits `records` JSON `{"platform":"roc-gemini","count":<N>}`,
  returns `"{}"` for `wants`, and resets to `{ count: 0 }` in `restore`.
- **Host Gemini server (`id-platform-gemini`)**: supports status codes `10`/`11`
  (input/sensitive input), `20 text/gemini`, `30` (temporary redirect), `40`
  (temporary failure), `51`/`59` (not-found/bad-request), and `60`
  (client-certificate-required); truncates sanitized header meta to
  `MAX_GEMINI_META_BYTES = 1024`, strips control characters and Unicode line
  separators (`U+2028`/`U+2029`), and serves `/compat/gemini/{app}/{*path}`.
