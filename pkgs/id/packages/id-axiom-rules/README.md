# id-axiom-rules

`WordRules.scan` extracts positive noun–IS–property rules from a typed
row-major word grid, up to 16×16. Rules are read to the right or down,
never across an edge or backward. The result records each occurrence
independently, ordered by origin and with across before down at a shared
origin. Re-scan after a tile moves to find the current written rules.
This is only the text scanner, not movement, rule application, or an app.

`Arena.enabled` checks a current positive trait. `Arena.won` checks
whether a controlled object shares a cell with a distinct goal object.
Two listed objects may share a noun and location, but a single object with
both traits cannot win by itself. Use the freshly scanned rules each turn
so breaking a word rule immediately removes its effect. Movement is not
implemented here.

Motion.step moves one controlled object through a bounded board, allowing a chain of single pushable occupants. Solid objects and borders refuse the whole move. Passive objects may share a destination. Word tiles do not move in this slice.

WordBoard.shift moves one word to an adjacent blank and returns the newly scanned rules. An overlapping goal can appear or disappear immediately as a rule is made or broken. Object movement remains separate.
