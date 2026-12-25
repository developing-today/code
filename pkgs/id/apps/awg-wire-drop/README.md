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

| Command                      | What it does                                 |
| ---------------------------- | -------------------------------------------- |
| `wire <gauge> [metal]`       | Picks a size: `12`, `1/0`, `0000`, `2.5mm2`. |
| `metal copper \| aluminium`  | Changes the metal.                           |
| `run <metres>` / `run <n>ft` | Sets the one-way length.                     |
| `current <amps>`             | Sets the load current.                       |
| `volts <supply>`             | Sets the supply voltage for the percentage.  |
| `max <percent>`              | Sets the out-and-back drop to size for.      |
| `play` / `start`             | Starts the 8-round arcade challenge below.   |
| `guess <n>` / bare `<n>`     | Guesses the round's exact whole-number answer. |
| `+` / `-`, `up` / `down`     | Moves the pick by 1 / 10; `guess` commits it. |
| `hint` / `clue`              | Challenge hint, −15 from the round's award.  |
| `score`                      | Shows score, round, lives, tries and streak. |
| `next` / `again` / `restart` | Restarts after a win or loss (new variant).  |
| `reset`                      | Clears the campaign; calculator setup kept.  |
| `quit` / `stop`              | Leaves the challenge; calculator resumes.    |

## Arcade challenge

The declared button row is shown verbatim in the view as
`Buttons: [Play] [Guess] [Hint] [Next]` and drives the same commands as
typing them (`guess` with no number commits the current pick). `play`
starts 8 escalating rounds drawn from the calculator's own tables and
formulas — ampacity, resistance, and one-way and out-and-back voltage drops
for copper and aluminium runs — each asking for one exact whole-number answer
(amps, mΩ/m, mV, or tenths of a percent, as the round states). The seed
picks one of three question variants (`seed % 3`; variant 0 is the original
set), and restarting after a win or loss, or quitting, advances to the next
variant so a memorised answer set does not simply replay. Answer with
`guess <n>` (alias `answer <n>`) or a bare number; `+` / `-` moves the pick
by 1 and `up` / `down` by 10 (capped at 999999999) before committing it with
`guess`. Each round allows 3 tries, with too-low/too-high (and "Close!")
feedback; exhausting them costs one of 3 lives and replays the round
*without* revealing the answer (it is only shown when the campaign ends),
and losing the last life ends the campaign. A correct answer scores 60 plus
20 per try remaining, 10 per round number and 25 per current streak, minus
15 for the round's one `hint` (repeating `hint` re-shows it for no extra
charge; hints give the method and inputs, never the rounded result). Perfect
play scores 2020 and earns grade S (A from 1300, B from 900, C for any other
win; a loss grades D from round 7, otherwise F). The view shows the
**GOAL** round, Score, Round, Lives, Tries, Streak and Pick, with a
**DANGER** warning on the last life or try. While a round is live the
calculator is paused — wire/run/current/volts commands, the form and
`example` are refused until you guess, `hint` or `quit` — and playing never
changes the calculator inputs; `reset` clears only the campaign and keeps
the calculator setup. After round 8 you win; `next`/`again`/`restart` then
starts a fresh campaign on the next variant. Challenge state rides in
snapshots as a tenth `game …` line whose last field is the variant; an idle
variant-0 snapshot is byte-for-byte the legacy nine-line form, legacy
nine-line snapshots restore with no game running, and previous ten-line
snapshots (game line without the variant field) still restore as variant 0.
Snapshot game fields are checked for plausibility (score at most 2020 and
at most 375 per completed round, live streak shorter than the round, a win
only on round 8, a loss with no lives/tries/streak), so forged wins and
scores are rejected.

## Platforms and build

`app.toml` declares `[app]` (`id = "awg-wire-drop"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/awg-wire-drop"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/awg-wire-drop-web.wasm"`, `purity = "pure"`, and `permissions = []`; `core/App.roc` implements `wants = |_model| "{}"` and 42 inline `expect` checks).

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
