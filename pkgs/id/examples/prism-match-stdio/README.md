# Prism Match terminal example

Build with `bash build.sh` in ID's Roc tooling environment and run
`./prism-match`. Enter swap <from> <to> using the displayed cell indices. Valid matching swaps clear, drop and refill, and update the total cleared tiles. Continue resolves another bounded batch if the display says pending.

Type `help`, `restart`, or `quit` at the prompt. Run the transcript with
`python3 -B smoke.py ./prism-match` after building. This example is not registered
in the Launchpad catalog and does not deploy anything.

Hint suggests the first legal matching swap without changing the board,
clear count or random seed. If no match-producing swaps are left it
suggests restart.
