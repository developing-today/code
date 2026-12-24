# Burrow Bell

A solo, turn-based digging chase on an 11 by 9 grid. Move with WASD. Collect the three corner chimes (*) and get back to the top left (H) before night falls on move 52. Bedrock (#) blocks movement. The shade (!) passes through it, closing horizontally first and then vertically. The status line tells you whether the shade moves next turn.

Press X to spend one ring. The shade freezes for that turn and your next four moves. It still catches you on contact. Start with two rings and earn one per chime. V cycles the shade's pace before play. It moves one turn in three on Easy, every other turn on Normal, and two turns in three on Hard.

Score 100 per chime and 40 for each optional ore (+). Returning home adds 100, one point per turn left and five per unused ring. Ore locations vary with the seed. Reset replays the same seed at Normal. Each accepted turn occupies one byte in a replay capped at 52 turns.

After your first move, the shade keeps hunting. Standing still costs time, including while the shade is frozen. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat.

## Platforms and build

`app.toml` declares `id = "burrow-bell"` (`version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/burrow-bell"`) and supports `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/burrow-bell-web.wasm"`. `game/Game.roc` subscribes via `RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)` (`780` ms on Easy, `600` ms on Normal, `480` ms on Hard) and contains 28 inline `expect` tests.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
