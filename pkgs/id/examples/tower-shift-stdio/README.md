Tower Shift
===========

A standalone terminal Tower of Hanoi puzzle bound to
[`../roc-stdio/platform.roc`](../roc-stdio/platform.roc). It starts with three
disks (`3`). Choose three, four or five disks with `3`, `4` or `5`. Move the
top disk with `ab`, `ac`, `ba`, `bc`, `ca` or `cb`. The first number on each
peg is its top (`-` marks an empty peg). No larger disk may cover a smaller
one; move the whole stack to C. Rejected moves do not consume turns. Try to
match the displayed target of 7, 15 or 31 moves; runs cap at 256 accepted
turns (`Turn limit reached. Restart to try again.`).

### Commands and frame output

Each input line is trimmed and produces a five-line frame: a header
(`TOWER SHIFT disks=<n> turns=<t> target=<target>`), three peg lines (`A:`,
`B:`, `C:`), and a status/reply line.

- `ab`, `ac`, `ba`, `bc`, `ca`, `cb` — move the top disk between pegs
  (`MOVED`, `SOLVED <stars> score=<score> turns=<t>/<target>. <next>` where
  `<stars>` is `***` at optimal target, `**` within `target + target / 2`, or
  `*` above that and `score = max(100, disks * 300 - over * 10)`, or an error
  reply).
- `3`, `4`, `5` — start a fresh puzzle with that disk count and clear undo
  history.
- `restart` — restart the current disk count at turn 0 and clear undo history.
- `moves` — list legal moves (`MOVES ab, ac` or `MOVES none`) without taking a
  turn.
- `hint` — suggest one legal move toward putting the stack on C (`HINT <move>`,
  `HINT none: stack is already on C`, or `HINT none: turn limit reached`)
  without moving anything. Suggestions still work after a detour, though they
  may not be the shortest path from a nonstandard position.
- `undo` — rewind the most recent accepted turn (`UNDONE`, or
  `Nothing to undo.`), including after loading a checkpoint or solving the
  puzzle. Refused moves are not recorded, and restarting or choosing a
  different disk count clears the undo history.
- `checkpoint` — print a portable `TS1|size|moves` token.
- `load|<token>` (or bare `load`) — validate and restore a checkpoint token
  (`CHECKPOINT restored`, or `Invalid checkpoint. Current run unchanged.`).
- `look` (or a blank line) — re-render the current frame unchanged.
- `help` — print the inline command summary.
- `quit` — print `BYE tower-shift` and end the session.

### Portable practice checkpoints

Type `checkpoint` to print a `TS1|size|moves` token. Copy it and paste
`load|` followed by the token into a fresh or existing terminal session.
For example, `load|TS1|4|ab,ac` restores a four-disk attempt after two
legal moves. A dash (`-`) represents an empty move history. Restores enforce a
256-move transcript limit and a 778-byte UTF-8 line limit on `load|...`.
Illegal, over-limit, or malformed transcripts leave the current game
untouched. These are local practice snapshots, not verified scores.

### Build and smoke check

Build and run on the development shell:

```sh
bash build.sh
./tower-shift
python3 -B smoke.py ./tower-shift
```

`build.sh` builds `../roc-stdio/targets/x64musl/libhost.a` automatically when
missing and compiles `main.roc` with `--target=x64musl --output=tower-shift`.
`smoke.py` verifies all five native suites: full 3/4/5-disk play
(`ID_TOWER_SHIFT_NATIVE_OK`), `moves` (`ID_TOWER_SHIFT_MOVES_OK`),
`checkpoint`/`load` (`ID_TOWER_SHIFT_CHECKPOINT_OK`), `undo`
(`ID_TOWER_SHIFT_UNDO_OK`), and `hint` (`ID_TOWER_SHIFT_HINT_OK`).

### Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Pure guest (`program = { init, update, view }`) ignoring the host `U64`
  seed/mode code and emitting plain-text frames from `view`.
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1);
  ships no `app.toml` manifest and omits guest capability `wants` negotiation
  (`plaza_wants` / `web_wants`; see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

### Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
