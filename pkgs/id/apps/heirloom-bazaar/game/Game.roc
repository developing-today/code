import lib.RocNum
import econ.Currency
import econ.Auction
import econ.Trade
import rpg.Inventory
import rpg.Npc
import social.Identity
import social.Chat
import social.Group
import json.JsonText
import lib.RocText
import midway.CommandLog
import primitives.OptionalCap

## Cross-game shared auction house and heirloom gear provenance graph.
## Integrates id-economy (Currency.Bank conservation, Auction.House with escrow
## holds & fee splits, Trade.Session two-phase atomic trades), id-rpg-core
## (Inventory bounded bag/slots/stats & Npc merchant reputation), and id-social
## (Identity profiles, Chat Trade channel with rate limiting, Group guild).

Rarity : [Common, Rare, Relic, Mythic]

ProvenanceHop : {
    day : U64,
    from_owner : Str,
    to_owner : Str,
    price : U64,
    deed : Str,
    event : Str,
}

Heirloom : {
    id : Str,
    def : Inventory.ItemDef,
    origin_game : Str,
    rarity : Rarity,
    owner : Str,
    base_value : U64,
    hops : List(ProvenanceHop),
    deeds : List(Str),
    in_escrow : Bool,
}

DemandCurve : {
    weapon_bps : U64,
    armor_bps : U64,
    helm_bps : U64,
    ring_bps : U64,
    trinket_bps : U64,
    tool_bps : U64,
}

Appraisal : {
    relic_id : Str,
    base_value : U64,
    stat_bonus : U64,
    hop_count : U64,
    distinct_owners : U64,
    deed_count : U64,
    lineage_bps : U64,
    deed_bps : U64,
    demand_bps : U64,
    total_value : U64,
}

TradeSlot : [
    NoTrade,
    Pending(Trade.Session),
]

Model : {
    seed : U64,
    rng : U64,
    day : U64,
    clock_ms : U64,
    auction : Auction.House,
    player_inv : Inventory.State,
    relics : List(Heirloom),
    next_relic_num : U64,
    next_trade_id : U64,
    trade : TradeSlot,
    trade_memo : Str,
    demand : DemandCurve,
    merchants : List(Npc.State),
    profiles : List(Identity.Profile),
    guild : Group.State,
    chat : Chat.State,
    lots_settled : U64,
    trades_executed : U64,
    inspect : Str,
    inspect_arg : Str,
    notice : Str,
    events : List(Str),
    command_log : List(Str),
    phase : Str,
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants & Accounts
# ---------------------------------------------------------------------------

currency_code : Str
currency_code = "GLD"

total_mint_supply : U64
total_mint_supply = 1000000

starting_player_gold : U64
starting_player_gold = 500

starting_merchant_gold : U64
starting_merchant_gold = 600

listing_fee_bps : U64
listing_fee_bps = 200

sale_fee_bps : U64
sale_fee_bps = 500

auction_duration_days : U64
auction_duration_days = 2

# Quarter-test endgame: reach the net-worth target before the season ends.
net_worth_goal : U64
net_worth_goal = 3000

season_last_day : U64
season_last_day = 30

deed_fee : U64
deed_fee = 25

max_command_log : U64
max_command_log = 2000

max_event_log : U64
max_event_log = 24

max_view_cols : U64
max_view_cols = 78

player_acct : Str
player_acct = "player"

fee_acct : Str
fee_acct = "house"

escrow_acct : Str
escrow_acct = "escrow"

treasury_acct : Str
treasury_acct = "treasury"

merchant_accounts : List(Str)
merchant_accounts = ["merchant_a", "merchant_b", "merchant_c"]

# ---------------------------------------------------------------------------
# Deterministic PRNG (zero-safe xorshift64)
# ---------------------------------------------------------------------------

step_rng : U64 -> U64
step_rng = |s| {
    s0 = if s == 0 { 2685821657736338717.U64 } else { s }
    s1 = U64.bitwise_xor(s0, U64.shl_wrap(s0, 13))
    s2 = U64.bitwise_xor(s1, U64.shr_zf_wrap(s1, 7))
    s3 = U64.bitwise_xor(s2, U64.shl_wrap(s2, 17))
    if s3 == 0 { 1.U64 } else { s3 }
}

roll_demand_bps : U64 -> { bps : U64, rng : U64 }
roll_demand_bps = |rng| {
    next = step_rng(rng)
    # 8500..=13500 bps (85% to 135%)
    bps = 8500 + (next % 5001)
    { bps, rng: next }
}

roll_demand_curve : U64 -> { curve : DemandCurve, rng : U64 }
roll_demand_curve = |rng0| {
    d1 = roll_demand_bps(rng0)
    d2 = roll_demand_bps(d1.rng)
    d3 = roll_demand_bps(d2.rng)
    d4 = roll_demand_bps(d3.rng)
    d5 = roll_demand_bps(d4.rng)
    d6 = roll_demand_bps(d5.rng)
    {
        curve: {
            weapon_bps: d1.bps,
            armor_bps: d2.bps,
            helm_bps: d3.bps,
            ring_bps: d4.bps,
            trinket_bps: d5.bps,
            tool_bps: d6.bps,
        },
        rng: d6.rng,
    }
}

slot_demand_bps : DemandCurve, Inventory.Slot -> U64
slot_demand_bps = |curve, slot| match slot {
    Weapon => curve.weapon_bps
    Armor => curve.armor_bps
    Helm => curve.helm_bps
    Ring => curve.ring_bps
    Trinket => curve.trinket_bps
    Tool => curve.tool_bps
}

# ---------------------------------------------------------------------------
# Initial Bank, Auction House, Social Profiles, Guild & Merchants
# ---------------------------------------------------------------------------

init_bank : Currency.Bank
init_bank = {
    spec = { code: currency_code, decimals: 0.U8, symbol: "g" }
    b0 = Currency.register_currency(Currency.empty, spec) ?? Currency.empty
    b1 = Currency.mint(b0, currency_code, treasury_acct, total_mint_supply, "genesis supply") ?? b0
    b2 = Currency.transfer(b1, currency_code, treasury_acct, player_acct, starting_player_gold, "seed player") ?? b1
    b3 = Currency.transfer(b2, currency_code, treasury_acct, "merchant_a", starting_merchant_gold, "seed veyra") ?? b2
    b4 = Currency.transfer(b3, currency_code, treasury_acct, "merchant_b", starting_merchant_gold, "seed kaelen") ?? b3
    Currency.transfer(b4, currency_code, treasury_acct, "merchant_c", starting_merchant_gold, "seed sable") ?? b4
}

init_house : Auction.House
init_house = {
    fees : Auction.FeeConfig
    fees = {
        listing_fee_bps,
        sale_fee_bps,
        fee_account: fee_acct,
        escrow_account: escrow_acct,
    }
    fallback : Auction.House
    fallback = { bank: init_bank, fees, listings: [], next_id: 1.U64 }
    Auction.new_house(init_bank, fees) ?? fallback
}

make_profile : Str, Str, Str, Identity.Archetype, Str, Str -> List(Identity.Profile)
make_profile = |uid, handle, display_name, arch, title, badge_id| {
    req : Identity.CreateRequest
    req = {
        user_id: uid,
        raw_handle: handle,
        display_name,
        archetype: arch,
        stats: Identity.starter_stats(arch),
        cosmetics: Identity.default_cosmetics,
        initial_title: title,
    }
    match Identity.create_profile(req, Identity.default_stat_rules) {
        Err(_) => []
        Ok(p0) => {
            badge = { id: badge_id, label: "Founder" }
            p1 = Identity.grant_badge(p0, badge) ?? p0
            [p1]
        }
    }
}

init_profiles : List(Identity.Profile)
init_profiles = {
    p = make_profile(player_acct, "@collector", "Collector", Artificer, "Curator", "founder")
    a = make_profile("merchant_a", "@veyra", "Veyra Broker", Rogue, "Relic Broker", "broker")
    b = make_profile("merchant_b", "@kaelen", "Kaelen Forge", Warrior, "Master Smith", "smith")
    c = make_profile("merchant_c", "@sable", "Sable Veil", Mage, "Archivist", "sage")
    List.concat(List.concat(p, a), List.concat(b, c))
}

init_guild : Group.State
init_guild = {
    req : Group.CreateRequest
    req = {
        id: "bazaar",
        kind: Guild,
        name: "Heirloom Bazaar Guild",
        leader_id: player_acct,
        privacy: Public,
        capacity: 200,
    }
    fallback : Group.State
    fallback = {
        id: "bazaar",
        kind: Guild,
        settings: { name: "Heirloom Bazaar Guild", privacy: Public, capacity: 200 },
        members: [{ user_id: player_acct, role: Leader, ready: Ready }],
        invites: [],
        ready_check_active: Bool.False,
        ready_check_round: 0,
    }
    g0 = Group.create(req) ?? fallback
    g1 = Group.join_public(g0, "merchant_a") ?? g0
    g2 = Group.join_public(g1, "merchant_b") ?? g1
    Group.join_public(g2, "merchant_c") ?? g2
}

init_merchants : List(Npc.State)
init_merchants = {
    make_m = |id, name, loc| {
        def : Npc.NpcDef
        def = {
            id,
            name,
            default_location: loc,
            cycle_len: 1,
            schedule: [],
            dialogues: [],
            vendor_stock: [],
            quest_hooks: [],
        }
        Npc.new(def, 10)
    }
    [
        make_m("merchant_a", "Veyra Broker", "west_stall"),
        make_m("merchant_b", "Kaelen Forge", "anvil_row"),
        make_m("merchant_c", "Sable Veil", "archive_alcove"),
    ]
}

init_chat : Chat.State
init_chat = {
    c0 = Chat.empty(30, { window_ms: 5000, max_messages: 8 })
    post_system_chat(c0, 1000, "Bazaar opens! Featured lots live in the hall.")
}

post_system_chat : Chat.State, U64, Str -> Chat.State
post_system_chat = |chat, ts, body| {
    req : Chat.PostRequest
    req = {
        channel: Trade,
        sender: "herald",
        body,
        timestamp_ms: ts,
        reply_to: Err(NoParent),
    }
    match Chat.post(chat, req) {
        Ok(res) => res.state
        Err(_) => chat
    }
}

# ---------------------------------------------------------------------------
# Relic Catalog, Slots, Rarity & Provenance Helpers
# ---------------------------------------------------------------------------

slot_label : Inventory.Slot -> Str
slot_label = |slot| match slot {
    Weapon => "weapon"
    Armor => "armor"
    Helm => "helm"
    Ring => "ring"
    Trinket => "trinket"
    Tool => "tool"
}

parse_slot : Str -> Try(Inventory.Slot, [InvalidSlot])
parse_slot = |raw| match RocText.lowercase(raw) {
    "weapon" | "wpn" | "blade" | "sword" => Ok(Weapon)
    "armor" | "arm" | "mail" | "plate" => Ok(Armor)
    "helm" | "hat" | "crown" => Ok(Helm)
    "ring" | "signet" | "band" => Ok(Ring)
    "trinket" | "charm" | "lantern" => Ok(Trinket)
    "tool" | "kit" | "astrolabe" => Ok(Tool)
    _ => Err(InvalidSlot)
}

rarity_label : Rarity -> Str
rarity_label = |r| match r {
    Common => "common"
    Rare => "rare"
    Relic => "relic"
    Mythic => "mythic"
}

rarity_base_value : Rarity -> U64
rarity_base_value = |r| match r {
    Common => 40
    Rare => 75
    Relic => 120
    Mythic => 190
}

make_item_def : Str, Str, Inventory.Slot, Inventory.Stats, Str, Rarity -> Inventory.ItemDef
make_item_def = |id, name, slot, stats, origin_game, rarity| {
    id,
    name,
    weight: slot_weight(slot),
    max_stack: 1,
    unique: Bool.True,
    slot: Equip(slot),
    stats,
    max_durability: 100,
    tags: ["heirloom", slot_label(slot), rarity_label(rarity), origin_game],
}

slot_weight : Inventory.Slot -> U64
slot_weight = |slot| match slot {
    Weapon => 4
    Armor => 6
    Helm => 3
    Ring => 1
    Trinket => 2
    Tool => 3
}

item_slot_of : Inventory.ItemDef -> Inventory.Slot
item_slot_of = |def| match def.slot {
    Equip(s) => s
    None => Trinket
}

pos_i64 : I64 -> U64
pos_i64 = |v| if v > 0 { I64.to_u64_wrap(v) } else { 0 }

stat_value_bonus : Inventory.Stats -> U64
stat_value_bonus = |st| {
    pos_i64(st.attack) * 8 +
        pos_i64(st.defense) * 8 +
        pos_i64(st.magic) * 10 +
        pos_i64(st.speed) * 6 +
        pos_i64(st.max_hp) * 2
}

make_starter_relics : U64 -> List(Heirloom)
make_starter_relics = |seed| {
    deed_tag = match seed % 3 {
        0 => "slayed-vermithrax"
        1 => "crowned-at-dawn"
        _ => "sealed-the-rift"
    }
    r1_stats = { attack: 11, defense: 1, magic: 2, speed: 3, max_hp: 0 }
    r2_stats = { attack: 0, defense: 2, magic: 7, speed: 4, max_hp: 10 }
    r3_stats = { attack: 0, defense: 10, magic: 3, speed: 0, max_hp: 15 }
    r4_stats = { attack: 3, defense: 5, magic: 6, speed: 2, max_hp: 8 }
    r5_stats = { attack: 2, defense: 1, magic: 9, speed: 5, max_hp: 4 }
    r6_stats = { attack: 1, defense: 3, magic: 5, speed: 6, max_hp: 5 }
    [
        {
            id: "r1",
            def: make_item_def("r1", "Dragonbone Blade", Weapon, r1_stats, "dragon-inn-door", Relic),
            origin_game: "dragon-inn-door",
            rarity: Relic,
            owner: player_acct,
            base_value: rarity_base_value(Relic),
            hops: [
                { day: 0, from_owner: "forge", to_owner: "merchant_b", price: 120, deed: "forged-in-redbrook", event: "mint" },
                { day: 0, from_owner: "merchant_b", to_owner: player_acct, price: 165, deed: deed_tag, event: "import" },
            ],
            deeds: [deed_tag],
            in_escrow: Bool.False,
        },
        {
            id: "r2",
            def: make_item_def("r2", "Lantern of Vesper", Trinket, r2_stats, "tide-warden", Rare),
            origin_game: "tide-warden",
            rarity: Rare,
            owner: player_acct,
            base_value: rarity_base_value(Rare),
            hops: [
                { day: 0, from_owner: "tide-warden", to_owner: player_acct, price: 90, deed: "guided-lost-fleet", event: "import" },
            ],
            deeds: ["guided-lost-fleet"],
            in_escrow: Bool.False,
        },
        {
            id: "r3",
            def: make_item_def("r3", "Aegis of Dawn", Armor, r3_stats, "sky-citadel", Relic),
            origin_game: "sky-citadel",
            rarity: Relic,
            owner: "merchant_a",
            base_value: rarity_base_value(Relic),
            hops: [
                { day: 0, from_owner: "sky-citadel", to_owner: "merchant_c", price: 140, deed: "held-east-gate", event: "import" },
                { day: 0, from_owner: "merchant_c", to_owner: "merchant_a", price: 185, deed: "blessed-by-sun", event: "sale" },
            ],
            deeds: ["held-east-gate"],
            in_escrow: Bool.False,
        },
        {
            id: "r4",
            def: make_item_def("r4", "Crown of Cinders", Helm, r4_stats, "ember-crypt", Mythic),
            origin_game: "ember-crypt",
            rarity: Mythic,
            owner: "merchant_b",
            base_value: rarity_base_value(Mythic),
            hops: [
                { day: 0, from_owner: "ember-crypt", to_owner: "merchant_b", price: 210, deed: "survived-ash-trial", event: "import" },
            ],
            deeds: ["survived-ash-trial"],
            in_escrow: Bool.False,
        },
        {
            id: "r5",
            def: make_item_def("r5", "Starweaver Signet", Ring, r5_stats, "sky-citadel", Rare),
            origin_game: "sky-citadel",
            rarity: Rare,
            owner: "merchant_c",
            base_value: rarity_base_value(Rare),
            hops: [
                { day: 0, from_owner: "sky-citadel", to_owner: "merchant_c", price: 95, deed: "mapped-comet", event: "import" },
            ],
            deeds: ["mapped-comet"],
            in_escrow: Bool.False,
        },
        {
            id: "r6",
            def: make_item_def("r6", "Clockwork Astrolabe", Tool, r6_stats, "heirloom-bazaar", Common),
            origin_game: "heirloom-bazaar",
            rarity: Common,
            owner: "merchant_a",
            base_value: rarity_base_value(Common),
            hops: [
                { day: 0, from_owner: "guild", to_owner: "merchant_a", price: 55, deed: "calibrated-meridian", event: "mint" },
            ],
            deeds: [],
            in_escrow: Bool.False,
        },
    ]
}

sync_player_inventory : List(Heirloom) -> Inventory.State
sync_player_inventory = |relics| {
    base = Inventory.new(24, 200)
    List.fold(relics, base, |inv, r| {
        if r.owner == player_acct {
            Inventory.add_item(inv, r.def, 1) ?? inv
        } else {
            inv
        }
    })
}

# ---------------------------------------------------------------------------
# Provenance & Appraisal Engine (integer basis-point math, zero floats)
# ---------------------------------------------------------------------------

distinct_owner_count : Heirloom -> U64
distinct_owner_count = |r| {
    owners = List.fold(r.hops, [], |acc, hop| {
        a1 = if hop.from_owner != "" and !List.any(acc, |x| x == hop.from_owner) {
            List.append(acc, hop.from_owner)
        } else {
            acc
        }
        if hop.to_owner != "" and !List.any(a1, |x| x == hop.to_owner) {
            List.append(a1, hop.to_owner)
        } else {
            a1
        }
    })
    final_owners = if r.owner != "" and !List.any(owners, |x| x == r.owner) {
        List.append(owners, r.owner)
    } else {
        owners
    }
    List.len(final_owners)
}

mul_bps_safe : U64, U64 -> U64
mul_bps_safe = |amount, bps| {
    if bps <= 10000 {
        Currency.checked_mul_bps(amount, bps) ?? amount
    } else {
        whole = bps / 10000
        rem = bps % 10000
        extra = Currency.checked_mul_bps(amount, rem) ?? 0
        amount * whole + extra
    }
}

appraise_relic : Heirloom, DemandCurve -> Appraisal
appraise_relic = |r, curve| {
    stat_bonus = stat_value_bonus(r.def.stats)
    hop_count = List.len(r.hops)
    owners = distinct_owner_count(r)
    deed_count = List.len(r.deeds)
    extra_owners = if owners > 1 { owners - 1 } else { 0 }
    lineage_bonus = RocNum.min_u64(hop_count * 1500, 15000) + RocNum.min_u64(extra_owners * 1000, 5000)
    lineage_bps = 10000 + lineage_bonus
    deed_bps = 10000 + RocNum.min_u64(deed_count * 2500, 12500)
    demand_bps = slot_demand_bps(curve, item_slot_of(r.def))
    raw = r.base_value + stat_bonus
    after_lineage = mul_bps_safe(raw, lineage_bps)
    after_deeds = mul_bps_safe(after_lineage, deed_bps)
    total = mul_bps_safe(after_deeds, demand_bps)
    {
        relic_id: r.id,
        base_value: r.base_value,
        stat_bonus,
        hop_count,
        distinct_owners: owners,
        deed_count,
        lineage_bps,
        deed_bps,
        demand_bps,
        total_value: RocNum.max_u64(10, total),
    }
}

find_relic : List(Heirloom), Str -> Try(Heirloom, [NotFound])
find_relic = |relics, id| {
    key = RocText.lowercase(Str.trim(id))
    List.fold(relics, Err(NotFound), |acc, r| match acc {
        Ok(_) => acc
        Err(_) => if RocText.lowercase(r.id) == key { Ok(r) } else { acc }
    })
}

update_relic : List(Heirloom), Str, (Heirloom -> Heirloom) -> List(Heirloom)
update_relic = |relics, id, f| {
    key = RocText.lowercase(Str.trim(id))
    List.map(relics, |r| if RocText.lowercase(r.id) == key { f(r) } else { r })
}

total_provenance_links : List(Heirloom) -> U64
total_provenance_links = |relics| {
    List.fold(relics, 0.U64, |acc, r| acc + List.len(r.hops))
}

player_gold : Model -> U64
player_gold = |m| Currency.balance_of(m.auction.bank, player_acct, currency_code)

escrow_gold : Model -> U64
escrow_gold = |m| Currency.balance_of(m.auction.bank, escrow_acct, currency_code)

house_gold : Model -> U64
house_gold = |m| Currency.balance_of(m.auction.bank, fee_acct, currency_code)

account_gold : Model, Str -> U64
account_gold = |m, acct| Currency.balance_of(m.auction.bank, acct, currency_code)

player_net_worth : Model -> U64
player_net_worth = |m| {
    relic_val = List.fold(m.relics, 0.U64, |acc, r| {
        if r.owner == player_acct {
            acc + appraise_relic(r, m.demand).total_value
        } else {
            acc
        }
    })
    locked_bid = List.fold(m.auction.listings, 0.U64, |acc, l| {
        if l.status == Active and l.high_bidder == player_acct {
            acc + l.high_bid
        } else {
            acc
        }
    })
    player_gold(m) + relic_val + locked_bid
}

active_escrow_expected : Auction.House -> U64
active_escrow_expected = |house| {
    List.fold(house.listings, 0.U64, |acc, l| {
        if l.status == Active { acc + l.high_bid } else { acc }
    })
}

has_duplicate_relic_ids : List(Heirloom) -> Bool
has_duplicate_relic_ids = |relics| {
    res = List.fold(relics, { seen: [], dup: Bool.False }, |acc, r| {
        if acc.dup or List.any(acc.seen, |x| x == r.id) {
            { seen: acc.seen, dup: Bool.True }
        } else {
            { seen: List.append(acc.seen, r.id), dup: Bool.False }
        }
    })
    res.dup
}

all_valid_owners : List(Heirloom) -> Bool
all_valid_owners = |relics| {
    List.all(relics, |r| {
        r.owner == player_acct or List.any(merchant_accounts, |a| a == r.owner)
    })
}

audit_ok : Model -> Bool
audit_ok = |m| {
    Currency.conserved(m.auction.bank) and
        Inventory.invariants_hold(m.player_inv) and
        escrow_gold(m) == active_escrow_expected(m.auction) and
        !has_duplicate_relic_ids(m.relics) and
        all_valid_owners(m.relics)
}

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

seed_initial_listings : Model -> Model
seed_initial_listings = |m| {
    m1 = list_relic_internal(m, "merchant_a", "r3", 140, 260)
    list_relic_internal(m1, "merchant_b", "r4", 180, 340)
}

init : U64 -> Model
init = |seed| {
    clean_seed = seed % 1000000
    rng0 = if clean_seed == 0 { 2685821657736338717.U64 } else { step_rng(clean_seed) }
    rolled = roll_demand_curve(rng0)
    relics = make_starter_relics(clean_seed)
    base : Model
    base = {
        seed: clean_seed,
        rng: rolled.rng,
        day: 1,
        clock_ms: 2000,
        auction: init_house,
        player_inv: sync_player_inventory(relics),
        relics,
        next_relic_num: 7,
        next_trade_id: 1,
        trade: NoTrade,
        trade_memo: "",
        demand: rolled.curve,
        merchants: init_merchants,
        profiles: init_profiles,
        guild: init_guild,
        chat: init_chat,
        lots_settled: 0,
        trades_executed: 0,
        inspect: "",
        inspect_arg: "",
        notice: "Welcome to Heirloom Bazaar! Try 'market', 'inv', 'mint', 'help'.",
        events: ["Day 1: Bazaar hall opened with 6 seeded heirloom relics."],
        command_log: [],
        phase: "active",
    }
    seeded = seed_initial_listings(base)
    {
        ..seeded,
        notice: "Day 1 ready! 2 featured lots open. Try 'hint', 'market', 'help'.",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Internal State Mutations
# ---------------------------------------------------------------------------

append_event : List(Str), Str -> List(Str)
append_event = |events, msg| {
    next = List.append(events, msg)
    if List.len(next) > max_event_log {
        List.drop_first(next, List.len(next) - max_event_log)
    } else {
        next
    }
}

append_cmd : List(Str), Str -> List(Str)
append_cmd = |cmds, cmd| {
    if List.len(cmds) >= max_command_log {
        cmds
    } else {
        List.append(cmds, cmd)
    }
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(Str.trim(raw)), |b| b != 58 and b != 59 and b != 10 and b != 13 and b >= 32 and b <= 126)
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

list_relic_internal : Model, Str, Str, U64, U64 -> Model
list_relic_internal = |m, seller, relic_id, ask, buyout| {
    match find_relic(m.relics, relic_id) {
        Err(_) => m
        Ok(r) => {
            if r.owner != seller or r.in_escrow or ask == 0 {
                m
            } else {
                min_inc = RocNum.max_u64(5, ask / 10)
                bo = if buyout == 0 { ask * 2 } else { RocNum.max_u64(buyout, ask) }
                params : Auction.CreateParams
                params = {
                    seller,
                    item_id: r.id,
                    tags: r.def.tags,
                    currency: currency_code,
                    start_price: ask,
                    min_increment: min_inc,
                    buyout_price: bo,
                    starts_at: m.day,
                    ends_at: m.day + auction_duration_days,
                }
                match Auction.create_listing(m.auction, params) {
                    Err(_) => m
                    Ok(res) => {
                        next_relics = update_relic(m.relics, r.id, |x| { ..x, in_escrow: Bool.True })
                        chat_msg = "LOT #${res.listing.id.to_str()}: ${seller} listed ${r.id} (${r.def.name}) ask ${ask.to_str()}g bo ${bo.to_str()}g"
                        {
                            ..m,
                            auction: res.house,
                            relics: next_relics,
                            clock_ms: m.clock_ms + 100,
                            chat: post_system_chat(m.chat, m.clock_ms + 100, chat_msg),
                        }
                    }
                }
            }
        }
    }
}

transfer_relic_ownership : List(Heirloom), Str, Str, Str, U64, U64, Str, Str -> List(Heirloom)
transfer_relic_ownership = |relics, relic_id, from_owner, to_owner, day, price, deed, event| {
    update_relic(relics, relic_id, |r| {
        hop : ProvenanceHop
        hop = { day, from_owner, to_owner, price, deed, event }
        next_deeds = if deed != "" and !List.any(r.deeds, |d| d == deed) {
            List.append(r.deeds, deed)
        } else {
            r.deeds
        }
        {
            ..r,
            owner: to_owner,
            hops: List.append(r.hops, hop),
            deeds: next_deeds,
            in_escrow: Bool.False,
        }
    })
}

build_trade_ledger : Model -> Trade.LedgerState
build_trade_ledger = |m| {
    invs = List.map(m.relics, |r| { owner: r.owner, item_id: r.id, qty: 1.U64 })
    { bank: m.auction.bank, inventories: invs }
}

adjust_merchant_rep : List(Npc.State), Str, I64 -> List(Npc.State)
adjust_merchant_rep = |merchants, acct, delta| {
    List.map(merchants, |npc| {
        if npc.def.id == acct {
            Npc.adjust_reputation(npc, delta)
        } else {
            npc
        }
    })
}

merchant_label : Str -> Str
merchant_label = |acct| match acct {
    "merchant_a" => "Veyra"
    "merchant_b" => "Kaelen"
    "merchant_c" => "Sable"
    "player" => "Collector"
    other => other
}

is_merchant : Str -> Bool
is_merchant = |acct| List.any(merchant_accounts, |a| a == acct)

normalize_merchant : Str -> Try(Str, [InvalidMerchant])
normalize_merchant = |raw| match RocText.lowercase(Str.trim(raw)) {
    "merchant_a" | "veyra" | "a" => Ok("merchant_a")
    "merchant_b" | "kaelen" | "b" => Ok("merchant_b")
    "merchant_c" | "sable" | "c" => Ok("merchant_c")
    _ => Err(InvalidMerchant)
}

# ---------------------------------------------------------------------------
# Command Execution
# ---------------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, _tick, raw_cmd| {
    clean = sanitize_cmd(raw_cmd)
    if clean == "" {
        m
    } else {
        lower = RocText.lowercase(clean)
        parts = List.keep_if(Str.split_on(clean, " "), |p| p != "")
        head = RocText.lowercase(List.first(parts) ?? "")
        if head == "reset" {
            init(m.seed)
        } else if head == "seed" {
            arg = List.get(parts, 1) ?? ""
            match U64.from_str(arg) {
                Ok(n) => {
                    next = init(n)
                    { ..next, notice: "Seed set to ${next.seed.to_str()}. Bazaar initialized." }
                }
                Err(_) => { ..m, notice: "Usage: seed <non-negative integer>" }
            }
        } else if head == "next" and m.phase != "active" {
            fresh = init(m.seed + 1)
            { ..fresh, notice: "New bazaar! Seed ${fresh.seed.to_str()}. Goal ${net_worth_goal.to_str()}g by day ${season_last_day.to_str()}. Try 'hint'." }
        } else if List.len(m.command_log) >= max_command_log {
            { ..m, notice: "Command tape full (${max_command_log.to_str()}). Type 'reset'/'seed <n>' (or 'next' if over)." }
        } else if m.phase != "active" and List.any(["mint", "import", "list", "sell", "bid", "buyout", "buy", "cancel", "settle", "trade", "accept", "deed", "nextday", "day"], |h| h == head) {
            { ..m, notice: "Season over (${m.phase}). Type 'next' for a fresh bazaar or 'records'." }
        } else {
            cleared = if head == "records" or head == "graph" or head == "help" or head == "legend" or head == "market" or head == "inv" or head == "chat" or head == "guild" or head == "audit" or head == "hint" or head == "next" {
                m
            } else {
                { ..m, inspect: "", inspect_arg: "" }
            }
            next = dispatch(cleared, parts, head, lower)
            ended = if next.phase == "active" and player_net_worth(next) >= net_worth_goal {
                { ..next, phase: "won", notice: "Bazaar champion! Net worth ${player_net_worth(next).to_str()}g reached the ${net_worth_goal.to_str()}g goal on day ${next.day.to_str()}. [next]" }
            } else if next.phase == "active" and next.day > season_last_day {
                { ..next, phase: "lost", notice: "Season ended on day ${next.day.to_str()} at ${player_net_worth(next).to_str()}g of ${net_worth_goal.to_str()}g. [next] new bazaar." }
            } else {
                next
            }
            { ..ended, command_log: append_cmd(m.command_log, clean) }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, raw_cmd| update(m, 1, raw_cmd)

dispatch : Model, List(Str), Str, Str -> Model
dispatch = |m, parts, head, _lower| {
    a1 = List.get(parts, 1) ?? ""
    a2 = List.get(parts, 2) ?? ""
    a3 = List.get(parts, 3) ?? ""
    a4 = List.get(parts, 4) ?? ""
    match head {
        "mint" | "import" => cmd_mint(m, a1, a2)
        "appraise" | "val" => cmd_appraise(m, a1)
        "list" | "sell" => cmd_list(m, a1, a2, a3)
        "bid" => cmd_bid(m, a1, a2)
        "buyout" | "buy" => cmd_buyout(m, a1)
        "cancel" => cmd_cancel(m, a1)
        "settle" => cmd_settle(m, a1)
        "trade" => cmd_trade(m, a1, a2, a3, a4)
        "accept" => cmd_accept_trade(m)
        "provenance" | "prov" => cmd_provenance(m, a1)
        "deed" => cmd_deed(m, a1, a2)
        "nextday" | "day" => cmd_nextday(m)
        "say" => cmd_say(m, List.drop_first(parts, 1))
        "market" | "lots" => toggle_view(m, "market", "")
        "inv" | "inventory" | "bag" => toggle_view(m, "inv", "")
        "graph" => toggle_view(m, "graph", "")
        "chat" => toggle_view(m, "chat", "")
        "guild" => toggle_view(m, "guild", "")
        "audit" => { ..m, inspect: "audit", inspect_arg: "", notice: if audit_ok(m) { "Audit PASS: ledger & escrow conserved." } else { "Audit FAIL: invariant violated!" } }
        "help" => toggle_view(m, "help", "")
        "legend" => toggle_view(m, "legend", "")
        "records" => toggle_view(m, "records", "")
        "hint" => cmd_hint(m)
        "next" => { ..m, notice: "Season still active (day ${m.day.to_str()}/${season_last_day.to_str()}). 'next' works after the season ends." }
        "look" | "home" | "status" => { ..m, inspect: "", inspect_arg: "", notice: "Bazaar hall view restored." }
        _ => { ..m, notice: "Unknown command '${head}'. Type 'help' for commands." }
    }
}

toggle_view : Model, Str, Str -> Model
toggle_view = |m, target, arg| {
    if m.inspect == target and m.inspect_arg == arg {
        { ..m, inspect: "", inspect_arg: "" }
    } else {
        { ..m, inspect: target, inspect_arg: arg }
    }
}

cmd_mint : Model, Str, Str -> Model
cmd_mint = |m, raw_name, raw_slot| {
    if raw_name == "" or raw_slot == "" {
        { ..m, notice: "Usage: mint <name> <weapon|armor|helm|ring|trinket|tool>" }
    } else {
        match parse_slot(raw_slot) {
            Err(_) => { ..m, notice: "Unknown slot '${raw_slot}'. Use weapon|armor|helm|ring|trinket|tool." }
            Ok(slot) => {
                id = "r${m.next_relic_num.to_str()}"
                display = replace_byte(raw_name, 95, 32)
                r1 = step_rng(m.rng)
                r2 = step_rng(r1)
                r3 = step_rng(r2)
                rarity = match r1 % 10 {
                    9 => Mythic
                    7 | 8 => Relic
                    4 | 5 | 6 => Rare
                    _ => Common
                }
                scale : I64
                scale = match rarity {
                    Common => 2
                    Rare => 4
                    Relic => 7
                    Mythic => 10
                }
                stats : Inventory.Stats
                stats = match slot {
                    Weapon => { attack: scale + 2, defense: 0, magic: 1, speed: 2, max_hp: 0 }
                    Armor => { attack: 0, defense: scale + 2, magic: 0, speed: 0, max_hp: scale * 2 }
                    Helm => { attack: 1, defense: scale, magic: 2, speed: 0, max_hp: scale }
                    Ring => { attack: 1, defense: 1, magic: scale + 2, speed: 2, max_hp: 0 }
                    Trinket => { attack: 0, defense: 1, magic: scale, speed: 3, max_hp: scale }
                    Tool => { attack: 1, defense: 1, magic: 2, speed: scale + 1, max_hp: 2 }
                }
                origin = match r2 % 4 {
                    0 => "dragon-inn-door"
                    1 => "ember-crypt"
                    2 => "sky-citadel"
                    _ => "tide-warden"
                }
                def = make_item_def(id, display, slot, stats, origin, rarity)
                match Inventory.add_item(m.player_inv, def, 1) {
                    Err(e) => {
                        reason = match e {
                            BagFull => "bag full"
                            OverWeight => "overweight"
                            DuplicateUnique => "duplicate unique"
                            _ => "inventory error"
                        }
                        { ..m, notice: "Cannot mint ${display}: ${reason}." }
                    }
                    Ok(next_inv) => {
                        relic : Heirloom
                        relic = {
                            id,
                            def,
                            origin_game: origin,
                            rarity,
                            owner: player_acct,
                            base_value: rarity_base_value(rarity),
                            hops: [{ day: m.day, from_owner: origin, to_owner: player_acct, price: 0, deed: "imported-${origin}", event: "mint" }],
                            deeds: ["imported-${origin}"],
                            in_escrow: Bool.False,
                        }
                        next_relics = List.append(m.relics, relic)
                        val = appraise_relic(relic, m.demand).total_value
                        import_fee = val * 60 / 100
                        if player_gold(m) < import_fee {
                            { ..m, notice: "Import fee ${import_fee.to_str()}g for ${display} exceeds your ${player_gold(m).to_str()}g. Trade first." }
                        } else {
                            next_bank = Currency.transfer(m.auction.bank, currency_code, player_acct, fee_acct, import_fee, "mint import fee") ?? m.auction.bank
                            {
                                ..m,
                                rng: r3,
                                auction: { ..m.auction, bank: next_bank },
                                player_inv: next_inv,
                                relics: next_relics,
                                next_relic_num: m.next_relic_num + 1,
                                events: append_event(m.events, "Minted ${id} ${display} (${rarity_label(rarity)}, ${slot_label(slot)}) for ${import_fee.to_str()}g import fee."),
                                notice: "Minted ${id}: ${display} [${rarity_label(rarity)} ${slot_label(slot)}] est ${val.to_str()}g, import fee ${import_fee.to_str()}g.",
                            }
                        }
                    }
                }
            }
        }
    }
}

replace_byte : Str, U8, U8 -> Str
replace_byte = |s, from_b, to_b| {
    mapped = List.map(Str.to_utf8(s), |b| if b == from_b { to_b } else { b })
    match Str.from_utf8(mapped) {
        Ok(out) => out
        Err(_) => s
    }
}

cmd_appraise : Model, Str -> Model
cmd_appraise = |m, raw_id| {
    if raw_id == "" {
        { ..m, notice: "Usage: appraise <relic_id>" }
    } else {
        match find_relic(m.relics, raw_id) {
            Err(_) => { ..m, notice: "Relic '${raw_id}' not found." }
            Ok(r) => {
                ap = appraise_relic(r, m.demand)
                {
                    ..m,
                    inspect: "provenance",
                    inspect_arg: r.id,
                    notice: "Appraised ${r.id} (${r.def.name}): ${ap.total_value.to_str()}g (base ${ap.base_value.to_str()}+${ap.stat_bonus.to_str()}, lin ${ap.lineage_bps.to_str()}bp, dem ${ap.demand_bps.to_str()}bp).",
                }
            }
        }
    }
}

cmd_list : Model, Str, Str, Str -> Model
cmd_list = |m, raw_id, ask_str, bo_str| {
    if raw_id == "" or ask_str == "" {
        { ..m, notice: "Usage: list <relic_id> <ask_gld> [buyout_gld]" }
    } else {
        match find_relic(m.relics, raw_id) {
            Err(_) => { ..m, notice: "Relic '${raw_id}' not found." }
            Ok(r) => {
                if r.owner != player_acct {
                    { ..m, notice: "You do not own ${r.id} (owner: ${r.owner})." }
                } else if r.in_escrow {
                    { ..m, notice: "${r.id} is already listed or in escrow." }
                } else {
                    match parse_pos_u64(ask_str) {
                        Err(_) => { ..m, notice: "Ask price must be a positive integer." }
                        Ok(ask) => {
                            bo_res = if bo_str == "" {
                                Ok(ask * 2)
                            } else {
                                parse_pos_u64(bo_str)
                            }
                            match bo_res {
                                Err(_) => { ..m, notice: "Buyout price must be a positive integer." }
                                Ok(bo) => {
                                    if bo < ask {
                                        { ..m, notice: "Buyout (${bo.to_str()}g) must be >= ask (${ask.to_str()}g)." }
                                    } else {
                                        min_inc = RocNum.max_u64(5, ask / 10)
                                        params : Auction.CreateParams
                                        params = {
                                            seller: player_acct,
                                            item_id: r.id,
                                            tags: r.def.tags,
                                            currency: currency_code,
                                            start_price: ask,
                                            min_increment: min_inc,
                                            buyout_price: bo,
                                            starts_at: m.day,
                                            ends_at: m.day + auction_duration_days,
                                        }
                                        match Auction.create_listing(m.auction, params) {
                                            Err(InsufficientFunds) => { ..m, notice: "Insufficient GLD for 2% listing fee." }
                                            Err(_) => { ..m, notice: "Could not create listing for ${r.id}." }
                                            Ok(res) => {
                                                next_relics = update_relic(m.relics, r.id, |x| { ..x, in_escrow: Bool.True })
                                                msg = "Listed ${r.id} as lot #${res.listing.id.to_str()} ask ${ask.to_str()}g bo ${bo.to_str()}g (fee ${res.listing.listing_fee_paid.to_str()}g)."
                                                {
                                                    ..m,
                                                    auction: res.house,
                                                    relics: next_relics,
                                                    clock_ms: m.clock_ms + 100,
                                                    chat: post_system_chat(m.chat, m.clock_ms + 100, "LOT #${res.listing.id.to_str()}: player listed ${r.id} (${ask.to_str()}g)"),
                                                    events: append_event(m.events, msg),
                                                    notice: msg,
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

cmd_bid : Model, Str, Str -> Model
cmd_bid = |m, lot_str, amt_str| {
    match (parse_pos_u64(lot_str), parse_pos_u64(amt_str)) {
        (Err(_), _) | (_, Err(_)) => { ..m, notice: "Usage: bid <lot_id> <positive_amount>" }
        (Ok(lot_id), Ok(amount)) => {
            match Auction.place_bid(m.auction, lot_id, player_acct, amount, m.day) {
                Err(ListingNotFound) => { ..m, notice: "Lot #${lot_id.to_str()} not found." }
                Err(ListingNotActive) => { ..m, notice: "Lot #${lot_id.to_str()} is already closed/settled." }
                Err(ListingEnded) => { ..m, notice: "Lot #${lot_id.to_str()} ended. Run 'settle ${lot_id.to_str()}'." }
                Err(SelfBid) => { ..m, notice: "Anti-cheat: cannot bid on your own lot #${lot_id.to_str()}." }
                Err(BidTooLow) => { ..m, notice: "Bid ${amount.to_str()}g is below minimum next bid." }
                Err(ExceedsBuyout) => { ..m, notice: "Bid >= buyout price. Use 'buyout ${lot_id.to_str()}'." }
                Err(InsufficientFunds) => { ..m, notice: "Insufficient GLD (have ${player_gold(m).to_str()}g)." }
                Err(_) => { ..m, notice: "Bid rejected on lot #${lot_id.to_str()}." }
                Ok(out) => {
                    refund_note = if out.refund.amount > 0 {
                        " Refunded ${out.refund.bidder} ${out.refund.amount.to_str()}g."
                    } else {
                        ""
                    }
                    msg = "Bid ${amount.to_str()}g escrowed on lot #${lot_id.to_str()} (${out.listing.item_id}).${refund_note}"
                    {
                        ..m,
                        auction: out.house,
                        clock_ms: m.clock_ms + 100,
                        chat: post_system_chat(m.chat, m.clock_ms + 100, "BID: player ${amount.to_str()}g on lot #${lot_id.to_str()}"),
                        events: append_event(m.events, msg),
                        notice: msg,
                    }
                }
            }
        }
    }
}

cmd_buyout : Model, Str -> Model
cmd_buyout = |m, lot_str| {
    match parse_pos_u64(lot_str) {
        Err(_) => { ..m, notice: "Usage: buyout <lot_id>" }
        Ok(lot_id) => {
            match Auction.buyout(m.auction, lot_id, player_acct, m.day) {
                Err(ListingNotFound) => { ..m, notice: "Lot #${lot_id.to_str()} not found." }
                Err(ListingNotActive) => { ..m, notice: "Lot #${lot_id.to_str()} is already closed/settled." }
                Err(ListingEnded) => { ..m, notice: "Lot #${lot_id.to_str()} expired. Run 'settle ${lot_id.to_str()}'." }
                Err(SelfBid) => { ..m, notice: "Anti-cheat: cannot buyout your own listing." }
                Err(InsufficientFunds) => { ..m, notice: "Insufficient GLD for buyout." }
                Err(_) => { ..m, notice: "Buyout rejected on lot #${lot_id.to_str()}." }
                Ok(s) => {
                    deed = if s.sale_price >= 250 { "won-grand-auction" } else { "auction-buyout" }
                    next_relics = transfer_relic_ownership(
                        m.relics,
                        s.listing.item_id,
                        s.listing.seller,
                        s.winner,
                        m.day,
                        s.sale_price,
                        deed,
                        "buyout",
                    )
                    next_inv = sync_player_inventory(next_relics)
                    next_merchants = adjust_merchant_rep(m.merchants, s.listing.seller, 5)
                    msg = "Buyout lot #${lot_id.to_str()}: won ${s.listing.item_id} for ${s.sale_price.to_str()}g (fee ${s.sale_fee.to_str()}g)."
                    {
                        ..m,
                        auction: s.house,
                        relics: next_relics,
                        player_inv: next_inv,
                        merchants: next_merchants,
                        lots_settled: m.lots_settled + 1,
                        clock_ms: m.clock_ms + 100,
                        chat: post_system_chat(m.chat, m.clock_ms + 100, "SOLD: lot #${lot_id.to_str()} buyout ${s.sale_price.to_str()}g"),
                        events: append_event(m.events, msg),
                        notice: msg,
                    }
                }
            }
        }
    }
}

cmd_cancel : Model, Str -> Model
cmd_cancel = |m, lot_str| {
    match parse_pos_u64(lot_str) {
        Err(_) => { ..m, notice: "Usage: cancel <lot_id>" }
        Ok(lot_id) => {
            match Auction.get_listing(m.auction, lot_id) {
                Err(_) => { ..m, notice: "Lot #${lot_id.to_str()} not found." }
                Ok(listing) => match Auction.cancel_listing(m.auction, lot_id, player_acct) {
                    Err(Unauthorized) => { ..m, notice: "Only seller (${listing.seller}) can cancel lot #${lot_id.to_str()}." }
                    Err(HasBids) => { ..m, notice: "Cannot cancel lot #${lot_id.to_str()}: active bids exist." }
                    Err(ListingNotActive) => { ..m, notice: "Lot #${lot_id.to_str()} is already closed." }
                    Err(_) => { ..m, notice: "Could not cancel lot #${lot_id.to_str()}." }
                    Ok(next_house) => {
                        next_relics = update_relic(m.relics, listing.item_id, |r| { ..r, in_escrow: Bool.False })
                        msg = "Cancelled lot #${lot_id.to_str()}; ${listing.item_id} returned from escrow."
                        {
                            ..m,
                            auction: next_house,
                            relics: next_relics,
                            events: append_event(m.events, msg),
                            notice: msg,
                        }
                    }
                }
            }
        }
    }
}

cmd_settle : Model, Str -> Model
cmd_settle = |m, lot_str| {
    match parse_pos_u64(lot_str) {
        Err(_) => { ..m, notice: "Usage: settle <lot_id>" }
        Ok(lot_id) => {
            match Auction.settle_expired(m.auction, lot_id, m.day) {
                Err(ListingNotFound) => { ..m, notice: "Lot #${lot_id.to_str()} not found." }
                Err(ListingNotActive) => { ..m, notice: "Anti-cheat: lot #${lot_id.to_str()} is already settled." }
                Err(NotExpired) => { ..m, notice: "Lot #${lot_id.to_str()} has not ended yet. Run 'nextday'." }
                Err(_) => { ..m, notice: "Could not settle lot #${lot_id.to_str()}." }
                Ok(s) => {
                    if s.winner == "" {
                        next_relics = update_relic(m.relics, s.listing.item_id, |r| { ..r, in_escrow: Bool.False })
                        msg = "Lot #${lot_id.to_str()} expired unsold; ${s.listing.item_id} returned."
                        {
                            ..m,
                            auction: s.house,
                            relics: next_relics,
                            lots_settled: m.lots_settled + 1,
                            events: append_event(m.events, msg),
                            notice: msg,
                        }
                    } else {
                        deed = if s.sale_price >= 250 { "won-grand-auction" } else { "auction-sold" }
                        next_relics = transfer_relic_ownership(
                            m.relics,
                            s.listing.item_id,
                            s.listing.seller,
                            s.winner,
                            m.day,
                            s.sale_price,
                            deed,
                            "settle",
                        )
                        next_inv = sync_player_inventory(next_relics)
                        next_merchants = adjust_merchant_rep(m.merchants, s.listing.seller, 4)
                        msg = "Settled #${lot_id.to_str()}: ${s.winner} won ${s.listing.item_id} (${s.sale_price.to_str()}g, fee ${s.sale_fee.to_str()}g)."
                        {
                            ..m,
                            auction: s.house,
                            relics: next_relics,
                            player_inv: next_inv,
                            merchants: next_merchants,
                            lots_settled: m.lots_settled + 1,
                            clock_ms: m.clock_ms + 100,
                            chat: post_system_chat(m.chat, m.clock_ms + 100, "SETTLED #${lot_id.to_str()}: ${s.winner} won ${s.listing.item_id}"),
                            events: append_event(m.events, msg),
                            notice: msg,
                        }
                    }
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Two-Phase Safe Atomic Trades (id-economy Trade.Session)
# ---------------------------------------------------------------------------

cmd_trade : Model, Str, Str, Str, Str -> Model
cmd_trade = |m, a1, a2, a3, a4| {
    sub = RocText.lowercase(a1)
    if sub == "" {
        match m.trade {
            NoTrade => { ..m, notice: "Usage: trade <merch> <give> <want> | trade buy|sell ... | accept" }
            Pending(sess) => { ..m, notice: "Trade #${sess.id.to_str()} [${trade_phase_label(sess.phase)}] rev ${sess.revision.to_str()}: ${m.trade_memo}" }
        }
    } else if sub == "cancel" {
        match m.trade {
            NoTrade => { ..m, notice: "No active trade to cancel." }
            Pending(sess) => {
                cancelled = Trade.cancel(sess, PartyA) ?? sess
                { ..m, trade: NoTrade, trade_memo: "", notice: "Cancelled trade #${cancelled.id.to_str()} (rev ${cancelled.revision.to_str()})." }
            }
        }
    } else if sub == "lock" {
        match m.trade {
            NoTrade => { ..m, notice: "No active trade to lock." }
            Pending(sess) => {
                l1 = Trade.lock(sess, PartyA) ?? sess
                l2 = Trade.lock(l1, PartyB) ?? l1
                {
                    ..m,
                    trade: Pending(l2),
                    notice: "Trade #${l2.id.to_str()} phase=${trade_phase_label(l2.phase)} rev=${l2.revision.to_str()}. Type 'accept' to execute.",
                }
            }
        }
    } else if sub == "modify" {
        match (m.trade, parse_nonneg_u64(a2)) {
            (NoTrade, _) => { ..m, notice: "No active trade to modify." }
            (_, Err(_)) => { ..m, notice: "Usage: trade modify <player_gld>" }
            (Pending(sess), Ok(new_gld)) => {
                next_offer = { ..sess.offer_a, currency: currency_code, amount: new_gld }
                match Trade.offer_changed(sess, PartyA, next_offer) {
                    Err(_) => { ..m, notice: "Could not modify trade offer." }
                    Ok(updated) => {
                        {
                            ..m,
                            trade: Pending(updated),
                            notice: "Offer changed -> ${new_gld.to_str()}g. Locks & confirms reset (rev ${updated.revision.to_str()}).",
                        }
                    }
                }
            }
        }
    } else if sub == "buy" {
        open_buy_trade(m, a2, a3, a4)
    } else if sub == "sell" {
        open_sell_trade(m, a2, a3, a4)
    } else {
        open_swap_trade(m, a1, a2, a3)
    }
}

open_buy_trade : Model, Str, Str, Str -> Model
open_buy_trade = |m, raw_merch, want_id, gld_str| {
    match (normalize_merchant(raw_merch), find_relic(m.relics, want_id), parse_pos_u64(gld_str)) {
        (Err(_), _, _) => { ..m, notice: "Usage: trade buy <merchant_a|b|c> <want_id> <gld>" }
        (_, Err(_), _) => { ..m, notice: "Relic '${want_id}' not found." }
        (_, _, Err(_)) => { ..m, notice: "Offer gold must be a positive integer." }
        (Ok(merch), Ok(want_r), Ok(offer_gld)) => {
            if want_r.owner != merch {
                { ..m, notice: "${merch} does not own ${want_r.id}." }
            } else if want_r.in_escrow {
                { ..m, notice: "${want_r.id} is locked on an auction listing." }
            } else {
                offer_a : Trade.Offer
                offer_a = { currency: currency_code, amount: offer_gld, items: [] }
                offer_b : Trade.Offer
                offer_b = { currency: "", amount: 0, items: [{ item_id: want_r.id, qty: 1 }] }
                open_trade_session(m, merch, offer_a, offer_b, "buy ${want_r.id} for ${offer_gld.to_str()}g from ${merch}")
            }
        }
    }
}

open_sell_trade : Model, Str, Str, Str -> Model
open_sell_trade = |m, raw_merch, give_id, gld_str| {
    match (normalize_merchant(raw_merch), find_relic(m.relics, give_id), parse_pos_u64(gld_str)) {
        (Err(_), _, _) => { ..m, notice: "Usage: trade sell <merchant_a|b|c> <give_id> <gld>" }
        (_, Err(_), _) => { ..m, notice: "Relic '${give_id}' not found." }
        (_, _, Err(_)) => { ..m, notice: "Asking gold must be a positive integer." }
        (Ok(merch), Ok(give_r), Ok(want_gld)) => {
            if give_r.owner != player_acct {
                { ..m, notice: "You do not own ${give_r.id}." }
            } else if give_r.in_escrow {
                { ..m, notice: "${give_r.id} is locked on an auction listing." }
            } else {
                offer_a : Trade.Offer
                offer_a = { currency: "", amount: 0, items: [{ item_id: give_r.id, qty: 1 }] }
                offer_b : Trade.Offer
                offer_b = { currency: currency_code, amount: want_gld, items: [] }
                open_trade_session(m, merch, offer_a, offer_b, "sell ${give_r.id} for ${want_gld.to_str()}g to ${merch}")
            }
        }
    }
}

open_swap_trade : Model, Str, Str, Str -> Model
open_swap_trade = |m, raw_merch, give_id, want_id| {
    match (normalize_merchant(raw_merch), find_relic(m.relics, give_id), find_relic(m.relics, want_id)) {
        (Err(_), _, _) => { ..m, notice: "Usage: trade <merchant_a|b|c> <give_id> <want_id>" }
        (_, Err(_), _) => { ..m, notice: "Relic '${give_id}' not found." }
        (_, _, Err(_)) => { ..m, notice: "Relic '${want_id}' not found." }
        (Ok(merch), Ok(give_r), Ok(want_r)) => {
            if give_r.owner != player_acct {
                { ..m, notice: "You do not own ${give_r.id}." }
            } else if want_r.owner != merch {
                { ..m, notice: "${merch} does not own ${want_r.id}." }
            } else if give_r.in_escrow or want_r.in_escrow {
                { ..m, notice: "One of those relics is locked in auction escrow." }
            } else {
                offer_a : Trade.Offer
                offer_a = { currency: "", amount: 0, items: [{ item_id: give_r.id, qty: 1 }] }
                offer_b : Trade.Offer
                offer_b = { currency: "", amount: 0, items: [{ item_id: want_r.id, qty: 1 }] }
                open_trade_session(m, merch, offer_a, offer_b, "swap ${give_r.id} for ${want_r.id} with ${merch}")
            }
        }
    }
}

open_trade_session : Model, Str, Trade.Offer, Trade.Offer, Str -> Model
open_trade_session = |m, merch, offer_a, offer_b, memo| {
    match Trade.open(m.next_trade_id, player_acct, merch) {
        Err(_) => { ..m, notice: "Could not open trade session." }
        Ok(s0) => match Trade.offer_changed(s0, PartyA, offer_a) {
            Err(_) => { ..m, notice: "Invalid player offer." }
            Ok(s1) => match Trade.offer_changed(s1, PartyB, offer_b) {
                Err(_) => { ..m, notice: "Invalid merchant offer." }
                Ok(s2) => {
                    {
                        ..m,
                        trade: Pending(s2),
                        trade_memo: memo,
                        next_trade_id: m.next_trade_id + 1,
                        notice: "Opened trade #${s2.id.to_str()} (${memo}) rev ${s2.revision.to_str()}. Type 'accept' or 'trade lock'.",
                    }
                }
            }
        }
    }
}

merchant_accepts_offer : Model, Trade.Session -> Bool
merchant_accepts_offer = |m, sess| {
    val_of_offer = |offer| {
        item_val = List.fold(offer.items, 0.U64, |acc, stack| {
            match find_relic(m.relics, stack.item_id) {
                Ok(r) => acc + appraise_relic(r, m.demand).total_value * stack.qty
                Err(_) => acc
            }
        })
        item_val + offer.amount
    }
    in_val = val_of_offer(sess.offer_a)
    out_val = val_of_offer(sess.offer_b)
    # Merchant accepts if incoming value >= 80% of outgoing value
    min_needed = mul_bps_safe(out_val, 8000)
    in_val >= min_needed
}

cmd_accept_trade : Model -> Model
cmd_accept_trade = |m| {
    match m.trade {
        NoTrade => { ..m, notice: "No active trade to accept. Open one with 'trade'." }
        Pending(sess) => {
            if !merchant_accepts_offer(m, sess) {
                { ..m, notice: "${sess.party_b} declines: offer below 80% of appraised value." }
            } else {
                # Phase 1: lock both parties if not locked
                l1 = Trade.lock(sess, PartyA) ?? sess
                l2 = Trade.lock(l1, PartyB) ?? l1
                # Phase 2: confirm both parties at exact revision
                c1 = Trade.confirm(l2, PartyA, l2.revision) ?? l2
                c2 = Trade.confirm(c1, PartyB, c1.revision) ?? c1
                ledger = build_trade_ledger(m)
                match Trade.execute(c2, ledger) {
                    Err(InsufficientFunds) => { ..m, notice: "Trade failed atomically: insufficient GLD." }
                    Err(InsufficientItems) => { ..m, notice: "Trade failed atomically: missing relic." }
                    Err(TerminalState) => { ..m, trade: NoTrade, notice: "Trade already executed or cancelled." }
                    Err(_) => { ..m, notice: "Trade rejected by atomic escrow validator." }
                    Ok(res) => {
                        after_a = List.fold(sess.offer_a.items, m.relics, |rs, stack| {
                            transfer_relic_ownership(rs, stack.item_id, sess.party_a, sess.party_b, m.day, sess.offer_b.amount, "traded", "trade")
                        })
                        after_b = List.fold(sess.offer_b.items, after_a, |rs, stack| {
                            transfer_relic_ownership(rs, stack.item_id, sess.party_b, sess.party_a, m.day, sess.offer_a.amount, "traded", "trade")
                        })
                        next_house = { ..m.auction, bank: res.ledger.bank }
                        next_inv = sync_player_inventory(after_b)
                        next_merchants = adjust_merchant_rep(m.merchants, sess.party_b, 6)
                        msg = "Trade #${sess.id.to_str()} executed (${m.trade_memo}, rev ${res.session.revision.to_str()})!"
                        {
                            ..m,
                            auction: next_house,
                            relics: after_b,
                            player_inv: next_inv,
                            merchants: next_merchants,
                            trade: NoTrade,
                            trade_memo: "",
                            trades_executed: m.trades_executed + 1,
                            clock_ms: m.clock_ms + 100,
                            chat: post_system_chat(m.chat, m.clock_ms + 100, "TRADE #${sess.id.to_str()}: ${m.trade_memo}"),
                            events: append_event(m.events, msg),
                            notice: msg,
                        }
                    }
                }
            }
        }
    }
}

trade_phase_label : Trade.Phase -> Str
trade_phase_label = |p| match p {
    Open => "open"
    Locked => "locked"
    Confirmed => "confirmed"
    Executed => "executed"
    Cancelled => "cancelled"
}

cmd_provenance : Model, Str -> Model
cmd_provenance = |m, raw_id| {
    if raw_id == "" {
        { ..m, notice: "Usage: provenance <relic_id>" }
    } else {
        match find_relic(m.relics, raw_id) {
            Err(_) => { ..m, notice: "Relic '${raw_id}' not found." }
            Ok(r) => {
                ap = appraise_relic(r, m.demand)
                {
                    ..m,
                    inspect: "provenance",
                    inspect_arg: r.id,
                    notice: "Provenance ${r.id}: ${ap.hop_count.to_str()} hops, ${ap.distinct_owners.to_str()} owners, ${ap.deed_count.to_str()} deeds.",
                }
            }
        }
    }
}

cmd_deed : Model, Str, Str -> Model
cmd_deed = |m, raw_id, raw_deed| {
    if raw_id == "" or raw_deed == "" {
        { ..m, notice: "Usage: deed <relic_id> <deed_tag>" }
    } else {
        match find_relic(m.relics, raw_id) {
            Err(_) => { ..m, notice: "Relic '${raw_id}' not found." }
            Ok(r) => {
                if r.owner != player_acct {
                    { ..m, notice: "You can only inscribe deeds on relics you own." }
                } else {
                    clean_deed = RocText.lowercase(raw_deed)
                    if List.any(r.deeds, |d| d == clean_deed) {
                        { ..m, notice: "Deed '${clean_deed}' is already inscribed on ${r.id}." }
                    } else if player_gold(m) < deed_fee {
                        { ..m, notice: "Inscribing a deed costs ${deed_fee.to_str()}g; you have ${player_gold(m).to_str()}g." }
                    } else {
                        next_bank = Currency.transfer(m.auction.bank, currency_code, player_acct, fee_acct, deed_fee, "deed inscription fee") ?? m.auction.bank
                        next_relics = update_relic(m.relics, r.id, |x| {
                            hop : ProvenanceHop
                            hop = { day: m.day, from_owner: player_acct, to_owner: player_acct, price: 0, deed: clean_deed, event: "deed" }
                            { ..x, deeds: List.append(x.deeds, clean_deed), hops: List.append(x.hops, hop) }
                        })
                        {
                            ..m,
                            auction: { ..m.auction, bank: next_bank },
                            relics: next_relics,
                            events: append_event(m.events, "Inscribed deed '${clean_deed}' on ${r.id} for ${deed_fee.to_str()}g."),
                            notice: "Inscribed '${clean_deed}' on ${r.id} (-${deed_fee.to_str()}g)! Lineage & deed value rose.",
                        }
                    }
                }
            }
        }
    }
}

cmd_say : Model, List(Str) -> Model
cmd_say = |m, words| {
    body = Str.trim(Str.join_with(words, " "))
    if body == "" {
        { ..m, notice: "Usage: say <message>" }
    } else {
        ts = m.clock_ms + 100
        req : Chat.PostRequest
        req = { channel: Trade, sender: player_acct, body, timestamp_ms: ts, reply_to: Err(NoParent) }
        match Chat.post(m.chat, req) {
            Err(RateLimited) => { ..m, notice: "Slow down! Trade chat rate limit hit." }
            Err(BodyTooLong) => { ..m, notice: "Message too long for Trade chat." }
            Err(_) => { ..m, notice: "Could not post chat message." }
            Ok(res) => {
                {
                    ..m,
                    clock_ms: ts,
                    chat: res.state,
                    inspect: "chat",
                    notice: "Posted to Trade chat (#${res.message.id.to_str()}).",
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Hint: concrete profitable/safe suggestion, notice-only (logged for replay
# exactly like other non-mutating commands; inspect view is preserved)
# ---------------------------------------------------------------------------

cmd_hint : Model -> Model
cmd_hint = |m| {
    { ..m, notice: hint_text(m) }
}

hint_text : Model -> Str
hint_text = |m| {
    if m.phase != "active" {
        "Hint: next for a fresh bazaar (seed ${((m.seed + 1) % 1000000).to_str()}), or records."
    } else {
        match m.trade {
            Pending(sess) =>
                if merchant_accepts_offer(m, sess) {
                    "Hint: accept (${sess.party_b} should take this trade)."
                } else {
                    "Hint: trade cancel (offer under 80% value; reopen richer)."
                }
            NoTrade => {
                expired = List.first(List.keep_if(m.auction.listings, |l| l.status == Active and l.ends_at <= m.day))
                match expired {
                    Ok(l) => "Hint: settle ${l.id.to_str()} to close the expired lot."
                    Err(_) => hint_deed_or_market(m)
                }
            }
        }
    }
}

hint_deed_or_market : Model -> Str
hint_deed_or_market = |m| {
    deedable = List.first(List.keep_if(m.relics, |r| {
        tag = "glory-${(List.len(r.deeds) + 1).to_str()}"
        r.owner == player_acct and !r.in_escrow and List.len(r.deeds) < 5 and !List.any(r.deeds, |d| d == tag)
    }))
    if player_gold(m) >= deed_fee {
        match deedable {
            Ok(r) => "Hint: deed ${r.id} glory-${(List.len(r.deeds) + 1).to_str()} (${deed_fee.to_str()}g; lifts appraisal toward ${net_worth_goal.to_str()}g)."
            Err(_) => hint_bid_or_list(m)
        }
    } else {
        hint_bid_or_list(m)
    }
}

hint_bid_or_list : Model -> Str
hint_bid_or_list = |m| {
    bargains = List.keep_if(m.auction.listings, |l| {
        if l.status != Active or l.seller == player_acct or l.high_bidder == player_acct or m.day >= l.ends_at {
            Bool.False
        } else {
            match find_relic(m.relics, l.item_id) {
                Err(_) => Bool.False
                Ok(r) => {
                    min_bid = Auction.minimum_next_bid(l) ?? (l.start_price + l.min_increment)
                    value = appraise_relic(r, m.demand).total_value
                    min_bid > 0 and min_bid <= player_gold(m) and min_bid <= mul_bps_safe(value, 8000) and (l.buyout_price == 0 or min_bid < l.buyout_price)
                }
            }
        }
    })
    match List.first(bargains) {
        Ok(l) => {
            min_bid = Auction.minimum_next_bid(l) ?? (l.start_price + l.min_increment)
            value = match find_relic(m.relics, l.item_id) {
                Ok(r) => appraise_relic(r, m.demand).total_value
                Err(_) => min_bid
            }
            "Hint: bid ${l.id.to_str()} ${min_bid.to_str()} on ${l.item_id} (appraised ~${value.to_str()}g; under value)."
        }
        Err(_) => hint_list_or_day(m)
    }
}

hint_list_or_day : Model -> Str
hint_list_or_day = |m| {
    listable = List.first(List.keep_if(m.relics, |r| {
        ap = appraise_relic(r, m.demand)
        ask = RocNum.max_u64(10, mul_bps_safe(ap.total_value, 9000))
        fee = RocNum.max_u64(1, mul_bps_safe(ask, listing_fee_bps))
        r.owner == player_acct and !r.in_escrow and player_gold(m) >= fee and (ap.demand_bps >= 11000 or player_gold(m) < deed_fee)
    }))
    match listable {
        Ok(r) => {
            value = appraise_relic(r, m.demand).total_value
            ask = RocNum.max_u64(10, mul_bps_safe(value, 9000))
            bo = RocNum.max_u64(ask + 10, mul_bps_safe(value, 13000))
            "Hint: list ${r.id} ${ask.to_str()} ${bo.to_str()} (appraised ~${value.to_str()}g; sell into demand)."
        }
        Err(_) =>
            if m.day >= season_last_day {
                "Hint: final day! records for score; next after season ends."
            } else {
                "Hint: nextday to shift demand and draw NPC bids."
            }
    }
}

# ---------------------------------------------------------------------------
# Next Market Day: Demand Shift, NPC Competitive Bids & Auto-Listings
# ---------------------------------------------------------------------------

cmd_nextday : Model -> Model
cmd_nextday = |m| {
    next_day = m.day + 1
    rolled = roll_demand_curve(m.rng)
    base = {
        ..m,
        day: next_day,
        rng: rolled.rng,
        demand: rolled.curve,
        clock_ms: m.clock_ms + 1000,
    }
    expired_ids = List.map(List.keep_if(base.auction.listings, |l| l.status == Active and l.ends_at <= next_day), |l| l.id)
    settled = List.fold(expired_ids, base, |acc, lot_id| cmd_settle(acc, lot_id.to_str()))
    after_bids = run_npc_bidding(settled)
    after_lists = ensure_merchant_listings(after_bids)
    bid_note = if List.len(after_bids.events) > List.len(settled.events) { " NPC bids placed!" } else { "" }
    msg = "Day ${next_day.to_str()} dawns! Demand shifted.${bid_note}"
    {
        ..after_lists,
        chat: post_system_chat(after_lists.chat, after_lists.clock_ms + 50, "DAY ${next_day.to_str()}: Demand curve updated."),
        events: append_event(after_lists.events, msg),
        notice: msg,
    }
}

run_npc_bidding : Model -> Model
run_npc_bidding = |m| {
    active_lots = List.keep_if(m.auction.listings, |l| l.status == Active and m.day < l.ends_at)
    List.fold(active_lots, m, |acc, lot| {
        r_step = step_rng(acc.rng)
        bidder = List.get(merchant_accounts, r_step % List.len(merchant_accounts)) ?? "merchant_a"
        if bidder == lot.seller or bidder == lot.high_bidder {
            { ..acc, rng: r_step }
        } else {
            match find_relic(acc.relics, lot.item_id) {
                Err(_) => { ..acc, rng: r_step }
                Ok(relic) => {
                    ap = appraise_relic(relic, acc.demand)
                    cap = mul_bps_safe(ap.total_value, 11000)
                    min_bid = Auction.minimum_next_bid(lot) ?? (lot.start_price + lot.min_increment)
                    if min_bid <= cap and (lot.buyout_price == 0 or min_bid < lot.buyout_price) {
                        match Auction.place_bid(acc.auction, lot.id, bidder, min_bid, acc.day) {
                            Ok(out) => {
                                ev = "${merchant_label(bidder)} bid ${min_bid.to_str()}g on lot #${lot.id.to_str()}."
                                {
                                    ..acc,
                                    rng: r_step,
                                    auction: out.house,
                                    clock_ms: acc.clock_ms + 100,
                                    chat: post_system_chat(acc.chat, acc.clock_ms + 100, "NPC BID: ${bidder} ${min_bid.to_str()}g on #${lot.id.to_str()}"),
                                    events: append_event(acc.events, ev),
                                }
                            }
                            Err(_) => { ..acc, rng: r_step }
                        }
                    } else {
                        { ..acc, rng: r_step }
                    }
                }
            }
        }
    })
}

ensure_merchant_listings : Model -> Model
ensure_merchant_listings = |m| {
    open_count = List.count_if(m.auction.listings, |l| l.status == Active and m.day < l.ends_at)
    if open_count >= 2 {
        m
    } else {
        candidates = List.keep_if(m.relics, |r| is_merchant(r.owner) and !r.in_escrow)
        match List.first(candidates) {
            Err(_) => m
            Ok(r) => {
                ap = appraise_relic(r, m.demand)
                ask = RocNum.max_u64(40, mul_bps_safe(ap.total_value, 7500))
                bo = RocNum.max_u64(ask + 40, mul_bps_safe(ap.total_value, 13000))
                list_relic_internal(m, r.owner, r.id, ask, bo)
            }
        }
    }
}

parse_pos_u64 : Str -> Try(U64, [Invalid])
parse_pos_u64 = |raw| {
    match parse_nonneg_u64(raw) {
        Ok(n) => if n > 0 { Ok(n) } else { Err(Invalid) }
        Err(_) => Err(Invalid)
    }
}

parse_nonneg_u64 : Str -> Try(U64, [Invalid])
parse_nonneg_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        match U64.from_str(raw) {
            Ok(n) => Ok(n)
            Err(_) => Err(Invalid)
        }
    }
}

# ---------------------------------------------------------------------------
# View & Layout (escape-free BBS ASCII, strictly <= 78 cols per line)
# ---------------------------------------------------------------------------

fit_line : Str -> Str
fit_line = |line| {
    bytes = Str.to_utf8(line)
    # Strip any 0x1B ESC byte defensively as well
    clean = List.keep_if(bytes, |b| b != 27)
    clipped = if List.len(clean) > max_view_cols {
        List.sublist(clean, { start: 0, len: max_view_cols })
    } else {
        clean
    }
    match Str.from_utf8(clipped) {
        Ok(s) => s
        Err(_) => ""
    }
}

format_view : List(Str) -> Str
format_view = |lines| Str.join_with(List.map(lines, fit_line), "\n")

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "market" {
        view_market(m)
    } else if m.inspect == "inv" {
        view_inventory(m)
    } else if m.inspect == "provenance" {
        view_provenance(m, m.inspect_arg)
    } else if m.inspect == "graph" {
        view_graph(m)
    } else if m.inspect == "chat" {
        view_chat(m)
    } else if m.inspect == "guild" {
        view_guild(m)
    } else if m.inspect == "audit" {
        view_audit(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| OptionalCap.fallback_on_refused(Unavailable, "{}")

goal_line : Model -> Str
goal_line = |m| {
    worth = player_net_worth(m)
    to_go = if worth >= net_worth_goal { 0 } else { net_worth_goal - worth }
    days_left = if m.day > season_last_day { 0 } else { season_last_day + 1 - m.day }
    if m.phase != "active" {
        "Season ${m.phase} | Worth ${worth.to_str()}g/${net_worth_goal.to_str()}g | Score ${score_of(m).to_str()} | [next] seed ${((m.seed + 1) % 1000000).to_str()} bazaar"
    } else if days_left <= 4 {
        "DANGER ${days_left.to_str()}d left! Goal ${net_worth_goal.to_str()}g by d${season_last_day.to_str()} | Worth ${worth.to_str()}g (${to_go.to_str()}g to go) | Score ${score_of(m).to_str()}"
    } else {
        "Goal ${net_worth_goal.to_str()}g by d${season_last_day.to_str()} | Worth ${worth.to_str()}g (${to_go.to_str()}g to go) | Score ${score_of(m).to_str()} | ${days_left.to_str()}d left"
    }
}

header_lines : Model -> List(Str)
header_lines = |m| {
    c_tag = if Currency.conserved(m.auction.bank) { "OK" } else { "ERR" }
    [
        "=== HEIRLOOM BAZAAR === Day ${m.day.to_str()} | Seed ${m.seed.to_str()} | Ledger [${c_tag}]",
        "GLD ${player_gold(m).to_str()} | Escrow ${escrow_gold(m).to_str()} | Fees ${house_gold(m).to_str()} | Worth ${player_net_worth(m).to_str()}g",
        goal_line(m),
    ]
}

demand_line : DemandCurve -> Str
demand_line = |d| {
    "Dem: wpn=${(d.weapon_bps / 100).to_str()}% arm=${(d.armor_bps / 100).to_str()}% hlm=${(d.helm_bps / 100).to_str()}% rng=${(d.ring_bps / 100).to_str()}% trk=${(d.trinket_bps / 100).to_str()}% tol=${(d.tool_bps / 100).to_str()}%"
}

listing_status_tag : Auction.Status -> Str
listing_status_tag = |st| match st {
    Active => "OPEN"
    Sold => "SOLD"
    Buyout => "BUYOUT"
    ExpiredUnsold => "EXPIRED"
    Cancelled => "CANCEL"
}

view_main : Model -> Str
view_main = |m| {
    active_lines = List.map(List.keep_if(m.auction.listings, |l| l.status == Active), |l| {
        bid_txt = if l.high_bid == 0 {
            "ask ${l.start_price.to_str()}g"
        } else {
            "bid ${l.high_bid.to_str()}g (${merchant_label(l.high_bidder)})"
        }
        "  #${l.id.to_str()} ${l.item_id} by ${merchant_label(l.seller)} | ${bid_txt} bo ${l.buyout_price.to_str()}g d${l.ends_at.to_str()}"
    })
    lot_section = if List.len(active_lines) == 0 {
        ["  (no active auction lots - try 'list' or 'nextday')"]
    } else {
        active_lines
    }
    trade_line = match m.trade {
        NoTrade => "Trade: none"
        Pending(sess) => "Trade #${sess.id.to_str()} [${trade_phase_label(sess.phase)} r${sess.revision.to_str()}]: ${m.trade_memo}"
    }
    lines = List.concat(
        List.concat(header_lines(m), [
            demand_line(m.demand),
            "--- FEATURED AUCTION LOTS ---",
        ]),
        List.concat(lot_section, [
            "Links: ${total_provenance_links(m.relics).to_str()} | Settled: ${m.lots_settled.to_str()} | Trades: ${m.trades_executed.to_str()} | ${trade_line}",
            "> ${m.notice}",
            "[market] [inv] [bid] [list] [trade] [hint] [nextday] [help] [next]",
        ]),
    )
    format_view(lines)
}

view_market : Model -> Str
view_market = |m| {
    l_lines = if List.len(m.auction.listings) == 0 {
        ["  (no listings yet)"]
    } else {
        List.map(m.auction.listings, |l| {
            st = listing_status_tag(l.status)
            "  [${st}] #${l.id.to_str()} ${l.item_id} ${merchant_label(l.seller)} ask=${l.start_price.to_str()} hi=${l.high_bid.to_str()} bo=${l.buyout_price.to_str()} end=d${l.ends_at.to_str()}"
        })
    }
    lines = List.concat(
        List.concat(header_lines(m), [demand_line(m.demand), "--- ALL AUCTION LOTS ---"]),
        List.append(l_lines, "> ${m.notice}"),
    )
    format_view(lines)
}

view_inventory : Model -> Str
view_inventory = |m| {
    owned = List.keep_if(m.relics, |r| r.owner == player_acct)
    r_lines = if List.len(owned) == 0 {
        ["  (no relics owned)"]
    } else {
        List.map(owned, |r| {
            ap = appraise_relic(r, m.demand)
            esc = if r.in_escrow { " [LISTED]" } else { "" }
            "  ${r.id} ${r.def.name} [${slot_label(item_slot_of(r.def))}] val=${ap.total_value.to_str()}g h=${ap.hop_count.to_str()}${esc}"
        })
    }
    bag_info = "--- PLAYER RELICS (${Inventory.used_slots(m.player_inv).to_str()}/${m.player_inv.max_slots.to_str()} slots, wt ${Inventory.bag_weight(m.player_inv).to_str()}/${m.player_inv.max_weight.to_str()}) ---"
    lines = List.concat(
        List.concat(header_lines(m), [bag_info]),
        List.append(r_lines, "Cmd: appraise <id> | provenance <id> | deed <id> <tag> | list <id> <ask>"),
    )
    format_view(lines)
}

view_provenance : Model, Str -> Str
view_provenance = |m, raw_id| {
    match find_relic(m.relics, raw_id) {
        Err(_) => format_view(List.concat(header_lines(m), ["Relic '${raw_id}' not found."]))
        Ok(r) => {
            ap = appraise_relic(r, m.demand)
            deed_txt = if List.len(r.deeds) == 0 { "none" } else { Str.join_with(r.deeds, ",") }
            hop_lines = List.map_with_index(r.hops, |h, idx| {
                "  ${(idx + 1).to_str()}. d${h.day.to_str()} ${h.from_owner}->${h.to_owner} (${h.price.to_str()}g) [${h.event}] ${h.deed}"
            })
            st = r.def.stats
            head = [
                "--- PROVENANCE: ${r.id} ${r.def.name} ---",
                "Origin: ${r.origin_game} | ${rarity_label(r.rarity)} ${slot_label(item_slot_of(r.def))} | Owner: ${r.owner}",
                "Stats: ATK ${st.attack.to_str()} DEF ${st.defense.to_str()} MAG ${st.magic.to_str()} SPD ${st.speed.to_str()} HP ${st.max_hp.to_str()}",
                "Deeds: ${deed_txt}",
                "Appraisal: ${ap.total_value.to_str()}g (lin=${ap.lineage_bps.to_str()}bp deed=${ap.deed_bps.to_str()}bp dem=${ap.demand_bps.to_str()}bp)",
                "Lineage (${ap.hop_count.to_str()} hops, ${ap.distinct_owners.to_str()} owners):",
            ]
            format_view(List.concat(header_lines(m), List.concat(head, hop_lines)))
        }
    }
}

view_graph : Model -> Str
view_graph = |m| {
    triples = graph_triples(m)
    t_lines = List.map(triples, |t| "  (${t.s}, ${t.p}, ${t.o})")
    lines = List.concat(
        List.concat(header_lines(m), ["--- ID-GRAPH TRIPLES (id.heirloom-bazaar/v1) ---"]),
        List.append(t_lines, "Total triples: ${List.len(triples).to_str()} (type 'graph' to close)"),
    )
    format_view(lines)
}

view_chat : Model -> Str
view_chat = |m| {
    m_lines = List.map(m.chat.messages, |msg| {
        "  [${msg.sender}] ${msg.body}"
    })
    lines = List.concat(
        List.concat(header_lines(m), ["--- TRADE FLOOR CHAT (id-social) ---"]),
        List.append(m_lines, "Cmd: say <message> | chat"),
    )
    format_view(lines)
}

view_guild : Model -> Str
view_guild = |m| {
    p_lines = List.map(m.profiles, |p| {
        bal = account_gold(m, p.user_id)
        "  @${p.handle} (${p.display_name}) [${Identity.archetype_label(p.archetype)}] ${bal.to_str()}g"
    })
    g_line = "Guild: ${m.guild.settings.name} (${List.len(m.guild.members).to_str()}/${m.guild.settings.capacity.to_str()} members)"
    lines = List.concat(
        List.concat(header_lines(m), [g_line, "--- COLLECTOR & MERCHANT ROSTER ---"]),
        List.append(p_lines, "Cmd: trade <merchant> <give> <want> | trade buy|sell ..."),
    )
    format_view(lines)
}

view_audit : Model -> Str
view_audit = |m| {
    bank_ok = Currency.conserved(m.auction.bank)
    inv_ok = Inventory.invariants_hold(m.player_inv)
    esc_actual = escrow_gold(m)
    esc_exp = active_escrow_expected(m.auction)
    esc_ok = esc_actual == esc_exp
    uniq_ok = !has_duplicate_relic_ids(m.relics)
    own_ok = all_valid_owners(m.relics)
    supply = Currency.total_supply(m.auction.bank, currency_code) ?? 0
    minted = Currency.total_minted(m.auction.bank, currency_code)
    flag = |b| if b { "PASS" } else { "FAIL" }
    lines = List.concat(header_lines(m), [
        "--- ANTI-CHEAT CONSERVATION AUDIT ---",
        "  [${flag(bank_ok)}] Currency.conserved supply=${supply.to_str()}/${minted.to_str()} GLD",
        "  [${flag(esc_ok)}] Escrow parity actual=${esc_actual.to_str()} expected=${esc_exp.to_str()} GLD",
        "  [${flag(inv_ok)}] Inventory.invariants_hold (${Inventory.used_slots(m.player_inv).to_str()} slots)",
        "  [${flag(uniq_ok)}] Unique heirloom IDs (${List.len(m.relics).to_str()} relics)",
        "  [${flag(own_ok)}] Valid account owners",
        "  Accounts: treas=${account_gold(m, treasury_acct).to_str()} house=${house_gold(m).to_str()} p=${player_gold(m).to_str()}",
        "  Merch: a=${account_gold(m, "merchant_a").to_str()} b=${account_gold(m, "merchant_b").to_str()} c=${account_gold(m, "merchant_c").to_str()}",
        "Ledger entries: ${List.len(m.auction.bank.ledger).to_str()}",
    ])
    format_view(lines)
}

view_help : Model -> Str
view_help = |m| {
    format_view(List.concat(header_lines(m), [
        "--- COMMANDS ---",
        "  mint <name> <slot>      Import heirloom (weapon|armor|helm|ring|...)",
        "  appraise <id>           Inspect bps valuation & multipliers",
        "  list <id> <ask> [bo]    List relic on auction (2% fee, 2-day win)",
        "  bid <lot> <amt>         Place bid with escrow hold & auto-refund",
        "  buyout <lot>            Instant buyout at listed buyout price",
        "  cancel <lot>            Cancel your zero-bid active listing",
        "  settle <lot>            Settle expired listing & transfer relic",
        "  trade <m> <give> <want> Open two-phase swap (merchant_a|b|c)",
        "  trade buy|sell <m> ...  Open gold trade; 'trade lock|modify|cancel'",
        "  accept                  Lock, confirm & execute trade atomically",
        "  provenance <id>         Show full lineage chain & stats",
        "  deed <id> <tag>         Inscribe deed onto owned relic",
        "  hint                    Suggest a concrete profitable/safe move",
        "  next                    After season ends: fresh bazaar, seed+1",
        "  market|inv|chat|say|guild|graph|audit|nextday|seed <n>|records|reset",
    ]))
}

view_legend : Model -> Str
view_legend = |m| {
    format_view(List.concat(header_lines(m), [
        "--- HEIRLOOM BAZAAR LEGEND ---",
        "  Accounts: treasury, house (2%/5% fees), escrow, player, merchant_a/b/c",
        "  Slots   : weapon, armor, helm, ring, trinket, tool",
        "  Pricing : base + stats * lineage(hops/owners) * deeds * demand",
        "  Trades  : Open -> Locked -> Confirmed -> Executed (bait-safe rev)",
        "  Graph   : id.heirloom-bazaar/v1 triples in 'graph' & 'records'",
        "  Goal    : 3000g net worth by day 30; 'hint' advises, 'next' reseeds",
        "  Save    : HB1:<seed>:<count>:<tape> canonical deterministic replay",
    ]))
}

# ---------------------------------------------------------------------------
# Graph Records & JSON Export
# ---------------------------------------------------------------------------

Triple : { s : Str, p : Str, o : Str }

graph_triples : Model -> List(Triple)
graph_triples = |m| {
    player_t = [
        { s: "id.heirloom-bazaar/v1:player", p: "handle", o: "@collector" },
        { s: "id.heirloom-bazaar/v1:player", p: "gold", o: player_gold(m).to_str() },
        { s: "id.heirloom-bazaar/v1:player", p: "net_worth", o: player_net_worth(m).to_str() },
        { s: "id.heirloom-bazaar/v1:player", p: "day", o: m.day.to_str() },
        { s: "id.heirloom-bazaar/v1:player", p: "conserved", o: if Currency.conserved(m.auction.bank) { "true" } else { "false" } },
        { s: "id.heirloom-bazaar/v1:player", p: "lots_settled", o: m.lots_settled.to_str() },
        { s: "id.heirloom-bazaar/v1:player", p: "provenance_links", o: total_provenance_links(m.relics).to_str() },
    ]
    relic_t = List.fold(m.relics, [], |acc, r| {
        ap = appraise_relic(r, m.demand)
        base_r = [
            { s: "id.heirloom-bazaar/v1:relic:${r.id}", p: "name", o: r.def.name },
            { s: "id.heirloom-bazaar/v1:relic:${r.id}", p: "owner", o: r.owner },
            { s: "id.heirloom-bazaar/v1:relic:${r.id}", p: "origin_game", o: r.origin_game },
            { s: "id.heirloom-bazaar/v1:relic:${r.id}", p: "appraised_value", o: ap.total_value.to_str() },
            { s: "id.heirloom-bazaar/v1:relic:${r.id}", p: "hop_count", o: ap.hop_count.to_str() },
        ]
        hop_r = List.map_with_index(r.hops, |h, idx| {
            {
                s: "id.heirloom-bazaar/v1:provenance:${r.id}:${(idx + 1).to_str()}",
                p: "transfer",
                o: "${h.from_owner}->${h.to_owner}@${h.price.to_str()}:${h.event}",
            }
        })
        List.concat(acc, List.concat(base_r, hop_r))
    })
    lot_t = List.map(m.auction.listings, |l| {
        {
            s: "id.heirloom-bazaar/v1:lot:${l.id.to_str()}",
            p: "state",
            o: "${l.item_id}:${listing_status_tag(l.status)}:${l.high_bid.to_str()}",
        }
    })
    guild_t = [
        { s: "id.heirloom-bazaar/v1:guild:bazaar", p: "members", o: List.len(m.guild.members).to_str() },
        { s: "id.heirloom-bazaar/v1:guild:bazaar", p: "name", o: m.guild.settings.name },
    ]
    List.concat(List.concat(player_t, relic_t), List.concat(lot_t, guild_t))
}

score_of : Model -> U64
score_of = |m| player_net_worth(m) + m.lots_settled * 50 + m.trades_executed * 40 + RocNum.min_u64(total_provenance_links(m.relics), 60) * 10

records : Model -> Str
records = |m| {
    pts = score_of(m)
    worth = player_net_worth(m)
    links = total_provenance_links(m.relics)
    conserved = Currency.conserved(m.auction.bank)
    ok_audit = audit_ok(m)
    summary = "Heirloom Bazaar day ${m.day.to_str()}, worth ${worth.to_str()}g, settled ${m.lots_settled.to_str()}, links ${links.to_str()}, score ${pts.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"heirloom-bazaar\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts.to_str()}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${JsonText.quote(t.s)},\"predicate\":${JsonText.quote(t.p)},\"object\":${JsonText.quote(t.o)}}"),
        ",",
    )
    Str.join_with([
        "{\"app_id\":\"heirloom-bazaar\"",
        "\"seed\":${m.seed.to_str()}",
        "\"day\":${m.day.to_str()}",
        "\"gold\":${player_gold(m).to_str()}",
        "\"escrow\":${escrow_gold(m).to_str()}",
        "\"house_fees\":${house_gold(m).to_str()}",
        "\"net_worth\":${worth.to_str()}",
        "\"lots_settled\":${m.lots_settled.to_str()}",
        "\"trades_executed\":${m.trades_executed.to_str()}",
        "\"provenance_links\":${links.to_str()}",
        "\"relic_count\":${List.len(m.relics).to_str()}",
        "\"conserved\":${if conserved { "true" } else { "false" }}",
        "\"audit_ok\":${if ok_audit { "true" } else { "false" }}",
        "\"score\":${pts.to_str()}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (HB1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| CommandLog.write("HB1", m.seed, m.command_log)

restore : Str -> Model
restore = |raw| CommandLog.restore(raw, "HB1", max_command_log, init, |acc, cmd| update(acc, 1, cmd), snapshot)

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.rng == b.rng and
        a.day == b.day and
        a.lots_settled == b.lots_settled and
        a.trades_executed == b.trades_executed and
        player_gold(a) == player_gold(b) and
        escrow_gold(a) == escrow_gold(b) and
        house_gold(a) == house_gold(b)
}

all_lines_ok : Str -> Bool
all_lines_ok = |txt| {
    bytes_ok = !List.any(Str.to_utf8(txt), |b| b == 27)
    lines_ok = List.all(Str.split_on(txt, "\n"), |line| Str.count_utf8_bytes(line) <= max_view_cols)
    bytes_ok and lines_ok
}

# ---------------------------------------------------------------------------
# Unit, Invariant & Integration Expect Tests (42 tests)
# ---------------------------------------------------------------------------

# 1. Initial state invariants: conservation, escrow parity, inventory, social guild, seeded lots.
expect {
    s = init(0)
    audit_ok(s) and
        player_gold(s) == 500 and
        List.len(s.relics) == 6 and
        List.len(s.auction.listings) == 2 and
        List.len(s.guild.members) == 4 and
        List.len(s.profiles) == 4 and
        List.len(s.merchants) == 3
}

# 2. All 7 bank accounts hold exact conserved genesis supply.
expect {
    s = init(0)
    total = account_gold(s, treasury_acct) +
        house_gold(s) +
        escrow_gold(s) +
        player_gold(s) +
        account_gold(s, "merchant_a") +
        account_gold(s, "merchant_b") +
        account_gold(s, "merchant_c")
    total == total_mint_supply and Currency.conserved(s.auction.bank)
}

# 3. Seed normalization wraps mod 1_000_000 and guarantees determinism.
expect {
    init(1000042).seed == 42 and
        same_model(init(77), init(77)) and
        init(1).rng != init(2).rng
}

# 4. In-game `seed <n>` command deterministically resets state to seed n.
expect {
    s = play(init(0), ["mint TestBlade weapon", "seed 123"])
    s.seed == 123 and
        same_model(s, { ..init(123), notice: s.notice }) and
        Str.starts_with(snapshot(s), "HB1:123:0:")
}

# 5. Minting a new relic adds it to player inventory, relic list, and provenance chain.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "mint Sunforged_Spear weapon")
    List.len(s1.relics) == 7 and
        Inventory.count_by_id(s1.player_inv, "r7") == 1 and
        total_provenance_links(s1.relics) == total_provenance_links(s0.relics) + 1 and
        audit_ok(s1)
}

# 6. Minting rejects unknown slot cleanly without mutating state.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "mint BadItem laser")
    List.len(s1.relics) == List.len(s0.relics) and Str.contains(s1.notice, "Unknown slot")
}

# 7. Appraisal scales upward with provenance hops and inscribed deeds.
expect {
    s0 = init(0)
    r_before = find_relic(s0.relics, "r1")
    s1 = update(s0, 1, "deed r1 felled-hydra")
    s2 = update(s1, 1, "deed r1 crossed-abyss")
    r_after = find_relic(s2.relics, "r1")
    match (r_before, r_after) {
        (Ok(a), Ok(b)) => appraise_relic(b, s0.demand).total_value > appraise_relic(a, s0.demand).total_value
        _ => Bool.False
    }
}

# 8. Provenance command displays lineage hops, deeds, and origin game.
expect {
    s = update(init(0), 1, "provenance r1")
    v = view(s)
    Str.contains(v, "Dragonbone Blade") and
        Str.contains(v, "dragon-inn-door") and
        Str.contains(v, "forged-in-redbrook")
}

# 9. Inscribed deed on non-owned relic is rejected cleanly.
expect {
    s = update(init(0), 1, "deed r3 fake-glory")
    Str.contains(s.notice, "only inscribe deeds on relics you own")
}

# 10. Listing an owned relic charges 2% fee to house, locks escrow flag, and conserves bank.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "list r1 150 300")
    match (find_relic(s1.relics, "r1"), Auction.get_listing(s1.auction, 3)) {
        (Ok(r), Ok(l)) =>
            r.in_escrow and
                l.seller == player_acct and
                l.listing_fee_paid == 3 and
                player_gold(s1) == 497 and
                audit_ok(s1)
        _ => Bool.False
    }
}

# 11. Listing rejects zero/negative ask, double-listing, and non-owned relics.
expect {
    s0 = init(0)
    s_zero = update(s0, 1, "list r1 0")
    s_neg = update(s0, 1, "list r1 -50")
    s_other = update(s0, 1, "list r3 100")
    s_ok = update(s0, 1, "list r1 100")
    s_dup = update(s_ok, 1, "list r1 120")
    List.len(s_zero.auction.listings) == 2 and
        List.len(s_neg.auction.listings) == 2 and
        List.len(s_other.auction.listings) == 2 and
        List.len(s_dup.auction.listings) == 3 and
        Str.contains(s_dup.notice, "already listed")
}

# 12. Bidding places funds into escrow and maintains exact escrow parity.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "bid 1 160")
    player_gold(s1) == 340 and escrow_gold(s1) == 160 and audit_ok(s1)
}

# 13. Outbid / raising own bid refunds prior escrow cleanly with conservation.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "bid 1 160")
    s2 = update(s1, 1, "bid 1 200")
    player_gold(s2) == 300 and escrow_gold(s2) == 200 and audit_ok(s2)
}

# 14. Anti-cheat: self-bid on own listing is rejected.
expect {
    s = play(init(0), ["list r1 100 250", "bid 3 120"])
    Str.contains(s.notice, "cannot bid on your own lot") and audit_ok(s)
}

# 15. Anti-cheat: zero, negative, under-minimum, exceeds-buyout, and insufficient-funds bids are rejected.
expect {
    s0 = init(0)
    s_zero = update(s0, 1, "bid 1 0")
    s_neg = update(s0, 1, "bid 1 -20")
    s_low = update(s0, 1, "bid 1 100")
    s_over = update(s0, 1, "bid 1 9999")
    s_hi = list_relic_internal(s0, "merchant_a", "r6", 600, 2000)
    s_poor = update(s_hi, 1, "bid 3 650")
    escrow_gold(s_zero) == 0 and
        escrow_gold(s_neg) == 0 and
        escrow_gold(s_low) == 0 and
        escrow_gold(s_over) == 0 and
        escrow_gold(s_poor) == 0 and
        Str.contains(s_low.notice, "below minimum") and
        Str.contains(s_over.notice, "buyout") and
        Str.contains(s_poor.notice, "Insufficient GLD")
}

# 16. Buyout immediately settles lot, transfers fee & relic, adds provenance hop & deed.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "buyout 1")
    match find_relic(s1.relics, "r3") {
        Ok(r) =>
            r.owner == player_acct and
                !r.in_escrow and
                List.len(r.hops) == 3 and
                List.any(r.deeds, |d| d == "won-grand-auction") and
                s1.lots_settled == 1 and
                player_gold(s1) == 240 and
                audit_ok(s1)
        Err(_) => Bool.False
    }
}

# 17. Anti-cheat: double-settle / bidding after buyout is rejected.
expect {
    s1 = update(init(0), 1, "buyout 1")
    s_settle = update(s1, 1, "settle 1")
    s_bid = update(s1, 1, "bid 1 270")
    Str.contains(s_settle.notice, "already settled") and
        Str.contains(s_bid.notice, "already closed") and
        s_settle.lots_settled == 1
}

# 18. Settling before expiry is rejected cleanly.
expect {
    s = play(init(0), ["bid 1 150", "settle 1"])
    Str.contains(s.notice, "has not ended yet") and s.lots_settled == 0
}

# 19. Settling an expired lot transfers relic to winner, pays 5% fee, and rejects double-settle.
expect {
    s0 = play(init(0), ["bid 1 150", "nextday", "nextday"])
    s1 = update(s0, 1, "settle 1")
    s2 = update(s1, 1, "settle 1")
    match find_relic(s1.relics, "r3") {
        Ok(r) =>
            r.owner == player_acct and
                !r.in_escrow and
                s1.lots_settled >= 1 and
                s2.lots_settled == s1.lots_settled and
                Str.contains(s2.notice, "already settled") and
                audit_ok(s1)
        Err(_) => Bool.False
    }
}

# 20. Cancelling zero-bid own listing releases relic back from escrow; non-owner rejected.
expect {
    s0 = update(init(0), 1, "list r2 80 160")
    s_bad = update(s0, 1, "cancel 1")
    s_ok = update(s0, 1, "cancel 3")
    match find_relic(s_ok.relics, "r2") {
        Ok(r) => !r.in_escrow and Str.contains(s_bad.notice, "Only seller") and audit_ok(s_ok)
        Err(_) => Bool.False
    }
}

# 21. Cancelling a listing with active bids is rejected.
expect {
    s0 = play(init(0), ["list r2 80 160"])
    # Have merchant_a bid directly on lot 3 via Auction to test HasBids guard
    bid_res = Auction.place_bid(s0.auction, 3, "merchant_a", 90, s0.day)
    match bid_res {
        Err(_) => Bool.False
        Ok(out) => {
            s1 = { ..s0, auction: out.house }
            s2 = update(s1, 1, "cancel 3")
            Str.contains(s2.notice, "active bids exist") and audit_ok(s2)
        }
    }
}

# 22. Two-phase atomic trade (buy): Open -> Locked -> Confirmed -> Executed.
expect {
    s0 = update(init(0), 1, "trade buy merchant_c r5 400")
    s1 = update(s0, 1, "trade lock")
    s2 = update(s1, 1, "accept")
    match find_relic(s2.relics, "r5") {
        Ok(r) =>
            r.owner == player_acct and
                player_gold(s2) == 100 and
                account_gold(s2, "merchant_c") == 1000 and
                s2.trades_executed == 1 and
                audit_ok(s2)
        Err(_) => Bool.False
    }
}

# 23. Two-phase trade bait-and-switch defense: `trade modify` resets locks & bumps rev.
expect {
    s0 = update(init(0), 1, "trade buy merchant_c r5 200")
    s1 = update(s0, 1, "trade lock")
    s2 = update(s1, 1, "trade modify 180")
    match (s1.trade, s2.trade) {
        (Pending(a), Pending(b)) =>
            a.phase == Locked and
                b.phase == Open and
                !b.lock_a and
                !b.lock_b and
                b.revision == a.revision + 1
        _ => Bool.False
    }
}

# 24. Two-phase trade sell transfers relic to merchant and gold to player atomically.
expect {
    s = play(init(0), ["trade sell merchant_a r2 150", "accept"])
    match find_relic(s.relics, "r2") {
        Ok(r) =>
            r.owner == "merchant_a" and
                player_gold(s) == 650 and
                s.trades_executed == 1 and
                audit_ok(s)
        Err(_) => Bool.False
    }
}

# 25. Two-phase trade swap exchanges ownership of both relics with provenance hops.
expect {
    s = play(init(0), ["trade merchant_c r1 r5", "accept"])
    match (find_relic(s.relics, "r1"), find_relic(s.relics, "r5")) {
        (Ok(r1), Ok(r5)) =>
            r1.owner == "merchant_c" and
                r5.owner == player_acct and
                List.len(r1.hops) == 3 and
                List.len(r5.hops) == 2 and
                audit_ok(s)
        _ => Bool.False
    }
}

# 26. Merchant declines lowball trade offer below 80% of appraised value.
expect {
    s = play(init(0), ["trade buy merchant_c r5 5", "accept"])
    Str.contains(s.notice, "declines") and s.trades_executed == 0 and player_gold(s) == 500
}

# 27. Cancelling a trade clears active session with zero mutation.
expect {
    s = play(init(0), ["trade buy merchant_c r5 200", "trade cancel"])
    s.trade == NoTrade and player_gold(s) == 500 and audit_ok(s)
}

# 28. Nextday advances day, shifts demand deterministically, and keeps conservation.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "nextday")
    s1.day == 2 and s1.demand != s0.demand and audit_ok(s1)
}

# 29. Trade chat accepts player message and enforces id-social state cleanly.
expect {
    s = update(init(0), 1, "say Looking for mythic helms!")
    Str.contains(view(s), "Looking for mythic helms!") and List.len(s.chat.messages) >= 4
}

# 30. Audit view reports PASS on all conservation, escrow, inventory, and uniqueness checks.
expect {
    s = update(init(0), 1, "audit")
    v = view(s)
    Str.contains(v, "[PASS] Currency.conserved") and
        Str.contains(v, "[PASS] Escrow parity") and
        Str.contains(v, "[PASS] Inventory.invariants_hold") and
        Str.contains(v, "[PASS] Unique heirloom IDs")
}

# 31. Graph view and records emit explicit id.heirloom-bazaar/v1 triples.
expect {
    s = update(init(0), 1, "graph")
    gv = view(s)
    rec = records(s)
    Str.contains(gv, "id.heirloom-bazaar/v1:player") and
        Str.contains(gv, "id.heirloom-bazaar/v1:relic:r1") and
        Str.contains(rec, "id.heirloom-bazaar/v1:provenance:r1:1") and
        Str.contains(rec, "id.heirloom-bazaar/v1:lot:1")
}

# 32. records JSON contains app_result ("result_kind":"score") and all required metrics.
expect {
    rec = records(init(0))
    Str.contains(rec, "\"app_id\":\"heirloom-bazaar\"") and
        Str.contains(rec, "\"result_kind\":\"score\"") and
        Str.contains(rec, "\"conserved\":true") and
        Str.contains(rec, "\"net_worth\":") and
        Str.contains(rec, "\"lots_settled\":0") and
        Str.contains(rec, "\"provenance_links\":") and
        Str.contains(rec, "\"graph_records\":[")
}

# 33. Canonical HB1: snapshot/restore round-trips initial and complex mid-game states.
expect {
    s0 = init(0)
    s1 = play(init(42), ["mint Star_Key tool", "deed r1 apex-run", "list r2 90 180", "bid 1 155", "nextday"])
    Str.starts_with(snapshot(s0), "HB1:0:0:") and
        Str.starts_with(snapshot(s1), "HB1:42:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 34. Malformed HB1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("HB2:0:0:"), init(0)) and
        same_model(restore("HB1:01:0:"), init(0)) and
        same_model(restore("HB1:0:2:nextday"), init(0)) and
        same_model(restore("HB1:0:0:extra"), init(0)) and
        same_model(restore("HB1:1000000:0:"), init(0))
}

# 35. stdio_program toggles JSON records on "records" and restores view on next command.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS")
}

# 36. Every view mode is 0x1B-free and strictly <= 78 columns per line; layout matches view.
expect {
    s0 = init(0)
    views = [
        view(s0),
        view(update(s0, 1, "market")),
        view(update(s0, 1, "inv")),
        view(update(s0, 1, "provenance r1")),
        view(update(s0, 1, "graph")),
        view(update(s0, 1, "chat")),
        view(update(s0, 1, "guild")),
        view(update(s0, 1, "audit")),
        view(update(s0, 1, "help")),
        view(update(s0, 1, "legend")),
    ]
    List.all(views, all_lines_ok) and
        layout(s0, 78, 24) == view(s0) and
        Str.starts_with(wants(s0), "{")
}

# 37. Quarter-test regressions: mint/deed charge fees, expired lots
# auto-settle at dawn, season ends in a loss after the last day.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "mint Sunforged_Spear weapon")
    s2 = update(s0, 1, "deed r1 felled-hydra")
    player_gold(s1) < player_gold(s0) and player_gold(s2) == player_gold(s0) - deed_fee and
        audit_ok(s1) and audit_ok(s2)
}
expect {
    s = play(init(0), ["bid 1 150", "nextday", "nextday"])
    match find_relic(s.relics, "r3") {
        Ok(r) => r.owner == player_acct and s.lots_settled >= 1 and audit_ok(s)
        Err(_) => Bool.False
    }
}
expect {
    s = play(init(0), List.repeat("nextday", 31))
    s.phase == "lost" and Str.contains(update(s, 1, "mint X weapon").notice, "Season over")
}

# 38. Hint is notice-only (records/day/rng/gold/relics unchanged), is logged
# for exact snapshot replay, names a valid concrete move, and the main view
# carries the button row plus live goal/score line within 78 cols.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "hint")
    s2 = update(s1, 1, "deed r1 glory-2")
    records(s1) == records(s0) and
        s1.day == s0.day and
        s1.rng == s0.rng and
        player_gold(s1) == player_gold(s0) and
        List.len(s1.relics) == List.len(s0.relics) and
        Str.contains(s1.notice, "Hint: deed r1 glory-2") and
        player_gold(s2) == player_gold(s0) - deed_fee and
        same_model(restore(snapshot(s1)), s1) and
        Str.contains(view(s0), "[market] [inv] [bid] [list] [trade] [hint]") and
        Str.contains(view(s0), "[nextday] [help] [next]") and
        Str.contains(view(s0), "Goal 3000g by d30") and
        Str.contains(view(s0), "Score ") and
        all_lines_ok(view(s1))
}

# 39. Next after a lost season starts a fresh seed+1 bazaar on a new tape
# (wrapping past 999999); while active it only explains, logged for replay.
expect {
    lost = play(init(41), List.repeat("nextday", 31))
    fresh = update(lost, 1, "next")
    wrapped = update({ ..lost, seed: 999999 }, 1, "next")
    active_next = update(init(41), 1, "next")
    lost.phase == "lost" and
        fresh.seed == 42 and
        fresh.day == 1 and
        fresh.phase == "active" and
        List.len(fresh.command_log) == 0 and
        Str.contains(fresh.notice, "New bazaar! Seed 42") and
        restore(snapshot(fresh)).seed == 42 and
        restore(snapshot(fresh)).day == 1 and
        restore(snapshot(fresh)).phase == "active" and
        wrapped.seed == 0 and
        active_next.seed == 41 and
        active_next.day == 1 and
        Str.contains(active_next.notice, "still active") and
        same_model(restore(snapshot(active_next)), active_next)
}

# 40. Danger warning appears in the final 4 days; terminal view/hint point
# at 'next' with the coming seed, all within 78 cols.
expect {
    danger = play(init(0), List.repeat("nextday", 26))
    lost = play(init(0), List.repeat("nextday", 31))
    danger.day == 27 and
        danger.phase == "active" and
        Str.contains(view(danger), "DANGER 4d left!") and
        Str.contains(view(lost), "Season lost") and
        Str.contains(view(lost), "[next] seed 1 bazaar") and
        Str.contains(update(lost, 1, "hint").notice, "Hint: next for a fresh bazaar (seed 1)") and
        all_lines_ok(view(danger)) and
        all_lines_ok(view(lost))
}
