# HTTP Request Craft

Compose HTTP requests offline, validate RFC 9110 syntax and security conflicts, generate shell-safe `curl`, `httpie`, and JavaScript `fetch()` code snippets, and organize saved Postman-style request collections with zero network calls and zero permissions.

## Commands

- `method <GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS>` — set HTTP method
- `url <url>` — set target `http://` or `https://` URL
- `param <key> <val>` / `del-param <key>` — manage RFC 3986 percent-encoded query parameters
- `header <Name> <Value>` / `del-header <Name>` — manage HTTP headers (case-insensitive deletion)
- `auth bearer <token-placeholder>` / `auth basic <user>` / `auth clear` — configure authorization placeholders
- `body <raw>` — set raw request body
- `show` — inspect composed URL, headers, auth, and body
- `validate` / `lint` — RFC 9110 syntax & conflict validator (invalid method/URL, CR/LF header injection, invalid `tchar` header names, `GET`/`HEAD` with non-empty body, duplicate `Host`/`Content-Length`, insecure `Authorization` over non-loopback `http://`, missing `Content-Type` with body)
- `curl` / `httpie` / `fetch` — generate shell-escaped cURL, HTTPie, and JS `fetch()` code
- `save <name>` / `load <name>` / `presets` (`collection`) / `unsave <name>` / `history` / `pin` / `unpin` — manage saved request collections, `id.workspace/v1` snapshots, `id-graph` proposals, and `id.backup/v2` BLAKE3 manifests
- `clear` / `example` / `reset` / `help`

## Input Limits

Each command accepts up to 4,096 UTF-8 bytes. Query parameters and headers are each capped at 64, saved requests in collection at 16, and command history at 16.

## Hosts and checks

Each host uses the same pure Roc program and requests no permissions.

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/http-request-craft/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/http-request-craft/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/http-request-craft/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/http-request-craft/stdio/build.sh
```

## Manifest metadata

`app.toml` declares `[app]` (`id = "http-request-craft"`, `name = "HTTP Request Craft"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/http-request-craft"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/http-request-craft-web.wasm"`). In `core/App.roc`, `wants = |_model| "{}"` and 56 inline `expect` checks verify request composition, RFC 9110 validation, code generation, and full winning/losing challenge campaigns.

## Challenge mode

Type `play` for an 8-round arcade challenge over this tool's subject
matter: guess the exact whole-number answer (`guess <n>` or a bare
number; `+`/`-`/`up`/`down` move the pick, `guess` commits it), three
tries a round (only two from round 5), three lives a campaign, streaks
and surviving lives raise the award, and the score earns an S-F grade
in every state (a scoreless loss is F, 300+ on a loss is D). The seed varies the questions, and only winning escalates:
`next` after a win starts a harder campaign (fewer lives, shifted
questions), while `next` after a loss retries the same campaign. One
`hint` a round adds 15 debt (capped at 30, paid from the next correct
award, and never forgiven: debt survives losing a life, `quit`,
`next`/`play`, `reset`, and snapshots); hints are qualitative and
never state figures. `score` shows progress, `quit` abandons a live
campaign as a recorded loss (or returns to the tool from a finished
one), and finished campaigns mint nothing. The tool — `example`
included — and `reset` are paused during a live round; `reset`
afterwards clears the workspace but preserves the seed, escalation
cycle, and unpaid hint debt. Junk, unknown, and wrong-arity input (tool
and challenge alike) is rejected with a loud `ERROR:` and zero state
change — no try, rev, history, or result movement — a failed round
never reveals its answer, and `GOAL`/`DANGER`/`SCORE:`/`GRADE:` labels
are on screen in every state (idle, live, won, lost). Commands are case-insensitive and may be
typed bracketed. The declared state-aware button row — idle
`Buttons: [example] [play] [score] [help]`, live
`Buttons: [guess] [+] [-] [up] [down] [hint] [score] [quit] [help]`
(`[hint]` drops out once used or capped), finished
`Buttons: [next] [score] [quit] [help]` — drives the same commands from
the default-controls deck, auto text box, or Quake terminal, so a
button-only win is reachable. Challenge state persists in snapshots
(seed/cycle/debt are additive fields after the legacy eight, and the
full-width U64 seed round-trips exactly); legacy
snapshots without a game field restore idle, legacy eight-field games
restore with hint debt and win escalation normalized, inconsistent game
fields are dropped to idle without losing the workspace, and forged
numeric fields clamp to jointly reachable, earnable states (a short
streak caps both score and lives, debt rounds up to a real 0/15/30
step, scores floor to a multiple of 5). Button labels alone play to
completion both ways, as do typed commands.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` via `Panel.keep_status` at `core/App.roc:11-21`) targeting the Wasm32 8-callback Plaza ABI v1
  (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program` via `Panel.keep_status` at `core/App.roc:11-21`) targeting the Web Wasm ABI v1
  (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports
  `web_error_ptr` / `web_error_len`) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:23-32`) targeting the native `x64musl`/`arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: [`core/App.roc`](core/App.roc) lines 109–110
  implement `wants = |_model| "{}"` (verified by `expect wants(init(0)) == "{}"`
  at `core/App.roc:1413`; 56 inline `expect` checks total), emitting no host
  subscriptions or capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).

- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) (`purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:110` and 56 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `1108a4e57a6f`:

- **Identity & routing:** `id = "http-request-craft"`, `name = "HTTP Request Craft"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/http-request-craft"`, `wasm_bundle = "web/http-request-craft-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_model| "{}"` (`core/App.roc:109-110`) with zero host capability requests and `56` inline `expect` assertions (`core/App.roc:1413-2197`); `program/main.roc:10`, `web/main.roc:10`, and `stdio/main.roc:10` bind `App.program` / `App.stdio_program` (`core/App.roc:21`, `core/App.roc:28`) with zero code-level manifest drift.
