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
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["issues", "layout.self"]` (`core/App.roc` `wants` normally subscribes to `["issues"]` with empty `requests` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), and `layout.self` authorizes composable `id-layout` self-layout rendering)

## Build & Verification

- Pure tests (inline `expect` assertions in `core/App.roc`, including challenge win/lose to completion, level-2 option rotation, button-label/case/bracket dispatch, strict arity, hint/`next`, snapshot round-trip, and tampered-snapshot clamping): `roc test core/main.roc`
- Build targets:
  - `bash program/build.sh` → `program/issue-board.wasm`
  - `bash web/build.sh` → `web/issue-board-web.wasm`
  - `bash stdio/build.sh` → `stdio/issue-board`

## Host ABI & Platform Contract

`issue-board` targets all 8 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "impure"`, `permissions = ["issues", "layout.self"]`, and `[interfaces.web]` `mode = "adapter"` on route `/issue-board` (`wasm_bundle = "web/issue-board-web.wasm"`).

- **`roc-world` host (`program/main.roc` -> `App.program`):** targets the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host (`web/main.roc` -> `App.program`):** exports the WASM32 linear-memory ABI specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host (`stdio/main.roc` -> `App.stdio_program`):** binds to the newline-delimited stdin/stdout host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- The default [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) response is `{"v":1,"subscribe":["issues"],"requests":[]}`.

### Local replay

To start without the `issues` stream, pass the reserved unsigned seed
`18446744073709551615` (`U64` maximum) at launch. In JavaScript, use
`18446744073709551615n`. The app accepts the same participant inputs
and asks for no subscriptions or requests, including before the first input.
Only local saves include `"local_only":1`. Restoring one keeps the stream
off. Existing `JIR1` saves and other seeds retain the default subscription.
