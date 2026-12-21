# Binairo

Fill every blank square with a 0 or a 1 so that:

- every row and every column holds as many 0s as 1s,
- no row or column has three equal squares side by side,
- no two full rows are the same, and no two full columns are the same.

Givens are shown in parentheses and can't be changed. WASD moves the cursor (`[ ]`) and X cycles the square under it through 0, 1 and blank. A row that breaks a rule gets a `!` at its end, and a column that breaks one gets a `!` under it, as soon as it breaks. The puzzle is solved when every square is filled and nothing is marked.

V before play picks the level: Easy is 6 by 6 with 18 givens, Normal 6 by 6 with 12, and Hard 8 by 8 with 24. Each level has a bank of twelve puzzles with exactly one solution; the seed picks a puzzle and one of sixteen symmetries (transpose, flip rows, flip columns, swap 0 and 1), which keep the rules and the single solution.

Solving scores 500, plus 10 for every mark under twice the number of blanks. Saves hold the seed, the level and every accepted key, at most 900, and restore replays them.
