import skill.Cooldown

Consumer := {}.{}

expect match Cooldown.start(3, 5) {
    Ok(state) => state.ready == 3 and state.remaining == 0
    _ => Bool.False
}

expect match (Cooldown.start(0, 3), Cooldown.start(65, 3), Cooldown.start(1, 0), Cooldown.start(1, 1000001)) {
    (Err(Cooldown.Failure.BadState), Err(Cooldown.Failure.BadState),
     Err(Cooldown.Failure.BadState), Err(Cooldown.Failure.BadState)) => Bool.True
    _ => Bool.False
}

empty : Cooldown.State
empty = { capacity: 3, delay: 5, ready: 0, remaining: 5 }

expect match Cooldown.spend(empty) {
    Err(Cooldown.Failure.NoCharge) => Bool.True
    _ => Bool.False
}

expect {
    recharging : Cooldown.State
    recharging = { ..empty, ready: 1, remaining: 2 }
    match Cooldown.spend(recharging) {
        Ok(state) => state.ready == 0 and state.remaining == 2
        _ => Bool.False
    }
}

expect match Cooldown.advance(empty, 4) {
    Ok(state) => state.ready == 0 and state.remaining == 1
    _ => Bool.False
}

expect match Cooldown.advance(empty, 12) {
    Ok(state) => state.ready == 2 and state.remaining == 3
    _ => Bool.False
}

expect match Cooldown.advance(empty, 18446744073709551615) {
    Ok(state) => state.ready == 3 and state.remaining == 0
    _ => Bool.False
}

expect {
    malformed : Cooldown.State
    malformed = { ..empty, remaining: 0 }
    match (Cooldown.advance(malformed, 1), Cooldown.spend(malformed)) {
        (Err(Cooldown.Failure.BadState), Err(Cooldown.Failure.BadState)) => Bool.True
        _ => Bool.False
    }
}
