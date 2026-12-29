# Strictly additive weighted A*, reachable, flow_to, and Heuristic tests for id-pathfinding (Refs #5199).
import routes.GridPath
import routes.Heuristic

GridPathFlow0716z := {}.{}

cell : U64, U64 -> GridPath.Cell
cell = |x, y| { x, y }

# Weighted Dijkstra (cheapest) and A* (cheapest_astar) agree on optimal detour cost around high-cost center.
expect {
    bounds : GridPath.Bounds
    bounds = { columns: 3, rows: 3 }
    # Row 0: 1, 1, 1 | Row 1: 1, 50, 1 | Row 2: 1, 1, 1
    costs : List(U64)
    costs = [1, 1, 1, 1, 50, 1, 1, 1, 1]
    match (
        GridPath.cheapest(bounds, cell(0, 0), cell(2, 2), 32, costs),
        GridPath.cheapest_astar(bounds, cell(0, 0), cell(2, 2), 32, costs),
    ) {
        (Ok(dijkstra), Ok(astar)) =>
            dijkstra.cost == 4
                and astar.cost == 4
                and List.len(dijkstra.cells) == 5
                and List.len(astar.cells) == 5
        _ => Bool.False
    }
}

# Reachable respects cost ceiling and blocked cells (cost 0).
expect {
    bounds : GridPath.Bounds
    bounds = { columns: 3, rows: 2 }
    # Row 0: 1, 2, 10 | Row 1: 0, 2, 1
    costs : List(U64)
    costs = [1, 2, 10, 0, 2, 1]
    match GridPath.reachable(bounds, cell(0, 0), 4, 16, costs) {
        Ok(reached) => List.len(reached) == 3
        Err(_) => Bool.False
    }
}

# Reverse flow field marks goal with cost 0 / AtGoal and rejects a blocked goal.
expect {
    bounds : GridPath.Bounds
    bounds = { columns: 2, rows: 2 }
    costs : List(U64)
    costs = [1, 1, 1, 1]
    blocked : List(U64)
    blocked = [1, 1, 1, 0]
    match (
        GridPath.flow_to(bounds, cell(1, 1), 16, costs),
        GridPath.flow_to(bounds, cell(1, 1), 16, blocked),
    ) {
        (Ok(flows), Err(GridPath.WeightedFailure.BlockedEndpoint)) =>
            List.len(flows) == 4
                and List.any(flows, |f|
                    f.cell.x == 1
                        and f.cell.y == 1
                        and f.cost == 0
                        and match f.step {
                            GridPath.Direction.AtGoal => Bool.True
                            _ => Bool.False
                        }
                )
        _ => Bool.False
    }
}

# Heuristic symmetry, identity-zero, scaling, and 4-way vs 8-way adjacency invariants.
expect {
    a = { x: 2.U64, y: 5.U64 }
    b = { x: 6.U64, y: 2.U64 }
    Heuristic.abs_diff(2, 6) == 4
        and Heuristic.manhattan(a, a) == 0
        and Heuristic.manhattan(a, b) == Heuristic.manhattan(b, a)
        and Heuristic.manhattan(a, b) == 7
        and Heuristic.chebyshev(a, b) == 4
        and Heuristic.octile_scaled(a, b) == 52
        and Heuristic.squared_euclidean(a, b) == 25
        and Heuristic.weighted_manhattan(a, b, 3) == 21
        and Heuristic.is_adjacent_4({ x: 3, y: 3 }, { x: 3, y: 4 })
        and !Heuristic.is_adjacent_4({ x: 3, y: 3 }, { x: 4, y: 4 })
        and Heuristic.is_adjacent_8({ x: 3, y: 3 }, { x: 4, y: 4 })
        and !Heuristic.is_adjacent_8({ x: 3, y: 3 }, { x: 3, y: 3 })
}
