import dice.TurnsText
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

text_game : List(Str)
text_game = ["roll", "score ones", "roll", "score twos", "roll", "score threes", "roll", "score fours", "roll", "score fives", "roll", "score sixes", "roll", "score three-kind", "roll", "score four-kind", "roll", "score full-house", "roll", "score small-straight", "roll", "score large-straight", "roll", "score five-alike", "roll", "score chance"]

expect match TurnsText.replay(37, text_game) {
    Ok(audit) => audit.state.sequence == 26 and TurnsText.render(audit.state) == "Dice: -\nRolls remaining: 0 | Complete\nones: 1\ntwos: 0\nthrees: 0\nfours: 4\nfives: 0\nsixes: 18\nthree-kind: 0\nfour-kind: 0\nfull-house: 0\nsmall-straight: 0\nlarge-straight: 0\nfive-alike: 0\nchance: 15\nUpper: 23 | Lower: 15 | Bonus: 0 | Total: 38"
    Err(_) => Bool.False
}

expect match filled {
    Err(_) => Bool.False
    Ok(state) => {
        hand = [1, 2, 3, 4, 6]
        match Scorecard.available(state, hand) {
            Err(_) => Bool.False
            Ok(options) =>
                List.map(options, |choice| choice.points) == [1, 2, 3, 4, 0, 6, 0, 0, 30, 0, 0, 16] and
                    List.all(options, |choice| match Scorecard.record(state, choice.category, hand) {
                        Err(_) => Bool.False
                        Ok(recorded) => Scorecard.totals(recorded).total == 25 + choice.points
                    })
        }
    }
}

expect match Scorecard.available(Scorecard.empty, [1, 2, 3, 4, 0]) {
    Err(Scorecard.Failure.InvalidHand) => Bool.True
    _ => Bool.False
}

expect match TurnsText.replay(37, text_game) {
    Err(_) => Bool.False
    Ok(audit) => match Scorecard.available(audit.state.card, [1, 1, 1, 1, 1]) {
        Err(_) => Bool.False
        Ok(options) => List.is_empty(options)
    }
}

expect {
    tie_hand = [6, 6, 6, 6, 5]
    first_filled = Scorecard.record(Scorecard.empty, Scorecard.Category.ThreeKind, tie_hand) ?? crash "open"
    match (Scorecard.best_immediate(Scorecard.empty, tie_hand), Scorecard.best_immediate(first_filled, tie_hand)) {
        (Ok(Best(first_pick)), Ok(Best(second_pick))) =>
            match (first_pick.category, second_pick.category) {
                (Scorecard.Category.ThreeKind, Scorecard.Category.FourKind) =>
                    first_pick.points == 29 and second_pick.points == 29
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect match Scorecard.best_immediate(Scorecard.empty, [1, 1, 7, 1, 1]) {
    Err(Scorecard.Failure.InvalidHand) => Bool.True
    _ => Bool.False
}

expect {
    prefix = TurnsText.replay(1, ["roll", "roll 2 4"]) ?? crash "valid prefix"
    full = TurnsText.replay(1, ["roll", "roll 2 4", "score chance", "roll"]) ?? crash "valid tape"
    match TurnsText.resume_bounded(prefix.state, ["score chance", "roll"], 2) {
        Ok(resumed) => resumed.state.rng == full.state.rng and
            TurnsText.render(resumed.state) == TurnsText.render(full.state) and
            List.map(resumed.accepted, |receipt| receipt.ordinal) == [3, 4]
        Err(_) => Bool.False
    }
}

expect {
    prefix = TurnsText.replay(1, ["roll", "roll 2 4"]) ?? crash "valid prefix"
    match (
        TurnsText.resume_bounded(prefix.state, ["score chance", "score chance"], 2),
        TurnsText.resume_bounded(prefix.state, ["score chance", "roll"], 1),
    ) {
        (Err(TurnsText.ResumeFailure.RejectedReplay(TurnsText.ReplayFailure.Rejected({ ordinal, reason: TurnsText.Failure.Refused(Turns.Failure.NoRoll) }))),
         Err(TurnsText.ResumeFailure.TooManyCommands)) => ordinal == 4 and prefix.state.sequence == 2
        _ => Bool.False
    }
}

expect {
    baseline = Turns.start(37) ?? crash "valid seed"
    at_limit = { ..baseline, sequence: 18446744073709551615 }
    match (
        TurnsText.resume_bounded(at_limit, [], 0),
        TurnsText.resume_bounded(at_limit, ["roll"], 1),
        TurnsText.resume_bounded(baseline, List.repeat("roll", 65), 65),
    ) {
        (Ok(unchanged), Err(TurnsText.ResumeFailure.SequenceExhausted), Err(TurnsText.ResumeFailure.TooManyCommands)) =>
            unchanged.state.sequence == at_limit.sequence and List.is_empty(unchanged.accepted)
        _ => Bool.False
    }
}

expect {
    twos = Scorecard.record(Scorecard.empty, Scorecard.Category.Twos, [2, 2, 2, 2, 2]) ?? crash "open twos"
    threes = Scorecard.record(twos, Scorecard.Category.Threes, [3, 3, 3, 3, 3]) ?? crash "open threes"
    fours = Scorecard.record(threes, Scorecard.Category.Fours, [4, 4, 4, 4, 4]) ?? crash "open fours"
    prior = Scorecard.record(fours, Scorecard.Category.Fives, [5, 5, 5, 1, 1]) ?? crash "open fives"
    hand = [6, 1, 1, 1, 1]
    next = Scorecard.record(prior, Scorecard.Category.Sixes, hand) ?? crash "crosses bonus threshold"
    match (Scorecard.preview_totals(prior, hand), Scorecard.preview_totals(next, hand)) {
        (Ok(choices), Ok(after)) => match (List.get(choices, 0), List.get(choices, 1), List.first(after)) {
            (Ok(ones), Ok(sixes), Ok(already_paid)) => match (ones.slot.category, sixes.slot.category, already_paid.slot.category) {
                (Scorecard.Category.Ones, Scorecard.Category.Sixes, Scorecard.Category.Ones) =>
                    ones.slot.points == 4 and ones.resulting.total == 99 and ones.bonus_added == 35
                    and sixes.slot.points == 6 and sixes.resulting.total == 101 and sixes.bonus_added == 35
                    and already_paid.resulting.total == 105 and already_paid.bonus_added == 0
                    and Scorecard.totals(prior).total == 60
                    and List.all(choices, |choice| match Scorecard.record(prior, choice.slot.category, hand) {
                        Ok(applied) => Scorecard.totals(applied).total == choice.resulting.total
                        Err(_) => Bool.False
                    })
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect match TurnsText.completed_score(37, text_game) {
    Ok(proof) => proof.accepted_commands == 26 and proof.totals.complete
        and proof.totals.upper == 23 and proof.totals.lower == 15 and proof.totals.total == 38
    Err(_) => Bool.False
}

expect match TurnsText.completed_score(37, List.take_first(text_game, 2)) {
    Err(TurnsText.CompletedFailure.Incomplete(details)) =>
        details.accepted_commands == 2 and details.open_categories == 12
    _ => Bool.False
}

expect match TurnsText.completed_score(37, List.append(text_game, "roll")) {
    Err(TurnsText.CompletedFailure.ReplayRejected(TurnsText.ReplayFailure.Rejected({
        ordinal, reason: TurnsText.Failure.Refused(Turns.Failure.Completed),
    }))) => ordinal == 27
    _ => Bool.False
}
