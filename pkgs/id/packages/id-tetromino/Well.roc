import PieceCells

## Visible 10x20 occupancy for a falling-piece well.
Well := {}.{
    Board := { rows : List(U64) }.{}
    Failure := [InvalidRows, CannotPlace].{}
    Landing := { board : Board, y : U64, distance : U64 }.{}

    empty : Board
    empty = { rows: List.repeat(0, 20) }

    from_rows : List(U64) -> Try(Board, Failure)
    from_rows = |rows| {
        if List.len(rows) != 20 or List.any(rows, |row| row > 1023) { Err(Failure.InvalidRows) }
        else {
            checked : Board
            checked = { rows: rows }
            Ok(checked)
        }
    }

    row_masks : Board -> List(U64)
    row_masks = |board| board.rows

    can_place : Board, PieceCells.Kind, PieceCells.Facing, U64, U64 -> Bool
    can_place = |board, kind, facing, x, y| fits(board.rows, PieceCells.cells(kind, facing), x, y)

    ## Fall straight down from a legal visible placement until the next
    ## row is refused. Lock only the final four cells in a new board.
    hard_drop : Board, PieceCells.Kind, PieceCells.Facing, U64, U64 -> Try(Landing, Failure)
    hard_drop = |board, kind, facing, x, y| {
        cells = PieceCells.cells(kind, facing)
        if !fits(board.rows, cells, x, y) { Err(Failure.CannotPlace) }
        else {
            final = drop_row(board.rows, cells, x, y)
            next_rows = List.map_with_index(board.rows, |old, row| {
                List.fold(cells, old, |mask, cell| {
                    if final + cell.y == row { U64.bitwise_or(mask, bit_for(x + cell.x)) }
                    else { mask }
                })
            })
            locked : Board
            locked = { rows: next_rows }
            landing : Landing
            landing = { board: locked, y: final, distance: final - y }
            Ok(landing)
        }
    }

    Cleared := { board : Board, rows : List(U64) }.{}

    ## Remove full visible rows simultaneously. Report their original
    ## top-to-bottom indices; surviving rows retain their relative order.
    clear_full : Board -> Cleared
    clear_full = |board| {
        keys = List.map_with_index(board.rows, |_, i| i)
        cleared = List.keep_if(keys, |i| (List.get(board.rows, i) ?? 0) == 1023)
        if List.len(cleared) == 0 { { board, rows: [] } }
        else {
            survivors = List.keep_if(board.rows, |mask| mask != 1023)
            compacted : Board
            compacted = { rows: List.concat(List.repeat(0.U64, List.len(cleared)), survivors) }
            { board: compacted, rows: cleared }
        }
    }
}

bit_for : U64 -> U64
bit_for = |col| U64.shl_wrap(1, U64.to_u8_wrap(col))

fits : List(U64), List(PieceCells.Cell), U64, U64 -> Bool
fits = |rows, cells, x, y| {
    x < 10 and y < 20 and List.all(cells, |cell|
        cell.x <= 9 - x and cell.y <= 19 - y and
            U64.bitwise_and(List.get(rows, y + cell.y) ?? 1023, bit_for(x + cell.x)) == 0
    )
}

drop_row : List(U64), List(PieceCells.Cell), U64, U64 -> U64
drop_row = |rows, cells, x, y| {
    if y < 19 and fits(rows, cells, x, y + 1) { drop_row(rows, cells, x, y + 1) }
    else { y }
}
