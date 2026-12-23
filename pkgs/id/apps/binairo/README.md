# Binairo

Fill every blank square with a 0 or a 1 so that:

- every row and every column holds as many 0s as 1s,
- no row or column has three equal squares side by side,
- no two full rows are the same, and no two full columns are the same.

Givens are shown in parentheses and can't be changed. WASD moves the cursor (`[ ]`) and X cycles the square under it through 0, 1 and blank. A row that breaks a rule gets a `!` at its end, and a column that breaks one gets a `!` under it, as soon as it breaks. The puzzle is solved when every square is filled and nothing is marked.

V before play picks the level (default Normal): Easy is 6 by 6 with 18 givens, Normal 6 by 6 with 12, and Hard 8 by 8 with 24. Each level has a bank of twelve puzzles with exactly one solution; the seed picks a puzzle and one of sixteen symmetries (transpose, flip rows, flip columns, swap 0 and 1), which keep the rules and the single solution.

Solving scores 500, plus 10 for every mark under twice the number of blanks. A run that uses all 900 accepted inputs (`max_path`) without solving ends as a loss. Saves hold the seed, the level and every accepted key, at most 900, and restore replays them.

## Manifest and hosts

Declared in [`app.toml`](app.toml):

- **App ID / version**: `binairo` (`0.1.0`)
- **Web route**: `/binairo` (`mode = "adapter"`, `wasm_bundle = "web/binairo-web.wasm"`)
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`)
- **Purity and permissions**: `purity = "pure"`, `permissions = []`

## Commands and host contract

- **Gameplay**: `w`, `a`, `s`, `d` (move cursor), `x` (cycle non-given cell through `0`, `1`, and blank), `v` (cycle Easy / Normal / Hard before the first input), `reset` (reinitialize the current seed at Normal difficulty).
- **Stdio inspection**: `records` in `stdio/main.roc` switches the view to `Game.program.records` JSON until the next input line.
- **Capabilities (`wants`)**: Always returns `{"v":1,"subscribe":[],"requests":[]}` (no host capabilities requested).
- **Records (`records`)**: Emits JSON with `seat`, `humans`, `difficulty`, `cpu`, `score`, `p1`, `marks`, `blanks`, and `app_result` (`app_id: "binairo"`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, and `summary`).
- **Snapshots (`snapshot` / `restore`)**: Encodes `BN1<seed+10><difficulty><path>` (6 to 906 bytes, `seed` in `0..89`). `restore` replays every recorded key and requires exact round-trip equality with `snapshot`, falling back to `init(0)` on invalid input.

## Build and test

Run from `pkgs/id/apps/binairo` in the pinned ID build environment (14 `expect` tests in `game/Game.roc`):

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
