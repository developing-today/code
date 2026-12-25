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

shape_test_gap : U64, U64 -> U64
shape_test_gap = |left, right| if left >= right { left - right } else { right - left }

shape_oracle_matches : GridLine.Bounds, GridLine.Cell, U64, FieldOfView.Shape -> Bool
shape_oracle_matches = |shape_grid, shape_origin, shape_radius, selected_shape| {
    all_points = List.map_with_index(List.repeat(Bool.True, shape_grid.columns * shape_grid.rows), |_, i|
        at(i % shape_grid.columns, i / shape_grid.columns))
    shape_expected = List.keep_if(all_points, |point| {
        dx = shape_test_gap(point.x, shape_origin.x)
        dy = shape_test_gap(point.y, shape_origin.y)
        match selected_shape {
            FieldOfView.Shape.Square => dx <= shape_radius and dy <= shape_radius
            FieldOfView.Shape.Diamond => dx + dy <= shape_radius
        }
    })
    expected_budget = List.fold(shape_expected, 0.U64, |total, point| {
        dx = shape_test_gap(point.x, shape_origin.x)
        dy = shape_test_gap(point.y, shape_origin.y)
        total + 1 + (if dx >= dy { dx } else { dy })
    })
    match (
        FieldOfView.trace_budget_shape(shape_grid, shape_origin, shape_radius, selected_shape),
        FieldOfView.scan_shape(shape_grid, shape_origin, shape_radius, selected_shape, expected_budget, |_| Bool.False),
        FieldOfView.scan_shape(shape_grid, shape_origin, shape_radius, selected_shape, expected_budget - 1, |_| Bool.False),
    ) {
        (Ok(estimate), Ok(result), Err(FieldOfView.Failure.OverTraceBudget)) =>
            estimate == expected_budget and result.trace_cells == expected_budget and coords(result.visible) == coords(shape_expected)
        _ => Bool.False
    }
}

expect {
    shape_grids = [{ columns: 1.U64, rows: 1.U64 }, { columns: 3, rows: 2 }, { columns: 5, rows: 4 }]
    List.all(shape_grids, |shape_grid| {
        shape_origins = List.map_with_index(List.repeat(Bool.True, shape_grid.columns * shape_grid.rows), |_, i|
            at(i % shape_grid.columns, i / shape_grid.columns))
        List.all(shape_origins, |shape_origin| List.all([0.U64, 1, 2, 3, 16], |shape_radius|
            List.all([FieldOfView.Shape.Diamond, FieldOfView.Shape.Square], |selected_shape|
                shape_oracle_matches(shape_grid, shape_origin, shape_radius, selected_shape))))
    })
}

expect {
    mixed_group_grid = { columns: 3, rows: 3 }
    mixed_group_center = { x: 1, y: 1 }
    mixed_group_observers : List(FieldOfView.ShapedObserver)
    mixed_group_observers = [
        { cell: mixed_group_center, radius: 1, shape: FieldOfView.Shape.Square },
        { cell: mixed_group_center, radius: 1, shape: FieldOfView.Shape.Diamond },
    ]
    match (
        FieldOfView.trace_budget_many_shapes(mixed_group_grid, mixed_group_observers),
        FieldOfView.scan_many_shapes(mixed_group_grid, mixed_group_observers, 26, |_| Bool.False),
        FieldOfView.scan_many_shapes(mixed_group_grid, mixed_group_observers, 25, |_| Bool.False),
        FieldOfView.scan_many_shapes(mixed_group_grid, [], 0, |_| Bool.False),
    ) {
        (Ok(26), Ok(mixed_group_result), Err(FieldOfView.GroupFailure.Scan(FieldOfView.Failure.OverTraceBudget)), Ok(empty_group)) =>
            mixed_group_result.trace_cells == 26 and List.len(mixed_group_result.visible) == 9
            and empty_group.trace_cells == 0 and List.len(empty_group.visible) == 0
        _ => Bool.False
    }
}

mixed_group_parity : GridLine.Cell, GridLine.Cell, Bool -> Bool
mixed_group_parity = |first_origin, second_origin, blockers| {
    parity_grid = { columns: 3, rows: 3 }
    parity_opacity = |point| blockers and point.x == 1 and point.y == 1
    parity_first : FieldOfView.ShapedObserver
    parity_first = { cell: first_origin, radius: 1, shape: FieldOfView.Shape.Diamond }
    parity_second : FieldOfView.ShapedObserver
    parity_second = { cell: second_origin, radius: 2, shape: FieldOfView.Shape.Square }
    match (
        FieldOfView.scan_shape(parity_grid, first_origin, 1, FieldOfView.Shape.Diamond, 100, parity_opacity),
        FieldOfView.scan_shape(parity_grid, second_origin, 2, FieldOfView.Shape.Square, 100, parity_opacity),
    ) {
        (Ok(individual_first), Ok(individual_second)) => {
            expected_budget = individual_first.trace_cells + individual_second.trace_cells
            row_major_points = List.map_with_index(List.repeat(Bool.True, 9), |_, i| (i % 3, i / 3))
            both_visible = List.concat(coords(individual_first.visible), coords(individual_second.visible))
            expected_union = List.keep_if(row_major_points, |candidate| List.any(both_visible, |visible_pos| visible_pos == candidate))
            match (
                FieldOfView.trace_budget_many_shapes(parity_grid, [parity_first, parity_second]),
                FieldOfView.scan_many_shapes(parity_grid, [parity_first, parity_second], expected_budget, parity_opacity),
                FieldOfView.scan_many_shapes(parity_grid, [parity_second, parity_first], expected_budget, parity_opacity),
            ) {
                (Ok(estimate), Ok(ordered_union), Ok(reversed_union)) => estimate == expected_budget
                    and ordered_union.trace_cells == expected_budget and reversed_union.trace_cells == expected_budget
                    and coords(ordered_union.visible) == expected_union and coords(reversed_union.visible) == expected_union
                _ => Bool.False
            }
        }
        _ => Bool.False
    }
}

expect {
    all_group_origins = List.map_with_index(List.repeat(Bool.True, 9), |_, i| at(i % 3, i / 3))
    List.all(all_group_origins, |first_origin| List.all(all_group_origins, |second_origin|
        mixed_group_parity(first_origin, second_origin, Bool.False)
            and mixed_group_parity(first_origin, second_origin, Bool.True)))
}

# Overlapping footprints deduplicate visible cells, not trace cost,
# including when the shaped group reaches all 16 observer slots.
expect {
    group_bounds = { columns: 3, rows: 3 }
    square_eye : FieldOfView.ShapedObserver
    square_eye = { cell: { x: 1, y: 1 }, radius: 1, shape: FieldOfView.Shape.Square }
    diamond_eye : FieldOfView.ShapedObserver
    diamond_eye = { ..square_eye, shape: FieldOfView.Shape.Diamond }
    max_group = List.concat(List.repeat(square_eye, 8), List.repeat(diamond_eye, 8))
    match (
        FieldOfView.trace_budget_many_shapes(group_bounds, max_group),
        FieldOfView.scan_many_shapes(group_bounds, max_group, 208, |_| Bool.False),
        FieldOfView.scan_many_shapes(group_bounds, max_group, 207, |_| crash "budget checked before visibility"),
        FieldOfView.trace_budget_many_shapes(group_bounds, List.append(max_group, square_eye)),
    ) {
        (Ok(208), Ok(result), Err(FieldOfView.GroupFailure.Scan(FieldOfView.Failure.OverTraceBudget)),
            Err(FieldOfView.GroupFailure.TooManyObservers)) =>
            result.trace_cells == 208 and List.len(result.visible) == 9
        _ => Bool.False
    }
}

expect FieldOfView.max_radius == 16 and FieldOfView.max_observers == 16

expect match FieldOfView.scan(bounds, at(1, 1), 1, 9, |_| Bool.False) {
    Ok(center) =>
        FieldOfView.visible_count(center) == 5
            and FieldOfView.contains(center, at(1, 1))
            and FieldOfView.contains(center, at(1, 0))
            and !FieldOfView.contains(center, at(0, 0))
            and FieldOfView.visible_ratio_bps(center, 0) == 0
            and FieldOfView.visible_ratio_bps(center, 10) == 5000
            and FieldOfView.visible_ratio_bps(center, 4) == 10000
    Err(_) => Bool.False
}

expect FieldOfView.within_budget(bounds, at(1, 1), 1, 9)
    and !FieldOfView.within_budget(bounds, at(1, 1), 1, 8)
    and !FieldOfView.within_budget(bounds, at(1, 1), FieldOfView.max_radius + 1, 99999)
    and !FieldOfView.within_budget(bounds, at(3, 0), 1, 999)

expect FieldOfView.within_budget_shape(bounds, at(1, 1), 1, FieldOfView.Shape.Square, 17)
    and !FieldOfView.within_budget_shape(bounds, at(1, 1), 1, FieldOfView.Shape.Square, 16)
    and FieldOfView.within_budget_shape(bounds, at(1, 1), 1, FieldOfView.Shape.Diamond, 9)
