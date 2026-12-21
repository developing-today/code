# Shikaku

Split the grid into rectangles so that every rectangle holds exactly one number, and that number is how many squares the rectangle covers.

WASD moves the cursor (`[ ]`). X marks one corner (`+`) and X again marks the opposite corner, which draws the rectangle between them and clears any rectangle it overlaps. F drops a marked corner, or removes the rectangle under the cursor. A good rectangle is drawn with its own letter; one with no number, two numbers or the wrong size is drawn with `#`. The puzzle is solved when the rectangles cover the grid and none shows `#`.

V before play picks the level: Easy is 5 by 5, Normal 7 by 7 and Hard 9 by 9, with numbers from 2 to 9. Each level has a bank of twelve puzzles with exactly one solution; the seed picks a puzzle and one of eight symmetries (transpose, flip rows, flip columns), which keep the rules and the single solution.

Solving scores 500, plus 10 for every X or F press under three times the count of numbers. Saves hold the seed, the level and every accepted key, at most 900, and restore replays them.
