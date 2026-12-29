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

repriced_searches_agree : List(U64), GridPath.Cell, GridPath.Cell -> Bool
repriced_searches_agree = |repricing_fees, origin_cell, goal_cell| {
    repricing_grid = { columns: 2, rows: 2 }
    match (
        GridPath.cheapest(repricing_grid, origin_cell, goal_cell, 4, repricing_fees),
        GridPath.cheapest_astar(repricing_grid, origin_cell, goal_cell, 4, repricing_fees),
    ) {
        (Ok(dijkstra), Ok(astar)) => match (
            GridPath.route_cost(repricing_grid, dijkstra.cells, repricing_fees),
            GridPath.route_cost(repricing_grid, astar.cells, repricing_fees),
        ) {
            (Ok(dijkstra_total), Ok(astar_total)) => dijkstra_total == astar_total
                and dijkstra_total == dijkstra.cost and astar_total == astar.cost
            _ => Bool.False
        }
        (Err(GridPath.WeightedFailure.BlockedEndpoint), Err(GridPath.WeightedFailure.BlockedEndpoint)) => Bool.True
        (Err(GridPath.WeightedFailure.Unreachable), Err(GridPath.WeightedFailure.Unreachable)) => Bool.True
        _ => Bool.False
    }
}

expect {
    repricing_fee_values = [0.U64, 1, 7, 65_535]
    repricing_cells = [p(0, 0), p(1, 0), p(0, 1), p(1, 1)]
    List.all(repricing_fee_values, |northwest| List.all(repricing_fee_values, |northeast|
        List.all(repricing_fee_values, |southwest| List.all(repricing_fee_values, |southeast|
            List.all(repricing_cells, |origin_cell| List.all(repricing_cells, |goal_cell|
                repriced_searches_agree([northwest, northeast, southwest, southeast], origin_cell, goal_cell)))))))
}

expect {
    prefix_grid : GridPath.Bounds
    prefix_grid = { columns: 3, rows: 1 }
    walk = [p(0, 0), p(1, 0), p(0, 0), p(1, 0), p(2, 0)]
    prefix_fees = [3.U64, 2, 7]
    match (
        GridPath.route_prefix(prefix_grid, walk, prefix_fees, 0),
        GridPath.route_prefix(prefix_grid, walk, prefix_fees, 5),
        GridPath.route_prefix(prefix_grid, walk, prefix_fees, 14),
        GridPath.route_prefix(prefix_grid, [p(0, 0), p(1, 0), p(7, 0)], prefix_fees, 0),
        GridPath.route_prefix(prefix_grid, [p(0, 0), p(2, 0)], prefix_fees, 0),
    ) {
        (Ok(start_only), Ok(partial_walk), Ok(completed_walk),
            Err(GridPath.RouteCostFailure.Outside), Err(GridPath.RouteCostFailure.NonCardinal)) =>
            List.len(start_only.cells) == 1 and start_only.cost == 0
            and List.map(partial_walk.cells, |cell| (cell.x, cell.y)) == [(0, 0), (1, 0), (0, 0)]
            and partial_walk.cost == 5
            and List.len(completed_walk.cells) == 5 and completed_walk.cost == 14
        _ => Bool.False
    }
}

prefix_cost_oracle : U64 -> U64
prefix_cost_oracle = |steps| (steps / 2) * 5 + (steps % 2) * 2

expect {
    oracle_grid : GridPath.Bounds
    oracle_grid = { columns: 2, rows: 1 }
    List.all([1.U64, 2, 3, 64, 256], |walk_length| {
        slots = List.repeat(Bool.True, walk_length)
        alternating_walk = List.map_with_index(slots, |_, i| p(i % 2, 0))
        List.all([0.U64, 1, 2, 3, 4, 5, 125, 127, 636, 637, 638], |budget| {
            maximum_steps = List.fold_with_index(slots, 0.U64, |largest, _, steps|
                if prefix_cost_oracle(steps) <= budget { steps } else { largest })
            match GridPath.route_prefix(oracle_grid, alternating_walk, [3, 2], budget) {
                Err(_) => Bool.False
                Ok(estimated) =>
                    estimated.cost == prefix_cost_oracle(maximum_steps)
                    and List.map(estimated.cells, |cell| (cell.x, cell.y))
                        == List.map(List.take_first(alternating_walk, maximum_steps + 1), |cell| (cell.x, cell.y))
            }
        })
    })
}
