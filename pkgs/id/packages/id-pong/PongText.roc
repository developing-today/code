import Pong

## Two players supply one paddle move each to one explicit local tick.
## The adapter never reads a clock and never changes the match rules.
PongText := {}.{
    Failure := [BadShape, BadPaddle(Pong.Side), Refused(Pong.Failure)].{}
    ResumeFailure := [TooManyTicks, SequenceExhausted, RejectedReplay(ReplayFailure)].{}
    ReplayFailure := [TooManyTicks, Rejected({ ordinal : U64, reason : Failure })].{}

    ## Exact lowercase "up", "hold" or "down"; one ASCII space between
    ## left and right. Whitespace and extra tokens are not normalized.
    parse : Str -> Try(Pong.Tick, Failure)
    parse = |line| {
        if Str.count_utf8_bytes(line) > 9 { Err(Failure.BadShape) }
        else {
            fields = Str.split_on(line, " ")
            if List.len(fields) != 2 { Err(Failure.BadShape) }
            else if (List.get(fields, 0) ?? "") == "" or (List.get(fields, 1) ?? "") == "" { Err(Failure.BadShape) }
            else { match move(List.get(fields, 0) ?? "", Pong.Side.Left) {
                Err(reason) => Err(reason)
                Ok(left) => match move(List.get(fields, 1) ?? "", Pong.Side.Right) {
                    Err(reason) => Err(reason)
                    Ok(right) => Ok({ left, right })
                }
            } }
        }
    }

    step : Pong.State, Str -> Try(Pong.Receipt, Failure)
    step = |state, line| match parse(line) {
        Err(reason) => Err(reason)
        Ok(tick) => match Pong.tick(state, tick) {
            Err(reason) => Err(Failure.Refused(reason))
            Ok(entry) => Ok(entry)
        }
    }

    ## At most 512 ticks. The first bad line is identified from 1.
    replay : List(Str) -> Try(Pong.Replay, ReplayFailure)
    replay = |lines| {
        if List.len(lines) > 512 { Err(ReplayFailure.TooManyTicks) }
        else { replay_at(Pong.initial, lines, 0, []) }
    }

    ## Continue a trusted match checkpoint without restarting the game
    ## clock. The text hard cap and caller limit both apply.
    resume_bounded : Pong.State, List(Str), U64 -> Try(Pong.Replay, ResumeFailure)
    resume_bounded = |state, lines, limit| {
        count = List.len(lines)
        if count > 512 or count > limit { Err(ResumeFailure.TooManyTicks) }
        else if count > 18446744073709551615 - state.sequence { Err(ResumeFailure.SequenceExhausted) }
        else match replay_at(state, lines, 0, []) {
            Ok(result) => Ok(result)
            Err(reason) => Err(ResumeFailure.RejectedReplay(reason))
        }
    }

    render : Pong.State -> Str
    render = |state| board(state)

    render_after : Pong.Receipt -> Str
    render_after = |entry| {
        text = board(entry.state)
        annotation = match entry.event {
            Pong.Event.Traveled => ""
            Pong.Event.PaddleHit(Pong.Side.Left) => "\nLeft paddle hit."
            Pong.Event.PaddleHit(Pong.Side.Right) => "\nRight paddle hit."
            Pong.Event.Point(Pong.Side.Left) => "\nLeft scores."
            Pong.Event.Point(Pong.Side.Right) => "\nRight scores."
        }
        Str.concat(text, annotation)
    }
}

move : Str, Pong.Side -> Try(Pong.Move, PongText.Failure)
move = |token, side| match token {
    "up" => Ok(Pong.Move.Up)
    "hold" => Ok(Pong.Move.Hold)
    "down" => Ok(Pong.Move.Down)
    _ => Err(PongText.Failure.BadPaddle(side))
}

replay_at : Pong.State, List(Str), U64, List(Pong.Receipt) -> Try(Pong.Replay, PongText.ReplayFailure)
replay_at = |state, lines, cursor, receipts| match List.get(lines, cursor) {
    Err(_) => Ok({ state, accepted: receipts })
    Ok(line) => match PongText.step(state, line) {
        Err(reason) => Err(PongText.ReplayFailure.Rejected({ ordinal: state.sequence + 1, reason }))
        Ok(entry) => replay_at(entry.state, lines, cursor + 1, List.append(receipts, entry))
    }
}

columns : List(I64)
columns = [0, 1, 2, 3, 4, 5, 6, 7, 8]

rows : List(I64)
rows = [0, 1, 2, 3, 4, 5, 6]

within_paddle : I64, I64 -> Bool
within_paddle = |center, y| y >= center - 1 and y <= center + 1

glyph : Pong.State, I64, I64 -> Str
glyph = |state, x, y| {
    if x == state.ball.x and y == state.ball.y { "*" }
    else if x == 0 and within_paddle(state.left_center, y) { "|" }
    else if x == 8 and within_paddle(state.right_center, y) { "|" }
    else { "." }
}

board : Pong.State -> Str
board = |state| {
    grid = List.map(rows, |y| Str.join_with(List.map(columns, |x| glyph(state, x, y)), ""))
    ending = match state.result {
        Pong.Result.Playing => "Playing."
        Pong.Result.Won(Pong.Side.Left) => "Left wins."
        Pong.Result.Won(Pong.Side.Right) => "Right wins."
    }
    score = Str.join_with(["Left ", state.left_score.to_str(), " | Right ", state.right_score.to_str()], "")
    ticks = Str.concat("Ticks: ", state.sequence.to_str())
    Str.join_with(List.concat(["Pong 9x7"], List.concat(grid, [score, ticks, ending])), "\n")
}

expect PongText.render(Pong.initial) ==
    "Pong 9x7\n.........\n.........\n|.......|\n|...*...|\n|.......|\n.........\n.........\nLeft 0 | Right 0\nTicks: 0\nPlaying."

expect match PongText.parse("hold  up") {
    Err(PongText.Failure.BadShape) => Bool.True
    _ => Bool.False
}

expect match PongText.parse(" hold") {
    Err(PongText.Failure.BadShape) => Bool.True
    _ => Bool.False
}

expect match PongText.parse("left up") {
    Err(PongText.Failure.BadPaddle(Pong.Side.Left)) => Bool.True
    _ => Bool.False
}

expect match PongText.replay(["hold hold", "up XX"]) {
    Err(PongText.ReplayFailure.Rejected(problem)) => match problem.reason {
        PongText.Failure.BadPaddle(Pong.Side.Right) => problem.ordinal == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match PongText.replay(List.repeat("hold hold", 4)) {
    Err(_) => Bool.False
    Ok(result) => match List.last(result.accepted) {
        Err(_) => Bool.False
        Ok(entry) => {
            shown = PongText.render_after(entry)
            Str.contains(shown, "\n|.......*\n") and Str.ends_with(shown, "Playing.\nRight paddle hit.") and entry.state.ball.vx == (0 - 1)
        }
    }
}

expect match PongText.replay(List.repeat("down up", 20)) {
    Err(_) => Bool.False
    Ok(result) => match List.last(result.accepted) {
        Err(_) => Bool.False
        Ok(entry) =>
            Str.ends_with(PongText.render_after(entry), "Left 5 | Right 0\nTicks: 20\nLeft wins.\nLeft scores.") and
            List.len(result.accepted) == 20
    }
}

expect match PongText.replay(List.repeat("down up", 21)) {
    Err(PongText.ReplayFailure.Rejected(problem)) => match problem.reason {
        PongText.Failure.Refused(Pong.Failure.Finished) => problem.ordinal == 21
        _ => Bool.False
    }
    _ => Bool.False
}

expect match PongText.replay(List.repeat("hold hold", 513)) {
    Err(PongText.ReplayFailure.TooManyTicks) => Bool.True
    _ => Bool.False
}
