import arcade.Breaker

Consumer := {}.{}

level : List(Breaker.Position)
level = [{ x: 7, y: 2 }, { x: 2, y: 2 }]

result : Try(Breaker.Replay, Breaker.ReplayFailure)
result = Breaker.replay(level, 1, List.repeat(Breaker.Move.Right, 10))

expect match result {
    Err(_) => Bool.False
    Ok(replayed) => match replayed.state.status {
        Breaker.Status.Won =>
            replayed.state.points == 2 and replayed.state.lives == 1 and List.is_empty(replayed.state.bricks) and
            List.len(replayed.accepted) == 10
        _ => Bool.False
    }
}
