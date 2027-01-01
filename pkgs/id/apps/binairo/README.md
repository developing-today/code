# Binairo

Fill every blank square with a 0 or a 1 so that:

- every row and every column holds as many 0s as 1s,
- no row or column has three equal squares side by side,
- no two full rows are the same, and no two full columns are the same.

The view opens with that goal (blanks to fill and par marks), then the board, a status line (blanks left, marks/par, clean lines, hints used, moves left, with `DANGER` once 150 or fewer inputs remain), a message line, and a declared button row listing exactly the presses that do something in the current state — the same row serves the default-controls deck, the text box and the Quake terminal. Givens are shown in parentheses and can't be changed. `w`/`a`/`s`/`d` (or arrow keys / `up`/`left`/`down`/`right`) move the cursor (`[ ]`), `0` and `1` set the square under it directly, `x` cycles it through 0, 1 and blank, and `c` clears it; uppercase letters and the typed words `hint`, `next`, `restart`, `level`, `clear` and `cycle` work too. A row that breaks a rule gets a `!` at its end, and a column that breaks one gets a `!` under it, as soon as it breaks; the message line calls out the danger, a full-but-broken board, and a dead-end cursor square where both values would break a rule. The puzzle is solved when every square is filled and nothing is marked.

No press is silent: bumping the edge, pressing a given, re-setting a square to the value it already holds, an unknown key, `v` after play has started, and `n` before the run ends each produce a specific message, cost 5 points, and count toward the input budget. `h` is a hint (-15 points): it moves the cursor to the first square where only one value survives and names that value, or to a dead-end square if an earlier mark makes both values break a line, or otherwise reports the zero/one counts of the cursor's row and column. `r` (or `reset`/`restart`) retries the same seed at the same difficulty at any time — restarting no longer drops the chosen level back to Normal.

A new game starts on **Normal** (`difficulty = 2`) using `seed % 90` (`seed_count = 90`). `v` before the first input (`path == ""`), or after the run has ended, cycles difficulty (`Normal -> Hard -> Easy -> Normal`): Easy (`1`) is 6 by 6 with 18 givens, Normal (`2`) is 6 by 6 with 12, and Hard (`3`) is 8 by 8 with 24. Each level has a bank of twelve puzzles with exactly one solution; the seed picks a puzzle and one of sixteen symmetries (transpose, flip rows, flip columns, swap 0 and 1), which keep the rules and the single solution. When a run ends it is not a dead end: `n` deals the next seed one level harder after a win (Hard stays Hard) or one level easier after a loss (Easy stays Easy), `r` replays/retries the same puzzle, and `v` changes level on the same seed.

Scoring is live: each filled blank earns 10 and each broken line costs 25, so the score moves on every press. Solving scores 500, plus 10 for every mark under twice the number of blanks (`par = 2 * blanks`). Hints (-15 each) and rejected presses (-5 each) come off the live and final score alike, floored at 0. Reaching 900 inputs (accepted or rejected) while still in progress ends the run with `phase = "lost"` (`max_path = 900`); the status line counts moves left and warns from 150 remaining.

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits `BN1<seed+10><difficulty><path>` (3-byte prefix `BN1`, 2-digit offset seed `10..99`, 1-digit difficulty `1..3`, and up to 900 taped input bytes; length `6..=906`). The tape holds canonical one-letter commands plus additive rejection codes (`#` given square, `=` already that value, uppercase `W`/`A`/`S`/`D` wall bump, early `v`/`n`, `?` unknown key, `h` hint), so feedback and score replay exactly. Legacy snapshots (accepted moves only, same `BN1` header) restore identically. `restore` validates the header and replays the tape, falling back to `init(0)` unless `snapshot(replay) == text`, so a crafted snapshot carrying a code where it could not have happened (for example `#` away from a given, `D` with room to move, or `n` appended after a winning tape, which would have dealt the next puzzle) is rejected.
- **Records & Wants:** `records` emits JSON with `seat` (`1`), `humans` (`1`), `difficulty`, `cpu` (`false`), `score`, `p1`, `marks`, `blanks`, `hints`, `invalid`, and `app_result` (`app_id: "binairo"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`). `wants` returns `"{}"` (`game/Game.roc:351`).

## Platforms, Build, and Test

Declared in `app.toml` (`id = "binairo"`, `name = "Binairo"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/binairo"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/binairo-web.wasm"`, `purity = "pure"`, `permissions = []`; 34 inline `expect` checks in `game/Game.roc`):

| Platform       | Entrypoint         | Build script            | Output                 |
| -------------- | ------------------ | ----------------------- | ---------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/binairo.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/binairo-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/binairo-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` prints the JSON `records` output instead of the text grid. Run unit tests, platform builds, and web host checks from the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/binairo/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/binairo/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/binairo/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/binairo/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/binairo/test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:44`) targeting the Wasm32
  8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, bundle `web/binairo-web.wasm`) targeting the Web Wasm ABI v1
  (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via `id-midway-kit`) targeting the native
  `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`),
  driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:351` returns `"{}"` (no live host
  subscriptions or requests), matching `purity = "pure"` and `permissions = []`
  in `app.toml` under the host capability contract in
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (34 inline `expect` checks in `game/Game.roc`).

## Manifest Drift Audit

- **Audited at:** `28f59c3902f5ab4ebfa5d6906226880b19cad5e1` (`2027-01-01T11:54:19Z` / `2027-01-01T05:54:19-06:00`, model `Gemini`)
- **Manifest check:** `app.toml` matches `game/Game.roc` (`wants = |_m| "{}"` at lines 350–351, `Game.program` at line 44, `purity = "pure"`, `permissions = []`).
- **Doc fixes:** Updated stale inline `expect` count (`33` -> `34`) in both platform summary and capability notes.
