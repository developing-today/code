## Deterministic zero-dependency rules shared by Tower Shift hosts. Disks are smallest-first.
Tower := {}.{
    Peg := [A, B, C].{}
    Size := [Three, Four, Five].{}
    State := { a : List(U64), b : List(U64), c : List(U64), size : Size, turns : U64 }.{}
    Move := { from : Peg, to : Peg }.{}
    Failure := [SamePeg, EmptySource, Blocked, Finished, TurnLimit].{}
    ReplayFailure := [TooLong, Rejected({ ordinal : U64, reason : Failure })].{}

    start : Size -> State
    start = |size| {
        initial_disks = match size {
            Size.Three => [1, 2, 3]
            Size.Four => [1, 2, 3, 4]
            Size.Five => [1, 2, 3, 4, 5]
        }
        { a: initial_disks, b: [], c: [], size, turns: 0 }
    }

    disks : Size -> U64
    disks = |size| match size {
        Size.Three => 3
        Size.Four => 4
        Size.Five => 5
    }

    target : Size -> U64
    target = |size| match size {
        Size.Three => 7
        Size.Four => 15
        Size.Five => 31
    }

    solved : State -> Bool
    solved = |state| List.len(state.c) == disks(state.size)

    pile : State, Peg -> List(U64)
    pile = |state, peg| match peg {
        Peg.A => state.a
        Peg.B => state.b
        Peg.C => state.c
    }

    ## Stable clockwise peg order; rejected transitions never appear.
    legal : State -> List(Move)
    legal = |state| {
        pegs = [Peg.A, Peg.B, Peg.C]
        List.fold(pegs, [], |source_moves, from|
            List.fold(pegs, source_moves, |moves, to| match play(state, from, to) {
                Err(_) => moves
                Ok(_) => {
                    candidate : Move
                    candidate = { from, to }
                    List.append(moves, candidate)
                }
            }))
    }

    play : State, Peg, Peg -> Try(State, Failure)
    play = |state, from, to| {
        if solved(state) { Err(Failure.Finished) }
        else if state.turns >= 256 { Err(Failure.TurnLimit) }
        else if peg_index(from) == peg_index(to) { Err(Failure.SamePeg) }
        else {
            source = pile(state, from)
            destination = pile(state, to)
            match List.first(source) {
                Err(_) => Err(Failure.EmptySource)
                Ok(disk) => {
                    top = List.first(destination) ?? 6
                    if disk >= top { Err(Failure.Blocked) }
                    else {
                        changed = set_pile(set_pile(state, from, List.drop_first(source, 1)), to,
                            List.prepend(destination, disk))
                        Ok({ ..changed, turns: state.turns + 1 })
                    }
                }
            }
        }
    }

    ## A legal next step of the recursive plan to fill C. A detour is
    ## supported, but the plan is not asserted to be shortest after one.
    hint : State -> Try(Move, Failure)
    hint = |state| {
        if solved(state) { Err(Failure.Finished) }
        else if state.turns >= 256 { Err(Failure.TurnLimit) }
        else { hint_to(state, disks(state.size), Peg.C) }
    }

    ## Rebuild a board from ordered accepted commands. Refuse a malformed
    ## transcript as a whole; the rejection reports its one-based move ordinal.
    replay : Size, List(Move) -> Try(State, ReplayFailure)
    replay = |size, moves| {
        if List.len(moves) > 256 { Err(ReplayFailure.TooLong) }
        else {
            List.fold_with_index(moves, Ok(start(size)), |acc, command, index| match acc {
                Err(reason) => Err(reason)
                Ok(state) => match play(state, command.from, command.to) {
                    Err(reason) => Err(ReplayFailure.Rejected({ ordinal: index + 1, reason }))
                    Ok(next) => Ok(next)
                }
            })
        }
    }

}

peg_index : Tower.Peg -> U8
peg_index = |peg| match peg {
    Tower.Peg.A => 0
    Tower.Peg.B => 1
    Tower.Peg.C => 2
}

set_pile : Tower.State, Tower.Peg, List(U64) -> Tower.State
set_pile = |state, peg, disks| match peg {
    Tower.Peg.A => { ..state, a: disks }
    Tower.Peg.B => { ..state, b: disks }
    Tower.Peg.C => { ..state, c: disks }
}

hint_to : Tower.State, U64, Tower.Peg -> Try(Tower.Move, Tower.Failure)
hint_to = |state, disk, destination| {
    if disk == 0 { Err(Tower.Failure.Finished) }
    else {
        source = if List.any(state.a, |value| value == disk) { Tower.Peg.A }
            else if List.any(state.b, |value| value == disk) { Tower.Peg.B }
            else { Tower.Peg.C }
        if peg_index(source) == peg_index(destination) { hint_to(state, disk - 1, destination) }
        else {
            spare = if peg_index(source) != 0 and peg_index(destination) != 0 { Tower.Peg.A }
                else if peg_index(source) != 1 and peg_index(destination) != 1 { Tower.Peg.B }
                else { Tower.Peg.C }
            match hint_to(state, disk - 1, spare) {
                Ok(move) => Ok(move)
                Err(_) => Ok({ from: source, to: destination })
            }
        }
    }
}
