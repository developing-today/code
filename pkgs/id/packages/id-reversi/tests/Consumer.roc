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
