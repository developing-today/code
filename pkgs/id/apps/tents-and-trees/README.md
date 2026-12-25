# Tents and Trees

Put one tent beside each tree (`T`): directly above, below, left or right of it. Tents never touch each other, not even corner to corner, and the number at the end of each row and under each column says how many tents it holds.

Lowercase `w`, `a`, `s`, `d` move the cursor (`[ ]`). Lowercase `x` puts up or takes down a tent (`A`) and `f` lays or lifts a grass mark (`-`) for squares you have ruled out. A tally shows `=` once its tents are all placed and `!` once it has too many. A tent that touches another tent, or has no tree beside it, shows as `!`. The puzzle is solved when every tent is in place. Send `reset` at any time to restart on the same seed (at Normal difficulty).

A new game starts on **Normal** (`difficulty = 2`) using `seed % 90` (`seed_count = 90`). Lowercase `v` before the first accepted move cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) is 6 by 6 with 7 trees, Normal (`2`) is 8 by 8 with 12 trees, and Hard (`3`) is 10 by 10 with 19 trees. Each level has a bank of twelve layouts with exactly one solution; the seed picks a layout (`seed % 12`) and one of eight symmetries (`(seed / 12 + seed) % 8`: transpose, flip rows, flip columns), which keep the rules and the single solution.

Solving scores 500, plus 10 for every `x` or `f` press under twice the number of trees (`par = 2 * trees`). Reaching 900 accepted inputs while still in progress ends the run with `phase = "lost"` (`max_path = 900`), after which only `reset` is accepted.

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits `TT1<seed+10><difficulty><path>` (3-byte prefix `TT1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 accepted command bytes; length `6..=906`). `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`.
- **Records & Wants:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `presses`, `trees`, and `app_result` (`app_id: "tents-and-trees"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`). `wants` returns `{"v":1,"subscribe":[],"requests":[]}`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "tents-and-trees"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/tents-and-trees`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/tents-and-trees-web.wasm"`, `purity = "pure"`, `permissions = []`, all 8 supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; 18 inline `expect` tests in `game/Game.roc`):

| Platform       | Entrypoint         | Build script            | Output                         |
| -------------- | ------------------ | ----------------------- | ------------------------------ |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/tents-and-trees.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/tents-and-trees-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/tents-and-trees-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text grid. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```
