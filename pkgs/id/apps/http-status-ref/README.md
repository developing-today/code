# HTTP Status & Header Reference

Look up HTTP status codes and common headers without a network connection. `status 404` reads "404 Not Found, client error, retrying unchanged is pointless", and `header Cache-Control: max-age=60` explains a 60-second freshness lifetime.

## Manifest & Platforms

Declared in [`app.toml`](app.toml):

- **Identity:** `id = "http-status-ref"`, `name = "HTTP Status & Header Reference"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/http-status-ref"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/http-status-ref-web.wasm"`)
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`; no network or filesystem access; [`core/App.roc`](core/App.roc) lines 31–32 declare `wants = |_model| "{}"`; 99 inline `expect` checks in `core/App.roc`)
- **Build & test:** From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/http-status-ref/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/http-status-ref/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/http-status-ref/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/http-status-ref/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/http-status-ref/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/http-status-ref/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/http-status-ref/stdio/build.sh
node pkgs/id/apps/http-status-ref/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app http-status-ref
```

## Commands & Input Limits

Commands are single-line inputs up to **200 UTF-8 bytes** (`Commands.read(raw, 200)`). Multi-line input, oversized input, or invalid arguments set `ok = false`, explain what to type instead, and preserve the previous result. Command words are case-insensitive and may be typed with button brackets (`[Play]`, `[status] 404`); extra words never act (`reset junk`, `hint junk`, `answer 2 junk` are all refused with an explanation).

- `status <code>` — looks up a three-digit status code (`100`–`599`), returning its reason phrase, class, retry advice, meaning, default cacheability, and an example status line. Unregistered codes in range (for example, `418`) return an error with a class-list hint (such as `codes 4xx`).
- `codes <class>` — lists registered codes in one class. Accepts either `1`–`5` or `1xx`–`5xx`, case-insensitively (`codes 3` and `codes 3XX` are equivalent).
- `header <name>` or `header <name>: <value>` — explains one of the 17 built-in headers. Header names match case-insensitively and a trailing colon is optional.
- `example` (or `try an example`) — runs `status 404`.
- `reset` — resets to the initial empty state (`init(0)`); refused while a challenge is running, so it cannot wipe a live score — `quit` first.
- `help` — displays usage guidance while keeping the current result.

## Challenge Mode

`play` starts a deterministic status-code quiz drawn from the reference table: three campaigns of six rounds, each harder than the last (classes and everyday codes, then easily confused pairs like 401/403 and 502/504, then obscure codes like 425, 421 and 511). Campaigns beyond the third reuse the hardest question set in a rotated order (rotating further each campaign) with the campaign counter still rising, so endless play is not an identical replay.

- You have **3 lives**; a wrong answer costs one. Finish all six rounds with **5+ correct** to win the campaign; running out of lives, or finishing below five correct, loses it. Grades run S (6/6, no hints) through F.
- Correct answers score 100 plus bonuses for later rounds, harder campaigns and streaks. `hint` shows the round's hint for 30 points, once per round, and is refused until the score can pay for it — a hint is never free. The goal line (5+ correct in 6, 3 wrong answers lose) is shown every round, with `DANGER: last life!` and `FINAL ROUND` warnings.
- Answer with `answer <n>` or a bare `1`–`4`. Answers are final: `undo` is recognized but always refused, because the verdict already revealed the correct option — taking an answer back would refund lives, score and information, and could resurrect a finished campaign. `next` starts the next, harder campaign and is refused mid-challenge; `play` restarts at campaign 1 after a win/loss (or from the reference) and is refused mid-challenge so it cannot wipe a live game; `quit` returns to the reference. After a win or loss, `next`/`play`/`quit`/`example` all remain available — no dead end.
- Reference lookups (`status`, `codes`, `header`, `example`) are refused mid-challenge so the table cannot be used to cheat, and mid-challenge `help` only restates the goal and controls; after a win or loss a lookup clears the finished challenge and answers normally.
- The view ends with a state-appropriate `Buttons: [...]` row whose every label dispatches exactly as typed: `Buttons: [Play] [Example] [Help]` in the reference, `Buttons: [1] [2] [3] [4] [Quit]` while playing (with `[Hint]` added only when the score can pay for it and the round's hint is unused), and `Buttons: [Next] [Play] [Quit] [Example]` after a win or loss.

## Supported Headers & Value Parsing

The 17 built-in headers are:

- **Caching & validators:** `Cache-Control`, `Retry-After`, `ETag`, `Last-Modified`, `If-None-Match`, `If-Modified-Since`, `Expires`, `Age`, `Vary`
- **Redirects & representation:** `Location`, `Content-Type`, `Content-Length`, `Content-Encoding`
- **Negotiation, auth & state:** `Allow`, `WWW-Authenticate`, `Authorization`, `Set-Cookie`

Value parsing is performed for `Cache-Control` (directive breakdown), `Retry-After` (non-negative integer seconds or HTTP-date), `Age` (non-negative integer seconds), and `Content-Length` (non-negative integer byte count).

## Default Cacheability & Persistence

- Summaries follow RFC 9110 and the IANA HTTP Status Code Registry. The 12 heuristically cacheable codes (RFC 9110 section 15.1) are `200`, `203`, `204`, `206`, `300`, `301`, `308`, `404`, `405`, `410`, `414`, and `501`.
- `snapshot` emits the canonical command form: `status <code>`, `codes <digit>xx`, `header <CanonicalName>`, or `header <CanonicalName>: <value>` (or `""` before any lookup). `restore` replays only strings prefixed with `status `, `header `, or `codes `, falling back to `init(0)` on unrecognized input; legacy snapshots restore with the challenge off. While a challenge runs (or after it finishes), `snapshot` instead emits an `hsq1 ...` form carrying the game fields plus a length-prefixed payload (message, previous message, and the legacy utility snapshot), so a mid-challenge snapshot restores the exact model. `restore` validates that form against states play can actually reach (bounded fields, lives/correct/round in agreement, a score the answers and hints could have produced, guarded subtractions so tampered fields cannot underflow); forged or tampered snapshots — inflated scores, impossible lives, out-of-range rounds — restore as `init(0)`, and snapshot text typed as a command is refused.
- **Records (`core/App.roc:55-56`):** `records = |model| Panel.records(panel(model))` delegates to [`Panel.records`](../../packages/id-app-kit/Panel.roc) (`Panel.roc:189-190, 202-227`), emitting JSON with `app_id` (`"http-status-ref"`), `message` (`Str`), `ok` (`Bool`), and `lines` (`List(Str)`), with a `"{}"` fallback if JSON encoding fails.
- **Status-wrapped snapshots (`core/App.roc:17`):** `program = Panel.keep_status(...)` (`Panel.roc:154-200`) appends `\n#status <1|0> <escaped_message>` to `program.snapshot` so `restore` preserves `message` and `ok` whenever the inner snapshot body round-trips cleanly, while remaining backward-compatible with legacy snapshots lacking `#status`.

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,137 lines, 99 col-0 `expect` checks at `L1021–1137`, `program` at `L17`, `stdio_program` at `L24`, `wants = |_model| "{}"` at `L32`, `records` at `L56`, `app_id` at `L177`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`), and standalone build scripts (re-audited `2027-01-01T23:23:16Z` / `2027-01-01T17:23:16-06:00` at `26ef4abdf4` by `Gemini`, seed `Gemini|2027-01-01T23:23:16Z`; 0 manifest/source drift):

| Field                                       | Declared value                                                                                            | Verified source                                                                                                                                                |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `http-status-ref` / `HTTP Status & Header Reference` / `0.1.0`                                            | `app.toml:2-4`, `core/App.roc:176-177` (`title`, `app_id`)                                                                                                     |
| `[app].description`                         | Look up HTTP status codes and common headers offline, with retry and caching advice.                      | `app.toml:5`                                                                                                                                                   |
| `[app].primary_genre` / `genres`            | `productivity` / `["productivity", "dev-tool"]`                                                           | `app.toml:6-7`                                                                                                                                                 |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                  | `app.toml:10-11`, [`program/main.roc`](program/main.roc) (`App.program`, `core/App.roc:7-17`), [`program/build.sh`](program/build.sh) (`http-status-ref.wasm`) |
| `[interfaces.web].mode` / `route`           | `adapter` / `/http-status-ref`                                                                            | `app.toml:14-15`, [`web/main.roc`](web/main.roc) (`App.program`)                                                                                               |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `app.toml:18` (8 platforms)                                                                                                                                    |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                       | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`App.stdio_program`, `core/App.roc:19-28`), [`stdio/build.sh`](stdio/build.sh) (`http-status-ref-stdio`) |
| `[platforms].wasm_bundle`                   | `web/http-status-ref-web.wasm`                                                                            | `app.toml:21`, [`web/build.sh`](web/build.sh) (`--output=http-status-ref-web.wasm`)                                                                            |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                             | `app.toml:22-23`, `wants = \|_model\| "{}"` at `core/App.roc:31-32` (`99` inline `expect` checks)                                                              |

### Manifest (app.toml) Audit

- **Audit run:** `2027-01-02T05:22:06Z` / `2027-01-01T23:22:06-06:00` (`base_sha` `096c3a694e8890db8014447e3d0e8cc46c235b59`; model: `Gemini (executing runtime exposes only the generic model name Gemini)`)
- **Manifest (`app.toml`, parsed via `tomllib.loads`):** `id = "http-status-ref"`, `name = "HTTP Status & Header Reference"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/http-status-ref"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/http-status-ref-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source & entrypoint parity (`core/App.roc`, 1,137 lines):** `program` (`L17`, wrapped via `Panel.keep_status`), `stdio_program` (`L24`), `wants` (`L31-32`, `wants = |_model| "{}"`), `layout` (`L40-41`), `records` (`L55-56`), `app_id = "http-status-ref"` (`L177`), `snapshot` (`L560`), `restore` (`L629`), `99` inline `expect` checks. Platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) and standalone build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) all match.
- **Drift status:** Zero manifest/source drift.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`, `core/App.roc:7-17`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, `core/App.roc:7-17`) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`, `core/App.roc:19-28`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform (built as `x64musl` by `stdio/build.sh`)
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol))**:
  [`core/App.roc`](core/App.roc) (lines 31–32) implements `wants = |_model| "{}"`,
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py); flat `r3` patch-series handoff follows the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) plus manual `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) plus manual `workflow_dispatch`.
