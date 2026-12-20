# Prism Match terminal example

Build with `bash build.sh` in ID's Roc tooling environment and run
`./prism-match`. Enter swap <from> <to> using the displayed cell indices. Valid matching swaps clear, drop and refill, and update the total cleared tiles. Continue resolves another bounded batch if the display says pending.

Type `help`, `restart`, or `quit` at the prompt. Run the transcript with
`python3 -B smoke.py ./prism-match` after building. This example is not registered
in the Launchpad catalog and does not deploy anything.

Hint suggests the first legal matching swap without changing the board,
clear count or random seed. If no match-producing swaps are left it
suggests restart.

Use shuffle when no legal swaps remain. It preserves the existing tile
counts and cleared total, and changes nothing if a legal swap already
exists. To practice with a custom settled board, use layout followed by
36 row-major digits from 1 to 6. A custom layout resets the cleared total
and replay seed; layouts that already contain matches are refused.

`undo` restores the board, exact refill seed, and cleared count before the last
successful swap, including any cascade steps. It works while cascades are pending.
An invalid move doesn't use it up; a new layout, restart, or successful shuffle
clears it. The game holds one undo in memory, not a saved history.

`save` prints a `PM1` token. Paste it after `load` to restore the board, refill
seed, restart seed, cleared count and pending cascades. Successful loads clear
undo history; rejected loads leave everything intact. This is a local practice
checkpoint, not a verified score or public leaderboard submission.

The terminal keeps the last 32 accepted swaps for `undo`. It restores
both the board and the refill seed, so replaying those same swaps refills
in the same order. Continuing a pending cascade is part of its original
swap. Restarting, loading a checkpoint or layout, or successfully
shuffling clears the undo history. PM1 does not store it.
