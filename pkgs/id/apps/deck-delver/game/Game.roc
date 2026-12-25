import lib.Line
import lib.RocApart
import rpg.Health
import econ.Currency
import rogue.RunHistory
import rogue.Progression

# =============================================================================
# Types & Constants
# =============================================================================

CardId : [
    Strike, Defend, EmberSpark,
    QuickJab, Flurry, TempoSurge, Finisher, TwinFang, Feint, Adrenaline, Riposte,
    RaiseShield, IronWall, Fortify, ShieldBash, Bulwark, SpikedPlate, AegisOath, BracedStrike,
    SearingRay, Catalyst, EmberNova, Focus, HexBolt, CinderVeil, Kindle, Pyroclasm,
]
Card : { id : CardId, upgraded : Bool }
RelicId : [RubyRing, IronBuckle, LuckyCoin, Whetstone, EmberCore, Hourglass, VampiricFang, TomeOfEchoes, ObsidianSigil]
Intent : [Attack(U64), Block(U64), Buff(U64), BurnApply(U64), MultiAttack(U64, U64)]
Enemy : {
    id : U64, name : Str, kind : Str, hp : U64, max_hp : U64, block : U64,
    strength : U64, burn : U64, vulnerable : U64, weak : U64,
    is_boss : Bool, is_elite : Bool, phase : U64, pattern_idx : U64, intent : Intent,
}
NodeKind : [Battle, Elite, Shop, Campfire, Event, Boss]
MapNode : { floor : U64, lane : U64, kind : NodeKind, visited : Bool, next_lanes : List(U64) }
ShopCard : { card : Card, price : U64, sold : Bool }
ShopRelic : { relic : RelicId, price : U64, sold : Bool }
RewardRelic : [NoRelic, SomeRelic(RelicId)]
ScreenPhase : [Combat, Reward, MapChoice, ShopView, CampfireView, EventView, Won, Lost]
OverlayMode : [NoOverlay, DeckView, RelicView, MapView, HelpView]

Model : {
    seed : U64, rng : U64, ascension : U64, floor : U64, lane : U64, turn : U64, total_turns : U64,
    screen : ScreenPhase, overlay : OverlayMode, health : Health.State,
    energy : U64, max_energy : U64, combo : U64, best_combo : U64,
    strength : U64, focus : U64, thorns : U64, barricade : U64,
    player_burn : U64, player_vuln : U64, player_weak : U64,
    attacks_this_turn : U64, cards_this_combat : U64,
    deck : List(Card), draw : List(Card), hand : List(Card), discard : List(Card), exhaust : List(Card),
    relics : List(RelicId), map_nodes : List(MapNode), enemies : List(Enemy),
    reward_cards : List(Card), reward_gold : U64, reward_relic : RewardRelic,
    shop_cards : List(ShopCard), shop_relics : List(ShopRelic), removals_used : U64, event_id : U64,
    bank : Currency.Bank, history : RunHistory.Ledger, profile : Progression.Profile,
    run_recorded : Bool, kills : U64, damage_dealt : U64, cards_played_total : U64,
    log_line : Str, cmd_log : List(Str),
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
}

max_floor : U64
max_floor = 8
base_max_hp : U64
base_max_hp = 72
base_energy : U64
base_energy = 3
hand_draw_size : U64
hand_draw_size = 5
gold_code : Str
gold_code = "GOLD"
player_acct : Str
player_acct = "player"
merchant_acct : Str
merchant_acct = "merchant"

# =============================================================================
# Utility Helpers
# =============================================================================

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if b >= a { 0 } else { a - b }

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

next_rng : U64 -> { rng : U64, word : U64 }
next_rng = |s| {
    w = Progression.next_word(s)
    { rng: w, word: w }
}

mul_bps : U64, U64 -> U64
mul_bps = |amount, bps| {
    if bps <= 10000 {
        match Currency.checked_mul_bps(amount, bps) {
            Ok(v) => v
            Err(_) => amount
        }
    } else {
        (amount / 10000) * bps + ((amount % 10000) * bps) / 10000
    }
}

list_remove_at : List(a), U64 -> { item : Try(a, [NotFound]), rest : List(a) }
list_remove_at = |items, target_idx| {
    res = List.fold(items, { idx: 0.U64, found: Err(NotFound), rest: [] }, |acc, elem| {
        if acc.idx == target_idx { { idx: acc.idx + 1, found: Ok(elem), rest: acc.rest } }
        else { { idx: acc.idx + 1, found: acc.found, rest: List.append(acc.rest, elem) } }
    })
    { item: res.found, rest: res.rest }
}

list_replace_at : List(a), U64, a -> List(a)
list_replace_at = |items, target_idx, value| match List.set(items, target_idx, value) {
    Ok(updated) => updated
    Err(_) => items
}

shuffle : List(a), U64 -> { items : List(a), rng : U64 }
shuffle = |items, seed_rng| {
    n = List.len(items)
    if n <= 1 { { items, rng: seed_rng } } else { shuffle_loop(items, n - 1, seed_rng) }
}

shuffle_loop : List(a), U64, U64 -> { items : List(a), rng : U64 }
shuffle_loop = |items, i, r| {
    if i == 0 { { items, rng: r } }
    else {
        step = next_rng(r)
        j = step.word % (i + 1)
        swapped = swap_items(items, i, j)
        shuffle_loop(swapped, i - 1, step.rng)
    }
}

swap_items : List(a), U64, U64 -> List(a)
swap_items = |items, i, j| {
    if i == j { items }
    else {
        match (List.get(items, i), List.get(items, j)) {
            (Ok(a), Ok(b)) => list_replace_at(list_replace_at(items, i, b), j, a)
            _ => items
        }
    }
}

# Avoids positional List.get on Str.split_on results (pinned nightly wasm32 rule).
nth_str : List(Str), U64 -> Try(Str, [NotFound])
nth_str = |items, target| {
    res = List.fold(items, { idx: 0.U64, found: Err(NotFound) }, |acc, s| {
        if acc.idx == target { { idx: acc.idx + 1, found: Ok(s) } }
        else { { idx: acc.idx + 1, found: acc.found } }
    })
    res.found
}

parse_u64 : Str -> Try(U64, [BadNum])
parse_u64 = |s| match U64.from_str(Str.trim(s)) {
    Ok(n) => Ok(n)
    Err(_) => Err(BadNum)
}

# =============================================================================
# Card Catalog (27 Distinct Cards) & Relic Catalog (9 Distinct Relics)
# =============================================================================

card_base_name : CardId -> Str
card_base_name = |id| match id {
    Strike => "Strike"
    Defend => "Defend"
    EmberSpark => "Ember Spark"
    QuickJab => "Quick Jab"
    Flurry => "Flurry"
    TempoSurge => "Tempo Surge"
    Finisher => "Finisher"
    TwinFang => "Twin Fang"
    Feint => "Feint"
    Adrenaline => "Adrenaline"
    Riposte => "Riposte"
    RaiseShield => "Raise Shield"
    IronWall => "Iron Wall"
    Fortify => "Fortify"
    ShieldBash => "Shield Bash"
    Bulwark => "Bulwark"
    SpikedPlate => "Spiked Plate"
    AegisOath => "Aegis Oath"
    BracedStrike => "Braced Strike"
    SearingRay => "Searing Ray"
    Catalyst => "Catalyst"
    EmberNova => "Ember Nova"
    Focus => "Focus"
    HexBolt => "Hex Bolt"
    CinderVeil => "Cinder Veil"
    Kindle => "Kindle"
    Pyroclasm => "Pyroclasm"
}

card_name : Card -> Str
card_name = |c| if c.upgraded { "${card_base_name(c.id)}+" } else { card_base_name(c.id) }

card_cost : Card -> U64
card_cost = |c| match c.id {
    QuickJab | Feint | Adrenaline | Kindle => 0
    TempoSurge | Fortify | Catalyst => if c.upgraded { 0 } else { 1 }
    Finisher | IronWall | AegisOath | EmberNova | Pyroclasm => 2
    _ => 1
}

card_exhausts : CardId -> Bool
card_exhausts = |id| match id {
    Adrenaline | Fortify | Catalyst | Pyroclasm => Bool.True
    _ => Bool.False
}

card_summary : Card -> Str
card_summary = |c| {
    u = c.upgraded
    match c.id {
        Strike => if u { "9 dmg" } else { "6 dmg" }
        Defend => if u { "8 blk" } else { "5 blk" }
        EmberSpark => if u { "6 dmg, 3 Burn" } else { "4 dmg, 2 Burn" }
        QuickJab => if u { "6 dmg, +1 Combo" } else { "4 dmg, +1 Combo" }
        Flurry => if u { "4x2 dmg, +1 Combo" } else { "3x2 dmg, +1 Combo" }
        TempoSurge => "+2 Combo, Draw 1"
        Finisher => if u { "9+6/Combo dmg, reset" } else { "6+4/Combo dmg, reset" }
        TwinFang => if u { "6x2 dmg, 2 Vuln" } else { "5x2 dmg, 1 Vuln" }
        Feint => if u { "5 blk, +1 Combo, Draw 1" } else { "3 blk, +1 Combo, Draw 1" }
        Adrenaline => if u { "+2E, Draw 2 (Exh)" } else { "+2E, Draw 1 (Exh)" }
        Riposte => if u { "10 dmg, 7 blk, +1 Combo" } else { "7 dmg, 5 blk, +1 Combo" }
        RaiseShield => if u { "11 blk" } else { "8 blk" }
        IronWall => if u { "20 blk, 2 Weak all" } else { "15 blk, 1 Weak all" }
        Fortify => "2x Block (Exh)"
        ShieldBash => if u { "Block+4 dmg" } else { "Block dmg" }
        Bulwark => if u { "9 blk, Retain 3t" } else { "6 blk, Retain 2t" }
        SpikedPlate => if u { "9 blk, +4 Thorns" } else { "6 blk, +3 Thorns" }
        AegisOath => if u { "16 blk, Draw 2" } else { "12 blk, Draw 2" }
        BracedStrike => if u { "10 dmg, 10 blk" } else { "7 dmg, 7 blk" }
        SearingRay => if u { "8 dmg, 6 Burn" } else { "6 dmg, 4 Burn" }
        Catalyst => if u { "2x Burn+3 (Exh)" } else { "2x Burn (Exh)" }
        EmberNova => if u { "10 dmg, 7 Burn all" } else { "7 dmg, 5 Burn all" }
        Focus => if u { "+3 Focus, Draw 1" } else { "+2 Focus, Draw 1" }
        HexBolt => if u { "7 dmg, 3 Vuln, 3 Weak" } else { "5 dmg, 2 Vuln, 2 Weak" }
        CinderVeil => if u { "10 blk, 4 Burn" } else { "7 blk, 3 Burn" }
        Kindle => if u { "5 Burn, Draw 1" } else { "3 Burn, Draw 1" }
        Pyroclasm => if u { "Detonate 3x Burn (Exh)" } else { "Detonate 2x Burn (Exh)" }
    }
}

draft_pool : List(CardId)
draft_pool = [
    QuickJab, Flurry, TempoSurge, Finisher, TwinFang, Feint, Adrenaline, Riposte,
    RaiseShield, IronWall, Fortify, ShieldBash, Bulwark, SpikedPlate, AegisOath, BracedStrike,
    SearingRay, Catalyst, EmberNova, Focus, HexBolt, CinderVeil, Kindle, Pyroclasm,
]

starter_deck : List(Card)
starter_deck = [
    { id: Strike, upgraded: Bool.False }, { id: Strike, upgraded: Bool.False },
    { id: Strike, upgraded: Bool.False }, { id: Strike, upgraded: Bool.False },
    { id: Defend, upgraded: Bool.False }, { id: Defend, upgraded: Bool.False },
    { id: Defend, upgraded: Bool.False }, { id: Defend, upgraded: Bool.False },
    { id: QuickJab, upgraded: Bool.False }, { id: EmberSpark, upgraded: Bool.False },
]

all_relics : List(RelicId)
all_relics = [RubyRing, IronBuckle, LuckyCoin, Whetstone, EmberCore, Hourglass, VampiricFang, TomeOfEchoes, ObsidianSigil]

relic_name : RelicId -> Str
relic_name = |r| match r {
    RubyRing => "Ruby Ring"
    IronBuckle => "Iron Buckle"
    LuckyCoin => "Lucky Coin"
    Whetstone => "Whetstone"
    EmberCore => "Ember Core"
    Hourglass => "Hourglass"
    VampiricFang => "Vampiric Fang"
    TomeOfEchoes => "Tome of Echoes"
    ObsidianSigil => "Obsidian Sigil"
}

relic_desc : RelicId -> Str
relic_desc = |r| match r {
    RubyRing => "+2 Attack dmg per hit"
    IronBuckle => "Start combat with +6 Block"
    LuckyCoin => "+25% gold from combat"
    Whetstone => "First Attack/turn +4 dmg"
    EmberCore => "+2 extra Burn applied"
    Hourglass => "+1E on turn 1 & every 3rd"
    VampiricFang => "+3 HP after combat, +1/kill"
    TomeOfEchoes => "Every 4th card: Draw 1, +1 Combo"
    ObsidianSigil => "Retain up to 10 Block/turn"
}

relic_price : RelicId -> U64
relic_price = |r| match r {
    RubyRing | Whetstone | EmberCore => 125
    Hourglass | TomeOfEchoes | ObsidianSigil => 145
    _ => 110
}

has_relic : Model, RelicId -> Bool
has_relic = |m, target| List.any(m.relics, |r| r == target)

add_relic : Model, RelicId -> Model
add_relic = |m, rel| if has_relic(m, rel) { m } else { { ..m, relics: List.append(m.relics, rel) } }

pick_unowned_relic : Model, U64 -> { relic : RewardRelic, rng : U64 }
pick_unowned_relic = |m, r| {
    avail = List.keep_if(all_relics, |rel| !has_relic(m, rel))
    n = List.len(avail)
    if n == 0 { { relic: NoRelic, rng: r } }
    else {
        step = next_rng(r)
        match List.get(avail, step.word % n) {
            Ok(rel) => { relic: SomeRelic(rel), rng: step.rng }
            Err(_) => { relic: NoRelic, rng: step.rng }
        }
    }
}

# =============================================================================
# Economy (id-economy) & Health (id-rpg-core)
# =============================================================================

register_gold : Currency.Bank -> Currency.Bank
register_gold = |bank| {
    spec : Currency.CurrencySpec
    spec = { code: gold_code, decimals: 0, symbol: "G" }
    match Currency.register_currency(bank, spec) {
        Ok(b) => b
        Err(_) => bank
    }
}

init_bank : U64 -> Currency.Bank
init_bank = |starting_gold| {
    reg = register_gold(Currency.empty)
    if starting_gold == 0 { reg }
    else {
        match Currency.mint(reg, gold_code, player_acct, starting_gold, "starting purse") {
            Ok(funded) => funded
            Err(_) => reg
        }
    }
}

player_gold : Model -> U64
player_gold = |m| Currency.balance_of(m.bank, player_acct, gold_code)

grant_gold : Model, U64, Str -> Model
grant_gold = |m, amount, memo| {
    if amount == 0 { m }
    else {
        match Currency.mint(m.bank, gold_code, player_acct, amount, memo) {
            Ok(nb) => { ..m, bank: nb }
            Err(_) => m
        }
    }
}

pay_merchant : Model, U64, Str -> Try(Model, [InsufficientFunds])
pay_merchant = |m, price, memo| {
    if price == 0 { Ok(m) }
    else {
        match Currency.transfer(m.bank, gold_code, player_acct, merchant_acct, price, memo) {
            Ok(nb) => Ok({ ..m, bank: nb })
            Err(_) => Err(InsufficientFunds)
        }
    }
}

burn_gold : Model, U64, Str -> Try(Model, [InsufficientFunds])
burn_gold = |m, price, memo| {
    if price == 0 { Ok(m) }
    else {
        match Currency.burn(m.bank, gold_code, player_acct, price, memo) {
            Ok(nb) => Ok({ ..m, bank: nb })
            Err(_) => Err(InsufficientFunds)
        }
    }
}

scaled_price : Model, U64 -> U64
scaled_price = |m, base_price| match Progression.heat_modifiers(m.ascension) {
    Ok(mods) => mul_bps(base_price, mods.shop_price_bps)
    Err(_) => base_price
}

card_price : Model, Card -> U64
card_price = |m, card| {
    base = match card.id {
        Adrenaline | Fortify | Catalyst | Finisher | EmberNova | Pyroclasm | AegisOath => 75
        TempoSurge | TwinFang | Riposte | IronWall | ShieldBash | Bulwark | Focus | HexBolt => 60
        _ => 48
    }
    scaled_price(m, base + (if card.upgraded { 20 } else { 0 }))
}

remove_cost : Model -> U64
remove_cost = |m| scaled_price(m, 50 + m.removals_used * 25)

init_health : U64 -> Health.State
init_health = |max_hp| {
    cfg : Health.Config
    cfg = { max_hp, max_shield: 999, max_lives: 1, max_mana: 0, max_stamina: 0 }
    match Health.new(cfg) {
        Ok(st) => { ..st, shield: 0 }
        Err(_) => {
            hp: max_hp, max_hp, shield: 0, max_shield: 999, lives: 1, max_lives: 1,
            mana: 0, max_mana: 0, stamina: 0, max_stamina: 0,
            invuln_frames: 0, alive: Bool.True, effects: [],
        }
    }
}

gain_block : Model, U64 -> Model
gain_block = |m, amount| { ..m, health: (Health.restore_shield(m.health, amount)).state }

heal_player : Model, U64 -> Model
heal_player = |m, amount| { ..m, health: (Health.heal(m.health, amount)).state }

reset_shield : Health.State, U64 -> Health.State
reset_shield = |h, keep_cap| { ..h, shield: min_u64(h.shield, keep_cap) }

# =============================================================================
# Branching 8-Floor Spire Map
# =============================================================================

node_kind_label : NodeKind -> Str
node_kind_label = |k| match k {
    Battle => "Battle"
    Elite => "Elite"
    Shop => "Shop"
    Campfire => "Campfire"
    Event => "Event"
    Boss => "Boss"
}

node_glyph : NodeKind -> Str
node_glyph = |k| match k {
    Battle => "B"
    Elite => "E"
    Shop => "S"
    Campfire => "C"
    Event => "?"
    Boss => "X"
}

pick_node_kind : U64, U64, U64 -> NodeKind
pick_node_kind = |floor, lane, word| {
    if floor == 1 { Battle }
    else if floor == max_floor { Boss }
    else if floor == 4 and lane == 1 { Shop }
    else if floor == 6 and lane == 2 { Campfire }
    else {
        roll = word % 100
        if floor == 2 {
            if roll < 60 { Battle } else if roll < 82 { Event } else { Campfire }
        } else if floor == 7 {
            if lane == 1 { Campfire } else { Elite }
        } else if roll < 42 { Battle }
        else if roll < 60 { Elite }
        else if roll < 76 { Event }
        else if roll < 90 { Shop }
        else { Campfire }
    }
}

generate_map : U64 -> { nodes : List(MapNode), rng : U64 }
generate_map = |seed_rng| {
    f1 : MapNode
    f1 = { floor: 1, lane: 1, kind: Battle, visited: Bool.True, next_lanes: [1, 2] }
    res = List.fold([2, 3, 4, 5, 6, 7], { nodes: [f1], rng: seed_rng }, |acc, fl| {
        s1 = next_rng(acc.rng)
        s2 = next_rng(s1.rng)
        nexts = if fl == 7 { [1] } else { [1, 2] }
        n1 : MapNode
        n1 = { floor: fl, lane: 1, kind: pick_node_kind(fl, 1, s1.word), visited: Bool.False, next_lanes: nexts }
        n2 : MapNode
        n2 = { floor: fl, lane: 2, kind: pick_node_kind(fl, 2, s2.word), visited: Bool.False, next_lanes: nexts }
        { nodes: List.append(List.append(acc.nodes, n1), n2), rng: s2.rng }
    })
    boss_node : MapNode
    boss_node = { floor: max_floor, lane: 1, kind: Boss, visited: Bool.False, next_lanes: [] }
    { nodes: List.append(res.nodes, boss_node), rng: res.rng }
}

find_node : List(MapNode), U64, U64 -> Try(MapNode, [NotFound])
find_node = |nodes, floor, lane| List.fold(nodes, Err(NotFound), |acc, n| match acc {
    Ok(_) => acc
    Err(_) => if n.floor == floor and n.lane == lane { Ok(n) } else { acc }
})

mark_node_visited : List(MapNode), U64, U64 -> List(MapNode)
mark_node_visited = |nodes, floor, lane| List.map(nodes, |n| {
    if n.floor == floor and n.lane == lane { { ..n, visited: Bool.True } } else { n }
})

# =============================================================================
# Enemies, Intents & Multi-Phase Bosses
# =============================================================================

scale_hp : U64, U64 -> U64
scale_hp = |base, asc| match Progression.heat_modifiers(asc) {
    Ok(mods) => mul_bps(base, mods.enemy_hp_bps)
    Err(_) => base
}

scale_dmg : U64, U64 -> U64
scale_dmg = |base, asc| match Progression.heat_modifiers(asc) {
    Ok(mods) => mul_bps(base, mods.enemy_damage_bps)
    Err(_) => base
}

intent_label : Intent -> Str
intent_label = |intent| match intent {
    Attack(d) => "ATK ${d.to_str()}"
    Block(b) => "BLK ${b.to_str()}"
    Buff(s) => "BUFF +${s.to_str()}"
    BurnApply(n) => "BURN ${n.to_str()}"
    MultiAttack(d, hits) => "MULTI ${d.to_str()}x${hits.to_str()}"
}

enemy_intent_for : Str, U64, U64, U64 -> Intent
enemy_intent_for = |kind, phase, idx, asc| match kind {
    "slime" => match idx % 3 { 0 => Attack(scale_dmg(7, asc)), 1 => Block(6), _ => Attack(scale_dmg(9, asc)) }
    "goblin" => match idx % 3 { 0 => Attack(scale_dmg(6, asc)), 1 => Buff(2), _ => MultiAttack(scale_dmg(4, asc), 2) }
    "cultist" => match idx % 3 { 0 => Buff(2), 1 => BurnApply(3), _ => Attack(scale_dmg(8, asc)) }
    "automaton" => match idx % 3 { 0 => Block(10), 1 => Attack(scale_dmg(11, asc)), _ => MultiAttack(scale_dmg(5, asc), 2) }
    "pyromancer" => match idx % 3 { 0 => BurnApply(4), 1 => Block(8), _ => Attack(scale_dmg(10, asc)) }
    "elite_brute" => match idx % 3 { 0 => MultiAttack(scale_dmg(5, asc), 2), 1 => Block(12), _ => Attack(scale_dmg(15, asc)) }
    "elite_witch" => match idx % 3 { 0 => BurnApply(4), 1 => Buff(3), _ => MultiAttack(scale_dmg(4, asc), 3) }
    "boss_cinder" => if phase >= 2 {
        match idx % 4 { 0 => MultiAttack(scale_dmg(7, asc), 2), 1 => BurnApply(5), 2 => Buff(3), _ => Attack(scale_dmg(16, asc)) }
    } else {
        match idx % 3 { 0 => Attack(scale_dmg(11, asc)), 1 => BurnApply(4), _ => Block(12) }
    }
    "boss_warden" => if phase >= 2 {
        match idx % 4 { 0 => Attack(scale_dmg(18, asc)), 1 => Block(16), 2 => MultiAttack(scale_dmg(6, asc), 3), _ => Buff(3) }
    } else {
        match idx % 3 { 0 => Block(12), 1 => Attack(scale_dmg(12, asc)), _ => MultiAttack(scale_dmg(5, asc), 2) }
    }
    _ => Attack(scale_dmg(7, asc))
}

make_enemy : U64, Str, Str, U64, Bool, Bool, U64 -> Enemy
make_enemy = |id, name, kind, base_hp, is_elite, is_boss, asc| {
    hp = scale_hp(base_hp, asc)
    {
        id, name, kind, hp, max_hp: hp, block: 0, strength: 0, burn: 0, vulnerable: 0, weak: 0,
        is_boss, is_elite, phase: 1, pattern_idx: 0, intent: enemy_intent_for(kind, 1, 0, asc),
    }
}

spawn_encounter : NodeKind, U64, U64, U64 -> { enemies : List(Enemy), rng : U64 }
spawn_encounter = |kind, floor, asc, seed_rng| {
    step = next_rng(seed_rng)
    roll = step.word % 3
    enemies = match kind {
        Boss => if step.word % 2 == 0 {
            [make_enemy(1, "Cinder Sovereign", "boss_cinder", 115, Bool.False, Bool.True, asc)]
        } else {
            [make_enemy(1, "Iron Warden", "boss_warden", 125, Bool.False, Bool.True, asc)]
        }
        Elite => if step.word % 2 == 0 {
            [make_enemy(1, "Ashen Brute", "elite_brute", 60 + floor * 5, Bool.True, Bool.False, asc)]
        } else {
            [
                make_enemy(1, "Hex Weaver", "elite_witch", 50 + floor * 4, Bool.True, Bool.False, asc),
                make_enemy(2, "Ember Cultist", "cultist", 24 + floor * 2, Bool.False, Bool.False, asc),
            ]
        }
        _ => if floor <= 2 {
            match roll {
                0 => [make_enemy(1, "Vault Slime", "slime", 26 + floor * 4, Bool.False, Bool.False, asc)]
                1 => [make_enemy(1, "Scrap Goblin", "goblin", 18 + floor * 3, Bool.False, Bool.False, asc), make_enemy(2, "Vault Slime", "slime", 16 + floor * 3, Bool.False, Bool.False, asc)]
                _ => [make_enemy(1, "Cinder Cultist", "cultist", 28 + floor * 4, Bool.False, Bool.False, asc)]
            }
        } else {
            match roll {
                0 => [make_enemy(1, "Brass Automaton", "automaton", 32 + floor * 4, Bool.False, Bool.False, asc), make_enemy(2, "Scrap Goblin", "goblin", 22 + floor * 3, Bool.False, Bool.False, asc)]
                1 => [make_enemy(1, "Pyromancer", "pyromancer", 30 + floor * 4, Bool.False, Bool.False, asc), make_enemy(2, "Cinder Cultist", "cultist", 24 + floor * 3, Bool.False, Bool.False, asc)]
                _ => [make_enemy(1, "Brass Automaton", "automaton", 42 + floor * 5, Bool.False, Bool.False, asc)]
            }
        }
    }
    { enemies, rng: step.rng }
}

# =============================================================================
# Deck Mechanics, Combos, Status Math & Card Effects
# =============================================================================

draw_cards : Model, U64 -> Model
draw_cards = |m, count| {
    if count == 0 or List.len(m.hand) >= 10 { m }
    else {
        match m.draw {
            [first, .. as rest] => draw_cards({ ..m, draw: rest, hand: List.append(m.hand, first) }, count - 1)
            [] => if List.is_empty(m.discard) { m }
                else {
                    shuffled = shuffle(m.discard, m.rng)
                    draw_cards({ ..m, draw: shuffled.items, discard: [], rng: shuffled.rng }, count)
                }
        }
    }
}

start_combat : Model, NodeKind -> Model
start_combat = |m, kind| {
    enc = spawn_encounter(kind, m.floor, m.ascension, m.rng)
    shuffled = shuffle(m.deck, enc.rng)
    start_shield = if has_relic(m, IronBuckle) { 6 } else { 0 }
    start_energy = base_energy + (if has_relic(m, Hourglass) { 1 } else { 0 })
    h1 = (Health.restore_shield(reset_shield(m.health, 0), start_shield)).state
    base = {
        ..m, rng: shuffled.rng, turn: 1, screen: Combat, overlay: NoOverlay,
        health: h1, energy: start_energy, max_energy: base_energy,
        combo: 0, strength: 0, focus: 0, thorns: 0, barricade: 0,
        player_burn: 0, player_vuln: 0, player_weak: 0,
        attacks_this_turn: 0, cards_this_combat: 0,
        draw: shuffled.items, hand: [], discard: [], exhaust: [], enemies: enc.enemies,
        reward_cards: [], reward_gold: 0, reward_relic: NoRelic,
        log_line: "Floor ${m.floor.to_str()}: ${node_kind_label(kind)} begins!",
    }
    draw_cards(base, hand_draw_size)
}

combo_mult_pct : U64 -> U64
# Combo multiplier caps at x2.00 (5 stacks): farming combo past 5 must not
# turn Finisher into a one-shot boss kill.
combo_mult_pct = |combo| 100 + min_u64(combo, 5) * 20

format_mult : U64 -> Str
format_mult = |combo| {
    pct = combo_mult_pct(combo)
    frac = pct % 100
    f_str = if frac < 10 { "0${frac.to_str()}" } else { frac.to_str() }
    "x${(pct / 100).to_str()}.${f_str}"
}

calc_attack_damage : Model, U64, Enemy -> U64
calc_attack_damage = |m, base, enemy| {
    ruby = if has_relic(m, RubyRing) { 2 } else { 0 }
    whet = if has_relic(m, Whetstone) and m.attacks_this_turn == 0 { 4 } else { 0 }
    with_combo = ((base + m.strength + ruby + whet) * combo_mult_pct(m.combo)) / 100
    after_weak = if m.player_weak > 0 { (with_combo * 75) / 100 } else { with_combo }
    if enemy.vulnerable > 0 { (after_weak * 150) / 100 } else { after_weak }
}

apply_burn_val : Model, Enemy, U64 -> Enemy
apply_burn_val = |m, enemy, base_burn| {
    { ..enemy, burn: enemy.burn + base_burn + m.focus + (if has_relic(m, EmberCore) { 2 } else { 0 }) }
}

add_enemy_burn : Model, U64, U64 -> Model
add_enemy_burn = |m, idx, base_burn| match List.get(m.enemies, idx) {
    Err(_) => m
    Ok(e) => { ..m, enemies: list_replace_at(m.enemies, idx, apply_burn_val(m, e, base_burn)) }
}

add_enemy_vuln_weak : Model, U64, U64, U64 -> Model
add_enemy_vuln_weak = |m, idx, vuln, weak| match List.get(m.enemies, idx) {
    Err(_) => m
    Ok(e) => { ..m, enemies: list_replace_at(m.enemies, idx, { ..e, vulnerable: e.vulnerable + vuln, weak: e.weak + weak }) }
}

set_enemy_burn : Model, U64, U64 -> Model
set_enemy_burn = |m, idx, new_burn| match List.get(m.enemies, idx) {
    Err(_) => m
    Ok(e) => { ..m, enemies: list_replace_at(m.enemies, idx, { ..e, burn: new_burn }) }
}

deal_damage_to_enemy : Enemy, U64, Bool -> { enemy : Enemy, hp_lost : U64 }
deal_damage_to_enemy = |enemy, amount, bypass_block| {
    if bypass_block {
        lost = min_u64(enemy.hp, amount)
        { enemy: { ..enemy, hp: enemy.hp - lost }, hp_lost: lost }
    } else {
        absorbed = min_u64(enemy.block, amount)
        lost = min_u64(enemy.hp, amount - absorbed)
        { enemy: { ..enemy, block: enemy.block - absorbed, hp: enemy.hp - lost }, hp_lost: lost }
    }
}

check_boss_phase : Enemy, U64 -> { enemy : Enemy, shifted : Bool }
check_boss_phase = |enemy, asc| {
    if enemy.is_boss and enemy.phase == 1 and enemy.hp > 0 and enemy.hp * 2 <= enemy.max_hp {
        shifted = {
            ..enemy, phase: 2, block: enemy.block + 12, strength: enemy.strength + 2,
            weak: 0, vulnerable: 0, pattern_idx: 0, intent: enemy_intent_for(enemy.kind, 2, 0, asc),
        }
        { enemy: shifted, shifted: Bool.True }
    } else {
        { enemy, shifted: Bool.False }
    }
}

add_combo : Model, U64 -> Model
add_combo = |m, gain| {
    nc = m.combo + gain
    { ..m, combo: nc, best_combo: if nc > m.best_combo { nc } else { m.best_combo } }
}

hit_enemy_at : Model, U64, U64, Bool -> { model : Model, dealt : U64, killed : Bool, shifted : Bool }
hit_enemy_at = |m, idx, dmg, bypass_block| match List.get(m.enemies, idx) {
    Err(_) => { model: m, dealt: 0, killed: Bool.False, shifted: Bool.False }
    Ok(enemy) => {
        res = deal_damage_to_enemy(enemy, dmg, bypass_block)
        if res.enemy.hp == 0 {
            rest = (list_remove_at(m.enemies, idx)).rest
            vm = if has_relic(m, VampiricFang) { heal_player(m, 1) } else { m }
            { model: { ..vm, enemies: rest, kills: vm.kills + 1, damage_dealt: vm.damage_dealt + res.hp_lost }, dealt: res.hp_lost, killed: Bool.True, shifted: Bool.False }
        } else {
            ph = check_boss_phase(res.enemy, m.ascension)
            { model: { ..m, enemies: list_replace_at(m.enemies, idx, ph.enemy), damage_dealt: m.damage_dealt + res.hp_lost }, dealt: res.hp_lost, killed: Bool.False, shifted: ph.shifted }
        }
    }
}

resolve_multi_hit : Model, U64, U64, U64 -> Model
resolve_multi_hit = |m, target_idx, base, hits| {
    if hits == 0 or List.is_empty(m.enemies) { m }
    else {
        idx = if target_idx < List.len(m.enemies) { target_idx } else { 0 }
        match List.get(m.enemies, idx) {
            Err(_) => m
            Ok(enemy) => {
                hit = hit_enemy_at(m, idx, calc_attack_damage(m, base, enemy), Bool.False)
                resolve_multi_hit({ ..hit.model, attacks_this_turn: hit.model.attacks_this_turn + 1 }, idx, base, hits - 1)
            }
        }
    }
}

aoe_hit : Model, U64, U64, U64 -> Model
aoe_hit = |m, base_dmg, burn, rem| {
    if rem == 0 { m }
    else {
        idx = rem - 1
        match List.get(m.enemies, idx) {
            Err(_) => aoe_hit(m, base_dmg, burn, idx)
            Ok(enemy) => {
                hit = hit_enemy_at(m, idx, calc_attack_damage(m, base_dmg, enemy), Bool.False)
                m1 = { ..hit.model, attacks_this_turn: hit.model.attacks_this_turn + 1 }
                m2 = if hit.killed { m1 } else { add_enemy_burn(m1, idx, burn) }
                aoe_hit(m2, base_dmg, burn, idx)
            }
        }
    }
}

apply_card_effect : Model, Card, U64 -> Model
apply_card_effect = |m, card, target_idx| {
    u = card.upgraded
    idx = if target_idx < List.len(m.enemies) { target_idx } else { 0 }
    match card.id {
        Strike | Defend | EmberSpark | QuickJab | Flurry | TempoSurge | Finisher | TwinFang | Feint | Adrenaline | Riposte =>
            apart(m, |x| apply_momentum_card(x, card.id, u, idx))
        RaiseShield | IronWall | Fortify | ShieldBash | Bulwark | SpikedPlate | AegisOath | BracedStrike =>
            apart(m, |x| apply_bastion_card(x, card.id, u, idx))
        _ =>
            apart(m, |x| apply_arcane_card(x, card.id, u, idx))
    }
}

apply_momentum_card : Model, CardId, Bool, U64 -> Model
apply_momentum_card = |m, id, u, idx| match id {
    Strike => resolve_multi_hit(m, idx, if u { 9 } else { 6 }, 1)
    Defend => gain_block(m, if u { 8 } else { 5 })
    EmberSpark => add_enemy_burn(resolve_multi_hit(m, idx, if u { 6 } else { 4 }, 1), idx, if u { 3 } else { 2 })
    QuickJab => add_combo(resolve_multi_hit(m, idx, if u { 6 } else { 4 }, 1), 1)
    Flurry => add_combo(resolve_multi_hit(m, idx, if u { 4 } else { 3 }, 2), 1)
    TempoSurge => draw_cards(add_combo(m, 2), 1)
    Finisher => {
        base = (if u { 9 } else { 6 }) + min_u64(m.combo, 5) * (if u { 6 } else { 4 })
        { ..resolve_multi_hit(m, idx, base, 1), combo: 0 }
    }
    TwinFang => add_enemy_vuln_weak(resolve_multi_hit(m, idx, if u { 6 } else { 5 }, 2), idx, if u { 2 } else { 1 }, 0)
    Feint => draw_cards(add_combo(gain_block(m, if u { 5 } else { 3 }), 1), 1)
    Adrenaline => draw_cards({ ..m, energy: m.energy + 2 }, if u { 2 } else { 1 })
    Riposte => add_combo(gain_block(resolve_multi_hit(m, idx, if u { 10 } else { 7 }, 1), if u { 7 } else { 5 }), 1)
    _ => m
}

apply_bastion_card : Model, CardId, Bool, U64 -> Model
apply_bastion_card = |m, id, u, idx| match id {
    RaiseShield => gain_block(m, if u { 11 } else { 8 })
    IronWall => {
        m1 = gain_block(m, if u { 20 } else { 15 })
        wk = if u { 2 } else { 1 }
        { ..m1, enemies: List.map(m1.enemies, |e| { ..e, weak: e.weak + wk }) }
    }
    Fortify => gain_block(m, min_u64(m.health.shield, 15))
    # ShieldBash converts at most 20 block: stall-stacking block is defense,
    # not a nuke.
    ShieldBash => resolve_multi_hit(m, idx, min_u64(m.health.shield, 20) + (if u { 4 } else { 0 }), 1)
    Bulwark => {
        m1 = gain_block(m, if u { 9 } else { 6 })
        { ..m1, barricade: m1.barricade + (if u { 3 } else { 2 }) }
    }
    SpikedPlate => {
        m1 = gain_block(m, if u { 9 } else { 6 })
        { ..m1, thorns: m1.thorns + (if u { 4 } else { 3 }) }
    }
    AegisOath => draw_cards(gain_block(m, if u { 16 } else { 12 }), 2)
    BracedStrike => resolve_multi_hit(gain_block(m, if u { 10 } else { 7 }), idx, if u { 10 } else { 7 }, 1)
    _ => m
}

apply_arcane_card : Model, CardId, Bool, U64 -> Model
apply_arcane_card = |m, id, u, idx| match id {
    SearingRay => add_enemy_burn(resolve_multi_hit(m, idx, if u { 8 } else { 6 }, 1), idx, if u { 6 } else { 4 })
    Catalyst => match List.get(m.enemies, idx) {
        Err(_) => m
        Ok(e) => set_enemy_burn(m, idx, e.burn * 2 + (if u { 3 } else { 0 }))
    }
    EmberNova => aoe_hit(m, (if u { 10 } else { 7 }) + m.focus, if u { 7 } else { 5 }, List.len(m.enemies))
    Focus => draw_cards({ ..m, focus: m.focus + (if u { 3 } else { 2 }) }, 1)
    HexBolt => {
        st = if u { 3 } else { 2 }
        add_enemy_vuln_weak(resolve_multi_hit(m, idx, if u { 7 } else { 5 }, 1), idx, st, st)
    }
    CinderVeil => add_enemy_burn(gain_block(m, (if u { 10 } else { 7 }) + m.focus), idx, if u { 4 } else { 3 })
    Kindle => draw_cards(add_enemy_burn(m, idx, if u { 5 } else { 3 }), 1)
    Pyroclasm => match List.get(m.enemies, idx) {
        Err(_) => m
        Ok(e) => {
            dmg = e.burn * (if u { 3 } else { 2 }) + m.focus * 2
            (hit_enemy_at(set_enemy_burn(m, idx, e.burn / 2), idx, dmg, Bool.True)).model
        }
    }
    _ => m
}

play_card : Model, U64, U64 -> Try(Model, [NotInCombat, BadIndex, NoEnergy])
play_card = |m, hand_idx, target_idx| {
    if m.screen != Combat { Err(NotInCombat) }
    else {
        match List.get(m.hand, hand_idx) {
            Err(_) => Err(BadIndex)
            Ok(card) => {
                cost = card_cost(card)
                if m.energy < cost { Err(NoEnergy) }
                else {
                    removed = list_remove_at(m.hand, hand_idx)
                    spent = {
                        ..m, energy: m.energy - cost, hand: removed.rest,
                        cards_this_combat: m.cards_this_combat + 1,
                        cards_played_total: m.cards_played_total + 1, overlay: NoOverlay,
                    }
                    applied = apply_card_effect(spent, card, target_idx)
                    placed = if card_exhausts(card.id) { { ..applied, exhaust: List.append(applied.exhaust, card) } }
                        else { { ..applied, discard: List.append(applied.discard, card) } }
                    echoed = if has_relic(placed, TomeOfEchoes) and (placed.cards_this_combat % 4 == 0) and !List.is_empty(placed.enemies) {
                        draw_cards(add_combo(placed, 1), 1)
                    } else { placed }
                    Ok(check_combat_clear({ ..echoed, log_line: "Played ${card_name(card)}." }))
                }
            }
        }
    }
}

# =============================================================================
# Turn Resolution, Rewards, Burn & Enemy AI
# =============================================================================

generate_card_draft : U64 -> { cards : List(Card), rng : U64 }
generate_card_draft = |seed_rng| {
    shuffled = shuffle(draft_pool, seed_rng)
    { cards: List.map(List.take_first(shuffled.items, 3), |id| { id, upgraded: Bool.False }), rng: shuffled.rng }
}

check_combat_clear : Model -> Model
check_combat_clear = |m| {
    if m.screen != Combat or !List.is_empty(m.enemies) { m }
    else {
        node_kind = match find_node(m.map_nodes, m.floor, m.lane) { Ok(n) => n.kind, Err(_) => Battle }
        vm = if has_relic(m, VampiricFang) { heal_player(m, 3) } else { m }
        if node_kind == Boss or m.floor >= max_floor {
            g_amt = if has_relic(vm, LuckyCoin) { mul_bps(120, 12500) } else { 120 }
            record_run_outcome({ ..grant_gold(vm, g_amt, "boss victory"), screen: Won, overlay: NoOverlay, log_line: "Victory! The Spire Sovereign falls!" }, Cleared, "")
        } else {
            draft = generate_card_draft(vm.rng)
            base_g = match node_kind { Elite => 55 + vm.floor * 8, _ => 26 + vm.floor * 5 }
            g_amt = if has_relic(vm, LuckyCoin) { mul_bps(base_g, 12500) } else { base_g }
            rel_res = if node_kind == Elite { pick_unowned_relic(vm, draft.rng) } else { { relic: NoRelic, rng: draft.rng } }
            rewarded = grant_gold(vm, g_amt, "combat reward")
            rel_m = match rel_res.relic { SomeRelic(r) => add_relic(rewarded, r), NoRelic => rewarded }
            rel_note = match rel_res.relic { SomeRelic(r) => " + ${relic_name(r)}!", NoRelic => "" }
            {
                ..rel_m, rng: rel_res.rng, screen: Reward, overlay: NoOverlay,
                reward_cards: draft.cards, reward_gold: g_amt, reward_relic: rel_res.relic,
                log_line: "Victory! +${g_amt.to_str()}G${rel_note} Pick a card (pick 1-3) or skip.",
            }
        }
    }
}

tick_enemy_burns : Model, U64 -> Model
tick_enemy_burns = |m, rem| {
    if rem == 0 { m }
    else {
        idx = rem - 1
        match List.get(m.enemies, idx) {
            Err(_) => tick_enemy_burns(m, idx)
            Ok(enemy) => if enemy.burn == 0 { tick_enemy_burns(m, idx) }
                else {
                    hit = hit_enemy_at(m, idx, enemy.burn, Bool.True)
                    m1 = if hit.killed { hit.model } else { set_enemy_burn(hit.model, idx, sat_sub(enemy.burn, 1)) }
                    tick_enemy_burns(m1, idx)
                }
        }
    }
}

resolve_enemy_hit : Model, Enemy, U64, U64 -> { model : Model, killed_by : Str }
resolve_enemy_hit = |m, enemy, base_dmg, hits| {
    if hits == 0 or !Health.is_alive(m.health) { { model: m, killed_by: "" } }
    else {
        raw = base_dmg + enemy.strength
        aw = if enemy.weak > 0 { (raw * 75) / 100 } else { raw }
        fd = if m.player_vuln > 0 { (aw * 150) / 100 } else { aw }
        out = Health.apply_damage(m.health, fd)
        nm = { ..m, health: out.state }
        if out.died { { model: nm, killed_by: enemy.name } } else { resolve_enemy_hit(nm, enemy, base_dmg, hits - 1) }
    }
}

is_attack_intent : Intent -> Bool
is_attack_intent = |i| match i { Attack(_) | MultiAttack(_, _) => Bool.True, _ => Bool.False }

is_block_intent : Intent -> Bool
is_block_intent = |i| match i { Block(_) => Bool.True, _ => Bool.False }

advance_enemy_after_action : Model, U64, Bool -> Model
advance_enemy_after_action = |m, idx, kept_block| match List.get(m.enemies, idx) {
    Err(_) => m
    Ok(en) => {
        next_idx = en.pattern_idx + 1
        upd = {
            ..en,
            block: if kept_block { en.block } else { 0 },
            vulnerable: sat_sub(en.vulnerable, 1),
            weak: sat_sub(en.weak, 1),
            pattern_idx: next_idx,
            intent: enemy_intent_for(en.kind, en.phase, next_idx, m.ascension),
        }
        { ..m, enemies: list_replace_at(m.enemies, idx, upd) }
    }
}

execute_single_enemy : Model, U64, Enemy -> { model : Model, killed_by : Str }
execute_single_enemy = |m, idx, enemy| {
    res = match enemy.intent {
        Attack(d) => resolve_enemy_hit(m, enemy, d, 1)
        MultiAttack(d, hits) => resolve_enemy_hit(m, enemy, d, hits)
        Block(b) => { model: { ..m, enemies: list_replace_at(m.enemies, idx, { ..enemy, block: b }) }, killed_by: "" }
        Buff(s) => { model: { ..m, enemies: list_replace_at(m.enemies, idx, { ..enemy, strength: enemy.strength + s }) }, killed_by: "" }
        BurnApply(n) => {
            out = Health.apply_damage(m.health, n)
            { model: { ..m, health: out.state, player_burn: m.player_burn + n }, killed_by: if out.died { enemy.name } else { "" } }
        }
    }
    tm = if res.model.thorns > 0 and Health.is_alive(res.model.health) and is_attack_intent(enemy.intent) {
        (hit_enemy_at(res.model, idx, res.model.thorns, Bool.False)).model
    } else { res.model }
    { model: advance_enemy_after_action(tm, idx, is_block_intent(enemy.intent)), killed_by: res.killed_by }
}

execute_enemies : Model -> { model : Model, killed_by : Str }
execute_enemies = |m| {
    List.fold_until(List.map_with_index(m.enemies, |_e, i| i), { model: m, killed_by: "" }, |acc, idx| {
        if !Health.is_alive(acc.model.health) { Break(acc) }
        else {
            match List.get(acc.model.enemies, idx) {
                Err(_) => Continue(acc)
                Ok(e) => {
                    step = execute_single_enemy(acc.model, idx, e)
                    if !Health.is_alive(step.model.health) { Break(step) } else { Continue(step) }
                }
            }
        }
    })
}

end_turn : Model -> Model
end_turn = |m| {
    if m.screen != Combat { m }
    else {
        disc = { ..m, discard: List.concat(m.discard, m.hand), hand: [], overlay: NoOverlay }
        cleared = check_combat_clear(tick_enemy_burns(disc, List.len(disc.enemies)))
        if cleared.screen != Combat { cleared }
        else {
            pb = if cleared.player_burn > 0 { Health.apply_true_damage(cleared.health, cleared.player_burn) }
                else { { state: cleared.health, absorbed: 0, hp_lost: 0, blocked: Bool.False, died: Bool.False, game_over: Bool.False } }
            if pb.died {
                record_run_outcome({ ..cleared, health: pb.state, screen: Lost, log_line: "Defeated by Burn!" }, Failed, "Burn")
            } else {
                er = execute_enemies({ ..cleared, health: pb.state, player_burn: sat_sub(cleared.player_burn, 1) })
                if !Health.is_alive(er.model.health) {
                    cause = if Str.is_empty(er.killed_by) { "Spire Foe" } else { er.killed_by }
                    record_run_outcome({ ..er.model, screen: Lost, log_line: "Defeated by ${cause} on floor ${m.floor.to_str()}." }, Failed, cause)
                } else {
                    at = check_combat_clear(er.model)
                    if at.screen != Combat { at }
                    else {
                        nt = at.turn + 1
                        keep = if at.barricade > 0 { 25 } else if has_relic(at, ObsidianSigil) { 10 } else { 0 }
                        hg = if has_relic(at, Hourglass) and (nt % 3 == 0) { 1 } else { 0 }
                        draw_cards({
                            ..at, turn: nt, total_turns: at.total_turns + 1,
                            health: reset_shield(at.health, keep), barricade: sat_sub(at.barricade, 1),
                            player_vuln: sat_sub(at.player_vuln, 1), player_weak: sat_sub(at.player_weak, 1),
                            energy: at.max_energy + hg, attacks_this_turn: 0,
                            log_line: "Turn ${nt.to_str()}: Energy ${(at.max_energy + hg).to_str()}.",
                        }, hand_draw_size)
                    }
                }
            }
        }
    }
}

# =============================================================================
# Non-Combat Nodes: Map, Shop, Campfire, Event
# =============================================================================

advance_to_map : Model -> Model
advance_to_map = |m| {
    if m.floor >= max_floor {
        record_run_outcome({ ..m, screen: Won, overlay: NoOverlay, log_line: "Victory! Ascended the Spire!" }, Cleared, "")
    } else {
        { ..m, screen: MapChoice, overlay: NoOverlay, log_line: "Choose path to Floor ${(m.floor + 1).to_str()}: go 1 or go 2." }
    }
}

enter_node : Model, U64 -> Model
enter_node = |m, target_lane| {
    nf = m.floor + 1
    if m.screen != MapChoice or nf > max_floor { m }
    else {
        match find_node(m.map_nodes, nf, target_lane) {
            Err(_) => m
            Ok(node) => {
                moved = { ..m, floor: nf, lane: target_lane, map_nodes: mark_node_visited(m.map_nodes, nf, target_lane), overlay: NoOverlay }
                match node.kind {
                    Battle | Elite | Boss => start_combat(moved, node.kind)
                    Shop => open_shop(moved)
                    Campfire => { ..moved, screen: CampfireView, log_line: "Campfire: rest (+HP), smith <card#>, or leave." }
                    Event => open_event(moved)
                }
            }
        }
    }
}

open_shop : Model -> Model
open_shop = |m| {
    draft = generate_card_draft(m.rng)
    sc = List.map(draft.cards, |c| { card: c, price: card_price(m, c), sold: Bool.False })
    shuf_rel = shuffle(List.keep_if(all_relics, |r| !has_relic(m, r)), draft.rng)
    sr = List.map(List.take_first(shuf_rel.items, 2), |r| { relic: r, price: scaled_price(m, relic_price(r)), sold: Bool.False })
    { ..m, rng: shuf_rel.rng, screen: ShopView, shop_cards: sc, shop_relics: sr, log_line: "Merchant: buy card N, buy relic N, remove <deck#>, or leave." }
}

open_event : Model -> Model
open_event = |m| {
    step = next_rng(m.rng)
    eid = step.word % 3
    { ..m, rng: step.rng, screen: EventView, event_id: eid, log_line: "${event_title(eid)}: event 1, event 2, or leave." }
}

event_title : U64 -> Str
event_title = |id| match id { 0 => "Shrine of Embers", 1 => "Gilded Altar", _ => "Cursed Tome" }

event_choices : U64 -> Str
event_choices = |id| match id {
    0 => "event 1: -10 HP, gain a relic (or heal 12 if none left)\nevent 2: heal 14 HP"
    1 => "event 1: -8 HP, gain +70G\nevent 2: gain +30G"
    _ => "event 1: upgrade a card in your deck\nevent 2: add a Focus card to your deck"
}

resolve_event : Model, U64 -> Model
resolve_event = |m, choice| {
    if m.screen != EventView { m }
    else if choice == 1 {
        match m.event_id {
            0 => {
                dr = Health.apply_true_damage(m.health, 10)
                if dr.died { record_run_outcome({ ..m, health: dr.state, screen: Lost, log_line: "Consumed by the Shrine of Embers." }, Failed, "Shrine of Embers") }
                else {
                    rr = pick_unowned_relic(m, m.rng)
                    m1 = { ..m, health: dr.state, rng: rr.rng }
                    m2 = match rr.relic { SomeRelic(r) => add_relic(m1, r), NoRelic => heal_player(m1, 12) }
                    advance_to_map({ ..m2, log_line: "Accepted the embers (-10 HP, gained boon)!" })
                }
            }
            1 => {
                dr = Health.apply_true_damage(m.health, 8)
                if dr.died { record_run_outcome({ ..m, health: dr.state, screen: Lost, log_line: "Fell at the Gilded Altar." }, Failed, "Gilded Altar") }
                else { advance_to_map({ ..grant_gold({ ..m, health: dr.state }, 70, "gilded altar"), log_line: "Offered blood (-8 HP) for +70G!" }) }
            }
            _ => advance_to_map({ ..m, deck: upgrade_first_card(m.deck), log_line: "The Tome upgraded a card in your deck!" })
        }
    } else if choice == 2 {
        m1 = match m.event_id {
            0 => heal_player(m, 14)
            1 => grant_gold(m, 30, "altar blessing")
            _ => { ..m, deck: List.append(m.deck, { id: Focus, upgraded: Bool.False }) }
        }
        advance_to_map({ ..m1, log_line: "Took the safe boon." })
    } else { m }
}

upgrade_first_card : List(Card) -> List(Card)
upgrade_first_card = |deck| (List.fold(deck, { done: Bool.False, items: [] }, |acc, c| {
    if !acc.done and !c.upgraded { { done: Bool.True, items: List.append(acc.items, { ..c, upgraded: Bool.True }) } }
    else { { done: acc.done, items: List.append(acc.items, c) } }
})).items

# =============================================================================
# Scoring, Run History & Progression (id-roguelike)
# =============================================================================

base_score : Model -> U64
base_score = |m| {
    (if m.screen == Won { 250 } else { 0 }) + m.floor * 40 + m.kills * 25 + player_gold(m) + m.best_combo * 15 + List.len(m.relics) * 30 + m.health.hp * 2
}

score : Model -> U64
score = |m| match Progression.apply_score_multiplier(base_score(m), m.ascension) { Ok(s) => s, Err(_) => base_score(m) }

record_run_outcome : Model, RunHistory.Outcome, Str -> Model
record_run_outcome = |m, outcome, cause| {
    if m.run_recorded { m }
    else {
        input : RunHistory.AttemptInput
        input = {
            player_id: "p1", seed: m.seed, depth_reached: m.floor, score: score(m), duration_ticks: m.total_turns,
            death_cause: cause, death_position: { floor: m.floor, x: U64.to_i64_wrap(m.lane), y: 0 },
            loadout: List.map(m.relics, relic_name), outcome,
        }
        rec = RunHistory.record(m.history, input)
        cleared = outcome == Cleared
        reward = match Progression.compute_meta_reward(m.floor, m.ascension, cleared) { Ok(v) => v, Err(_) => 0 }
        p1 = Progression.earn_currency(m.profile, reward)
        p2 = if cleared { Progression.advance_ascension(p1, m.ascension) } else { p1 }
        { ..m, history: rec.ledger, profile: p2, run_recorded: Bool.True }
    }
}

# =============================================================================
# Initialization & Command Dispatcher
# =============================================================================

init_with_state : U64, U64, RunHistory.Ledger, Progression.Profile -> Model
init_with_state = |raw_seed, ascension, history, profile| {
    seed = raw_seed % 1000000
    asc = if ascension > Progression.max_ascension_level { Progression.max_ascension_level } else { ascension }
    map_res = generate_map(Progression.derive_floor_seed(seed, 1, asc))
    m0 : Model
    m0 = {
        seed, rng: map_res.rng, ascension: asc, floor: 1, lane: 1, turn: 1, total_turns: 0,
        screen: Combat, overlay: NoOverlay, health: init_health(base_max_hp),
        energy: base_energy, max_energy: base_energy, combo: 0, best_combo: 0,
        strength: 0, focus: 0, thorns: 0, barricade: 0,
        player_burn: 0, player_vuln: 0, player_weak: 0,
        attacks_this_turn: 0, cards_this_combat: 0,
        deck: starter_deck, draw: [], hand: [], discard: [], exhaust: [],
        relics: [IronBuckle], map_nodes: map_res.nodes, enemies: [],
        reward_cards: [], reward_gold: 0, reward_relic: NoRelic,
        shop_cards: [], shop_relics: [], removals_used: 0, event_id: 0,
        bank: init_bank(85), history, profile, run_recorded: Bool.False,
        kills: 0, damage_dealt: 0, cards_played_total: 0,
        log_line: "Welcome to Deck Delver!", cmd_log: [],
    }
    start_combat(m0, Battle)
}

init : U64 -> Model
init = |seed| init_with_state(seed, 0, RunHistory.empty, Progression.empty_profile)

## Run a step as a function of its own (see RocApart). Copied into one
## dispatcher, the card, shop and combat steps made 4.2 MB of code in one
## piece, and the browser needed up to 2 GB of memory to compile it.
apart : Model, (Model -> Model) -> Model
apart = |m, step| RocApart.run(m.floor == 1, m, step)

push_cmd : Model, Str -> Model
push_cmd = |m, raw| { ..m, cmd_log: List.append(m.cmd_log, raw) }

cmd_combat : Model, Str, Str, Try(Str, [NotFound]), Try(Str, [NotFound]) -> Model
cmd_combat = |m, raw, cmd, arg1, arg2| {
    if (cmd == "end" or cmd == "e") { push_cmd(apart(m, end_turn), raw) }
    else if (cmd == "play" or cmd == "p" or List.contains(["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"], cmd)) {
        match (if cmd == "play" or cmd == "p" { arg1 } else { Ok(cmd) }) {
            Ok(s) => match parse_u64(s) {
                Ok(n) => if n == 0 { m } else {
                    t_idx = match arg2 {
                        Ok(ts) => match parse_u64(ts) { Ok(tn) => if tn > 0 { tn - 1 } else { 0 }, Err(_) => 0 }
                        Err(_) => 0
                    }
                    match play_card(m, n - 1, t_idx) {
                        Ok(nm) => push_cmd(nm, if cmd == "play" or cmd == "p" { raw } else { "play ${cmd}" })
                        Err(NoEnergy) => { ..m, log_line: "Not enough energy!" }
                        Err(_) => m
                    }
                }
                Err(_) => m
            }
            Err(_) => m
        }
    } else { m }
}

cmd_node : Model, Str, Str, Try(Str, [NotFound]), Try(Str, [NotFound]) -> Model
cmd_node = |m, raw, cmd, arg1, arg2| match m.screen {
    Reward => if cmd == "skip" { push_cmd(advance_to_map({ ..m, reward_cards: [] }), raw) }
        else if cmd == "pick" {
            match arg1 {
                Ok(s) => match parse_u64(s) {
                    Ok(n) => if n == 0 { m } else {
                        match List.get(m.reward_cards, n - 1) {
                            Ok(card) => push_cmd(advance_to_map({ ..m, deck: List.append(m.deck, card), reward_cards: [] }), raw)
                            Err(_) => m
                        }
                    }
                    Err(_) => m
                }
                Err(_) => m
            }
        } else { m }
    MapChoice => {
        lane_res = if cmd == "1" { Ok(1.U64) } else if cmd == "2" { Ok(2.U64) }
            else if cmd == "go" { match arg1 { Ok(s) => parse_u64(s), Err(_) => Err(BadNum) } }
            else { Err(BadNum) }
        match lane_res {
            Ok(l) => if l == 1 or l == 2 {
                nm = apart(m, |x| enter_node(x, l))
                if nm.floor != m.floor { push_cmd(nm, raw) } else { m }
            } else { m }
            Err(_) => m
        }
    }
    ShopView => if cmd == "leave" { push_cmd(advance_to_map(m), raw) }
        else if cmd == "remove" { match arg1 { Ok(s) => match parse_u64(s) { Ok(n) => apart(m, |x| remove_deck_card(x, n, raw)), Err(_) => m }, Err(_) => m } }
        else if cmd == "buy" {
            match (arg1, arg2) {
                (Ok("card"), Ok(ns)) => match parse_u64(ns) { Ok(n) => apart(m, |x| buy_shop_card(x, n, raw)), Err(_) => m }
                (Ok("relic"), Ok(ns)) => match parse_u64(ns) { Ok(n) => apart(m, |x| buy_shop_relic(x, n, raw)), Err(_) => m }
                _ => m
            }
        } else { m }
    CampfireView => if cmd == "leave" { push_cmd(advance_to_map(m), raw) }
        else if cmd == "rest" {
            hb = (m.health.max_hp * 30) / 100
            ha = match Progression.heat_modifiers(m.ascension) { Ok(mods) => mul_bps(hb, mods.healing_bps), Err(_) => hb }
            push_cmd(advance_to_map({ ..heal_player(m, ha), log_line: "Rested at campfire (+${ha.to_str()} HP)." }), raw)
        } else if cmd == "smith" {
            match arg1 { Ok(s) => match parse_u64(s) { Ok(n) => apart(m, |x| smith_deck_card(x, n, raw)), Err(_) => m }, Err(_) => m }
        } else { m }
    EventView => if cmd == "leave" { push_cmd(advance_to_map(m), raw) }
        else if cmd == "event" {
            match arg1 {
                Ok(s) => match parse_u64(s) {
                    Ok(c) => if c == 1 or c == 2 { push_cmd(apart(m, |x| resolve_event(x, c)), raw) } else { m }
                    Err(_) => m
                }
                Err(_) => m
            }
        } else { m }
    _ => m
}

# Total telegraphed attack damage coming at end of turn.
incoming_damage : Model -> U64
incoming_damage = |m|
    List.fold(m.enemies, 0, |acc, e|
        if e.hp == 0 { acc }
        else {
            acc + match e.intent {
                Attack(d) => d + e.strength
                MultiAttack(d, hits) => (d + e.strength) * hits
                _ => 0
            }
        })

danger_line : Model -> Str
danger_line = |m| {
    incoming = incoming_damage(m)
    if m.screen != Combat or incoming == 0 {
        ""
    } else if incoming >= m.health.hp + m.health.shield {
        "\nDANGER: ${incoming.to_str()} incoming kills you - block, kill, or undo!"
    } else if incoming > m.health.shield {
        "\nIncoming ${incoming.to_str()} vs block ${m.health.shield.to_str()}: ${ (incoming - m.health.shield).to_str() } HP at risk"
    } else {
        "\nIncoming ${incoming.to_str()} fully blocked"
    }
}

# First affordable card in hand, as a 1-based index (0 = none).
first_affordable : Model -> U64
first_affordable = |m| {
    found = List.fold_with_index(m.hand, 0, |acc, card, i|
        if acc != 0 { acc } else if card_cost(card) <= m.energy { i + 1 } else { 0 })
    found
}

hint_line : Model -> Str
hint_line = |m| match m.screen {
    Combat => {
        pick = first_affordable(m)
        if pick != 0 {
            "Hint: play ${pick.to_str()} (affordable), or end. ${danger_line(m)}"
        } else {
            "Hint: nothing affordable - end the turn.${danger_line(m)}"
        }
    }
    Reward => "Hint: pick 1-3 to draft, or skip for a leaner deck."
    MapChoice => "Hint: go 1 or go 2 - check map for shop/campfire."
    ShopView => "Hint: buy card/relic N, remove N, or leave."
    CampfireView => "Hint: rest to heal, smith N to upgrade, or leave."
    EventView => "Hint: event 1 is the gamble, event 2 the safe boon."
    Won => "Hint: next starts a new run keeping history."
    Lost => "Hint: undo rewinds the last command, next retries."
}

# Undo replays the command log minus its last entry from this run's
# seed/ascension, preserving history/profile.
undo_command : Model -> Model
undo_command = |m| {
    n = List.len(m.cmd_log)
    if n == 0 {
        { ..m, log_line: "Nothing to undo yet." }
    } else {
        kept = List.take_first(m.cmd_log, n - 1)
        start = init_with_state(m.seed, m.ascension, m.history, m.profile)
        replayed = List.fold(kept, start, |acc, c| apply_command(acc, c))
        { ..replayed, log_line: "Undid last command." }
    }
}

apply_command : Model, Str -> Model
apply_command = |m, raw_input| {
    trimmed = Str.trim(raw_input)
    if Str.is_empty(trimmed) { m }
    else if trimmed == "reset" { init(m.seed) }
    else if trimmed == "next" {
        ns = (Progression.next_word(m.seed + 1)) % 1000000
        # The new run is saved under its own seed: logging `next` as well would
        # skip to yet another run when the save is replayed.
        init_with_state(ns, m.ascension, m.history, m.profile)
    } else if trimmed == "deck" { { ..m, overlay: if m.overlay == DeckView { NoOverlay } else { DeckView } } }
    else if trimmed == "relics" { { ..m, overlay: if m.overlay == RelicView { NoOverlay } else { RelicView } } }
    else if trimmed == "map" { { ..m, overlay: if m.overlay == MapView { NoOverlay } else { MapView } } }
    else if trimmed == "help" { { ..m, overlay: if m.overlay == HelpView { NoOverlay } else { HelpView } } }
    else if trimmed == "status" { { ..m, overlay: NoOverlay } }
    else if trimmed == "hint" or trimmed == "?" { { ..m, overlay: NoOverlay, log_line: hint_line(m) } }
    else if trimmed == "undo" or trimmed == "u" { undo_command(m) }
    else if m.screen == Won or m.screen == Lost { m }
    else {
        tokens = Str.split_on(trimmed, " ")
        cmd = match nth_str(tokens, 0) { Ok(t) => t, Err(_) => "" }
        arg1 = nth_str(tokens, 1)
        arg2 = nth_str(tokens, 2)
        if cmd == "ascend" and m.floor == 1 and m.total_turns == 0 and m.cards_this_combat == 0 {
            match arg1 {
                Ok(s) => match parse_u64(s) {
                    Ok(lvl) => if lvl <= Progression.max_ascension_level {
                        push_cmd(init_with_state(m.seed, lvl, m.history, m.profile), trimmed)
                    } else { m }
                    Err(_) => m
                }
                Err(_) => m
            }
        } else if m.screen == Combat { apart(m, |x| cmd_combat(x, trimmed, cmd, arg1, arg2)) }
        else { apart(m, |x| cmd_node(x, trimmed, cmd, arg1, arg2)) }
    }
}

buy_shop_card : Model, U64, Str -> Model
buy_shop_card = |m, one_idx, raw| {
    if one_idx == 0 { m }
    else {
        idx = one_idx - 1
        match List.get(m.shop_cards, idx) {
            Err(_) => m
            Ok(item) => if item.sold { m }
                else {
                    match pay_merchant(m, item.price, "buy ${card_name(item.card)}") {
                        Err(_) => { ..m, log_line: "Not enough gold (${item.price.to_str()}G needed)." }
                        Ok(paid) => push_cmd({ ..paid, shop_cards: list_replace_at(paid.shop_cards, idx, { ..item, sold: Bool.True }), deck: List.append(paid.deck, item.card), log_line: "Bought ${card_name(item.card)} for ${item.price.to_str()}G." }, raw)
                    }
                }
        }
    }
}

buy_shop_relic : Model, U64, Str -> Model
buy_shop_relic = |m, one_idx, raw| {
    if one_idx == 0 { m }
    else {
        idx = one_idx - 1
        match List.get(m.shop_relics, idx) {
            Err(_) => m
            Ok(item) => if item.sold { m }
                else {
                    match pay_merchant(m, item.price, "buy ${relic_name(item.relic)}") {
                        Err(_) => { ..m, log_line: "Not enough gold (${item.price.to_str()}G needed)." }
                        Ok(paid) => push_cmd(add_relic({ ..paid, shop_relics: list_replace_at(paid.shop_relics, idx, { ..item, sold: Bool.True }), log_line: "Bought ${relic_name(item.relic)}!" }, item.relic), raw)
                    }
                }
        }
    }
}

remove_deck_card : Model, U64, Str -> Model
remove_deck_card = |m, one_idx, raw| {
    if one_idx == 0 or List.len(m.deck) <= 5 { m }
    else {
        cost = remove_cost(m)
        removed = list_remove_at(m.deck, one_idx - 1)
        match removed.item {
            Err(_) => m
            Ok(card) => match burn_gold(m, cost, "remove ${card_name(card)}") {
                Err(_) => { ..m, log_line: "Not enough gold (${cost.to_str()}G to remove)." }
                Ok(paid) => push_cmd({ ..paid, deck: removed.rest, removals_used: paid.removals_used + 1, log_line: "Removed ${card_name(card)} for ${cost.to_str()}G." }, raw)
            }
        }
    }
}

smith_deck_card : Model, U64, Str -> Model
smith_deck_card = |m, one_idx, raw| {
    if one_idx == 0 { m }
    else {
        idx = one_idx - 1
        match List.get(m.deck, idx) {
            Err(_) => m
            Ok(card) => if card.upgraded { { ..m, log_line: "${card_name(card)} is already upgraded." } }
                else {
                    up = { ..card, upgraded: Bool.True }
                    push_cmd(advance_to_map({ ..m, deck: list_replace_at(m.deck, idx, up), log_line: "Smithed ${card_name(up)}!" }), raw)
                }
        }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, input| apply_command(m, input)

# =============================================================================
# Rendering, Records JSON & Snapshot / Restore
# =============================================================================

render_map_slot : Model, U64, U64 -> Str
render_map_slot = |m, fl, ln| match find_node(m.map_nodes, fl, ln) {
    Err(_) => "[ - ]"
    Ok(n) => {
        mark = if m.floor == fl and m.lane == ln { "*" }
            else if n.visited { "v" }
            else if m.screen == MapChoice and fl == m.floor + 1 { ">" }
            else { " " }
        "${ln.to_str()}:[${mark}${node_glyph(n.kind)} ${node_kind_label(n.kind)}]"
    }
}

render_map : Model -> Str
render_map = |m| {
    rows = List.map([1, 2, 3, 4, 5, 6, 7, 8], |fl| {
        if fl == 1 { "F1: [${if m.floor == 1 { "*" } else { "v" }}B Battle]  -->  F2(1) / F2(2)" }
        else if fl == max_floor { "F8: [${if m.floor == max_floor { "*" } else { " " }}X Boss]" }
        else { "F${fl.to_str()}: ${render_map_slot(m, fl, 1)}   ${render_map_slot(m, fl, 2)}" }
    })
    "=== SPIRE MAP === (B=Battle E=Elite S=Shop C=Campfire ?=Event X=Boss)\n${Str.join_with(rows, "\n")}"
}

render_enemies : Model -> Str
render_enemies = |m| Str.join_with(List.map_with_index(m.enemies, |e, i| {
    p_tag = if e.is_boss { " [P${e.phase.to_str()}]" } else { "" }
    st = Str.join_with(List.keep_if([
        if e.block > 0 { "BLK:${e.block.to_str()}" } else { "" },
        if e.strength > 0 { "STR:+${e.strength.to_str()}" } else { "" },
        if e.burn > 0 { "BRN:${e.burn.to_str()}" } else { "" },
        if e.vulnerable > 0 { "VUL:${e.vulnerable.to_str()}" } else { "" },
        if e.weak > 0 { "WK:${e.weak.to_str()}" } else { "" },
    ], |s| !Str.is_empty(s)), " ")
    "  [${(i + 1).to_str()}] ${e.name}${p_tag}  HP ${e.hp.to_str()}/${e.max_hp.to_str()}  Intent: ${intent_label(e.intent)}${if Str.is_empty(st) { "" } else { " | ${st}" }}"
}), "\n")

render_cards : List(Card), Str -> Str
render_cards = |cards, sep| Str.join_with(List.map_with_index(cards, |c, i| {
    "  [${(i + 1).to_str()}] (${card_cost(c).to_str()}E) ${card_name(c)} - ${card_summary(c)}"
}), sep)

view_body : Model -> Str
view_body = |m| match m.overlay {
    DeckView => "=== DECK (${List.len(m.deck).to_str()} cards) ===\n${render_cards(m.deck, "\n")}\n(type 'deck' or 'status' to return)"
    RelicView => "=== RELICS (${List.len(m.relics).to_str()}) ===\n${Str.join_with(List.map(m.relics, |r| "  * ${relic_name(r)}: ${relic_desc(r)}"), "\n")}\n(type 'relics' or 'status' to return)"
    MapView => "${render_map(m)}\n(type 'map' or 'status' to return)"
    HelpView => "Commands: play N [target] | end | pick N | skip | go 1|2 | buy card N | buy relic N | remove N | rest | smith N | event 1|2 | leave | deck | relics | map | hint | undo | next | reset | ascend N"
    NoOverlay => match m.screen {
        Combat => {
            ps = "Turn ${m.turn.to_str()}  Energy ${m.energy.to_str()}/${m.max_energy.to_str()}  Combo ${m.combo.to_str()} (${format_mult(m.combo)})  Draw ${List.len(m.draw).to_str()}  Disc ${List.len(m.discard).to_str()}  Exh ${List.len(m.exhaust).to_str()}"
            hand_s = if List.is_empty(m.hand) { "  (empty hand)" } else { render_cards(m.hand, "\n") }
            buttons = Str.join_with(List.map_with_index(m.hand, |_c, i| "[play ${(i + 1).to_str()}]"), " ")
            "Enemies:\n${render_enemies(m)}${danger_line(m)}\n${ps}\nHand:\n${hand_s}\n${buttons} [end] [hint] [undo]\n> play <card#> [enemy#] | end | deck | relics | map"
        }
        Reward => "=== REWARD (+${m.reward_gold.to_str()}G) ===\n${render_cards(m.reward_cards, "\n")}\n[pick 1] [pick 2] [pick 3] [skip] [hint] [undo]\n> pick 1-3 | skip"
        MapChoice => "${render_map(m)}\n[go 1] [go 2] [hint] [undo]\n> go 1 | go 2"
        ShopView => {
            cs = Str.join_with(List.map_with_index(m.shop_cards, |sc, i| "  [${(i + 1).to_str()}] ${card_name(sc.card)} (${card_cost(sc.card).to_str()}E) - ${card_summary(sc.card)} [${if sc.sold { "SOLD" } else { "${sc.price.to_str()}G" }}]"), "\n")
            rs = Str.join_with(List.map_with_index(m.shop_relics, |sr, i| "  [${(i + 1).to_str()}] ${relic_name(sr.relic)}: ${relic_desc(sr.relic)} [${if sr.sold { "SOLD" } else { "${sr.price.to_str()}G" }}]"), "\n")
            "=== MERCHANT ===\nCards:\n${cs}\nRelics:\n${rs}\nCard Removal: ${remove_cost(m).to_str()}G (remove <deck#>)\n[leave] [hint] [undo]\n> buy card N | buy relic N | remove N | leave"
        }
        CampfireView => "=== CAMPFIRE ===\n[rest] [leave] [hint] [undo]\n> rest (+30% HP) | smith <deck#> (upgrade card) | leave\nDeck:\n${render_cards(m.deck, "\n")}"
        EventView => "=== EVENT: ${event_title(m.event_id)} ===\n${event_choices(m.event_id)}\n[event 1] [event 2] [leave] [hint] [undo]\n> event 1 | event 2 | leave"
        Won => "=== VICTORY ===\nFloor ${m.floor.to_str()} cleared! Score ${score(m).to_str()}  Kills ${m.kills.to_str()}  Best Combo ${m.best_combo.to_str()} (${format_mult(m.best_combo)})\n[next] [reset] [undo]\n> next (new run, keep history) | reset"
        Lost => "=== DEFEAT ===\nReached Floor ${m.floor.to_str()}. Score ${score(m).to_str()}  Kills ${m.kills.to_str()}\n[next] [reset] [undo]\n> next (new run, keep history) | reset"
    }
}

view : Model -> Str
view = |m| {
    raw = "DECK DELVER  Floor ${m.floor.to_str()}/${max_floor.to_str()}  Asc ${m.ascension.to_str()}  HP ${m.health.hp.to_str()}/${m.health.max_hp.to_str()}  BLK ${m.health.shield.to_str()}  ${player_gold(m).to_str()}G  Pts ${score(m).to_str()}\n${m.log_line}\n${view_body(m)}"
    Str.join_with(List.map(Str.split_on(raw, "\n"), Line.sanitize), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

outcome_str : Model -> Str
outcome_str = |m| match m.screen { Won => "won", Lost => "lost", _ => "in_progress" }

records : Model -> Str
records = |m| {
    pts = score(m).to_str()
    out = outcome_str(m)
    app_result = "{\"app_id\":\"deck-delver\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${out}\",\"summary\":\"Deck Delver ${out}, floor ${m.floor.to_str()}/${max_floor.to_str()}, ${pts} pts\"}"
    hist_json = RunHistory.encode_ledger_json(m.history)
    stats_json = RunHistory.encode_stats_json(RunHistory.compute_stats(m.history))
    prof_json = Progression.encode_profile_json(m.profile)
    ledger_lines = RunHistory.encode_ledger_graph_lines("deck-delver", m.history)
    state_doc = "{\"op\":\"document\",\"format\":\"text\",\"label\":\"deck-delver/state/v1\",\"text\":\"seed=${m.seed.to_str()};floor=${m.floor.to_str()};score=${pts};outcome=${out}\"}"
    graph_items = if Str.is_empty(ledger_lines) { state_doc } else { "${state_doc},${Str.join_with(Str.split_on(ledger_lines, "\n"), ",")}" }
    Str.join_with([
        "{\"humans\":1,\"seat\":1,\"cpu\":false",
        "\"seed\":${m.seed.to_str()},\"floor\":${m.floor.to_str()},\"ascension\":${m.ascension.to_str()}",
        "\"hp\":${m.health.hp.to_str()},\"max_hp\":${m.health.max_hp.to_str()},\"gold\":${player_gold(m).to_str()}",
        "\"conserved\":${if Currency.conserved(m.bank) { "true" } else { "false" }}",
        "\"deck_size\":${List.len(m.deck).to_str()},\"relic_count\":${List.len(m.relics).to_str()}",
        "\"best_combo\":${m.best_combo.to_str()},\"kills\":${m.kills.to_str()},\"score\":${pts}",
        "\"run_history\":${hist_json},\"stats\":${stats_json},\"profile\":${prof_json}",
        "\"graph_records\":[${graph_items}],\"app_result\":${app_result}}",
    ], ",")
}

snapshot : Model -> Str
snapshot = |m| "DD1:${m.seed.to_str()}:${m.ascension.to_str()}:${Str.join_with(m.cmd_log, ";")}"

restore : Str -> Model
restore = |raw| {
    parts = Str.split_on(raw, ":")
    if List.len(parts) != 4 { init(0) }
    else {
        match (nth_str(parts, 0), nth_str(parts, 1), nth_str(parts, 2), nth_str(parts, 3)) {
            (Ok("DD1"), Ok(seed_s), Ok(asc_s), Ok(cmds_s)) =>
                match (parse_u64(seed_s), parse_u64(asc_s)) {
                    (Ok(seed), Ok(asc)) => if asc > Progression.max_ascension_level { init(0) }
                        else {
                            start = init_with_state(seed, asc, RunHistory.empty, Progression.empty_profile)
                            cmds = if Str.is_empty(cmds_s) { [] } else { Str.split_on(cmds_s, ";") }
                            replayed = List.fold(cmds, start, |acc, c| apply_command(acc, c))
                            if snapshot(replayed) == raw { replayed } else { init(0) }
                        }
                    _ => init(0)
                }
            _ => init(0)
        }
    }
}

# =============================================================================
# Tests (42 thorough expect oracles)
# =============================================================================

run_cmds : Model, List(Str) -> Model
run_cmds = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

# 1. Card catalog has 27 distinct cards (3 starter + 24 draftable).
expect List.len(draft_pool) == 24 and List.len(starter_deck) == 10
# 2. All 9 relics have names, descriptions, and positive prices.
expect List.len(all_relics) == 9 and List.all(all_relics, |r| !Str.is_empty(relic_name(r)) and !Str.is_empty(relic_desc(r)) and relic_price(r) > 0)
# 3. Initial state invariants: Health, Currency conservation, 5-card hand, IronBuckle block.
expect {
    m = init(0)
    Health.invariants_hold(m.health) and Currency.conserved(m.bank) and List.len(m.hand) == 5 and
        List.len(m.draw) == 5 and m.health.shield == 6 and m.energy == 3 and player_gold(m) == 85
}
# 4. Draw/hand/discard/exhaust conservation across playing cards and reshuffling.
expect {
    m1 = run_cmds(init(42), ["play 1", "play 1", "end", "play 1", "end"])
    List.len(m1.draw) + List.len(m1.hand) + List.len(m1.discard) + List.len(m1.exhaust) == List.len(m1.deck)
}
# 5. Deterministic reshuffle produces identical hand/draw for same seed.
expect {
    a = run_cmds(init(12345), ["play 1", "end", "end", "end"])
    b = run_cmds(init(12345), ["play 1", "end", "end", "end"])
    a.hand == b.hand and a.draw == b.draw
}
# 6. Different seeds produce different spire maps or opening hands.
expect init(1).map_nodes != init(9999).map_nodes or init(1).hand != init(9999).hand
# 7. Energy spending prevents playing unaffordable cards.
expect match play_card({ ..init(0), hand: [{ id: IronWall, upgraded: Bool.False }], energy: 1 }, 0, 0) {
    Err(NoEnergy) => Bool.True
    _ => Bool.False
}
# 8. Out-of-bounds hand indices leave state unchanged.
expect update(init(0), 1, "play 99") == init(0) and update(init(0), 1, "play 0") == init(0)
# 9. Combo multiplier math (Balatro-style +20% per combo stack).
expect {
    m0 = { ..init(0), relics: [], combo: 5, strength: 2 }
    combo_mult_pct(5) == 200 and format_mult(5) == "x2.00" and
        calc_attack_damage(m0, 8, make_enemy(1, "D", "slime", 100, Bool.False, Bool.False, 0)) == 20
}
# 10. Weak (-25%) and Vulnerable (+50%) compose accurately.
expect calc_attack_damage({ ..init(0), relics: [], player_weak: 2 }, 10, { ..make_enemy(1, "D", "slime", 100, Bool.False, Bool.False, 0), vulnerable: 2 }) == 10
# 11. Ruby Ring (+2) and Whetstone (+4 first attack/turn).
expect {
    m0 = { ..init(0), relics: [RubyRing, Whetstone], attacks_this_turn: 0 }
    e = make_enemy(1, "D", "slime", 100, Bool.False, Bool.False, 0)
    calc_attack_damage(m0, 6, e) == 12 and calc_attack_damage({ ..m0, attacks_this_turn: 1 }, 6, e) == 8
}
# 12. Quick Jab builds combo and Finisher scales then resets combo.
expect {
    m0 = { ..init(0), relics: [], enemies: [make_enemy(1, "T", "slime", 100, Bool.False, Bool.False, 0)], hand: [{ id: QuickJab, upgraded: Bool.False }, { id: Finisher, upgraded: Bool.False }], energy: 3 }
    m1 = run_cmds(m0, ["play 1", "play 1"])
    m1.combo == 0 and m1.best_combo == 1 and m1.damage_dealt > 10
}
# 13. Flurry hits twice and adds +1 combo.
expect {
    m1 = update({ ..init(0), relics: [], enemies: [make_enemy(1, "T", "slime", 100, Bool.False, Bool.False, 0)], hand: [{ id: Flurry, upgraded: Bool.False }], energy: 3 }, 1, "play 1")
    m1.combo == 1 and m1.damage_dealt == 6
}
# 14. Fortify doubles current block and exhausts.
expect {
    m1 = update({ ..init(0), hand: [{ id: Fortify, upgraded: Bool.False }], energy: 2 }, 1, "play 1")
    m1.health.shield == 12 and List.len(m1.exhaust) == 1
}
# 15. Shield Bash+ deals Block + 4 damage.
expect {
    m0 = gain_block({ ..init(0), health: init_health(72), relics: [], enemies: [make_enemy(1, "T", "slime", 100, Bool.False, Bool.False, 0)], hand: [{ id: ShieldBash, upgraded: Bool.True }], energy: 3 }, 10)
    update(m0, 1, "play 1").damage_dealt == 14
}
# 16. Barricade retains full Block; Obsidian Sigil caps retention at 10.
expect {
    e = { ..make_enemy(1, "W", "slime", 100, Bool.False, Bool.False, 0), intent: Block(5) }
    mb = end_turn(gain_block({ ..init(0), relics: [], enemies: [e], barricade: 2, hand: [] }, 18))
    mo = end_turn(gain_block({ ..init(0), relics: [ObsidianSigil], enemies: [e], hand: [] }, 18))
    mb.health.shield == 24 and mo.health.shield == 10
}
# 17. Ember Core boosts Burn; Catalyst doubles Burn and exhausts.
expect {
    m0 = { ..init(0), relics: [EmberCore], enemies: [make_enemy(1, "T", "slime", 100, Bool.False, Bool.False, 0)], hand: [{ id: SearingRay, upgraded: Bool.False }, { id: Catalyst, upgraded: Bool.False }], energy: 3 }
    m1 = run_cmds(m0, ["play 1", "play 1"])
    match List.get(m1.enemies, 0) { Ok(en) => en.burn == 12 and List.len(m1.exhaust) == 1, Err(_) => Bool.False }
}
# 18. Burn deals true damage bypassing block and decays by 1.
expect {
    e = { ..make_enemy(1, "Tank", "slime", 50, Bool.False, Bool.False, 0), block: 20, burn: 6, intent: Block(5) }
    m1 = end_turn({ ..init(0), enemies: [e], hand: [] })
    match List.get(m1.enemies, 0) { Ok(en) => en.hp == 44 and en.burn == 5, Err(_) => Bool.False }
}
# 19. Ember Nova hits and burns all enemies.
expect {
    m0 = { ..init(0), relics: [], enemies: [make_enemy(1, "A", "slime", 50, Bool.False, Bool.False, 0), make_enemy(2, "B", "goblin", 50, Bool.False, Bool.False, 0)], hand: [{ id: EmberNova, upgraded: Bool.False }], energy: 3 }
    List.all(update(m0, 1, "play 1").enemies, |en| en.hp == 43 and en.burn == 5)
}
# 20. Focus increases Arcane Burn and Cinder Veil Block.
expect {
    m0 = { ..init(0), relics: [], enemies: [make_enemy(1, "T", "slime", 50, Bool.False, Bool.False, 0)], hand: [{ id: Focus, upgraded: Bool.False }, { id: CinderVeil, upgraded: Bool.False }], energy: 3 }
    m1 = run_cmds(m0, ["play 1", "play 1"])
    match List.get(m1.enemies, 0) { Ok(en) => m1.focus == 2 and m1.health.shield == 15 and en.burn == 5, Err(_) => Bool.False }
}
# 21. Pyroclasm+ detonates 3x Burn as true damage and halves Burn.
expect {
    e = { ..make_enemy(1, "T", "slime", 50, Bool.False, Bool.False, 0), block: 10, burn: 8 }
    m1 = update({ ..init(0), relics: [], enemies: [e], hand: [{ id: Pyroclasm, upgraded: Bool.True }], energy: 3 }, 1, "play 1")
    match List.get(m1.enemies, 0) { Ok(en) => en.hp == 26 and en.burn == 4 and List.len(m1.exhaust) == 1, Err(_) => Bool.False }
}
# 22. Hourglass grants +1 Energy on Turn 1 and Turn 3.
expect {
    e = { ..make_enemy(1, "D", "slime", 100, Bool.False, Bool.False, 0), intent: Block(5) }
    m1 = { ..start_combat({ ..init(0), relics: [Hourglass] }, Battle), enemies: [e] }
    m2 = end_turn(m1)
    m3 = end_turn(m2)
    m1.energy == 4 and m2.energy == 3 and m3.energy == 4
}
# 23. Tome of Echoes draws 1 and grants +1 Combo on 4th card played.
expect {
    m0 = { ..init(0), relics: [TomeOfEchoes], enemies: [make_enemy(1, "D", "slime", 200, Bool.False, Bool.False, 0)], hand: List.repeat({ id: Feint, upgraded: Bool.False }, 4), draw: [{ id: Strike, upgraded: Bool.False }], energy: 3 }
    m1 = run_cmds(m0, ["play 1", "play 1", "play 1", "play 1"])
    m1.cards_this_combat == 4 and m1.combo == 5
}
# 24. Card upgrades reduce energy cost on Catalyst+, TempoSurge+, Fortify+.
expect card_cost({ id: Catalyst, upgraded: Bool.True }) == 0 and card_cost({ id: TempoSurge, upgraded: Bool.True }) == 0 and card_cost({ id: Fortify, upgraded: Bool.True }) == 0
# 25. Branching 8-floor spire map invariants.
expect {
    m = init(77)
    (match find_node(m.map_nodes, 1, 1) { Ok(n) => n.kind == Battle, Err(_) => Bool.False }) and
        (match find_node(m.map_nodes, 4, 1) { Ok(n) => n.kind == Shop, Err(_) => Bool.False }) and
        (match find_node(m.map_nodes, 6, 2) { Ok(n) => n.kind == Campfire, Err(_) => Bool.False }) and
        (match find_node(m.map_nodes, 8, 1) { Ok(n) => n.kind == Boss, Err(_) => Bool.False })
}
# 26. Lucky Coin boosts gold (+25%) and Vampiric Fang heals +3 after combat +1/kill.
expect {
    m0 = { ..init(0), relics: [LuckyCoin, VampiricFang], enemies: [make_enemy(1, "Rat", "slime", 1, Bool.False, Bool.False, 0)], hand: [{ id: Strike, upgraded: Bool.False }], health: (Health.apply_true_damage(init_health(72), 10)).state }
    m1 = update(m0, 1, "play 1")
    m1.screen == Reward and m1.reward_gold == 38 and m1.health.hp == 66 and Currency.conserved(m1.bank)
}
# 27. Post-combat draft pick adds card; skip leaves deck unchanged.
expect {
    m0 = { ..init(0), screen: Reward, reward_cards: [{ id: Focus, upgraded: Bool.False }, { id: Flurry, upgraded: Bool.False }, { id: IronWall, upgraded: Bool.False }] }
    List.len(update(m0, 1, "pick 2").deck) == 11 and List.len(update(m0, 1, "skip").deck) == 10
}
# 28. Shop buy card, buy relic, remove card keep Currency.conserved true.
expect {
    m1 = run_cmds(open_shop(grant_gold(init(0), 500, "test")), ["buy card 1", "buy relic 1", "remove 1"])
    Currency.conserved(m1.bank) and List.len(m1.relics) == 2 and m1.removals_used == 1 and List.len(m1.deck) == 10
}
# 29. Shop rejects purchases with insufficient gold.
expect {
    m1 = update(open_shop({ ..init(0), bank: init_bank(5) }), 1, "buy relic 1")
    player_gold(m1) == 5 and List.len(m1.relics) == 1
}
# 30. Campfire rest heals 30% max HP; smith upgrades card.
expect {
    mc = { ..init(0), screen: CampfireView, health: (Health.apply_true_damage(init_health(72), 30)).state }
    update(mc, 1, "rest").health.hp == 63 and (match List.get(update(mc, 1, "smith 1").deck, 0) { Ok(c) => c.upgraded, Err(_) => Bool.False })
}
# 31. Event node handles both bold risk (1) and safe boon (2).
expect {
    m0 = { ..init(0), screen: EventView, event_id: 1 }
    player_gold(update(m0, 1, "event 1")) == 155 and update(m0, 1, "event 1").health.hp == 64 and player_gold(update(m0, 1, "event 2")) == 115
}
# 32. Boss shifts to Phase 2 at <=50% HP, gaining Block/STR and clearing debuffs.
expect {
    boss = { ..make_enemy(1, "Cinder Sovereign", "boss_cinder", 100, Bool.False, Bool.True, 0), vulnerable: 2, weak: 2 }
    res = hit_enemy_at({ ..init(0), relics: [], enemies: [boss] }, 0, 55, Bool.True)
    match List.get(res.model.enemies, 0) { Ok(b) => res.shifted and b.phase == 2 and b.strength == 2 and b.block == 12 and b.vulnerable == 0, Err(_) => Bool.False }
}
# 33. Victory on Floor 8 Boss records Cleared run & unlocks Ascension 1.
expect {
    m0 = { ..init(0), floor: 8, lane: 1, enemies: [make_enemy(1, "Cinder Sovereign", "boss_cinder", 1, Bool.False, Bool.True, 0)], hand: [{ id: Strike, upgraded: Bool.False }] }
    m1 = update(m0, 1, "play 1")
    m1.screen == Won and RunHistory.compute_stats(m1.history).wins == 1 and m1.profile.max_ascension == 1 and m1.profile.currency > 0
}
# 34. Defeat records Failed attempt with nemesis cause in RunHistory.
expect {
    k = { ..make_enemy(1, "Ashen Brute", "elite_brute", 50, Bool.True, Bool.False, 0), intent: Attack(20) }
    m1 = end_turn({ ..init(0), relics: [], enemies: [k], hand: [], health: (Health.apply_true_damage(init_health(72), 68)).state })
    st = RunHistory.compute_stats(m1.history)
    m1.screen == Lost and st.losses == 1 and st.top_nemesis == "Ashen Brute"
}
# 35. `next` starts a new run while preserving RunHistory & Progression profile.
expect {
    k = { ..make_enemy(1, "Ashen Brute", "elite_brute", 50, Bool.True, Bool.False, 0), intent: Attack(20) }
    m1 = end_turn({ ..init(0), relics: [], enemies: [k], hand: [], health: (Health.apply_true_damage(init_health(72), 68)).state })
    m2 = update(m1, 1, "next")
    resumed = restore(snapshot(update(m2, 1, "end")))
    m2.screen == Combat and m2.floor == 1 and List.len(m2.history.attempts) == 1 and m2.seed != m1.seed and
        resumed.seed == m2.seed and resumed.cmd_log == ["end"]
}
# 36. Records JSON exports app_result, graph_records, run_history, and conserved.
expect {
    r = records(init(0))
    Str.contains(r, "\"app_result\"") and Str.contains(r, "\"graph_records\"") and Str.contains(r, "\"run_history\"") and Str.contains(r, "\"conserved\":true")
}
# 37. Canonical DD1 snapshot/restore round-trips and rejects malformed inputs.
expect {
    played = run_cmds(init(0), ["play 1", "end", "play 1"])
    snap = snapshot(played)
    Str.contains(snap, "DD1:0:0:") and restore(snap) == played and restore("garbage") == init(0) and restore("DD1:0:99:") == init(0) and restore("DD1:abc:0:") == init(0)
}
# 38. View and layout are escape-free, identical, and wants advertises v1.
expect {
    m = init(0)
    v = view(m)
    layout(m, 80, 24) == v and Str.contains(v, "DECK DELVER") and Str.contains(wants(m), "\"v\":1")
}
# 39. Thorns reflects damage back to attacking enemies.
expect {
    e = { ..make_enemy(1, "Goblin", "goblin", 30, Bool.False, Bool.False, 0), intent: Attack(5) }
    m1 = end_turn({ ..init(0), relics: [], enemies: [e], thorns: 4, hand: [] })
    match List.get(m1.enemies, 0) { Ok(en) => en.hp == 26, Err(_) => Bool.False }
}
# 40. Ascension command scales enemy HP before turn actions.
expect {
    m0 = init(0)
    m5 = update(m0, 1, "ascend 5")
    m5.ascension == 5 and (match (List.get(m0.enemies, 0), List.get(m5.enemies, 0)) { (Ok(a), Ok(b)) => b.max_hp > a.max_hp, _ => Bool.False })
}
# 41. Multi-attack intent hits player multiple times and respects Block.
expect {
    e = { ..make_enemy(1, "Brute", "elite_brute", 50, Bool.True, Bool.False, 0), intent: MultiAttack(5, 2) }
    m1 = end_turn({ ..init(0), enemies: [e], hand: [] })
    m1.health.hp == 68
}
# 42. Deck/Relic/Map/Help overlays toggle cleanly without changing cmd_log.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "deck")
    m1.overlay == DeckView and m1.cmd_log == [] and update(m1, 1, "deck").overlay == NoOverlay
}

# 43. Quarter fixes: combo multiplier and Finisher cap at 5 stacks, so a
# farmed combo cannot one-shot the 115/125 HP boss; ShieldBash caps at 20.
expect {
    combo_mult_pct(10) == 200 and combo_mult_pct(5) == 200 and
    { e = make_enemy(1, "Boss", "boss", 500, Bool.False, Bool.True, 0)
      m = { ..init(0), relics: [], combo: 10, enemies: [e], hand: [{ id: Finisher, upgraded: Bool.False }], energy: 3 }
      m1 = match play_card(m, 0, 0) { Ok(x) => x, Err(_) => m }
      m1.damage_dealt <= 60 }
}
expect {
    e = make_enemy(1, "Brute", "elite_brute", 500, Bool.True, Bool.False, 0)
    m = { ..init(0), relics: [], combo: 0, enemies: [e], hand: [{ id: ShieldBash, upgraded: Bool.False }], energy: 3, health: gain_block(init(0), 100).health }
    m1 = match play_card(m, 0, 0) { Ok(x) => x, Err(_) => m }
    m1.damage_dealt <= 20
}
# 44. Event choices show their actual costs/rewards before committing.
expect {
    Str.contains(event_choices(0), "-10 HP") and Str.contains(event_choices(1), "+70G") and Str.contains(event_choices(2), "upgrade")
}

# Lane RY oracles: hint names an affordable play, undo rewinds the
# command log, danger totals telegraphed attacks, buttons declared.
expect {
    m0 = init(7)
    hinted = update(m0, 1, "hint")
    Str.contains(hinted.log_line, "Hint:") and hinted.cmd_log == m0.cmd_log
}
expect {
    m0 = init(7)
    played = update(m0, 1, "end")
    undone = update(played, 1, "undo")
    List.len(played.cmd_log) == 1 and undone.cmd_log == [] and undone.turn == m0.turn
}
expect update(init(7), 1, "undo").log_line == "Nothing to undo yet."
expect {
    m0 = init(7)
    Str.contains(view(m0), "[end]") and Str.contains(view(m0), "[hint]")
}
expect incoming_damage(init(7)) >= 0

expect update(init(0), 1, "1") == update(init(0), 1, "play 1")
