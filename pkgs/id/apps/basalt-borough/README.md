# Basalt Borough

Lead an expedition through twelve districts and endless seeded caverns. Mine basalt, build stairs, and light beacons on a route to the deep chamber.

## Manifest Summary (`app.toml`)

- **App ID**: `basalt-borough` (`0.2.0`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/basalt-borough"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface**: `text` (`line_mode = true`)
- **Wasm Bundle**: `web/basalt-borough-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`; 85 inline `expect` checks)

## Layout

- `game/Game.roc` / `game/main.roc`: Pure 12-district (+ endless seeded mode past Stage 12) expedition puzzle core implementing `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` (`v2` anti-tamper snapshots with legacy `v1` restore support, `id.run/v1`, `RunGraph`, and `SimSnapshot`).
- `program/main.roc` (`program/build.sh`): Thin `roc-world` entry point exporting `Game.program`.
- `stdio/main.roc` (`stdio/build.sh`): Thin `roc-stdio` line-mode entry point.
- `web/main.roc` (`web/build.sh`): Thin `roc-web-wasm` entry point.

## How to play

**Goal:** in each district, light every `*` beacon, build both stairs, stand on
the `E` exit on depth row D2, then press `next` — before the move limit. Clear
all 12 districts to win; after the win, `endless` continues into seeded
districts 13+ (locked until district 12 is cleared), or `retry` starts a
same-seed rematch. The view always shows a `GOAL:` line, a `DANGER:` line
(moves left before the expedition is lost, basalt warnings), live score and
grade, stars, moves vs par, basalt, beacons lit, stair status, a
status/next-step line, and a declared, state-aware button row whose labels
are verbatim commands that do something right now (no dead buttons). At the
start that row is:

```text
Buttons: [right] [build] [stair01] [stair12] [retry] [help]
```

- **Score / grade** (live in the view and in `records`): 100 per star + 50 per
  district cleared + 25 per beacon lit + 10 per stair built in the current
  district. District 12's stars bank on the win; a perfect campaign grades
  `S` (then `A`/`B`/`C` by stars), a loss grades `F`.
- **Stars / next / lose:** clearing a district at or under par earns 2 stars,
  over par earns 1. At twice par moves without clearing, the expedition is
  **lost** (`LOSE:`; endless districts past 12 tighten the limit further).
  After a loss, `retry` replays the district with stage, banked stars, and
  seed preserved, or `undo` steps back (marking the run adjusted and
  leaderboard-ineligible). The status line says `STAGE CLEAR! Press next ...`
  (or `FINAL EXIT!` on district 12, then `WIN!` with score and grade).
  `next`/`descend` only works once the exit is reached with all beacons lit;
  every rejection (locked exit, no seam/beacon here, already built/queued,
  nothing to undo, endless still locked, unknown command) explains itself.
- **Basalt:** building a stair or lighting a beacon costs 1 basalt; mining an
  `M` seam gains 2. At 0 basalt with work remaining the `DANGER:` line warns
  `WARNING: basalt empty - mine an M seam, undo, or retry`.
- **Build shortcut:** `build` queues and builds the next unbuilt stair in one
  press (1 basalt, 1 move). The original two-step `stair01`/`stair12` then
  `step` work orders still work exactly as before.
- **Seed:** district 1 is the fixed tutorial; the seed shapes seams/beacons
  from district 2 on and is preserved across `retry`, snapshots, and endless.

## Commands

- **Core game commands** (`game/Game.roc`): `left`, `right`, `up`, `down`,
  `mine`, `light`, `stair01`, `stair12`, `build`, `step`, `next`/`descend`,
  `retry`, `undo`, `endless`, `help`. Case, aliases, and bracketed button
  labels all canonicalise to the same commands before they reach the tape, so
  the button deck, the text box, and the terminal behave identically:
  `BUILD`, `[Build build]`, and `build` are one command. Aliases: `^`/`v`/`<`/`>`,
  `north`/`south`/`west`/`east`, `w`/`a`/`s`/`d`, `dig`/`harvest`,
  `beacon`/`ignite`, `stair 01`/`stair_01` (likewise `12`), `wait`/`work`,
  `exit`/`finish`, `reset`/`restart`/`rematch`/`again`, `back`, `?`. JSON
  action kinds are case-folded the same way. Unbracketed multi-word junk is
  refused with a notice instead of decomposing into keys.
- **Stdio wrapper commands** (`stdio/main.roc`): `records` / `state`,
  `snapshot`, `quit` (case/bracket-folded). `exit` is the game's `next` and
  `reset` is the game's `retry` on this surface too — neither drops the
  current setup or seed.

## Build and test

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
# Run the 85 inline `expect` tests in game/Game.roc
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
