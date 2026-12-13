import sim.DenseGrid

Consumer := {}.{}

round_trip : U32 -> Bool
round_trip = |cell| match DenseGrid.point_at(7, 5, 35, cell) {
    Err(_) => Bool.False
    Ok(point) => {
        matches = point.x == cell % 7 and point.y == cell / 7 and
            DenseGrid.index(7, 5, 35, point) == Ok(cell)
        matches and if cell == 34 { Bool.True } else { round_trip(cell + 1) }
    }
}

expect round_trip(0)

expect DenseGrid.cell_count(7, 5, 35) == Ok(35) and
    DenseGrid.cell_count(7, 5, 34) == Err(DenseGrid.Failure.OverCellBudget) and
    DenseGrid.cell_count(0, 5, 35) == Err(DenseGrid.Failure.EmptyGrid) and
    DenseGrid.cell_count(7, 0, 35) == Err(DenseGrid.Failure.EmptyGrid)

expect DenseGrid.index(7, 5, 35, { x: 7, y: 0 }) == Err(DenseGrid.Failure.OutsideGrid) and
    DenseGrid.index(7, 5, 35, { x: 0, y: 5 }) == Err(DenseGrid.Failure.OutsideGrid) and
    DenseGrid.point_at(7, 5, 35, 35) == Err(DenseGrid.Failure.OutsideGrid)

expect DenseGrid.cell_count(4294967295, 4294967295, 4294967295) == Err(DenseGrid.Failure.OverCellBudget) and
    DenseGrid.cell_count(4294967295, 1, 4294967295) == Ok(4294967295) and
    DenseGrid.index(4294967295, 1, 4294967295, { x: 4294967294, y: 0 }) == Ok(4294967294) and
    DenseGrid.point_at(4294967295, 1, 4294967295, 4294967294) == Ok({ x: 4294967294, y: 0 })
