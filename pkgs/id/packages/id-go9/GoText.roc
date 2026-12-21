import Go9

## Pure Go text interface. Conventional Go coordinates skip I; rank 1
## is the bottom row and rank 9 the top. x/y in Go9 is top-left based.
GoText := {}.{
    Failure := [
        BadCoordinate, Finished, TurnRefused(Go9.Failure),
        TooManyDeadAnchors, BadDeadAnchor(U64), ScoreRefused(Go9.ScoreFailure),
    ].{}

    coordinate : Str -> Try(Go9.Position, Failure)
    coordinate = |command| {
        if Str.count_utf8_bytes(command) != 2 { Err(Failure.BadCoordinate) }
        else {
            bytes = Str.to_utf8(command)
            raw_column = List.first(bytes) ?? 0
            rank = List.get(bytes, 1) ?? 0
            lower = if raw_column >= 65 and raw_column <= 90 { raw_column + 32 } else { raw_column }
            if rank < 49 or rank > 57 { Err(Failure.BadCoordinate) }
            else {
                y = (57 - rank).to_u64()
                if lower == 106 { Ok({ x: 8, y }) }
                else if lower >= 97 and lower <= 104 { Ok({ x: (lower - 97).to_u64(), y }) }
                else { Err(Failure.BadCoordinate) }
            }
        }
    }

    ## Format a board cell in canonical uppercase Go notation. The skipped
    ## I column and the inverted ranks are the same as coordinate().
    format_coordinate : Go9.Position -> Try(Str, Failure)
    format_coordinate = |position| {
        if position.x >= 9 or position.y >= 9 {
            Err(Failure.BadCoordinate)
        } else {
            column = List.get(["A", "B", "C", "D", "E", "F", "G", "H", "J"], position.x) ?? ""
            Ok(Str.concat(column, rank_label(position.y)))
        }
    }

    ## Exact ASCII "pass"/"PASS" or a board coordinate, no trimming.
    play : Go9.State, Str -> Try(Go9.Accepted, Failure)
    play = |state, command| match state.status {
        Go9.Status.ScoringReady => Err(Failure.Finished)
        Go9.Status.ToMove(player) => {
            if command == "pass" or command == "PASS" { apply(state, Go9.Action.Pass(player)) }
            else { match coordinate(command) {
                Err(reason) => Err(reason)
                Ok(at) => apply(state, Go9.Action.Place({ player, at }))
            } }
        }
    }

    ComputerTurn := { command : Str, accepted : Go9.Accepted }.{}

    ## Execute one simple computer turn and return its ordinary record
    ## token. The text parser still accepts only coordinates and passes,
    ## so replay plays the recorded move rather than rerunning a policy.
    computer_turn : Go9.State -> Try(ComputerTurn, Failure)
    computer_turn = |state| play_suggestion(state, Go9.suggest_action(state))

    ## Try the optional policy that avoids immediately vulnerable groups.
    ## Both policies use exactly the same coordinate and pass record syntax.
    computer_turn_safer : Go9.State -> Try(ComputerTurn, Failure)
    computer_turn_safer = |state| play_suggestion(state, Go9.suggest_safer_action(state))

    play_suggestion : Go9.State, Try(Go9.Action, Go9.Failure) -> Try(ComputerTurn, Failure)
    play_suggestion = |state, suggestion| match suggestion {
        Err(Go9.Failure.Finished) => Err(Failure.Finished)
        Err(reason) => Err(Failure.TurnRefused(reason))
        Ok(action) => {
            token = match action {
                Go9.Action.Pass(_) => Ok("pass")
                Go9.Action.Place(move) => format_coordinate(move.at)
            }
            match token {
                Err(reason) => Err(reason)
                Ok(command) => match apply(state, action) {
                    Err(reason) => Err(reason)
                    Ok(accepted) => Ok({ command: command, accepted: accepted })
                }
            }
        }
    }

    render : Go9.State -> Str
    render = |state| view(state)

    ## Coordinates are caller-agreed dead-group anchors, one per group.
    ## White's komi is explicit, in half-points; no textual rounding.
    score : Go9.State, List(Str), U64 -> Try(Str, Failure)
    score = |state, agreed_dead, komi_half| match state.status {
        Go9.Status.ToMove(_) => Err(Failure.ScoreRefused(Go9.ScoreFailure.NotReady))
        Go9.Status.ScoringReady => {
            if List.len(agreed_dead) > 81 { Err(Failure.TooManyDeadAnchors) }
            else { match parse_anchors(agreed_dead, 0, []) {
                Err(problem) => Err(problem)
                Ok(anchors) => match Go9.score(state, anchors, komi_half) {
                    Err(reason) => Err(Failure.ScoreRefused(reason))
                    Ok(counted) => Ok(score_text(counted))
                }
            } }
        }
    }
}

apply : Go9.State, Go9.Action -> Try(Go9.Accepted, GoText.Failure)
apply = |state, action| match Go9.apply(state, action) {
    Err(reason) => Err(GoText.Failure.TurnRefused(reason))
    Ok(entry) => Ok(entry)
}

parse_anchors : List(Str), U64, List(Go9.Position) -> Try(List(Go9.Position), GoText.Failure)
parse_anchors = |anchors, cursor, out| match List.get(anchors, cursor) {
    Err(_) => Ok(out)
    Ok(raw) => match GoText.coordinate(raw) {
        Err(_) => Err(GoText.Failure.BadDeadAnchor(cursor + 1))
        Ok(point) => parse_anchors(anchors, cursor + 1, List.append(out, point))
    }
}

axis : List(U64)
axis = [0, 1, 2, 3, 4, 5, 6, 7, 8]

glyph : Go9.State, U64, U64 -> Str
glyph = |state, column, row| match Go9.tile(state, { x: column, y: row }) {
    Ok(Go9.Tile.BlackStone) => "X"
    Ok(Go9.Tile.WhiteStone) => "O"
    _ => "."
}

rank_label : U64 -> Str
rank_label = |row| List.get(["9", "8", "7", "6", "5", "4", "3", "2", "1"], row) ?? ""

view : Go9.State -> Str
view = |state| {
    rows = List.map(axis, |row|
        Str.concat(Str.concat(rank_label(row), " "), Str.join_with(List.map(axis, |column| glyph(state, column, row)), " "))
    )
    status = match state.status {
        Go9.Status.ToMove(Go9.Player.Black) => "Black to move."
        Go9.Status.ToMove(Go9.Player.White) => "White to move."
        Go9.Status.ScoringReady => "Both passed. Ready to score."
    }
    passes = Str.concat("Consecutive passes: ", state.consecutive_passes.to_str())
    Str.join_with(List.concat(["  A B C D E F G H J"], List.concat(rows, [passes, status])), "\n")
}

half_text : U64 -> Str
half_text = |half| {
    whole = (half / 2).to_str()
    if half % 2 == 1 { Str.concat(whole, ".5") } else { whole }
}

score_text : Go9.Score -> Str
score_text = |result| {
    first = Str.join_with([
        "Black: ", half_text(result.black_half), " | White: ", half_text(result.white_half),
        " (komi ", half_text(result.white_komi_half), ")",
    ], "")
    area = Str.join_with([
        "Stones B", result.black_stones.to_str(), "/W", result.white_stones.to_str(),
        " | Territory B", result.black_territory.to_str(), "/W", result.white_territory.to_str(),
        " | Neutral ", result.neutral.to_str(),
    ], "")
    winner = match result.winner {
        Go9.ScoreResult.Won(Go9.Player.Black) => "Black wins."
        Go9.ScoreResult.Won(Go9.Player.White) => "White wins."
        Go9.ScoreResult.Draw => "Draw."
    }
    Str.join_with([first, area, winner], "\n")
}

text_replay : List(Str), U64, Go9.State -> Try(Go9.State, GoText.Failure)
text_replay = |moves, cursor, state| match List.get(moves, cursor) {
    Err(_) => Ok(state)
    Ok(command) => match GoText.play(state, command) {
        Err(reason) => Err(reason)
        Ok(entry) => text_replay(moves, cursor + 1, entry.state)
    }
}

expect match (GoText.coordinate("a1"), GoText.coordinate("J9")) {
    (Ok(bottom_left), Ok(top_right)) => bottom_left.x == 0 and bottom_left.y == 8 and top_right.x == 8 and top_right.y == 0
    _ => Bool.False
}
expect match GoText.coordinate("I1") {
    Err(GoText.Failure.BadCoordinate) => Bool.True
    _ => Bool.False
}
expect match GoText.coordinate("A0") {
    Err(GoText.Failure.BadCoordinate) => Bool.True
    _ => Bool.False
}
expect match GoText.coordinate("A1 ") {
    Err(GoText.Failure.BadCoordinate) => Bool.True
    _ => Bool.False
}

expect match text_replay(["A9", "j1"], 0, Go9.start) {
    Err(_) => Bool.False
    Ok(state) => {
        shown = GoText.render(state)
        Str.starts_with(shown, "  A B C D E F G H J\n9 X . . . . . . . .\n") and
        Str.contains(shown, "\n1 . . . . . . . . O\n") and Str.ends_with(shown, "Consecutive passes: 0\nBlack to move.")
    }
}

expect match text_replay(["A8", "A9", "B9"], 0, Go9.start) {
    Err(_) => Bool.False
    Ok(state) => match Go9.tile(state, { x: 0, y: 0 }) {
        Ok(Go9.Tile.Empty) => Str.contains(GoText.render(state), "\n9 . X . . . . . . .\n")
        _ => Bool.False
    }
}

expect match text_replay(["A9", "A9"], 0, Go9.start) {
    Err(GoText.Failure.TurnRefused(Go9.Failure.Occupied)) => Bool.True
    _ => Bool.False
}

completed_moves : List(Str)
completed_moves = ["A9", "J1", "PASS", "pass"]

expect match text_replay(completed_moves, 0, Go9.start) {
    Err(_) => Bool.False
    Ok(state) => match GoText.play(state, "a1") {
        Err(GoText.Failure.Finished) => Str.ends_with(GoText.render(state), "Consecutive passes: 2\nBoth passed. Ready to score.")
        _ => Bool.False
    }
}

expect match GoText.score(Go9.start, [], 15) {
    Err(GoText.Failure.ScoreRefused(Go9.ScoreFailure.NotReady)) => Bool.True
    _ => Bool.False
}

expect match text_replay(completed_moves, 0, Go9.start) {
    Err(_) => Bool.False
    Ok(state) => match GoText.score(state, [], 15) {
        Err(_) => Bool.False
        Ok(result) => result == "Black: 1 | White: 8.5 (komi 7.5)\nStones B1/W1 | Territory B0/W0 | Neutral 79\nWhite wins."
    }
}

expect match text_replay(completed_moves, 0, Go9.start) {
    Err(_) => Bool.False
    Ok(state) => match GoText.score(state, ["A9", "I8"], 0) {
        Err(GoText.Failure.BadDeadAnchor(ordinal)) => ordinal == 2
        _ => Bool.False
    }
}

expect match text_replay(completed_moves, 0, Go9.start) {
    Err(_) => Bool.False
    Ok(state) => match GoText.score(state, ["J1"], 0) {
        Err(_) => Bool.False
        Ok(result) => result == "Black: 81 | White: 0 (komi 0)\nStones B1/W0 | Territory B80/W0 | Neutral 0\nBlack wins."
    }
}


expect match GoText.computer_turn(Go9.start) {
    Err(_) => Bool.False
    Ok(machine_opening) => match GoText.computer_turn(machine_opening.accepted.state) {
        Err(_) => Bool.False
        Ok(machine_reply) => match text_replay([machine_opening.command, machine_reply.command], 0, Go9.start) {
            Err(_) => Bool.False
            Ok(replayed_machine) => machine_opening.command == "E5" and machine_reply.command == "E6" and
                machine_reply.accepted.state.board == replayed_machine.board and replayed_machine.ply == 2 and
                machine_opening.accepted.captured == 0 and machine_reply.accepted.captured == 0
        }
    }
}

expect {
    saturated_text_board = { ..Go9.start, board: List.repeat(1, 81) }
    match GoText.computer_turn(saturated_text_board) {
        Err(_) => Bool.False
        Ok(machine_pass) => machine_pass.command == "pass" and machine_pass.accepted.state.consecutive_passes == 1
    }
}

expect match text_replay(completed_moves, 0, Go9.start) {
    Err(_) => Bool.False
    Ok(machine_finished) => match GoText.computer_turn(machine_finished) {
        Err(GoText.Failure.Finished) => Bool.True
        _ => Bool.False
    }
}

expect match GoText.play(Go9.start, "computer") {
    Err(GoText.Failure.BadCoordinate) => Bool.True
    _ => Bool.False
}

expect {
    above = List.set(Go9.start.board, 31, 2) ?? crash "valid fixture point"
    left = List.set(above, 39, 2) ?? crash "valid fixture point"
    three_white = List.set(left, 41, 2) ?? crash "valid fixture point"
    state = { ..Go9.start, board: three_white }
    match (GoText.computer_turn(state), GoText.computer_turn_safer(state)) {
        (Ok(greedy), Ok(safer)) => match GoText.play(state, safer.command) {
            Ok(replayed) => greedy.command == "E5" and safer.command == "E4"
                and safer.accepted.state.board == replayed.state.board
                and safer.accepted.state.ply == replayed.state.ply
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    full = { ..Go9.start, board: List.repeat(1, 81) }
    match GoText.computer_turn_safer(full) {
        Err(_) => Bool.False
        Ok(passed) => match GoText.computer_turn_safer(passed.accepted.state) {
            Err(_) => Bool.False
            Ok(last) => match GoText.computer_turn_safer(last.accepted.state) {
                Err(GoText.Failure.Finished) => passed.command == "pass" and last.command == "pass"
                _ => Bool.False
            }
        }
    }
}
