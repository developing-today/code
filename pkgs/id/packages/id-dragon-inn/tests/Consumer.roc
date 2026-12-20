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
