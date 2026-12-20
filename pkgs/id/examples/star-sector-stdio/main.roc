app [program] {
    pf: platform "../roc-stdio/platform.roc",
    sector: "../../packages/id-star-sector/package.roc",
}

import sector.Sector

Model : { state : Sector.State, completed : Bool, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| { state: Sector.start({}), completed: Bool.False, reply: "Return to hub with 80 credits. Type help to see commands." }

port_name : Sector.Port -> Str
port_name = |port| match port {
    Sector.Port.Hub => "hub"
    Sector.Port.Mine => "mine"
    Sector.Port.Garden => "garden"
}

read_port : Str -> Try(Sector.Port, [Invalid])
read_port = |word| match word {
    "hub" => Ok(Sector.Port.Hub)
    "mine" => Ok(Sector.Port.Mine)
    "garden" => Ok(Sector.Port.Garden)
    _ => Err(Invalid)
}

read_goods : Str -> Try(Sector.Goods, [Invalid])
read_goods = |word| match word {
    "ore" => Ok(Sector.Goods.Ore)
    "food" => Ok(Sector.Goods.Food)
    _ => Err(Invalid)
}

read_amount : Str -> Try(U64, [Invalid])
read_amount = |word| match Str.to_utf8(word) {
    [b] => if b >= 49 and b <= 57 { Ok(U8.to_u64(b - 48)) } else { Err(Invalid) }
    _ => Err(Invalid)
}

update : Model, Str -> Model
update = |model, raw| {
    state = model.state
    match List.keep_if(Str.split_on(Str.trim(raw), " "), |w| w != "") {
        ["help"] => { ..model, reply: "go <hub|mine|garden>; buy/sell <ore|food> <units>; fuel <units>; market; routes; restart; quit." }
        ["market"] => { ..model, reply: "Market quotes shown above. First price is buy, second is sell." }
        ["routes"] => { ..model, reply: "Route numbers show fuel needed from this port. Zero is your current port." }
        ["look"] => { ..model, reply: "Current ship." }
        ["restart"] => init(0)
        ["quit"] => { ..model, reply: "BYE star-sector" }
        ["go", word] => match read_port(word) {
            Ok(dest) => apply(model, Sector.travel(state, dest), "ARRIVED")
            Err(_) => { ..model, reply: "ERROR select hub, mine, or garden." }
        }
        ["fuel", value] => match read_amount(value) {
            Ok(units) => apply(model, Sector.refuel(state, units), "REFUELED")
            Err(_) => { ..model, reply: "ERROR enter units 1 through 9." }
        }
        ["buy", word, value] => match (read_goods(word), read_amount(value)) {
            (Ok(goods), Ok(units)) => apply(model, Sector.buy(state, goods, units), "BOUGHT")
            _ => { ..model, reply: "ERROR enter buy ore/food and units 1 through 6." }
        }
        ["sell", word, value] => match (read_goods(word), read_amount(value)) {
            (Ok(goods), Ok(units)) => apply(model, Sector.sell(state, goods, units), "SOLD")
            _ => { ..model, reply: "ERROR enter sell ore/food and units 1 through 6." }
        }
        [] => model
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

apply : Model, Try(Sector.State, Sector.Failure), Str -> Model
apply = |model, result, reply| match result {
    Ok(state) => { state, completed: model.completed or Sector.milestone(state), reply }
    Err(reason) => {
        message = match reason {
            Sector.Failure.BadState => "ERROR invalid ship state."
            Sector.Failure.BadQuantity => "ERROR units outside bounds."
            Sector.Failure.SamePort => "Already docked there."
            Sector.Failure.LowFuel => "Not enough fuel."
            Sector.Failure.LowCredits => "Not enough credits."
            Sector.Failure.HoldFull => "Cargo hold is full."
            Sector.Failure.NotAboard => "Not enough cargo aboard."
            Sector.Failure.TankFull => "Fuel would exceed tank capacity."
            Sector.Failure.CreditLimit => "Sale would exceed the credit cap."
        }
        { ..model, reply: message }
    }
}

view : Model -> Str
view = |model| {
    state = model.state
    port = state.port
    milestone = if model.completed { "complete" } else { "open" }
    ship = Str.join_with(["credits=", U64.to_str(state.credits), " fuel=", U64.to_str(state.fuel),
        "/9 ore=", U64.to_str(state.ore), " food=", U64.to_str(state.food), " hold=",
        U64.to_str(state.ore + state.food), "/6"], "")
    ore = Sector.quote(port, Sector.Goods.Ore)
    food = Sector.quote(port, Sector.Goods.Food)
    quotes = Str.join_with(["MARKET ore=", U64.to_str(ore.buy), "/", U64.to_str(ore.sell),
        " food=", U64.to_str(food.buy), "/", U64.to_str(food.sell), " fuel=", U64.to_str(Sector.fuel_price(port))], "")
    routes = Str.join_with(["ROUTES hub=", U64.to_str(Sector.distance(port, Sector.Port.Hub)), " mine=",
        U64.to_str(Sector.distance(port, Sector.Port.Mine)), " garden=", U64.to_str(Sector.distance(port, Sector.Port.Garden))], "")
    header = Str.join_with(["STAR SECTOR ", port_name(port), " milestone=", milestone], "")
    Str.join_with([header, ship, quotes, routes, model.reply], "\n")
}
