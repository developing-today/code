import routes.GridPath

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

expect match GridPath.flow_to_any(bounds, [c(0), c(2)], 3, [9, 1, 2]) {
    Ok(field) => match (GridPath.route_from_flow(bounds, c(1), 2, field),
        GridPath.route_from_flow(bounds, c(0), 1, field),
        GridPath.route_from_flow(bounds, c(1), 1, field)) {
        (Ok(route), Ok(already), Err(GridPath.FlowRouteFailure.SearchLimit)) =>
            List.map(route.cells, |cell| cell.x) == [1, 2] and route.cost == 2
            and List.map(already.cells, |cell| cell.x) == [0] and already.cost == 0
        _ => Bool.False
    }
    _ => Bool.False
}

expect match GridPath.flow_to(bounds, c(2), 3, [1, 0, 1]) {
    Ok(field) => match (GridPath.route_from_flow(bounds, c(0), 3, field),
        GridPath.route_from_flow(bounds, c(3), 3, field)) {
        (Err(GridPath.FlowRouteFailure.Unreachable), Err(GridPath.FlowRouteFailure.Outside)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    start : GridPath.Flow
    start = { cell: c(0), cost: 2, step: GridPath.Direction.Toward(c(1)) }
    end : GridPath.Flow
    end = { cell: c(1), cost: 0, step: GridPath.Direction.AtGoal }
    match (GridPath.route_from_flow(bounds, c(0), 3, [start, start]),
        GridPath.route_from_flow(bounds, c(0), 3, [start]),
        GridPath.route_from_flow(bounds, c(0), 3, [start, { ..end, cost: 2 }]),
        GridPath.route_from_flow(bounds, c(0), 3, [{ ..start, step: GridPath.Direction.Toward(c(2)) }, end]),
        GridPath.route_from_flow(bounds, c(1), 3, [{ ..end, cost: 1 }])) {
        (Err(GridPath.FlowRouteFailure.InvalidField), Err(GridPath.FlowRouteFailure.InvalidField),
         Err(GridPath.FlowRouteFailure.InvalidField), Err(GridPath.FlowRouteFailure.InvalidField),
         Err(GridPath.FlowRouteFailure.InvalidField)) => Bool.True
        _ => Bool.False
    }
}

entered_cost : GridPath.WeightedPath, List(U64) -> U64
entered_cost = |route, costs|
    List.fold(List.drop_first(route.cells, 1), 0.U64, |sum, cell|
        sum + (List.get(costs, cell.y * 3 + cell.x) ?? 0))

expect {
    square : GridPath.Bounds
    square = { columns: 3, rows: 3 }
    east : GridPath.Cell
    east = { x: 2, y: 0 }
    south : GridPath.Cell
    south = { x: 0, y: 2 }
    keys = List.map_with_index(List.repeat(Bool.True, 9), |_, i| i)
    maps = List.map_with_index(List.repeat(Bool.True, 64), |_, sample|
        List.map(keys, |i| {
            weight = ((sample / ((i % 4) + 1)) + i * 11) % 7
            if i == 2 or i == 6 { weight + 1 } else { weight }
        }))
    List.all(maps, |costs| match GridPath.flow_to_any(square, [east, south], 9, costs) {
        Err(_) => Bool.False
        Ok(field) => List.all(keys, |i| {
            start : GridPath.Cell
            start = { x: i % 3, y: i / 3 }
            route = GridPath.route_from_flow(square, start, 9, field)
            one = GridPath.cheapest(square, start, east, 9, costs)
            two = GridPath.cheapest(square, start, south, 9, costs)
            match (route, one, two) {
                (Ok(saved), Ok(a), Ok(b)) => {
                    least = if a.cost <= b.cost { a.cost } else { b.cost }
                    saved.cost == least and entered_cost(saved, costs) == least
                }
                (Ok(saved), Ok(a), Err(GridPath.WeightedFailure.Unreachable)) =>
                    saved.cost == a.cost and entered_cost(saved, costs) == a.cost
                (Ok(saved), Err(GridPath.WeightedFailure.Unreachable), Ok(b)) =>
                    saved.cost == b.cost and entered_cost(saved, costs) == b.cost
                (Err(GridPath.FlowRouteFailure.Unreachable),
                    Err(GridPath.WeightedFailure.Unreachable), Err(GridPath.WeightedFailure.Unreachable)) => Bool.True
                (Err(GridPath.FlowRouteFailure.Unreachable),
                    Err(GridPath.WeightedFailure.BlockedEndpoint), Err(GridPath.WeightedFailure.BlockedEndpoint)) => Bool.True
                _ => Bool.False
            }
        })
    })
}

expect {
    square : GridPath.Bounds
    square = { columns: 16, rows: 16 }
    goals : List(GridPath.Cell)
    goals = List.map_with_index(List.repeat(Bool.True, 256), |_, i| {
        reverse = 255 - i
        { x: reverse % 16, y: reverse / 16 }
    })
    costs = List.repeat(1.U64, 256)
    last : GridPath.Cell
    last = { x: 15, y: 15 }
    match (GridPath.flow_to_any(square, goals, 256, costs), GridPath.flow_to_any(square, goals, 255, costs)) {
        (Ok(field), Err(GridPath.MultiFailure.Search(GridPath.WeightedFailure.SearchLimit))) => {
            ordered = List.map_with_index(field, |row, i| match row.step {
                GridPath.Direction.AtGoal => row.cost == 0 and row.cell.x == i % 16 and row.cell.y == i / 16
                _ => Bool.False
            })
            match GridPath.route_from_flow(square, last, 1, field) {
                Ok(route) => List.len(field) == 256 and List.all(ordered, |correct| correct)
                    and route.cost == 0 and List.map(route.cells, |p| (p.x, p.y)) == [(15, 15)]
                _ => Bool.False
            }
        }
        _ => Bool.False
    }
}

batch_flow_example : List(GridPath.Flow)
batch_flow_example = [
    { cell: { x: 1, y: 0 }, cost: 0, step: GridPath.Direction.AtGoal },
    { cell: { x: 0, y: 0 }, cost: 2, step: GridPath.Direction.Toward({ x: 1, y: 0 }) },
]

expect match GridPath.routes_from_flow({ columns: 3, rows: 1 },
    [{ x: 0, y: 0 }, { x: 3, y: 0 }, { x: 2, y: 0 }, { x: 1, y: 0 }], 2, batch_flow_example) {
    Ok([Ok(first_route), Err(GridPath.FlowRouteFailure.Outside),
        Err(GridPath.FlowRouteFailure.Unreachable), Ok(goal_route)]) =>
            first_route.cost == 2 and List.len(first_route.cells) == 2
            and goal_route.cost == 0 and List.len(goal_route.cells) == 1
    _ => Bool.False
}

expect match GridPath.routes_from_flow({ columns: 3, rows: 1 },
    [{ x: 0, y: 0 }, { x: 1, y: 0 }], 1, batch_flow_example) {
    Ok([Err(GridPath.FlowRouteFailure.SearchLimit), Ok(goal_route)]) => goal_route.cost == 0
    _ => Bool.False
}

expect match (
    GridPath.routes_from_flow({ columns: 3, rows: 1 }, [], 0, batch_flow_example),
    GridPath.routes_from_flow({ columns: 3, rows: 1 }, List.repeat({ x: 0, y: 0 }, 17), 2, batch_flow_example),
    GridPath.routes_from_flow({ columns: 3, rows: 1 }, [], 0,
        List.concat(batch_flow_example, List.take_first(batch_flow_example, 1))),
) {
    (Ok([]), Err(GridPath.BatchRouteFailure.TooManyStarts),
        Err(GridPath.BatchRouteFailure.Field(GridPath.FlowRouteFailure.InvalidField))) => Bool.True
    _ => Bool.False
}

batch_matches_single : GridPath.Bounds, List(GridPath.Cell), List(GridPath.Flow), U64 -> Bool
batch_matches_single = |grid, origins, field, limit|
    match GridPath.routes_from_flow(grid, origins, limit, field) {
        Err(_) => Bool.False
        Ok(results) => List.len(results) == List.len(origins) and List.all(
            List.map_with_index(origins, |origin, index|
                match (GridPath.route_from_flow(grid, origin, limit, field), List.get(results, index)) {
                    (Ok(single), Ok(Ok(batch))) =>
                        single.cost == batch.cost and List.map(single.cells, |cell| (cell.x, cell.y))
                            == List.map(batch.cells, |cell| (cell.x, cell.y))
                    (Err(GridPath.FlowRouteFailure.Outside), Ok(Err(GridPath.FlowRouteFailure.Outside))) => Bool.True
                    (Err(GridPath.FlowRouteFailure.Unreachable), Ok(Err(GridPath.FlowRouteFailure.Unreachable))) => Bool.True
                    (Err(GridPath.FlowRouteFailure.SearchLimit), Ok(Err(GridPath.FlowRouteFailure.SearchLimit))) => Bool.True
                    _ => Bool.False
                }), |ok| ok)
    }

expect {
    grid = { columns: 4, rows: 4 }
    origins = List.concat(List.map_with_index(List.repeat(Bool.True, 15), |_, index|
        { x: index % 4, y: index / 4 }), [{ x: 4, y: 0 }])
    match GridPath.flow_to_any(grid, [{ x: 0, y: 0 }, { x: 3, y: 3 }], 16,
        [3, 1, 0, 7, 1, 2, 0, 7, 0, 4, 1, 1, 5, 2, 0, 1]) {
        Err(_) => Bool.False
        Ok(field) => List.all([0.U64, 1, 2, 3, 16], |limit| batch_matches_single(grid, origins, field, limit))
    }
}

## Reconstructing a cached route does not revalidate terrain after a change.
expect {
    corridor = { columns: 3, rows: 1 }
    open_costs = [1.U64, 3, 2]
    changed_costs = [1.U64, 0, 2]
    match (GridPath.flow_to_any(corridor, [c(2)], 3, open_costs),
        GridPath.flow_to_any(corridor, [c(2)], 3, changed_costs)) {
        (Ok(cached), Ok(refreshed)) => match (
            GridPath.route_from_flow(corridor, c(0), 3, cached),
            GridPath.route_from_flow(corridor, c(0), 3, refreshed)) {
            (Ok(old_route), Err(GridPath.FlowRouteFailure.Unreachable)) => match (
                GridPath.route_cost(corridor, old_route.cells, open_costs),
                GridPath.route_cost(corridor, old_route.cells, changed_costs)) {
                (Ok(5), Err(GridPath.RouteCostFailure.Blocked)) => old_route.cost == 5
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
}
