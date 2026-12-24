app [program] {
    pf: platform "../roc-stdio/platform.roc",
    widgets: "../../packages/id-ui-widgets/package.roc",
    sector: "../../packages/id-star-sector/package.roc",
}

import sector.Sector
import widgets.Meter
import widgets.TradeReview

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Ignores the host `U64` seed/mode code in `init`, bounds `SS1` checkpoints to
## 2307 UTF-8 bytes / 256 actions, and emits escape-free plain text from `view`.

Staged : { dest : Sector.Port, goods : Sector.Goods, units : U64, word : Str, review : TradeReview.Review }
Model : { state : Sector.State, completed : Bool, history : List(Str), pending : List(Staged), reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |_| { state: Sector.start({}), completed: Bool.False, history: [], pending: [], reply: "Return to hub with 80 credits. Type help to see commands." }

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
        ["help"] => { ..model, reply: "go <hub|mine|garden>; buy/sell <ore|food> <units>; fuel <units>; quote <port> <goods> <units>; trade <port> <goods> <units>; review <port> <goods> <units>; confirm; cancel; market; routes; deals; gauges; ledger; audit <SS1 token>; save; load <SS1 token>; undo; restart; quit." }
        ["market"] => { ..model, reply: "Market quotes shown above. First price is buy, second is sell." }
        ["routes"] => { ..model, reply: "Route numbers show fuel needed from this port. Zero is your current port." }
        ["deals"] => { ..model, reply: describe_deals(state) }
        ["gauges"] => { ..model, reply: describe_gauges(state) }
        ["ledger"] => match ledger_codes(model.history) {
            Ok(ledger) => { ..model, reply: describe_ledger("LEDGER", ledger) }
            Err(_) => { ..model, reply: "ERROR invalid voyage history." }
        }
        ["audit", token] => match token_history(token) {
            Err(_) => { ..model, reply: "ERROR invalid SS1 checkpoint." }
            Ok(history) => match ledger_codes(history) {
                Ok(ledger) => { ..model, reply: describe_ledger("AUDIT", ledger) }
                Err(_) => { ..model, reply: "ERROR invalid SS1 checkpoint." }
            }
        }
        ["look"] => { ..model, reply: "Current ship." }
        ["save"] => { ..model, reply: save(model.history) }
        ["undo"] => undo(model)
        ["load", token] => match load(token) {
            Err(_) => { ..model, reply: "ERROR invalid SS1 checkpoint." }
            Ok(next) => { ..next, reply: "LOADED SS1" }
        }
        ["restart"] => init(0)
        ["quit"] => { ..model, reply: "BYE star-sector" }
        ["go", word] => match read_port(word) {
            Ok(dest) => apply(model, Sector.travel(state, dest), "ARRIVED", Str.join_with(["j", word], ":"))
            Err(_) => { ..model, reply: "ERROR select hub, mine, or garden." }
        }
        ["fuel", value] => match read_amount(value) {
            Ok(units) => apply(model, Sector.refuel(state, units), "REFUELED", Str.join_with(["r", value], ":"))
            Err(_) => { ..model, reply: "ERROR enter units 1 through 9." }
        }
        ["quote", destination, word, value] => match (read_port(destination), read_goods(word), read_amount(value)) {
            (Ok(dest), Ok(goods), Ok(units)) => match Sector.preview(state, dest, goods, units) {
                Ok(plan) => { ..model, reply: describe_quote(plan) }
                Err(reason) => apply(model, Err(reason), "", "")
            }
            _ => { ..model, reply: "ERROR enter quote <port> <ore|food> <units>." }
        }
        ["review", destination, word, value] => match (read_port(destination), read_goods(word), read_amount(value)) {
            (Ok(dest), Ok(goods), Ok(units)) => stage_trade(model, dest, goods, units, word)
            _ => { ..model, pending: [], reply: "ERROR enter review <port> <ore|food> <units>." }
        }
        ["confirm"] => confirm_trade(model)
        ["cancel"] => { ..model, pending: [], reply: "Trade review cleared." }
        ["trade", destination, word, value] => match (read_port(destination), read_goods(word), read_amount(value)) {
            (Ok(dest), Ok(goods), Ok(units)) => trade(model, dest, goods, units, word)
            _ => { ..model, reply: "ERROR enter trade <port> <ore|food> <units>." }
        }
        ["buy", word, value] => match (read_goods(word), read_amount(value)) {
            (Ok(goods), Ok(units)) => apply(model, Sector.buy(state, goods, units), "BOUGHT", Str.join_with(["b", word, value], ":"))
            _ => { ..model, reply: "ERROR enter buy ore/food and units 1 through 6." }
        }
        ["sell", word, value] => match (read_goods(word), read_amount(value)) {
            (Ok(goods), Ok(units)) => apply(model, Sector.sell(state, goods, units), "SOLD", Str.join_with(["s", word, value], ":"))
            _ => { ..model, reply: "ERROR enter sell ore/food and units 1 through 6." }
        }
        [] => model
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

terms : Model, Sector.Port, Str, U64, Sector.Preview -> TradeReview.Offer
terms = |model, dest, word, units, plan| {
    label = Str.join_with([port_name(model.state.port), port_name(dest), word, U64.to_str(units)], ":")
    { trade_id: label, revision: List.len(model.history),
        give: [{ item: "credits", units: plan.spent }, { item: "fuel", units: plan.fuel_used }],
        receive: [{ item: "credits", units: plan.earned }] }
}

stage_trade : Model, Sector.Port, Sector.Goods, U64, Str -> Model
stage_trade = |model, dest, goods, units, word| {
    cleared = { ..model, pending: [] }
    if List.len(model.history) > 253 { { ..cleared, reply: "Trade needs three voyage slots. Undo or restart." } }
    else { match Sector.preview(model.state, dest, goods, units) {
        Err(reason) => apply(cleared, Err(reason), "", "")
        Ok(plan) => match TradeReview.review(terms(model, dest, word, units, plan)) {
            Err(_) => { ..cleared, reply: "ERROR unavailable trade review." }
            Ok(review) => {
                proposal : Staged
                proposal = { dest, goods, units, word, review }
                { ..model, pending: [proposal],
                    reply: Str.join_with(["REVIEW ", U64.to_str(units), " ", word, " to ", port_name(dest),
                        ": ", describe_quote(plan), "; type confirm or cancel."], "") }
            }
        }
    } }
}

confirm_trade : Model -> Model
confirm_trade = |model| {
    cleared = { ..model, pending: [] }
    match List.get(model.pending, 0) {
        Err(_) => { ..cleared, reply: "No reviewed trade to confirm." }
        Ok(proposal) => match Sector.preview(model.state, proposal.dest, proposal.goods, proposal.units) {
            Err(reason) => apply(cleared, Err(reason), "", "")
            Ok(plan) => match TradeReview.confirm(proposal.review, terms(model, proposal.dest, proposal.word, proposal.units, plan)) {
                Err(_) => { ..cleared, reply: "Trade terms changed. Review again." }
                Ok(_) => trade(cleared, proposal.dest, proposal.goods, proposal.units, proposal.word)
            }
        }
    }
}

trade : Model, Sector.Port, Sector.Goods, U64, Str -> Model
trade = |model, dest, goods, units, word| {
    if List.len(model.history) > 253 { { ..model, reply: "Trade needs three voyage slots. Undo or restart." } }
    else { match Sector.preview(model.state, dest, goods, units) {
        Err(reason) => apply(model, Err(reason), "", "")
        Ok(plan) => {
            value = U64.to_str(units)
            actions = [Str.join_with(["b", word, value], ":"), Str.join_with(["j", port_name(dest)], ":"),
                Str.join_with(["s", word, value], ":")]
            { state: plan.after_sale, completed: model.completed or Sector.milestone(plan.after_sale),
                history: List.concat(model.history, actions), pending: [],
                reply: Str.join_with(["TRADED: ", describe_quote(plan)], "") }
        }
    } }
}

apply : Model, Try(Sector.State, Sector.Failure), Str, Str -> Model
apply = |model, result, reply, code| match result {
    Ok(state) => if List.len(model.history) >= 256 {
        { ..model, reply: "Voyage limit reached. Undo or restart." }
    } else {
        { state, completed: model.completed or Sector.milestone(state), history: List.append(model.history, code), pending: [], reply }
    }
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

describe_gauges : Sector.State -> Str
describe_gauges = |state| {
    thresholds : Meter.Thresholds
    thresholds = { critical_bps: 2500, warning_bps: 5000 }
    free = 6 - state.ore - state.food
    match (Meter.project(state.fuel, 9, thresholds, 9), Meter.project(free, 6, thresholds, 6)) {
        (Ok(fuel), Ok(hold)) => Str.join_with(["GAUGES ", meter_text("fuel", fuel), "; ", meter_text("free hold", hold)], "")
        _ => "ERROR gauges unavailable."
    }
}

meter_text : Str, Meter.Projection -> Str
meter_text = |label, meter| {
    band = match meter.band {
        Meter.Band.Empty => "empty"
        Meter.Band.Critical => "critical"
        Meter.Band.Low => "low"
        Meter.Band.Normal => "normal"
        Meter.Band.Full => "full"
    }
    segments = List.map_with_index(List.repeat(Bool.True, meter.segments), |_, i|
        if i < meter.whole_segments { "#" } else { "." })
    Str.join_with([label, " [", Str.join_with(segments, ""), "] ", U64.to_str(meter.value),
        "/", U64.to_str(meter.capacity), " ", band], "")
}

describe_deals : Sector.State -> Str
describe_deals = |state| match Sector.opportunities(state) {
    Err(_) => "ERROR invalid ship state."
    Ok([]) => "No profitable trades from this ship."
    Ok(orders) => {
        lines = List.map(orders, |order| {
            goods = match order.goods {
                Sector.Goods.Ore => "ore"
                Sector.Goods.Food => "food"
            }
            Str.join_with([port_name(order.destination), " ", goods, " x", U64.to_str(order.units),
                " margin=+", U64.to_str(order.profit), " fuel=", U64.to_str(order.plan.fuel_used)], "")
        })
        Str.join_with(["DEALS: ", Str.join_with(lines, "; ")], "")
    }
}

describe_quote : Sector.Preview -> Str
describe_quote = |plan| {
    margin = match plan.margin {
        Sector.Margin.Profit(amount) => Str.join_with(["+", U64.to_str(amount)], "")
        Sector.Margin.Loss(amount) => Str.join_with(["-", U64.to_str(amount)], "")
        Sector.Margin.Even => "0"
    }
    Str.join_with(["QUOTE buy=", U64.to_str(plan.spent), " sale=", U64.to_str(plan.earned),
        " fuel-used=", U64.to_str(plan.fuel_used), " replacement=", U64.to_str(plan.replacement_cost),
        " margin=", margin, " projected-credits=", U64.to_str(plan.after_sale.credits),
        " projected-fuel=", U64.to_str(plan.after_sale.fuel)], "")
}

save : List(Str) -> Str
save = |history| {
    body = if List.len(history) == 0 { "-" } else { Str.join_with(history, ",") }
    Str.join_with(["SS1", body], "|")
}

load : Str -> Try(Model, [Invalid])
load = |token| match token_history(token) {
    Err(_) => Err(Invalid)
    Ok(history) => replay_codes(history)
}

token_history : Str -> Try(List(Str), [Invalid])
token_history = |token| {
    if List.len(Str.to_utf8(token)) > 2307 { Err(Invalid) }
    else { match Str.split_on(token, "|") {
        ["SS1", body] => Ok(if body == "-" { [] } else { Str.split_on(body, ",") })
        _ => Err(Invalid)
    } }
}

decode : Str -> Try(Sector.Action, [Invalid])
decode = |code| match Str.split_on(code, ":") {
    ["j", word] => match read_port(word) {
        Ok(port) => Ok(Sector.Action.Jump(port))
        Err(_) => Err(Invalid)
    }
    ["r", word] => match read_amount(word) {
        Ok(units) => Ok(Sector.Action.Refill(units))
        Err(_) => Err(Invalid)
    }
    [kind, word, amount] => match (read_goods(word), read_amount(amount)) {
        (Ok(goods), Ok(units)) => match kind {
            "b" => Ok(Sector.Action.Purchase({ goods, units }))
            "s" => Ok(Sector.Action.Offload({ goods, units }))
            _ => Err(Invalid)
        }
        _ => Err(Invalid)
    }
    _ => Err(Invalid)
}

replay_codes : List(Str) -> Try(Model, [Invalid])
replay_codes = |history| match ledger_codes(history) {
    Err(_) => Err(Invalid)
    Ok(result) => Ok({ state: result.voyage.state, completed: result.voyage.completed, history, pending: [], reply: "Replayed." })
}

ledger_codes : List(Str) -> Try(Sector.Ledger, [Invalid])
ledger_codes = |history| {
    if List.len(history) > 256 { Err(Invalid) }
    else {
        actions = List.fold(history, Ok([]), |acc, code| match (acc, decode(code)) {
            (Ok(prior), Ok(action)) => Ok(List.append(prior, action))
            _ => Err(Invalid)
        })
        match actions {
            Err(_) => Err(Invalid)
            Ok(decoded) => match Sector.replay_ledger(decoded) {
                Err(_) => Err(Invalid)
                Ok(ledger) => Ok(ledger)
            }
        }
    }
}

describe_ledger : Str, Sector.Ledger -> Str
describe_ledger = |label, ledger| {
    final = ledger.voyage.state
    Str.join_with([label, " moves=", U64.to_str(ledger.moves), " jumps=", U64.to_str(ledger.jumps),
        " purchases=", U64.to_str(ledger.purchases), " sales=", U64.to_str(ledger.sales),
        " goods-spent=", U64.to_str(ledger.goods_spent), " goods-earned=", U64.to_str(ledger.goods_earned),
        " fuel-spent=", U64.to_str(ledger.fuel_spent), " fuel-bought=", U64.to_str(ledger.fuel_bought),
        " fuel-burned=", U64.to_str(ledger.fuel_burned), " credits=", U64.to_str(final.credits),
        " fuel=", U64.to_str(final.fuel)], "")
}

undo : Model -> Model
undo = |model| {
    count = List.len(model.history)
    if count == 0 { { ..model, reply: "No action to undo." } }
    else { match replay_codes(List.take_first(model.history, count - 1)) {
        Err(_) => { ..model, reply: "ERROR invalid voyage history." }
        Ok(next) => { ..next, reply: "UNDONE" }
    } }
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
