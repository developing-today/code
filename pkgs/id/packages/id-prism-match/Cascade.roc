import Runs
import Turn

## Resolve all no-refill waves of a deterministic tile board.
Cascade := {}.{
    Finish := { tiles : List(U8), waves : List(List(U64)) }.{}

    ## A wave clears at least three nonempty tiles. No refill means a
    ## validated 64-cell board can produce at most 21 waves.
    settle : Runs.Bounds, List(U8) -> Try(Finish, Runs.Failure)
    settle = |bounds, tiles| loop(bounds, tiles, [])

    ## As Turn.swap, but includes all subsequent no-refill waves.
    swap : Runs.Bounds, List(U8), U64, U64 -> Try(Finish, Turn.Failure)
    swap = |bounds, tiles, a, b| match Turn.swap(bounds, tiles, a, b) {
        Err(reason) => Err(reason)
        Ok(first) => match loop(bounds, first.tiles, [first.cleared]) {
            Ok(finish) => Ok(finish)
            Err(reason) => Err(Turn.Failure.InvalidBoard(reason))
        }
    }
}

loop : Runs.Bounds, List(U8), List(List(U64)) -> Try(Cascade.Finish, Runs.Failure)
loop = |bounds, tiles, waves| match Runs.clear_and_drop(bounds, tiles) {
    Err(reason) => Err(reason)
    Ok(step) =>
        if List.len(step.cleared) == 0 {
            result : Cascade.Finish
            result = { tiles, waves }
            Ok(result)
        } else { loop(bounds, step.tiles, List.append(waves, step.cleared)) }
}
