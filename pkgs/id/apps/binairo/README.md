# Binairo

Fill every blank square with a 0 or a 1 so that:

- every row and every column holds as many 0s as 1s,
- no row or column has three equal squares side by side,
- no two full rows are the same, and no two full columns are the same.

Givens are shown in parentheses and can't be changed. Lowercase `w`, `a`, `s`, `d` move the cursor (`[ ]`) and lowercase `x` cycles the square under it through 0, 1 and blank. A row that breaks a rule gets a `!` at its end, and a column that breaks one gets a `!` under it, as soon as it breaks. The puzzle is solved when every square is filled and nothing is marked. Send `reset` at any time to restart on the same seed (at Normal difficulty).

A new game starts on **Normal** (`difficulty = 2`) using `seed % 90` (`seed_count = 90`). Lowercase `v` before the first accepted move (`path == ""`) cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) is 6 by 6 with 18 givens, Normal (`2`) is 6 by 6 with 12, and Hard (`3`) is 8 by 8 with 24. Each level has a bank of twelve puzzles with exactly one solution; the seed picks a puzzle and one of sixteen symmetries (transpose, flip rows, flip columns, swap 0 and 1), which keep the rules and the single solution.

Solving scores 500, plus 10 for every mark under twice the number of blanks (`par = 2 * blanks`). Reaching 900 accepted inputs while still in progress ends the run with `phase = "lost"` (`max_path = 900`), after which only `reset` is accepted.

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits `BN1<seed+10><difficulty><path>` (3-byte prefix `BN1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 accepted command bytes; length `6..=906`). `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`.
- **Records & Wants:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `marks`, `blanks`, and `app_result` (`app_id: "binairo"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`). `wants` returns `{"v":1,"subscribe":[],"requests":[]}`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "binairo"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/binairo"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`; 18 inline `expect` checks in `game/Game.roc`):

| Platform       | Entrypoint         | Build script            | Output                 |
| -------------- | ------------------ | ----------------------- | ---------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/binairo.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/binairo-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/binairo-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text grid. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
