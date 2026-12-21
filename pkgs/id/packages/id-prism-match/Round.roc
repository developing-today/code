import Runs
import Turn
import Refill

## Bounded seeded match waves that can be resumed without changing randomness.
Round := {}.{
    Result := { tiles : List(U8), seed : U64, waves : List(List(U64)), pending : Bool }.{}
    Failure := [BadBudget, BadBoard(Runs.Failure), BadSwap(Turn.Failure)].{}

    ## Max waves must be 1–16. An exhausted round returns the exact board
    ## and seed after its last refill. Resume with resolve to continue.
    resolve : Runs.Bounds, List(U8), U64, U64 -> Try(Result, Failure)
    resolve = |bounds, tiles, seed, max_waves| {
        if max_waves == 0 or max_waves > 16 { Err(Failure.BadBudget) }
        else { run(bounds, tiles, seed, max_waves, []) }
    }

    ## Validate and perform a matching swap, then clear and refill up to
    ## max_waves, including the first wave produced by the swap.
    play : Runs.Bounds, List(U8), U64, U64, U64, U64 -> Try(Result, Failure)
    play = |bounds, tiles, seed, max_waves, a, b| {
        if max_waves == 0 or max_waves > 16 { Err(Failure.BadBudget) }
        else { match Turn.swap(bounds, tiles, a, b) {
            Err(reason) => Err(Failure.BadSwap(reason))
            Ok(first) => refill_and_run(bounds, first, seed, max_waves - 1, [])
        } }
    }
}

run : Runs.Bounds, List(U8), U64, U64, List(List(U64)) -> Try(Round.Result, Round.Failure)
run = |bounds, tiles, seed, budget, waves| match Runs.clear_and_drop(bounds, tiles) {
    Err(reason) => Err(Round.Failure.BadBoard(reason))
    Ok(step) => {
        pending = List.len(step.cleared) != 0
        if !pending or budget == 0 {
            result : Round.Result
            result = { tiles, seed, waves, pending }
            Ok(result)
        } else { refill_and_run(bounds, step, seed, budget - 1, waves) }
    }
}

refill_and_run : Runs.Bounds, Runs.Step, U64, U64, List(List(U64)) -> Try(Round.Result, Round.Failure)
refill_and_run = |bounds, step, seed, budget, waves| match Refill.fill(bounds, step.tiles, seed) {
    Err(reason) => Err(Round.Failure.BadBoard(reason))
    Ok(filled) => run(bounds, filled.tiles, filled.next_seed, budget, List.append(waves, step.cleared))
}
