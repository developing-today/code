import Game
import PieceCells

## Reset and reproduce deterministic drop turns without a host or clock.
Replay := {}.{
    Move := { facing : PieceCells.Facing, column : U64 }.{}
    Turn := { landed : U64, distance : U64, cleared : List(U64) }.{}
    Proof := { final : Game.State, turns : List(Turn) }.{}
    Failure := [TooManyMoves, InvalidAt({ index : U64, reason : Game.Failure })].{}

    ## Start from the seed, not a supplied board or claimed result.
    ## Refused input returns the zero-based first invalid index, no proof.
    play : U64, List(Move) -> Try(Proof, Failure)
    play = |seed, moves| {
        if List.len(moves) > 256 { Err(Failure.TooManyMoves) }
        else { run(Game.new(seed), moves, 0, []) }
    }
}

run : Game.State, List(Replay.Move), U64, List(Replay.Turn) -> Try(Replay.Proof, Replay.Failure)
run = |game, moves, index, turns| match List.get(moves, index) {
    Err(_) => {
        proof : Replay.Proof
        proof = { final: game, turns }
        Ok(proof)
    }
    Ok(move) => match Game.drop(game, move.facing, move.column) {
        Err(reason) => Err(Replay.Failure.InvalidAt({ index, reason }))
        Ok(played) => {
            turn : Replay.Turn
            turn = { landed: played.landing_row, distance: played.distance, cleared: played.cleared }
            run(played.state, moves, index + 1, List.append(turns, turn))
        }
    }
}
