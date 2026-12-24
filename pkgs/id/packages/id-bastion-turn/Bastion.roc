Bastion := {}.{
    Mission := [Canal, Relay, Tidegate].{}
    Direction := [North, East, South, West].{}
    Order := [Step(Direction), Wait, Seal].{}
    Phase := [Active, Evacuated, OutOfTime].{}
    Failure := [Outside, Obstructed, Flooded, NoValve, Finished].{}
    State := { mission : Mission, cell : U64, turn : U64, first : Bool, second : Bool }.{}
    Layout := { entrance : U64, exit : U64, firstValve : U64, secondValve : U64, walls : List(U64), limit : U64 }.{}

    layout : Mission -> Layout
    layout = |mission| match mission {
        Mission.Canal => { entrance: 0, exit: 0, firstValve: 4, secondValve: 6, walls: [5, 9, 13], limit: 14 }
        Mission.Relay => { entrance: 12, exit: 15, firstValve: 8, secondValve: 10, walls: [5, 9, 11], limit: 13 }
        Mission.Tidegate => { entrance: 3, exit: 12, firstValve: 7, secondValve: 10, walls: [2, 5, 8, 11], limit: 12 }
    }

    start : Mission -> State
    start = |mission| { mission, cell: layout(mission).entrance, turn: 0, first: Bool.False, second: Bool.False }

    phase : State -> Phase
    phase = |state| {
        config = layout(state.mission)
        if state.first and state.second and state.cell == config.exit { Phase.Evacuated }
        else if state.turn >= config.limit { Phase.OutOfTime }
        else { Phase.Active }
    }

    flood : Mission, U64 -> List(U64)
    flood = |mission, turn| match (mission, turn % 3) {
        (Mission.Canal, 0) => [2]
        (Mission.Canal, 1) => [1]
        (Mission.Relay, 0) => [14]
        (Mission.Relay, 1) => [13]
        (Mission.Tidegate, 0) => [6, 13]
        (Mission.Tidegate, 1) => [9, 14]
        (Mission.Tidegate, 2) => [13]
        _ => []
    }

    next_flood : State -> List(U64)
    next_flood = |state| flood(state.mission, (state.turn % 3) + 1)

    play : State, Order -> Try(State, Failure)
    play = |state, order| match phase(state) {
        Phase.Active => {
            config = layout(state.mission)
            proposed = match order {
                Order.Wait => Ok(state)
                Order.Step(direction) => match move(state.cell, direction) {
                    Err(reason) => Err(reason)
                    Ok(cell) => if List.any(config.walls, |wall| wall == cell) { Err(Failure.Obstructed) }
                        else { Ok({ ..state, cell }) }
                }
                Order.Seal => if state.cell == config.firstValve and !state.first {
                    Ok({ ..state, first: Bool.True })
                } else if state.cell == config.secondValve and !state.second {
                    Ok({ ..state, second: Bool.True })
                } else { Err(Failure.NoValve) }
            }
            match proposed {
                Err(reason) => Err(reason)
                Ok(next) => {
                    if List.any(next_flood(state), |cell| cell == next.cell) { Err(Failure.Flooded) }
                    else { Ok({ ..next, turn: state.turn + 1 }) }
                }
            }
        }
        _ => Err(Failure.Finished)
    }
    ## Accepted next orders in a stable display order, without changing
    ## the supplied state or consuming a turn.
    legal : State -> List(Order)
    legal = |state| {
        orders = [Order.Step(Direction.North), Order.Step(Direction.East), Order.Step(Direction.South),
            Order.Step(Direction.West), Order.Wait, Order.Seal]
        List.keep_if(orders, |order| match play(state, order) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        })
    }

    RouteFailure := [InvalidState, NoRoute].{}

    ## Return one shortest rescue plan inside the remaining practice turns.
    ## At a shared depth keep the first path for each cell and valve mask.
    route : State -> Try(List(Order), RouteFailure)
    route = |state| {
        config = layout(state.mission)
        if state.cell >= 16 or state.turn > config.limit or
            List.any(config.walls, |wall| wall == state.cell) {
            Err(RouteFailure.InvalidState)
        } else { match phase(state) {
            Phase.Evacuated => Ok([])
            Phase.OutOfTime => Err(RouteFailure.NoRoute)
            Phase.Active => {
                initial : RouteLayer
                initial = { frontier: [{ snapshot: state, orders: [] }], solution: Err(RouteFailure.NoRoute) }
                final = List.fold(List.repeat(Bool.True, config.limit - state.turn), initial, |layer, _|
                    match layer.solution {
                        Ok(_) => layer
                        Err(_) => expand_layer(layer.frontier)
                    })
                final.solution
            }
        } }
    }

    ReplayFailure := [TooLong, Rejected({ ordinal : U64, reason : Failure })].{}

    ## Rebuild an accepted run without exposing partial state on failure.
    replay : Mission, List(Order) -> Try(State, ReplayFailure)
    replay = |mission, orders| {
        if List.len(orders) > layout(mission).limit { Err(ReplayFailure.TooLong) }
        else { List.fold_with_index(orders, Ok(start(mission)), |prior, order, index| match prior {
            Err(reason) => Err(reason)
            Ok(state) => match play(state, order) {
                Ok(next) => Ok(next)
                Err(reason) => Err(ReplayFailure.Rejected({ ordinal: index + 1, reason }))
            }
        }) }
    }

}

move : U64, Bastion.Direction -> Try(U64, Bastion.Failure)
move = |cell, direction| {
    if cell >= 16 { Err(Bastion.Failure.Outside) }
    else { match direction {
        Bastion.Direction.North => if cell >= 4 { Ok(cell - 4) } else { Err(Bastion.Failure.Outside) }
        Bastion.Direction.East => if cell % 4 < 3 { Ok(cell + 1) } else { Err(Bastion.Failure.Outside) }
        Bastion.Direction.South => if cell < 12 { Ok(cell + 4) } else { Err(Bastion.Failure.Outside) }
        Bastion.Direction.West => if cell % 4 > 0 { Ok(cell - 1) } else { Err(Bastion.Failure.Outside) }
    } }
}

RouteNode := { snapshot : Bastion.State, orders : List(Bastion.Order) }.{}
RouteLayer := { frontier : List(RouteNode), solution : Try(List(Bastion.Order), Bastion.RouteFailure) }.{}

expand_layer : List(RouteNode) -> RouteLayer
expand_layer = |frontier| {
    empty : RouteLayer
    empty = { frontier: [], solution: Err(Bastion.RouteFailure.NoRoute) }
    List.fold(frontier, empty, |layer, entry|
        List.fold(Bastion.legal(entry.snapshot), layer, |next, order| match next.solution {
            Ok(_) => next
            Err(_) => match Bastion.play(entry.snapshot, order) {
                Err(_) => next
                Ok(snapshot) => {
                    orders = List.append(entry.orders, order)
                    match Bastion.phase(snapshot) {
                        Bastion.Phase.Evacuated => { ..next, solution: Ok(orders) }
                        Bastion.Phase.OutOfTime => next
                        Bastion.Phase.Active => {
                            seen = List.any(next.frontier, |other| other.snapshot.cell == snapshot.cell and
                                other.snapshot.first == snapshot.first and other.snapshot.second == snapshot.second)
                            if seen { next }
                            else { { ..next, frontier: List.append(next.frontier, { snapshot, orders }) } }
                        }
                    }
                }
            }
        })
    )
}
