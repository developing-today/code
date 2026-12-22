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

left_eye : FieldOfView.Observer
left_eye = { cell: at(0, 0), radius: 1 }

mid_eye : FieldOfView.Observer
mid_eye = { cell: at(1, 1), radius: 1 }

expect match (FieldOfView.scan_many(bounds, [left_eye, mid_eye], 14, |_| Bool.False),
    FieldOfView.scan_many(bounds, [mid_eye, left_eye], 14, |_| Bool.False)) {
    (Ok(first), Ok(second)) => first.trace_cells == 14 and second.trace_cells == 14
        and coords(first.visible) == [(0,0), (1,0), (0,1), (1,1), (2,1), (1,2)]
        and coords(first.visible) == coords(second.visible)
    _ => Bool.False
}

expect match (FieldOfView.scan_many(bounds, [left_eye, mid_eye], 13, |_| crash "budget precedes opacity"),
    FieldOfView.scan_many(bounds, [left_eye, { ..mid_eye, radius: 17 }], 999, |_| crash "input validation precedes opacity"),
    FieldOfView.scan_many(bounds, List.repeat(left_eye, 17), 999, |_| crash "size validation precedes opacity")) {
    (Err(FieldOfView.GroupFailure.Scan(FieldOfView.Failure.OverTraceBudget)),
     Err(FieldOfView.GroupFailure.Scan(FieldOfView.Failure.RadiusTooLarge)),
     Err(FieldOfView.GroupFailure.TooManyObservers)) => Bool.True
    _ => Bool.False
}

expect match (FieldOfView.scan_many(bounds, [], 0, |_| crash "no observers"),
    FieldOfView.scan_many(bounds, [left_eye, left_eye], 10, |_| Bool.False)) {
    (Ok(empty), Ok(duplicate)) => List.len(empty.visible) == 0 and empty.trace_cells == 0
        and coords(duplicate.visible) == [(0,0), (1,0), (0,1)] and duplicate.trace_cells == 10
    _ => Bool.False
}

expect match (
    FieldOfView.trace_budget(bounds, at(1, 1), 1),
    FieldOfView.trace_budget(bounds, at(0, 0), 1),
    FieldOfView.trace_budget(bounds, at(1, 1), 0),
) {
    (Ok(9), Ok(5), Ok(1)) => Bool.True
    _ => Bool.False
}

expect match (
    FieldOfView.trace_budget(bounds, at(1, 1), 17),
    FieldOfView.trace_budget(bounds, at(3, 0), 1),
) {
    (Err(FieldOfView.Failure.RadiusTooLarge), Err(FieldOfView.Failure.TraceFailure(GridLine.Failure.Outside))) => Bool.True
    _ => Bool.False
}

expect match FieldOfView.trace_budget(bounds, at(0, 1), 2) {
    Err(_) => Bool.False
    Ok(required) => match (
        FieldOfView.scan(bounds, at(0, 1), 2, required, wall),
        FieldOfView.scan(bounds, at(0, 1), 2, required - 1, |_| crash "preflight must be exact"),
    ) {
        (Ok(result), Err(FieldOfView.Failure.OverTraceBudget)) => result.trace_cells == required
        _ => Bool.False
    }
}

expect match (
    FieldOfView.trace_budget_many(bounds, []),
    FieldOfView.trace_budget_many(bounds, [left_eye, mid_eye]),
    FieldOfView.trace_budget_many(bounds, [left_eye, left_eye]),
) {
    (Ok(0), Ok(14), Ok(10)) => Bool.True
    _ => Bool.False
}

expect match (
    FieldOfView.trace_budget_many(bounds, List.repeat(left_eye, 17)),
    FieldOfView.trace_budget_many(bounds, [left_eye, { ..mid_eye, radius: 17 }]),
    FieldOfView.trace_budget_many({ columns: 0, rows: 3 }, []),
) {
    (Err(FieldOfView.GroupFailure.TooManyObservers),
     Err(FieldOfView.GroupFailure.Scan(FieldOfView.Failure.RadiusTooLarge)),
     Err(FieldOfView.GroupFailure.Scan(_))) => Bool.True
    _ => Bool.False
}

expect {
    pair = [left_eye, mid_eye]
    match FieldOfView.trace_budget_many(bounds, pair) {
        Err(_) => Bool.False
        Ok(required) => match (
            FieldOfView.scan_many(bounds, pair, required, wall),
            FieldOfView.scan_many(bounds, pair, required - 1, |_| crash "preflight must be exact"),
        ) {
            (Ok(result), Err(FieldOfView.GroupFailure.Scan(FieldOfView.Failure.OverTraceBudget))) =>
                result.trace_cells == required
            _ => Bool.False
        }
    }
}

expect {
    square_view_bounds = { columns: 3, rows: 3 }
    square_view_origin = { x: 1, y: 1 }
    match (
        FieldOfView.trace_budget_shape(square_view_bounds, square_view_origin, 1, FieldOfView.Shape.Square),
        FieldOfView.trace_budget_shape(square_view_bounds, { x: 0, y: 0 }, 1, FieldOfView.Shape.Square),
        FieldOfView.scan_shape(square_view_bounds, square_view_origin, 1, FieldOfView.Shape.Square, 17, |_| Bool.False),
        FieldOfView.scan_shape(square_view_bounds, square_view_origin, 1, FieldOfView.Shape.Diamond, 9, |_| Bool.False),
        FieldOfView.scan_shape(square_view_bounds, square_view_origin, 1, FieldOfView.Shape.Square, 16, |_| Bool.False),
    ) {
        (Ok(17), Ok(7), Ok(square_view), Ok(diamond_view), Err(FieldOfView.Failure.OverTraceBudget)) =>
            List.len(square_view.visible) == 9 and List.len(diamond_view.visible) == 5
            and square_view.trace_cells == 17 and diamond_view.trace_cells == 9
        _ => Bool.False
    }
}
