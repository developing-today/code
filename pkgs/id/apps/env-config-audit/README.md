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
- `scan [all]` — scan the active environment (or all environments) for AWS access keys (`AKIA...`), GitHub tokens (`ghp_`, `github_pat_`), PEM private keys, Slack/Stripe tokens (`xoxb-`, `sk_live_`), DB URLs with embedded passwords, and high-entropy secrets
- `template` — emit a sanitized `.env.example` with secret values replaced by `<REDACTED>`
- `save <name>` / `load <name>` / `presets` / `unsave <name>` / `history` / `pin` / `unpin` — manage `id.workspace/v1` snapshots, `id-graph` proposals, and `id.backup/v2` BLAKE3 manifests
- `clear` / `example` / `reset` / `help`

## Input Limits

Each command accepts up to 4,096 UTF-8 bytes. Environments are capped at 8, entries per environment at 128, saved presets at 16, and command history at 16. Corrupt or oversized snapshots fail closed to the clean initial state.

## Hosts and checks

In [`app.toml`](app.toml) (`id = "env-config-audit"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/env-config-audit"`), each host uses the same pure Roc program (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` and 49 inline `expect` checks in `core/App.roc`) across all eight declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), with `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/env-config-audit-web.wasm"`.

From the repository root in the pinned `pkgs/id` Nix development shell (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/env-config-audit/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/env-config-audit/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/env-config-audit/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/env-config-audit/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/env-config-audit/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/env-config-audit/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/env-config-audit/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/env-config-audit/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/env-config-audit/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app env-config-audit
```

## Challenge mode

Type `play` for an 8-round arcade challenge over this tool's subject
matter. The numbers in each round are derived from the session seed,
difficulty tier, and campaign shift, so campaigns vary and round 1 is
not a worked example. Guess the exact whole-number answer with
`guess <n>` or a bare number (`+`/`-` moves the pick, `guess` commits
it): three tries a round, three lives a campaign, streaks raise the
award, and the final score earns an S-F grade. `hint` gives a method
(not the arithmetic), at most 2 per round, each adding 15 points of
debt paid out of future awards; there is no undo, and neither `quit`
nor `reset` refunds debt or rerolls the seed, tier, or shift. Failing
a round costs a life and redraws that round with fresh numbers.
Winning escalates the tier for the rematch and losing eases it, in
both cases with new numbers, whether you continue with `next`,
`play`, or quit and return. While a round is live the tool —
`example` included — is locked; `help` and `reset` still work, and
`reset` restarts the campaign with the same setup. Commands are
case-insensitive with a few aliases (`start`, `clue`, `stop`, …)
canonicalised before anything is recorded; extra words and invalid
guesses are rejected with a notice and change nothing. The view
declares state-aware verbatim button rows (`Buttons: play | example |
help`, then `Buttons: guess | hint | + | - | score | quit`, then
`Buttons: next | score | quit`) that drive the same commands from the
default-controls deck, auto text box, or Quake terminal. Challenge
state persists in snapshots (seed/tier/debt/shift as an additive
suffix); legacy snapshots restore with default setup, and forged
values are clamped to reachable states.

## Host ABI & Platform Contracts

- **Canonical ABI & capability specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) ([capability protocol](../../examples/roc-world/ABI.md#capability-protocol)), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI), [roc-stdio/README.md](../../examples/roc-stdio/README.md), and [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) (`wants` capability protocol).
- **Platform bindings**:
  - `program/main.roc` — binds `App.program` (`core/App.roc:17-27`) to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - `web/main.roc` — binds `App.program` (`core/App.roc:17-27`) to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/env-config-audit-web.wasm"`).
  - `stdio/main.roc` — binds `App.stdio_program` (`core/App.roc:29-38`) to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Manifest & capability parity ([`app.toml`](app.toml) vs [`core/App.roc`](core/App.roc))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []` (`app.toml:22-23`).
  - `wants` (`core/App.roc:114-115`) returns `"{}"` unconditionally (`wants = |_model| "{}"`), matching `purity = "pure"` and `permissions = []` in `app.toml:22-23` with zero runtime ABI drift.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `5e8aba6169de`:

- **Identity & routing:** `id = "env-config-audit"`, `name = "Env & Config Audit Workbench"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/env-config-audit"`, `wasm_bundle = "web/env-config-audit-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_model| "{}"` (`core/App.roc:114-115`) with zero host capability requests and `49` inline `expect` assertions (`core/App.roc:1516-2219`); `program/main.roc:10`, `web/main.roc:10`, and `stdio/main.roc:10` bind `App.program` / `App.stdio_program` with zero code-level manifest drift.
