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

    Step := { cleared : List(U64), tiles : List(U8) }.{}

    ## Clear every matched cell simultaneously, then move the surviving
    ## tiles down in each column without reordering them. No refill.
    ## When no match exists, return the input board unchanged.
    clear_and_drop : Bounds, List(U8) -> Try(Step, Failure)
    clear_and_drop = |bounds, tiles| match matched(bounds, tiles) {
        Err(reason) => Err(reason)
        Ok(cleared) => {
            next = if List.len(cleared) == 0 { tiles }
            else {
                columns = List.map_with_index(List.repeat(0.U8, bounds.columns), |_, x| {
                    survivors = List.fold(List.map_with_index(List.repeat(0.U8, bounds.rows), |_, y| y), [], |acc, y| {
                        index = y * bounds.columns + x
                        tile = List.get(tiles, index) ?? 0
                        if tile == 0 or List.any(cleared, |cell| cell == index) { acc }
                        else { List.append(acc, tile) }
                    })
                    List.concat(List.repeat(0.U8, bounds.rows - List.len(survivors)), survivors)
                })
                List.map_with_index(tiles, |_, i| {
                    column = List.get(columns, i % bounds.columns) ?? []
                    List.get(column, i / bounds.columns) ?? 0
                })
            }
            step : Step
            step = { cleared, tiles: next }
            Ok(step)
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
