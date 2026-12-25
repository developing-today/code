# Cron & systemd Timer Explainer

Paste a cron line or a systemd `OnCalendar` expression and read what it
means in plain words, with the next five times it runs after a moment you
choose. Calculations run in UTC by default (with an optional fixed display
offset via `tz`); nothing is scheduled.

```text
from 2026-12-11T10:00
cron 0 9 * * 1-5
```

reads `09:00 Monday–Friday`, and the first run after Friday 2026-12-11
10:00 is Monday 2026-12-14 09:00.

## Commands

| Command                                                                | What it does                                                                                                                                                                                               |
| ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cron <minute> <hour> <day> <month> <weekday>`                         | Five cron fields with `*`, values, `a-b` ranges, `,` lists, `/` steps and three-letter names (`JAN`, `mon`). Weekday 0 and 7 are both Sunday.                                                              |
| `cron @daily`                                                          | `@yearly`, `@annually`, `@monthly`, `@weekly`, `@daily`, `@midnight` and `@hourly`. `@reboot` has no run time.                                                                                             |
| `timer <OnCalendar>`                                                   | `[weekdays] [year-month-day or month-day] [hour:minute[:second]]` with `..` ranges, `,` lists and `/` steps, or `minutely`, `hourly`, `daily`, `weekly`, `monthly`, `yearly`, `quarterly`, `semiannually`. |
| `from <time>`                                                          | List runs after a UTC time: `2026-12-11`, `2026-12-11T10:00` or `2026-12-11T10:00:00Z`.                                                                                                                    |
| `tz UTC\|+HH:MM\|-HH:MM`                                               | Set a fixed display offset from `-12:00` to `+14:00` (defaults to `UTC`).                                                                                                                                  |
| `save <name>`, `schedules` / `presets`, `load <name>`, `unsave <name>` | Save, list, load, or remove up to 16 named schedules (1–40 chars `[A-Za-z0-9._-]`).                                                                                                                        |
| `overlaps <from> <hours>`                                              | Find overlapping run times across 2+ saved schedules over a 1–168 hour UTC window.                                                                                                                         |
| `history`, `pin`, `unpin`                                              | Inspect up to 16 recorded commands or toggle workspace pinning (`id.workspace/v1` JSON snapshot).                                                                                                          |
| `example`, `help`, `reset`                                             | The worked example, the help line, and a fresh start.                                                                                                                                                      |
| `play` / `again`                                                       | Start the 8-round arcade challenge below; `again` only after a finished arcade campaign. Neither interrupts a live quiz — `quit` it first.                                                                 |
| `guess <n>` / `<n>` / `guess`                                          | Guess the exact whole-number arcade answer, or commit the pick with a bare `guess` / `enter`. In the quiz, `guess <1-4>` answers instead.                                                                   |
| `+` / `-`, `up` / `down`                                               | Move the arcade pick by 1, or by 10 with `up`/`down`, then commit it with `guess`.                                                                                                                         |
| `hint`                                                                 | Arcade: one hint per round, 15 debt. Quiz: hint for −25 points plus 25 debt, at most 2 per round.                                                                                                          |
| `score`, `quit`                                                        | Show the current game score, or leave the current game and return to the explainer (quitting a live game adds 10 abandon debt).                                                                             |
| `next`                                                                 | Arcade: restart only after a win/loss. Quiz: advance after answering, skip an unanswered question (−1 life), or start a new seed after the game ends.                                                      |
| `challenge [seed]` / `quiz` / `restart`                                | Start the seeded 5-round quiz below (not during a live game); seed defaults to 1, or the finished game's seed. `restart` only after a finished game.                                                       |
| `answer <1-4>` / `1`–`4`                                               | Answer the current multiple-choice quiz question (+100 if correct, −1 life if wrong).                                                                                                                      |

## Arcade challenge

`play` starts an 8-round arcade challenge over the explainer's own
maths, guessing exact whole numbers (`guess <n>`, a bare number, or move
the pick with `+`/`-` — `up`/`down` move it by 10 — and commit with
`guess`/`enter`). Tries per round and lives per campaign depend on the
campaign tier (tier 1: 3 tries, 3 lives); a wrong guess says too
high/too low (and close when near), a failed round repeats at the cost
of a life, and the correct answer is never revealed. The view shows
`GOAL`, `SCORE`, `DANGER`, tier, debt and a verbatim state-aware
`Buttons: ...` row listing exactly the commands accepted right now;
the declared deck actions use those same verbatim commands, as do the
text box and Quake terminal. One `hint` per round adds 15 debt;
quitting a live game adds 10 abandon debt. Debt is paid out of the
final score when a campaign completes and survives `quit`, `reset`
and snapshot restore until then. Finishing earns an S–F `GRADE:`:
a win raises the tier (fewer lives, then fewer tries next campaign),
a loss eases it. `next`/`again` restart only after a win or loss,
`score` reports standing, and `quit` leaves. The explainer (and the
quiz) pause while a round is live. Junk input is a loud `ERROR:` with
no state change and no try spent; command words are case-insensitive.
Arcade state rides in the workspace JSON snapshot (tier/debt as an
additive suffix, omitted at the default); legacy and pre-arcade
snapshots restore with the arcade idle, and incoherent forged game
state restores idle instead of being trusted.

## Challenge quiz

`challenge 1` starts a deterministic, seeded quiz: 5 escalating
rounds, goal 300 points, lives by campaign tier (3 at tier 1). Odd
rounds ask what an expression means in plain words; even rounds ask
when it next runs after Fri 2026-12-11 10:00 UTC — both derived from
the same explain/next-run logic as above, with four options to choose
from (`1`–`4`, `answer <1-4>`, or `guess <1-4>`). The view shows
`GOAL`, `SCORE`, `DANGER`, tier, debt and the same verbatim
state-aware `Buttons: ...` row. A correct answer scores +100 and
builds the streak; a wrong answer or a `next` skip costs a life and
never reveals the correct option; `hint` costs 25 points plus 25 debt
(at most 2 per round, starting score is minus any debt owed). Reach
300 by the end of round 5 to win an S–F grade and raise the tier;
lose all lives (or finish below the goal) for grade F and an eased
tier — `challenge` restarts the seed, `next` starts the next seed,
both only once the game has finished. The explainer, `example` and
`play` pause while a quiz round is live, so the explainer cannot be
used as an oracle. Quiz state rides along in the workspace JSON
snapshot; legacy snapshots and pre-quiz JSON restore with the quiz
inactive, and explaining expressions works exactly as before.

## Two rules worth knowing

- When cron sets both the day of month and the day of week, a day runs if
  either matches, so `0 0 13 * 5` runs on every 13th and every Friday.
- systemd runs on a day only when the weekday and the date both match, so
  `Fri *-*-13 00:00` runs on Friday the 13th alone.

Runs are searched up to twelve years ahead; `0 0 31 2 *` has none. Single-line commands are capped at 1024 bytes (`core/App.roc`).

## Not supported

Time zones in `OnCalendar`, `~` last-day dates, `L`, `W` and `#` cron
extensions, and seconds or year fields in cron lines.

## Platforms and build

`app.toml` declares `[app]` (`id = "cron-explain"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/cron-explain"`), and `[platforms]` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` with `wants = |_model| "{}"`, and `wasm_bundle = "web/cron-explain-web.wasm"`).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc        # 55 expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
