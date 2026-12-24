import Runs

## One match-3 move on an otherwise settled board.
Turn := {}.{
    Failure := [InvalidBoard(Runs.Failure), PendingMatches, Outside, NotAdjacent, EmptyTile, NoMatch].{}

    ## Only orthogonal swaps of nonempty tiles can be committed. The
    ## input must already be settled; a legal swap clears its first wave.
    swap : Runs.Bounds, List(U8), U64, U64 -> Try(Runs.Step, Failure)
    swap = |bounds, tiles, left, right| match Runs.matched(bounds, tiles) {
        Err(reason) => Err(Failure.InvalidBoard(reason))
        Ok(pending) =>
            if List.len(pending) != 0 { Err(Failure.PendingMatches) }
            else if left >= List.len(tiles) or right >= List.len(tiles) { Err(Failure.Outside) }
            else if !adjacent(bounds.columns, left, right) { Err(Failure.NotAdjacent) }
            else {
                a = List.get(tiles, left) ?? 0
                b = List.get(tiles, right) ?? 0
                if a == 0 or b == 0 { Err(Failure.EmptyTile) }
                else if a == b { Err(Failure.NoMatch) }
                else {
                    swapped = List.map_with_index(tiles, |tile, i|
                        if i == left { b } else if i == right { a } else { tile }
                    )
                    match Runs.clear_and_drop(bounds, swapped) {
                        Err(reason) => Err(Failure.InvalidBoard(reason))
                        Ok(step) => if List.len(step.cleared) == 0 { Err(Failure.NoMatch) } else { Ok(step) }
                    }
                }
            }
    }
}

adjacent : U64, U64, U64 -> Bool
adjacent = |width, a, b| {
    low = if a < b { a } else { b }
    high = if a < b { b } else { a }
    delta = high - low
    delta == width or (delta == 1 and high / width == low / width)
}
