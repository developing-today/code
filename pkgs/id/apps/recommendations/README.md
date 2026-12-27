# Recommendations

Multi-platform Roc provenance-tracked recommendations and merged sidebar feed app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Merged sidebar feed combining `recent`, `recommendations` (`reco_edges` provenance envelopes), and `activity`.
- Strictly monotonic versioned provenance envelopes (`family: "recommendation"`, `class: "recommendation"`, RFC 3339 `captured_at`, monotonic `version`, `inputs_ref`, `source_kind` in `cooccur|similar_user`, and `payload: { reason, score }`).
- Strict read-authority isolation: private `obj-private-secret` is visible ONLY to authorized viewer `alice` and never appears for `bob` or `outsider` in `envelopes`, `sidebar.recommendations`, semantic views, or stdio output.
- Opt-out (`opt_out on|off`): excludes all `similar_user` recommendations while retaining public `cooccur` recommendations.
- Search-history privacy isolation: `retention_policies["search-history"].query_text_enabled` defaults strictly to `false`; `search <query>` increments anonymized event count without storing raw query text.

## Manifest Contract (`app.toml`)

- **App ID / Version**: `recommendations` (`0.1.0`), genres `productivity`, `collaboration` (`primary_genre = "productivity"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/recommendations"`, `wasm_bundle = "web/recommendations-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)

## Build & Verification

- Pure tests (`6` inline `expect` assertions in `core/App.roc`): `roc test core/main.roc`
- Build targets:
  - `bash program/build.sh` → `program/recommendations.wasm`
  - `bash web/build.sh` → `web/recommendations-web.wasm`
  - `bash stdio/build.sh` → `stdio/recommendations-stdio`

## Commands

- `viewer <name>`
- `opt_out <on|off>`
- `search <query>`
- `add_rec <object_id> <reason>`
- `feed`
- `policy`
- `quit`
