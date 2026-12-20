# id-axiom-rules

`WordRules.scan` extracts positive noun–IS–property rules from a typed
row-major word grid, up to 16×16. Rules are read to the right or down,
never across an edge or backward. The result records each occurrence
independently, ordered by origin and with across before down at a shared
origin. Re-scan after a tile moves to find the current written rules.
This is only the text scanner, not movement, rule application, or an app.
