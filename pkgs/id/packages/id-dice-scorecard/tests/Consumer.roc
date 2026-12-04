import dice.Scorecard
import dice.Turns

Consumer := {}.{}

slot : Scorecard.Category
slot = Scorecard.Category.FullHouse

filled : Try(Scorecard.State, Scorecard.Failure)
filled = Scorecard.record(Scorecard.empty, slot, [4, 2, 4, 2, 4])

expect match filled {
    Err(_) => Bool.False
    Ok(state) => {
        summary = Scorecard.totals(state)
        summary.upper == 0 and summary.lower == 25 and summary.bonus == 0 and
        summary.total == 25 and !summary.complete
    }
}

turns : List(Turns.Action)
turns = [Turns.Action.Roll([]), Turns.Action.Score(Scorecard.Category.Chance)]

turn_replay : Try(Turns.Replay, Turns.ReplayFailure)
turn_replay = Turns.replay(1, turns)

expect match turn_replay {
    Err(_) => Bool.False
    Ok(audit) =>
        List.map(audit.accepted, |entry| entry.state.dice) == [[1, 1, 5, 2, 4], []] and
        audit.state.sequence == 2 and audit.state.rng == 1144108930 and
        Scorecard.totals(audit.state.card).lower == 13
}
