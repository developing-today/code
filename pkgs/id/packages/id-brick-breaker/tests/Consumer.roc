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

expect match Breaker.replay(level, 1, List.repeat(Breaker.Move.Right, 4)) {
    Err(_) => Bool.False
    Ok(prefix) => match Breaker.resume(prefix.state, List.repeat(Breaker.Move.Right, 6)) {
        Err(_) => Bool.False
        Ok(suffix) => match result {
            Err(_) => Bool.False
            Ok(full) => suffix.state == full.state and
                List.concat(prefix.accepted, suffix.accepted) == full.accepted and
                List.map(suffix.accepted, |entry| entry.ordinal) == [5, 6, 7, 8, 9, 10]
        }
    }
}

expect match result {
    Err(_) => Bool.False
    Ok(finished) => match Breaker.resume(finished.state, [Breaker.Move.Right]) {
        Err(Breaker.ReplayFailure.Rejected(problem)) => problem.ordinal == 11
        _ => Bool.False
    }
}
