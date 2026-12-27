# Recommendations

Multi-platform Roc provenance-tracked recommendations and merged sidebar feed app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Merged sidebar feed combining `recent`, `recommendations` (`reco_edges` provenance envelopes), and `activity`.
- Strictly monotonic versioned provenance envelopes (`family: "recommendation"`, `class: "recommendation"`, RFC 3339 `captured_at`, monotonic `version`, `inputs_ref`, `source_kind` in `cooccur|similar_user`, and `payload: { reason, score }`).
- Strict read-authority isolation: private `obj-private-secret` is visible ONLY to authorized viewer `alice` and never appears for `bob` or `outsider` in `envelopes`, `sidebar.recommendations`, semantic views, or stdio output.
- Opt-out (`opt_out on|off`): excludes all `similar_user` recommendations while retaining public `cooccur` recommendations.
- Search-history privacy isolation: `retention_policies["search-history"].query_text_enabled` defaults strictly to `false`; `search <query>` increments anonymized event count without storing raw query text.

## Commands

- `viewer <name>`
- `opt_out <on|off>`
- `search <query>`
- `add_rec <object_id> <reason>`
- `feed`
- `policy`
- `quit`
