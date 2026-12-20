import GridLine

## In-memory exploration for one observer or team; callers provide vision.
Fog := {}.{
    Tile := [Unseen, Explored, Visible].{}
    State := { bounds : GridLine.Bounds, tiles : List(Tile) }.{}
    Failure := [InvalidBounds, InvalidState, TooManyObservations, Outside].{}

    empty : GridLine.Bounds -> Try(State, Failure)
    empty = |bounds| {
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else { Ok({ bounds, tiles: List.repeat(Tile.Unseen, bounds.columns * bounds.rows) }) }
    }

    ## Replace current sight, keeping exploration history. A combined
    ## list from multiple same-team views is accepted in any order.
    observe : State, List(GridLine.Cell) -> Try(State, Failure)
    observe = |state, visible| {
        bounds = state.bounds
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows { Err(Failure.InvalidState) }
        else if List.len(visible) > 8192 { Err(Failure.TooManyObservations) }
        else if List.any(visible, |cell| !inside(bounds, cell)) { Err(Failure.Outside) }
        else {
            current = List.fold(visible, Dict.empty(), |result, cell|
                Dict.insert(result, cell.y * bounds.columns + cell.x, Bool.True))
            tiles = List.map_with_index(state.tiles, |old, index| {
                if Dict.contains(current, index) { Tile.Visible }
                else { match old {
                    Tile.Unseen => Tile.Unseen
                    _ => Tile.Explored
                } }
            })
            Ok({ bounds, tiles })
        }
    }

    Change := { cell : GridLine.Cell, tile : Tile }.{}
    DeltaFailure := [InvalidBounds, InvalidState, DifferentBounds, ChangeLimit].{}

    ## Row-major replacement statuses for dirty tiles only. A capped
    ## response is refused as a whole, not truncated.
    changes : State, State, U64 -> Try(List(Change), DeltaFailure)
    changes = |before, after, maximum| {
        bounds = before.bounds
        if !valid(bounds) or !valid(after.bounds) { Err(DeltaFailure.InvalidBounds) }
        else if bounds.columns != after.bounds.columns or bounds.rows != after.bounds.rows {
            Err(DeltaFailure.DifferentBounds)
        } else if List.len(before.tiles) != bounds.columns * bounds.rows
            or List.len(after.tiles) != bounds.columns * bounds.rows { Err(DeltaFailure.InvalidState) }
        else {
            List.fold_with_index(after.tiles, Ok([]), |prior, tile, index| match prior {
                Err(reason) => Err(reason)
                Ok(found) => match List.get(before.tiles, index) {
                    Err(_) => Err(DeltaFailure.InvalidState)
                    Ok(old) => if same_tile(old, tile) { Ok(found) }
                        else if List.len(found) >= maximum { Err(DeltaFailure.ChangeLimit) }
                        else {
                            cell : GridLine.Cell
                            cell = { x: index % bounds.columns, y: index / bounds.columns }
                            change : Change
                            change = { cell, tile }
                            Ok(List.append(found, change))
                        }
                }
            })
        }
    }

    at : State, GridLine.Cell -> Try(Tile, Failure)
    at = |state, cell| {
        bounds = state.bounds
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows { Err(Failure.InvalidState) }
        else if !inside(bounds, cell) { Err(Failure.Outside) }
        else { match List.get(state.tiles, cell.y * bounds.columns + cell.x) {
            Ok(tile) => Ok(tile)
            Err(_) => Err(Failure.InvalidState)
        } }
    }
}

valid : GridLine.Bounds -> Bool
valid = |bounds| bounds.columns > 0 and bounds.rows > 0 and bounds.rows <= 4096 / bounds.columns

inside : GridLine.Bounds, GridLine.Cell -> Bool
inside = |bounds, cell| cell.x < bounds.columns and cell.y < bounds.rows


same_tile : Fog.Tile, Fog.Tile -> Bool
same_tile = |left, right| match (left, right) {
    (Fog.Tile.Unseen, Fog.Tile.Unseen) | (Fog.Tile.Explored, Fog.Tile.Explored)
        | (Fog.Tile.Visible, Fog.Tile.Visible) => Bool.True
    _ => Bool.False
}
