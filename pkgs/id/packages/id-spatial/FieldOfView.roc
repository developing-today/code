import GridLine
import Visibility

## A bounded radial scan for small tile maps, not a shadowcasting algorithm.
FieldOfView := {}.{
    Result := { visible : List(GridLine.Cell), trace_cells : U64 }.{}
    Failure := [RadiusTooLarge, OverTraceBudget, TraceFailure(GridLine.Failure)].{}

    ## Maximum supported scan radius per observer.
    max_radius : U64
    max_radius = 16

    ## Maximum supported observer count in a single group scan.
    max_observers : U64
    max_observers = 16

    ## Count of visible cells returned by a scan result.
    visible_count : Result -> U64
    visible_count = |result| List.len(result.visible)

    ## Return Bool.True when the given cell is included in a scan result.
    contains : Result, GridLine.Cell -> Bool
    contains = |result, target| List.any(result.visible, |p| p.x == target.x and p.y == target.y)

    ## Share of visible cells relative to total_cells in basis points (0..10000).
    ## Returns 0 when total_cells is 0 and saturates at 10000.
    visible_ratio_bps : Result, U64 -> U64
    visible_ratio_bps = |result, total_cells| {
        if total_cells == 0 {
            0
        } else {
            seen = List.len(result.visible)
            if seen >= total_cells { 10000 } else { (seen * 10000) / total_cells }
        }
    }

    ## Preflight check: Bool.True iff trace_budget succeeds within max_trace_cells.
    within_budget : GridLine.Bounds, GridLine.Cell, U64, U64 -> Bool
    within_budget = |bounds, origin, radius, max_trace_cells| match trace_budget(bounds, origin, radius) {
        Ok(cost) => cost <= max_trace_cells
        Err(_) => Bool.False
    }

    ## Shaped preflight check: Bool.True iff trace_budget_shape succeeds within max_trace_cells.
    within_budget_shape : GridLine.Bounds, GridLine.Cell, U64, Shape, U64 -> Bool
    within_budget_shape = |bounds, origin, radius, shape, max_trace_cells| match trace_budget_shape(bounds, origin, radius, shape) {
        Ok(cost) => cost <= max_trace_cells
        Err(_) => Bool.False
    }

    ## Exact geometric budget required by scan, without inspecting opacity.
    trace_budget : GridLine.Bounds, GridLine.Cell, U64 -> Try(U64, Failure)
    trace_budget = |bounds, origin, radius| match prepare(bounds, origin, radius) {
        Err(reason) => Err(reason)
        Ok(plan) => Ok(plan.cost)
    }

    ## Includes the origin. Checks the full geometric cost before calling
    ## opacity; trace_cells includes even rays stopped early by walls.
    scan : GridLine.Bounds, GridLine.Cell, U64, U64, (GridLine.Cell -> Bool) ->
        Try(Result, Failure)
    scan = |bounds, origin, radius, max_trace_cells, opaque| match prepare(bounds, origin, radius) {
        Err(reason) => Err(reason)
        Ok(plan) => if plan.cost > max_trace_cells { Err(Failure.OverTraceBudget) }
            else { run_plan(bounds, plan, opaque) }
    }

    Shape := [Diamond, Square].{}

    trace_budget_shape : GridLine.Bounds, GridLine.Cell, U64, Shape -> Try(U64, Failure)
    trace_budget_shape = |bounds, origin, radius, shape| match prepare_shape(bounds, origin, radius, shape) {
        Err(reason) => Err(reason)
        Ok(plan) => Ok(plan.cost)
    }

    ## The shape chooses targets, not the ray's wall or corner policy.
    scan_shape : GridLine.Bounds, GridLine.Cell, U64, Shape, U64, (GridLine.Cell -> Bool) -> Try(Result, Failure)
    scan_shape = |bounds, origin, radius, shape, max_trace_cells, opaque| match prepare_shape(bounds, origin, radius, shape) {
        Err(reason) => Err(reason)
        Ok(plan) => if plan.cost > max_trace_cells { Err(Failure.OverTraceBudget) }
            else { run_plan(bounds, plan, opaque) }
    }

    Observer := { cell : GridLine.Cell, radius : U64 }.{}
    GroupFailure := [TooManyObservers, Scan(Failure)].{}

    ## Exact aggregate budget for scan_many. Overlapping rays both count.
    trace_budget_many : GridLine.Bounds, List(Observer) -> Try(U64, GroupFailure)
    trace_budget_many = |bounds, observers| match prepare_group(bounds, observers) {
        Err(reason) => Err(reason)
        Ok((cost, _)) => Ok(cost)
    }

    ## Report a row-major union for up to 16 observers against one
    ## geometric trace budget. Overlapping rays count separately.
    scan_many : GridLine.Bounds, List(Observer), U64, (GridLine.Cell -> Bool) -> Try(Result, GroupFailure)
    scan_many = |bounds, observers, maximum, opaque| match prepare_group(bounds, observers) {
        Err(reason) => Err(reason)
        Ok((cost, plans)) => if cost > maximum { Err(GroupFailure.Scan(Failure.OverTraceBudget)) }
            else { match union_plans(bounds, plans, opaque) {
                Err(reason) => Err(GroupFailure.Scan(reason))
                Ok(seen) => Ok({ visible: List.sort_with(seen.cells, row_order), trace_cells: cost })
            } }
    }
    ShapedObserver := { cell : GridLine.Cell, radius : U64, shape : Shape }.{}

    ## Each observer contributes its own geometric cost even when
    ## targets overlap. The shape is not a team or admission policy.
    trace_budget_many_shapes : GridLine.Bounds, List(ShapedObserver) -> Try(U64, GroupFailure)
    trace_budget_many_shapes = |bounds, observers| match prepare_shaped_group(bounds, observers) {
        Err(reason) => Err(reason)
        Ok((cost, _)) => Ok(cost)
    }

    scan_many_shapes : GridLine.Bounds, List(ShapedObserver), U64, (GridLine.Cell -> Bool) -> Try(Result, GroupFailure)
    scan_many_shapes = |bounds, observers, maximum, opaque| match prepare_shaped_group(bounds, observers) {
        Err(reason) => Err(reason)
        Ok((cost, plans)) => if cost > maximum { Err(GroupFailure.Scan(Failure.OverTraceBudget)) }
            else { match union_plans(bounds, plans, opaque) {
                Err(reason) => Err(GroupFailure.Scan(reason))
                Ok(seen) => Ok({ visible: List.sort_with(seen.cells, row_order), trace_cells: cost })
            } }
    }

}

Plan : { origin : GridLine.Cell, candidates : List(GridLine.Cell), cost : U64 }

prepare_group : GridLine.Bounds, List(FieldOfView.Observer) -> Try((U64, List(Plan)), FieldOfView.GroupFailure)
prepare_group = |bounds, observers| {
    if List.len(observers) > FieldOfView.max_observers { Err(FieldOfView.GroupFailure.TooManyObservers) }
    else { prepare_shaped_group(bounds, List.map(observers, |eye|
        { cell: eye.cell, radius: eye.radius, shape: FieldOfView.Shape.Diamond })) }
}

prepare_shaped_group : GridLine.Bounds, List(FieldOfView.ShapedObserver) -> Try((U64, List(Plan)), FieldOfView.GroupFailure)
prepare_shaped_group = |bounds, observers| {
    zero : GridLine.Cell
    zero = { x: 0, y: 0 }
    if List.len(observers) > FieldOfView.max_observers { Err(FieldOfView.GroupFailure.TooManyObservers) }
    else { match prepare(bounds, zero, 0) {
        Err(reason) => Err(FieldOfView.GroupFailure.Scan(reason))
        Ok(_) => List.fold_until(observers, Ok((0.U64, [])), |prior, eye| match prior {
            Err(reason) => Break(Err(reason))
            Ok((cost, plans)) => match prepare_shape(bounds, eye.cell, eye.radius, eye.shape) {
                Err(reason) => Break(Err(FieldOfView.GroupFailure.Scan(reason)))
                Ok(plan) => Continue(Ok((cost + plan.cost, List.append(plans, plan))))
            }
        })
    } }
}

prepare : GridLine.Bounds, GridLine.Cell, U64 -> Try(Plan, FieldOfView.Failure)
prepare = |bounds, origin, radius| prepare_shape(bounds, origin, radius, FieldOfView.Shape.Diamond)

prepare_shape : GridLine.Bounds, GridLine.Cell, U64, FieldOfView.Shape -> Try(Plan, FieldOfView.Failure)
prepare_shape = |bounds, origin, radius, shape| {
    if radius > FieldOfView.max_radius { Err(FieldOfView.Failure.RadiusTooLarge) }
    else { match GridLine.trace(bounds, origin, origin, 1) {
        Err(reason) => Err(FieldOfView.Failure.TraceFailure(reason))
        Ok(_) => {
            candidates = neighborhood(bounds, origin, radius, shape)
            cost = List.fold(candidates, 0, |sum, p| sum + trace_cost(origin, p))
            Ok({ origin, candidates, cost })
        }
    } }
}

run_plan : GridLine.Bounds, Plan, (GridLine.Cell -> Bool) -> Try(FieldOfView.Result, FieldOfView.Failure)
run_plan = |bounds, plan, opaque| {
    result = List.fold_until(plan.candidates, Ok([]), |progress, p| match progress {
        Err(reason) => Break(Err(reason))
        Ok(visible) => match Visibility.clear(bounds, plan.origin, p, trace_cost(plan.origin, p), opaque) {
            Err(reason) => Break(Err(FieldOfView.Failure.TraceFailure(reason)))
            Ok(Bool.False) => Continue(Ok(visible))
            Ok(Bool.True) => Continue(Ok(List.append(visible, p)))
        }
    })
    match result {
        Err(reason) => Err(reason)
        Ok(visible) => Ok({ visible, trace_cells: plan.cost })
    }
}

Union : { cells : List(GridLine.Cell), seen : Dict(U64, Bool) }

union_plans : GridLine.Bounds, List(Plan), (GridLine.Cell -> Bool) -> Try(Union, FieldOfView.Failure)
union_plans = |bounds, plans, opaque| {
    initial : Union
    initial = { cells: [], seen: Dict.empty() }
    List.fold(plans, Ok(initial), |prior, plan| match prior {
        Err(reason) => Err(reason)
        Ok(collected) => match run_plan(bounds, plan, opaque) {
            Err(reason) => Err(reason)
            Ok(result) => Ok(List.fold(result.visible, collected, |acc, p| {
                key = p.y * bounds.columns + p.x
                if Dict.contains(acc.seen, key) { acc }
                else { { cells: List.append(acc.cells, p), seen: Dict.insert(acc.seen, key, Bool.True) } }
            }))
        }
    })
}

row_order : GridLine.Cell, GridLine.Cell -> [Before, Same, After]
row_order = |a, b| {
    if a.y < b.y or (a.y == b.y and a.x < b.x) { Before }
    else if a.y == b.y and a.x == b.x { Same }
    else { After }
}

distance : U64, U64 -> U64
distance = |a, b| if a >= b { a - b } else { b - a }

trace_cost : GridLine.Cell, GridLine.Cell -> U64
trace_cost = |a, b| {
    dx = distance(a.x, b.x)
    dy = distance(a.y, b.y)
    if dx >= dy { dx + 1 } else { dy + 1 }
}

neighborhood : GridLine.Bounds, GridLine.Cell, U64, FieldOfView.Shape -> List(GridLine.Cell)
neighborhood = |bounds, origin, radius, shape| {
    left = if origin.x > radius { origin.x - radius } else { 0 }
    top = if origin.y > radius { origin.y - radius } else { 0 }
    right = if origin.x + radius < bounds.columns { origin.x + radius } else { bounds.columns - 1 }
    bottom = if origin.y + radius < bounds.rows { origin.y + radius } else { bounds.rows - 1 }
    width = right - left + 1
    height = bottom - top + 1
    points = List.map_with_index(List.repeat(Bool.True, width * height), |_, i|
        { x: left + i % width, y: top + i / width }
    )
    match shape {
        FieldOfView.Shape.Square => points
        FieldOfView.Shape.Diamond => List.keep_if(points, |p| distance(p.x, origin.x) + distance(p.y, origin.y) <= radius)
    }
}
