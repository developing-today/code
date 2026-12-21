import Breaker

## Pure input/output for an explicit-tick Brick Breaker match.
## No separate game rules or ambient clock are consulted.
BreakerText := {}.{
    Failure := [UnknownCommand, Refused(Breaker.Failure)].{}
    ResumeFailure := [TooManyCommands, SequenceExhausted, RejectedReplay(ReplayFailure)].{}
    ReplayFailure := [TooManyCommands, BadStart(Breaker.Failure), Rejected({ ordinal : U64, reason : Failure })].{}

    ## A lowercase "left", "hold", or "right" advances exactly one tick.
    parse : Str -> Try(Breaker.Move, Failure)
    parse = |line| match line {
        "left" => Ok(Breaker.Move.Left)
        "hold" => Ok(Breaker.Move.Hold)
        "right" => Ok(Breaker.Move.Right)
        _ => Err(Failure.UnknownCommand)
    }

    step : Breaker.State, Str -> Try(Breaker.Tick, Failure)
    step = |state, line| match parse(line) {
        Err(reason) => Err(reason)
        Ok(move) => match Breaker.tick(state, move) {
            Err(reason) => Err(Failure.Refused(reason))
            Ok(entry) => Ok(entry)
        }
    }

    ## Up to 512 commands, with the first malformed/refused ordinal from 1.
    replay : List(Breaker.Position), U64, List(Str) -> Try(Breaker.Replay, ReplayFailure)
    replay = |layout, lives, commands| {
        if List.len(commands) > 512 { Err(ReplayFailure.TooManyCommands) }
        else { match Breaker.start(layout, lives) {
            Err(reason) => Err(ReplayFailure.BadStart(reason))
            Ok(state) => replay_at(state, commands, 0, [])
        } }
    }

    ## Continue from a trusted checkpoint with an explicit command limit
    ## below the hard text cap. Rejection ordinals stay on the game clock.
    resume_bounded : Breaker.State, List(Str), U64 -> Try(Breaker.Replay, ResumeFailure)
    resume_bounded = |state, commands, limit| {
        count = List.len(commands)
        if count > 512 or count > limit { Err(ResumeFailure.TooManyCommands) }
        else if count > 18446744073709551615 - state.sequence { Err(ResumeFailure.SequenceExhausted) }
        else match replay_at(state, commands, 0, []) {
            Ok(result) => Ok(result)
            Err(reason) => Err(ResumeFailure.RejectedReplay(reason))
        }
    }

    render : Breaker.State -> Str
    render = |state| board(state)

    render_after : Breaker.Tick -> Str
    render_after = |entry| {
        shown = board(entry.state)
        label = match entry.event {
            Breaker.Event.Traveled => ""
            Breaker.Event.PaddleHit => "\nPaddle hit."
            Breaker.Event.Missed => "\nBall missed."
            Breaker.Event.Brick(position) =>
                Str.join_with(["\nBrick cleared at ", position.x.to_str(), ",", position.y.to_str(), "."], "")
        }
        Str.concat(shown, label)
    }
}

replay_at : Breaker.State, List(Str), U64, List(Breaker.Tick) -> Try(Breaker.Replay, BreakerText.ReplayFailure)
replay_at = |state, commands, cursor, receipts| match List.get(commands, cursor) {
    Err(_) => Ok({ state, accepted: receipts })
    Ok(line) => match BreakerText.step(state, line) {
        Err(reason) => Err(BreakerText.ReplayFailure.Rejected({ ordinal: state.sequence + 1, reason }))
        Ok(entry) => replay_at(entry.state, commands, cursor + 1, List.append(receipts, entry))
    }
}

x_axis : List(I64)
x_axis = [0, 1, 2, 3, 4, 5, 6, 7, 8]

y_axis : List(I64)
y_axis = [0, 1, 2, 3, 4, 5, 6]

glyph : Breaker.State, I64, I64 -> Str
glyph = |state, x, y| {
    if x == state.ball.x and y == state.ball.y { "*" }
    else if y == 6 and x >= state.center - 1 and x <= state.center + 1 { "=" }
    else if List.any(state.bricks, |brick| brick.x == x and brick.y == y) { "#" }
    else { "." }
}

board : Breaker.State -> Str
board = |state| {
    grid = List.map(y_axis, |y| Str.join_with(List.map(x_axis, |x| glyph(state, x, y)), ""))
    metrics = Str.join_with(["Points ", state.points.to_str(), " | Lives ", state.lives.to_str(), " | Ticks ", state.sequence.to_str()], "")
    status = match state.status {
        Breaker.Status.Playing => "Playing."
        Breaker.Status.Won => "Won."
        Breaker.Status.Lost => "Lost."
    }
    Str.join_with(List.concat(["Brick Breaker 9x7"], List.concat(grid, [metrics, status])), "\n")
}

layout : List(Breaker.Position)
layout = [{ x: 7, y: 2 }, { x: 2, y: 2 }]

expect match BreakerText.replay(layout, 2, []) {
    Err(_) => Bool.False
    Ok(result) => BreakerText.render(result.state) ==
        "Brick Breaker 9x7\n.........\n.........\n..#....#.\n.........\n.........\n....*....\n...===...\nPoints 0 | Lives 2 | Ticks 0\nPlaying."
}

expect match BreakerText.replay(layout, 2, List.repeat("right", 3)) {
    Err(_) => Bool.False
    Ok(result) => match List.last(result.accepted) {
        Err(_) => Bool.False
        Ok(hit) => {
            shown = BreakerText.render_after(hit)
            Str.contains(shown, "\n..#......\n") and
                Str.ends_with(shown, "Points 1 | Lives 2 | Ticks 3\nPlaying.\nBrick cleared at 7,2.")
        }
    }
}

expect match BreakerText.replay(layout, 2, List.repeat("right", 6)) {
    Err(_) => Bool.False
    Ok(result) => match List.last(result.accepted) {
        Err(_) => Bool.False
        Ok(hit) => Str.contains(BreakerText.render_after(hit), "\n......*==\n") and Str.ends_with(BreakerText.render_after(hit), "Paddle hit.")
    }
}

expect match BreakerText.replay(layout, 2, List.repeat("right", 10)) {
    Err(_) => Bool.False
    Ok(result) => match List.last(result.accepted) {
        Err(_) => Bool.False
        Ok(hit) => List.is_empty(hit.state.bricks) and
            Str.ends_with(BreakerText.render_after(hit), "Points 2 | Lives 2 | Ticks 10\nWon.\nBrick cleared at 2,2.")
    }
}

expect match BreakerText.replay(layout, 2, List.repeat("right", 11)) {
    Err(BreakerText.ReplayFailure.Rejected(problem)) => match problem.reason {
        BreakerText.Failure.Refused(Breaker.Failure.Finished) => problem.ordinal == 11
        _ => Bool.False
    }
    _ => Bool.False
}

expect match BreakerText.replay(layout, 2, ["right", " hold", "left"]) {
    Err(BreakerText.ReplayFailure.Rejected(problem)) => match problem.reason {
        BreakerText.Failure.UnknownCommand => problem.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match BreakerText.replay([], 2, []) {
    Err(BreakerText.ReplayFailure.BadStart(Breaker.Failure.EmptyLayout)) => Bool.True
    _ => Bool.False
}

expect match BreakerText.replay(layout, 2, List.repeat("hold", 513)) {
    Err(BreakerText.ReplayFailure.TooManyCommands) => Bool.True
    _ => Bool.False
}

expect match Breaker.start(layout, 1) {
    Err(_) => Bool.False
    Ok(started) => match BreakerText.step({ ..started, center: 1, ball: { x: 7, y: 5, vx: 1, vy: 1 } }, "hold") {
        Err(_) => Bool.False
        Ok(missed) =>
            Str.ends_with(BreakerText.render_after(missed), "Points 0 | Lives 0 | Ticks 1\nLost.\nBall missed.") and missed.state.ball.x == 4
    }
}
