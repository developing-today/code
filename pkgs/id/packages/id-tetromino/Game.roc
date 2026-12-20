import Bag
import PieceCells
import Well

## Deterministic turn-based play: choose a facing and column, then drop.
Game := {}.{
    State := { board : Well.Board, current : PieceCells.Kind, queue : List(PieceCells.Kind), seed : U64, topped_out : Bool }.{}
    Played := { state : State, cleared : List(U64), landing_row : U64, distance : U64 }.{}
    Failure := [GameOver, InvalidDrop].{}

    new : U64 -> State
    new = |seed| start_on(seed, Well.empty)

    ## Start a seeded run on a supplied validated scenario board.
    start_on : U64, Well.Board -> State
    start_on = |seed, board| upcoming(board, seed, [])

    ## Read the next three pieces without consuming the queue or rolling the seed.
    ## A preview may cross one seven-piece bag boundary.
    next_three : State -> List(PieceCells.Kind)
    next_three = |state| {
        if state.topped_out { [] }
        else {
            pending = if List.len(state.queue) >= 3 { state.queue }
                else { List.concat(state.queue, Bag.draw(state.seed).pieces) }
            List.take_first(pending, 3)
        }
    }

    ## A refusal leaves the caller's state and bag unchanged. The next
    ## piece spawns in the center after any completed rows are removed.
    drop : State, PieceCells.Facing, U64 -> Try(Played, Failure)
    drop = |state, facing, column| {
        if state.topped_out { Err(Failure.GameOver) }
        else { match Well.hard_drop(state.board, state.current, facing, column, 0) {
            Err(_) => Err(Failure.InvalidDrop)
            Ok(landed) => {
                cleared = Well.clear_full(landed.board)
                next : Played
                next = { state: upcoming(cleared.board, state.seed, state.queue), cleared: cleared.rows,
                    landing_row: landed.y, distance: landed.distance }
                Ok(next)
            }
        } }
    }
}

upcoming : Well.Board, U64, List(PieceCells.Kind) -> Game.State
upcoming = |board, seed, pending| {
    if List.len(pending) == 0 {
        bag = Bag.draw(seed)
        deal(board, bag.next_seed, bag.pieces)
    } else { deal(board, seed, pending) }
}

deal : Well.Board, U64, List(PieceCells.Kind) -> Game.State
deal = |board, seed, pieces| {
    current = List.get(pieces, 0) ?? PieceCells.Kind.I
    { board, current, queue: List.drop_first(pieces, 1), seed,
        topped_out: !Well.can_place(board, current, PieceCells.Facing.Spawn, 3, 0) }
}
