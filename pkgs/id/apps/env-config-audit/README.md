# Env & Config Audit Workbench

Inspect, lint, compare, secret-scan, and sanitize `.env` configuration files across named environments locally with zero network calls and zero permissions.

## Manifest and capabilities

Declared in `app.toml`:

- `id`: `"env-config-audit"`, `route`: `"/env-config-audit"`, `mode`: `"adapter"`
- `supported`: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- `default_surface`: `"semantic"`, `line_mode`: `true`, `wasm_bundle`: `"web/env-config-audit-web.wasm"`
- `purity`: `"pure"`, `permissions`: `[]` (`wants` returns `"{}"`)

## Commands

- `env <name>` — switch to or create a named environment (default: `default`)
- `add <KEY=VAL>` — ingest one or more `.env` lines (`export ` prefix, single/double quotes, escape sequences, inline `#` comments, duplicate-key tracking, identifier lint)
- `set <KEY> <VAL>` — set or update a key cleanly in the active environment
- `del <KEY>` — remove a key from the active environment
- `list` — display active environment entries with line numbers and secret redaction
- `lint` — report duplicate keys with line numbers and invalid identifier names (`[A-Za-z_][A-Za-z0-9_]*`)
- `diff <envA> <envB>` — compare missing, extra, and changed keys across environments (secret values redacted)
- `scan` — scan for AWS access keys (`AKIA...`), GitHub tokens (`ghp_`, `github_pat_`), PEM private keys, Slack/Stripe tokens (`xoxb-`, `sk_live_`), DB URLs with embedded passwords, and high-entropy secrets
- `template` — emit a sanitized `.env.example` with secret values replaced by `<REDACTED>`
- `save <name>` / `load <name>` / `presets` / `unsave <name>` / `history` / `pin` / `unpin` — manage `id.workspace/v1` snapshots, `id-graph` proposals, and `id.backup/v2` BLAKE3 manifests
- `clear` / `example` / `reset` / `help`

## Input Limits and Snapshots

Each command accepts up to 4,096 UTF-8 bytes. Environments are capped at 8, entries per environment at 128, saved presets at 16, command history at 16, and snapshots at 65,536 bytes (`max_snapshot_bytes = 65536`). `snapshot` returns `""` for the clean initial state (`rev == 0`, not pinned, empty presets and entries) and `id.workspace/v1` JSON otherwise. Corrupt or oversized snapshots fail closed to the clean initial state.

## Records Schema

`records` emits JSON with 9 top-level keys: `app_id`, `message`, `ok`, `lines`, `workspace_schema` (`"id.workspace/v1"`), `persistence_hint` (`"ephemeral"` when clean), `workspace_export` (`schema`, `app_id`, `rev`, `pinned`, `preset_count`, `history_count`, `presets`, `history`), `graph_proposal`, and `backup_manifest`.

## Hosts and checks

Each host uses the same pure Roc program (`core/App.roc`, 31 inline `expect` tests) and requests no permissions. From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/env-config-audit/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/env-config-audit/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/env-config-audit/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/env-config-audit/stdio/build.sh
```

Build outputs: `program/env-config-audit.wasm`, `web/env-config-audit-web.wasm`, and `stdio/env-config-audit-stdio`.
