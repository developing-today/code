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
