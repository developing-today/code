# EV Charging Time & Cost Planner

Enter `charge 60 20 80 7.4 30 5` for a 60 kWh battery charged from 20% to 80% on a 7.4 kW charger at 30 cents per kWh in a car using 5 km per kWh. The session needs 36.0 kWh, takes 36 / 7.4 = 4.86 hours at full power (displayed 4.9 h, 4 h 52 min), and costs 36 x 30 = 1080 cents ($10.80). Per 100 km the car uses 20.0 kWh, costing $6.00. Sessions ending at or above 80% carry the taper note: most chargers slow down near full, so real time may be longer.

This app is distinct from power-cost, which prices a household appliance over a billing period and models no battery or state-of-charge window. All arithmetic is exact integer arithmetic (tenths of a kWh and of a kW, whole cents), rounded once at display. Invalid entries leave the previous result intact.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `preset defaults` (featured presets: `home-l2`, `garage-11kw`, `dc-fast`), `presets`, `history`, `history clear`, `pin a [seq]`, `pin b [seq]`, `pins clear`, `compare`, `undo`, `redo`, `ascii` (escape-free `<= 78`-column view), and `export csv|md|json|graph`.

Circuit-model helpers (powered by `id-circuits` `Runtime`): `need <minutes> <kw> [eff_pct]` (`Runtime.energy_for`) and `charger <kwh> <minutes> [eff_pct]` (`Runtime.load_for`).

## Challenge mode

Type `challenge` (or press `[Challenge]`) for arcade rounds built from the planner's own math, rotating from a seed-chosen starting kind through charge time (answer in minutes), charge cost (answer in cents), and range added (answer in km), each to the nearest whole unit. The scenario table progresses by round while a seed/round hash jitters battery, charger, tariff, and efficiency, so different seeds give different answers and wrapping the table never repeats a round verbatim; levels rise every 3 rounds with wider jitter and larger batteries/tariffs. Answer with a plain number, optionally with the matching unit (a mismatched unit, an absurd magnitude, or other invalid input is explained and never consumes a try). You get 3 tries/lives per round, with too-high/too-low feedback and a danger warning on the last try. A correct answer scores 100 plus 10 per current streak (bonus capped at +50) and earns a grade (S/A/B/C/D by tries left and hint use; F for a loss); `hint` costs 25 points from the live score, once per round (debt if the score is 0); `next` banks your score into the next round — a win escalates the level, a loss eases it on a fresh board — and `skip` mid-round costs 25 without revealing the answer (answering wrong or skipping resets the streak). Net hint/skip debt, capped at 100, carries into a fresh game across `reset`, `quit`, `restart`, `reset all`, and snapshot restore, so it cannot be laundered away; clearing history or undoing to idle also advances the seed, so a memorised board cannot be replayed. Junk or wrong-arity input is an error with no state change in every state. The goal is 300 points. `challenge`/`restart` start a fresh game with a new seeded sequence, `reset` clears the game while preserving the calculator and workspace (`reset all` clears everything), and `quit`/`exit`/`stop` end a game; commands and aliases (`play`/`start`/`game`/`arcade`/`quiz`/`race`, `skip`/`continue`, `clue`, `back`, `?`/`h`/`menu`) are case-insensitive. The state-aware `Buttons:` row (for example `Buttons: [Hint] [Skip] [Undo] [Reset] [Help]` while a round is live; `[Hint]` drops once paid for and idle shows only `[Challenge] [Help]` until there is history to reset) plus labelled score/goal/grade/danger/level show in every state in the view and records, and every label shown works typed verbatim, brackets included. While a game is live the calculator and workspace commands are paused so they cannot be used as an oracle for the answer; the setup is preserved and resumes on `quit`/`reset`. `undo` reverses navigation only (start, skip, next, quit, reset, restart) and never refunds a guess, hint, win, or loss.

## Hosts and checks

Use `example` to try it, `reset` to clear a challenge while preserving the calculator, and `reset all` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the canonical snapshot string (`charge <kwh> <from> <to> <kw> <tariff> <eff>`); snapshots are additive over that legacy format, appending an `|ev1:...` seed/challenge suffix only when a game is live, carried debt is owed, or the seed is non-zero (a trailing ease field appears only after a loss has eased the level), so legacy snapshots restore exactly as before (seed 0, no challenge) and challenge play never disturbs the saved calculation. The undo stack is not persisted, a suffix that does not decode to a reachable state (re-derived scenario/kind/answer, consistent grade, bounded score/debt/streak/ease, single token, bounded length) is dropped with the calculator kept, and malformed legacy snapshots fall back cleanly to the initial state.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest Metadata (`app.toml`)

- **App ID & Route:** `ev-charging-planner` (`version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/ev-charging-planner`, `wasm_bundle = "web/ev-charging-planner-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity, Wants & Tests:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and includes 47 inline `expect` tests).
