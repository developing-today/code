import Checkpoint
import Command
import Deal
import Game
import View

## Pure session state for trusted local callers. A player consumes View.Player;
## the typed replay record contains the original deal and is not display data.
Session := {}.{
    State := { position : Game.State, journal : Checkpoint.Record }.{}
    Turn := { next : State, shown : View.Player }.{}

    start : List(Str) -> Try(State, Deal.Failure)
    start = |deal| match Game.start(deal) {
        Err(problem) => Err(problem)
        Ok(position) => Ok({
            position,
            journal: { version: Checkpoint.rules_version, deal, accepted: [] },
        })
    }

    shown : State -> View.Player
    shown = |session| View.player(session.position)

    submit : State, Str -> Try(Turn, Command.Failure)
    submit = |session, text| match Command.turn(session.position, text) {
        Err(problem) => Err(problem)
        Ok(accepted) => {
            journal = session.journal
            next = {
                position: accepted.next,
                journal: { ..journal, accepted: List.append(journal.accepted, accepted.move) },
            }
            Ok({ next, shown: accepted.shown })
        }
    }

    saved : State -> Checkpoint.Record
    saved = |session| session.journal

    resume : List(Str), Checkpoint.Record -> Try(State, Checkpoint.Failure)
    resume = |expected_deal, journal| match Checkpoint.restore(expected_deal, journal) {
        Err(problem) => Err(problem)
        Ok(position) => Ok({ position, journal })
    }
}

fixture_deal : List(Str)
fixture_deal = [
    "CA", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "CJ", "CQ", "CK",
    "DA", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "DJ", "DQ", "DK",
    "HA", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "HJ", "HQ", "HK",
    "SA", "S2", "S3", "S4", "S5", "S6", "S7", "S8", "S9", "S10", "SJ", "SQ", "SK",
]

submit_required : Session.State, Str -> Session.Turn
submit_required = |state, text| match Session.submit(state, text) {
    Ok(turn) => turn
    Err(_) => crash "Solitaire session fixture expected an accepted command"
}

only_draw_and_ace : Checkpoint.Record -> Bool
only_draw_and_ace = |journal| {
    first_is_draw = match List.first(journal.accepted) {
        Ok(Game.Move.Draw) => Bool.True
        _ => Bool.False
    }
    last_is_ace = match List.last(journal.accepted) {
        Ok(Game.Move.TableauToFoundation(0)) => Bool.True
        _ => Bool.False
    }
    List.len(journal.accepted) == 2 and first_is_draw and last_is_ace
}

expect match Session.start(fixture_deal) {
    Err(_) => Bool.False
    Ok(initial) => {
        first = submit_required(initial, "draw")
        second = submit_required(first.next, "foundation 1")
        malformed = match Session.submit(second.next, "draw extra") {
            Err(Command.Failure.Input(Command.ParseFailure.Syntax)) => Bool.True
            _ => Bool.False
        }
        illegal = match Session.submit(second.next, "foundation 1") {
            Err(Command.Failure.Refused(Game.Failure.InvalidMove)) => Bool.True
            _ => Bool.False
        }
        record = Session.saved(second.next)
        malformed and illegal and second.shown.sequence == 2 and first.shown.waste_face == Face("H3") and
        second.shown.foundations == [1, 0, 0, 0] and only_draw_and_ace(record) and record.deal == fixture_deal
    }
}

expect match Session.start(fixture_deal) {
    Err(_) => Bool.False
    Ok(initial) => {
        first = submit_required(initial, "draw")
        second = submit_required(first.next, "foundation 1")
        record = Session.saved(second.next)
        match Session.resume(fixture_deal, record) {
            Err(_) => Bool.False
            Ok(resumed) => {
                uninterrupted = submit_required(second.next, "draw")
                continued = submit_required(resumed, "draw")
                restored_view = Session.shown(resumed)
                only_draw_and_ace(Session.saved(resumed)) and restored_view.sequence == 2 and
                restored_view.stock_count == 23 and restored_view.waste_face == Face("H3") and
                continued.shown.sequence == 3 and continued.shown.stock_count == 22 and continued.shown.waste_count == 2 and
                continued.shown.waste_face == Face("H4") and continued.shown.foundations == [1, 0, 0, 0] and
                continued.shown.sequence == uninterrupted.shown.sequence and
                continued.shown.stock_count == uninterrupted.shown.stock_count and
                continued.shown.waste_count == uninterrupted.shown.waste_count and
                continued.shown.waste_face == uninterrupted.shown.waste_face and
                continued.shown.foundations == uninterrupted.shown.foundations and
                !continued.shown.won and continued.shown.won == uninterrupted.shown.won and
                !continued.shown.can_recycle and continued.shown.can_recycle == uninterrupted.shown.can_recycle and
                List.map(continued.shown.tableau, |pile| pile.hidden_count) == List.map(uninterrupted.shown.tableau, |pile| pile.hidden_count) and
                List.map(continued.shown.tableau, |pile| pile.visible) == List.map(uninterrupted.shown.tableau, |pile| pile.visible) and
                List.len(Session.saved(continued.next).accepted) == 3
            }
        }
    }
}
