# Room BTU & Heater Sizing

Estimate how much heat a room needs, in BTU per hour and watts, and the smallest common heater or mini-split size that covers it.

A 5 by 4 by 2.6 m room is 52 m³. With standard insulation and a 20 °C difference between inside and outside it needs 5,200 BTU/h (1,524 W), so a 6,000 BTU/h unit covers it. That is the `example` command; `reset` starts over.

## Game: the 8-job heater challenge

Type `play` to start a campaign of eight escalating rooms, from a 4 × 4 m room at a 20 °C difference up to a poorly insulated 9 × 6 m room in a 30 °C cold snap. Each job shows the room size, insulation, design difference, window area, the standard heater sizes and a budget (a heater costs $1 per 10 BTU/h). Buy the **smallest standard size that covers the heating load**: too small leaves the room cold and reports the exact shortfall, too big reports the money wasted over the exact size. Only the exact size clears the job.

- `buy 6000` buys that size directly (a bare `6000` works too); `+` / `-` step the pick through the standard sizes and `buy` on its own commits the pick. Aliases: `guess`/`order` for buy, `enter`/`go`/`submit` to commit, arrow-word and `w`/`a`/`s`/`d` keys for stepping.
- You have **3 tries per job and 3 lives per campaign**. A miss costs 10 points; running out of tries costs a life and retries the job, and the view shows a `DANGER` warning on your last try (and last life). Clearing a job awards `100 × job + 25` per spare try `+ 10` per streak job, minus 15 per hint used. A clean campaign scores 4,280.
- `hint` gives up to three escalating hints per job (room volume and rate, then the room and window parts of the load, then how to pick the size); each hint takes 15 points off that job's award.
- `undo` takes back one move (a buy, hint or pick step). `next` starts a fresh campaign after a win or loss (it is refused mid-job), `score` reports the campaign state, and `quit` leaves the game and hands the calculator back. The calculator is paused while a job is running so a stale result cannot answer it.
- The view ends with a `[Play] [Buy] [+] [-] [Hint] [Undo] [Next] [Reset]` button row, so the default-controls deck, the text box and the terminal all drive the same commands.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `btu-sizing` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/btu-sizing"`
- **WASM bundle:** `web/btu-sizing-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Runtime `wants` (`core/App.roc`):** emits `{}`.

## Commands & Bounds

Inputs are single-line commands capped at `160` UTF-8 bytes (`Commands.read(raw, 160)`):

| Command               | What it does                                                                        |
| --------------------- | ----------------------------------------------------------------------------------- |
| `room 5 4 2.6`        | Sets length, width and height in metres, with up to two decimals.                   |
| `insulation standard` | Sets insulation to `good`, `standard` or `poor`.                                    |
| `delta 25`            | Sets the design temperature difference, 1 to 60 whole degrees C. The default is 20. |
| `windows 3.5`         | Sets the window area, 0 to 100 m² with up to two decimals.                          |
| `example`             | Loads the 5 × 4 × 2.6 m standard-insulation worked example.                         |
| `play` / `next`       | Starts the 8-job heater challenge; `next` restarts after a win or loss.             |
| `buy 6000` / `6000`   | Buys a standard heater size for the current job (exact size clears it).             |
| `+` / `-`, then `buy` | Steps the pick through the standard sizes, then commits it.                         |
| `hint`                | Up to three hints per job; each takes 15 points off the job's award.                |
| `undo`                | Takes back one game move (buy, hint or pick step).                                  |
| `score` / `quit`      | Reports the campaign state, or leaves the game for the calculator.                  |
| `help` / `reset`      | Shows usage help or resets to initial defaults (`init(0)`).                         |

The estimate is a rule of thumb, not a heat-loss survey. At a 20 °C difference a room needs 80, 100 or 130 BTU/h per cubic metre for good, standard or poor insulation, and each square metre of window adds 120 BTU/h. Both scale in proportion to the difference, so a 30 °C difference needs one and a half times as much. Length and width run from 0.5 to 50 m and height from 1.5 to 10 m.

The equipment size is the smallest of 5,000, 6,000, 8,000, 10,000, 12,000, 14,000, 18,000, 24,000, 30,000 and 36,000 BTU/h that is at least the load. A load above 36,000 BTU/h needs more than one unit.

For cooling, set `delta` to the summer difference. The estimate leaves out sun, occupants and appliances, which add to a cooling load.

All figures are whole numbers of centimetres, hundredths of a square metre and BTU/h, rounded half up, so the same inputs give the same answer on every host. The app makes no network requests.

## Records, Snapshots & Verification

- **`records`:** exported via `Panel.records(panel(model))`.
- **Snapshot (`btu <length> <width> <height> <insulation> <delta> <windows>`):** plain-text 7-field string using `-` for length/width/height when no room has been entered yet. `restore` replays the fields through `insulation`, `delta`, `windows`, and (if non-`-`) `room`, and requires canonical round-trip equality, falling back to `init(0)` on malformed input. A running or finished campaign appends one additive `game …` record (level, score, lives, tries, pick, hints, streak, status and the one-step undo state) after the legacy fields; legacy 7-field snapshots still restore exactly, and a corrupt game record falls back to `init(0)`.
- **Tests:** `core/App.roc` includes 38 `expect` tests covering sizing calculations, bounds, equipment step-up, snapshot round-trips, and the game: job loads/answers, a full win playthrough, the lose path with `DANGER` warnings, hints, undo, `next` restart, in-game snapshot round-trips, legacy snapshot restore, and the button row in the view.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/btu-sizing/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/btu-sizing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/btu-sizing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/btu-sizing/stdio/build.sh
node pkgs/id/apps/btu-sizing/test-web.mjs
```
