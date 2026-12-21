import Deal
import Stock

## Shared pure turn core for the v1 single-player Klondike witness.
Game := {}.{
    Column := { hidden : List(Str), visible : List(Str) }.{}
    ## Internal position from start/play; not a redacted view or snapshot decoder.
    State := {
        piles : List(Column), supply : Stock.State,
        foundations : List(U64), sequence : U64, won : Bool,
    }.{}
    Move := [
        Draw, Recycle, WasteToFoundation, WasteToTableau(U64),
        TableauToFoundation(U64), TableauToTableau({ source : U64, dest : U64, count : U64 }),
    ].{}
    Failure := [Won, InvalidMove, Supply(Stock.Failure)].{}

    start : List(Str) -> Try(State, Deal.Failure)
    start = |cards| match Deal.open(cards) {
        Err(failure) => Err(failure)
        Ok(opening) => Ok({
            piles: List.map(opening.tableau, |column| { hidden: column.face_down, visible: [column.face_up] }),
            supply: Stock.from_deal(opening),
            foundations: [0, 0, 0, 0],
            sequence: 0,
            won: Bool.False,
        })
    }

    play : State, Move -> Try(State, Failure)
    play = |state, command| {
        if state.won {
            Err(Failure.Won)
        } else {
            match transition(state, command) {
                Err(failure) => Err(failure)
                Ok(next) => Ok({ ..next, sequence: state.sequence + 1 })
            }
        }
    }
}

transition : Game.State, Game.Move -> Try(Game.State, Game.Failure)
transition = |state, command| match command {
    Game.Move.Draw => supply_result(state, Stock.draw(state.supply))
    Game.Move.Recycle => supply_result(state, Stock.recycle(state.supply))
    Game.Move.WasteToFoundation =>
        match List.last(state.supply.waste) {
            Err(_) => Err(Game.Failure.InvalidMove)
            Ok(card) => foundation_move(drop_waste(state), card)
        }
    Game.Move.WasteToTableau(dest) =>
        match List.last(state.supply.waste) {
            Err(_) => Err(Game.Failure.InvalidMove)
            Ok(card) => put_tableau(drop_waste(state), dest, [card])
        }
    Game.Move.TableauToFoundation(source) => match List.get(state.piles, source) {
        Err(_) => Err(Game.Failure.InvalidMove)
        Ok(pile) => match List.last(pile.visible) {
            Err(_) => Err(Game.Failure.InvalidMove)
            Ok(card) => foundation_move(remove_tableau(state, source, pile, 1), card)
        }
    }
    Game.Move.TableauToTableau(move) =>
        if move.source == move.dest or move.count == 0 {
            Err(Game.Failure.InvalidMove)
        } else {
            match List.get(state.piles, move.source) {
                Err(_) => Err(Game.Failure.InvalidMove)
                Ok(pile) => {
                    visible = List.len(pile.visible)
                    if move.count > visible {
                        Err(Game.Failure.InvalidMove)
                    } else {
                        suffix = List.drop_first(pile.visible, visible - move.count)
                        if valid_run(suffix) {
                            put_tableau(remove_tableau(state, move.source, pile, move.count), move.dest, suffix)
                        } else {
                            Err(Game.Failure.InvalidMove)
                        }
                    }
                }
            }
        }
}

supply_result : Game.State, Try(Stock.State, Stock.Failure) -> Try(Game.State, Game.Failure)
supply_result = |state, result| match result {
    Ok(supply) => Ok({ ..state, supply })
    Err(failure) => Err(Game.Failure.Supply(failure))
}

drop_waste : Game.State -> Game.State
drop_waste = |state| {
    supply = state.supply
    { ..state, supply: { ..supply, waste: List.drop_last(supply.waste, 1) } }
}

set_pile : Game.State, U64, Game.Column -> Game.State
set_pile = |state, target, replacement| {
    piles = List.fold_with_index(state.piles, [], |acc, pile, i|
        List.append(acc, if i == target { replacement } else { pile }))
    { ..state, piles }
}

remove_tableau : Game.State, U64, Game.Column, U64 -> Game.State
remove_tableau = |state, source, pile, count| {
    remaining = List.drop_last(pile.visible, count)
    replacement =
        if List.is_empty(remaining) {
            match List.last(pile.hidden) {
                Ok(card) => { hidden: List.drop_last(pile.hidden, 1), visible: [card] }
                Err(_) => { hidden: [], visible: [] }
            }
        } else {
            { ..pile, visible: remaining }
        }
    set_pile(state, source, replacement)
}

put_tableau : Game.State, U64, List(Str) -> Try(Game.State, Game.Failure)
put_tableau = |state, dest, cards| match List.get(state.piles, dest) {
    Err(_) => Err(Game.Failure.InvalidMove)
    Ok(pile) => match List.first(cards) {
        Err(_) => Err(Game.Failure.InvalidMove)
        Ok(first) => {
            allowed = match List.last(pile.visible) {
                Ok(top) => can_cover(top, first)
                Err(_) => match read_card(first) {
                    Ok(card) => card.rank == 13
                    Err(_) => Bool.False
                }
            }
            if allowed {
                Ok(set_pile(state, dest, { ..pile, visible: List.concat(pile.visible, cards) }))
            } else {
                Err(Game.Failure.InvalidMove)
            }
        }
    }
}

foundation_move : Game.State, Str -> Try(Game.State, Game.Failure)
foundation_move = |state, id| match read_card(id) {
    Err(_) => Err(Game.Failure.InvalidMove)
    Ok(card) => match List.get(state.foundations, card.suit) {
        Err(_) => Err(Game.Failure.InvalidMove)
        Ok(top) =>
            if top < 13 and card.rank == top + 1 {
                foundations = List.fold_with_index(state.foundations, [], |acc, rank, i|
                    List.append(acc, if i == card.suit { card.rank } else { rank }))
                Ok({ ..state, foundations, won: List.all(foundations, |rank| rank == 13) })
            } else {
                Err(Game.Failure.InvalidMove)
            }
    }
}

valid_run : List(Str) -> Bool
valid_run = |cards| {
    result = List.fold(cards, { previous: "", valid: Bool.True }, |acc, card|
        { previous: card, valid: acc.valid and (acc.previous == "" or can_cover(acc.previous, card)) })
    result.valid
}

can_cover : Str, Str -> Bool
can_cover = |lower, upper| match read_card(lower) {
    Err(_) => Bool.False
    Ok(bottom) => match read_card(upper) {
        Err(_) => Bool.False
        Ok(top) => bottom.rank == top.rank + 1 and bottom.red != top.red
    }
}

Card : { suit : U64, rank : U64, red : Bool }

suits : List(Str)
suits = ["C", "D", "H", "S"]

ranks : List(Str)
ranks = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"]

read_card : Str -> Try(Card, {})
read_card = |id| List.fold_with_index(suits, Err({}), |found, suit, suit_index|
    match found {
        Ok(_) => found
        Err(_) => List.fold_with_index(ranks, Err({}), |result, rank, rank_index|
            if Str.concat(suit, rank) == id {
                Ok({ suit: suit_index, rank: rank_index + 1, red: suit_index == 1 or suit_index == 2 })
            } else {
                result
            })
    })

fixture_deck = [
    "CA", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C10", "CJ", "CQ", "CK",
    "DA", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "DJ", "DQ", "DK",
    "HA", "H2", "H3", "H4", "H5", "H6", "H7", "H8", "H9", "H10", "HJ", "HQ", "HK",
    "SA", "S2", "S3", "S4", "S5", "S6", "S7", "S8", "S9", "S10", "SJ", "SQ", "SK",
]

play_required : Game.State, Game.Move -> Game.State
play_required = |state, command| match Game.play(state, command) {
    Ok(next) => next
    Err(_) => crash "Solitaire fixture expected a legal command"
}

column_is : Game.State, U64, List(Str), List(Str) -> Bool
column_is = |state, index, hidden, visible| match List.get(state.piles, index) {
    Ok(column) => column.hidden == hidden and column.visible == visible
    Err(_) => Bool.False
}

expect match Game.start(fixture_deck) {
    Err(_) => Bool.False
    Ok(opening) => {
        after_draw = play_required(opening, Game.Move.Draw)
        after_ace = play_required(after_draw, Game.Move.TableauToFoundation(0))
        after_ace.sequence == 2 and after_ace.supply.waste == ["H3"] and
        after_ace.foundations == [1, 0, 0, 0] and
        column_is(after_ace, 0, [], []) and !after_ace.won
    }
}

tableau_fixture : Game.State
tableau_fixture = {
    supply: { stock: [], waste: [], may_recycle: Bool.True },
    foundations: [0, 0, 0, 0],
    sequence: 0,
    won: Bool.False,
    piles: [
        { hidden: ["C7"], visible: ["HQ", "SJ"] },
        { hidden: [], visible: ["CK"] },
        { hidden: [], visible: ["DK"] },
        { hidden: [], visible: [] },
    ],
}

expect {
    next = play_required(tableau_fixture, Game.Move.TableauToTableau({ source: 0, dest: 1, count: 2 }))
    next.sequence == 1 and column_is(next, 0, [], ["C7"]) and
    column_is(next, 1, [], ["CK", "HQ", "SJ"])
}

expect match Game.play(tableau_fixture, Game.Move.TableauToTableau({ source: 0, dest: 2, count: 2 })) {
    Err(Game.Failure.InvalidMove) => Bool.True
    _ => Bool.False
}

expect match Game.play(tableau_fixture, Game.Move.TableauToTableau({ source: 0, dest: 3, count: 2 })) {
    Err(Game.Failure.InvalidMove) => Bool.True
    _ => Bool.False
}

expect {
    moved_king = play_required(tableau_fixture, Game.Move.TableauToTableau({ source: 1, dest: 3, count: 1 }))
    column_is(moved_king, 3, [], ["CK"]) and moved_king.sequence == 1
}

finish_fixture : Game.State
finish_fixture = {
    won: Bool.False,
    piles: [],
    supply: { stock: [], waste: ["SK"], may_recycle: Bool.True },
    foundations: [13, 13, 13, 12],
    sequence: 40,
}

expect {
    won = play_required(finish_fixture, Game.Move.WasteToFoundation)
    refused = match Game.play(won, Game.Move.Draw) {
        Err(Game.Failure.Won) => Bool.True
        _ => Bool.False
    }
    won.won and won.sequence == 41 and won.foundations == [13, 13, 13, 13] and won.supply.waste == [] and refused
}
