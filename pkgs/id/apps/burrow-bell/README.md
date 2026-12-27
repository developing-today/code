# Burrow Bell

A solo, turn-based digging chase on an 11 by 9 grid, played over six burrows (seeds) whose chime and ore layouts rotate. The view always states the goal, the shade's state and distance, the next objective (nearest remaining chime with straight-line directions, or the run home), and feedback for your last action. Move with WASD (arrow keys and the declared `[W] [A] [S] [D]` button row work too). Collect the three chimes (*) and get back to the top left (H) before night falls on move 52. Bedrock (#) blocks movement; the shade (!) passes through it, closing horizontally first and then vertically. Contact with the shade is fatal, frozen or not, and is marked X.

Press X (`[X] ring`) to spend one ring. The shade freezes for that turn and your next four moves. Start with two rings and earn one per chime and one per pair of optional ore (+, 40 points each). V (`[V] skill`) cycles the shade's pace before play: it moves one turn in three on Easy, every other turn on Normal, and two turns in three on Hard. The chase escalates as chimes fall, and the feedback line announces each step: from the second chime the shade also hunts on its resting beats (Normal and Hard), and with all three taken it hunts every beat, so the run home is a chase. Ringing a frozen shade, ringing with no rings left, bumping bedrock or the burrow wall, changing skill mid-run, pressing N mid-run, and unknown commands are all answered in the feedback line and cost no turn. `?` (`[?] help`, or type `help`) shows the controls at any time.

Score 100 per chime and 40 per ore. Returning home adds 100, one point per turn left and five per unused ring; the win message shows the full breakdown. R (`[R] reset`, or type `reset`) restarts the same burrow at the same chosen skill. After a win or a loss, N (`[N] next`, or type `next`) opens the next burrow — a new chime and ore layout at the same skill — while R retries the burrow you just finished. Input after the game ends is answered with those two options instead of being swallowed.

After your first move, the shade keeps hunting on its beat clock. Standing still (`.` / `[.] wait`) costs time, including while the shade is frozen; before the first dig, waiting is answered with a reminder that the clock starts on your first move. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat.

Each accepted turn occupies one byte in a replay snapshot (`BB1` + seed digit + difficulty digit + canonical accepted keys) capped at 52 turns. Restore replays the path and accepts only canonical snapshots: crafted seeds, difficulties, uppercase or control keys (`r`/`n`/`?`/`v`) in the path, and trailing junk fall back to a fresh game. The feedback line for accepted turns is rebuilt by the replay; feedback for rejected input, skill changes, help, reset and next is transient and not stored, so a restored game matches on all game state even if its feedback line shows the opening hint.

## Platforms and build

`app.toml` declares `id = "burrow-bell"` (`version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/burrow-bell"`) and supports `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/burrow-bell-web.wasm"`. `game/Game.roc` subscribes via `RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)` (`780` ms on Easy, `600` ms on Normal, `480` ms on Hard) and contains 68 inline `expect` tests, including wins on all three skills, a win in the next burrow after N, and losses by capture and by nightfall played to completion.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
