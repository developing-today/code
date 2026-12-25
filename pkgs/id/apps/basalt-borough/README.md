# Basalt Borough

Lead an expedition through twelve districts and endless seeded caverns. Mine basalt, build stairs, and light beacons on a route to the deep chamber.

## Manifest Summary (`app.toml`)

- **App ID**: `basalt-borough` (`0.2.0`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/basalt-borough"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface**: `text` (`line_mode = true`)
- **Wasm Bundle**: `web/basalt-borough-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`; 56 inline `expect` checks)

## Layout

- `game/Game.roc` / `game/main.roc`: Pure 12-district (+ endless seeded mode past Stage 12) expedition puzzle core implementing `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` (`v2` anti-tamper snapshots with legacy `v1` restore support, `id.run/v1`, `RunGraph`, and `SimSnapshot`).
- `program/main.roc` (`program/build.sh`): Thin `roc-world` entry point exporting `Game.program`.
- `stdio/main.roc` (`stdio/build.sh`): Thin `roc-stdio` line-mode entry point.
- `web/main.roc` (`web/build.sh`): Thin `roc-web-wasm` entry point.

## How to play

**Goal:** in each district, light every `*` beacon, build both stairs, stand on
the `E` exit on depth row D2, then press `next`. Clear all 12 districts to win;
after the win, `endless` continues into seeded districts 13+ (or `retry` replays
the district). The view always shows the goal, live score, stars, moves vs par,
basalt, beacons lit, stair status, a status/next-step line, and tappable buttons:

```text
[^ up][v down][< left][> right][Mine mine][Light light]
[Stair01 stair01][Stair12 stair12][Build build][Step step]
[Next next][Retry retry][Undo undo][Endless endless]
```

- **Score** (live in the view and in `records`): 100 per star + 50 per district
  cleared + 25 per beacon lit + 10 per stair built in the current district.
- **Stars / next:** clearing a district at or under par earns 2 stars, over par
  earns 1; the status line says `STAGE CLEAR! Press next ...` (or `FINAL EXIT!`
  on district 12, then `WIN!` with the final score). `next`/`descend` only works
  once the exit is reached with all beacons lit.
- **Basalt:** building a stair or lighting a beacon costs 1 basalt; mining an
  `M` seam gains 2. At 0 basalt with work remaining the view warns
  `WARNING: basalt empty - mine an M seam, undo, or retry this stage.`
- **Build shortcut:** `build` queues and builds the next unbuilt stair in one
  press (1 basalt, 1 move). The original two-step `stair01`/`stair12` then
  `step` work orders still work exactly as before.

## Commands

- **Core game commands** (`game/Game.roc`): `left`, `right`, `up`, `down`,
  `mine`, `light`, `stair01`, `stair12`, `build`, `step`, `next`/`descend`,
  `retry`, `undo`, `endless`, `help`. Aliases normalize to the same canonical
  commands: `^`/`v`/`<`/`>`, `north`/`south`/`west`/`east`, `w`/`a`/`s`/`d`,
  `dig`/`harvest`, `beacon`/`ignite`, `stair 01`/`stair_01` (likewise `12`),
  `wait`/`work`, `exit`/`finish`, `reset`/`restart`, `back`, `?`.
- **Stdio wrapper commands** (`stdio/main.roc`): `records` / `state`, `snapshot`, `reset`, `quit` / `exit`

## Build and test

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
# Run the 56 inline `expect` tests in game/Game.roc
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
