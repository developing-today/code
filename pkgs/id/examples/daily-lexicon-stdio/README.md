# Daily Lexicon terminal puzzle

Guess the day's five lowercase letters in six tries. `=` means the letter is
correct in that position, `~` means it belongs elsewhere, and `.` means no
remaining copy of that letter. Invalid guesses don't consume a turn.

Launch the existing binary using `python3 run.py` to pick the UTC day
automatically. Use `python3 run.py --day 1` for a reproducible practice day.
The bare binary opens practice day zero and accepts `day <index>`,
`restart`, `help`, and `quit`. A loss reveals the answer; the board does
not reveal it prematurely. The small public bank repeats every 32 days.
There is no hosted leaderboard, account, or puzzle download.

Run the pinned native build and actual command transcript through Fleet:
`cd ../id/examples/daily-lexicon-stdio && bash build.sh &&
python3 -B smoke.py ./daily-lexicon` inside `pkgs/id-explorer/starter-tools.nix`.
