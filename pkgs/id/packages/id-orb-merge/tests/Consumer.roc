import orb.Contact

Consumer := {}.{}

at : U64, U64, U64, U64 -> Contact.Orb
at = |id, tier, x, y| { id, tier, x, y }

expect match Contact.resolve([at(1, 1, 0, 0), at(2, 1, 80, 0)]) {
    Ok(Contact.Step.Collision(turn)) => turn.result.id == 1 and turn.removed == 2 and
        turn.result.tier == 2 and turn.result.x == 40 and turn.points == 4 and List.len(turn.orbs) == 1
    _ => Bool.False
}

expect match (Contact.resolve([at(1, 1, 0, 0), at(2, 1, 48, 64)]),
    Contact.resolve([at(1, 1, 0, 0), at(2, 1, 48, 65)])) {
    (Ok(Contact.Step.Collision(turn)), Ok(Contact.Step.Idle)) => turn.result.x == 24 and turn.result.y == 32
    _ => Bool.False
}

expect match Contact.resolve([at(1, 1, 0, 0), at(2, 1, 81, 0)]) {
    Ok(Contact.Step.Idle) => Bool.True
    _ => Bool.False
}

expect match Contact.resolve([at(1, 1, 0, 0), at(2, 2, 0, 0), at(3, 10, 0, 0), at(4, 10, 0, 0)]) {
    Ok(Contact.Step.Idle) => Bool.True
    _ => Bool.False
}

expect match Contact.resolve([at(1, 1, 0, 0), at(2, 1, 79, 0), at(3, 1, 2, 0), at(4, 2, 40, 0)]) {
    Ok(Contact.Step.Collision(turn)) => turn.kept == 1 and turn.removed == 2 and turn.result.x == 39 and
        List.map(turn.orbs, |body| body.id) == [1, 3, 4] and
        List.map(turn.orbs, |body| body.tier) == [2, 1, 2]
    _ => Bool.False
}

expect match Contact.resolve([at(1, 1, 500, 0), at(2, 1, 5, 0), at(3, 1, 0, 0)]) {
    Ok(Contact.Step.Collision(turn)) => turn.kept == 2 and turn.removed == 3
    _ => Bool.False
}

expect match (Contact.resolve([at(2, 1, 0, 0), at(2, 1, 0, 0)]),
    Contact.resolve([at(2, 1, 0, 0), at(1, 1, 0, 0)])) {
    (Err(Contact.Failure.NonCanonicalOrder(1)), Err(Contact.Failure.NonCanonicalOrder(1))) => Bool.True
    _ => Bool.False
}

expect match (Contact.resolve([at(0, 1, 0, 0)]), Contact.resolve([at(1, 0, 0, 0)]),
    Contact.resolve([at(1, 11, 0, 0)]), Contact.resolve([at(1, 1, 65536, 0)]),
    Contact.resolve(List.repeat(at(1, 1, 0, 0), 65))) {
    (Err(Contact.Failure.BadOrb(0)), Err(Contact.Failure.BadOrb(0)),
        Err(Contact.Failure.BadOrb(0)), Err(Contact.Failure.BadOrb(0)), Err(Contact.Failure.TooMany)) => Bool.True
    _ => Bool.False
}

expect match (Contact.resolve([at(1, 9, 65535, 65535), at(2, 9, 65535, 65534)]),
    Contact.resolve([at(1, 9, 65535, 65535), at(2, 9, 0, 0)])) {
    (Ok(Contact.Step.Collision(turn)), Ok(Contact.Step.Idle)) =>
        turn.result.tier == 10 and turn.result.x == 65535 and turn.result.y == 65534
    _ => Bool.False
}

expect {
    full = List.map_with_index(List.repeat(0.U64, 64), |_, i| at(i + 1, 1, i * 100, 0))
    match (Contact.resolve([]), Contact.resolve(full), Contact.radius(0), Contact.radius(10)) {
        (Ok(Contact.Step.Idle), Ok(Contact.Step.Idle), Err(BadTier), Ok(360)) => Bool.True
        _ => Bool.False
    }
}
