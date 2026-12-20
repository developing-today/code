## Identify horizontal and vertical runs without changing the board.
Runs := {}.{
    Bounds := { columns : U64, rows : U64 }.{}
    Failure := [InvalidBounds, InvalidTiles].{}

    ## Boards are 1–8 cells in each dimension. Zero is empty.
    ## Each matched index appears once, in row-major order.
    matched : Bounds, List(U8) -> Try(List(U64), Failure)
    matched = |bounds, tiles| {
        if bounds.columns == 0 or bounds.columns > 8 or bounds.rows == 0 or bounds.rows > 8 {
            Err(Failure.InvalidBounds)
        } else if List.len(tiles) != bounds.columns * bounds.rows {
            Err(Failure.InvalidTiles)
        } else {
            keys = List.map_with_index(tiles, |_, index| index)
            Ok(List.keep_if(keys, |index| {
                tile = List.get(tiles, index) ?? 0
                tile != 0 and (
                    on_run(tiles, tile, index, 1, index % bounds.columns, bounds.columns) or
                    on_run(tiles, tile, index, bounds.columns, index / bounds.columns, bounds.rows)
                )
            }))
        }
    }
}

same_pair : List(U8), U8, U64, U64 -> Bool
same_pair = |tiles, tile, a, b| (List.get(tiles, a) ?? 0) == tile and (List.get(tiles, b) ?? 0) == tile

on_run : List(U8), U8, U64, U64, U64, U64 -> Bool
on_run = |tiles, tile, i, step, position, extent| {
    (position + 2 < extent and same_pair(tiles, tile, i + step, i + 2 * step)) or
    (position > 0 and position + 1 < extent and same_pair(tiles, tile, i - step, i + step)) or
    (position > 1 and same_pair(tiles, tile, i - step, i - 2 * step))
}
