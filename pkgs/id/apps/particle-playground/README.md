# Particle Playground

Steer a stream of falling particles into the cup (`U`) on the bottom row. The emitter (`E`) near the top left fires one particle (`o`) every other beat, 100 in all, in the direction it is aimed, with a little seeded jitter; each particle leaves a short trail (`.`).

Every beat a particle falls a little faster, is pulled toward each gravity well (`@`) within six squares, loses a share of its speed to drag, and moves. Rocks (`#`), bumpers (`=`) and the walls bounce it back at three quarters of its speed. The bottom row drains every particle that misses the cup, and a particle fades after 100 beats in the air. Positions and speeds are whole numbers in sixteenths of a square, so a run never depends on floating point.

WASD or the arrow keys move the cursor (`>`). Q places or removes a gravity well (up to 3) and B a bumper (up to 8) on an open square; E turns the emitter an eighth clockwise and R cycles the drag from 0 to 3. P starts or pauses the clock, one beat every 150 ms, and N steps a single beat while paused; in the terminal, enter `tick` for one beat. You can change the course while it runs. Undo rewinds to just before your last well or bumper placement on the current course, dropping it and everything after it.

The view declares a button row for the host default-controls deck, text box and terminal — `Buttons: [Run/Pause] [Step] [Well] [Bumper] [Aim] [Drag] [Undo] [Next] [Reset]` — and plain words work everywhere too: `run`, `pause`, `step`, `well`, `bumper`, `aim`, `drag`, `undo`, `next`, `reset`, `level`, plus `up`/`down`/`left`/`right`. `run` only starts and `pause` only pauses; P and `[Run/Pause]` toggle. Every alias canonicalises to the same tape key as the single letter, so saves stay canonical.

V (or `level`) before play picks the level: Easy has a cup 4 squares wide, 4 rocks and needs 20 particles; Normal 3 wide, 8 rocks and 25; Hard 2 wide, 12 rocks and 30. The emitter, the cup and the rocks come from the seed.

The header shows the goal and the score, and the status line shows caught of needed (with how many are still to go), supply left and particles in flight. A warning line appears when the cup is nearly full, when the supply runs low, when every remaining particle must land (`CLOSE`), or when fewer particles remain — supply plus in flight — than the cup still needs, so the course cannot be filled (`DANGER: unwinnable`).

Each catch scores 40; filling the cup adds 1000 plus 10 for every particle still in the emitter. When the cup fills or the emitter runs dry the run is not a dead end: `next` opens the next seed — a level harder after a fill, when there is one, the same level after a dry run — with the finished score banked and carried into the total. `reset` instead replays the same seed at the level you chose, with the bank cleared. Saves hold the seed and level the run started at and every accepted input, beats, level cycles and next-course keys included, at most 900, and restore replays them; saves from before `next` existed restore exactly as they did.

## Platforms and build

`app.toml` registers `id = "particle-playground"` (`version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`) and declares `roc-world`, `roc-web-wasm`, and `roc-stdio` at route `/particle-playground` (`mode = "adapter"`) with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/particle-playground-web.wasm"`. `game/Game.roc` delegates `wants` to `RocCap.beat_subscription(m.running and m.phase == "in_progress", 150)` (subscribing to `time.tick:150` while active and empty otherwise) and carries 32 inline `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc        # 32 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
