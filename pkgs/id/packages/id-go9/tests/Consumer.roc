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
