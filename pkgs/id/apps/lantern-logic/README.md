# Lantern Logic

Some squares of the grid hide a lantern switch. Light a lantern on every switch and nowhere else.

- The number beside each row and under each column says how many switches it holds.
- No two switches touch, not even corner to corner.
- Windows, shown in brackets, never hold a switch. Each shows how many of its eight neighbours do.

W, A, S and D move the cursor. X lights or clears a lantern, and Z puts or clears a dot to note that a square is dark. A row, a column or a window with too many lanterns is marked with `!`, and two touching lanterns are called out at once.

V before play picks the level. The Tutorial is one fixed 5 by 5 grid with four switches and two windows, and it has exactly one solution. Normal is 6 by 6 with six switches, and Hard is 7 by 7 with seven. Those two are dealt from the seed: the switches go down first, then windows open one at a time on random dark squares until a solver finds exactly one solution.

A solve scores 500, plus 25 for every lantern press under twice the switch count. Saves hold the seed, the level and every input, at most 900, and restore replays them.
