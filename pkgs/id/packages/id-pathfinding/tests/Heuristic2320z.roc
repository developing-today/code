import routes.Heuristic

## Public package regression tests for `routes.Heuristic`.
Heuristic2320z := {}.{}

cell : U64, U64 -> Heuristic.Cell
cell = |x, y| { x, y }

## Symmetry and zero-distance identity across all metrics.
expect {
    a = cell(3, 11)
    b = cell(10, 4)
    Heuristic.abs_diff(3, 10) == Heuristic.abs_diff(10, 3)
        and Heuristic.abs_diff(7, 7) == 0
        and Heuristic.manhattan(a, a) == 0
        and Heuristic.chebyshev(a, a) == 0
        and Heuristic.octile_scaled(a, a) == 0
        and Heuristic.squared_euclidean(a, a) == 0
        and Heuristic.manhattan(a, b) == Heuristic.manhattan(b, a)
        and Heuristic.chebyshev(a, b) == Heuristic.chebyshev(b, a)
        and Heuristic.octile_scaled(a, b) == Heuristic.octile_scaled(b, a)
        and Heuristic.squared_euclidean(a, b) == Heuristic.squared_euclidean(b, a)
}

## Cardinal, diagonal, and asymmetric octile/Euclidean values.
expect {
    origin = cell(0, 0)
    cardinal = cell(0, 5)
    diag = cell(4, 4)
    knight = cell(2, 5)
    Heuristic.manhattan(origin, cardinal) == 5
        and Heuristic.chebyshev(origin, cardinal) == 5
        and Heuristic.octile_scaled(origin, cardinal) == 50
        and Heuristic.octile_scaled(origin, diag) == 56
        and Heuristic.octile_scaled(origin, knight) == 58
        and Heuristic.squared_euclidean(origin, knight) == 29
        and Heuristic.weighted_manhattan(origin, knight, 0) == 0
        and Heuristic.weighted_manhattan(origin, knight, 3) == 21
}

## Admissibility ordering: `chebyshev <= manhattan` and `10 * chebyshev <= octile_scaled <= 10 * manhattan`.
expect {
    p = cell(5, 2)
    q = cell(12, 6)
    ch = Heuristic.chebyshev(p, q)
    mh = Heuristic.manhattan(p, q)
    oc = Heuristic.octile_scaled(p, q)
    ch == 7 and mh == 11 and oc == 86
        and ch <= mh
        and 10 * ch <= oc
        and oc <= 10 * mh
}

## 4-neighbor vs 8-neighbor adjacency around a center cell.
expect {
    c = cell(5, 5)
    Heuristic.is_adjacent_4(c, cell(5, 4))
        and Heuristic.is_adjacent_4(c, cell(6, 5))
        and !Heuristic.is_adjacent_4(c, c)
        and !Heuristic.is_adjacent_4(c, cell(6, 6))
        and !Heuristic.is_adjacent_4(c, cell(7, 5))
        and Heuristic.is_adjacent_8(c, cell(5, 4))
        and Heuristic.is_adjacent_8(c, cell(4, 4))
        and Heuristic.is_adjacent_8(c, cell(6, 6))
        and !Heuristic.is_adjacent_8(c, c)
        and !Heuristic.is_adjacent_8(c, cell(7, 6))
}
