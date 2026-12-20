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
