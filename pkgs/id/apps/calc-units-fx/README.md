# Units and currency (`calc-units-fx`)

Unit arithmetic with dimension checking, plus currency conversion, the fourth app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

Every quantity is a Roc `Dec` value in SI base units with a dimension vector (length, mass, time, currency). Adding metres to seconds is refused as a dimension mismatch, and `1 ft + 3 in to cm` is exactly `38.1 cm`.

## Host ABI & Platform Contracts

`app.toml` declares `id = "calc-units-fx"`, `name = "Units and currency"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/calc-units-fx"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/calc-units-fx-web.wasm"`, `purity = "pure"`, and `permissions = []`.

- **Source & WANTS contract:** `core/App.roc` (128 inline `expect` checks) implements `wants = |_model| "{}"` at `core/App.roc:1746` (no host subscriptions or capability requests), conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `App.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/calc-units-fx-web.wasm`): binds `App.program`
  - `stdio/main.roc` (`roc-stdio`): binds `App.stdio_program`

- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (`purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:1746` and 128 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

## Commands and limits

The same line protocol works on every surface:

- `<expr>` or `<expr> to <unit>`: for example `1 mi to km`, `60 mi/h to km/h`, `3 kg * 2 m / s^2`, `100 USD to GBP` or `20 EUR + 10 USD`. Expressions use `+ - * /`, `^` with a whole exponent from -8 to 8, and parentheses; a unit written after a number multiplies it. Without `to`, the result is shown in SI base units (`m kg s`) or in EUR.
- `<n> degC|degF|K to degC|degF|K`: temperature conversion. Temperatures carry an offset, so they convert only on their own.
- `convert <expr>`: the same thing, spelled as a command
- `rates`: show where the currency rates come from
- `rate <CODE> <units per EUR>`: supply or override one rate (three-letter code other than `EUR`; value must be `> 0` and `<= 10^9`)
- `pinned`: go back to the pinned table
- `units`: list unit names
- `clear`: clear the tape
- `play` (also `start`/`begin`/`next`/`again`), `guess [<n>]` or a bare `<n>`, `hint`/`clue`, `undo`, `quit`, `score`: the conversion challenge below. A bare `guess` submits the button guess built with `add1`/`add10`/`add100`/`add1000`/`sub1`/`sub10`/`sub100`/`sub1000` (shown in every prompt, capped at 99999, floored at 0), so a whole game can be played from the Buttons row alone
- `reset`: clear only the game; the tape and supplied rates are setup and survive (`clear`/`pinned` remove those), as do the seed, campaign rotation and unpaid hint debt (a won game still raises difficulty, a lost game eases it)
- Command verbs are case-insensitive (`Play`, `HINT`, `Reset` all work; unit names keep their case, but the `to` keyword folds too, so `1 mi TO km` works), tabs count as whitespace, an empty line re-shows the prompt/ready line instead of doing nothing silently, and a command with trailing junk is refused with `ERROR usage: …` and changes nothing. Both views declare a state-aware button row — idle `Buttons: [play] [score] [help] [reset] [rates] [units] [clear]`, mid-round the `add*`/`sub*` builders plus `[guess]` and whichever of `[hint]`/`[undo]` can still do something, finished `[next] …` — and every label shown parses verbatim as a command valid in that state. The semantic layout's actions mirror the same state.

Units: `m km cm mm um in ft yd mi nmi`, `kg g mg t lb oz st`, `s ms min h hr day wk`, `L mL gal qt` (US gallon and quart), `ha acre`, `J kJ cal kcal Wh kWh`, `W kW`, `N`, `Pa kPa bar atm`, `Hz`, `degC degF K`, and currency codes.

Input and arithmetic bounds enforced in `core/App.roc`:

- Expressions are capped at `160` UTF-8 bytes (`ERROR expression too long`) and numeric literals at `32` bytes.
- Intermediate and final `Dec` magnitudes are bounded at `10^19` (`ERROR overflow`).
- The conversion tape retains at most the `8` most recent entries.

## Conversion challenge

`play` starts a 6-round arcade challenge on top of the calculator: GOAL clear all 6 rounds by guessing each conversion as a whole number within the round's tolerance. The seed picks one of eight quantity variants per round (seed 0, campaign 1: 10 mi to km (±1), 100 degC to degF (±5), 5 ft to cm (±5), 100 USD to EUR at the pinned rate (±3), 60 mi/h to km/h (±2), and 2 kWh to kJ (±100); other seeds/campaigns ask e.g. 20 mi, 50 degC, 6 ft, 50 USD, 30 mi/h, 1 kWh, or 15 mi, 10 degC, 4 ft, 75 USD, 20 mi/h, 4 kWh; seeds 0–7 keep their legacy variant and higher seed bits fold in, so seed 8 is not a seed-0 replay). Every view carries explicit `GOAL`/`SCORE` lines (and `DANGER` when a life or try is about to run out). You have 3 lives with 3 tries each; a wrong guess says higher or lower with a `DANGER` warning (the last life and last try are flagged in every prompt), and running out of tries costs a life and 50 score. Each round allows 2 hints (the conversion rule, then a range) at escalating hint debt — the first adds 15, the second 30 — owed against the next correct guess's award of `100*level + tries bonus (50/25/0 for 0/1/2+ misses this round) + 10*streak + 25*difficulty` minus unpaid debt (any remainder carries to the following round). Debt is only paid by a correct guess: `quit`, `reset`, calculator use and snapshot restore all keep it, so taking a hint and bailing out cannot make the rotated next campaign free. Counting misses rather than tries left means a life-loss tries reset cannot re-earn the bonus when the −50 penalty floors at a score of 0. A perfect first-try first campaign scores 2550 and grade S; a win grades S/A/B/C/D by score against the best reachable total at that difficulty (S also needs all 3 lives), and any loss is grade F however deep the run got. Paid-for hints stay visible in prompts, `score`, `help` and after a snapshot restore. Starting again after a begun game rotates the quantity variant, winning raises the difficulty for the next campaign (tolerances tighten, awards grow by 25 per difficulty step up to step 3), and losing rotates the variant and eases difficulty by one step (never below 0), so a hard campaign is a ladder rather than a wall. `undo` steps back one game move but never refunds what it revealed or spent — hints, tries, lives, streak, misses and score penalties stay spent, a won/lost game cannot be resurrected, and using the calculator after `quit` clears the undo so quit → calculate → undo cannot bypass the pause (quit → undo alone still resumes). `quit` leaves with your score, and `score` reports the state. While a round is live the calculator is paused (`GAME PAUSED …`) and the tape — which can hold the very conversion being asked — is hidden from the layout, stdio view and `records` (the snapshot still carries it); `help` (which re-shows the prompt) and `reset` still work, and quitting, winning or losing hands the calculator and tape back. `reset` clears only the game, keeping the tape, supplied rates, seed, campaign rotation and unpaid hint debt (applying the same win-raise/loss-ease difficulty step as `next`) — a begun game rotates on reset rather than farming the first variant again. Junk, out-of-state and trailing-junk commands are loud `ERROR …` refusals that change no game state. With no game running the app is exactly the plain calculator.

## Currency rates

The app carries the ECB euro foreign exchange reference rates of 2026-12-09 (29 currencies plus EUR) and always shows where its rates come from: `pinned ECB 2026-12-09 (offline)`, plus any codes supplied with `rate`. Currency results are shown to two decimals.

The calculator family design marks this app L5 (optional `http.fetch`, degrading to L1 offline). No `roc-world` host delivers `http.fetch` results to Roc apps yet, so this slice ships the L1 offline mode only and declares no permissions. A host that gains fetch can feed fresh rates through the same `rate` line, and the provenance banner will name them as supplied.

## Records and snapshots

- `records` emits JSON with `app_id` (`"calc-units-fx"`), `rates_source` (`"ECB euro reference rates"`), `rates_date` (`"2026-12-09"`), `rates_mode` (`"pinned"` or `"pinned+supplied"`), `supplied` (array of `{ code, per_eur }`), `tape` (array of `{ input, result }`, empty while a round is live so it cannot leak the answer), and `game` (`{ level, score, lives, tries, streak, status, hints, campaign, difficulty, misses, pending, debt }`, status 0 = no game, 1 = playing, 2 = won, 3 = lost).
- `snapshot` emits JSON `{ steps, supplied, tape, seed, game_level, game_score, game_lives, game_tries, game_hints, game_streak, game_status, game_campaign, game_difficulty, game_misses, game_pending, game_prev_*, game_has_prev }` (the `game_prev_*`/`game_has_prev` fields carry the one-step undo state, including campaign/difficulty/misses; `game_misses`/`game_pending`/`game_prev_misses` are additive). Unpaid hint debt rides as an additive suffix (`game_debt`/`game_prev_debt`) that is omitted while both are zero, so a debt-free snapshot encodes byte-identically to the previous form.
- `restore` decodes JSON, falls back to `init(0)` on malformed JSON, keeps the last `8` tape entries with non-empty, bounded `input`/`result`, and replays valid `supplied` overrides against the pinned table (at most 64 supplied codes). Game and undo fields are sanitized to a coherent, overflow-safe state: score is capped at the best total reachable with that many rounds completed at that difficulty, streak at the rounds completed (0 for a lost game, and 0 beside any miss this round), difficulty at the campaign count, misses raised to cover the tries/lives already spent this round (so a forged `misses: 0` cannot re-earn the tries bonus), hint debt raised to at least what the recorded hints cost mid-round, and the undo state must be a plausible predecessor of the current state (including a loss-eased difficulty step) or it is dropped — so a tampered snapshot cannot mint lives, score, free hints, or a resurrected win. Legacy snapshots without game keys restore as the plain calculator with `last_msg` `"RESTORED"`; a legacy mid-round snapshot without `game_misses` derives misses from the tries left. A mid-challenge snapshot restores the round (including the button guess) and re-shows its prompt including any paid-for hints (won/lost snapshots show the final score and grade).

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 128 `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/calc-units-fx/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-units-fx/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-units-fx/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/calc-units-fx/stdio/build.sh
printf '1 mi to km
100 USD to EUR
' | ./pkgs/id/apps/calc-units-fx/stdio/calc-units-fx-stdio
```

Build outputs (`program/calc-units-fx.wasm`, `web/calc-units-fx-web.wasm`, and `stdio/calc-units-fx-stdio`) are gitignored.

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/calc-units-fx/app.toml`, `core/App.roc` (2543 lines, 128 inline `expect` tests), `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` (audited at `origin/main` `7de87a496888`):

| Manifest Key                  | Declared Value (`app.toml`)                                                                                           | Verified Source / Contract                                                                                    | Status |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                    | `"calc-units-fx"`                                                                                                     | `core/App.roc:1709` (`app_id = "calc-units-fx"` in `records`)                                                 | Match  |
| `[app].name`                  | `"Units and currency"`                                                                                                | `README.md` title                                                                                             | Match  |
| `[app].version`               | `"0.1.0"`                                                                                                             | Initial release manifest version                                                                              | Match  |
| `[app].primary_genre`         | `"calculator"`                                                                                                        | Starter Conformance Library calculator family (#21551)                                                        | Match  |
| `[app].genres`                | `["calculator", "everyday-tool"]`                                                                                     | Unit arithmetic and offline FX converter                                                                      | Match  |
| `[program].kind`              | `"roc-world"`                                                                                                         | `program/main.roc:10` binds `App.program` (`core/App.roc:153-163`)                                            | Match  |
| `[program].source`            | `"program/"`                                                                                                          | `program/main.roc` and `program/build.sh` present                                                             | Match  |
| `[interfaces.web].mode`       | `"adapter"`                                                                                                           | `web/main.roc:10` binds `App.program` to `roc-web-wasm`                                                       | Match  |
| `[interfaces.web].route`      | `"/calc-units-fx"`                                                                                                    | Canonical adapter route matching `app.id`                                                                     | Match  |
| `[platforms].supported`       | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10` (`App.stdio_program` at `core/App.roc:165-170`) | Match  |
| `[platforms].default_surface` | `"semantic"`                                                                                                          | Semantic layout surface with state-aware actions                                                              | Match  |
| `[platforms].line_mode`       | `true`                                                                                                                | Line-command expression and challenge protocol                                                                | Match  |
| `[platforms].wasm_bundle`     | `"web/calc-units-fx-web.wasm"`                                                                                        | `web/build.sh:15` outputs `--output=calc-units-fx-web.wasm`                                                   | Match  |
| `[platforms].purity`          | `"pure"`                                                                                                              | `wants` returns `"{}"` unconditionally (`core/App.roc:1745-1746`)                                             | Match  |
| `[platforms].permissions`     | `[]`                                                                                                                  | L1 offline ECB rates only; zero runtime capability requests                                                   | Match  |
