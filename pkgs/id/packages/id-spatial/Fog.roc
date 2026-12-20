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
