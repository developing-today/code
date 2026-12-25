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

event_key : Breaker.Event -> I64
event_key = |event| match event {
    Breaker.Event.Traveled => 0
    Breaker.Event.PaddleHit => 1
    Breaker.Event.Missed => 2
    Breaker.Event.Brick(cell) => 3 + cell.y * 9 + cell.x
}

expect match Breaker.replay(level, 1, List.repeat(Breaker.Move.Right, 4)) {
    Err(_) => Bool.False
    Ok(prefix) => match Breaker.resume(prefix.state, List.repeat(Breaker.Move.Right, 6)) {
        Err(_) => Bool.False
        Ok(suffix) => match result {
            Err(_) => Bool.False
            Ok(full) => match suffix.state.status {
                Breaker.Status.Won => {
                    a = suffix.state
                    b = full.state
                    a.sequence == b.sequence and a.points == b.points and a.lives == b.lives and
                        a.center == b.center and List.is_empty(a.bricks) and
                        a.ball.x == b.ball.x and a.ball.y == b.ball.y and
                        a.ball.vx == b.ball.vx and a.ball.vy == b.ball.vy and
                        List.map(List.concat(prefix.accepted, suffix.accepted), |entry| event_key(entry.event)) ==
                            List.map(full.accepted, |entry| event_key(entry.event)) and
                        List.map(suffix.accepted, |entry| entry.ordinal) == [5, 6, 7, 8, 9, 10]
                }
                _ => Bool.False
            }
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

expect {
    tape = List.repeat(Breaker.Move.Hold, 3)
    full_replay = Breaker.replay([{ x: 7, y: 2 }], 2, tape) ?? crash "valid tape"
    first_part = Breaker.replay([{ x: 7, y: 2 }], 2, List.take_first(tape, 1)) ?? crash "valid prefix"
    match (Breaker.resume_bounded(first_part.state, List.drop_first(tape, 1), 2),
        Breaker.resume_bounded(first_part.state, List.drop_first(tape, 1), 1)) {
        (Ok(suffix), Err(TooManyMoves)) => match List.last(suffix.accepted) {
            Ok(last) => last.ordinal == 3 and suffix.state.sequence == full_replay.state.sequence and
                suffix.state.points == full_replay.state.points and suffix.state.points == 1
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
}
