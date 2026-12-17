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
