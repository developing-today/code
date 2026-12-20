import GridLine

## A tile-map visibility policy, not a field-of-view or supercover scan.
Visibility := {}.{
    ## Endpoints can be opaque and still visible. An opaque interior tile
    ## or two opaque shoulders at a diagonal step block the view.
    clear : GridLine.Bounds, GridLine.Cell, GridLine.Cell, U64, (GridLine.Cell -> Bool) ->
        Try(Bool, GridLine.Failure)
    clear = |bounds, start, finish, max_cells, opaque| match GridLine.trace(bounds, start, finish, max_cells) {
        Err(reason) => Err(reason)
        Ok(cells) => Ok(walk(cells, 1, start, opaque))
    }
}

walk : List(GridLine.Cell), U64, GridLine.Cell, (GridLine.Cell -> Bool) -> Bool
walk = |cells, index, previous, opaque| match List.get(cells, index) {
    Err(_) => Bool.True
    Ok(next) => {
        corner_closed = previous.x != next.x and previous.y != next.y
            and opaque({ x: previous.x, y: next.y }) and opaque({ x: next.x, y: previous.y })
        if corner_closed { Bool.False }
        else if index + 1 < List.len(cells) and opaque(next) { Bool.False }
        else { walk(cells, index + 1, next, opaque) }
    }
}
