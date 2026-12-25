import pong.Pong
import pong.PongText

TextConsumer := {}.{}

result : Try(Pong.Replay, PongText.ReplayFailure)
result = PongText.replay(List.repeat("down up", 20))

expect match result {
    Err(_) => Bool.False
    Ok(match_result) => Str.ends_with(PongText.render(match_result.state), "Left 5 | Right 0\nTicks: 20\nLeft wins.")
}

expect {
    opening = PongText.replay(List.repeat("down up", 10)) ?? crash "trusted opening"
    continued = PongText.resume_bounded(opening.state, List.repeat("down up", 10), 10) ?? crash "trusted suffix"
    whole = PongText.replay(List.repeat("down up", 20)) ?? crash "uninterrupted game"
    List.map(continued.accepted, |entry| entry.ordinal) == [11, 12, 13, 14, 15, 16, 17, 18, 19, 20]
        and PongText.render(continued.state) == PongText.render(whole.state)
}

expect {
    opening = PongText.replay(List.repeat("down up", 10)) ?? crash "trusted opening"
    finished = PongText.replay(List.repeat("down up", 20)) ?? crash "finished game"
    match (PongText.resume_bounded(opening.state, ["down up", "hold BAD"], 2),
        PongText.resume_bounded(finished.state, ["hold hold"], 1)) {
        (Err(PongText.ResumeFailure.RejectedReplay(PongText.ReplayFailure.Rejected(bad))),
            Err(PongText.ResumeFailure.RejectedReplay(PongText.ReplayFailure.Rejected(after_end)))) =>
            match (bad.reason, after_end.reason) {
                (PongText.Failure.BadPaddle(Pong.Side.Right), PongText.Failure.Refused(Pong.Failure.Finished)) =>
                    bad.ordinal == 12 and after_end.ordinal == 21
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect match (PongText.resume_bounded(Pong.initial, ["invalid"], 0),
    PongText.resume_bounded(Pong.initial, List.repeat("hold hold", 513), 513),
    PongText.resume_bounded({ ..Pong.initial, sequence: 18446744073709551615 }, ["hold hold"], 1)) {
    (Err(PongText.ResumeFailure.TooManyTicks), Err(PongText.ResumeFailure.TooManyTicks), Err(PongText.ResumeFailure.SequenceExhausted)) => Bool.True
    _ => Bool.False
}
