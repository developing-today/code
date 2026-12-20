## Pure turn-based workshop with bounded production and no wall clock.
Engine := {}.{
    State := { ore : U64, wood : U64, fuel : U64, ingots : U64, total : U64, ticks : U64, kiln : Bool, bellows : Bool }.{}
    Failure := [BadDuration, InsufficientOre, InsufficientWood, NeedKiln, NeedIngots, AlreadyBuilt].{}

    start : {} -> State
    start = |_| { ore: 0, wood: 0, fuel: 0, ingots: 0, total: 0, ticks: 0, kiln: Bool.False, bellows: Bool.False }

    gather : State -> State
    gather = |state| { ..state, ore: add(state.ore, 3, 999), wood: add(state.wood, 2, 999) }

    fuel : State -> Try(State, Failure)
    fuel = |state| {
        if state.wood == 0 { Err(Failure.InsufficientWood) }
        else { Ok({ ..state, wood: state.wood - 1, fuel: add(state.fuel, 4, 999) }) }
    }

    build_kiln : State -> Try(State, Failure)
    build_kiln = |state| {
        if state.kiln { Err(Failure.AlreadyBuilt) }
        else if state.ore < 6 { Err(Failure.InsufficientOre) }
        else if state.wood < 4 { Err(Failure.InsufficientWood) }
        else { Ok({ ..state, ore: state.ore - 6, wood: state.wood - 4, kiln: Bool.True }) }
    }

    build_bellows : State -> Try(State, Failure)
    build_bellows = |state| {
        if !state.kiln { Err(Failure.NeedKiln) }
        else if state.bellows { Err(Failure.AlreadyBuilt) }
        else if state.ingots < 4 { Err(Failure.NeedIngots) }
        else { Ok({ ..state, ingots: state.ingots - 4, bellows: Bool.True }) }
    }

    advance : State, U64 -> Try(State, Failure)
    advance = |state, ticks| {
        if ticks == 0 or ticks > 60 { Err(Failure.BadDuration) }
        else { Ok(List.fold(List.repeat(0.U8, ticks), state, |current, _| tick(current))) }
    }

    milestone : State -> Bool
    milestone = |state| state.total >= 20
}

add : U64, U64, U64 -> U64
add = |n, delta, ceiling| {
    if n >= ceiling - delta { ceiling } else { n + delta }
}

tick : Engine.State -> Engine.State
tick = |state| {
    ticks = add(state.ticks, 1, 18446744073709551615)
    if !state.kiln or state.fuel == 0 or state.ore == 0 or state.ingots >= 999 { { ..state, ticks } }
    else {
        rate = if state.bellows and state.ore >= 2 and state.ingots <= 997 { 2 } else { 1 }
        { ..state, ticks, ore: state.ore - rate, fuel: state.fuel - 1,
            ingots: add(state.ingots, rate, 999), total: add(state.total, rate, 18446744073709551615) }
    }
}
