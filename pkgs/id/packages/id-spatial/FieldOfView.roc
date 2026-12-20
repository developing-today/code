import GridLine
import Visibility

## A bounded radial scan for small tile maps, not a shadowcasting algorithm.
FieldOfView := {}.{
    Result := { visible : List(GridLine.Cell), trace_cells : U64 }.{}
    Failure := [RadiusTooLarge, OverTraceBudget, TraceFailure(GridLine.Failure)].{}

    ## Includes the origin. Checks the full geometric cost before calling
    ## opacity; trace_cells includes even rays stopped early by walls.
    scan : GridLine.Bounds, GridLine.Cell, U64, U64, (GridLine.Cell -> Bool) ->
        Try(Result, Failure)
    scan = |bounds, origin, radius, max_trace_cells, opaque| {
        if radius > 16 { Err(Failure.RadiusTooLarge) }
        else { match GridLine.trace(bounds, origin, origin, 1) {
            Err(reason) => Err(Failure.TraceFailure(reason))
            Ok(_) => {
                candidates = neighborhood(bounds, origin, radius)
                cost = List.fold(candidates, 0, |sum, p| sum + trace_cost(origin, p))
                if cost > max_trace_cells { Err(Failure.OverTraceBudget) }
                else {
                    scan_result = List.fold_until(candidates, Ok([]), |progress, p| match progress {
                        Err(reason) => Break(Err(reason))
                        Ok(visible) => match Visibility.clear(bounds, origin, p, trace_cost(origin, p), opaque) {
                            Err(reason) => Break(Err(Failure.TraceFailure(reason)))
                            Ok(Bool.False) => Continue(Ok(visible))
                            Ok(Bool.True) => Continue(Ok(List.append(visible, p)))
                        }
                    })
                    match scan_result {
                        Err(reason) => Err(reason)
                        Ok(visible) => Ok({ visible, trace_cells: cost })
                    }
                }
            }
        } }
    }
}

distance : U64, U64 -> U64
distance = |a, b| if a >= b { a - b } else { b - a }

trace_cost : GridLine.Cell, GridLine.Cell -> U64
trace_cost = |a, b| {
    dx = distance(a.x, b.x)
    dy = distance(a.y, b.y)
    if dx >= dy { dx + 1 } else { dy + 1 }
}

neighborhood : GridLine.Bounds, GridLine.Cell, U64 -> List(GridLine.Cell)
neighborhood = |bounds, origin, radius| {
    left = if origin.x > radius { origin.x - radius } else { 0 }
    top = if origin.y > radius { origin.y - radius } else { 0 }
    right = if origin.x + radius < bounds.columns { origin.x + radius } else { bounds.columns - 1 }
    bottom = if origin.y + radius < bounds.rows { origin.y + radius } else { bounds.rows - 1 }
    width = right - left + 1
    height = bottom - top + 1
    points = List.map_with_index(List.repeat(Bool.True, width * height), |_, i|
        { x: left + i % width, y: top + i / width }
    )
    List.fold(points, [], |cells, p| {
        if distance(p.x, origin.x) + distance(p.y, origin.y) <= radius { List.append(cells, p) }
        else { cells }
    })
}
