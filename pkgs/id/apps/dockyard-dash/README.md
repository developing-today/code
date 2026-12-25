# Dockyard Dash

Race a tugboat up its channel and bring the entire tow to the dock marked `=`. The uppercase letters are the tugs and the lowercase letters are the barges. A bow reaching the dock alone leaves one row to go. If both barges dock on the same tick the race is a draw.

Play **solo** against the CPU tug, or **launch** a two-player race on parallel channels on one screen. The CPU sails a clean line and docks on tick 14 if you never touch the helm, so beating it means winching the tow through the pile fields and spending both bursts on clean water — a perfect run docks on tick 12.

| Skipper | Launch or straight ahead | Turn left / right | Winch | Burst |
| ------- | ------------------------ | ----------------- | ----- | ----- |
| A       | w                        | a / d             | s     | x     |
| B       | i                        | j / l             | k     | m     |

Either launch key starts both tugs in two-player mode; **c** starts solo. Both crews choose their next move before the clock advances. Each tug goes one row forward and can turn one lane. Steering returns to straight after moving. The straight key cancels queued commands, and pressing a queued turn, winch or burst again toggles just that piece back off.

Keys, the declared button row in the view (`[solo] [launch]`, then `[left] [right] [straight] [winch] [burst]`, or `[a-left]`…/`[b-left]`… in two-player), and typed text commands all take the same path. Words steer A — **left**, **right**, **straight**, **winch**, **burst** — and B takes the same words with a `b-` prefix (**b-left**, **b-winch**, …) so two skippers sharing one text box never fight over a command. Case and spaces don't matter: ` SOLO `, `Left` and `a left` all work. **reset** (or **rematch**) re-moors at any time, and at the finish line **solo**/**launch** start the rematch directly.

- The barge trails one row behind. It swings toward the outside of a turn by up to one lane, then follows the tug as you straighten out.
- A winch (`~`) pulls the barge into the tug's previous spot. A burst (`+`) adds a second straight step. Each crew has two bursts, and a burst is only spent when its second step actually happens — bursting into a snag or into the dock row keeps it in hand. You can combine a turn with either action. If you queue both actions, the last one wins.
- Clipping a wall or a piling (`#`) with either end stops the move and costs the following tick. The panel and status line show **tow** or **hull** during recovery, who leads, and how many rows are left. You can queue your next move while stuck. A piling hit by the tug cannot immediately catch the trailing barge.
- The tide quickens as the leader nears the dock: the clock drops from 600ms to 480ms at row 5 and 360ms at row 10, so the endgame is steered under real time pressure.
- Score is shown live: 100 a row, 25 a burst still in hand, −40 a snag, plus a docking bonus that shrinks 10 a tick. The winner's grade runs S (1750+) down to C.

Try **w**, **tick**, **a**, **tick**. A clears the piling while its tow swings right into it. Send **reset** and add **s** alongside **a** to get both through.

Local multiplayer uses one shared input stream. Clock hosts receive a request for `time.tick:600` during a race, tightening to `time.tick:480` and `time.tick:360` as the leader advances. Line hosts can send **tick** manually. With no turns, **w** followed by 18 ticks gives a tie. Add **x** before the first tick to give A the win at tick 17. Send **reset** to race again.

The `D1` save holds both pending commands and a bounded history of paired inputs; score, grade and tide pace are derived from that state, so old saves replay unchanged. The fixed course is identical for every seed. Records include each barge's progress out of 14, collision counts, elapsed ticks, mode (`moored`/`solo`/`2p`), both scores and the match outcome.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `dockyard-dash` (`version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/dockyard-dash`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/dockyard-dash-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` emits `{"v":1,"subscribe":["time.tick:600"],"requests":[]}` while racing (tightening to `time.tick:480` at leader row 5 and `time.tick:360` at row 10), and `{}` while moored (`m.a.helm == 64`) or after the race ends (`over(m)`) (50 inline `expect` checks).

Test and build each target from `pkgs/id` using `roc test apps/dockyard-dash/game/main.roc`, `bash apps/dockyard-dash/program/build.sh`, `bash apps/dockyard-dash/web/build.sh`, and `bash apps/dockyard-dash/stdio/build.sh`.
