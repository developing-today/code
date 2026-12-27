# Units and currency (`calc-units-fx`)

Unit arithmetic with dimension checking, plus currency conversion, the fourth app in the Starter Conformance Library calculator family (#21551). It is a pure (L1) Roc app that runs on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet` and `roc-ssh`.

Every quantity is a Roc `Dec` value in SI base units with a dimension vector (length, mass, time, currency). Adding metres to seconds is refused as a dimension mismatch, and `1 ft + 3 in to cm` is exactly `38.1 cm`.

## Manifest and capabilities

`app.toml` declares `route = "/calc-units-fx"` (`mode = "adapter"`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/calc-units-fx-web.wasm"`, `purity = "pure"`, and `permissions = []`. `core/App.roc` implements `wants` as `"{}"` (no host subscriptions or capability requests).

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
- `play` (also `start`/`begin`/`next`/`again`), `guess <n>` or a bare `<n>`, `hint`/`clue`, `undo`, `quit`, `score`: the conversion challenge below
- Command verbs are case-insensitive (`Play`, `HINT`, `Reset` all work; unit names keep their case), and a command with trailing junk is refused with `ERROR usage: …` and changes nothing. Both views declare the button row `Buttons: [play] [guess] [hint] [undo] [next] [quit] [score] [help] [reset]`, and every label parses verbatim as a command.

Units: `m km cm mm um in ft yd mi nmi`, `kg g mg t lb oz st`, `s ms min h hr day wk`, `L mL gal qt` (US gallon and quart), `ha acre`, `J kJ cal kcal Wh kWh`, `W kW`, `N`, `Pa kPa bar atm`, `Hz`, `degC degF K`, and currency codes.

Input and arithmetic bounds enforced in `core/App.roc`:

- Expressions are capped at `160` UTF-8 bytes (`ERROR expression too long`) and numeric literals at `32` bytes.
- Intermediate and final `Dec` magnitudes are bounded at `10^19` (`ERROR overflow`).
- The conversion tape retains at most the `8` most recent entries.

## Conversion challenge

`play` starts a 6-round arcade challenge on top of the calculator: guess each conversion as a whole number within the round's tolerance. The seed picks one of four quantity variants per round (seed 0, campaign 1: 10 mi to km (±1), 100 degC to degF (±5), 5 ft to cm (±5), 100 USD to EUR at the pinned rate (±3), 60 mi/h to km/h (±2), and 2 kWh to kJ (±100); other seeds/campaigns ask e.g. 20 mi, 50 degC, 6 ft, 50 USD, 30 mi/h, 1 kWh). You have 3 lives with 3 tries each; a wrong guess says higher or lower with a `DANGER` warning (the last life is flagged in every prompt), and running out of tries costs a life and 50 score. Each round allows 2 hints (the conversion rule, then a range), each −15 from that round's award of `100*level + 25*(tries-1) + 10*streak + 25*difficulty - 15*hints` — a perfect first-try first campaign scores 2550 and grade S; losing grades D/F by progress. Paid-for hints stay visible in prompts, `score`, `help` and after a snapshot restore. Starting again after a begun game rotates the quantity variant, and winning raises the difficulty for the next campaign (tolerances tighten, awards grow by 25 per difficulty step); losing rotates the variant without raising difficulty. `undo` steps back one game move but never refunds what it revealed or spent — hints, tries, lives, streak and score penalties stay spent, a won/lost game cannot be resurrected, and using the calculator after `quit` clears the undo so quit → calculate → undo cannot bypass the pause (quit → undo alone still resumes). `quit` leaves with your score, and `score` reports the state. While a round is live the calculator is paused (`GAME PAUSED …`); `help` (which re-shows the prompt) and `reset` still work, and quitting, winning or losing hands the calculator back. `reset` clears the tape, supplied rates and any game, but keeps the seed, campaign rotation and earned difficulty — a begun game rotates on reset rather than farming the first variant again. With no game running the app is exactly the plain calculator.

## Currency rates

The app carries the ECB euro foreign exchange reference rates of 2026-12-09 (29 currencies plus EUR) and always shows where its rates come from: `pinned ECB 2026-12-09 (offline)`, plus any codes supplied with `rate`. Currency results are shown to two decimals.

The calculator family design marks this app L5 (optional `http.fetch`, degrading to L1 offline). No `roc-world` host delivers `http.fetch` results to Roc apps yet, so this slice ships the L1 offline mode only and declares no permissions. A host that gains fetch can feed fresh rates through the same `rate` line, and the provenance banner will name them as supplied.

## Records and snapshots

- `records` emits JSON with `app_id` (`"calc-units-fx"`), `rates_source` (`"ECB euro reference rates"`), `rates_date` (`"2026-12-09"`), `rates_mode` (`"pinned"` or `"pinned+supplied"`), `supplied` (array of `{ code, per_eur }`), `tape` (array of `{ input, result }`), and `game` (`{ level, score, lives, tries, streak, status, hints, campaign, difficulty }`, status 0 = no game, 1 = playing, 2 = won, 3 = lost).
- `snapshot` emits JSON `{ steps, supplied, tape, seed, game_level, game_score, game_lives, game_tries, game_hints, game_streak, game_status, game_campaign, game_difficulty, game_prev_*, game_has_prev }` (the `game_prev_*`/`game_has_prev` fields carry the one-step undo state, including campaign/difficulty).
- `restore` decodes JSON, falls back to `init(0)` on malformed JSON, keeps the last `8` tape entries with non-empty, bounded `input`/`result`, and replays valid `supplied` overrides against the pinned table. Game and undo fields are sanitized to a coherent, overflow-safe state (level/lives/tries/hints/streak/score/campaign/difficulty/steps clamped), so a tampered snapshot cannot mint lives or score. Legacy snapshots without game keys restore as the plain calculator with `last_msg` `"RESTORED"`; a mid-challenge snapshot restores the round and re-shows its prompt including any paid-for hints (won/lost snapshots show the final score and grade).

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 97 `expect` tests):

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
