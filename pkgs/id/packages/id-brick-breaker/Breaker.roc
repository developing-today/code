## Pure single-player Brick Breaker. Rectangular integer arena x=0..8,
## y=0..6; brick cells occupy rows 0..2 and row 6 is the paddle line.
## Each tick moves the paddle, resolves side/top wall reflection, then
## tests the corrected cell against bricks or the paddle. No host clock.
Breaker := {}.{
    Position := { x : I64, y : I64 }.{}
    Move := [Left, Hold, Right].{}
    Status := [Playing, Won, Lost].{}
    Event := [Traveled, Brick(Position), PaddleHit, Missed].{}
    Ball := { x : I64, y : I64, vx : I64, vy : I64 }.{}
    State := {
        ball : Ball, center : I64, bricks : List(Position),
        points : U64, lives : U64, status : Status, sequence : U64,
    }.{}
    Tick := { state : State, event : Event, ordinal : U64 }.{}
    Replay := { state : State, accepted : List(Tick) }.{}
    Failure := [EmptyLayout, MalformedLayout, DuplicateBrick, InvalidLives, Finished].{}
    ReplayFailure := [BadStart(Failure), Rejected({ ordinal : U64, reason : Failure })].{}

    start : List(Position), U64 -> Try(State, Failure)
    start = |bricks, lives| {
        if lives == 0 or lives > 5 { Err(Failure.InvalidLives) }
        else if List.is_empty(bricks) { Err(Failure.EmptyLayout) }
        else if List.len(bricks) > 27 { Err(Failure.MalformedLayout) }
        else { match validate(bricks, 0, []) {
            Err(reason) => Err(reason)
            Ok(_) => Ok({ ball: serve, center: 4, bricks, points: 0, lives, status: Status.Playing, sequence: 0 })
        } }
    }

    ## Use states returned by start/tick/replay.
    tick : State, Move -> Try(Tick, Failure)
    tick = |state, move| match state.status {
        Status.Playing => Ok(step(state, move))
        _ => Err(Failure.Finished)
    }

    replay : List(Position), U64, List(Move) -> Try(Replay, ReplayFailure)
    replay = |bricks, lives, moves| match start(bricks, lives) {
        Err(reason) => Err(ReplayFailure.BadStart(reason))
        Ok(state) => resume(state, moves)
    }

    ## Continue from a state returned by start, tick, or replay.
    ## Receipts cover only the supplied moves and keep their original ordinals.
    resume : State, List(Move) -> Try(Replay, ReplayFailure)
    resume = |state, moves| replay_from(state, moves, 0, [])

    ## Bound receipt allocation for a caller-supplied checkpoint continuation.
    ## This does not validate serialized states or reset the game clock.
    resume_bounded : State, List(Move), U64 -> Try(Replay, [TooManyMoves, RejectedReplay(ReplayFailure)])
    resume_bounded = |state, moves, limit| {
        if List.len(moves) > limit { Err(TooManyMoves) }
        else match resume(state, moves) {
            Ok(result) => Ok(result)
            Err(reason) => Err(RejectedReplay(reason))
        }
    }

}

serve : Breaker.Ball
serve = { x: 4, y: 5, vx: 1, vy: 0 - 1 }

same : Breaker.Position, Breaker.Position -> Bool
same = |a, b| a.x == b.x and a.y == b.y

has_brick : List(Breaker.Position), Breaker.Position -> Bool
has_brick = |bricks, point| List.any(bricks, |brick| same(brick, point))

validate : List(Breaker.Position), U64, List(Breaker.Position) -> Try({}, Breaker.Failure)
validate = |bricks, cursor, seen| match List.get(bricks, cursor) {
    Err(_) => Ok({})
    Ok(point) =>
        if point.x < 0 or point.x > 8 or point.y < 0 or point.y > 2 { Err(Breaker.Failure.MalformedLayout) }
        else if has_brick(seen, point) { Err(Breaker.Failure.DuplicateBrick) }
        else { validate(bricks, cursor + 1, List.append(seen, point)) }
}

move_center : I64, Breaker.Move -> I64
move_center = |center, move| {
    wanted = match move {
        Breaker.Move.Left => center - 1
        Breaker.Move.Right => center + 1
        Breaker.Move.Hold => center
    }
    if wanted < 1 { 1 } else if wanted > 7 { 7 } else { wanted }
}

step : Breaker.State, Breaker.Move -> Breaker.Tick
step = |state, move| {
    center = move_center(state.center, move)
    ordinal = state.sequence + 1
    raw_x = state.ball.x + state.ball.vx
    horizontal = if raw_x < 0 { { x: 0 - raw_x, dx: 0 - state.ball.vx } }
        else if raw_x > 8 { { x: 16 - raw_x, dx: 0 - state.ball.vx } }
        else { { x: raw_x, dx: state.ball.vx } }
    raw_y = state.ball.y + state.ball.vy
    vertical = if raw_y < 0 { { y: 0 - raw_y, dy: 0 - state.ball.vy } }
        else { { y: raw_y, dy: state.ball.vy } }
    point = { x: horizontal.x, y: vertical.y }
    next = { ..state, center, sequence: ordinal }
    if has_brick(next.bricks, point) {
        remaining = List.keep_if(next.bricks, |brick| !same(brick, point))
        status = if List.is_empty(remaining) { Breaker.Status.Won } else { Breaker.Status.Playing }
        # The ball reaches the corrected column but stops at the previous
        # row, then reverses the vertically corrected velocity.
        ball = { x: point.x, y: state.ball.y, vx: horizontal.dx, vy: 0 - vertical.dy }
        { state: { ..next, ball, bricks: remaining, points: state.points + 1, status }, event: Breaker.Event.Brick(point), ordinal }
    } else if point.y == 6 {
        offset = point.x - center
        if offset >= (0 - 1) and offset <= 1 {
            # The edges steer by one cell; a center hit preserves horizontal
            # direction, keeping every stroke at exactly one column a tick.
            dx = if offset == 0 { horizontal.dx } else { offset }
            ball = { x: point.x, y: point.y, vx: dx, vy: 0 - 1 }
            { state: { ..next, ball }, event: Breaker.Event.PaddleHit, ordinal }
        } else {
            lives = state.lives - 1
            status = if lives == 0 { Breaker.Status.Lost } else { Breaker.Status.Playing }
            { state: { ..next, ball: serve, lives, status }, event: Breaker.Event.Missed, ordinal }
        }
    } else {
        ball = { x: point.x, y: point.y, vx: horizontal.dx, vy: vertical.dy }
        { state: { ..next, ball }, event: Breaker.Event.Traveled, ordinal }
    }
}

replay_from : Breaker.State, List(Breaker.Move), U64, List(Breaker.Tick) -> Try(Breaker.Replay, Breaker.ReplayFailure)
replay_from = |state, moves, cursor, receipts| match List.get(moves, cursor) {
    Err(_) => Ok({ state, accepted: receipts })
    Ok(move) => match Breaker.tick(state, move) {
        Err(reason) => Err(Breaker.ReplayFailure.Rejected({ ordinal: state.sequence + 1, reason }))
        Ok(entry) => replay_from(entry.state, moves, cursor + 1, List.append(receipts, entry))
    }
}

target : Breaker.Position
target = { x: 0, y: 0 }

fixture : Breaker.State
fixture = { ball: serve, center: 4, bricks: [target], points: 0, lives: 2, status: Breaker.Status.Playing, sequence: 0 }

expect match Breaker.start([], 2) {
    Err(Breaker.Failure.EmptyLayout) => Bool.True
    _ => Bool.False
}
expect match Breaker.start([target], 0) {
    Err(Breaker.Failure.InvalidLives) => Bool.True
    _ => Bool.False
}
expect match Breaker.start([target, target], 2) {
    Err(Breaker.Failure.DuplicateBrick) => Bool.True
    _ => Bool.False
}
expect match Breaker.start([{ x: 0, y: 3 }], 2) {
    Err(Breaker.Failure.MalformedLayout) => Bool.True
    _ => Bool.False
}
expect match Breaker.tick({ ..fixture, center: 7, ball: { x: 8, y: 0, vx: 1, vy: 0 - 1 } }, Breaker.Move.Right) {
    Err(_) => Bool.False
    Ok(entry) => entry.state.center == 7 and entry.state.ball.x == 7 and entry.state.ball.y == 1 and
        entry.state.ball.vx == (0 - 1) and entry.state.ball.vy == 1
}
expect match Breaker.tick({ ..fixture, bricks: [target, { x: 7, y: 1 }], ball: { x: 8, y: 0, vx: 1, vy: 0 - 1 } }, Breaker.Move.Hold) {
    Err(_) => Bool.False
    Ok(entry) => match entry.event {
        Breaker.Event.Brick(hit) => same(hit, { x: 7, y: 1 }) and entry.state.points == 1 and List.len(entry.state.bricks) == 1 and
            entry.state.ball.x == 7 and entry.state.ball.y == 0 and entry.state.ball.vx == (0 - 1) and entry.state.ball.vy == (0 - 1)
        _ => Bool.False
    }
}
expect match Breaker.tick({ ..fixture, center: 6, ball: { x: 5, y: 5, vx: 1, vy: 1 } }, Breaker.Move.Right) {
    Err(_) => Bool.False
    Ok(entry) => match entry.event {
        Breaker.Event.PaddleHit => entry.state.lives == 2 and entry.state.ball.x == 6 and entry.state.ball.y == 6 and
            entry.state.ball.vx == (0 - 1) and entry.state.ball.vy == (0 - 1)
        _ => Bool.False
    }
}
expect match Breaker.tick({ ..fixture, center: 1, ball: { x: 6, y: 5, vx: 1, vy: 1 } }, Breaker.Move.Left) {
    Err(_) => Bool.False
    Ok(entry) => match entry.event {
        Breaker.Event.Missed => entry.state.lives == 1 and entry.state.center == 1 and
            entry.state.ball.x == 4 and entry.state.ball.y == 5 and List.len(entry.state.bricks) == 1
        _ => Bool.False
    }
}
expect match Breaker.tick({ ..fixture, lives: 1, ball: { x: 7, y: 5, vx: 1, vy: 1 } }, Breaker.Move.Hold) {
    Err(_) => Bool.False
    Ok(entry) => match entry.state.status {
        Breaker.Status.Lost => entry.state.lives == 0
        _ => Bool.False
    }
}

winning_layout : List(Breaker.Position)
winning_layout = [{ x: 7, y: 2 }, { x: 2, y: 2 }]

expect match Breaker.replay(winning_layout, 2, List.repeat(Breaker.Move.Right, 10)) {
    Err(_) => Bool.False
    Ok(outcome) => match outcome.state.status {
        Breaker.Status.Won => outcome.state.points == 2 and outcome.state.lives == 2 and
            List.is_empty(outcome.state.bricks) and outcome.state.sequence == 10 and
            List.map(List.keep_if(outcome.accepted, |entry| match entry.event {
                Breaker.Event.Brick(_) => Bool.True
                _ => Bool.False
            }), |entry| entry.ordinal) == [3, 10]
        _ => Bool.False
    }
}

expect match Breaker.replay(winning_layout, 2, List.repeat(Breaker.Move.Right, 11)) {
    Err(Breaker.ReplayFailure.Rejected(problem)) => problem.ordinal == 11
    _ => Bool.False
}
