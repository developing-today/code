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
