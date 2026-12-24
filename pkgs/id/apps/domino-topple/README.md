# Domino Topple

Build a chain reaction that knocks down every flag (`F`) on a seeded course. The starter domino (`S`) stands somewhere in the middle, facing the direction shown above the board.

Lowercase `w`, `a`, `s`, `d` move the cursor (`>`). Lowercase `f` lays a piece on an open square and pressing it again changes the piece: domino (`D`), turner (`/` or `\`), fork (`Y`), ball (`o`), then back to open. Lowercase `c` clears a piece. Lowercase `x` tips the starter; after that the chain runs on its own, one beat every 200 ms (in the terminal, enter `tick` for one beat while running), and all other inputs except `reset` are ignored. Send `reset` at any time to restart on the same seed (at Normal difficulty).

A falling piece lands on the next square two beats later. A domino falls on the same way, a turner bends the chain a quarter turn as a mirror of its shape would, and a fork splits it both ways sideways. A ball starts rolling and moves one square a beat until a rock, an edge, a stopped ball or a standing piece stops it; it tips the piece it runs into. Rocks (`#`) stop everything. A falling piece or a rolling ball that reaches a flag knocks it down (`f`). Knock down every flag to win; if the chain dies first, the course is lost.

A new game starts on **Normal** (`difficulty = 2`) using `seed % 90` (`seed_count = 90`). Lowercase `v` before the first accepted input (`path == ""`) cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) is 12 by 8 with 2 flags, 4 rocks and 16 pieces; Normal (`2`) is 16 by 10 with 3 flags, 8 rocks and 24 pieces; Hard (`3`) is 20 by 12 with 4 flags, 12 rocks and 30 pieces. Flags stand at least three steps from the starter and rocks never touch a flag or the starter.

A win scores 1000 plus 20 for every piece left unused; otherwise each downed flag is worth 100. Once the run ends or 900 accepted inputs (`max_path = 900`) have been recorded, only `reset` is accepted.

## State, Records, Wants, and Snapshots

- **Snapshots:** `snapshot` emits `DT1<seed+10><difficulty><path>` (3-byte prefix `DT1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 accepted input/beat bytes where `.` encodes a running beat; length `6..=906`). `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`.
- **Records:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `flags`, `pieces`, `ticks`, and `app_result` (`app_id: "domino-topple"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`).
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
