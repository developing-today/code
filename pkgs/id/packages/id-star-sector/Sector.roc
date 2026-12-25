## Deterministic ship trading between three fictional ports.
Sector := {}.{
    Port := [Hub, Mine, Garden].{}
    Goods := [Ore, Food].{}
    State := { port : Port, credits : U64, fuel : U64, ore : U64, food : U64 }.{}
    Action := [Jump(Port), Purchase({ goods : Goods, units : U64 }), Offload({ goods : Goods, units : U64 }), Refill(U64)].{}
    Voyage := { state : State, completed : Bool }.{}
    Ledger := { voyage : Voyage, moves : U64, jumps : U64, purchases : U64, sales : U64,
        fuel_bought : U64, fuel_burned : U64, goods_spent : U64, goods_earned : U64, fuel_spent : U64 }.{}
    ReplayFailure := [Rejected({ index : U64, cause : Failure }), TooLong].{}
    Margin := [Profit(U64), Loss(U64), Even].{}
    Preview := { arriving : State, after_sale : State, spent : U64, earned : U64, fuel_used : U64, replacement_cost : U64, margin : Margin }.{}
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

    ## Quote an exact order, flight, and sale without mutating the input.
    ## Margin includes advisory fuel replacement priced at the departure port;
    ## the resulting ship has not bought any replacement fuel.
    preview : State, Port, Goods, U64 -> Try(Preview, Failure)
    preview = |state, dest, goods, units| match buy(state, goods, units) {
        Err(reason) => Err(reason)
        Ok(purchased) => match travel(purchased, dest) {
            Err(reason) => Err(reason)
            Ok(arriving) => match sell(arriving, goods, units) {
                Err(reason) => Err(reason)
                Ok(after_sale) => {
                    spent = state.credits - purchased.credits
                    earned = after_sale.credits - arriving.credits
                    fuel_used = purchased.fuel - arriving.fuel
                    replacement_cost = fuel_used * fuel_price(state.port)
                    cost = spent + replacement_cost
                    margin = if earned > cost { Margin.Profit(earned - cost) }
                        else if earned < cost { Margin.Loss(cost - earned) } else { Margin.Even }
                    Ok({ arriving, after_sale, spent, earned, fuel_used, replacement_cost, margin })
                }
            }
        }
    }

    Opportunity := { destination : Port, goods : Goods, units : U64, profit : U64, plan : Preview }.{}

    ## One best positive-margin plan per port/good pair, in Hub, Mine,
    ## Garden order (ore before food). Ties prefer fewer units.
    opportunities : State -> Try(List(Opportunity), Failure)
    opportunities = |state| {
        if !valid(state) { Err(Failure.BadState) }
        else {
            ports = [Port.Hub, Port.Mine, Port.Garden]
            Ok(List.fold(ports, [], |known, destination| {
                if distance(state.port, destination) == 0 { known }
                else { List.fold([Goods.Ore, Goods.Food], known, |results, goods| {
                    match best_order(state, destination, goods) {
                        Err(_) => results
                        Ok(order) => List.append(results, order)
                    }
                }) }
            }))
        }
    }

    ## Starter goal: return to Hub with at least eighty credits.
    milestone : State -> Bool
    milestone = |state| valid(state) and distance(state.port, Port.Hub) == 0 and state.credits >= 80

    ## Reconstruct a local voyage from its departure, not from claimed balances.
    ## Indices in rejected results are zero-based. Refused actions never replay.
    replay : List(Action) -> Try(Voyage, ReplayFailure)
    replay = |actions| match replay_ledger(actions) {
        Err(reason) => Err(reason)
        Ok(ledger) => Ok(ledger.voyage)
    }

    ## Totals are derived from the same verified actions as replay.
    replay_ledger : List(Action) -> Try(Ledger, ReplayFailure)
    replay_ledger = |actions| {
        if List.len(actions) > 256 { Err(ReplayFailure.TooLong) }
        else {
            initial : Ledger
            initial = { voyage: { state: start({}), completed: Bool.False }, moves: 0, jumps: 0, purchases: 0,
                sales: 0, fuel_bought: 0, fuel_burned: 0, goods_spent: 0, goods_earned: 0, fuel_spent: 0 }
            List.fold_with_index(actions, Ok(initial), |acc, action, index| match acc {
                Err(reason) => Err(reason)
                Ok(ledger) => match perform(ledger.voyage.state, action) {
                    Err(cause) => Err(ReplayFailure.Rejected({ index, cause }))
                    Ok(state) => Ok(account(ledger, action, state))
                }
            })
        }
    }

}

best_order : Sector.State, Sector.Port, Sector.Goods -> Try(Sector.Opportunity, [NoProfit])
best_order = |state, destination, goods| {
    List.fold([1.U64, 2, 3, 4, 5, 6], Err(NoProfit), |best, units| match Sector.preview(state, destination, goods, units) {
        Err(_) => best
        Ok(plan) => match plan.margin {
            Sector.Margin.Profit(profit) => match best {
                Ok(old) => if profit > old.profit { Ok({ destination, goods, units, profit, plan }) } else { best }
                Err(_) => Ok({ destination, goods, units, profit, plan })
            }
            _ => best
        }
    })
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

account : Sector.Ledger, Sector.Action, Sector.State -> Sector.Ledger
account = |ledger, action, state| {
    before = ledger.voyage.state
    next : Sector.Ledger
    next = { ..ledger, voyage: { state, completed: ledger.voyage.completed or Sector.milestone(state) },
        moves: ledger.moves + 1 }
    match action {
        Sector.Action.Jump(_) => { ..next, jumps: next.jumps + 1, fuel_burned: next.fuel_burned + before.fuel - state.fuel }
        Sector.Action.Purchase(_) => { ..next, purchases: next.purchases + 1,
            goods_spent: next.goods_spent + before.credits - state.credits }
        Sector.Action.Offload(_) => { ..next, sales: next.sales + 1,
            goods_earned: next.goods_earned + state.credits - before.credits }
        Sector.Action.Refill(_) => { ..next, fuel_bought: next.fuel_bought + state.fuel - before.fuel,
            fuel_spent: next.fuel_spent + before.credits - state.credits }
    }
}
