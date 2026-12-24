## Deterministic daily-turn loop for rebuilding a fictional inn.
Inn := {}.{
    State := { day : U64, turns : U64, coins : U64, wood : U64, herbs : U64, renown : U64, repaired : Bool, story_done : Bool }.{}
    Order := [Provisions, Preserves, Crates].{}
    OrderQuote := { wood : U64, herbs : U64, coins : U64 }.{}
    OrderFailure := [BadState, CellarLocked, NoTurns, NotEnoughStock, CoinLimit].{}
    Action := [Forage, Batch, Repair, Story].{}
    Failure := [BadState, NoTurns, NeedWood, NeedHerbs, NeedCoins, AlreadyToday, TurnsRemain, FinalDay].{}

    start : {} -> State
    start = |_| { day: 1, turns: 3, coins: 3, wood: 0, herbs: 0, renown: 0, repaired: Bool.False, story_done: Bool.False }

    act : State, Action -> Try(State, Failure)
    act = |state, action| {
        if !valid(state) { Err(Failure.BadState) }
        else if state.turns == 0 { Err(Failure.NoTurns) }
        else {
            next = state.turns - 1
            match action {
                Action.Forage => Ok({ ..state, turns: next, wood: add(state.wood, 2), herbs: add(state.herbs, 1) })
                Action.Batch => if state.herbs == 0 { Err(Failure.NeedHerbs) }
                    else { Ok({ ..state, turns: next, herbs: state.herbs - 1, coins: add(state.coins, 4) }) }
                Action.Repair => if state.repaired { Err(Failure.AlreadyToday) }
                    else if state.wood < 2 { Err(Failure.NeedWood) }
                    else { Ok({ ..state, turns: next, wood: state.wood - 2, coins: add(state.coins, 3),
                        renown: add(state.renown, 2), repaired: Bool.True }) }
                Action.Story => if state.story_done { Err(Failure.AlreadyToday) }
                    else if state.coins < 2 { Err(Failure.NeedCoins) }
                    else { Ok({ ..state, turns: next, coins: state.coins - 2,
                        renown: add(state.renown, 1), story_done: Bool.True }) }
            }
        }
    }

    ## Rollover is explicit. No wall clock or real-world sleep is needed.
    tomorrow : State -> Try(State, Failure)
    tomorrow = |state| {
        if !valid(state) { Err(Failure.BadState) }
        else if state.turns > 0 { Err(Failure.TurnsRemain) }
        else if state.day == 366 { Err(Failure.FinalDay) }
        else { Ok({ ..state, day: state.day + 1, turns: 3, repaired: Bool.False, story_done: Bool.False }) }
    }

    cellar_open : State -> Bool
    cellar_open = |state| valid(state) and state.renown >= 4

    quote_order : Order -> OrderQuote
    quote_order = |order| match order {
        Order.Provisions => { wood: 2, herbs: 1, coins: 7 }
        Order.Preserves => { wood: 0, herbs: 2, coins: 9 }
        Order.Crates => { wood: 3, herbs: 0, coins: 6 }
    }

    ## Stock is charged only when the entire commission can be dispatched.
    dispatch_order : State, Order -> Try(State, OrderFailure)
    dispatch_order = |state, order| {
        q = quote_order(order)
        if !valid(state) { Err(OrderFailure.BadState) }
        else if !cellar_open(state) { Err(OrderFailure.CellarLocked) }
        else if state.turns == 0 { Err(OrderFailure.NoTurns) }
        else if state.wood < q.wood or state.herbs < q.herbs { Err(OrderFailure.NotEnoughStock) }
        else if state.coins + q.coins > 999 { Err(OrderFailure.CoinLimit) }
        else { Ok({ ..state, turns: state.turns - 1, wood: state.wood - q.wood,
            herbs: state.herbs - q.herbs, coins: state.coins + q.coins }) }
    }

    ## Portable local practice only; this is not a history or score proof.
    snapshot : State -> Try(Str, [Invalid])
    snapshot = |state| {
        if !portable(state) { Err(Invalid) }
        else {
            flag = (if state.repaired { 1.U64 } else { 0 }) + (if state.story_done { 2.U64 } else { 0 })
            fields = List.map([state.day, state.turns, state.coins, state.wood, state.herbs, state.renown, flag], |n| U64.to_str(n))
            Ok(Str.join_with(List.prepend(fields, "DI1"), ":"))
        }
    }

    restore : Str -> Try(State, [Invalid])
    restore = |token| {
        if Str.count_utf8_bytes(token) > 30 { Err(Invalid) }
        else { match Str.split_on(token, ":") {
            ["DI1", d, t, c, w, h, r, f] => match (small_decimal(d), small_decimal(t), small_decimal(c), small_decimal(w), small_decimal(h), small_decimal(r), small_decimal(f)) {
                (Ok(day), Ok(turns), Ok(coins), Ok(wood), Ok(herbs), Ok(renown), Ok(flag)) => {
                    state : State
                    state = { day, turns, coins, wood, herbs, renown, repaired: flag == 1 or flag == 3, story_done: flag == 2 or flag == 3 }
                    if flag <= 3 and portable(state) { Ok(state) } else { Err(Invalid) }
                }
                _ => Err(Invalid)
            }
            _ => Err(Invalid)
        } }
    }

}

add : U64, U64 -> U64
add = |n, amount| if n >= 999 - amount { 999 } else { n + amount }

valid : Inn.State -> Bool
valid = |state| state.day > 0 and state.day <= 366 and state.turns <= 3 and
    state.coins <= 999 and state.wood <= 999 and state.herbs <= 999 and state.renown <= 999

portable : Inn.State -> Bool
portable = |state| {
    if !valid(state) { Bool.False }
    else {
        repair = if state.repaired { 1.U64 } else { 0 }
        story = if state.story_done { 1.U64 } else { 0 }
        today = repair * 2 + story
        repair + story <= 3 - state.turns and state.renown >= today and state.renown <= (state.day - 1) * 3 + today
    }
}

small_decimal : Str -> Try(U64, [Invalid])
small_decimal = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 3 or !List.all(bytes, |byte| byte >= 48 and byte <= 57) {
        Err(Invalid)
    } else {
        n = List.fold(bytes, 0.U64, |acc, byte| acc * 10 + U8.to_u64(byte - 48))
        if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
    }
}
