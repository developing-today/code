# Sticky Did-It

Multi-platform Roc sticky notes + Did-It habit/expectation tracker (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Sticky note revision DAG preserving concurrent heads (no silent LWW overwrite).
- Recurring expectations with completion records, streaks, and viewer-scoped WriterSet trust oracle.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
- Quest rounds: the seed picks the challenge shape (classic: round R
  needs R+1 trusted Did-Its + 1 sticky note; sticky-heavy: + 2 notes;
  Did-It-heavy: R+2 Did-Its + 1 note) within a move budget whose slack
  tightens as rounds escalate. The view shows the `GOAL` line, live
  score with an S-F run grade (from wins/losses/hints/debt), a
  danger/warning line (moves left, untrusted Did-Its), a hint line, and
  a state-aware declared button row (e.g. `Buttons: [Expect] [Hint]
  [Restart] [Status]` before setup, `[Done] [Note] ...` while playing,
  `[Next] [Status]` after a win, `[Restart] [Status]` after a loss) —
  every label is an exact command the parser accepts, and the buttons
  alone can play a round to a win.

## Quest & Commands

Score is capped so it cannot be farmed: needed sticky notes +5 each,
trusted Did-Its +15 each up to the round's need, first expectation
ever +10 (banked); extra notes/Did-Its/expectations, untrusted/orphan
Did-Its, and trusting a writer earn 0 but still spend a move, and no
points or moves are earned after a round is won or lost (tool records
still land). The move that wins or loses announces `QUEST_WON` /
`QUEST_LOST` with the grade. Hint -5, max 3 per round, refused with a
`DANGER:` notice when the score cannot cover it, at the cap, or after
the round ends. Restart preserves setup (expectations, notes, trusted
writers) and forfeits the round's earned points plus 10 — a voluntary
restart that cannot cover that is refused, a lost round can always
restart but any shortfall becomes debt repaid from future earnings
(so hints/misses are never refunded by retrying), and a won round
cannot be replayed (`next` into the harder round R+1 instead). Win
bonus +50 x round, paid once. Spending the move budget loses the
round. Streaks count crossing an expectation's target once, not
every later Did-It.

Line commands: `note <id> <body>` (bare `note`/`[Note]` pins the quest
sticky), `expect <id> <target> <title>` (bare `expect`/`[Expect]`
creates the seed's focus expectation once), `didit [exp_id] [author]`
(bare `didit`/`done`/`[Done]` picks the first due expectation),
`trust <writer>`, `hint`, `next`, `restart`, `score`, `goal`,
`status`, `help`, `quit`. Aliases are canonicalised before the
command is recorded: `done`/`did`/`did-it` -> `didit`, `pin`/`sticky` ->
`note`, `habit` -> `expect`, `h`/`?` -> `hint`, `continue`/`n` -> `next`,
`retry`/`r` -> `restart`; button forms like `[Done]` and any casing work
too. Illegal input (unknown command/expectation, duplicate expectation,
missing arguments, extra words on fixed-arity commands, a non-numeric /
zero / over-100 expectation target, commands after `quit`) replies
`ERR: ...` with a corrective hint and changes nothing. Snapshots stay
`SD1` with additive quest fields (`rpoints`, `variant`, `debt`,
`wins`, `losses`, `rhints` included); legacy snapshots without them
restore to round 1, score 0, classic variant, and quest fields in any
snapshot are clamped to reachable values (wins bounded by round,
hints/debt capped) with the quest state and grade re-derived from
the counters, so an edited snapshot cannot forge a score or a win.

## Platforms and Build

Declared in `app.toml`:

- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Identity & Program:** `id = "sticky-didit"` (`name = "Sticky Did-It"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "utility"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`)
- **Web Interface:** `mode = "adapter"`, `route = "/sticky-didit"`, `wasm_bundle = "web/sticky-didit-web.wasm"`
- **Purity & Permissions:** `purity = "impure"`, `permissions = ["document.put", "notes"]` (`core/App.roc` emits `wants = |_model| "{"v":1,"subscribe":["notes"],"requests":[]}"`, subscribing to `"notes"` with empty `requests`)

Build and check from `pkgs/id/apps/sticky-didit/`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
