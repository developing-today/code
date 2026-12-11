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
