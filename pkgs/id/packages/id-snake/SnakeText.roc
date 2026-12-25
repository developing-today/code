import Snake

## Deterministic text commands for states returned by Snake.start or step.
## Each exact lowercase ASCII command means one tick: north/east/south/west/keep.
## The core governs reversals, timing and terminal behavior.
SnakeText := {}.{
    InputFailure := [UnknownCommand].{}
    Failure := [Input(InputFailure), Rejected(Snake.Failure)].{}
    ReplayFailure := [InvalidStart(Snake.Failure), TooManyCommands, RejectedInput({ ordinal : U64, reason : Failure })].{}

    parse : Str -> Try(Snake.Turn, InputFailure)
    parse = |command| match command {
        "north" => Ok(Snake.Turn.Steer(Snake.Direction.North))
        "east" => Ok(Snake.Turn.Steer(Snake.Direction.East))
        "south" => Ok(Snake.Turn.Steer(Snake.Direction.South))
        "west" => Ok(Snake.Turn.Steer(Snake.Direction.West))
        "keep" => Ok(Snake.Turn.Keep)
        _ => Err(InputFailure.UnknownCommand)
    }

    step : Snake.State, Str -> Try(Snake.Tick, Failure)
    step = |state, command| match parse(command) {
        Err(problem) => Err(Failure.Input(problem))
        Ok(turn) => match Snake.step(state, turn) {
            Err(problem) => Err(Failure.Rejected(problem))
            Ok(tick) => Ok(tick)
        }
    }

    ## A batch has at most 256 commands. First bad command has a 1-based
    ## ordinal. The tick that reaches a terminal state succeeds; the next
    ## valid command is refused. Malformed text is rejected before a step.
    replay : I64, I64, U64, List(Str) -> Try(Snake.State, ReplayFailure)
    replay = |width, height, seed, commands| {
        if List.len(commands) > 256 { Err(ReplayFailure.TooManyCommands) }
        else match Snake.start(width, height, seed) {
            Err(problem) => Err(ReplayFailure.InvalidStart(problem))
            Ok(state) => replay_at(state, commands, 0)
        }
    }

    ## Continue using a trusted state from start, step or replay.
    ## The 256-command cap and any rejection ordinal apply to this suffix.
    ## This does not decode or validate a serialized checkpoint.
    resume : Snake.State, List(Str) -> Try(Snake.State, ReplayFailure)
    resume = |state, commands| {
        if List.len(commands) > 256 { Err(ReplayFailure.TooManyCommands) }
        else { replay_at(state, commands, 0) }
    }

    ## ASCII board for valid game states. H=head, o=body, *=food, .=empty.
    render : Snake.State -> Str
    render = |state| {
        size = Str.join_with(["Snake ", state.width.to_str(), "x", state.height.to_str()], "")
        summary = Str.join_with([
            "Ticks: ", state.ticks.to_str(), " | Length: ", List.len(state.body).to_str(),
            " | Growth: ", (extra_segments(List.len(state.body), 3)).to_str(),
            " | Facing: ", direction_name(state.facing), " | ", status_name(state.status),
        ], "")
        Str.join_with(List.append(rows(state, 0, [size]), summary), "\n")
    }
}

extra_segments : U64, U64 -> U64
extra_segments = |length, initial_length| length - initial_length

replay_at : Snake.State, List(Str), U64 -> Try(Snake.State, SnakeText.ReplayFailure)
replay_at = |state, commands, cursor| match List.get(commands, cursor) {
    Err(_) => Ok(state)
    Ok(command) => match SnakeText.step(state, command) {
        Err(problem) => Err(SnakeText.ReplayFailure.RejectedInput({ ordinal: cursor + 1, reason: problem }))
        Ok(tick) => replay_at(tick.state, commands, cursor + 1)
    }
}

direction_name : Snake.Direction -> Str
direction_name = |heading| match heading {
    Snake.Direction.North => "north"
    Snake.Direction.East => "east"
    Snake.Direction.South => "south"
    Snake.Direction.West => "west"
}

status_name : Snake.Status -> Str
status_name = |status| match status {
    Snake.Status.Running => "Running"
    Snake.Status.Wall => "Wall collision"
    Snake.Status.SelfCollision => "Self collision"
    Snake.Status.Won => "Won"
}

rows : Snake.State, I64, List(Str) -> List(Str)
rows = |state, y, acc| {
    if y >= state.height { acc }
    else { rows(state, y + 1, List.append(acc, Str.join_with(cells(state, y, 0, []), ""))) }
}

cells : Snake.State, I64, I64, List(Str) -> List(Str)
cells = |state, y, x, acc| {
    if x >= state.width { acc }
    else { cells(state, y, x + 1, List.append(acc, cell(state, x, y))) }
}

cell : Snake.State, I64, I64 -> Str
cell = |state, x, y| {
    is_head = match List.first(state.body) {
        Ok(head) => head.x == x and head.y == y
        Err(_) => Bool.False
    }
    if is_head { "H" }
    else if List.any(state.body, |part| part.x == x and part.y == y) { "o" }
    else match state.food {
        Snake.Food.At(point) => if point.x == x and point.y == y { "*" } else { "." }
        Snake.Food.None => "."
    }
}

view_is : List(Str), Str -> Bool
view_is = |commands, expected| match SnakeText.replay(4, 4, 1, commands) {
    Ok(state) => SnakeText.render(state) == expected
    Err(_) => Bool.False
}

expect view_is([], "Snake 4x4\n....\nooH*\n....\n....\nTicks: 0 | Length: 3 | Growth: 0 | Facing: east | Running")
expect view_is(["keep"], "Snake 4x4\n.*..\noooH\n....\n....\nTicks: 1 | Length: 4 | Growth: 1 | Facing: east | Running")
expect view_is(["keep", "east"], "Snake 4x4\n.*..\noooH\n....\n....\nTicks: 2 | Length: 4 | Growth: 1 | Facing: east | Wall collision")
expect view_is(["east", "south", "west"], "Snake 4x4\n.*..\n..oo\n..Ho\n....\nTicks: 3 | Length: 4 | Growth: 1 | Facing: west | Running")

expect match SnakeText.replay(4, 4, 1, ["keep", "North", "keep"]) {
    Err(SnakeText.ReplayFailure.RejectedInput({ ordinal, reason: SnakeText.Failure.Input(SnakeText.InputFailure.UnknownCommand) })) => ordinal == 2
    _ => Bool.False
}
expect match SnakeText.replay(4, 4, 1, ["keep", "keep", "north"]) {
    Err(SnakeText.ReplayFailure.RejectedInput({ ordinal, reason: SnakeText.Failure.Rejected(Snake.Failure.Finished) })) => ordinal == 3
    _ => Bool.False
}
expect match SnakeText.replay(4, 4, 0, []) {
    Err(SnakeText.ReplayFailure.InvalidStart(Snake.Failure.InvalidSeed)) => Bool.True
    _ => Bool.False
}

commands_to : U64, List(Str) -> List(Str)
commands_to = |count, acc| {
    if count == 0 { acc }
    else { commands_to(count - 1, List.append(acc, "keep")) }
}

expect match SnakeText.replay(4, 4, 1, commands_to(257, [])) {
    Err(SnakeText.ReplayFailure.TooManyCommands) => Bool.True
    _ => Bool.False
}

expect match Snake.start(4, 4, 1) {
    Err(_) => Bool.False
    Ok(initial) => match SnakeText.step(initial, "east") {
        Err(_) => Bool.False
        Ok(growth) => match SnakeText.step(growth.state, "south") {
            Err(_) => Bool.False
            Ok(turn) => match SnakeText.replay(4, 4, 1, ["east", "south"]) {
                Err(_) => Bool.False
                Ok(replayed) => growth.ate and !turn.ate and SnakeText.render(turn.state) == SnakeText.render(replayed)
            }
        }
    }
}
