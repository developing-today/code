## Pure admissible 2D integer grid heuristics for A* and multi-target pathfinding.
Heuristic := {}.{
    Cell : {
        x : U64,
        y : U64,
    }

    ## Unsigned absolute difference `|a - b|`.
    abs_diff : U64, U64 -> U64
    abs_diff = |a, b| {
        if a >= b {
            a - b
        } else {
            b - a
        }
    }

    ## 4-neighbor Manhattan (L1) distance `|dx| + |dy|`.
    manhattan : Cell, Cell -> U64
    manhattan = |a, b| abs_diff(a.x, b.x) + abs_diff(a.y, b.y)

    ## 8-neighbor Chebyshev (L-infinity) distance `max(|dx|, |dy|)`.
    chebyshev : Cell, Cell -> U64
    chebyshev = |a, b| {
        dx = abs_diff(a.x, b.x)
        dy = abs_diff(a.y, b.y)
        if dx >= dy { dx } else { dy }
    }

    ## Integer-scaled octile distance (`10` per cardinal step, `14` per diagonal step).
    octile_scaled : Cell, Cell -> U64
    octile_scaled = |a, b| {
        dx = abs_diff(a.x, b.x)
        dy = abs_diff(a.y, b.y)
        if dx >= dy {
            14 * dy + 10 * (dx - dy)
        } else {
            14 * dx + 10 * (dy - dx)
        }
    }

    ## Squared Euclidean distance `dx^2 + dy^2` for overflow-safe tie-breaking.
    squared_euclidean : Cell, Cell -> U64
    squared_euclidean = |a, b| {
        dx = abs_diff(a.x, b.x)
        dy = abs_diff(a.y, b.y)
        dx * dx + dy * dy
    }

    ## Weighted Manhattan heuristic scaled by minimum step cost `min_step_cost`.
    weighted_manhattan : Cell, Cell, U64 -> U64
    weighted_manhattan = |a, b, min_step_cost| manhattan(a, b) * min_step_cost

    ## True when `a` and `b` share a cardinal edge (Manhattan distance == 1).
    is_adjacent_4 : Cell, Cell -> Bool
    is_adjacent_4 = |a, b| manhattan(a, b) == 1

    ## True when `a` and `b` are distinct 8-way neighbors (Chebyshev distance == 1).
    is_adjacent_8 : Cell, Cell -> Bool
    is_adjacent_8 = |a, b| chebyshev(a, b) == 1
}

expect Heuristic.abs_diff(10, 3) == 7
expect Heuristic.abs_diff(3, 10) == 7
expect Heuristic.manhattan({ x: 1, y: 2 }, { x: 4, y: 6 }) == 7
expect Heuristic.chebyshev({ x: 1, y: 2 }, { x: 4, y: 6 }) == 4
expect Heuristic.octile_scaled({ x: 0, y: 0 }, { x: 3, y: 2 }) == 38
expect Heuristic.octile_scaled({ x: 3, y: 2 }, { x: 0, y: 0 }) == 38
expect Heuristic.squared_euclidean({ x: 1, y: 2 }, { x: 4, y: 6 }) == 25
expect Heuristic.weighted_manhattan({ x: 0, y: 0 }, { x: 2, y: 3 }, 4) == 20
expect Heuristic.is_adjacent_4({ x: 2, y: 2 }, { x: 2, y: 3 })
expect !Heuristic.is_adjacent_4({ x: 2, y: 2 }, { x: 3, y: 3 })
expect Heuristic.is_adjacent_8({ x: 2, y: 2 }, { x: 3, y: 3 })
expect !Heuristic.is_adjacent_8({ x: 2, y: 2 }, { x: 2, y: 2 })
