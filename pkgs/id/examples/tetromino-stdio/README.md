# Native tetromino player

Build using ID's usual Roc environment with `bash build.sh`, then run
`./tetromino-stdio`. Enter `drop 0 spawn` to drop the current piece, or
`help` for all facing names. The board advances one command at a time.
`restart` repeats the original seed. Use `quit` to exit.

This standalone terminal example isn't in the Launchpad catalog. It does
not implement a clock, scoring, or wall kicks. Run the native transcript
with `python3 -B smoke.py ./tetromino-stdio` after building.

Type save to print a copyable checkpoint and load followed by that TET1
token to reconstruct the board from its seed and accepted commands. A bad
or impossible checkpoint leaves the current board unchanged. The example
does not write files, and limits each portable run to 256 accepted turns.
