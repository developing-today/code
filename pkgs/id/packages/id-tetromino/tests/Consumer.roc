import tetromino.PieceCells

Consumer := {}.{}

coords : List(PieceCells.Cell) -> List((U64, U64))
coords = |cells| List.map(cells, |cell| (cell.x, cell.y))

expect
    coords(PieceCells.cells(PieceCells.Kind.T, PieceCells.Facing.Spawn)) == [(1, 0), (0, 1), (1, 1), (2, 1)] and
    coords(PieceCells.cells(PieceCells.Kind.T, PieceCells.Facing.Right)) == [(2, 1), (1, 0), (1, 1), (1, 2)] and
    coords(PieceCells.cells(PieceCells.Kind.I, PieceCells.Facing.Right)) == [(2, 0), (2, 1), (2, 2), (2, 3)] and
    coords(PieceCells.cells(PieceCells.Kind.I, PieceCells.Facing.Left)) == [(1, 3), (1, 2), (1, 1), (1, 0)]

expect {
    kinds = [PieceCells.Kind.I, PieceCells.Kind.J, PieceCells.Kind.L, PieceCells.Kind.O, PieceCells.Kind.S, PieceCells.Kind.T, PieceCells.Kind.Z]
    orientations = [PieceCells.Facing.Spawn, PieceCells.Facing.Right, PieceCells.Facing.Reverse, PieceCells.Facing.Left]
    List.all(kinds, |kind| List.all(orientations, |facing| {
        all = PieceCells.cells(kind, facing)
        List.len(all) == 4 and List.all(all, |p| {
            equal = List.fold(all, 0.U64, |sum, another| if p.x == another.x and p.y == another.y { sum + 1 } else { sum })
            p.x < 4 and p.y < 4 and equal == 1
        })
    }))
}

expect {
    spawn = PieceCells.Facing.Spawn
    next = PieceCells.clockwise(spawn)
    final = PieceCells.clockwise(PieceCells.clockwise(PieceCells.clockwise(next)))
    square = PieceCells.Kind.O
    match final {
        PieceCells.Facing.Spawn => coords(PieceCells.cells(square, next)) == coords(PieceCells.cells(square, spawn))
        _ => Bool.False
    }
}
