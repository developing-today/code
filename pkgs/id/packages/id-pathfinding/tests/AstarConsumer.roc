import routes.GridPath

AstarConsumer := {}.{}

p : U64, U64 -> GridPath.Cell
p = |x, y| { x, y }

expect {
    bounds : GridPath.Bounds
    bounds = { columns: 3, rows: 2 }
    match GridPath.cheapest_astar(bounds, p(0, 0), p(2, 0), 6, [1, 20, 2, 1, 1, 1]) {
        Ok(route) => route.cost == 5 and List.map(route.cells, |cell| (cell.x, cell.y)) ==
            [(0, 0), (0, 1), (1, 1), (2, 1), (2, 0)]
        _ => Bool.False
    }
}

expect {
    bounds : GridPath.Bounds
    bounds = { columns: 8, rows: 8 }
    costs = List.repeat(1.U64, 64)
    match (GridPath.cheapest_astar(bounds, p(0, 4), p(7, 4), 8, costs),
        GridPath.cheapest_astar(bounds, p(0, 4), p(7, 4), 7, costs),
        GridPath.cheapest(bounds, p(0, 4), p(7, 4), 8, costs)) {
        (Ok(route), Err(GridPath.WeightedFailure.SearchLimit), Err(GridPath.WeightedFailure.SearchLimit)) =>
            route.cost == 7 and List.len(route.cells) == 8
        _ => Bool.False
    }
}

expect {
    bounds : GridPath.Bounds
    bounds = { columns: 2, rows: 2 }
    match (GridPath.cheapest_astar(bounds, p(0, 0), p(0, 0), 1, [5, 1, 1, 1]),
        GridPath.cheapest_astar(bounds, p(0, 0), p(1, 1), 4, [1, 0, 0, 1]),
        GridPath.cheapest_astar(bounds, p(0, 0), p(1, 1), 4, [1, 1, 1, 0])) {
        (Ok(same), Err(GridPath.WeightedFailure.Unreachable), Err(GridPath.WeightedFailure.BlockedEndpoint)) =>
            same.cost == 0 and List.len(same.cells) == 1
        _ => Bool.False
    }
}

expect {
    bounds : GridPath.Bounds
    bounds = { columns: 2, rows: 2 }
    match GridPath.cheapest_astar(bounds, p(0, 0), p(1, 1), 4, [1, 1, 1, 1]) {
        Ok(route) => List.map(route.cells, |cell| (cell.x, cell.y)) == [(0, 0), (1, 0), (1, 1)]
        _ => Bool.False
    }
}

expect {
    bounds : GridPath.Bounds
    bounds = { columns: 2, rows: 2 }
    fees = [0.U64, 1, 4]
    trials = List.map_with_index(List.repeat(Bool.True, 81), |_, k| [
        List.get(fees, k % 3) ?? 0, List.get(fees, (k / 3) % 3) ?? 0,
        List.get(fees, (k / 9) % 3) ?? 0, List.get(fees, (k / 27) % 3) ?? 0
    ])
    List.all(trials, |costs| match (GridPath.cheapest_astar(bounds, p(0, 0), p(1, 1), 4, costs),
        GridPath.cheapest(bounds, p(0, 0), p(1, 1), 4, costs)) {
        (Ok(astar), Ok(dijkstra)) => astar.cost == dijkstra.cost
        (Err(GridPath.WeightedFailure.Unreachable), Err(GridPath.WeightedFailure.Unreachable)) => Bool.True
        (Err(GridPath.WeightedFailure.BlockedEndpoint), Err(GridPath.WeightedFailure.BlockedEndpoint)) => Bool.True
        _ => Bool.False
    })
}
