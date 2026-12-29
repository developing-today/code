# Bastion Turn: Terminal rescue puzzles

Guide the rover through three 4-by-4 flood rescue maps. Seal both valves,
then reach the exit before the deadline. The grid shows next turn's
flooding as `~`; wait on a safe tile for a route to reopen. Moving through
a wall, outside the board, or into a flooded tile is refused without
spending a turn. A move that reaches the exit with both valves closed
wins, including on the last turn.

- `n`, `e`, `s`, `w`: move.
- `seal`: close the valve under the rover.
- `wait`: pass one turn safely.
- `canal`, `relay`, `tidegate`: choose a map. `restart` resets the current map.
- `help`, `look`, `quit`: inspect the controls, refresh, or leave.

Use the pinned ID Explorer starter toolchain on a Fleet runner:
`bash build.sh` then `python3 -B smoke.py ./bastion-turn`.
This terminal example has no hosted catalog, online scores, or save files.

Type `checkpoint` to copy a local `BT1` practice token (`BT1|<mission>|<orders>`,
using `-` when no orders have been recorded). In a fresh session,
paste `load|` followed by the token, for example
`load|BT1|canal|s,seal`. `restore` enforces a 96-byte UTF-8 limit on the
`load|...` command and rejects histories longer than the mission's turn
limit. The rescue is reconstructed from accepted orders, including its tide
timing. Invalid checkpoints leave the current mission unchanged. These
tokens are not public scores or evidence of who played.

Mission turn limits in [`Bastion.roc`](../../packages/id-bastion-turn/Bastion.roc)
are `canal` (14 turns), `relay` (13 turns), and `tidegate` (12 turns).
Tidegate has paired flood cells; after sealing the second valve, use the
forecast to find an open route to the opposite exit.

Type `orders` to see safe choices for the next turn, including whether
you can wait or seal a valve. It changes neither the board nor the
clock. It doesn't choose a route or reveal a hidden objective.

In terminal practice, `undo` reverts the latest accepted order, including
sealing a valve, evacuation, or the last turn before timeout. Refusals do
not enter history. You can undo after loading a checkpoint; the next
checkpoint reflects the shortened history. Undo does not submit a score.

Ask for `hint` in practice to see only the first order in one shortest
remaining rescue plan. It does not advance the flood or change a checkpoint.
If no route fits before the deadline, use `undo` or `restart` to try again.
`orders` still lists all immediately legal choices without solving the map.

## Frame format and replies

Each frame rendered by [`main.roc`](main.roc) prints
`BASTION TURN <mission> turn=<t>/<limit> sealed=<0..2>/2`, the 4×4 board
(`R` rescue rover, `E` exit, `V` open valve, `~` next flood, `#` wall,
`.` open floor), the legend line, and a status reply:

- Refusals: `REFUSED edge of map`, `REFUSED wall`, `REFUSED flooded next turn`, `REFUSED no open valve here`, or `Mission ended. Restart or choose another map.`
- Progress and completion: `MOVED`, `WAITED`, `SEALED valve`, `EVACUATED both valves sealed`, or `OUT OF TIME`
- Inspection, history, and errors: `ORDERS none` / `ORDERS <csv>`, `HINT try <order>` / `HINT already evacuated` / `HINT no route within remaining turns` / `HINT unavailable`, `CHECKPOINT restored`, `UNDONE`, `Nothing to undo.`, `Invalid checkpoint. Current rescue unchanged.`, `Undo unavailable. Current rescue unchanged.`, `Unknown order. Type help.`, and `BYE bastion-turn`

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

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` examples are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).
