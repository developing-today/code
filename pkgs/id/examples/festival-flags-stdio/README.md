Festival Flags
==============

Guess the arrangement of four flags using digits 1 through 6. An exact
flag is in the correct place; a misplaced flag is present elsewhere.
Rounds harbor, orchard and summit each allow ten accepted guesses.
Repeated digits are allowed; incorrect input does not use a guess.
Choose a round or type restart. The terminal only shows the arrangement
after a round ends. These are fixed local puzzles, not secure secrets.

On the development shell, run bash build.sh then ./festival-flags.
The smoke script covers invalid input, wins, losses, and restarts.

Type hint to get one arrangement consistent with public feedback so far.
The suggestion does not use a guess and is not guaranteed to be correct.

Use checkpoint to print an FF1 token for a different terminal session.
Paste it with load|FF1|round|guesses to reconstruct the round and clues.
The token contains previous guesses, not the answer or any hint text.
Malformed tokens and moves after a finished round leave the game unchanged.

Type records to see the fewest guesses in an unassisted win for each
round in this terminal session. A hint or checkpoint load makes the
current round practice; restart returns to unassisted play. Records are
not written into checkpoints and are not public rankings.

Type palette for flag names. You can enter four lowercase names separated
by spaces, for example red gold red green. Digit guesses still work.
The board, clues, and checkpoint always use the matching digits.
