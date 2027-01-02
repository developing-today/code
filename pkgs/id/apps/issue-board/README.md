# Issue Board

Multi-platform Roc issue & project tracker (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Kanban columns (`backlog`, `todo`, `in_progress`, `review`, `done`) with strict adjacent-step transition enforcement.
- Multi-blocker hard dependency DAG (`blocks` / `parent`) rejecting self-loops, 2-node, and N-node transitive cycles while permitting soft `relates_to` links.
- Labels, priorities, sprint filter, immutable audit count, and role-based edit guards.
- Composable `id-layout` sidebar + Kanban board rendered as Semantic JSON v1.
- Escape-free `roc-stdio` line protocol (`create`, `move`, `link`, `board`, `quit`).
- Arcade challenge mode: five deterministic, escalating triage rounds with 3 lives, streak scoring, paid hints, and win/lose grades, driven from the state-appropriate HUD `Buttons: [...]` row, the text box, or the terminal. Button labels dispatch exactly as typed; capitalization and brackets are tolerated (`Challenge`, `[Challenge]`, and `challenge` are the same verb), and extra words never act (`quit junk` does not exit, `answer 3 junk` does not score).

## Arcade Challenge Mode

`challenge` (or `play`) starts a five-round campaign over the tracker's own domain. The view always shows a goal/score/round/lives/streak HUD, the current question and choices, a literal state-appropriate `Buttons: [...]` row (idle `Buttons: [Challenge] [Help]`; playing `Buttons: [1] [2] [3] [4] [Hint] [Help]`; round cleared `Buttons: [Next] [Help]`; won/lost `Buttons: [Next] [Challenge] [Help]`), and declared semantic buttons, so host default controls, a text box, and a Quake-style terminal all drive the same commands. The world/JSON update also accepts `{"kind":"Challenge"|"Play"|"Hint"|"Next"|"Lab"}` (kind is case-insensitive), `{"kind":"Answer","answer":<1-4>}`, `{"kind":"Command","text":"<line>"}`, and plain-text challenge lines.

| Command                        | Effect                                                                                                                                                                                         |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `challenge` / `play`           | Start level 1 (re-shows the current round if one is already running; restarts after a win/loss)                                                                                                |
| `answer <1-4>` or bare `1`-`4` | Answer the current round; invalid picks cost nothing                                                                                                                                           |
| `hint`                         | Reveal the round's hint for −30 points, once per round (repeats are free; score may go negative)                                                                                               |
| `next`                         | After a cleared round: the next, harder round. After a campaign win: harder level + 1 (ids/story points scale, score/lives reset). After a loss: retry the same level. Mid-round it is refused |
| `quit` / `lab`                 | Exit the challenge back to the tracker (idle `quit` still replies `BYE`)                                                                                                                       |
| `help`                         | Challenge commands while playing; the legacy command list when idle                                                                                                                            |

Rules: 3 lives for the whole campaign — a wrong answer costs a life, resets the streak, and retries the same question, with a `DANGER: last life!` warning at 1 life. A correct answer scores `100 + 50·(round−1) + 25·streak + 50·(level−1)`. Clearing round 5 wins (grades S ≥ 1100, A ≥ 900, B ≥ 700, C ≥ 500, else D; a perfect level-1 run scores 1250 = S); losing the last life loses (grade capped at C). Tracker commands (`create`, `move`, `link`, `board`) keep working during a challenge, and challenge play never touches issues, edges, `records`, or the audit count. Snapshots gain an additive `"challenge"` field (including the seed rotation) only while a challenge is non-idle, so ordinary idle snapshots are byte-identical to the legacy `JIR1` format and legacy snapshots restore idle. Restored challenge fields are clamped to reachable states (round/lives/streak/best/hints caps, score capped at the maximum earnable for the rounds cleared minus hint costs, level capped), so a tampered snapshot cannot forge an unreachable score or overflow-sized fields.

The five rounds cover, in escalating order: an adjacent status transition, priority triage, which blocker holds a release, remaining story points, and a combined blocker/transition/cycle puzzle. Issue ids and story points scale with the level, and the option order rotates by `(seed + level - 1) % 4`, so a memorized answer sequence from one seed or level does not replay verbatim on the next.

## Manifest Contract (`app.toml`)

- **App ID / Name / Version**: `issue-board` (`name = "Issue Board"`, `version = "0.1.0"`), genres `social`, `collaboration` (`primary_genre = "social"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/issue-board"`, `wasm_bundle = "web/issue-board-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["issues", "graph.get", "graph.query", "layout.self", "hints.suggest", "activity.recent", "search.atlas"]` (`app.toml:22-23`). At runtime, `wants` (`core/App.roc:1113-1114`) wraps `id_raw_wants` (`L1116-1122`) with `OptionalCap.filter_wants_caps(m.refused_caps, ...)` and calls `board_host_wants_json("")` (`L1697-1701`), subscribing to `["issues"]` and requesting `hints.suggest`, `graph.query`, `activity.recent`, and `search.atlas` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), while `layout.self` authorizes composable `id-layout` rendering (`graph.get` is declared in `app.toml:23` but not emitted by `board_host_wants_json`).

## Build & Verification

- Pure tests (`20` col-0 inline `expect` assertions in `core/App.roc` `L1288–1829` across `1,844` lines, including `OptionalCap` runtime refusal, graph export/transclusion, challenge win/lose to completion, level-2 option rotation, button-label/case/bracket dispatch, strict arity, hint/`next`, snapshot round-trip, and tampered-snapshot clamping): `nix develop ./pkgs/id --command roc test pkgs/id/apps/issue-board/core/main.roc`
- Build targets (from the repository root):
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/issue-board/program/build.sh` → `program/issue-board.wasm`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/issue-board/web/build.sh` → `web/issue-board-web.wasm`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/issue-board/stdio/build.sh` → `stdio/issue-board-stdio`
  - `python3 -I pkgs/id/scripts/roc_app_census.py --check --app issue-board`

## Host ABI & Platform Contract

`issue-board` targets all 8 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["issues", "graph.get", "graph.query", "layout.self", "hints.suggest", "activity.recent", "search.atlas"]`, and `[interfaces.web]` `mode = "adapter"` on route `/issue-board` (`wasm_bundle = "web/issue-board-web.wasm"`).

- **`roc-world` host (`program/main.roc:10` -> `App.program` at `core/App.roc:95-105`):** targets the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1; 16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host (`web/main.roc:10` -> `App.program` at `core/App.roc:95-105`):** exports the WASM32 linear-memory ABI (14 `web_*` exports + `memory`, `web_abi_version() -> 1`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host (`stdio/main.roc:10` -> `App.stdio_program` at `core/App.roc:107-112`):** binds to the newline-delimited stdin/stdout host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- The default [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) response (`wants` at `core/App.roc:1113-1114` filtering `id_raw_wants` / `board_host_wants_json("")` at `L1116-1122, L1697-1701` via `OptionalCap.filter_wants_caps`) subscribes to `["issues"]` and requests `hints.suggest`, `graph.query`, `activity.recent`, and `search.atlas` (`graph.get` is declared in `app.toml:23` without a runtime request).

### Local replay

To start without the `issues` stream, pass the reserved unsigned seed
`18446744073709551615` (`U64` maximum) at launch. In JavaScript, use
`18446744073709551615n`. The app accepts the same participant inputs
and asks for no subscriptions or requests, including before the first input.
Only local saves include `"local_only":1`. Restoring one keeps the stream
off. Existing `JIR1` saves and other seeds retain the default subscription.

### Manifest (`app.toml`) Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,844 lines, 20 col-0 `expect` checks at `L1288–1829`, `program` at `L95–105`, `stdio_program` at `L107–112`, `wants` at `L1113–1114` wrapping `id_raw_wants` at `L1116–1122` and `board_host_wants_json` at `L1697–1701`, `records` at `L1124–1131`, `snapshot` at `L1142–1143`, `restore` at `L1159–1160`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`), and standalone build scripts (`program/build.sh:9`, `web/build.sh:9`, `stdio/build.sh:9`), audited `2027-01-02T17:17:00Z` / `2027-01-02T11:17:00-06:00` at `fa7052e9f50c` by `Gemini (executing runtime only exposes the generic name Gemini)` (seed `Gemini|2027-01-02T17:17:00Z`; `compiled_by_producer: false`):

| Field                                       | Declared in `app.toml`                                                                                                 | Verified Source & Notes                                                                                                                                                                                                                                                               |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `issue-board` / `Issue Board` / `0.1.0`                                                                                | `app.toml:2-4`, [`core/App.roc`](core/App.roc) (`stdio_reply: "READY issue-board"` at `L129`)                                                                                                                                                                                         |
| `[app].primary_genre` / `genres`            | `social` / `["social", "collaboration"]`                                                                               | `app.toml:6-7`                                                                                                                                                                                                                                                                        |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                               | `app.toml:10-11`, [`program/main.roc`](program/main.roc) (`L10`), [`program/build.sh`](program/build.sh) (`issue-board.wasm`)                                                                                                                                                         |
| `[interfaces.web].mode` / `route`           | `adapter` / `/issue-board`                                                                                             | `app.toml:14-15`, [`web/main.roc`](web/main.roc) (`L10`), [`web/build.sh`](web/build.sh) (`issue-board-web.wasm`)                                                                                                                                                                     |
| `[platforms].supported`                     | 8 targets (`roc-world`..`roc-ssh`)                                                                                     | `app.toml:18`, [`stdio/main.roc`](stdio/main.roc) (`L10`), [`stdio/build.sh`](stdio/build.sh) (`issue-board-stdio` at `L9`)                                                                                                                                                           |
| `[platforms].default_surface` / `line_mode` | `semantic` / `true`                                                                                                    | `app.toml:19-20`, Semantic JSON v1 (`Ui.render_json` `L1108`) + escape-free stdio CLI                                                                                                                                                                                                 |
| `[platforms].purity` / `permissions`        | `impure` / `["issues", "graph.get", "graph.query", "layout.self", "hints.suggest", "activity.recent", "search.atlas"]` | `app.toml:22-23`; `wants` (`L1113-1114`) filters `board_host_wants_json("")` (`L1697-1701`) subscribing to `issues` and requesting `hints.suggest`, `graph.query`, `activity.recent`, `search.atlas`; `layout.self` covers `id-layout`; `graph.get` is declared but unused at runtime |

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`). Flat `r3` Drive patch-series publication and verification follow the [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md).
