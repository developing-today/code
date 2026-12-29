## Deterministic equal-cost cardinal paths on small grids.
GridPath := {}.{
    Bounds := { columns : U64, rows : U64 }.{}
    Cell := { x : U64, y : U64 }.{}
    Failure := [InvalidBounds, Outside, BlockedEndpoint, SearchLimit, Unreachable].{}

    ## Includes start and goal. The search budget counts cells taken from
    ## the search queue, including the goal. The map and callback stay local.
    shortest : Bounds, Cell, Cell, U64, (Cell -> Bool) -> Try(List(Cell), Failure)
    shortest = |bounds, start, goal, max_visited, walkable| {
        if bounds.columns == 0 or bounds.rows == 0 or bounds.rows > 4096 / bounds.columns {
            Err(Failure.InvalidBounds)
        } else if !inside(bounds, start) or !inside(bounds, goal) {
            Err(Failure.Outside)
        } else if !walkable(start) or !walkable(goal) {
            Err(Failure.BlockedEndpoint)
        } else {
            start_key = key(bounds, start)
            goal_key = key(bounds, goal)
            search(bounds, start_key, goal_key, max_visited, walkable,
                { queue: [start_key], index: 0, parents: Dict.insert(Dict.empty(), start_key, start_key) })
        }
    }

    WeightedFailure := [InvalidBounds, Outside, InvalidCosts, BlockedEndpoint, SearchLimit, Unreachable].{}
    WeightedPath := { cells : List(Cell), cost : U64 }.{}

    ## Costs are row-major, zero blocks entry, and positive values price
    ## entering a cell. The start is free. Equal frontier costs settle
    ## in row-major order; a tied parent is not replaced.
    cheapest : Bounds, Cell, Cell, U64, List(U64) -> Try(WeightedPath, WeightedFailure)
    cheapest = |bounds, start, goal, max_settled, costs|
        plan_weighted(bounds, start, goal, max_settled, costs, Bool.False)

    ## Same optimal entry cost, but use a lower bound to prioritize the
    ## goal. Ties prefer smaller remaining lower bound, then row-major.
    cheapest_astar : Bounds, Cell, Cell, U64, List(U64) -> Try(WeightedPath, WeightedFailure)
    cheapest_astar = |bounds, start, goal, max_settled, costs|
        plan_weighted(bounds, start, goal, max_settled, costs, Bool.True)

    Reach := { cell : Cell, cost : U64 }.{}

    ## Enumerate cells within the inclusive entry-cost ceiling. Stable order:
    ## increasing cost, then row-major index. The start has cost zero.
    reachable : Bounds, Cell, U64, U64, List(U64) -> Try(List(Reach), WeightedFailure)
    reachable = |bounds, start, max_cost, max_settled, costs| {
        if bounds.columns == 0 or bounds.rows == 0 or bounds.rows > 256 / bounds.columns {
            Err(WeightedFailure.InvalidBounds)
        } else if !inside(bounds, start) {
            Err(WeightedFailure.Outside)
        } else if List.len(costs) != bounds.rows * bounds.columns or List.any(costs, |cost| cost > 65_535) {
            Err(WeightedFailure.InvalidCosts)
        } else {
            first = key(bounds, start)
            if (List.get(costs, first) ?? 0) == 0 { Err(WeightedFailure.BlockedEndpoint) }
            else {
                keys = List.map_with_index(costs, |_, i| i)
                collect_reachable(bounds, max_cost, max_settled, costs, keys,
                    { closed: Dict.empty(), distances: Dict.insert(Dict.empty(), first, 0), results: [] })
            }
        }
    }


    Direction := [AtGoal, Toward(Cell)].{}
    Flow := { cell : Cell, cost : U64, step : Direction }.{}

    ## Reverse weighted search toward one goal. Predecessors pay the cost
    ## of entering the settled cell, not of standing on their own cell.
    flow_to : Bounds, Cell, U64, List(U64) -> Try(List(Flow), WeightedFailure)
    flow_to = |bounds, goal, max_settled, costs| {
        if bounds.columns == 0 or bounds.rows == 0 or bounds.rows > 256 / bounds.columns {
            Err(WeightedFailure.InvalidBounds)
        } else if !inside(bounds, goal) {
            Err(WeightedFailure.Outside)
        } else if List.len(costs) != bounds.rows * bounds.columns or List.any(costs, |cost| cost > 65_535) {
            Err(WeightedFailure.InvalidCosts)
        } else {
            root = key(bounds, goal)
            if (List.get(costs, root) ?? 0) == 0 { Err(WeightedFailure.BlockedEndpoint) }
            else { build_flow(bounds, [root], max_settled, costs) }
        }
    }

    MultiFailure := [InvalidGoalCount, Search(WeightedFailure)].{}

    ## One shared reverse search toward the cheapest of the given goals.
    ## Duplicates within the input limit are harmless. A tied step uses
    ## the same deterministic frontier order as the single-goal search.
    flow_to_any : Bounds, List(Cell), U64, List(U64) -> Try(List(Flow), MultiFailure)
    flow_to_any = |bounds, goals, max_settled, costs| {
        if bounds.columns == 0 or bounds.rows == 0 or bounds.rows > 256 / bounds.columns {
            Err(MultiFailure.Search(WeightedFailure.InvalidBounds))
        } else if List.len(goals) == 0 or List.len(goals) > 256 {
            Err(MultiFailure.InvalidGoalCount)
        } else if List.any(goals, |goal| !inside(bounds, goal)) {
            Err(MultiFailure.Search(WeightedFailure.Outside))
        } else if List.len(costs) != bounds.rows * bounds.columns or List.any(costs, |cost| cost > 65_535) {
            Err(MultiFailure.Search(WeightedFailure.InvalidCosts))
        } else {
            roots = List.map(goals, |goal| key(bounds, goal))
            if List.any(roots, |root| (List.get(costs, root) ?? 0) == 0) {
                Err(MultiFailure.Search(WeightedFailure.BlockedEndpoint))
            } else { match build_flow(bounds, roots, max_settled, costs) {
                Ok(result) => Ok(result)
                Err(reason) => Err(MultiFailure.Search(reason))
            } }
        }
    }

    FlowRouteFailure := [InvalidBounds, Outside, InvalidField, Unreachable, SearchLimit].{}

    ## Reuse one flow field for path previews from multiple start cells.
    ## The cell budget includes start and goal. No partial path is returned.
    route_from_flow : Bounds, Cell, U64, List(Flow) -> Try(WeightedPath, FlowRouteFailure)
    route_from_flow = |bounds, start, max_cells, field| {
        if !valid_flow_bounds(bounds) { Err(FlowRouteFailure.InvalidBounds) }
        else if !inside(bounds, start) { Err(FlowRouteFailure.Outside) }
        else { match index_flow(bounds, field) {
            Err(reason) => Err(reason)
            Ok(entries) => route_indexed(bounds, start, max_cells, entries)
        } }
    }

    BatchRouteFailure := [TooManyStarts, Field(FlowRouteFailure)].{}

    ## Index one flow field for up to 16 previews, in start order.
    ## The cell budget applies independently to each preview.
    routes_from_flow : Bounds, List(Cell), U64, List(Flow) ->
        Try(List(Try(WeightedPath, FlowRouteFailure)), BatchRouteFailure)
    routes_from_flow = |bounds, starts, max_cells, field| {
        if List.len(starts) > 16 { Err(BatchRouteFailure.TooManyStarts) }
        else if !valid_flow_bounds(bounds) { Err(BatchRouteFailure.Field(FlowRouteFailure.InvalidBounds)) }
        else { match index_flow(bounds, field) {
            Err(reason) => Err(BatchRouteFailure.Field(reason))
            Ok(entries) => Ok(List.map(starts, |start| route_indexed(bounds, start, max_cells, entries)))
        } }
    }

    RouteCostFailure := [InvalidBounds, InvalidCosts, InvalidRouteLength, Outside, Blocked, NonCardinal].{}

    ## Price a supplied route on the current grid without searching.
    ## Valid walks of 1–256 cells may revisit cells and pay on each entry.
    route_cost : Bounds, List(Cell), List(U64) -> Try(U64, RouteCostFailure)
    route_cost = |bounds, route, costs| {
        if !valid_flow_bounds(bounds) { Err(RouteCostFailure.InvalidBounds) }
        else if List.len(costs) != bounds.rows * bounds.columns or List.any(costs, |fee| fee > 65_535) {
            Err(RouteCostFailure.InvalidCosts)
        } else if List.len(route) > 256 { Err(RouteCostFailure.InvalidRouteLength) }
        else { match List.get(route, 0) {
            Err(_) => Err(RouteCostFailure.InvalidRouteLength)
            Ok(start) => {
                rows = List.map_with_index(route, |cell, index| { cell, index })
                priced = List.fold_until(rows, Ok({ prior: start, total: 0.U64 }), |acc, row| match acc {
                    Err(reason) => Break(Err(reason))
                    Ok(state) => if !inside(bounds, row.cell) { Break(Err(RouteCostFailure.Outside)) }
                        else {
                            at = key(bounds, row.cell)
                            entry = List.get(costs, at) ?? 0
                            if entry == 0 { Break(Err(RouteCostFailure.Blocked)) }
                            else if row.index == 0 { Continue(acc) }
                            else if !List.any(neighbors(bounds, key(bounds, state.prior)), |near| near == at) {
                                Break(Err(RouteCostFailure.NonCardinal))
                            } else { Continue(Ok({ prior: row.cell, total: state.total + entry })) }
                        }
                })
                match priced {
                    Ok(state) => Ok(state.total)
                    Err(reason) => Err(reason)
                }
            }
        } }
    }


    ## Return the longest affordable prefix of a supplied walk. Validate
    ## every step first, including the steps outside the returned preview.
    route_prefix : Bounds, List(Cell), List(U64), U64 -> Try(WeightedPath, RouteCostFailure)
    route_prefix = |bounds, route, costs, budget| match route_cost(bounds, route, costs) {
        Err(reason) => Err(reason)
        Ok(full_cost) => if full_cost <= budget { Ok({ cells: route, cost: full_cost }) }
            else {
                prefix = List.fold_until(List.drop_first(route, 1), { count: 1.U64, spent: 0.U64 }, |state, cell| {
                    entry = List.get(costs, key(bounds, cell)) ?? 0
                    if entry > budget - state.spent { Break(state) }
                    else { Continue({ count: state.count + 1, spent: state.spent + entry }) }
                })
                Ok({ cells: List.take_first(route, prefix.count), cost: prefix.spent })
            }
    }
    WalkStop := [Fits, NeedMore(U64)].{}
    WalkBudget := { affordable : WeightedPath, remaining : U64, stop : WalkStop }.{}

    ## Report spare allowance and the additional cost of the first
    ## unaffordable entry. The supplied walk is still validated in full.
    walk_budget : Bounds, List(Cell), List(U64), U64 -> Try(WalkBudget, RouteCostFailure)
    walk_budget = |bounds, route, costs, budget| match route_prefix(bounds, route, costs, budget) {
        Err(reason) => Err(reason)
        Ok(affordable) => {
            remaining = budget - affordable.cost
            stop = match List.get(route, List.len(affordable.cells)) {
                Err(_) => WalkStop.Fits
                Ok(cell) => {
                    entry = List.get(costs, key(bounds, cell)) ?? 0
                    WalkStop.NeedMore(entry - remaining)
                }
            }
            Ok({ affordable, remaining, stop })
        }
    }

    ## Whether `cell` lies within `[0, bounds.columns) x [0, bounds.rows)`.
    in_bounds : Bounds, Cell -> Bool
    in_bounds = |bounds, cell| inside(bounds, cell)

    ## Total number of cells in `bounds` (`columns * rows`), or zero when empty.
    cell_count : Bounds -> U64
    cell_count = |bounds| bounds.columns * bounds.rows

    ## Exact L1 (Manhattan) cardinal distance between two cells.
    manhattan_distance : Cell, Cell -> U64
    manhattan_distance = |a, b| axis_gap(a.x, b.x) + axis_gap(a.y, b.y)

    ## Whether two cells are directly adjacent along one cardinal step.
    is_cardinal_adjacent : Cell, Cell -> Bool
    is_cardinal_adjacent = |a, b| manhattan_distance(a, b) == 1

    ## Number of cardinal transitions in a walk (`len - 1`, or 0 for 0–1 cells).
    step_count : List(Cell) -> U64
    step_count = |cells| {
        len = List.len(cells)
        if len <= 1 { 0 } else { len - 1 }
    }

    ## Whether the full supplied walk fit within the budget in `walk_budget`.
    walk_fits_budget : WalkBudget -> Bool
    walk_fits_budget = |summary| match summary.stop {
        WalkStop.Fits => Bool.True
        WalkStop.NeedMore(_) => Bool.False
    }

    ## Additional budget required to afford the first unaffordable entry, or 0 if it fit.
    budget_shortfall : WalkBudget -> U64
    budget_shortfall = |summary| match summary.stop {
        WalkStop.Fits => 0
        WalkStop.NeedMore(needed) => needed
    }

}

State : { queue : List(U64), index : U64, parents : Dict(U64, U64) }

inside : GridPath.Bounds, GridPath.Cell -> Bool
inside = |b, p| p.x < b.columns and p.y < b.rows

key : GridPath.Bounds, GridPath.Cell -> U64
key = |b, p| p.y * b.columns + p.x

position : GridPath.Bounds, U64 -> GridPath.Cell
position = |b, i| { x: i % b.columns, y: i / b.columns }

neighbors : GridPath.Bounds, U64 -> List(U64)
neighbors = |b, i| {
    p = position(b, i)
    north = if p.y > 0 { [i - b.columns] } else { [] }
    east = if p.x + 1 < b.columns { [i + 1] } else { [] }
    south = if p.y + 1 < b.rows { [i + b.columns] } else { [] }
    west = if p.x > 0 { [i - 1] } else { [] }
    List.concat(List.concat(north, east), List.concat(south, west))
}

valid_flow_bounds : GridPath.Bounds -> Bool
valid_flow_bounds = |bounds| bounds.columns != 0 and bounds.rows != 0 and bounds.rows <= 256 / bounds.columns

index_flow : GridPath.Bounds, List(GridPath.Flow) -> Try(Dict(U64, GridPath.Flow), GridPath.FlowRouteFailure)
index_flow = |bounds, field| {
    if List.len(field) > bounds.rows * bounds.columns { Err(GridPath.FlowRouteFailure.InvalidField) }
    else { List.fold_until(field, Ok(Dict.empty()), |acc, row| match acc {
        Err(reason) => Break(Err(reason))
        Ok(entries) => if !inside(bounds, row.cell) { Break(Err(GridPath.FlowRouteFailure.InvalidField)) }
            else {
                at = key(bounds, row.cell)
                if Dict.contains(entries, at) { Break(Err(GridPath.FlowRouteFailure.InvalidField)) }
                else { Continue(Ok(Dict.insert(entries, at, row))) }
            }
    }) }
}

route_indexed : GridPath.Bounds, GridPath.Cell, U64, Dict(U64, GridPath.Flow) ->
    Try(GridPath.WeightedPath, GridPath.FlowRouteFailure)
route_indexed = |bounds, start, max_cells, entries| {
    if !inside(bounds, start) { Err(GridPath.FlowRouteFailure.Outside) }
    else { match Dict.get(entries, key(bounds, start)) {
        Err(_) => Err(GridPath.FlowRouteFailure.Unreachable)
        Ok(first) => follow_flow(bounds, first, first.cost, entries, max_cells, [])
    } }
}

follow_flow : GridPath.Bounds, GridPath.Flow, U64, Dict(U64, GridPath.Flow), U64, List(GridPath.Cell)
    -> Try(GridPath.WeightedPath, GridPath.FlowRouteFailure)
follow_flow = |bounds, current, cost, field, remaining, route| {
    if remaining == 0 { Err(GridPath.FlowRouteFailure.SearchLimit) }
    else {
        next_route = List.append(route, current.cell)
        match current.step {
            GridPath.Direction.AtGoal => if current.cost == 0 { Ok({ cells: next_route, cost }) }
                else { Err(GridPath.FlowRouteFailure.InvalidField) }
            GridPath.Direction.Toward(next) =>
                if !inside(bounds, next) or !List.any(neighbors(bounds, key(bounds, current.cell)),
                    |neighbor| neighbor == key(bounds, next)) { Err(GridPath.FlowRouteFailure.InvalidField) }
                else { match Dict.get(field, key(bounds, next)) {
                    Err(_) => Err(GridPath.FlowRouteFailure.InvalidField)
                    Ok(row) => if row.cost >= current.cost { Err(GridPath.FlowRouteFailure.InvalidField) }
                        else { follow_flow(bounds, row, cost, field, remaining - 1, next_route) }
                } }
        }
    }
}

search : GridPath.Bounds, U64, U64, U64, (GridPath.Cell -> Bool), State ->
    Try(List(GridPath.Cell), GridPath.Failure)
search = |b, start, goal, budget, walkable, state| match List.get(state.queue, state.index) {
    Err(_) => Err(GridPath.Failure.Unreachable)
    Ok(current) =>
        if state.index >= budget { Err(GridPath.Failure.SearchLimit) }
        else if current == goal { path(b, start, goal, state.parents, []) }
        else {
            next = List.fold(neighbors(b, current), { ..state, index: state.index + 1 }, |acc, candidate|
                if Dict.contains(acc.parents, candidate) or !walkable(position(b, candidate)) { acc }
                else { { ..acc, queue: List.append(acc.queue, candidate), parents: Dict.insert(acc.parents, candidate, current) } }
            )
            search(b, start, goal, budget, walkable, next)
        }
}

path : GridPath.Bounds, U64, U64, Dict(U64, U64), List(GridPath.Cell) ->
    Try(List(GridPath.Cell), GridPath.Failure)
path = |b, start, current, parents, backwards| {
    next = List.append(backwards, position(b, current))
    if current == start {
        len = List.len(next)
        Ok(List.map_with_index(next, |cell, index| List.get(next, len - 1 - index) ?? cell))
    } else { match Dict.get(parents, current) {
        Err(_) => Err(GridPath.Failure.Unreachable)
        Ok(parent) => path(b, start, parent, parents, next)
    } }
}

WeightedState : { count : U64, closed : Dict(U64, Bool), parents : Dict(U64, U64), distances : Dict(U64, U64) }
Frontier : [NoneReady, Candidate({ cell : U64, cost : U64 })]

plan_weighted : GridPath.Bounds, GridPath.Cell, GridPath.Cell, U64, List(U64), Bool ->
    Try(GridPath.WeightedPath, GridPath.WeightedFailure)
plan_weighted = |bounds, start, goal, max_settled, costs, use_heuristic| {
    if bounds.columns == 0 or bounds.rows == 0 or bounds.rows > 256 / bounds.columns {
        Err(GridPath.WeightedFailure.InvalidBounds)
    } else if !inside(bounds, start) or !inside(bounds, goal) {
        Err(GridPath.WeightedFailure.Outside)
    } else if List.len(costs) != bounds.rows * bounds.columns or List.any(costs, |cost| cost > 65_535) {
        Err(GridPath.WeightedFailure.InvalidCosts)
    } else {
        first = key(bounds, start)
        finish = key(bounds, goal)
        if (List.get(costs, first) ?? 0) == 0 or (List.get(costs, finish) ?? 0) == 0 {
            Err(GridPath.WeightedFailure.BlockedEndpoint)
        } else {
            minimum = if use_heuristic {
                List.fold(costs, 65_535.U64, |best, fee| if fee > 0 and fee < best { fee } else { best })
            } else { 0 }
            estimate = |index| if minimum == 0 { 0 } else {
                cell = position(bounds, index)
                (axis_gap(cell.x, goal.x) + axis_gap(cell.y, goal.y)) * minimum
            }
            keys = List.map_with_index(costs, |_, i| i)
            weighted_search(bounds, first, finish, max_settled, costs, keys, estimate, {
                count: 0, closed: Dict.empty(),
                parents: Dict.insert(Dict.empty(), first, first),
                distances: Dict.insert(Dict.empty(), first, 0),
            })
        }
    }
}

axis_gap : U64, U64 -> U64
axis_gap = |a, b| if a >= b { a - b } else { b - a }

next_frontier : List(U64), Dict(U64, Bool), Dict(U64, U64) -> Frontier
next_frontier = |keys, closed, distances| ranked_frontier(keys, closed, distances, |_| 0)

ranked_frontier : List(U64), Dict(U64, Bool), Dict(U64, U64), (U64 -> U64) -> Frontier
ranked_frontier = |keys, closed, distances, estimate|
    List.fold(keys, NoneReady, |best, cell| {
        if Dict.contains(closed, cell) { best }
        else { match Dict.get(distances, cell) {
            Err(_) => best
            Ok(cost) => match best {
                NoneReady => Candidate({ cell, cost })
                Candidate(old) => {
                    remaining = estimate(cell)
                    old_remaining = estimate(old.cell)
                    rank = cost + remaining
                    old_rank = old.cost + old_remaining
                    if rank < old_rank or (rank == old_rank and remaining < old_remaining) {
                        Candidate({ cell, cost })
                    } else { best }
                }
            }
        } }
    })

weighted_search : GridPath.Bounds, U64, U64, U64, List(U64), List(U64), (U64 -> U64), WeightedState ->
    Try(GridPath.WeightedPath, GridPath.WeightedFailure)
weighted_search = |b, first, goal, budget, costs, keys, estimate, state| {
    next = ranked_frontier(keys, state.closed, state.distances, estimate)
    match next {
        NoneReady => Err(GridPath.WeightedFailure.Unreachable)
        Candidate(item) =>
            if state.count >= budget { Err(GridPath.WeightedFailure.SearchLimit) }
            else if item.cell == goal {
                match path(b, first, goal, state.parents, []) {
                    Err(_) => Err(GridPath.WeightedFailure.Unreachable)
                    Ok(cells) => Ok({ cells, cost: item.cost })
                }
            } else {
                settled = { ..state, count: state.count + 1, closed: Dict.insert(state.closed, item.cell, Bool.True) }
                updated = List.fold(neighbors(b, item.cell), settled, |acc, child| {
                    fee = List.get(costs, child) ?? 0
                    candidate = item.cost + fee
                    known = Dict.get(acc.distances, child) ?? 20_000_000
                    if fee == 0 or candidate >= known or Dict.contains(acc.closed, child) { acc }
                    else { { ..acc, distances: Dict.insert(acc.distances, child, candidate), parents: Dict.insert(acc.parents, child, item.cell) } }
                })
                weighted_search(b, first, goal, budget, costs, keys, estimate, updated)
            }
    }
}

ReachState : { closed : Dict(U64, Bool), distances : Dict(U64, U64), results : List(GridPath.Reach) }

collect_reachable : GridPath.Bounds, U64, U64, List(U64), List(U64), ReachState ->
    Try(List(GridPath.Reach), GridPath.WeightedFailure)
collect_reachable = |bounds, ceiling, limit, costs, keys, state| match next_frontier(keys, state.closed, state.distances) {
    NoneReady => Ok(state.results)
    Candidate(item) => {
        if item.cost > ceiling { Ok(state.results) }
        else if List.len(state.results) >= limit { Err(GridPath.WeightedFailure.SearchLimit) }
        else {
            settled = { ..state, closed: Dict.insert(state.closed, item.cell, Bool.True),
                results: List.append(state.results, { cell: position(bounds, item.cell), cost: item.cost }) }
            updated = List.fold(neighbors(bounds, item.cell), settled, |acc, child| {
                fee = List.get(costs, child) ?? 0
                proposed = item.cost + fee
                known = Dict.get(acc.distances, child) ?? 20_000_000
                if fee == 0 or proposed >= known or Dict.contains(acc.closed, child) { acc }
                else { { ..acc, distances: Dict.insert(acc.distances, child, proposed) } }
            })
            collect_reachable(bounds, ceiling, limit, costs, keys, updated)
        }
    }
}

FlowState : { closed : Dict(U64, Bool), distances : Dict(U64, U64), steps : Dict(U64, U64), results : List(GridPath.Flow) }

build_flow : GridPath.Bounds, List(U64), U64, List(U64) -> Try(List(GridPath.Flow), GridPath.WeightedFailure)
build_flow = |bounds, roots, limit, costs| {
    keys = List.map_with_index(costs, |_, i| i)
    distances = List.fold(roots, Dict.empty(), |acc, root| Dict.insert(acc, root, 0))
    flow_search(bounds, limit, costs, keys,
        { closed: Dict.empty(), distances, steps: Dict.empty(), results: [] })
}

flow_search : GridPath.Bounds, U64, List(U64), List(U64), FlowState ->
    Try(List(GridPath.Flow), GridPath.WeightedFailure)
flow_search = |bounds, limit, costs, keys, state| match next_frontier(keys, state.closed, state.distances) {
    NoneReady => Ok(state.results)
    Candidate(item) => {
        if List.len(state.results) >= limit { Err(GridPath.WeightedFailure.SearchLimit) }
        else {
            direction = if item.cost == 0 { Ok(GridPath.Direction.AtGoal) }
                else { match Dict.get(state.steps, item.cell) {
                    Ok(next) => Ok(GridPath.Direction.Toward(position(bounds, next)))
                    Err(_) => Err(GridPath.WeightedFailure.Unreachable)
                } }
            match direction {
                Err(reason) => Err(reason)
                Ok(step) => {
                    result : GridPath.Flow
                    result = { cell: position(bounds, item.cell), cost: item.cost, step }
                    settled = { ..state, closed: Dict.insert(state.closed, item.cell, Bool.True),
                        results: List.append(state.results, result) }
                    proposed = item.cost + (List.get(costs, item.cell) ?? 0)
                    updated = List.fold(neighbors(bounds, item.cell), settled, |acc, parent| {
                        known = Dict.get(acc.distances, parent) ?? 20_000_000
                        if (List.get(costs, parent) ?? 0) == 0 or proposed >= known or Dict.contains(acc.closed, parent) { acc }
                        else { { ..acc, distances: Dict.insert(acc.distances, parent, proposed),
                            steps: Dict.insert(acc.steps, parent, item.cell) } }
                    })
                    flow_search(bounds, limit, costs, keys, updated)
                }
            }
        }
    }
}

expect GridPath.in_bounds({ columns: 3, rows: 2 }, { x: 2, y: 1 }) == Bool.True
expect GridPath.in_bounds({ columns: 3, rows: 2 }, { x: 3, y: 0 }) == Bool.False
expect GridPath.cell_count({ columns: 4, rows: 3 }) == 12
expect GridPath.cell_count({ columns: 0, rows: 5 }) == 0
expect GridPath.manhattan_distance({ x: 1, y: 4 }, { x: 4, y: 2 }) == 5
expect GridPath.manhattan_distance({ x: 2, y: 2 }, { x: 2, y: 2 }) == 0
expect GridPath.is_cardinal_adjacent({ x: 1, y: 1 }, { x: 1, y: 2 }) == Bool.True
expect GridPath.is_cardinal_adjacent({ x: 1, y: 1 }, { x: 2, y: 2 }) == Bool.False
expect GridPath.step_count([]) == 0
expect GridPath.step_count([{ x: 0, y: 0 }]) == 0
expect GridPath.step_count([{ x: 0, y: 0 }, { x: 1, y: 0 }, { x: 1, y: 1 }]) == 2

expect {
    bounds = { columns: 3, rows: 1 }
    route = [{ x: 0, y: 0 }, { x: 1, y: 0 }, { x: 2, y: 0 }]
    costs = [1, 2, 5]
    match (GridPath.walk_budget(bounds, route, costs, 7), GridPath.walk_budget(bounds, route, costs, 4)) {
        (Ok(full), Ok(partial)) =>
            GridPath.walk_fits_budget(full)
            and GridPath.budget_shortfall(full) == 0
            and !GridPath.walk_fits_budget(partial)
            and GridPath.budget_shortfall(partial) == 3
        _ => Bool.False
    }
}
