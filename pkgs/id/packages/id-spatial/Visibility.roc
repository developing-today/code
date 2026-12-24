import GridLine

## A tile-map visibility policy, not a field-of-view or supercover scan.
Visibility := {}.{
    ## Structured line-of-sight result identifying the first interior blocker
    ## or the pair of opaque shoulders pinching a diagonal step.
    Hit := [Clear, BlockedAt(GridLine.Cell), CornerBlocked(GridLine.Cell, GridLine.Cell)].{}

    Prefix := { cells : List(GridLine.Cell), hit : Hit }.{}

    ## Include the origin and stop before an obstructed step.
    ## A clear ray includes the finish, even when the finish is opaque.
    visible_prefix : GridLine.Bounds, GridLine.Cell, GridLine.Cell, U64, (GridLine.Cell -> Bool) ->
        Try(Prefix, GridLine.Failure)
    visible_prefix = |bounds, start, finish, max_cells, opaque| match GridLine.trace(bounds, start, finish, max_cells) {
        Err(reason) => Err(reason)
        Ok(cells) => {
            result = walk_hit(cells, 1, start, opaque)
            Ok({ cells: List.take_first(cells, result.count), hit: result.hit })
        }
    }

    ## Trace the line of sight and report whether it is clear or where it first fails.
    ## Endpoints can be opaque and still visible. An opaque interior tile
    ## or two opaque shoulders at a diagonal step block the view.
    inspect : GridLine.Bounds, GridLine.Cell, GridLine.Cell, U64, (GridLine.Cell -> Bool) ->
        Try(Hit, GridLine.Failure)
    inspect = |bounds, start, finish, max_cells, opaque| match GridLine.trace(bounds, start, finish, max_cells) {
        Err(reason) => Err(reason)
        Ok(cells) => {
            result = walk_hit(cells, 1, start, opaque)
            Ok(result.hit)
        }
    }

    ## Endpoints can be opaque and still visible. An opaque interior tile
    ## or two opaque shoulders at a diagonal step block the view.
    clear : GridLine.Bounds, GridLine.Cell, GridLine.Cell, U64, (GridLine.Cell -> Bool) ->
        Try(Bool, GridLine.Failure)
    clear = |bounds, start, finish, max_cells, opaque| match inspect(bounds, start, finish, max_cells, opaque) {
        Err(reason) => Err(reason)
        Ok(Hit.Clear) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
    }
}

walk_hit : List(GridLine.Cell), U64, GridLine.Cell, (GridLine.Cell -> Bool) -> { hit : Visibility.Hit, count : U64 }
walk_hit = |cells, index, previous, opaque| match List.get(cells, index) {
    Err(_) => { hit: Visibility.Hit.Clear, count: List.len(cells) }
    Ok(next) => {
        shoulder_a = { x: previous.x, y: next.y }
        shoulder_b = { x: next.x, y: previous.y }
        corner_closed = previous.x != next.x and previous.y != next.y
            and opaque(shoulder_a) and opaque(shoulder_b)
        if corner_closed { { hit: Visibility.Hit.CornerBlocked(shoulder_a, shoulder_b), count: index } }
        else if index + 1 < List.len(cells) and opaque(next) { { hit: Visibility.Hit.BlockedAt(next), count: index } }
        else { walk_hit(cells, index + 1, next, opaque) }
    }
}
