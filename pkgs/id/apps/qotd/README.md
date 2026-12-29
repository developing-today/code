# Quote of the Day (QOTD)

Multi-platform Roc deterministic daily quote app (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Curated built-in corpus of 10 classic programming and systems engineering quotes (`{ author, text }`).
- Deterministic daily quote selection by `YYYY-MM-DD` date string or numeric day seed (identical date always selects the identical quote).
- Empty-corpus fallback: clearing the corpus cleanly falls back to a curated quote with `fallback: true` and non-empty text.
- Banner formatting and Unicode-aware truncation: `banner` is guaranteed `<= 120` characters; quotes exceeding 120 characters truncate to 119 chars + trailing ellipsis `…` (`U+2026`).
- Pure app (`purity = "pure"`, `permissions = []`), Semantic JSON v1 views (`Ui.render_json`), structured JSON records (`RocJson.encode`), total `snapshot`/`restore`, and escape-free `roc-stdio` interface.

## Commands

- `date <YYYY-MM-DD>`
- `submit <author> | <text>`
- `add <text>`
- `next`
- `prev`
- `quiz` / `play`, `hint`, `help`, `reset` (alias of `reset_corpus`)
- `challenge [seed]`, `answer <1-4|author>` (alias `guess` while a challenge is live), `hint`, `next` (skip), `restart`, `quit` (leaves a live game)
- A verbatim state-aware `Buttons:` row in view/layout/stdio (with matching state-aware `Ui` actions) lists exactly the commands legal in the current state — idle: `Buttons: challenge play next prev help reset`; live challenge: `Buttons: 1 2 3 4 hint next restart quit help`; live quiz likewise with `skip`. Every token works exactly as typed. Junk input (unknown command, stray arguments, non-choice answer) is a loud `ERROR` with zero state change and the live prompt repeated. `date`, `submit`, `add`, `prev`, `clear_corpus`, `reset_corpus`/`reset` and `oversize` are locked during a game so they cannot leak authors; duplicate quote texts are rejected and the corpus caps at 50.
- `clear_corpus`
- `reset_corpus`
- `oversize`
- `quit`
- **ID / Version**: `qotd` (`0.1.0`) — _Quote of the Day_

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/qotd` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/qotd-web.wasm"`.
nix develop ./pkgs/id --command roc test pkgs/id/apps/qotd/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/qotd/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/qotd/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/qotd/stdio/build.sh

## Manifest contract (`app.toml`)

- **ID / Version / Genres**: `id = "qotd"`, `name = "Quote of the Day"`, `version = "0.1.0"`, `primary_genre = "social"`, `genres = ["social", "collaboration"]`
- **Program entrypoint**: `kind = "roc-world"`, `source = "program/"`
- **Web interface**: `mode = "adapter"`, `route = "/qotd"`, `wasm_bundle = "web/qotd-web.wasm"`
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & mode**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions**: `purity = "pure"`, `permissions = []` (`core/App.roc` `wants` returns `"{}"`)

## Build and test

From `pkgs/id/apps/qotd` inside `nix develop ./pkgs/id`:

```sh
roc test core/main.roc  # 24 inline expect tests in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Who-said-it quiz (game)

`play` starts a 10-round quiz: a quote is shown without its author and
four author choices are offered as verbatim `1`-`4` buttons (guess by
number or by author name; ambiguous surnames are rejected, duplicate
authors never appear as separate choices); `quiz` is an alias for
`play`. Correct pays 100 + streak bonus (a `STREAK xN on fire!` callout
appears at streak 3+; a perfect run scores 2125), `hint` (-25) reveals
the author's initials, `skip` passes for 25 debt, and a `DANGER` line
warns near the end when the score is below winning pace. Score 600+
wins (`QUIZ WON`/`QUIZ LOST`, S/A/B/C grade, loss is always F, unpaid
debt caps the grade below A); `play` again rematches with an
attempt-salted sequence so revealed answers cannot be replayed.
Authors are masked in the corpus list, banner, stdio and records while
a quiz is live so the answer cannot leak. Quiz state is in
records/snapshot (legacy snapshots restore with the quiz off).

## Arcade challenge (game)

`challenge [seed]` (default seed 42, deterministic) starts a 6-round
escalating who-said-it arcade run alongside the quiz — `play` remains the
quiz alias, while `guess`, `hint`, `next`, and bare `1`-`4` route to the
challenge only while one is live. Each round shows a quote with four
author choices; `answer <1-4>` or `answer <author name/surname>` answers.
Base points escalate 100/125/150/175/200/225 plus a 10-per-streak bonus
(a perfect run scores exactly 1125); 3 lives, a wrong answer names who
you picked and who it was and costs a life, with a `DANGER` warning at
1 life or on a final round below goal. `hint` escalates within and
across rounds (round 1: -25/-50/-75, +5 per later round; initials, then
surname/word count, then eliminating a wrong choice; max 3 per round).
Unpaid hint cost is not free: it becomes debt (capped at 600) that
future points repay before reaching the score, caps the grade below A,
and survives quit/restart/reset/restore. `next` skips a round (streak
lost, 25 debt, no life), abandoning a live game (`quit`, `restart`, or
switching games) adds 50 debt, and every replay is attempt-salted
(attempt 0 keeps the legacy seed exactly) so revealed answers cannot be
replayed for a perfect score. Reaching the tier goal with lives left is
a `WIN` (S/A/B/C grade) and raises the tier (goal 600 at tier 1, +50
per tier up to 850); running out of lives or finishing under goal is
`GAME OVER` (grade F) and eases the tier (down to goal 550). The live
round/SCORE/GOAL/lives/streak/debt/tier are always in view, and authors
are masked in the corpus list, banner, stdio, and records while a
challenge is live. Challenge state is additive in records/snapshot
(`ch_*` fields; `debt`/`tier`/`attempt`/`quiz_attempt` are written only
when non-default, so a clean legacy snapshot round-trips
byte-identical); legacy snapshots restore with the challenge idle (seed
42, tier 1, no debt). Forged snapshots are bounds-checked: scores,
lives, streaks, debt, tier and attempts clamp to reachable maxima and
an impossible live round restores idle.

Expect tests: 24 blocks in `core/App.roc` (20 pre-existing, updated
where behaviour intentionally changed, plus 4 second-pass blocks: hint
debt at score 0 surviving quit/reset/restore, oracle lock + junk
zero-state, forged-snapshot bounds, tier escalation/ease played to
completion with grade caps).
