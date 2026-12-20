import spatial.FieldOfView
import spatial.GridLine

FieldConsumer := {}.{}

at : U64, U64 -> GridLine.Cell
at = |x, y| { x, y }

bounds = { columns: 3, rows: 3 }

coords : List(GridLine.Cell) -> List((U64, U64))
coords = |cells| List.map(cells, |p| (p.x, p.y))

expect match (
    FieldOfView.scan(bounds, at(1, 1), 1, 9, |_| Bool.False),
    FieldOfView.scan(bounds, at(0, 0), 1, 5, |_| Bool.False),
    FieldOfView.scan(bounds, at(1, 1), 1, 8, |_| crash "over-budget scan must not inspect opacity"),
) {
    (Ok(center), Ok(corner), Err(FieldOfView.Failure.OverTraceBudget)) =>
        coords(center.visible) == [(1, 0), (0, 1), (1, 1), (2, 1), (1, 2)]
        and center.trace_cells == 9 and corner.trace_cells == 5 and coords(corner.visible) == [(0, 0), (1, 0), (0, 1)]
    _ => Bool.False
}

wall : GridLine.Cell -> Bool
wall = |p| p.x == 1 and p.y == 1

expect match (
    FieldOfView.scan(bounds, at(0, 1), 2, 30, wall),
    FieldOfView.scan(bounds, at(0, 1), 2, 30, |_| Bool.False),
    FieldOfView.scan(bounds, at(1, 1), 0, 1, wall),
) {
    (Ok(blocked), Ok(clear), Ok(origin)) =>
        List.contains(coords(blocked.visible), (1, 1)) and !List.contains(coords(blocked.visible), (2, 1))
        and List.contains(coords(clear.visible), (2, 1)) and blocked.trace_cells == clear.trace_cells
        and coords(origin.visible) == [(1, 1)] and origin.trace_cells == 1
    _ => Bool.False
}

expect match (
    FieldOfView.scan(bounds, at(1, 1), 17, 999, |_| Bool.False),
    FieldOfView.scan(bounds, at(3, 0), 2, 999, |_| Bool.False),
) {
    (Err(FieldOfView.Failure.RadiusTooLarge), Err(FieldOfView.Failure.TraceFailure(GridLine.Failure.Outside))) => Bool.True
    _ => Bool.False
}
