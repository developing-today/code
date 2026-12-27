import pong.Pong
import pong.PongText

TextConsumer := {}.{}

result : Try(Pong.Replay, PongText.ReplayFailure)
result = PongText.replay(List.repeat("down up", 20))

expect match result {
    Err(_) => Bool.False
    Ok(match_result) => Str.ends_with(PongText.render(match_result.state), "Left 5 | Right 0\nTicks: 20\nLeft wins.")
}
