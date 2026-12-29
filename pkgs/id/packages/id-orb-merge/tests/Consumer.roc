import orb.Contact
import orb.Drop
import orb.Game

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

arena : Drop.Arena
arena = { width: 500, height: 500 }

piece : U64, U64, U64 -> Drop.Piece
piece = |id, tier, x| { id, tier, x }

expect match (Drop.land(arena, [], piece(1, 1, 0)), Drop.land(arena, [], piece(2, 1, 500))) {
    (Ok(left), Ok(right)) => left.orb.x == 40 and right.orb.x == 460 and left.orb.y == 460 and right.orb.y == 460
    _ => Bool.False
}

expect match Drop.land(arena, [at(1, 1, 100, 460)], piece(2, 1, 100)) {
    Ok(landing) => match (landing.support, Contact.resolve(landing.orbs)) {
        (Drop.Support.Stack(1), Ok(Contact.Step.Collision(turn))) =>
            landing.orb.y == 380 and turn.result.y == 420 and turn.result.tier == 2
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Drop.land(arena, [at(1, 1, 100, 460)], piece(2, 1, 145)) {
    Ok(landing) => match Contact.resolve(landing.orbs) {
        Ok(Contact.Step.Collision(_)) => landing.orb.y == 394
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Drop.land(arena, [at(1, 1, 100, 460)], piece(2, 1, 180)) {
    Ok(landing) => match landing.support {
        Drop.Support.Floor => landing.orb.y == 460
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Drop.land({ width: 60, height: 500 }, [], piece(1, 1, 40)),
    Drop.land(arena, [], piece(1, 11, 40)), Drop.land(arena, [], piece(0, 1, 40))) {
    (Err(Drop.Failure.BadArena), Err(Drop.Failure.BadPiece), Err(Drop.Failure.BadPiece)) => Bool.True
    _ => Bool.False
}

expect match Drop.land(arena, [at(1, 1, 100, 42)], piece(2, 1, 100)) {
    Err(Drop.Failure.TopOut) => Bool.True
    _ => Bool.False
}

expect match (Drop.land(arena, [at(1, 1, 20, 460)], piece(2, 1, 100)),
    Drop.land(arena, [at(1, 1, 100, 460)], piece(1, 1, 100)),
    Drop.land(arena, [at(2, 1, 100, 460), at(1, 1, 200, 460)], piece(3, 1, 100))) {
    (Err(Drop.Failure.Outside(1)), Err(Drop.Failure.BadPiece),
        Err(Drop.Failure.BadStack(Contact.Failure.NonCanonicalOrder(1)))) => Bool.True
    _ => Bool.False
}

expect match Drop.land(arena, [at(1, 1, 60, 460), at(2, 1, 140, 460)], piece(3, 1, 100)) {
    Ok(landing) => match landing.support {
        Drop.Support.Stack(1) => landing.orb.y == 391
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    full = List.map_with_index(List.repeat(0.U64, 64), |_, i| at(i + 1, 1, 100, 400))
    match Drop.land(arena, full, piece(65, 1, 100)) {
        Err(Drop.Failure.Full) => Bool.True
        _ => Bool.False
    }
}

expect {
    initial = Game.new(2)
    Game.preview(initial) == [2, 2, 3] and List.len(initial.orbs) == 0 and initial.turns == 0
}

expect match Game.play(Game.new(2), 200) {
    Ok(first) => match (first.outcome, Game.play(first.state, 200)) {
        (Game.Outcome.Placed, Ok(second)) => match (second.outcome, List.get(second.state.orbs, 0)) {
            (Game.Outcome.Joined(3), Ok(orb)) => orb.id == 1 and orb.y == 790 and second.state.points == 9 and
                second.state.turns == 2 and List.len(second.state.orbs) == 1 and List.get(Game.preview(second.state), 0) == Ok(3)
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Game.play(Game.new(2), 0) {
    Ok(first) => match Game.play(first.state, 165) {
        Ok(second) => match (second.outcome, List.get(second.state.orbs, 0)) {
            (Game.Outcome.Joined(3), Ok(orb)) => orb.x == 110 and orb.y == 828
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    state = Game.new(2)
    match (Game.play(state, 801), Game.play(state, 800)) {
        (Err(Game.Failure.BadColumn), Ok(valid)) => Game.preview(state) == [2, 2, 3] and
            valid.state.turns == 1 and List.map(valid.state.orbs, |orb| orb.x) == [745]
        _ => Bool.False
    }
}

expect {
    fresh = Game.new(2)
    stacked : Game.State
    stacked = { ..fresh, turns: 1, orbs: [at(1, 1, 200, 40)] }
    match Game.play(stacked, 200) {
        Ok(blocked) => match (blocked.outcome, Game.play(blocked.state, 400)) {
            (Game.Outcome.Blocked, Err(Game.Failure.Ended)) =>
                blocked.state.over and blocked.state.turns == stacked.turns and blocked.state.seed == stacked.seed and
                List.map(blocked.state.orbs, |orb| (orb.id, orb.x, orb.y)) == [(1, 200, 40)] and
                List.len(Game.preview(blocked.state)) == 0
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    fresh = Game.new(2)
    almost : Game.State
    almost = { ..fresh, turns: 255 }
    match Game.play(almost, 400) {
        Ok(last) => match Game.play(last.state, 400) {
            Err(Game.Failure.TurnLimit) => List.len(Game.preview(almost)) == 1 and List.len(Game.preview(last.state)) == 0
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    fresh = Game.new(2)
    bad : Game.State
    bad = { ..fresh, points: 101, turns: 1 }
    match Game.play(bad, 100) {
        Err(Game.Failure.BadState) => Bool.True
        _ => Bool.False
    }
}

expect {
    huge = Game.new(18446744073709551615)
    reduced = Game.new(18446744073709551615 - (18446744073709551615 / 65521) * 65521)
    Game.preview(huge) == Game.preview(reduced) and huge.seed == reduced.seed
}

play_three : U64 -> Try(Game.State, Game.Failure)
play_three = |seed| List.fold([100.U64, 400, 600], Ok(Game.new(seed)), |state, x| match state {
    Err(reason) => Err(reason)
    Ok(before) => match Game.play(before, x) {
        Ok(turn) => Ok(turn.state)
        Err(reason) => Err(reason)
    }
})

expect match (play_three(17), play_three(17)) {
    (Ok(a), Ok(b)) => a.turns == 3 and a.seed == b.seed and a.points == b.points and Game.preview(a) == Game.preview(b) and
        List.map(a.orbs, |orb| (orb.id, orb.tier, orb.x, orb.y)) == List.map(b.orbs, |orb| (orb.id, orb.tier, orb.x, orb.y))
    _ => Bool.False
}
