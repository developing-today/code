# Wire Gauge Ampacity & Voltage-Drop Calculator

Choose a wire size and metal, enter the one-way length, current, supply voltage and drop limit, then tap **Calculate**. You can also enter commands one at a time.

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
| `challenge` / `restart`      | Starts (or restarts) the arcade quiz below.  |
| `answer <gauge>` / `guess`   | Answers a challenge round, e.g. `answer 4`.  |
| `hint`                       | Challenge hint, costing 25 points.           |
| `next` / `skip`              | Next challenge level; skipping costs a life. |

## Arcade challenge

The button row **[Challenge] [Hint] [Next] [Help]** is shown in the view and
drives the same commands as typing them. `challenge` starts a seeded,
deterministic 5-round quiz: each round gives a metal, one-way run, current,
supply voltage and maximum out-and-back drop, and asks for the thinnest AWG
gauge that stays within the limit (the same sizing test as the calculator's
advice). Rounds escalate — longer runs, more current, tighter limits, and an
aluminium round. A correct `answer <gauge>` (alias `guess`, e.g. `answer 2/0`)
scores 100 points plus 10 per current streak; `hint` costs 25 points (once
per round) and gives the resistance ceiling to beat; a wrong answer or
skipping with `next` costs one of 3 lives, with a **DANGER** warning at 1
life. The view shows live Level, Score/400 Goal, Streak and Lives. After
round 5 (or when lives run out) you win with at least 400 points, otherwise
it's game over; `challenge`, `restart` or `next` then starts a fresh game.
Playing the challenge never changes the calculator inputs, and old snapshots
without challenge state still restore.

## Platforms and build

`app.toml` declares `[app]` (`id = "awg-wire-drop"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/awg-wire-drop"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/awg-wire-drop-web.wasm"`, `purity = "pure"`, and `permissions = []`; `core/App.roc` implements `wants = |_model| "{}"` and 25 inline `expect` checks).

Run these commands in the pinned ID build environment, starting in this app's directory:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
