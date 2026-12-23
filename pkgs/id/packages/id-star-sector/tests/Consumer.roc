import sector.Sector

Consumer := {}.{}

start = Sector.start({})
mine = Sector.travel(start, Sector.Port.Mine) ?? start
ore = Sector.buy(mine, Sector.Goods.Ore, 6) ?? start
garden = Sector.travel(ore, Sector.Port.Garden) ?? start
ore_sold = Sector.sell(garden, Sector.Goods.Ore, 6) ?? start
food = Sector.buy(ore_sold, Sector.Goods.Food, 6) ?? start
home = Sector.travel(food, Sector.Port.Hub) ?? start
done = Sector.sell(home, Sector.Goods.Food, 6) ?? start

expect start.credits == 30 and start.fuel == 8 and !Sector.milestone(start)
expect Sector.distance(Sector.Port.Mine, Sector.Port.Garden) == 3
expect Sector.distance(Sector.Port.Garden, Sector.Port.Mine) == 3
expect mine.fuel == 6 and mine.credits == 30
expect ore.ore == 6 and ore.credits == 12
expect garden.ore == 6 and garden.fuel == 3
expect ore_sold.ore == 0 and ore_sold.credits == 60
expect food.food == 6 and food.credits == 48
expect home.fuel == 1 and home.food == 6 and !Sector.milestone(home)
expect done.credits == 84 and done.food == 0 and Sector.milestone(done)
expect (Sector.refuel(done, 8) ?? start).fuel == 9 and (Sector.refuel(done, 8) ?? start).credits == 76
expect match Sector.travel(start, Sector.Port.Hub) {
    Err(Sector.Failure.SamePort) => Bool.True
    _ => Bool.False
}
expect match Sector.travel(home, Sector.Port.Mine) {
    Err(Sector.Failure.LowFuel) => Bool.True
    _ => Bool.False
}
expect match Sector.buy(ore, Sector.Goods.Food, 1) {
    Err(Sector.Failure.HoldFull) => Bool.True
    _ => Bool.False
}
expect match Sector.buy(start, Sector.Goods.Ore, 6) {
    Err(Sector.Failure.LowCredits) => Bool.True
    _ => Bool.False
}
expect match Sector.sell(mine, Sector.Goods.Ore, 1) {
    Err(Sector.Failure.NotAboard) => Bool.True
    _ => Bool.False
}
expect match Sector.buy(start, Sector.Goods.Ore, 0) {
    Err(Sector.Failure.BadQuantity) => Bool.True
    _ => Bool.False
}
expect match Sector.refuel(start, 2) {
    Err(Sector.Failure.TankFull) => Bool.True
    _ => Bool.False
}
expect {
    rich : Sector.State
    rich = { ..garden, credits: 1000000 }
    match Sector.sell(rich, Sector.Goods.Ore, 1) {
        Err(Sector.Failure.CreditLimit) => Bool.True
        _ => Bool.False
    }
}
expect {
    invalid : Sector.State
    invalid = { ..start, ore: 18446744073709551615 }
    match Sector.buy(invalid, Sector.Goods.Food, 1) {
        Err(Sector.Failure.BadState) => Bool.True
        _ => Bool.False
    }
}

route : List(Sector.Action)
route = [
    Sector.Action.Jump(Sector.Port.Mine),
    Sector.Action.Purchase({ goods: Sector.Goods.Ore, units: 6 }),
    Sector.Action.Jump(Sector.Port.Garden),
    Sector.Action.Offload({ goods: Sector.Goods.Ore, units: 6 }),
    Sector.Action.Purchase({ goods: Sector.Goods.Food, units: 6 }),
    Sector.Action.Jump(Sector.Port.Hub),
    Sector.Action.Offload({ goods: Sector.Goods.Food, units: 6 }),
]
empty : Sector.Voyage
empty = { state: start, completed: Bool.False }

expect (Sector.replay([]) ?? empty).state.credits == 30
expect !(Sector.replay(List.take_first(route, 6)) ?? empty).completed
expect (Sector.replay(route) ?? empty).completed
expect {
    voyage = Sector.replay(route) ?? empty
    voyage.state.credits == 84 and voyage.state.fuel == 1 and voyage.state.ore == 0 and voyage.state.food == 0
}
expect {
    voyage = Sector.replay(List.append(route, Sector.Action.Refill(8))) ?? empty
    voyage.completed and voyage.state.credits == 76 and voyage.state.fuel == 9
}
expect match Sector.replay(List.repeat(Sector.Action.Refill(1), 257)) {
    Err(Sector.ReplayFailure.TooLong) => Bool.True
    _ => Bool.False
}
expect match Sector.replay([Sector.Action.Jump(Sector.Port.Hub)]) {
    Err(Sector.ReplayFailure.Rejected(rejected)) => rejected.index == 0
    _ => Bool.False
}
expect match Sector.replay(List.append(List.take_first(route, 6), Sector.Action.Jump(Sector.Port.Mine))) {
    Err(Sector.ReplayFailure.Rejected(rejected)) => match rejected.cause {
        Sector.Failure.LowFuel => rejected.index == 6
        _ => Bool.False
    }
    _ => Bool.False
}
expect match Sector.replay(List.append(route, Sector.Action.Offload({ goods: Sector.Goods.Food, units: 1 }))) {
    Err(Sector.ReplayFailure.Rejected(rejected)) => match rejected.cause {
        Sector.Failure.NotAboard => rejected.index == 7
        _ => Bool.False
    }
    _ => Bool.False
}
expect {
    one = Sector.replay(route) ?? empty
    two = Sector.replay(route) ?? empty
    one.completed and two.completed and one.state.credits == two.state.credits and one.state.fuel == two.state.fuel
}

expect match Sector.preview(mine, Sector.Port.Garden, Sector.Goods.Ore, 6) {
    Ok(plan) => plan.spent == 18 and plan.earned == 48 and plan.fuel_used == 3 and plan.replacement_cost == 9
    _ => Bool.False
}
expect match Sector.preview(mine, Sector.Port.Garden, Sector.Goods.Ore, 6) {
    Ok(plan) => plan.arriving.ore == garden.ore and plan.arriving.fuel == garden.fuel and
        plan.after_sale.credits == ore_sold.credits and plan.after_sale.ore == ore_sold.ore
    _ => Bool.False
}
expect match Sector.preview(mine, Sector.Port.Garden, Sector.Goods.Ore, 6) {
    Ok(plan) => match plan.margin {
        Sector.Margin.Profit(amount) => amount == 21
        _ => Bool.False
    }
    _ => Bool.False
}
expect match Sector.preview(start, Sector.Port.Garden, Sector.Goods.Food, 1) {
    Ok(plan) => match plan.margin {
        Sector.Margin.Loss(amount) => amount == 8
        _ => Bool.False
    }
    _ => Bool.False
}
expect match Sector.preview(mine, Sector.Port.Hub, Sector.Goods.Ore, 3) {
    Ok(plan) => match plan.margin {
        Sector.Margin.Even => plan.replacement_cost == 6
        _ => Bool.False
    }
    _ => Bool.False
}
expect match Sector.preview(start, Sector.Port.Mine, Sector.Goods.Ore, 6) {
    Err(Sector.Failure.LowCredits) => Bool.True
    _ => Bool.False
}
expect match Sector.preview(ore, Sector.Port.Garden, Sector.Goods.Food, 1) {
    Err(Sector.Failure.HoldFull) => Bool.True
    _ => Bool.False
}
expect match Sector.preview(home, Sector.Port.Mine, Sector.Goods.Ore, 1) {
    Err(Sector.Failure.HoldFull) => Bool.True
    _ => Bool.False
}
expect match Sector.preview(done, Sector.Port.Mine, Sector.Goods.Ore, 1) {
    Err(Sector.Failure.LowFuel) => Bool.True
    _ => Bool.False
}
expect match Sector.preview(mine, Sector.Port.Mine, Sector.Goods.Ore, 1) {
    Err(Sector.Failure.SamePort) => Bool.True
    _ => Bool.False
}
