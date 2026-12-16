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
