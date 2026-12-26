# Jira Tracker

Multi-platform Roc issue & project tracker (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Kanban columns (`backlog`, `todo`, `in_progress`, `review`, `done`) with strict adjacent-step transition enforcement.
- Multi-blocker hard dependency DAG (`blocks` / `parent`) rejecting self-loops, 2-node, and N-node transitive cycles while permitting soft `relates_to` links.
- Labels, priorities, sprint filter, immutable audit count, and role-based edit guards.
- Composable `id-layout` sidebar + Kanban board rendered as Semantic JSON v1.
- Escape-free `roc-stdio` line protocol (`create`, `move`, `link`, `board`, `quit`).
- Arcade challenge mode: five deterministic, escalating triage rounds with 3 lives, streak scoring, paid hints, and win/lose grades, driven from the HUD button row (`[Challenge] [Hint] [Next] [Help]`), the text box, or the terminal.

## Arcade Challenge Mode

`challenge` (or `play`) starts a five-round campaign over the tracker's own domain. The view always shows a goal/score/round/lives/streak HUD, the current question and choices, a literal `[Challenge] [Hint] [Next] [Help]` row, and declared semantic buttons with those labels, so host default controls, a text box, and a Quake-style terminal all drive the same commands. The world/JSON update also accepts `{"kind":"Challenge"|"Play"|"Hint"|"Next"|"Lab"}`, `{"kind":"Answer","answer":<1-4>}`, `{"kind":"Command","text":"<line>"}`, and plain-text challenge lines.

| Command | Effect |
| --- | --- |
| `challenge` / `play` | Start level 1 (re-shows the current round if one is already running; restarts after a win/loss) |
| `answer <1-4>` or bare `1`-`4` | Answer the current round; invalid picks cost nothing |
| `hint` | Reveal the round's hint for −30 points, once per round (repeats are free; score may go negative) |
| `next` | After a cleared round: the next, harder round. After a campaign win: harder level + 1 (ids/story points scale, score/lives reset). After a loss: retry the same level. Mid-round it is refused |
| `quit` / `lab` | Exit the challenge back to the tracker (idle `quit` still replies `BYE`) |
| `help` | Challenge commands while playing; the legacy command list when idle |

Rules: 3 lives for the whole campaign — a wrong answer costs a life, resets the streak, and retries the same question, with a `DANGER: last life!` warning at 1 life. A correct answer scores `100 + 50·(round−1) + 25·streak + 50·(level−1)`. Clearing round 5 wins (grades S ≥ 1100, A ≥ 900, B ≥ 700, C ≥ 500, else D; a perfect level-1 run scores 1250 = S); losing the last life loses (grade capped at C). Tracker commands (`create`, `move`, `link`, `board`) keep working during a challenge, and challenge play never touches issues, edges, `records`, or the audit count. Snapshots gain an additive `"challenge"` field only while a challenge is non-idle, so idle snapshots are byte-identical to the legacy `JIR1` format and legacy snapshots restore idle.

Level-1 rounds (answers in bold):

1. `ISS-101` is `in_progress` — only adjacent forward step? backlog / todo / **review (3)** / done
2. Triage first among critical/todo, low/review, medium/backlog, high/done? **`ISS-201` (1)** / `ISS-202` / `ISS-203` / `ISS-204`
3. `ISS-301` (done) blocks `ISS-302` (in_progress) blocks `ISS-303` (release, todo) — what blocks the release? `ISS-301` / **`ISS-302` (2)** / `ISS-303` / nothing
4. Sprint points 3, 5, 8, 2 with the 5 done — points remaining? **13 (1)** / 18 / 10 / 8
5. `ISS-501` (critical, review) blocks `ISS-502` (high, todo), `ISS-503` relates_to `ISS-502` — correct next move? skip `ISS-502` to done / **move `ISS-501` review → done (2)** / finish `ISS-503` first / link `ISS-502` blocks `ISS-501`

## Manifest Contract (`app.toml`)

- **App ID / Version**: `jira` (`0.1.0`), genres `social`, `collaboration` (`primary_genre = "social"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"` (`core/App.roc` core logic, `program/main.roc` world entry)
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/jira"`, `wasm_bundle = "web/jira-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "impure"`, `permissions = ["issues", "layout.self"]` (`core/App.roc` `wants` subscribes to `["issues"]` with empty `requests`, and `layout.self` authorizes composable `id-layout` self-layout rendering)

## Build & Verification

- Pure tests (`11` inline `expect` assertions in `core/App.roc`, including challenge win/lose to completion, hint/`next`, and snapshot round-trip): `roc test core/main.roc`
- Build targets:
  - `bash program/build.sh` → `program/jira.wasm`
  - `bash web/build.sh` → `web/jira-web.wasm`
  - `bash stdio/build.sh` → `stdio/jira`
