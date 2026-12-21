import Runs
import Hint

## Preserve tile counts while trying to recover a dead full board.
Shuffle := {}.{
    Layout := { tiles : List(U8), seed : U64, attempts : U64 }.{}
    Failure := [BadBudget, BadBoard(Hint.Failure), NotFull, Exhausted].{}

    ## Leave a playable board exactly as it is. A dead board gets up to
    ## 16 attempts, accepting only a settled permutation with a legal move.
    ## If none qualifies, the caller gets no replacement board.
    recover : Runs.Bounds, List(U8), U64, U64 -> Try(Layout, Failure)
    recover = |bounds, tiles, seed, budget| {
        if budget == 0 or budget > 16 { Err(Failure.BadBudget) }
        else { match Hint.first(bounds, tiles) {
            Err(reason) => Err(Failure.BadBoard(reason))
            Ok(choice) =>
                if List.any(tiles, |tile| tile == 0) { Err(Failure.NotFull) }
                else { match choice {
                    Hint.Choice.Found(_) => {
                        same : Layout
                        same = { tiles, seed, attempts: 0 }
                        Ok(same)
                    }
                    Hint.Choice.NoMove => {
                        normalized = seed % 2147483647
                        pick(bounds, tiles, if normalized == 0 { 1 } else { normalized }, 1, budget)
                    }
                } }
        } }
    }
}

pick : Runs.Bounds, List(U8), U64, U64, U64 -> Try(Shuffle.Layout, Shuffle.Failure)
pick = |bounds, original, seed, attempt, budget| {
    if attempt > budget { Err(Shuffle.Failure.Exhausted) }
    else {
        next = permute(original, seed, [])
        match Hint.first(bounds, next.tiles) {
            Ok(Hint.Choice.Found(_)) => {
                result : Shuffle.Layout
                result = { tiles: next.tiles, seed: next.seed, attempts: attempt }
                Ok(result)
            }
            _ => pick(bounds, original, next.seed, attempt + 1, budget)
        }
    }
}

permute : List(U8), U64, List(U8) -> { tiles : List(U8), seed : U64 }
permute = |remaining, seed, tiles| {
    count = List.len(remaining)
    if count == 0 { { tiles, seed } }
    else {
        next = (seed * 48271) % 2147483647
        index = (next - 1) % count
        match List.get(remaining, index) {
            Err(_) => { tiles, seed: next }
            Ok(tile) => {
                keys = List.map_with_index(remaining, |_, i| i)
                rest = List.map(List.keep_if(keys, |i| i != index), |i| List.get(remaining, i) ?? tile)
                permute(rest, next, List.append(tiles, tile))
            }
        }
    }
}
