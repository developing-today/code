## Row-major geometry for bounded dense simulations. No allocation or host state.
DenseGrid := {}.{
    Point := { x : U32, y : U32 }.{}
    Failure := [EmptyGrid, OverCellBudget, OutsideGrid].{}

    ## A caller-supplied limit bounds the number of addressable cells. The
    ## product of two U32 axes fits in U64 even at their maximum values.
    cell_count : U32, U32, U32 -> Try(U32, Failure)
    cell_count = |width, height, max_cells| {
        total = width.to_u64() * height.to_u64()
        if total == 0 {
            Err(Failure.EmptyGrid)
        } else if total > max_cells.to_u64() {
            Err(Failure.OverCellBudget)
        } else {
            Ok(total.to_u32_wrap())
        }
    }

    ## Zero-based row-major index. A coordinate cannot cross a row boundary.
    index : U32, U32, U32, Point -> Try(U32, Failure)
    index = |width, height, max_cells, point| match cell_count(width, height, max_cells) {
        Err(reason) => Err(reason)
        Ok(_) =>
            if point.x >= width or point.y >= height {
                Err(Failure.OutsideGrid)
            } else {
                Ok(point.y * width + point.x)
            }
    }

    ## Exact inverse of index for an accepted grid and in-bounds cell.
    point_at : U32, U32, U32, U32 -> Try(Point, Failure)
    point_at = |width, height, max_cells, index_value| match cell_count(width, height, max_cells) {
        Err(reason) => Err(reason)
        Ok(count) =>
            if index_value >= count {
                Err(Failure.OutsideGrid)
            } else {
                Ok({ x: index_value % width, y: index_value / width })
            }
    }
}
