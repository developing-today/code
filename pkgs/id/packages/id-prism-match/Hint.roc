import Runs
import Turn

## Deterministic non-mutating move suggestions on settled boards.
Hint := {}.{
    Move := { from_cell : U64, to_cell : U64 }.{}
    Choice := [NoMove, Found(Move)].{}
    Failure := [BadBoard(Runs.Failure), PendingMatches].{}

    ## Try row-major origins, right before down, without consuming a seed.
    first : Runs.Bounds, List(U8) -> Try(Choice, Failure)
    first = |bounds, tiles| match Runs.matched(bounds, tiles) {
        Err(reason) => Err(Failure.BadBoard(reason))
        Ok(matches) =>
            if List.len(matches) != 0 { Err(Failure.PendingMatches) }
            else { Ok(probe(bounds, tiles, 0)) }
    }

    ## All legal undirected swaps in first-hint order. The 8x8 limit gives
    ## at most 112 adjacent edges. Each edge is checked only once.
    all : Runs.Bounds, List(U8) -> Try(List(Move), Failure)
    all = |bounds, tiles| match Runs.matched(bounds, tiles) {
        Err(reason) => Err(Failure.BadBoard(reason))
        Ok(matches) => if List.len(matches) != 0 { Err(Failure.PendingMatches) }
            else {
                Ok(List.fold_with_index(tiles, [], |found, _, i| {
                    right = i + 1
                    down = i + bounds.columns
                    row = if right / bounds.columns == i / bounds.columns and available(bounds, tiles, i, right) {
                        List.append(found, { from_cell: i, to_cell: right })
                    } else { found }
                    if down < List.len(tiles) and available(bounds, tiles, i, down) {
                        List.append(row, { from_cell: i, to_cell: down })
                    } else { row }
                }))
            }
    }
}

probe : Runs.Bounds, List(U8), U64 -> Hint.Choice
probe = |bounds, tiles, i| {
    if i >= List.len(tiles) { Hint.Choice.NoMove }
    else {
        right = i + 1
        down = i + bounds.columns
        can_right = right / bounds.columns == i / bounds.columns and available(bounds, tiles, i, right)
        if can_right {
            Hint.Choice.Found({ from_cell: i, to_cell: right })
        } else if down < List.len(tiles) and available(bounds, tiles, i, down) {
            Hint.Choice.Found({ from_cell: i, to_cell: down })
        } else { probe(bounds, tiles, i + 1) }
    }
}

available : Runs.Bounds, List(U8), U64, U64 -> Bool
available = |bounds, tiles, a, b| match Turn.swap(bounds, tiles, a, b) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}
