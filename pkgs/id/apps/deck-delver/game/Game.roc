import lib.RocNum
import lib.Line
import lib.RocApart
import rpg.Health
import econ.Currency
import rogue.RunHistory
import rogue.Progression
import primitives.Cohort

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
    attacks_this_turn : U64, cards_this_combat : U64, cards_this_turn : U64,
    hints_used : U64, undos_used : U64, assist_debt : U64,
    deck : List(Card), draw : List(Card), hand : List(Card), discard : List(Card), exhaust : List(Card),
    relics : List(RelicId), map_nodes : List(MapNode), enemies : List(Enemy),
    reward_cards : List(Card), reward_gold : U64, reward_relic : RewardRelic,
    shop_cards : List(ShopCard), shop_relics : List(ShopRelic), removals_used : U64, event_id : U64,
    bank : Currency.Bank, history : RunHistory.Ledger, profile : Progression.Profile,
    run_recorded : Bool, kills : U64, damage_dealt : U64, cards_played_total : U64,
    log_line : Str, cmd_log : List(Str),
    difficulty : Str,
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
max_hints : U64
max_hints = 3
max_undos : U64
max_undos = 3
max_cards_per_turn : U64
max_cards_per_turn = 15

# =============================================================================
# Utility Helpers
# =============================================================================

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if b >= a { 0 } else { a - b }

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
        Fortify => "+Block = current, max 15 (Exh)"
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
reset_shield = |h, keep_cap| { ..h, shield: RocNum.min_u64(h.shield, keep_cap) }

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
        attacks_this_turn: 0, cards_this_combat: 0, cards_this_turn: 0,
        draw: shuffled.items, hand: [], discard: [], exhaust: [], enemies: enc.enemies,
        reward_cards: [], reward_gold: 0, reward_relic: NoRelic,
        log_line: "Floor ${m.floor.to_str()}: ${node_kind_label(kind)} begins!",
    }
    draw_cards(base, hand_draw_size)
}

combo_mult_pct : U64 -> U64
# Combo multiplier caps at x2.00 (5 stacks): farming combo past 5 must not
# turn Finisher into a one-shot boss kill.
combo_mult_pct = |combo| 100 + RocNum.min_u64(combo, 5) * 20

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
        lost = RocNum.min_u64(enemy.hp, amount)
        { enemy: { ..enemy, hp: enemy.hp - lost }, hp_lost: lost }
    } else {
        absorbed = RocNum.min_u64(enemy.block, amount)
        lost = RocNum.min_u64(enemy.hp, amount - absorbed)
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
        base = (if u { 9 } else { 6 }) + RocNum.min_u64(m.combo, 5) * (if u { 6 } else { 4 })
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
    Fortify => gain_block(m, RocNum.min_u64(m.health.shield, 15))
    # ShieldBash converts at most 20 block: stall-stacking block is defense,
    # not a nuke.
    ShieldBash => resolve_multi_hit(m, idx, RocNum.min_u64(m.health.shield, 20) + (if u { 4 } else { 0 }), 1)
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

play_card : Model, U64, U64 -> Try(Model, [NotInCombat, BadIndex, NoEnergy, TurnCap])
play_card = |m, hand_idx, target_idx| {
    if m.screen != Combat { Err(NotInCombat) }
    else {
        match List.get(m.hand, hand_idx) {
            Err(_) => Err(BadIndex)
            Ok(card) => {
                cost = card_cost(card)
                if m.cards_this_turn >= max_cards_per_turn { Err(TurnCap) }
                else if m.energy < cost { Err(NoEnergy) }
                else {
                    removed = list_remove_at(m.hand, hand_idx)
                    spent = {
                        ..m, energy: m.energy - cost, hand: removed.rest,
                        cards_this_combat: m.cards_this_combat + 1, cards_this_turn: m.cards_this_turn + 1,
                        cards_played_total: m.cards_played_total + 1, overlay: NoOverlay,
                    }
                    applied = apply_card_effect(spent, card, target_idx)
                    placed = if card_exhausts(card.id) { { ..applied, exhaust: List.append(applied.exhaust, card) } }
                        else { { ..applied, discard: List.append(applied.discard, card) } }
                    echoed = if has_relic(placed, TomeOfEchoes) and (placed.cards_this_combat % 4 == 0) and !List.is_empty(placed.enemies) {
                        draw_cards(add_combo(placed, 1), 1)
                    } else { placed }
                    cleared = check_combat_clear(echoed)
                    if cleared.screen != Combat { Ok(cleared) }
                    else {
                        dealt = sat_sub(cleared.damage_dealt, m.damage_dealt)
                        new_kills = sat_sub(cleared.kills, m.kills)
                        blk_gain = sat_sub(cleared.health.shield, m.health.shield)
                        boss_shifted = List.any(cleared.enemies, |e| e.is_boss and e.phase >= 2) and !List.any(m.enemies, |e| e.is_boss and e.phase >= 2)
                        Ok({ ..cleared, log_line: "Played ${card_name(card)}: ${dealt.to_str()} dmg${if new_kills > 0 { ", kill!" } else { "" }}${if blk_gain > 0 { ", +${blk_gain.to_str()} block" } else { "" }}${if boss_shifted { " Boss phase 2!" } else { "" }} Energy ${cleared.energy.to_str()} left." })
                    }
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
                        hp_lost_turn = sat_sub(m.health.hp, at.health.hp)
                        draw_cards({
                            ..at, turn: nt, total_turns: at.total_turns + 1, cards_this_turn: 0,
                            health: reset_shield(at.health, keep), barricade: sat_sub(at.barricade, 1),
                            player_vuln: sat_sub(at.player_vuln, 1), player_weak: sat_sub(at.player_weak, 1),
                            energy: at.max_energy + hg, attacks_this_turn: 0,
                            log_line: "Turn ${nt.to_str()}: ${if hp_lost_turn > 0 { "took ${hp_lost_turn.to_str()} HP damage; " } else { "no HP lost; " }}energy ${(at.max_energy + hg).to_str()}.",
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
        lanes = if m.floor + 1 >= max_floor { "go 1 (boss)" } else { "go 1 or go 2" }
        prefix = if Str.is_empty(m.log_line) { "" } else { "${m.log_line} " }
        { ..m, screen: MapChoice, overlay: NoOverlay, log_line: "${prefix}Choose path to Floor ${(m.floor + 1).to_str()}: ${lanes}." }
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
    gross = (if m.screen == Won { 250 } else { 0 }) + m.floor * 40 + m.kills * 25 + player_gold(m) + m.best_combo * 15 + List.len(m.relics) * 30 + m.health.hp * 2
    sat_sub(gross, m.hints_used * 10 + m.undos_used * 15 + m.assist_debt)
}

score_breakdown : Model -> Str
score_breakdown = |m|
    "Score ${score(m).to_str()} = floor ${m.floor.to_str()}x40 + kills ${m.kills.to_str()}x25 + gold ${player_gold(m).to_str()} + best combo ${m.best_combo.to_str()}x15 + relics ${List.len(m.relics).to_str()}x30 + HP ${m.health.hp.to_str()}x2${if m.screen == Won { " + win 250" } else { "" }} - hints ${m.hints_used.to_str()}x10 - undos ${m.undos_used.to_str()}x15 - carried assist debt ${m.assist_debt.to_str()} (ascension multiplier applied)"

score : Model -> U64
score = |m| match Progression.apply_score_multiplier(base_score(m), m.ascension) { Ok(s) => s, Err(_) => base_score(m) }

# S-F grade. B or better requires actually winning; a deep loss caps at C,
# an early loss is an F. In-run grades are projections of the same scale.
grade_letter : Model -> Str
grade_letter = |m| {
    s = score(m)
    if m.screen == Won {
        if s >= 1300 { "S" } else if s >= 1050 { "A" } else if s >= 800 { "B" }
        else if s >= 550 { "C" } else { "D" }
    } else if s >= 550 { "C" } else if s >= 300 { "D" } else { "F" }
}

max_assist_debt : U64
max_assist_debt = 150

# Hint/undo cost owed by finished/abandoned runs. Carried into the next run
# (capped) so reset/rematch/next/quit cannot farm fresh free hints/undos.
carried_debt : Model -> U64
carried_debt = |m| RocNum.min_u64(max_assist_debt, m.assist_debt + m.hints_used * 10 + m.undos_used * 15)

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
        attacks_this_turn: 0, cards_this_combat: 0, cards_this_turn: 0,
        hints_used: 0, undos_used: 0, assist_debt: 0,
        deck: starter_deck, draw: [], hand: [], discard: [], exhaust: [],
        relics: [IronBuckle], map_nodes: map_res.nodes, enemies: [],
        reward_cards: [], reward_gold: 0, reward_relic: NoRelic,
        shop_cards: [], shop_relics: [], removals_used: 0, event_id: 0,
        bank: init_bank(85), history, profile, run_recorded: Bool.False,
        kills: 0, damage_dealt: 0, cards_played_total: 0,
        log_line: "Welcome to Deck Delver!", cmd_log: [],
        difficulty: "normal",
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

# Every rejection is a loud ERROR and changes nothing but the log line.
notice : Model, Str -> Model
notice = |m, msg| { ..m, log_line: "ERROR: ${msg}" }

lower_byte_dd : U8 -> U8
lower_byte_dd = |b| if b >= 65 and b <= 90 { b + 32 } else if b == 9 { 32 } else { b }

# Commands are case-insensitive, tolerate extra spaces/tabs, and accept the
# old bracketed button spelling ("[play 1]") by dropping brackets. The
# normalized form is what gets logged, so snapshots stay canonical.
normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    bytes = List.keep_if(List.map(Str.to_utf8(raw), lower_byte_dd), |b| b != 91 and b != 93)
    lowered = match Str.from_utf8(bytes) { Ok(t) => t, Err(_) => Str.trim(raw) }
    Str.join_with(List.keep_if(Str.split_on(lowered, " "), |w| !Str.is_empty(w)), " ")
}

valid_commands : Model -> Str
valid_commands = |m| match m.screen {
    Combat => "play N [enemy], end, hint, undo, quit, deck, relics, map, help"
    Reward => "pick N, skip, hint, undo, quit, deck, map, help"
    MapChoice => if m.floor + 1 >= max_floor { "go 1, hint, undo, quit, map, help" } else { "go 1, go 2, hint, undo, quit, map, help" }
    ShopView => "buy card N, buy relic N, remove N, leave, hint, undo, quit, deck, help"
    CampfireView => "rest, smith N, leave, hint, undo, quit, deck, help"
    EventView => "event 1, event 2, leave, hint, undo, quit, help"
    Won | Lost => "next, rematch, reset, deck, map, help"
}

unknown_notice : Model, Str -> Model
unknown_notice = |m, cmd| notice(m, "Unknown command '${cmd}' here. Try: ${valid_commands(m)}.")

usage_notice : Model, Str -> Model
usage_notice = |m, usage| notice(m, "Usage: ${usage}. Try: ${valid_commands(m)}.")

cmd_combat : Model, Str, Str, Try(Str, [NotFound]), Try(Str, [NotFound]), Try(Str, [NotFound]) -> Model
cmd_combat = |m, _raw, cmd, arg1, arg2, arg3| {
    if cmd == "end" or cmd == "e" or cmd == "pass" or cmd == "done" {
        match arg1 {
            Ok(_) => usage_notice(m, "end")
            Err(_) => push_cmd(apart(m, end_turn), "end")
        }
    } else if cmd == "play" or cmd == "p" or List.contains(["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"], cmd) {
        bare = cmd != "play" and cmd != "p"
        hand_s = if bare { Ok(cmd) } else { arg1 }
        target_s = if bare { arg1 } else { arg2 }
        extra_s = if bare { arg2 } else { arg3 }
        match extra_s {
            Ok(_) => usage_notice(m, "play N [enemy]")
            Err(_) => match hand_s {
                Err(_) => usage_notice(m, "play N [enemy]")
                Ok(s) => match parse_u64(s) {
                    Err(_) => usage_notice(m, "play N [enemy] with N a hand number")
                    Ok(n) => if n == 0 or n > List.len(m.hand) {
                        notice(m, "No card ${n.to_str()} in hand (1-${List.len(m.hand).to_str()}). Nothing played.")
                    } else {
                        target_res : Try(U64, [BadTarget])
                        target_res = match target_s {
                            Err(_) => Ok(0)
                            Ok(ts) => match parse_u64(ts) {
                                Ok(tn) => if tn >= 1 and tn <= List.len(m.enemies) { Ok(tn - 1) } else { Err(BadTarget) }
                                Err(_) => Err(BadTarget)
                            }
                        }
                        match target_res {
                            Err(_) => notice(m, "No such enemy target (1-${List.len(m.enemies).to_str()}). Card not played; try play ${n.to_str()} ${List.len(m.enemies).to_str()}.")
                            Ok(t_idx) => match play_card(m, n - 1, t_idx) {
                                Ok(nm) => push_cmd(nm, match target_s { Ok(_) => "play ${n.to_str()} ${(t_idx + 1).to_str()}", Err(_) => "play ${n.to_str()}" })
                                Err(NoEnergy) => match List.get(m.hand, n - 1) {
                                    Ok(card) => notice(m, "Not enough energy: ${card_name(card)} costs ${card_cost(card).to_str()}E, you have ${m.energy.to_str()}E. Play a cheaper card or end.")
                                    Err(_) => notice(m, "Not enough energy for card ${n.to_str()} (${m.energy.to_str()}E left).")
                                }
                                Err(TurnCap) => notice(m, "Card cap reached (${max_cards_per_turn.to_str()} cards this turn) - end the turn.")
                                Err(_) => notice(m, "Cannot play card ${n.to_str()} right now. Try: ${valid_commands(m)}.")
                            }
                        }
                    }
                }
            }
        }
    } else {
        unknown_notice(m, cmd)
    }
}

cmd_node : Model, Str, Str, Try(Str, [NotFound]), Try(Str, [NotFound]), Try(Str, [NotFound]) -> Model
cmd_node = |m, _raw, cmd, arg1, arg2, arg3| match m.screen {
    Reward => if cmd == "skip" or cmd == "pass" {
            match arg1 {
                Ok(_) => usage_notice(m, "skip")
                Err(_) => push_cmd(advance_to_map({ ..m, reward_cards: [], log_line: "Skipped the draft." }), "skip")
            }
        } else if cmd == "pick" or cmd == "take" or cmd == "choose" or cmd == "draft" or List.contains(["1", "2", "3", "4", "5", "6", "7", "8", "9"], cmd) {
            bare = List.contains(["1", "2", "3", "4", "5", "6", "7", "8", "9"], cmd)
            num_s = if bare { Ok(cmd) } else { arg1 }
            extra_s = if bare { arg1 } else { arg2 }
            match extra_s {
                Ok(_) => usage_notice(m, "pick N")
                Err(_) => match num_s {
                    Err(_) => usage_notice(m, "pick N")
                    Ok(s) => match parse_u64(s) {
                        Err(_) => usage_notice(m, "pick N with N a reward number")
                        Ok(n) => if n == 0 or n > List.len(m.reward_cards) {
                            notice(m, "No reward ${n.to_str()} (1-${List.len(m.reward_cards).to_str()}). Pick one or skip.")
                        } else {
                            match List.get(m.reward_cards, n - 1) {
                                Ok(card) => push_cmd(advance_to_map({ ..m, deck: List.append(m.deck, card), reward_cards: [], log_line: "Drafted ${card_name(card)}." }), "pick ${n.to_str()}")
                                Err(_) => notice(m, "No reward ${n.to_str()}. Pick one or skip.")
                            }
                        }
                    }
                }
            }
        } else { unknown_notice(m, cmd) }
    MapChoice => if cmd == "go" or cmd == "move" or cmd == "path" or cmd == "choose" or List.contains(["1", "2", "3", "4", "5", "6", "7", "8", "9"], cmd) {
            bare = List.contains(["1", "2", "3", "4", "5", "6", "7", "8", "9"], cmd)
            num_s = if bare { Ok(cmd) } else { arg1 }
            extra_s = if bare { arg1 } else { arg2 }
            match extra_s {
                Ok(_) => usage_notice(m, "go 1 or go 2")
                Err(_) => match num_s {
                    Err(_) => usage_notice(m, "go 1 or go 2")
                    Ok(s) => match parse_u64(s) {
                        Err(_) => usage_notice(m, "go 1 or go 2")
                        Ok(l) => if l == 2 and m.floor + 1 >= max_floor {
                            notice(m, "Floor ${max_floor.to_str()} is the boss in lane 1 only. Type go 1.")
                        } else if l == 1 or l == 2 {
                            nm = apart(m, |x| enter_node(x, l))
                            if nm.floor != m.floor { push_cmd(nm, "go ${l.to_str()}") }
                            else { notice(m, "Lane ${l.to_str()} is blocked here. Try: ${valid_commands(m)}.") }
                        } else {
                            notice(m, "No lane ${l.to_str()} to Floor ${(m.floor + 1).to_str()}. Try: ${valid_commands(m)}.")
                        }
                    }
                }
            }
        } else { unknown_notice(m, cmd) }
    ShopView => if cmd == "leave" or cmd == "exit" or cmd == "continue" {
            match arg1 {
                Ok(_) => usage_notice(m, "leave")
                Err(_) => push_cmd(advance_to_map({ ..m, log_line: "Left the merchant." }), "leave")
            }
        } else if cmd == "remove" {
            match arg2 {
                Ok(_) => usage_notice(m, "remove N")
                Err(_) => match arg1 {
                    Err(_) => usage_notice(m, "remove N (deck number, see deck list below)")
                    Ok(s) => match parse_u64(s) {
                        Err(_) => usage_notice(m, "remove N with N a deck number")
                        Ok(n) => apart(m, |x| remove_deck_card(x, n, "remove ${n.to_str()}"))
                    }
                }
            }
        } else if cmd == "buy" {
            match arg3 {
                Ok(_) => usage_notice(m, "buy card N or buy relic N")
                Err(_) => match (arg1, arg2) {
                    (Ok("card"), Ok(ns)) => match parse_u64(ns) {
                        Ok(n) => apart(m, |x| buy_shop_card(x, n, "buy card ${n.to_str()}"))
                        Err(_) => usage_notice(m, "buy card N with N a shop number")
                    }
                    (Ok("relic"), Ok(ns)) => match parse_u64(ns) {
                        Ok(n) => apart(m, |x| buy_shop_relic(x, n, "buy relic ${n.to_str()}"))
                        Err(_) => usage_notice(m, "buy relic N with N a shop number")
                    }
                    (Ok("card"), Err(_)) => usage_notice(m, "buy card N")
                    (Ok("relic"), Err(_)) => usage_notice(m, "buy relic N")
                    (Ok(other), _) => notice(m, "Cannot buy '${other}'. Try buy card N or buy relic N, or leave.")
                    (Err(_), _) => usage_notice(m, "buy card N or buy relic N")
                }
            }
        } else { unknown_notice(m, cmd) }
    CampfireView => if cmd == "leave" or cmd == "exit" or cmd == "continue" {
            match arg1 {
                Ok(_) => usage_notice(m, "leave")
                Err(_) => push_cmd(advance_to_map({ ..m, log_line: "Left the campfire." }), "leave")
            }
        } else if cmd == "rest" or cmd == "heal" {
            match arg1 {
                Ok(_) => usage_notice(m, "rest")
                Err(_) => if m.health.hp >= m.health.max_hp {
                    notice(m, "Already at full HP (${m.health.hp.to_str()}/${m.health.max_hp.to_str()}) - smith N to upgrade, or leave.")
                } else {
                    hb = (m.health.max_hp * 30) / 100
                    ha = match Progression.heat_modifiers(m.ascension) { Ok(mods) => mul_bps(hb, mods.healing_bps), Err(_) => hb }
                    push_cmd(advance_to_map({ ..heal_player(m, ha), log_line: "Rested at campfire (+${ha.to_str()} HP)." }), "rest")
                }
            }
        } else if cmd == "smith" or cmd == "upgrade" {
            match arg2 {
                Ok(_) => usage_notice(m, "smith N")
                Err(_) => match arg1 {
                    Err(_) => usage_notice(m, "smith N (deck number, see deck list below)")
                    Ok(s) => match parse_u64(s) {
                        Err(_) => usage_notice(m, "smith N with N a deck number")
                        Ok(n) => apart(m, |x| smith_deck_card(x, n, "smith ${n.to_str()}"))
                    }
                }
            }
        } else { unknown_notice(m, cmd) }
    EventView => if cmd == "leave" or cmd == "exit" or cmd == "continue" {
            match arg1 {
                Ok(_) => usage_notice(m, "leave")
                Err(_) => push_cmd(advance_to_map({ ..m, log_line: "Left the event." }), "leave")
            }
        } else if cmd == "event" or cmd == "choose" or List.contains(["1", "2", "3", "4", "5", "6", "7", "8", "9"], cmd) {
            bare = List.contains(["1", "2", "3", "4", "5", "6", "7", "8", "9"], cmd)
            num_s = if bare { Ok(cmd) } else { arg1 }
            extra_s = if bare { arg1 } else { arg2 }
            match extra_s {
                Ok(_) => usage_notice(m, "event 1 or event 2")
                Err(_) => match num_s {
                    Err(_) => usage_notice(m, "event 1 or event 2")
                    Ok(s) => match parse_u64(s) {
                        Err(_) => usage_notice(m, "event 1 or event 2")
                        Ok(c) => if c == 1 or c == 2 {
                            push_cmd(apart(m, |x| resolve_event(x, c)), "event ${c.to_str()}")
                        } else {
                            notice(m, "No event choice ${c.to_str()}. Choose event 1 (bold), event 2 (safe), or leave.")
                        }
                    }
                }
            }
        } else { unknown_notice(m, cmd) }
    _ => unknown_notice(m, cmd)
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

danger_text : Model -> Str
danger_text = |m| match m.screen {
    Combat => {
        incoming = incoming_damage(m)
        burn_note = if m.player_burn > 0 { " Your Burn ${m.player_burn.to_str()} also ticks at end of turn." } else { "" }
        if incoming == 0 {
            "DANGER: no attack telegraphed this turn.${burn_note}"
        } else if incoming >= m.health.hp + m.health.shield {
            "DANGER: ${incoming.to_str()} incoming kills you (HP+block ${(m.health.hp + m.health.shield).to_str()}) - gain block or kill an attacker before end.${burn_note}"
        } else if incoming > m.health.shield {
            "DANGER: incoming ${incoming.to_str()} vs block ${m.health.shield.to_str()}: ${(incoming - m.health.shield).to_str()} HP at risk.${burn_note}"
        } else {
            "DANGER: incoming ${incoming.to_str()} fully blocked by ${m.health.shield.to_str()} block.${burn_note}"
        }
    }
    EventView => "DANGER: event 1 costs are listed below and can kill at ${m.health.hp.to_str()} HP; event 2 and leave are safe."
    Won => "DANGER: none - run won and recorded."
    Lost => "DANGER: run over - recorded loss. next, rematch, or reset."
    _ => "DANGER: no enemy acting now (HP ${m.health.hp.to_str()}/${m.health.max_hp.to_str()}); the next combat telegraphs its attacks before they land."
}

danger_line : Model -> Str
danger_line = |m| if m.screen == Combat { "\n${danger_text(m)}" } else { "" }

goal_line : Model -> Str
goal_line = |m|
    "GOAL: climb to Floor ${max_floor.to_str()} and defeat the boss. Floor ${m.floor.to_str()}/${max_floor.to_str()}, ascension ${m.ascension.to_str()}. quit forfeits as a recorded loss."

score_line : Model -> Str
score_line = |m|
    "SCORE: ${score(m).to_str()} pts. Hints ${m.hints_used.to_str()}/${max_hints.to_str()} (-10 each), undos ${m.undos_used.to_str()}/${max_undos.to_str()} (-15 each), carried assist debt ${m.assist_debt.to_str()} pts (survives reset/quit/next/restore, capped ${max_assist_debt.to_str()})."

grade_line : Model -> Str
grade_line = |m|
    "GRADE: ${grade_letter(m)}${if m.screen == Won or m.screen == Lost { " (final)" } else { " (projected; B/A/S require winning, a loss caps at C)" }}."

# First affordable card in hand, as a 1-based index (0 = none).
first_affordable : Model -> U64
first_affordable = |m| {
    found = List.fold_with_index(m.hand, 0, |acc, card, i|
        if acc != 0 { acc } else if card_cost(card) <= m.energy { i + 1 } else { 0 })
    found
}

first_unupgraded : Model -> U64
first_unupgraded = |m|
    List.fold_with_index(m.deck, 0, |acc, card, i|
        if acc != 0 { acc } else if card.upgraded { 0 } else { i + 1 })

next_node_label : Model, U64 -> Str
next_node_label = |m, lane| match find_node(m.map_nodes, m.floor + 1, lane) {
    Ok(n) => node_kind_label(n.kind)
    Err(_) => "?"
}

hint_line : Model -> Str
hint_line = |m| match m.screen {
    Combat => {
        pick = first_affordable(m)
        if m.cards_this_turn >= max_cards_per_turn {
            "card cap reached - end the turn.${danger_line(m)}"
        } else if pick != 0 {
            card_txt = match List.get(m.hand, pick - 1) {
                Ok(card) => " (${card_name(card)}, ${card_cost(card).to_str()}E)"
                Err(_) => ""
            }
            target_txt = if List.len(m.enemies) > 1 { " Add an enemy number to target, e.g. play ${pick.to_str()} 2." } else { "" }
            "play ${pick.to_str()}${card_txt} is affordable (${m.energy.to_str()}E left), or end.${target_txt}${danger_line(m)}"
        } else {
            "nothing affordable with ${m.energy.to_str()}E - end the turn.${danger_line(m)}"
        }
    }
    Reward => {
        first_txt = match List.get(m.reward_cards, 0) {
            Ok(card) => "pick 1 drafts ${card_name(card)}; "
            Err(_) => ""
        }
        "${first_txt}pick 1-${List.len(m.reward_cards).to_str()} to draft, or skip for a leaner deck."
    }
    MapChoice => if m.floor + 1 >= max_floor {
        "go 1 faces the Floor ${max_floor.to_str()} boss. Rest and smith before this if you can."
    } else {
        "go 1 is ${next_node_label(m, 1)}, go 2 is ${next_node_label(m, 2)} on Floor ${(m.floor + 1).to_str()}."
    }
    ShopView => "you have ${player_gold(m).to_str()}G; card removal costs ${remove_cost(m).to_str()}G. Buy card/relic N, remove N (deck listed below), or leave."
    CampfireView => {
        smith_idx = first_unupgraded(m)
        if m.health.hp * 2 <= m.health.max_hp {
            "rest heals about ${((m.health.max_hp * 30) / 100).to_str()} HP (you are at ${m.health.hp.to_str()}/${m.health.max_hp.to_str()}); smith upgrades instead."
        } else if smith_idx != 0 {
            "smith ${smith_idx.to_str()} upgrades a card; rest heals if HP is low; leave moves on."
        } else {
            "deck is fully upgraded - rest if hurt, else leave."
        }
    }
    EventView => "event 1 is the bold gamble, event 2 the safe boon, leave skips both. You have ${m.health.hp.to_str()} HP; check the listed costs first."
    Won => "next climbs at ascension ${RocNum.min_u64(m.ascension + 1, Progression.max_ascension_level).to_str()} (harder, more score); rematch replays this seed."
    Lost => "next starts a new seed at ascension ${m.ascension.to_str()}; rematch replays this exact seed."
}

hint_command : Model -> Model
hint_command = |m| {
    if m.screen == Won or m.screen == Lost {
        notice(m, "Run over - no free hints after a recorded result. Try: ${valid_commands(m)}.")
    } else if m.hints_used >= max_hints {
        notice(m, "No hints left (${max_hints.to_str()} per run). Try: ${valid_commands(m)}.")
    } else {
        push_cmd({ ..m, overlay: NoOverlay, hints_used: m.hints_used + 1, log_line: "Hint ${(m.hints_used + 1).to_str()}/${max_hints.to_str()} (-10 pts): ${hint_line(m)}" }, "hint")
    }
}

# Undo replays the command log minus its last real command from this run's
# seed/ascension, preserving history/profile. Each undo leaves an
# "undo-used" marker in the log so the 3-per-run cap and score cost survive
# snapshot/restore; replaying a marker only counts it.
remove_last_real : List(Str) -> { kept : List(Str), found : Bool }
remove_last_real = |cmds| {
    last = List.fold_with_index(cmds, { idx: 0.U64, found: Bool.False }, |acc, c, i|
        if c == "undo-used" { acc } else { { idx: i, found: Bool.True } })
    if last.found { { kept: (list_remove_at(cmds, last.idx)).rest, found: Bool.True } }
    else { { kept: cmds, found: Bool.False } }
}

undo_command : Model -> Model
undo_command = |m| {
    if m.screen == Won or m.screen == Lost {
        notice(m, "This run is recorded and final - undo cannot rewrite it. Try next, rematch, or reset.")
    } else if m.undos_used >= max_undos {
        notice(m, "No undos left (${max_undos.to_str()} per run). Try: ${valid_commands(m)}.")
    } else {
        res = remove_last_real(m.cmd_log)
        if !res.found {
            notice(m, "Nothing to undo yet.")
        } else {
            start = init_with_state(m.seed, m.ascension, m.history, m.profile)
            replayed = List.fold(res.kept, start, |acc, c| apply_command(acc, c))
            { ..replayed, assist_debt: m.assist_debt, cmd_log: List.append(res.kept, "undo-used"), undos_used: m.undos_used + 1, log_line: "Undid last command (${(m.undos_used + 1).to_str()}/${max_undos.to_str()} undos, -15 pts each)." }
        }
    }
}

run_progressed : Model -> Bool
run_progressed = |m|
    m.floor > 1 or m.total_turns > 0 or m.cards_played_total > 0 or m.kills > 0 or
        (m.screen != Combat and m.screen != Won and m.screen != Lost)

# Restart preserving setup (history/profile always; seed/ascension as given).
# Abandoning a run in progress records it as a loss, so reset/next cannot
# erase a doomed run from history.
restart_run : Model, U64, U64, Str -> Model
restart_run = |m, seed, asc, msg| {
    base = if m.screen == Won or m.screen == Lost or !run_progressed(m) { m }
        else { record_run_outcome(m, Failed, "Abandoned") }
    fresh = init_with_state(seed, asc, base.history, base.profile)
    debt = carried_debt(m)
    { ..fresh, assist_debt: debt, log_line: if debt > 0 { "${msg} Carried assist debt ${debt.to_str()} pts." } else { msg } }
}

next_command : Model -> Model
next_command = |m| {
    ns = (Progression.next_word(m.seed + 1)) % 1000000
    if m.screen == Won {
        asc2 = RocNum.min_u64(m.ascension + 1, Progression.max_ascension_level)
        restart_run(m, ns, asc2, "Victory banked! Next run at ascension ${asc2.to_str()} (harder enemies, higher score multiplier), new seed. History kept.")
    } else if m.screen == Lost {
        restart_run(m, ns, m.ascension, "New climb: new seed at ascension ${m.ascension.to_str()}. History kept; rematch would replay the old seed.")
    } else if run_progressed(m) {
        restart_run(m, ns, m.ascension, "Abandoned run recorded as a loss. New seed at ascension ${m.ascension.to_str()}; history kept.")
    } else {
        notice(m, "next unlocks when this run ends (or after progress, recorded as an abandon). Play a card, end, ascend N, or reset first.")
    }
}

apply_command : Model, Str -> Model
apply_command = |m, raw_input| {
    trimmed = normalize_cmd(raw_input)
    if Str.is_empty(trimmed) {
        notice(m, "Type a command. Try: ${valid_commands(m)}.")
    } else {
        tokens = Str.split_on(trimmed, " ")
        cmd = match nth_str(tokens, 0) { Ok(t) => t, Err(_) => "" }
        arg1 = nth_str(tokens, 1)
        arg2 = nth_str(tokens, 2)
        arg3 = nth_str(tokens, 3)
        no_args = match arg1 { Err(_) => Bool.True, Ok(_) => Bool.False }
        if cmd == "reset" or cmd == "rematch" or cmd == "retry" {
            if !no_args { usage_notice(m, cmd) }
            else if m.screen == Won or m.screen == Lost {
                restart_run(m, m.seed, m.ascension, "Rematch: same seed and ascension ${m.ascension.to_str()}, history kept.")
            } else if run_progressed(m) {
                restart_run(m, m.seed, m.ascension, "Abandoned run recorded as a loss. Restarted same seed and ascension ${m.ascension.to_str()}; history kept.")
            } else {
                restart_run(m, m.seed, m.ascension, "Reset to the start: same seed and ascension ${m.ascension.to_str()}, history kept.")
            }
        } else if cmd == "next" {
            if !no_args { usage_notice(m, "next") } else { next_command(m) }
        } else if cmd == "quit" or cmd == "forfeit" {
            if !no_args { usage_notice(m, "quit") }
            else if m.screen == Won or m.screen == Lost {
                notice(m, "Run already recorded. Try: ${valid_commands(m)}.")
            } else {
                record_run_outcome({ ..m, screen: Lost, overlay: NoOverlay, log_line: "Quit: run forfeited and recorded as a loss on Floor ${m.floor.to_str()}. Hint/undo debt carries into the next run; try next, rematch, or reset." }, Failed, "Quit")
            }
        } else if cmd == "deck" or cmd == "relics" or cmd == "map" or cmd == "help" or cmd == "status" {
            if !no_args { usage_notice(m, cmd) }
            else if cmd == "deck" { { ..m, overlay: if m.overlay == DeckView { NoOverlay } else { DeckView } } }
            else if cmd == "relics" { { ..m, overlay: if m.overlay == RelicView { NoOverlay } else { RelicView } } }
            else if cmd == "map" { { ..m, overlay: if m.overlay == MapView { NoOverlay } else { MapView } } }
            else if cmd == "help" { { ..m, overlay: if m.overlay == HelpView { NoOverlay } else { HelpView } } }
            else { { ..m, overlay: NoOverlay } }
        } else if cmd == "hint" or cmd == "?" {
            if !no_args { usage_notice(m, "hint") } else { hint_command(m) }
        } else if cmd == "undo" or cmd == "u" {
            if !no_args { usage_notice(m, "undo") } else { undo_command(m) }
        } else if cmd == "undo-used" {
            # Internal snapshot marker (see undo_command); typed by hand it
            # only spends an undo, it never rewinds anything.
            if !no_args { usage_notice(m, "undo") }
            else {
                push_cmd({ ..m, undos_used: m.undos_used + 1, log_line: "Undid last command (${(m.undos_used + 1).to_str()}/${max_undos.to_str()} undos, -15 pts each)." }, "undo-used")
            }
        } else if cmd == "records" {
            notice(m, "records is emitted by the host shell, not typed in-game. Try: ${valid_commands(m)}.")
        } else if cmd == "ascend" {
            match arg2 {
                Ok(_) => usage_notice(m, "ascend N")
                Err(_) => if m.hints_used > 0 or m.undos_used > 0 {
                    notice(m, "ascend cannot erase hint/undo debt already spent this run. Reset first (debt carries over), then ascend.")
                } else if m.floor != 1 or run_progressed(m) {
                    notice(m, "ascend only works before the first card/end on Floor 1 (now ascension ${m.ascension.to_str()}). Reset first to change it.")
                } else {
                    match arg1 {
                        Err(_) => usage_notice(m, "ascend N")
                        Ok(s) => match parse_u64(s) {
                            Err(_) => usage_notice(m, "ascend N with N a number")
                            Ok(lvl) => if lvl > Progression.max_ascension_level {
                                notice(m, "Ascension ${lvl.to_str()} is too high (0-${Progression.max_ascension_level.to_str()}). Nothing changed.")
                            } else {
                                push_cmd({ ..init_with_state(m.seed, lvl, m.history, m.profile), log_line: "Ascension ${lvl.to_str()} set: harder enemies, higher score. Play a card or end." }, "ascend ${lvl.to_str()}")
                            }
                        }
                    }
                }
            }
        } else if m.screen == Won or m.screen == Lost {
            notice(m, "Run over. Try: ${valid_commands(m)}.")
        } else if m.screen == Combat {
            apart(m, |x| cmd_combat(x, trimmed, cmd, arg1, arg2, arg3))
        } else {
            apart(m, |x| cmd_node(x, trimmed, cmd, arg1, arg2, arg3))
        }
    }
}

buy_shop_card : Model, U64, Str -> Model
buy_shop_card = |m, one_idx, raw| {
    if one_idx == 0 or one_idx > List.len(m.shop_cards) {
        notice(m, "No shop card ${one_idx.to_str()} (1-${List.len(m.shop_cards).to_str()}). Nothing bought.")
    } else {
        idx = one_idx - 1
        match List.get(m.shop_cards, idx) {
            Err(_) => notice(m, "No shop card ${one_idx.to_str()}. Nothing bought.")
            Ok(item) => if item.sold { notice(m, "${card_name(item.card)} is already sold. Pick another card or leave.") }
                else {
                    match pay_merchant(m, item.price, "buy ${card_name(item.card)}") {
                        Err(_) => notice(m, "Not enough gold (${item.price.to_str()}G needed). Nothing bought.")
                        Ok(paid) => push_cmd({ ..paid, shop_cards: list_replace_at(paid.shop_cards, idx, { ..item, sold: Bool.True }), deck: List.append(paid.deck, item.card), log_line: "Bought ${card_name(item.card)} for ${item.price.to_str()}G." }, raw)
                    }
                }
        }
    }
}

buy_shop_relic : Model, U64, Str -> Model
buy_shop_relic = |m, one_idx, raw| {
    if one_idx == 0 or one_idx > List.len(m.shop_relics) {
        notice(m, "No shop relic ${one_idx.to_str()} (1-${List.len(m.shop_relics).to_str()}). Nothing bought.")
    } else {
        idx = one_idx - 1
        match List.get(m.shop_relics, idx) {
            Err(_) => notice(m, "No shop relic ${one_idx.to_str()}. Nothing bought.")
            Ok(item) => if item.sold { notice(m, "${relic_name(item.relic)} is already sold. Pick another relic or leave.") }
                else if has_relic(m, item.relic) { notice(m, "You already own ${relic_name(item.relic)} - not charged.") }
                else {
                    match pay_merchant(m, item.price, "buy ${relic_name(item.relic)}") {
                        Err(_) => notice(m, "Not enough gold (${item.price.to_str()}G needed). Nothing bought.")
                        Ok(paid) => push_cmd(add_relic({ ..paid, shop_relics: list_replace_at(paid.shop_relics, idx, { ..item, sold: Bool.True }), log_line: "Bought ${relic_name(item.relic)}!" }, item.relic), raw)
                    }
                }
        }
    }
}

remove_deck_card : Model, U64, Str -> Model
remove_deck_card = |m, one_idx, raw| {
    if List.len(m.deck) <= 5 {
        notice(m, "Deck is at the 5-card minimum - cannot remove. Buy something or leave.")
    } else if one_idx == 0 or one_idx > List.len(m.deck) {
        notice(m, "No deck card ${one_idx.to_str()} (1-${List.len(m.deck).to_str()}, see deck list below). Nothing removed.")
    } else {
        cost = remove_cost(m)
        removed = list_remove_at(m.deck, one_idx - 1)
        match removed.item {
            Err(_) => notice(m, "No deck card ${one_idx.to_str()}. Nothing removed.")
            Ok(card) => match burn_gold(m, cost, "remove ${card_name(card)}") {
                Err(_) => notice(m, "Not enough gold (${cost.to_str()}G to remove). Nothing removed.")
                Ok(paid) => push_cmd({ ..paid, deck: removed.rest, removals_used: paid.removals_used + 1, log_line: "Removed ${card_name(card)} for ${cost.to_str()}G." }, raw)
            }
        }
    }
}

smith_deck_card : Model, U64, Str -> Model
smith_deck_card = |m, one_idx, raw| {
    if one_idx == 0 or one_idx > List.len(m.deck) {
        notice(m, "No deck card ${one_idx.to_str()} (1-${List.len(m.deck).to_str()}, see deck list below). Nothing smithed.")
    } else {
        idx = one_idx - 1
        match List.get(m.deck, idx) {
            Err(_) => notice(m, "No deck card ${one_idx.to_str()}. Nothing smithed.")
            Ok(card) => if card.upgraded { notice(m, "${card_name(card)} is already upgraded - smith another card, rest, or leave.") }
                else {
                    up = { ..card, upgraded: Bool.True }
                    push_cmd(advance_to_map({ ..m, deck: list_replace_at(m.deck, idx, up), log_line: "Smithed ${card_name(up)}!" }), raw)
                }
        }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, input| apply_command(m, input)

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
    "  ${(i + 1).to_str()}) ${e.name}${p_tag}  HP ${e.hp.to_str()}/${e.max_hp.to_str()}  Intent: ${intent_label(e.intent)}${if Str.is_empty(st) { "" } else { " | ${st}" }}"
}), "\n")

render_cards : List(Card), Str -> Str
render_cards = |cards, sep| Str.join_with(List.map_with_index(cards, |c, i| {
    "  ${(i + 1).to_str()}) (${card_cost(c).to_str()}E) ${card_name(c)} - ${card_summary(c)}"
}), sep)

# Declared button row for the default-controls deck. Every label is a
# command exactly as typed in the text box / terminal, and only actions
# that can actually be taken right now are declared (affordable cards,
# unsold shop stock, lanes that exist, hints/undos still available).
buttons_line : Model -> Str
buttons_line = |m| {
    hint_btn = if m.hints_used < max_hints and m.screen != Won and m.screen != Lost { ["hint"] } else { [] }
    undo_btn = if m.undos_used < max_undos and m.screen != Won and m.screen != Lost and (remove_last_real(m.cmd_log)).found { ["undo"] } else { [] }
    labels = match m.overlay {
        NoOverlay => match m.screen {
            Combat => {
                plays = List.fold_with_index(m.hand, [], |acc, card, i|
                    if card_cost(card) <= m.energy and m.cards_this_turn < max_cards_per_turn {
                        if List.len(m.enemies) > 1 {
                            List.concat(acc, List.map_with_index(m.enemies, |_e, t| "play ${(i + 1).to_str()} ${(t + 1).to_str()}"))
                        } else {
                            List.append(acc, "play ${(i + 1).to_str()}")
                        }
                    } else { acc })
                List.concat(plays, List.concat(["end"], List.concat(hint_btn, List.concat(undo_btn, ["quit", "help"]))))
            }
            Reward => List.concat(
                List.map_with_index(m.reward_cards, |_c, i| "pick ${(i + 1).to_str()}"),
                List.concat(["skip"], List.concat(hint_btn, List.concat(undo_btn, ["quit", "help"]))),
            )
            MapChoice => {
                lanes = if m.floor + 1 >= max_floor { ["go 1"] } else { ["go 1", "go 2"] }
                List.concat(lanes, List.concat(hint_btn, List.concat(undo_btn, ["quit", "help"])))
            }
            ShopView => {
                card_btns = List.fold_with_index(m.shop_cards, [], |acc, item, i|
                    if item.sold or player_gold(m) < item.price { acc } else { List.append(acc, "buy card ${(i + 1).to_str()}") })
                relic_btns = List.fold_with_index(m.shop_relics, [], |acc, item, i|
                    if item.sold or has_relic(m, item.relic) or player_gold(m) < item.price { acc } else { List.append(acc, "buy relic ${(i + 1).to_str()}") })
                remove_btns = if List.len(m.deck) > 5 and player_gold(m) >= remove_cost(m) {
                    List.map_with_index(m.deck, |_c, i| "remove ${(i + 1).to_str()}")
                } else { [] }
                List.concat(card_btns, List.concat(relic_btns, List.concat(remove_btns, List.concat(["leave"], List.concat(hint_btn, List.concat(undo_btn, ["quit", "help"]))))))
            }
            CampfireView => {
                rest_btn = if m.health.hp < m.health.max_hp { ["rest"] } else { [] }
                smith_btns = List.fold_with_index(m.deck, [], |acc, card, i|
                    if card.upgraded { acc } else { List.append(acc, "smith ${(i + 1).to_str()}") })
                List.concat(rest_btn, List.concat(smith_btns, List.concat(["leave"], List.concat(hint_btn, List.concat(undo_btn, ["quit", "help"])))))
            }
            EventView => List.concat(["event 1", "event 2", "leave"], List.concat(hint_btn, List.concat(undo_btn, ["quit", "help"])))
            Won | Lost => ["next", "rematch", "reset", "help", "deck", "map"]
        }
        _ => if m.screen == Won or m.screen == Lost { ["status", "deck", "relics", "map", "help"] } else { ["status", "deck", "relics", "map", "quit", "help"] }
    }
    "Buttons: [${Str.join_with(labels, ", ")}]"
}

view_body : Model -> Str
view_body = |m| match m.overlay {
    DeckView => "=== DECK (${List.len(m.deck).to_str()} cards; numbers are deck numbers for smith/remove) ===\n${render_cards(m.deck, "\n")}\n${buttons_line(m)}\n> status returns"
    RelicView => "=== RELICS (${List.len(m.relics).to_str()}) ===\n${Str.join_with(List.map(m.relics, |r| "  * ${relic_name(r)}: ${relic_desc(r)}"), "\n")}\n${buttons_line(m)}\n> status returns"
    MapView => "${render_map(m)}\n${buttons_line(m)}\n> status returns"
    HelpView => "GOAL: climb 8 floors, defeat the Floor 8 boss. Commands are case-insensitive; buttons type the same commands.\nCombat: play N [enemy] (bare N also plays), end. Reward: pick N, skip. Map: go 1, go 2 (boss floor is go 1 only).\nShop: buy card N, buy relic N, remove N, leave. Campfire: rest, smith N, leave. Event: event 1, event 2, leave.\nAnywhere: deck, relics, map, help, status, hint (${max_hints.to_str()}/run, -10 pts), undo (${max_undos.to_str()}/run, -15 pts, not after a recorded win/loss), quit (forfeit, recorded loss). Hint/undo debt carries across reset/quit/next/restore (cap ${max_assist_debt.to_str()} pts). Grades: S/A/B need a win, a loss caps at C, early loss is F.\nSetup: ascend N before the first card/end. reset/rematch: same seed+ascension, history kept (abandoning mid-run records a loss). next: after a win, ascension +1; after a loss, new seed.\nMax ${max_cards_per_turn.to_str()} cards per turn. Combo damage caps at x2.00.\n${buttons_line(m)}\n> status returns"
    NoOverlay => match m.screen {
        Combat => {
            ps = "Turn ${m.turn.to_str()}  Energy ${m.energy.to_str()}/${m.max_energy.to_str()}  Combo ${m.combo.to_str()} (${format_mult(m.combo)})  Cards ${m.cards_this_turn.to_str()}/${max_cards_per_turn.to_str()}  Draw ${List.len(m.draw).to_str()}  Disc ${List.len(m.discard).to_str()}  Exh ${List.len(m.exhaust).to_str()}"
            hand_s = if List.is_empty(m.hand) { "  (empty hand - end the turn)" } else { render_cards(m.hand, "\n") }
            "Enemies:\n${render_enemies(m)}\n${ps}\nHand:\n${hand_s}\n${buttons_line(m)}\n> play <card#> [enemy#] | end | hint | undo | deck | relics | map | help"
        }
        Reward => "=== REWARD (+${m.reward_gold.to_str()}G) ===\n${render_cards(m.reward_cards, "\n")}\n${buttons_line(m)}\n> pick 1-${List.len(m.reward_cards).to_str()} | skip"
        MapChoice => "${render_map(m)}\n${buttons_line(m)}\n> ${if m.floor + 1 >= max_floor { "go 1 (boss)" } else { "go 1 | go 2" }}"
        ShopView => {
            cs = Str.join_with(List.map_with_index(m.shop_cards, |sc, i| "  ${(i + 1).to_str()}) ${card_name(sc.card)} (${card_cost(sc.card).to_str()}E) - ${card_summary(sc.card)} [${if sc.sold { "SOLD" } else { "${sc.price.to_str()}G" }}]"), "\n")
            rs = Str.join_with(List.map_with_index(m.shop_relics, |sr, i| "  ${(i + 1).to_str()}) ${relic_name(sr.relic)}: ${relic_desc(sr.relic)} [${if sr.sold { "SOLD" } else { "${sr.price.to_str()}G" }}]"), "\n")
            "=== MERCHANT (you have ${player_gold(m).to_str()}G) ===\nCards:\n${cs}\nRelics:\n${rs}\nCard Removal: ${remove_cost(m).to_str()}G (remove <deck#>)\nYour deck:\n${render_cards(m.deck, "\n")}\n${buttons_line(m)}\n> buy card N | buy relic N | remove N | leave"
        }
        CampfireView => "=== CAMPFIRE (HP ${m.health.hp.to_str()}/${m.health.max_hp.to_str()}) ===\n${buttons_line(m)}\n> rest (+30% HP) | smith <deck#> (upgrade card) | leave\nDeck:\n${render_cards(m.deck, "\n")}"
        EventView => "=== EVENT: ${event_title(m.event_id)} (HP ${m.health.hp.to_str()}/${m.health.max_hp.to_str()}) ===\n${event_choices(m.event_id)}\n${buttons_line(m)}\n> event 1 | event 2 | leave"
        Won => "=== VICTORY ===\nFloor ${m.floor.to_str()} cleared! Kills ${m.kills.to_str()}  Best Combo ${m.best_combo.to_str()} (${format_mult(m.best_combo)})\n${score_breakdown(m)}\n${buttons_line(m)}\n> next (ascension ${RocNum.min_u64(m.ascension + 1, Progression.max_ascension_level).to_str()}, new seed) | rematch (same seed) | reset"
        Lost => "=== DEFEAT ===\nReached Floor ${m.floor.to_str()}/${max_floor.to_str()}. Kills ${m.kills.to_str()}  Best Combo ${m.best_combo.to_str()} (${format_mult(m.best_combo)})\n${score_breakdown(m)}\n${buttons_line(m)}\n> next (new seed, ascension ${m.ascension.to_str()}) | rematch (same seed) | reset"
    }
}

view : Model -> Str
view = |m| {
    raw = "DECK DELVER  Floor ${m.floor.to_str()}/${max_floor.to_str()}  Asc ${m.ascension.to_str()}  HP ${m.health.hp.to_str()}/${m.health.max_hp.to_str()}  BLK ${m.health.shield.to_str()}  ${player_gold(m).to_str()}G  Pts ${score(m).to_str()}\n${goal_line(m)}\n${danger_text(m)}\n${score_line(m)}\n${grade_line(m)}\n${m.log_line}\n${view_body(m)}"
    Str.join_with(List.map(Str.split_on(raw, "\n"), Line.sanitize), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

outcome_str : Model -> Str
outcome_str = |m| match m.screen { Won => "won", Lost => "lost", _ => "in_progress" }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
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

# Additive debt field: with no carried debt the encoding is byte-identical
# to legacy DD1. With debt, a 5th "<debt>.<check>" field is appended; the
# check binds seed/ascension/debt/command-count so casual edits to the debt
# are rejected instead of silently erasing it. (A legacy 4-field snapshot
# still restores, with zero carried debt, exactly as before.)
debt_check : U64, U64, U64, U64 -> U64
debt_check = |seed, asc, debt, cmd_count| (seed * 31 + asc * 17 + debt * 131 + cmd_count * 7 + 977) % 9973

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    base = "DD1:${m.seed.to_str()}:${m.ascension.to_str()}:${Str.join_with(m.cmd_log, ";")}"
    if m.assist_debt == 0 { base }
    else { "${base}:${m.assist_debt.to_str()}.${(debt_check(m.seed, m.ascension, m.assist_debt, List.len(m.cmd_log))).to_str()}" }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    parts = Str.split_on(raw, ":")
    if List.len(parts) != 4 and List.len(parts) != 5 { init(0) }
    else {
        debt_res : Try(U64, [BadDebt])
        debt_res = match nth_str(parts, 4) {
            Err(_) => Ok(0)
            Ok(field) => {
                bits = Str.split_on(field, ".")
                match (nth_str(bits, 0), nth_str(bits, 1)) {
                    (Ok(debt_s), Ok(check_s)) => match (parse_u64(debt_s), parse_u64(check_s), nth_str(parts, 1), nth_str(parts, 2), nth_str(parts, 3)) {
                        (Ok(debt), Ok(check), Ok(seed_s), Ok(asc_s), Ok(cmds_s)) => match (parse_u64(seed_s), parse_u64(asc_s)) {
                            (Ok(seed), Ok(asc)) => {
                                cmd_count = if Str.is_empty(cmds_s) { 0 } else { List.len(Str.split_on(cmds_s, ";")) }
                                if debt > 0 and debt <= max_assist_debt and check == debt_check(seed, asc, debt, cmd_count) { Ok(debt) } else { Err(BadDebt) }
                            }
                            _ => Err(BadDebt)
                        }
                        _ => Err(BadDebt)
                    }
                    _ => Err(BadDebt)
                }
            }
        }
        match (nth_str(parts, 0), nth_str(parts, 1), nth_str(parts, 2), nth_str(parts, 3), debt_res) {
            (Ok("DD1"), Ok(seed_s), Ok(asc_s), Ok(cmds_s), Ok(debt)) =>
                match (parse_u64(seed_s), parse_u64(asc_s)) {
                    (Ok(seed), Ok(asc)) => if asc > Progression.max_ascension_level { init(0) }
                        else {
                            start = init_with_state(seed, asc, RunHistory.empty, Progression.empty_profile)
                            cmds = if Str.is_empty(cmds_s) { [] } else { Str.split_on(cmds_s, ";") }
                            replayed = { ..List.fold(cmds, start, |acc, c| apply_command(acc, c)), assist_debt: debt }
                            if snapshot(replayed) == raw { replayed } else { init(0) }
                        }
                    _ => init(0)
                }
            _ => init(0)
        }
    }
}

# =============================================================================
# Tests (expect oracles)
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
# 8. Out-of-bounds hand indices explain themselves and play nothing.
expect {
    bad99 = update(init(0), 1, "play 99")
    bad0 = update(init(0), 1, "play 0")
    Str.contains(bad99.log_line, "No card 99") and Str.contains(bad0.log_line, "No card 0") and
        bad99.cmd_log == [] and List.len(bad99.hand) == 5 and bad99.energy == init(0).energy
}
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
    layout(m, 80, 24) == v and Str.contains(v, "DECK DELVER") and Str.starts_with(wants(m), "{")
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
    Str.contains(hinted.log_line, "Hint 1/3") and hinted.cmd_log == ["hint"] and hinted.hints_used == 1
}
expect {
    m0 = init(7)
    played = update(m0, 1, "end")
    undone = update(played, 1, "undo")
    List.len(played.cmd_log) == 1 and undone.cmd_log == ["undo-used"] and undone.undos_used == 1 and undone.turn == m0.turn
}
expect Str.contains(update(init(7), 1, "undo").log_line, "ERROR: Nothing to undo yet.")
expect {
    m0 = init(7)
    Str.contains(view(m0), "Buttons: [play ") and Str.contains(view(m0), ", end, hint, quit, help]")
}
expect incoming_damage(init(7)) >= 0

expect update(init(0), 1, "1") == update(init(0), 1, "play 1")

# --- Lane XA tranche FW oracles ---

auto_step : Model -> Model
auto_step = |m| match m.screen {
    Combat => {
        pick = first_affordable(m)
        if pick == 0 { update(m, 1, "end") } else { update(m, 1, "play ${pick.to_str()}") }
    }
    Reward => update(m, 1, "skip")
    MapChoice => update(m, 1, "go 1")
    ShopView => update(m, 1, "leave")
    CampfireView => if m.health.hp < m.health.max_hp { update(m, 1, "rest") } else { update(m, 1, "leave") }
    EventView => update(m, 1, "event 2")
    Won | Lost => m
}

auto_run : Model, U64 -> Model
auto_run = |m, steps|
    if steps == 0 or m.screen == Won or m.screen == Lost { m }
    else { auto_run(auto_step(m), steps - 1) }

# Win played to completion through every screen kind (buffed jab deck).
expect {
    jab_deck = List.repeat({ id: QuickJab, upgraded: Bool.True }, 12)
    start = start_combat({ ..init(3), deck: jab_deck, relics: [IronBuckle, RubyRing, VampiricFang] }, Battle)
    won_run = auto_run(start, 400)
    won_run.screen == Won and won_run.floor == 8 and
        RunHistory.compute_stats(won_run.history).wins == 1 and score(won_run) > 0 and
        Str.contains(view(won_run), "Score ") and Str.contains(view(won_run), "Buttons: [next, rematch, reset")
}

# Lose played to completion: never playing a card is fatal, recorded once.
expect {
    lost_run = run_cmds(init(0), List.repeat("end", 80))
    lost_run.screen == Lost and RunHistory.compute_stats(lost_run.history).losses == 1 and
        Str.contains(view(lost_run), "Buttons: [next, rematch, reset")
}

# Case, brackets, extra spaces and aliases drive the same canonical command.
expect update(init(0), 1, "  [PLAY   1] ") == update(init(0), 1, "play 1") and
    update(init(0), 1, "Pass") == update(init(0), 1, "end") and
    update(init(0), 1, "HINT").hints_used == 1

# Silent invalid input is gone: every rejection explains and logs nothing.
expect {
    m0 = init(0)
    Str.contains(update(m0, 1, "play x").log_line, "Usage: play") and
        Str.contains(update(m0, 1, "play").log_line, "Usage: play") and
        Str.contains(update(m0, 1, "frobnicate").log_line, "Unknown command") and
        Str.contains(update(m0, 1, "").log_line, "Type a command") and
        Str.contains(update(m0, 1, "end foo").log_line, "Usage: end") and
        update(m0, 1, "frobnicate").cmd_log == [] and List.len(update(m0, 1, "play x").hand) == 5
}

# Invalid enemy targets no longer silently retarget enemy 1.
expect {
    foes = [make_enemy(1, "A", "slime", 50, Bool.False, Bool.False, 0), make_enemy(2, "B", "goblin", 50, Bool.False, Bool.False, 0)]
    m0 = { ..init(0), relics: [], enemies: foes, hand: [{ id: Strike, upgraded: Bool.False }], energy: 3 }
    bad_target = update(m0, 1, "play 1 99")
    good_target = update(m0, 1, "play 1 2")
    Str.contains(bad_target.log_line, "No such enemy") and List.len(bad_target.hand) == 1 and bad_target.cmd_log == [] and
        (match (List.get(good_target.enemies, 0), List.get(good_target.enemies, 1)) {
            (Ok(a), Ok(b)) => a.hp == 50 and b.hp < 50
            _ => Bool.False
        })
}

# Hint cap, score cost, and snapshot round-trip through the logged hint.
expect {
    three_hints = run_cmds(init(0), ["hint", "hint", "hint"])
    fourth = update(three_hints, 1, "hint")
    three_hints.hints_used == 3 and Str.contains(fourth.log_line, "No hints left") and
        score(init(0)) - score(three_hints) == 30 and restore(snapshot(three_hints)) == three_hints
}

# Undo cap, score cost, and snapshot round-trip through the undo marker.
expect {
    undone_once = run_cmds(init(7), ["end", "undo"])
    capped = run_cmds(init(7), ["end", "undo", "end", "undo", "end", "undo", "end", "undo"])
    restore(snapshot(undone_once)) == undone_once and capped.undos_used == 3 and
        Str.contains(capped.log_line, "No undos left")
}

# A recorded loss is final: undo blocked, reset/rematch keep seed+history,
# next takes a new seed at the same ascension.
expect {
    killer = { ..make_enemy(1, "Ashen Brute", "elite_brute", 50, Bool.True, Bool.False, 0), intent: Attack(20) }
    dead = end_turn({ ..init(0), relics: [], enemies: [killer], hand: [], health: (Health.apply_true_damage(init_health(72), 68)).state })
    reset_dead = update(dead, 1, "reset")
    next_dead = update(dead, 1, "next")
    dead.screen == Lost and Str.contains(update(dead, 1, "undo").log_line, "recorded and final") and
        reset_dead.seed == dead.seed and reset_dead.ascension == dead.ascension and
        RunHistory.compute_stats(reset_dead.history).losses == 1 and
        update(dead, 1, "rematch").seed == dead.seed and
        next_dead.seed != dead.seed and next_dead.ascension == dead.ascension and
        RunHistory.compute_stats(next_dead.history).losses == 1
}

# Next after a win escalates ascension; next at a fresh start is blocked;
# next mid-run records the abandon instead of erasing it.
expect {
    boss_m0 = { ..init(0), floor: 8, lane: 1, enemies: [make_enemy(1, "Cinder Sovereign", "boss_cinder", 1, Bool.False, Bool.True, 0)], hand: [{ id: Strike, upgraded: Bool.False }] }
    won_m = update(boss_m0, 1, "play 1")
    escalated = update(won_m, 1, "next")
    fresh_next = update(init(0), 1, "next")
    abandoned = update(update(init(0), 1, "play 1"), 1, "next")
    won_m.screen == Won and escalated.ascension == 1 and escalated.seed != won_m.seed and
        RunHistory.compute_stats(escalated.history).wins == 1 and
        fresh_next.seed == init(0).seed and Str.contains(fresh_next.log_line, "next unlocks") and
        RunHistory.compute_stats(abandoned.history).losses == 1 and abandoned.screen == Combat
}

# Reset preserves ascension setup; bad/late ascend explains itself.
expect {
    ascended = update(init(0), 1, "ascend 5")
    reset_asc = update(ascended, 1, "reset")
    reset_asc.ascension == 5 and reset_asc.seed == ascended.seed and
        Str.contains(update(init(0), 1, "ascend 99").log_line, "too high") and
        update(init(0), 1, "ascend 99").ascension == 0 and
        Str.contains(update(update(init(0), 1, "play 1"), 1, "ascend 5").log_line, "only works before")
}

# Button rows only declare actions that exist on that screen.
expect {
    map7 = { ..init(0), screen: MapChoice, floor: 7, log_line: "path" }
    shop_m = open_shop(grant_gold(init(0), 500, "test"))
    camp_m = { ..init(0), screen: CampfireView }
    reward_m = { ..init(0), screen: Reward, reward_cards: [{ id: Focus, upgraded: Bool.False }] }
    event_m = { ..init(0), screen: EventView, event_id: 0 }
    Str.contains(view(map7), "Buttons: [go 1, hint, quit, help]") and
        Str.contains(view(shop_m), "buy card 1") and Str.contains(view(shop_m), "remove 1") and
        Str.contains(view(shop_m), "Your deck:") and
        Str.contains(view(camp_m), "Buttons: [smith 1") and
        Str.contains(view(reward_m), "Buttons: [pick 1, skip") and
        Str.contains(view(event_m), "Buttons: [event 1, event 2, leave")
}

# GOAL line everywhere, DANGER line in combat including lethal telegraphs.
expect {
    lethal = { ..init(0), enemies: [{ ..make_enemy(1, "Brute", "elite_brute", 50, Bool.True, Bool.False, 0), intent: Attack(99) }] }
    Str.contains(view(init(0)), "GOAL: climb to Floor 8") and
        Str.contains(view(init(0)), "DANGER:") and
        Str.contains(view(lethal), "kills you")
}

# Legacy DD1 snapshot format still restores exactly.
expect restore("DD1:0:0:play 1;end") == run_cmds(init(0), ["play 1", "end"])

# Zero-cost draw cycles are bounded by the per-turn card cap.
expect {
    tank = make_enemy(1, "Tank", "slime", 500, Bool.False, Bool.False, 0)
    m0 = { ..init(0), relics: [], enemies: [tank], hand: List.repeat({ id: Feint, upgraded: Bool.False }, 16), draw: [], discard: [], energy: 3 }
    capped_turn = run_cmds(m0, List.repeat("play 1", 16))
    capped_turn.cards_this_turn == 15 and Str.contains(capped_turn.log_line, "Card cap")
}

# Full-HP rest, owned-relic purchase and out-of-range picks all explain.
expect {
    camp_full = update({ ..init(0), screen: CampfireView }, 1, "rest")
    shop_owned = update({ ..open_shop(init(0)), shop_relics: [{ relic: IronBuckle, price: 10, sold: Bool.False }] }, 1, "buy relic 1")
    Str.contains(camp_full.log_line, "full HP") and camp_full.screen == CampfireView and
        Str.contains(shop_owned.log_line, "already own") and player_gold(shop_owned) == 85 and
        Str.contains(update(open_shop(init(0)), 1, "buy card 99").log_line, "No shop card 99") and
        Str.contains(update(open_shop(init(0)), 1, "remove 99").log_line, "No deck card 99") and
        Str.contains(update({ ..init(0), screen: CampfireView }, 1, "smith 99").log_line, "No deck card 99") and
        Str.contains(update({ ..init(0), screen: EventView, event_id: 1 }, 1, "event 3").log_line, "No event choice 3") and
        Str.contains(update({ ..init(0), screen: MapChoice }, 1, "go 3").log_line, "No lane 3") and
        Str.contains(update({ ..init(0), screen: Reward, reward_cards: [{ id: Focus, upgraded: Bool.False }] }, 1, "pick 9").log_line, "No reward 9")
}

# Action feedback survives the map prompt; plays report damage and energy.
expect {
    camp_hurt = { ..init(0), screen: CampfireView, health: (Health.apply_true_damage(init_health(72), 30)).state }
    rested = update(camp_hurt, 1, "rest")
    drafted = update({ ..init(0), screen: Reward, reward_cards: [{ id: Focus, upgraded: Bool.False }] }, 1, "pick 1")
    played_one = update(init(0), 1, "play 1")
    Str.contains(rested.log_line, "Rested") and Str.contains(rested.log_line, "Choose path") and
        Str.contains(drafted.log_line, "Drafted Focus") and Str.contains(drafted.log_line, "Choose path") and
        Str.contains(played_one.log_line, "dmg") and Str.contains(played_one.log_line, "Energy")
}

# Bare numbers work contextually on reward, event and map screens.
expect {
    reward_bare = update({ ..init(0), screen: Reward, reward_cards: [{ id: Focus, upgraded: Bool.False }, { id: Flurry, upgraded: Bool.False }] }, 1, "2")
    event_bare = update({ ..init(0), screen: EventView, event_id: 1 }, 1, "2")
    map_bare = update({ ..init(0), screen: MapChoice }, 1, "1")
    List.len(reward_bare.deck) == 11 and player_gold(event_bare) == 115 and map_bare.floor == 2
}

# --- Lane ZY second pass oracles ---

# GOAL/DANGER/SCORE/GRADE lines on every screen kind, not just combat.
expect {
    screens = [
        init(0),
        { ..init(0), screen: Reward, reward_cards: [{ id: Focus, upgraded: Bool.False }] },
        { ..init(0), screen: MapChoice },
        open_shop(init(0)),
        { ..init(0), screen: CampfireView },
        { ..init(0), screen: EventView, event_id: 0 },
        { ..init(0), screen: Won },
        { ..init(0), screen: Lost },
    ]
    List.all(screens, |m| {
        v = view(m)
        Str.contains(v, "GOAL:") and Str.contains(v, "DANGER:") and
            Str.contains(v, "SCORE:") and Str.contains(v, "GRADE:")
    })
}

# Junk is a loud ERROR and changes no game state (only the log line).
expect {
    m0 = init(0)
    junk = run_cmds(m0, ["frobnicate", "play x", "play 99", "end foo", "buy card 1", ""])
    Str.starts_with(update(m0, 1, "frobnicate").log_line, "ERROR:") and
        Str.starts_with(junk.log_line, "ERROR:") and
        junk.cmd_log == [] and junk.hand == m0.hand and junk.energy == m0.energy and
        junk.health.hp == m0.health.hp and player_gold(junk) == player_gold(m0) and
        junk.hints_used == 0 and junk.undos_used == 0 and junk.screen == Combat
}

# Win played to completion earns a B-or-better grade line; loss to
# completion (never playing a card) is a recorded F.
expect {
    jab_deck = List.repeat({ id: QuickJab, upgraded: Bool.True }, 12)
    won_run = auto_run(start_combat({ ..init(3), deck: jab_deck, relics: [IronBuckle, RubyRing, VampiricFang] }, Battle), 400)
    lost_run = run_cmds(init(0), List.repeat("end", 80))
    won_run.screen == Won and grade_letter(won_run) != "F" and grade_letter(won_run) != "D" and
        Str.contains(view(won_run), "GRADE:") and Str.contains(view(won_run), "(final)") and
        lost_run.screen == Lost and grade_letter(lost_run) == "F" and
        Str.contains(view(lost_run), "GRADE: F (final)")
}

# Hint/undo debt survives reset, rematch, next and quit: fresh hints are
# never free, and the carried debt is capped.
expect {
    hinted = update(init(0), 1, "hint")
    reset_hinted = update(hinted, 1, "reset")
    quit_hinted = update(hinted, 1, "quit")
    next_after_quit = update(quit_hinted, 1, "next")
    capped = update({ ..init(0), assist_debt: 150, hints_used: 3 }, 1, "reset")
    reset_hinted.hints_used == 0 and reset_hinted.assist_debt == 10 and
        score(reset_hinted) == score(init(0)) - 10 and
        quit_hinted.screen == Lost and RunHistory.compute_stats(quit_hinted.history).losses == 1 and
        next_after_quit.assist_debt == 10 and capped.assist_debt == 150
}

# Debt survives snapshot/restore via the additive field; the default
# encoding stays byte-identical to legacy DD1 and tampered debt is rejected.
expect {
    indebted = update(update(init(0), 1, "hint"), 1, "reset")
    snap = snapshot(indebted)
    snapshot(init(0)) == "DD1:0:0:" and Str.contains(snap, ":10.") and
        restore(snap).assist_debt == 10 and snapshot(restore(snap)) == snap and
        restore("DD1:0:0::10.1") == init(0) and
        restore("DD1:0:0:play 1;end") == run_cmds(init(0), ["play 1", "end"])
}

# Ascend cannot erase spent hint debt; quit is a declared button in-run
# and a loud ERROR once the run is recorded.
expect {
    hinted = update(init(0), 1, "hint")
    quit_run = update(init(0), 1, "quit")
    Str.starts_with(update(hinted, 1, "ascend 5").log_line, "ERROR:") and
        update(hinted, 1, "ascend 5").ascension == 0 and
        Str.contains(view(init(0)), "quit, help]") and
        quit_run.screen == Lost and
        Str.starts_with(update(quit_run, 1, "quit").log_line, "ERROR:") and
        Str.starts_with(update(quit_run, 1, "hint").log_line, "ERROR:")
}

# Shop buttons never declare stock the player cannot afford (dead buttons).
expect {
    broke_shop = open_shop({ ..init(0), bank: init_bank(5) })
    rich_shop = open_shop(grant_gold(init(0), 500, "test"))
    !Str.contains(view(broke_shop), "buy card 1") and !Str.contains(view(broke_shop), "buy relic 1") and
        !Str.contains(view(broke_shop), "remove 1,") and Str.contains(view(broke_shop), "leave, hint, quit, help]") and
        Str.contains(view(rich_shop), "buy card 1")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
