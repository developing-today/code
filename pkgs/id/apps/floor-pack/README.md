# Floor Pack

[Open Floor Pack](https://id-launchpad.developing-today.workers.dev/try/#floor-pack). Floor Pack is now a game with a calculator attached: clear eight flooring jobs by buying the **exact** whole-box count for each room — too few leaves floor uncovered, too many wastes money — then use the same exact arithmetic as a free calculator between campaigns.

## The game

Type `play` to start. Each job shows the room size, square feet per box, price per box, cut allowance and a budget that always covers the exact buy (with less slack on later jobs). Jobs escalate from a 10×8 ft room with no cut allowance to a 25×18 ft room at +20% for cuts, with pricier boxes along the way.

- **Goal:** clear all 8 jobs. Finishing job 8 wins the campaign; running out of lives loses it. `next` (or `play`/`again`) starts a fresh campaign after a win or loss, and `reset` clears everything.
- **Buying:** `buy <n>` commits a count; a bare number (`7`) also buys. Or set a pick with `+` / `-` (aliases: `up`/`right`/`w`/`d` and `down`/`left`/`s`/`a`, plus `more`/`less`) and commit it with `buy` (aliases: `guess`, `order`, `enter`, `go`, `submit`). The view always shows your pick's cost against the budget and warns when it is over.
- **Tries and lives:** 3 tries per job, 3 lives per campaign. A miss costs 10 points and tells you exactly how much floor would stay uncovered or how much money you wasted; the last try on a job is flagged. Spending all 3 tries reveals the exact count, costs a life and retries the job; losing the third life ends the campaign.
- **Scoring:** an exact buy awards `100 × job + 25 × spare tries + 10 × streak − 15 × hints used`, so clean, hint-free streaks pay best. The score, lives, tries, streak and hints are always on screen; `score` repeats them as a message.
- **Hints:** `hint` (alias `clue`) gives up to three stepped hints per job — room area, area with cuts, then the divide-and-round-up step — each taking 15 points off that job's award.
- **Undo:** `undo` takes back your last game move (pick change, hint or buy, including a winning or losing one). With no game move to take back it falls through to the workspace undo below.
- **Leaving:** `quit` (alias `stop`) abandons the campaign and returns to the calculator. The calculator itself is paused mid-job so it cannot answer the job for you; it is available before a campaign, after a win/loss, or after `quit`.

Every host shows the same button row — `[Play] [Buy] [+] [-] [Hint] [Undo] [Next] [Reset]` — so the default-controls deck, the text box and the terminal all drive the game, and the semantic view also carries Play/Buy/Hint/Next actions. All aliases canonicalise to the same moves, so saved tapes and history keep their original keys.

## The calculator

Enter `floor 15 12 20 36.50 10`: a 15 by 12 foot room has 180 square feet of floor. Add 10% for cuts to get 198 square feet. Ten boxes at 20 square feet each cost $365 before tax and provide 20 square feet beyond the room area, including the cut allowance.

Enter length and width in decimal feet (0.01–999.99), square feet per box (0.01–9999.99), dollars per box (0–9999.99), and a whole percentage for cuts (0–100). Use 12.5 feet for 12 feet 6 inches. The calculator applies the percentage before rounding up to whole boxes. Labor, underlayment and trim are separate.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations (in a game, `undo` first takes back the last game move).
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

## Saved state

Legacy snapshots are unchanged: `floor <length> <width> <coverage> <price> <extra>` (or empty with no calculation), and old saves restore exactly as before. A running or finished campaign appends one `game …` record carrying job, score, lives, tries, pick, hints, streak, status and the one-step undo state, so host saves and workspace presets restore the whole game; a game with no calculation saves as just that record. Corrupt game records fall back to a fresh state instead of crashing.

## Platforms and manifest

Declared in `app.toml` (`id = "floor-pack"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/floor-pack`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/floor-pack-web.wasm"`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, execution & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"` and defines 33 inline `expect` checks, including a full winning playthrough, a losing playthrough, and game snapshot round-trips)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/floor-pack/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/stdio/build.sh
```
