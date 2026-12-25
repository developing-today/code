# Env & Config Audit Workbench

Inspect, lint, compare, secret-scan, and sanitize `.env` configuration files across named environments locally with zero network calls and zero permissions.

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

## Input Limits

Each command accepts up to 4,096 UTF-8 bytes. Environments are capped at 8, entries per environment at 128, saved presets at 16, and command history at 16. Corrupt or oversized snapshots fail closed to the clean initial state.

## Hosts and checks

In `app.toml` (`id = "env-config-audit"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/env-config-audit"`), each host uses the same pure Roc program (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` and 31 inline `expect` checks in `core/App.roc`) across all eight declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), with `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/env-config-audit-web.wasm"`.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Challenge mode

Type `play` for an 8-round arcade challenge over this tool's subject
matter: guess the exact whole-number answer (`guess <n>` or a bare
number; `+`/`-` moves the pick, `guess` commits it), three tries a
round, three lives a campaign, `hint` shaves the award, streaks raise
it, `score` shows progress, `quit` leaves, and `next` restarts after a
win or loss. Declared Play/Guess/Hint/Next buttons drive the same
commands from the default-controls deck, auto text box, or Quake
terminal. Challenge state persists in snapshots; legacy snapshots
restore idle.
