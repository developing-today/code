# Domino Topple

Build a chain reaction that knocks down every flag (`F`) on a seeded course. The starter domino (`S`) stands somewhere in the middle, facing the direction shown above the board.

WASD moves the cursor (`>`). F lays a piece on an open square and pressing it again changes the piece: domino (`D`), turner (`/` or `\`), fork (`Y`), ball (`o`), then back to open. C clears a piece. X tips the starter; after that the chain runs on its own, one beat every 200 ms (in the terminal, enter `tick` for one beat), and you can only watch.

A falling piece lands on the next square two beats later. A domino falls on the same way, a turner bends the chain a quarter turn as a mirror of its shape would, and a fork splits it both ways sideways. A ball starts rolling and moves one square a beat until a rock, an edge, a stopped ball or a standing piece stops it; it tips the piece it runs into. Rocks (`#`) stop everything. A falling piece or a rolling ball that reaches a flag knocks it down (`f`). Knock down every flag to win; if the chain dies first, the course is lost.

V before play picks the level: Easy is 12 by 8 with 2 flags, 4 rocks and 16 pieces; Normal 16 by 10 with 3 flags, 8 rocks and 24 pieces; Hard 20 by 12 with 4 flags, 12 rocks and 30 pieces. Flags stand at least three steps from the starter and rocks never touch a flag or the starter.

A win scores 1000 plus 20 for every piece left unused; otherwise each downed flag is worth 100. Saves hold the seed, the level and every accepted input, beats included, at most 900, and restore replays them.
