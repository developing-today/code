# Pinball Table

One pinball table in fixed-point physics (#26006): two flippers, three
bumpers, three rollover lanes, a ramp and a lock hole that starts multiball.
Three balls make a game: reach the table goal before they run out to win,
or drain the last one and lose.

## The table

| Glyph       | Meaning                                         |
| ----------- | ----------------------------------------------- |
| `#`         | walls, guides and the plunger lane on the right |
| `^` / `*`   | a rollover lane, unlit or lit                   |
| `O`         | a bumper                                        |
| `R`         | the ramp mouth                                  |
| `U`         | the lock hole                                   |
| `\` `-` `/` | the flippers, at rest, level or raised          |
| `o`         | a ball                                          |

The table is 2000 by 3200 units, shown in cells of 100. Physics runs in
sixteenths of a unit, so every position and speed is an integer, and the same
seed and inputs always replay the same game. The seed only sets the small
sideways spin each ball leaves the plunger with (wider on higher tables);
it is not shown in the view.

## Goal, danger and grades

The goal is 2500 on table 1, then 3500, 5000, 7000, … — each table's step
up costs 500 more than the last. An extra ball is awarded once, at three
fifths of the goal (1500 on table 1). From table 3 the table also tilts on
the second nudge instead of the third, and launch spin widens a step a
table. The status line always shows `GOAL score/target` and calls out the
danger that matters most: a tilt or one nudge from it, a low falling ball,
or the last ball.

A win grades **S** (3+ balls left), **A** (2) or **B** (0–1); a loss grades
**C** (90% of the goal), **D** (60%) or **F**. After either ending,
`rematch` replays the same table and seed, and `next` moves to the next,
harder table. `restart` also keeps the current table and seed; only
`new <seed>` goes back to table 1.

## Physics

A tick is four substeps. In each, a held flipper rises a fifth of its swing
(a released one falls), and then every ball in play, in order:

1. gains 3 of downward speed and moves; speeds are capped at 608 per axis;
2. bounces off the walls, the left flipper, the right flipper and the bumpers,
   keeping half its speed into the surface. Contact is a circle (the ball,
   radius 640) against the nearest point of a segment; the normal comes from
   an integer square root. A flipper that rose this substep with the ball on
   top adds 120 to 420 of speed, more toward its tip. A bumper adds 200;
3. lights the rollover lane it is over;
4. takes the ramp if it is moving up faster than 160 through the ramp mouth,
   coming out at the top left;
5. falls into the lock hole, or drains past the flippers.

Balls pass through each other. A plunge too weak to leave the plunger lane
(power 6–9 reaches the table) rolls back and is served again free; once a
ball has entered the table, draining costs a ball wherever it goes.

## Scoring

Bumpers score 100, a lane 50, all three lanes 1000 (and the multiplier goes
up by one, to at most 5), the ramp 500, each times the multiplier. Lit lanes
and locks persist between balls; the multiplier resets when the last ball in
play drains. The first ball to lock is held and the next ball is served
free; the second lock sends both locked balls back out at once. If one
multiball drains, the rest play on — and if the table was tilted, the
flippers come back, one nudge from tilting again.

## Commands

Every rejection answers with a notice and spends no tick. The last view line
is a state-aware button row whose labels are the verbatim commands they
send, so the button deck, the text box and the terminal all drive the same
game, and the core loop is playable button-only:

- serve: `Buttons: [launch 6] [launch 9] [help] [restart]`
- play: `Buttons: [left] [right] [both] [wait] [nudge]`
- won/over: `Buttons: [rematch] [next] [help]`

Typed commands:

- `launch <1-9>` (or just `launch`/`plunge`/`shoot`/`fire` for 9): plunge
  the waiting ball.
- `l`/`a`/`left`, `r`/`d`/`right`, `b`/`both`, `flip left|right|both`: hold
  flippers for one tick. `.`/`wait`/`hold`/`pass`: a tick with none held.
  Flippers, wait and nudge need a ball in play; before the launch they
  answer instead of spending a tick.
- `nudge`/`n`/`shake` shoves every ball right, `nudge left`/`nl` shoves
  left. The last allowed nudge (third, or second from table 3) tilts the
  table and kills the flippers until a ball drains.
- `help`/`status`/`goal`/`score`/`grade`: the goal/danger line, free.
- `restart`/`rematch` (same table and seed), `next` (after a win or loss),
  `new <seed>` (table 1, seed under 1000000).

While a ball waits, a click on the table launches it at full power. In play,
a click on the left half of the table holds the left flipper and on the
right half the right one; a secondary click holds both. The Buttons row is
also clickable exactly where each label is drawn. The host clock ticks
every 50 ms while a ball is in play.

## Records and snapshots

`records` reports every ball (`[id, x, y, vx, vy]` in sixteenths), the
flippers' positions (0 at rest to 4 raised), lanes, multiplier, locks,
nudges, balls left, score, table, target, grade, phase and the table row by
row, with an `app_result` score, outcome and grade. A snapshot holds the
seed, table and actions so far, plus additive `phase`, `balls_left`,
`grade` and `rules` fields; restoring replays the actions and checks every
field the snapshot carries, so an edited or unreachable state (a forged
score, phase or grade, an action that could not be taken then, an action
after the winning tick) restores a fresh game. Legacy snapshots — no table
key (table 1), or none of the additive fields — still restore under the
rules they were saved with (goal +1000 a table, three nudges, narrow spin,
a weak plunge drains); `restart`/`rematch`/`next` then start a
current-rules table.

## Platforms & Manifest

Declared in `app.toml` (`id = "pinball-table"`, `name = "Pinball Table"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/pinball-table`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle**: `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/pinball-table-web.wasm"`
- **Purity & permissions**: `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` exports the 8-field `program` record `{ init, update, view, layout, records, wants, snapshot, restore }` and emits `{"v":1,"subscribe":["time.tick:50"],"requests":[]}` while `m.phase == "play"` and `{}` otherwise)
- **Living specifications**: conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) (16 `plaza_*` exports + linear `memory`), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) (14 `web_*` exports + linear `memory`), [`roc-stdio` host](../../examples/roc-stdio/README.md), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), and [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol) (`game/Game.roc:810-811` `time.tick:50` subscription matching `purity = "impure"` and `permissions = ["time.tick"]`)
- **Build scripts & tests**: `program/build.sh`, `web/build.sh`, `stdio/build.sh`, and 34 inline `expect` checks in `game/Game.roc`

## Tests

`roc test game/main.roc` checks the arithmetic, the table, a launch, the
ramp, a lane bonus, a bumper, the flippers, multiball, whole bot games won
and lost button-only, the weak-plunge return, tilt and grades, escalation,
snapshots (current, forged and legacy) and input. `test-web.mjs` runs the
web build against an independent fixed-point model, renderer and bot.

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`d938d447943d`) on `2026-12-30T17:56:04Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "pinball-table"`, `name = "Pinball Table"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/pinball-table"`, `wasm_bundle = "web/pinball-table-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`.
  - [`game/Game.roc`](game/Game.roc) exports `program` (`game/Game.roc:71-81`) and `stdio_program` (`game/Game.roc:82-87`), subscribes to `time.tick:50` via `wants` while `m.phase == "play"` and `{}` otherwise (`game/Game.roc:810-811`), and contains `34` inline `expect` assertions (`game/Game.roc:997-1320`; stale duplicate `27` bullet removed).

### Records JSON Schema & Checkpoint Anchors

Verified against `records : Model -> Str` (`game/Game.roc:824-857`), `snapshot : Model -> Str` (`game/Game.roc:922-923`), and `restore : Str -> Model` (`game/Game.roc:925-926`) in [`game/Game.roc`](game/Game.roc):

| JSON path                | Type          | Description / Source                                                                           |
| ------------------------ | ------------- | ---------------------------------------------------------------------------------------------- |
| `app_id`                 | `string`      | Constant `"pinball-table"` (`game/Game.roc:827`).                                              |
| `seed`                   | `number`      | Active table seed (`m.seed`).                                                                  |
| `tick`                   | `number`      | Elapsed physics ticks (`m.tick`).                                                              |
| `phase`                  | `string`      | Current phase (`"serve"`, `"play"`, `"won"`, or `"over"`).                                     |
| `score`                  | `number`      | Current table score (`m.score`).                                                               |
| `table`                  | `number`      | Escalation table number (`1+`, `m.table`).                                                     |
| `target`                 | `number`      | Target score to win this table (`m.target`).                                                   |
| `notice`                 | `string`      | Active status/rejection notice (`m.notice`).                                                   |
| `balls_left`             | `number`      | Remaining balls (`m.balls_left`).                                                              |
| `mult`                   | `number`      | Active score multiplier (`1..5`, `m.mult`).                                                    |
| `locks`                  | `number`      | Balls locked for multiball (`m.locks`).                                                        |
| `nudges`                 | `number`      | Nudges used on the current ball (`m.nudges`).                                                  |
| `grade`                  | `string`      | Current grade (`S`–`F`, `grade_of(m)`).                                                        |
| `flippers`               | `number[2]`   | `[m.left, m.right]` flipper positions (`0` rest to `4` raised).                                |
| `lanes`                  | `boolean[]`   | Rollover lane lit states (`m.lanes`).                                                          |
| `balls`                  | `number[][5]` | Active balls as `[id, x, y, vx, vy]` in sixteenths (`m.balls`).                                |
| `rows`                   | `string[]`    | Rendered ASCII table rows (`table_rows(m)`).                                                   |
| `app_result.app_id`      | `string`      | Constant `"pinball-table"` (`game/Game.roc:847`).                                              |
| `app_result.result_kind` | `string`      | Constant `"score"` (`game/Game.roc:848`).                                                      |
| `app_result.players`     | `string[]`    | Constant `["player"]` (`game/Game.roc:849`).                                                   |
| `app_result.score`       | `number`      | Mirrors `m.score`.                                                                             |
| `app_result.outcome`     | `string`      | Match outcome (`outcome(m)`).                                                                  |
| `app_result.grade`       | `string`      | Mirrors `grade_of(m)`.                                                                         |
| `app_result.summary`     | `string`      | `"score <score>/<target> on table <table>, <balls_left> balls left, grade <grade> (<phase>)"`. |

- **Checkpoints (`HistorySave` JSON)**: `snapshot` (`game/Game.roc:922-923`) wraps `snapshot_body(model)` with `HistorySave.with_note(..., "notice", model.notice)`; `restore` (`game/Game.roc:925-926`) delegates to `HistorySave.keep_note(...)` and replays actions via `replay_table` (`L934+`).
