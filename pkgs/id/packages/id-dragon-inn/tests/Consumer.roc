import inn.Inn

Consumer := {}.{}

start = Inn.start({})
foraged = Inn.act(start, Inn.Action.Forage) ?? start
repaired = Inn.act(foraged, Inn.Action.Repair) ?? start
evening = Inn.act(repaired, Inn.Action.Story) ?? start
tomorrow = Inn.tomorrow(evening) ?? start
batch = Inn.act(tomorrow, Inn.Action.Batch) ?? start
again = Inn.act(batch, Inn.Action.Forage) ?? start
cellar = Inn.act(again, Inn.Action.Repair) ?? start

expect start.day == 1 and start.turns == 3 and start.coins == 3 and !Inn.cellar_open(start)
expect foraged.wood == 2 and foraged.herbs == 1 and foraged.turns == 2
expect repaired.wood == 0 and repaired.coins == 6 and repaired.renown == 2 and repaired.repaired
expect evening.coins == 4 and evening.renown == 3 and evening.turns == 0 and evening.story_done
expect !Inn.cellar_open(evening)
expect tomorrow.day == 2 and tomorrow.turns == 3 and !tomorrow.repaired and !tomorrow.story_done
expect tomorrow.renown == 3 and tomorrow.herbs == 1 and tomorrow.coins == 4
expect batch.coins == 8 and batch.herbs == 0 and batch.turns == 2
expect cellar.coins == 11 and cellar.renown == 5 and cellar.turns == 0 and Inn.cellar_open(cellar)
expect match Inn.act(start, Inn.Action.Repair) {
    Err(Inn.Failure.NeedWood) => Bool.True
    _ => Bool.False
}
expect match Inn.act(start, Inn.Action.Batch) {
    Err(Inn.Failure.NeedHerbs) => Bool.True
    _ => Bool.False
}
expect match Inn.act(repaired, Inn.Action.Repair) {
    Err(Inn.Failure.AlreadyToday) => Bool.True
    _ => Bool.False
}
expect match Inn.act(evening, Inn.Action.Forage) {
    Err(Inn.Failure.NoTurns) => Bool.True
    _ => Bool.False
}
expect match Inn.tomorrow(foraged) {
    Err(Inn.Failure.TurnsRemain) => Bool.True
    _ => Bool.False
}
expect {
    poor : Inn.State
    poor = { ..start, coins: 1 }
    match Inn.act(poor, Inn.Action.Story) {
        Err(Inn.Failure.NeedCoins) => Bool.True
        _ => Bool.False
    }
}
expect {
    full : Inn.State
    full = { ..start, wood: 998, herbs: 999 }
    next = Inn.act(full, Inn.Action.Forage) ?? start
    next.wood == 999 and next.herbs == 999 and next.turns == 2
}
expect {
    final : Inn.State
    final = { ..evening, day: 366 }
    match Inn.tomorrow(final) {
        Err(Inn.Failure.FinalDay) => Bool.True
        _ => Bool.False
    }
}
expect {
    invalid : Inn.State
    invalid = { ..start, day: 0 }
    match Inn.act(invalid, Inn.Action.Forage) {
        Err(Inn.Failure.BadState) => Bool.True
        _ => Bool.False
    }
}

invalid_save : Str -> Bool
invalid_save = |token| match Inn.restore(token) {
    Err(_) => Bool.True
    Ok(_) => Bool.False
}

expect (Inn.snapshot(start) ?? "") == "DI1:1:3:3:0:0:0:0"
expect (Inn.snapshot(evening) ?? "") == "DI1:1:0:4:0:1:3:3"
expect (Inn.snapshot(tomorrow) ?? "") == "DI1:2:3:4:0:1:3:0"
expect (Inn.snapshot(cellar) ?? "") == "DI1:2:0:11:0:1:5:1"
expect {
    state = Inn.restore("DI1:2:0:11:0:1:5:1") ?? start
    Inn.cellar_open(state) and state.repaired and !state.story_done and state.turns == 0
}
expect {
    state = Inn.restore("DI1:1:1:6:0:1:2:1") ?? start
    match Inn.act(state, Inn.Action.Repair) {
        Err(Inn.Failure.AlreadyToday) => Bool.True
        _ => Bool.False
    }
}
expect {
    state = Inn.restore("DI1:1:0:4:0:1:3:3") ?? start
    next = Inn.tomorrow(state) ?? start
    (Inn.snapshot(next) ?? "") == "DI1:2:3:4:0:1:3:0"
}
expect invalid_save("DI2:1:3:3:0:0:0:0") and invalid_save("DI1:00:3:3:0:0:0:0")
expect invalid_save("DI1:1:4:3:0:0:0:0") and invalid_save("DI1:367:3:3:0:0:0:0")
expect invalid_save("DI1:2:3:3:0:0:0:1") and invalid_save("DI1:1:0:3:0:0:4:3")
expect invalid_save("DI1:1:0:3:0:0:0:4") and invalid_save("DI1:1:0:1000:0:0:0:0")
expect match Inn.snapshot({ ..start, repaired: Bool.True }) {
    Err(_) => Bool.True
    Ok(_) => Bool.False
}

day_three = Inn.tomorrow(cellar) ?? start
first_stock = Inn.act(day_three, Inn.Action.Forage) ?? start
stocked = Inn.act(first_stock, Inn.Action.Forage) ?? start

expect Inn.quote_order(Inn.Order.Provisions).coins == 7
expect Inn.quote_order(Inn.Order.Preserves).herbs == 2
expect Inn.quote_order(Inn.Order.Crates).wood == 3
expect match Inn.dispatch_order(foraged, Inn.Order.Provisions) {
    Err(Inn.OrderFailure.CellarLocked) => Bool.True
    _ => Bool.False
}
expect match Inn.dispatch_order(cellar, Inn.Order.Crates) {
    Err(Inn.OrderFailure.NoTurns) => Bool.True
    _ => Bool.False
}
expect match Inn.dispatch_order(day_three, Inn.Order.Crates) {
    Err(Inn.OrderFailure.NotEnoughStock) => Bool.True
    _ => Bool.False
}
expect {
    sent = Inn.dispatch_order(stocked, Inn.Order.Provisions) ?? start
    sent.turns == 0 and sent.wood == 2 and sent.herbs == 2 and sent.coins == 18 and sent.renown == 5
}
expect {
    sent = Inn.dispatch_order(stocked, Inn.Order.Preserves) ?? start
    sent.turns == 0 and sent.wood == 4 and sent.herbs == 1 and sent.coins == 20 and Inn.cellar_open(sent)
}
expect {
    sent = Inn.dispatch_order(stocked, Inn.Order.Crates) ?? start
    (Inn.snapshot(sent) ?? "") == "DI1:3:0:17:1:3:5:0"
}
expect {
    rich : Inn.State
    rich = { ..stocked, coins: 995 }
    match Inn.dispatch_order(rich, Inn.Order.Crates) {
        Err(Inn.OrderFailure.CoinLimit) => Bool.True
        _ => Bool.False
    }
}
