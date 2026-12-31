import lib.RocApart
import lib.RocJson
import sector.Sector
import econ.Currency
import social.Identity
import social.Chat
import json.JsonText
import lib.RocText
import primitives.OptionalCap

# Star Sector BBS: Trade Wars 2002-inspired sector-trading door game.
# Pure deterministic Roc wrapping id-star-sector, id-economy, and id-social.
# No host clock, RNG, or network calls required.

TradeRecord : {
    day : U64,
    sector : U64,
    side : Str,
    good : Str,
    qty : U64,
    unit_price : U64,
    total : U64,
}

SectorDef : {
    id : U64,
    name : Str,
    kind : Str,
    links : List(U64),
    hazard : U64,
    beacon_bonus : U64,
    fuel_price : U64,
}

QuotePair : {
    ore_buy : U64,
    ore_sell : U64,
    org_buy : U64,
    org_sell : U64,
    eq_buy : U64,
    eq_sell : U64,
}

ShipUpgrades : {
    cargo : U64,
    hull : U64,
    engine : U64,
    shields : U64,
}

CargoHold : {
    ore : U64,
    organics : U64,
    equipment : U64,
}

HintTrade : {
    good : Str,
    dest : U64,
    buy : U64,
    sell : U64,
    qty : U64,
    profit : U64,
}

HintSell : {
    good : Str,
    qty : U64,
    here : U64,
    dest : U64,
    sell : U64,
    value : U64,
}

Model : {
    seed : U64,
    day : U64,
    turns_left : U64,
    sector : U64,
    hull : U64,
    fuel : U64,
    cargo : CargoHold,
    upgrades : ShipUpgrades,
    bank : Currency.Bank,
    core_state : Sector.State,
    core_actions : List(Sector.Action),
    chat : Chat.State,
    chat_clock : U64,
    callsign : Str,
    visited : List(U64),
    claimed_beacons : List(U64),
    trades : List(TradeRecord),
    warps : U64,
    contract_met : Bool,
    phase : Str,
    notice : Str,
    inspect : Str,
    route_target : U64,
    log : List(Str),
    history : List(Str),
    level : U64,
    hints_used : U64,
    hint_debt : U64,
    base_level : U64,
    base_hints : U64,
    base_debt : U64,
    base_callsign : Str,
}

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
        init,
        update: |m, line| update(m, 1, line),
        view,
    }
}

# --- Constants ---------------------------------------------------------------

turns_per_day : U64
turns_per_day = 24

sector_count : U64
sector_count = 12

contract_goal : U64
contract_goal = 2500

# Contract deadline: meet the goal by this day or the charter is revoked.
# This is what makes nextday-spam a loss instead of an interest farm.
contract_deadline_day : U64
contract_deadline_day = 14

# Hint economy: capped per contract, flat fee, unpaid part becomes score debt.
hint_cost : U64
hint_cost = 50

hint_cap : U64
hint_cap = 3

max_history : U64
max_history = 2000

start_credits : U64
start_credits = 400

market_seed_pool : U64
market_seed_pool = 500000

treasury_seed_pool : U64
treasury_seed_pool = 200000

bank_interest_bps : U64
bank_interest_bps = 25

max_upgrade_level : U64
max_upgrade_level = 5

max_log_entries : U64
max_log_entries = 8

max_trade_history : U64
max_trade_history = 24

acct_pilot : Str
acct_pilot = "pilot"

acct_savings : Str
acct_savings = "savings"

acct_market : Str
acct_market = "market"

acct_stardock : Str
acct_stardock = "stardock"

acct_treasury : Str
acct_treasury = "treasury"

currency_code : Str
currency_code = "CR"

# --- Ship specs --------------------------------------------------------------

cargo_cap : ShipUpgrades -> U64
cargo_cap = |u| 20 + (u.cargo - 1) * 15

cargo_used : CargoHold -> U64
cargo_used = |c| c.ore + c.organics + c.equipment

max_hull : ShipUpgrades -> U64
max_hull = |u| 100 + (u.hull - 1) * 30

max_fuel : ShipUpgrades -> U64
max_fuel = |u| 30 + (u.engine - 1) * 10

warp_fuel_cost : ShipUpgrades -> U64
warp_fuel_cost = |u|
    if u.engine >= 5 { 1 }
    else if u.engine >= 3 { 2 }
    else { 3 }

shield_pct : ShipUpgrades -> U64
shield_pct = |u| 20 + (u.shields - 1) * 15

upgrade_level : ShipUpgrades, Str -> U64
upgrade_level = |u, part| match part {
    "cargo" => u.cargo
    "hull" => u.hull
    "engine" => u.engine
    "shields" => u.shields
    _ => 0
}

upgrade_cost : U64, U64, Str -> U64
upgrade_cost = |sector_id, current_lvl, _part| {
    base = 200 * current_lvl
    # Sector 4 (Terra Stardock) offers base price; remote drydock adds 25%.
    if sector_id == 4 { base } else { base + base / 4 }
}

upgrade_equity : ShipUpgrades -> U64
upgrade_equity = |u| {
    part_eq = |lvl| if lvl <= 1 { 0 } else { (lvl - 1) * lvl * 100 }
    part_eq(u.cargo) + part_eq(u.hull) + part_eq(u.engine) + part_eq(u.shields)
}

# --- Economy helpers ---------------------------------------------------------

init_bank : Currency.Bank
init_bank = {
    spec : Currency.CurrencySpec
    spec = { code: currency_code, decimals: 0, symbol: "CR " }
    b1 = Currency.register_currency(Currency.empty, spec) ?? Currency.empty
    b2 = Currency.mint(b1, currency_code, acct_pilot, start_credits, "starting capital") ?? b1
    b3 = Currency.mint(b2, currency_code, acct_market, market_seed_pool, "port liquidity pool") ?? b2
    Currency.mint(b3, currency_code, acct_treasury, treasury_seed_pool, "sector reserve pool") ?? b3
}

pilot_credits : Model -> U64
pilot_credits = |m| Currency.balance_of(m.bank, acct_pilot, currency_code)

savings_balance : Model -> U64
savings_balance = |m| Currency.balance_of(m.bank, acct_savings, currency_code)

# --- Social helpers ----------------------------------------------------------

post_seed_msg : Chat.State, Str, Str, U64 -> Chat.State
post_seed_msg = |state, sender, body, timestamp_ms|
    match Chat.post(state, {
        channel: Global,
        sender,
        body,
        timestamp_ms,
        reply_to: Err(NoParent),
    }) {
        Ok(res) => res.state
        Err(_) => state
    }

init_chat : U64 -> Chat.State
init_chat = |seed| {
    rate : Chat.RateLimit
    rate = { window_ms: 1000, max_messages: 10 }
    base = Chat.empty(12, rate)
    s1 = post_seed_msg(base, "stardock-ops", "Terra Stardock [S4]: hull, fuel & upgrades open. Safe flights!", 100)
    flavor = if seed % 2 == 0 {
        "Markets drift daily. Compare port bids before you haul."
    } else {
        "Rim lanes shift by seed. Scan before you commit fuel."
    }
    post_seed_msg(s1, "trader-vega", flavor, 200)
}

default_callsign : U64 -> Str
default_callsign = |seed|
    if seed == 0 { "rookie-pilot" } else { "pilot-${seed.to_str()}" }

# --- Star-sector topology (12 seeded sectors) --------------------------------

has_u64 : List(U64), U64 -> Bool
has_u64 = |items, target| List.any(items, |x| x == target)

add_unique_u64 : List(U64), U64 -> List(U64)
add_unique_u64 = |items, value|
    if has_u64(items, value) { items } else { List.append(items, value) }

core_port_for : U64 -> Try(Sector.Port, [NotCore])
core_port_for = |sector_id| match sector_id {
    1 => Ok(Sector.Port.Hub)
    2 => Ok(Sector.Port.Mine)
    3 => Ok(Sector.Port.Garden)
    _ => Err(NotCore)
}

base_links : U64 -> List(U64)
base_links = |id| match id {
    1 => [2, 3, 4, 5]
    2 => [1, 3, 6, 7]
    3 => [1, 2, 8, 9]
    4 => [1, 5, 8, 10]
    5 => [1, 4, 6, 11]
    6 => [2, 5, 7, 11]
    7 => [2, 6, 10, 12]
    8 => [3, 4, 9, 12]
    9 => [3, 8, 10, 12]
    10 => [4, 7, 9, 11, 12]
    11 => [5, 6, 10, 12]
    12 => [7, 8, 9, 10, 11]
    _ => []
}

# Deterministic extra bidirectional shortcut lane per non-zero seed.
bonus_edge : U64 -> { a : U64, b : U64 }
bonus_edge = |seed|
    if seed == 0 {
        { a: 4, b: 12 }
    } else {
        pick = (seed * 2654435761) % 4
        if pick == 0 { { a: 4, b: 12 } }
        else if pick == 1 { { a: 5, b: 10 } }
        else if pick == 2 { { a: 6, b: 9 } }
        else { { a: 7, b: 8 } }
    }

sector_links : U64, U64 -> List(U64)
sector_links = |seed, id| {
    raw = base_links(id)
    if seed == 0 {
        raw
    } else {
        e = bonus_edge(seed)
        if id == e.a { add_unique_u64(raw, e.b) }
        else if id == e.b { add_unique_u64(raw, e.a) }
        else { raw }
    }
}

sector_def : U64, U64 -> SectorDef
sector_def = |seed, id| {
    links = sector_links(seed, id)
    jitter = if seed == 0 { 0 } else { (seed * 31 + id * 17) % 3 }
    match id {
        1 => { id: 1, name: "Sol Hub", kind: "hub", links, hazard: 0, beacon_bonus: 0, fuel_price: Sector.fuel_price(Sector.Port.Hub) + 1 }
        2 => { id: 2, name: "Ceres Mine", kind: "mine", links, hazard: 0, beacon_bonus: 0, fuel_price: Sector.fuel_price(Sector.Port.Mine) + 1 }
        3 => { id: 3, name: "Eden Garden", kind: "garden", links, hazard: 0, beacon_bonus: 0, fuel_price: Sector.fuel_price(Sector.Port.Garden) + 1 }
        4 => { id: 4, name: "Terra Stardock", kind: "stardock", links, hazard: 0, beacon_bonus: 0, fuel_price: 2 }
        5 => { id: 5, name: "Valkyrie Outpost", kind: "port", links, hazard: 0, beacon_bonus: 25 + jitter * 10, fuel_price: 2 }
        6 => { id: 6, name: "Kestrel Drift", kind: "asteroids", links, hazard: 14 + jitter * 4, beacon_bonus: 45 + jitter * 10, fuel_price: 4 }
        7 => { id: 7, name: "Ironclad Foundry", kind: "port", links, hazard: 0, beacon_bonus: 30 + jitter * 10, fuel_price: 3 }
        8 => { id: 8, name: "Verdant Relay", kind: "port", links, hazard: 0, beacon_bonus: 30 + jitter * 10, fuel_price: 3 }
        9 => { id: 9, name: "Saffron Nebula", kind: "patrol", links, hazard: 18 + jitter * 4, beacon_bonus: 60 + jitter * 15, fuel_price: 4 }
        10 => { id: 10, name: "Orion Exchange", kind: "port", links, hazard: 0, beacon_bonus: 40 + jitter * 10, fuel_price: 3 }
        11 => { id: 11, name: "Redline Belt", kind: "asteroids", links, hazard: 22 + jitter * 5, beacon_bonus: 70 + jitter * 15, fuel_price: 5 }
        12 => { id: 12, name: "Apex Terminus", kind: "patrol", links, hazard: 20 + jitter * 5, beacon_bonus: 90 + jitter * 20, fuel_price: 4 }
        _ => { id: 0, name: "Unknown Void", kind: "void", links: [], hazard: 0, beacon_bonus: 0, fuel_price: 9 }
    }
}

sector_glyph : Str -> Str
sector_glyph = |kind| match kind {
    "hub" => "H"
    "mine" => "M"
    "garden" => "G"
    "stardock" => "D"
    "port" => "$"
    "asteroids" => "*"
    "patrol" => "!"
    _ => "?"
}

# --- Commodity markets & arbitrage pricing -----------------------------------

drift : U64, U64, U64, U64 -> U64
drift = |seed, day, sector_id, salt|
    if seed == 0 and day == 1 {
        0
    } else {
        ((seed * 73 + day * 41 + sector_id * 19 + salt * 29) * 48271 % 65521) % 7
    }

clamp_spread : U64, U64 -> { buy : U64, sell : U64 }
clamp_spread = |buy_raw, sell_raw| {
    buy_v = if buy_raw < 4 { 4 } else { buy_raw }
    sell_v = if sell_raw >= buy_v { buy_v - 1 } else if sell_raw < 2 { 2 } else { sell_raw }
    { buy: buy_v, sell: sell_v }
}

# Base quotes for Core sectors (1..3) derive directly from id-star-sector's Sector.quote (x5).
# All ports maintain strict sell < buy spread so single-port churning cannot create free credits.
sector_quotes : U64, U64, U64 -> QuotePair
sector_quotes = |seed, day, id| {
    d_ore = drift(seed, day, id, 1)
    d_org = drift(seed, day, id, 2)
    d_eq = drift(seed, day, id, 3)
    match core_port_for(id) {
        Ok(port) => {
            q_ore = Sector.quote(port, Sector.Goods.Ore)
            q_food = Sector.quote(port, Sector.Goods.Food)
            eq_base = match port {
                Sector.Port.Hub => { b: 58, s: 52 }
                Sector.Port.Mine => { b: 68, s: 62 }
                Sector.Port.Garden => { b: 78, s: 72 }
            }
            ore_p = clamp_spread(q_ore.buy * 5 + d_ore, q_ore.sell * 5 + drift(seed, day, id, 11))
            org_p = clamp_spread(q_food.buy * 5 + d_org, q_food.sell * 5 + drift(seed, day, id, 12))
            eq_p = clamp_spread(eq_base.b + d_eq, eq_base.s + drift(seed, day, id, 13))
            { ore_buy: ore_p.buy, ore_sell: ore_p.sell, org_buy: org_p.buy, org_sell: org_p.sell, eq_buy: eq_p.buy, eq_sell: eq_p.sell }
        }
        Err(NotCore) => {
            raw = match id {
                4 => { ob: 34, os: 30, fb: 40, fs: 36, eb: 64, es: 59 }
                5 => { ob: 24, os: 20, fb: 28, fs: 24, eb: 62, es: 56 }
                6 => { ob: 14, os: 11, fb: 44, fs: 39, eb: 66, es: 60 }
                7 => { ob: 46, os: 42, fb: 36, fs: 31, eb: 40, es: 36 }
                8 => { ob: 30, os: 26, fb: 15, fs: 12, eb: 70, es: 64 }
                9 => { ob: 38, os: 34, fb: 50, fs: 45, eb: 58, es: 52 }
                10 => { ob: 36, os: 32, fb: 32, fs: 28, eb: 36, es: 32 }
                11 => { ob: 12, os: 9, fb: 46, fs: 41, eb: 68, es: 62 }
                _ => { ob: 44, os: 39, fb: 24, fs: 20, eb: 84, es: 78 }
            }
            ore_p = clamp_spread(raw.ob + d_ore, raw.os + drift(seed, day, id, 11))
            org_p = clamp_spread(raw.fb + d_org, raw.fs + drift(seed, day, id, 12))
            eq_p = clamp_spread(raw.eb + d_eq, raw.es + drift(seed, day, id, 13))
            { ore_buy: ore_p.buy, ore_sell: ore_p.sell, org_buy: org_p.buy, org_sell: org_p.sell, eq_buy: eq_p.buy, eq_sell: eq_p.sell }
        }
    }
}

buy_price : QuotePair, Str -> U64
buy_price = |q, good| match good {
    "ore" => q.ore_buy
    "organics" => q.org_buy
    "equipment" => q.eq_buy
    _ => 0
}

sell_price : QuotePair, Str -> U64
sell_price = |q, good| match good {
    "ore" => q.ore_sell
    "organics" => q.org_sell
    "equipment" => q.eq_sell
    _ => 0
}

cargo_of : CargoHold, Str -> U64
cargo_of = |c, good| match good {
    "ore" => c.ore
    "organics" => c.organics
    "equipment" => c.equipment
    _ => 0
}

set_cargo : CargoHold, Str, U64 -> CargoHold
set_cargo = |c, good, qty| match good {
    "ore" => { ..c, ore: qty }
    "organics" => { ..c, organics: qty }
    "equipment" => { ..c, equipment: qty }
    _ => c
}

normalize_good : Str -> Try(Str, [BadGood])
normalize_good = |raw| match lower_ascii(raw) {
    "ore" | "o" => Ok("ore")
    "organics" | "org" | "food" | "f" => Ok("organics")
    "equipment" | "equip" | "eq" | "e" => Ok("equipment")
    _ => Err(BadGood)
}

# --- Net worth & rank --------------------------------------------------------

cargo_value : Model -> U64
cargo_value = |m| {
    q = sector_quotes(m.seed, m.day, m.sector)
    m.cargo.ore * q.ore_sell + m.cargo.organics * q.org_sell + m.cargo.equipment * q.eq_sell
}

net_worth : Model -> U64
net_worth = |m|
    pilot_credits(m) + savings_balance(m) + cargo_value(m) + upgrade_equity(m.upgrades)

# Escalation: each won contract raises the goal and tightens the deadline.
goal_for : U64 -> U64
goal_for = |level| contract_goal + (if level <= 1 { 0 } else { (level - 1) * 1500 })

deadline_for : U64 -> U64
deadline_for = |level| {
    cut = if level <= 1 { 0 } else if level - 1 > 6 { 6 } else { level - 1 }
    contract_deadline_day - cut
}

score_of : Model -> U64
score_of = |m| {
    worth = net_worth(m)
    if worth > m.hint_debt { worth - m.hint_debt } else { 0 }
}

grade_for : Model -> Str
grade_for = |m|
    if m.phase == "lost" { "F" }
    else if !m.contract_met { "-" }
    else if m.day * 2 <= deadline_for(m.level) and m.hints_used == 0 { "S" }
    else if m.day * 2 <= deadline_for(m.level) { "A" }
    else if m.day + 3 <= deadline_for(m.level) { "B" }
    else { "C" }

rank_for : U64 -> Str
rank_for = |worth|
    if worth >= 10000 { "Sector Mogul" }
    else if worth >= 5000 { "Syndicate Captain" }
    else if worth >= contract_goal { "Free Trader" }
    else if worth >= 1000 { "Courier" }
    else { "Deckhand" }

# --- Core id-star-sector sync ------------------------------------------------

record_core_action : Model, Sector.Action -> Model
record_core_action = |m, action| {
    if List.len(m.core_actions) >= 256 {
        m
    } else {
        applied = match action {
            Sector.Action.Jump(port) => Sector.travel(m.core_state, port)
            Sector.Action.Purchase(order) => Sector.buy(m.core_state, order.goods, order.units)
            Sector.Action.Offload(order) => Sector.sell(m.core_state, order.goods, order.units)
            Sector.Action.Refill(units) => Sector.refuel(m.core_state, units)
        }
        match applied {
            Ok(next_core) => {
                ..m,
                core_state: next_core,
                core_actions: List.append(m.core_actions, action),
            }
            Err(_) => m
        }
    }
}

# --- BFS shortest warp path --------------------------------------------------

find_parent : List({ node : U64, path : List(U64) }), U64 -> Try(List(U64), [NotFound])
find_parent = |queue, target| match List.find_first(queue, |item| item.node == target) {
    Ok(item) => Ok(item.path)
    Err(NotFound) => Err(NotFound)
}

bfs_route : U64, U64, U64 -> List(U64)
bfs_route = |seed, start, goal|
    if start == goal { [start] }
    else if start < 1 or start > sector_count or goal < 1 or goal > sector_count { [] }
    else { bfs_step(seed, [{ node: start, path: [start] }], [start], goal) }

bfs_step : U64, List({ node : U64, path : List(U64) }), List(U64), U64 -> List(U64)
bfs_step = |seed, queue, seen, goal| match List.first(queue) {
    Err(ListWasEmpty) => []
    Ok(cur) => {
        rest = List.drop_first(queue, 1)
        neighbors = sector_links(seed, cur.node)
        if has_u64(neighbors, goal) {
            List.append(cur.path, goal)
        } else {
            expanded = List.fold(neighbors, { q: rest, s: seen }, |acc, n| {
                if has_u64(acc.s, n) { acc }
                else {
                    {
                        q: List.append(acc.q, { node: n, path: List.append(cur.path, n) }),
                        s: List.append(acc.s, n),
                    }
                }
            })
            bfs_step(seed, expanded.q, expanded.s, goal)
        }
    }
}

# --- Initialization & state helpers ------------------------------------------

init : U64 -> Model
init = |raw_seed| {
    seed = raw_seed % 1000000
    upgrades : ShipUpgrades
    upgrades = { cargo: 1, hull: 1, engine: 1, shields: 1 }
    {
        seed,
        day: 1,
        turns_left: turns_per_day,
        sector: 1,
        hull: max_hull(upgrades),
        fuel: max_fuel(upgrades),
        cargo: { ore: 0, organics: 0, equipment: 0 },
        upgrades,
        bank: init_bank,
        core_state: Sector.start({}),
        core_actions: [],
        chat: init_chat(seed),
        chat_clock: 1000,
        callsign: default_callsign(seed),
        visited: [1],
        claimed_beacons: [],
        trades: [],
        warps: 0,
        contract_met: Bool.False,
        phase: "in_progress",
        notice: "Docked at Sol Hub [S1]. Reach ${contract_goal.to_str()} CR score by day ${contract_deadline_day.to_str()}. Type help.",
        inspect: "",
        route_target: 0,
        log: ["Day 1: Launched from Sol Hub [S1] with ${start_credits.to_str()} CR."],
        history: [],
        level: 1,
        hints_used: 0,
        hint_debt: 0,
        base_level: 1,
        base_hints: 0,
        base_debt: 0,
        base_callsign: "",
    }
}

## Answer a command in the notice line and close any open report.
reply : Model, Str -> Model
reply = |m, notice| { ..m, notice, inspect: "" }

## Reject invalid input loudly, consuming nothing and keeping any open report.
reject : Model, Str -> Model
reject = |m, msg| { ..m, notice: "ERROR: ${msg}" }

## Open a report, such as the map or the market.
show : Model, Str, Str -> Model
show = |m, inspect, notice| { ..m, inspect, notice }

append_log : List(Str), Str -> List(Str)
append_log = |entries, msg| {
    next = List.append(entries, msg)
    if List.len(next) > max_log_entries { List.drop_first(next, List.len(next) - max_log_entries) } else { next }
}

append_trade : List(TradeRecord), TradeRecord -> List(TradeRecord)
append_trade = |entries, rec| {
    next = List.append(entries, rec)
    if List.len(next) > max_trade_history { List.drop_first(next, List.len(next) - max_trade_history) } else { next }
}

check_contract : Model -> Model
check_contract = |m| {
    worth = score_of(m)
    if m.phase == "lost" {
        m
    } else if worth >= goal_for(m.level) and !m.contract_met {
        {
            ..m,
            contract_met: Bool.True,
            phase: "won",
            notice: "${m.notice} CONTRACT MET! Grade ${grade_for({ ..m, contract_met: Bool.True })} Rank: ${rank_for(worth)} (next contract unlocked).",
            log: append_log(m.log, "Day ${m.day.to_str()}: Contract met at ${worth.to_str()} CR (${rank_for(worth)})."),
        }
    } else {
        m
    }
}

record_cmd : Model, Str -> Model
record_cmd = |m, canonical| { ..m, history: List.append(m.history, canonical), inspect: "" }

require_active : Model -> Try({}, Str)
require_active = |m|
    if m.phase == "lost" { Err("Ship disabled! Run next or reset to start a new voyage.") }
    else { Ok({}) }

require_turn : Model -> Try({}, Str)
require_turn = |m|
    if m.phase == "lost" { Err("Ship disabled! Run next or reset to start a new voyage.") }
    else if m.turns_left == 0 { Err("Out of turns for Day ${m.day.to_str()}. Run nextday to refresh.") }
    else { Ok({}) }

# Canonical unsigned integer: digits only, no sign, no leading zeros, bounded.
parse_canonical_u64 : Str -> Try(U64, [BadNumber])
parse_canonical_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.is_empty(bytes) or List.len(bytes) > 10 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(BadNumber)
    } else if List.len(bytes) > 1 and (List.first(bytes) ?? 48) == 48 {
        Err(BadNumber)
    } else {
        match U64.from_str(raw) {
            Ok(n) => Ok(n)
            Err(_) => Err(BadNumber)
        }
    }
}

# --- Command handlers --------------------------------------------------------

handle_warp : Model, Str -> Model
handle_warp = |m, raw_target| match require_turn(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => match parse_canonical_u64(raw_target) {
        Err(_) => reject(m, "Usage: warp <sector 1-${sector_count.to_str()}>")
        Ok(dest) => {
            links = sector_links(m.seed, m.sector)
            fuel_cost = warp_fuel_cost(m.upgrades)
            if dest < 1 or dest > sector_count {
                reply(m, "No sector S${dest.to_str()}. Valid range: 1..${sector_count.to_str()}.")
            } else if dest == m.sector {
                reply(m, "Already in Sector S${dest.to_str()}.")
            } else if !has_u64(links, dest) {
                reply(m, "No direct warp lane S${m.sector.to_str()} -> S${dest.to_str()}. Try: route ${dest.to_str()}")
            } else if m.fuel < fuel_cost {
                reply(m, "Low fuel (${m.fuel.to_str()}/${fuel_cost.to_str()} needed). Run refuel.")
            } else {
                def = sector_def(m.seed, dest)
                # First-visit beacon salvage bonus from treasury (conserved transfer).
                beacon_res =
                    if def.beacon_bonus > 0 and !has_u64(m.claimed_beacons, dest) {
                        match Currency.transfer(m.bank, currency_code, acct_treasury, acct_pilot, def.beacon_bonus, "beacon salvage S${dest.to_str()}") {
                            Ok(nb) => { bank: nb, claimed: List.append(m.claimed_beacons, dest), msg: " Salvage beacon +${def.beacon_bonus.to_str()} CR!" }
                            Err(_) => { bank: m.bank, claimed: m.claimed_beacons, msg: "" }
                        }
                    } else {
                        { bank: m.bank, claimed: m.claimed_beacons, msg: "" }
                    }
                # Hazard / patrol encounter mitigated by shields.
                mit = shield_pct(m.upgrades)
                raw_dmg = if def.hazard == 0 { 0 } else {
                    roll = (m.seed * 31 + m.day * 17 + m.warps * 13 + dest * 7) % 10
                    if roll < 6 { def.hazard } else { 0 }
                }
                hull_dmg = if raw_dmg == 0 { 0 } else {
                    reduced = (raw_dmg * (100 - mit)) / 100
                    if reduced == 0 { 1 } else { reduced }
                }
                next_hull = if hull_dmg >= m.hull { 0 } else { m.hull - hull_dmg }
                dmg_note =
                    if hull_dmg == 0 { "" }
                    else if def.kind == "asteroids" { " Asteroid strike -${hull_dmg.to_str()} hull (${mit.to_str()}% shields)." }
                    else { " Patrol skirmish -${hull_dmg.to_str()} hull (${mit.to_str()}% shields)." }
                next_phase = if next_hull == 0 { "lost" } else { m.phase }
                final_note = "Warped S${m.sector.to_str()} -> S${dest.to_str()} (${def.name}), -${fuel_cost.to_str()} fuel.${beacon_res.msg}${dmg_note}"
                moved : Model
                moved = {
                    ..m,
                    sector: dest,
                    fuel: m.fuel - fuel_cost,
                    hull: next_hull,
                    turns_left: m.turns_left - 1,
                    bank: beacon_res.bank,
                    visited: add_unique_u64(m.visited, dest),
                    claimed_beacons: beacon_res.claimed,
                    warps: m.warps + 1,
                    phase: next_phase,
                    notice: if next_phase == "lost" { "${final_note} Hull breached! Run next or reset." } else { final_note },
                    log: append_log(m.log, "Day ${m.day.to_str()}: S${m.sector.to_str()}->S${dest.to_str()} (${def.name}).${dmg_note}"),
                }
                synced = match core_port_for(dest) {
                    Ok(port) => record_core_action(moved, Sector.Action.Jump(port))
                    Err(NotCore) => moved
                }
                check_contract(record_cmd(synced, "warp ${dest.to_str()}"))
            }
        }
    }
}

handle_buy : Model, Str, Str -> Model
handle_buy = |m, raw_good, raw_qty| match require_turn(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => match normalize_good(raw_good) {
        Err(BadGood) => reject(m, "Unknown commodity '${raw_good}'. Use: ore | organics | equipment")
        Ok(good) => match parse_canonical_u64(raw_qty) {
            Err(_) => reject(m, "Usage: buy <ore|organics|equipment> <qty>")
            Ok(qty) => {
                cap = cargo_cap(m.upgrades)
                used = cargo_used(m.cargo)
                if qty == 0 {
                    reject(m, "Quantity must be at least 1.")
                } else if qty > cap or used + qty > cap {
                    free = cap - used
                    reply(m, "Cargo hold too small (${free.to_str()} free of ${cap.to_str()}).")
                } else {
                    q = sector_quotes(m.seed, m.day, m.sector)
                    price = buy_price(q, good)
                    total = price * qty
                    if pilot_credits(m) < total {
                        reply(m, "Need ${total.to_str()} CR (${qty.to_str()} x ${price.to_str()}). Have ${pilot_credits(m).to_str()} CR.")
                    } else {
                        match Currency.transfer(m.bank, currency_code, acct_pilot, acct_market, total, "buy ${qty.to_str()} ${good} S${m.sector.to_str()}") {
                            Err(_) => reply(m, "Trade declined by bank ledger.")
                            Ok(next_bank) => {
                                trade : TradeRecord
                                trade = { day: m.day, sector: m.sector, side: "buy", good, qty, unit_price: price, total }
                                bought : Model
                                bought = {
                                    ..m,
                                    bank: next_bank,
                                    cargo: set_cargo(m.cargo, good, cargo_of(m.cargo, good) + qty),
                                    turns_left: m.turns_left - 1,
                                    trades: append_trade(m.trades, trade),
                                    notice: "Bought ${qty.to_str()} ${good} @ ${price.to_str()} CR (-${total.to_str()} CR).",
                                    log: append_log(m.log, "Day ${m.day.to_str()}: Buy ${qty.to_str()} ${good} @${price.to_str()} S${m.sector.to_str()}."),
                                }
                                synced = sync_core_trade(bought, "buy", good, qty)
                                check_contract(record_cmd(synced, "buy ${good} ${qty.to_str()}"))
                            }
                        }
                    }
                }
            }
        }
    }
}

handle_sell : Model, Str, Str -> Model
handle_sell = |m, raw_good, raw_qty| match require_turn(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => match normalize_good(raw_good) {
        Err(BadGood) => reject(m, "Unknown commodity '${raw_good}'. Use: ore | organics | equipment")
        Ok(good) => match parse_canonical_u64(raw_qty) {
            Err(_) => reject(m, "Usage: sell <ore|organics|equipment> <qty>")
            Ok(qty) => {
                held = cargo_of(m.cargo, good)
                if qty == 0 {
                    reject(m, "Quantity must be at least 1.")
                } else if held < qty {
                    reply(m, "Only carrying ${held.to_str()} ${good}.")
                } else {
                    q = sector_quotes(m.seed, m.day, m.sector)
                    price = sell_price(q, good)
                    total = price * qty
                    match Currency.transfer(m.bank, currency_code, acct_market, acct_pilot, total, "sell ${qty.to_str()} ${good} S${m.sector.to_str()}") {
                        Err(_) => reply(m, "Port liquidity insufficient.")
                        Ok(next_bank) => {
                            trade : TradeRecord
                            trade = { day: m.day, sector: m.sector, side: "sell", good, qty, unit_price: price, total }
                            sold : Model
                            sold = {
                                ..m,
                                bank: next_bank,
                                cargo: set_cargo(m.cargo, good, held - qty),
                                turns_left: m.turns_left - 1,
                                trades: append_trade(m.trades, trade),
                                notice: "Sold ${qty.to_str()} ${good} @ ${price.to_str()} CR (+${total.to_str()} CR).",
                                log: append_log(m.log, "Day ${m.day.to_str()}: Sell ${qty.to_str()} ${good} @${price.to_str()} S${m.sector.to_str()}."),
                            }
                            synced = sync_core_trade(sold, "sell", good, qty)
                            check_contract(record_cmd(synced, "sell ${good} ${qty.to_str()}"))
                        }
                    }
                }
            }
        }
    }
}

sync_core_trade : Model, Str, Str, U64 -> Model
sync_core_trade = |m, side, good, qty| {
    capped = if qty > 6 { 6 } else { qty }
    match core_port_for(m.sector) {
        Err(NotCore) => m
        Ok(_) => match good {
            "ore" =>
                if side == "buy" { record_core_action(m, Sector.Action.Purchase({ goods: Sector.Goods.Ore, units: capped })) }
                else { record_core_action(m, Sector.Action.Offload({ goods: Sector.Goods.Ore, units: capped })) }
            "organics" =>
                if side == "buy" { record_core_action(m, Sector.Action.Purchase({ goods: Sector.Goods.Food, units: capped })) }
                else { record_core_action(m, Sector.Action.Offload({ goods: Sector.Goods.Food, units: capped })) }
            _ => m
        }
    }
}

handle_refuel : Model, Str -> Model
handle_refuel = |m, raw_qty| match require_turn(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => {
        cap = max_fuel(m.upgrades)
        missing = cap - m.fuel
        if missing == 0 {
            reply(m, "Fuel tank already full (${m.fuel.to_str()}/${cap.to_str()}).")
        } else {
            want_res = if raw_qty == "" { Ok(missing) } else { parse_canonical_u64(raw_qty) }
            match want_res {
                Err(_) => reject(m, "Usage: refuel [qty]")
                Ok(want) => {
                    units = if want > missing { missing } else { want }
                    if units == 0 {
                        reject(m, "Refuel quantity must be at least 1.")
                    } else {
                        price = sector_def(m.seed, m.sector).fuel_price
                        cost = units * price
                        if pilot_credits(m) < cost {
                            reply(m, "Need ${cost.to_str()} CR for ${units.to_str()} fuel (@${price.to_str()} CR).")
                        } else {
                            match Currency.transfer(m.bank, currency_code, acct_pilot, acct_stardock, cost, "refuel ${units.to_str()} S${m.sector.to_str()}") {
                                Err(_) => reply(m, "Refuel payment rejected.")
                                Ok(next_bank) => {
                                    core_u = if units > 9 { 9 } else { units }
                                    refilled = {
                                        ..m,
                                        bank: next_bank,
                                        fuel: m.fuel + units,
                                        turns_left: m.turns_left - 1,
                                        notice: "Refueled +${units.to_str()} fuel @ ${price.to_str()} CR (-${cost.to_str()} CR).",
                                        log: append_log(m.log, "Day ${m.day.to_str()}: Refuel +${units.to_str()} (-${cost.to_str()} CR)."),
                                    }
                                    synced = match core_port_for(m.sector) {
                                        Ok(_) => record_core_action(refilled, Sector.Action.Refill(core_u))
                                        Err(NotCore) => refilled
                                    }
                                    canon = if raw_qty == "" { "refuel" } else { "refuel ${units.to_str()}" }
                                    record_cmd(synced, canon)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

handle_repair : Model, Str -> Model
handle_repair = |m, raw_qty| match require_turn(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => {
        cap = max_hull(m.upgrades)
        missing = cap - m.hull
        if missing == 0 {
            reply(m, "Hull integrity already 100% (${m.hull.to_str()}/${cap.to_str()}).")
        } else {
            want_res = if raw_qty == "" { Ok(missing) } else { parse_canonical_u64(raw_qty) }
            match want_res {
                Err(_) => reject(m, "Usage: repair [hp]")
                Ok(want) => {
                    units = if want > missing { missing } else { want }
                    if units == 0 {
                        reject(m, "Repair amount must be at least 1.")
                    } else {
                        # Repair costs 2 CR/HP at Stardock (S4), 3 CR/HP elsewhere.
                        rate = if m.sector == 4 { 2 } else { 3 }
                        cost = units * rate
                        if pilot_credits(m) < cost {
                            reply(m, "Need ${cost.to_str()} CR to repair ${units.to_str()} HP (@${rate.to_str()} CR/HP).")
                        } else {
                            match Currency.transfer(m.bank, currency_code, acct_pilot, acct_stardock, cost, "repair ${units.to_str()} S${m.sector.to_str()}") {
                                Err(_) => reply(m, "Repair payment rejected.")
                                Ok(next_bank) => {
                                    repaired = {
                                        ..m,
                                        bank: next_bank,
                                        hull: m.hull + units,
                                        turns_left: m.turns_left - 1,
                                        notice: "Repaired +${units.to_str()} hull @ ${rate.to_str()} CR/HP (-${cost.to_str()} CR).",
                                        log: append_log(m.log, "Day ${m.day.to_str()}: Repair +${units.to_str()} HP (-${cost.to_str()} CR)."),
                                    }
                                    canon = if raw_qty == "" { "repair" } else { "repair ${units.to_str()}" }
                                    record_cmd(repaired, canon)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

handle_upgrade : Model, Str -> Model
handle_upgrade = |m, raw_part| match require_turn(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => {
        part = lower_ascii(raw_part)
        lvl = upgrade_level(m.upgrades, part)
        if lvl == 0 {
            reject(m, "Usage: upgrade <cargo|hull|engine|shields>")
        } else if lvl >= max_upgrade_level {
            reply(m, "${part} already at max level ${max_upgrade_level.to_str()}.")
        } else {
            cost = upgrade_cost(m.sector, lvl, part)
            if pilot_credits(m) < cost {
                dock_tip = if m.sector == 4 { "" } else { " (25% cheaper at Stardock S4!)" }
                reply(m, "Need ${cost.to_str()} CR for ${part} L${(lvl + 1).to_str()}${dock_tip}")
            } else {
                match Currency.transfer(m.bank, currency_code, acct_pilot, acct_stardock, cost, "upgrade ${part} L${(lvl + 1).to_str()}") {
                    Err(_) => reply(m, "Upgrade payment rejected.")
                    Ok(next_bank) => {
                        u = m.upgrades
                        next_u : ShipUpgrades
                        next_u = match part {
                            "cargo" => { ..u, cargo: lvl + 1 }
                            "hull" => { ..u, hull: lvl + 1 }
                            "engine" => { ..u, engine: lvl + 1 }
                            _ => { ..u, shields: lvl + 1 }
                        }
                        next_hull = if part == "hull" { m.hull + 30 } else { m.hull }
                        next_fuel = if part == "engine" { m.fuel + 10 } else { m.fuel }
                        upgraded = {
                            ..m,
                            bank: next_bank,
                            upgrades: next_u,
                            hull: next_hull,
                            fuel: next_fuel,
                            turns_left: m.turns_left - 1,
                            notice: "Upgraded ${part} to L${(lvl + 1).to_str()} (-${cost.to_str()} CR).",
                            log: append_log(m.log, "Day ${m.day.to_str()}: Upgraded ${part} L${(lvl + 1).to_str()} (-${cost.to_str()} CR)."),
                        }
                        check_contract(record_cmd(upgraded, "upgrade ${part}"))
                    }
                }
            }
        }
    }
}

handle_bank : Model, List(Str) -> Model
handle_bank = |m, args| match require_active(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => match args {
        [] => {
            cash = pilot_credits(m)
            sav = savings_balance(m)
            reply(m, "Bank: cash ${cash.to_str()} CR | savings ${sav.to_str()} CR | 0.25%/day interest. Use: bank deposit|withdraw <amt>")
        }
        [op_raw, amt_raw] => {
            op = lower_ascii(op_raw)
            match parse_canonical_u64(amt_raw) {
                Err(_) => reject(m, "Usage: bank deposit|withdraw <amt>")
                Ok(amt) =>
                    if amt == 0 {
                        reject(m, "Amount must be at least 1 CR.")
                    } else if op == "deposit" {
                        if pilot_credits(m) < amt {
                            reply(m, "Insufficient cash (${pilot_credits(m).to_str()} CR).")
                        } else {
                            match Currency.transfer(m.bank, currency_code, acct_pilot, acct_savings, amt, "bank deposit") {
                                Err(_) => reply(m, "Deposit failed.")
                                Ok(next_bank) => {
                                    next = {
                                        ..m,
                                        bank: next_bank,
                                        notice: "Deposited ${amt.to_str()} CR. Savings: ${Currency.balance_of(next_bank, acct_savings, currency_code).to_str()} CR.",
                                        log: append_log(m.log, "Day ${m.day.to_str()}: Deposit ${amt.to_str()} CR."),
                                    }
                                    record_cmd(next, "bank deposit ${amt.to_str()}")
                                }
                            }
                        }
                    } else if op == "withdraw" {
                        if savings_balance(m) < amt {
                            reply(m, "Insufficient savings (${savings_balance(m).to_str()} CR).")
                        } else {
                            match Currency.transfer(m.bank, currency_code, acct_savings, acct_pilot, amt, "bank withdraw") {
                                Err(_) => reply(m, "Withdraw failed.")
                                Ok(next_bank) => {
                                    next = {
                                        ..m,
                                        bank: next_bank,
                                        notice: "Withdrew ${amt.to_str()} CR. Cash: ${Currency.balance_of(next_bank, acct_pilot, currency_code).to_str()} CR.",
                                        log: append_log(m.log, "Day ${m.day.to_str()}: Withdraw ${amt.to_str()} CR."),
                                    }
                                    record_cmd(next, "bank withdraw ${amt.to_str()}")
                                }
                            }
                        }
                    } else {
                        reject(m, "Usage: bank deposit|withdraw <amt>")
                    }
            }
        }
        _ => reject(m, "Usage: bank deposit|withdraw <amt>")
    }
}

handle_callsign : Model, Str -> Model
handle_callsign = |m, raw_name| match require_active(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => match Identity.validate_handle(raw_name) {
        Ok(valid) => {
            next = {
                ..m,
                callsign: valid,
                notice: "Callsign updated to @${valid}.",
                log: append_log(m.log, "Day ${m.day.to_str()}: Callsign set to @${valid}."),
            }
            record_cmd(next, "callsign ${valid}")
        }
        Err(err) => {
            reason = match err {
                EmptyHandle => "cannot be empty"
                TooShort => "min 3 chars"
                TooLong => "max 24 chars"
                InvalidCharacter => "use only a-z, 0-9, _, -"
                LeadingOrTrailingSeparator => "cannot start/end with _ or -"
                ConsecutiveSeparators => "no repeated _ or -"
                ReservedHandle => "reserved handle"
            }
            reject(m, "Invalid callsign (${reason}).")
        }
    }
}

handle_say : Model, Str -> Model
handle_say = |m, raw_msg| match require_active(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => {
        body = Str.trim(raw_msg)
        ts = m.chat_clock + 1500
        match Chat.post(m.chat, {
            channel: Global,
            sender: m.callsign,
            body,
            timestamp_ms: ts,
            reply_to: Err(NoParent),
        }) {
            Ok(res) => {
                next = {
                    ..m,
                    chat: res.state,
                    chat_clock: ts,
                    notice: "Subspace comms sent: <${m.callsign}> ${res.message.body}",
                    log: append_log(m.log, "Comms <${m.callsign}>: ${res.message.body}"),
                }
                record_cmd(next, "say ${res.message.body}")
            }
            Err(EmptyBody) => reject(m, "Usage: say <message>")
            Err(BodyTooLong) => reply(m, "Message too long (max 500 bytes).")
            Err(RateLimited) => reply(m, "Comms rate-limited. Wait a turn.")
            Err(_) => reply(m, "Comms transmission failed.")
        }
    }
}

handle_nextday : Model -> Model
handle_nextday = |m| match require_active(m) {
    Err(msg) => reply(m, msg)
    Ok({}) => {
        sav = savings_balance(m)
        interest = match Currency.checked_mul_bps(sav, bank_interest_bps) {
            Ok(val) => val
            Err(_) => 0
        }
        bank_res =
            if interest > 0 {
                match Currency.transfer(m.bank, currency_code, acct_treasury, acct_savings, interest, "day ${(m.day + 1).to_str()} interest") {
                    Ok(nb) => { bank: nb, earned: interest }
                    Err(_) => { bank: m.bank, earned: 0 }
                }
            } else {
                { bank: m.bank, earned: 0 }
            }
        int_note = if bank_res.earned > 0 { " Bank interest +${bank_res.earned.to_str()} CR." } else { "" }
        deadline_hit = m.day + 1 > deadline_for(m.level) and !m.contract_met
        next = {
            ..m,
            day: m.day + 1,
            turns_left: turns_per_day,
            bank: bank_res.bank,
            phase: if deadline_hit { "lost" } else { m.phase },
            notice: if deadline_hit {
                "Day ${(m.day + 1).to_str()}: charter revoked - goal ${goal_for(m.level).to_str()} CR not met by day ${deadline_for(m.level).to_str()}. Run next or reset."
            } else {
                "Day ${(m.day + 1).to_str()} dawns! Turns refreshed to ${turns_per_day.to_str()}.${int_note} Markets updated. Contract due day ${deadline_for(m.level).to_str()}."
            },
            log: append_log(m.log, "Day ${(m.day + 1).to_str()}: New day.${int_note}"),
        }
        check_contract(record_cmd(next, "nextday"))
    }
}

# --- Hint / next contract ----------------------------------------------------

best_neighbor_sell : Model, Str -> { id : U64, sell : U64 }
best_neighbor_sell = |m, good|
    List.fold(sector_links(m.seed, m.sector), { id: 0, sell: 0 }, |acc, n| {
        sp = sell_price(sector_quotes(m.seed, m.day, n), good)
        if sp > acc.sell { { id: n, sell: sp } } else { acc }
    })

best_hint_trade : Model -> HintTrade
best_hint_trade = |m| {
    q = sector_quotes(m.seed, m.day, m.sector)
    free = cargo_cap(m.upgrades) - cargo_used(m.cargo)
    List.fold(["ore", "organics", "equipment"], { good: "", dest: 0, buy: 0, sell: 0, qty: 0, profit: 0 }, |acc, good| {
        buy_p = buy_price(q, good)
        best = best_neighbor_sell(m, good)
        afford = if buy_p == 0 { 0 } else { pilot_credits(m) / buy_p }
        qty = if afford < free { afford } else { free }
        profit = if best.sell > buy_p and qty > 0 { (best.sell - buy_p) * qty } else { 0 }
        if profit > acc.profit {
            { good, dest: best.id, buy: buy_p, sell: best.sell, qty, profit }
        } else {
            acc
        }
    })
}

best_hint_sell : Model -> HintSell
best_hint_sell = |m| {
    q = sector_quotes(m.seed, m.day, m.sector)
    List.fold(["ore", "organics", "equipment"], { good: "", qty: 0, here: 0, dest: 0, sell: 0, value: 0 }, |acc, good| {
        held = cargo_of(m.cargo, good)
        here = sell_price(q, good)
        best = best_neighbor_sell(m, good)
        top = if best.sell > here { best.sell } else { here }
        value = held * top
        if held > 0 and value > acc.value {
            { good, qty: held, here, dest: best.id, sell: best.sell, value }
        } else {
            acc
        }
    })
}

safe_neighbor : Model -> U64
safe_neighbor = |m|
    List.fold(sector_links(m.seed, m.sector), 0, |acc, n| {
        if acc == 0 or (sector_def(m.seed, acc).hazard > 0 and sector_def(m.seed, n).hazard == 0) { n } else { acc }
    })

next_seed : Model -> U64
next_seed = |m| (m.seed + 1) % 1000000

hint_text : Model -> Str
hint_text = |m| {
    worth = score_of(m)
    fuel_cost = warp_fuel_cost(m.upgrades)
    if m.phase == "lost" {
        "Hint: run next for a new contract on seed ${next_seed(m).to_str()} (or reset this seed)."
    } else if m.contract_met {
        "Hint: contract met (${worth.to_str()} CR, grade ${grade_for(m)}). Run next for a harder contract, or keep trading."
    } else if m.turns_left == 0 {
        if m.day >= deadline_for(m.level) {
            "Hint: deadline day ${deadline_for(m.level).to_str()}, out of turns; nextday revokes at ${worth.to_str()}/${goal_for(m.level).to_str()} CR."
        } else {
            "Hint: out of turns; run nextday (day ${m.day.to_str()} of ${deadline_for(m.level).to_str()}, ${worth.to_str()}/${goal_for(m.level).to_str()} CR)."
        }
    } else if m.hull * 4 <= max_hull(m.upgrades) {
        rate = if m.sector == 4 { 2 } else { 3 }
        if pilot_credits(m) >= rate {
            "Hint: repair now (hull ${m.hull.to_str()}/${max_hull(m.upgrades).to_str()}, ${rate.to_str()} CR/HP here) before another hazard warp."
        } else {
            "Hint: hull ${m.hull.to_str()}/${max_hull(m.upgrades).to_str()} critical; sell cargo or withdraw savings for repair."
        }
    } else if cargo_used(m.cargo) > 0 {
        s = best_hint_sell(m)
        if s.sell > s.here and m.fuel >= fuel_cost {
            "Hint: warp ${s.dest.to_str()}, then sell ${s.qty.to_str()} ${s.good} @${s.sell.to_str()} CR (+${(s.qty * s.sell).to_str()} CR; here @${s.here.to_str()})."
        } else if s.sell > s.here {
            "Hint: refuel, warp ${s.dest.to_str()}, then sell ${s.qty.to_str()} ${s.good} @${s.sell.to_str()} CR (+${(s.qty * s.sell).to_str()} CR; here @${s.here.to_str()})."
        } else {
            "Hint: sell ${s.qty.to_str()} ${s.good} @${s.here.to_str()} CR here (+${(s.qty * s.here).to_str()} CR); no adjacent port beats it."
        }
    } else if m.fuel < fuel_cost {
        price = sector_def(m.seed, m.sector).fuel_price
        "Hint: refuel first (fuel ${m.fuel.to_str()}/${fuel_cost.to_str()} needed to warp, ${price.to_str()} CR/u here), then trade."
    } else {
        t = best_hint_trade(m)
        if t.profit > 0 {
            "Hint: buy ${t.qty.to_str()} ${t.good} @${t.buy.to_str()} CR here, warp ${t.dest.to_str()}, sell @${t.sell.to_str()} CR (+${t.profit.to_str()} CR before fuel)."
        } else {
            dest = safe_neighbor(m)
            if dest == 0 {
                "Hint: no adjacent spread pays from S${m.sector.to_str()}; run scan for a better port."
            } else {
                "Hint: no adjacent spread pays from S${m.sector.to_str()}; warp ${dest.to_str()} (${sector_def(m.seed, dest).name}), run market."
            }
        }
    }
}

# Fresh run carrying setup forward. The carried meta becomes the snapshot
# base (additive ~suffix), so reset/next compact the command tape instead
# of wiping callsign, level, hint count, or hint debt.
compact_run : Model, U64, U64, U64, Str -> Model
compact_run = |m, seed, level, hints, notice| {
    fresh = init(seed)
    {
        ..fresh,
        callsign: m.callsign,
        level,
        hints_used: hints,
        hint_debt: m.hint_debt,
        base_level: level,
        base_hints: hints,
        base_debt: m.hint_debt,
        base_callsign: m.callsign,
        notice,
    }
}

handle_reset : Model -> Model
handle_reset = |m|
    compact_run(m, m.seed, m.level, m.hints_used, "Reset: fresh ship on seed ${m.seed.to_str()}, level ${m.level.to_str()} goal ${goal_for(m.level).to_str()} CR by day ${deadline_for(m.level).to_str()}. Callsign, hints ${m.hints_used.to_str()}/${hint_cap.to_str()} and hint debt ${m.hint_debt.to_str()} CR kept.")

handle_hint : Model -> Model
handle_hint = |m|
    if m.phase == "lost" or m.contract_met {
        { ..m, notice: hint_text(m) }
    } else if m.hints_used >= hint_cap {
        reject(m, "Hint cap reached (${hint_cap.to_str()} per contract). Trade on your own scans.")
    } else {
        cash = pilot_credits(m)
        paid = if cash < hint_cost { cash } else { hint_cost }
        owed = hint_cost - paid
        bank_res =
            if paid > 0 {
                match Currency.transfer(m.bank, currency_code, acct_pilot, acct_treasury, paid, "hint fee") {
                    Ok(nb) => nb
                    Err(_) => m.bank
                }
            } else {
                m.bank
            }
        fee_note =
            if owed == 0 { " (-${hint_cost.to_str()} CR hint fee, hints ${(m.hints_used + 1).to_str()}/${hint_cap.to_str()})" }
            else { " (hint fee: paid ${paid.to_str()} CR, ${owed.to_str()} CR added to hint debt; hints ${(m.hints_used + 1).to_str()}/${hint_cap.to_str()})" }
        charged = {
            ..m,
            bank: bank_res,
            hints_used: m.hints_used + 1,
            hint_debt: m.hint_debt + owed,
            notice: "${hint_text(m)}${fee_note}",
        }
        recorded = record_cmd(charged, "hint")
        { ..recorded, inspect: m.inspect }
    }

handle_next : Model -> Model
handle_next = |m|
    if m.contract_met or m.phase == "won" {
        level = m.level + 1
        compact_run(m, next_seed(m), level, 0, "New contract level ${level.to_str()} on seed ${next_seed(m).to_str()}: reach ${goal_for(level).to_str()} CR score by day ${deadline_for(level).to_str()}. Hint debt ${m.hint_debt.to_str()} CR carried.")
    } else if m.phase == "lost" {
        compact_run(m, next_seed(m), m.level, m.hints_used, "Retry level ${m.level.to_str()} on seed ${next_seed(m).to_str()}: reach ${goal_for(m.level).to_str()} CR score by day ${deadline_for(m.level).to_str()}. Hints and hint debt kept.")
    } else {
        reject(m, "Next unlocks at ${goal_for(m.level).to_str()} CR score (now ${score_of(m).to_str()} CR); keep trading.")
    }

# --- Update dispatcher -------------------------------------------------------

# Tabs/CRs are whitespace too; command word and fixed vocabularies are
# case-insensitive, free text (say) keeps its case.
normalize_ws : Str -> Str
normalize_ws = |raw| {
    bytes = List.map(Str.to_utf8(raw), |b| if b == 9 or b == 13 { 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(t) => t
        Err(_) => raw
    }
}

# Exact argument counts per command; extra words are rejected, never ignored.
arg_count_ok : Str, U64 -> Bool
arg_count_ok = |cmd, n| match cmd {
    "reset" | "hint" | "next" | "records" | "map" | "m" | "scan" | "sc" | "market" | "mkt" | "prices" | "port" | "status" | "st" | "graph" | "help" | "?" | "legend" | "nextday" | "day" => n == 0
    "warp" | "w" | "jump" | "go" | "route" | "r" | "upgrade" | "up" | "callsign" | "nick" => n == 1
    "refuel" | "fuel" | "repair" | "rep" => n <= 1
    "buy" | "b" | "sell" | "s" => n == 2
    "bank" => n == 0 or n == 2
    "say" | "chat" => n >= 1
    _ => Bool.False
}

usage_for : Str -> Str
usage_for = |cmd| match cmd {
    "warp" | "w" | "jump" | "go" => "Usage: warp <sector 1-12>"
    "buy" | "b" => "Usage: buy <ore|organics|equipment> <qty>"
    "sell" | "s" => "Usage: sell <ore|organics|equipment> <qty>"
    "route" | "r" => "Usage: route <sector 1-12>"
    "refuel" | "fuel" => "Usage: refuel [qty]"
    "repair" | "rep" => "Usage: repair [hp]"
    "upgrade" | "up" => "Usage: upgrade <cargo|hull|engine|shields>"
    "bank" => "Usage: bank [deposit|withdraw <amt>]"
    "callsign" | "nick" => "Usage: callsign <name>"
    "say" | "chat" => "Usage: say <message>"
    _ => "Usage: ${cmd} (no arguments). Type help."
}

update : Model, U64, Str -> Model
update = |m, _player, raw_input| {
    line = Str.trim(normalize_ws(raw_input))
    if line == "" {
        reject(m, "Empty command. Type help.")
    } else {
        parts = List.keep_if(Str.split_on(line, " "), |p| p != "")
        cmd = lower_ascii(List.first(parts) ?? "")
        args = List.drop_first(parts, 1)
        # Each handler is kept a function of its own: copied into `update`, as the
        # compiler does with a function that has one caller, they made 4.6 MB of
        # code in one piece, and the browser ran out of memory on the first command.
        apart = |step| RocApart.run(m.day == 1, m, step)
        known = List.any(["reset", "hint", "next", "records", "map", "m", "scan", "sc", "market", "mkt", "prices", "port", "status", "st", "graph", "help", "?", "legend", "nextday", "day", "warp", "w", "jump", "go", "route", "r", "upgrade", "up", "callsign", "nick", "refuel", "fuel", "repair", "rep", "buy", "b", "sell", "s", "bank", "say", "chat"], |c| c == cmd)
        if !known {
            reject(m, "Unknown command '${cmd}'. Type help.")
        } else if !arg_count_ok(cmd, List.len(args)) {
            reject(m, usage_for(cmd))
        } else if List.len(m.history) >= max_history and !List.any(["reset", "records", "map", "m", "scan", "sc", "market", "mkt", "prices", "port", "status", "st", "graph", "help", "?", "legend", "route", "r", "hint", "next"], |c| c == cmd) {
            reject(m, "Command tape full (${max_history.to_str()}). Run reset for a new voyage.")
        } else match cmd {
            "reset" => handle_reset(m)
            "hint" => handle_hint(m)
            "next" => handle_next(m)
            "records" => { ..m, inspect: "records" }
            "map" | "m" => show(m, "map", "Star sector map (12 sectors).")
            "scan" | "sc" => show(m, "scan", "Sector S${m.sector.to_str()} long-range scan.")
            "market" | "mkt" | "prices" | "port" => show(m, "market", "Market board for S${m.sector.to_str()}.")
            "status" | "st" => show(m, "status", "Ship status & comms log.")
            "graph" => show(m, "graph", "Graph triples (id.star-sector-bbs/v1).")
            "help" | "?" => show(m, "help", "Command reference.")
            "legend" => show(m, "legend", "Map & symbol legend.")
            "route" | "r" => match List.first(args) {
                Ok(t_str) => match parse_canonical_u64(t_str) {
                    Ok(t) if t >= 1 and t <= sector_count => { ..m, inspect: "route", route_target: t, notice: "Route plotted to S${t.to_str()}." }
                    _ => reject(m, "Usage: route <sector 1-${sector_count.to_str()}>")
                }
                Err(_) => reject(m, "Usage: route <sector 1-${sector_count.to_str()}>")
            }
            "warp" | "w" | "jump" | "go" => apart(|x| handle_warp(x, List.first(args) ?? ""))
            "buy" | "b" => apart(|x| handle_buy(x, List.get(args, 0) ?? "", List.get(args, 1) ?? ""))
            "sell" | "s" => apart(|x| handle_sell(x, List.get(args, 0) ?? "", List.get(args, 1) ?? ""))
            "refuel" | "fuel" => apart(|x| handle_refuel(x, List.first(args) ?? ""))
            "repair" | "rep" => apart(|x| handle_repair(x, List.first(args) ?? ""))
            "upgrade" | "up" => apart(|x| handle_upgrade(x, List.first(args) ?? ""))
            "bank" => apart(|x| handle_bank(x, args))
            "callsign" | "nick" => apart(|x| handle_callsign(x, List.first(args) ?? ""))
            "say" | "chat" => apart(|x| handle_say(x, drop_first_word(line)))
            "nextday" | "day" => apart(|x| handle_nextday(x))
            _ => reject(m, "Unknown command '${cmd}'. Type help.")
        }
    }
}

# --- ASCII Views (BBS / ANSI / Telnet / SSH / Gopher / Gemini / HTML) --------

pad_left : Str, U64 -> Str
pad_left = |s, width| {
    len = Str.count_utf8_bytes(s)
    if len >= width { s } else { "${repeat_str(" ", width - len)}${s}" }
}

repeat_str : Str, U64 -> Str
repeat_str = |ch, count| Str.join_with(List.repeat(ch, count), "")

header_block : Model -> Str
header_block = |m| {
    def = sector_def(m.seed, m.sector)
    worth = net_worth(m)
    rank = rank_for(worth)
    conserved_tag = if Currency.conserved(m.bank) { "OK " } else { "ERR" }
    top = "+--------------------------------------------------------------------------+"
    l1 = RocText.pad_right("| STAR SECTOR BBS | Day ${pad_left(m.day.to_str(), 2)} | Turns ${pad_left(m.turns_left.to_str(), 2)}/${turns_per_day.to_str()} | @${RocText.pad_right(m.callsign, 13)} | Ledger:${conserved_tag}", 75)
    l2 = RocText.pad_right("| S${pad_left(m.sector.to_str(), 2)} ${RocText.pad_right(def.name, 16)} [${sector_glyph(def.kind)}] | Rank: ${RocText.pad_right(rank, 17)} | NW: ${pad_left(worth.to_str(), 7)} CR", 75)
    l3 = RocText.pad_right("| CR:${pad_left(pilot_credits(m).to_str(), 6)} Bank:${pad_left(savings_balance(m).to_str(), 6)} Fuel:${pad_left(m.fuel.to_str(), 2)}/${pad_left(max_fuel(m.upgrades).to_str(), 2)} Hull:${pad_left(m.hull.to_str(), 3)}/${pad_left(max_hull(m.upgrades).to_str(), 3)} Hold:${pad_left(cargo_used(m.cargo).to_str(), 2)}/${pad_left(cargo_cap(m.upgrades).to_str(), 2)}", 75)
    Str.join_with([top, "${l1}|", "${l2}|", "${l3}|", top], "\n")
}

market_table : Model -> Str
market_table = |m| {
    q = sector_quotes(m.seed, m.day, m.sector)
    def = sector_def(m.seed, m.sector)
    rows = [
        "MARKET @ S${m.sector.to_str()} ${def.name}  (Fuel: ${def.fuel_price.to_str()} CR/u | Warp cost: ${warp_fuel_cost(m.upgrades).to_str()} fuel)",
        "  Commodity    Buy(Ask)  Sell(Bid)  Cargo",
        "  -----------  --------  ---------  -----",
        "  ore          ${pad_left(q.ore_buy.to_str(), 8)}  ${pad_left(q.ore_sell.to_str(), 9)}  ${pad_left(m.cargo.ore.to_str(), 5)}",
        "  organics     ${pad_left(q.org_buy.to_str(), 8)}  ${pad_left(q.org_sell.to_str(), 9)}  ${pad_left(m.cargo.organics.to_str(), 5)}",
        "  equipment    ${pad_left(q.eq_buy.to_str(), 8)}  ${pad_left(q.eq_sell.to_str(), 9)}  ${pad_left(m.cargo.equipment.to_str(), 5)}",
    ]
    Str.join_with(rows, "\n")
}

radar_line : Model -> Str
radar_line = |m| {
    links = sector_links(m.seed, m.sector)
    labels = List.map(links, |id| {
        d = sector_def(m.seed, id)
        "S${id.to_str()}[${sector_glyph(d.kind)}] ${d.name}"
    })
    "WARP LINKS: ${Str.join_with(labels, " | ")}"
}

latest_chat_line : Model -> Str
latest_chat_line = |m| {
    msgs = Chat.channel_history(m.chat, Global)
    match List.last(msgs) {
        Ok(msg) => "COMMS <${msg.sender}> ${msg.body}"
        Err(_) => "COMMS (quiet)"
    }
}

danger_line : Model -> Str
danger_line = |m| {
    def = sector_def(m.seed, m.sector)
    fuel_parts = if m.fuel <= warp_fuel_cost(m.upgrades) * 2 {
        ["fuel ${m.fuel.to_str()}/${max_fuel(m.upgrades).to_str()} refuel"]
    } else {
        []
    }
    hull_parts = if m.hull * 4 <= max_hull(m.upgrades) {
        List.append(fuel_parts, "hull ${m.hull.to_str()}/${max_hull(m.upgrades).to_str()} repair")
    } else {
        fuel_parts
    }
    hazard_parts = if def.hazard > 0 {
        List.append(hull_parts, "S${m.sector.to_str()} hazard ${def.hazard.to_str()} warp out")
    } else {
        hull_parts
    }
    clock_parts =
        if m.phase == "lost" { List.append(hazard_parts, "ship lost - next or reset") }
        else if !m.contract_met and m.day >= deadline_for(m.level) { List.append(hazard_parts, "deadline day ${deadline_for(m.level).to_str()} - score ${score_of(m).to_str()}/${goal_for(m.level).to_str()}") }
        else if m.turns_left == 0 { List.append(hazard_parts, "out of turns - nextday") }
        else { hazard_parts }
    if List.is_empty(clock_parts) { "DANGER: none" } else { "DANGER: ${Str.join_with(clock_parts, "; ")}" }
}

goal_line : Model -> Str
goal_line = |m|
    "GOAL: level ${m.level.to_str()} score ${score_of(m).to_str()}/${goal_for(m.level).to_str()} CR by day ${deadline_for(m.level).to_str()} (day ${m.day.to_str()}) grade ${grade_for(m)} hints ${m.hints_used.to_str()}/${hint_cap.to_str()} debt ${m.hint_debt.to_str()} CR"

# Verbatim state-aware buttons: every label is a typed command that works
# right now (same commands via text box / Quake terminal). No placeholders,
# no dead buttons: unaffordable, capped, or turn-blocked actions are omitted.
button_row : Model -> Str
button_row = |m| {
    btns =
        if m.phase == "lost" {
            ["next", "reset", "status", "map", "help"]
        } else {
            can_act = m.turns_left > 0
            warp_btns =
                if can_act and m.fuel >= warp_fuel_cost(m.upgrades) {
                    List.map(sector_links(m.seed, m.sector), |id| "warp ${id.to_str()}")
                } else {
                    []
                }
            q = sector_quotes(m.seed, m.day, m.sector)
            free_hold = cargo_cap(m.upgrades) - cargo_used(m.cargo)
            trade_btns =
                if !can_act { [] }
                else if m.cargo.ore > 0 { ["sell ore ${m.cargo.ore.to_str()}"] }
                else if m.cargo.organics > 0 { ["sell organics ${m.cargo.organics.to_str()}"] }
                else if m.cargo.equipment > 0 { ["sell equipment ${m.cargo.equipment.to_str()}"] }
                else if free_hold > 0 and pilot_credits(m) >= q.ore_buy { ["buy ore 1"] }
                else if free_hold > 0 and pilot_credits(m) >= q.org_buy { ["buy organics 1"] }
                else if free_hold > 0 and pilot_credits(m) >= q.eq_buy { ["buy equipment 1"] }
                else { [] }
            def = sector_def(m.seed, m.sector)
            repair_rate = if m.sector == 4 { 2 } else { 3 }
            service_btns = List.concat(
                if can_act and m.fuel < max_fuel(m.upgrades) and pilot_credits(m) >= def.fuel_price { ["refuel 1"] } else { [] },
                List.concat(
                    if can_act and m.hull < max_hull(m.upgrades) and pilot_credits(m) >= repair_rate { ["repair 1"] } else { [] },
                    if can_act and m.upgrades.cargo < max_upgrade_level and pilot_credits(m) >= upgrade_cost(m.sector, m.upgrades.cargo, "cargo") { ["upgrade cargo"] } else { [] },
                ),
            )
            hint_btns = if m.contract_met or m.hints_used < hint_cap { ["hint"] } else { [] }
            day_btns = if m.turns_left == 0 { ["nextday"] } else { [] }
            end_btns = if m.contract_met { ["next", "reset"] } else { [] }
            List.concat(warp_btns, List.concat(trade_btns, List.concat(service_btns, List.concat(day_btns, List.concat(["market", "scan", "map", "status"], List.concat(hint_btns, List.concat(["bank", "help"], end_btns)))))))
        }
    lines = List.fold(btns, [], |acc, b| match List.last(acc) {
        Err(_) => ["Buttons: ${b}"]
        Ok(last) =>
            if Str.count_utf8_bytes(last) + 3 + Str.count_utf8_bytes(b) <= 76 {
                List.append(List.take_first(acc, List.len(acc) - 1), "${last} | ${b}")
            } else {
                List.append(acc, "Buttons: ${b}")
            }
    })
    Str.join_with(lines, "\n")
}

default_view : Model -> Str
default_view = |m|
    Str.join_with(List.keep_if([
        header_block(m),
        radar_line(m),
        market_table(m),
        latest_chat_line(m),
        goal_line(m),
        danger_line(m),
        ">> ${m.notice}",
        button_row(m),
    ], |line| line != ""), "\n")

map_marker : Model, U64 -> Str
map_marker = |m, id| {
    d = sector_def(m.seed, id)
    tag = if m.sector == id { "@" } else { sector_glyph(d.kind) }
    "[S${pad_left(id.to_str(), 2)}${tag}]"
}

map_view : Model -> Str
map_view = |m| {
    e = bonus_edge(m.seed)
    bonus_note = if m.seed == 0 { "" } else { "\nSeed ${m.seed.to_str()} shortcut lane: S${e.a.to_str()} <-> S${e.b.to_str()}" }
    chart = Str.join_with([
        "STAR SECTOR MAP (12 sectors, @ = you, H/M/G=core, D=dock, $=port, *=ast, !=patrol)",
        "",
        "          ${map_marker(m, 6)}---${map_marker(m, 7)}-----------${map_marker(m, 12)}",
        "         /  |  \\   /   \\          /  |  \\",
        "  ${map_marker(m, 11)}--${map_marker(m, 5)}-${map_marker(m, 2)}---${map_marker(m, 1)}---${map_marker(m, 3)}--${map_marker(m, 9)}---+",
        "     \\      |  \\ /   | \\   \\    /    |",
        "      ${map_marker(m, 10)}--${map_marker(m, 4)}---+-+   ${map_marker(m, 8)}--------+----+",
        "",
        "Direct links from S${m.sector.to_str()}: ${Str.join_with(List.map(sector_links(m.seed, m.sector), |n| "S${n.to_str()}"), ", ")}${bonus_note}",
    ], "\n")
    Str.join_with([header_block(m), chart, goal_line(m), danger_line(m), ">> ${m.notice}", button_row(m)], "\n")
}

scan_view : Model -> Str
scan_view = |m| {
    links = sector_links(m.seed, m.sector)
    rows = List.map(links, |id| {
        d = sector_def(m.seed, id)
        q = sector_quotes(m.seed, m.day, id)
        flag = if has_u64(m.visited, id) { "visited" } else { "NEW" }
        "  S${pad_left(id.to_str(), 2)} [${sector_glyph(d.kind)}] ${RocText.pad_right(d.name, 16)} Ore ${pad_left(q.ore_buy.to_str(), 2)}/${pad_left(q.ore_sell.to_str(), 2)} Org ${pad_left(q.org_buy.to_str(), 2)}/${pad_left(q.org_sell.to_str(), 2)} Eq ${pad_left(q.eq_buy.to_str(), 2)}/${pad_left(q.eq_sell.to_str(), 2)} ${flag}"
    })
    head = ["LONG-RANGE SCAN from S${m.sector.to_str()} (buy/sell CR):", "  Sec    Name              Ore    Org    Eq     State"]
    all_lines = List.concat(head, List.append(rows, "Neighbor bids above are raw quotes; hint (50 CR, max 3) names a move."))
    Str.join_with([header_block(m), Str.join_with(all_lines, "\n"), goal_line(m), danger_line(m), ">> ${m.notice}", button_row(m)], "\n")
}

market_view : Model -> Str
market_view = |m|
    Str.join_with([
        header_block(m),
        market_table(m),
        "Scan lists neighbor bids; hint (${hint_cost.to_str()} CR, max ${hint_cap.to_str()}/contract) names a concrete move.",
        goal_line(m),
        danger_line(m),
        ">> ${m.notice}",
        button_row(m),
    ], "\n")

route_view : Model -> Str
route_view = |m| {
    path = bfs_route(m.seed, m.sector, m.route_target)
    body =
        if List.is_empty(path) {
            "No route found from S${m.sector.to_str()} to S${m.route_target.to_str()}."
        } else {
            hops = if List.len(path) > 0 { List.len(path) - 1 } else { 0 }
            fuel_needed = hops * warp_fuel_cost(m.upgrades)
            labels = List.map(path, |id| "S${id.to_str()}(${sector_def(m.seed, id).name})")
            "ROUTE S${m.sector.to_str()} -> S${m.route_target.to_str()}: ${hops.to_str()} hops, ${fuel_needed.to_str()} fuel\n  ${Str.join_with(labels, " -> ")}"
        }
    Str.join_with([header_block(m), body, goal_line(m), danger_line(m), ">> ${m.notice}", button_row(m)], "\n")
}

status_view : Model -> Str
status_view = |m| {
    u = m.upgrades
    milestone = if Sector.milestone(m.core_state) { "YES" } else { "no" }
    ledger_info = match Sector.replay_ledger(m.core_actions) {
        Ok(l) => "jumps=${l.jumps.to_str()} buys=${l.purchases.to_str()} sales=${l.sales.to_str()}"
        Err(_) => "err"
    }
    msgs = Chat.channel_history(m.chat, Global)
    chat_lines = List.map(List.drop_first(msgs, if List.len(msgs) > 4 { List.len(msgs) - 4 } else { 0 }), |msg| "  <${msg.sender}> ${msg.body}")
    spec = Str.join_with([
        "SHIP UPGRADES (L1..L5, base cost at Stardock S4):",
        "  cargo   L${u.cargo.to_str()} (hold ${cargo_cap(u).to_str()})   hull    L${u.hull.to_str()} (max ${max_hull(u).to_str()})",
        "  engine  L${u.engine.to_str()} (fuel ${max_fuel(u).to_str()}, warp ${warp_fuel_cost(u).to_str()})   shields L${u.shields.to_str()} (${shield_pct(u).to_str()}% mit)",
        "STATS: visited=${List.len(m.visited).to_str()}/${sector_count.to_str()} warps=${m.warps.to_str()} trades=${List.len(m.trades).to_str()} conserved=${bool_str(Currency.conserved(m.bank))}",
        "CORE TRIANGLE (id-star-sector): milestone=${milestone} | ${ledger_info}",
        "RECENT COMMS:",
        Str.join_with(chat_lines, "\n"),
        "SHIP LOG:",
        Str.join_with(List.map(m.log, |l| "  ${l}"), "\n"),
    ], "\n")
    Str.join_with(List.keep_if([header_block(m), spec, goal_line(m), danger_line(m), ">> ${m.notice}", button_row(m)], |line| line != ""), "\n")
}

help_view : Model -> Str
help_view = |m| {
    lines = Str.join_with([
        "COMMANDS:",
        "  warp <n>            Warp along a direct lane (1 turn, uses fuel)",
        "  buy <good> <qty>    Buy ore | organics (food) | equipment (1 turn)",
        "  sell <good> <qty>   Sell cargo at current port (1 turn)",
        "  market | scan | map View prices, neighbor scan, or 12-sector map",
        "  route <n>           Compute shortest BFS warp route & fuel cost",
        "  refuel [qty]        Top up fuel tank (1 turn)",
        "  repair [hp]         Repair hull integrity (1 turn)",
        "  upgrade <part>      Upgrade cargo | hull | engine | shields (1 turn)",
        "  bank [deposit|withdraw <amt>]  Galactic Bank (0.25%/day interest)",
        "  callsign <name>     Change pilot handle (validated via id-social)",
        "  say <msg>           Post to Global subspace comms (id-social Chat)",
        "  hint                Best move from here (50 CR fee, max 3/contract, debt if broke)",
        "  next                Won: harder contract. Lost: retry same level, seed+1",
        "  nextday | status | graph | legend | help | records",
        "  reset               Fresh ship; keeps callsign, level, hints, hint debt",
    ], "\n")
    Str.join_with([header_block(m), lines, goal_line(m), danger_line(m), ">> ${m.notice}", button_row(m)], "\n")
}

legend_view : Model -> Str
legend_view = |m| {
    lines = Str.join_with([
        "MAP & SYMBOL LEGEND:",
        "  @   Current ship location",
        "  H   Sol Hub (S1) - Core starport & trade hub (safe)",
        "  M   Ceres Mine (S2) - Core mining port",
        "  G   Eden Garden (S3) - Core agri port",
        "  D   Terra Stardock (S4) - Discount upgrades & hull repairs",
        "  $   Frontier trade port (Valkyrie, Ironclad, Verdant, Orion)",
        "  *   Asteroid belt (hazard + salvage beacon)",
        "  !   Rival patrol zone (skirmish risk + high beacon bounty)",
    ], "\n")
    Str.join_with([header_block(m), lines, goal_line(m), danger_line(m), ">> ${m.notice}", button_row(m)], "\n")
}

# --- Graph triples (id.star-sector-bbs/v1:...) -------------------------------

graph_triples : Model -> List(Str)
graph_triples = |m| {
    ids = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    sector_triples = List.map(ids, |id| {
        d = sector_def(m.seed, id)
        "id.star-sector-bbs/v1:sector:${id.to_str()}|kind=${d.kind}|name=${d.name}"
    })
    port_triples = List.map(ids, |id| {
        d = sector_def(m.seed, id)
        q = sector_quotes(m.seed, m.day, id)
        "id.star-sector-bbs/v1:port:${id.to_str()}|fuel=${d.fuel_price.to_str()}|ore=${q.ore_buy.to_str()}/${q.ore_sell.to_str()}|org=${q.org_buy.to_str()}/${q.org_sell.to_str()}|eq=${q.eq_buy.to_str()}/${q.eq_sell.to_str()}"
    })
    route_triples = List.fold(ids, [], |acc, id| {
        links = sector_links(m.seed, id)
        List.fold(links, acc, |a, nb| {
            if nb > id {
                List.append(a, "id.star-sector-bbs/v1:route:${id.to_str()}-${nb.to_str()}|fuel=${warp_fuel_cost(m.upgrades).to_str()}")
            } else { a }
        })
    })
    trade_triples = List.map_with_index(m.trades, |t, idx| {
        "id.star-sector-bbs/v1:trade:${(idx + 1).to_str()}|day=${t.day.to_str()}|s=${t.sector.to_str()}|${t.side}=${t.qty.to_str()}x${t.good}|total=${t.total.to_str()}"
    })
    List.concat(sector_triples, List.concat(port_triples, List.concat(route_triples, trade_triples)))
}

graph_view : Model -> Str
graph_view = |m| Str.join_with(graph_triples(m), "\n")

view : Model -> Str
view = |m| match m.inspect {
    "records" => records(m)
    "map" => map_view(m)
    "scan" => scan_view(m)
    "market" => market_view(m)
    "route" => route_view(m)
    "status" => status_view(m)
    "graph" => graph_view(m)
    "help" => help_view(m)
    "legend" => legend_view(m)
    _ => default_view(m)
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| OptionalCap.fallback_on_refused(Unavailable, "{}")

# --- JSON records ------------------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

market_json : Model -> Str
market_json = |m| {
    q = sector_quotes(m.seed, m.day, m.sector)
    def = sector_def(m.seed, m.sector)
    "{\"sector\":${m.sector.to_str()},\"name\":${JsonText.quote(def.name)},\"fuel_price\":${def.fuel_price.to_str()},\"ore\":{\"buy\":${q.ore_buy.to_str()},\"sell\":${q.ore_sell.to_str()}},\"organics\":{\"buy\":${q.org_buy.to_str()},\"sell\":${q.org_sell.to_str()}},\"equipment\":{\"buy\":${q.eq_buy.to_str()},\"sell\":${q.eq_sell.to_str()}}}"
}

records : Model -> Str
records = |m| {
    worth = net_worth(m)
    rank = rank_for(worth)
    conserved = Currency.conserved(m.bank)
    core_ok = match Sector.replay_ledger(m.core_actions) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    summary = "Star Sector BBS Day ${m.day.to_str()}, level ${m.level.to_str()}, ${rank}, grade ${grade_for(m)}, ${score_of(m).to_str()} CR score"
    app_result = "{\"app_id\":\"star-sector-bbs\",\"result_kind\":\"score\",\"players\":[\"p1\"],\"score\":${score_of(m).to_str()},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    triples_json = "[${Str.join_with(List.map(graph_triples(m), JsonText.quote), ",")}]"
    chat_count = List.len(Chat.channel_history(m.chat, Global))
    "{\"app_result\":${app_result},\"conserved\":${bool_str(conserved)},\"market\":${market_json(m)},\"day\":${m.day.to_str()},\"turns_left\":${m.turns_left.to_str()},\"net_worth\":${worth.to_str()},\"credits\":${pilot_credits(m).to_str()},\"savings\":${savings_balance(m).to_str()},\"sector\":${m.sector.to_str()},\"fuel\":${m.fuel.to_str()},\"max_fuel\":${max_fuel(m.upgrades).to_str()},\"hull\":${m.hull.to_str()},\"max_hull\":${max_hull(m.upgrades).to_str()},\"cargo_used\":${cargo_used(m.cargo).to_str()},\"cargo_cap\":${cargo_cap(m.upgrades).to_str()},\"rank\":${JsonText.quote(rank)},\"contract_met\":${bool_str(m.contract_met)},\"callsign\":${JsonText.quote(m.callsign)},\"warps\":${m.warps.to_str()},\"trades\":${List.len(m.trades).to_str()},\"chat_count\":${chat_count.to_str()},\"core_milestone\":${bool_str(Sector.milestone(m.core_state))},\"core_replay_ok\":${bool_str(core_ok)},\"level\":${m.level.to_str()},\"goal\":${goal_for(m.level).to_str()},\"deadline_day\":${deadline_for(m.level).to_str()},\"score\":${score_of(m).to_str()},\"grade\":${JsonText.quote(grade_for(m))},\"hints_used\":${m.hints_used.to_str()},\"hint_debt\":${m.hint_debt.to_str()},\"graph_records\":${triples_json}}"
}

# --- Canonical versioned snapshot / restore (SS1:<seed>:<encoded_history>) ---

hex_digit : U8 -> U8
hex_digit = |v| if v < 10 { 48 + v } else { 65 + v - 10 }

from_hex_digit : U8 -> Try(U8, [BadHex])
from_hex_digit = |b|
    if b >= 48 and b <= 57 { Ok(b - 48) }
    else if b >= 65 and b <= 70 { Ok(b - 55) }
    else if b >= 97 and b <= 102 { Ok(b - 87) }
    else { Err(BadHex) }

pct_encode : Str -> Str
pct_encode = |s| {
    out = List.fold(Str.to_utf8(s), [], |acc, b| {
        if b == 37 or b == 59 or b == 10 or b == 13 {
            List.concat(acc, [37, hex_digit(b / 16), hex_digit(b % 16)])
        } else {
            List.append(acc, b)
        }
    })
    match Str.from_utf8(out) {
        Ok(t) => t
        Err(_) => ""
    }
}

pct_decode_bytes : List(U8), U64, List(U8) -> Try(List(U8), [BadEscape])
pct_decode_bytes = |bytes, idx, out|
    if idx >= List.len(bytes) {
        Ok(out)
    } else {
        b = List.get(bytes, idx) ?? 0
        if b == 37 {
            if idx + 2 >= List.len(bytes) {
                Err(BadEscape)
            } else {
                h1 = from_hex_digit(List.get(bytes, idx + 1) ?? 0)
                h2 = from_hex_digit(List.get(bytes, idx + 2) ?? 0)
                match (h1, h2) {
                    (Ok(hi), Ok(lo)) => pct_decode_bytes(bytes, idx + 3, List.append(out, hi * 16 + lo))
                    _ => Err(BadEscape)
                }
            }
        } else {
            pct_decode_bytes(bytes, idx + 1, List.append(out, b))
        }
    }

pct_decode : Str -> Try(Str, [BadEscape])
pct_decode = |s| match pct_decode_bytes(Str.to_utf8(s), 0, []) {
    Err(_) => Err(BadEscape)
    Ok(bytes) => match Str.from_utf8(bytes) {
        Ok(t) => Ok(t)
        Err(_) => Err(BadEscape)
    }
}

# Legacy form: SS1:<seed>:<cmd>;<cmd>...  After reset/next compaction an
# additive final segment carries the run base: ~<level>.<hints>.<debt>.<callsign>
# Legacy snapshots (no ~segment) restore with level-1 defaults.
snapshot : Model -> Str
snapshot = |m| {
    encoded = List.map(m.history, pct_encode)
    cmds = Str.join_with(encoded, ";")
    if m.base_callsign == "" {
        "SS1:${m.seed.to_str()}:${cmds}"
    } else {
        meta = "~${m.base_level.to_str()}.${m.base_hints.to_str()}.${m.base_debt.to_str()}.${m.base_callsign}"
        if cmds == "" {
            "SS1:${m.seed.to_str()}:${meta}"
        } else {
            "SS1:${m.seed.to_str()}:${cmds};${meta}"
        }
    }
}

parse_seed_str : Str -> Try(U64, [BadSeed])
parse_seed_str = |s| {
    bytes = Str.to_utf8(s)
    if List.is_empty(bytes) or List.len(bytes) > 6 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(BadSeed)
    } else {
        match U64.from_str(s) {
            Ok(n) if n < 1000000 => Ok(n)
            _ => Err(BadSeed)
        }
    }
}

# Bounded base meta: forged levels/hints/debt/callsigns outside the ranges
# real play can produce are rejected before any replay.
parse_base_meta : Str -> Try({ level : U64, hints : U64, debt : U64, callsign : Str }, [BadMeta])
parse_base_meta = |seg| {
    body = match Str.from_utf8(List.drop_first(Str.to_utf8(seg), 1)) {
        Ok(t) => t
        Err(_) => ""
    }
    fields = Str.split_on(body, ".")
    if List.len(fields) != 4 {
        Err(BadMeta)
    } else {
        level_r = parse_canonical_u64(List.get(fields, 0) ?? "")
        hints_r = parse_canonical_u64(List.get(fields, 1) ?? "")
        debt_r = parse_canonical_u64(List.get(fields, 2) ?? "")
        sign = List.get(fields, 3) ?? ""
        match (level_r, hints_r, debt_r) {
            (Ok(level), Ok(hints), Ok(debt)) =>
                if level < 1 or level > 50 or hints > hint_cap or debt > 100000 {
                    Err(BadMeta)
                } else {
                    match Identity.validate_handle(sign) {
                        Ok(valid) if valid == sign => Ok({ level, hints, debt, callsign: sign })
                        _ => Err(BadMeta)
                    }
                }
            _ => Err(BadMeta)
        }
    }
}

restore : Str -> Model
restore = |s|
    if !Str.starts_with(s, "SS1:") or Str.count_utf8_bytes(s) > 1200000 {
        init(0)
    } else {
        rest = match Str.from_utf8(List.drop_first(Str.to_utf8(s), 4)) {
            Ok(t) => t
            Err(_) => ""
        }
        parts = Str.split_on(rest, ":")
        if List.len(parts) < 2 {
            init(0)
        } else {
            seed_str = List.first(parts) ?? ""
            tail = Str.join_with(List.drop_first(parts, 1), ":")
            match parse_seed_str(seed_str) {
                Err(BadSeed) => init(0)
                Ok(seed) => {
                    segments = if tail == "" { [] } else { Str.split_on(tail, ";") }
                    last_seg = List.last(segments) ?? ""
                    has_meta = Str.starts_with(last_seg, "~")
                    raw_cmds = if has_meta { List.take_first(segments, List.len(segments) - 1) } else { segments }
                    meta_r =
                        if has_meta {
                            parse_base_meta(last_seg)
                        } else {
                            Ok({ level: 1, hints: 0, debt: 0, callsign: "" })
                        }
                    match meta_r {
                        Err(BadMeta) => init(0)
                        Ok(meta) =>
                            if List.len(raw_cmds) > 2100 or List.any(raw_cmds, |enc| enc == "" or Str.count_utf8_bytes(enc) > 1600) {
                                init(0)
                            } else {
                                decoded = List.fold_until(raw_cmds, Ok([]), |acc, enc| match acc {
                                    Err(e) => Break(Err(e))
                                    Ok(list) => match pct_decode(enc) {
                                        Ok(cmd) => Continue(Ok(List.append(list, cmd)))
                                        Err(_) => Break(Err(BadEscape))
                                    }
                                })
                                match decoded {
                                    Err(_) => init(0)
                                    Ok(cmds) => {
                                        base = init(seed)
                                        start =
                                            if meta.callsign == "" {
                                                base
                                            } else {
                                                {
                                                    ..base,
                                                    callsign: meta.callsign,
                                                    level: meta.level,
                                                    hints_used: meta.hints,
                                                    hint_debt: meta.debt,
                                                    base_level: meta.level,
                                                    base_hints: meta.hints,
                                                    base_debt: meta.debt,
                                                    base_callsign: meta.callsign,
                                                }
                                            }
                                        replayed = List.fold(cmds, start, |m, cmd| update(m, 1, cmd))
                                        if snapshot(replayed) == s { replayed } else { init(0) }
                                    }
                                }
                            }
                    }
                }
            }
        }
    }

# --- ASCII string utilities --------------------------------------------------

lower_ascii : Str -> Str
lower_ascii = |s| {
    lowered = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(lowered) {
        Ok(t) => t
        Err(_) => s
    }
}

drop_first_word : Str -> Str
drop_first_word = |s| {
    bytes = Str.to_utf8(Str.trim(s))
    after_word = skip_until_space(bytes, 0)
    Str.trim(match Str.from_utf8(List.drop_first(bytes, after_word)) {
        Ok(t) => t
        Err(_) => ""
    })
}

skip_until_space : List(U8), U64 -> U64
skip_until_space = |bytes, idx|
    if idx >= List.len(bytes) { idx }
    else if (List.get(bytes, idx) ?? 32) == 32 { idx }
    else { skip_until_space(bytes, idx + 1) }

# --- Tests (oracles named explicitly) ----------------------------------------

run_cmds : Model, List(Str) -> Model
run_cmds = |start, cmds| List.fold(cmds, start, |m, c| update(m, 1, c))

is_valid_json : Str -> Bool
is_valid_json = |text| match RocJson.decode(text) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

# Oracle 1: All 12 sectors are mutually reachable across seeds (BFS connectivity).
expect List.all([0, 1, 7, 42, 99999], |seed| {
    ids = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    List.all(ids, |dest| !List.is_empty(bfs_route(seed, 1, dest)))
})

# Oracle 2: Every warp lane is symmetric (undirected graph invariant).
expect List.all([0, 3, 19], |seed| {
    ids = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    List.all(ids, |a| List.all(sector_links(seed, a), |b| has_u64(sector_links(seed, b), a)))
})

# Oracle 3: Strict bid/ask spread (sell < buy) at every port, day, and seed prevents same-port churn.
expect List.all([0, 5, 11], |seed| List.all([1, 2, 5], |day| {
    List.all([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |id| {
        q = sector_quotes(seed, day, id)
        q.ore_sell < q.ore_buy and q.org_sell < q.org_buy and q.eq_sell < q.eq_buy
    })
}))

# Oracle 4: Initial state starts at Sol Hub S1 with conserved bank ledger and valid JSON records.
expect {
    m = init(0)
    m.sector == 1 and m.day == 1 and m.turns_left == turns_per_day and
        pilot_credits(m) == start_credits and m.fuel == 30 and m.hull == 100 and
        Currency.conserved(m.bank) and is_valid_json(records(m))
}

# Oracle 5: Non-adjacent warp is rejected with no state/turn mutation.
expect {
    m = init(0)
    after = update(m, 1, "warp 12")
    after.sector == 1 and after.turns_left == m.turns_left and after.fuel == m.fuel
}

# Oracle 6: Same-sector and out-of-range warps are rejected with no turn cost.
expect {
    m = init(0)
    same = update(m, 1, "warp 1")
    oob = update(m, 1, "warp 99")
    bad = update(m, 1, "warp abc")
    same.turns_left == turns_per_day and oob.turns_left == turns_per_day and bad.turns_left == turns_per_day
}

# Oracle 7: Valid adjacent warp consumes 1 turn, burns warp_fuel_cost, updates visited & warps.
expect {
    m = init(0)
    after = update(m, 1, "warp 2")
    after.sector == 2 and after.turns_left == turns_per_day - 1 and
        after.fuel == m.fuel - warp_fuel_cost(m.upgrades) and
        after.warps == 1 and has_u64(after.visited, 2) and Currency.conserved(after.bank)
}

# Oracle 8: Arbitrage triangle S1->S2(buy ore)->S3(sell ore, buy organics)->S1(sell organics) yields profit and conserves CR.
expect {
    m = run_cmds(init(0), [
        "warp 2",
        "buy ore 20",
        "warp 3",
        "sell ore 20",
        "buy organics 20",
        "warp 1",
        "sell organics 20",
    ])
    pilot_credits(m) > start_credits and m.cargo.ore == 0 and m.cargo.organics == 0 and
        Currency.conserved(m.bank) and List.len(m.trades) == 4
}

# Oracle 9: Buying more than cargo capacity is refused without spending credits or turns.
expect {
    m = update(init(0), 1, "warp 2")
    over = update(m, 1, "buy ore 21")
    over.cargo.ore == 0 and pilot_credits(over) == pilot_credits(m) and over.turns_left == m.turns_left
}

# Oracle 10: Buying more than affordable credits is refused without mutating cargo or bank.
expect {
    m = init(0)
    broke = update(m, 1, "buy equipment 20")
    broke.cargo.equipment == 0 and pilot_credits(broke) == start_credits and broke.turns_left == m.turns_left
}

# Oracle 11: Selling cargo not aboard or zero quantity is refused cleanly.
expect {
    m = init(0)
    none = update(m, 1, "sell ore 5")
    zero = update(m, 1, "buy ore 0")
    none.turns_left == turns_per_day and zero.turns_left == turns_per_day and pilot_credits(none) == start_credits
}

# Oracle 12: Unknown commodity is refused cleanly.
expect {
    m = update(init(0), 1, "buy dilithium 5")
    m.turns_left == turns_per_day and Str.contains(m.notice, "Unknown commodity")
}

# Oracle 13: Food alias maps identically to organics.
expect {
    m = run_cmds(init(0), ["warp 3", "buy food 5"])
    m.cargo.organics == 5 and Currency.conserved(m.bank)
}

# Oracle 14: Stardock (S4) upgrade costs base 200 CR and raises cargo hold from 20 to 35.
expect {
    m = run_cmds(init(0), ["warp 4", "upgrade cargo"])
    m.upgrades.cargo == 2 and cargo_cap(m.upgrades) == 35 and
        pilot_credits(m) == start_credits - 200 and Currency.conserved(m.bank)
}

# Oracle 15: Remote upgrade (non-S4) includes 25% surcharge (250 CR for L1->L2).
expect {
    m = update(init(0), 1, "upgrade engine")
    m.upgrades.engine == 2 and max_fuel(m.upgrades) == 40 and
        pilot_credits(m) == start_credits - 250 and Currency.conserved(m.bank)
}

# Oracle 16: Hull and shields upgrades raise max hull and shield mitigation, conserving CR.
expect {
    m = run_cmds(init(0), ["warp 4", "upgrade hull", "nextday", "upgrade shields"])
    m.upgrades.hull == 2 and max_hull(m.upgrades) == 130 and m.hull == 130 and
        m.upgrades.shields == 2 and shield_pct(m.upgrades) == 35 and Currency.conserved(m.bank)
}

# Oracle 17: Invalid upgrade part is rejected with no cost.
expect {
    m = update(init(0), 1, "upgrade hyperdrive")
    pilot_credits(m) == start_credits and m.turns_left == turns_per_day
}

# Oracle 18: Refuel tops up tank and conserves bank supply.
expect {
    m = run_cmds(init(0), ["warp 2", "refuel"])
    m.fuel == max_fuel(m.upgrades) and Currency.conserved(m.bank)
}

# Oracle 19: Refuel when full is refused with no turn spent.
expect {
    m = update(init(0), 1, "refuel")
    m.turns_left == turns_per_day and Str.contains(m.notice, "already full")
}

# Oracle 20: Banking deposit, withdraw, and overdraft rejection conserve total supply.
expect {
    m = run_cmds(init(0), ["bank deposit 250", "bank withdraw 100"])
    bad_d = update(m, 1, "bank deposit 999")
    bad_w = update(m, 1, "bank withdraw 999")
    savings_balance(m) == 150 and pilot_credits(m) == 250 and
        savings_balance(bad_d) == 150 and savings_balance(bad_w) == 150 and
        Currency.conserved(m.bank)
}

# Oracle 21: Day rollover refreshes turns and pays 0.25% bank interest from treasury (conserved!).
expect {
    m = run_cmds(init(0), ["bank deposit 300", "warp 2", "nextday"])
    m.day == 2 and m.turns_left == turns_per_day and
        savings_balance(m) == 300 and Currency.conserved(m.bank)
}

# Oracle 22: Exhausting turns blocks turn actions until nextday refreshes them.
expect {
    exhausted = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24], init(0), |m, i| {
        t = if i % 2 == 1 { "warp 2" } else { "warp 1" }
        ref = if m.fuel < 6 { update(m, 1, "refuel") } else { m }
        update(ref, 1, t)
    })
    drained = { ..exhausted, turns_left: 0 }
    blocked = update(drained, 1, "buy ore 1")
    refreshed = update(blocked, 1, "nextday")
    Str.contains(blocked.notice, "Out of turns") and refreshed.turns_left == turns_per_day
}

# Oracle 23: Callsign validation uses id-social Identity rules.
expect {
    ok_m = update(init(0), 1, "callsign Star-Fox_7")
    bad_short = update(init(0), 1, "callsign ab")
    bad_char = update(init(0), 1, "callsign bad!name")
    ok_m.callsign == "star-fox_7" and
        bad_short.callsign == default_callsign(0) and
        bad_char.callsign == default_callsign(0)
}

# Oracle 24: Global comms post uses id-social Chat.post and retains message in history.
expect {
    m = run_cmds(init(0), ["callsign nova-pilot", "say Ore cheap at Ceres!"])
    msgs = Chat.channel_history(m.chat, Global)
    last = List.last(msgs)
    match last {
        Ok(msg) => msg.sender == "nova-pilot" and msg.body == "Ore cheap at Ceres!" and List.len(msgs) == 3
        Err(_) => Bool.False
    }
}

# Oracle 25: Empty say message is rejected without changing chat history.
expect {
    m = init(0)
    after = update(m, 1, "say    ")
    List.len(Chat.channel_history(after.chat, Global)) == List.len(Chat.channel_history(m.chat, Global))
}

# Oracle 26: Victory rank scales across net-worth tiers and endless trading stays allowed after contract completion.
expect {
    r1 = rank_for(500)
    r2 = rank_for(1200)
    r3 = rank_for(2500)
    r4 = rank_for(5500)
    r5 = rank_for(12000)
    won = check_contract({ ..init(0), bank: Currency.mint(init_bank, currency_code, acct_pilot, 2500, "test") ?? init_bank })
    after_win = update(won, 1, "warp 2")
    r1 == "Deckhand" and r2 == "Courier" and r3 == "Free Trader" and
        r4 == "Syndicate Captain" and r5 == "Sector Mogul" and
        won.contract_met and won.phase == "won" and after_win.sector == 2
}

# Oracle 27: Graph records emit id.star-sector-bbs/v1 triples for sectors, routes, ports, and trades.
expect {
    m = run_cmds(init(0), ["warp 2", "buy ore 5"])
    gv = view(update(m, 1, "graph"))
    Str.contains(gv, "id.star-sector-bbs/v1:sector:1|") and
        Str.contains(gv, "id.star-sector-bbs/v1:port:2|") and
        Str.contains(gv, "id.star-sector-bbs/v1:route:1-2|") and
        Str.contains(gv, "id.star-sector-bbs/v1:trade:1|")
}

# Oracle 28: records JSON is valid and contains all required top-level fields.
expect {
    m = run_cmds(init(0), ["warp 2", "buy ore 4", "say Hello;world"])
    rec = records(m)
    is_valid_json(rec) and
        Str.contains(rec, "\"app_result\":") and
        Str.contains(rec, "\"result_kind\":\"score\"") and
        Str.contains(rec, "\"conserved\":true") and
        Str.contains(rec, "\"market\":") and
        Str.contains(rec, "\"day\":1") and
        Str.contains(rec, "\"turns_left\":") and
        Str.contains(rec, "\"net_worth\":") and
        Str.contains(rec, "\"graph_records\":[")
}

# Oracle 29: Canonical snapshot/restore round-trips complex play including semicolons and percent signs in chat.
expect {
    m = run_cmds(init(77), [
        "callsign vega-ace",
        "say Deal: 100% ore; meet S2",
        "bank deposit 150",
        "warp 2",
        "buy ore 6",
        "nextday",
    ])
    snap = snapshot(m)
    restored = restore(snap)
    Str.starts_with(snap, "SS1:77:") and
        snapshot(restored) == snap and
        restored.seed == 77 and restored.sector == 2 and
        restored.day == 2 and restored.cargo.ore == 6 and
        savings_balance(restored) == 150 and
        Currency.conserved(restored.bank)
}

# Oracle 30: Malformed snapshots fall back cleanly to init(0).
expect {
    bad1 = restore("")
    bad2 = restore("R10000000")
    bad3 = restore("SS1:abc:")
    bad4 = restore("SS1:9999999:")
    bad5 = restore("SS1:0:say%ZZbad")
    bad6 = restore("SS1:0:warp 2;;buy ore 1")
    bad7 = restore("SS1:0:warp 99")
    base = init(0)
    List.all([bad1, bad2, bad3, bad4, bad5, bad6, bad7], |r|
        snapshot(r) == snapshot(base) and r.sector == base.sector and r.day == base.day and
            pilot_credits(r) == pilot_credits(base) and r.callsign == base.callsign and
            r.fuel == base.fuel and r.hull == base.hull and r.warps == base.warps
    )
}

# Oracle 31: stdio_program toggles records JSON view on "records" and restores normal view on next command.
expect {
    s0 = (Game.stdio_program.init)(0)
    s1 = (Game.stdio_program.update)(s0, "records")
    s2 = (Game.stdio_program.update)(s1, "map")
    s3 = (Game.stdio_program.update)(s2, "legend")
    is_valid_json((Game.stdio_program.view)(s1)) and
        Str.contains((Game.stdio_program.view)(s2), "STAR SECTOR MAP") and
        Str.contains((Game.stdio_program.view)(s3), "MAP & SYMBOL LEGEND")
}

# Oracle 32: Core id-star-sector replay ledger stays valid after core triangle moves.
expect {
    m = run_cmds(init(0), ["warp 2", "buy ore 5", "warp 3", "sell ore 5", "buy organics 5", "warp 1", "sell organics 5"])
    match Sector.replay_ledger(m.core_actions) {
        Ok(ledger) => ledger.jumps == 3 and ledger.purchases == 2 and ledger.sales == 2 and m.core_state.credits >= 30
        Err(_) => Bool.False
    }
}

# Oracle 33: layout and wants obey roc-world interface contracts.
expect {
    m = init(0)
    layout(m, 80, 24) == view(m) and (wants(m) == "{}")
}

# Oracle 34: reset compacts to a fresh ship on the same seed, keeping setup
# (callsign/level/hints/debt) in the additive snapshot suffix.
expect {
    m = run_cmds(init(123), ["callsign vega-ace", "warp 2", "buy ore 3", "reset"])
    snapshot(m) == "SS1:123:~1.0.0.vega-ace" and m.sector == 1 and m.cargo.ore == 0 and
        pilot_credits(m) == start_credits and m.callsign == "vega-ace" and
        snapshot(restore(snapshot(m))) == snapshot(m)
}

# 35. Quarter-test regressions: deposit + nextday spam cannot win; the
# charter deadline revokes instead. Sell drift moves independently.
expect {
    m = run_cmds(init(0), List.concat(["bank deposit 400"], List.repeat("nextday", 20)))
    m.phase == "lost" and net_worth(m) < contract_goal
}
expect {
    q1 = sector_quotes(7, 3, 1)
    q2 = sector_quotes(7, 4, 1)
    q1.ore_sell < q1.ore_buy and q2.ore_sell < q2.ore_buy and
        ((q1.ore_buy - q1.ore_sell) != (q2.ore_buy - q2.ore_sell) or q1.org_sell != q2.org_sell)
}

# Oracle 36: hint names a concrete affordable trade, charges the 50 CR fee,
# is recorded on the tape, and preserves inspect/turns/sector.
expect {
    m = init(0)
    h = update(m, 1, "hint")
    mapped = update(update(m, 1, "map"), 1, "hint")
    loaded = run_cmds(init(0), ["warp 2", "buy ore 20"])
    cargo_hint = update(loaded, 1, "hint")
    Str.contains(h.notice, "Hint: buy 13 ore") and Str.contains(h.notice, "warp 3") and
        Str.contains(h.notice, "+130 CR") and Str.contains(h.notice, "50 CR hint fee") and
        snapshot(h) == "SS1:0:hint" and h.hints_used == 1 and
        h.turns_left == m.turns_left and h.sector == m.sector and
        pilot_credits(h) == start_credits - hint_cost and mapped.inspect == "map" and
        Str.contains(cargo_hint.notice, "warp 7") and
        Str.contains(cargo_hint.notice, "sell 20 ore") and
        snapshot(cargo_hint) == "SS1:0:warp 2;buy ore 20;hint" and
        snapshot(restore(snapshot(cargo_hint))) == snapshot(cargo_hint)
}

# Oracle 37: next is locked before the goal; after a win it escalates to a
# harder level, after a loss it retries the same level on seed+1.
expect {
    locked = update(init(0), 1, "next")
    won = check_contract({ ..init(41), bank: Currency.mint(init_bank, currency_code, acct_pilot, 2500, "test") ?? init_bank })
    fresh = update(won, 1, "next")
    replayed = update(fresh, 1, "warp 2")
    lost_next = update({ ..init(7), phase: "lost" }, 1, "next")
    locked.seed == 0 and Str.contains(locked.notice, "unlocks at 2500") and
        snapshot(locked) == "SS1:0:" and
        fresh.seed == 42 and fresh.sector == 1 and fresh.day == 1 and fresh.level == 2 and
        goal_for(fresh.level) == 4000 and deadline_for(fresh.level) == 13 and
        pilot_credits(fresh) == start_credits and snapshot(fresh) == "SS1:42:~2.0.0.pilot-41" and
        Str.contains(fresh.notice, "seed 42") and
        snapshot(restore(snapshot(replayed))) == snapshot(replayed) and
        lost_next.seed == 8 and lost_next.phase == "in_progress" and lost_next.level == 1
}

# Oracle 38: verbatim state-aware Buttons row (labels are typed commands),
# GOAL line, no placeholders, next only once unlocked, lines within 76 cols.
expect {
    m = init(0)
    main_lines = Str.split_on(view(m), "\n")
    status = view(update(m, 1, "status"))
    won = check_contract({ ..init(0), bank: Currency.mint(init_bank, currency_code, acct_pilot, 2500, "test") ?? init_bank })
    Str.contains(view(m), "Buttons: warp 2") and Str.contains(view(m), "| buy ore 1") and
        Str.contains(view(m), "| hint") and Str.contains(view(m), "GOAL: level 1 score 400/2500") and
        !Str.contains(view(m), "<n>") and !Str.contains(view(m), "| next") and
        Str.contains(status, "Buttons: warp 2") and Str.contains(status, "GOAL:") and
        Str.contains(view(won), "Buttons:") and Str.contains(view(won), "next") and
        List.all(main_lines, |line| !Str.starts_with(line, "Buttons:") or Str.count_utf8_bytes(line) <= 76)
}

# Oracle 39: DANGER line always present; flags low fuel, low hull, hazards.
expect {
    hurt = { ..init(0), fuel: 3, hull: 20 }
    hazard = { ..init(0), sector: 6 }
    Str.contains(view(hurt), "DANGER: fuel 3/30 refuel; hull 20/100 repair") and
        Str.contains(view(update(hurt, 1, "status")), "DANGER:") and
        Str.contains(view(hazard), "DANGER: S6 hazard 14 warp out") and
        Str.contains(view(init(0)), "DANGER: none")
}

# Oracle 40: full win tape to completion, then next escalates the contract.
expect {
    loop = ["warp 2", "buy ore 20", "warp 3", "sell ore 20", "buy organics 20", "warp 1", "sell organics 20"]
    won = run_cmds(init(0), List.concat(loop, List.concat(loop, ["warp 2", "buy ore 20", "warp 3", "sell ore 20"])))
    fresh = update(won, 1, "next")
    won.phase == "won" and won.contract_met and pilot_credits(won) == 2700 and
        grade_for(won) == "S" and Str.contains(view(won), "Buttons:") and Str.contains(view(won), "next") and
        fresh.level == 2 and fresh.seed == 1 and fresh.hints_used == 0 and
        goal_for(fresh.level) == 4000 and deadline_for(fresh.level) == 13 and
        snapshot(restore(snapshot(fresh))) == snapshot(fresh)
}

# Oracle 41: full lose tape (deadline) to completion, then next retries.
expect {
    lost = run_cmds(init(0), List.repeat("nextday", 14))
    retry = update(lost, 1, "next")
    lost.phase == "lost" and lost.day == 15 and grade_for(lost) == "F" and
        Str.contains(view(lost), "Buttons: next") and
        retry.phase == "in_progress" and retry.level == 1 and retry.seed == 1 and retry.day == 1
}

# Oracle 42: hint cap, hint debt when broke, and debt/hints/callsign survive reset.
expect {
    capped = run_cmds(init(0), ["hint", "hint", "hint", "hint"])
    broke = run_cmds(init(0), ["callsign vega-ace", "buy ore 13", "hint"])
    reset = update(broke, 1, "reset")
    capped.hints_used == hint_cap and pilot_credits(capped) == start_credits - 3 * hint_cost and
        List.len(capped.history) == 3 and Str.contains(capped.notice, "ERROR: Hint cap") and
        pilot_credits(broke) == 0 and broke.hint_debt == 40 and broke.hints_used == 1 and
        reset.hint_debt == 40 and reset.hints_used == 1 and reset.callsign == "vega-ace" and
        score_of(reset) == start_credits - 40 and
        snapshot(reset) == "SS1:0:~1.1.40.vega-ace" and
        snapshot(restore(snapshot(reset))) == snapshot(reset)
}

# Oracle 43: invalid input is rejected loudly consuming nothing; case, tabs,
# and extra whitespace canonicalise; huge quantities cannot overflow.
expect {
    m = init(0)
    extra = update(m, 1, "warp 2 junk")
    extra_view = update(m, 1, "market junk")
    extra_reset = update(m, 1, "reset junk")
    unknown = update(m, 1, "frobnicate")
    empty = update(m, 1, "   ")
    leading = update(m, 1, "warp 02")
    shouted = update(m, 1, "  WARP\t2  ")
    huge = update(m, 1, "buy ore 9999999999")
    List.all([extra, extra_view, extra_reset, unknown, empty, leading], |r|
        Str.starts_with(r.notice, "ERROR:") and r.sector == 1 and
            r.turns_left == turns_per_day and List.is_empty(r.history)
    ) and shouted.sector == 2 and huge.cargo.ore == 0 and huge.turns_left == turns_per_day
}

# Oracle 44: legacy snapshots restore; forged/oversized suffixes are rejected.
expect {
    legacy = restore("SS1:0:warp 2;buy ore 5")
    legacy_fresh = restore("SS1:42:")
    forged_level = restore("SS1:0:~99.0.0.rookie-pilot")
    forged_hints = restore("SS1:0:~1.9.0.rookie-pilot")
    forged_debt = restore("SS1:0:~1.0.999999.rookie-pilot")
    valid_meta = restore("SS1:5:~2.1.40.vega-ace")
    oversized = restore("SS1:0:${Str.join_with(List.repeat("nextday", 2101), ";")}")
    legacy.sector == 2 and legacy.cargo.ore == 5 and legacy.level == 1 and
        legacy_fresh.seed == 42 and legacy_fresh.level == 1 and
        snapshot(forged_level) == "SS1:0:" and snapshot(forged_hints) == "SS1:0:" and
        snapshot(forged_debt) == "SS1:0:" and snapshot(oversized) == "SS1:0:" and
        valid_meta.level == 2 and valid_meta.hints_used == 1 and valid_meta.hint_debt == 40 and
        valid_meta.callsign == "vega-ace" and snapshot(valid_meta) == "SS1:5:~2.1.40.vega-ace"
}

# Oracle 45: seed actually varies topology/callsign; escalation table is sane.
expect {
    !has_u64(sector_links(0, 5), 10) and has_u64(sector_links(1, 5), 10) and
        default_callsign(0) != default_callsign(1) and
        goal_for(1) == 2500 and goal_for(2) == 4000 and goal_for(3) == 5500 and
        deadline_for(1) == 14 and deadline_for(2) == 13 and deadline_for(9) == 8
}
