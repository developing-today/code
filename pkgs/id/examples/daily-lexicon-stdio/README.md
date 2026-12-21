# Daily Lexicon terminal puzzle

Guess the day's five lowercase letters in six tries. `=` means the letter is
correct in that position, `~` means it belongs elsewhere, and `.` means no
remaining copy of that letter. Invalid guesses don't consume a turn.

Launch the existing binary using `python3 run.py` to pick the UTC day
automatically. Use `python3 run.py --day 1` for a reproducible practice day.
The bare binary opens practice day zero and accepts `day <index>`,
`restart`, `help`, and `quit`. A loss reveals the answer; the board does
not reveal it prematurely. The small public bank repeats every 32 days.
Use `save` to copy a portable local `DL1` checkpoint and `load <token>`
to restore the exact day, board and outcome. Invalid loads do not change
play. The token contains actual guesses, so keep it private to avoid
spoilers. `share` prints a separate copyable summary with only the day,
result and feedback symbols; it doesn't send anything or prove a score.
There is no hosted leaderboard, account, or puzzle download.

Run the pinned native build and actual command transcript through Fleet:
`cd ../id/examples/daily-lexicon-stdio && bash build.sh &&
python3 -B smoke.py ./daily-lexicon` inside `pkgs/id-explorer/starter-tools.nix`.

Use `letters` to read a compact alphabet summary of your submitted guesses:
exact, misplaced, absent, and untried. A stronger mark wins if a letter had
different marks in one or several guesses; this is not a count of copies
or a new clue. Browsing doesn't spend an attempt or alter a checkpoint.
