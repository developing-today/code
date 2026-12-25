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

    ## Canonical portable local state, not a score proof.
    snapshot : State -> Try(Str, [Invalid])
    snapshot = |state| if portable(state) {
        level = if state.bellows { "2" } else if state.kiln { "1" } else { "0" }
        numbers = [state.ore, state.wood, state.fuel, state.ingots, state.total, state.ticks]
        Ok(Str.join_with(List.append(List.prepend(List.map(numbers, |n| U64.to_str(n)), "EE1"), level), ":"))
    } else { Err(Invalid) }

    restore : Str -> Try(State, [Invalid])
    restore = |token| {
        if List.len(Str.to_utf8(token)) > 64 { Err(Invalid) }
        else { match Str.split_on(token, ":") {
            ["EE1", ore, wood, fuel_text, ingots, total, ticks, level] => {
                match (decimal(ore), decimal(wood), decimal(fuel_text), decimal(ingots), decimal(total), decimal(ticks)) {
                    (Ok(o), Ok(w), Ok(f), Ok(i), Ok(t), Ok(k)) => {
                        if level != "0" and level != "1" and level != "2" { Err(Invalid) }
                        else {
                            state : State
                            state = { ore: o, wood: w, fuel: f, ingots: i, total: t, ticks: k, kiln: level != "0", bellows: level == "2" }
                            if portable(state) { Ok(state) } else { Err(Invalid) }
                        }
                    }
                    _ => Err(Invalid)
                }
            }
            _ => Err(Invalid)
        } }
    }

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

portable : Engine.State -> Bool
portable = |state| {
    if state.ore > 999 or state.wood > 999 or state.fuel > 999 or state.ingots > 999 or state.total > 1003 {
        Bool.False
    } else if state.bellows {
        state.kiln and state.total == state.ingots + 4 and state.ticks >= 4 + (state.ingots + 1) / 2
    } else {
        state.total == state.ingots and state.ticks >= state.total and (state.kiln or state.total == 0)
    }
}

decimal : Str -> Try(U64, [Invalid])
decimal = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 { Err(Invalid) }
    else {
        parsed = List.fold(bytes, Ok(0.U64), |acc, byte| match acc {
            Err(_) => Err(Invalid)
            Ok(n) => {
                if byte < 48 or byte > 57 { Err(Invalid) }
                else {
                    digit = U8.to_u64(byte - 48)
                    if n > (18446744073709551615 - digit) / 10 { Err(Invalid) }
                    else { Ok(n * 10 + digit) }
                }
            }
        })
        match parsed {
            Err(_) => Err(Invalid)
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
        }
    }
}
