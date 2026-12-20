## Deterministic ship trading between three fictional ports.
Sector := {}.{
    Port := [Hub, Mine, Garden].{}
    Goods := [Ore, Food].{}
    State := { port : Port, credits : U64, fuel : U64, ore : U64, food : U64 }.{}
    Action := [Jump(Port), Purchase({ goods : Goods, units : U64 }), Offload({ goods : Goods, units : U64 }), Refill(U64)].{}
    Voyage := { state : State, completed : Bool }.{}
    ReplayFailure := [Rejected({ index : U64, cause : Failure }), TooLong].{}
    Quote := { buy : U64, sell : U64 }.{}
    Failure := [BadState, BadQuantity, SamePort, LowFuel, LowCredits, HoldFull, NotAboard, TankFull, CreditLimit].{}

    start : {} -> State
    start = |_| { port: Port.Hub, credits: 30, fuel: 8, ore: 0, food: 0 }

    quote : Port, Goods -> Quote
    quote = |port, goods| match (port, goods) {
        (Port.Hub, Goods.Ore) => { buy: 6, sell: 5 }
        (Port.Hub, Goods.Food) => { buy: 7, sell: 6 }
        (Port.Mine, Goods.Ore) => { buy: 3, sell: 2 }
        (Port.Mine, Goods.Food) => { buy: 9, sell: 8 }
        (Port.Garden, Goods.Ore) => { buy: 10, sell: 8 }
        (Port.Garden, Goods.Food) => { buy: 2, sell: 1 }
    }

    distance : Port, Port -> U64
    distance = |origin, dest| match (origin, dest) {
        (Port.Hub, Port.Hub) | (Port.Mine, Port.Mine) | (Port.Garden, Port.Garden) => 0
        (Port.Mine, Port.Garden) | (Port.Garden, Port.Mine) => 3
        _ => 2
    }

    fuel_price : Port -> U64
    fuel_price = |port| match port {
        Port.Hub => 1
        Port.Mine => 3
        Port.Garden => 2
    }

    travel : State, Port -> Try(State, Failure)
    travel = |state, dest| {
        cost = distance(state.port, dest)
        if !valid(state) { Err(Failure.BadState) }
        else if cost == 0 { Err(Failure.SamePort) }
        else if state.fuel < cost { Err(Failure.LowFuel) }
        else { Ok({ ..state, port: dest, fuel: state.fuel - cost }) }
    }

    buy : State, Goods, U64 -> Try(State, Failure)
    buy = |state, goods, units| {
        if !valid(state) { Err(Failure.BadState) }
        else if units == 0 or units > 6 { Err(Failure.BadQuantity) }
        else if state.ore + state.food + units > 6 { Err(Failure.HoldFull) }
        else {
            price = quote(state.port, goods)
            cost = price.buy * units
            if cost > state.credits { Err(Failure.LowCredits) }
            else {
                paid : State
                paid = { ..state, credits: state.credits - cost }
                Ok(cargo(paid, goods, aboard(state, goods) + units))
            }
        }
    }

    sell : State, Goods, U64 -> Try(State, Failure)
    sell = |state, goods, units| {
        if !valid(state) { Err(Failure.BadState) }
        else if units == 0 or units > 6 { Err(Failure.BadQuantity) }
        else if aboard(state, goods) < units { Err(Failure.NotAboard) }
        else {
            price = quote(state.port, goods)
            payment = price.sell * units
            if state.credits + payment > 1000000 { Err(Failure.CreditLimit) }
            else {
                credited : State
                credited = { ..state, credits: state.credits + payment }
                Ok(cargo(credited, goods, aboard(state, goods) - units))
            }
        }
    }

    refuel : State, U64 -> Try(State, Failure)
    refuel = |state, units| {
        if !valid(state) { Err(Failure.BadState) }
        else if units == 0 or units > 9 { Err(Failure.BadQuantity) }
        else if state.fuel + units > 9 { Err(Failure.TankFull) }
        else {
            cost = fuel_price(state.port) * units
            if cost > state.credits { Err(Failure.LowCredits) }
            else { Ok({ ..state, credits: state.credits - cost, fuel: state.fuel + units }) }
        }
    }

    ## Starter goal: return to Hub with at least eighty credits.
    milestone : State -> Bool
    milestone = |state| valid(state) and distance(state.port, Port.Hub) == 0 and state.credits >= 80

    ## Reconstruct a local voyage from its departure, not from claimed balances.
    ## Indices in rejected results are zero-based. Refused actions never replay.
    replay : List(Action) -> Try(Voyage, ReplayFailure)
    replay = |actions| {
        if List.len(actions) > 256 { Err(ReplayFailure.TooLong) }
        else {
            steps = List.map_with_index(actions, |action, index| { action, index })
            initial : Voyage
            initial = { state: start({}), completed: Bool.False }
            List.fold(steps, Ok(initial), |acc, step| match acc {
                Err(reason) => Err(reason)
                Ok(voyage) => match perform(voyage.state, step.action) {
                    Err(cause) => Err(ReplayFailure.Rejected({ index: step.index, cause }))
                    Ok(state) => Ok({ state, completed: voyage.completed or milestone(state) })
                }
            })
        }
    }

}

valid : Sector.State -> Bool
valid = |state| state.credits <= 1000000 and state.fuel <= 9 and
    state.ore <= 6 and state.food <= 6 and state.ore + state.food <= 6

aboard : Sector.State, Sector.Goods -> U64
aboard = |state, goods| match goods {
    Sector.Goods.Ore => state.ore
    Sector.Goods.Food => state.food
}

cargo : Sector.State, Sector.Goods, U64 -> Sector.State
cargo = |state, goods, units| match goods {
    Sector.Goods.Ore => { ..state, ore: units }
    Sector.Goods.Food => { ..state, food: units }
}

perform : Sector.State, Sector.Action -> Try(Sector.State, Sector.Failure)
perform = |state, action| match action {
    Sector.Action.Jump(port) => Sector.travel(state, port)
    Sector.Action.Purchase(order) => Sector.buy(state, order.goods, order.units)
    Sector.Action.Offload(order) => Sector.sell(state, order.goods, order.units)
    Sector.Action.Refill(units) => Sector.refuel(state, units)
}
