# Floor Pack

[Open Floor Pack](https://id-launchpad.developing-today.workers.dev/try/#floor-pack). Floor Pack is now a game with a calculator attached: clear eight flooring jobs per round by buying the **exact** whole-box count for each room — too few leaves floor uncovered, too many wastes money — across five escalating rounds and six seed layouts, then use the same exact arithmetic as a free calculator between campaigns.

## The game

Type `play` to start (or `help`/`goal`/`rules`/`?` for the goal and commands). Each job shows the `GOAL:` line with the live score and the award for buying exact right now, the room size, square feet per box, price per box, cut allowance and a budget that always covers the exact buy (its headroom varies by zero, one or two whole boxes, so dividing budget by price does not reveal the count). Jobs escalate from a 10×8 ft room with no cut allowance to a 25×18 ft room at +20% for cuts on the original layout, with pricier boxes along the way. Warning/`DANGER:` lines flag an over-budget pick, your last try and your last life.

- **Goal:** clear all 8 jobs in a round. Finishing job 8 wins the round; running out of lives loses it. `next` (or `play`/`again`/`restart`) after a win starts the next, harder round on a new layout with your score and streak (capped at 8) carried over; after a loss it retries the same round from zero on a new layout — a loss never escalates. `reset` clears back to round 1 (workspace kept) and, from a live or finished campaign, advances the layout. Each finished round grades S/A/B/C/D/F from the points gained in that round; a loss always grades F and a scrappy win can grade D or F.
- **Rounds 1–5 and layouts 1–6:** each round replays the eight jobs harder — rooms grow (length +1 ft per round, width +1 ft every two rounds), the cut allowance rises 5 points per round, boxes cost $2.50 more per round, tries drop from 3 to 2 at round 3, lives drop from 3 to 2 at round 4, and awards and hint costs scale with the round number. The host seed picks one of six layouts (`seed % 6`; seed 0 is the original job set, so legacy snapshots replay identically), and winning, losing, quitting or resetting a campaign advances the layout, so a replay is never the memorised or revealed answer key. Round 5 is the max tier: winning it and typing `next` replays round 5 at full difficulty on a new layout with score and streak still carried.
- **Buying:** `buy <n>` commits a count; a bare number (`7`) also buys. Or set a pick with `+` / `-` (aliases: `up`/`right`/`arrowup`/`arrowright`/`w`/`d` and `down`/`left`/`arrowdown`/`arrowleft`/`s`/`a`, plus `more`/`less`, and the bracketed button labels `[+]`/`[-]`/`[left]`/`[right]`) and commit it with `buy` (aliases: `guess`, `order`, `enter`, `go`, `submit`, `[buy]`). The view always shows your pick's cost against the budget and warns when it is over. After an exact buy your pick carries into the next job as the starting count. Illegal input — an unknown command, a bare number with no job running, `buy 100`, `buy 4.0`, extra words after `score`/`quit`/`help`/`+` or after a bracketed button label — is a loud `ERROR:` and changes nothing; no try is spent.
- **Tries and lives:** 3 tries per job and 3 lives per round in rounds 1–2 (2 tries from round 3, 2 lives from round 4). A miss costs 10 points and reports only direction and rough distance (close/well off) — never an exact shortfall or waste figure that would hand over the count; the last try on a job is flagged `DANGER:`. Spending all tries costs a life and retries the job with the exact count still hidden and bought hints still bought; losing the last life ends the round and only then reveals the count.
- **Scoring:** an exact buy awards `round × (100 × job + 25 × spare tries + 10 × streak) − 15 × round × hints used`, so clean, hint-free streaks in later rounds pay best. The round, score, lives, tries, streak, hints and the exact-buy award available right now are always on screen; `score` (aliases: `status`, `[score]`) repeats them as a message.
- **Hints:** `hint` (aliases: `clue`, `[hint]`) gives up to three stepped hints per job — room area, area with cuts, then the divide-and-round-up step — each taking `15 × round` points off that job's award. Hints stay bought across a lost life and cannot be refunded.
- **Undo:** `undo` takes back a pick change only. Hints and buys reveal information, so they are never refunded, and a finished round cannot be resurrected; mid-round undo never falls through to the workspace. Between campaigns `undo` is the workspace undo below.
- **Leaving:** `quit` (aliases: `stop`, `exit`, `leave`) abandons the round and returns to the calculator, keeping the round tier but advancing the layout so `play` restarts that round with different rooms (`reset` returns to round 1). The calculator and the whole workspace (presets, history, pins, compare, redo, export) are locked mid-round so they cannot answer, rewind or save-scum the job; they reopen between campaigns. Using the calculator after a win/loss clears the finished campaign (tier and layout kept) instead of pre-solving the next round.

Every host shows a state-aware `Buttons:` row whose `[label]`s are verbatim commands that work when tapped in that state, with invalid actions omitted: idle `[play] [score] [help] [example] [reset]`, mid-round `[buy] [+] [-]` plus `[hint]` while hints remain and `[undo]` while a pick can be taken back, then `[score] [quit] [help]`, and after a win/loss `[next] [score] [quit] [help] [example] [reset]`. The semantic view carries the same actions with the same labels. Capitalised or shouted verbs canonicalise to lowercase, and every word, arrow and bracketed-button alias converges on the same handler (keeping any extra words, so junk is refused) before any state, snapshot or history record is written.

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

Legacy snapshots are unchanged: `floor <length> <width> <coverage> <price> <extra>` (or empty with no calculation on the original layout/round), and old saves restore exactly as before. A running or finished round appends one `game …` record carrying job, score, lives, tries, pick, hints, streak, status and the pick-undo state, so host saves and workspace presets restore the whole game; a game with no calculation saves as just that record. Round, undo-round, layout and round-start-score fields are additive at the end of the record: pre-rounds records omit them and restore as round 1 on layout 1, then re-save in the current form. An idle non-legacy layout/round rides as a trailing `variant V round R` suffix. Corrupt or unreachable game records — minted score, lives/tries beyond the round's allowance, an inconsistent undo state, an out-of-range round or layout — fall back to a fresh state instead of crashing, and a forged undo state cannot refund a hint.

## Platforms and manifest

Declared in `app.toml` (`id = "floor-pack"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/floor-pack`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/floor-pack-web.wasm"`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, execution & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"` and defines 55 inline `expect` checks, including full round-1 and round-2 winning playthroughs, button-only winning and losing playthroughs, seed-layout and quit/reset layout advance, workspace-lock and junk-input regressions, forged-snapshot refusal, legacy and current game snapshot round-trips, and the max-tier replay)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/floor-pack/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/floor-pack/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/floor-pack/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/floor-pack/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/floor-pack/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/floor-pack/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app floor-pack
```

## Host ABI & Platform Contracts

This app implements the canonical host ABI contracts documented in
[`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and
[`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md):

- **Entrypoint bindings:** `program/main.roc` wires `App.program` for `roc-world`, `web/main.roc` wires `App.program` for `roc-web-wasm` (`web/floor-pack-web.wasm`), and `stdio/main.roc` wires `App.stdio_program` for `roc-stdio`.
- **Manifest contract (`app.toml`):** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
- **Capability subscription (`wants`):** conforms to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md); `core/App.roc` defines `wants = |_model| "{}"` (lines 35–36), requesting no host capabilities and matching the pure manifest declaration.

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "floor-pack"`, `name = "Floor Pack"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/floor-pack"`.
- **Platforms & purity:** `supported` lists all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/floor-pack-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source anchors:** `App.program` (`core/App.roc:11-21`), `App.stdio_program` (`23-28`), `wants = |_model| "{}"` (`35-36`), `layout` (`47-48`), `records` (`88-89`), `snapshot` (`1191-1192`), `restore` (`1211-1212`), and `55` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app floor-pack` alongside the `roc check` and `roc test` commands above.
