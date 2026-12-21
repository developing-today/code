import reversi.Reversi
import reversi.ReversiText

Consumer := {}.{}

opening : Reversi.Move
opening = { player: Reversi.Player.Black, position: { x: 3, y: 2 } }

expect match Reversi.replay([opening]) {
    Err(_) => Bool.False
    Ok(state) => match Reversi.tile(state, { x: 3, y: 3 }) {
        Ok(Reversi.Tile.BlackDisc) => {
            totals = Reversi.score(state)
            List.len(Reversi.legal(state, Reversi.Player.White)) == 3 and totals.black == 4 and totals.white == 1 and state.ply == 1
        }
        _ => Bool.False
    }
}

text_opening : Try(Reversi.Accepted, ReversiText.Failure)
text_opening = ReversiText.apply(Reversi.start, "d3")

expect match text_opening {
    Err(_) => Bool.False
    Ok(entry) => {
        shown = ReversiText.render_after(entry)
        Str.contains(shown, "3 . . * B * . . .") and Str.ends_with(shown, "Black 4 | White 1\nWhite to move.")
    }
}

RecordedMatch := { state : Reversi.State, moves : List(Str) }.{}
RunFailure := [TooManyMoves, Rejected(ReversiText.Failure)].{}

record : Reversi.State, U64, List(Str) -> Try(RecordedMatch, RunFailure)
record = |state, remaining, moves| match state.status {
    Reversi.Status.ToMove(player) => {
        if remaining == 0 { Err(RunFailure.TooManyMoves) }
        else {
            policy = match player {
                Reversi.Player.Black => Reversi.Policy.CornerAware
                Reversi.Player.White => Reversi.Policy.Greedy
            }
            match ReversiText.computer(state, policy) {
                Err(reason) => Err(RunFailure.Rejected(reason))
                Ok(turn) => record(turn.transition.state, remaining - 1, List.append(moves, turn.command))
            }
        }
    }
    _ => Ok({ state, moves })
}

replay_text : List(Str) -> Try(Reversi.State, ReversiText.Failure)
replay_text = |moves| List.fold(moves, Ok(Reversi.start), |progress, command| match progress {
    Err(reason) => Err(reason)
    Ok(state) => match ReversiText.apply(state, command) {
        Err(reason) => Err(reason)
        Ok(entry) => Ok(entry.state)
    }
})

expect match record(Reversi.start, 60, []) {
    Err(_) => Bool.False
    Ok(saved) => match replay_text(saved.moves) {
        Err(_) => Bool.False
        Ok(reopened) => {
            scores = Reversi.score(reopened)
            terminal = match reopened.status {
                Reversi.Status.ToMove(_) => Bool.False
                _ => Bool.True
            }
            terminal and reopened.ply > 1 and reopened.ply == List.len(saved.moves)
                and scores.black + scores.white == reopened.ply + 4
                and ReversiText.render(reopened) == ReversiText.render(saved.state)
                and !Str.contains(ReversiText.render(reopened), "*")
        }
    }
}

losing_endgame : Reversi.State
losing_endgame = {
    board: [
        2,2,2,0,0,1,2,0,
        1,2,2,2,2,2,2,1,
        1,1,1,1,1,2,2,1,
        2,1,2,1,2,1,2,1,
        2,1,1,2,2,2,2,2,
        2,1,1,1,1,1,1,2,
        2,1,1,1,1,1,1,1,
        2,1,1,1,1,1,1,0,
    ],
    ply: 56,
    status: Reversi.Status.ToMove(Reversi.Player.Black),
}

pass_endgame : Reversi.State
pass_endgame = {
    board: [
        1,1,1,1,1,1,1,0,
        1,1,1,2,2,2,2,2,
        1,1,1,2,2,1,2,0,
        2,1,2,2,1,2,2,2,
        2,1,1,2,1,2,2,2,
        2,2,1,2,1,2,2,2,
        2,2,1,1,2,2,2,2,
        0,1,1,2,2,2,2,0,
    ],
    ply: 56,
    status: Reversi.Status.ToMove(Reversi.Player.Black),
}

expect match Reversi.suggest_endgame(losing_endgame) {
    Ok(pick) => pick.move.position.x == 4 and pick.move.position.y == 0 and pick.margin == 0 - 6
    _ => Bool.False
}

expect match Reversi.suggest_endgame(pass_endgame) {
    Ok(pick) => match Reversi.play(pass_endgame, pick.move) {
        Ok(entry) => pick.move.position.x == 0 and pick.move.position.y == 7 and pick.margin == 34 and entry.opponent_passed
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Reversi.suggest_endgame(Reversi.start) {
    Err(TooManyEmpty) => Bool.True
    _ => Bool.False
}

expect match Reversi.suggest_endgame({ board: List.repeat(1, 64), ply: 60, status: Reversi.Status.Won(Reversi.Player.Black) }) {
    Err(Finished) => Bool.True
    _ => Bool.False
}
