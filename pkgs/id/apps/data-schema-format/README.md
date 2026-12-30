# JSON, KDL & TOML Formatter

Format, minify and validate JSON, KDL and TOML documents, report the first
error with its line and column, and convert between the three syntaxes when
nothing would be lost. Minified `{"a":1}` formats to a three-line document, and
JSON `{"a":[1,2]}` converts to the TOML line `a = [1, 2]`.

Commands work the same on every host:

- `json {"a":1}`, `toml a = 1` or `kdl node 1` starts a document with that one
  line. The word alone (`toml`) only switches the syntax.
- `add <line>` appends a line, so longer documents can be entered line by line;
  `undo` removes the last line and `clear` empties the document.
- `format` writes the document in canonical form: JSON with two-space indents,
  TOML with plain keys first and one header per table, KDL with four-space
  indents.
- `minify` writes JSON or KDL on one line. TOML has no one-line form.
- `check` validates the document and counts its values (or KDL nodes) and depth.
- `to json`, `to toml` or `to kdl` converts the document and makes the result
  the new document.
- `example`, `reset` and `help`.
- `challenge` starts the arcade challenge (below); `quit` or `off` leaves it.
  Aliases fold to the same verbs (`play`/`start`, `exit`/`stop`, `continue`,
  `clue`, `guess <n>`, `score`/`status`, `fmt`, `validate`), and commands are
  case-insensitive, so declared button labels work typed verbatim.

## Arcade challenge

`challenge` starts five escalating rounds derived from the app's own logic:
counting JSON values with `check`, counting TOML lines from `format`,
counting KDL nodes, counting `minify` bytes, and counting the lines a
JSON-to-KDL conversion produces. Documents grow every round and again at
every level, and the session seed rotates which syntax each round asks
about and shifts every document size; each new run advances the seed, so a
memorised answer table does not replay after a reset, quit or loss.
Answer with `answer <n>` or a bare number. A correct answer
scores 100 points plus 25 per round past the first, 50 per level past the
first and a 10-point streak bonus per consecutive correct answer; winning
adds 50 points per remaining life and a grade from S to D. `hint` costs
30 points plus 10 per level past the first, once per round; it is never
a dead control in round 1 and never free — what the score cannot pay yet
is carried as hint debt against the next correct answer. A wrong answer
loses one of 3 lives (2 from level 10) and resets the streak; losing the
last life ends the run and reveals the answer. `status` re-shows the HUD
and question without touching the run.

DANGER: challenge mode pauses document commands and leaves the document
untouched; `quit` or `off` restores the exact pre-challenge view (quitting
mid-run abandons that run's score). After a win or loss, `next` banks the
run score and starts a harder level (up to 20, where `next` banks and
replays the top level); quitting, restarting a finished run with
`challenge`, or `reset` banks its score too and keeps the reached level —
dropping back to level 1 would make farming the easiest documents
optimal — and `reset` restarts the current level without dropping the
document, banked score, level, seed or pin. Commands are case-insensitive, including
button labels such as `Help`, `Reset` and `Example`. The view declares a
state-specific button row — `Buttons: [Challenge] [Example] [Format]
[Minify] [Check] [Help]` while idle, `Buttons: [Hint] [Reset] [Status]
[Quit] [Help]` while playing, `Buttons: [Next] [Challenge] [Reset]
[Status] [Quit] [Help]` after a run — and a HUD line with the goal, level,
round, score, banked score, lives, streak and any hint debt. Challenge
state (now including the additive `seed` and `debt` fields) is stored in
snapshots only once a run, banked score, preserved level or nonzero seed
exists, so untouched idle snapshots and records are byte-identical to
before and legacy snapshots — including older challenge snapshots without
`seed`/`debt` — restore as before. Malformed or unreachable challenge
state fails closed like other corrupt snapshots: score is capped at the
maximum earnable by that round and level, banked at a lifetime bound,
debt at one hint, and the stored view must be exactly the view those
fields regenerate, so a forged snapshot cannot inject a fake question,
answer or verdict (snapshots are unsigned, so a merely plausible score
within those bounds cannot be distinguished from an earned one).

## Errors

The first problem is reported as `Line L, column C: ...` and the document and
the previous result stay as they were. Columns count characters, not bytes.

## Supported syntax

- JSON follows RFC 8259, including `\u` escapes and surrogate pairs. Numbers keep
  their exact text, so nothing is rounded.
- TOML covers comments, bare, quoted and dotted keys, `[tables]`, `[[arrays of
tables]]`, basic and literal strings, plain decimal numbers, booleans,
  arrays (which may span lines) and inline tables. Multi-line strings, dates and
  times, and hexadecimal, octal, binary, `inf`, `nan` or `+` numbers are refused
  with an error.
- KDL covers node names, arguments, `key=value` properties, children blocks,
  `;` separators, `//` and `/* */` comments, line continuations, quoted strings
  with `\u{...}` escapes, plain decimal numbers and `true`, `false` and `null`
  (also KDL 2's `#true`, `#false` and `#null`). Raw strings, type annotations
  and slashdash comments are refused with an error.

## Conversion

The KDL mapping reads a node with one argument as that value, a node with two
or more arguments as a list, a node with only properties as an object, and a
node with children as an object, or as a list when every child is named `-`.
Conversions refuse anything they could not turn back the same way: TOML needs a
table at the top level and has no null, KDL has no form for an empty list, and
repeated KDL node names or nodes mixing arguments with properties or children
have no JSON or TOML form. Comments are not kept, and TOML output lists plain
keys before tables, so object keys can change order.

## State & Hosts

`pin` and `unpin` toggle `persistence_hint` between `auto_saved` and `pinned_permanent` (starting at `ephemeral` on an untouched workspace). Snapshots use `id.workspace/v1` JSON (with legacy `{"v":1,"syntax",...}` restore migration when `"schema"` is absent) parsed with the app's own bounded `json_document` validator (`<= 65,536` bytes, `max_depth = 64`), rejecting control characters (`< 0x20` except tab) and failing closed to an empty document on corrupt, wrong-schema, wrong-`app_id`, or oversized payloads. `records` emits `workspace_schema`, `persistence_hint`, `workspace_export`, `graph_proposal` (`Graph.plan_with_limits` 64 ops / 65,536 bytes), and a byte-exact `id.backup/v2` BLAKE3 manifest (`developing-today/id/node-backup-manifest/v2\0`). Supports all 8 platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`. The app makes no network requests.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/data-schema-format/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/data-schema-format/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/data-schema-format/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/data-schema-format/program/build.sh
node pkgs/id/apps/data-schema-format/test-web.mjs
```

`test-web.mjs` instantiates `web/data-schema-format-web.wasm` via
`../../examples/roc-web-wasm/web/runtime.mjs`, compares the browser build with
JavaScript's own `JSON.parse` and `JSON.stringify` on seeded random documents,
and verifies the worked examples, round-trip conversions, challenge smoke flow,
and snapshot restore.

Build outputs and adapter entrypoints:

- `program/build.sh` builds `program/data-schema-format.wasm` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `web/build.sh` builds `web/data-schema-format-web.wasm` with the same WASM pipeline and checks `wasm_size_budget data-schema-format data-schema-format-web.wasm`.
- `stdio/build.sh` builds `stdio/data-schema-format-stdio` (`--target=x64musl`).
- All three build scripts reject extra arguments (`exit 2`), and `test-web.mjs` throws on unexpected CLI arguments.
- `program/main.roc` and `web/main.roc` export `App.program`; `stdio/main.roc` exports `App.stdio_program`.

## Manifest metadata

Declared in `app.toml`:

- **App metadata:** `id = "data-schema-format"`, `name = "JSON, KDL & TOML Formatter"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`
- **Program & web interface:** `[program] kind = "roc-world"`, `source = "program/"`; `[interfaces.web] mode = "adapter"`, `route = "/data-schema-format"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/data-schema-format-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"` and 81 inline `expect` tests)
