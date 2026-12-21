import Checkpoint
import Command
import Game
import Session

## Immediate legal commands for trusted local callers. No lookahead or
## solver: candidates are filtered through the same engine as submitted turns.
Hints := {}.{
    commands : Session.State -> List(Str)
    commands = |session| {
        state = session.position
        if state.won {
            []
        } else {
            List.fold(candidate_moves(state), [], |accepted, move|
                match Game.play(state, move) {
                    Err(_) => accepted
                    Ok(_) => match Command.format(move) {
                        Err(_) => accepted
                        Ok(line) => List.append(accepted, line)
                    }
                })
        }
    }
}

columns : List(U64)
columns = [0, 1, 2, 3, 4, 5, 6]

counts : List(U64)
counts = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]

candidate_moves : Game.State -> List(Game.Move)
candidate_moves = |state| {
    supply = [Game.Move.Draw, Game.Move.Recycle, Game.Move.WasteToFoundation]
    waste = List.map(columns, |dest| Game.Move.WasteToTableau(dest))
    tableau = List.fold(columns, [], |moves, source|
        match List.get(state.piles, source) {
            Err(_) => moves
            Ok(pile) => {
                available_counts = List.take_first(counts, List.len(pile.visible))
                if List.is_empty(available_counts) {
                    moves
                } else {
                    with_foundation = List.append(moves, Game.Move.TableauToFoundation(source))
                    List.fold(columns, with_foundation, |with_dest, dest|
                        if dest == source {
                            with_dest
                        } else {
                            additions = List.map(available_counts, |count| Game.Move.TableauToTableau({ source, dest, count }))
                            List.concat(with_dest, additions)
                        })
                }
            }
        })
    List.concat(List.concat(supply, waste), tableau)
}

fixture_deal : List(Str)
fixture_deal = [
    "CA", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "CJ", "CQ", "CK",
    "DA", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "DJ", "DQ", "DK",
    "HA", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "HJ", "HQ", "HK",
    "SA", "S2", "S3", "S4", "S5", "S6", "S7", "S8", "S9", "S10", "SJ", "SQ", "SK",
]

expect match Session.start(fixture_deal) {
    Err(_) => Bool.False
    Ok(session) => {
        listed = Hints.commands(session)
        initial = Session.shown(session)
        all_legal = List.all(listed, |line| match Session.submit(session, line) {
            Err(_) => Bool.False
            Ok(_) => Bool.True
        })
        List.any(listed, |line| line == "draw") and List.any(listed, |line| line == "foundation 1") and
        !List.any(listed, |line| line == "recycle") and all_legal and
        initial.sequence == 0 and initial.stock_count == 24 and List.is_empty(Session.saved(session).accepted)
    }
}

fixture : Session.State
fixture = {
    position: {
        piles: [
            { hidden: [], visible: ["HQ"] },
            { hidden: [], visible: ["CK"] },
            { hidden: [], visible: ["DK"] },
            { hidden: [], visible: [] },
        ],
        supply: { stock: ["H3"], waste: [], may_recycle: Bool.True },
        foundations: [0, 0, 0, 0], sequence: 0, won: Bool.False,
    },
    journal: { version: Checkpoint.rules_version, deal: fixture_deal, accepted: [] },
}

expect Hints.commands(fixture) == ["draw", "tableau 1 2 1", "tableau 2 4 1", "tableau 3 4 1"]

expect {
    finish : Session.State
    finish = {
        ..fixture,
        position: {
            piles: [],
            supply: { stock: [], waste: ["SK"], may_recycle: Bool.False },
            foundations: [13, 13, 13, 12], sequence: 75, won: Bool.False,
        },
    }
    match Session.submit(finish, "waste-foundation") {
        Err(_) => Bool.False
        Ok(turn) =>
            Hints.commands(finish) == ["waste-foundation"] and
            turn.shown.won and turn.shown.sequence == 76 and List.is_empty(Hints.commands(turn.next))
    }
}
