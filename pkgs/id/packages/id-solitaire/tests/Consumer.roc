import sol.Archive
import sol.Checkpoint
import sol.Command
import sol.Deal
import sol.Game
import sol.Hints
import sol.Session
import sol.Text
import sol.Stock
import sol.View

Consumer := {}.{}

opening : Try(Deal.Opening, Deal.Failure)
opening = Deal.open(["SA"])

expect match opening {
    Err(Deal.Failure.BadSize(1)) => Bool.True
    _ => Bool.False
}

external_stock : Stock.State
external_stock = Stock.from_deal({ tableau: [], stock: ["H3", "H4"] })

expect match Stock.draw(external_stock) {
    Ok(next) => next.stock == ["H4"] and next.waste == ["H3"] and next.may_recycle
    Err(_) => Bool.False
}

public_game : Try(Game.State, Deal.Failure)
public_game = Game.start([])

expect match public_game {
    Err(Deal.Failure.BadSize(0)) => Bool.True
    _ => Bool.False
}

project_from_caller : Game.State -> View.Player
project_from_caller = |position| View.player(position)

expect {
    shown = project_from_caller({
        piles: [{ hidden: ["S2"], visible: ["S3"] }],
        supply: { stock: ["S4"], waste: [], may_recycle: Bool.True },
        foundations: [0, 0, 0, 0],
        sequence: 0,
        won: Bool.False,
    })
    shown.stock_count == 1 and List.map(shown.tableau, |pile| pile.visible) == [["S3"]]
}

read_saved : Checkpoint.Record -> Try(Game.State, Checkpoint.Failure)
read_saved = |record| Checkpoint.restore([], record)

expect match read_saved({ version: Checkpoint.rules_version, deal: [], accepted: [] }) {
    Err(Checkpoint.Failure.InvalidDeal(Deal.Failure.BadSize(0))) => Bool.True
    _ => Bool.False
}

parse_player_command : Str -> Try(Game.Move, Command.ParseFailure)
parse_player_command = |text| Command.parse(text)

expect match parse_player_command("waste-tableau 4") {
    Ok(Game.Move.WasteToTableau(3)) => Bool.True
    _ => Bool.False
}

open_session : List(Str) -> Try(Session.State, Deal.Failure)
open_session = |deal| Session.start(deal)

expect match open_session(["CA"]) {
    Err(Deal.Failure.BadSize(1)) => Bool.True
    _ => Bool.False
}

read_local_archive : Str -> Try(Checkpoint.Record, Archive.Failure)
read_local_archive = |text| Archive.decode(text)

expect match read_local_archive("not an archive") {
    Err(Archive.Failure.BadFrame) => Bool.True
    _ => Bool.False
}

show_player : View.Player -> Str
show_player = |player| Text.render(player)

expect {
    shown = show_player({
        tableau: [{ hidden_count: 2, visible: ["HQ"] }],
        stock_count: 0, waste_count: 1, waste_face: Face("SK"),
        foundations: [0, 1, 0, 0], sequence: 9, won: Bool.False, can_recycle: Bool.True,
    })
    Str.contains(shown, "1: [2 hidden] HQ") and Str.contains(shown, "Waste: SK (1) | Recycle: available")
}

legal_lines : Session.State -> List(Str)
legal_lines = |session| Hints.commands(session)

expect legal_lines({
    position: {
        piles: [], supply: { stock: ["H3"], waste: [], may_recycle: Bool.True },
        foundations: [0, 0, 0, 0], sequence: 0, won: Bool.False,
    },
    journal: { version: Checkpoint.rules_version, deal: [], accepted: [] },
}) == ["draw"]
