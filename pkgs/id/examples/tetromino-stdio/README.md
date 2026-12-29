# Native tetromino player

Build using ID's usual Roc environment with `bash build.sh`, then run
`./tetromino-stdio`. Enter `drop 0 spawn` to drop the current piece, or
`help` for all commands and facing names. The board advances one command at
a time on a 10-column by 20-row well (`#` locked cells, `o` landing preview,
`.` empty cells). `restart` repeats the original seed. Use `quit` to exit.

This standalone terminal example isn't in the Launchpad catalog. It does
not implement a clock or wall kicks (scoring is replay-derived via `score`,
`breakdown`, and `audit`). Run the native transcript with
`python3 -B smoke.py ./tetromino-stdio` after building.

## Commands and replies

Implemented in [`main.roc`](main.roc): `init : U64 -> Model` passes the host
`U64` seed directly to `Game.new(seed)` with initial reply
`Type help for drop commands.`. Blank lines leave the board unchanged.
Unknown commands print the `help` summary.

- `drop <column 0-9> <spawn|right|reverse|left>` — hard-drop the current
  piece (`LOCK row=<y> cleared=<n>`, or `ERROR invalid column`,
  `ERROR invalid drop syntax`, `ERROR invalid placement`,
  `ERROR game over; type restart`, or
  `ERROR checkpoint turn limit; type restart`).
- `preview <column 0-9> <spawn|right|reverse|left>` — render the landing
  outline (`o`) and prospective line clears (`PREVIEW row=<y> clears=<n>`)
  without consuming a piece, changing the locked board, or entering the
  checkpoint. Refused with `ERROR game over; type restart` on ended runs.
- `hide` — clear the landing preview outline (`HIDDEN`). A successful
  `drop`, `undo`, `restart`, `challenge`, or `load` also clears it.
- `next` — show the next three pieces (`NEXT <p1> <p2> <p3>`) without
  changing the board, preview, score, or checkpoint; ended runs reply
  `NEXT unavailable; game over`.
- `undo` — rewind the last accepted drop (`UNDID last drop.`,
  `No accepted drop to undo.` on the initial board, or
  `ERROR current replay cannot be rewound` if replay fails). Rewinds board,
  score, next pieces, and save token together, works after `load`, and can be
  repeated back to the initial board; there is no new save format or ranked
  undo.
- `score` — show the replay-derived total (`SCORE points=<p> lines=<l> turns=<t>`,
  or `ERROR current replay cannot be scored` if evaluation fails):
  2 points per hard-drop row plus 100, 300, 500, or 800 for clearing 1–4
  lines in a single turn. Checkpoints do not embed scores; replay recomputes
  them after `load`.
- `breakdown` — show points from hard drops and line clears, a clear
  histogram, and the best clearing streak (`BREAKDOWN points=... drop=... clear=... lines=... turns=... singles=... doubles=... triples=... quads=... streak=...`).
- `audit <checkpoint>` — verify and score another local `TET1` checkpoint
  (`AUDIT ...`, or `ERROR invalid checkpoint` / `ERROR checkpoint replay refused`)
  without loading it or touching the current game. This is a local
  explanation, not a submitted or published score.
- `seed` — print the current piece-sequence seed (`CHALLENGE <seed>`).
- `challenge <seed>` — start a fresh board from a canonical unsigned 64-bit
  decimal seed (`0`–`18446744073709551615`, no leading zeros or sign;
  replies `STARTED challenge <seed>` or
  `ERROR expected a canonical unsigned 64-bit seed`). Replaces the current
  local run without importing moves, points, or preview; `save` first to
  keep your current run.
- `save` / `load <checkpoint>` — emit (`SAVE <token>`) or replay-restore
  (`RESTORED`) a portable `TET1` checkpoint.
- `restart` / `help` / `quit` — reset to the current seed (`RESTARTED`),
  show command syntax, or exit (`BYE tetromino`).

## Portable `TET1` checkpoints

Checkpoints use the wire format `TET1:<seed>:<moves>`, where `<seed>` is a
canonical unsigned 64-bit decimal integer (at most 20 bytes) and `<moves>`
is `-` when no drops have been accepted or a comma-separated list of
`<column 0-9><facing>` pairs (`s` = `spawn`, `r` = `right`, `b` = `reverse`,
`l` = `left`). Each portable run is capped at 256 accepted turns and 794
UTF-8 bytes. Malformed tokens (`ERROR invalid checkpoint`) or illegal
replays (`ERROR checkpoint replay refused`) leave the current board
unchanged. The example does not write files.

Each rendered frame begins with `TETROMINO piece=<I|J|L|O|S|T|Z> <playing|game_over>`,
followed by the 20 board rows and the latest reply line.

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the 8-callback Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1):
  `roc-stdio` omits `layout`, `records`, `wants` (see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), `snapshot`,
  and `restore`.
