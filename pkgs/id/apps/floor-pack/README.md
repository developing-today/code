# Floor Pack

[Open Floor Pack](https://id-launchpad.developing-today.workers.dev/try/#floor-pack). Floor Pack is now a game with a calculator attached: clear eight flooring jobs per round by buying the **exact** whole-box count for each room — too few leaves floor uncovered, too many wastes money — across five escalating rounds, then use the same exact arithmetic as a free calculator between campaigns.

## The game

Type `play` to start (or `help`/`goal`/`rules`/`?` for the goal and commands). Each job shows the goal line with the live score and the award for buying exact right now, the room size, square feet per box, price per box, cut allowance and a budget that always covers the exact buy (with less slack on later jobs). Jobs escalate from a 10×8 ft room with no cut allowance to a 25×18 ft room at +20% for cuts, with pricier boxes along the way. A combined warning line flags an over-budget pick, your last try and your last life.

- **Goal:** clear all 8 jobs in a round. Finishing job 8 wins the round; running out of lives loses it. `next` (or `play`/`again`/`restart`) after a win starts the next, harder round with your score and streak carried over; after a loss it retries the same round from zero. `reset` clears everything back to round 1.
- **Rounds 1–5:** each round replays the eight jobs harder — rooms grow (length +1 ft per round, width +1 ft every two rounds), the cut allowance rises 5 points per round, boxes cost $2.50 more per round, tries drop from 3 to 2 at round 3, lives drop from 3 to 2 at round 4, and awards and hint costs scale with the round number. Exact counts change every round (round 2 opens 6, 9, 12, 12, 14, 16, 20, 21), so a replay is never the memorised answer key. Round 5 is the max tier: winning it and typing `next` replays round 5 at full difficulty with score and streak still carried.
- **Buying:** `buy <n>` commits a count; a bare number (`7`) also buys. Or set a pick with `+` / `-` (aliases: `up`/`right`/`arrowup`/`arrowright`/`w`/`d` and `down`/`left`/`arrowdown`/`arrowleft`/`s`/`a`, plus `more`/`less`, and the bracketed button labels `[+]`/`[-]`/`[left]`/`[right]`) and commit it with `buy` (aliases: `guess`, `order`, `enter`, `go`, `submit`, `[buy]`). The view always shows your pick's cost against the budget and warns when it is over; adjusting the pick also reports how many square feet it covers. After an exact buy your pick carries into the next job as the starting count, and after losing a life it is set to the revealed exact count so `buy` confirms the retry. Illegal input — an unknown command, a bare number with no job running, `buy 100`, extra words after `score`/`quit`/`help`/`+` — explains itself and changes nothing; no try is spent.
- **Tries and lives:** 3 tries per job and 3 lives per round in rounds 1–2 (2 tries from round 3, 2 lives from round 4). A miss costs 10 points and tells you exactly how much floor would stay uncovered or how much money you wasted; the last try on a job is flagged. Spending all tries reveals the exact count, costs a life and retries the job with the pick set to that count; losing the last life ends the round.
- **Scoring:** an exact buy awards `round × (100 × job + 25 × spare tries + 10 × streak) − 15 × round × hints used`, so clean, hint-free streaks in later rounds pay best. The round, score, lives, tries, streak, hints and the exact-buy award available right now are always on screen; `score` (aliases: `status`, `[score]`) repeats them as a message.
- **Hints:** `hint` (aliases: `clue`, `[hint]`) gives up to three stepped hints per job — room area, area with cuts, then the divide-and-round-up step — each taking `15 × round` points off that job's award.
- **Undo:** `undo` takes back your last game move (pick change, hint or buy, including a winning or losing one). With no game move to take back it falls through to the workspace undo below.
- **Leaving:** `quit` (aliases: `stop`, `exit`, `leave`) abandons the round and returns to the calculator, keeping the round tier so `play` restarts that round (`reset` returns to round 1). The calculator itself is paused mid-job so it cannot answer the job for you; it is available before a campaign, after a win/loss, or after `quit`.

Every host shows the same button row — `[Play] [Buy] [+] [-] [Hint] [Undo] [Score] [Next] [Reset]` (57 columns) — so the default-controls deck, the text box and the terminal all drive the game, and the semantic view also carries Play/Buy/Hint/Undo/Score/Next actions. Every word, arrow and bracketed-button alias canonicalises to the same handler before any state, snapshot or history record is written, so saved tapes keep one canonical move per action however it was typed or tapped.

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

Legacy snapshots are unchanged: `floor <length> <width> <coverage> <price> <extra>` (or empty with no calculation), and old saves restore exactly as before. A running or finished round appends one `game …` record carrying job, score, lives, tries, pick, hints, streak, status and the one-step undo state, so host saves and workspace presets restore the whole game; a game with no calculation saves as just that record. The round and undo-round fields are additive at the end of the record: pre-rounds records omit them and restore as round 1, then re-save in the current form. Corrupt game records — including an inconsistent undo state or an out-of-range round — fall back to a fresh state instead of crashing.

## Platforms and manifest

Declared in `app.toml` (`id = "floor-pack"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/floor-pack`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/floor-pack-web.wasm"`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, execution & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"` and defines 40 inline `expect` checks, including full round-1 and round-2 winning playthroughs, a losing playthrough, legacy and current game snapshot round-trips, alias/illegal-input handling, and the max-tier replay)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/floor-pack/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/stdio/build.sh
```
