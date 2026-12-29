# Axiom Blocks terminal example

Build with `bash build.sh` in ID's Roc tooling environment and run
`./axiom-blocks`. The board is a 5-column by 4-row grid (cells `0`–`19`
in row-major order) using word tokens `AVATAR`, `CRATE`, `GATE`, `WALL`,
`IS`, `YOU`, `PUSH`, `SOLID`, `GOAL`, and `.` (blank). Shift word tiles
with `word <from> <to>` on the displayed indices. Move the controlled
object with `n`/`e`/`s`/`w` and push the crate to reach the gate after
making it a goal.

Run the transcript with `python3 -B smoke.py ./axiom-blocks` after
building. This example is not registered in the Launchpad catalog and does
not deploy anything.

## Commands and progression

Each frame starts with `AXIOM BLOCKS level=<1|2|3> <playing|won> rules=<N>`,
followed by object positions (`<NOUN>@<cell>`), all 20 indexed word tiles,
and the reply line. Blank lines and `look` re-render the current state
without modifying the board or reply.

- `n`, `e`, `s`, `w` — move the first object with an active `YOU` rule
  (`MOVE accepted`, `ERROR movement refused`, or
  `ERROR movement refused; no active YOU rule`).
- `word <from> <to>` — shift a word tile between row-major cell indices
  `0`–`19` (`WORD shifted`, `ERROR word shift refused`, or
  `ERROR use word <from> <to>`).
- `preview <n|e|s|w>` / `preview word <from> <to>` — simulate an action
  without changing the board, undo history, or `AX1` checkpoint. Refused
  actions reply `PREVIEW: <error>`; accepted actions reply
  `PREVIEW: <reply> rules=<N>; <OBJ@cell ...>`; malformed `preview` syntax
  replies `ERROR use preview <n|e|s|w> or preview word <from> <to>.`.
- `undo` — reverse the last accepted word shift or object move (`UNDONE`,
  or `Nothing to undo.`), restoring rules, objects, and win state together.
  Refused commands are never added to history. Each level retains up to 64
  undo frames; `restart` or `next` clears that level's history.
- `next` — after solving puzzle 1, advance to puzzle 2 (which adds a solid
  wall rule that must be broken to leave the enclosure); after solving
  puzzle 2, advance to puzzle 3 (which requires transferring `YOU` to the
  crate). Calling `next` before solving replies
  `Finish this puzzle before advancing.`; calling `next` after solving
  puzzle 3 replies `You solved all available puzzles.`.
- `restart` — reset the current level (rather than returning to level 1).
- `save` / `load <checkpoint>` — print (`SAVE <token>`) or replay-restore
  (`RESTORED`) an `AX1` checkpoint.
- `look` / `help` / `quit` — re-render state, print command help, or exit
  (`BYE axiom-blocks`).

Reaching the active goal replies `WON: a controlled piece reached the active goal.`. Once a puzzle is won, further move and `word` commands reply
`Already won. Type restart.`, while `next` and `undo` remain available. Unrecognized commands reply `Unknown command. Type help.`.

## Portable `AX1` checkpoints

`save` prints an `AX1:<level 1|2|3>:<steps>` practice token, where
`<steps>` is `-` when empty or a comma-separated list of accepted turns
(`n`/`e`/`s`/`w` or `<from>.<to>` for word shifts). Paste it after `load`
to restore the puzzle level encoded in the token along with its word rules,
object positions, win state, and recent undo steps by replaying legal
turns. A local run records up to 256 accepted actions (further actions
reply `Checkpoint turn limit; undo or restart.`) and retains 64 undo steps.
Tokens longer than 1,600 UTF-8 bytes, exceeding 256 steps, containing moves
after a win, or failing canonical round-trip replay are rejected with
`ERROR invalid checkpoint`, leaving the existing session intact. Tokens can
open any of the three puzzles directly; they are not public score proofs.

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
  and `restore`. `init` ignores the host `U64` seed and starts on level 1.
