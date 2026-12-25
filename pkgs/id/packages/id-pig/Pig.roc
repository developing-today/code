## Pure two-player Pig, with explicit reproducible non-cryptographic rolls.
## On its turn a player rolls to build an unbanked total; 1 busts and
## passes the turn. Banking a positive total passes the turn, or wins at 100.
Pig := {}.{
    Player := [First, Second].{}
    Action := [Roll(Player), Bank(Player)].{}
    Outcome := [InPlay, Won(Player)].{}
    Result := [NoRoll, Rolled(U64)].{}
    State := {
        rng : U64, turn : Player, first_score : U64, second_score : U64,
        held : U64, outcome : Outcome, sequence : U64,
    }.{}
    Accepted := { state : State, ordinal : U64, action : Action, result : Result }.{}
    Replay := { state : State, accepted : List(Accepted) }.{}
    Failure := [InvalidSeed, WrongPlayer, EmptyBank, Finished].{}
    ReplayFailure := [BadSeed, Rejected({ ordinal : U64, reason : Failure })].{}

    start : U64 -> Try(State, Failure)
    start = |seed| {
        if seed < 1 or seed >= 2147483647 {
            Err(Failure.InvalidSeed)
        } else {
            Ok({ rng: seed, turn: Player.First, first_score: 0, second_score: 0, held: 0, outcome: Outcome.InPlay, sequence: 0 })
        }
    }

    ## Use only states from start/apply/replay. Refusals return no new state.
    apply : State, Action -> Try(Accepted, Failure)
    apply = |state, action| match state.outcome {
        Outcome.Won(_) => Err(Failure.Finished)
        Outcome.InPlay => match action {
            Action.Roll(actor) =>
                if player_number(actor) != player_number(state.turn) { Err(Failure.WrongPlayer) }
                else { Ok(roll(state, action)) }
            Action.Bank(actor) =>
                if player_number(actor) != player_number(state.turn) { Err(Failure.WrongPlayer) }
                else if state.held == 0 { Err(Failure.EmptyBank) }
                else { Ok(bank(state, action)) }
        }
    }

    replay : U64, List(Action) -> Try(Replay, ReplayFailure)
    replay = |seed, actions| match start(seed) {
        Err(_) => Err(ReplayFailure.BadSeed)
        Ok(state) => replay_from(state, actions, 0, [])
    }
    ## Reject an oversized action tape before decoding any roll or checkpoint.
    ## The original replay API and deterministic tape format are unchanged.
    replay_bounded : U64, List(Action), U64 -> Try(Replay, [TooManyActions, InvalidReplay(ReplayFailure)])
    replay_bounded = |seed, actions, max_actions| {
        if List.len(actions) > max_actions {
            Err(TooManyActions)
        } else {
            match replay(seed, actions) {
                Ok(result) => Ok(result)
                Err(reason) => Err(InvalidReplay(reason))
            }
        }
    }

}

player_number : Pig.Player -> U64
player_number = |player| match player {
    Pig.Player.First => 1
    Pig.Player.Second => 2
}

other : Pig.Player -> Pig.Player
other = |player| match player {
    Pig.Player.First => Pig.Player.Second
    Pig.Player.Second => Pig.Player.First
}

roll : Pig.State, Pig.Action -> Pig.Accepted
roll = |state, action| {
    # Fixed recurrence: seed is 1..2147483646, so the unsigned
    # product fits U64. Dice use the one-based residue, not host entropy.
    rng = (state.rng * 16807) % 2147483647
    face = ((rng - 1) % 6) + 1
    ordinal = state.sequence + 1
    next =
        if face == 1 {
            { ..state, rng, turn: other(state.turn), held: 0, sequence: ordinal }
        } else {
            { ..state, rng, held: state.held + face, sequence: ordinal }
        }
    { state: next, ordinal, action, result: Pig.Result.Rolled(face) }
}

bank : Pig.State, Pig.Action -> Pig.Accepted
bank = |state, action| {
    ordinal = state.sequence + 1
    first = player_number(state.turn) == 1
    first_score = if first { state.first_score + state.held } else { state.first_score }
    second_score = if first { state.second_score } else { state.second_score + state.held }
    won = first_score >= 100 or second_score >= 100
    outcome = if won { Pig.Outcome.Won(state.turn) } else { Pig.Outcome.InPlay }
    turn = if won { state.turn } else { other(state.turn) }
    next = { ..state, first_score, second_score, outcome, turn, held: 0, sequence: ordinal }
    { state: next, ordinal, action, result: Pig.Result.NoRoll }
}

replay_from : Pig.State, List(Pig.Action), U64, List(Pig.Accepted) -> Try(Pig.Replay, Pig.ReplayFailure)
replay_from = |state, actions, index, accepted| match List.get(actions, index) {
    Err(_) => Ok({ state, accepted })
    Ok(action) => match Pig.apply(state, action) {
        Err(reason) => Err(Pig.ReplayFailure.Rejected({ ordinal: index + 1, reason }))
        Ok(entry) => replay_from(entry.state, actions, index + 1, List.append(accepted, entry))
    }
}

winning_trace : List(Pig.Action)
winning_trace = [
    Pig.Action.Roll(Pig.Player.First), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second),
    Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Bank(Pig.Player.Second), Pig.Action.Roll(Pig.Player.First),
    Pig.Action.Roll(Pig.Player.First), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second),
    Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Bank(Pig.Player.Second), Pig.Action.Roll(Pig.Player.First),
    Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.First),
    Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second),
    Pig.Action.Roll(Pig.Player.Second), Pig.Action.Bank(Pig.Player.Second), Pig.Action.Roll(Pig.Player.First), Pig.Action.Roll(Pig.Player.Second),
    Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second),
    Pig.Action.Bank(Pig.Player.Second), Pig.Action.Roll(Pig.Player.First), Pig.Action.Roll(Pig.Player.First), Pig.Action.Roll(Pig.Player.First),
    Pig.Action.Roll(Pig.Player.First), Pig.Action.Bank(Pig.Player.First), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second),
    Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Roll(Pig.Player.Second), Pig.Action.Bank(Pig.Player.Second),
]

faces : List(Pig.Accepted) -> List(U64)
faces = |accepted| List.fold(accepted, [], |acc, entry| match entry.result {
    Pig.Result.NoRoll => acc
    Pig.Result.Rolled(face) => List.append(acc, face)
})

expect match Pig.replay(37, winning_trace) {
    Err(_) => Bool.False
    Ok(record) => match record.state.outcome {
        Pig.Outcome.Won(Pig.Player.Second) =>
            record.state.sequence == 44 and record.state.rng == 2119970044 and record.state.held == 0 and
            record.state.first_score == 19 and record.state.second_score == 103 and
            List.len(record.accepted) == 44 and
            faces(record.accepted) ==
                [1, 3, 2, 4, 3, 6, 5, 1, 4, 3, 4, 4, 6, 1, 2, 4, 1, 1, 2, 2, 6, 6, 6, 1, 3, 2, 6, 6, 5, 6, 4, 4, 5, 6, 5, 3, 2, 4]
        _ => Bool.False
    }
}

expect match Pig.replay(37, List.take_first(winning_trace, 8)) {
    Err(_) => Bool.False
    Ok(record) =>
        record.state.sequence == 8 and record.state.held == 5 and
        record.state.first_score == 0 and record.state.second_score == 18 and
        player_number(record.state.turn) == 1 and faces(record.accepted) == [1, 3, 2, 4, 3, 6, 5]
}

expect match Pig.replay(37, List.take_first(winning_trace, 9)) {
    Err(_) => Bool.False
    Ok(record) =>
        record.state.held == 0 and record.state.first_score == 0 and
        record.state.second_score == 18 and player_number(record.state.turn) == 2
}

expect match Pig.replay(37, List.append(winning_trace, Pig.Action.Roll(Pig.Player.Second))) {
    Err(Pig.ReplayFailure.Rejected(problem)) => match problem.reason {
        Pig.Failure.Finished => problem.ordinal == 45
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Pig.replay(2, [Pig.Action.Roll(Pig.Player.First), Pig.Action.Bank(Pig.Player.Second), Pig.Action.Bank(Pig.Player.First)]) {
    Err(Pig.ReplayFailure.Rejected(problem)) => match problem.reason {
        Pig.Failure.WrongPlayer => problem.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Pig.replay(2, [Pig.Action.Roll(Pig.Player.First), Pig.Action.Bank(Pig.Player.First)]) {
    Err(_) => Bool.False
    Ok(record) =>
        faces(record.accepted) == [2] and record.state.rng == 33614 and record.state.sequence == 2 and
        record.state.held == 0 and record.state.first_score == 2 and player_number(record.state.turn) == 2
}

expect match Pig.replay(1, [Pig.Action.Roll(Pig.Player.First)]) {
    Err(_) => Bool.False
    Ok(record) => faces(record.accepted) == [1] and record.state.rng == 16807 and player_number(record.state.turn) == 2
}

expect match Pig.replay(1, [Pig.Action.Bank(Pig.Player.First)]) {
    Err(Pig.ReplayFailure.Rejected(problem)) => match problem.reason {
        Pig.Failure.EmptyBank => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Pig.start(0) {
    Err(Pig.Failure.InvalidSeed) => Bool.True
    _ => Bool.False
}

expect match Pig.replay(2147483647, []) {
    Err(Pig.ReplayFailure.BadSeed) => Bool.True
    _ => Bool.False
}
