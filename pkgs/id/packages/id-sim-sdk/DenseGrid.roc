## Bounded row-major storage independent of clocks, hosts and rendering.
DenseGrid(a) := { columns : U64, rows : U64, cells : List(a) }.{
    ## Refuse empty or over-budget grids before filling a list. Both the
    ## caller's limit and the SDK maximum of 65,536 cells apply.
    filled : U64, U64, U64, a -> Try(DenseGrid(a), [Empty, OverCellBudget])
    filled = |columns, rows, max_cells, value| match count_cells(columns, rows, max_cells) {
        Err(problem) => Err(problem)
        Ok(count) => Ok({ columns: columns, rows: rows, cells: List.repeat(value, count) })
    }

    ## Import an exact row-major sequence. Missing or excess cells fail.
    from_cells : U64, U64, U64, List(a) -> Try(DenseGrid(a), [Empty, OverCellBudget, WrongLength])
    from_cells = |columns, rows, max_cells, cells| match count_cells(columns, rows, max_cells) {
        Err(Empty) => Err(Empty)
        Err(OverCellBudget) => Err(OverCellBudget)
        Ok(count) =>
            if List.len(cells) == count { Ok({ columns: columns, rows: rows, cells: cells }) }
            else { Err(WrongLength) }
    }

    dimensions : DenseGrid(a) -> { columns : U64, rows : U64 }
    dimensions = |grid| { columns: grid.columns, rows: grid.rows }

    values : DenseGrid(a) -> List(a)
    values = |grid| grid.cells

    ## Total number of cells stored in the grid.
    len : DenseGrid(a) -> U64
    len = |grid| List.len(grid.cells)

    ## Whether `(x, y)` lies inside the grid's bounds.
    contains : DenseGrid(a), U64, U64 -> Bool
    contains = |grid, x, y| x < grid.columns and y < grid.rows

    ## Count cells satisfying `predicate` without allocating an intermediate list.
    count_if : DenseGrid(a), (a -> Bool) -> U64
    count_if = |grid, predicate| List.fold(grid.cells, 0, |total, cell|
        if predicate(cell) { total + 1 } else { total })

    ## Transform a single in-bounds cell in place, leaving all other cells intact.
    update : DenseGrid(a), U64, U64, (a -> a) -> Try(DenseGrid(a), [Outside])
    update = |grid, x, y, transform| match get(grid, x, y) {
        Err(Outside) => Err(Outside)
        Ok(current) => set(grid, x, y, transform(current))
    }

    get : DenseGrid(a), U64, U64 -> Try(a, [Outside])
    get = |grid, x, y| match offset(grid, x, y) {
        Err(Outside) => Err(Outside)
        Ok(at) => match List.get(grid.cells, at) {
            Ok(value) => Ok(value)
            Err(_) => Err(Outside)
        }
    }

    ## Return the old cell along with the changed grid. Other cells and
    ## the source value stay unchanged. Reuse the Roc List.replace path.
    replace : DenseGrid(a), U64, U64, a -> Try({ grid : DenseGrid(a), previous : a }, [Outside])
    replace = |grid, x, y, value| match offset(grid, x, y) {
        Err(Outside) => Err(Outside)
        Ok(at) => match List.replace(grid.cells, at, value) {
            Err(_) => Err(Outside)
            Ok(updated) => Ok({ grid: { ..grid, cells: updated.list }, previous: updated.prev })
        }
    }

    set : DenseGrid(a), U64, U64, a -> Try(DenseGrid(a), [Outside])
    set = |grid, x, y, value| match replace(grid, x, y, value) {
        Err(Outside) => Err(Outside)
        Ok(updated) => Ok(updated.grid)
    }

    ## Apply at most 256 ordered row-major point replacements. Ties and
    ## reversed order fail. No partial grid is returned on refusal.
    set_cells : DenseGrid(a), List({ x : U64, y : U64, value : a }), U64 -> Try(DenseGrid(a), [InvalidSource, OverCellBudget, Outside, Unordered])
    set_cells = |grid, edits, max_changed| {
        if List.len(edits) > 256 or List.len(edits) > max_changed { Err(OverCellBudget) }
        else { match count_cells(grid.columns, grid.rows, 65_536) {
            Err(_) => Err(InvalidSource)
            Ok(count) => if List.len(grid.cells) != count { Err(InvalidSource) }
                else {
                    changed = List.fold_until(edits, Ok((0.U64, grid.cells)), |acc, edit| match acc {
                        Err(reason) => Break(Err(reason))
                        Ok((minimum, cells)) => match offset(grid, edit.x, edit.y) {
                            Err(Outside) => Break(Err(Outside))
                            Ok(at) => if at < minimum { Break(Err(Unordered)) }
                                else { match List.replace(cells, at, edit.value) {
                                    Err(_) => Break(Err(InvalidSource))
                                    Ok(replaced) => Continue(Ok((at + 1, replaced.list)))
                                } }
                        }
                    })
                    match changed {
                        Err(reason) => Err(reason)
                        Ok((_, cells)) => Ok({ ..grid, cells })
                    }
                }
        } }
    }

    ## Produce a canonical patch accepted by set_cells. The caller's
    ## equivalence predicate defines which cells need replacements.
    changed_cells : DenseGrid(a), DenseGrid(a), U64, (a, a -> Bool) ->
        Try(List({ x : U64, y : U64, value : a }), [InvalidSource, ShapeMismatch, OverCellBudget])
    changed_cells = |before, after, max_changed, same| {
        if before.columns != after.columns or before.rows != after.rows { Err(ShapeMismatch) }
        else { match count_cells(before.columns, before.rows, 65_536) {
            Err(_) => Err(InvalidSource)
            Ok(count) => if List.len(before.cells) != count or List.len(after.cells) != count {
                Err(InvalidSource)
            } else {
                limit = if max_changed < 256 { max_changed } else { 256 }
                changes = List.fold_until(after.cells, Ok((0.U64, [])), |prior, next| match prior {
                    Err(reason) => Break(Err(reason))
                    Ok((index, edits)) => match List.get(before.cells, index) {
                        Err(_) => Break(Err(InvalidSource))
                        Ok(old) => if same(old, next) { Continue(Ok((index + 1, edits))) }
                            else if List.len(edits) >= limit { Break(Err(OverCellBudget)) }
                            else {
                                edit = { x: index % before.columns, y: index / before.columns, value: next }
                                Continue(Ok((index + 1, List.append(edits, edit))))
                            }
                    }
                })
                match changes {
                    Err(reason) => Err(reason)
                    Ok((_, edits)) => Ok(edits)
                }
            }
        } }
    }

    ## Copy a rectangular row-major viewport. The caller must request the
    ## complete window inside the source; nothing wraps or clips at an edge.
    ## Validate both the cell budget and source bounds before copying.
    window : DenseGrid(a), U64, U64, U64, U64, U64 -> Try(DenseGrid(a), [Empty, OverCellBudget, Outside])
    window = |grid, x, y, width, height, max_cells| match count_cells(width, height, max_cells) {
        Err(Empty) => Err(Empty)
        Err(OverCellBudget) => Err(OverCellBudget)
        Ok(count) => {
            if x >= grid.columns or y >= grid.rows { Err(Outside) }
            else if width > grid.columns - x or height > grid.rows - y { Err(Outside) }
            else {
                copied = List.fold_with_index(List.repeat(Bool.True, height), List.with_capacity(count), |collected, _, row|
                    List.concat(collected, List.take_first(List.drop_first(grid.cells, (y + row) * grid.columns + x), width))
                )
                Ok({ columns: width, rows: height, cells: copied })
            }
        }
    }

    ## Clip a positive request beginning inside the map. Cap the cells
    ## actually copied, including when the requested extents exceed U64 sum.
    clipped_window : DenseGrid(a), U64, U64, U64, U64, U64 -> Try(DenseGrid(a), [Empty, OverCellBudget, Outside])
    clipped_window = |grid, x, y, width, height, max_cells| {
        if width == 0 or height == 0 { Err(Empty) }
        else if x >= grid.columns or y >= grid.rows { Err(Outside) }
        else {
            available_x = grid.columns - x
            available_y = grid.rows - y
            clipped_x = if width < available_x { width } else { available_x }
            clipped_y = if height < available_y { height } else { available_y }
            window(grid, x, y, clipped_x, clipped_y, max_cells)
        }
    }

    ## Read only the visible overlap of a non-wrapping signed viewport.
    ## Offsets describe how many columns/rows were clipped from its origin.
    ## The budget limits copied cells, not the size of the requested view.
    clipped_window_signed : DenseGrid(a), I64, I64, U64, U64, U64 -> Try({ grid : DenseGrid(a), skip_columns : U64, skip_rows : U64 }, [Empty, OverCellBudget, Outside])
    clipped_window_signed = |grid, x, y, width, height, max_cells| {
        if width == 0 or height == 0 { Err(Empty) }
        else {
            match (clip_axis(x, grid.columns, width), clip_axis(y, grid.rows, height)) {
                (Ok(visible_x), Ok(visible_y)) =>
                    match window(grid, visible_x.destination, visible_y.destination, visible_x.count, visible_y.count, max_cells) {
                        Ok(cropped) => Ok({ grid: cropped, skip_columns: visible_x.source, skip_rows: visible_y.source })
                        Err(problem) => Err(problem)
                    }
                _ => Err(Outside)
            }
        }
    }

    ## Read one tile on a wrapping map without copying a viewport.
    ## Normalize both axes before computing the row-major offset.
    get_wrapped : DenseGrid(a), U64, U64 -> Try(a, [InvalidSource])
    get_wrapped = |grid, x, y| match count_cells(grid.columns, grid.rows, 65536) {
        Err(_) => Err(InvalidSource)
        Ok(source_count) =>
            if List.len(grid.cells) != source_count { Err(InvalidSource) }
            else {
                source_x = x % grid.columns
                source_y = y % grid.rows
                match List.get(grid.cells, source_y * grid.columns + source_x) {
                    Err(_) => Err(InvalidSource)
                    Ok(cell) => Ok(cell)
                }
            }
    }

    ## Read a viewport which wraps at each source edge, repeating tiles
    ## when the requested rectangle is larger than the map. Reduce the
    ## origin before adding bounded offsets so even the largest origin fits.
    wrapped_window : DenseGrid(a), U64, U64, U64, U64, U64 -> Try(DenseGrid(a), [Empty, OverCellBudget, InvalidSource])
    wrapped_window = |grid, x, y, width, height, max_cells| match count_cells(width, height, max_cells) {
        Err(Empty) => Err(Empty)
        Err(OverCellBudget) => Err(OverCellBudget)
        Ok(count) => match count_cells(grid.columns, grid.rows, 65536) {
            Err(_) => Err(InvalidSource)
            Ok(source_count) => {
                if List.len(grid.cells) != source_count {
                    Err(InvalidSource)
                } else {
                    start_x = x % grid.columns
                    start_y = y % grid.rows
                    copied = List.fold_with_index(List.repeat(Bool.True, count), Ok(List.with_capacity(count)), |result, _, at|
                        match result {
                            Err(InvalidSource) => Err(InvalidSource)
                            Ok(cells) => {
                                source_x = (start_x + at % width) % grid.columns
                                source_y = (start_y + at / width) % grid.rows
                                match List.get(grid.cells, source_y * grid.columns + source_x) {
                                    Err(_) => Err(InvalidSource)
                                    Ok(cell) => Ok(List.append(cells, cell))
                                }
                            }
                        })
                    match copied {
                        Err(InvalidSource) => Err(InvalidSource)
                        Ok(cells) => Ok({ columns: width, rows: height, cells })
                    }
                }
            }
        }
    }

    ## Read a signed world coordinate while preserving the positive
    ## modulo behavior of the existing unsigned cell lookup.
    get_wrapped_signed : DenseGrid(a), I64, I64 -> Try(a, [InvalidSource])
    get_wrapped_signed = |grid, x, y| match signed_origin(grid, x, y) {
        Err(InvalidSource) => Err(InvalidSource)
        Ok(origin) => get_wrapped(grid, origin.x, origin.y)
    }

    ## Read a bounded wrapping viewport whose camera can start west or
    ## north of zero. Normalize before adding the viewport offsets.
    wrapped_window_signed : DenseGrid(a), I64, I64, U64, U64, U64 -> Try(DenseGrid(a), [Empty, OverCellBudget, InvalidSource])
    wrapped_window_signed = |grid, x, y, width, height, max_cells| match signed_origin(grid, x, y) {
        Err(InvalidSource) => Err(InvalidSource)
        Ok(origin) => wrapped_window(grid, origin.x, origin.y, width, height, max_cells)
    }

    signed_origin : DenseGrid(a), I64, I64 -> Try({ x : U64, y : U64 }, [InvalidSource])
    signed_origin = |grid, x, y| match count_cells(grid.columns, grid.rows, 65536) {
        Err(_) => Err(InvalidSource)
        Ok(_) => Ok({ x: normalize_signed(x, grid.columns), y: normalize_signed(y, grid.rows) })
    }

    normalize_signed : I64, U64 -> U64
    normalize_signed = |position, extent| {
        # The validated extent is nonzero and at most 65,536.
        # Never negate the input, which may be the smallest signed value.
        size = U64.to_i64_wrap(extent)
        remainder = position % size
        nonnegative = if remainder < 0 { remainder + size } else { remainder }
        I64.to_u64_wrap(nonnegative)
    }

    ## Paste an entire rectangle without wrapping, clipping or modifying the
    ## source. The budget limits changed cells, not the size of the source.
    paste : DenseGrid(a), U64, U64, U64, DenseGrid(a) -> Try(DenseGrid(a), [OverCellBudget, Outside])
    paste = |grid, x, y, max_changed, patch| {
        if List.len(patch.cells) > max_changed { Err(OverCellBudget) }
        else if x >= grid.columns or y >= grid.rows { Err(Outside) }
        else if patch.columns > grid.columns - x or patch.rows > grid.rows - y { Err(Outside) }
        else {
            Ok(write_rows(grid, x, y, patch.columns, patch.rows, |row|
                List.take_first(List.drop_first(patch.cells, row * patch.columns), patch.columns)
            ))
        }
    }

    ## Paste the visible overlap of a signed patch origin. Fully offscreen
    ## patches return Outside. Count only copied cells against max_changed.
    ## Neither source nor destination is modified on refusal.
    paste_clipped : DenseGrid(a), I64, I64, U64, DenseGrid(a) -> Try(DenseGrid(a), [OverCellBudget, Outside])
    paste_clipped = |grid, x, y, max_changed, patch| {
        match (clip_axis(x, grid.columns, patch.columns), clip_axis(y, grid.rows, patch.rows)) {
            (Ok(visible_x), Ok(visible_y)) => {
                width = visible_x.count
                height = visible_y.count
                if width * height > max_changed { Err(OverCellBudget) }
                else {
                    Ok(write_rows(grid, visible_x.destination, visible_y.destination, width, height, |row|
                        List.take_first(List.drop_first(patch.cells, (visible_y.source + row) * patch.columns + visible_x.source), width)
                    ))
                }
            }
            _ => Err(Outside)
        }
    }

    clip_axis : I64, U64, U64 -> Try({ source : U64, destination : U64, count : U64 }, [Outside])
    clip_axis = |position, destination_size, source_size| {
        if position < 0 {
            # Take the magnitude without negating I64.min. A requested
            # extent may exceed I64.max even though the overlap is bounded.
            source = I64.to_u64_wrap(-(position + 1)) + 1
            if source >= source_size { Err(Outside) }
            else {
                remaining = source_size - source
                count = if remaining < destination_size { remaining } else { destination_size }
                Ok({ source, destination: 0, count })
            }
        } else {
            destination = I64.to_u64_wrap(position)
            if destination >= destination_size { Err(Outside) }
            else {
                available = destination_size - destination
                count = if source_size < available { source_size } else { available }
                Ok({ source: 0, destination, count })
            }
        }
    }

    write_rows = |grid, x, y, width, height, row_values| {
        first = y * grid.columns + x
        prefix = List.concat(List.with_capacity(List.len(grid.cells)), List.take_first(grid.cells, first))
        through = List.fold_with_index(List.repeat(Bool.True, height), prefix, |collected, _, row| {
            written = List.concat(collected, row_values(row))
            if row + 1 == height { written }
            else {
                after = first + row * grid.columns + width
                gap = List.take_first(List.drop_first(grid.cells, after), grid.columns - width)
                List.concat(written, gap)
            }
        })
        end = first + (height - 1) * grid.columns + width
        { ..grid, cells: List.concat(through, List.drop_first(grid.cells, end)) }
    }

    ## Fill an in-bounds rectangle with one value. As with paste, the
    ## write budget counts changed cells, not the rest of the grid.
    fill_rectangle : DenseGrid(a), U64, U64, U64, U64, U64, a -> Try(DenseGrid(a), [Empty, OverCellBudget, Outside])
    fill_rectangle = |grid, x, y, width, height, max_changed, value| match count_cells(width, height, max_changed) {
        Err(Empty) => Err(Empty)
        Err(OverCellBudget) => Err(OverCellBudget)
        Ok(count) => {
            if x >= grid.columns or y >= grid.rows { Err(Outside) }
            else if width > grid.columns - x or height > grid.rows - y { Err(Outside) }
            else if width == grid.columns and height == grid.rows {
                Ok({ ..grid, cells: List.repeat(value, count) })
            } else {
                stripe = List.repeat(value, width)
                Ok(write_rows(grid, x, y, width, height, |_| stripe))
            }
        }
    }

    ## Fill only the visible intersection of a signed rectangle and the grid.
    ## The budget counts visible writes, including cells already equal to value.
    ## Empty rectangles and rectangles wholly outside the grid are refused.
    fill_rectangle_clipped : DenseGrid(a), I64, I64, U64, U64, U64, a -> Try(DenseGrid(a), [Empty, OverCellBudget, Outside])
    fill_rectangle_clipped = |grid, x, y, width, height, max_changed, value| {
        if width == 0 or height == 0 { Err(Empty) }
        else { match (clip_axis(x, grid.columns, width), clip_axis(y, grid.rows, height)) {
            (Ok(horizontal), Ok(vertical)) =>
                fill_rectangle(grid, horizontal.destination, vertical.destination, horizontal.count, vertical.count, max_changed, value)
            _ => Err(Outside)
        } }
    }

    ## Copy a rectangle within one grid, as if the source were captured
    ## before any writes, even for overlapping regions. Only the destination
    ## is changed. Both regions must fit and every copied cell counts toward
    ## the write budget. No separate viewport grid is allocated.
    copy_within : DenseGrid(a), { x : U64, y : U64, width : U64, height : U64 }, { x : U64, y : U64 }, U64 -> Try(DenseGrid(a), [Empty, OverCellBudget, Outside])
    copy_within = |grid, source, destination, max_changed| match count_cells(source.width, source.height, max_changed) {
        Err(Empty) => Err(Empty)
        Err(OverCellBudget) => Err(OverCellBudget)
        Ok(_) => {
            if source.x >= grid.columns or source.y >= grid.rows or destination.x >= grid.columns or destination.y >= grid.rows {
                Err(Outside)
            } else if source.width > grid.columns - source.x or source.height > grid.rows - source.y or
                source.width > grid.columns - destination.x or source.height > grid.rows - destination.y {
                Err(Outside)
            } else if source.x == destination.x and source.y == destination.y {
                Ok(grid)
            } else {
                cells = grid.cells
                first = destination.y * grid.columns + destination.x
                before = List.take_first(cells, first)
                through = List.fold_with_index(List.repeat(Bool.True, source.height), before, |collected, _, row| {
                    src = (source.y + row) * grid.columns + source.x
                    row_values = List.take_first(List.drop_first(cells, src), source.width)
                    written = List.concat(collected, row_values)
                    if row + 1 == source.height { written }
                    else {
                        after = first + row * grid.columns + source.width
                        gap = List.take_first(List.drop_first(cells, after), grid.columns - source.width)
                        List.concat(written, gap)
                    }
                })
                end = first + (source.height - 1) * grid.columns + source.width
                Ok({ ..grid, cells: List.concat(through, List.drop_first(cells, end)) })
            }
        }
    }

    ## Rotate the complete grid a quarter turn clockwise. Dimensions swap,
    ## every source cell appears once, and the source snapshot stays intact.
    rotate_clockwise : DenseGrid(a), U64 -> Try(DenseGrid(a), [OverCellBudget])
    rotate_clockwise = |grid, max_cells| {
        count = List.len(grid.cells)
        if count > max_cells {
            Err(OverCellBudget)
        } else {
            cells = List.fold_with_index(grid.cells, List.with_capacity(count), |collected, at_same_index, at| {
                # A valid grid has positive dimensions and exactly columns * rows cells.
                # Convert the destination's row-major index to its source coordinate.
                source_x = at / grid.rows
                source_y = grid.rows - 1 - (at % grid.rows)
                source_at = source_y * grid.columns + source_x
                List.append(collected, List.get(grid.cells, source_at) ?? at_same_index)
            })
            Ok({ columns: grid.rows, rows: grid.columns, cells })
        }
    }

    ## Rotate the complete grid counterclockwise with a single output grid.
    ## Its dimensions swap and the existing source snapshot remains intact.
    rotate_counterclockwise : DenseGrid(a), U64 -> Try(DenseGrid(a), [OverCellBudget])
    rotate_counterclockwise = |grid, max_cells| {
        count = List.len(grid.cells)
        if count > max_cells {
            Err(OverCellBudget)
        } else {
            cells = List.fold_with_index(grid.cells, List.with_capacity(count), |result, original, at| {
                source_x = grid.columns - 1 - (at / grid.rows)
                source_y = at % grid.rows
                List.append(result, List.get(grid.cells, source_y * grid.columns + source_x) ?? original)
            })
            Ok({ columns: grid.rows, rows: grid.columns, cells })
        }
    }

    ## Rotate half a turn without an intermediate grid or dimension swap.
    rotate_half_turn : DenseGrid(a), U64 -> Try(DenseGrid(a), [OverCellBudget])
    rotate_half_turn = |grid, max_cells| {
        count = List.len(grid.cells)
        if count > max_cells {
            Err(OverCellBudget)
        } else {
            cells = List.fold_with_index(grid.cells, List.with_capacity(count), |result, original, at|
                List.append(result, List.get(grid.cells, count - 1 - at) ?? original))
            Ok({ ..grid, cells })
        }
    }

    ## Exchange rows and columns without reversing either axis. The
    ## source stays intact and every output cell counts toward the budget.
    transpose : DenseGrid(a), U64 -> Try(DenseGrid(a), [OverCellBudget])
    transpose = |grid, max_cells| {
        count = List.len(grid.cells)
        if count > max_cells {
            Err(OverCellBudget)
        } else {
            cells = List.fold_with_index(grid.cells, List.with_capacity(count), |collected, at_same_index, at| {
                source_at = (at % grid.rows) * grid.columns + (at / grid.rows)
                List.append(collected, List.get(grid.cells, source_at) ?? at_same_index)
            })
            Ok({ columns: grid.rows, rows: grid.columns, cells })
        }
    }

    ## Reverse columns within each row; retain dimensions and the source.
    flip_horizontal : DenseGrid(a), U64 -> Try(DenseGrid(a), [OverCellBudget])
    flip_horizontal = |grid, max_cells| reflect(grid, max_cells, Bool.True)

    ## Reverse row order without reversing the cells within a row.
    flip_vertical : DenseGrid(a), U64 -> Try(DenseGrid(a), [OverCellBudget])
    flip_vertical = |grid, max_cells| reflect(grid, max_cells, Bool.False)

    reflect : DenseGrid(a), U64, Bool -> Try(DenseGrid(a), [OverCellBudget])
    reflect = |grid, max_cells, horizontal| {
        count = List.len(grid.cells)
        if count > max_cells { Err(OverCellBudget) }
        else {
            cells = List.fold_with_index(grid.cells, List.with_capacity(count), |collected, at_same_index, index| {
                x = index % grid.columns
                y = index / grid.columns
                source_x = if horizontal { grid.columns - 1 - x } else { x }
                source_y = if horizontal { y } else { grid.rows - 1 - y }
                cell = List.get(grid.cells, source_y * grid.columns + source_x) ?? at_same_index
                List.append(collected, cell)
            })
            Ok({ ..grid, cells })
        }
    }

    count_cells : U64, U64, U64 -> Try(U64, [Empty, OverCellBudget])
    count_cells = |columns, rows, max_cells| {
        limit = if max_cells < 65536 { max_cells } else { 65536 }
        if columns == 0 or rows == 0 { Err(Empty) }
        else if rows > limit / columns { Err(OverCellBudget) }
        else { Ok(columns * rows) }
    }

    offset : DenseGrid(a), U64, U64 -> Try(U64, [Outside])
    offset = |grid, x, y| {
        if x >= grid.columns or y >= grid.rows { Err(Outside) }
        else if y > (18446744073709551615 - x) / grid.columns { Err(Outside) }
        else { Ok(y * grid.columns + x) }
    }
}

window_fixture : DenseGrid(U64)
window_fixture = DenseGrid.from_cells(4, 3, 12, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]) ?? crash "exact fixture"

expect match DenseGrid.window(window_fixture, 1, 1, 2, 2, 4) {
    Err(_) => Bool.False
    Ok(viewport) => DenseGrid.dimensions(viewport) == { columns: 2, rows: 2 }
        and DenseGrid.values(viewport) == [5, 6, 9, 10]
        and DenseGrid.get(window_fixture, 3, 2) == Ok(11)
        and List.len(DenseGrid.values(window_fixture)) == 12
}

expect match DenseGrid.window(window_fixture, 3, 2, 1, 1, 1) {
    Err(_) => Bool.False
    Ok(edge) => DenseGrid.values(edge) == [11]
}

expect match (
    DenseGrid.window(window_fixture, 18446744073709551615, 0, 1, 1, 1),
    DenseGrid.window(window_fixture, 1, 1, 2, 2, 3),
    DenseGrid.window(window_fixture, 0, 0, 0, 2, 10),
    DenseGrid.window(window_fixture, 3, 1, 2, 1, 2),
) {
    (Err(Outside), Err(OverCellBudget), Err(Empty), Err(Outside)) => Bool.True
    _ => Bool.False
}

paste_fixture : DenseGrid(U64)
paste_fixture = DenseGrid.from_cells(2, 2, 4, [50, 60, 90, 100]) ?? crash "exact patch"

expect match DenseGrid.paste(window_fixture, 1, 1, 4, paste_fixture) {
    Err(_) => Bool.False
    Ok(changed) => DenseGrid.values(changed) == [0, 1, 2, 3, 4, 50, 60, 7, 8, 90, 100, 11]
        and DenseGrid.dimensions(changed) == { columns: 4, rows: 3 }
        and DenseGrid.values(window_fixture) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
}

expect match (
    DenseGrid.paste(window_fixture, 1, 1, 3, paste_fixture),
    DenseGrid.paste(window_fixture, 3, 1, 4, paste_fixture),
    DenseGrid.paste(window_fixture, 0, 2, 4, paste_fixture),
    DenseGrid.paste(window_fixture, 0, 18446744073709551615, 4, paste_fixture),
) {
    (Err(OverCellBudget), Err(Outside), Err(Outside), Err(Outside)) => Bool.True
    _ => Bool.False
}

expect match DenseGrid.paste(window_fixture, 0, 0, 12, window_fixture) {
    Err(_) => Bool.False
    Ok(changed) => DenseGrid.values(changed) == DenseGrid.values(window_fixture)
}

expect match DenseGrid.fill_rectangle(window_fixture, 2, 1, 2, 2, 4, 77) {
    Err(_) => Bool.False
    Ok(changed) => DenseGrid.values(changed) == [0, 1, 2, 3, 4, 5, 77, 77, 8, 9, 77, 77]
        and DenseGrid.dimensions(changed) == { columns: 4, rows: 3 }
        and DenseGrid.values(window_fixture) == [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
}

expect match (
    DenseGrid.fill_rectangle(window_fixture, 2, 1, 2, 2, 3, 77),
    DenseGrid.fill_rectangle(window_fixture, 2, 1, 0, 2, 4, 77),
    DenseGrid.fill_rectangle(window_fixture, 3, 1, 2, 2, 4, 77),
) {
    (Err(OverCellBudget), Err(Empty), Err(Outside)) => Bool.True
    _ => Bool.False
}

expect DenseGrid.len(window_fixture) == 12
expect DenseGrid.contains(window_fixture, 3, 2)
expect !DenseGrid.contains(window_fixture, 4, 0)
expect !DenseGrid.contains(window_fixture, 0, 3)
expect DenseGrid.count_if(window_fixture, |v| v % 2 == 0) == 6

expect match DenseGrid.update(window_fixture, 2, 1, |v| v + 100) {
    Err(_) => Bool.False
    Ok(updated) => DenseGrid.get(updated, 2, 1) == Ok(106)
        and DenseGrid.get(window_fixture, 2, 1) == Ok(6)
}

expect match DenseGrid.update(window_fixture, 4, 1, |v| v + 1) {
    Err(Outside) => Bool.True
    _ => Bool.False
}
