import sector.Sector

LedgerConsumer := {}.{}

route : List(Sector.Action)
route = [
    Sector.Action.Jump(Sector.Port.Mine),
    Sector.Action.Purchase({ goods: Sector.Goods.Ore, units: 6 }),
    Sector.Action.Jump(Sector.Port.Garden),
    Sector.Action.Offload({ goods: Sector.Goods.Ore, units: 6 }),
    Sector.Action.Purchase({ goods: Sector.Goods.Food, units: 6 }),
    Sector.Action.Jump(Sector.Port.Hub),
    Sector.Action.Offload({ goods: Sector.Goods.Food, units: 6 }),
    Sector.Action.Refill(8),
]

expect match Sector.replay_ledger(route) {
    Ok(ledger) => ledger.moves == 8 and ledger.jumps == 3 and ledger.purchases == 2 and ledger.sales == 2 and
        ledger.fuel_burned == 7 and ledger.fuel_bought == 8 and ledger.goods_spent == 30 and
        ledger.goods_earned == 84 and ledger.fuel_spent == 8 and ledger.voyage.completed
    _ => Bool.False
}

expect match (Sector.replay_ledger(route), Sector.replay(route)) {
    (Ok(ledger), Ok(voyage)) => {
        opening = Sector.start({})
        opening.credits + ledger.goods_earned - ledger.goods_spent - ledger.fuel_spent == voyage.state.credits and
            opening.fuel + ledger.fuel_bought - ledger.fuel_burned == voyage.state.fuel and
            voyage.state.credits == 76 and voyage.state.fuel == 9 and ledger.voyage.state.credits == voyage.state.credits
    }
    _ => Bool.False
}

expect match Sector.replay_ledger([]) {
    Ok(ledger) => ledger.moves == 0 and ledger.fuel_burned == 0 and ledger.goods_spent == 0 and
        ledger.goods_earned == 0 and ledger.fuel_spent == 0 and !ledger.voyage.completed
    _ => Bool.False
}

expect match (Sector.replay_ledger(List.repeat(Sector.Action.Refill(1), 257)),
    Sector.replay_ledger(List.append(route, Sector.Action.Refill(1)))) {
    (Err(Sector.ReplayFailure.TooLong), Err(Sector.ReplayFailure.Rejected(rejection))) => match rejection.cause {
        Sector.Failure.TankFull => rejection.index == 8
        _ => Bool.False
    }
    _ => Bool.False
}
