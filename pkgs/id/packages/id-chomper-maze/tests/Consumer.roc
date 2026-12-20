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
