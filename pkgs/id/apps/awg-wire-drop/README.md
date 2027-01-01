# Wire Gauge Ampacity & Voltage-Drop Calculator

Choose a wire size and metal, enter the one-way length, current, supply voltage and drop limit, then tap **Calculate**. You can also enter commands one at a time; commands and aliases are case-insensitive on every surface (buttons, text box and terminal), so `PLAY`, `Guess 20` and `WIRE 12AWG` work.

```text
wire 12
run 15
current 10
volts 12
```

12 AWG copper is 3.31 mm² and 5.211 mΩ per metre at 20°C. Over a 15 m run at
10 A, one conductor drops 0.782 V, 6.5% of 12 V. Current goes out and back, so
the circuit as a whole drops 1.563 V, 13.0%, and the planner suggests 4 AWG to
stay within 3%.

## Where the numbers come from

- **Resistance:** from the AWG diameter formula, or the nominal mm² area, with
  copper at 100% IACS (58 MS/m) and aluminium at 61% IACS, at 20°C. Real cable
  runs warmer and a little higher.
- **Ampacity:** NEC Table 310.16 for 30°C ambient and up to three
  current-carrying conductors, at 60°C, 75°C and 90°C insulation. Copper 14, 12
  and 10 AWG and aluminium 12 and 10 AWG also show the NEC 240.4(D) limit on the
  breaker. Metric sizes and 18 and 16 AWG have no 310.16 entry.

Check your local code before you wire anything; this is a planning aid.

| Command                      | What it does                                        |
| ---------------------------- | --------------------------------------------------- |
| `wire <gauge> [metal]`       | Picks a size: `12`, `1/0`, `0000`, `2.5mm2`.        |
| `metal copper \| aluminium`  | Changes the metal.                                  |
| `run <metres>` / `run <n>ft` | Sets the one-way length.                            |
| `current <amps>`             | Sets the load current.                              |
| `volts <supply>`             | Sets the supply voltage for the percentage.         |
| `max <percent>`              | Sets the out-and-back drop to size for.             |
| `play` / `start`             | Starts the 8-round arcade challenge below.          |
| `guess <n>` / bare `<n>`     | Guesses the round's exact whole-number answer.      |
| `+` / `-`, `up` / `down`     | Moves the pick by 1 / 10; `guess` commits it.       |
| `hint` / `clue`              | One hint per round; +15 debt, deducted from awards. |
| `undo`                       | Swaps the pick back; refunds no try/life/debt.      |
| `score`                      | Shows score, round, lives, tries and streak.        |
| `next` / `again` / `restart` | After a win/loss: new variant, tier harder/easier.  |
| `reset`                      | Clears the campaign; calculator setup kept.         |
| `quit` / `stop`              | Leaves the challenge; calculator resumes.           |

## Arcade challenge

The view's button row is state-aware and verbatim — idle
`Buttons: [play] [score] [example] [help]`, mid-round
`Buttons: [+] [-] [up] [down] [guess] [hint] [undo] [score] [quit]`, after
an ending `Buttons: [next] [score] [reset]` — and every label is exactly a
typed command that works in that state, on buttons, text box and terminal
alike (`guess` with no number commits the current pick). Case, `[brackets]`,
`guess=20`/`guess:20` and aliases (`begin`, `submit`, `plus`, …) canonicalise
to the same commands; invalid input meets an `ERROR:` refusal and a
wrong-state command a `NOTICE:` refusal, neither consuming a try, life,
score or debt. `play` starts 8 escalating rounds drawn from the calculator's
own tables and formulas — ampacity, resistance, and one-way and out-and-back
voltage drops for copper and aluminium runs — each asking for one exact
whole-number answer (amps, mΩ/m, mV, or tenths of a percent, as the round
states). The seed picks one of three question variants (`seed % 3`; variant
0 is the original set, so seed 0 plays the legacy game), and restarting
after a win or loss, or quitting, advances to the next variant so a memorised
answer set does not simply replay. Answer with `guess <n>` (alias
`answer <n>`) or a bare number; `+` / `-` moves the pick by 1 and `up` /
`down` by 10 (capped at 999999999) before committing it with `guess`, and
`undo` swaps the pick with the previous one only — it never refunds a try,
life, score or hint debt. Each round allows 3 tries at the normal tier, with
too-low/too-high (and "Close!") feedback; exhausting them costs one of 3
lives and replays the round _without_ revealing the answer (it is only shown
when the campaign ends), and losing the last life ends the campaign. A
correct answer scores 60 plus 20 per try remaining (capped at 3), 10 per
round number and 25 per current streak. One `hint` per round adds 15 **debt**
(repeating it re-shows the same hint for no extra charge; hints give the
method and inputs, never the rounded result): debt is deducted from the next
awards (a round still pays at least 10, leftover debt carries, capped at 120) and survives `undo`, `reset`, `quit` and restart, so it cannot be
wiped. Perfect normal play scores 2020 and earns grade S (A from 1300, B
from 900, C for any other win; a loss grades D from round 7, otherwise F).
Winning escalates a tier for the next campaign (tier 2: 2 tries; tier 3: 2
lives, 2 tries; tier 4: 2 lives, 1 try; +10 per tier above normal per round)
and losing eases one (tier 0: 4 lives, 4 tries, −15 a round, grade capped at
B); no tier beats the 2020 perfect score. The view shows the **GOAL** round,
Score, Round, Lives, Tries, Streak, Pick, Tier and Debt, with a **DANGER**
warning on the last life or try. While a round is live the calculator is
paused and hidden — wire/run/current/volts commands, the form, its results
and `example` are refused or withheld until you guess, `hint` or `quit`, so
a preset calculator is not an oracle — and playing never changes the
calculator inputs; `reset` clears only the campaign and keeps the calculator
setup, variant, tier and debt. Challenge state rides in snapshots as a tenth
`game …` line ending in variant, debt, tier and previous pick; a default
idle snapshot is byte-for-byte the legacy nine-line form, legacy nine-line
snapshots restore with no game running, and previous ten-line snapshots
(game line with eight or nine fields) still restore, a shown legacy hint
converting to 15 debt. Snapshot game fields are checked against reachable
state (one hint a round, debt at most 120, score between the 10-a-round
floor and the perfect-play ceiling for the rounds done, lives/tries within
the tier, live streak shorter than the round, a win only on round 8, a loss
with no lives/tries/streak, and no stored message claiming an ending the
state did not reach), so forged wins, scores and debt are rejected.

## Host ABI & Platform Contracts

`app.toml` declares `id = "awg-wire-drop"`, `name = "Wire Gauge Ampacity & Voltage-Drop Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/awg-wire-drop"`, and `[platforms]` supporting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/awg-wire-drop-web.wasm"`, `purity = "pure"`, `permissions = []`).

- **Host ABI & WANTS Protocol**: `core/App.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), with `core/App.roc:100` declaring `wants = |_model| "{}"` (matching `purity = "pure"`, `permissions = []`) and 50 inline `expect` checks.
- **Adapter Bindings**: `program/main.roc` and `web/main.roc` both export `program = App.program` (building `program/awg-wire-drop.wasm` and `web/awg-wire-drop-web.wasm`), while `stdio/main.roc` exports `program = App.stdio_program` (building `stdio/awg-wire-drop-stdio`).

Run from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/awg-wire-drop/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/awg-wire-drop/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/awg-wire-drop/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/awg-wire-drop/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/awg-wire-drop/test-web.mjs
```

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/awg-wire-drop/app.toml`, `core/App.roc` (1,122 lines, 50 inline `expect` checks at `L926-1115`), and platform build scripts (`base_sha` `08636e07f4e2734429942eaf64f550aeecf36b23`, 0 code-level drift):

| Manifest field (`app.toml`)                 | Declared value                                                                                            | Verified source / artifact                                                                        |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `[app] id`                                  | `"awg-wire-drop"`                                                                                         | `core/App.roc:81` (`app_id = "awg-wire-drop"`) & `records` (`L153-154`)                           |
| `[app] name` / `version`                    | `"Wire Gauge Ampacity & Voltage-Drop Calculator"` / `"0.1.0"`                                             | `core/App.roc:80` (`title`) & manifest metadata                                                   |
| `[app] primary_genre` / `genres`            | `"calculator"` / `["calculator", "everyday-tool"]`                                                        | Wire gauge ampacity & voltage-drop calculator                                                     |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`                                                                              | `program/main.roc` (`App.program`, `core/App.roc:19`) & `program/build.sh` (`awg-wire-drop.wasm`) |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/awg-wire-drop"`                                                                          | `web/main.roc` (`App.program`), `web/build.sh`, & `test-web.mjs`                                  |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `program/main.roc`, `web/main.roc`, `stdio/main.roc` (`App.stdio_program`)                        |
| `[platforms] default_surface` / `line_mode` | `"semantic"` / `true`                                                                                     | `core/App.roc:108-109` (`layout`) & `stdio/build.sh` (`awg-wire-drop-stdio`)                      |
| `[platforms] wasm_bundle`                   | `"web/awg-wire-drop-web.wasm"`                                                                            | `web/build.sh` emits `awg-wire-drop-web.wasm`                                                     |
| `[platforms] purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `core/App.roc:99-100` (`wants = \|_model\| "{}"`)                                                 |
