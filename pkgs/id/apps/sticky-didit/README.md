# Sticky Did-It

Multi-platform Roc sticky notes + Did-It habit/expectation tracker (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Sticky note revision DAG preserving concurrent heads (no silent LWW overwrite).
- Recurring expectations with completion records, streaks, and viewer-scoped WriterSet trust oracle.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
- Quest rounds: round R needs R+1 trusted Did-Its + 1 sticky note within
  R+7 moves. The view shows the goal line, live score, a danger/warning
  line (moves left, untrusted Did-Its), a hint line, and the button row
  `[Done] [Hint] [Next] [Restart] [Status]`.

## Quest & Commands

Score: sticky note +5, new expectation +10, trusted Did-It +15
(untrusted/orphan +2 and no quest credit), new trusted writer +5,
hint -5, restart -10, win bonus +50 x round (paid once). Winning unlocks
`next` into the harder round R+1; spending the move budget loses the
round and `restart` retries it. Streaks count crossing an expectation's
target once, not every later Did-It.

Line commands: `note <id> <body>`, `expect <id> <target> <title>`,
`didit [exp_id] [author]` (bare `didit`/`done`/`[Done]` picks the first
due expectation), `trust <writer>`, `hint`, `next`, `restart`, `score`,
`goal`, `status`, `help`, `quit`. Aliases are canonicalised before the
command is recorded: `done`/`did`/`did-it` -> `didit`, `pin`/`sticky` ->
`note`, `habit` -> `expect`, `h`/`?` -> `hint`, `continue`/`n` -> `next`,
`retry`/`r` -> `restart`; button forms like `[Done]` and any casing work
too. Illegal input (unknown command/expectation, duplicate expectation,
missing arguments) replies `ERR: ...` with a corrective hint and changes
nothing. Snapshots stay `SD1` with additive quest fields; legacy
snapshots without them restore to round 1, score 0.

## Platforms and Build

Declared in `app.toml`:

- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `route = "/sticky-didit"`, `wasm_bundle = "web/sticky-didit-web.wasm"`
- **Purity & Permissions:** `purity = "impure"`, `permissions = ["document.put", "notes"]` (`core/App.roc` emits `wants = |_model| "{"v":1,"subscribe":["notes"],"requests":[]}"`, subscribing to `"notes"` with empty `requests`)

Build and check from `pkgs/id/apps/sticky-didit/`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
