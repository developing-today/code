import Deal

## Pure stock/waste transition for the draw-one starter witness.
Stock := {}.{
    State := { stock : List(Str), waste : List(Str), may_recycle : Bool }.{}
    Failure := [EmptyStock, StockNotEmpty, EmptyWaste, RecycleUsed].{}

    from_deal : Deal.Opening -> State
    from_deal = |opening| start(opening.stock)

    draw : State -> Try(State, Failure)
    draw = |state| match List.first(state.stock) {
        Err(_) => Err(Failure.EmptyStock)
        Ok(card) => Ok({
            ..state,
            stock: List.drop_first(state.stock, 1),
            waste: List.append(state.waste, card),
        })
    }

    recycle : State -> Try(State, Failure)
    recycle = |state| {
        if !List.is_empty(state.stock) {
            Err(Failure.StockNotEmpty)
        } else if !state.may_recycle {
            Err(Failure.RecycleUsed)
        } else if List.is_empty(state.waste) {
            Err(Failure.EmptyWaste)
        } else {
            # Waste storage is oldest-first; its last card is exposed.
            # Recycling puts the oldest remaining card first in stock.
            Ok({ stock: state.waste, waste: [], may_recycle: Bool.False })
        }
    }
}

start : List(Str) -> Stock.State
start = |cards| { stock: cards, waste: [], may_recycle: Bool.True }

draw_required : Stock.State -> Stock.State
draw_required = |state| match Stock.draw(state) {
    Ok(next) => next
    Err(_) => crash "Solitaire stock fixture expected a successful draw"
}

recycle_required : Stock.State -> Stock.State
recycle_required = |state| match Stock.recycle(state) {
    Ok(next) => next
    Err(_) => crash "Solitaire stock fixture expected a successful recycle"
}

fixture = start(["H3", "H4", "H5"])
first = draw_required(fixture)
exhausted = draw_required(draw_required(first))
# The future tableau/foundation transition has already removed H3 from
# the waste here. Recycling cannot recover it from the original deck.
remaining = { ..exhausted, waste: ["H4", "H5"] }
recycled = recycle_required(remaining)
exhausted_twice = draw_required(draw_required(recycled))

expect first.stock == ["H4", "H5"] and first.waste == ["H3"] and first.may_recycle
expect exhausted.waste == ["H3", "H4", "H5"] and List.last(exhausted.waste) == Ok("H5")
expect recycled.stock == ["H4", "H5"] and recycled.waste == [] and !recycled.may_recycle
expect exhausted_twice.waste == ["H4", "H5"] and List.is_empty(exhausted_twice.stock)

expect match Stock.draw(exhausted) {
    Err(Stock.Failure.EmptyStock) => Bool.True
    _ => Bool.False
}

expect match Stock.recycle(first) {
    Err(Stock.Failure.StockNotEmpty) => Bool.True
    _ => Bool.False
}

expect match Stock.recycle(start([])) {
    Err(Stock.Failure.EmptyWaste) => Bool.True
    _ => Bool.False
}

expect match Stock.recycle(exhausted_twice) {
    Err(Stock.Failure.RecycleUsed) => Bool.True
    _ => Bool.False
}
