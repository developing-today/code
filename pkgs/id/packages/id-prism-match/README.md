# id-prism-match

`Runs.matched` finds simultaneous horizontal and vertical runs of at least
three equal nonzero tiles on a 1–8 by 1–8 row-major board. It returns the
distinct zero-based indices in ascending order; for example, the center of
a plus-shaped match is returned once. Runs never wrap between rows, diagonals
do not count, and zero always represents empty space. Wrong dimensions or a
wrong tile count are errors rather than empty matches.

This package only detects matches. Swaps, gravity, refills, scoring and
app hosts are separate rules.
