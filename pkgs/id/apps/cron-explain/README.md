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
| `play` / `again`                                                       | Start the 8-round arcade challenge below (clears any quiz in progress).                                                                                                                                    |
| `guess <n>` / `<n>` / `guess`                                          | Guess the exact whole-number arcade answer, or commit the pick with a bare `guess` / `enter`. In the quiz, `guess <1-4>` answers instead.                                                                  |
| `+` / `-`, `up` / `down`                                               | Move the arcade pick by 1, or by 10 with `up`/`down`, then commit it with `guess`.                                                                                                                         |
| `hint`                                                                 | Arcade: hint shaving 15 off the round's award. Quiz: hint for −25 points, at most 2 per round.                                                                                                             |
| `score`, `quit`                                                        | Show the current game score, or leave the arcade challenge / quiz and return to the explainer.                                                                                                             |
| `next`                                                                 | Arcade: restart after a win/loss (blocked mid-round). Quiz: advance after answering, skip an unanswered question (−1 life), or start a new seed after the game ends.                                       |
| `challenge [seed]` / `quiz` / `restart`                                | Start (or restart) the seeded 5-round quiz below; seed defaults to 1, or the current game's seed.                                                                                                          |
| `answer <1-4>` / `1`–`4`                                               | Answer the current multiple-choice quiz question (+100 if correct, −1 life if wrong).                                                                                                                      |

## Arcade challenge

`play` starts an 8-round arcade challenge over the explainer's own
maths, guessing exact whole numbers (`guess <n>`, a bare number, or move
the pick with `+`/`-` — `up`/`down` move it by 10 — and commit with
`guess`/`enter`): runs per hour for `*/15`, per week for weekday 09:00,
per day for `*/3` hours and an inclusive 8–18 hour range, a weekday
total for `*/20 9-17`, the next-run hour after Fri 2026-12-11 10:00 UTC,
December 2026 runs under cron's either-or day rule (`0 0 13 * 5`), and
runs per day for `*/12`. Three tries a round, three lives a campaign; a
wrong guess says too high/too low (and close when near), a failed round
repeats at the cost of a life, and the view shows `GOAL round n/8`,
score/lives/tries/streak/pick and a `DANGER` line on the last life or
try. `hint` (at most 3 a round) shaves 15 off the round's award, streaks raise it, `score`
reports standing, `quit` leaves, and `next`/`again` restart after a win
or loss. The explainer (and the quiz) pause while a round is live.
Declared Play/Guess/Hint/Next/Challenge/Quit buttons (via the app view
API) feed the default-controls deck, and every game view ends with a
verbatim `Buttons:` row (e.g. `Buttons: guess hint score quit + - up
down`) whose tokens are the exact commands, so the text box and Quake
terminal drive the same moves. A win or loss reports a grade (S/A/B/C/D
from the final score); `reset` is refused mid-round so a round cannot be
dodged, and invalid forms (`+ x`, `guess 0`, a bare `answer`) say so
without spending a try. Arcade state rides in the workspace JSON snapshot; legacy and
pre-arcade snapshots restore with the arcade idle.

## Challenge quiz

`challenge 1` starts a deterministic, seeded arcade quiz: 5 escalating
rounds, goal 300 points, 3 lives. Odd rounds ask what an expression means
in plain words; even rounds ask when it next runs after Fri 2026-12-11
10:00 UTC — both derived from the same explain/next-run logic as above,
with four options to choose from (`answer <1-4>`, `guess <1-4>`, or just
`1`–`4`). The view shows live Score / Goal / Streak / Level / Lives /
Danger and a verbatim `Buttons: hint next score quit help 1 2 3 4` row
whose tokens are the exact commands. A correct answer scores +100 and builds the streak; a wrong answer
or a `next` skip costs a life; `hint` costs 25 points. Reach 300 by the
end of round 5 to win; lose all 3 lives (or finish below the goal) and
the game is over — `challenge` restarts, `next` starts the next seed,
and the verdict carries a grade (S/A/B/C/D). The seed picks both the
starting expression and the stride through the question pool (seed 1
keeps its original walk), so different seeds ask different questions in
a different order. While a question is unanswered the explainer pauses
(`cron`/`timer`/`example`/`play`/`reset` are refused, so the answer
cannot be looked up or the round dodged); `quit` abandons the quiz, and
between rounds explaining works exactly as before. Quiz state rides
along in the workspace JSON snapshot; legacy snapshots and pre-quiz
JSON restore with the quiz inactive. Snapshot game fields that could
not have been reached by playing (impossible scores, levels, lives, or
both games at once) reset that game to idle instead of restoring a
forged win, and a live quiz answer is re-derived from seed and round.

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

`app.toml` declares `[app]` (`id = "cron-explain"`, `name = "Cron & systemd Timer Explainer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/cron-explain"`), and `[platforms]` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` with `core/App.roc:97` defining `wants = |_model| "{}"`, and `wasm_bundle = "web/cron-explain-web.wasm"`). All three build scripts (`program/build.sh`, `web/build.sh`, and `stdio/build.sh`) are standalone build scripts.

From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cron-explain/core/main.roc  # 51 expect checks in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cron-explain/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cron-explain/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cron-explain/stdio/build.sh
node pkgs/id/apps/cron-explain/test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants` protocol (`core/App.roc:96-97`)**: defines
  `wants = |_model| "{}"` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (no host subscriptions or capability requests), matching `purity = "pure"`
  and `permissions = []` in `app.toml`.

## Lane XF note

Fixed dead bracketed quiz buttons (now verbatim `Buttons:` rows in every
game state), the quiz answer leak through the explainer mid-question
(and `play`/`reset` dodges), silent invalid forms (bare `answer`
committing the arcade pick, `1 2` answering the quiz, `+ x`, `guess 0`
spending a try), unlimited arcade hint spam past the award floor (now
3 a round, pick capped at 999), a seed that only chose parity/rotation
(now start + stride, seed 1 unchanged), forgeable snapshot game state
(now range/coherence-checked, answer re-derived), and win/lose screens
with no grade (now S/A/B/C/D, with `next`/`again`/`challenge` restarts).
Legacy and pre-game snapshots restore as before; tool behaviour outside
a live round is unchanged. Expects cover a full arcade win, a full
arcade loss, the quiz win/loss, and the regressions above.

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T22:21:23Z` (`origin/main` `9844a8a7c7f3`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                              | Verified source / contract alignment                                                                                                                                                                                                    |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "cron-explain"`, `name = "Cron & systemd Timer Explainer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`                                                         | Matches `app_id = "cron-explain"` (`core/App.roc:84`) and directory `pkgs/id/apps/cron-explain/`.                                                                                                                                       |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                              | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:22`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/cron-explain.wasm`.   |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/cron-explain"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/cron-explain-web.wasm`.                                 |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/cron-explain-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `App.stdio_program` (`core/App.roc:29`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/cron-explain-stdio`. `core/App.roc` has 51 inline `expect` checks (`L1718-1977`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                    | `wants = \|_model\| "{}"` (`core/App.roc:96-97`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                               |
