# Dockyard Dash

Two players race tugboats up parallel channels on one screen. Bring the entire tow to the dock marked `=`. The uppercase letters are the tugs and the lowercase letters are the barges. A bow reaching the dock alone leaves one row to go. If both barges dock on the same tick the race is a draw.

| Skipper | Launch or straight ahead | Turn left / right | Winch | Burst |
| ------- | ------------------------ | ----------------- | ----- | ----- |
| A       | w                        | a / d             | s     | x     |
| B       | i                        | j / l             | k     | m     |

Either launch key starts both tugs. Both crews choose their next move before the clock advances. Each tug goes one row forward and can turn one lane. Steering returns to straight after moving. The straight key cancels queued commands.

- The barge trails one row behind. It swings toward the outside of a turn by up to one lane, then follows the tug as you straighten out.
- A winch (`~`) pulls the barge into the tug's previous spot. A burst (`+`) adds a second straight step. Each crew has two bursts. You can combine a turn with either action. If you queue both actions, the last one wins.
- Clipping a wall or a piling (`#`) with either end stops the move and costs the following tick. The panel shows **tow** or **hull** during recovery. You can queue your next move while stuck. A piling hit by the tug cannot immediately catch the trailing barge.

Try **w**, **tick**, **a**, **tick**. A clears the piling while its tow swings right into it. Send **reset** and add **s** alongside **a** to get both through.

Local multiplayer uses one shared input stream. Clock hosts receive a request for `time.tick:600` during a race. Line hosts can send **tick** manually. With no turns, **w** followed by 18 ticks gives a tie. Add **x** before the first tick to give A the win at tick 17. Send **reset** to race again.

The `D1` save holds both pending commands and a bounded history of paired inputs. The fixed course is identical for every seed. Records include each barge's progress out of 14, collision counts, elapsed ticks and the match outcome.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `dockyard-dash` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/dockyard-dash`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/dockyard-dash-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:600"],"requests":[]}` while racing, and `{}` while moored (`m.a.helm == 64`) or after the race ends (`over(m)`) (19 inline `expect` checks).

Test and build each target from `pkgs/id` using `roc test apps/dockyard-dash/game/main.roc`, `bash apps/dockyard-dash/program/build.sh`, `bash apps/dockyard-dash/web/build.sh`, and `bash apps/dockyard-dash/stdio/build.sh`.
