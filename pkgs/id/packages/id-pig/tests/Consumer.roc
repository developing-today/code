import pig.Pig

Consumer := {}.{}

actions : List(Pig.Action)
actions = [Pig.Action.Roll(Pig.Player.First), Pig.Action.Bank(Pig.Player.First)]

audit : Try(Pig.Replay, Pig.ReplayFailure)
audit = Pig.replay(2, actions)

expect match Pig.start(2) {
    Err(_) => Bool.False
    Ok(start) => match Pig.apply(start, Pig.Action.Roll(Pig.Player.First)) {
        Err(_) => Bool.False
        Ok(rolled) => match Pig.apply(rolled.state, Pig.Action.Bank(Pig.Player.First)) {
            Err(_) => Bool.False
            Ok(banked) => match audit {
                Err(_) => Bool.False
                Ok(replayed) =>
                    banked.ordinal == 2 and replayed.state.sequence == banked.state.sequence and
                    replayed.state.rng == banked.state.rng and replayed.state.first_score == banked.state.first_score and
                    replayed.state.second_score == banked.state.second_score and replayed.state.held == banked.state.held and
                    List.map(replayed.accepted, |entry| entry.ordinal) == [1, 2]
            }
        }
    }
}

expect {
    tape = [Pig.Action.Roll(Pig.Player.First), Pig.Action.Roll(Pig.Player.Second)]
    match (Pig.replay_bounded(37, tape, 2), Pig.replay(37, tape)) {
        (Ok(bounded), Ok(original)) =>
            bounded.state.rng == original.state.rng and
            bounded.state.sequence == original.state.sequence and
            bounded.state.held == original.state.held and
            match bounded.accepted {
                [first, second] => match (first.result, second.result) {
                    (Pig.Result.Rolled(1), Pig.Result.Rolled(3)) => first.ordinal == 1 and second.ordinal == 2
                    _ => Bool.False
                }
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect match Pig.replay_bounded(37, [Pig.Action.Roll(Pig.Player.First), Pig.Action.Roll(Pig.Player.Second)], 1) {
    Err(TooManyActions) => Bool.True
    _ => Bool.False
}

expect match Pig.replay_bounded(37, [Pig.Action.Roll(Pig.Player.Second)], 1) {
    Err(InvalidReplay(Pig.ReplayFailure.Rejected({ ordinal: 1, reason: Pig.Failure.WrongPlayer }))) => Bool.True
    _ => Bool.False
}

expect match Pig.replay_bounded(37, [], 0) {
    Ok(initial) => initial.state.sequence == 0 and List.is_empty(initial.accepted)
    _ => Bool.False
}
