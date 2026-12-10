import Scorecard

## Pure nonmonetary five-dice turns and replay. Rolls consume only the
## explicit session seed; this sequence is not a cryptographic RNG.
Turns := {}.{
    Action := [Roll(List(U64)), Score(Scorecard.Category)].{}
    State := { rng : U64, dice : List(U64), rolls : U64, sequence : U64, card : Scorecard.State }.{}
    Receipt := { ordinal : U64, action : Action, state : State }.{}
    Replay := { state : State, accepted : List(Receipt) }.{}
    Failure := [InvalidSeed, FirstRollCannotHold, InvalidHold, RollLimit, NoRoll, ScoreRefused(Scorecard.Failure), Completed].{}
    ReplayFailure := [BadSeed, Rejected({ ordinal : U64, reason : Failure })].{}

    start : U64 -> Try(State, Failure)
    start = |seed| {
        if seed < 1 or seed >= 2147483647 {
            Err(Failure.InvalidSeed)
        } else {
            Ok({ rng: seed, dice: [], rolls: 0, sequence: 0, card: Scorecard.empty })
        }
    }

    ## Use only states from start/apply/replay. A successful roll holds
    ## exactly the supplied zero-based positions and consumes one budget
    ## slot, even when all positions are held and no RNG values are used.
    apply : State, Action -> Try(Receipt, Failure)
    apply = |state, action| {
        if Scorecard.totals(state.card).complete {
            Err(Failure.Completed)
        } else {
            match action {
                Action.Roll(held) =>
                    if state.rolls >= 3 {
                        Err(Failure.RollLimit)
                    } else if !valid_holds(held) {
                        Err(Failure.InvalidHold)
                    } else if state.rolls == 0 and !List.is_empty(held) {
                        Err(Failure.FirstRollCannotHold)
                    } else {
                        Ok(roll(state, action, held))
                    }
                Action.Score(category) =>
                    if state.rolls == 0 {
                        Err(Failure.NoRoll)
                    } else {
                        match Scorecard.record(state.card, category, state.dice) {
                            Err(problem) => Err(Failure.ScoreRefused(problem))
                            Ok(card) => Ok(accept({ ..state, card, rolls: 0, dice: [] }, action))
                        }
                    }
            }
        }
    }

    replay : U64, List(Action) -> Try(Replay, ReplayFailure)
    replay = |seed, actions| match start(seed) {
        Err(_) => Err(ReplayFailure.BadSeed)
        Ok(state) => replay_from(state, actions, 0, [])
    }
}

valid_holds : List(U64) -> Bool
valid_holds = |held|
    List.len(held) <= 5 and List.all(held, |position|
        position <= 4 and List.len(List.keep_if(held, |other| other == position)) == 1)

accept : Turns.State, Turns.Action -> Turns.Receipt
accept = |state, action| {
    ordinal = state.sequence + 1
    { ordinal, action, state: { ..state, sequence: ordinal } }
}

roll : Turns.State, Turns.Action, List(U64) -> Turns.Receipt
roll = |state, action, held| {
    # Position order is canonical, regardless of the caller's hold-list order.
    next = List.fold([0, 1, 2, 3, 4], { rng: state.rng, dice: [] }, |acc, position|
        if List.any(held, |hold| hold == position) {
            face = List.get(state.dice, position) ?? 0
            { ..acc, dice: List.append(acc.dice, face) }
        } else {
            # Same bounded recurrence as Pig; the largest product fits U64.
            rng = (acc.rng * 16807) % 2147483647
            face = ((rng - 1) % 6) + 1
            { rng, dice: List.append(acc.dice, face) }
        })
    accept({ ..state, rng: next.rng, dice: next.dice, rolls: state.rolls + 1 }, action)
}

replay_from : Turns.State, List(Turns.Action), U64, List(Turns.Receipt) -> Try(Turns.Replay, Turns.ReplayFailure)
replay_from = |state, actions, index, accepted| match List.get(actions, index) {
    Err(_) => Ok({ state, accepted })
    Ok(action) => match Turns.apply(state, action) {
        Err(reason) => Err(Turns.ReplayFailure.Rejected({ ordinal: index + 1, reason }))
        Ok(entry) => replay_from(entry.state, actions, index + 1, List.append(accepted, entry))
    }
}

three_rolls : List(Turns.Action)
three_rolls = [Turns.Action.Roll([]), Turns.Action.Roll([3, 1]), Turns.Action.Roll([0, 1, 2, 3, 4])]

expect match Turns.replay(1, three_rolls) {
    Err(_) => Bool.False
    Ok(record) =>
        List.map(record.accepted, |entry| entry.state.dice) ==
            [[1, 1, 5, 2, 4], [2, 1, 6, 2, 2], [2, 1, 6, 2, 2]] and
        List.map(record.accepted, |entry| entry.state.rng) == [1144108930, 1457850878, 1457850878] and
        List.map(record.accepted, |entry| entry.ordinal) == [1, 2, 3] and record.state.rolls == 3
}

expect match Turns.replay(1, List.append(three_rolls, Turns.Action.Roll([]))) {
    Err(Turns.ReplayFailure.Rejected(problem)) => match problem.reason {
        Turns.Failure.RollLimit => problem.ordinal == 4
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Turns.replay(1, [Turns.Action.Roll([0])]) {
    Err(Turns.ReplayFailure.Rejected(problem)) => match problem.reason {
        Turns.Failure.FirstRollCannotHold => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Turns.replay(1, [Turns.Action.Score(Scorecard.Category.Chance)]) {
    Err(Turns.ReplayFailure.Rejected(problem)) => match problem.reason {
        Turns.Failure.NoRoll => problem.ordinal == 1
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Turns.replay(1, [Turns.Action.Roll([])]) {
    Err(_) => Bool.False
    Ok(record) => match Turns.apply(record.state, Turns.Action.Roll([1, 1])) {
        Err(Turns.Failure.InvalidHold) => match Turns.apply(record.state, Turns.Action.Roll([5])) {
            Err(Turns.Failure.InvalidHold) => match Turns.apply(record.state, Turns.Action.Roll([1, 3])) {
                Err(_) => Bool.False
                Ok(valid) =>
                    record.state.rng == 1144108930 and record.state.sequence == 1 and
                    valid.ordinal == 2 and valid.state.rng == 1457850878 and valid.state.dice == [2, 1, 6, 2, 2]
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect match Turns.replay(1, List.concat(three_rolls, [Turns.Action.Score(Scorecard.Category.Chance), Turns.Action.Roll([])])) {
    Err(_) => Bool.False
    Ok(record) => match List.get(record.accepted, 3) {
        Err(_) => Bool.False
        Ok(scored) =>
            scored.state.dice == [] and scored.state.rolls == 0 and scored.state.rng == 1457850878 and
            Scorecard.totals(scored.state.card).lower == 13 and
            record.state.dice == [5, 1, 6, 5, 6] and record.state.rolls == 1 and record.state.sequence == 5 and
            Scorecard.totals(record.state.card).lower == 13
    }
}

expect match Turns.replay(1, [Turns.Action.Roll([]), Turns.Action.Score(Scorecard.Category.Chance), Turns.Action.Roll([]), Turns.Action.Score(Scorecard.Category.Chance), Turns.Action.Roll([])]) {
    Err(Turns.ReplayFailure.Rejected(problem)) => match problem.reason {
        Turns.Failure.ScoreRefused(Scorecard.Failure.CategoryUsed) => problem.ordinal == 4
        _ => Bool.False
    }
    _ => Bool.False
}

full_game : List(Turns.Action)
full_game = List.fold([
    Scorecard.Category.Ones, Scorecard.Category.Twos, Scorecard.Category.Threes,
    Scorecard.Category.Fours, Scorecard.Category.Fives, Scorecard.Category.Sixes,
    Scorecard.Category.ThreeKind, Scorecard.Category.FourKind, Scorecard.Category.FullHouse,
    Scorecard.Category.SmallStraight, Scorecard.Category.LargeStraight, Scorecard.Category.FiveAlike, Scorecard.Category.Chance,
], [], |steps, category| List.concat(steps, [Turns.Action.Roll([]), Turns.Action.Score(category)]))

expect match Turns.replay(37, full_game) {
    Err(_) => Bool.False
    Ok(record) =>
        Scorecard.totals(record.state.card).complete and record.state.sequence == 26 and
        List.len(record.state.card.used) == 13 and record.state.dice == [] and record.state.rolls == 0
}

expect match Turns.replay(37, List.append(full_game, Turns.Action.Roll([]))) {
    Err(Turns.ReplayFailure.Rejected(problem)) => match problem.reason {
        Turns.Failure.Completed => problem.ordinal == 27
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Turns.start(0) {
    Err(Turns.Failure.InvalidSeed) => Bool.True
    _ => Bool.False
}
expect match Turns.replay(2147483647, []) {
    Err(Turns.ReplayFailure.BadSeed) => Bool.True
    _ => Bool.False
}
