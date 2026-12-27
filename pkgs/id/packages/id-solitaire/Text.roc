import Session
import View

## Local plain text uses only the visible projection. It accepts no game
## state, replay history, or ordered deal.
Text := {}.{
    render : View.Player -> Str
    render = |position| {
        status = if position.won { "won" } else { "playing" }
        recycle = if position.can_recycle { "available" } else { "unavailable" }
        waste = match position.waste_face {
            Face(card) => card
            Empty => "-"
        }
        heading = Str.join_with(["Solitaire | turn ", position.sequence.to_str(), " | ", status], "")
        supply = Str.join_with([
            "Stock: ", position.stock_count.to_str(), " | Waste: ", waste,
            " (", position.waste_count.to_str(), ") | Recycle: ", recycle,
        ], "")
        foundations = Str.join_with([
            "Foundations: C:", rank_text(List.get(position.foundations, 0) ?? 0),
            " D:", rank_text(List.get(position.foundations, 1) ?? 0),
            " H:", rank_text(List.get(position.foundations, 2) ?? 0),
            " S:", rank_text(List.get(position.foundations, 3) ?? 0),
        ], "")
        columns = List.fold_with_index(position.tableau, [], |lines, column, index| {
            visible = if List.is_empty(column.visible) { "-" } else { Str.join_with(column.visible, " ") }
            line = Str.join_with([
                (index + 1).to_str(), ": [", column.hidden_count.to_str(), " hidden] ", visible,
            ], "")
            List.append(lines, line)
        })
        lines = List.concat([heading, supply, foundations], columns)
        if position.won {
            Str.join_with(lines, "\n")
        } else {
            Str.join_with(List.append(lines, command_help), "\n")
        }
    }
}

command_help : Str
command_help = "Commands: draw | recycle | waste-foundation | waste-tableau COLUMN | foundation COLUMN | tableau FROM TO COUNT"

rank_text : U64 -> Str
rank_text = |rank| match rank {
    0 => "-"
    1 => "A"
    11 => "J"
    12 => "Q"
    13 => "K"
    _ => rank.to_str()
}

fixture_deal : List(Str)
fixture_deal = [
    "C8", "C2", "C3", "C4", "C5", "C6", "C7", "CA", "C9", "C10", "CJ", "CQ", "CK",
    "DA", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "DJ", "DQ", "DK",
    "HA", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "HJ", "HQ", "HK",
    "SA", "S2", "S3", "S4", "S5", "S6", "S7", "S8", "S9", "S10", "SJ", "SQ", "SK",
]

must_submit : Session.State, Str -> Session.Turn
must_submit = |state, command| match Session.submit(state, command) {
    Err(_) => crash "Solitaire text fixture expected a legal command"
    Ok(turn) => turn
}

expect match Session.start(fixture_deal) {
    Err(_) => Bool.False
    Ok(state) => {
        initial = Text.render(Session.shown(state))
        ace = must_submit(state, "foundation 2")
        exposed = Text.render(ace.shown)
        drawn = Text.render(must_submit(ace.next, "draw").shown)
        Str.starts_with(initial, "Solitaire | turn 0 | playing") and
        Str.contains(initial, "Stock: 24 | Waste: - (0) | Recycle: unavailable") and
        Str.contains(initial, "1: [0 hidden] C8\n2: [1 hidden] CA\n") and
        Str.contains(initial, "\n7: [6 hidden] H2\n") and
        Str.contains(initial, command_help) and
        !Str.contains(initial, "C2") and !Str.contains(initial, "H3") and !Str.contains(initial, "SK") and
        Str.contains(exposed, "turn 1 | playing") and
        Str.contains(exposed, "Foundations: C:A D:- H:- S:-") and Str.contains(exposed, "2: [0 hidden] C2") and
        !Str.contains(exposed, "H3") and
        Str.contains(drawn, "turn 2 | playing") and
        Str.contains(drawn, "Stock: 23 | Waste: H3 (1)") and !Str.contains(drawn, "SK")
    }
}

expect {
    won : View.Player
    won = {
        tableau: [], stock_count: 0, waste_count: 0, waste_face: Empty,
        foundations: [13, 13, 13, 13], sequence: 76, won: Bool.True, can_recycle: Bool.False,
    }
    shown = Text.render(won)
    Str.starts_with(shown, "Solitaire | turn 76 | won") and
    Str.contains(shown, "Foundations: C:K D:K H:K S:K") and !Str.contains(shown, "Commands:")
}
