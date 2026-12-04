import reversi.Reversi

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
