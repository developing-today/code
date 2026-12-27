import Game

## Player-facing projection for future Solitaire adapters. Internal
## Game.State is still used for turns and trusted replay, not display.
View := {}.{
    Column := { hidden_count : U64, visible : List(Str) }.{}
    Player := {
        tableau : List(Column), stock_count : U64, waste_count : U64,
        waste_face : [Empty, Face(Str)], foundations : List(U64),
        sequence : U64, won : Bool, can_recycle : Bool,
    }.{}

    player : Game.State -> Player
    player = |state| {
        stock_count = List.len(state.supply.stock)
        waste_count = List.len(state.supply.waste)
        waste_face = match List.last(state.supply.waste) {
            Ok(card) => Face(card)
            Err(_) => Empty
        }
        {
            tableau: List.map(state.piles, |pile| { hidden_count: List.len(pile.hidden), visible: pile.visible }),
            stock_count,
            waste_count,
            waste_face,
            # Foundation indices are C, D, H and S.
            foundations: state.foundations,
            sequence: state.sequence,
            won: state.won,
            can_recycle: !state.won and stock_count == 0 and waste_count > 0 and state.supply.may_recycle,
        }
    }
}

fixture : Game.State
fixture = {
    piles: [{ hidden: ["C2"], visible: ["CA"] }],
    supply: { stock: ["S3", "S4"], waste: ["H2", "D3"], may_recycle: Bool.True },
    foundations: [0, 0, 0, 0],
    sequence: 4,
    won: Bool.False,
}

expect {
    alternative = {
        ..fixture,
        piles: [{ hidden: ["H7"], visible: ["CA"] }],
        supply: { stock: ["S4", "S3"], waste: ["HQ", "D3"], may_recycle: Bool.True },
    }
    visible = View.player(fixture)
    alternative_visible = View.player(alternative)
    List.map(visible.tableau, |pile| pile.hidden_count) == [1] and
    List.map(visible.tableau, |pile| pile.hidden_count) == List.map(alternative_visible.tableau, |pile| pile.hidden_count) and
    List.map(visible.tableau, |pile| pile.visible) == [["CA"]] and
    List.map(visible.tableau, |pile| pile.visible) == List.map(alternative_visible.tableau, |pile| pile.visible) and
    visible.stock_count == 2 and visible.stock_count == alternative_visible.stock_count and
    visible.waste_count == 2 and visible.waste_count == alternative_visible.waste_count and
    visible.waste_face == Face("D3") and visible.waste_face == alternative_visible.waste_face and
    visible.foundations == alternative_visible.foundations and visible.sequence == alternative_visible.sequence and
    visible.won == alternative_visible.won and visible.can_recycle == alternative_visible.can_recycle
}

expect match Game.play(fixture, Game.Move.TableauToFoundation(0)) {
    Err(_) => Bool.False
    Ok(next) => {
        visible = View.player(next)
        List.map(visible.tableau, |pile| pile.hidden_count) == [0] and
        List.map(visible.tableau, |pile| pile.visible) == [["C2"]] and
        visible.foundations == [1, 0, 0, 0] and visible.sequence == 5
    }
}

expect {
    available = { ..fixture, supply: { stock: [], waste: ["D3"], may_recycle: Bool.True } }
    consumed = { ..available, supply: { stock: [], waste: ["D3"], may_recycle: Bool.False } }
    empty = { ..available, supply: { stock: [], waste: [], may_recycle: Bool.True } }
    won = { ..available, won: Bool.True }
    View.player(available).can_recycle and !View.player(consumed).can_recycle and
    !View.player(empty).can_recycle and View.player(empty).waste_face == Empty and
    !View.player(won).can_recycle and !View.player(fixture).can_recycle
}
