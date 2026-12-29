# Clockwork Courier

Deliver the parcel K to the goal G on three short routing puzzles.
Walk east or west with `e`/`w`. `dash e` or `dash w` jumps a gap,
then recharges over `3` successful simulation turns (`capacity: 1`).
`pulse` opens `=` gates for two further turns and recharges independently
over `4` turns (`capacity: 1`). `wait` deliberately spends one turn.
Blocked moves and attempts with no charge do not spend a turn.

Choose causeway, sluice, or viaduct. Plans may take up to 200 turns
before restart is required. This is a standalone line-mode game with
nothing hosted, no wall-clock timing, and no online score. Use `help`, `look` (or blank line), `restart`, and `quit` (`BYE clockwork-courier`).
Build and verify it in Fleet with `bash build.sh` and
`python3 -B smoke.py ./clockwork-courier` (prints `ID_CLOCKWORK_COURIER_UNDO_OK`, `ID_CLOCKWORK_COURIER_NATIVE_OK`, `ID_CLOCKWORK_COURIER_CHECKPOINT_OK`, `ID_CLOCKWORK_COURIER_SCORES_OK`, and `ID_CLOCKWORK_COURIER_MOVES_OK`).

Use `undo` to reverse the last successful turn, even after delivery.
Rejected commands do not enter history. Restarting or switching routes
clears history. Undo reconstructs cooldowns and gates from at most 200
accepted turns, so no external clock or files are needed.

Type `checkpoint` to print a portable `CC1` token (`CC1|<route>|<moves>`,
using `-` when no turns are recorded). Paste it in a new run
as `load|CC1|<route>|<moves>`. Loading enforces a `1500`-byte UTF-8 cap,
replays at most `200` accepted turns,
rejects malformed or impossible commands, and leaves the existing run
unchanged on error. It is a local save format, not a score attestation.

Type `scores` to view the best completed turn count per route in
the current terminal session. Restart, route changes, and undo preserve
those records. Importing a checkpoint alone does not create a record.

Type moves to inspect which gameplay commands currently advance a turn.
The preview respects walls, gates and charges and does not change the game.
It shows no gameplay moves after delivery or at the turn limit.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py): each frame prints four lines — `COURIER <route> turns=<T>`,
the rendered route (`@` player, `S`, `.`, `~`, `=`, `K` cleared to `.` once
collected, `G`), `dash=<ready|remaining> pulse=<ready|remaining> gate=<W>
parcel=<yes|no>`, and the reply line. `scores` prints `SCORES causeway=<n|->
sluice=<n|-> viaduct=<n|->`, and `moves` prints `MOVES <comma-space list>` or
`MOVES none`. Startup prints `Collect K and deliver it to G. Type help.`, and
replies include `MOVED`, `PARCEL collected`, `DELIVERED`, `PULSE opened the
gates briefly.`, `WAIT`, `BLOCKED: no turn used.`, `Dash is recharging.`,
`Pulse is recharging.`, `Delivery complete. Choose a board or restart.`, `Turn
budget reached. Restart the board.`, `UNDONE`, `Nothing to undo.`, `CHECKPOINT
restored`, `Invalid checkpoint. Current run unchanged.`, and `Unknown command.
Type help.`.

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)). `init : U64 -> Model`
  ignores the host `U64` seed and always starts on `Causeway`.
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1): the
  3-callback `roc-stdio` platform ships no `app.toml` manifest and omits
  `layout`, `records`, `wants` (see
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)),
  `snapshot`, and `restore`.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
