# Orb Merge terminal play

Drop orbs into the bin at a horizontal position between 0 and 800. Matching
touching tiers fuse into a larger orb. Aim for tier A and avoid topping out.

- `drop 200` places the next orb at column `200` (canonical decimal `0`–`800`,
  no leading zeros; runs stop at `256` turns or top-out).
- `next` prints `NEXT <t1> <t2> <t3>` (or `NEXT unavailable` after top-out)
  without taking a turn.
- `orbs` prints `ORBS <id>:t<tier>@<x>,<y> ...` (or `ORBS empty`) under the ASCII bin.
- `seed 2` starts a reproducible run (canonical unsigned 64-bit decimal),
  `restart` uses the same seed, and `help`, `look` (or a blank line), and
  `quit` (`BYE orb-merge`) are also supported.

The bin is a discrete vertical-drop puzzle, not a real-time rigid-body
simulator. Builds and replay checks run through Fleet. In the pinned Roc
shell, the focused command is `cd ../id/examples/orb-merge-stdio &&
bash build.sh && python3 -B smoke.py ./orb-merge`.

`save` prints `SAVE OM1:<seed>:<moves>:<blocked-col|->` (`-` when empty,
up to `256` comma-separated drop columns). `load <token>` (`restore`
enforces a `1100`-byte UTF-8 cap and replies `RESTORED` or
`ERROR invalid checkpoint`) replays only the seed and accepted drop
columns; it never trusts an external score or layout. The optional final
blocked drop is revalidated. `undo` first clears a top-out
(`UNDID top-out.`) or otherwise rewinds one accepted drop
(`UNDID last drop.`, or `Nothing to undo.`), including after a successful
load. Bad tokens leave the current state and undo history intact.

Use `scout <column>` (`SCOUT: <outcome>[; points +<gain>]`) to test the
next drop without committing it. It reports whether the orb would land,
merge and earn points, or top out. Scouting does not consume the next
orb, change the score or board, or write to `OM1` checkpoints.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py) (prints `ID_ORB_MERGE_NATIVE_OK`,
`ID_ORB_NATIVE_CHECKPOINT_OK`, and `ID_ORB_SCOUT_OK`).

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1).
