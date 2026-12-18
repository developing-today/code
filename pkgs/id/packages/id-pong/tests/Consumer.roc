import pong.Pong

Consumer := {}.{}

moves : Pong.Tick
moves = { left: Pong.Move.Hold, right: Pong.Move.Up }

complete : Try(Pong.Replay, Pong.ReplayFailure)
complete = Pong.replay(List.repeat(moves, 20))

expect match complete {
    Err(_) => Bool.False
    Ok(run) => match run.state.result {
        Pong.Result.Won(Pong.Side.Left) =>
            run.state.left_score == 5 and run.state.right_score == 0 and run.state.sequence == 20
        _ => Bool.False
    }
}

expect {
    turns : List(Pong.Tick)
    turns = List.repeat({ left: Pong.Move.Hold, right: Pong.Move.Hold }, 4)
    match Pong.replay_bounded(turns, 4) {
        Ok(record) => match List.get(record.accepted, 3) {
            Ok(entry) => match entry.event {
                Pong.Event.PaddleHit(Pong.Side.Right) =>
                    entry.ordinal == 4 and record.state.sequence == 4 and record.state.ball.x == 8
                _ => Bool.False
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
}

expect match Pong.replay_bounded(List.repeat({ left: Pong.Move.Hold, right: Pong.Move.Hold }, 4), 3) {
    Err(TooManyTicks) => Bool.True
    _ => Bool.False
}

expect match Pong.replay_bounded([], 0) {
    Ok(record) => record.state.sequence == 0 and List.is_empty(record.accepted)
    Err(_) => Bool.False
}
