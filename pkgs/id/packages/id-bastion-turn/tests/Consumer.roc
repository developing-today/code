import game.Bastion

Consumer := {}.{}

north : Bastion.Order
north = Bastion.Order.Step(Bastion.Direction.North)

east : Bastion.Order
east = Bastion.Order.Step(Bastion.Direction.East)

south : Bastion.Order
south = Bastion.Order.Step(Bastion.Direction.South)

west : Bastion.Order
west = Bastion.Order.Step(Bastion.Direction.West)

run : Bastion.Mission, List(Bastion.Order) -> Try(Bastion.State, Bastion.Failure)
run = |mission, orders| List.fold(orders, Ok(Bastion.start(mission)), |acc, command| match acc {
    Ok(state) => Bastion.play(state, command)
    Err(reason) => Err(reason)
})

expect {
    start = Bastion.start(Bastion.Mission.Canal)
    Bastion.next_flood(start) == [1] and match (Bastion.play(start, east), Bastion.play(start, west),
        Bastion.play(start, Bastion.Order.Seal), Bastion.play(start, south)) {
        (Err(Bastion.Failure.Flooded), Err(Bastion.Failure.Outside), Err(Bastion.Failure.NoValve), Ok(next)) =>
            start.turn == 0 and next.turn == 1 and next.cell == 4
        _ => Bool.False
    }
}

expect match run(Bastion.Mission.Canal, [south, east]) {
    Err(Bastion.Failure.Obstructed) => Bool.True
    _ => Bool.False
}

expect match run(Bastion.Mission.Canal, [south, Bastion.Order.Seal, Bastion.Order.Seal]) {
    Err(Bastion.Failure.NoValve) => Bool.True
    _ => Bool.False
}

expect match run(Bastion.Mission.Canal, [south, Bastion.Order.Seal, north, Bastion.Order.Wait,
    east, Bastion.Order.Wait, east, south, Bastion.Order.Seal, north, west, west]) {
    Ok(state) => state.turn == 12 and match (Bastion.phase(state), Bastion.play(state, south)) {
        (Bastion.Phase.Evacuated, Err(Bastion.Failure.Finished)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match run(Bastion.Mission.Relay, [north, Bastion.Order.Seal, south, Bastion.Order.Wait,
    east, Bastion.Order.Wait, east, north, Bastion.Order.Seal, south, east]) {
    Ok(state) => state.turn == 11 and state.cell == 15 and match Bastion.phase(state) {
        Bastion.Phase.Evacuated => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match run(Bastion.Mission.Relay, List.repeat(Bastion.Order.Wait, 13)) {
    Ok(state) => match (Bastion.phase(state), Bastion.play(state, north)) {
        (Bastion.Phase.OutOfTime, Err(Bastion.Failure.Finished)) => state.turn == 13 and !state.first and !state.second
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Bastion.replay(Bastion.Mission.Canal, []) {
    Ok(state) => state.cell == 0 and state.turn == 0 and !state.first and !state.second
    _ => Bool.False
}

expect match (Bastion.replay(Bastion.Mission.Canal, [south, east, Bastion.Order.Seal]),
    Bastion.replay(Bastion.Mission.Canal, [east, south]),
    Bastion.replay(Bastion.Mission.Relay, List.repeat(Bastion.Order.Wait, 14))) {
    (Err(Bastion.ReplayFailure.Rejected({ ordinal: 2, reason: Bastion.Failure.Obstructed })),
     Err(Bastion.ReplayFailure.Rejected({ ordinal: 1, reason: Bastion.Failure.Flooded })),
     Err(Bastion.ReplayFailure.TooLong)) => Bool.True
    _ => Bool.False
}

expect {
    route = [north, Bastion.Order.Seal, south, Bastion.Order.Wait,
        east, Bastion.Order.Wait, east, north, Bastion.Order.Seal, south, east]
    match (Bastion.replay(Bastion.Mission.Relay, route),
        Bastion.replay(Bastion.Mission.Relay, List.append(route, Bastion.Order.Wait))) {
        (Ok(done), Err(Bastion.ReplayFailure.Rejected({ ordinal: 12, reason: Bastion.Failure.Finished }))) =>
            match Bastion.phase(done) {
                Bastion.Phase.Evacuated => done.turn == 11 and done.first and done.second
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect match Bastion.replay(Bastion.Mission.Relay, List.repeat(Bastion.Order.Wait, 13)) {
    Ok(done) => match Bastion.phase(done) {
        Bastion.Phase.OutOfTime => done.turn == 13
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Bastion.replay(Bastion.Mission.Tidegate, [south, Bastion.Order.Seal, Bastion.Order.Wait, west,
    south, Bastion.Order.Seal, Bastion.Order.Wait, south, Bastion.Order.Wait, west, west]) {
    Ok(state) => state.turn == 11 and state.cell == 12 and match Bastion.phase(state) {
        Bastion.Phase.Evacuated => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Bastion.replay(Bastion.Mission.Tidegate, [south, Bastion.Order.Seal, Bastion.Order.Wait, west,
    south, Bastion.Order.Seal]) {
    Ok(state) => Bastion.next_flood(state) == [9,14] and match (Bastion.play(state, west), Bastion.play(state, south)) {
        (Err(Bastion.Failure.Flooded), Err(Bastion.Failure.Flooded)) => state.turn == 6
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Bastion.legal(Bastion.start(Bastion.Mission.Canal)) {
    [Bastion.Order.Step(Bastion.Direction.South), Bastion.Order.Wait] => Bool.True
    _ => Bool.False
}

expect match Bastion.replay(Bastion.Mission.Tidegate, [south, Bastion.Order.Seal, Bastion.Order.Wait, west,
    south, Bastion.Order.Seal]) {
    Ok(state) => match Bastion.legal(state) {
        [Bastion.Order.Step(Bastion.Direction.North), Bastion.Order.Wait] => state.turn == 6
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Bastion.replay(Bastion.Mission.Canal, List.repeat(Bastion.Order.Wait, 14)) {
    Ok(late) => List.len(Bastion.legal(late)) == 0
    _ => Bool.False
}

expect List.all([Bastion.Mission.Canal, Bastion.Mission.Relay, Bastion.Mission.Tidegate], |mission|
    match Bastion.route(Bastion.start(mission)) {
        Ok(orders) => match Bastion.replay(mission, orders) {
            Ok(done) => match Bastion.phase(done) {
                Bastion.Phase.Evacuated => List.len(orders) == done.turn and done.turn <= Bastion.layout(mission).limit
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    })

expect {
    start = Bastion.start(Bastion.Mission.Relay)
    near_exit = { ..start, cell: 14, turn: 12, first: Bool.True, second: Bool.True }
    match (Bastion.route(near_exit), Bastion.route({ ..near_exit, cell: 15 }),
        Bastion.route({ ..near_exit, second: Bool.False }), Bastion.route({ ..start, cell: 16 })) {
        (Ok([Bastion.Order.Step(Bastion.Direction.East)]), Ok([]),
            Err(Bastion.RouteFailure.NoRoute), Err(Bastion.RouteFailure.InvalidState)) => Bool.True
        _ => Bool.False
    }
}
