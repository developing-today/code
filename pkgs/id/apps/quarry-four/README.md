# Quarry Four

Drop a stone into the marked column. Gravity places it on the lowest free square. Four in a row horizontally, vertically or diagonally wins immediately. A full board without a line is a draw.

Each stone scores one point. A win replaces that total with 100 plus the number of unused squares. Easy varies its choice with the seed and turn. Normal extends lines and favors central columns. Hard looks for rival wins and avoids giving an opponent a winning square above its stone.

## Controls

Four seats share a board. Before the first move, U cycles the number of humans from one through four. Humans take A first, then B, C and D. V cycles the computer level. A/D cycle legal moves, X plays the selection, B lets the computer play this human turn, and C advances a computer turn on hosts without automatic play. Enter `reset` to start over with the original seed.

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices. Restore replays those moves and checks that the snapshot is canonical. Invalid data starts a fresh game.
