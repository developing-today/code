import Reversi

## Pure commands and fixed-width ASCII display for local human and computer play.
## A1 is the top left. "*" marks a legal move only for the side to move.
ReversiText := {}.{
    Failure := [InvalidCoordinate, Refused(Reversi.Failure), Finished].{}

    parse : Str -> Try(Reversi.Position, Failure)
    parse = |command| {
        if Str.count_utf8_bytes(command) != 2 {
            Err(Failure.InvalidCoordinate)
        } else {
            bytes = Str.to_utf8(command)
            col = List.first(bytes) ?? 0
            row = List.get(bytes, 1) ?? 0
            lower = if col >= 65 and col <= 72 { col + 32 } else { col }
            if lower >= 97 and lower <= 104 and row >= 49 and row <= 56 {
                Ok({ x: (lower - 97).to_i64(), y: (row - 49).to_i64() })
            } else {
                Err(Failure.InvalidCoordinate)
            }
        }
    }

    apply : Reversi.State, Str -> Try(Reversi.Accepted, Failure)
    apply = |state, command| match state.status {
        Reversi.Status.ToMove(player) => match parse(command) {
            Err(problem) => Err(problem)
            Ok(position) => match Reversi.play(state, { player, position }) {
                Err(problem) => Err(Failure.Refused(problem))
                Ok(entry) => Ok(entry)
            }
        }
        _ => Err(Failure.Finished)
    }

    ComputerTurn := { command : Str, transition : Reversi.Accepted }.{}

    ## Make one computer turn for the active side. The coordinate can be
    ## recorded and replayed through apply, without the policy or any I/O.
    computer : Reversi.State, Reversi.Policy -> Try(ComputerTurn, Failure)
    computer = |state, policy| match Reversi.suggest(state, policy) {
        Err(Reversi.Failure.Finished) => Err(Failure.Finished)
        Err(reason) => Err(Failure.Refused(reason))
        Ok(move) => {
            column = List.get(["a", "b", "c", "d", "e", "f", "g", "h"], move.position.x.to_u64_wrap()) ?? ""
            command = Str.concat(column, (move.position.y + 1).to_str())
            match apply(state, command) {
                Err(reason) => Err(reason)
                Ok(transition) => Ok({ command, transition })
            }
        }
    }

    render : Reversi.State -> Str
    render = |state| render_state(state)

    ## An accepted transition carries pass information that State alone
    ## does not retain. Only a genuine pass emits the note.
    render_after : Reversi.Accepted -> Str
    render_after = |entry| {
        board = render_state(entry.state)
        if entry.opponent_passed {
            match entry.state.status {
                Reversi.Status.ToMove(Reversi.Player.Black) => Str.concat(board, "\nWhite passes.")
                Reversi.Status.ToMove(Reversi.Player.White) => Str.concat(board, "\nBlack passes.")
                _ => board
            }
        } else {
            board
        }
    }
}

coordinates : List(I64)
coordinates = [0, 1, 2, 3, 4, 5, 6, 7]

render_state : Reversi.State -> Str
render_state = |state| {
    legal = match state.status {
        Reversi.Status.ToMove(player) => Reversi.legal(state, player)
        _ => []
    }
    rows = List.map(coordinates, |row|
        Str.concat(Str.concat((row + 1).to_str(), " "), Str.join_with(
            List.map(coordinates, |column| glyph(state, { x: column, y: row }, legal)), " ",
        )))
    score = Reversi.score(state)
    scoreboard = Str.join_with(["Black ", score.black.to_str(), " | White ", score.white.to_str()], "")
    Str.join_with(List.concat(["  a b c d e f g h"], List.concat(rows, [scoreboard, status_text(state.status)])), "\n")
}

glyph : Reversi.State, Reversi.Position, List(Reversi.Position) -> Str
glyph = |state, position, legal| match Reversi.tile(state, position) {
    Ok(Reversi.Tile.BlackDisc) => "B"
    Ok(Reversi.Tile.WhiteDisc) => "W"
    Ok(Reversi.Tile.Empty) =>
        if List.any(legal, |move| move.x == position.x and move.y == position.y) { "*" } else { "." }
    Err(_) => "."
}

status_text : Reversi.Status -> Str
status_text = |status| match status {
    Reversi.Status.ToMove(Reversi.Player.Black) => "Black to move."
    Reversi.Status.ToMove(Reversi.Player.White) => "White to move."
    Reversi.Status.Won(Reversi.Player.Black) => "Black wins."
    Reversi.Status.Won(Reversi.Player.White) => "White wins."
    Reversi.Status.Draw => "Draw."
}

expect match ReversiText.parse("H8") {
    Err(_) => Bool.False
    Ok(position) => position.x == 7 and position.y == 7
}

expect match ReversiText.parse("a1 ") {
    Err(ReversiText.Failure.InvalidCoordinate) => Bool.True
    _ => Bool.False
}

expect match ReversiText.parse("é") {
    Err(ReversiText.Failure.InvalidCoordinate) => Bool.True
    _ => Bool.False
}

expect ReversiText.render(Reversi.start) ==
    "  a b c d e f g h\n1 . . . . . . . .\n2 . . . . . . . .\n3 . . . * . . . .\n4 . . * W B . . .\n5 . . . B W * . .\n6 . . . . * . . .\n7 . . . . . . . .\n8 . . . . . . . .\nBlack 2 | White 2\nBlack to move."

expect match ReversiText.apply(Reversi.start, "D3") {
    Err(_) => Bool.False
    Ok(entry) => {
        shown = ReversiText.render_after(entry)
        Str.contains(shown, "3 . . * B * . . .\n4 . . . B B . . .\n5 . . * B W . . .") and
        List.len(Str.split_on(shown, "*")) == 4 and
        Str.ends_with(shown, "Black 4 | White 1\nWhite to move.")
    }
}

expect match ReversiText.apply(Reversi.start, "d4") {
    Err(ReversiText.Failure.Refused(Reversi.Failure.Occupied)) => Bool.True
    _ => Bool.False
}

expect match ReversiText.apply(Reversi.start, "a1") {
    Err(ReversiText.Failure.Refused(Reversi.Failure.NoCapture)) => Bool.True
    _ => Bool.False
}

expect match ReversiText.apply(Reversi.start, "i3") {
    Err(ReversiText.Failure.InvalidCoordinate) => Bool.True
    _ => Bool.False
}

pass_fixture : Reversi.State
pass_fixture = {
    board: [
        0,2,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,
        1,1,1,1,1,1,1,1,
        0,2,1,1,1,1,1,1,
    ],
    status: Reversi.Status.ToMove(Reversi.Player.Black), ply: 58,
}

expect match ReversiText.apply(pass_fixture, "a1") {
    Err(_) => Bool.False
    Ok(passed) => match ReversiText.apply(passed.state, "a8") {
        Err(_) => Bool.False
        Ok(finished) => match ReversiText.apply(finished.state, "a1") {
            Err(ReversiText.Failure.Finished) => {
                after_pass = ReversiText.render_after(passed)
                terminal = ReversiText.render_after(finished)
                passed.opponent_passed and
                Str.contains(after_pass, "8 * W B B B B B B") and Str.ends_with(after_pass, "Black to move.\nWhite passes.") and
                Str.ends_with(terminal, "Black 64 | White 0\nBlack wins.") and !Str.contains(terminal, "*")
            }
            _ => Bool.False
        }
    }
}

expect Str.ends_with(ReversiText.render({
    board: List.concat(List.repeat(1, 32), List.repeat(2, 32)), status: Reversi.Status.Draw, ply: 60,
}), "Black 32 | White 32\nDraw.")

expect match ReversiText.computer(Reversi.start, Reversi.Policy.Greedy) {
    Err(_) => Bool.False
    Ok(turn) => match ReversiText.apply(Reversi.start, turn.command) {
        Err(_) => Bool.False
        Ok(replayed) => turn.command == "d3" and replayed.state.board == turn.transition.state.board
            and replayed.state.ply == 1 and turn.transition.flipped == 1
            and Str.ends_with(ReversiText.render_after(turn.transition), "White to move.")
    }
}

expect match ReversiText.computer(pass_fixture, Reversi.Policy.CornerAware) {
    Err(_) => Bool.False
    Ok(turn) => match ReversiText.computer(turn.transition.state, Reversi.Policy.CornerAware) {
        Err(_) => Bool.False
        Ok(last) => turn.command == "a1" and turn.transition.opponent_passed
            and Str.ends_with(ReversiText.render_after(turn.transition), "White passes.")
            and last.command == "a8"
            and Str.ends_with(ReversiText.render_after(last.transition), "Black wins.")
    }
}

expect match ReversiText.computer({
    board: List.repeat(1, 64), status: Reversi.Status.Won(Reversi.Player.Black), ply: 60,
}, Reversi.Policy.Greedy) {
    Err(ReversiText.Failure.Finished) => Bool.True
    _ => Bool.False
}
