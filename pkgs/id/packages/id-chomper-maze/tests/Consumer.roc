import chomper.Maze

Consumer := {}.{}

normal : Str
normal = Str.join_with(["#######", "#P...G#", "#.###.#", "#o....#", "#.###.#", "#.....#", "#######"], "")

one : Str
one = Str.join_with(["#######", "#P.  G#", "# ### #", "#     #", "# ### #", "#     #", "#######"], "")

turns : Str, List(Maze.Direction) -> Try(Maze.State, Maze.Failure)
turns = |raw, moves| List.fold(moves, Maze.from_map(raw), |acc, direction| match acc {
    Err(reason) => Err(reason)
    Ok(state) => Maze.play(state, direction)
})

expect match Maze.from_map(normal) {
    Ok(state) => state.player == 8 and state.ghost == 12 and state.spawn == 12 and Maze.remaining(state) == 17
    _ => Bool.False
}

expect match (Maze.from_map("####"), Maze.from_map(Str.join_with([".######", "#P...G#", "#.###.#", "#o....#", "#.###.#", "#.....#", "#######"], "")),
    Maze.from_map(Str.join_with(["#######", "#P...P#", "#.###.#", "#o....#", "#.###.#", "#.....#", "#######"], ""))) {
    (Err(Maze.Failure.BadLayout), Err(Maze.Failure.BadLayout), Err(Maze.Failure.BadLayout)) => Bool.True
    _ => Bool.False
}

expect match turns(normal, [Maze.Direction.North]) {
    Err(Maze.Failure.Blocked) => Bool.True
    _ => Bool.False
}

expect match turns(normal, [Maze.Direction.East]) {
    Ok(state) => state.player == 9 and state.ghost == 11 and state.points == 10
    _ => Bool.False
}

expect match turns(normal, [Maze.Direction.East, Maze.Direction.East]) {
    Ok(state) => match (state.status, Maze.play(state, Maze.Direction.Wait)) {
        (Maze.Status.Lost, Err(Maze.Failure.Finished)) => state.player == 10 and state.ghost == 10 and state.points == 20
        _ => Bool.False
    }
    _ => Bool.False
}

expect match turns(normal, [Maze.Direction.South, Maze.Direction.South]) {
    Ok(state) => state.player == 22 and state.ghost == 12 and state.points == 60 and state.power == 3
    _ => Bool.False
}

expect match Maze.from_map(normal) {
    Err(_) => Bool.False
    Ok(start) => match Maze.play({ ..start, ghost: 9, power: 2 }, Maze.Direction.East) {
        Ok(state) => state.ghost == 12 and state.player == 9 and state.points == 210 and state.power == 1
        _ => Bool.False
    }
}

expect match turns(one, [Maze.Direction.East]) {
    Ok(state) => match state.status {
        Maze.Status.Won => Maze.remaining(state) == 0 and state.ghost == 12 and state.points == 10
        _ => Bool.False
    }
    _ => Bool.False
}

expect match turns(normal, [Maze.Direction.Wait, Maze.Direction.Wait]) {
    Ok(state) => state.player == 8 and state.ghost == 10 and state.points == 0
    _ => Bool.False
}

expect match Maze.from_map(normal) {
    Err(_) => Bool.False
    Ok(start) => match (Maze.play({ ..start, player: 50 }, Maze.Direction.Wait),
        Maze.play({ ..start, points: 18446744073709551615 }, Maze.Direction.East)) {
        (Err(Maze.Failure.BadState), Ok(state)) => state.points == 18446744073709551615
        _ => Bool.False
    }
}

tie : Str
tie = Str.join_with(["#######", "#.    #", "# P   #", "#  G  #", "#     #", "#     #", "#######"], "")

expect match Maze.from_map(tie) {
    Ok(start) => match (Maze.play(start, Maze.Direction.Wait), Maze.play({ ..start, power: 2 }, Maze.Direction.Wait)) {
        (Ok(chase), Ok(flee)) => chase.ghost == 17 and flee.ghost == 25 and flee.power == 1
        _ => Bool.False
    }
    _ => Bool.False
}

disconnected : Str
disconnected = Str.join_with(["#######", "#P.####", "#######", "####G #", "####  #", "#######", "#######"], "")

expect match turns(disconnected, [Maze.Direction.Wait, Maze.Direction.Wait]) {
    Ok(next) => next.player == 8 and next.ghost == 25 and next.points == 0 and Maze.remaining(next) == 1
    _ => Bool.False
}

expect match (Maze.from_map(normal), turns(one, [Maze.Direction.East]),
    turns(normal, [Maze.Direction.East, Maze.Direction.East])) {
    (Ok(origin), Ok(won_maze), Ok(lost_maze)) => match (
        Maze.legal_moves(origin), Maze.legal_moves(won_maze), Maze.legal_moves(lost_maze),
        Maze.legal_moves({ ..origin, player: 50 }), Maze.play(origin, Maze.Direction.North),
    ) {
        (Ok([Maze.Direction.East, Maze.Direction.South, Maze.Direction.Wait]), Ok([]), Ok([]),
            Err(Maze.Failure.BadState), Err(Maze.Failure.Blocked)) => origin.points == 0 and origin.ghost == 12
        _ => Bool.False
    }
    _ => Bool.False
}

input_code : Maze.Direction -> U8
input_code = |direction| match direction {
    Maze.Direction.North => 0
    Maze.Direction.East => 1
    Maze.Direction.South => 2
    Maze.Direction.West => 3
    Maze.Direction.Wait => 4
}

input_preview_agrees : Maze.State -> Bool
input_preview_agrees = |board| match Maze.legal_moves(board) {
    Err(_) => Bool.False
    Ok(available) => List.all([
        Maze.Direction.North, Maze.Direction.East, Maze.Direction.South, Maze.Direction.West, Maze.Direction.Wait,
    ], |direction| {
        shown = List.any(available, |option| input_code(option) == input_code(direction))
        match Maze.play(board, direction) {
            Ok(_) => shown
            Err(Maze.Failure.Blocked) | Err(Maze.Failure.Finished) => !shown
            _ => Bool.False
        }
    })
}

expect {
    states = [
        Maze.from_map(normal),
        turns(normal, [Maze.Direction.East]),
        turns(normal, [Maze.Direction.East, Maze.Direction.East]),
        turns(normal, [Maze.Direction.South, Maze.Direction.South]),
        Maze.from_map(one),
        turns(one, [Maze.Direction.East]),
    ]
    List.all(states, |state| match state {
        Err(_) => Bool.False
        Ok(board) => input_preview_agrees(board)
    })
}
