import routes.GridPath

GridPathEdge1925z := {}.{}

cell : U64, U64 -> GridPath.Cell
cell = |x, y| { x, y }

# Geometry primitives: bounds checks, cell counts, Manhattan distance, adjacency, and step count.
expect {
    bounds : GridPath.Bounds
    bounds = { columns: 4, rows: 3 }
    GridPath.cell_count(bounds) == 12
        and GridPath.in_bounds(bounds, cell(0, 0))
        and GridPath.in_bounds(bounds, cell(3, 2))
        and !GridPath.in_bounds(bounds, cell(4, 0))
        and !GridPath.in_bounds(bounds, cell(0, 3))
        and GridPath.manhattan_distance(cell(1, 2), cell(4, 0)) == 5
        and GridPath.is_cardinal_adjacent(cell(2, 1), cell(2, 2))
        and !GridPath.is_cardinal_adjacent(cell(2, 1), cell(3, 2))
        and !GridPath.is_cardinal_adjacent(cell(2, 1), cell(2, 1))
        and GridPath.step_count([]) == 0
        and GridPath.step_count([cell(0, 0)]) == 0
        and GridPath.step_count([cell(0, 0), cell(1, 0), cell(1, 1)]) == 2
}

# Unweighted shortest path boundary failures and trivial zero-step path.
expect {
    open = |_| Bool.True
    bounds : GridPath.Bounds
    bounds = { columns: 3, rows: 3 }
    match (
        GridPath.shortest({ columns: 0, rows: 3 }, cell(0, 0), cell(0, 0), 9, open),
        GridPath.shortest(bounds, cell(3, 0), cell(0, 0), 9, open),
        GridPath.shortest(bounds, cell(0, 0), cell(2, 2), 9, |c| c.x != 2 or c.y != 2),
        GridPath.shortest(bounds, cell(0, 0), cell(2, 2), 1, open),
        GridPath.shortest(bounds, cell(0, 0), cell(2, 0), 9, |c| c.x != 1),
        GridPath.shortest(bounds, cell(1, 1), cell(1, 1), 1, open),
    ) {
        (
            Err(GridPath.Failure.InvalidBounds),
            Err(GridPath.Failure.Outside),
            Err(GridPath.Failure.BlockedEndpoint),
            Err(GridPath.Failure.SearchLimit),
            Err(GridPath.Failure.Unreachable),
            Ok(trivial),
        ) => List.len(trivial) == 1 and GridPath.step_count(trivial) == 0
        _ => Bool.False
    }
}

# Route cost, prefix truncation, and walk_budget exact-fit vs shortfall reporting.
expect {
    bounds : GridPath.Bounds
    bounds = { columns: 4, rows: 1 }
    costs = [1.U64, 3, 5, 2]
    walk = [cell(0, 0), cell(1, 0), cell(2, 0), cell(3, 0)]
    match (
        GridPath.route_cost(bounds, walk, costs),
        GridPath.walk_budget(bounds, walk, costs, 10),
        GridPath.walk_budget(bounds, walk, costs, 5),
        GridPath.walk_budget(bounds, walk, costs, 0),
    ) {
        (Ok(10), Ok(fits), Ok(partial), Ok(zero_budget)) =>
            GridPath.walk_fits_budget(fits)
                and GridPath.budget_shortfall(fits) == 0
                and fits.remaining == 0
                and !GridPath.walk_fits_budget(partial)
                and partial.affordable.cost == 3
                and List.len(partial.affordable.cells) == 2
                and partial.remaining == 2
                and GridPath.budget_shortfall(partial) == 3
                and !GridPath.walk_fits_budget(zero_budget)
                and zero_budget.affordable.cost == 0
                and List.len(zero_budget.affordable.cells) == 1
                and GridPath.budget_shortfall(zero_budget) == 3
        _ => Bool.False
    }
}

# Flow field routing agrees with both Dijkstra (cheapest) and A* (cheapest_astar) around an obstacle.
expect {
    bounds : GridPath.Bounds
    bounds = { columns: 3, rows: 3 }
    costs = [
        1.U64, 0, 1,
        1, 0, 1,
        2, 2, 1,
    ]
    start = cell(0, 0)
    goal = cell(2, 0)
    match (
        GridPath.cheapest(bounds, start, goal, 9, costs),
        GridPath.cheapest_astar(bounds, start, goal, 9, costs),
        GridPath.flow_to(bounds, goal, 9, costs),
    ) {
        (Ok(dijkstra), Ok(astar), Ok(flow)) =>
            match GridPath.route_from_flow(bounds, start, 9, flow) {
                Ok(from_flow) =>
                    dijkstra.cost == 8
                        and astar.cost == 8
                        and from_flow.cost == 8
                        and List.len(from_flow.cells) == 7
                _ => Bool.False
            }
        _ => Bool.False
    }
}
