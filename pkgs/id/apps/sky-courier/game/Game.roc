import lib.Ui
import lib.Line
import lib.RocJson

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

wants : Model -> Str
wants = |_model| "{}"

# A courier keeps one account and a manifest of three kinds of cargo.
# The ith unit class is produced at the ith port. Local purchases are
# distinct from imports until the player actually crosses a route.
Model : {
    port : U64,
    pet : U64,
    voyage : U64,
    flights : U64,
    credits : U64,
    cargo : List(U64),
    imported : List(U64),
    delivered : List(U64),
    notice : U64,
}

start : U64, U64 -> Model
start = |voyage, pet| {
    port: 0,
    pet,
    voyage,
    flights: 0,
    credits: 24,
    cargo: [0, 0, 0],
    imported: [0, 0, 0],
    delivered: [0, 0, 0],
    notice: 0,
}

init : U64 -> Model
init = |_seed| start(1, 0)

items : List(U64)
items = [0, 1, 2]

good : U64 -> Str
good = |i| if i == 0 { "food" } else if i == 1 { "ore" } else { "prism" }

station : U64 -> Str
station = |i| if i == 0 { "Fern" } else if i == 1 { "Ember" } else { "Halo" }

at : List(U64), U64 -> U64
at = |xs, i| List.get(xs, i) ?? 0

put : List(U64), U64, U64 -> List(U64)
put = |xs, i, n| List.set(xs, i, n) ?? xs

cap : U64, U64 -> U64
cap = |n, limit| if n > limit { limit } else { n }

tier : Model -> U64
tier = |m| cap(m.flights / 2, 3)

# Companion 1 is a pack-beast: one extra hold slot at every growth
# tier. Companion 2 is a broker (see sell); companion 0 is steady.
capacity : Model -> U64
capacity = |m| tier(m) + 4 + (if m.pet == 1 { 1 } else { 0 })

used : Model -> U64
used = |m| List.fold(m.cargo, 0, |total, n| total + n)

# Reversing the profitable circuit on even voyages changes where each
# contract is due. An export is always cheapest at its home port.
destination : Model, U64 -> U64
destination = |m, i| (i + 2 - (m.voyage % 2)) % 3

price : Model, U64, U64 -> U64
price = |m, port, i| {
    cycle = m.voyage - 1
    if port == i { i + 3 }
    else if port == destination(m, i) { at([9, 11, 12], i) + ((cycle * (i + 1)) % 5) }
    else { 6 + i * 2 + (cycle % 2) }
}

prices : Model, U64 -> List(U64)
prices = |m, port| List.map(items, |i| price(m, port, i))

required : Model, U64 -> U64
required = |m, i| {
    level = m.voyage - 1
    extra = if level > 0 and i == level % 3 { 1 } else { 0 }
    1 + cap(level, 4) + extra
}

goal : Model -> U64
goal = |m| 90 + cap(m.voyage - 1, 15) * 24

done : Model -> Bool
done = |m| m.credits >= goal(m) and List.all(items, |i| at(m.delivered, i) >= required(m, i))

# The season ends: a voyage gets a flight budget that tightens as
# contracts grow. Waste flights on empty hops and the voyage is lost
# (partial credit for contracts already delivered). Reset retries.
flight_limit : Model -> U64
flight_limit = |m| 14 - cap(m.voyage - 1, 6)

lost : Model -> Bool
lost = |m| !done(m) and m.flights >= flight_limit(m)

flights_left : Model -> U64
flights_left = |m| if m.flights >= flight_limit(m) { 0 } else { flight_limit(m) - m.flights }

delivered_total : Model -> U64
delivered_total = |m| List.fold(m.delivered, 0, |total, n| total + n)

remaining : Model -> U64
remaining = |m| List.fold(items, 0, |total, i| total + (if at(m.delivered, i) >= required(m, i) { 0 } else { required(m, i) - at(m.delivered, i) }))

shortfall : Model -> U64
shortfall = |m| if m.credits >= goal(m) { 0 } else { goal(m) - m.credits }

# Banked points survive a loss; the win score decays with every
# flight, so both are shown live instead of a bare 0 until the end.
banked : Model -> U64
banked = |m| 250 * delivered_total(m)

potential : Model -> U64
potential = |m| 1000 + (10000 / (1 + m.flights))

first_open : Model -> U64
first_open = |m|
    if at(m.delivered, 0) < required(m, 0) { 0 }
    else if at(m.delivered, 1) < required(m, 1) { 1 }
    else if at(m.delivered, 2) < required(m, 2) { 2 }
    else { 3 }

first_held : Model -> U64
first_held = |m|
    if at(m.cargo, 0) > 0 { 0 }
    else if at(m.cargo, 1) > 0 { 1 }
    else if at(m.cargo, 2) > 0 { 2 }
    else { 3 }

# A concrete next move for every reachable state: deliver what is
# aboard first, then fetch the first open contract, then trade the
# local export until the credit goal is met.
hint_text : Model -> Str
hint_text = |m| {
    open = first_open(m)
    held = first_held(m)
    urgency = if !done(m) and !lost(m) and flights_left(m) <= 3 { " DANGER: few flights left - no empty hops." } else { "" }
    advice =
        if done(m) { "Hint: voyage complete - type next for new contracts, or reset to replay it faster." }
        else if lost(m) { "Hint: season over - type reset to retry this voyage." }
        else if held < 3 {
            dest = destination(m, held)
            if at(m.imported, held) > 0 and m.port == dest {
                "Hint: sell ${held.to_str()} here - imported ${good(held)} counts toward its contract at ${station(dest)}."
            } else if m.port == dest {
                "Hint: this ${good(held)} was bought here so it cannot count yet - sell ${held.to_str()} to undo, fly ${held.to_str()} to its home port, buy ${held.to_str()} there, then fly ${dest.to_str()}."
            } else {
                "Hint: fly ${dest.to_str()} to deliver your ${good(held)} to ${station(dest)}, then sell ${held.to_str()} there."
            }
        } else if open < 3 {
            if m.port == open and m.credits >= price(m, m.port, open) {
                "Hint: buy ${open.to_str()} here - ${good(open)} is cheapest at ${station(open)} and its buyer is ${station(destination(m, open))}."
            } else if m.port == open {
                "Hint: too few credits for ${good(open)} here - fly 0, buy 0 and trade food until you can afford it."
            } else {
                "Hint: fly ${open.to_str()} to ${station(open)} and buy ${good(open)} for its contract."
            }
        } else {
            dest = destination(m, m.port)
            "Hint: contracts filled - buy ${m.port.to_str()} here, fly ${dest.to_str()} and sell ${m.port.to_str()} to reach the credit goal."
        }
    Str.concat(advice, urgency)
}

# Anti-soft-lock: an empty hold with under 3 credits can buy nothing
# anywhere (cheapest unit is 3), so the harbor tops the courier up
# instead of leaving only wasted flights and a reset.
rescue : Model -> Model
rescue = |m|
    if !done(m) and !lost(m) and m.credits < 3 and used(m) == 0 {
        { ..m, credits: 3, notice: 19 }
    } else { m }

# Free travel and a minimum sale of 3 guarantee a recovery route even
# after selling at a loss. A single food unit always costs 3 on Fern.
buy : Model, U64 -> Model
buy = |m, i| {
    cost = price(m, m.port, i)
    if used(m) >= capacity(m) { { ..m, notice: 10 } }
    else if cost > m.credits { { ..m, notice: 11 } }
    else {
        { ..m, cargo: put(m.cargo, i, at(m.cargo, i) + 1), credits: m.credits - cost, notice: i + 1 }
    }
}

sell : Model, U64 -> Model
sell = |m, i| {
    onboard = at(m.cargo, i)
    if onboard == 0 {
        { ..m, notice: 12 }
    } else {
        crossed = at(m.imported, i)
        count = at(m.delivered, i)
        earns = crossed > 0 and m.port == destination(m, i) and count < required(m, i)
        # Companion 2 brokers imported cargo at its buyer for +2.
        # Local resale earns no bonus, so it cannot print credits.
        bonus = if m.pet == 2 and crossed > 0 and m.port == destination(m, i) { 2 } else { 0 }
        {
            ..m,
            cargo: put(m.cargo, i, onboard - 1),
            imported: if crossed > 0 { put(m.imported, i, crossed - 1) } else { m.imported },
            delivered: if earns { put(m.delivered, i, count + 1) } else { m.delivered },
            credits: cap(m.credits + price(m, m.port, i) + bonus, 999999999),
            notice: if earns { 4 + i } else { 7 },
        }
    }
}

fly : Model, U64 -> Model
fly = |m, port|
    if port == m.port { { ..m, notice: 13 } }
    else { { ..m, port, flights: cap(m.flights + 1, 9999999), imported: m.cargo, notice: 8 } }

index : Str -> U64
index = |s| if s == "0" or s == "food" or s == "fern" { 0 } else if s == "1" or s == "ore" or s == "ember" { 1 } else if s == "2" or s == "prism" or s == "halo" { 2 } else { 3 }

apply : Model, Str, U64 -> Model
apply = |m, verb, i|
    if i > 2 { { ..m, notice: 16 } }
    else if verb == "pet" { { ..m, pet: i, notice: 9 } }
    else if done(m) { { ..m, notice: 15 } }
    else if lost(m) { { ..m, notice: 17 } }
    else if verb == "buy" { buy(m, i) }
    else if verb == "sell" { sell(m, i) }
    else if verb == "fly" { fly(m, i) }
    else { { ..m, notice: 16 } }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = if Str.count_utf8_bytes(raw) > 32 { "" } else { Str.trim(raw) }
    if cmd == "reset" or cmd == "retry" or cmd == "again" {
        start(m.voyage, m.pet)
    } else if cmd == "next" {
        if done(m) { start(1 + (m.voyage % 99999), m.pet) }
        else if lost(m) { start(m.voyage, m.pet) }
        else { { ..m, notice: 14 } }
    } else if cmd == "hint" or cmd == "help" {
        { ..m, notice: 18 }
    } else {
        words = Str.split_on(cmd, " ")
        if List.len(words) == 2 {
            rescue(apply(m, List.get(words, 0) ?? "", index(List.get(words, 1) ?? "")))
        } else { { ..m, notice: 16 } }
    }
}

message : Model -> Str
message = |m| {
    n = m.notice
    if n == 10 { "Hold full. Sell cargo or fly to a buyer." }
    else if n == 11 { "Short on credits. Sell cargo or fly free to Fern for cheap food." }
    else if n == 12 { "No units of that cargo in your hold." }
    else if n == 13 { "Already docked here. Pick another port." }
    else if n == 14 { "Finish all deliveries and reach your credit goal first." }
    else if n == 16 { "Use buy, sell, fly or pet with 0, 1 or 2. Or use next or reset." }
    else if n == 17 { "Season over - out of flights. Reset to retry this voyage." }
    else if n == 18 { hint_text(m) }
    else if n == 19 { "Harbor rescue: topped up to 3 credits. Buy food at Fern and trade back up." }
    else if done(m) { "Voyage complete! Choose next for new contracts." }
    else if n == 0 { "Buy food here and fly to ${station(destination(m, 0))} to sell it. Flights are free." }
    else if n < 4 { "Loaded ${good(n - 1)}. Deliver it to ${station(destination(m, n - 1))}." }
    else if n < 7 { "Contract credited for ${good(n - 4)}." }
    else if n == 7 { "Cargo sold. Only flown cargo at the requested port counts toward a contract." }
    else if n == 8 { "Landed at ${station(m.port)}. You can sell imports or take on cargo." }
    else { "Companion aboard. Your hold grows every two flights, up to seven units." }
}

score : Model -> U64
score = |m|
    if done(m) { 1000 + (10000 / (1 + m.flights)) }
    else if lost(m) { 250 * List.fold(m.delivered, 0, |total, n| total + n) }
    else { 0 }

num : U64 -> RocJson
num = |n| RocJson.Number(n.to_str())

nums : List(U64) -> RocJson
nums = |list| RocJson.Array(List.map(list, num))

records : Model -> Str
records = |m| {
    outcome = if done(m) { "delivered" } else if lost(m) { "lost" } else { "in_progress" }
    result = RocJson.Object([
        { key: "app_id", value: RocJson.String("sky-courier") },
        { key: "result_kind", value: RocJson.String("completion") },
        { key: "players", value: RocJson.Array([RocJson.String("courier")]) },
        { key: "score", value: num(score(m)) },
        { key: "outcome", value: RocJson.String(outcome) },
        { key: "summary", value: RocJson.String("Voyage ${m.voyage.to_str()}, ${m.flights.to_str()} flights, ${m.credits.to_str()} credits") },
    ])
    summary = RocJson.Object([
        { key: "app_id", value: RocJson.String("sky-courier") },
        { key: "port", value: num(m.port) },
        { key: "pet", value: num(m.pet) },
        { key: "tier", value: num(tier(m)) },
        { key: "voyage", value: num(m.voyage) },
        { key: "flights", value: num(m.flights) },
        { key: "credits", value: num(m.credits) },
        { key: "goal", value: num(goal(m)) },
        { key: "capacity", value: num(capacity(m)) },
        { key: "cargo", value: nums(m.cargo) },
        { key: "imported", value: nums(m.imported) },
        { key: "prices", value: nums(prices(m, m.port)) },
        { key: "market", value: RocJson.Array(List.map(items, |i| nums(prices(m, i)))) },
        { key: "delivered", value: nums(m.delivered) },
        { key: "required", value: nums(List.map(items, |i| required(m, i))) },
        { key: "destinations", value: nums(List.map(items, |i| destination(m, i))) },
        { key: "won", value: RocJson.Bool(done(m)) },
        { key: "message", value: RocJson.String(message(m)) },
        { key: "ok", value: RocJson.Bool(m.notice < 10) },
        { key: "app_result", value: result },
    ])
    match RocJson.encode(summary) {
        Ok(text) => text
        Err(_) => "{}"
    }
}

contract : Model, U64 -> Str
contract = |m, i| {
    to = destination(m, i)
    "${i.to_str()} ${good(i)} at ${price(m, m.port, i).to_str()} credits | held ${at(m.cargo, i).to_str()} | ${station(to)} pays ${price(m, to, i).to_str()} | delivered ${at(m.delivered, i).to_str()}/${required(m, i).to_str()}"
}

lines : Model -> List(Str)
lines = |m| [
    "Voyage ${m.voyage.to_str()} at ${station(m.port)} | credits ${m.credits.to_str()}/${goal(m).to_str()} | hold ${used(m).to_str()}/${capacity(m).to_str()}",
    "Companion ${m.pet.to_str()} | growth ${tier(m).to_str()}/3 | flights ${m.flights.to_str()}/${flight_limit(m).to_str()} | score ${score(m).to_str()} | banked ${banked(m).to_str()} | win pays ${potential(m).to_str()}",
    "Goal: deliver ${remaining(m).to_str()} more contract units and hold ${goal(m).to_str()} credits (${shortfall(m).to_str()} short) within ${flights_left(m).to_str()} flights.${if !done(m) and !lost(m) and flights_left(m) <= 3 { " DANGER: few flights left - no empty hops." } else { "" }}",
    contract(m, 0),
    contract(m, 1),
    contract(m, 2),
    "Buy or sell one at local prices. Fly imports to all three buyers and meet the credit goal.",
    message(m),
]

stdio_view : Model -> Str
stdio_view = |m| Line.format_lines(List.concat(["Sky Courier"], List.append(lines(m), "Buttons: [buy 0] [sell 0] [fly 0] [fly 1] [fly 2] [pet 0] [hint] [next] [reset] - buy/sell/fly/pet take 0, 1 or 2 (or food/ore/prism, fern/ember/halo)")))

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| {
    body = List.concat([Ui.heading(1, "Sky Courier")], List.map(lines(m), |line| Ui.text(line)))
    actions = if done(m) {
        [Ui.action("next", "next", "Next voyage"), Ui.action("hint", "hint", "Hint")]
    } else if lost(m) {
        [Ui.action("next", "next", "Retry voyage"), Ui.action("reset", "reset", "Restart voyage"), Ui.action("hint", "hint", "Hint")]
    } else {
        [
            Ui.action("buy0", "buy 0", "Buy food"),
            Ui.action("buy1", "buy 1", "Buy ore"),
            Ui.action("buy2", "buy 2", "Buy prism"),
            Ui.action("sell0", "sell 0", "Sell food"),
            Ui.action("sell1", "sell 1", "Sell ore"),
            Ui.action("sell2", "sell 2", "Sell prism"),
            Ui.action("fly0", "fly 0", "Fly to Fern"),
            Ui.action("fly1", "fly 1", "Fly to Ember"),
            Ui.action("fly2", "fly 2", "Fly to Halo"),
            Ui.action("pet0", "pet 0", "Pet 0"),
            Ui.action("pet1", "pet 1", "Pet 1"),
            Ui.action("pet2", "pet 2", "Pet 2"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next voyage"),
            Ui.action("reset", "reset", "Restart voyage"),
        ]
    }
    Ui.render_json(Ui.doc("Sky Courier", Ui.document([Ui.page("Sky Courier", body)]), actions))
}

view : Model -> Str
view = |m| layout(m, 80, 24)

# A checkpoint is a bounded local save. The UI accepts it only if the
# exact bytes survive restore. Scores here are for personal play.
snapshot : Model -> Str
snapshot = |m| {
    header = [m.voyage, m.pet, m.port, m.flights, m.credits, m.notice]
    fields = List.concat(header, List.concat(m.cargo, List.concat(m.imported, m.delivered)))
    body = Str.join_with(List.map(fields, |field| field.to_str()), " ")
    "SC1 ${body}"
}

valid : Model -> Bool
valid = |m|
    m.voyage >= 1 and m.voyage <= 99999 and m.port < 3 and m.pet < 3 and m.flights <= 9999999 and
    m.credits <= 999999999 and m.credits <= 24 + m.flights * 112 and m.notice <= 19 and
    (m.credits >= 3 or used(m) > 0) and used(m) <= capacity(m) and
    (m.flights > 0 or (m.port == 0 and m.credits + at(m.cargo, 0) * price(m, 0, 0) + at(m.cargo, 1) * price(m, 0, 1) + at(m.cargo, 2) * price(m, 0, 2) == 24)) and
    List.all(items, |i|
        at(m.imported, i) <= at(m.cargo, i) and at(m.delivered, i) <= required(m, i) and
        (m.flights > 0 or (at(m.imported, i) == 0 and at(m.delivered, i) == 0))
    )

number : Str -> U64
number = |s| if Str.count_utf8_bytes(s) > 9 { 1000000000 } else { U64.from_str(s) ?? 1000000000 }

restore : Str -> Model
restore = |text| {
    if Str.count_utf8_bytes(text) > 96 {
        init(0)
    } else {
        data = List.map(List.drop_first(Str.split_on(text, " "), 1), number)
        if List.len(data) != 15 {
            init(0)
        } else {
            m = {
                voyage: at(data, 0),
                pet: at(data, 1),
                port: at(data, 2),
                flights: at(data, 3),
                credits: at(data, 4),
                notice: at(data, 5),
                cargo: List.sublist(data, { start: 6, len: 3 }),
                imported: List.sublist(data, { start: 9, len: 3 }),
                delivered: List.sublist(data, { start: 12, len: 3 }),
            }
            if valid(m) and snapshot(m) == text { m } else { init(0) }
        }
    }
}

# Oracle: one circuit earns 4 * 6 + 4 * 7 + 3 * 7 credits.
run : Model, List(Str) -> Model
run = |m, commands| List.fold(commands, m, |state, command| update(state, 1, command))

leg : Model, Str, Str, Str -> Model
leg = |m, load, travel, unload| run(update(run(m, List.repeat(load, 4)), 1, travel), List.repeat(unload, 4))

fern = init(0)
ember = leg(fern, "buy 0", "fly 1", "sell 0")
halo = leg(ember, "buy 1", "fly 2", "sell 1")
home = run(halo, ["buy 2", "buy 2", "buy 2", "fly 0", "sell 2", "sell 2", "sell 2"])

expect prices(fern, 0) == [3, 8, 12] and prices(fern, 1) == [9, 4, 10] and prices(fern, 2) == [6, 11, 5]
expect run(fern, ["buy 2", "sell 2"]).delivered == [0, 0, 0]
expect update(fern, 1, "fly 0").flights == 0
expect update(fern, 1, "sell 1").credits == 24
expect run(fern, ["buy 2", "buy 2", "buy 2"]).credits == 0
expect run(fern, List.repeat("buy 0", 6)).cargo == [4, 0, 0]
expect ember.credits == 48 and ember.delivered == [1, 0, 0]
expect halo.credits == 76 and capacity(halo) == 5
expect done(home) and home.credits == 97 and home.flights == 3
expect update(home, 1, "next").voyage == 2
expect restore(snapshot(halo)) == halo and restore(snapshot(home)) == home
expect restore("SC1 1 0 4 0 24 0 0 0 0 0 0 0 0 0 0") == fern
expect restore("SC1 1 0 0 0 1 0 0 0 0 0 0 0 0 0 0") == fern
expect restore("SC1 1 0 0 0 24 0 0 0 0 1 0 0 0 0 0") == fern
expect restore("SC1 1 0 0 0 24 0 0 0 0 0 0 0 0 0 0 trailing") == fern
expect Str.contains(records(home), "\"won\":true") and Str.contains(view(home), "Next voyage")
expect {
    wasted = run(fern, ["fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0"])
    lost(wasted) and wasted.flights == 14 and update(wasted, 1, "buy 0").notice == 17 and update(wasted, 1, "reset").flights == 0 and Str.contains(records(wasted), "\"outcome\":\"lost\"")
}

expect {
    hinted = update(fern, 1, "hint")
    hinted.notice == 18 and Str.contains(message(hinted), "Hint:") and restore(snapshot(hinted)) == hinted and Str.contains(view(fern), "Hint") and Str.contains(stdio_view(fern), "[hint]")
}
expect {
    rescued = update({ ..fern, credits: 1 }, 1, "fly 1")
    rescued.notice == 19 and rescued.credits == 3 and Str.contains(message(rescued), "Harbor rescue") and restore(snapshot(rescued)) == rescued
}
expect {
    wasted = run(fern, List.repeat("fly 1", 1) |> List.concat(List.repeat("fly 0", 1)) |> List.concat(["fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0", "fly 1", "fly 0"]))
    lost(wasted) and update(wasted, 1, "next").flights == 0 and update(wasted, 1, "retry").voyage == 1 and Str.contains(view(wasted), "Retry voyage")
}
expect run(fern, ["buy food", "fly ember", "sell food"]).delivered == [1, 0, 0] and banked(ember) == 250 and Str.contains(view(fern), "Goal:")
