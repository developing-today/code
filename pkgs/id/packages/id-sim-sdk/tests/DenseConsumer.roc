import sim.DenseGrid

DenseConsumer := {}.{}

dense_over_budget = |attempt| match attempt {
    Err(OverCellBudget) => Bool.True
    _ => Bool.False
}

dense_outside = |attempt| match attempt {
    Err(Outside) => Bool.True
    _ => Bool.False
}

expect match DenseGrid.filled(3, 2, 6, "blank") {
    Err(_) => Bool.False
    Ok(grid) => {
        shape = DenseGrid.dimensions(grid)
        shape.columns == 3 and shape.rows == 2 and List.len(DenseGrid.values(grid)) == 6 and
            DenseGrid.get(grid, 2, 1) == Ok("blank")
    }
}

expect match DenseGrid.filled(0, 18446744073709551615, 1, "none") {
    Err(Empty) => Bool.True
    _ => Bool.False
}

expect dense_over_budget(DenseGrid.filled(3, 2, 5, Bool.False)) and
    dense_over_budget(DenseGrid.filled(18446744073709551615, 2, 18446744073709551615, Bool.False)) and
    dense_over_budget(DenseGrid.filled(65537, 1, 65537, Bool.False))

expect match DenseGrid.filled(65536, 1, 65536, Bool.True) {
    Err(_) => Bool.False
    Ok(grid) => DenseGrid.get(grid, 65535, 0) == Ok(Bool.True) and dense_outside(DenseGrid.get(grid, 65536, 0))
}

expect match DenseGrid.from_cells(3, 2, 6, [0, 1, 2, 3, 4, 5]) {
    Err(_) => Bool.False
    Ok(grid) => DenseGrid.get(grid, 2, 0) == Ok(2) and DenseGrid.get(grid, 0, 1) == Ok(3) and
        dense_outside(DenseGrid.get(grid, 3, 0)) and dense_outside(DenseGrid.get(grid, 0, 2))
}

expect match (DenseGrid.from_cells(2, 2, 4, [1, 2, 3]), DenseGrid.from_cells(2, 2, 4, [1, 2, 3, 4, 5])) {
    (Err(WrongLength), Err(WrongLength)) => Bool.True
    _ => Bool.False
}

expect match DenseGrid.from_cells(2, 2, 4, ["a", "b", "c", "d"]) {
    Err(_) => Bool.False
    Ok(grid) => match DenseGrid.replace(grid, 0, 1, "new") {
        Err(_) => Bool.False
        Ok(updated) => updated.previous == "c" and DenseGrid.values(updated.grid) == ["a", "b", "new", "d"] and
            DenseGrid.values(grid) == ["a", "b", "c", "d"]
    }
}

expect match DenseGrid.filled(2, 1, 2, Bool.False) {
    Err(_) => Bool.False
    Ok(grid) => match DenseGrid.set(grid, 1, 0, Bool.True) {
        Err(_) => Bool.False
        Ok(changed) => DenseGrid.get(changed, 1, 0) == Ok(Bool.True) and DenseGrid.get(grid, 1, 0) == Ok(Bool.False) and
            dense_outside(DenseGrid.set(changed, 0, 18446744073709551615, Bool.True))
    }
}

copy_fixture : DenseGrid(U64)
copy_fixture = DenseGrid.from_cells(4, 3, 12, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]) ?? crash "exact copy fixture"

snapshot_copy : U64, U64, U64, U64, U64, U64 -> Bool
snapshot_copy = |sx, sy, dx, dy, width, height| {
    actual = DenseGrid.copy_within(copy_fixture, { x: sx, y: sy, width, height }, { x: dx, y: dy }, 12)
    match DenseGrid.window(copy_fixture, sx, sy, width, height, 12) {
        Err(Outside) => match actual {
            Err(Outside) => Bool.True
            _ => Bool.False
        }
        Err(_) => Bool.False
        Ok(patch) => match (DenseGrid.paste(copy_fixture, dx, dy, 12, patch), actual) {
            (Err(Outside), Err(Outside)) => Bool.True
            (Ok(expected), Ok(changed)) => DenseGrid.values(expected) == DenseGrid.values(changed)
                and DenseGrid.dimensions(changed) == { columns: 4, rows: 3 }
            _ => Bool.False
        }
    }
}

expect {
    match DenseGrid.copy_within(copy_fixture, { x: 0, y: 0, width: 3, height: 2 }, { x: 1, y: 1 }, 6) {
        Err(_) => Bool.False
        Ok(changed) => DenseGrid.values(changed) == [0, 1, 2, 3, 4, 0, 1, 2, 8, 4, 5, 6]
            and DenseGrid.values(copy_fixture) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
    }
}

expect {
    match DenseGrid.copy_within(copy_fixture, { x: 1, y: 1, width: 3, height: 2 }, { x: 0, y: 0 }, 6) {
        Err(_) => Bool.False
        Ok(changed) => DenseGrid.values(changed) == [5, 6, 7, 3, 9, 10, 11, 7, 8, 9, 10, 11]
    }
}

expect {
    rect = { x: 0, y: 0, width: 4, height: 3 }
    match (
        DenseGrid.copy_within(copy_fixture, rect, { x: 0, y: 0 }, 11),
        DenseGrid.copy_within(copy_fixture, { ..rect, height: 0 }, { x: 0, y: 0 }, 12),
        DenseGrid.copy_within(copy_fixture, rect, { x: 18446744073709551615, y: 0 }, 12),
        DenseGrid.copy_within(copy_fixture, { ..rect, y: 18446744073709551615 }, { x: 0, y: 0 }, 12),
        DenseGrid.copy_within(copy_fixture, rect, { x: 0, y: 0 }, 12),
    ) {
        (Err(OverCellBudget), Err(Empty), Err(Outside), Err(Outside), Ok(unchanged)) =>
            DenseGrid.values(unchanged) == DenseGrid.values(copy_fixture)
        _ => Bool.False
    }
}

expect List.all([0, 1, 2, 3], |sx|
    List.all([0, 1, 2], |sy|
        List.all([0, 1, 3], |dx|
            List.all([0, 2], |dy|
                List.all([1, 2, 4], |width|
                    List.all([1, 2, 3], |height| snapshot_copy(sx, sy, dx, dy, width, height))
                )
            )
        )
    )
)

expect match DenseGrid.rotate_clockwise(copy_fixture, 12) {
    Ok(rotated) => DenseGrid.dimensions(rotated) == { columns: 3, rows: 4 }
        and DenseGrid.values(rotated) == [8, 4, 0, 9, 5, 1, 10, 6, 2, 11, 7, 3]
        and DenseGrid.get(copy_fixture, 0, 0) == Ok(0)
    Err(_) => Bool.False
}

expect {
    rotated = List.fold([1, 2, 3, 4], copy_fixture, |grid, _| DenseGrid.rotate_clockwise(grid, 12) ?? grid)
    DenseGrid.dimensions(rotated) == DenseGrid.dimensions(copy_fixture)
        and DenseGrid.values(rotated) == DenseGrid.values(copy_fixture)
}

expect {
    strip = DenseGrid.from_cells(1, 3, 3, [2, 3, 5]) ?? crash "exact strip"
    match DenseGrid.rotate_clockwise(strip, 3) {
        Ok(horizontal) => DenseGrid.dimensions(horizontal) == { columns: 3, rows: 1 }
            and DenseGrid.values(horizontal) == [5, 3, 2]
        Err(_) => Bool.False
    }
}

expect match DenseGrid.rotate_clockwise(copy_fixture, 11) {
    Err(OverCellBudget) => Bool.True
    Ok(_) => Bool.False
}

expect match DenseGrid.wrapped_window(copy_fixture, 3, 2, 5, 4, 20) {
    Err(_) => Bool.False
    Ok(wrapped) => DenseGrid.dimensions(wrapped) == { columns: 5, rows: 4 } and
        DenseGrid.values(wrapped) == [11, 8, 9, 10, 11, 3, 0, 1, 2, 3, 7, 4, 5, 6, 7, 11, 8, 9, 10, 11] and
        DenseGrid.values(copy_fixture) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
}

expect match DenseGrid.wrapped_window(copy_fixture, 18446744073709551615, 18446744073709551615, 2, 2, 4) {
    Err(_) => Bool.False
    Ok(wrapped) => DenseGrid.values(wrapped) == [3, 0, 7, 4]
}

expect match DenseGrid.wrapped_window(copy_fixture, 0, 0, 0, 5, 20) {
    Err(Empty) => Bool.True
    _ => Bool.False
}

expect dense_over_budget(DenseGrid.wrapped_window(copy_fixture, 3, 2, 5, 4, 19)) and
    dense_over_budget(DenseGrid.wrapped_window(copy_fixture, 0, 0, 65537, 1, 65537))

expect {
    sample = DenseGrid.from_cells(3, 2, 6, ["a", "b", "c", "d", "e", "f"]) ?? crash "rectangular fixture"
    horizontal = DenseGrid.flip_horizontal(sample, 6) ?? crash "fits"
    vertical = DenseGrid.flip_vertical(sample, 6) ?? crash "fits"
    DenseGrid.dimensions(horizontal) == DenseGrid.dimensions(sample) and
        DenseGrid.dimensions(vertical) == DenseGrid.dimensions(sample) and
        DenseGrid.values(horizontal) == ["c", "b", "a", "f", "e", "d"] and
        DenseGrid.values(vertical) == ["d", "e", "f", "a", "b", "c"] and
        DenseGrid.values(sample) == ["a", "b", "c", "d", "e", "f"]
}

expect {
    sample = DenseGrid.from_cells(1, 3, 3, [10, 20, 30]) ?? crash "single column fixture"
    horizontal = DenseGrid.flip_horizontal(sample, 3) ?? crash "fits"
    vertical = DenseGrid.flip_vertical(sample, 3) ?? crash "fits"
    twice = DenseGrid.flip_vertical(vertical, 3) ?? crash "fits"
    DenseGrid.values(horizontal) == [10, 20, 30] and
        DenseGrid.values(vertical) == [30, 20, 10] and
        DenseGrid.values(twice) == DenseGrid.values(sample) and
        dense_over_budget(DenseGrid.flip_horizontal(sample, 2)) and
        dense_over_budget(DenseGrid.flip_vertical(sample, 2))
}

expect {
    transposed = DenseGrid.transpose(copy_fixture, 12) ?? crash "fits"
    DenseGrid.dimensions(transposed) == { columns: 3, rows: 4 } and
        DenseGrid.values(transposed) == [0, 4, 8, 1, 5, 9, 2, 6, 10, 3, 7, 11] and
        DenseGrid.values(copy_fixture) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
}

expect {
    first = DenseGrid.transpose(copy_fixture, 12) ?? crash "fits"
    twice = DenseGrid.transpose(first, 12) ?? crash "fits"
    DenseGrid.dimensions(twice) == DenseGrid.dimensions(copy_fixture) and
        DenseGrid.values(twice) == DenseGrid.values(copy_fixture) and
        dense_over_budget(DenseGrid.transpose(copy_fixture, 11))
}

expect {
    strip = DenseGrid.from_cells(1, 3, 3, [2, 3, 5]) ?? crash "exact strip"
    transposed = DenseGrid.transpose(strip, 3) ?? crash "fits"
    DenseGrid.dimensions(transposed) == { columns: 3, rows: 1 } and
        DenseGrid.values(transposed) == [2, 3, 5]
}

expect {
    half = DenseGrid.rotate_half_turn(copy_fixture, 12) ?? crash "fits"
    quarter = DenseGrid.rotate_clockwise(copy_fixture, 12) ?? crash "fits"
    two_quarters = DenseGrid.rotate_clockwise(quarter, 12) ?? crash "fits"
    restored = DenseGrid.rotate_half_turn(half, 12) ?? crash "fits"
    DenseGrid.dimensions(half) == { columns: 4, rows: 3 } and
        DenseGrid.values(half) == [11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0] and
        DenseGrid.values(half) == DenseGrid.values(two_quarters) and
        DenseGrid.values(restored) == DenseGrid.values(copy_fixture) and
        DenseGrid.values(copy_fixture) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] and
        dense_over_budget(DenseGrid.rotate_half_turn(copy_fixture, 11))
}

expect {
    turned = DenseGrid.rotate_counterclockwise(copy_fixture, 12) ?? crash "fits"
    restored = DenseGrid.rotate_clockwise(turned, 12) ?? crash "fits"
    DenseGrid.dimensions(turned) == { columns: 3, rows: 4 } and
        DenseGrid.values(turned) == [3, 7, 11, 2, 6, 10, 1, 5, 9, 0, 4, 8] and
        DenseGrid.dimensions(restored) == DenseGrid.dimensions(copy_fixture) and
        DenseGrid.values(restored) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] and
        DenseGrid.values(copy_fixture) == DenseGrid.values(restored) and
        dense_over_budget(DenseGrid.rotate_counterclockwise(copy_fixture, 11))
}

expect {
    fixture_grid = DenseGrid.from_cells(4, 2, 8, [1, 2, 3, 4, 5, 6, 7, 8]) ?? crash "rectangular grid"
    match (DenseGrid.clipped_window(fixture_grid, 2, 0, 9, 18446744073709551615, 4),
        DenseGrid.clipped_window(fixture_grid, 1, 1, 1, 1, 1),
        DenseGrid.clipped_window(fixture_grid, 2, 0, 9, 9, 3),
        DenseGrid.clipped_window(fixture_grid, 4, 0, 2, 2, 10)) {
        (Ok(clipped), Ok(smaller), Err(OverCellBudget), Err(Outside)) =>
            DenseGrid.values(clipped) == [3, 4, 7, 8] and DenseGrid.values(smaller) == [6]
        _ => Bool.False
    }
}

wrapped_cell_read_matches_rows = |grid, edge| {
    DenseGrid.get_wrapped(grid, 2, 1) == Ok(5) and
        DenseGrid.get_wrapped(grid, 3, 0) == Ok(0) and
        DenseGrid.get_wrapped(grid, 4, 2) == Ok(1) and
        DenseGrid.get_wrapped(grid, edge, edge) == Ok(3) and
        dense_outside(DenseGrid.get(grid, 3, 0))
}

expect match DenseGrid.from_cells(3, 2, 6, [0, 1, 2, 3, 4, 5]) {
    Err(_) => Bool.False
    Ok(grid) => wrapped_cell_read_matches_rows(grid, 18446744073709551615)
}

expect match DenseGrid.filled(1, 1, 1, "only tile") {
    Err(_) => Bool.False
    Ok(grid) => DenseGrid.get_wrapped(grid, 18446744073709551615, 17) == Ok("only tile")
}

# Compare a one-column stripe at the right edge and a whole-map replacement
# with independent expected row-major values, without consuming the source.
expect match (
    DenseGrid.fill_rectangle(copy_fixture, 3, 0, 1, 3, 3, 77),
    DenseGrid.fill_rectangle(copy_fixture, 0, 0, 4, 3, 12, 55),
) {
    (Ok(stripe), Ok(whole)) =>
        DenseGrid.values(stripe) == [0, 1, 2, 77, 4, 5, 6, 77, 8, 9, 10, 77]
        and DenseGrid.values(whole) == [55, 55, 55, 55, 55, 55, 55, 55, 55, 55, 55, 55]
        and DenseGrid.get(copy_fixture, 3, 2) == Ok(11)
    _ => Bool.False
}

expect {
    patch = DenseGrid.filled(2, 2, 4, 99) ?? crash "exact fill oracle"
    match (DenseGrid.fill_rectangle(copy_fixture, 1, 1, 2, 2, 4, 99), DenseGrid.paste(copy_fixture, 1, 1, 4, patch)) {
        (Ok(filled), Ok(pasted)) => DenseGrid.values(filled) == DenseGrid.values(pasted)
            and DenseGrid.values(filled) == [0, 1, 2, 3, 4, 99, 99, 7, 8, 99, 99, 11]
        _ => Bool.False
    }
}

expect DenseGrid.get_wrapped_signed(copy_fixture, -1, -1) == Ok(11) and
    DenseGrid.get_wrapped_signed(copy_fixture, -4, -3) == Ok(0) and
    DenseGrid.get_wrapped_signed(copy_fixture, -9223372036854775808, 9223372036854775807) == Ok(4) and
    DenseGrid.get_wrapped_signed(copy_fixture, 9223372036854775807, -9223372036854775808) == Ok(7)

expect match (
    DenseGrid.wrapped_window_signed(copy_fixture, -1, -1, 2, 2, 4),
    DenseGrid.wrapped_window_signed(copy_fixture, -1, -1, 2, 2, 3),
    DenseGrid.wrapped_window_signed(copy_fixture, -1, -1, 0, 2, 4),
) {
    (Ok(view), Err(OverCellBudget), Err(Empty)) =>
        DenseGrid.dimensions(view) == { columns: 2, rows: 2 }
        and DenseGrid.values(view) == [11, 8, 3, 0]
        and DenseGrid.get(copy_fixture, 3, 2) == Ok(11)
    _ => Bool.False
}


clipped_patch : DenseGrid(U64)
clipped_patch = DenseGrid.from_cells(3, 2, 6, [20, 21, 22, 23, 24, 25]) ?? crash "clipped paste fixture"

clipped_paste_fixture : DenseGrid(U64), DenseGrid(U64) -> Bool
clipped_paste_fixture = |board, patch| match (
    DenseGrid.paste_clipped(board, -1, -1, 2, patch),
    DenseGrid.paste_clipped(board, 3, 2, 1, patch),
    DenseGrid.paste_clipped(board, -1, -1, 1, patch),
    DenseGrid.paste_clipped(board, -9223372036854775808, 0, 12, patch),
    DenseGrid.paste_clipped(board, 0, 9223372036854775807, 12, patch),
) {
    (Ok(top_left), Ok(bottom_right), Err(OverCellBudget), Err(Outside), Err(Outside)) =>
        DenseGrid.values(top_left) == [24, 25, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] and
        DenseGrid.values(bottom_right) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 20] and
        DenseGrid.get(board, 0, 0) == Ok(0) and DenseGrid.get(patch, 2, 1) == Ok(25)
    _ => Bool.False
}
expect clipped_paste_fixture(copy_fixture, clipped_patch)

expect {
    match DenseGrid.clipped_window_signed(copy_fixture, -1, -1, 3, 3, 4) {
        Ok(view) => view.skip_columns == 1 and view.skip_rows == 1
            and DenseGrid.dimensions(view.grid) == { columns: 2, rows: 2 }
            and DenseGrid.values(view.grid) == [0, 1, 4, 5]
            and DenseGrid.values(copy_fixture) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
        Err(_) => Bool.False
    }
}

expect {
    match DenseGrid.clipped_window_signed(copy_fixture, -9223372036854775808, 2, 9223372036854775809, 18446744073709551615, 1) {
        Ok(view) => view.skip_columns == 9223372036854775808 and view.skip_rows == 0
            and DenseGrid.values(view.grid) == [8]
        Err(_) => Bool.False
    }
}

expect {
    match (
        DenseGrid.clipped_window_signed(copy_fixture, -1, -1, 3, 3, 3),
        DenseGrid.clipped_window_signed(copy_fixture, -9223372036854775808, 0, 9223372036854775808, 1, 1),
        DenseGrid.clipped_window_signed(copy_fixture, 9223372036854775807, 0, 1, 1, 1),
        DenseGrid.clipped_window_signed(copy_fixture, 0, 0, 0, 1, 1),
    ) {
        (Err(OverCellBudget), Err(Outside), Err(Outside), Err(Empty)) => Bool.True
        _ => Bool.False
    }
}

# Enumerate visible cell coordinates directly, without using another grid
# crop or the SDK's clipping helpers as the expected-value oracle.
clipped_window_matches_cells : I64, I64, I64, I64 -> Bool
clipped_window_matches_cells = |x, y, width, height| {
    columns = List.fold([0, 1, 2, 3], [], |found, column|
        if column >= x and column < x + width { List.append(found, column) } else { found }
    )
    rows = List.fold([0, 1, 2], [], |found, row|
        if row >= y and row < y + height { List.append(found, row) } else { found }
    )
    expected = List.fold(rows, [], |collected, row|
        List.concat(collected, List.map(columns, |column| I64.to_u64_wrap(row * 4 + column)))
    )
    count = List.len(expected)
    w = I64.to_u64_wrap(width)
    h = I64.to_u64_wrap(height)
    actual = DenseGrid.clipped_window_signed(copy_fixture, x, y, w, h, count)
    if count == 0 {
        match actual {
            Err(Outside) => Bool.True
            _ => Bool.False
        }
    } else {
        match (actual, DenseGrid.clipped_window_signed(copy_fixture, x, y, w, h, count - 1)) {
            (Ok(view), Err(OverCellBudget)) =>
                DenseGrid.values(view.grid) == expected
                and DenseGrid.dimensions(view.grid) == { columns: List.len(columns), rows: List.len(rows) }
                and view.skip_columns == I64.to_u64_wrap((List.first(columns) ?? x) - x)
                and view.skip_rows == I64.to_u64_wrap((List.first(rows) ?? y) - y)
            _ => Bool.False
        }
    }
}

expect List.all([-3, -1, 0, 2, 3, 4], |x|
    List.all([-3, -1, 0, 2, 3], |y|
        List.all([1, 2, 4, 6], |w|
            List.all([1, 2, 4], |h| clipped_window_matches_cells(x, y, w, h))
        )
    )
)

expect {
    grid = DenseGrid.from_cells(4, 3, 12, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]) ?? crash "rectangular grid"
    match (
        DenseGrid.fill_rectangle_clipped(grid, -2, -1, 4, 3, 4, 99),
        DenseGrid.fill_rectangle_clipped(grid, 3, 2, 18446744073709551615, 8, 1, 77),
        DenseGrid.fill_rectangle_clipped(grid, -2, -1, 4, 3, 3, 99),
        DenseGrid.fill_rectangle_clipped(grid, -9223372036854775808, 0, 2, 1, 12, 6),
        DenseGrid.fill_rectangle_clipped(grid, 1, 1, 0, 9, 0, 6),
    ) {
        (Ok(top), Ok(bottom), Err(OverCellBudget), Err(Outside), Err(Empty)) =>
            DenseGrid.values(top) == [99, 99, 2, 3, 99, 99, 6, 7, 8, 9, 10, 11]
            and DenseGrid.values(bottom) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 77]
            and DenseGrid.values(grid) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
        _ => Bool.False
    }
}

expect {
    grid = DenseGrid.filled(2, 2, 4, 0) ?? crash "four cells"
    match (
        DenseGrid.fill_rectangle_clipped(grid, -9223372036854775808, -9223372036854775808, 18446744073709551615, 18446744073709551615, 4, 8),
        DenseGrid.fill_rectangle_clipped(grid, -1, -1, 2, 2, 0, 0),
    ) {
        (Ok(filled), Err(OverCellBudget)) => DenseGrid.values(filled) == [8, 8, 8, 8]
        _ => Bool.False
    }
}

# Independent oracle: visit each existing cell and decide whether it is
# inside the brush. This never calls the SDK viewport/intersection code.
clipped_brush_matches_cells : I64, I64, I64, I64 -> Bool
clipped_brush_matches_cells = |x, y, width, height| {
    original = [0.U64, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
    expected = List.map_with_index(original, |value, i| {
        col = U64.to_i64_wrap(i % 4)
        row = U64.to_i64_wrap(i / 4)
        if col >= x and col < x + width and row >= y and row < y + height { 99 }
        else { value }
    })
    count = List.fold(expected, 0.U64, |n, value| if value == 99 { n + 1 } else { n })
    w = I64.to_u64_wrap(width)
    h = I64.to_u64_wrap(height)
    actual = DenseGrid.fill_rectangle_clipped(copy_fixture, x, y, w, h, count, 99)
    if count == 0 {
        match actual {
            Err(Outside) => Bool.True
            _ => Bool.False
        }
    } else { match (actual, DenseGrid.fill_rectangle_clipped(copy_fixture, x, y, w, h, count - 1, 99)) {
        (Ok(board), Err(OverCellBudget)) =>
            DenseGrid.values(board) == expected
            and DenseGrid.dimensions(board) == { columns: 4, rows: 3 }
            and DenseGrid.values(copy_fixture) == original
        _ => Bool.False
    } }
}

expect List.all([-3, -1, 0, 2, 3, 4], |x|
    List.all([-3, -1, 0, 2, 3], |y|
        List.all([1, 2, 4, 6], |w|
            List.all([1, 2, 4], |h| clipped_brush_matches_cells(x, y, w, h))
        )
    )
)

expect {
    sparse_source = DenseGrid.from_cells(3, 2, 6, [1.U64, 2, 3, 4, 5, 6]) ?? crash "valid grid"
    sparse_edits = [{ x: 2, y: 0, value: 90.U64 }, { x: 1, y: 1, value: 80.U64 }]
    match (DenseGrid.set_cells(sparse_source, sparse_edits, 2),
        DenseGrid.set_cells(sparse_source, sparse_edits, 1),
        DenseGrid.set_cells(sparse_source, [], 0)) {
        (Ok(patched), Err(OverCellBudget), Ok(untouched)) =>
            DenseGrid.values(patched) == [1, 2, 90, 4, 80, 6] and DenseGrid.values(untouched) == [1, 2, 3, 4, 5, 6]
            and DenseGrid.values(sparse_source) == [1, 2, 3, 4, 5, 6]
        _ => Bool.False
    }
}

expect {
    sparse_base = DenseGrid.filled(2, 2, 4, 0.U64) ?? crash "valid grid"
    sparse_late = { x: 1, y: 1, value: 1.U64 }
    sparse_early = { x: 0, y: 0, value: 2.U64 }
    sparse_out = { x: 2, y: 1, value: 3.U64 }
    match (DenseGrid.set_cells(sparse_base, [sparse_early, sparse_out], 2),
        DenseGrid.set_cells(sparse_base, [sparse_late, sparse_early], 2),
        DenseGrid.set_cells(sparse_base, [sparse_early, sparse_early], 2),
        DenseGrid.set_cells(sparse_base, List.repeat(sparse_early, 257), 257)) {
        (Err(Outside), Err(Unordered), Err(Unordered), Err(OverCellBudget)) =>
            DenseGrid.values(sparse_base) == [0, 0, 0, 0]
        _ => Bool.False
    }
}

expect match (
    DenseGrid.from_cells(3, 2, 6, [1.U8, 2, 3, 4, 5, 6]),
    DenseGrid.from_cells(3, 2, 6, [0.U8, 2, 3, 4, 5, 7]),
) {
    (Ok(before_grid), Ok(after_grid)) => match DenseGrid.changed_cells(before_grid, after_grid, 2, |a, b| a == b) {
        Ok(edits) => List.map(edits, |e| (e.x, e.y, e.value)) == [(0, 0, 0), (2, 1, 7)]
            and match DenseGrid.set_cells(before_grid, edits, 2) {
                Ok(patched) => DenseGrid.values(patched) == DenseGrid.values(after_grid)
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
    _ => Bool.False
}

expect match (
    DenseGrid.filled(257, 1, 257, 0.U8),
    DenseGrid.filled(257, 1, 257, 1.U8),
    DenseGrid.filled(256, 1, 256, 1.U8),
) {
    (Ok(empty_grid), Ok(one_grid), Ok(other_shape)) => match (
        DenseGrid.changed_cells(empty_grid, empty_grid, 0, |a, b| a == b),
        DenseGrid.changed_cells(empty_grid, one_grid, 1000, |a, b| a == b),
        DenseGrid.changed_cells(empty_grid, one_grid, 0, |a, b| a == b),
        DenseGrid.changed_cells(empty_grid, other_shape, 1000, |a, b| a == b),
    ) {
        (Ok([]), Err(OverCellBudget), Err(OverCellBudget), Err(ShapeMismatch)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (DenseGrid.filled(16, 16, 256, 0.U8), DenseGrid.filled(16, 16, 256, 1.U8)) {
    (Ok(old_grid), Ok(new_grid)) => match DenseGrid.changed_cells(old_grid, new_grid, 256, |a, b| a == b) {
        Ok(edits) => List.len(edits) == 256 and match DenseGrid.set_cells(old_grid, edits, 256) {
            Ok(patched) => DenseGrid.values(patched) == DenseGrid.values(new_grid)
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
    _ => Bool.False
}

patch_oracle_case : U64 -> Bool
patch_oracle_case = |mask| {
    flags = List.map([1.U64, 2, 4, 8, 16, 32], |weight| (mask / weight) % 2 == 1)
    old_cells = [10.U64, 20, 30, 40, 50, 60]
    next_cells = List.map_with_index(old_cells, |cell, index|
        if List.get(flags, index) ?? Bool.False { cell + 1 } else { cell })
    oracle_coords = List.keep_if([
        (0.U64, 0.U64, 0.U64), (1, 0, 1), (2, 0, 2),
        (0, 1, 3), (1, 1, 4), (2, 1, 5),
    ], |(_, _, index)| List.get(flags, index) ?? Bool.False)
    expected = List.map(oracle_coords, |(x, y, index)| (x, y, List.get(next_cells, index) ?? 0))
    cap = List.len(expected)
    match (DenseGrid.from_cells(3, 2, 6, old_cells), DenseGrid.from_cells(3, 2, 6, next_cells)) {
        (Ok(old_board), Ok(next_board)) => match DenseGrid.changed_cells(old_board, next_board, cap, |a, b| a == b) {
            Err(_) => Bool.False
            Ok(edits) => {
                under_limit_refuses = if cap == 0 { Bool.True }
                    else { match DenseGrid.changed_cells(old_board, next_board, cap - 1, |a, b| a == b) {
                        Err(OverCellBudget) => Bool.True
                        _ => Bool.False
                    } }
                match DenseGrid.set_cells(old_board, edits, cap) {
                    Ok(applied) => List.map(edits, |e| (e.x, e.y, e.value)) == expected
                        and DenseGrid.values(applied) == next_cells
                        and DenseGrid.values(old_board) == old_cells and under_limit_refuses
                    Err(_) => Bool.False
                }
            }
        }
        _ => Bool.False
    }
}

expect List.all(List.map_with_index(List.repeat(Bool.True, 64), |_, i| i), patch_oracle_case)

expect match (
    DenseGrid.from_cells(3, 1, 3, [2.U64, 3, 8]),
    DenseGrid.from_cells(3, 1, 3, [4.U64, 6, 10]),
) {
    (Ok(parity_before), Ok(parity_after)) =>
        match DenseGrid.changed_cells(parity_before, parity_after, 1, |a, b| a % 2 == b % 2) {
            Ok(edits) => match DenseGrid.set_cells(parity_before, edits, 1) {
                Ok(applied) => List.map(edits, |e| (e.x, e.y, e.value)) == [(1, 0, 6)]
                    and DenseGrid.values(applied) == [2, 6, 8]
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
    _ => Bool.False
}
