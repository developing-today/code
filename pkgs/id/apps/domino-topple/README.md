# Domino Topple

Build a chain reaction that knocks down every flag (`F`) on a seeded course. The starter domino (`S`) stands somewhere in the middle, facing the direction shown above the board.

**GOAL:** knock down every flag with one chain — fewer pieces and a single tip score best. **DANGER:** rocks (`#`) and edges stop the chain; if it dies with a flag standing, the course is lost.

`w`/`a`/`s`/`d` move the cursor (`>`); the word aliases `up`/`left`/`down`/`right`, uppercase/mixed-case forms, and bracketed button tokens (`[down]`, `[next]`, …) all canonicalise to the same commands before anything is recorded. `f` (or `place`/`cycle`) lays a piece on an open square and pressing it again changes the piece: domino (`D`), turner (`/` or `\`), fork (`Y`), ball (`o`), then back to open; `1`–`5` (or `domino`/`slash`/`backslash`/`fork`/`ball`) lay that piece in one press. `c` (or `clear`) clears the piece under the cursor; `z` (or `clear-all`) lifts every placed piece back into the box. `x` (or `tip`) tips the starter; after that the chain runs on its own, one beat every 200 ms (in the terminal, enter `tick` for one beat while running), and building inputs are refused until it ends. `retry` — while running or after either ending — restores the exact pre-tip setup so you can adjust it instead of rebuilding; `reset` deals the same course fresh at the same difficulty but keeps every tip already spent (as `r` tape markers), so resetting after seeing a chain run cannot shed the retry penalty, restore a first-tip grade, or unlock the level. No control is silent: every refusal (edge of course, rock/flag/starter square, empty box, same piece twice, level locked, `next` mid-course, full tape, …) leaves the state and tape untouched and explains itself on a `Notice:` line; unknown/junk input (including `hint`/`quit` — there is no hint or quit command to farm) is an `ERROR:` line and changes nothing but that notice, in any phase. The view shows GOAL/DANGER/SCORE/GRADE lines (score formula and grade thresholds for this level, not just the totals), pieces used of budget, flags down of total, tips spent, a state hint, and a declared verbatim button row for the default-controls deck — every bracketed token is a command exactly as typed, and the row only offers moves live in this exact state: no placement tokens on the starter/a rock/a flag/a full box, no move into an edge, no piece key for the piece already under the cursor, `[c]` only on a placed piece, `[z]` only once something is placed, `[v]` only before the first input, and no `[reset]` on a fresh course; running shows `Buttons: [tick] [retry] [reset]`, a win shows `Buttons: [next] [retry] [reset]`, a loss shows `Buttons: [retry] [next] [reset]`, and a full tape shows only `Buttons: [reset]`. The text box and Quake terminal accept the same commands.

A falling piece lands on the next square two beats later. A domino falls on the same way, a turner bends the chain a quarter turn as a mirror of its shape would, and a fork splits it both ways sideways. A ball starts rolling and moves one square a beat until a rock, an edge, a stopped ball or a standing piece stops it; it tips the piece it runs into. Rocks (`#`) stop everything. A falling piece or a rolling ball that reaches a flag knocks it down (`f`). Knock down every flag to win; if the chain dies first, the course is lost.

A new game starts on **Normal** (`difficulty = 2`) using `seed % 90` (`seed_count = 90`). Lowercase `v` before the first accepted input (`path == ""`) cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) is 12 by 8 with 2 flags, 4 rocks and 16 pieces; Normal (`2`) is 16 by 10 with 3 flags, 8 rocks and 24 pieces; Hard (`3`) is 20 by 12 with 4 flags, 12 rocks and 30 pieces. Flags stand at least three steps from the starter and rocks never touch a flag or the starter.

Scoring scales with level so escalation pays: a win scores a base of 600/1000/1500 (Easy/Normal/Hard) plus 10/20/30 for every piece left unused, minus 100 for every tip after the first (retry restores your setup, but it is not free), floored at 100; otherwise each downed flag is worth 50/100/150. A finished course also grades: `S` first-tip win using at most three quarters of the box, `A` any other first-tip win or an efficient (≤ three-quarter box) repeat win, `B` any other win, `C` a loss that downed a flag, `D` a loss that downed none. The ending banner shows grade and final score (and, on a loss, how many flags were still standing). Once the run ends, `n` (or `next`) deals the next course (`seed + 1`, wrapping after 90): after a **win** one level harder (Normal → Hard, capped at Hard — `v` at the fresh course can cycle back down), after a **loss** one level easier (floored at Easy), so winning escalates and losing eases instead of farming the same level for a friendlier seed; `next` is refused mid-course — including on a full tape (900 accepted inputs, `max_path = 900`), which is reset (spent tips kept), not skipped. `v` also answers to `level`/`difficulty`.

## State, Records, Wants, and Snapshots

- **Snapshots:** `snapshot` emits `DT1<seed+10><difficulty><path>` (3-byte prefix `DT1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 accepted input/beat bytes (canonical keys only — aliases, case and brackets normalize before recording; `z` records a clear-all, `r` is the spent-tip marker (one per tip already spent, carried through retry and reset) so neither a restored nor a reset game can shed the retry penalty, while `next` starts a fresh header; forged `r` markers only add penalty, and forged `v`/`next`/`reset` words do not replay to themselves) where `.` encodes a running beat; the refusal `msg` is the one field not carried, since the tape records accepted inputs only; length `6..=906`). `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`.
- **Records:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `flags`, `pieces` (placed pieces while building, pieces tipped once running), `ticks`, `grade`, `tries`, and `app_result` (`app_id: "domino-topple"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`).
- **Wants:** `game/Game.roc:415` defines `wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 200)`, subscribing to `time.tick:200` only while `running` is true and `phase == "in_progress"` (matching `purity = "impure"`, `permissions = ["time.tick"]` in `app.toml`).

## Platforms, Build, and Test

Declared in `app.toml` (`id = "domino-topple"`, `name = "Domino Topple"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/domino-topple"`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/domino-topple-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`):

| Platform       | Entrypoint         | Build script            | Output                       |
| -------------- | ------------------ | ----------------------- | ---------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/domino-topple.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/domino-topple-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/domino-topple-stdio`  |

All three build scripts delegate to `pkgs/id/scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text board. Run the `71` inline `expect` tests in `game/Game.roc` and build all three targets from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/domino-topple/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/domino-topple/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/domino-topple/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/domino-topple/stdio/build.sh
```

## Host ABI & Platform Contracts

This app targets the canonical Roc host ABI and capability contracts documented in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md):

- **World host (`program/main.roc`):** binds `Game.program` against `examples/roc-world/platform.roc`; `program/build.sh` delegates to `pkgs/id/scripts/build-midway.sh` to produce `program/domino-topple.wasm`.
- **Web WASM adapter (`web/main.roc`):** binds `Game.program` against `examples/roc-web-wasm/platform.roc` (`route = "/domino-topple"`, `mode = "adapter"`); `web/build.sh` delegates to `pkgs/id/scripts/build-midway.sh` to produce `web/domino-topple-web.wasm`.
- **Stdio host (`stdio/main.roc`):** wraps `Game.program` with `Inspect.stdio(Game.program)` via `packages/id-midway-kit/package.roc`; `stdio/build.sh` delegates to `pkgs/id/scripts/build-midway.sh` to produce `stdio/domino-topple-stdio`.
