import sector.Sector

OpportunityConsumer := {}.{}

start : Sector.State
start = Sector.start({})

at_mine : Sector.State
at_mine = { ..start, port: Sector.Port.Mine, fuel: 6 }

expect match Sector.opportunities(start) {
    Ok([first, second]) => match (first.destination, first.goods, second.destination, second.goods) {
        (Sector.Port.Mine, Sector.Goods.Food, Sector.Port.Garden, Sector.Goods.Ore) =>
            first.units == 4 and first.profit == 2 and second.units == 5 and second.profit == 8
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Sector.opportunities(at_mine) {
    Ok([hub, garden]) => match (hub.destination, hub.goods, garden.destination, garden.goods) {
        (Sector.Port.Hub, Sector.Goods.Ore, Sector.Port.Garden, Sector.Goods.Ore) =>
            hub.units == 6 and hub.profit == 6 and garden.units == 6 and garden.profit == 21 and
            garden.plan.after_sale.credits == 60 and garden.plan.after_sale.fuel == 3
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Sector.opportunities({ ..at_mine, ore: 2, food: 1, fuel: 2 }) {
    Ok([]) => Bool.True
    _ => Bool.False
}

expect match Sector.opportunities({ ..at_mine, ore: 2, food: 1 }) {
    Ok([garden]) => match garden.destination {
        Sector.Port.Garden => garden.units == 3 and garden.profit == 6 and garden.plan.after_sale.ore == 2 and
            garden.plan.after_sale.food == 1 and garden.plan.after_sale.credits == 45
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Sector.opportunities({ ..start, credits: 5 }), Sector.opportunities({ ..start, fuel: 10 }),
    Sector.opportunities({ ..at_mine, credits: 1000000 })) {
    (Ok([]), Err(Sector.Failure.BadState), Ok([])) => Bool.True
    _ => Bool.False
}
