# Native tetromino player

Build using ID's usual Roc environment with `bash build.sh`, then run
`./tetromino-stdio`. Enter `drop 0 spawn` to drop the current piece, or
`help` for all facing names. The board advances one command at a time.
`restart` repeats the original seed. Use `quit` to exit.

This standalone terminal example isn't in the Launchpad catalog. It does
not implement a clock, scoring, or wall kicks. Run the native transcript
with `python3 -B smoke.py ./tetromino-stdio` after building.
