## Local top-left-origin cells of each tetromino, without board rules.
PieceCells := {}.{
    Kind := [I, J, L, O, S, T, Z].{}
    Facing := [Spawn, Right, Reverse, Left].{}
    Cell := { x : U64, y : U64 }.{}

    clockwise : Facing -> Facing
    clockwise = |facing| match facing {
        Facing.Spawn => Facing.Right
        Facing.Right => Facing.Reverse
        Facing.Reverse => Facing.Left
        Facing.Left => Facing.Spawn
    }

    ## Spawn uses a fixed local grid. The I piece rotates around the
    ## center of its 4x4 frame; the five non-square pieces other than
    ## I use the center of a 3x3 frame. Rotating O keeps its cells.
    cells : Kind, Facing -> List(Cell)
    cells = |kind, facing| {
        start = match kind {
            Kind.I => [(0, 1), (1, 1), (2, 1), (3, 1)]
            Kind.J => [(0, 0), (0, 1), (1, 1), (2, 1)]
            Kind.L => [(2, 0), (0, 1), (1, 1), (2, 1)]
            Kind.O => [(1, 0), (2, 0), (1, 1), (2, 1)]
            Kind.S => [(1, 0), (2, 0), (0, 1), (1, 1)]
            Kind.T => [(1, 0), (0, 1), (1, 1), (2, 1)]
            Kind.Z => [(0, 0), (1, 0), (1, 1), (2, 1)]
        }
        List.map(start, |pair| {
            (x, y) = pair
            match kind {
                Kind.O => { x, y }
                Kind.I => orient({ x, y }, 3, facing)
                _ => orient({ x, y }, 2, facing)
            }
        })
    }
}

orient : PieceCells.Cell, U64, PieceCells.Facing -> PieceCells.Cell
orient = |cell, last, facing| match facing {
    PieceCells.Facing.Spawn => cell
    PieceCells.Facing.Right => { x: last - cell.y, y: cell.x }
    PieceCells.Facing.Reverse => { x: last - cell.x, y: last - cell.y }
    PieceCells.Facing.Left => { x: cell.y, y: last - cell.x }
}
