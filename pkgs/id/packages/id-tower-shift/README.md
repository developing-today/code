# Tower Shift rules

Pure zero-dependency disk puzzle rules for three, four, or five disks.
Disks are stored smallest first; the first disk on a peg is on top. Use
only states returned by start or play. A move either yields a new board
or a typed refusal. The game ends when the stack reaches C or after 256
accepted moves. The terminal example is one host, not a rules dependency.

Use Tower.legal for the current valid moves in stable A/B/C peg order.
It reads the same transition rules without mutating the supplied state.

Tower.replay reconstructs a board from the difficulty and up to 256
ordered moves. It returns a full board or the first refusal with a
one-based ordinal. A rejected replay does not yield any partial board.
