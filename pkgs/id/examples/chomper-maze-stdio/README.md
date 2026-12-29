# Chomper Maze terminal game

Eat every pellet and avoid the ghost. Pick up a power pellet to turn the
tables briefly. This is a turn-based chase: the ghost moves once for
each legal move or wait. A wall bump consumes no turn.

Run the native binary and enter north/east/south/west (or n/e/s/w).
Use tutorial for a one-pellet practice board, chase for the default maze,
wait to spend a turn without moving, restart to reset the current board,
and quit to leave. P is your character, G the ghost, X a collision,
a dot a pellet, and o a power pellet. This standalone example is not a
browser app and has no account or leaderboard.

Use `save` to print a portable `CM1:<stage>:<turns>` token (`stage` is
`chase`, `tutorial`, or `power`; `-` encodes an empty history and `.`
encodes `wait`) and `load <token>` to restore the board by replaying
its accepted moves (`restore` enforces a `1036`-byte UTF-8 cap and a
`512`-turn limit). `undo` replays one fewer turn and works after a win
or loss. Blocked moves aren't recorded, and an invalid token leaves
the game in place. Practice stops at 512 accepted turns; `undo` or
`restart` to continue. Use `help` for the command summary or `look`
(or a blank line) to refresh.

The pinned native build and command transcript run through Fleet:
cd ../id/examples/chomper-maze-stdio && bash build.sh &&
python3 -B smoke.py ./chomper-maze inside pkgs/id-explorer/starter-tools.nix.

Type moves for an optional one-turn preview. It labels each direction and
wait as blocked, safe for this turn, immediately caught, or round-clearing.
It uses the same rules as playing the move, but does not move the ghost,
use a turn, or add anything to the checkpoint.

Type boards to see the practice progression. After tutorial, try power
to learn when to close in while powered, then chase for the full maze.
The power drill is its own board and checkpoint mode. Switching boards
starts that board fresh; use save beforehand to keep the prior round.

Type records to compare personal bests per board in the current process.
Only cleared rounds qualify; higher score wins, and ties favor fewer
accepted turns. Board switches, restart, undo and load do not erase these
records. Save a cleared replay as CM1 if you want to carry it between
processes, and use record <CM1 token> to check and import that score
without changing your current round. These are local practice records,
not published scores or proof of live play.

Use `audit <CM1 token>` to replay and inspect a separate saved run without
loading it or updating personal records. Append a turn index (0 = starting
board) to inspect an intermediate score, remaining pellets, power and
positions. The entire token must be a valid replay even when inspecting
an early turn. This is local replay inspection, not a public score proof.

The terminal can replay held input from key, pad, and touch. Use
press or release with a source and n/e/s/w, then step to take one turn.
Opposites cancel and diagonals wait for one direction without spending
a turn. Use cancel SOURCE or blur to release holds. Restart, undo and
load clear transient input. CM1 continues to record only actual moves.
This is line-mode input for a standalone game, not device capture.

Use `contact <id> <n|e|s|w>` and `lift <id>` for per-finger scripts,
where `<id>` is a canonical unsigned 32-bit decimal (`0`–`4294967295`,
1–10 ASCII digits with no leading zeros). `press`, `release`, and
`contact` accept short `n|e|s|w` directions (unlike top-level moves,
which accept both short and full words). Drag with the same ID to
update that finger; lifting a finger leaves others held. Raw touch
`press`/`release` switches out of per-finger mode and clears the
previous touch holds. Keyboard and pad remain independent.

Implemented in [`main.roc`](main.roc): frames start with
`CHOMPER MAZE <stage> <playing|won|lost> score=<S> power=<P> pellets=<R>`,
`moves` prints `MOVES n=... e=... s=... w=... wait=...` using the status tokens
`blocked`, `safe`, `caught`, `clears`, or `unavailable`, `records` prints
`BEST points/turns tutorial=... power=... chase=...`, and `audit` prints
`AUDIT <stage> turn=<t>/<total> <status> score=... power=... pellets=... player=... ghost=...`.
Startup prints `Eat the pellets; avoid the ghost. Type help.`, `quit` prints
`BYE chomper-maze`, `boards` prints `BOARDS tutorial: ...`, moves emit `TURN`,
`CLEARED`, `CAUGHT`, `BLOCKED: no turn used`, `Round finished. Type restart or
pick a board.`, or `Practice turn limit reached. Undo or restart.`, and `undo`
emits `UNDONE` or `No turn to undo.`. Checkpoint and input commands emit
`LOADED CM1`, `RECORDED CM1 CLEAR`, `Not a cleared round.`, `PRESSED`,
`RELEASED`, `CLEARED source`, `CLEARED held input`, `CONTACT HELD`, `CONTACT
RELEASED`, `No tracked contacts.`, `Diagonal held: choose one direction.`,
`No direction held.`, `Unknown command. Type help.`, or `ERROR ...` (`ERROR
invalid CM1 checkpoint`, `ERROR too many contacts`, `ERROR invalid contact ID
or direction`, `ERROR invalid contact ID`, `ERROR unknown input source or
direction`, `ERROR unknown input source`, `ERROR expected a replay turn from 0
to 512`, `ERROR turn exceeds checkpoint length`).

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)). `init : U64 -> Model`
  ignores the host `U64` seed and always starts on `Stage.Chase`.
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)
  (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md)
  (Web Wasm ABI v1): the 3-callback `roc-stdio` platform omits `layout`,
  `records`, `wants` (see
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  `snapshot`, and `restore`.
- Standalone example with no `app.toml` manifest.
- [`smoke.py`](smoke.py) verifies all eight native transcript markers in order:
  `ID_CHOMPER_MAZE_NATIVE_OK`, `ID_CHOMPER_MAZE_CHECKPOINT_OK`,
  `ID_CHOMPER_MAZE_MOVE_PREVIEW_OK`, `ID_CHOMPER_MAZE_POWER_DRILL_OK`,
  `ID_CHOMPER_MAZE_RECORDS_OK`, `ID_CHOMPER_MAZE_AUDIT_OK`,
  `ID_CHOMPER_MAZE_HELD_INPUT_OK`, and `ID_CHOMPER_MAZE_TOUCH_CONTACTS_OK`.

## Scheduled CI coverage

Tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
under the `id` workspace CI workflow
([`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)).
