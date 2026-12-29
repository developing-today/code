import arcade.Breaker
import arcade.BreakerText

TextConsumer := {}.{}

level : List(Breaker.Position)
level = [{ x: 7, y: 2 }, { x: 2, y: 2 }]

replay : Try(Breaker.Replay, BreakerText.ReplayFailure)
replay = BreakerText.replay(level, 1, List.repeat("right", 10))

expect match replay {
    Err(_) => Bool.False
    Ok(result) => Str.ends_with(BreakerText.render(result.state), "Points 2 | Lives 1 | Ticks 10\nWon.")
}

expect {
    opening = BreakerText.replay(level, 1, List.repeat("right", 6)) ?? crash "trusted opening"
    continuation = BreakerText.resume_bounded(opening.state, List.repeat("right", 4), 4) ?? crash "resume works"
    whole = BreakerText.replay(level, 1, List.repeat("right", 10)) ?? crash "uninterrupted game"
    List.map(continuation.accepted, |entry| entry.ordinal) == [7, 8, 9, 10]
        and BreakerText.render(continuation.state) == BreakerText.render(whole.state)
}
expect {
    opening = BreakerText.replay(level, 1, List.repeat("right", 6)) ?? crash "trusted opening"
    match BreakerText.resume_bounded(opening.state, ["right", "wrong"], 2) {
        Err(BreakerText.ResumeFailure.RejectedReplay(BreakerText.ReplayFailure.Rejected(problem))) =>
            match problem.reason {
                BreakerText.Failure.UnknownCommand => problem.ordinal == 8
                _ => Bool.False
            }
        _ => Bool.False
    }
}
expect {
    opening = BreakerText.replay(level, 1, List.repeat("right", 6)) ?? crash "trusted opening"
    match (BreakerText.resume_bounded(opening.state, ["wrong"], 0),
        BreakerText.resume_bounded(opening.state, List.repeat("right", 513), 513),
        BreakerText.resume_bounded({ ..opening.state, sequence: 18446744073709551615 }, ["right"], 1)) {
        (Err(BreakerText.ResumeFailure.TooManyCommands), Err(BreakerText.ResumeFailure.TooManyCommands),
            Err(BreakerText.ResumeFailure.SequenceExhausted)) => Bool.True
        _ => Bool.False
    }
}
