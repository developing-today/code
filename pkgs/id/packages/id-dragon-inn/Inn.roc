## Deterministic daily-turn loop for rebuilding a fictional inn.
Inn := {}.{
    State := { day : U64, turns : U64, coins : U64, wood : U64, herbs : U64, renown : U64, repaired : Bool, story_done : Bool }.{}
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
}

add : U64, U64 -> U64
add = |n, amount| if n >= 999 - amount { 999 } else { n + amount }

valid : Inn.State -> Bool
valid = |state| state.day > 0 and state.day <= 366 and state.turns <= 3 and
    state.coins <= 999 and state.wood <= 999 and state.herbs <= 999 and state.renown <= 999
