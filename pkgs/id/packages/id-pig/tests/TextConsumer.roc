import pig.Pig
import pig.PigText

TextConsumer := {}.{}

trace : List(Str)
trace = [
    "roll", "roll", "roll", "roll", "roll", "roll", "bank", "roll",
    "roll", "roll", "roll", "roll", "roll", "roll", "bank", "roll",
    "roll", "roll", "roll", "roll", "roll", "roll", "roll", "roll",
    "roll", "bank", "roll", "roll", "roll", "roll", "roll", "roll",
    "bank", "roll", "roll", "roll", "roll", "bank", "roll", "roll",
    "roll", "roll", "roll", "bank",
]

match_result : Try(PigText.Replay, PigText.ReplayFailure)
match_result = PigText.replay(37, trace)

expect match match_result {
    Err(_) => Bool.False
    Ok(result) => match result.state.outcome {
        Pig.Outcome.Won(Pig.Player.Second) =>
            List.len(result.accepted) == 44 and result.state.first_score == 19 and result.state.second_score == 103 and
            Str.ends_with(PigText.render_audit(result), "First 19 | Second 103 | Held 0 | Actions 44\nSecond wins.")
        _ => Bool.False
    }
}
