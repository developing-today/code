import skill.Roster

RosterConsumer := {}.{}

dash : Roster.Spec
dash = { id: "dash", capacity: 2, delay: 3 }

shield : Roster.Spec
shield = { id: "shield", capacity: 1, delay: 5 }

expect match Roster.start([]) {
    Ok(state) => List.len(state.slots) == 0
    _ => Bool.False
}

expect match (Roster.start([dash, dash]), Roster.start([{ ..dash, id: " dash" }]),
    Roster.start([{ ..dash, delay: 0 }]), Roster.start(List.repeat(dash, 17))) {
    (Err(Roster.Failure.DuplicateId), Err(Roster.Failure.BadSpec),
     Err(Roster.Failure.BadSpec), Err(Roster.Failure.TooMany)) => Bool.True
    _ => Bool.False
}

expect match Roster.start([dash, shield]) {
    Ok(state) => match Roster.spend(state, "dash") {
        Ok(next) => match (Roster.status(next, "dash"), Roster.status(next, "shield")) {
            (Ok(a), Ok(b)) => a.ready == 1 and a.remaining == 3 and b.ready == 1 and b.remaining == 0
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Roster.start([dash, shield]) {
    Ok(state) => match Roster.spend(state, "shield") {
        Ok(next) => match (Roster.spend(next, "shield"), Roster.spend(next, "unknown")) {
            (Err(Roster.Failure.NoCharge), Err(Roster.Failure.UnknownAbility)) => Bool.True
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Roster.start([dash, shield]) {
    Ok(state) => match Roster.spend(state, "shield") {
        Ok(one) => match Roster.spend(one, "dash") {
            Ok(two) => match Roster.advance(two, 3) {
                Ok(next) => match (Roster.status(next, "dash"), Roster.status(next, "shield")) {
                    (Ok(a), Ok(b)) => a.ready == 2 and a.remaining == 0 and b.ready == 0 and b.remaining == 2
                        and List.map(next.slots, |slot| slot.id) == ["dash", "shield"]
                    _ => Bool.False
                }
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Roster.start([shield]) {
    Ok(state) => match Roster.spend(state, "shield") {
        Ok(empty) => match Roster.advance(empty, 18446744073709551615) {
            Ok(next) => match Roster.status(next, "shield") {
                Ok(charge) => charge.ready == 1 and charge.remaining == 0
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Roster.start([dash, shield]) {
    Ok(state) => match Roster.spend_batch(state, ["dash", "shield", "dash"]) {
        Ok(next) => match (Roster.status(next, "dash"), Roster.status(next, "shield")) {
            (Ok(a), Ok(b)) => a.ready == 0 and a.remaining == 3 and b.ready == 0 and b.remaining == 5
                and List.map(next.slots, |slot| slot.id) == ["dash", "shield"]
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Roster.start([dash, shield]) {
    Ok(state) => match (Roster.spend_batch(state, ["dash", "shield", "shield", "unknown"]),
        Roster.status(state, "dash"), Roster.spend_batch(state, ["dash", "unknown"])) {
        (Err(Roster.Failure.NoCharge), Ok(a), Err(Roster.Failure.UnknownAbility)) =>
            a.ready == 2 and a.remaining == 0
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Roster.start([dash]) {
    Ok(state) => match (Roster.spend_batch(state, []), Roster.spend_batch(state, List.repeat("dash", 17))) {
        (Ok(same), Err(Roster.Failure.TooMany)) => match Roster.status(same, "dash") {
            Ok(a) => a.ready == 2 and a.remaining == 0
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}
