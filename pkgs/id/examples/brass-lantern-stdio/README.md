# Brass Lantern native player

Build the example with `bash build.sh` in ID's Roc tooling environment,
then run `./brass-lantern`. Type `help` for navigation and inventory.
Use `save` to print the portable checkpoint and `restore <checkpoint>`
to resume. The player doesn't write save files. This examples directory
does not register the game on Launchpad or deploy it.

To check the full route and a restore against the native player, run
`python3 -B smoke.py ./brass-lantern` after the build (prints
`ID_BRASS_STDIO_OK`, `ID_BRASS_HARBOR_OK`, `ID_BRASS_WAYFINDING_OK`,
`ID_BRASS_UNDO_OK`, `ID_BRASS_JOURNAL_OK`, and
`ID_BRASS_FLOODGATE_NATIVE_OK`).

After the signal bell rings, `next` opens the harbor rescue. The shed log points
to the rescue channel; take the floating line and aim the tower beacon before
throwing the line from the pier. `restart` resets the current episode. `save` and
`restore` accept original `BL1`, harbor `BL2`, and floodgate `BL3` tokens.

Use `chapters` to see your current episode and when the next opens. `hint`
gives the next useful clue for your location and inventory, without changing
progress or save data. `?` is shorthand for the command list.

Use undo to step back up to 32 state-changing actions in the current
episode. Failed moves and read-only commands (such as hints) do not
consume history. Restarting, changing episodes or successfully restoring
a checkpoint starts a new undo history. The `BL1`, `BL2`, and `BL3` save formats
represent only the current puzzle state (not undo history).

Use `journal` to see `done`, `ready`, and `pending` objectives for the
current episode (`3` in Signal Bell, `3` in Harbor Rescue, `4` in
Floodgate Watch). It tracks your progress without revealing puzzle
solutions, adding an undo entry, or changing a `BL1`/`BL2`/`BL3` checkpoint.

Finish Harbor Rescue and type next to start chapter three, The
Floodgate Watch. Restore the pump and escort the keeper. Use journal
for four objectives, save/restore for portable BL3 progress, and undo
to step back within the chapter. Earlier saves still load.

## Host commands and checkpoint dispatch

Implemented in [`main.roc`](main.roc):

- Host commands: `save`, `restore <checkpoint>`, `undo`, `journal`, `chapters`, `next`, `restart`, `help` / `?`, and `quit` (`BYE brass-lantern`). Blank lines leave state unchanged; all other input forwards to the active episode.
- Checkpoint dispatch: `restore` routes `BL3:<payload>` to `FloodgateCheckpoint.restore`, `BL2:<payload>` to `Harbor.restore`, and other tokens to `Checkpoint.restore` (`BL1`), replying `RESTORED <look>` or `ERROR invalid checkpoint`.
- Host replies: `SAVE <token>` (or `ERROR invalid game state`), `UNDONE <look>` (or `No action to undo.` / `ERROR invalid undo history`), `CHAPTER <1|2|3>/3: ...`, and `JOURNAL <completed>/<total>: ...` (or `ERROR journal unavailable`).

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the 8-callback Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1):
  `roc-stdio` ships no `app.toml` manifest and omits `layout`, `records`,
  `wants` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)),
  `snapshot`, and `restore`.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
