app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Bell Hollow is a single shared town for three mine modes. A haul brings
# back only what survived the descent, including any rescue penalty.
Stock : { stone : U64, copper : U64, cap : U64, crystal : U64, heart : U64, coins : U64 }
Gift : { coins : U64, pulses : U64, flares : U64, tonics : U64 }
Request : { done : U64, phase : U64, need : Str, cost : Stock, reward : Gift, ready : Bool }
Model : {
    stock : Stock, pulses : U64, flares : U64, tonics : U64,
    store : U64, garden : U64, clinic : U64, smith : U64, inn : U64, bell : U64,
    drill : U64, boots : U64, lots : List(Str),
    nella : U64, bram : U64, ivo : U64, trips : U64, best : U64,
}

program = { init, update, view, layout, records, wants, snapshot, restore }

limit : U64
limit = 1000000000000

empty : Stock
empty = { stone: 0, copper: 0, cap: 0, crystal: 0, heart: 0, coins: 0 }

init : U64 -> Model
init = |_seed| {
    stock: empty, pulses: 1, flares: 1, tonics: 1,
    store: 0, garden: 0, clinic: 0, smith: 0, inn: 0, bell: 0,
    drill: 0, boots: 0, lots: List.repeat("", 6),
    nella: 0, bram: 0, ivo: 0, trips: 0, best: 0,
}

# Each bell tier consumes exactly one recovered heart.
layer : Model -> U64
layer = |m| 1 + m.bell + m.stock.heart

buildings : List(Str)
buildings = ["store", "garden", "clinic", "smith", "inn", "bell"]

goods : List(Str)
goods = ["drill", "boots", "pulse", "flare", "heal"]

contains : List(Str), Str -> Bool
contains = |items, key| List.fold(items, Bool.False, |found, item| found or key == item)

level : Model, Str -> U64
level = |m, key|
    if key == "store" { m.store }
    else if key == "garden" { m.garden }
    else if key == "clinic" { m.clinic }
    else if key == "smith" { m.smith }
    else if key == "inn" { m.inn }
    else if key == "bell" { m.bell }
    else if key == "drill" { m.drill }
    else if key == "boots" { m.boots }
    else if key == "pulse" { m.pulses }
    else if key == "flare" { m.flares }
    else { m.tonics }

maximum : Str -> U64
maximum = |key|
    if key == "bell" or key == "pulse" or key == "flare" or key == "heal" { limit }
    else { 3 }

cost : Model, Str -> Stock
cost = |m, key| {
    n = 1 + (Game.rules.cap)(level(m, key), 4)
    if key == "store" { { ..empty, stone: 2 * n, copper: n } }
    else if key == "garden" { { ..empty, stone: 2 * n, cap: 2 * n } }
    else if key == "clinic" { { ..empty, cap: 3 * n, crystal: n } }
    else if key == "smith" { { ..empty, stone: 3 * n, copper: 3 * n } }
    else if key == "inn" { { ..empty, stone: 5 * n, cap: 2 * n, coins: 6 * n } }
    else if key == "bell" { { ..empty, copper: 2 * n, crystal: n, heart: 1 } }
    else if key == "drill" { { ..empty, copper: 2 * n, coins: 5 * n } }
    else if key == "boots" { { ..empty, cap: n, copper: n, coins: 4 * n } }
    else if key == "pulse" { { ..empty, copper: 1, coins: 2 } }
    else if key == "flare" { { ..empty, cap: 1 } }
    else { { ..empty, cap: 1, coins: 2 } }
}

affords : Stock, Stock -> Bool
affords = |s, c|
    s.stone >= c.stone and s.copper >= c.copper and s.cap >= c.cap
    and s.crystal >= c.crystal and s.heart >= c.heart and s.coins >= c.coins

pay : Stock, Stock -> Stock
pay = |s, c| {
    stone: s.stone - c.stone, copper: s.copper - c.copper, cap: s.cap - c.cap,
    crystal: s.crystal - c.crystal, heart: s.heart - c.heart, coins: s.coins - c.coins,
}

# Every occupied lot holds exactly one building. Buying its next rank
# reuses the original site. A building cannot be bought as a loose item.
purchase : Model, Str, List(Str) -> Model
purchase = |m, key, lots| {
    c = cost(m, key)
    if level(m, key) >= maximum(key) or !affords(m.stock, c) { m }
    else {
        paid = { ..m, stock: pay(m.stock, c), lots: lots }
        if key == "store" { { ..paid, store: m.store + 1 } }
        else if key == "garden" { { ..paid, garden: m.garden + 1 } }
        else if key == "clinic" { { ..paid, clinic: m.clinic + 1 } }
        else if key == "smith" { { ..paid, smith: m.smith + 1 } }
        else if key == "inn" { { ..paid, inn: m.inn + 1 } }
        else if key == "bell" { { ..paid, bell: m.bell + 1 } }
        else if key == "drill" { { ..paid, drill: m.drill + 1 } }
        else if key == "boots" { { ..paid, boots: m.boots + 1 } }
        else if key == "pulse" { { ..paid, pulses: m.pulses + 1 } }
        else if key == "flare" { { ..paid, flares: m.flares + 1 } }
        else { { ..paid, tonics: m.tonics + 1 } }
    }
}

build : Model, U64, Str -> Model
build = |m, i, key| {
    current = (Game.rules.at)(m.lots, i)
    if !contains(buildings, key) or (current != key and (current != "" or level(m, key) > 0)) { m }
    else {
        match List.set(m.lots, i, key) {
            Ok(sites) => purchase(m, key, sites)
            Err(_) => m
        }
    }
}

# Each resident is independent. The third errand requires a specific
# working building and the fourth returns to the rare seams below.
request : Model, U64 -> Request
request = |m, who| {
    done = if who == 0 { m.nella } else if who == 1 { m.bram } else { m.ivo }
    phase = done % 4
    n = 1 + (Game.rules.cap)(done / 4, 4)
    need = if phase != 2 { "" } else if who == 0 { "store" } else if who == 1 { "smith" } else { "garden" }
    c = if who == 0 {
        if phase == 1 { { ..empty, stone: 2 * n, copper: n } }
        else if phase == 3 { { ..empty, stone: 3 * n, crystal: n } }
        else { { ..empty, stone: 2 * n } }
    } else if who == 1 {
        if phase == 1 or phase == 3 { { ..empty, copper: 2 * n, crystal: n } }
        else { { ..empty, copper: n } }
    } else {
        if phase == 1 or phase == 3 { { ..empty, cap: 2 * n, crystal: n } }
        else { { ..empty, cap: n } }
    }
    bonus = if phase == 1 or phase == 3 { 12 } else { 0 }
    reward = {
        coins: n * (bonus + (if who == 0 { 6 } else { 5 })),
        pulses: if who == 1 { n } else { 0 },
        flares: if who == 0 { n } else { 0 },
        tonics: if who == 2 { n } else { 0 },
    }
    ready = done < limit and affords(m.stock, c) and (need == "" or level(m, need) > 0)
    { done, phase, need, cost: c, reward, ready }
}

gain : U64, U64 -> U64
gain = |a, b| (Game.rules.cap)(a + b, limit)

deliver : Model, U64 -> Model
deliver = |m, who| {
    q = request(m, who)
    if !q.ready { m } else {
        paid = pay(m.stock, q.cost)
        {
            ..m, stock: { ..paid, coins: gain(paid.coins, q.reward.coins) },
            pulses: gain(m.pulses, q.reward.pulses), flares: gain(m.flares, q.reward.flares),
            tonics: gain(m.tonics, q.reward.tonics),
            nella: if who == 0 { m.nella + 1 } else { m.nella },
            bram: if who == 1 { m.bram + 1 } else { m.bram },
            ivo: if who == 2 { m.ivo + 1 } else { m.ivo },
        }
    }
}

value : Str -> U64
value = |key| if key == "stone" { 1 } else if key == "crystal" { 7 } else { 3 }

sell : Model, Str -> Model
sell = |m, key| {
    c = if key == "stone" { { ..empty, stone: 1 } }
        else if key == "copper" { { ..empty, copper: 1 } }
        else if key == "cap" { { ..empty, cap: 1 } }
        else { { ..empty, crystal: 1 } }
    if !affords(m.stock, c) { m } else {
        paid = pay(m.stock, c)
        { ..m, stock: { ..paid, coins: gain(paid.coins, value(key)) } }
    }
}

# Only canonical unsigned numbers are accepted. Bound the parts before
# adding them so even a maliciously large decimal cannot overflow the sum.
haul : Model, Str, List(Str) -> Model
haul = |m, order, p| {
    num = Game.rules.num
    mode = num(p, 1)
    depth = num(p, 2)
    stone = num(p, 3)
    copper = num(p, 4)
    cap = num(p, 5)
    crystal = num(p, 6)
    heart = num(p, 7)
    coins = num(p, 8)
    canonical = "haul ${mode.to_str()} ${depth.to_str()} ${stone.to_str()} ${copper.to_str()} ${cap.to_str()} ${crystal.to_str()} ${heart.to_str()} ${coins.to_str()}"
    if order != canonical or mode > 2 or depth > 1000000 or m.trips >= limit
        or stone > 30 or copper > 30 or cap > 30 or crystal > 30 or heart > 1 or coins > 100000
        or stone + copper + cap + crystal > 12 + m.store * 6 { m }
    else {
        earned = heart == 1 or stone + copper + cap + crystal >= 3
        income = if earned { 2 * m.inn + (Game.rules.cap)(m.bell, 5) } else { 0 }
        s = m.stock
        stock = {
            stone: gain(s.stone, stone), copper: gain(s.copper, copper),
            cap: gain(s.cap, cap), crystal: gain(s.crystal, crystal),
            heart: s.heart + heart,
            coins: gain(s.coins, income + (if mode == 2 { coins * 2 } else { coins })),
        }
        {
            ..m, stock: stock, trips: m.trips + 1,
            pulses: if earned { gain(m.pulses, m.smith) } else { m.pulses },
            best: if depth > m.best { depth } else { m.best },
        }
    }
}

wares : List(Str)
wares = ["stone", "copper", "cap", "crystal"]

# Relocating an occupied building swaps the two lots without buying
# anything twice or removing an upgrade that another system relies on.
move_lot : Model, U64, U64 -> Model
move_lot = |m, src, dest| {
    at = Game.rules.at
    building = at(m.lots, src)
    if building == "" or src == dest { m }
    else {
        match List.set(m.lots, src, at(m.lots, dest)) {
            Ok(first) => match List.set(first, dest, building) {
                Ok(lots) => { ..m, lots: lots }
                Err(_) => m
            }
            Err(_) => m
        }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, order|
    if pid != 1 or List.len(Str.to_utf8(order)) > 96 { m }
    else if order == "use pulse" and m.pulses > 0 { { ..m, pulses: m.pulses - 1 } }
    else if order == "use flare" and m.flares > 0 { { ..m, flares: m.flares - 1 } }
    else if order == "use heal" and m.tonics > 0 { { ..m, tonics: m.tonics - 1 } }
    else {
        parts = Str.split_on(order, " ")
        at = Game.rules.at
        key = at(parts, 1)
        item = at(parts, 2)
        idx = (Game.rules.num)(parts, 1)
        dest = (Game.rules.num)(parts, 2)
        if at(parts, 0) == "haul" { haul(m, order, parts) }
        else if idx < 6 and dest < 6 and order == "move ${idx.to_str()} ${dest.to_str()}" { move_lot(m, idx, dest) }
        else if idx < 6 and order == "build ${idx.to_str()} ${item}" { build(m, idx, item) }
        else if order == "buy ${key}" and contains(goods, key) { purchase(m, key, m.lots) }
        else if order == "sell ${key}" and contains(wares, key) { sell(m, key) }
        else if idx < 3 and order == "quest ${idx.to_str()}" { deliver(m, idx) }
        else { m }
    }

# Quotes and orders use the same prices. All strings included in the
# public records below are drawn from the fixed catalogs above.
boolean : Bool -> Str
boolean = |b| if b { "true" } else { "false" }

amounts : Stock -> Str
amounts = |s|
    "\"stone\":${s.stone.to_str()},\"copper\":${s.copper.to_str()},\"cap\":${s.cap.to_str()},\"crystal\":${s.crystal.to_str()},\"heart\":${s.heart.to_str()},\"coins\":${s.coins.to_str()}"

price : Model, Str -> Str
price = |m, key| {
    c = cost(m, key)
    full = level(m, key) >= maximum(key)
    ready = !full and affords(m.stock, c)
    "\"${key}\":{\"cost\":{${amounts(c)}},\"ready\":${boolean(ready)},\"max\":${boolean(full)}}"
}

quest : Request -> Str
quest = |q| {
    g = q.reward
    reward = "\"coins\":${g.coins.to_str()},\"pulses\":${g.pulses.to_str()},\"flares\":${g.flares.to_str()},\"tonics\":${g.tonics.to_str()}"
    "{\"done\":${q.done.to_str()},\"phase\":${q.phase.to_str()},\"need\":\"${q.need}\",\"cost\":{${amounts(q.cost)}},\"reward\":{${reward}},\"ready\":${boolean(q.ready)}}"
}

records : Model -> Str
records = |m| {
    prices = Str.join_with(List.map(List.concat(buildings, goods), |k| price(m, k)), ",")
    sale = Str.join_with(List.map(wares, |k| "\"${k}\":${value(k).to_str()}"), ",")
    levels = Str.join_with(List.map(buildings, |k| "\"${k}\":${level(m, k).to_str()}"), ",")
    lots = Str.join_with(List.map(m.lots, |k| "\"${k}\""), ",")
    quests = Str.join_with(List.map([0, 1, 2], |i| quest(request(m, i))), ",")
    count = m.nella + m.bram + m.ivo
    tools = "\"pulses\":${m.pulses.to_str()},\"flares\":${m.flares.to_str()},\"tonics\":${m.tonics.to_str()},\"drill\":${m.drill.to_str()},\"boots\":${m.boots.to_str()}"
    "{${amounts(m.stock)},${tools},${levels},\"trips\":${m.trips.to_str()},\"best\":${m.best.to_str()},\"layer\":${layer(m).to_str()},\"questCount\":${count.to_str()},\"lots\":[${lots}],\"quests\":[${quests}],\"prices\":{${prices}},\"sell\":{${sale}}}"
}

snapshot : Model -> Str
snapshot = |m| {
    s = m.stock
    Str.join_with([
        "BH1", s.stone.to_str(), s.copper.to_str(), s.cap.to_str(), s.crystal.to_str(), s.heart.to_str(), s.coins.to_str(),
        m.pulses.to_str(), m.flares.to_str(), m.tonics.to_str(), m.drill.to_str(), m.boots.to_str(),
        m.store.to_str(), m.garden.to_str(), m.clinic.to_str(), m.smith.to_str(), m.inn.to_str(), m.bell.to_str(),
        m.nella.to_str(), m.bram.to_str(), m.ivo.to_str(), m.trips.to_str(), m.best.to_str(), Str.join_with(m.lots, ","),
    ], "|")
}

valid_lots : Model -> Bool
valid_lots = |m| {
    zero : U64
    zero = 0
    List.len(m.lots) == 6 and List.all(m.lots, |k| k == "" or contains(buildings, k))
        and List.all(buildings, |k| {
            count = List.fold(m.lots, zero, |n, lot| if lot == k { n + 1 } else { n })
            if level(m, k) == 0 { count == 0 } else { count == 1 }
        })
}

restore : Str -> Model
restore = |raw| if List.len(Str.to_utf8(raw)) > 1024 { init(0) } else {
    p = Str.split_on(raw, "|")
    num = Game.rules.num
    s = {
        stone: num(p, 1), copper: num(p, 2), cap: num(p, 3), crystal: num(p, 4), heart: num(p, 5), coins: num(p, 6),
    }
    m = {
        stock: s, pulses: num(p, 7), flares: num(p, 8), tonics: num(p, 9), drill: num(p, 10), boots: num(p, 11),
        store: num(p, 12), garden: num(p, 13), clinic: num(p, 14), smith: num(p, 15), inn: num(p, 16), bell: num(p, 17),
        nella: num(p, 18), bram: num(p, 19), ivo: num(p, 20), trips: num(p, 21), best: num(p, 22),
        lots: Str.split_on((Game.rules.at)(p, 23), ","),
    }
    if s.stone <= limit and s.copper <= limit and s.cap <= limit and s.crystal <= limit and s.heart <= limit and s.coins <= limit
        and m.nella <= limit and m.bram <= limit and m.ivo <= limit and m.trips <= limit and m.best <= 1000000
        and List.all(List.concat(buildings, goods), |k| level(m, k) <= maximum(k))
        and s.heart + m.bell <= m.trips and valid_lots(m) and snapshot(m) == raw { m }
    else { init(0) }
}

view : Model -> Str
view = |m| "Bell Hollow · Layer ${layer(m).to_str()} · ${m.stock.coins.to_str()} coins"

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Oracles: first seam, independent purchases, passive output and the
# conservation of hearts across a bell upgrade. No empty trip can pay.
opening = update(init(0), 1, "haul 0 3 2 1 0 0 0 0")
expect {
    homestead = update(opening, 1, "build 2 store")
    moved = update(homestead, 1, "move 2 5")
    (Game.rules.at)(moved.lots, 5) == "store" and (Game.rules.at)(moved.lots, 2) == ""
    and restore(snapshot(moved)) == moved and update(moved, 1, "move 5 2") == homestead
    and update(moved, 1, "move 5 6") == moved and update(moved, 1, "move 1 5") == moved
}
expect opening.trips == 1 and opening.best == 3 and opening.stock.stone == 2
expect {
    store = update(opening, 1, "build 4 store")
    store.store == 1 and store.stock == empty and restore(snapshot(store)) == store
    and update(store, 1, "build 0 store") == store
    and update(store, 2, "use flare") == store
}
expect {
    first = update(opening, 1, "quest 0")
    second = update(first, 1, "quest 1")
    second.stock == { ..empty, coins: 11 } and second.flares == 2 and second.pulses == 2
    and second.nella == 1 and second.bram == 1 and update(second, 1, "quest 1") == second
}
expect {
    rich = update(init(0), 1, "haul 2 61 3 5 0 1 1 6")
    bell = update(rich, 1, "build 1 bell")
    smith = update(bell, 1, "build 0 smith")
    idle = update(smith, 1, "haul 0 0 0 0 0 0 0 0")
    working = update(idle, 1, "haul 0 4 3 0 0 0 0 0")
    layer(bell) == 2 and bell.stock.heart == 0 and idle.stock.coins == 12 and idle.pulses == 1
    and working.stock.coins == 13 and working.pulses == 2 and restore(snapshot(working)) == working
}
expect update(opening, 1, "haul 0 1 12 1 0 0 0 0") == opening
expect update(opening, 1, "haul 0 1 18446744073709551615 1 0 0 0 0") == opening
expect restore(Str.concat(snapshot(opening), "x")) == init(0)
