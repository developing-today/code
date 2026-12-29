# Prism Match terminal example

Build with `bash build.sh` in ID's Roc tooling environment and run
`./prism-match`. Enter `swap <from> <to>` using the `6x6` row-major cell
indices (`0`–`35`). Valid matching swaps clear, drop and refill (up to
`16` cascade waves per turn), and update the total cleared tiles.
`continue` resolves another bounded batch of up to `16` waves if the
display says `pending`.

Type `help`, `restart`, or `quit` (`BYE prism-match`) at the prompt.
Run the transcript with `python3 -B smoke.py ./prism-match` after building
(prints `ID_PRISM_STDIO_OK`, `ID_PRISM_NATIVE_SHUFFLE_OK`,
`ID_PRISM_NATIVE_UNDO_OK`, `ID_PRISM_CHECKPOINT_OK`,
`ID_PRISM_UNDO_HISTORY_OK`, and `ID_PRISM_NATIVE_MOVES_OK`). This example
is not registered in the Launchpad catalog and does not deploy anything.

`hint` (`HINT swap <from> <to>`) suggests the first legal matching swap
without changing the board, clear count or random seed. If no
match-producing swaps are left it replies `No legal swaps. Type shuffle or restart.`
(while `pending` cascades exist, `hint`, `moves`, and `shuffle` reply
`Resolve pending matches first.`).

Use shuffle when no legal swaps remain. It preserves the existing tile
counts and cleared total, and changes nothing if a legal swap already
exists. To practice with a custom settled board, use layout followed by
36 row-major digits from 1 to 6. A custom layout resets the cleared total
and replay seed; layouts that already contain matches are refused.

`undo` restores the board, exact refill seed, and cleared count before the
latest accepted swap, including any pending cascade steps. It keeps the
last 32 swaps in memory; an invalid move does not use up an undo. A new
layout, restart, or successful shuffle clears the undo history.

`save` prints `SAVE PM1:...`. Paste the `PM1:...` token after `load`
(replies `RESTORED` or `ERROR invalid checkpoint`) to restore the board,
refill seed, restart seed, cleared count and pending cascades. Successful
loads clear undo history; rejected loads leave everything intact. This is
a local practice checkpoint, not a verified score or public leaderboard
submission.

Use `moves` (`MOVES first wave: <from> <to>=<count>; ... | best <from> <to>=<count>`)
for a text list of legal cell pairs and how many tiles each would clear in
its first wave. It marks the highest immediate clear, breaking ties by
list order; it doesn't predict refills or later cascades. This is
read-only, unlike `swap`, and `hint` still shows the first move.

Implemented in [`main.roc`](main.roc) with [`build.sh`](build.sh) and
[`smoke.py`](smoke.py).

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
