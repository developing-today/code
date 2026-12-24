import game.Transcript
import game.Go9

Consumer := {}.{}

history : List(Go9.Action)
history = [
    Go9.Action.Place({ player: Go9.Player.Black, at: { x: 0, y: 1 } }),
    Go9.Action.Place({ player: Go9.Player.White, at: { x: 0, y: 0 } }),
    Go9.Action.Place({ player: Go9.Player.Black, at: { x: 1, y: 0 } }),
    Go9.Action.Pass(Go9.Player.White),
    Go9.Action.Pass(Go9.Player.Black),
]

expect match Go9.replay(history) {
    Err(_) => Bool.False
    Ok(state) => match (state.status, Go9.tile(state, { x: 0, y: 0 })) {
        (Go9.Status.ScoringReady, Ok(Go9.Tile.Empty)) => state.ply == 5
        _ => Bool.False
    }
}

area_history : List(Go9.Action)
area_history = [
    Go9.Action.Place({ player: Go9.Player.Black, at: { x: 0, y: 0 } }),
    Go9.Action.Place({ player: Go9.Player.White, at: { x: 8, y: 8 } }),
    Go9.Action.Pass(Go9.Player.Black),
    Go9.Action.Pass(Go9.Player.White),
]

expect match Go9.replay(area_history) {
    Err(_) => Bool.False
    Ok(state) => match Go9.score(state, [], 15) {
        Err(_) => Bool.False
        Ok(scoring) => match scoring.winner {
            Go9.ScoreResult.Won(Go9.Player.White) => scoring.black_stones == 1 and scoring.white_stones == 1 and
                scoring.neutral == 79 and scoring.black_half == 2 and scoring.white_half == 17
            _ => Bool.False
        }
    }
}

portable_go : Str -> Bool
portable_go = |wire| match Transcript.decode(wire) {
    Err(_) => Bool.False
    Ok(restored) => match (restored.state.status, Transcript.export(restored.trace)) {
        (Go9.Status.ScoringReady, Ok(encoded)) => encoded == wire and restored.state.ply == 4 and
            restored.trace.komi_half == 15 and restored.trace.dead == ["J1"] and
            restored.score == "Black: 81 | White: 7.5 (komi 7.5)\nStones B1/W0 | Territory B80/W0 | Neutral 0\nBlack wins."
        _ => Bool.False
    }
}
expect portable_go("go9-v1|15|A9,J1,pass,pass|J1")

computer_trace : Go9.State, U64, List(Go9.Action) -> Try(List(Go9.Action), [Unexpected])
computer_trace = |state, remaining, moves| {
    if remaining == 0 { Ok(moves) }
    else {
        match Go9.suggest_action(state) {
            Ok(Go9.Action.Place(move)) => {
                action = Go9.Action.Place(move)
                match Go9.apply(state, action) {
                    Ok(next) => computer_trace(next.state, remaining - 1, List.append(moves, action))
                    Err(_) => Err(Unexpected)
                }
            }
            _ => Err(Unexpected)
        }
    }
}

expect match computer_trace(Go9.start, 12, []) {
    Err(Unexpected) => Bool.False
    Ok(moves) => match Transcript.export_typed({ komi_half: 13, moves: moves, dead: [] }) {
        Err(Transcript.TypedFailure.Score(Go9.ScoreFailure.NotReady)) => Bool.True
        _ => Bool.False
    }
}

expect match computer_trace(Go9.start, 12, []) {
    Err(Unexpected) => Bool.False
    Ok(moves) => {
        completed = List.concat(moves, [Go9.Action.Pass(Go9.Player.Black), Go9.Action.Pass(Go9.Player.White)])
        match Transcript.export_typed({ komi_half: 13, moves: completed, dead: [] }) {
            Err(_) => Bool.False
            Ok(wire) => match (Transcript.decode_typed(wire), Transcript.inspect_ordered(wire, [0, 12, 13, 14])) {
                (Ok(decoded), Ok(positions)) => match (List.get(positions, 1), List.get(positions, 2), List.get(positions, 3)) {
                    (Ok(before_passes), Ok(after_first), Ok(final_board)) =>
                        before_passes.state.ply == 12 and after_first.state.ply == 13 and final_board.state.ply == 14 and
                        decoded.trace.komi_half == 13 and List.len(decoded.trace.moves) == 14 and
                        final_board.state.board == decoded.state.board and final_board.score == Ok(decoded.score) and
                        before_passes.score == Err(NotAtEnd) and after_first.score == Err(NotAtEnd) and
                        match (before_passes.next, after_first.next, final_board.next, Transcript.export_typed(decoded.trace)) {
                            (Ok(Go9.Action.Pass(Go9.Player.Black)), Ok(Go9.Action.Pass(Go9.Player.White)), Err(AtEnd), Ok(reencoded)) => reencoded == wire
                            _ => Bool.False
                        }
                    _ => Bool.False
                }
                _ => Bool.False
            }
        }
    }
}

expect match Transcript.inspect_range("go9-v1|15|A9,J1,pass,pass|J1", 2, 4) {
    Ok([first, middle, last]) => match (first.score, middle.score, last.score) {
        (Err(NotAtEnd), Err(NotAtEnd), Ok(_)) => match (first.next, middle.next, last.next) {
            (Ok(_), Ok(_), Err(AtEnd)) => Bool.True
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Transcript.inspect_range("not inspected", 0, 18446744073709551615) {
    Err(Transcript.CheckpointFailure.TooManyCheckpoints) => Bool.True
    _ => Bool.False
}

expect match Transcript.inspect_range("not inspected", 3, 2) {
    Err(Transcript.CheckpointFailure.NonIncreasing) => Bool.True
    _ => Bool.False
}
