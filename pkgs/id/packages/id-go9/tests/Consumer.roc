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
