import routes.Heuristic
import routes.GridPath

Consumer := {}.{}

at : U64, U64 -> GridPath.Cell
at = |x, y| { x, y }

bounds = { columns: 3, rows: 3 }

coords : List(GridPath.Cell) -> List((U64, U64))
coords = |cells| List.map(cells, |p| (p.x, p.y))

middle_open : GridPath.Cell -> Bool
middle_open = |p| p.x != 1 or p.y != 1

expect match GridPath.shortest(bounds, at(0, 1), at(2, 1), 9, middle_open) {
    Ok(path) => coords(path) == [(0, 1), (0, 0), (1, 0), (2, 0), (2, 1)]
    _ => Bool.False
}

expect {
    line = { columns: 4, rows: 1 }
    match (
        GridPath.shortest(line, at(0, 0), at(3, 0), 3, |_| Bool.True),
        GridPath.shortest(line, at(0, 0), at(3, 0), 4, |_| Bool.True),
        GridPath.shortest(line, at(1, 0), at(1, 0), 1, |_| Bool.True),
    ) {
        (Err(GridPath.Failure.SearchLimit), Ok(full), Ok(single)) =>
            coords(full) == [(0, 0), (1, 0), (2, 0), (3, 0)] and coords(single) == [(1, 0)]
        _ => Bool.False
    }
}

wall_open : GridPath.Cell -> Bool
wall_open = |p| p.x != 1

expect match (
    GridPath.shortest(bounds, at(0, 1), at(2, 1), 9, wall_open),
    GridPath.shortest(bounds, at(0, 1), at(1, 1), 9, middle_open),
    GridPath.shortest(bounds, at(3, 0), at(0, 0), 9, |_| Bool.True),
    GridPath.shortest({ columns: 64, rows: 65 }, at(0, 0), at(0, 0), 9, |_| Bool.True),
) {
    (Err(GridPath.Failure.Unreachable), Err(GridPath.Failure.BlockedEndpoint),
        Err(GridPath.Failure.Outside), Err(GridPath.Failure.InvalidBounds)) => Bool.True
    _ => Bool.False
}

delta : U64, U64 -> U64
delta = |a, b| if a >= b { a - b } else { b - a }

expect {
    tiles = List.map_with_index(List.repeat(0.U64, 9), |_, i| at(i % 3, i / 3))
    List.all(tiles, |a| List.all(tiles, |b| match GridPath.shortest(bounds, a, b, 9, |_| Bool.True) {
        Ok(path) => List.len(path) == 1 + delta(a.x, b.x) + delta(a.y, b.y)
        _ => Bool.False
    }))
}

expect match GridPath.cheapest(bounds, at(0, 1), at(2, 1), 9, [1, 1, 1, 1, 20, 1, 1, 1, 1]) {
    Ok(route) => route.cost == 4 and coords(route.cells) == [(0, 1), (0, 0), (1, 0), (2, 0), (2, 1)]
    Err(_) => Bool.False
}

expect {
    line = { columns: 4, rows: 1 }
    match (
        GridPath.cheapest(line, at(0, 0), at(3, 0), 3, [65_535, 2, 3, 4]),
        GridPath.cheapest(line, at(0, 0), at(3, 0), 4, [65_535, 2, 3, 4]),
        GridPath.cheapest(line, at(0, 0), at(0, 0), 1, [65_535, 2, 3, 4]),
    ) {
        (Err(GridPath.WeightedFailure.SearchLimit), Ok(full), Ok(stay)) =>
            full.cost == 9 and coords(full.cells) == [(0, 0), (1, 0), (2, 0), (3, 0)]
            and stay.cost == 0 and coords(stay.cells) == [(0, 0)]
        _ => Bool.False
    }
}

expect {
    line = { columns: 3, rows: 1 }
    match (
        GridPath.cheapest(line, at(0, 0), at(2, 0), 3, [1, 0, 1]),
        GridPath.cheapest(line, at(0, 0), at(2, 0), 3, [1, 1, 0]),
        GridPath.cheapest(line, at(0, 0), at(2, 0), 3, [1, 1, 65_536]),
        GridPath.cheapest(line, at(0, 0), at(2, 0), 3, [1, 1]),
    ) {
        (Err(GridPath.WeightedFailure.Unreachable), Err(GridPath.WeightedFailure.BlockedEndpoint),
         Err(GridPath.WeightedFailure.InvalidCosts), Err(GridPath.WeightedFailure.InvalidCosts)) => Bool.True
        _ => Bool.False
    }
}

# Positive entry costs cannot improve a path by adding a cycle. From one
# corner of a 2x2 square to its opposite corner, the only simple cardinal
# paths go through the east or south cell. Compare those directly,
# without using the search, position, parent, or neighbor helpers.
weighted_square_matches : U64, U64, U64, U64 -> Bool
weighted_square_matches = |start_fee, east_fee, south_fee, goal_fee| {
    actual = GridPath.cheapest({ columns: 2, rows: 2 }, at(0, 0), at(1, 1), 4, [start_fee, east_fee, south_fee, goal_fee])
    if start_fee == 0 or goal_fee == 0 {
        match actual {
            Err(GridPath.WeightedFailure.BlockedEndpoint) => Bool.True
            _ => Bool.False
        }
    } else if east_fee == 0 and south_fee == 0 {
        match actual {
            Err(GridPath.WeightedFailure.Unreachable) => Bool.True
            _ => Bool.False
        }
    } else {
        east_wins = east_fee != 0 and (south_fee == 0 or east_fee <= south_fee)
        match actual {
            Ok(route) =>
                if east_wins {
                    route.cost == east_fee + goal_fee and coords(route.cells) == [(0, 0), (1, 0), (1, 1)]
                } else {
                    route.cost == south_fee + goal_fee and coords(route.cells) == [(0, 0), (0, 1), (1, 1)]
                }
            Err(_) => Bool.False
        }
    }
}

expect {
    fees = [0.U64, 1, 2, 7]
    List.all(fees, |start_fee|
        List.all(fees, |east_fee|
            List.all(fees, |south_fee|
                List.all(fees, |goal_fee| weighted_square_matches(start_fee, east_fee, south_fee, goal_fee))
            )
        )
    )
}

reach_bounds : GridPath.Bounds
reach_bounds = { columns: 3, rows: 2 }
reach_start : GridPath.Cell
reach_start = { x: 0, y: 0 }
reach_costs : List(U64)
reach_costs = [1, 1, 4, 1, 0, 1]

reach_is : U64, U64, List((U64, U64, U64)) -> Bool
reach_is = |ceiling, limit, expected| match GridPath.reachable(reach_bounds, reach_start, ceiling, limit, reach_costs) {
    Err(_) => Bool.False
    Ok(cells) => List.map(cells, |item| (item.cell.x, item.cell.y, item.cost)) == expected
}

expect reach_is(0, 1, [(0, 0, 0)])
expect reach_is(1, 3, [(0, 0, 0), (1, 0, 1), (0, 1, 1)])
expect reach_is(4, 3, [(0, 0, 0), (1, 0, 1), (0, 1, 1)])
expect reach_is(6, 5, [(0, 0, 0), (1, 0, 1), (0, 1, 1), (2, 0, 5), (2, 1, 6)])
expect match GridPath.reachable(reach_bounds, reach_start, 6, 3, reach_costs) {
    Err(GridPath.WeightedFailure.SearchLimit) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable(reach_bounds, reach_start, 0, 0, reach_costs) {
    Err(GridPath.WeightedFailure.SearchLimit) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable(reach_bounds, { x: 1, y: 1 }, 6, 5, reach_costs) {
    Err(GridPath.WeightedFailure.BlockedEndpoint) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable(reach_bounds, { x: 3, y: 0 }, 6, 5, reach_costs) {
    Err(GridPath.WeightedFailure.Outside) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable(reach_bounds, reach_start, 6, 5, [1, 1]) {
    Err(GridPath.WeightedFailure.InvalidCosts) => Bool.True
    _ => Bool.False
}
expect match GridPath.reachable({ columns: 257, rows: 1 }, reach_start, 6, 5, reach_costs) {
    Err(GridPath.WeightedFailure.InvalidBounds) => Bool.True
    _ => Bool.False
}

line_bounds : GridPath.Bounds
line_bounds = { columns: 3, rows: 1 }
line_goal : GridPath.Cell
line_goal = { x: 2, y: 0 }

step_is : List(GridPath.Flow), U64, U64, U64, U64, U64 -> Bool
step_is = |flow, x, y, cost, nx, ny| match List.get(List.keep_if(flow, |f| f.cell.x == x and f.cell.y == y), 0) {
    Err(_) => Bool.False
    Ok(item) => match item.step {
        GridPath.Direction.Toward(next) => item.cost == cost and next.x == nx and next.y == ny
        _ => Bool.False
    }
}

expect match GridPath.flow_to(line_bounds, line_goal, 3, [9, 2, 7]) {
    Ok(flow) => List.map(flow, |f| (f.cell.x, f.cost)) == [(2, 0), (1, 7), (0, 9)]
    _ => Bool.False
}
expect match GridPath.flow_to(line_bounds, line_goal, 3, [9, 2, 7]) {
    Ok(flow) => step_is(flow, 0, 0, 9, 1, 0) and step_is(flow, 1, 0, 7, 2, 0)
    _ => Bool.False
}
expect match GridPath.flow_to(line_bounds, line_goal, 1, [9, 0, 7]) {
    Ok(flow) => match List.get(flow, 0) {
        Ok(item) => match item.step {
            GridPath.Direction.AtGoal => List.len(flow) == 1 and item.cell.x == 2 and item.cost == 0
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}
expect match GridPath.flow_to({ columns: 2, rows: 2 }, { x: 1, y: 1 }, 4, [1, 1, 1, 1]) {
    Ok(flow) => step_is(flow, 0, 0, 2, 1, 0)
    _ => Bool.False
}
expect match GridPath.flow_to(line_bounds, line_goal, 2, [9, 2, 7]) {
    Err(GridPath.WeightedFailure.SearchLimit) => Bool.True
    _ => Bool.False
}
expect match GridPath.flow_to(line_bounds, line_goal, 0, [9, 0, 7]) {
    Err(GridPath.WeightedFailure.SearchLimit) => Bool.True
    _ => Bool.False
}
expect match GridPath.flow_to(line_bounds, line_goal, 3, [9, 2, 0]) {
    Err(GridPath.WeightedFailure.BlockedEndpoint) => Bool.True
    _ => Bool.False
}
expect match GridPath.flow_to(line_bounds, { x: 3, y: 0 }, 3, [9, 2, 7]) {
    Err(GridPath.WeightedFailure.Outside) => Bool.True
    _ => Bool.False
}
expect match GridPath.flow_to(line_bounds, line_goal, 3, [9, 2, 65536]) {
    Err(GridPath.WeightedFailure.InvalidCosts) => Bool.True
    _ => Bool.False
}
expect match GridPath.flow_to({ columns: 3, rows: 0 }, line_goal, 3, [9, 2, 7]) {
    Err(GridPath.WeightedFailure.InvalidBounds) => Bool.True
    _ => Bool.False
}

expect {
    route_test_bounds = { columns: 2, rows: 2 }
    a = { x: 0, y: 0 }
    b = { x: 1, y: 0 }
    c = { x: 1, y: 1 }
    fees = [9.U64, 2, 0, 7]
    match (
        GridPath.route_cost(route_test_bounds, [a], fees),
        GridPath.route_cost(route_test_bounds, [a, b, a, b, c], fees),
        GridPath.route_cost(route_test_bounds, [a, c], fees),
        GridPath.route_cost(route_test_bounds, [a, { x: 0, y: 1 }], fees),
        GridPath.route_cost(route_test_bounds, [a, { x: 2, y: 0 }], fees),
    ) {
        (Ok(0), Ok(20), Err(GridPath.RouteCostFailure.NonCardinal), Err(GridPath.RouteCostFailure.Blocked),
            Err(GridPath.RouteCostFailure.Outside)) => Bool.True
        _ => Bool.False
    }
}

expect match (
    GridPath.route_cost({ columns: 1, rows: 1 }, [], [1]),
    GridPath.route_cost({ columns: 1, rows: 1 }, List.repeat({ x: 0, y: 0 }, 257), [1]),
    GridPath.route_cost({ columns: 1, rows: 1 }, [{ x: 0, y: 0 }], [65536]),
    GridPath.route_cost({ columns: 0, rows: 1 }, [{ x: 0, y: 0 }], []),
) {
    (Err(GridPath.RouteCostFailure.InvalidRouteLength), Err(GridPath.RouteCostFailure.InvalidRouteLength),
        Err(GridPath.RouteCostFailure.InvalidCosts), Err(GridPath.RouteCostFailure.InvalidBounds)) => Bool.True
    _ => Bool.False
}

reach_matches_point_search : List(U64), GridPath.Cell, U64 -> Bool
reach_matches_point_search = |costs, origin_cell, ceiling| {
    grid : GridPath.Bounds
    grid = { columns: 3, rows: 3 }
    destinations = List.map_with_index(List.repeat(Bool.True, 9), |_, i| at(i % 3, i / 3))
    match GridPath.reachable(grid, origin_cell, ceiling, 9, costs) {
        Err(_) => Bool.False
        Ok(field) => {
            agrees = List.all(destinations, |destination| {
                entries = List.keep_if(field, |entry| entry.cell.x == destination.x and entry.cell.y == destination.y)
                match GridPath.cheapest(grid, origin_cell, destination, 9, costs) {
                    Ok(path) => if path.cost > ceiling { List.is_empty(entries) }
                        else match entries {
                            [entry] => entry.cost == path.cost
                            _ => Bool.False
                        }
                    Err(GridPath.WeightedFailure.BlockedEndpoint) | Err(GridPath.WeightedFailure.Unreachable) =>
                        List.is_empty(entries)
                    _ => Bool.False
                }
            })
            count = List.len(field)
            count > 0 and agrees and match GridPath.reachable(grid, origin_cell, ceiling, count - 1, costs) {
                Err(GridPath.WeightedFailure.SearchLimit) => Bool.True
                _ => Bool.False
            }
        }
    }
}

expect {
    fee_cases = [
        [1.U64, 1, 1, 1, 1, 1, 1, 1, 1],
        [1.U64, 7, 2, 0, 0, 3, 1, 4, 2],
        [5.U64, 0, 2, 0, 0, 3, 1, 4, 2],
        [65_535.U64, 1, 0, 65_535, 8, 2, 3, 0, 1],
    ]
    List.all(fee_cases, |costs| List.all([at(0, 0), at(2, 2)], |origin_cell|
        List.all([0.U64, 1, 2, 3, 7, 12, 65_534, 65_535, 65_536, 600_000], |ceiling|
            reach_matches_point_search(costs, origin_cell, ceiling))))
}

# A maximal legal walk still prices every entry exactly, including at the
# highest entry cost; a one-unit shortfall leaves the last cell out.
expect {
    bounds_at_cap = { columns: 256, rows: 1 }
    at_cap = List.map_with_index(List.repeat(Bool.True, 256), |_, index| { x: index, y: 0.U64 })
    costs_at_cap = List.repeat(65535.U64, 256)
    match (
        GridPath.route_cost(bounds_at_cap, at_cap, costs_at_cap),
        GridPath.route_prefix(bounds_at_cap, at_cap, costs_at_cap, 16_711_425),
        GridPath.route_prefix(bounds_at_cap, at_cap, costs_at_cap, 16_711_424),
    ) {
        (Ok(total), Ok(full), Ok(short)) =>
            total == 16_711_425 and full.cost == total
                and List.map(full.cells, |cell| cell.x) == List.map(at_cap, |cell| cell.x)
                and List.all(full.cells, |cell| cell.y == 0)
                and short.cost == 16_645_890
                and List.map(short.cells, |cell| cell.x) == List.map(List.take_first(at_cap, 255), |cell| cell.x)
                and List.all(short.cells, |cell| cell.y == 0)
        _ => Bool.False
    }
}

# Report one extra point needed for the next step, not all omitted steps.
expect {
    walk_bounds = { columns: 4, rows: 1 }
    walk = [{ x: 0, y: 0 }, { x: 1, y: 0 }, { x: 2, y: 0 }, { x: 3, y: 0 }]
    match (
        GridPath.walk_budget(walk_bounds, walk, [9, 2, 7, 1], 8),
        GridPath.walk_budget(walk_bounds, walk, [9, 2, 7, 1], 12),
        GridPath.walk_budget(walk_bounds, walk, [9, 2, 7, 0], 0),
    ) {
        (Ok(partial), Ok(full), Err(GridPath.RouteCostFailure.Blocked)) => match (partial.stop, full.stop) {
            (GridPath.WalkStop.NeedMore(1), GridPath.WalkStop.Fits) =>
                partial.remaining == 6 and partial.affordable.cost == 2 and List.len(partial.affordable.cells) == 2
                    and full.remaining == 2 and full.affordable.cost == 10 and List.len(full.affordable.cells) == 4
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect Heuristic.manhattan({ x: 4, y: 1 }, { x: 1, y: 5 }) == 7
    and Heuristic.chebyshev({ x: 4, y: 1 }, { x: 1, y: 5 }) == 4
