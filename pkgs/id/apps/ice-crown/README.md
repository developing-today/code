# Ice Crown

Slide across the lake in one of eight directions. Parentheses mark your skater, and brackets show the last open square before the shore, a hole or another skater. A slide continues all the way to that square. Every tile you leave collapses into water (#), so you cannot return along the same route.

A trapped player is skipped. When none of the other three can move, the last player to slide wins even if the landing traps everyone. Every tile crossed earns one point and the winner earns another 50.

Easy follows a seeded route. Normal looks for landing squares with plenty of exits. Hard also weighs how many replies it leaves each rival and recognizes a winning slide into a dead end.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D cycle legal moves, X plays the selection, B lets the computer play this human turn, and C advances a computer turn on hosts without automatic play. Enter `reset` to start over with the original seed.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices. Restore replays those moves and checks that the snapshot is canonical. Invalid data starts a fresh game.
