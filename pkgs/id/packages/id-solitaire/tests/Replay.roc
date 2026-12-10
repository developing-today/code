import sol.Archive
import sol.Command
import sol.Game
import sol.Session
import sol.Text

Replay := {}.{}

# Seven tableau passes, then the stock. This intentionally easy win proves
# the whole command path; it is not a random or representative deal.
winning_deal : List(Str)
winning_deal = [
    "CA", "C3", "C6", "D3", "HA", "H7", "S7",
    "C2", "C5", "D2", "D7", "H6", "S6",
    "C4", "DA", "D6", "H5", "S5",
    "C7", "D5", "H4", "S4",
    "D4", "H3", "S3",
    "H2", "S2",
    "SA",
    "C8", "C9", "C10", "CJ", "CQ", "CK",
    "D8", "D9", "D10", "DJ", "DQ", "DK",
    "H8", "H9", "H10", "HJ", "HQ", "HK",
    "S8", "S9", "S10", "SJ", "SQ", "SK",
]

tableau : List(Game.Move)
tableau = List.fold_with_index([1, 2, 3, 4, 5, 6, 7], [], |moves, count, column|
    List.concat(moves, List.repeat(Game.Move.TableauToFoundation(column), count)))

stock : List(Game.Move)
stock = List.fold(List.repeat(0, 24), [], |moves, _|
    List.concat(moves, [Game.Move.Draw, Game.Move.WasteToFoundation]))

run : Game.State, List(Game.Move) -> Try(Game.State, Game.Failure)
run = |initial, moves| List.fold(moves, Ok(initial), |state, command|
    match state {
        Err(failure) => Err(failure)
        Ok(position) => Game.play(position, command)
    })

empty_columns : Game.State -> Bool
empty_columns = |state|
    List.len(state.piles) == 7 and List.all(state.piles, |column|
        List.is_empty(column.hidden) and List.is_empty(column.visible))

expect match Game.start(winning_deal) {
    Err(_) => Bool.False
    Ok(initial) => match run(initial, tableau) {
        Err(_) => Bool.False
        Ok(checkpoint) => match run(checkpoint, stock) {
            Err(_) => Bool.False
            Ok(resumed) => match run(initial, List.concat(tableau, stock)) {
                Err(_) => Bool.False
                Ok(uninterrupted) =>
                    empty_columns(checkpoint) and checkpoint.sequence == 28 and !checkpoint.won and
                    checkpoint.foundations == [7, 7, 7, 7] and List.len(checkpoint.supply.stock) == 24 and
                    List.first(checkpoint.supply.stock) == Ok("C8") and List.is_empty(checkpoint.supply.waste) and
                    empty_columns(resumed) and resumed.sequence == 76 and resumed.won and
                    resumed.foundations == [13, 13, 13, 13] and List.is_empty(resumed.supply.stock) and
                    List.is_empty(resumed.supply.waste) and resumed.supply.may_recycle and
                    empty_columns(uninterrupted) and uninterrupted.sequence == resumed.sequence and
                    uninterrupted.won == resumed.won and uninterrupted.foundations == resumed.foundations and
                    uninterrupted.supply.stock == resumed.supply.stock and uninterrupted.supply.waste == resumed.supply.waste and
                    uninterrupted.supply.may_recycle == resumed.supply.may_recycle
            }
        }
    }
}

# Play the same known full deal through the human-facing text route. Captured
# history is trusted-local archive data, never used as the display.
tableau_text : List(Str)
tableau_text = List.fold_with_index([1, 2, 3, 4, 5, 6, 7], [], |lines, count, column|
    List.concat(lines, List.repeat(Str.join_with(["foundation", (column + 1).to_str()], " "), count)))

stock_text : List(Str)
stock_text = List.fold(List.repeat(0, 24), [], |lines, _|
    List.concat(lines, ["draw", "waste-foundation"]))

play_text : Session.State, List(Str) -> Try(Session.State, Command.Failure)
play_text = |initial, commands| List.fold(commands, Ok(initial), |result, text|
    match result {
        Err(problem) => Err(problem)
        Ok(position) => match Session.submit(position, text) {
            Err(problem) => Err(problem)
            Ok(turn) => Ok(turn.next)
        }
    })

round_trip : Session.State -> Try(Session.State, {})
round_trip = |state| match Archive.encode(Session.saved(state)) {
    Err(_) => Err({})
    Ok(encoded) => match Archive.decode(encoded) {
        Err(_) => Err({})
        Ok(archive) => match Session.resume(winning_deal, archive) {
            Err(_) => Err({})
            Ok(resumed) => Ok(resumed)
        }
    }
}

same_archive : Session.State, Session.State -> Bool
same_archive = |first, second| match Archive.encode(Session.saved(first)) {
    Err(_) => Bool.False
    Ok(first_text) => match Archive.encode(Session.saved(second)) {
        Err(_) => Bool.False
        Ok(second_text) => first_text == second_text
    }
}

rejected_at_checkpoint : Session.State -> Bool
rejected_at_checkpoint = |state| {
    malformed = match Session.submit(state, "draw extra") {
        Err(Command.Failure.Input(Command.ParseFailure.Syntax)) => Bool.True
        _ => Bool.False
    }
    illegal = match Session.submit(state, "foundation 1") {
        Err(Command.Failure.Refused(Game.Failure.InvalidMove)) => Bool.True
        _ => Bool.False
    }
    malformed and illegal and List.len(Session.saved(state).accepted) == 28
}

verify_text_finish : Session.State, Session.State -> Bool
verify_text_finish = |continued, uninterrupted| {
    shown = Session.shown(continued)
    rendered = Text.render(shown)
    shown.won and shown.sequence == 76 and
    shown.stock_count == 0 and shown.waste_count == 0 and
    List.len(shown.tableau) == 7 and List.all(shown.tableau, |column|
        column.hidden_count == 0 and List.is_empty(column.visible)) and
    shown.foundations == [13, 13, 13, 13] and
    List.len(Session.saved(continued).accepted) == 76 and same_archive(continued, uninterrupted) and
    rendered == Text.render(Session.shown(uninterrupted)) and
    Str.starts_with(rendered, "Solitaire | turn 76 | won") and
    Str.contains(rendered, "Foundations: C:K D:K H:K S:K") and
    !Str.contains(rendered, "Commands:")
}

verify_saved_continuation : Session.State, Session.State -> Bool
verify_saved_continuation = |initial, checkpoint| match round_trip(checkpoint) {
    Err(_) => Bool.False
    Ok(restarted) => match play_text(restarted, stock_text) {
        Err(_) => Bool.False
        Ok(continued) => match play_text(initial, List.concat(tableau_text, stock_text)) {
            Err(_) => Bool.False
            Ok(uninterrupted) => {
                checkpoint_view = Session.shown(checkpoint)
                checkpoint_text = Text.render(checkpoint_view)
                checkpoint_view.sequence == 28 and checkpoint_view.foundations == [7, 7, 7, 7] and
                checkpoint_view.stock_count == 24 and checkpoint_view.waste_count == 0 and
                !Str.contains(checkpoint_text, "SK") and rejected_at_checkpoint(checkpoint) and
                checkpoint_text == Text.render(Session.shown(restarted)) and same_archive(checkpoint, restarted) and
                verify_text_finish(continued, uninterrupted)
            }
        }
    }
}

expect match Session.start(winning_deal) {
    Err(_) => Bool.False
    Ok(initial) => match play_text(initial, tableau_text) {
        Err(_) => Bool.False
        Ok(checkpoint) => verify_saved_continuation(initial, checkpoint)
    }
}
