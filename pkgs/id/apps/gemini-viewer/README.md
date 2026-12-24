# Gemini Viewer App (`gemini-viewer`)

Multi-platform Gemini client state machine for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["net.connect"]`) with Gemtext parser, TLS SHA-256 TOFU pinning, and full Gemini status handling.

## Capabilities & Invariants

- **Full Gemtext Parser**: Parses `#`, `##`, `###` headings, `=> url [label]` links, `* ` list items, `> ` quotes, ` ``` ` preformatted toggle blocks, and plain text paragraphs with zero ANSI ESC bytes.
- **TLS TOFU SHA-256 Trust Pinning**: Records `first_use` on first visit, `matched` on revisit with matching fingerprint, and halts loudly with `tofu_mismatch` (`halted: true`) on certificate rotation/mismatch without overwriting the pin.
- **Complete Gemini Status Handling**:
  - `10` (input) & `11` (sensitive input — masks input with `*`, never stores or echoes cleartext).
  - `20` (success + Gemtext body).
  - `30`/`31` (redirects with strict cap of 5 -> `too_many_redirects`).
  - `40`..`49` (temporary failure, empty body), `50`..`59` (permanent failure e.g. `51`, empty body), `60`..`69` (client cert required, empty body).

## Commands

- `open <url> [fp]` — Open Gemini capsule URL with TOFU fingerprint check.
- `pin <host:port> <fp>` — Pin SHA-256 certificate fingerprint.
- `verify_tofu <host:port> <fp>` — Verify fingerprint against TOFU store (`first_use` / `matched` / `tofu_mismatch`).
- `redirect <url>` — Follow redirect hop (enforces strict cap of 5 -> `too_many_redirects`).
- `status <code_int> [meta]` — Process Gemini status code with mandatory empty-body rules.
- `input <text>` — Submit input for status `10` or masked `*` sensitive input for status `11`.
- `parse <gemtext>` — Parse arbitrary Gemtext body.
- `follow <idx>` — Follow 1-based link index from current Gemtext page.
- `back` — Return to previous URL in history.
- `quit` — End session.

## Build & Test

```bash
roc test pkgs/id/apps/gemini-viewer/core/main.roc
bash pkgs/id/apps/gemini-viewer/program/build.sh
bash pkgs/id/apps/gemini-viewer/web/build.sh
bash pkgs/id/apps/gemini-viewer/stdio/build.sh
```

## Curator filing (#18845)

The viewer is also a curator: it declares a creation grant in `app.toml` under `[curator]` (namespace `gemini/captures`, kinds `gemini-page` and `gemini-link`, `quota = 512`). The host issues the grant from that declaration and files each fetched capture with `id_platform_gemini::curator::file_capture`: the page becomes one `gemini-page` object and each `=>` link line outside a preformatted block becomes one `gemini-link` from it. Every filed object carries a provenance record naming the fetched URL and the SHA-256 of the captured bytes, and its citation is that record's digest. A spent quota stops filing and is returned as a `QuotaExhausted` event for the host to journal.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/gemini-viewer/app.toml` (`id = "gemini-viewer"`, `version = "0.1.0"`, `route = "/gemini-viewer"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/gemini-viewer-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["net.connect"]`, `[curator]` (`namespace = "gemini/captures"`, `kinds = ["gemini-page", "gemini-link"]`, `quota = 512`). Note: `core/App.roc` currently implements `wants = |_model| "{}"` (checked by `expect` on line 1323) using simulated capsule responses while network and curator grants are declared at the manifest/host layer.
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (6 `expect` checks via `roc test pkgs/id/apps/gemini-viewer/core/main.roc`)
