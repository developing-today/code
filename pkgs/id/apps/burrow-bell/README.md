# Burrow Bell

A solo, turn-based digging chase on an 11 by 9 grid, played over ten burrows (seeds) whose chime and ore layouts rotate. The view always states a `GOAL:` line, a `DANGER:` line, the shade's state and distance, the next objective, feedback for your last action, your score and grade, and a state-aware `Buttons:` row. Every bracketed label in that row is an exact command the parser accepts in the current state — dead commands (skill once digging, next mid-run, ring with no rings or a frozen shade, wait before the first dig, moves into a wall or bedrock, and everything but `[n] [r] [?]` after the burrow ends) are omitted. The text box and the terminal send the same commands, so typing a label does exactly what tapping it does; typed words (`reset`, `next`, `help`, `ring`, `skill`, `wait`, `tick`) and arrow keys also work.

Collect the three chimes (*) and get back to the top left (H) before night falls on move 52. Bedrock (#) blocks movement; the shade (!) passes through it. Contact with the shade is fatal, frozen or not, and is marked X. `[x]` spends one ring to freeze the shade for that turn and your next four moves; you start with two rings and earn one per chime and one per pair of optional ore (+). `[v]` cycles the shade's pace before play (Easy, Normal, Hard), and the chase escalates as chimes fall — from the second chime the shade also hunts on its resting beats on Normal and Hard, and with all three taken it hunts every beat, so the run home is a chase. `[.]` waits once the clock has started (it starts on your first dig); Pause stops the clock and Step advances a beat.

Score is 100 per chime and 40 per ore. Returning home adds 100, one point per turn left and five per unused ring, adjusted by skill (Easy −30, Hard +30) so the top grades cannot be farmed on Easy. Grades run S–F: S/A/B are wins (S needs 500+, so ore detours and speed matter), a slow Easy win is C, and losses grade C/D/E/F by chimes taken. No score carries between burrows: `[r]` restarts the same burrow at the same skill with the score wiped, so retrying cannot farm points. After a win, `[n]` opens the next burrow — a new layout one skill step higher, capped at Hard — while after a loss `[n]` keeps the same skill, so losing never escalates. Junk or extra-argument input (for example `d east` or `reset now`) is answered with a loud `ERROR:` and changes no game state; a real command that is dead in the current state, a blocked dig, or a locked skill change is answered with a `NOTICE:` and likewise costs no turn. `[?]` shows the controls at any time.

Each accepted turn occupies one byte in a replay snapshot (`BB1` + seed digit + difficulty digit + canonical accepted keys) capped at 52 turns. The format is unchanged from the original six burrows: seeds 0–5 restore byte-identically and seeds 6–9 are additive in the same digit. Restore replays the path and accepts only canonical snapshots, so forgery is bounded to states reachable by legal play; crafted difficulties, uppercase or control keys in the path, rejected turns, and trailing junk fall back to a fresh game. Feedback for rejected input, skill changes, help, reset and next is transient and not stored, so a restored game matches on all game state even if its feedback line shows the opening hint.

## Platforms and build

`app.toml` declares `id = "burrow-bell"` (`name = "Burrow Bell"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/burrow-bell"`) and supports `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/burrow-bell-web.wasm"`. `game/Game.roc:38-42` subscribes via `RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)` (`780` ms on Easy, `600` ms on Normal, `480` ms on Hard) and contains 100 inline `expect` tests, including wins and losses played to completion, every grade S–F, win-only escalation, state-aware buttons, junk-input rejection, and legacy snapshot restore.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

- **Host ABI specifications:** `program/main.roc` (`line 10`: `program = Game.program` at `game/Game.roc:32`) targets `roc-world` ([`ABI.md`](../../examples/roc-world/ABI.md)); `web/main.roc` (`line 10`: `program = Game.program` at `game/Game.roc:32`) targets `roc-web-wasm` ([`ABI.md`](../../examples/roc-web-wasm/ABI.md)); `stdio/main.roc` (`line 12`: `program = Inspect.stdio(Game.program)`) wraps `Game.program` for [`roc-stdio`](../../examples/roc-stdio/README.md), driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Capability wants contract:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) — `game/Game.roc:38-42` (checked by the inline `expect` at `game/Game.roc:550`, 100 inline `expect` checks total) subscribes to `time.tick` via `RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)` (`780` ms Easy, `600` ms Normal, `480` ms Hard), matching `purity = "impure"` and `permissions = ["time.tick"]` in `app.toml`.
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` are zero-argument wrappers (exiting with status `2` on unexpected arguments) that delegate to [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Manifest (`app.toml`) Audit

Line-by-line parity check of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (628 lines, 100 inline `expect` checks at `L465-619`), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and build wrappers on `2027-01-01T12:14:23Z` (`origin/main` `f88a814b31ea`, producer `Gemini`):

| Manifest Key                                | Declared Value (`app.toml`)                          | Verified Source / Contract                                                                                   | Status |
| ------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | ------ |
| `[app].id` / `name` / `version`             | `"burrow-bell"` / `"Burrow Bell"` / `"0.1.0"`        | `app.toml:2-4`, `README.md` title                                                                            | Match  |
| `[app].primary_genre` / `genres`            | `"roguelike"` / `["roguelike", "adventure"]`         | `app.toml:6-7`                                                                                               | Match  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                         | `app.toml:10-11`, `program/main.roc:10` binds `Game.program` (`game/Game.roc:32`), `program/build.sh:9`      | Match  |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/burrow-bell"`                       | `app.toml:14-15`, `web/main.roc:10` (`Game.program`)                                                         | Match  |
| `[platforms].supported`                     | 3 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`) | `app.toml:18`, `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`) | Match  |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                    | `app.toml:19-20`, `stdio/build.sh:9`                                                                         | Match  |
| `[platforms].wasm_bundle`                   | `"web/burrow-bell-web.wasm"`                         | `app.toml:21`, `web/build.sh:9` (`pkgs/id/scripts/build-midway.sh`)                                          | Match  |
| `[platforms].purity` / `permissions`        | `"impure"` / `["time.tick"]`                         | `app.toml:22-23`, `RocCap.beat_subscription` (`game/Game.roc:38-41`)                                         | Match  |
