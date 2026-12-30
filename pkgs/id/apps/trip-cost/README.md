# Trip Cost

[Open Trip Cost](https://id-launchpad.developing-today.workers.dev/try/#trip-cost) to estimate fuel use, cost, and an even split among travelers. For a round trip include both legs in the distance.

On a line-based host, try `trip 300 30 3.5 2`. A 300-mile trip averaging 30 miles per gallon uses 10 gallons. At $3.50 per gallon, two people each pay $17.50. Single-line commands are bounded to 160 UTF-8 bytes (`core/App.roc`).

Enter total miles from 0.01 to 99999.99 and miles per gallon from 0.01 to 9999.99, both with up to two decimal places. Choose a price from $0 to $999.999 per gallon and 1 to 100 travelers. Use the same gallon measure for efficiency and price.

The estimate covers fuel only. The app calculates cost using the exact distance and efficiency ratio, then rounds once to cents, with half cents rounded up. Each leftover cent goes to a different traveler. Displayed gallons round separately to thousandths.

Use `example` to try the sample, `help` for usage, or `reset` to clear the calculation. A saved copy stores the last valid inputs as a `trip <miles> <mpg> <price> <people>` command string and recomputes the result on open (non-`trip ` snapshots fall back to `init(0)`); challenge state rides along as trailing records (see below), while a fresh calculator snapshot is byte-identical to the legacy form. All calculations are local.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Host ABI & Platform Contracts

Declared in `app.toml` and `core/App.roc`:

- **App metadata:** `id = "trip-cost"`, `name = "Trip Cost"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `topics = ["travel", "finance"]`, `tags = ["road-trip", "fuel", "mileage", "cost-splitting"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"` / `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/trip-cost"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/trip-cost-web.wasm"`
- **Source & WANTS contract:** `purity = "pure"`, `permissions = []`; `core/App.roc` (39 inline `expect` checks) implements `wants = |_model| "{}"` at `core/App.roc:36`, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `App.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/trip-cost-web.wasm`): binds `App.program`
  - `stdio/main.roc` (`roc-stdio`): binds `App.stdio_program`

## Tests and builds

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 39 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/trip-cost/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/trip-cost/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/trip-cost/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/trip-cost/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/trip-cost/test-web.mjs
```

## Challenge mode

Type `play` for the 8-job arcade challenge: exact fuel cost in cents
for eight escalating trips (miles, mpg and price per gallon given).
Answer exactly with `answer <n>` (or a bare number, or set a pick
with `++`/`+`/`+5` and `--`/`-`/`-5` - steps of 1000/100/5 that snap
to their step, so every exact answer is reachable with buttons alone -
then `answer`); too low falls short and too high overshoots. Three
tries per job, three lives per campaign, and streak bonuses. The
display carries GOAL, DANGER, SCORE and GRADE lines; a win grades
S/A/B/C/D by score and raises the tier (harder trips, higher S-grade
target) for the next campaign, while a loss or forfeit grades F and
eases the tier back down.

Hints are priced, not free: three staged `hint`s per job each add 15
hint debt (capped at 360 total, no free repeats), paid out of future
awards. Hint debt survives `quit`, `reset`, life loss and snapshot
restore, so it cannot be erased by abandoning a job. `quit` or
`reset` mid-job forfeits the campaign (grade F); burning a life does
not reveal the answer. Every attempt - and every life lost -
re-rolls the trips via an attempt salt, so identical questions are
never replayed for free. `undo` restores only the pick - tries,
hints, debt, score and lives stand - and a finished campaign cannot
be undone. `next` restarts after a win or loss. The calculator
(example and workspace included) is paused mid-job so it cannot leak
an answer, and junk input is a loud `ERROR: ...` that changes
nothing.

Buttons are state-aware and verbatim lowercase commands, e.g. during
a job: `Buttons: [answer] [++] [+] [+5] [-5] [-] [--] [hint] [undo]
[score] [quit] [help]`; after a win/loss: `Buttons: [next] [score]
[quit] [reset] [help]`. Panel actions carry the same labels. A
running campaign is carried in the snapshot as a trailing `game ...`
record plus an additive `arcade <debt> <salt> <tier> <next-tier>`
record, validated as a reachable state on restore (score caps per
cleared job and tier, sane lives/tries/streak, bounded debt/salt);
legacy calculator snapshots restore unchanged.
