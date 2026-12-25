# Particle Playground

Steer a stream of falling particles into the cup (`U`) on the bottom row. The emitter (`E`) near the top left fires one particle (`o`) every other beat, 100 in all, in the direction it is aimed, with a little seeded jitter; each particle leaves a short trail (`.`).

Every beat a particle falls a little faster, is pulled toward each gravity well (`@`) within six squares, loses a share of its speed to drag, and moves. Rocks (`#`), bumpers (`=`) and the walls bounce it back at three quarters of its speed. The bottom row drains every particle that misses the cup, and a particle fades after 100 beats in the air. Positions and speeds are whole numbers in sixteenths of a square, so a run never depends on floating point.

WASD moves the cursor (`>`). Q places or removes a gravity well (up to 3) and B a bumper (up to 8) on an open square; E turns the emitter an eighth clockwise and R cycles the drag from 0 to 3. P starts or pauses the clock, one beat every 150 ms, and N steps a single beat while paused; in the terminal, enter `tick` for one beat. You can change the course while it runs.

V before play picks the level: Easy has a cup 4 squares wide, 4 rocks and needs 20 particles; Normal 3 wide, 8 rocks and 25; Hard 2 wide, 12 rocks and 30. The emitter, the cup and the rocks come from the seed.

Each catch scores 40; filling the cup adds 1000 plus 10 for every particle still in the emitter. Saves hold the seed, the level and every accepted input, beats included, at most 900, and restore replays them.

## Platforms and build

`app.toml` registers `id = "particle-playground"` (`version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`) and declares `roc-world`, `roc-web-wasm`, and `roc-stdio` at route `/particle-playground` (`mode = "adapter"`) with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/particle-playground-web.wasm"`. `game/Game.roc` delegates `wants` to `RocCap.beat_subscription(m.running and m.phase == "in_progress", 150)` (subscribing to `time.tick:150` while active and empty otherwise) and carries 19 inline `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc        # 19 expect checks in game/Game.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Lane SW: word/arrow aliases canonicalised to tape keys, declared
button row, low-supply DANGER warning, reset keeps the chosen level,
and `next` after the cup fills (level up) or runs dry (same level)
opens seed+1.
