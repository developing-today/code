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

`undo` restores the board, exact refill seed, and cleared count before the
latest accepted swap, including any pending cascade steps. It keeps the
last 32 swaps in memory; an invalid move does not use up an undo. A new
layout, restart, or successful shuffle clears the undo history.

`save` prints a `PM1` token. Paste it after `load` to restore the board, refill
seed, restart seed, cleared count and pending cascades. Successful loads clear
undo history; rejected loads leave everything intact. This is a local practice
checkpoint, not a verified score or public leaderboard submission.

Use `moves` for a text list of legal cell pairs and how many tiles each
would clear in its first wave. It marks the highest immediate clear,
breaking ties by list order; it doesn't predict refills or later cascades.
This is read-only, unlike `swap`, and `hint` still shows the first move.
