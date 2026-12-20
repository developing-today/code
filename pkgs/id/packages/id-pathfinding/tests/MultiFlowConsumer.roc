import pathfinding.GridPath

MultiFlowConsumer := {}.{}

bounds : GridPath.Bounds
bounds = { columns: 3, rows: 1 }

c : U64 -> GridPath.Cell
c = |x| { x, y: 0 }

summary : List(GridPath.Flow) -> List((U64, U64, U64))
summary = |rows| List.map(rows, |row| {
    next = match row.step {
        GridPath.Direction.AtGoal => row.cell.x
        GridPath.Direction.Toward(p) => p.x
    }
    (row.cell.x, row.cost, next)
})

expect match (GridPath.flow_to_any(bounds, [c(2), c(0), c(2)], 3, [1, 1, 1]),
    GridPath.flow_to_any(bounds, [c(0), c(2)], 3, [1, 1, 1])) {
    (Ok(reverse), Ok(forward)) =>
        summary(reverse) == [(0, 0, 0), (2, 0, 2), (1, 1, 0)] and summary(reverse) == summary(forward)
    _ => Bool.False
}

expect match GridPath.flow_to_any(bounds, [c(0), c(2)], 3, [9, 1, 2]) {
    Ok(result) => summary(result) == [(0, 0, 0), (2, 0, 2), (1, 2, 2)]
    _ => Bool.False
}

expect match (GridPath.flow_to_any(bounds, [c(2)], 3, [2, 4, 1]),
    GridPath.flow_to(bounds, c(2), 3, [2, 4, 1])) {
    (Ok(multi), Ok(single)) => summary(multi) == summary(single)
    _ => Bool.False
}

expect match (GridPath.flow_to_any(bounds, [], 3, [1, 1, 1]),
    GridPath.flow_to_any(bounds, List.repeat(c(0), 257), 3, [1, 1, 1]),
    GridPath.flow_to_any(bounds, [c(0), c(3)], 3, [1, 1, 1]),
    GridPath.flow_to_any(bounds, [c(0), c(2)], 3, [1, 1, 0]),
    GridPath.flow_to_any(bounds, [c(0), c(2)], 2, [1, 1, 1])) {
    (Err(GridPath.MultiFailure.InvalidGoalCount), Err(GridPath.MultiFailure.InvalidGoalCount),
        Err(GridPath.MultiFailure.Search(GridPath.WeightedFailure.Outside)),
        Err(GridPath.MultiFailure.Search(GridPath.WeightedFailure.BlockedEndpoint)),
        Err(GridPath.MultiFailure.Search(GridPath.WeightedFailure.SearchLimit))) => Bool.True
    _ => Bool.False
}
