## Pure two-player Pong. The board is x=0..8 and y=0..6 (up is -y).
## Paddle centers clamp to y=1..5 and cover center +/- 1.
## Per tick: move paddles, reflect vertical overshoot, then test the
## approached side's paddle at the reflected y. A paddle hit reverses
## horizontal travel and aims toward the struck edge of that paddle.
Pong := {}.{
    Move := [Up, Hold, Down].{}
    Side := [Left, Right].{}
    Result := [Playing, Won(Side)].{}
    Tick := { left : Move, right : Move }.{}
    Ball := { x : I64, y : I64, vx : I64, vy : I64 }.{}
    State := {
        ball : Ball, left_center : I64, right_center : I64,
        left_score : U64, right_score : U64, result : Result, sequence : U64,
    }.{}
    Event := [Traveled, PaddleHit(Side), Point(Side)].{}
    Receipt := { state : State, event : Event, ordinal : U64 }.{}
    Replay := { state : State, accepted : List(Receipt) }.{}
    Failure := [Finished].{}
    ReplayFailure := { ordinal : U64, reason : Failure }.{}

    initial : State
    initial = {
        ball: { x: 4, y: 3, vx: 1, vy: 0 }, left_center: 3, right_center: 3,
        left_score: 0, right_score: 0, result: Result.Playing, sequence: 0,
    }

    ## Intended for states produced by initial/replay/tick.
    tick : State, Tick -> Try(Receipt, Failure)
    tick = |state, moves| match state.result {
        Result.Won(_) => Err(Failure.Finished)
        Result.Playing => Ok(advance(state, moves))
    }

    replay : List(Tick) -> Try(Replay, ReplayFailure)
    replay = |ticks| replay_from(ticks, 0, initial, [])

    ## Limit typed input before allocating replay receipts.
    ## The old unbounded entry point and text tape format remain unchanged.
    replay_bounded : List(Tick), U64 -> Try(Replay, [TooManyTicks, Rejected(ReplayFailure)])
    replay_bounded = |ticks, max_ticks| {
        if List.len(ticks) > max_ticks {
            Err(TooManyTicks)
        } else {
            match replay(ticks) {
                Ok(output) => Ok(output)
                Err(reason) => Err(Rejected(reason))
            }
        }
    }

}

move_center : I64, Pong.Move -> I64
move_center = |center, move| {
    desired = match move {
        Pong.Move.Up => center - 1
        Pong.Move.Hold => center
        Pong.Move.Down => center + 1
    }
    if desired < 1 { 1 } else if desired > 5 { 5 } else { desired }
}

advance : Pong.State, Pong.Tick -> Pong.Receipt
advance = |state, moves| {
    ball = state.ball
    left_center = move_center(state.left_center, moves.left)
    right_center = move_center(state.right_center, moves.right)
    ordinal = state.sequence + 1
    raw_y = ball.y + ball.vy
    vertical = if raw_y < 0 {
        { y: 0 - raw_y, dy: 0 - ball.vy }
    } else if raw_y > 6 {
        { y: 12 - raw_y, dy: 0 - ball.vy }
    } else {
        { y: raw_y, dy: ball.vy }
    }
    x = ball.x + ball.vx
    next = { ..state, left_center, right_center, sequence: ordinal }
    if x == 0 {
        contact(next, x, vertical.y, left_center, Pong.Side.Left)
    } else if x == 8 {
        contact(next, x, vertical.y, right_center, Pong.Side.Right)
    } else {
        { state: { ..next, ball: { x, y: vertical.y, vx: ball.vx, vy: vertical.dy } }, event: Pong.Event.Traveled, ordinal }
    }
}

contact : Pong.State, I64, I64, I64, Pong.Side -> Pong.Receipt
contact = |state, x, y, center, side| {
    offset = y - center
    if offset >= (0 - 1) and offset <= 1 {
        ball = { x, y, vx: 0 - state.ball.vx, vy: offset }
        { state: { ..state, ball }, event: Pong.Event.PaddleHit(side), ordinal: state.sequence }
    } else {
        score_point(state, side)
    }
}

score_point : Pong.State, Pong.Side -> Pong.Receipt
score_point = |state, missed| {
    point = match missed {
        Pong.Side.Left => { who: Pong.Side.Right, left: state.left_score, right: state.right_score + 1, dx: 0 - 1 }
        Pong.Side.Right => { who: Pong.Side.Left, left: state.left_score + 1, right: state.right_score, dx: 1 }
    }
    result = if point.left >= 5 or point.right >= 5 { Pong.Result.Won(point.who) } else { Pong.Result.Playing }
    # Reset the ball only, serving toward the side that conceded. Paddles
    # remain at the centers established by this tick.
    next = {
        ..state, ball: { x: 4, y: 3, vx: point.dx, vy: 0 },
        left_score: point.left, right_score: point.right, result,
    }
    { state: next, event: Pong.Event.Point(point.who), ordinal: state.sequence }
}

replay_from : List(Pong.Tick), U64, Pong.State, List(Pong.Receipt) -> Try(Pong.Replay, Pong.ReplayFailure)
replay_from = |ticks, index, state, accepted| match List.get(ticks, index) {
    Err(_) => Ok({ state, accepted })
    Ok(moves) => match Pong.tick(state, moves) {
        Err(reason) => Err({ ordinal: index + 1, reason })
        Ok(entry) => replay_from(ticks, index + 1, entry.state, List.append(accepted, entry))
    }
}

fixture_state : Pong.State
fixture_state = Pong.initial

hold : Pong.Tick
hold = { left: Pong.Move.Hold, right: Pong.Move.Hold }

make_left_win : Pong.Tick
make_left_win = { left: Pong.Move.Down, right: Pong.Move.Up }

expect match Pong.replay(List.repeat(make_left_win, 2)) {
    Err(_) => Bool.False
    Ok(record) =>
        record.state.left_center == 5 and record.state.right_center == 1 and
        record.state.ball.x == 6 and record.state.ball.y == 3 and record.state.sequence == 2
}

expect match Pong.tick({ ..fixture_state, ball: { x: 3, y: 6, vx: 1, vy: 1 } }, hold) {
    Err(_) => Bool.False
    Ok(entry) =>
        entry.state.ball.x == 4 and entry.state.ball.y == 5 and entry.state.ball.vy == (0 - 1)
}

expect match Pong.tick({ ..fixture_state, right_center: 2, ball: { x: 7, y: 0, vx: 1, vy: 0 - 1 } }, hold) {
    Err(_) => Bool.False
    Ok(entry) => match entry.event {
        Pong.Event.PaddleHit(Pong.Side.Right) =>
            entry.state.ball.x == 8 and entry.state.ball.y == 1 and
            entry.state.ball.vx == (0 - 1) and entry.state.ball.vy == (0 - 1) and
            entry.state.left_score == 0
        _ => Bool.False
    }
}

expect match Pong.tick({ ..fixture_state, ball: { x: 1, y: 5, vx: 0 - 1, vy: 0 } }, {
    left: Pong.Move.Down, right: Pong.Move.Hold,
}) {
    Err(_) => Bool.False
    Ok(entry) => match entry.event {
        Pong.Event.PaddleHit(Pong.Side.Left) =>
            entry.state.left_center == 4 and entry.state.ball.x == 0 and
            entry.state.ball.vx == 1 and entry.state.ball.vy == 1
        _ => Bool.False
    }
}

expect match Pong.replay(List.repeat(make_left_win, 4)) {
    Err(_) => Bool.False
    Ok(record) => match List.last(record.accepted) {
        Err(_) => Bool.False
        Ok(entry) => match entry.event {
            Pong.Event.Point(Pong.Side.Left) =>
                record.state.left_score == 1 and record.state.right_score == 0 and
                record.state.ball.x == 4 and record.state.ball.y == 3 and
                record.state.ball.vx == 1 and record.state.ball.vy == 0 and
                record.state.left_center == 5 and record.state.right_center == 1 and entry.ordinal == 4
            _ => Bool.False
        }
    }
}

expect match Pong.tick({ ..fixture_state, left_center: 1, ball: { x: 1, y: 5, vx: 0 - 1, vy: 0 } }, hold) {
    Err(_) => Bool.False
    Ok(entry) => match entry.event {
        Pong.Event.Point(Pong.Side.Right) =>
            entry.state.right_score == 1 and entry.state.ball.x == 4 and entry.state.ball.vx == (0 - 1)
        _ => Bool.False
    }
}

expect match Pong.replay(List.repeat(make_left_win, 19)) {
    Err(_) => Bool.False
    Ok(record) => match record.state.result {
        Pong.Result.Playing => record.state.left_score == 4 and record.state.ball.x == 7
        _ => Bool.False
    }
}

expect match Pong.replay(List.repeat(make_left_win, 20)) {
    Err(_) => Bool.False
    Ok(record) => match record.state.result {
        Pong.Result.Won(Pong.Side.Left) =>
            record.state.left_score == 5 and record.state.right_score == 0 and
            List.len(record.accepted) == 20 and record.state.sequence == 20 and
            List.map(List.keep_if(record.accepted, |entry| match entry.event {
                Pong.Event.Point(_) => Bool.True
                _ => Bool.False
            }), |entry| entry.ordinal) == [4, 8, 12, 16, 20]
        _ => Bool.False
    }
}

expect match Pong.replay(List.repeat(make_left_win, 21)) {
    Err(problem) => match problem.reason {
        Pong.Failure.Finished => problem.ordinal == 21
    }
    _ => Bool.False
}
