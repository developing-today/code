# id-reversi

Zero-dependency pure Roc 8x8 Reversi board rules, move-suggestion heuristics,
and fixed-width ASCII renderer for `id`. Core coordinates are zero-based
`(column, row)` with `Black` moving first and passes derived automatically;
text commands use algebraic coordinates (`A1`..`H8`, case-insensitive) with
`A1` at the top left.

## Exports

- `Reversi`
  - Types: `Player := [Black, White]`, `Position := { x : I64, y : I64 }`,
    `Tile := [Empty, BlackDisc, WhiteDisc]`,
    `Score := { black : U64, white : U64 }`,
    `Status := [ToMove(Player), Won(Player), Draw]`,
    `State := { board : List(U64), status : Status, ply : U64 }`,
    `Move := { player : Player, position : Position }`,
    `Accepted := { state : State, flipped : U64, opponent_passed : Bool }`,
    `Failure := [WrongPlayer, OutOfBounds, Occupied, NoCapture, Finished]`,
    `Rejection := { ordinal : U64, reason : Failure }`,
    `Policy := [Greedy, CornerAware]`.
  - Values & functions: `start`, `score`, `tile`, `legal`, `play`, `suggest`,
    `suggest_mobility`, `suggest_endgame`, `replay`.
- `ReversiText`
  - Types: `Failure := [InvalidCoordinate, Refused(Reversi.Failure), Finished]`,
    `ComputerTurn := { command : Str, transition : Reversi.Accepted }`.
  - Functions: `parse`, `apply`, `computer`, `render`, `render_after`.

## Testing

```sh
cd pkgs/id/packages/id-reversi
roc test tests/package.roc
```

The [consumer suite](tests/package.roc) exposes `Consumer`.
