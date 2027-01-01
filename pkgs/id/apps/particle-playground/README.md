# Particle Playground

Steer a stream of falling particles into the cup (`U`) on the bottom row. The emitter (`E`) near the top left fires one particle (`o`) every other beat, 100 in all, in the direction it is aimed, with a little seeded jitter; each particle leaves a short trail (`.`). The GOAL line states the contract: catch the needed number in the cup before the supply runs dry.

Every beat a particle falls a little faster, is pulled toward each gravity well (`@`) within six squares, loses a share of its speed to drag, and moves. Rocks (`#`), bumpers (`=`) and the walls bounce it back at three quarters of its speed. The bottom row drains every particle that misses the cup, and a particle fades after 100 beats in the air. Positions and speeds are whole numbers in sixteenths of a square, so a run never depends on floating point.

WASD or the arrow keys move the cursor (`>`). Q places or removes a gravity well (up to 3) and B a bumper (up to 8) on an open square; E turns the emitter an eighth clockwise and R cycles the drag from 0 to 3. P starts or pauses the clock, one beat every 150 ms, and N steps a single beat while paused; in the terminal, enter `tick` for one beat. You can change the course while it runs.

The view declares a verbatim, state-aware button row for the host default-controls deck, text box and terminal — for example `Buttons: [run] [step] [up] [down] [left] [right] [well] [bumper] [aim] [drag] [level]` at the start, `[pause] … [concede] [reset]` while running, and `[next] [reset]` once a course is finished. Every label is a lowercase word the game accepts in exactly that state: cursor moves appear only where the cursor can go, `well`/`bumper` only where one can be placed or toggled off, `level` only before the first course, `undo` only while it is still available. Plain words work everywhere too: `run`, `pause`, `step`, `up`, `down`, `left`, `right`, `well`, `bumper`, `aim`, `drag`, `undo`, `concede`, `next`, `reset`, `level`. `run` only starts and `pause` only pauses; P toggles. Junk, multi-word input, and commands that do not apply in the current state are a loud `ERROR` that changes no game state — tape, clock and score all stand.

V (or `level`) before the first course picks the level: Easy has a cup 4 squares wide, 4 rocks and needs 20 particles; Normal 3 wide, 8 rocks and 25; Hard 2 wide, 12 rocks and 30. The emitter, the cup and the rocks come from the seed. Once a course has started the level is earned, not chosen: it cannot be cycled down to farm a banked score on Easy.

The SCORE line shows points, banked score, debt, retries and undos used; the status line shows caught of needed (with how many are still to go), supply left and particles in flight. A warning line appears when the cup is nearly full, when the supply runs low, when every remaining particle must land (`CLOSE`), or when fewer particles remain — supply plus in flight — than the cup still needs, so the course cannot be filled (`DANGER: unwinnable`).

Each catch scores 40; filling the cup adds 1000 plus 10 for every particle still in the emitter. A finished course grades S–F: a fill grades on supply left, capped at A on Easy, at B by any debt or retry, and at C once debt reaches 300 or retries reach 3; a dry or conceded course is an F. There is no free replay of a revealed course:

- `next` after a fill opens the next seed a level harder (when there is one) and banks the full course score. `next` after a dry emitter or a `concede` eases a level and banks only a quarter of the catch points, so draining a nearly-full cup on purpose is a losing trade.
- `reset` retries the same seed at the same level, but the course is re-strewn with an attempt salt, the current course's earnings are forfeited, and 150 debt is charged. Resetting a pristine course is an error.
- `undo` rewinds to just before your last well or bumper placement on the current course, dropping it and everything after it — at most 3 times a course, charging 50, then 100, then 150 debt, and never after the course has finished.
- `concede` ends the course as a loss immediately for 100 debt instead of waiting for the drain.

Debt is subtracted from the score (never below zero), caps the grade, and survives `reset`, `next` and restore, because the retry/undo/concede/next markers are on the tape itself. Saves hold the seed and level the run started at and every accepted input, beats and markers included, at most 1800, and restore replays them; at 1500 tape entries `next`/`reset` compact instead, settling the bank net of debt (or clearing it, for `reset`) and making the new course the snapshot origin. Saves from before `next`, and from before the priced retry/undo rules, hold the same header and tape and restore exactly as they did — legacy next and level-cycle tapes replay under the old rules.

## Platforms and build

`app.toml` registers `id = "particle-playground"` (`version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`) and declares `roc-world`, `roc-web-wasm`, and `roc-stdio` at route `/particle-playground` (`mode = "adapter"`) with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/particle-playground-web.wasm"`. `game/Game.roc` delegates `wants` to `RocCap.beat_subscription(m.running and m.phase == "in_progress", 150)` (subscribing to `time.tick:150` while active and empty otherwise) and carries 42 inline `expect` checks.

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/particle-playground/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/particle-playground/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/particle-playground/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/particle-playground/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/particle-playground/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/particle-playground/game/main.roc  # 42 expect checks in game/Game.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/particle-playground && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/particle-playground && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/particle-playground && bash stdio/build.sh'
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app particle-playground
```

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza guest ABI v1: `plaza_*`, `plaza_abi_version() -> 1`, compiled to `program/particle-playground.wasm`), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser Web Wasm ABI v1: `web_*`), and [roc-stdio/README.md](../../examples/roc-stdio/README.md) (stdio host adapter).
- **Capabilities (`wants`) protocol**: [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) — `wants` in [game/Game.roc](game/Game.roc) (`game/Game.roc:509-510`) calls `RocCap.beat_subscription(m.running and m.phase == "in_progress", 150)`, emitting `time.tick:150` when active and `"{}"` otherwise, matching `purity = "impure"` and `permissions = ["time.tick"]` in [app.toml](app.toml).
- **Platform bindings**:
  - [program/main.roc](program/main.roc) — binds `Game.program` to [roc-world/platform.roc](../../examples/roc-world/platform.roc).
  - [web/main.roc](web/main.roc) — binds `Game.program` to [roc-web-wasm/platform.roc](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/particle-playground-web.wasm"`).
  - [stdio/main.roc](stdio/main.roc) — binds `Inspect.stdio(Game.program)` to [roc-stdio/platform.roc](../../examples/roc-stdio/platform.roc).
- **Manifest parity ([app.toml](app.toml))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "particle-playground"`, `name = "Particle Playground"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/particle-playground"`.
- **Platforms & purity:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/particle-playground-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Source anchors:** `Game.program` (`game/Game.roc:56-66`), `wants` via `RocCap.beat_subscription` (`509-510`), `layout` (`655-656`), `records` (`658-659`), `snapshot` (`693-694`), `restore` (`696-697`), and `42` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app particle-playground` alongside the `roc check` and `roc test` commands above.

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), platform entrypoints, and `build-midway.sh` wrappers:

| Manifest Field                              | Declared Value                                                | Source / Build Verification                                                                                                                    | Status  |
| :------------------------------------------ | :------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------- | :------ |
| `[app].id` / `name` / `version`             | `"particle-playground"` / `"Particle Playground"` / `"0.1.0"` | Matches `app_id: "particle-playground"` and `title: "Particle Playground"` (`game/Game.roc:660`)                                               | Aligned |
| `[app].primary_genre` / `genres`            | `"simulation"` / `["simulation", "sandbox"]`                  | Matches fixed-point particle sandbox in `game/Game.roc`                                                                                        | Aligned |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                  | `program/main.roc:2,10` binds `roc-world` platform to `Game.program` (`game/Game.roc:66`)                                                      | Aligned |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/particle-playground"`          | Matches web adapter mount and `web/main.roc:2,10` (`Game.program`)                                                                             | Aligned |
| `[platforms].supported`                     | `["roc-world", "roc-web-wasm", "roc-stdio"]`                  | `program/`, `web/`, and `stdio/` (`stdio/main.roc:12` wraps `Inspect.stdio(Game.program)`) all present via `build-midway.sh`                   | Aligned |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                             | Text view with verbatim `Buttons:` row and line/key command input                                                                              | Aligned |
| `[platforms].wasm_bundle`                   | `"web/particle-playground-web.wasm"`                          | Built by `web/build.sh` delegating to `pkgs/id/scripts/build-midway.sh`                                                                        | Aligned |
| `[platforms].purity` / `permissions`        | `"impure"` / `["time.tick"]`                                  | Matches `wants` (`game/Game.roc:509-510`) calling `RocCap.beat_subscription(..., 150)` (`WANTS_PROTOCOL.md:46,267`); 42 inline `expect` checks | Aligned |
