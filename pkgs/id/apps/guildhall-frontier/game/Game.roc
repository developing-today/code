import lib.RocText
import lib.RocJson
import rpg.Health
import rpg.Inventory
import rpg.Npc
import rpg.Quest
import rpg.Combat
import econ.Currency
import econ.Trade
import econ.Auction
import social.Identity
import social.Chat
import social.Group

## Guildhall Frontier — Online multiplayer Sandbox RPG showcase combining
## id-rpg-core (Health, Inventory, Npc, Quest, Combat),
## id-economy (Currency, Trade, Auction), and
## id-social (Identity, Chat, Group).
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
        update: |m, line| {
            if ascii_lower_str(trim_str(line)) == "records" {
                { ..m, show_records: Bool.True }
            } else {
                next = update(m, 1, line)
                { ..next, show_records: Bool.False }
            }
        },
        view: |m| if m.show_records { records(m) } else { view(m) },
    }
}

# --- Core Data Model ---

PlayerState : {
    seat : U64,
    profile : Identity.Profile,
    zone : Str,
    health : Health.State,
    inventory : Inventory.State,
    journal : Quest.Journal,
    wins : U64,
    losses : U64,
    boss_damage : U64,
    trades_completed : U64,
    auctions_won : U64,
}

EscrowedItem : {
    listing_id : U64,
    item_id : Str,
    qty : U64,
    recipient : Str,
}

HistoryEntry : {
    seat : U64,
    cmd : Str,
}

TeamReport : {
    rounds : U64,
    status : Str,
    alpha_alive : U64,
    beta_alive : U64,
    actions : U64,
}

Model : {
    seed : U64,
    tick : U64,
    clock_ms : U64,
    players : List(PlayerState),
    npcs : List(Npc.State),
    auction : Auction.House,
    escrowed_items : List(EscrowedItem),
    trades : List(Trade.Session),
    next_trade_id : U64,
    boss : Combat.BossFight,
    boss_defeats : U64,
    duel : [None, Active(Combat.DuelState)],
    duel_stake : U64,
    last_team_battle : [None, Report(TeamReport)],
    groups : List(Group.State),
    chat : Chat.State,
    notice : Str,
    history : List(HistoryEntry),
    show_records : Bool,
    # Campaign meta: hint debt, mercy (loss easing), win streak
    # (escalation), wipe/lifetime-defeat counters. These survive
    # restart/next/quit and are rebuilt by snapshot replay; meta_locked
    # suppresses accrual while replaying a legacy GF1 snapshot so old
    # saves restore with their original (debt-free, un-eased) semantics.
    hint_debt : U64,
    mercy : U64,
    streak : U64,
    wipes : U64,
    lifetime_defeats : U64,
    meta_locked : Bool,
}

# --- World Constants ---

gold_code : Str
gold_code = "GOLD"

gems_code : Str
gems_code = "GEMS"

shards_code : Str
shards_code = "SHARDS"

fee_account : Str
fee_account = "ah_fees"

escrow_account : Str
escrow_account = "ah_escrow"

treasury_account : Str
treasury_account = "treasury"

zone_town : Str
zone_town = "town-square"

zone_market : Str
zone_market = "market-exchange"

zone_arena : Str
zone_arena = "arena"

zone_woods : Str
zone_woods = "whispering-woods"

zone_citadel : Str
zone_citadel = "citadel-gate"

all_zones : List(Str)
all_zones = [zone_town, zone_market, zone_arena, zone_woods, zone_citadel]

zone_label : Str -> Str
zone_label = |slug| match slug {
    "town-square" => "Town Square"
    "market-exchange" => "Market Exchange"
    "arena" => "Arena"
    "whispering-woods" => "Whispering Woods"
    "citadel-gate" => "Citadel Gate"
    other => other
}

parse_zone : Str -> Try(Str, [UnknownZone])
parse_zone = |raw| {
    key = ascii_lower_str(trim_str(raw))
    match key {
        "town-square" => Ok(zone_town)
        "town" => Ok(zone_town)
        "square" => Ok(zone_town)
        "market-exchange" => Ok(zone_market)
        "market" => Ok(zone_market)
        "exchange" => Ok(zone_market)
        "arena" => Ok(zone_arena)
        "whispering-woods" => Ok(zone_woods)
        "woods" => Ok(zone_woods)
        "citadel-gate" => Ok(zone_citadel)
        "citadel" => Ok(zone_citadel)
        "gate" => Ok(zone_citadel)
        _ => Err(UnknownZone)
    }
}

parse_slot : Str -> Try(Inventory.Slot, [UnknownSlot])
parse_slot = |raw| match ascii_lower_str(trim_str(raw)) {
    "weapon" => Ok(Weapon)
    "armor" => Ok(Armor)
    "helm" => Ok(Helm)
    "ring" => Ok(Ring)
    "trinket" => Ok(Trinket)
    "tool" => Ok(Tool)
    _ => Err(UnknownSlot)
}

slot_label : Inventory.Slot -> Str
slot_label = |slot| match slot {
    Weapon => "weapon"
    Armor => "armor"
    Helm => "helm"
    Ring => "ring"
    Trinket => "trinket"
    Tool => "tool"
}

# --- Item Catalog ---

make_item : Str, Str, U64, U64, Bool, [None, Equip(Inventory.Slot)], Inventory.Stats, U64, List(Str) -> Inventory.ItemDef
make_item = |id, name, weight, max_stack, unique, slot, stats, max_durability, tags| {
    id,
    name,
    weight,
    max_stack,
    unique,
    slot,
    stats,
    max_durability,
    tags,
}

z_stats : Inventory.Stats
z_stats = Inventory.zero_stats

item_catalog : List(Inventory.ItemDef)
item_catalog = [
    make_item("iron_sword", "Iron Sword", 4, 1, Bool.False, Equip(Weapon), { ..z_stats, attack: 8 }, 100, ["weapon", "melee"]),
    make_item("runeblade", "Runeblade", 5, 1, Bool.True, Equip(Weapon), { ..z_stats, attack: 18, magic: 6 }, 120, ["weapon", "rare", "melee"]),
    make_item("oak_bow", "Oak Bow", 3, 1, Bool.False, Equip(Weapon), { ..z_stats, attack: 10, speed: 4 }, 90, ["weapon", "ranged"]),
    make_item("sage_staff", "Sage Staff", 3, 1, Bool.False, Equip(Weapon), { ..z_stats, attack: 6, magic: 14 }, 80, ["weapon", "magic"]),
    make_item("leather_vest", "Leather Vest", 5, 1, Bool.False, Equip(Armor), { ..z_stats, defense: 5, max_hp: 10 }, 100, ["armor", "light"]),
    make_item("steel_plate", "Steel Plate", 10, 1, Bool.False, Equip(Armor), { ..z_stats, defense: 12, max_hp: 25 }, 150, ["armor", "heavy"]),
    make_item("iron_helm", "Iron Helm", 3, 1, Bool.False, Equip(Helm), { ..z_stats, defense: 4 }, 80, ["helm", "armor"]),
    make_item("signet_ring", "Signet Ring", 1, 1, Bool.False, Equip(Ring), { ..z_stats, attack: 2, defense: 2, magic: 2 }, 0, ["ring", "jewelry"]),
    make_item("amber_charm", "Amber Charm", 1, 1, Bool.False, Equip(Trinket), { ..z_stats, speed: 3, max_hp: 10 }, 0, ["trinket", "rare"]),
    make_item("miner_pick", "Miner Pick", 4, 1, Bool.False, Equip(Tool), { ..z_stats, attack: 3 }, 60, ["tool"]),
    make_item("health_potion", "Health Potion", 1, 10, Bool.False, None, z_stats, 0, ["consumable", "potion"]),
    make_item("relic_shard", "Relic Shard", 1, 20, Bool.False, None, z_stats, 0, ["material", "rare", "relic"]),
    make_item("colossus_core", "Colossus Core", 3, 5, Bool.False, None, z_stats, 0, ["boss-loot", "rare", "relic"]),
]

lookup_item : Str -> Try(Inventory.ItemDef, [ItemNotFound])
lookup_item = |raw_id| {
    id = ascii_lower_str(trim_str(raw_id))
    match List.find_first(item_catalog, |def| def.id == id) {
        Ok(def) => Ok(def)
        Err(_) => Err(ItemNotFound)
    }
}

# --- Economy Initialization ---

init_bank : Currency.Bank
init_bank = {
    b0 = Currency.empty
    b1 = Currency.register_currency(b0, { code: gold_code, decimals: 0, symbol: "" }) ?? b0
    b2 = Currency.register_currency(b1, { code: gems_code, decimals: 0, symbol: "" }) ?? b1
    b3 = Currency.register_currency(b2, { code: shards_code, decimals: 2, symbol: "" }) ?? b2
    b4 = Currency.mint(b3, gold_code, treasury_account, 100000, "genesis:treasury") ?? b3
    b5 = Currency.mint(b4, gems_code, treasury_account, 1000, "genesis:gems") ?? b4
    Currency.mint(b5, shards_code, treasury_account, 50000, "genesis:shards") ?? b5
}

init_auction : Auction.House
init_auction = {
    fees : Auction.FeeConfig
    fees = {
        listing_fee_bps: 100,
        sale_fee_bps: 500,
        fee_account,
        escrow_account,
    }
    Auction.new_house(init_bank, fees) ?? {
        bank: init_bank,
        fees,
        listings: [],
        next_id: 1,
    }
}

# --- Quest DAG ---

quest_defs : List(Quest.QuestDef)
quest_defs = [
    {
        id: "frontier_welcome",
        title: "Welcome to the Frontier",
        storyline: "guild_charter",
        prerequisites: [],
        fails_if_completed: [],
        objectives: [
            { id: "talk_herald", kind: Talk("herald"), required: 1, progress: 0, optional: Bool.False },
            { id: "visit_market", kind: Reach(zone_market), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: {
            xp: 100,
            gold: 100,
            items: [{ item_id: "health_potion", quantity: 1 }],
            reputation: [{ npc_id: "herald", delta: 10 }],
            unlock_flags: ["registered_citizen"],
        },
        next_quests: ["woods_patrol", "market_license"],
    },
    {
        id: "woods_patrol",
        title: "Whispering Woods Patrol",
        storyline: "citadel_arc",
        prerequisites: ["frontier_welcome"],
        fails_if_completed: [],
        objectives: [
            { id: "visit_woods", kind: Reach(zone_woods), required: 1, progress: 0, optional: Bool.False },
            { id: "talk_scout", kind: Talk("scout"), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: {
            xp: 150,
            gold: 150,
            items: [{ item_id: "relic_shard", quantity: 1 }],
            reputation: [{ npc_id: "scout", delta: 15 }],
            unlock_flags: ["woods_cleared"],
        },
        next_quests: ["slay_colossus"],
    },
    {
        id: "market_license",
        title: "Guild Trader Charter",
        storyline: "guild_charter",
        prerequisites: ["frontier_welcome"],
        fails_if_completed: [],
        objectives: [
            { id: "talk_broker", kind: Talk("broker"), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: {
            xp: 120,
            gold: 120,
            items: [{ item_id: "signet_ring", quantity: 1 }],
            reputation: [{ npc_id: "broker", delta: 15 }],
            unlock_flags: ["trader_charter"],
        },
        next_quests: [],
    },
    {
        id: "slay_colossus",
        title: "Topple the Ashen Colossus",
        storyline: "citadel_arc",
        prerequisites: ["woods_patrol"],
        fails_if_completed: [],
        objectives: [
            { id: "visit_citadel", kind: Reach(zone_citadel), required: 1, progress: 0, optional: Bool.False },
            { id: "defeat_colossus", kind: Defeat("colossus"), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: {
            xp: 500,
            gold: 400,
            items: [{ item_id: "colossus_core", quantity: 1 }],
            reputation: [{ npc_id: "warden", delta: 25 }],
            unlock_flags: ["colossus_slain"],
        },
        next_quests: [],
    },
]

init_journal : Quest.Journal
init_journal = Quest.new_journal(quest_defs) ?? { entries: [], total_xp: 0, total_gold: 0, flags: [] }

# --- NPCs ---

default_cond : Npc.Condition
default_cond = Npc.default_condition

init_npcs : List(Npc.State)
init_npcs = [
    Npc.new(
        {
            id: "herald",
            name: "Herald Lyra",
            default_location: zone_town,
            cycle_len: 20,
            schedule: [
                { start_tick: 0, end_tick: 15, location: zone_town, activity: "welcoming" },
                { start_tick: 15, end_tick: 20, location: zone_market, activity: "proclaiming" },
            ],
            dialogues: [
                {
                    id: "herald_welcome",
                    text: "Welcome to Guildhall Frontier! Accept 'frontier_welcome' and visit the Market Exchange.",
                    priority: 1,
                    condition: default_cond,
                },
                {
                    id: "herald_hero",
                    text: "Songs echo of your victory over the Ashen Colossus!",
                    priority: 10,
                    condition: { ..default_cond, required_flags: ["colossus_slain"] },
                },
            ],
            vendor_stock: [],
            quest_hooks: [
                { quest_id: "frontier_welcome", role: Both, min_reputation: -100, required_flags: [] },
            ],
        },
        0,
    ),
    Npc.new(
        {
            id: "quartermaster",
            name: "Quartermaster Bram",
            default_location: zone_town,
            cycle_len: 24,
            schedule: [{ start_tick: 0, end_tick: 24, location: zone_town, activity: "outfitting" }],
            dialogues: [
                {
                    id: "qm_greet",
                    text: "Steel, leather, and potions—buy what you need before the Citadel Gate.",
                    priority: 1,
                    condition: default_cond,
                },
            ],
            vendor_stock: [
                { item_id: "iron_sword", price: 80, stock: 10, min_reputation: -100 },
                { item_id: "leather_vest", price: 70, stock: 10, min_reputation: -100 },
                { item_id: "iron_helm", price: 45, stock: 10, min_reputation: -100 },
                { item_id: "health_potion", price: 25, stock: 25, min_reputation: -100 },
                { item_id: "miner_pick", price: 40, stock: 8, min_reputation: -100 },
                { item_id: "signet_ring", price: 90, stock: 5, min_reputation: -100 },
            ],
            quest_hooks: [],
        },
        10,
    ),
    Npc.new(
        {
            id: "broker",
            name: "Broker Vex",
            default_location: zone_market,
            cycle_len: 24,
            schedule: [{ start_tick: 0, end_tick: 24, location: zone_market, activity: "brokering" }],
            dialogues: [
                {
                    id: "broker_greet",
                    text: "Every trade uses two-phase atomic escrow. Changing an offer resets both locks!",
                    priority: 1,
                    condition: default_cond,
                },
            ],
            vendor_stock: [
                { item_id: "runeblade", price: 260, stock: 4, min_reputation: -100 },
                { item_id: "amber_charm", price: 110, stock: 6, min_reputation: -100 },
                { item_id: "relic_shard", price: 60, stock: 12, min_reputation: -100 },
            ],
            quest_hooks: [
                { quest_id: "market_license", role: Both, min_reputation: -100, required_flags: [] },
            ],
        },
        5,
    ),
    Npc.new(
        {
            id: "scout",
            name: "Scout Rowan",
            default_location: zone_woods,
            cycle_len: 24,
            schedule: [{ start_tick: 0, end_tick: 24, location: zone_woods, activity: "scouting" }],
            dialogues: [
                {
                    id: "scout_greet",
                    text: "Tracks lead north to the Citadel Gate. Rally a guild before facing the Colossus.",
                    priority: 1,
                    condition: default_cond,
                },
            ],
            vendor_stock: [],
            quest_hooks: [
                { quest_id: "woods_patrol", role: Both, min_reputation: -100, required_flags: [] },
            ],
        },
        5,
    ),
    Npc.new(
        {
            id: "warden",
            name: "Warden Thalia",
            default_location: zone_citadel,
            cycle_len: 24,
            schedule: [{ start_tick: 0, end_tick: 24, location: zone_citadel, activity: "guarding" }],
            dialogues: [
                {
                    id: "warden_warn",
                    text: "The Ashen Colossus guards the gate. Strike together with 'boss attack'!",
                    priority: 1,
                    condition: default_cond,
                },
                {
                    id: "warden_thanks",
                    text: "The gate stands open thanks to your bravery.",
                    priority: 10,
                    condition: { ..default_cond, required_flags: ["colossus_slain"] },
                },
            ],
            vendor_stock: [],
            quest_hooks: [
                { quest_id: "slay_colossus", role: Both, min_reputation: -100, required_flags: [] },
            ],
        },
        10,
    ),
    Npc.new(
        {
            id: "master",
            name: "Arena Master Kael",
            default_location: zone_arena,
            cycle_len: 24,
            schedule: [{ start_tick: 0, end_tick: 24, location: zone_arena, activity: "officiating" }],
            dialogues: [
                {
                    id: "master_greet",
                    text: "Challenge rivals with 'duel challenge <handle> [stake]' or test squads with 'team battle'.",
                    priority: 1,
                    condition: default_cond,
                },
            ],
            vendor_stock: [
                { item_id: "oak_bow", price: 110, stock: 6, min_reputation: -100 },
                { item_id: "sage_staff", price: 130, stock: 6, min_reputation: -100 },
                { item_id: "steel_plate", price: 180, stock: 4, min_reputation: -100 },
            ],
            quest_hooks: [],
        },
        10,
    ),
]

# --- Combat Factories ---

make_health : U64, U64, U64 -> Health.State
make_health = |max_hp, max_shield, max_lives| match Health.new({ max_hp, max_shield, max_lives, max_mana: 60, max_stamina: 80 }) {
    Ok(h) => h
    Err(_) => {
        hp: if max_hp == 0 { 1 } else { max_hp },
        max_hp: if max_hp == 0 { 1 } else { max_hp },
        shield: max_shield,
        max_shield,
        lives: if max_lives == 0 { 1 } else { max_lives },
        max_lives: if max_lives == 0 { 1 } else { max_lives },
        mana: 60,
        max_mana: 60,
        stamina: 80,
        max_stamina: 80,
        invuln_frames: 0,
        alive: Bool.True,
        effects: [],
    }
}

vanguard_ally : Combat.Combatant
vanguard_ally = {
    id: "vanguard",
    name: "Guild Vanguard",
    health: make_health(160, 20, 1),
    attack: 30,
    defense: 6,
    speed: 12,
    target_priority: Frontline,
}

raider_squad : List(Combat.Combatant)
raider_squad = [
    { id: "raider_brute", name: "Iron Brute", health: make_health(95, 10, 1), attack: 20, defense: 6, speed: 8, target_priority: Frontline },
    { id: "raider_archer", name: "Ash Archer", health: make_health(70, 0, 1), attack: 22, defense: 4, speed: 14, target_priority: LowestHp },
]

init_boss : U64, U64 -> Combat.BossFight
init_boss = |seed, tier| init_boss_scaled(seed, tier, 0, 0)

# Mercy eases a retry after a wipe (less HP/shield/attack/defense, later
# enrage); a win streak escalates the next tier (more attack). Tier
# scaling itself is unchanged, so a first attempt is the legacy fight.
init_boss_scaled : U64, U64, U64, U64 -> Combat.BossFight
init_boss_scaled = |seed, tier, mercy, streak| {
    bonus = if tier == 0 { 0 } else { tier - 1 }
    ease_hp = capped_u64(mercy, 3) * 15
    ease_atk = capped_u64(mercy, 3) * 2
    ease_def = capped_u64(mercy, 3)
    ease_shield = capped_u64(mercy, 3) * 5
    boss_unit : Combat.Combatant
    boss_unit = {
        id: "colossus",
        name: if tier <= 1 { "Ashen Colossus" } else { "Ashen Colossus (Tier ${U64.to_str(tier)})" },
        health: make_health(220 + bonus * 90 - ease_hp, 30 + bonus * 10 - ease_shield, 1),
        attack: 28 + bonus * 6 + capped_u64(streak, 10) * 2 - ease_atk,
        defense: 5 + bonus - ease_def,
        speed: 9,
        target_priority: Frontline,
    }
    phases : List(Combat.BossPhase)
    phases = [
        { phase_index: 1, name: "Ashen Shell", hp_threshold_pct: 100, attack_bonus_pct: 0, defense_bonus: 2 + bonus - ease_def },
        { phase_index: 2, name: "Molten Core", hp_threshold_pct: 66, attack_bonus_pct: 25, defense_bonus: 4 + bonus - ease_def },
        { phase_index: 3, name: "Cataclysmic Surge", hp_threshold_pct: 33, attack_bonus_pct: 50, defense_bonus: 6 + bonus - ease_def },
    ]
    loot : List(Combat.LootDrop)
    loot = [
        { item_id: "colossus_core", min_qty: 1, max_qty: 2, drop_chance_pct: 100 },
        { item_id: "relic_shard", min_qty: 2, max_qty: 4, drop_chance_pct: 100 },
        { item_id: "runeblade", min_qty: 1, max_qty: 1, drop_chance_pct: 35 },
    ]
    # Enrage tightens every tier (12,11,10,... floor 7): escalation is
    # not just bigger stats, later tiers also give fewer safe rounds.
    enrage = (if tier >= 6 { 7 } else if tier == 0 { 12 } else { 13 - tier }) + capped_u64(mercy, 3) * 2
    match Combat.init_boss_fight(boss_unit, [vanguard_ally], phases, enrage, loot, seed) {
        Ok(fight) => fight
        Err(_) => {
            boss: boss_unit,
            party: [vanguard_ally],
            phases,
            current_phase: 1,
            enrage_tick: enrage,
            enraged: Bool.False,
            tick: 0,
            telegraph: None,
            loot_table: loot,
            dropped_loot: [],
            seed: 42,
            status: Active,
            phase_transitions: 0,
        }
    }
}

player_to_combatant : PlayerState -> Combat.Combatant
player_to_combatant = |p| {
    gear = Inventory.total_stats(p.inventory)
    base_atk = 14 + p.profile.stats.might * 2 + p.profile.stats.intellect
    base_def = 4 + p.profile.stats.resolve
    base_spd = 6 + p.profile.stats.agility
    atk = apply_i64_bonus(base_atk, gear.attack)
    def = apply_i64_bonus(base_def, gear.defense)
    spd = apply_i64_bonus(base_spd, gear.speed)
    {
        id: p.profile.handle,
        name: p.profile.display_name,
        health: p.health,
        attack: atk,
        defense: def,
        speed: spd,
        target_priority: LowestHp,
    }
}

# --- Initialization ---

init : U64 -> Model
init = |seed| {
    norm_seed = seed % 1000000
    {
        seed: norm_seed,
        tick: 1,
        clock_ms: 1000,
        players: [],
        npcs: init_npcs,
        auction: init_auction,
        escrowed_items: [],
        trades: [],
        next_trade_id: 1,
        boss: init_boss(norm_seed + 1337, 1),
        boss_defeats: 0,
        duel: None,
        duel_stake: 0,
        last_team_battle: None,
        groups: [],
        chat: Chat.empty(50, { window_ms: 5000, max_messages: 5 }),
        notice: "Welcome to Guildhall Frontier! Solo is supported: the Guild Vanguard fights beside a lone adventurer. Run: register <handle> <class> (warrior|ranger|mage|rogue|cleric|artificer). Detailed hint costs SCORE debt; the GOAL line is free.",
        history: [],
        show_records: Bool.False,
        hint_debt: 0,
        mercy: 0,
        streak: 0,
        wipes: 0,
        lifetime_defeats: 0,
        meta_locked: Bool.False,
    }
}

# --- Update & Command Dispatcher ---

update : Model, U64, Str -> Model
update = |m, seat, raw_line| {
    # Aliases are canonicalised BEFORE the command is recorded, so the
    # snapshot history only ever holds canonical commands and replaying a
    # snapshot reproduces the exact same history (and model).
    line = canonical_cmd(trim_str(raw_line))
    tokens = split_words(line)
    cmd = ascii_lower_str(List.get(tokens, 0) ?? "")
    args = List.drop_first(tokens, 1)
    junk = junk_error(cmd, args)
    if junk != "" {
        # Junk/arity errors are zero-change: no history entry, no clock
        # advance, no gameplay mutation - only the ERROR notice differs.
        { ..m, notice: junk }
    } else {
    recorded = { ..m, clock_ms: m.clock_ms + 1200, history: List.append(m.history, { seat, cmd: line }) }
    match cmd {
        "register" => cmd_register(recorded, seat, args)
        "travel" => cmd_travel(recorded, seat, args)
        "talk" => cmd_talk(recorded, seat, args)
        "buy" => cmd_buy(recorded, seat, args)
        "quest" => cmd_quest(recorded, seat, args)
        "quests" => cmd_quest(recorded, seat, ["list"])
        "inv" => cmd_inv(recorded, seat)
        "use" => cmd_use(recorded, seat, args)
        "equip" => cmd_equip(recorded, seat, args)
        "unequip" => cmd_unequip(recorded, seat, args)
        "trade" => cmd_trade(recorded, seat, args)
        "ah" => cmd_ah(recorded, seat, args)
        "boss" => cmd_boss(recorded, seat, args)
        "duel" => cmd_duel(recorded, seat, args)
        "team" => cmd_team(recorded, seat, args)
        "guild" => cmd_group(recorded, seat, Guild, args)
        "party" => cmd_group(recorded, seat, Party, args)
        "say" => cmd_say(recorded, seat, args)
        "dm" => cmd_dm(recorded, seat, args)
        "chat" => cmd_chat_view(recorded, seat, args)
        "tick" => cmd_tick(recorded, seat, args)
        "status" => cmd_status(recorded, seat)
        "hint" => cmd_hint(recorded, seat)
        "next" => cmd_next(recorded, seat)
        "restart" => cmd_restart(recorded, seat)
        "quit" => cmd_quit(recorded, seat)
        "who" => cmd_who(recorded)
        "help" => { ..recorded, notice: help_text }
        _ => { ..recorded, notice: "Unknown command '${cmd}'. Try: help" }
    }
    }
}

# --- Command Aliases (canonicalised before history recording) ---

canonical_cmd : Str -> Str
canonical_cmd = |line| {
    tokens = split_words(line)
    cmd = ascii_lower_str(List.get(tokens, 0) ?? "")
    args = List.drop_first(tokens, 1)
    rest = if List.len(args) == 0 { "" } else { " ${Str.join_with(args, " ")}" }
    # Zero-argument aliases only fire with no arguments: "atk junk" is
    # rejected as unknown instead of silently attacking, likewise
    # "reset junk" must never restart the world.
    no_args = List.len(args) == 0
    match cmd {
        "" => ""
        "exit" => if no_args { "quit" } else { line }
        "leave" => if no_args { "quit" } else { line }
        "reset" => if no_args { "restart" } else { line }
        "retry" => if no_args { "next" } else { line }
        "continue" => if no_args { "next" } else { line }
        "flee" => if no_args { "travel town-square" } else { line }
        "bag" => if no_args { "inv" } else { line }
        "h" => if no_args { "help" } else { line }
        "?" => if no_args { "help" } else { line }
        "look" => if no_args { "status" } else { line }
        "s" => if no_args { "status" } else { line }
        "i" => if no_args { "inv" } else { line }
        "inventory" => if no_args { "inv" } else { line }
        "quests" => if no_args { "quest list" } else { line }
        "q" => if no_args { "quest list" } else { "quest${rest}" }
        "go" => "travel${rest}"
        "atk" => if no_args { "boss attack" } else { line }
        "attack" => if no_args { "boss attack" } else { line }
        "fight" => if no_args { "boss attack" } else { line }
        "heal" => if no_args { "use health_potion" } else { line }
        "potion" => if no_args { "use health_potion" } else { line }
        "n" => if no_args { "next" } else { line }
        _ => {
            # Canonicalise command (and subcommand) case in the recorded
            # history so "BOSS Attack" / "Quest LIST" replay identically;
            # argument case (handles, chat, guild names) is preserved.
            sub_cmds = ["boss", "duel", "trade", "ah", "quest", "guild", "party", "team"]
            if List.any(sub_cmds, |c| c == cmd) and List.len(args) > 0 {
                tail = List.drop_first(args, 1)
                tail_str = if List.len(tail) == 0 { "" } else { " ${Str.join_with(tail, " ")}" }
                "${cmd} ${ascii_lower_str(List.get(args, 0) ?? "")}${tail_str}"
            } else {
                "${cmd}${rest}"
            }
        }
    }
}

# Exact-arity validation: extra or missing arguments are rejected with a
# notice and no state change, instead of being silently ignored (so
# "restart junk", "boss attack junk", "duel accept junk" do nothing).
# Free-form tails (say/dm/guild create/travel zone words) stay open.
bad_arity : Str, List(Str) -> Bool
bad_arity = |cmd, args| {
    n = List.len(args)
    sub = ascii_lower_str(List.get(args, 0) ?? "")
    sub2 = ascii_lower_str(List.get(args, 1) ?? "")
    match cmd {
        "hint" => n != 0
        "next" => n != 0
        "restart" => n != 0
        "quit" => n != 0
        "travel" => n == 0
        "say" => n < 2
        "dm" => n < 2
        "status" => n != 0
        "who" => n != 0
        "help" => n != 0
        "inv" => n != 0
        "register" => n < 1 or n > 2
        "talk" => n != 1
        "buy" => n < 1 or n > 2
        "use" => n != 1
        "equip" => n != 1
        "unequip" => n != 1
        "tick" => n > 1
        "chat" => n > 1
        "boss" => n > 1
        "team" => n > 1
        "quest" => if sub == "accept" or sub == "progress" or sub == "complete" { n != 2 } else { n > 1 }
        "duel" => if sub == "challenge" { n < 2 or n > 3 } else { n != 1 }
        "trade" => if sub == "open" { n != 2 } else if sub == "offer" { if sub2 == "item" { n < 3 or n > 4 } else { n != 3 } } else if sub == "confirm" { n < 1 or n > 2 } else { n != 1 }
        "ah" => if sub == "list" { n < 4 or n > 6 } else if sub == "bid" { n != 3 } else if sub == "buyout" or sub == "cancel" { n != 2 } else if sub == "settle" or sub == "search" { n > 2 } else { n != 1 }
        "guild" => if sub == "create" { n < 2 } else if sub == "invite" or sub == "join" { n != 2 } else if sub == "ready" { n < 1 or n > 2 } else { n != 1 }
        "party" => if sub == "create" { n < 2 } else if sub == "invite" or sub == "join" { n != 2 } else if sub == "ready" { n < 1 or n > 2 } else { n != 1 }
        _ => Bool.False
    }
}

# Syntactic junk validation, run BEFORE history/clock recording so a
# rejected line changes nothing but the notice. Covers unknown commands
# and subcommands, exact arity, non-numeric/zero numeric arguments, and
# unknown zones/NPCs/items/quests/classes/channels/slots. Semantic
# failures (not enough gold, wrong zone for an NPC, ...) still report
# through their handlers. Returns "" for a well-formed command.
junk_error : Str, List(Str) -> Str
junk_error = |cmd, args| {
    n = List.len(args)
    sub = ascii_lower_str(List.get(args, 0) ?? "")
    arg1 = ascii_lower_str(List.get(args, 1) ?? "")
    known = ["register", "travel", "talk", "buy", "quest", "inv", "use", "equip", "unequip", "trade", "ah", "boss", "duel", "team", "guild", "party", "say", "dm", "chat", "tick", "status", "hint", "next", "restart", "quit", "who", "help"]
    err = |msg| "ERROR: ${msg} - nothing was done. Try: help"
    if cmd == "" {
        err("empty command")
    } else if !List.any(known, |c| c == cmd) {
        err("unknown command '${cmd}'")
    } else if bad_arity(cmd, args) {
        err("'${cmd}' has missing or extra arguments")
    } else if cmd == "register" and n == 2 and !List.any(["warrior", "ranger", "mage", "rogue", "cleric", "artificer"], |c| c == arg1) {
        err("unknown class '${arg1}' (warrior|ranger|mage|rogue|cleric|artificer)")
    } else if cmd == "travel" and (match parse_zone(Str.join_with(args, "-")) { Err(_) => Bool.True, Ok(_) => Bool.False }) {
        err("unknown zone (town-square|market-exchange|arena|whispering-woods|citadel-gate)")
    } else if cmd == "talk" and !List.any(["herald", "quartermaster", "broker", "scout", "warden", "master"], |c| c == sub) {
        err("unknown NPC '${sub}'")
    } else if cmd == "buy" and ((match lookup_item(sub) { Err(_) => Bool.True, Ok(_) => Bool.False }) or bad_num_arg(args, 1) or arg1 == "0") {
        err("Usage: buy <known-item> [positive qty]")
    } else if cmd == "use" and sub != "health_potion" {
        err("Usage: use health_potion")
    } else if cmd == "equip" and (match lookup_item(sub) { Err(_) => Bool.True, Ok(_) => Bool.False }) {
        err("unknown item '${sub}'")
    } else if cmd == "unequip" and (match parse_slot(sub) { Err(_) => Bool.True, Ok(_) => Bool.False }) {
        err("Usage: unequip <weapon|armor|helm|ring|trinket|tool>")
    } else if cmd == "quest" and !(sub == "" or sub == "list" or sub == "accept" or sub == "progress" or sub == "complete") {
        err("Usage: quest list | accept <id> | progress <id>")
    } else if cmd == "quest" and (sub == "accept" or sub == "progress" or sub == "complete") and !List.any(quest_defs, |q| q.id == arg1) {
        err("unknown quest '${arg1}'")
    } else if cmd == "boss" and !(sub == "" or sub == "status" or sub == "attack" or sub == "reset") {
        err("Usage: boss status | boss attack | boss reset")
    } else if cmd == "duel" and !(sub == "" or sub == "challenge" or sub == "accept" or sub == "attack" or sub == "forfeit" or sub == "cancel" or sub == "status") {
        err("Usage: duel challenge <peer> [stake] | accept | attack | forfeit | cancel | status")
    } else if cmd == "duel" and sub == "challenge" and bad_num_arg(args, 2) {
        err("duel stake must be a whole number")
    } else if cmd == "team" and !(sub == "" or sub == "battle") {
        err("Usage: team battle")
    } else if cmd == "trade" and !(sub == "" or sub == "open" or sub == "offer" or sub == "lock" or sub == "unlock" or sub == "confirm" or sub == "cancel" or sub == "status") {
        err("Usage: trade open <peer> | offer gold <n> | offer item <id> [qty] | lock | unlock | confirm [rev] | cancel | status")
    } else if cmd == "trade" and sub == "offer" and !(arg1 == "gold" or arg1 == "gems" or arg1 == "shards" or arg1 == "item") {
        err("Usage: trade offer <gold|gems|shards> <n> OR trade offer item <id> [qty]")
    } else if cmd == "trade" and sub == "offer" and arg1 != "item" and bad_num_arg(args, 2) {
        err("trade offer amount must be a whole number")
    } else if cmd == "trade" and sub == "offer" and arg1 == "item" and (bad_num_arg(args, 3) or (List.get(args, 3) ?? "1") == "0") {
        err("trade offer item qty must be a positive whole number")
    } else if cmd == "trade" and sub == "confirm" and bad_num_arg(args, 1) {
        err("trade confirm revision must be a whole number")
    } else if cmd == "ah" and !(sub == "" or sub == "list" or sub == "bid" or sub == "buyout" or sub == "cancel" or sub == "settle" or sub == "search" or sub == "claim") {
        err("Usage: ah list <item> <start> <buyout> [currency] [duration] | bid | buyout | settle | search | cancel | claim")
    } else if cmd == "ah" and sub == "list" and (bad_num_arg(args, 1) or bad_num_arg(args, 2) or bad_num_arg(args, 4) or (List.get(args, 4) ?? "10") == "0" or (n >= 4 and !(ascii_upper_str(List.get(args, 3) ?? "") == "GOLD" or ascii_upper_str(List.get(args, 3) ?? "") == "GEMS" or ascii_upper_str(List.get(args, 3) ?? "") == "SHARDS"))) {
        err("Usage: ah list <item> <start> <buyout> [GOLD|GEMS|SHARDS] [duration] - whole numbers")
    } else if cmd == "ah" and sub == "bid" and (bad_num_arg(args, 1) or bad_num_arg(args, 2)) {
        err("Usage: ah bid <listing-id> <amount> (whole numbers)")
    } else if cmd == "ah" and (sub == "buyout" or sub == "cancel" or sub == "settle") and bad_num_arg(args, 1) {
        err("Usage: ah ${sub} <listing-id> (whole number)")
    } else if (cmd == "guild" or cmd == "party") and !(sub == "" or sub == "create" or sub == "invite" or sub == "join" or sub == "ready" or sub == "status") {
        err("Usage: ${cmd} create <id> <name> | invite <handle> | join <id> | ready [on|off] | status")
    } else if (cmd == "guild" or cmd == "party") and sub == "ready" and n == 2 and !(arg1 == "on" or arg1 == "off" or arg1 == "yes" or arg1 == "no" or arg1 == "true" or arg1 == "false") {
        err("Usage: ${cmd} ready [on|off]")
    } else if cmd == "say" and !List.any(["global", "trade", "zone", "room", "guild", "party"], |c| c == sub) {
        err("Usage: say <global|trade|zone|guild|party> <msg>")
    } else if cmd == "chat" and n == 1 and !List.any(["global", "trade", "zone", "room", "guild", "party"], |c| c == sub) {
        err("Usage: chat [global|trade|zone|guild|party]")
    } else if cmd == "tick" and (bad_num_arg(args, 0) or sub == "0") {
        err("Usage: tick [n] - n must be a positive whole number")
    } else {
        ""
    }
}

# --- Hint / Next (solo guidance and post-victory progression) ---

objective_hint : Str -> Str
objective_hint = |objective_id| match objective_id {
    "talk_herald" => "talk herald (Town Square)"
    "visit_market" => "travel market-exchange"
    "visit_woods" => "travel whispering-woods"
    "talk_scout" => "talk scout (Whispering Woods)"
    "talk_broker" => "talk broker (Market Exchange)"
    "visit_citadel" => "travel citadel-gate"
    "defeat_colossus" => "equip your weapon and vest, then boss attack at the Citadel Gate (a lone adventurer is joined by the Guild Vanguard)"
    other => other
}

next_objective_hint : Model, PlayerState -> Str
next_objective_hint = |m, p| {
    base = if m.boss.status == Defeated {
        "Victory! Run next to face the harder Tier ${U64.to_str(m.boss_defeats + 1)} Colossus, or quest progress slay_colossus to claim the quest reward."
    } else if m.boss.status == PartyWiped {
        "DEFEAT: the party fell. Run next to revive at full HP and retry Tier ${U64.to_str(m.boss_defeats + 1)}, or restart to reset the world keeping your setup."
    } else {
        match List.find_first(p.journal.entries, |e| e.status == Active) {
            Ok(entry) => match List.find_first(entry.objectives, |o| o.progress < o.required) {
                Ok(obj) => "Quest '${entry.def.id}': next objective is ${objective_hint(obj.id)}."
                Err(_) => "Quest '${entry.def.id}' objectives are done: run quest progress ${entry.def.id} to claim the reward."
            }
            Err(_) => match List.find_first(p.journal.entries, |e| e.status == Available and e.def.id == "slay_colossus") {
                Ok(entry) => "Accept the next quest: quest accept ${entry.def.id} (${entry.def.title})."
                Err(_) => match List.find_first(p.journal.entries, |e| e.status == Available) {
                Ok(entry) => "Accept the next quest: quest accept ${entry.def.id} (${entry.def.title})."
                Err(_) => if p.zone == zone_citadel {
                    "All quests done: boss attack to topple the Tier ${U64.to_str(m.boss_defeats + 1)} Colossus."
                } else {
                    "All quests done: travel citadel-gate, then boss attack."
                }
                }
            }
        }
    }
    if p.health.hp * 4 <= p.health.max_hp and m.boss.status == Active {
        "DANGER: HP is low (${U64.to_str(p.health.hp)}/${U64.to_str(p.health.max_hp)}) - use health_potion first. ${base}"
    } else {
        base
    }
}

hint_cost : U64
hint_cost = 20

hint_debt_cap : U64
hint_debt_cap = 300

# A detailed hint is assist debt against SCORE: +20 per hint while the
# boss stands, capped at 300. Debt survives next/restart/quit and is
# rebuilt by snapshot replay, so it cannot be laundered by resetting.
# Registering guidance and terminal-state (victory/wipe) hints are free.
cmd_hint : Model, U64 -> Model
cmd_hint = |m, seat| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Hint: register <handle> <class> to begin (solo is fine - the Guild Vanguard joins a lone adventurer at the boss). Then quest accept frontier_welcome." }
    Ok(p) => {
        charged = if m.boss.status == Active and !m.meta_locked { hint_cost } else { 0 }
        debt = capped_u64(m.hint_debt + charged, hint_debt_cap)
        next = { ..m, hint_debt: debt }
        { ..next, notice: "Hint: ${next_objective_hint(m, p)} SCORE: ${U64.to_str(total_score(next))} GRADE: ${grade_for(total_score(next), next.boss_defeats, next.boss.status == PartyWiped)} (hint debt ${U64.to_str(debt)}/${U64.to_str(hint_debt_cap)}${if charged > 0 { ", +${U64.to_str(charged)}" } else { ", free" }}; debt survives restart)." }
    }
}

# Quit ends the sitting, not the campaign: setup, SCORE and hint debt
# all stand exactly as they were (no debt laundering by leaving).
cmd_quit : Model, U64 -> Model
cmd_quit = |m, seat| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "ERROR: register first: register <handle> <class>" }
    Ok(p) => { ..m, notice: "@${p.profile.handle} steps away from the frontier. SCORE: ${U64.to_str(total_score(m))} GRADE: ${grade_for(total_score(m), m.boss_defeats, m.boss.status == PartyWiped)} GOAL: slay the Tier ${U64.to_str(m.boss_defeats + 1)} Colossus. Hint debt ${U64.to_str(m.hint_debt)} stands; restart/next cannot clear it." }
}

heal_player_full : PlayerState -> PlayerState
heal_player_full = |p| { ..p, health: make_health(p.health.max_hp, p.health.max_shield, p.health.max_lives) }

respawn_boss : Model, Str -> Model
respawn_boss = |m, notice| {
    healed = List.map(m.players, heal_player_full)
    # Win escalates, loss eases: a victory clears mercy and grows the
    # win streak (harder boss attack on top of the next tier); a wipe
    # clears the streak and grows mercy (eased retry, capped at 3).
    mercy = if m.meta_locked { m.mercy } else if m.boss.status == PartyWiped { capped_u64(m.mercy + 1, 3) } else if m.boss.status == Defeated { 0 } else { m.mercy }
    streak = if m.meta_locked { m.streak } else if m.boss.status == Defeated { capped_u64(m.streak + 1, 10) } else if m.boss.status == PartyWiped { 0 } else { m.streak }
    # Seed depends only on world seed + tier: tick-spamming before
    # 'next' cannot reroll the loot table, and a wipe retry is the
    # same fight the party just learned (eased by mercy, not rerolled).
    fresh = List.fold(healed, init_boss_scaled(m.seed + m.boss_defeats * 7919 + 1337, m.boss_defeats + 1, mercy, streak), |b, p| ensure_party_member(b, p))
    note = if mercy > 0 { " Mercy easing x${U64.to_str(mercy)}: the retry Colossus is weaker and enrages later." } else if streak > 0 { " Win streak x${U64.to_str(streak)}: the next Colossus hits harder." } else { "" }
    { ..m, players: healed, boss: fresh, mercy, streak, notice: "${notice}${note}" }
}

escrow_busy : Model -> Bool
escrow_busy = |m| (match m.duel { Active(_) => Bool.True, None => Bool.False }) or
    List.any(m.trades, |t| t.phase != Executed and t.phase != Cancelled) or
    List.any(m.auction.listings, |l| l.status == Active)

cmd_next : Model, U64 -> Model
cmd_next = |m, seat| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(_) => {
        if m.boss.status == Defeated {
            respawn_boss(m, "Tier ${U64.to_str(m.boss_defeats + 1)}: a harder Ashen Colossus rises at the Citadel Gate (more HP, attack and defense)! The party is healed to full. travel citadel-gate, then boss attack.")
        } else if m.boss.status == PartyWiped {
            respawn_boss(m, "The party revives at full HP and a Tier ${U64.to_str(m.boss_defeats + 1)} Ashen Colossus rises again at the Citadel Gate!")
        } else {
            { ..m, notice: "The Colossus still stands (${U64.to_str(m.boss.boss.health.hp)} HP). GOAL: slay it at the Citadel Gate; run hint for the next objective (+${U64.to_str(hint_cost)} SCORE debt)." }
        }
    }
}

# Restart preserves setup (seats/handles/classes) but resets world progress.
# It is recorded in history (reset canonicalises to restart), so snapshot
# replay reproduces it exactly; legacy snapshots contain no reset entry
# (the old reset wiped history), so GF1 restore is unchanged for them.
cmd_restart : Model, U64 -> Model
cmd_restart = |m, seat| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: only a registered adventurer can restart the world." }
    Ok(_) => {
        if escrow_busy(m) {
            { ..m, notice: "Restart refused: a duel, open trade, or active auction listing still holds escrow. Finish/cancel/settle it first, then restart (setup is preserved either way)." }
        } else {
        replayed = List.fold(m.players, init(m.seed), |acc, p| {
            update(acc, p.seat, "register ${p.profile.handle} ${ascii_lower_str(Identity.archetype_label(p.profile.archetype))}")
        })
        names = Str.join_with(List.map(m.players, |p| "@${p.profile.handle}"), ", ")
        # Hint debt, wipe count and lifetime defeats carry over: a
        # restart is a fresh board, not a laundered campaign (the boss
        # bounty stays claimed, mercy/streak reset with the tier).
        { ..replayed, history: m.history, hint_debt: m.hint_debt, wipes: m.wipes, lifetime_defeats: m.lifetime_defeats, meta_locked: m.meta_locked, notice: "Restarted: world reset to Tier 1 with setup preserved (${names}). GOAL: quest accept frontier_welcome, gear up, slay the Ashen Colossus. Hint debt ${U64.to_str(m.hint_debt)} carried over - restart cannot clear it." }
        }
    }
}

# --- Character Registration ---

cmd_register : Model, U64, List(Str) -> Model
cmd_register = |m, seat, args| {
    raw_handle = List.get(args, 0) ?? ""
    raw_class = List.get(args, 1) ?? "warrior"
    if raw_handle == "" {
        { ..m, notice: "Usage: register <handle> <warrior|ranger|mage|rogue|cleric|artificer>" }
    } else {
        match Identity.archetype_from_str(ascii_lower_str(raw_class)) {
            Err(_) => { ..m, notice: "Unknown class '${raw_class}'. Choose warrior|ranger|mage|rogue|cleric|artificer." }
            Ok(archetype) => {
                norm = Identity.normalize_handle(raw_handle)
                if List.len(m.players) >= 8 {
                    { ..m, notice: "ERROR: the frontier is full (8 adventurers max); alt seats cannot farm starter gold or SCORE." }
                } else if has_player_handle(m.players, norm) {
                    { ..m, notice: "Handle '${norm}' is already registered." }
                } else if has_player_seat(m.players, seat) {
                    { ..m, notice: "Seat ${U64.to_str(seat)} already has a character." }
                } else {
                    req : Identity.CreateRequest
                    req = {
                        user_id: "seat-${U64.to_str(seat)}",
                        raw_handle,
                        display_name: norm,
                        archetype,
                        stats: Identity.starter_stats(archetype),
                        cosmetics: Identity.default_cosmetics,
                        initial_title: "Frontier Adventurer",
                    }
                    match Identity.create_profile(req, Identity.default_stat_rules) {
                        Err(_) => { ..m, notice: "Invalid handle '${raw_handle}' (3-24 chars [a-z0-9_-], non-reserved)." }
                        Ok(profile) => {
                            max_hp = 80 + profile.stats.vigor * 10
                            health = make_health(max_hp, 15, 3)
                            starter_inv = build_starter_inventory(archetype)
                            player : PlayerState
                            player = {
                                seat,
                                profile,
                                zone: zone_town,
                                health,
                                inventory: starter_inv,
                                journal: init_journal,
                                wins: 0,
                                losses: 0,
                                boss_damage: 0,
                                trades_completed: 0,
                                auctions_won: 0,
                            }
                            b1 = transfer_safe(m.auction.bank, gold_code, treasury_account, profile.handle, 500, "starter:gold")
                            b2 = transfer_safe(b1, gems_code, treasury_account, profile.handle, 10, "starter:gems")
                            b3 = transfer_safe(b2, shards_code, treasury_account, profile.handle, 250, "starter:shards")
                            next_auction = { ..m.auction, bank: b3 }
                            boss_with_player = ensure_party_member(m.boss, player)
                            {
                                ..m,
                                players: List.append(m.players, player),
                                auction: next_auction,
                                boss: boss_with_player,
                                notice: "Registered @${profile.handle} (${Identity.archetype_label(archetype)}) in Town Square with 500 GOLD, 10 GEMS, 2.50 SHARDS.",
                            }
                        }
                    }
                }
            }
        }
    }
}

build_starter_inventory : Identity.Archetype -> Inventory.State
build_starter_inventory = |archetype| {
    bag0 = Inventory.new(20, 120)
    starter_weapon = match archetype {
        Ranger => "oak_bow"
        Mage => "sage_staff"
        _ => "iron_sword"
    }
    bag1 = add_item_by_id(bag0, starter_weapon, 1)
    bag2 = add_item_by_id(bag1, "leather_vest", 1)
    bag3 = add_item_by_id(bag2, "health_potion", 2)
    add_item_by_id(bag3, "relic_shard", 1)
}

# --- Travel ---

cmd_travel : Model, U64, List(Str) -> Model
cmd_travel = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        raw = Str.join_with(args, "-")
        match parse_zone(raw) {
            Err(_) => { ..m, notice: "Unknown zone. Valid: town-square, market-exchange, arena, whispering-woods, citadel-gate." }
            Ok(zone) => {
                next_journal = Quest.record_event(p.journal, Reached(zone))
                updated = { ..p, zone, journal: next_journal }
                {
                    ..m,
                    players: replace_player(m.players, updated),
                    notice: "@${p.profile.handle} traveled to ${zone_label(zone)}.",
                }
            }
        }
    }
}

# --- NPC Dialogue & Vendor ---

cmd_talk : Model, U64, List(Str) -> Model
cmd_talk = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        npc_id = ascii_lower_str(List.get(args, 0) ?? "")
        match find_npc(m.npcs, npc_id) {
            Err(_) => { ..m, notice: "NPC '${npc_id}' not found. NPCs: herald, quartermaster, broker, scout, warden, master." }
            Ok(npc) => {
                scheduled = Npc.advance_to_tick(npc, m.tick)
                if scheduled.current_location != p.zone {
                    { ..m, notice: "${npc.def.name} is at ${zone_label(scheduled.current_location)}, not ${zone_label(p.zone)}. Travel there to talk." }
                } else {
                ctx : Npc.WorldContext
                ctx = { tick: m.tick, flags: p.journal.flags }
                match Npc.talk(scheduled, ctx) {
                    Err(_) => { ..m, notice: "${scheduled.def.name} has nothing to say right now." }
                    Ok(res) => {
                        bumped = Npc.adjust_reputation(res.state, 2)
                        next_journal = Quest.record_event(p.journal, Talked(npc_id))
                        updated_p = { ..p, journal: next_journal }
                        {
                            ..m,
                            npcs: replace_npc(m.npcs, bumped),
                            players: replace_player(m.players, updated_p),
                            notice: "${bumped.def.name}: \"${res.line.text}\"",
                        }
                    }
                }
                }
            }
        }
    }
}

cmd_use : Model, U64, List(Str) -> Model
cmd_use = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        item_id = ascii_lower_str(List.get(args, 0) ?? "")
        if item_id != "health_potion" {
            { ..m, notice: "Usage: use health_potion" }
        } else if p.health.hp == 0 {
            { ..m, notice: "You have fallen and cannot drink a potion. Run next after the fight ends (or restart) to revive." }
        } else if Inventory.count_by_id(p.inventory, "health_potion") == 0 {
            { ..m, notice: "No health_potion in your bag. Buy one from the quartermaster." }
        } else if p.health.hp >= p.health.max_hp {
            { ..m, notice: "Already at full HP; potion saved." }
        } else {
            match Inventory.remove_item(p.inventory, "health_potion", 1) {
                Err(_) => { ..m, notice: "Cannot use health_potion." }
                Ok(inv2) => {
                    healed = Health.heal(p.health, 40)
                    updated = { ..p, inventory: inv2, health: healed.state }
                    { ..m, players: replace_player(m.players, updated), notice: "Drank health_potion: +${U64.to_str(healed.restored)} HP (${U64.to_str(healed.state.hp)}/${U64.to_str(healed.state.max_hp)})." }
                }
            }
        }
    }
}

cmd_buy : Model, U64, List(Str) -> Model
cmd_buy = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        item_id = ascii_lower_str(List.get(args, 0) ?? "")
        qty = parse_positive_u64(List.get(args, 1) ?? "1", 1)
        if bad_num_arg(args, 1) or (List.get(args, 1) ?? "1") == "0" or qty > 100 {
            { ..m, notice: "Usage: buy <item> [qty] - qty must be a positive whole number (max 100)." }
        } else if item_id == "" {
            { ..m, notice: "Usage: buy <item> [qty]" }
        } else {
            match find_vendor_for_item(m.npcs, item_id, p.zone) {
                Err(_) => { ..m, notice: "Item '${item_id}' is not sold in ${zone_label(p.zone)}." }
                Ok(vendor) => {
                    gold = Currency.balance_of(m.auction.bank, p.profile.handle, gold_code)
                    match Npc.buy_item(vendor, item_id, qty, gold) {
                        Err(InsufficientGold) => { ..m, notice: "Not enough GOLD (have ${U64.to_str(gold)})." }
                        Err(OutOfStock) => { ..m, notice: "${vendor.def.name} is out of stock for '${item_id}'." }
                        Err(InsufficientReputation) => { ..m, notice: "Reputation too low with ${vendor.def.name}." }
                        Err(_) => { ..m, notice: "Cannot buy '${item_id}'." }
                        Ok(sale) => match lookup_item(item_id) {
                            Err(_) => { ..m, notice: "Unknown item definition '${item_id}'." }
                            Ok(def) => match Inventory.add_item(p.inventory, def, qty) {
                                Err(BagFull) => { ..m, notice: "Inventory full." }
                                Err(OverWeight) => { ..m, notice: "Too heavy for your bag." }
                                Err(DuplicateUnique) => { ..m, notice: "You already own unique item '${def.name}'." }
                                Err(_) => { ..m, notice: "Could not add '${def.name}' to bag." }
                                Ok(next_inv) => match Currency.transfer(m.auction.bank, gold_code, p.profile.handle, treasury_account, sale.total_cost, "vendor:${item_id}") {
                                    Err(_) => { ..m, notice: "Payment failed." }
                                    Ok(next_bank) => {
                                        next_journal = Quest.record_event(p.journal, Collected(item_id, qty))
                                        updated_p = { ..p, inventory: next_inv, journal: next_journal }
                                        {
                                            ..m,
                                            npcs: replace_npc(m.npcs, sale.state),
                                            players: replace_player(m.players, updated_p),
                                            auction: { ..m.auction, bank: next_bank },
                                            notice: "Bought ${U64.to_str(qty)}x ${def.name} from ${vendor.def.name} for ${U64.to_str(sale.total_cost)} GOLD.",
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

# --- Quests ---

cmd_quest : Model, U64, List(Str) -> Model
cmd_quest = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        sub = ascii_lower_str(List.get(args, 0) ?? "list")
        qid = ascii_lower_str(List.get(args, 1) ?? "")
        match sub {
            "list" => {
                lines = List.map(p.journal.entries, |e| {
                    st = quest_status_label(e.status)
                    "${e.def.id} [${st}] ${e.def.title}"
                })
                { ..m, notice: "Quests: ${Str.join_with(lines, " | ")}" }
            }
            "accept" => match Quest.accept(p.journal, qid) {
                Err(QuestNotFound) => { ..m, notice: "Quest '${qid}' not found." }
                Err(InvalidTransition) => { ..m, notice: "Quest '${qid}' is not available (check prerequisites)." }
                Ok(next_j) => {
                    updated_p = { ..p, journal: next_j }
                    { ..m, players: replace_player(m.players, updated_p), notice: "Accepted quest '${qid}'." }
                }
            }
            "progress" => complete_or_report_quest(m, p, qid)
            "complete" => complete_or_report_quest(m, p, qid)
            _ => { ..m, notice: "Usage: quest list | accept <id> | progress <id>" }
        }
    }
}

complete_or_report_quest : Model, PlayerState, Str -> Model
complete_or_report_quest = |m, p, qid| match Quest.get_quest(p.journal, qid) {
    Err(_) => { ..m, notice: "Quest '${qid}' not found." }
    Ok(entry) => {
        if entry.status == Active and Quest.all_required_done(entry) {
            match Quest.complete(p.journal, qid) {
                Err(_) => { ..m, notice: "Cannot complete '${qid}'." }
                Ok(res) => {
                    next_bank = if res.reward.gold > 0 {
                        transfer_safe(m.auction.bank, gold_code, treasury_account, p.profile.handle, res.reward.gold, "quest:${qid}")
                    } else {
                        m.auction.bank
                    }
                    next_inv = List.fold(res.reward.items, p.inventory, |inv, rw| add_item_by_id(inv, rw.item_id, rw.quantity))
                    next_npcs = List.fold(res.reward.reputation, m.npcs, |ns, rep| {
                        match find_npc(ns, rep.npc_id) {
                            Ok(n) => replace_npc(ns, Npc.adjust_reputation(n, rep.delta))
                            Err(_) => ns
                        }
                    })
                    next_profile = if qid == "slay_colossus" {
                        match Identity.grant_title(p.profile, "Colossus Slayer") {
                            Ok(pr) => pr
                            Err(_) => p.profile
                        }
                    } else {
                        p.profile
                    }
                    updated_p = { ..p, profile: next_profile, inventory: next_inv, journal: res.journal }
                    {
                        ..m,
                        players: replace_player(m.players, updated_p),
                        npcs: next_npcs,
                        auction: { ..m.auction, bank: next_bank },
                        notice: "Completed '${entry.def.title}'! +${U64.to_str(res.reward.xp)} XP, +${U64.to_str(res.reward.gold)} GOLD.",
                    }
                }
            }
        } else {
            objs = List.map(entry.objectives, |o| "${o.id}:${U64.to_str(o.progress)}/${U64.to_str(o.required)}")
            { ..m, notice: "${entry.def.id} [${quest_status_label(entry.status)}] ${Str.join_with(objs, ", ")}" }
        }
    }
}

# --- Inventory & Equipment ---

cmd_inv : Model, U64 -> Model
cmd_inv = |m, seat| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        bag_parts = List.map(p.inventory.bag, |s| "${s.def.id}x${U64.to_str(s.quantity)}")
        bag_str = if List.len(bag_parts) == 0 { "empty" } else { Str.join_with(bag_parts, ", ") }
        eq_parts = List.fold([Weapon, Armor, Helm, Ring, Trinket, Tool], [], |acc, slot| {
            match Inventory.get_slot(p.inventory.equipment, slot) {
                Empty => acc
                Equipped(s) => List.append(acc, "${slot_label(slot)}=${s.def.id}")
            }
        })
        eq_str = if List.len(eq_parts) == 0 { "none" } else { Str.join_with(eq_parts, ", ") }
        st = Inventory.total_stats(p.inventory)
        wt = Inventory.bag_weight(p.inventory)
        gold = Currency.balance_of(m.auction.bank, p.profile.handle, gold_code)
        gems = Currency.balance_of(m.auction.bank, p.profile.handle, gems_code)
        {
            ..m,
            notice: "Inv (${U64.to_str(wt)}/${U64.to_str(p.inventory.max_weight)}wt, ${U64.to_str(gold)} GOLD, ${U64.to_str(gems)} GEMS) Bag:[${bag_str}] Eq:[${eq_str}] Stats(+atk:${I64.to_str(st.attack)} +def:${I64.to_str(st.defense)} +mag:${I64.to_str(st.magic)} +spd:${I64.to_str(st.speed)})",
        }
    }
}

cmd_equip : Model, U64, List(Str) -> Model
cmd_equip = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        item_id = ascii_lower_str(List.get(args, 0) ?? "")
        match find_bag_index(p.inventory.bag, item_id) {
            Err(_) => { ..m, notice: "Item '${item_id}' not in bag." }
            Ok(idx) => match Inventory.equip_from_bag(p.inventory, idx) {
                Err(NotEquippable) => { ..m, notice: "'${item_id}' is not equippable." }
                Err(BrokenItem) => { ..m, notice: "'${item_id}' is broken." }
                Err(BagFull) => { ..m, notice: "Bag full; cannot swap equipped item." }
                Err(OverWeight) => { ..m, notice: "Overweight; cannot swap equipped item." }
                Err(_) => { ..m, notice: "Failed to equip '${item_id}'." }
                Ok(next_inv) => {
                    updated_p = { ..p, inventory: next_inv }
                    {
                        ..m,
                        players: replace_player(m.players, updated_p),
                        boss: sync_party_combatant(m.boss, updated_p),
                        notice: "Equipped '${item_id}'.",
                    }
                }
            }
        }
    }
}

cmd_unequip : Model, U64, List(Str) -> Model
cmd_unequip = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        raw_slot = List.get(args, 0) ?? ""
        match parse_slot(raw_slot) {
            Err(_) => { ..m, notice: "Usage: unequip <weapon|armor|helm|ring|trinket|tool>" }
            Ok(slot) => match Inventory.unequip(p.inventory, slot) {
                Err(SlotEmpty) => { ..m, notice: "Slot '${slot_label(slot)}' is empty." }
                Err(BagFull) => { ..m, notice: "Bag full; cannot unequip." }
                Err(OverWeight) => { ..m, notice: "Overweight; cannot unequip." }
                Ok(next_inv) => {
                    updated_p = { ..p, inventory: next_inv }
                    {
                        ..m,
                        players: replace_player(m.players, updated_p),
                        boss: sync_party_combatant(m.boss, updated_p),
                        notice: "Unequipped ${slot_label(slot)}.",
                    }
                }
            }
        }
    }
}

# --- Safe Two-Phase Atomic Escrow Trades ---

cmd_trade : Model, U64, List(Str) -> Model
cmd_trade = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        sub = ascii_lower_str(List.get(args, 0) ?? "status")
        match sub {
            "open" => {
                peer = Identity.normalize_handle(List.get(args, 1) ?? "")
                if match find_active_trade_for(m.trades, p.profile.handle) { Ok(_) => Bool.True, Err(_) => Bool.False } or match find_active_trade_for(m.trades, peer) { Ok(_) => Bool.True, Err(_) => Bool.False } {
                    { ..m, notice: "A trade is already open for one of you; finish or trade cancel it first." }
                } else if !has_player_handle(m.players, peer) {
                    { ..m, notice: "Peer '@${peer}' is not registered." }
                } else {
                    match Trade.open(m.next_trade_id, p.profile.handle, peer) {
                        Err(SameParty) => { ..m, notice: "Cannot trade with yourself." }
                        Err(_) => { ..m, notice: "Cannot open trade with '@${peer}'." }
                        Ok(session) => {
                            {
                                ..m,
                                trades: List.append(m.trades, session),
                                next_trade_id: m.next_trade_id + 1,
                                notice: "Trade #${U64.to_str(session.id)} opened between @${p.profile.handle} and @${peer} (phase: open, rev 0).",
                            }
                        }
                    }
                }
            }
            "offer" => cmd_trade_offer(m, p, List.drop_first(args, 1))
            "lock" => cmd_trade_lock(m, p)
            "unlock" => cmd_trade_unlock(m, p)
            "confirm" => cmd_trade_confirm(m, p, List.get(args, 1) ?? "")
            "cancel" => cmd_trade_cancel(m, p)
            "status" => match find_active_trade_for(m.trades, p.profile.handle) {
                Err(_) => { ..m, notice: "No active trade session for @${p.profile.handle}." }
                Ok(s) => { ..m, notice: format_trade_status(s) }
            }
            _ => { ..m, notice: "Usage: trade open <peer> | offer gold <n> | offer item <id> [qty] | lock | unlock | confirm [rev] | cancel | status" }
        }
    }
}

cmd_trade_offer : Model, PlayerState, List(Str) -> Model
cmd_trade_offer = |m, p, args| match find_active_trade_for(m.trades, p.profile.handle) {
    Err(_) => { ..m, notice: "No active trade. Open one with: trade open <peer>" }
    Ok(session) => {
        side = if session.party_a == p.profile.handle { PartyA } else { PartyB }
        current = if side == PartyA { session.offer_a } else { session.offer_b }
        kind = ascii_lower_str(List.get(args, 0) ?? "")
        was_locked = session.lock_a or session.lock_b or session.confirm_a or session.confirm_b
        next_offer_res = match kind {
            "gold" => {
                amt = parse_u64(List.get(args, 1) ?? "0", 0)
                if bad_num_arg(args, 1) or amt > Currency.balance_of(m.auction.bank, p.profile.handle, gold_code) {
                    Err("Offer rejected: amount must be a whole number you can cover (have ${U64.to_str(Currency.balance_of(m.auction.bank, p.profile.handle, gold_code))} GOLD).")
                } else {
                    Ok({ ..current, currency: gold_code, amount: amt })
                }
            }
            "gems" => {
                amt = parse_u64(List.get(args, 1) ?? "0", 0)
                if bad_num_arg(args, 1) or amt > Currency.balance_of(m.auction.bank, p.profile.handle, gems_code) {
                    Err("Offer rejected: amount must be a whole number you can cover (have ${U64.to_str(Currency.balance_of(m.auction.bank, p.profile.handle, gems_code))} GEMS).")
                } else {
                    Ok({ ..current, currency: gems_code, amount: amt })
                }
            }
            "shards" => {
                amt = parse_u64(List.get(args, 1) ?? "0", 0)
                if bad_num_arg(args, 1) or amt > Currency.balance_of(m.auction.bank, p.profile.handle, shards_code) {
                    Err("Offer rejected: amount must be a whole number you can cover in SHARDS.")
                } else {
                    Ok({ ..current, currency: shards_code, amount: amt })
                }
            }
            "item" => {
                item_id = ascii_lower_str(List.get(args, 1) ?? "")
                qty = parse_positive_u64(List.get(args, 2) ?? "1", 1)
                if item_id == "" or bad_num_arg(args, 2) or (List.get(args, 2) ?? "1") == "0" or qty > Inventory.count_by_id(p.inventory, item_id) {
                    Err("Offer rejected: usage trade offer item <id> [qty] with qty you actually hold (${U64.to_str(Inventory.count_by_id(p.inventory, item_id))} in bag).")
                } else {
                    without = List.keep_if(current.items, |it| it.item_id != item_id)
                    Ok({ ..current, items: List.append(without, { item_id, qty }) })
                }
            }
            _ => Err("Usage: trade offer <gold|gems|shards> <n> OR trade offer item <id> [qty]")
        }
        match next_offer_res {
            Err(msg) => { ..m, notice: msg }
            Ok(offer) => match Trade.offer_changed(session, side, offer) {
                Err(_) => { ..m, notice: "Invalid trade offer." }
                Ok(updated) => {
                    reset_note = if was_locked { " Bait-and-switch guard: BOTH locks and confirmations reset!" } else { "" }
                    {
                        ..m,
                        trades: replace_trade(m.trades, updated),
                        notice: "Trade #${U64.to_str(updated.id)} offer updated (rev ${U64.to_str(updated.revision)}, phase: ${trade_phase_label(updated.phase)}).${reset_note}",
                    }
                }
            }
        }
    }
}

cmd_trade_lock : Model, PlayerState -> Model
cmd_trade_lock = |m, p| match find_active_trade_for(m.trades, p.profile.handle) {
    Err(_) => { ..m, notice: "No active trade session." }
    Ok(session) => {
        side = if session.party_a == p.profile.handle { PartyA } else { PartyB }
        match Trade.lock(session, side) {
            Err(_) => { ..m, notice: "Cannot lock trade #${U64.to_str(session.id)} in phase ${trade_phase_label(session.phase)}." }
            Ok(updated) => {
                ..m,
                trades: replace_trade(m.trades, updated),
                notice: "Trade #${U64.to_str(updated.id)} locked by @${p.profile.handle} (phase: ${trade_phase_label(updated.phase)}, rev ${U64.to_str(updated.revision)}).",
            }
        }
    }
}

cmd_trade_unlock : Model, PlayerState -> Model
cmd_trade_unlock = |m, p| match find_active_trade_for(m.trades, p.profile.handle) {
    Err(_) => { ..m, notice: "No active trade session." }
    Ok(session) => {
        side = if session.party_a == p.profile.handle { PartyA } else { PartyB }
        match Trade.unlock(session, side) {
            Err(_) => { ..m, notice: "Cannot unlock trade #${U64.to_str(session.id)}." }
            Ok(updated) => {
                ..m,
                trades: replace_trade(m.trades, updated),
                notice: "Trade #${U64.to_str(updated.id)} unlocked (phase: open, rev ${U64.to_str(updated.revision)}).",
            }
        }
    }
}

cmd_trade_confirm : Model, PlayerState, Str -> Model
cmd_trade_confirm = |m, p, rev_str| match find_active_trade_for(m.trades, p.profile.handle) {
    Err(_) => { ..m, notice: "No active trade session." }
    Ok(session) => {
        side = if session.party_a == p.profile.handle { PartyA } else { PartyB }
        expected_rev = if rev_str == "" { session.revision } else { parse_u64(rev_str, session.revision + 999) }
        match Trade.confirm(session, side, expected_rev) {
            Err(NotBothLocked) => { ..m, notice: "Both parties must lock before confirming trade #${U64.to_str(session.id)}." }
            Err(StaleRevision) => { ..m, notice: "Stale revision! Trade is at rev ${U64.to_str(session.revision)}." }
            Err(_) => { ..m, notice: "Cannot confirm trade #${U64.to_str(session.id)}." }
            Ok(confirmed) => {
                if confirmed.phase == Confirmed {
                    ledger : Trade.LedgerState
                    ledger = {
                        bank: m.auction.bank,
                        inventories: build_trade_inventories(m.players),
                    }
                    match Trade.execute(confirmed, ledger) {
                        Err(InsufficientFunds) => { ..m, notice: "Escrow failed: insufficient funds. Trade not executed." }
                        Err(InsufficientItems) => { ..m, notice: "Escrow failed: insufficient items. Trade not executed." }
                        Err(_) => { ..m, notice: "Escrow execution failed atomically; no state changed." }
                        Ok(exec_res) => {
                            next_players = apply_trade_items(m.players, confirmed)
                            {
                                ..m,
                                players: next_players,
                                auction: { ..m.auction, bank: exec_res.ledger.bank },
                                trades: replace_trade(m.trades, exec_res.session),
                                notice: "Trade #${U64.to_str(exec_res.session.id)} EXECUTED atomically between @${confirmed.party_a} and @${confirmed.party_b}!",
                            }
                        }
                    }
                } else {
                    {
                        ..m,
                        trades: replace_trade(m.trades, confirmed),
                        notice: "Trade #${U64.to_str(confirmed.id)} confirmed by @${p.profile.handle} (awaiting peer confirmation at rev ${U64.to_str(confirmed.revision)}).",
                    }
                }
            }
        }
    }
}

cmd_trade_cancel : Model, PlayerState -> Model
cmd_trade_cancel = |m, p| match find_active_trade_for(m.trades, p.profile.handle) {
    Err(_) => { ..m, notice: "No active trade session." }
    Ok(session) => {
        side = if session.party_a == p.profile.handle { PartyA } else { PartyB }
        match Trade.cancel(session, side) {
            Err(_) => { ..m, notice: "Trade #${U64.to_str(session.id)} is already closed." }
            Ok(cancelled) => {
                ..m,
                trades: replace_trade(m.trades, cancelled),
                notice: "Trade #${U64.to_str(cancelled.id)} cancelled by @${p.profile.handle}.",
            }
        }
    }
}

build_trade_inventories : List(PlayerState) -> List(Trade.InventoryEntry)
build_trade_inventories = |players| List.fold(players, [], |acc, p| {
    List.fold(p.inventory.bag, acc, |acc2, stack| {
        existing = List.fold(acc2, 0.U64, |sum, e| {
            if e.owner == p.profile.handle and e.item_id == stack.def.id { sum + e.qty } else { sum }
        })
        if existing == 0 {
            List.append(acc2, { owner: p.profile.handle, item_id: stack.def.id, qty: stack.quantity })
        } else {
            List.map(acc2, |e| {
                if e.owner == p.profile.handle and e.item_id == stack.def.id {
                    { ..e, qty: e.qty + stack.quantity }
                } else {
                    e
                }
            })
        }
    })
})

apply_trade_items : List(PlayerState), Trade.Session -> List(PlayerState)
apply_trade_items = |players, session| List.map(players, |p| {
    if p.profile.handle == session.party_a {
        after_rm = List.fold(session.offer_a.items, p.inventory, |inv, it| remove_item_safe(inv, it.item_id, it.qty))
        after_add = List.fold(session.offer_b.items, after_rm, |inv, it| add_item_by_id(inv, it.item_id, it.qty))
        { ..p, inventory: after_add, trades_completed: p.trades_completed + 1 }
    } else if p.profile.handle == session.party_b {
        after_rm = List.fold(session.offer_b.items, p.inventory, |inv, it| remove_item_safe(inv, it.item_id, it.qty))
        after_add = List.fold(session.offer_a.items, after_rm, |inv, it| add_item_by_id(inv, it.item_id, it.qty))
        { ..p, inventory: after_add, trades_completed: p.trades_completed + 1 }
    } else {
        p
    }
})

# --- Auction House ---

cmd_ah : Model, U64, List(Str) -> Model
cmd_ah = |m, seat, args| {
    sub = ascii_lower_str(List.get(args, 0) ?? "search")
    match sub {
        "search" => {
            tag = ascii_lower_str(List.get(args, 1) ?? "")
            results = Auction.search(m.auction, { tag, currency: "", max_price: 0, only_active: Bool.True })
            if List.len(results) == 0 {
                { ..m, notice: "Auction House: no active listings matching '${tag}'." }
            } else {
                parts = List.map(results, |l| {
                    cur_price = Auction.effective_price(l)
                    "#${U64.to_str(l.id)} ${l.item_id} (${U64.to_str(cur_price)}/${U64.to_str(l.buyout_price)} ${l.currency}, ends t${U64.to_str(l.ends_at)})"
                })
                { ..m, notice: "AH Listings: ${Str.join_with(parts, " | ")}" }
            }
        }
        "list" => match find_player_by_seat(m.players, seat) {
            Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
            Ok(p) => cmd_ah_list(m, p, List.drop_first(args, 1))
        }
        "bid" => match find_player_by_seat(m.players, seat) {
            Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
            Ok(p) => cmd_ah_bid(m, p, List.drop_first(args, 1))
        }
        "buyout" => match find_player_by_seat(m.players, seat) {
            Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
            Ok(p) => cmd_ah_buyout(m, p, List.drop_first(args, 1))
        }
        "cancel" => match find_player_by_seat(m.players, seat) {
            Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
            Ok(p) => cmd_ah_cancel(m, p, List.drop_first(args, 1))
        }
        "settle" => match find_player_by_seat(m.players, seat) {
            Err(_) => { ..m, notice: "Register first: only a registered adventurer can settle auctions." }
            Ok(_) => if bad_num_arg(args, 1) { { ..m, notice: "Usage: ah settle [listing-id]" } } else { cmd_ah_settle(m, List.get(args, 1) ?? "") }
        }
        "claim" => match find_player_by_seat(m.players, seat) {
            Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
            Ok(p) => cmd_ah_claim(m, p)
        }
        _ => { ..m, notice: "Usage: ah list <item> <start> <buyout> [currency] | ah bid <id> <amt> | ah buyout <id> | ah settle [id] | ah search [tag] | ah cancel <id> | ah claim" }
    }
}

cmd_ah_list : Model, PlayerState, List(Str) -> Model
cmd_ah_list = |m, p, args| {
    item_id = ascii_lower_str(List.get(args, 0) ?? "")
    start_price = parse_u64(List.get(args, 1) ?? "0", 0)
    buyout_price = parse_u64(List.get(args, 2) ?? "0", 0)
    currency = ascii_upper_str(List.get(args, 3) ?? gold_code)
    duration = parse_positive_u64(List.get(args, 4) ?? "10", 10)
    if bad_num_arg(args, 1) or bad_num_arg(args, 2) or bad_num_arg(args, 4) or (List.get(args, 4) ?? "10") == "0" or duration > 1000 or start_price > 1000000 or buyout_price > 1000000 {
        { ..m, notice: "Usage: ah list <item> <start> <buyout> [currency] [duration] - whole numbers, prices max 1000000, duration max 1000 ticks." }
    } else match lookup_item(item_id) {
        Err(_) => { ..m, notice: "Unknown item '${item_id}'." }
        Ok(def) => match Inventory.remove_item(p.inventory, item_id, 1) {
            Err(_) => { ..m, notice: "You do not have '${item_id}' in your bag to list." }
            Ok(next_inv) => {
                params : Auction.CreateParams
                params = {
                    seller: p.profile.handle,
                    item_id,
                    tags: def.tags,
                    currency,
                    start_price,
                    min_increment: 5,
                    buyout_price,
                    starts_at: m.tick,
                    ends_at: m.tick + duration,
                }
                match Auction.create_listing(m.auction, params) {
                    Err(InvalidPrice) => { ..m, notice: "Start price must be > 0." }
                    Err(InvalidBuyout) => { ..m, notice: "Buyout must be 0 or >= start price." }
                    Err(UnknownCurrency) => { ..m, notice: "Unknown currency '${currency}' (GOLD|GEMS|SHARDS)." }
                    Err(InsufficientFunds) => { ..m, notice: "Insufficient ${currency} for listing fee." }
                    Err(_) => { ..m, notice: "Failed to create listing." }
                    Ok(res) => {
                        esc : EscrowedItem
                        esc = { listing_id: res.listing.id, item_id, qty: 1, recipient: "" }
                        updated_p = { ..p, inventory: next_inv }
                        {
                            ..m,
                            players: replace_player(m.players, updated_p),
                            auction: res.house,
                            escrowed_items: List.append(m.escrowed_items, esc),
                            notice: "Listed #${U64.to_str(res.listing.id)} ${def.name} start ${U64.to_str(start_price)} / buyout ${U64.to_str(buyout_price)} ${currency} (fee ${U64.to_str(res.listing.listing_fee_paid)}).",
                        }
                    }
                }
            }
        }
    }
}

cmd_ah_bid : Model, PlayerState, List(Str) -> Model
cmd_ah_bid = |m, p, args| {
    listing_id = parse_u64(List.get(args, 0) ?? "0", 0)
    amount = parse_u64(List.get(args, 1) ?? "0", 0)
    if bad_num_arg(args, 0) or bad_num_arg(args, 1) {
        { ..m, notice: "Usage: ah bid <listing-id> <amount> (whole numbers)." }
    } else match Auction.place_bid(m.auction, listing_id, p.profile.handle, amount, m.tick) {
        Err(ListingNotFound) => { ..m, notice: "Listing #${U64.to_str(listing_id)} not found." }
        Err(ListingNotActive) => { ..m, notice: "Listing #${U64.to_str(listing_id)} is not active." }
        Err(ListingEnded) => { ..m, notice: "Listing #${U64.to_str(listing_id)} has ended; run ah settle." }
        Err(SelfBid) => { ..m, notice: "Cannot bid on your own listing." }
        Err(BidTooLow) => { ..m, notice: "Bid too low (minimum increment is 5)." }
        Err(ExceedsBuyout) => { ..m, notice: "Bid >= buyout; use 'ah buyout ${U64.to_str(listing_id)}'." }
        Err(InsufficientFunds) => { ..m, notice: "Insufficient funds to escrow bid." }
        Err(_) => { ..m, notice: "Bid rejected." }
        Ok(outcome) => {
            refund_msg = if outcome.refund.amount > 0 {
                " (refunded ${U64.to_str(outcome.refund.amount)} to @${outcome.refund.bidder})"
            } else {
                ""
            }
            {
                ..m,
                auction: outcome.house,
                notice: "@${p.profile.handle} bid ${U64.to_str(amount)} ${outcome.listing.currency} on #${U64.to_str(listing_id)}${refund_msg}.",
            }
        }
    }
}

cmd_ah_buyout : Model, PlayerState, List(Str) -> Model
cmd_ah_buyout = |m, p, args| {
    listing_id = parse_u64(List.get(args, 0) ?? "0", 0)
    listing_item = match List.find_first(m.auction.listings, |l| l.id == listing_id) {
        Ok(l) => l.item_id
        Err(_) => ""
    }
    if bad_num_arg(args, 0) {
        { ..m, notice: "Usage: ah buyout <listing-id>" }
    } else if listing_item != "" and !can_accept_item(p.inventory, listing_item) {
        { ..m, notice: "Your bag cannot hold '${listing_item}' (full/overweight/unique). Free space before ah buyout so the item is not lost." }
    } else match Auction.buyout(m.auction, listing_id, p.profile.handle, m.tick) {
        Err(ListingNotFound) => { ..m, notice: "Listing #${U64.to_str(listing_id)} not found." }
        Err(ListingNotActive) => { ..m, notice: "Listing #${U64.to_str(listing_id)} is not active." }
        Err(BuyoutNotAvailable) => { ..m, notice: "Listing #${U64.to_str(listing_id)} has no buyout price." }
        Err(SelfBid) => { ..m, notice: "Cannot buy out your own listing." }
        Err(InsufficientFunds) => { ..m, notice: "Insufficient funds for buyout." }
        Err(_) => { ..m, notice: "Buyout rejected." }
        Ok(settlement) => {
            after_deliver = deliver_escrowed_item(m.players, m.escrowed_items, listing_id, p.profile.handle, Bool.True)
            {
                ..m,
                auction: settlement.house,
                players: after_deliver.players,
                escrowed_items: after_deliver.remaining,
                notice: "@${p.profile.handle} bought out #${U64.to_str(listing_id)} for ${U64.to_str(settlement.sale_price)} ${settlement.listing.currency} (fee ${U64.to_str(settlement.sale_fee)}, seller net ${U64.to_str(settlement.seller_proceeds)}).${if after_deliver.delivered { "" } else { " Item held in escrow - free bag space, then ah claim." }}",
            }
        }
    }
}

cmd_ah_cancel : Model, PlayerState, List(Str) -> Model
cmd_ah_cancel = |m, p, args| {
    listing_id = parse_u64(List.get(args, 0) ?? "0", 0)
    listing_item = match List.find_first(m.auction.listings, |l| l.id == listing_id) {
        Ok(l) => l.item_id
        Err(_) => ""
    }
    if bad_num_arg(args, 0) {
        { ..m, notice: "Usage: ah cancel <listing-id>" }
    } else if listing_item != "" and !can_accept_item(p.inventory, listing_item) {
        { ..m, notice: "Your bag cannot hold '${listing_item}' right now. Free space before ah cancel so the item is not lost." }
    } else match Auction.cancel_listing(m.auction, listing_id, p.profile.handle) {
        Err(HasBids) => { ..m, notice: "Cannot cancel listing #${U64.to_str(listing_id)} with active bids." }
        Err(Unauthorized) => { ..m, notice: "Only the seller may cancel listing #${U64.to_str(listing_id)}." }
        Err(_) => { ..m, notice: "Cannot cancel listing #${U64.to_str(listing_id)}." }
        Ok(next_house) => {
            after_deliver = deliver_escrowed_item(m.players, m.escrowed_items, listing_id, p.profile.handle, Bool.False)
            {
                ..m,
                auction: next_house,
                players: after_deliver.players,
                escrowed_items: after_deliver.remaining,
                notice: "Cancelled listing #${U64.to_str(listing_id)}; item returned to @${p.profile.handle}.${if after_deliver.delivered { "" } else { " (Held in escrow - free bag space, then ah claim.)" }}",
            }
        }
    }
}

cmd_ah_settle : Model, Str -> Model
cmd_ah_settle = |m, id_str| {
    settle_ids = if id_str == "" {
        List.fold(m.auction.listings, [], |acc, l| {
            if l.status == Active and m.tick >= l.ends_at { List.append(acc, l.id) } else { acc }
        })
    } else {
        [parse_u64(id_str, 0)]
    }
    if List.len(settle_ids) == 0 {
        { ..m, notice: "No expired listings ready to settle at tick ${U64.to_str(m.tick)}." }
    } else {
        res = List.fold(
            settle_ids,
            { house: m.auction, players: m.players, escrowed: m.escrowed_items, settled: 0.U64, held: 0.U64, last_err: "" },
            |acc, lid| match Auction.settle_expired(acc.house, lid, m.tick) {
                Err(NotExpired) => { ..acc, last_err: "Listing #${U64.to_str(lid)} has not expired yet." }
                Err(_) => { ..acc, last_err: "Listing #${U64.to_str(lid)} cannot be settled." }
                Ok(s) => {
                    recipient = if s.winner == "" { s.listing.seller } else { s.winner }
                    won_flag = s.winner != ""
                    del = deliver_escrowed_item(acc.players, acc.escrowed, lid, recipient, won_flag)
                    { house: s.house, players: del.players, escrowed: del.remaining, settled: acc.settled + 1, held: if del.delivered { acc.held } else { acc.held + 1 }, last_err: "" }
                }
            },
        )
        msg = if res.settled > 0 {
            "Settled ${U64.to_str(res.settled)} expired auction listing(s).${if res.held > 0 { " ${U64.to_str(res.held)} item(s) held in escrow for a full bag - owner: free space, then ah claim." } else { "" }}"
        } else {
            res.last_err
        }
        {
            ..m,
            auction: res.house,
            players: res.players,
            escrowed_items: res.escrowed,
            notice: msg,
        }
    }
}

deliver_escrowed_item : List(PlayerState), List(EscrowedItem), U64, Str, Bool -> { players : List(PlayerState), remaining : List(EscrowedItem), delivered : Bool }
deliver_escrowed_item = |players, escrowed, listing_id, recipient, mark_won| {
    found = List.find_first(escrowed, |e| e.listing_id == listing_id)
    recipient_can = match found {
        Err(_) => Bool.False
        Ok(esc) => match find_player_by_handle(players, recipient) {
            Err(_) => Bool.False
            Ok(rp) => Inventory.count_by_id(add_item_by_id(rp.inventory, esc.item_id, esc.qty), esc.item_id) > Inventory.count_by_id(rp.inventory, esc.item_id)
        }
    }
    if recipient_can {
        esc = match found { Ok(e) => e, Err(_) => { listing_id, item_id: "", qty: 0, recipient } }
        next_players = List.map(players, |p| {
            if p.profile.handle == recipient {
                {
                    ..p,
                    inventory: add_item_by_id(p.inventory, esc.item_id, esc.qty),
                    auctions_won: if mark_won { p.auctions_won + 1 } else { p.auctions_won },
                }
            } else {
                p
            }
        })
        { players: next_players, remaining: List.keep_if(escrowed, |e| e.listing_id != listing_id), delivered: Bool.True }
    } else {
        # Bag full/overweight/unique (or recipient gone): keep the item in
        # escrow tagged for its owner instead of silently deleting it;
        # they recover it with ah claim after freeing space.
        held = List.map(escrowed, |e| if e.listing_id == listing_id { { ..e, recipient } } else { e })
        { players, remaining: held, delivered: Bool.False }
    }
}

can_accept_item : Inventory.State, Str -> Bool
can_accept_item = |inv, item_id| Inventory.count_by_id(add_item_by_id(inv, item_id, 1), item_id) > Inventory.count_by_id(inv, item_id)

cmd_ah_claim : Model, PlayerState -> Model
cmd_ah_claim = |m, p| {
    owed = List.keep_if(m.escrowed_items, |e| e.recipient == p.profile.handle)
    if List.len(owed) == 0 {
        { ..m, notice: "No escrowed auction items are waiting for @${p.profile.handle}." }
    } else {
        res = List.fold(owed, { players: m.players, escrowed: m.escrowed_items, claimed: 0.U64 }, |acc, e| {
            del = deliver_escrowed_item(acc.players, acc.escrowed, e.listing_id, p.profile.handle, Bool.False)
            { players: del.players, escrowed: del.remaining, claimed: if del.delivered { acc.claimed + 1 } else { acc.claimed } }
        })
        if res.claimed > 0 {
            { ..m, players: res.players, escrowed_items: res.escrowed, notice: "Claimed ${U64.to_str(res.claimed)} escrowed auction item(s) for @${p.profile.handle}." }
        } else {
            { ..m, notice: "Your bag still cannot hold the escrowed item(s). Free space, then ah claim." }
        }
    }
}

# --- Combat: Boss Fights, 1v1 Duels, Team Battles ---

cmd_boss : Model, U64, List(Str) -> Model
cmd_boss = |m, seat, args| {
    sub = ascii_lower_str(List.get(args, 0) ?? "status")
    match sub {
        "status" => {
            pct = Combat.boss_hp_pct(m.boss)
            phase_name = match Combat.current_boss_phase(m.boss) {
                Phase(ph) => ph.name
                None => "Unknown"
            }
            {
                ..m,
                notice: "Boss: ${m.boss.boss.name} HP ${U64.to_str(m.boss.boss.health.hp)}/${U64.to_str(m.boss.boss.health.max_hp)} shield ${U64.to_str(m.boss.boss.health.shield)}/${U64.to_str(m.boss.boss.health.max_shield)} (${U64.to_str(pct)}%) Phase ${U64.to_str(m.boss.current_phase)} (${phase_name}) Status: ${boss_status_label(m.boss.status)}",
            }
        }
        "reset" => {
            if match find_player_by_seat(m.players, seat) { Err(_) => Bool.True, Ok(_) => Bool.False } {
                { ..m, notice: "Register first: only a registered adventurer can reset the boss." }
            } else if m.boss.status == Active {
                { ..m, notice: "The Colossus still stands (${U64.to_str(m.boss.boss.health.hp)} HP). Finish the fight before 'boss reset'." }
            } else {
                respawn_boss(m, "A fresh Tier ${U64.to_str(m.boss_defeats + 1)} Ashen Colossus rises at the Citadel Gate! The party is healed to full.")
            }
        }
        "attack" => match find_player_by_seat(m.players, seat) {
            Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
            Ok(p) => {
                if p.zone != zone_citadel {
                    { ..m, notice: "The Ashen Colossus is at the Citadel Gate. Travel there to fight it." }
                } else {
                prepped = ensure_party_member(m.boss, p)
                match Combat.boss_party_attack(prepped, p.profile.handle, 100) {
                    Err(FightEnded) => { ..m, notice: "Boss fight ended (${boss_status_label(prepped.status)}). Run 'boss reset' to respawn." }
                    Err(AttackerDead) => { ..m, notice: "@${p.profile.handle} is fallen and cannot attack." }
                    Err(_) => { ..m, notice: "Attack failed." }
                    Ok(res) => {
                        # Solo support: a lone adventurer is joined by the Guild
                        # Vanguard (CPU companion), who strikes after them. In a
                        # multiplayer party the humans provide the extra damage.
                        solo = List.len(m.players) == 1
                        combined = if solo and res.fight.status != Defeated {
                            match Combat.boss_party_attack(res.fight, "vanguard", 100) {
                                Ok(cr) => { fight: cr.fight, companion_damage: cr.damage, events: cr.events }
                                Err(_) => { fight: res.fight, companion_damage: 0, events: res.events }
                            }
                        } else {
                            { fight: res.fight, companion_damage: 0, events: res.events }
                        }
                        companion_msg = if combined.companion_damage > 0 {
                            " Guild Vanguard strikes for ${U64.to_str(combined.companion_damage)} dmg beside you."
                        } else {
                            ""
                        }
                        updated_p0 = { ..p, boss_damage: p.boss_damage + res.damage }
                        if combined.fight.status == Defeated {
                            loot_names = List.map(combined.fight.dropped_loot, |l| "${l.item_id}x${U64.to_str(l.quantity)}")
                            loot_inv = List.fold(combined.fight.dropped_loot, updated_p0.inventory, |inv, l| add_item_by_id(inv, l.item_id, l.quantity))
                            rewarded_players = List.map(m.players, |pl| {
                                j1 = Quest.record_event(pl.journal, Defeated("colossus", 1))
                                if pl.profile.handle == updated_p0.profile.handle {
                                    pr = match Identity.grant_badge(updated_p0.profile, { id: "colossus_slayer", label: "Colossus Slayer" }) {
                                        Ok(np) => np
                                        Err(_) => updated_p0.profile
                                    }
                                    { ..updated_p0, profile: pr, inventory: loot_inv, journal: j1 }
                                } else {
                                    { ..pl, journal: j1 }
                                }
                            })
                            loot_held = List.fold(combined.fight.dropped_loot, 0.U64, |acc, l| acc + (Inventory.count_by_id(loot_inv, l.item_id) - Inventory.count_by_id(updated_p0.inventory, l.item_id)))
                            loot_total = List.fold(combined.fight.dropped_loot, 0.U64, |acc, l| acc + l.quantity)
                            bounty = if (if m.meta_locked { m.boss_defeats } else { m.lifetime_defeats }) == 0 { 200 } else { 0 }
                            next_bank = transfer_safe(m.auction.bank, gold_code, treasury_account, p.profile.handle, bounty, "boss:bounty")
                            {
                                ..m,
                                boss: combined.fight,
                                boss_defeats: m.boss_defeats + 1,
                                lifetime_defeats: if m.meta_locked { m.lifetime_defeats } else { m.lifetime_defeats + 1 },
                                players: rewarded_players,
                                auction: { ..m.auction, bank: next_bank },
                                notice: "@${p.profile.handle} dealt ${U64.to_str(res.damage)}${companion_msg} and SLEW the Ashen Colossus! +${U64.to_str(bounty)} GOLD${if bounty == 0 { " (bounty already claimed)" } else { "" }}, Loot: ${Str.join_with(loot_names, ", ")}${if loot_held < loot_total { " (bag full: some loot could not be carried)" } else { "" }}. VICTORY - the gate stands open! SCORE: ${U64.to_str(total_score({ ..m, players: rewarded_players, boss_defeats: m.boss_defeats + 1 }))} GRADE: ${grade_for(total_score({ ..m, players: rewarded_players, boss_defeats: m.boss_defeats + 1 }), m.boss_defeats + 1, Bool.False)}. Run next for the harder Tier ${U64.to_str(m.boss_defeats + 2)} Colossus (party healed), or quest progress slay_colossus.",
                            }
                        } else if combined.fight.status == PartyWiped {
                            synced_players = List.map(m.players, |pl| match List.find_first(combined.fight.party, |c| c.id == pl.profile.handle) {
                                Ok(c) => { ..pl, health: c.health }
                                Err(_) => if pl.profile.handle == p.profile.handle { updated_p0 } else { pl }
                            })
                            {
                                ..m,
                                boss: combined.fight,
                                players: synced_players,
                                wipes: if m.meta_locked { m.wipes } else { m.wipes + 1 },
                                notice: "DEFEAT: the party was wiped by the Tier ${U64.to_str(m.boss_defeats + 1)} Ashen Colossus. SCORE: ${U64.to_str(total_score({ ..m, players: synced_players }))} GRADE: ${grade_for(total_score({ ..m, players: synced_players }), m.boss_defeats, Bool.True)}. Run next to revive at full HP and retry an eased Colossus (mercy), or restart keeping your setup and hint debt.",
                            }
                        } else {
                            with_tele = match combined.fight.telegraph {
                                None => match Combat.boss_queue_telegraph(combined.fight, "Ash Meteor", 18, Bool.True, 2) {
                                    Ok(tf) => tf
                                    Err(_) => combined.fight
                                }
                                Charging(_) => combined.fight
                            }
                            after_tick = match Combat.boss_tick(with_tele) {
                                Ok(t) => t.fight
                                Err(_) => with_tele
                            }
                            phase_msg = if List.any(combined.events, |ev| match ev { PhaseChanged(_) => Bool.True, _ => Bool.False }) {
                                " [PHASE ${U64.to_str(after_tick.current_phase)}!]"
                            } else {
                                ""
                            }
                            synced_p0 = match List.find_first(after_tick.party, |c| c.id == p.profile.handle) {
                                Ok(c) => { ..updated_p0, health: c.health }
                                Err(_) => updated_p0
                            }
                            # The Vanguard also mends a lone adventurer each round,
                            # so solo HP loss is a race the player can actually win
                            # (potions still matter in later phases/tiers).
                            vanguard_alive = List.any(after_tick.party, |c| c.id == "vanguard" and c.health.hp > 0)
                            mended = if solo and vanguard_alive and synced_p0.health.hp > 0 {
                                healed = Health.heal(synced_p0.health, 12)
                                { ..synced_p0, health: healed.state }
                            } else {
                                synced_p0
                            }
                            # Enrage pressure: past the enrage round the Colossus
                            # burns the attacker harder every round, so stalling
                            # or heal-looping a fight you cannot finish loses.
                            burn = if after_tick.tick >= after_tick.enrage_tick { 8 + (after_tick.tick - after_tick.enrage_tick) * 4 } else { 0 }
                            burned_hp = if burn >= mended.health.hp { 0 } else { mended.health.hp - burn }
                            burned = { ..mended, health: { ..mended.health, hp: burned_hp, alive: burned_hp > 0 } }
                            final_fight0 = { ..after_tick, party: List.map(after_tick.party, |c| if c.id == p.profile.handle { { ..c, health: burned.health } } else { c }) }
                            # Sync every adventurer from the party, not just the
                            # attacker, so boss damage to others is not erased.
                            synced_all = List.map(m.players, |pl| match List.find_first(final_fight0.party, |c| c.id == pl.profile.handle) {
                                Ok(c) => if pl.profile.handle == p.profile.handle { burned } else { { ..pl, health: c.health } }
                                Err(_) => if pl.profile.handle == p.profile.handle { burned } else { pl }
                            })
                            # All adventurers down is a defeat even if the CPU
                            # Vanguard still stands - never a dead-end.
                            wiped = List.all(synced_all, |pl| pl.health.hp == 0)
                            final_fight = if wiped { { ..final_fight0, status: PartyWiped } } else { final_fight0 }
                            danger_msg = if wiped {
                                ""
                            } else if burned.health.hp * 4 <= burned.health.max_hp {
                                " DANGER: your HP is low - use health_potion!"
                            } else if burn > 0 {
                                " DANGER: ENRAGED - the Colossus burns you for ${U64.to_str(burn)} each round and rising. Finish it or fall!"
                            } else if final_fight.enrage_tick <= final_fight.tick + 2 {
                                " DANGER: enrage in ${U64.to_str(final_fight.enrage_tick - final_fight.tick)} round(s) - burn damage starts then!"
                            } else if final_fight.current_phase >= 3 {
                                " DANGER: Cataclysmic Surge phase - finish it or heal!"
                            } else {
                                ""
                            }
                            if wiped {
                                {
                                    ..m,
                                    boss: final_fight,
                                    players: synced_all,
                                    wipes: if m.meta_locked { m.wipes } else { m.wipes + 1 },
                                    notice: "DEFEAT: @${p.profile.handle} struck for ${U64.to_str(res.damage)}${companion_msg} but the party fell to the Tier ${U64.to_str(m.boss_defeats + 1)} Ashen Colossus (boss HP ${U64.to_str(final_fight.boss.health.hp)}/${U64.to_str(final_fight.boss.health.max_hp)}). SCORE: ${U64.to_str(total_score({ ..m, players: synced_all }))} GRADE: ${grade_for(total_score({ ..m, players: synced_all }), m.boss_defeats, Bool.True)}. Run next to revive at full HP and retry an eased Colossus (mercy), or restart keeping your setup and hint debt.",
                                }
                            } else {
                                {
                                    ..m,
                                    boss: final_fight,
                                    players: synced_all,
                                    notice: "@${p.profile.handle} struck Ashen Colossus for ${U64.to_str(res.damage)} dmg (HP ${U64.to_str(final_fight.boss.health.hp)}/${U64.to_str(final_fight.boss.health.max_hp)}, shield ${U64.to_str(final_fight.boss.health.shield)}/${U64.to_str(final_fight.boss.health.max_shield)}).${companion_msg}${phase_msg}${danger_msg}",
                                }
                            }
                        }
                    }
                }
                }
            }
        }
        _ => { ..m, notice: "Usage: boss status | boss attack | boss reset (or next after a victory)" }
    }
}

cmd_duel : Model, U64, List(Str) -> Model
cmd_duel = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        sub = ascii_lower_str(List.get(args, 0) ?? "status")
        match sub {
            "challenge" => {
                peer_handle = Identity.normalize_handle(List.get(args, 1) ?? "")
                stake = parse_u64(List.get(args, 2) ?? "0", 0)
                if bad_num_arg(args, 2) {
                    { ..m, notice: "Usage: duel challenge <peer> [stake] - stake must be a whole number." }
                } else
                match find_player_by_handle(m.players, peer_handle) {
                    Err(_) => { ..m, notice: "Opponent '@${peer_handle}' not found." }
                    Ok(opp) => {
                        if opp.profile.handle == p.profile.handle {
                            { ..m, notice: "Cannot duel yourself." }
                        } else if p.health.hp == 0 or opp.health.hp == 0 {
                            { ..m, notice: "A fallen adventurer cannot duel. Revive via next/restart first." }
                        } else if stake > Currency.balance_of(m.auction.bank, p.profile.handle, gold_code) or stake > Currency.balance_of(m.auction.bank, opp.profile.handle, gold_code) {
                            { ..m, notice: "Duel stake ${U64.to_str(stake)} GOLD exceeds a duelist's balance; challenge rejected." }
                        } else if match m.duel { Active(d) => d.outcome == Pending, None => Bool.False } {
                            { ..m, notice: "A duel is already in progress; finish it first." }
                        } else {
                            match Combat.new_duel(player_to_combatant(p), player_to_combatant(opp), stake, 10, m.seed + p.wins + p.losses + opp.wins + opp.losses) {
                                Err(_) => { ..m, notice: "Could not start duel." }
                                Ok(d0) => {
                                    d1 = match Combat.duel_set_ready(d0, Challenger, Bool.True) {
                                        Ok(x) => x
                                        Err(_) => d0
                                    }
                                    {
                                        ..m,
                                        duel: Active(d1),
                                        duel_stake: stake,
                                        notice: "@${p.profile.handle} challenged @${opp.profile.handle} to a duel (stake ${U64.to_str(stake)} GOLD). Opponent runs 'duel accept'.",
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "accept" => match m.duel {
                None => { ..m, notice: "No active duel challenge." }
                Active(d) => {
                    if p.profile.handle != d.opponent.id {
                        { ..m, notice: "Only @${d.opponent.id} can accept this duel." }
                    } else if Currency.balance_of(m.auction.bank, d.challenger.id, gold_code) < m.duel_stake or Currency.balance_of(m.auction.bank, d.opponent.id, gold_code) < m.duel_stake {
                        { ..m, notice: "Duel stake ${U64.to_str(m.duel_stake)} GOLD can no longer be covered by both duelists; challenge stands - duel cancel to withdraw it." }
                    } else {
                        d1 = match Combat.duel_set_ready(d, Opponent, Bool.True) {
                            Ok(x) => x
                            Err(_) => d
                        }
                        match Combat.duel_start(d1) {
                            Err(_) => { ..m, notice: "Could not start duel." }
                            Ok(started) => {
                                # Escrow both stakes up front so the loser cannot
                                # spend the stake away mid-duel.
                                b1 = transfer_safe(m.auction.bank, gold_code, d.challenger.id, escrow_account, m.duel_stake, "duel:escrow")
                                b2 = transfer_safe(b1, gold_code, d.opponent.id, escrow_account, m.duel_stake, "duel:escrow")
                                {
                                    ..m,
                                    duel: Active(started),
                                    auction: { ..m.auction, bank: b2 },
                                    notice: "Duel started: @${started.challenger.id} vs @${started.opponent.id} (stakes ${U64.to_str(m.duel_stake)} GOLD each escrowed)! Use 'duel attack' or 'duel forfeit'. Arena sport: duel wounds do not carry into the world.",
                                }
                            }
                        }
                    }
                }
            }
            "attack" => match m.duel {
                None => { ..m, notice: "No active duel." }
                Active(d) => if p.profile.handle != d.challenger.id and p.profile.handle != d.opponent.id {
                    { ..m, notice: "Only the duelists (@${d.challenger.id} vs @${d.opponent.id}) can fight this duel." }
                } else { match Combat.duel_step_round(d) {
                    Err(DuelNotActive) => { ..m, notice: "Duel is not active (status: ${duel_status_label(d.status)})." }
                    Ok(next_d) => finalize_or_update_duel(m, next_d)
                } }
            }
            "forfeit" => match m.duel {
                None => { ..m, notice: "No active duel." }
                Active(d) => {
                    if p.profile.handle != d.challenger.id and p.profile.handle != d.opponent.id {
                        { ..m, notice: "Only a duelist can forfeit this duel." }
                    } else {
                    side = if p.profile.handle == d.challenger.id { Challenger } else { Opponent }
                    match Combat.duel_forfeit(d, side) {
                        Err(_) => { ..m, notice: "Duel is already over." }
                        Ok(next_d) => finalize_or_update_duel(m, next_d)
                    }
                    }
                }
            }
            "cancel" => match m.duel {
                None => { ..m, notice: "No active duel challenge to cancel." }
                Active(d) => {
                    if p.profile.handle != d.challenger.id and p.profile.handle != d.opponent.id {
                        { ..m, notice: "Only a duelist can cancel this challenge." }
                    } else if d.status != Lobby {
                        { ..m, notice: "Duel already started; use duel forfeit to concede (escrowed stakes pay the winner)." }
                    } else {
                        { ..m, duel: None, duel_stake: 0, notice: "Duel challenge @${d.challenger.id} vs @${d.opponent.id} cancelled; no stakes were escrowed." }
                    }
                }
            }
            "status" => match m.duel {
                None => { ..m, notice: "No duel in progress." }
                Active(d) => {
                    ..m,
                    notice: "Duel: @${d.challenger.id} (${U64.to_str(d.challenger.health.hp)} HP) vs @${d.opponent.id} (${U64.to_str(d.opponent.health.hp)} HP) Round ${U64.to_str(d.round)} [${duel_status_label(d.status)}]",
                }
            }
            _ => { ..m, notice: "Usage: duel challenge <peer> [stake] | accept | attack | forfeit | cancel | status" }
        }
    }
}

finalize_or_update_duel : Model, Combat.DuelState -> Model
finalize_or_update_duel = |m, d| match d.outcome {
    Pending => {
        ..m,
        duel: Active(d),
        notice: "Duel round ${U64.to_str(d.round)}: @${d.challenger.id} ${U64.to_str(d.challenger.health.hp)} HP vs @${d.opponent.id} ${U64.to_str(d.opponent.health.hp)} HP.",
    }
    Resolved(out) => {
        winner_id = if out.winner == Challenger { d.challenger.id } else { d.opponent.id }
        loser_id = if out.winner == Challenger { d.opponent.id } else { d.challenger.id }
        # Both stakes were escrowed at accept; winner takes the pot.
        next_bank = if m.duel_stake > 0 {
            transfer_safe(m.auction.bank, gold_code, escrow_account, winner_id, m.duel_stake * 2, "duel:stake")
        } else {
            m.auction.bank
        }
        next_players = List.map(m.players, |pl| {
            if pl.profile.handle == winner_id {
                { ..pl, wins: pl.wins + 1 }
            } else if pl.profile.handle == loser_id {
                { ..pl, losses: pl.losses + 1 }
            } else {
                pl
            }
        })
        {
            ..m,
            duel: None,
            duel_stake: 0,
            players: next_players,
            auction: { ..m.auction, bank: next_bank },
            notice: "Duel over! Winner: @${winner_id} (pot paid from escrow: ${U64.to_str(m.duel_stake * 2)} GOLD).",
        }
    }
}

cmd_team : Model, U64, List(Str) -> Model
cmd_team = |m, seat, args| {
    sub = ascii_lower_str(List.get(args, 0) ?? "battle")
    caller = find_player_by_seat(m.players, seat)
    if match caller { Err(_) => Bool.True, Ok(_) => Bool.False } {
        { ..m, notice: "Register first: register <handle> <class> (a lone adventurer is joined by the Guild Vanguard)." }
    } else if match caller { Ok(cp) => cp.health.hp == 0, Err(_) => Bool.False } {
        { ..m, notice: "You have fallen and cannot join a team battle. Revive via next/restart first." }
    } else if sub != "battle" {
        { ..m, notice: "Usage: team battle" }
    } else {
        living = List.keep_if(m.players, |pl| pl.health.hp > 0)
        alpha = if List.len(living) == 1 {
            List.append(List.map(living, player_to_combatant), vanguard_ally)
        } else {
            List.map(living, player_to_combatant)
        }
        match Combat.new_team_battle(alpha, raider_squad, 12, m.seed + m.tick) {
            Err(_) => { ..m, notice: "Could not initialize team battle." }
            Ok(b0) => match Combat.team_run_to_end(b0) {
                Err(_) => { ..m, notice: "Team battle failed to run." }
                Ok(done) => {
                    st = team_status_label(done.status)
                    a_alive = Combat.team_living_count(done.alpha)
                    b_alive = Combat.team_living_count(done.beta)
                    report : TeamReport
                    report = {
                        rounds: done.round,
                        status: st,
                        alpha_alive: a_alive,
                        beta_alive: b_alive,
                        actions: List.len(done.log),
                    }
                    {
                        ..m,
                        last_team_battle: Report(report),
                        notice: "Team Battle: ${st} in ${U64.to_str(done.round)} rounds (Alpha ${U64.to_str(a_alive)} alive vs Beta ${U64.to_str(b_alive)} alive, ${U64.to_str(report.actions)} actions).",
                    }
                }
            }
        }
    }
}

# --- Guilds & Parties ---

cmd_group : Model, U64, Group.Kind, List(Str) -> Model
cmd_group = |m, seat, kind, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        klabel = Group.kind_label(kind)
        sub = ascii_lower_str(List.get(args, 0) ?? "status")
        match sub {
            "create" => {
                gid = ascii_lower_str(List.get(args, 1) ?? "")
                name_parts = List.drop_first(args, 2)
                gname = if List.len(name_parts) == 0 { gid } else { Str.join_with(name_parts, " ") }
                cap = if kind == Guild { 50 } else { 8 }
                match Group.create({ id: gid, kind, name: gname, leader_id: p.profile.handle, privacy: InviteOnly, capacity: cap }) {
                    Err(_) => { ..m, notice: "Usage: ${klabel} create <id> <name>" }
                    Ok(g) => {
                        if has_group_id(m.groups, gid) {
                            { ..m, notice: "Group '${gid}' already exists." }
                        } else {
                            {
                                ..m,
                                groups: List.append(m.groups, g),
                                notice: "Created ${klabel} '${g.settings.name}' (${g.id}) led by @${p.profile.handle}.",
                            }
                        }
                    }
                }
            }
            "invite" => {
                target = Identity.normalize_handle(List.get(args, 1) ?? "")
                if !has_player_handle(m.players, target) {
                    { ..m, notice: "@${target} is not registered; cannot invite a ghost." }
                } else
                match find_group_for_member(m.groups, p.profile.handle, kind) {
                    Err(_) => { ..m, notice: "You are not in a ${klabel}." }
                    Ok(g) => match Group.invite(g, p.profile.handle, target) {
                        Err(PermissionDenied) => { ..m, notice: "Only leader/officer can invite." }
                        Err(AlreadyMember) => { ..m, notice: "@${target} is already a member." }
                        Err(AlreadyInvited) => { ..m, notice: "@${target} already invited." }
                        Err(_) => { ..m, notice: "Could not invite '@${target}'." }
                        Ok(updated) => {
                            ..m,
                            groups: replace_group(m.groups, updated),
                            notice: "Invited @${target} to ${klabel} '${updated.id}'.",
                        }
                    }
                }
            }
            "join" => {
                gid = ascii_lower_str(List.get(args, 1) ?? "")
                match find_group_by_id(m.groups, gid) {
                    Err(_) => { ..m, notice: "Group '${gid}' not found." }
                    Ok(g) => match Group.accept_invite(g, p.profile.handle) {
                        Ok(updated) => {
                            ..m,
                            groups: replace_group(m.groups, updated),
                            notice: "@${p.profile.handle} joined ${klabel} '${updated.id}'.",
                        }
                        Err(_) => match Group.join_public(g, p.profile.handle) {
                            Ok(updated) => {
                                ..m,
                                groups: replace_group(m.groups, updated),
                                notice: "@${p.profile.handle} joined public ${klabel} '${updated.id}'.",
                            }
                            Err(_) => { ..m, notice: "No invite for @${p.profile.handle} to '${gid}'." }
                        }
                    }
                }
            }
            "ready" => {
                flag_word = ascii_lower_str(List.get(args, 1) ?? "on")
                is_ready = flag_word == "on" or flag_word == "yes" or flag_word == "true"
                if !(is_ready or flag_word == "off" or flag_word == "no" or flag_word == "false") {
                    { ..m, notice: "Usage: ${klabel} ready [on|off]" }
                } else
                match find_group_for_member(m.groups, p.profile.handle, kind) {
                    Err(_) => { ..m, notice: "You are not in a ${klabel}." }
                    Ok(g) => {
                        step = if !g.ready_check_active {
                            Group.start_ready_check(g, p.profile.handle)
                        } else {
                            Group.set_ready(g, p.profile.handle, is_ready)
                        }
                        match step {
                            Err(_) => { ..m, notice: "Ready check failed (must be leader/officer to start)." }
                            Ok(updated) => {
                                outcome = ready_outcome_label(Group.ready_check_outcome(updated))
                                {
                                    ..m,
                                    groups: replace_group(m.groups, updated),
                                    notice: "${klabel} '${updated.id}' ready check: ${outcome} (round ${U64.to_str(updated.ready_check_round)}).",
                                }
                            }
                        }
                    }
                }
            }
            "status" => match find_group_for_member(m.groups, p.profile.handle, kind) {
                Err(_) => { ..m, notice: "You are not in a ${klabel}." }
                Ok(g) => {
                    members = List.map(g.members, |mem| "@${mem.user_id}(${Group.role_label(mem.role)}:${Group.ready_label(mem.ready)})")
                    { ..m, notice: "${klabel} '${g.id}' (${g.settings.name}): ${Str.join_with(members, ", ")}" }
                }
            }
            _ => { ..m, notice: "Usage: ${klabel} create <id> <name> | invite <handle> | join <id> | ready | status" }
        }
    }
}

# --- Multi-Channel Chat & DMs ---

cmd_say : Model, U64, List(Str) -> Model
cmd_say = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        chan_name = ascii_lower_str(List.get(args, 0) ?? "")
        body = Str.join_with(List.drop_first(args, 1), " ")
        if body == "" or !(chan_name == "global" or chan_name == "trade" or chan_name == "zone" or chan_name == "room" or chan_name == "guild" or chan_name == "party") {
            { ..m, notice: "Usage: say <global|trade|zone|guild|party> <msg>" }
        } else if chan_name == "guild" and (match find_group_for_member(m.groups, p.profile.handle, Guild) { Err(_) => Bool.True, Ok(_) => Bool.False }) {
            { ..m, notice: "You are not in a guild; guild chat was NOT broadcast. Join one with guild join <id>." }
        } else if chan_name == "party" and (match find_group_for_member(m.groups, p.profile.handle, Party) { Err(_) => Bool.True, Ok(_) => Bool.False }) {
            { ..m, notice: "You are not in a party; party chat was NOT broadcast. Join one with party join <id>." }
        } else {
            channel = resolve_channel(m, p, chan_name)
            match Chat.post(m.chat, { channel, sender: p.profile.handle, body, timestamp_ms: m.clock_ms, reply_to: Err(NoParent) }) {
                Err(RateLimited) => { ..m, notice: "Chat rate limit reached; slow down." }
                Err(_) => { ..m, notice: "Message rejected." }
                Ok(res) => {
                    ..m,
                    chat: res.state,
                    # The view/notice is shared by every seat: only public
                    # channels echo their body there. Zone/guild/party
                    # bodies stay in their channel (read via chat <ch>).
                    notice: if chan_name == "global" or chan_name == "trade" {
                        "[${Chat.channel_label(channel)}] @${p.profile.handle}: ${res.message.body}"
                    } else {
                        "[${Chat.channel_label(channel)}] @${p.profile.handle} posted a message."
                    },
                }
            }
        }
    }
}

cmd_dm : Model, U64, List(Str) -> Model
cmd_dm = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        target = Identity.normalize_handle(List.get(args, 0) ?? "")
        body = Str.join_with(List.drop_first(args, 1), " ")
        if target == "" or body == "" {
            { ..m, notice: "Usage: dm <handle> <msg>" }
        } else if target == p.profile.handle {
            { ..m, notice: "Cannot DM yourself." }
        } else if !has_player_handle(m.players, target) {
            { ..m, notice: "@${target} is not registered; DM not sent." }
        } else {
            channel = Chat.dm_channel(p.profile.handle, target)
            match Chat.post(m.chat, { channel, sender: p.profile.handle, body, timestamp_ms: m.clock_ms, reply_to: Err(NoParent) }) {
                Err(RateLimited) => { ..m, notice: "DM rate limited." }
                Err(BlockedByRecipient) => { ..m, notice: "@${target} has blocked your DMs." }
                Err(_) => { ..m, notice: "DM failed." }
                Ok(res) => {
                    ..m,
                    chat: res.state,
                    notice: "[DM -> @${target}] message sent by @${p.profile.handle} (body stays private).",
                }
            }
        }
    }
}

cmd_chat_view : Model, U64, List(Str) -> Model
cmd_chat_view = |m, seat, args| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "Register first: register <handle> <class>" }
    Ok(p) => {
        chan_name = ascii_lower_str(List.get(args, 0) ?? "global")
        if !(chan_name == "global" or chan_name == "trade" or chan_name == "zone" or chan_name == "room" or chan_name == "guild" or chan_name == "party") {
            { ..m, notice: "Usage: chat [global|trade|zone|guild|party]" }
        } else if chan_name == "guild" and (match find_group_for_member(m.groups, p.profile.handle, Guild) { Err(_) => Bool.True, Ok(_) => Bool.False }) {
            { ..m, notice: "You are not in a guild; there is no guild channel to read." }
        } else if chan_name == "party" and (match find_group_for_member(m.groups, p.profile.handle, Party) { Err(_) => Bool.True, Ok(_) => Bool.False }) {
            { ..m, notice: "You are not in a party; there is no party channel to read." }
        } else {
        channel = resolve_channel(m, p, chan_name)
        msgs = Chat.visible_messages(m.chat, p.profile.handle, channel)
        if List.len(msgs) == 0 {
            { ..m, notice: "[${Chat.channel_label(channel)}] no messages." }
        } else {
            parts = List.map(msgs, |msg| "@${msg.sender}: ${msg.body}")
            { ..m, notice: "[${Chat.channel_label(channel)}] ${Str.join_with(parts, " | ")}" }
        }
        }
    }
}

resolve_channel : Model, PlayerState, Str -> Chat.Channel
resolve_channel = |m, p, raw| match ascii_lower_str(raw) {
    "global" => Global
    "trade" => Trade
    "zone" => Room(p.zone)
    "room" => Room(p.zone)
    "guild" => match find_group_for_member(m.groups, p.profile.handle, Guild) {
        Ok(g) => Guild(g.id)
        Err(_) => Global
    }
    "party" => match find_group_for_member(m.groups, p.profile.handle, Party) {
        Ok(g) => Party(g.id)
        Err(_) => Global
    }
    other => Room(other)
}

# --- Tick / Status / Who ---

cmd_tick : Model, U64, List(Str) -> Model
cmd_tick = |m, seat, args| {
    if match find_player_by_seat(m.players, seat) { Err(_) => Bool.True, Ok(_) => Bool.False } {
        { ..m, notice: "Register first: only a registered adventurer can advance world time." }
    } else if bad_num_arg(args, 0) or (List.get(args, 0) ?? "1") == "0" {
        { ..m, notice: "Usage: tick [n] - n must be a positive whole number (max 100 per command)." }
    } else {
        raw_steps = parse_positive_u64(List.get(args, 0) ?? "1", 1)
        steps = if raw_steps > 100 { 100 } else { raw_steps }
        next_tick = m.tick + steps
        next_npcs = List.map(m.npcs, |n| Npc.advance_to_tick(n, next_tick))
        { ..m, tick: next_tick, npcs: next_npcs, notice: "World tick advanced to ${U64.to_str(next_tick)}.${if raw_steps > 100 { " (capped at 100 steps per command)" } else { "" }}" }
    }
}

capped_u64 : U64, U64 -> U64
capped_u64 = |n, cap| if n > cap { cap } else { n }

player_score : PlayerState -> U64
# Trades earn no score, and every farmable component is capped: duel
# forfeit-wins vs an alt, auction wash buyouts, and boss damage from
# repeated wipe retries can each contribute only a bounded amount, so
# grade S still requires actually defeating higher tiers.
player_score = |p| p.journal.total_xp + capped_u64(p.boss_damage, 1000) + capped_u64(p.wins, 3) * 100 + capped_u64(p.auctions_won, 4) * 25

# S-F bands, all reachable solo: quest XP + capped boss damage reach
# B/C before any kill, claiming the slay quest after a Tier 1 kill
# reaches A, and three tier kills (defeat bonus + XP + damage) reach S
# even after capped hint debt. A wipe caps the grade at D, and a wipe
# with a thin score is an F - loss is never dressed up as a pass.
grade_for : U64, U64, Bool -> Str
grade_for = |score, defeats, wiped| {
    if wiped and score < 650 {
        "F"
    } else if wiped {
        "D"
    } else if defeats >= 3 and score >= 2000 {
        "S"
    } else if defeats >= 1 and score >= 1000 {
        "A"
    } else if score >= 650 {
        "B"
    } else if score >= 300 {
        "C"
    } else if score >= 100 {
        "D"
    } else if score >= 1 {
        "E"
    } else {
        "F"
    }
}

cmd_status : Model, U64 -> Model
cmd_status = |m, seat| match find_player_by_seat(m.players, seat) {
    Err(_) => { ..m, notice: "No character on seat ${U64.to_str(seat)}. Register with: register <handle> <class>" }
    Ok(p) => {
        gold = Currency.balance_of(m.auction.bank, p.profile.handle, gold_code)
        gems = Currency.balance_of(m.auction.bank, p.profile.handle, gems_code)
        shards = match Currency.format_amount(m.auction.bank, shards_code, Currency.balance_of(m.auction.bank, p.profile.handle, shards_code)) {
            Ok(s) => s
            Err(_) => "0.00 SHARDS"
        }
        {
            ..m,
            notice: "@${p.profile.handle} (${Identity.archetype_label(p.profile.archetype)}) @ ${zone_label(p.zone)} | HP ${U64.to_str(p.health.hp)}/${U64.to_str(p.health.max_hp)} | SCORE: ${U64.to_str(total_score(m))} GRADE: ${grade_for(total_score(m), m.boss_defeats, m.boss.status == PartyWiped)} (XP ${U64.to_str(p.journal.total_xp)}, hint debt ${U64.to_str(m.hint_debt)}) | ${U64.to_str(gold)} GOLD, ${U64.to_str(gems)} GEMS, ${shards} | W:${U64.to_str(p.wins)} L:${U64.to_str(p.losses)} BossDmg:${U64.to_str(p.boss_damage)}${if m.boss_defeats > 0 { " | VICTORY: Colossus slain x${U64.to_str(m.boss_defeats)}" } else { "" }}",
        }
    }
}

cmd_who : Model -> Model
cmd_who = |m| {
    if List.len(m.players) == 0 {
        { ..m, notice: "No adventurers registered yet." }
    } else {
        names = List.map(m.players, |p| "@${p.profile.handle}[${p.zone}]")
        { ..m, notice: "Online (${U64.to_str(List.len(m.players))}): ${Str.join_with(names, ", ")}" }
    }
}

help_text : Str
help_text = "GOAL: quest, gear up, slay the Ashen Colossus at the Citadel Gate, then next for a harder tier. Solo: the Guild Vanguard fights and mends beside a lone adventurer. SCORE/GRADE (S-F) are in the view; hint adds SCORE debt that survives restart/quit; a wipe eases the retry (mercy), a win escalates (streak). Cmds: register <h> <class> | hint | next | quit | travel <zone> | talk <npc> | buy <item> [n] | use health_potion | status | quest list|accept|progress | inv | equip <item> | unequip <slot> | trade open|offer|lock|confirm|cancel | ah list|bid|buyout|settle|search|claim | boss status|attack|reset | duel challenge|accept|attack|forfeit|cancel | team battle | guild create|invite|join|ready | say <ch> <msg> | dm <h> <msg> | tick [n] | restart (reset world, keep setup and hint debt; refused while escrow is live) | junk/extra arguments are ERROR with zero change | aliases: atk, go <zone>, q, i, s, heal, n, bag, flee, retry"

# --- Views, Wants & Records JSON ---

total_score : Model -> U64
total_score = |m| {
    raw = List.fold(m.players, 0.U64, |acc, p| acc + player_score(p)) + m.boss_defeats * 500
    if m.hint_debt >= raw { 0 } else { raw - m.hint_debt }
}

danger_line : Model -> Str
danger_line = |m| {
    telegraphed = match m.boss.telegraph {
        Charging(_) => Bool.True
        None => Bool.False
    }
    low_hp = List.any(m.players, |p| p.health.hp > 0 and p.health.hp * 4 <= p.health.max_hp)
    at_gate = List.any(m.players, |p| p.zone == zone_citadel)
    if m.boss.status == Defeated {
        "DANGER: none - the gate stands open. Run next for the harder Tier ${U64.to_str(m.boss_defeats + 1)} Colossus."
    } else if m.boss.status == PartyWiped {
        "DANGER: party wiped! GRADE: F/D on a loss - run next to revive at full HP and retry an eased (mercy) Colossus."
    } else if m.boss.tick + 2 >= m.boss.enrage_tick {
        "DANGER: enrage ${if m.boss.tick >= m.boss.enrage_tick { "ACTIVE - burn damage rises every round" } else { "in ${U64.to_str(m.boss.enrage_tick - m.boss.tick)} round(s)" }}! Finish the Colossus or heal now."
    } else if telegraphed {
        "DANGER: Ash Meteor telegraphed! Heal with use health_potion or finish the Colossus now."
    } else if low_hp {
        "DANGER: an adventurer is at low HP - use health_potion before the next boss attack."
    } else if m.boss.current_phase >= 3 {
        "DANGER: Colossus phase ${U64.to_str(m.boss.current_phase)} (attack ${U64.to_str(m.boss.boss.attack)}) - enrage is near."
    } else if at_gate {
        "DANGER: the Tier ${U64.to_str(m.boss_defeats + 1)} Colossus (attack ${U64.to_str(m.boss.boss.attack)}, phase ${U64.to_str(m.boss.current_phase)}) is active at the Citadel Gate."
    } else {
        "DANGER: low here; the Colossus waits at the Citadel Gate."
    }
}

buttons_line : Model -> Str
buttons_line = |m| {
    # Button row declared in view text for host default-controls; every
    # bracketed label is a complete command verbatim for the current
    # state: no potion button without a potion/hurt adventurer, no buy
    # button when unaffordable/out of stock, no restart button while
    # escrow is live, no quest-accept button while a quest is active
    # (progress/talk/travel for the live objective instead), no equip
    # button for an occupied slot, duel/claim only while live.
    duel_btn = match m.duel {
        None => ""
        Active(d) => if d.status == Lobby { " [duel accept] [duel cancel]" } else { " [duel attack] [duel forfeit]" }
    }
    claim_btn = if List.any(m.escrowed_items, |e| e.recipient != "" and has_player_handle(m.players, e.recipient)) { " [ah claim]" } else { "" }
    base = match List.get(m.players, 0) {
        Err(_) => "Buttons: [register hero warrior] [hint] [help]"
        Ok(p0) => if m.boss.status != Active {
            quest_btn = match List.find_first(p0.journal.entries, |e| e.status == Active and Quest.all_required_done(e)) {
                Ok(entry) => "[quest progress ${entry.def.id}]"
                Err(_) => "[quest list]"
            }
            restart_btn = if escrow_busy(m) { "" } else { " [restart]" }
            "Buttons: [next]${restart_btn} [status] [hint] ${quest_btn}"
        } else if List.all(m.players, |pl| pl.health.hp == 0) {
            restart_btn = if escrow_busy(m) { "" } else { " [restart]" }
            "Buttons: [status] [hint]${restart_btn}"
        } else {
            at_gate = List.any(m.players, |pl| pl.zone == zone_citadel and pl.health.hp > 0)
            hurt_with_potion = List.any(m.players, |pl| pl.health.hp > 0 and pl.health.hp < pl.health.max_hp and Inventory.count_by_id(pl.inventory, "health_potion") > 0)
            potion_btn = if hurt_with_potion { " [use health_potion]" } else { "" }
            # Affordable, in-stock potion purchase for a hurt adventurer
            # with none in the bag, standing where the quartermaster is.
            qm_stock = match find_npc(m.npcs, "quartermaster") {
                Ok(npc) => match List.find_first(npc.stock, |v| v.item_id == "health_potion") {
                    Ok(v) => v.stock
                    Err(_) => 0
                }
                Err(_) => 0
            }
            buy_btn = if !hurt_with_potion and p0.health.hp > 0 and p0.health.hp < p0.health.max_hp and Inventory.count_by_id(p0.inventory, "health_potion") == 0 and p0.zone == zone_town and qm_stock > 0 and Currency.balance_of(m.auction.bank, p0.profile.handle, gold_code) >= 25 {
                " [buy health_potion]"
            } else {
                ""
            }
            equip_btn = match List.find_first(p0.inventory.bag, |stack| match stack.def.slot {
                Equip(slot) => Inventory.get_slot(p0.inventory.equipment, slot) == Empty
                None => Bool.False
            }) {
                Ok(stack) => " [equip ${stack.def.id}]"
                Err(_) => ""
            }
            objective_btn = match List.find_first(p0.journal.entries, |e| e.status == Active) {
                Ok(entry) => match List.find_first(entry.objectives, |o| o.progress < o.required) {
                    Err(_) => " [quest progress ${entry.def.id}]"
                    Ok(obj) => match obj.kind {
                        Talk(npc_id) => match find_npc(m.npcs, npc_id) {
                            Ok(npc) => if Npc.advance_to_tick(npc, m.tick).current_location == p0.zone {
                                " [talk ${npc_id}]"
                            } else {
                                " [travel ${Npc.advance_to_tick(npc, m.tick).current_location}]"
                            }
                            Err(_) => ""
                        }
                        Reach(zone) => if p0.zone == zone { "" } else { " [travel ${zone}]" }
                        _ => ""
                    }
                }
                Err(_) => match List.find_first(p0.journal.entries, |e| e.status == Available) {
                    Ok(entry) => " [quest accept ${entry.def.id}]"
                    Err(_) => ""
                }
            }
            if at_gate {
                "Buttons: [boss attack]${potion_btn}${buy_btn} [hint] [status] [travel town-square]"
            } else {
                travel_btn = if Str.contains(objective_btn, "[travel ") or p0.zone == zone_citadel { "" } else { " [travel citadel-gate]" }
                "Buttons: [hint] [status]${objective_btn}${equip_btn}${potion_btn}${buy_btn}${travel_btn} [boss status]"
            }
        }
    }
    "${base}${duel_btn}${claim_btn}"
}

view_hint_line : Model -> Str
view_hint_line = |m| match List.get(m.players, 0) {
    # The standing view carries GOAL/DANGER/SCORE/GRADE for free, but
    # the detailed next-objective hint is the paid assist (hint debt);
    # printing it here would make that debt meaningless. Terminal
    # states name their free next step instead.
    Ok(_) => if m.boss.status == Defeated {
        "Hint: victory - run next for the harder tier (free)."
    } else if m.boss.status == PartyWiped {
        "Hint: defeat - run next to revive and retry eased by mercy (free)."
    } else {
        "Hint: run hint for the next objective (+${U64.to_str(hint_cost)} SCORE debt, cap ${U64.to_str(hint_debt_cap)}, survives restart); GOAL and Buttons above are free."
    }
    Err(_) => "Hint: register <handle> <class> to begin; solo players are joined by the Guild Vanguard at the boss."
}

view : Model -> Str
view = |m| {
    active_ah = List.count_if(m.auction.listings, |l| l.status == Active)
    open_trades = List.count_if(m.trades, |t| t.phase != Executed and t.phase != Cancelled)
    conserved = if Currency.conserved(m.auction.bank) { "OK" } else { "DRIFT" }
    players_line = if List.len(m.players) == 0 {
        "Adventurers: (none yet)"
    } else {
        parts = List.map(m.players, |p| {
            g = Currency.balance_of(m.auction.bank, p.profile.handle, gold_code)
            "@${p.profile.handle}(${Identity.archetype_label(p.profile.archetype)}@${p.zone},${U64.to_str(g)}g,score ${U64.to_str(player_score(p))},HP ${U64.to_str(p.health.hp)}/${U64.to_str(p.health.max_hp)})"
        })
        "Adventurers: ${Str.join_with(parts, " ")}"
    }
    Str.join_with(
        [
            "GUILDHALL FRONTIER  tick=${U64.to_str(m.tick)}  seed=${U64.to_str(m.seed)}  ledger=${conserved}",
            "SCORE: ${U64.to_str(total_score(m))}${if m.hint_debt > 0 { " (hint debt -${U64.to_str(m.hint_debt)})" } else { "" }} | GRADE: ${grade_for(total_score(m), m.boss_defeats, m.boss.status == PartyWiped)} | GOAL: quest, gear up, slay the Tier ${U64.to_str(m.boss_defeats + 1)} Ashen Colossus at the Citadel Gate, then next for a harder tier (defeats: ${U64.to_str(m.boss_defeats)}, wipes: ${U64.to_str(m.wipes)}, mercy: ${U64.to_str(m.mercy)}, streak: ${U64.to_str(m.streak)})${if List.len(m.players) == 1 { " | Solo: Guild Vanguard (CPU companion) fights and mends beside you" } else { "" }}",
            "Zones: ${Str.join_with(all_zones, " | ")}",
            "Boss: ${m.boss.boss.name} HP ${U64.to_str(m.boss.boss.health.hp)}/${U64.to_str(m.boss.boss.health.max_hp)} shield ${U64.to_str(m.boss.boss.health.shield)}/${U64.to_str(m.boss.boss.health.max_shield)} (P${U64.to_str(m.boss.current_phase)}, ${boss_status_label(m.boss.status)}, round ${U64.to_str(m.boss.tick)}/${U64.to_str(m.boss.enrage_tick)} to enrage) | Defeats: ${U64.to_str(m.boss_defeats)}",
            danger_line(m),
            view_hint_line(m),
            "Market: ${U64.to_str(active_ah)} active AH | ${U64.to_str(open_trades)} open trades | ${U64.to_str(List.len(m.groups))} groups | ${U64.to_str(List.len(m.chat.messages))} msgs",
            players_line,
            buttons_line(m),
            m.notice,
        ],
        "\n",
    )
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[\"players\",\"chat\"],\"requests\":[]}"

records : Model -> Str
records = |m| {
    player_names = List.map(m.players, |p| quote_json(p.profile.handle))
    players_json = List.map(m.players, |p| {
        g = Currency.balance_of(m.auction.bank, p.profile.handle, gold_code)
        "{\"handle\":${quote_json(p.profile.handle)},\"class\":${quote_json(Identity.archetype_label(p.profile.archetype))},\"zone\":${quote_json(p.zone)},\"gold\":${U64.to_str(g)},\"xp\":${U64.to_str(p.journal.total_xp)},\"wins\":${U64.to_str(p.wins)},\"boss_damage\":${U64.to_str(p.boss_damage)},\"trades\":${U64.to_str(p.trades_completed)},\"profile\":${Identity.encode_profile_json(p.profile)}}"
    })
    score_total = total_score(m)
    active_ah = List.count_if(m.auction.listings, |l| l.status == Active)
    sold_ah = List.count_if(m.auction.listings, |l| l.status == Sold or l.status == Buyout)
    fees_collected = Currency.balance_of(m.auction.bank, fee_account, gold_code)
    trades_done = List.count_if(m.trades, |t| t.phase == Executed)
    conserved = if Currency.conserved(m.auction.bank) { "true" } else { "false" }
    outcome = if m.boss.status == PartyWiped { "defeat" } else if m.boss_defeats > 0 { "victory" } else { "in_progress" }
    summary = "Guildhall Frontier: ${U64.to_str(List.len(m.players))} players, ${U64.to_str(active_ah)} active AH, ${U64.to_str(trades_done)} trades, boss HP ${U64.to_str(m.boss.boss.health.hp)}/${U64.to_str(m.boss.boss.health.max_hp)}"
    app_result = "{\"app_id\":\"guildhall-frontier\",\"result_kind\":\"match\",\"players\":[${Str.join_with(player_names, ",")}],\"score\":${U64.to_str(score_total)},\"outcome\":\"${outcome}\",\"summary\":${quote_json(summary)}}"
    market_json = "{\"active_listings\":${U64.to_str(active_ah)},\"settled_sales\":${U64.to_str(sold_ah)},\"fee_pool_gold\":${U64.to_str(fees_collected)},\"trades_executed\":${U64.to_str(trades_done)},\"currency_conserved\":${conserved}}"
    groups_json = Str.join_with(List.map(m.groups, Group.encode_group_json), ",")
    graph_json = build_graph_json(m)
    "{\"app_id\":\"guildhall-frontier\",\"seed\":${U64.to_str(m.seed)},\"tick\":${U64.to_str(m.tick)},\"active_players\":[${Str.join_with(players_json, ",")}],\"market_summary\":${market_json},\"boss_hp\":${U64.to_str(m.boss.boss.health.hp)},\"boss_max_hp\":${U64.to_str(m.boss.boss.health.max_hp)},\"boss_phase\":${U64.to_str(m.boss.current_phase)},\"boss_status\":\"${boss_status_label(m.boss.status)}\",\"boss_defeats\":${U64.to_str(m.boss_defeats)},\"boss_tier\":${U64.to_str(m.boss_defeats + 1)},\"grade\":\"${grade_for(score_total, m.boss_defeats, m.boss.status == PartyWiped)}\",\"hint_debt\":${U64.to_str(m.hint_debt)},\"mercy\":${U64.to_str(m.mercy)},\"streak\":${U64.to_str(m.streak)},\"wipes\":${U64.to_str(m.wipes)},\"lifetime_defeats\":${U64.to_str(m.lifetime_defeats)},\"groups\":[${groups_json}],\"chat_count\":${U64.to_str(List.len(m.chat.messages))},\"graph\":${graph_json},\"app_result\":${app_result}}"
}

build_graph_json : Model -> Str
build_graph_json = |m| {
    zone_nodes = List.map(all_zones, |z| "{\"id\":${quote_json("zone:${z}")},\"kind\":\"zone\",\"label\":${quote_json(zone_label(z))}}")
    player_nodes = List.map(m.players, |p| "{\"id\":${quote_json("player:${p.profile.handle}")},\"kind\":\"player\",\"label\":${quote_json(p.profile.handle)}}")
    group_nodes = List.map(m.groups, |g| "{\"id\":${quote_json("group:${g.id}")},\"kind\":${quote_json(Group.kind_label(g.kind))},\"label\":${quote_json(g.settings.name)}}")
    loc_edges = List.map(m.players, |p| "{\"from\":${quote_json("player:${p.profile.handle}")},\"to\":${quote_json("zone:${p.zone}")},\"rel\":\"in_zone\"}")
    trade_edges = List.fold(m.trades, [], |acc, t| {
        if t.phase == Executed {
            List.append(acc, "{\"from\":${quote_json("player:${t.party_a}")},\"to\":${quote_json("player:${t.party_b}")},\"rel\":\"traded\"}")
        } else {
            acc
        }
    })
    guild_edges = List.fold(m.groups, [], |acc, g| {
        List.fold(g.members, acc, |a2, mem| {
            List.append(a2, "{\"from\":${quote_json("player:${mem.user_id}")},\"to\":${quote_json("group:${g.id}")},\"rel\":\"member_of\"}")
        })
    })
    nodes = List.concat(List.concat(zone_nodes, player_nodes), group_nodes)
    edges = List.concat(List.concat(loc_edges, trade_edges), guild_edges)
    "{\"nodes\":[${Str.join_with(nodes, ",")}],\"edges\":[${Str.join_with(edges, ",")}]}"
}

# --- Lossless Snapshot / Restore ---

snapshot : Model -> Str
snapshot = |m| {
    entries = List.map(m.history, |h| "${U64.to_str(h.seat)}:${encode_snap_cmd(h.cmd)}")
    body = Str.join_with(entries, ";")
    # Additive format: a campaign with no meta (no hint debt, mercy,
    # streak, wipes or lifetime defeats) snapshots byte-identically to
    # legacy GF1. Once meta exists the snapshot is GF2, and restore
    # replays the same history with meta accrual enabled, rebuilding
    # debt/mercy/streak exactly (including across restart entries).
    if m.hint_debt + m.mercy + m.streak + m.wipes + m.lifetime_defeats == 0 {
        "GF1|${U64.to_str(m.seed)}|${body}"
    } else {
        "GF2|${U64.to_str(m.seed)}|${body}"
    }
}

restore : Str -> Model
restore = |raw| {
    parts = Str.split_on(raw, "|")
    tag = List.get(parts, 0) ?? ""
    if List.len(Str.to_utf8(raw)) > 262144 or List.len(parts) != 3 or !(tag == "GF1" or tag == "GF2") {
        init(0)
    } else {
        seed_str = List.get(parts, 1) ?? "0"
        match U64.from_str(seed_str) {
            Err(_) => init(0)
            Ok(seed) => {
                body = List.get(parts, 2) ?? ""
                # Legacy GF1 replays with meta accrual locked, so an old
                # save (free hints, un-eased retries, first-kill bounty
                # per board) restores exactly as it played and
                # re-snapshots byte-identically. GF2 accrues meta.
                start = { ..init(seed), meta_locked: tag == "GF1" }
                if body == "" {
                    { ..start, meta_locked: Bool.False }
                } else {
                    entries = Str.split_on(body, ";")
                    # Forgery bounds: at most 2000 entries replay, seats
                    # must be whole numbers <= 999, commands <= 1000
                    # chars, whole snapshot <= 256 KiB (checked above).
                    # Junk entries are zero-change ERRORs on replay, so
                    # a forged history cannot smuggle state past the
                    # same validation live commands face.
                    folded = List.fold(entries, { model: start, count: 0.U64 }, |acc, entry| {
                        colon = find_first_byte(Str.to_utf8(entry), 58)
                        match colon {
                            Err(_) => acc
                            Ok(pos) => {
                                bs = Str.to_utf8(entry)
                                seat_str = RocText.text_of(List.sublist(bs, { start: 0, len: pos }))
                                cmd_enc = RocText.text_of(List.drop_first(bs, pos + 1))
                                match U64.from_str(seat_str) {
                                    Err(_) => acc
                                    Ok(seat) => if acc.count >= 2000 or seat > 999 or List.len(Str.to_utf8(cmd_enc)) > 1000 {
                                        acc
                                    } else {
                                        { model: update(acc.model, seat, decode_snap_cmd(cmd_enc)), count: acc.count + 1 }
                                    }
                                }
                            }
                        }
                    })
                    { ..folded.model, meta_locked: Bool.False }
                }
            }
        }
    }
}

encode_snap_cmd : Str -> Str
encode_snap_cmd = |text| {
    out = List.fold(Str.to_utf8(text), [], |acc, b| {
        if b == 37 { List.concat(acc, [37, 50, 53]) } # % -> %25
        else if b == 59 { List.concat(acc, [37, 51, 66]) } # ; -> %3B
        else if b == 124 { List.concat(acc, [37, 55, 67]) } # | -> %7C
        else if b == 10 { List.concat(acc, [37, 48, 65]) } # \n -> %0A
        else { List.append(acc, b) }
    })
    RocText.text_of(out)
}

decode_snap_cmd : Str -> Str
decode_snap_cmd = |text| {
    bs = Str.to_utf8(text)
    n = List.len(bs)
    res = List.fold(bs, { out: [], skip: 0.U64, idx: 0.U64 }, |acc, b| {
        if acc.skip > 0 {
            { ..acc, skip: acc.skip - 1, idx: acc.idx + 1 }
        } else if b == 37 and acc.idx + 2 < n {
            c1 = List.get(bs, acc.idx + 1) ?? 0
            c2 = List.get(bs, acc.idx + 2) ?? 0
            if c1 == 50 and c2 == 53 { { out: List.append(acc.out, 37), skip: 2, idx: acc.idx + 1 } }
            else if c1 == 51 and c2 == 66 { { out: List.append(acc.out, 59), skip: 2, idx: acc.idx + 1 } }
            else if c1 == 55 and c2 == 67 { { out: List.append(acc.out, 124), skip: 2, idx: acc.idx + 1 } }
            else if c1 == 48 and c2 == 65 { { out: List.append(acc.out, 10), skip: 2, idx: acc.idx + 1 } }
            else { { out: List.append(acc.out, b), skip: 0, idx: acc.idx + 1 } }
        } else {
            { out: List.append(acc.out, b), skip: 0, idx: acc.idx + 1 }
        }
    })
    RocText.text_of(res.out)
}

# --- Pure Helpers ---

ensure_party_member : Combat.BossFight, PlayerState -> Combat.BossFight
ensure_party_member = |fight, p| {
    c = player_to_combatant(p)
    if List.any(fight.party, |m| m.id == c.id) {
        sync_party_combatant(fight, p)
    } else {
        { ..fight, party: List.append(fight.party, c) }
    }
}

sync_party_combatant : Combat.BossFight, PlayerState -> Combat.BossFight
sync_party_combatant = |fight, p| {
    c = player_to_combatant(p)
    { ..fight, party: List.map(fight.party, |m| if m.id == c.id { { ..c, health: if c.health.hp > m.health.hp { c.health } else { m.health } } } else { m }) }
}

transfer_safe : Currency.Bank, Str, Str, Str, U64, Str -> Currency.Bank
transfer_safe = |bank, currency, from_acc, to_acc, amount, memo| {
    if amount == 0 {
        bank
    } else {
        match Currency.transfer(bank, currency, from_acc, to_acc, amount, memo) {
            Ok(nb) => nb
            Err(_) => bank
        }
    }
}

add_item_by_id : Inventory.State, Str, U64 -> Inventory.State
add_item_by_id = |inv, item_id, qty| match lookup_item(item_id) {
    Err(_) => inv
    Ok(def) => match Inventory.add_item(inv, def, qty) {
        Ok(next) => next
        Err(_) => inv
    }
}

remove_item_safe : Inventory.State, Str, U64 -> Inventory.State
remove_item_safe = |inv, item_id, qty| match Inventory.remove_item(inv, item_id, qty) {
    Ok(next) => next
    Err(_) => inv
}

find_player_by_seat : List(PlayerState), U64 -> Try(PlayerState, [NotFound])
find_player_by_seat = |players, seat| List.find_first(players, |p| p.seat == seat)

find_player_by_handle : List(PlayerState), Str -> Try(PlayerState, [NotFound])
find_player_by_handle = |players, handle| List.find_first(players, |p| p.profile.handle == handle)

has_player_seat : List(PlayerState), U64 -> Bool
has_player_seat = |players, seat| List.any(players, |p| p.seat == seat)

has_player_handle : List(PlayerState), Str -> Bool
has_player_handle = |players, handle| List.any(players, |p| p.profile.handle == handle)

replace_player : List(PlayerState), PlayerState -> List(PlayerState)
replace_player = |players, updated| List.map(players, |p| if p.seat == updated.seat { updated } else { p })

find_npc : List(Npc.State), Str -> Try(Npc.State, [NotFound])
find_npc = |npcs, npc_id| List.find_first(npcs, |n| n.def.id == npc_id)

replace_npc : List(Npc.State), Npc.State -> List(Npc.State)
replace_npc = |npcs, updated| List.map(npcs, |n| if n.def.id == updated.def.id { updated } else { n })

find_vendor_for_item : List(Npc.State), Str, Str -> Try(Npc.State, [NotFound])
find_vendor_for_item = |npcs, item_id, zone| {
    in_zone = List.find_first(npcs, |n| {
        n.current_location == zone and List.any(n.stock, |v| v.item_id == item_id)
    })
    match in_zone {
        Ok(v) => Ok(v)
        Err(_) => Err(NotFound)
    }
}

find_bag_index : List(Inventory.ItemStack), Str -> Try(U64, [NotFound])
find_bag_index = |bag, item_id| {
    res = List.fold_until(bag, { idx: 0.U64, found: Bool.False }, |acc, s| {
        if s.def.id == item_id { Break({ idx: acc.idx, found: Bool.True }) }
        else { Continue({ idx: acc.idx + 1, found: Bool.False }) }
    })
    if res.found { Ok(res.idx) } else { Err(NotFound) }
}

find_active_trade_for : List(Trade.Session), Str -> Try(Trade.Session, [NotFound])
find_active_trade_for = |trades, handle| {
    List.fold(trades, Err(NotFound), |acc, t| {
        is_open = t.phase != Executed and t.phase != Cancelled
        is_party = t.party_a == handle or t.party_b == handle
        if is_open and is_party { Ok(t) } else { acc }
    })
}

replace_trade : List(Trade.Session), Trade.Session -> List(Trade.Session)
replace_trade = |trades, updated| List.map(trades, |t| if t.id == updated.id { updated } else { t })

find_group_by_id : List(Group.State), Str -> Try(Group.State, [NotFound])
find_group_by_id = |groups, gid| List.find_first(groups, |g| g.id == gid)

has_group_id : List(Group.State), Str -> Bool
has_group_id = |groups, gid| List.any(groups, |g| g.id == gid)

find_group_for_member : List(Group.State), Str, Group.Kind -> Try(Group.State, [NotFound])
find_group_for_member = |groups, handle, kind| {
    List.find_first(groups, |g| g.kind == kind and Group.is_member(g, handle))
}

replace_group : List(Group.State), Group.State -> List(Group.State)
replace_group = |groups, updated| List.map(groups, |g| if g.id == updated.id { updated } else { g })

format_trade_status : Trade.Session -> Str
format_trade_status = |s| {
    "Trade #${U64.to_str(s.id)} [${trade_phase_label(s.phase)}] rev=${U64.to_str(s.revision)} @${s.party_a}(lock:${bool_str(s.lock_a)},conf:${bool_str(s.confirm_a)},${U64.to_str(s.offer_a.amount)} ${s.offer_a.currency}) <-> @${s.party_b}(lock:${bool_str(s.lock_b)},conf:${bool_str(s.confirm_b)},${U64.to_str(s.offer_b.amount)} ${s.offer_b.currency})"
}

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

trade_phase_label : Trade.Phase -> Str
trade_phase_label = |ph| match ph {
    Open => "open"
    Locked => "locked"
    Confirmed => "confirmed"
    Executed => "executed"
    Cancelled => "cancelled"
}

quest_status_label : Quest.Status -> Str
quest_status_label = |s| match s {
    Locked => "locked"
    Available => "available"
    Active => "active"
    Completed => "completed"
    Failed => "failed"
}

boss_status_label : Combat.BossStatus -> Str
boss_status_label = |s| match s {
    Active => "active"
    Defeated => "defeated"
    PartyWiped => "party_wiped"
}

duel_status_label : Combat.DuelStatus -> Str
duel_status_label = |s| match s {
    Lobby => "lobby"
    Active => "active"
    Finished => "finished"
    Forfeited => "forfeited"
}

team_status_label : Combat.TeamStatus -> Str
team_status_label = |s| match s {
    Ongoing => "ongoing"
    AlphaWon => "alpha_won"
    BetaWon => "beta_won"
    Draw => "draw"
}

ready_outcome_label : Group.ReadyOutcome -> Str
ready_outcome_label = |r| match r {
    Inactive => "inactive"
    InProgress => "in_progress"
    AllReady => "all_ready"
    HasNotReady => "has_not_ready"
}

apply_i64_bonus : U64, I64 -> U64
apply_i64_bonus = |base, bonus| {
    if bonus >= 0 {
        add_u = parse_u64(I64.to_str(bonus), 0)
        base + add_u
    } else {
        base
    }
}

parse_u64 : Str, U64 -> U64
parse_u64 = |s, fallback| match U64.from_str(trim_str(s)) {
    Ok(n) => n
    Err(_) => fallback
}

parse_positive_u64 : Str, U64 -> U64
parse_positive_u64 = |s, fallback| {
    n = parse_u64(s, fallback)
    if n == 0 { fallback } else { n }
}

split_words : Str -> List(Str)
split_words = |text| List.keep_if(Str.split_on(RocText.text_of(List.map(Str.to_utf8(trim_str(text)), |b| if b == 9 { 32 } else { b })), " "), |part| part != "")

trim_str : Str -> Str
trim_str = |text| {
    bs = Str.to_utf8(text)
    start = List.fold_until(bs, 0.U64, |i, b| if RocText.is_space(b) { Continue(i + 1) } else { Break(i) })
    end = List.fold(bs, { idx: 0.U64, last: 0.U64 }, |acc, b| {
        next_last = if RocText.is_space(b) { acc.last } else { acc.idx + 1 }
        { idx: acc.idx + 1, last: next_last }
    }).last
    if start >= end { "" } else { RocText.text_of(List.sublist(bs, { start, len: end - start })) }
}

ascii_lower_str : Str -> Str
ascii_lower_str = |s| RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

ascii_upper_str : Str -> Str
ascii_upper_str = |s| RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

find_first_byte : List(U8), U8 -> Try(U64, [NotFound])
find_first_byte = |bs, target| {
    res = List.fold_until(bs, { idx: 0.U64, found: Bool.False }, |acc, b| {
        if b == target { Break({ idx: acc.idx, found: Bool.True }) }
        else { Continue({ idx: acc.idx + 1, found: Bool.False }) }
    })
    if res.found { Ok(res.idx) } else { Err(NotFound) }
}

quote_json : Str -> Str
quote_json = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    RocText.text_of(List.append(escaped, 34))
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

# True when an optional numeric argument is present but not a whole number.
bad_num_arg : List(Str), U64 -> Bool
bad_num_arg = |args, idx| match List.get(args, idx) {
    Err(_) => Bool.False
    Ok(raw) => match U64.from_str(trim_str(raw)) {
        Ok(_) => Bool.False
        Err(_) => Bool.True
    }
}

repeat_cmd : Model, U64, Str, U64 -> Model
repeat_cmd = |m, seat, cmd, times| {
    if times == 0 {
        m
    } else {
        repeat_cmd(update(m, seat, cmd), seat, cmd, times - 1)
    }
}

# Drive a boss campaign to a terminal defeat: attack while active, next
# after each victory (harder tier), stop on party wipe. Fuel-bounded.
fight_until_wipe : Model, U64, U64 -> Model
fight_until_wipe = |m, seat, fuel| {
    if fuel == 0 or m.boss.status == PartyWiped {
        m
    } else if m.boss.status == Defeated {
        fight_until_wipe(update(m, seat, "next"), seat, fuel - 1)
    } else {
        fight_until_wipe(update(m, seat, "boss attack"), seat, fuel - 1)
    }
}

run_script : Model, List({ seat : U64, cmd : Str }) -> Model
run_script = |start, steps| List.fold(steps, start, |acc, s| update(acc, s.seat, s.cmd))

# --- Expect Tests ---

# Oracle: Registration, Identity validation, starter currencies & conservation invariant.
expect {
    m0 = init(42)
    m1 = run_script(m0, [
        { seat: 1, cmd: "register Alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 3, cmd: "register admin rogue" },
    ])
    List.len(m1.players) == 2 and
        Currency.balance_of(m1.auction.bank, "alice", gold_code) == 500 and
        Currency.balance_of(m1.auction.bank, "bob", gems_code) == 10 and
        Currency.conserved(m1.auction.bank) and
        Str.contains(m1.notice, "Invalid handle")
}

# Oracle: Multi-zone travel, NPC dialogue, vendor purchase, and quest DAG completion.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "quest accept frontier_welcome" },
        { seat: 1, cmd: "talk herald" },
        { seat: 1, cmd: "buy iron_helm 1" },
        { seat: 1, cmd: "travel market-exchange" },
        { seat: 1, cmd: "quest progress frontier_welcome" },
    ])
    match find_player_by_seat(m1.players, 1) {
        Err(_) => Bool.False
        Ok(p) =>
            p.zone == zone_market and
                Inventory.count_by_id(p.inventory, "iron_helm") == 1 and
                p.journal.total_xp == 100 and
                Currency.balance_of(m1.auction.bank, "alice", gold_code) == 555 and
                Currency.conserved(m1.auction.bank)
    }
}

# Oracle: Inventory equip/unequip updates equipment slots & preserves invariants.
expect {
    m1 = run_script(init(11), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "equip iron_sword" },
        { seat: 1, cmd: "equip leather_vest" },
        { seat: 1, cmd: "unequip weapon" },
    ])
    match find_player_by_seat(m1.players, 1) {
        Err(_) => Bool.False
        Ok(p) =>
            Inventory.invariants_hold(p.inventory) and
                Inventory.get_slot(p.inventory.equipment, Armor) != Empty and
                Inventory.get_slot(p.inventory.equipment, Weapon) == Empty
    }
}

# Oracle: Two-phase atomic escrow trade proves bait-and-switch resets BOTH locks,
# stale confirm revision fails, and valid confirm transfers gold + items atomically.
expect {
    after_bait = run_script(init(99), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob ranger" },
        { seat: 1, cmd: "trade open bob" },
        { seat: 1, cmd: "trade offer gold 100" },
        { seat: 2, cmd: "trade offer item relic_shard 1" },
        { seat: 1, cmd: "trade lock" },
        { seat: 2, cmd: "trade lock" },
        { seat: 1, cmd: "trade offer gold 1" },
    ])
    bait_ok = match find_active_trade_for(after_bait.trades, "alice") {
        Err(_) => Bool.False
        Ok(s) => !s.lock_a and !s.lock_b and s.phase == Open and s.revision == 3
    }
    after_stale = update(after_bait, 1, "trade confirm 2")
    after_exec = run_script(after_stale, [
        { seat: 1, cmd: "trade lock" },
        { seat: 2, cmd: "trade lock" },
        { seat: 1, cmd: "trade confirm 3" },
        { seat: 2, cmd: "trade confirm 3" },
    ])
    bait_ok and
        Currency.balance_of(after_exec.auction.bank, "alice", gold_code) == 499 and
        Currency.balance_of(after_exec.auction.bank, "bob", gold_code) == 501 and
        Currency.conserved(after_exec.auction.bank) and
        List.any(after_exec.trades, |t| t.phase == Executed)
}

# Oracle: Auction House list, bid, outbid refund, search, buyout, and expiry settle conserve supply.
expect {
    m1 = run_script(init(55), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 3, cmd: "register cara rogue" },
        { seat: 1, cmd: "ah list relic_shard 50 150 GOLD 5" },
        { seat: 2, cmd: "ah bid 1 60" },
        { seat: 3, cmd: "ah bid 1 80" },
        { seat: 2, cmd: "ah search rare" },
    ])
    refunded_bob = Currency.balance_of(m1.auction.bank, "bob", gold_code) == 500
    escrowed_cara = Currency.balance_of(m1.auction.bank, escrow_account, gold_code) == 80
    m2 = update(m1, 2, "ah buyout 1")
    after_buyout_ok = Currency.balance_of(m2.auction.bank, "cara", gold_code) == 500 and
        Currency.balance_of(m2.auction.bank, escrow_account, gold_code) == 0 and
        Currency.conserved(m2.auction.bank) and
        match find_player_by_seat(m2.players, 2) {
            Ok(p) => Inventory.count_by_id(p.inventory, "relic_shard") == 2 and p.auctions_won == 1
            Err(_) => Bool.False
        }
    m3 = run_script(m2, [
        { seat: 1, cmd: "ah list health_potion 20 100 GOLD 2" },
        { seat: 3, cmd: "ah bid 2 30" },
        { seat: 1, cmd: "tick 3" },
        { seat: 1, cmd: "ah settle 2" },
    ])
    refunded_bob and escrowed_cara and after_buyout_ok and Currency.conserved(m3.auction.bank) and
        Str.contains(m3.notice, "Settled 1")
}

# Oracle: Boss fight progresses & resets, 1v1 duel resolves cleanly, team battle terminates.
expect {
    m1 = run_script(init(123), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 1, cmd: "equip iron_sword" },
        { seat: 1, cmd: "travel citadel-gate" },
        { seat: 1, cmd: "boss attack" },
        { seat: 1, cmd: "duel challenge bob 25" },
        { seat: 2, cmd: "duel accept" },
        { seat: 1, cmd: "duel attack" },
        { seat: 1, cmd: "duel forfeit" },
        { seat: 1, cmd: "team battle" },
    ])
    m1.boss.boss.health.hp < m1.boss.boss.health.max_hp and
        Currency.balance_of(m1.auction.bank, "bob", gold_code) == 525 and
        Currency.balance_of(m1.auction.bank, "alice", gold_code) == 475 and
        Currency.conserved(m1.auction.bank) and
        match m1.last_team_battle {
            Report(r) => r.rounds > 0 and r.actions > 0
            None => Bool.False
        }
}

# Oracle: Guilds, ready check convergence, multi-channel chat, and private DMs.
expect {
    m1 = run_script(init(77), [
        { seat: 1, cmd: "register alice cleric" },
        { seat: 2, cmd: "register bob warrior" },
        { seat: 1, cmd: "guild create dawn Dawn Order" },
        { seat: 1, cmd: "guild invite bob" },
        { seat: 2, cmd: "guild join dawn" },
        { seat: 1, cmd: "guild ready" },
        { seat: 2, cmd: "guild ready" },
        { seat: 1, cmd: "say global Hello Frontier!" },
        { seat: 1, cmd: "say guild Ready for the Citadel?" },
        { seat: 1, cmd: "dm bob Secret trade tip" },
    ])
    guild_ready = match find_group_by_id(m1.groups, "dawn") {
        Ok(g) => Group.is_all_ready(g)
        Err(_) => Bool.False
    }
    dm_msgs = Chat.visible_messages(m1.chat, "bob", Chat.dm_channel("alice", "bob"))
    guild_ready and List.len(m1.chat.messages) == 3 and List.len(dm_msgs) == 1 and
        !Str.contains(m1.notice, "Secret trade tip") and Str.contains(m1.notice, "DM")
}

# Oracle: records emits valid JSON via RocJson with app_result, graph, market_summary, and
# snapshot/restore performs an exact lossless round-trip.
expect {
    m1 = run_script(init(314), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 1, cmd: "say global Trade; meet | now!" },
        { seat: 1, cmd: "guild create iron Iron Guild" },
        { seat: 1, cmd: "boss attack" },
    ])
    snap = snapshot(m1)
    m2 = restore(snap)
    rec = records(m1)
    json_ok = match RocJson.decode(rec) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    m2 == m1 and json_ok and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"match\"") and
        Str.contains(rec, "\"graph\"") and
        Str.contains(rec, "\"market_summary\"") and
        restore("garbage") == init(0)
}

# Quarter fixes: zones gate talk/boss, score is visible, duel griefing closed,
# boss bounty is first-kill only, unregistered seats cannot wipe the world.
expect {
    m1 = run_script(init(7), [{ seat: 1, cmd: "register alice warrior" }])
    talk_far = update(m1, 1, "talk warden")
    boss_far = update(m1, 1, "boss attack")
    Str.contains(talk_far.notice, "Citadel") and Str.contains(boss_far.notice, "Citadel") and
        Str.contains(update(m1, 1, "status").notice, "SCORE:") and
        Str.contains(update(m1, 9, "reset").notice, "Register first")
}
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 3, cmd: "register carol rogue" },
    ])
    rich_stake = update(m1, 1, "duel challenge bob 99999")
    started = run_script(m1, [{ seat: 1, cmd: "duel challenge bob 25" }, { seat: 2, cmd: "duel accept" }])
    bystander = update(started, 3, "duel forfeit")
    Str.contains(rich_stake.notice, "stake") and Str.contains(bystander.notice, "duelist") and
        (match bystander.duel { Active(_) => Bool.True, None => Bool.False })
}

# Solo progression: one player, guided by hint, completes the quest chain to a
# milestone (slay_colossus accepted, at the gate, geared) and the CPU Vanguard
# companion strikes beside them so boss HP falls faster than a lone hit.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "quest accept frontier_welcome" },
        { seat: 1, cmd: "talk herald" },
        { seat: 1, cmd: "travel market-exchange" },
        { seat: 1, cmd: "quest progress frontier_welcome" },
        { seat: 1, cmd: "quest accept woods_patrol" },
        { seat: 1, cmd: "travel whispering-woods" },
        { seat: 1, cmd: "talk scout" },
        { seat: 1, cmd: "quest progress woods_patrol" },
        { seat: 1, cmd: "quest accept slay_colossus" },
        { seat: 1, cmd: "equip iron_sword" },
        { seat: 1, cmd: "equip leather_vest" },
        { seat: 1, cmd: "travel citadel-gate" },
    ])
    hinted = update(m1, 1, "hint")
    struck = update(m1, 1, "boss attack")
    match find_player_by_seat(m1.players, 1) {
        Err(_) => Bool.False
        Ok(p) =>
            p.journal.total_xp == 250 and p.zone == zone_citadel and
                Str.contains(hinted.notice, "boss attack") and
                Str.contains(struck.notice, "Guild Vanguard strikes") and
                struck.boss.boss.health.hp < struck.boss.boss.health.max_hp and
                Str.contains(view(struck), "SCORE:") and Str.contains(view(struck), "GRADE:") and
                Str.contains(view(struck), "GOAL:") and
                Str.contains(view(struck), "DANGER:") and
                Str.contains(view(struck), "Buttons: [boss attack]") and
                Str.contains(view(struck), "Hint:")
    }
}

# Aliases canonicalise before history recording, so snapshot replay is exact;
# next is gated while the boss stands and view declares a button row.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "go citadel" },
        { seat: 1, cmd: "atk" },
        { seat: 1, cmd: "s" },
    ])
    recorded = List.map(m1.history, |h| h.cmd)
    gated = update(m1, 1, "n")
    recorded == ["register alice warrior", "travel citadel", "boss attack", "status"] and
        restore(snapshot(m1)) == m1 and
        Str.contains(gated.notice, "still stands") and
        Str.contains(view(init(1)), "Buttons: [register hero warrior]")
}

# Post-victory progression: a defeated boss can be replaced via next with a
# harder tier (more max HP/attack) and a fully healed party; a wiped party
# revives the same way instead of dead-ending fallen.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "travel citadel-gate" },
    ])
    won = { ..m1, boss: { ..m1.boss, status: Defeated }, boss_defeats: 1 }
    harder = update(won, 1, "next")
    wiped = { ..m1, boss: { ..m1.boss, status: PartyWiped } }
    revived = update(wiped, 1, "boss reset")
    harder.boss.status == Active and
        harder.boss.boss.health.max_hp > m1.boss.boss.health.max_hp and
        harder.boss.boss.attack > m1.boss.boss.attack and
        Str.contains(harder.notice, "Tier 2") and
        Str.contains(view(won), "Buttons: [next]") and
        revived.boss.status == Active and
        (match find_player_by_seat(revived.players, 1) {
            Ok(p) => p.health.hp == p.health.max_hp
            Err(_) => Bool.False
        })
}

# Win to completion (solo): quest chain, gear up, repeat boss attack until
# the Tier 1 Colossus falls; grade/GOAL/buttons show, next preserves setup
# (handle, gear, gold) and spawns a harder tier; snapshot replay is exact.
expect {
    geared = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "quest accept frontier_welcome" },
        { seat: 1, cmd: "talk herald" },
        { seat: 1, cmd: "travel market-exchange" },
        { seat: 1, cmd: "quest progress frontier_welcome" },
        { seat: 1, cmd: "quest accept woods_patrol" },
        { seat: 1, cmd: "travel whispering-woods" },
        { seat: 1, cmd: "talk scout" },
        { seat: 1, cmd: "quest progress woods_patrol" },
        { seat: 1, cmd: "quest accept slay_colossus" },
        { seat: 1, cmd: "equip iron_sword" },
        { seat: 1, cmd: "equip leather_vest" },
        { seat: 1, cmd: "travel citadel-gate" },
    ])
    won = repeat_cmd(geared, 1, "boss attack", 20)
    claimed = update(won, 1, "quest progress slay_colossus")
    harder = update(claimed, 1, "next")
    won.boss.status == Defeated and won.boss_defeats == 1 and
        Str.contains(claimed.notice, "Completed") and
        Str.contains(view(won), "GOAL:") and Str.contains(view(won), "GRADE:") and
        Str.contains(view(won), "Buttons: [next] [restart]") and
        harder.boss.status == Active and
        harder.boss.boss.health.max_hp > won.boss.boss.health.max_hp and
        restore(snapshot(harder)) == harder and
        (match find_player_by_seat(harder.players, 1) {
            Ok(p) => p.profile.handle == "alice" and p.health.hp == p.health.max_hp and
                Inventory.get_slot(p.inventory.equipment, Weapon) != Empty and
                Currency.balance_of(harder.auction.bank, "alice", gold_code) >= 500
            Err(_) => Bool.False
        })
}

# Lose to completion: escalating tiers (plus enrage burn) eventually wipe the
# solo party - a reachable DEFEAT terminal state, not a dead-end - and next
# revives at full HP preserving handle and gear.
expect {
    geared = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "equip iron_sword" },
        { seat: 1, cmd: "equip leather_vest" },
        { seat: 1, cmd: "travel citadel-gate" },
    ])
    wiped = fight_until_wipe(geared, 1, 400)
    revived = update(wiped, 1, "next")
    wiped.boss.status == PartyWiped and
        Str.contains(wiped.notice, "DEFEAT") and
        Str.contains(view(wiped), "DANGER:") and
        Str.contains(view(wiped), "Buttons: [next] [restart]") and
        Str.contains(records(wiped), "\"outcome\":\"defeat\"") and
        revived.boss.status == Active and
        restore(snapshot(revived)) == revived and
        (match find_player_by_seat(revived.players, 1) {
            Ok(p) => p.profile.handle == "alice" and p.health.hp == p.health.max_hp and
                Inventory.get_slot(p.inventory.equipment, Weapon) != Empty
            Err(_) => Bool.False
        })
}

# Restart/reset preserves setup, capital aliases work, unknown words never
# decompose into single-key commands, and invalid numbers/channels/ghosts
# get feedback instead of silent defaults.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 1, cmd: "travel citadel-gate" },
        { seat: 1, cmd: "boss attack" },
    ])
    restarted = update(m1, 1, "RESET")
    unknown = update(m1, 1, "bossattack")
    gibberish = update(m1, 1, "zzzz")
    bad_tick = update(m1, 1, "tick banana")
    bad_buy = update(m1, 1, "buy iron_helm 0")
    bad_chan = update(m1, 1, "say nowhere hello")
    ghost_dm = update(m1, 1, "dm nobody hello")
    blank = update(m1, 1, "")
    List.len(restarted.players) == 2 and restarted.boss_defeats == 0 and
        restarted.boss.boss.health.hp == restarted.boss.boss.health.max_hp and
        Str.contains(restarted.notice, "setup preserved") and
        restore(snapshot(restarted)) == restarted and
        Str.contains(unknown.notice, "ERROR: unknown command") and unknown.boss.boss.health.hp == m1.boss.boss.health.hp and
        Str.contains(gibberish.notice, "ERROR: unknown command") and
        Str.contains(bad_tick.notice, "ERROR: Usage: tick") and bad_tick.tick == m1.tick and
        Str.contains(bad_buy.notice, "ERROR:") and Str.contains(bad_buy.notice, "qty") and
        Str.contains(bad_chan.notice, "ERROR: Usage: say") and
        Str.contains(ghost_dm.notice, "not registered") and
        Str.contains(blank.notice, "ERROR: empty command") and blank.history == m1.history and blank.clock_ms == m1.clock_ms
}

# Duel stakes escrow at accept (loser cannot spend them away), challenge can
# be cancelled before accept, and un-coverable trade offers are rejected.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 1, cmd: "duel challenge bob 25" },
    ])
    cancelled = update(m1, 1, "duel cancel")
    accepted = run_script(m1, [{ seat: 2, cmd: "duel accept" }])
    escrowed = Currency.balance_of(accepted.auction.bank, "alice", gold_code) == 475 and
        Currency.balance_of(accepted.auction.bank, "bob", gold_code) == 475 and
        Currency.balance_of(accepted.auction.bank, escrow_account, gold_code) == 50
    settled = update(accepted, 1, "duel forfeit")
    rich_offer = run_script(m1, [
        { seat: 1, cmd: "trade open bob" },
        { seat: 1, cmd: "trade offer gold 99999" },
    ])
    (match cancelled.duel { None => Bool.True, Active(_) => Bool.False }) and
        escrowed and
        Currency.balance_of(settled.auction.bank, "bob", gold_code) == 525 and
        Currency.balance_of(settled.auction.bank, escrow_account, gold_code) == 0 and
        Currency.conserved(settled.auction.bank) and
        Str.contains(rich_offer.notice, "Offer rejected")
}

# Second pass: exact arity + case canonicalisation. Extra arguments and
# junk-suffixed aliases are rejected with a notice and no state change;
# capitalised commands/subcommands work and record canonically; tabs
# separate words; unregistered seats cannot tick/settle; guild chat by a
# non-member is not broadcast to global; buttons are state-aware.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
    ])
    quest_btn = Str.contains(view(m1), "[quest accept frontier_welcome]")
    at_gate = update(m1, 1, "travel citadel-gate")
    no_dead_potion_btn = Str.contains(view(at_gate), "Buttons: [boss attack]") and
        !Str.contains(view(at_gate), "[use health_potion]")
    shouted = update(at_gate, 1, "BOSS\tAttack")
    atk_junk = update(at_gate, 1, "atk junk")
    restart_junk = update(at_gate, 1, "restart junk")
    boss_junk = update(at_gate, 1, "boss attack junk")
    ghost_tick = update(m1, 9, "tick 5")
    ghost_settle = update(m1, 9, "ah settle")
    guild_leak = update(m1, 1, "say guild secret plans")
    # Alice is unequipped and Bob's presence means no Vanguard strike, so
    # her single hit is absorbed by the Colossus shield (30 at Tier 1):
    # HP alone does not move, HP+shield does. Junk commands chip neither.
    shouted.boss.boss.health.hp + shouted.boss.boss.health.shield < at_gate.boss.boss.health.hp + at_gate.boss.boss.health.shield and
        Str.contains(shouted.notice, "struck Ashen Colossus") and
        (match List.get(shouted.history, List.len(shouted.history) - 1) {
            Ok(h) => h.cmd == "boss attack"
            Err(_) => Bool.False
        }) and
        Str.contains(atk_junk.notice, "ERROR: unknown command") and atk_junk.history == at_gate.history and atk_junk.boss.boss.health.hp + atk_junk.boss.boss.health.shield == at_gate.boss.boss.health.hp + at_gate.boss.boss.health.shield and
        Str.contains(restart_junk.notice, "ERROR:") and restart_junk.history == at_gate.history and List.len(restart_junk.players) == 2 and restart_junk.boss.boss.health.hp + restart_junk.boss.boss.health.shield == at_gate.boss.boss.health.hp + at_gate.boss.boss.health.shield and
        Str.contains(boss_junk.notice, "ERROR:") and boss_junk.history == at_gate.history and boss_junk.boss.boss.health.hp + boss_junk.boss.boss.health.shield == at_gate.boss.boss.health.hp + at_gate.boss.boss.health.shield and
        Str.contains(ghost_tick.notice, "Register first") and ghost_tick.tick == m1.tick and
        Str.contains(ghost_settle.notice, "Register first") and
        Str.contains(guild_leak.notice, "NOT broadcast") and List.len(guild_leak.chat.messages) == List.len(m1.chat.messages) and
        quest_btn and no_dead_potion_btn
}

# Second pass: farmable score components are capped, restart refuses to
# destroy live escrow, enrage tightens per tier, and forged snapshot
# entries (oversized seat) are clamped while legacy entries replay.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
    ])
    farmed = match find_player_by_seat(m1.players, 1) {
        Ok(p) => player_score({ ..p, wins: 30, auctions_won: 30, boss_damage: 9999 })
        Err(_) => 0
    }
    trading = update(m1, 1, "trade open bob")
    refused = update(trading, 1, "restart")
    freed = run_script(trading, [{ seat: 1, cmd: "trade cancel" }, { seat: 1, cmd: "restart" }])
    forged = restore("GF1|7|1000:register eve warrior;1:register alice warrior")
    farmed == 1400 and
        Str.contains(refused.notice, "Restart refused") and
        (match find_active_trade_for(refused.trades, "alice") { Ok(_) => Bool.True, Err(_) => Bool.False }) and
        Str.contains(freed.notice, "setup preserved") and List.len(freed.players) == 2 and
        init_boss(1, 1).enrage_tick == 12 and init_boss(1, 4).enrage_tick == 9 and init_boss(1, 9).enrage_tick == 7 and
        List.len(forged.players) == 1 and
        (match find_player_by_seat(forged.players, 1) {
            Ok(p) => p.profile.handle == "alice"
            Err(_) => Bool.False
        })
}

# Second pass: NPC talk follows the schedule (Herald is at the Market
# Exchange on ticks 15-19), and a fallen adventurer cannot self-revive
# with a potion, duel, or join a team battle.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 1, cmd: "tick 14" },
    ])
    herald_gone = update(m1, 1, "talk herald")
    herald_found = run_script(m1, [{ seat: 1, cmd: "travel market-exchange" }, { seat: 1, cmd: "talk herald" }])
    dead = match find_player_by_seat(m1.players, 1) {
        Ok(p) => { ..m1, players: replace_player(m1.players, { ..p, health: { ..p.health, hp: 0, alive: Bool.False } }) }
        Err(_) => m1
    }
    Str.contains(herald_gone.notice, "Market Exchange") and
        Str.contains(herald_found.notice, "Herald Lyra") and
        Str.contains(update(dead, 1, "use health_potion").notice, "fallen") and
        Str.contains(update(dead, 1, "duel challenge bob").notice, "fallen") and
        Str.contains(update(dead, 1, "team battle").notice, "fallen")
}

# Campaign to completion, win then lose in one continuous solo run:
# quest chain -> Tier 1 victory (grade/GOAL/buttons) -> next -> harder
# tiers with tightening enrage eventually wipe the party (DEFEAT, not a
# dead-end) -> next revives with setup preserved; snapshot replay exact.
expect {
    geared = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "quest accept frontier_welcome" },
        { seat: 1, cmd: "talk herald" },
        { seat: 1, cmd: "travel market-exchange" },
        { seat: 1, cmd: "quest progress frontier_welcome" },
        { seat: 1, cmd: "quest accept woods_patrol" },
        { seat: 1, cmd: "travel whispering-woods" },
        { seat: 1, cmd: "talk scout" },
        { seat: 1, cmd: "quest progress woods_patrol" },
        { seat: 1, cmd: "quest accept slay_colossus" },
        { seat: 1, cmd: "equip iron_sword" },
        { seat: 1, cmd: "equip leather_vest" },
        { seat: 1, cmd: "travel citadel-gate" },
    ])
    won = repeat_cmd(geared, 1, "boss attack", 20)
    tier2 = update(won, 1, "next")
    wiped = fight_until_wipe(tier2, 1, 400)
    revived = update(wiped, 1, "next")
    won.boss.status == Defeated and won.boss_defeats == 1 and
        Str.contains(view(won), "GOAL:") and Str.contains(view(won), "GRADE:") and
        tier2.boss.status == Active and tier2.boss.enrage_tick == 11 and
        wiped.boss.status == PartyWiped and wiped.boss_defeats >= 1 and
        Str.contains(wiped.notice, "DEFEAT") and
        Str.contains(view(wiped), "DANGER:") and Str.contains(view(wiped), "Buttons: [next] [restart]") and
        revived.boss.status == Active and restore(snapshot(revived)) == revived and
        (match find_player_by_seat(revived.players, 1) {
            Ok(p) => p.profile.handle == "alice" and p.health.hp == p.health.max_hp
            Err(_) => Bool.False
        })
}

# Third pass: hint debt cannot be laundered by restart/quit/restore,
# junk is ERROR with zero change, and every state labels
# GOAL/DANGER/SCORE/GRADE with verbatim state-aware buttons.
expect {
    m1 = run_script(init(7), [{ seat: 1, cmd: "register alice warrior" }])
    hinted = run_script(m1, [{ seat: 1, cmd: "hint" }, { seat: 1, cmd: "hint" }])
    restarted = update(hinted, 1, "restart")
    quit = update(hinted, 1, "quit")
    capped = repeat_cmd(m1, 1, "hint", 20)
    junk = update(hinted, 1, "boss frobnicate")
    junk2 = update(hinted, 1, "travel nowhere")
    junk3 = update(m1, 2, "register bob wizard")
    hinted.hint_debt == 40 and restarted.hint_debt == 40 and quit.hint_debt == 40 and
        Str.contains(quit.notice, "SCORE:") and capped.hint_debt == 300 and
        Str.starts_with(snapshot(hinted), "GF2|7|") and restore(snapshot(hinted)) == hinted and
        Str.contains(junk.notice, "ERROR:") and junk.history == hinted.history and
        junk.clock_ms == hinted.clock_ms and junk.hint_debt == 40 and
        junk.boss.boss.health.hp == hinted.boss.boss.health.hp and
        Str.contains(junk2.notice, "ERROR:") and junk2.history == hinted.history and
        Str.contains(junk3.notice, "ERROR:") and List.len(junk3.players) == 1 and
        Str.contains(view(m1), "SCORE:") and Str.contains(view(m1), "GRADE: F") and
        Str.contains(view(m1), "GOAL:") and Str.contains(view(m1), "DANGER:") and
        Str.contains(view(m1), "Buttons: [hint] [status] [quest accept frontier_welcome] [equip iron_sword]")
}

# Third pass: win escalates (streak), loss eases (mercy) and grades F,
# and every S-F band is reachable at its stated threshold.
expect {
    m1 = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "travel citadel-gate" },
    ])
    won = { ..m1, boss: { ..m1.boss, status: Defeated }, boss_defeats: 1 }
    harder = update(won, 1, "next")
    wiped = { ..m1, boss: { ..m1.boss, status: PartyWiped } }
    revived = update(wiped, 1, "next")
    harder.streak == 1 and harder.mercy == 0 and
        harder.boss.boss.health.max_hp == 310 and harder.boss.boss.attack == 36 and
        harder.boss.enrage_tick == 11 and
        Str.contains(view(wiped), "GRADE: F") and Str.contains(view(wiped), "DANGER:") and
        revived.mercy == 1 and revived.streak == 0 and
        revived.boss.boss.health.max_hp == 205 and revived.boss.boss.attack == 26 and
        revived.boss.boss.health.max_shield == 25 and revived.boss.enrage_tick == 14 and
        grade_for(2000, 3, Bool.False) == "S" and grade_for(1000, 1, Bool.False) == "A" and
        grade_for(650, 0, Bool.False) == "B" and grade_for(300, 0, Bool.False) == "C" and
        grade_for(100, 0, Bool.False) == "D" and grade_for(1, 0, Bool.False) == "E" and
        grade_for(0, 0, Bool.False) == "F" and grade_for(100, 0, Bool.True) == "F" and
        grade_for(900, 1, Bool.True) == "D"
}

# Third pass: buttons omit dead/unaffordable actions - no restart while
# escrow is live, buy-potion only when hurt, potionless, in town and
# able to pay, quest-progress (not accept) once objectives are done.
expect {
    duo = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 2, cmd: "register bob mage" },
        { seat: 1, cmd: "trade open bob" },
    ])
    escrowed_win = { ..duo, boss: { ..duo.boss, status: Defeated } }
    solo = run_script(init(7), [{ seat: 1, cmd: "register alice warrior" }])
    hurt = match find_player_by_seat(solo.players, 1) {
        Ok(p) => { ..solo, players: replace_player(solo.players, { ..p, health: { ..p.health, hp: 10 }, inventory: remove_item_safe(p.inventory, "health_potion", 2) }) }
        Err(_) => solo
    }
    hurt_poor = { ..hurt, auction: { ..hurt.auction, bank: transfer_safe(hurt.auction.bank, gold_code, "alice", treasury_account, 490, "test:drain") } }
    quest_done = run_script(solo, [
        { seat: 1, cmd: "quest accept frontier_welcome" },
        { seat: 1, cmd: "talk herald" },
        { seat: 1, cmd: "travel market-exchange" },
    ])
    Str.contains(view(escrowed_win), "Buttons: [next] [status]") and
        !Str.contains(view(escrowed_win), "[restart]") and
        Str.contains(view(hurt), "[buy health_potion]") and
        !Str.contains(view(hurt), "[use health_potion]") and
        !Str.contains(view(hurt_poor), "[buy health_potion]") and
        Str.contains(view(quest_done), "[quest progress frontier_welcome]") and
        !Str.contains(view(quest_done), "[quest accept")
}

# Third pass: legacy GF1 snapshots are preserved byte-identically
# (fresh and hint-bearing), forged non-numeric seats are skipped, GF2
# round-trips meta, and alt-seat registration is capped.
expect {
    legacy = "GF1|7|1:register alice warrior;1:hint"
    restored_legacy = restore(legacy)
    forged = restore("GF1|7|x:register eve warrior;1:register alice warrior")
    hinted = run_script(init(7), [
        { seat: 1, cmd: "register alice warrior" },
        { seat: 1, cmd: "hint" },
    ])
    crowd = run_script(init(7), [
        { seat: 1, cmd: "register aaa warrior" },
        { seat: 2, cmd: "register bbb warrior" },
        { seat: 3, cmd: "register ccc warrior" },
        { seat: 4, cmd: "register ddd warrior" },
        { seat: 5, cmd: "register eee warrior" },
        { seat: 6, cmd: "register fff warrior" },
        { seat: 7, cmd: "register ggg warrior" },
        { seat: 8, cmd: "register hhh warrior" },
    ])
    ninth = update(crowd, 9, "register iii warrior")
    snapshot(init(7)) == "GF1|7|" and
        restored_legacy.hint_debt == 0 and snapshot(restored_legacy) == legacy and
        List.len(forged.players) == 1 and
        Str.starts_with(snapshot(hinted), "GF2|7|") and restore(snapshot(hinted)) == hinted and
        List.len(crowd.players) == 8 and List.len(ninth.players) == 8 and
        Str.contains(ninth.notice, "ERROR:")
}
