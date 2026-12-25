# Domino Topple

Build a chain reaction that knocks down every flag (`F`) on a seeded course. The starter domino (`S`) stands somewhere in the middle, facing the direction shown above the board.

**GOAL:** knock down every flag with one chain — fewer pieces and a single tip score best. **DANGER:** rocks (`#`) and edges stop the chain; if it dies with a flag standing, the course is lost.

`w`/`a`/`s`/`d` move the cursor (`>`); the word aliases `up`/`left`/`down`/`right`, uppercase/mixed-case forms, and bracketed button tokens (`[down]`, `[next]`, …) all canonicalise to the same commands before anything is recorded. `f` (or `place`/`cycle`) lays a piece on an open square and pressing it again changes the piece: domino (`D`), turner (`/` or `\`), fork (`Y`), ball (`o`), then back to open; `1`–`5` (or `domino`/`slash`/`backslash`/`fork`/`ball`) lay that piece in one press. `c` (or `clear`) clears the piece under the cursor; `z` (or `clear-all`) lifts every placed piece back into the box. `x` (or `tip`) tips the starter; after that the chain runs on its own, one beat every 200 ms (in the terminal, enter `tick` for one beat while running), and building inputs are refused until it ends. `retry` — while running or after either ending — restores the exact pre-tip setup so you can adjust it instead of rebuilding; `reset` deals the same course fresh at the same difficulty. No control is silent: every refusal (edge of course, rock/flag/starter square, empty box, same piece twice, level locked, `next` mid-course, unknown command, full tape, …) leaves the state and tape untouched and explains itself on a `Notice:` line. The view shows GOAL/DANGER, the live score, pieces used of budget, flags down of total, tips spent, a state hint, and a declared verbatim button row for the default-controls deck — every bracketed token is a command exactly as typed, and the row only offers live moves: building shows `Buttons: [up] [down] [left] [right] [1] [2] [3] [4] [5] [f] [x] [v] [reset]` (`[v]` only before the first input, `[c] [z]` added once a piece is placed), running shows `Buttons: [tick] [retry] [reset]`, a win shows `Buttons: [next] [retry] [reset]`, and a loss shows `Buttons: [retry] [next] [reset]`. The text box and Quake terminal accept the same commands.

A falling piece lands on the next square two beats later. A domino falls on the same way, a turner bends the chain a quarter turn as a mirror of its shape would, and a fork splits it both ways sideways. A ball starts rolling and moves one square a beat until a rock, an edge, a stopped ball or a standing piece stops it; it tips the piece it runs into. Rocks (`#`) stop everything. A falling piece or a rolling ball that reaches a flag knocks it down (`f`). Knock down every flag to win; if the chain dies first, the course is lost.

A new game starts on **Normal** (`difficulty = 2`) using `seed % 90` (`seed_count = 90`). Lowercase `v` before the first accepted input (`path == ""`) cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) is 12 by 8 with 2 flags, 4 rocks and 16 pieces; Normal (`2`) is 16 by 10 with 3 flags, 8 rocks and 24 pieces; Hard (`3`) is 20 by 12 with 4 flags, 12 rocks and 30 pieces. Flags stand at least three steps from the starter and rocks never touch a flag or the starter.

Scoring scales with level so escalation pays: a win scores a base of 600/1000/1500 (Easy/Normal/Hard) plus 10/20/30 for every piece left unused, minus 100 for every tip after the first (retry restores your setup, but it is not free), floored at 100; otherwise each downed flag is worth 50/100/150. A finished course also grades: `S` first-tip win using at most half the box, `A` at most three quarters, `B` any other win, `C` a loss that downed a flag, `D` a loss that downed none. The ending banner shows grade and final score (and, on a loss, how many flags were still standing). Once the run ends, `n` (or `next`) deals the next course (`seed + 1`, wrapping after 90): after a **win** one level harder (Normal → Hard, capped at Hard — `v` at the fresh course can cycle back down), after a **loss** at the same level; `next` is refused mid-course, but opens if 900 accepted inputs (`max_path = 900`) fill the tape. `v` also answers to `level`/`difficulty`.

## State, Records, Wants, and Snapshots

- **Snapshots:** `snapshot` emits `DT1<seed+10><difficulty><path>` (3-byte prefix `DT1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 accepted input/beat bytes (canonical keys only — aliases, case and brackets normalize before recording; `z` records a clear-all, `r` is the retry marker that remembers a spent tip so a restored game cannot shed the retry penalty, while `next`/`reset` start a fresh header) where `.` encodes a running beat; the refusal `msg` is the one field not carried, since the tape records accepted inputs only; length `6..=906`). `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`.
- **Records:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `flags`, `pieces` (placed pieces while building, pieces tipped once running), `ticks`, `grade`, `tries`, and `app_result` (`app_id: "domino-topple"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`).
- **Wants:** `wants` subscribes to `time.tick:200` via `RocCap.beat_subscription` only while `running` is true and `phase == "in_progress"`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "domino-topple"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/domino-topple`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`):

| Platform       | Entrypoint         | Build script            | Output                       |
| -------------- | ------------------ | ----------------------- | ---------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/domino-topple.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/domino-topple-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/domino-topple-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text board. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
