import inn.Inn
import rpg.Health
import rpg.Inventory
import rpg.Npc
import rpg.Quest
import rpg.Combat
import econ.Currency
import json.JsonText
import lib.RocText
import midway.CommandLog

## Legend of the Red Dragon (LORD)-inspired daily-turn fantasy tavern BBS door RPG.
## Integrates id-dragon-inn (daily tavern turns & cellar orders), id-rpg-core
## (Health, Inventory, Npc, Quest DAG, Combat duels & multi-phase boss), and
## id-economy (Currency.Bank with full conservation-of-supply verification).

Location : [Inn, Forest, Armory, Bank, Healer, Master, DragonLair]

Encounter : {
    id : Str,
    name : Str,
    min_level : U64,
    hp : U64,
    max_hp : U64,
    attack : U64,
    defense : U64,
    xp : U64,
    gold : U64,
    quest_tag : Str,
}

ActiveMode : [
    Explore,
    ForestFight(Box(Encounter)),
    MasterDuel(Box(Combat.DuelState)),
    DragonFight(Box(Combat.BossFight)),
]

ShopItem : {
    id : Str,
    alias : Str,
    price : U64,
    def : Inventory.ItemDef,
}

# Keep a small mode tag on the turn state and share each immutable
# encounter and the loadout across turns. Only the changing combat
# branch needs a new record. Saves still contain the DI1 command tape.
exploring : ActiveMode -> Bool
exploring = |mode| match mode {
    Explore => Bool.True
    _ => Bool.False
}

Model : {
    seed : U64,
    rng : U64,
    location : Location,
    mode : ActiveMode,
    inn_state : Inn.State,
    fights_left : U64,
    max_fights : U64,
    level : U64,
    xp : U64,
    hero_hp : Health.State,
    inv : Box(Inventory.State),
    bank : Currency.Bank,
    npcs : List(Npc.State),
    journal : Quest.Journal,
    kills : U64,
    dragon_slain : U64,
    wins : U64,
    prestige : U64,
    hints_used : U64,
    undos_used : U64,
    assist_debt : U64,
    events : List(Str),
    command_log : List(Str),
    notice : Str,
    inspect : Str,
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
# Constants & Item Catalog
# ---------------------------------------------------------------------------

currency_code : Str
currency_code = "GLD"

starting_treasury : U64
starting_treasury = 1000000

starting_gold : U64
starting_gold = 120

daily_max_fights : U64
daily_max_fights = 10

inn_rest_cost : U64
inn_rest_cost = 10

healer_cost : U64
healer_cost = 15

tonic_heal_amount : U64
tonic_heal_amount = 25

max_command_log : U64
max_command_log = 2000

max_event_log : U64
max_event_log = 24

# Assist economy: hints and undos are capped per saga and each costs
# score. The debt is recorded on the DI1 tape itself ('hint' commands and
# 'assist' undo markers), and reset/next carry it over, so neither undo
# nor reset nor a snapshot restore can refund it.
max_hints : U64
max_hints = 20

max_undos : U64
max_undos = 20

assist_cost : U64
assist_cost = 25

xp_for_next : U64 -> U64
xp_for_next = |level| level * 40

base_max_hp : U64 -> U64
base_max_hp = |level| 40 + (level - 1) * 15

base_attack : U64 -> U64
base_attack = |level| 6 + (level - 1) * 4

base_defense : U64 -> U64
base_defense = |level| 2 + (level - 1) * 2

base_speed : U64 -> U64
base_speed = |level| 10 + (level - 1) * 2

twig_club : Inventory.ItemDef
twig_club = {
    id: "stick",
    name: "Twig Club",
    weight: 2,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Weapon),
    stats: { attack: 2, defense: 0, magic: 0, speed: 0, max_hp: 0 },
    max_durability: 0,
    tags: ["weapon", "starter"],
}

cloth_tunic : Inventory.ItemDef
cloth_tunic = {
    id: "tunic",
    name: "Cloth Tunic",
    weight: 2,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Armor),
    stats: { attack: 0, defense: 1, magic: 0, speed: 0, max_hp: 0 },
    max_durability: 0,
    tags: ["armor", "starter"],
}

iron_dagger : Inventory.ItemDef
iron_dagger = {
    id: "dagger",
    name: "Iron Dagger",
    weight: 2,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Weapon),
    stats: { attack: 5, defense: 0, magic: 0, speed: 2, max_hp: 0 },
    max_durability: 30,
    tags: ["weapon"],
}

short_sword : Inventory.ItemDef
short_sword = {
    id: "short_sword",
    name: "Short Sword",
    weight: 4,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Weapon),
    stats: { attack: 9, defense: 0, magic: 0, speed: 1, max_hp: 0 },
    max_durability: 45,
    tags: ["weapon"],
}

broad_sword : Inventory.ItemDef
broad_sword = {
    id: "long_sword",
    name: "Broad Sword",
    weight: 6,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Weapon),
    stats: { attack: 14, defense: 0, magic: 0, speed: 0, max_hp: 0 },
    max_durability: 60,
    tags: ["weapon"],
}

dragon_bane : Inventory.ItemDef
dragon_bane = {
    id: "dragon_bane",
    name: "Dragonbane",
    weight: 7,
    max_stack: 1,
    unique: Bool.True,
    slot: Equip(Weapon),
    stats: { attack: 24, defense: 2, magic: 0, speed: 2, max_hp: 0 },
    max_durability: 80,
    tags: ["weapon", "legendary"],
}

leather_mail : Inventory.ItemDef
leather_mail = {
    id: "leather",
    name: "Leather Mail",
    weight: 5,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Armor),
    stats: { attack: 0, defense: 4, magic: 0, speed: 0, max_hp: 0 },
    max_durability: 35,
    tags: ["armor"],
}

chain_hauberk : Inventory.ItemDef
chain_hauberk = {
    id: "chain",
    name: "Chain Hauberk",
    weight: 9,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Armor),
    stats: { attack: 0, defense: 8, magic: 0, speed: 0, max_hp: 0 },
    max_durability: 50,
    tags: ["armor"],
}

wyrm_plate : Inventory.ItemDef
wyrm_plate = {
    id: "plate",
    name: "Wyrmplate",
    weight: 12,
    max_stack: 1,
    unique: Bool.True,
    slot: Equip(Armor),
    stats: { attack: 0, defense: 14, magic: 0, speed: 0, max_hp: 10 },
    max_durability: 70,
    tags: ["armor", "legendary"],
}

red_tonic : Inventory.ItemDef
red_tonic = {
    id: "tonic",
    name: "Red Tonic",
    weight: 1,
    max_stack: 10,
    unique: Bool.False,
    slot: None,
    stats: Inventory.zero_stats,
    max_durability: 0,
    tags: ["consumable", "heal"],
}

dragon_scale : Inventory.ItemDef
dragon_scale = {
    id: "dragon_scale",
    name: "Red Dragon Scale",
    weight: 1,
    max_stack: 10,
    unique: Bool.False,
    slot: None,
    stats: Inventory.zero_stats,
    max_durability: 0,
    tags: ["trophy", "dragon"],
}

ember_gem : Inventory.ItemDef
ember_gem = {
    id: "ember_gem",
    name: "Ember Gem",
    weight: 1,
    max_stack: 10,
    unique: Bool.False,
    slot: None,
    stats: Inventory.zero_stats,
    max_durability: 0,
    tags: ["trophy", "gem"],
}

shop_catalog : List(ShopItem)
shop_catalog = [
    { id: "dagger", alias: "iron_dagger", price: 40, def: iron_dagger },
    { id: "short_sword", alias: "sword", price: 90, def: short_sword },
    { id: "long_sword", alias: "broadsword", price: 180, def: broad_sword },
    { id: "dragon_bane", alias: "dragonbane", price: 360, def: dragon_bane },
    { id: "leather", alias: "mail", price: 45, def: leather_mail },
    { id: "chain", alias: "hauberk", price: 110, def: chain_hauberk },
    { id: "plate", alias: "wyrmplate", price: 260, def: wyrm_plate },
    { id: "tonic", alias: "potion", price: 25, def: red_tonic },
]

resolve_loot_def : Str -> Try(Inventory.ItemDef, [NotFound])
resolve_loot_def = |item_id| {
    if item_id == "dragon_scale" { Ok(dragon_scale) }
    else if item_id == "ember_gem" { Ok(ember_gem) }
    else { Err(NotFound) }
}

find_shop_item : Str -> Try(ShopItem, [NotFound])
find_shop_item = |raw| {
    key = normalize_item_key(raw)
    List.fold_until(shop_catalog, Err(NotFound), |_acc, item| {
        if item.id == key or item.alias == key {
            Break(Ok(item))
        } else {
            Continue(Err(NotFound))
        }
    })
}

normalize_item_key : Str -> Str
normalize_item_key = |raw| {
    q = RocText.lowercase(Str.trim(raw))
    if q == "shortsword" { "short_sword" }
    else if q == "short sword" { "short_sword" }
    else if q == "longsword" { "long_sword" }
    else if q == "long sword" { "long_sword" }
    else if q == "broad sword" { "long_sword" }
    else if q == "iron dagger" { "dagger" }
    else if q == "leather mail" { "leather" }
    else if q == "chain hauberk" { "chain" }
    else if q == "red tonic" { "tonic" }
    else if q == "heal" { "tonic" }
    else { q }
}

# ---------------------------------------------------------------------------
# NPCs & Quests Setup
# ---------------------------------------------------------------------------

initial_npcs : List(Npc.State)
initial_npcs = [
    Npc.new({
        id: "bartender",
        name: "Barnaby the Barkeep",
        default_location: "inn",
        cycle_len: 0,
        schedule: [],
        dialogues: [
            {
                id: "dragon_celebrate",
                text: "Barnaby raises a mug! 'Hail the Dragonslayer! Drinks are on the house!'",
                priority: 100,
                condition: { ..Npc.default_condition, required_flags: ["dragon_slayer"] },
            },
            {
                id: "cellar_open",
                text: "Barnaby whispers: 'Our cellar is open now. Use order provisions|preserves|crates!'",
                priority: 40,
                condition: { ..Npc.default_condition, required_flags: ["cellar_open"] },
            },
            {
                id: "dragon_rumor",
                text: "Barnaby leans in: 'Vermithrax nests beyond the woods. Gear up and slay him!'",
                priority: 10,
                condition: Npc.default_condition,
            },
        ],
        vendor_stock: [],
        quest_hooks: [
            { quest_id: "q_forest", role: Both, min_reputation: -100, required_flags: [] },
            { quest_id: "q_dragon", role: Both, min_reputation: -100, required_flags: [] },
        ],
    }, 10),
    Npc.new({
        id: "armorer",
        name: "Hilda Steelhand",
        default_location: "armory",
        cycle_len: 0,
        schedule: [],
        dialogues: [
            {
                id: "slayer_respect",
                text: "Hilda nods: 'A Dragonslayer's blade deserves the finest steel I forge.'",
                priority: 100,
                condition: { ..Npc.default_condition, required_flags: ["dragon_slayer"] },
            },
            {
                id: "troll_bounty",
                text: "Hilda grunts: 'Clear the woods, then take my Mossbridge Troll bounty.'",
                priority: 20,
                condition: { ..Npc.default_condition, required_flags: ["woods_cleared"] },
            },
            {
                id: "armorer_greet",
                text: "Hilda hammers a blade: 'Gold talks here. Buy steel, equip it, stay alive.'",
                priority: 5,
                condition: Npc.default_condition,
            },
        ],
        vendor_stock: [
            { item_id: "dagger", price: 40, stock: 5, min_reputation: -100 },
            { item_id: "short_sword", price: 90, stock: 5, min_reputation: -100 },
            { item_id: "long_sword", price: 180, stock: 3, min_reputation: -100 },
            { item_id: "dragon_bane", price: 360, stock: 1, min_reputation: -100 },
            { item_id: "leather", price: 45, stock: 5, min_reputation: -100 },
            { item_id: "chain", price: 110, stock: 3, min_reputation: -100 },
            { item_id: "plate", price: 260, stock: 1, min_reputation: -100 },
            { item_id: "tonic", price: 25, stock: 25, min_reputation: -100 },
        ],
        quest_hooks: [
            { quest_id: "q_troll", role: Both, min_reputation: -100, required_flags: [] },
        ],
    }, 5),
    Npc.new({
        id: "master",
        name: "Master Turgon",
        default_location: "master",
        cycle_len: 0,
        schedule: [],
        dialogues: [
            {
                id: "master_proud",
                text: "Turgon bows deeply: 'You have surpassed the guild. Strike true, champion!'",
                priority: 100,
                condition: { ..Npc.default_condition, required_flags: ["dragon_slayer"] },
            },
            {
                id: "master_greet",
                text: "Turgon folds his arms: 'Gather enough XP and challenge me to earn your next level.'",
                priority: 10,
                condition: Npc.default_condition,
            },
        ],
        vendor_stock: [],
        quest_hooks: [
            { quest_id: "q_master", role: Both, min_reputation: -100, required_flags: [] },
        ],
    }, 0),
]

initial_quest_defs : List(Quest.QuestDef)
initial_quest_defs = [
    {
        id: "q_forest",
        title: "Clear the Whispering Woods",
        storyline: "redbrook",
        prerequisites: [],
        fails_if_completed: [],
        objectives: [
            { id: "slay_goblins", kind: Defeat("goblin"), required: 2, progress: 0, optional: Bool.False },
        ],
        reward: {
            xp: 30,
            gold: 40,
            items: [],
            reputation: [{ npc_id: "bartender", delta: 10 }],
            unlock_flags: ["woods_cleared"],
        },
        next_quests: ["q_troll"],
    },
    {
        id: "q_troll",
        title: "Mossbridge Troll Bounty",
        storyline: "redbrook",
        prerequisites: ["q_forest"],
        fails_if_completed: [],
        objectives: [
            { id: "slay_troll", kind: Defeat("troll"), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: {
            xp: 50,
            gold: 75,
            items: [],
            reputation: [{ npc_id: "armorer", delta: 15 }],
            unlock_flags: ["troll_slain"],
        },
        next_quests: [],
    },
    {
        id: "q_master",
        title: "Trial of the Master",
        storyline: "guild",
        prerequisites: [],
        fails_if_completed: [],
        objectives: [
            { id: "beat_master", kind: Defeat("master"), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: {
            xp: 0,
            gold: 0,
            items: [],
            reputation: [{ npc_id: "master", delta: 15 }],
            unlock_flags: ["master_beaten"],
        },
        next_quests: [],
    },
    {
        id: "q_dragon",
        title: "Slay the Red Dragon",
        storyline: "dragon",
        prerequisites: [],
        fails_if_completed: [],
        objectives: [
            { id: "slay_dragon", kind: Defeat("red_dragon"), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: {
            xp: 0,
            gold: 0,
            items: [],
            reputation: [{ npc_id: "bartender", delta: 50 }],
            unlock_flags: ["dragon_slayer"],
        },
        next_quests: [],
    },
]

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

make_health : U64, U64 -> Health.State
make_health = |max_hp, lives| {
    match Health.new({ max_hp, max_shield: 0, max_lives: lives, max_mana: 20, max_stamina: 20 }) {
        Ok(h) => h
        Err(_) => {
            hp: max_hp,
            max_hp,
            shield: 0,
            max_shield: 0,
            lives,
            max_lives: lives,
            mana: 20,
            max_mana: 20,
            stamina: 20,
            max_stamina: 20,
            invuln_frames: 0,
            alive: Bool.True,
            effects: [],
        }
    }
}

init_bank : Currency.Bank
init_bank = {
    b0 = Currency.register_currency(Currency.empty, { code: currency_code, decimals: 0, symbol: "" }) ?? Currency.empty
    b1 = Currency.mint(b0, currency_code, "treasury", starting_treasury, "realm reserve") ?? b0
    Currency.transfer(b1, currency_code, "treasury", "hero", starting_gold, "starting purse") ?? b1
}

init_inventory : Inventory.State
init_inventory = {
    i0 = Inventory.new(12, 80)
    i1 = Inventory.add_item(i0, twig_club, 1) ?? i0
    i2 = Inventory.equip_from_bag(i1, 0) ?? i1
    i3 = Inventory.add_item(i2, cloth_tunic, 1) ?? i2
    i4 = Inventory.equip_from_bag(i3, 0) ?? i3
    Inventory.add_item(i4, red_tonic, 1) ?? i4
}

init_journal : Quest.Journal
init_journal = Quest.new_journal(initial_quest_defs) ?? { entries: [], total_xp: 0, total_gold: 0, flags: [] }

init : U64 -> Model
init = |seed| {
    clean_seed = seed % 1000000
    rng0 = if clean_seed == 0 { 2685821657736338717.U64 } else { Combat.step_seed(clean_seed) }
    {
        seed: clean_seed,
        rng: rng0,
        location: Inn,
        mode: Explore,
        inn_state: Inn.start({}),
        fights_left: daily_max_fights,
        max_fights: daily_max_fights,
        level: 1,
        xp: 0,
        hero_hp: make_health(base_max_hp(1), 3),
        inv: Box.box(init_inventory),
        bank: init_bank,
        npcs: initial_npcs,
        journal: init_journal,
        kills: 0,
        dragon_slain: 0,
        wins: 0,
        prestige: 0,
        hints_used: 0,
        undos_used: 0,
        assist_debt: 0,
        events: ["Day 1: Arrived at the Red Dragon Inn in Redbrook."],
        command_log: [],
        notice: "Welcome to the Red Dragon Inn! Type 'forest' to hunt, 'talk' for quests, or 'help'.",
        inspect: "",
        phase: "in_progress",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Helpers: Economy, Stats, Logging
# ---------------------------------------------------------------------------

hero_gold : Model -> U64
hero_gold = |m| Currency.balance_of(m.bank, "hero", currency_code)

vault_gold : Model -> U64
vault_gold = |m| Currency.balance_of(m.bank, "vault", currency_code)

treasury_transfer_to_hero : Currency.Bank, U64, Str -> Currency.Bank
treasury_transfer_to_hero = |bank, amount, memo| {
    if amount == 0 { bank }
    else {
        match Currency.transfer(bank, currency_code, "treasury", "hero", amount, memo) {
            Ok(nb) => nb
            Err(_) => bank
        }
    }
}

hero_pay : Currency.Bank, Str, U64, Str -> Try(Currency.Bank, [InsufficientFunds])
hero_pay = |bank, account, amount, memo| {
    if amount == 0 { Ok(bank) }
    else {
        match Currency.transfer(bank, currency_code, "hero", account, amount, memo) {
            Ok(nb) => Ok(nb)
            Err(_) => Err(InsufficientFunds)
        }
    }
}

add_stat_i64 : U64, I64 -> U64
add_stat_i64 = |base, delta| {
    if delta >= 0 {
        base + I64.to_u64_wrap(delta)
    } else {
        sub = I64.to_u64_wrap(0 - delta)
        if sub >= base { 0 } else { base - sub }
    }
}

hero_attack : Model -> U64
hero_attack = |m| add_stat_i64(base_attack(m.level), Inventory.total_stats(Box.unbox(m.inv)).attack)

hero_defense : Model -> U64
hero_defense = |m| add_stat_i64(base_defense(m.level), Inventory.total_stats(Box.unbox(m.inv)).defense)

hero_speed : Model -> U64
hero_speed = |m| add_stat_i64(base_speed(m.level), Inventory.total_stats(Box.unbox(m.inv)).speed)

weapon_name : Model -> Str
weapon_name = |m| match Box.unbox(m.inv).equipment.weapon {
    Equipped(stack) => stack.def.name
    Empty => "Fists"
}

armor_name : Model -> Str
armor_name = |m| match Box.unbox(m.inv).equipment.armor {
    Equipped(stack) => stack.def.name
    Empty => "Rags"
}

tonic_count : Model -> U64
tonic_count = |m| Inventory.count_by_id(Box.unbox(m.inv), "tonic")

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
    next = List.append(cmds, cmd)
    if List.len(next) > max_command_log {
        cmds
    } else {
        next
    }
}

record_cmd : Model, Str -> Model
record_cmd = |m, raw_cmd| {
    clean = sanitize_cmd(raw_cmd)
    if clean == "" or List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: append_cmd(m.command_log, clean) }
    }
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.map(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| if b == 58 or b == 59 or b == 9 or b == 10 or b == 13 { 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

# Difficulty scales with completed runs (wins): a harder dragon, tougher
# forest foes, and an earlier deadline for each new hero after a win.
dragon_hp_for : U64 -> U64
dragon_hp_for = |wins| 140 + wins * 40

dragon_attack_for : U64 -> U64
dragon_attack_for = |wins| 20 + wins * 3

dragon_deadline_for : U64 -> U64
dragon_deadline_for = |wins| if wins >= 5 { 15 } else { 30 - wins * 3 }

canonical_place : Str -> Str
canonical_place = |dest| match dest {
    "tavern" => "inn"
    "woods" => "forest"
    "shop" => "armory"
    "yard" => "master"
    "lair" => "dragon"
    _ => dest
}

canonical_item_arg : Str -> Str
canonical_item_arg = |raw| match find_shop_item(raw) {
    Ok(item) => item.id
    Err(_) => normalize_item_key(raw)
}

# Every alias is rewritten to its canonical command before dispatch and
# before the command log records it, so a DI1 tape only ever contains
# canonical commands and replays byte-for-byte. Legacy tapes that still
# hold aliases are rewritten by canonical_tape on restore (below).
canonical_cmd : Str -> Str
canonical_cmd = |raw| {
    parts = List.keep_if(Str.split_on(sanitize_cmd(raw), " "), |part| part != "")
    joined = Str.join_with(parts, " ")
    verb = List.first(parts) ?? ""
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    rest = Str.join_with(List.drop_first(parts, 1), " ")
    if joined == "f" or joined == "fight" {
        "forest"
    } else if joined == "a" {
        "attack"
    } else if joined == "h" {
        "heal"
    } else if joined == "run" {
        "flee"
    } else if joined == "?" {
        "help"
    } else if joined == "map" {
        "legend"
    } else if joined == "inventory" or joined == "bag" {
        "inv"
    } else if joined == "journal" {
        "quests"
    } else if joined == "next day" {
        "nextday"
    } else if joined == "goal" or joined == "objective" {
        "hint"
    } else if joined == "rematch" {
        "next"
    } else if verb == "go" {
        if List.len(parts) > 2 {
            joined
        } else if arg1 == "" {
            "go"
        } else {
            "go ${canonical_place(arg1)}"
        }
    } else if verb == "bank" and List.len(parts) > 3 {
        joined
    } else if verb == "bank" {
        action = match arg1 {
            "dep" => "deposit"
            "d" => "deposit"
            "wd" => "withdraw"
            "w" => "withdraw"
            _ => arg1
        }
        amount = match U64.from_str(arg2) {
            Ok(n) => n.to_str()
            Err(_) => arg2
        }
        if arg1 == "" {
            "bank"
        } else if arg2 == "" {
            "bank ${action}"
        } else {
            "bank ${action} ${amount}"
        }
    } else if verb == "buy" or verb == "equip" {
        if rest == "" { verb } else { "${verb} ${canonical_item_arg(rest)}" }
    } else {
        joined
    }
}

location_name : Location -> Str
location_name = |loc| match loc {
    Inn => "Red Dragon Inn"
    Forest => "Whispering Woods"
    Armory => "Hilda's Armory"
    Bank => "Redbrook Bank"
    Healer => "Apothecary"
    Master => "Training Yard"
    DragonLair => "Dragon's Lair"
}

location_slug : Location -> Str
location_slug = |loc| match loc {
    Inn => "inn"
    Forest => "forest"
    Armory => "armory"
    Bank => "bank"
    Healer => "healer"
    Master => "master"
    DragonLair => "dragon"
}

npc_id_at : Location -> Try(Str, [None])
npc_id_at = |loc| match loc {
    Inn => Ok("bartender")
    Armory => Ok("armorer")
    Master => Ok("master")
    _ => Err(None)
}

get_npc : List(Npc.State), Str -> Try(Npc.State, [NotFound])
get_npc = |npcs, target_id| {
    List.fold_until(npcs, Err(NotFound), |_acc, n| {
        if n.def.id == target_id { Break(Ok(n)) } else { Continue(Err(NotFound)) }
    })
}

update_npc : List(Npc.State), Str, (Npc.State -> Npc.State) -> List(Npc.State)
update_npc = |npcs, target_id, fn| {
    List.map(npcs, |n| if n.def.id == target_id { fn(n) } else { n })
}

world_flags : Model -> List(Str)
world_flags = |m| {
    base = m.journal.flags
    with_cellar = if Inn.cellar_open(m.inn_state) and !List.any(base, |f| f == "cellar_open") {
        List.append(base, "cellar_open")
    } else {
        base
    }
    if m.dragon_slain > 0 and !List.any(with_cellar, |f| f == "dragon_slayer") {
        List.append(with_cellar, "dragon_slayer")
    } else {
        with_cellar
    }
}

# ---------------------------------------------------------------------------
# Encounters, Duels, Dragon Boss
# ---------------------------------------------------------------------------

encounter_pool : U64 -> List(Encounter)
encounter_pool = |level| {
    all = [
        { id: "goblin", name: "Forest Goblin", min_level: 1, hp: 18, max_hp: 18, attack: 7, defense: 1, xp: 22, gold: 25, quest_tag: "goblin" },
        { id: "wolf", name: "Ashfang Wolf", min_level: 1, hp: 22, max_hp: 22, attack: 9, defense: 2, xp: 26, gold: 30, quest_tag: "wolf" },
        { id: "bandit", name: "Roadside Bandit", min_level: 1, hp: 28, max_hp: 28, attack: 11, defense: 3, xp: 35, gold: 45, quest_tag: "bandit" },
        { id: "troll", name: "Mossbridge Troll", min_level: 2, hp: 42, max_hp: 42, attack: 14, defense: 4, xp: 55, gold: 70, quest_tag: "troll" },
        { id: "wyvern", name: "Cinder Wyvern", min_level: 3, hp: 56, max_hp: 56, attack: 18, defense: 6, xp: 75, gold: 95, quest_tag: "wyvern" },
    ]
    List.keep_if(all, |e| e.min_level <= level)
}

scale_encounter : Encounter, U64 -> Encounter
scale_encounter = |enc, wins| {
    ..enc,
    hp: enc.hp + wins * 4,
    max_hp: enc.max_hp + wins * 4,
    attack: enc.attack + wins,
    xp: enc.xp + wins * 5,
    gold: enc.gold + wins * 5,
}

pick_encounter : Model -> { encounter : Encounter, rng : U64 }
pick_encounter = |m| {
    pool = encounter_pool(m.level)
    fallback = { id: "goblin", name: "Forest Goblin", min_level: 1, hp: 18, max_hp: 18, attack: 7, defense: 1, xp: 22, gold: 25, quest_tag: "goblin" }
    if m.seed == 0 and m.kills == 0 and m.wins == 0 {
        { encounter: List.first(pool) ?? fallback, rng: Combat.step_seed(m.rng) }
    } else {
        s1 = Combat.step_seed(m.rng)
        n = List.len(pool)
        idx = if n == 0 { 0 } else { s1 % n }
        enc = List.get(pool, idx) ?? fallback
        { encounter: scale_encounter(enc, m.wins), rng: s1 }
    }
}

make_hero_combatant : Model -> Combat.Combatant
make_hero_combatant = |m| {
    id: "hero",
    name: "Wanderer",
    health: m.hero_hp,
    attack: hero_attack(m),
    defense: hero_defense(m),
    speed: hero_speed(m),
    target_priority: Frontline,
}

make_master_combatant : U64 -> Combat.Combatant
make_master_combatant = |level| {
    id: "master",
    name: "Master Turgon",
    health: make_health(28 + level * 12, 1),
    attack: 7 + level * 3,
    defense: 2 + level,
    speed: 9 + level,
    target_priority: Frontline,
}

make_red_dragon : Combat.BossFight
make_red_dragon = {
    boss : Combat.Combatant
    boss = {
        id: "red_dragon",
        name: "Vermithrax the Red",
        health: make_health(140, 1),
        attack: 20,
        defense: 5,
        speed: 12,
        target_priority: Frontline,
    }
    hero_placeholder : Combat.Combatant
    hero_placeholder = {
        id: "hero",
        name: "Wanderer",
        health: make_health(base_max_hp(1), 3),
        attack: base_attack(1),
        defense: base_defense(1),
        speed: base_speed(1),
        target_priority: Frontline,
    }
    phases = [
        { phase_index: 1, name: "Awakened Wyrm", hp_threshold_pct: 100, attack_bonus_pct: 0, defense_bonus: 0 },
        { phase_index: 2, name: "Crimson Fury", hp_threshold_pct: 60, attack_bonus_pct: 25, defense_bonus: 2 },
        { phase_index: 3, name: "Inferno Ascendant", hp_threshold_pct: 25, attack_bonus_pct: 50, defense_bonus: 4 },
    ]
    loot = [
        { item_id: "dragon_scale", min_qty: 1, max_qty: 2, drop_chance_pct: 100 },
        { item_id: "ember_gem", min_qty: 1, max_qty: 1, drop_chance_pct: 50 },
    ]
    fallback : Combat.BossFight
    fallback = {
        boss,
        party: [hero_placeholder],
        phases,
        current_phase: 1,
        enrage_tick: 18,
        enraged: Bool.False,
        tick: 0,
        telegraph: None,
        loot_table: loot,
        dropped_loot: [],
        seed: 1,
        status: Active,
        phase_transitions: 0,
    }
    Combat.init_boss_fight(boss, [hero_placeholder], phases, 18, loot, 1) ?? fallback
}

start_dragon_fight : Model -> Combat.BossFight
start_dragon_fight = |m| {
    base = make_red_dragon
    boss = { ..base.boss, health: make_health(dragon_hp_for(m.wins), 1), attack: dragon_attack_for(m.wins) }
    hero_c = make_hero_combatant(m)
    match Combat.init_boss_fight(boss, [hero_c], base.phases, base.enrage_tick, base.loot_table, m.rng) {
        Ok(f) => f
        Err(_) => { ..base, boss, party: [hero_c], seed: m.rng }
    }
}

sync_hero_from_party : Model, List(Combat.Combatant) -> Model
sync_hero_from_party = |m, party| {
    match List.first(party) {
        Ok(hero_c) => { ..m, hero_hp: hero_c.health }
        Err(_) => m
    }
}

apply_death_penalty : Model, Str -> Model
apply_death_penalty = |m, killer| {
    if m.hero_hp.lives == 0 {
        {
            ..m,
            mode: Explore,
            location: Inn,
            phase: "lost",
            events: append_event(m.events, "Slain permanently by ${killer}."),
            notice: "You fell to ${killer} and have no lives left. Type 'next' for a new hero or 'reset' to begin anew.",
        }
    } else {
        loss = hero_gold(m) / 2
        next_bank = match hero_pay(m.bank, "treasury", loss, "death penalty") {
            Ok(nb) => nb
            Err(_) => m.bank
        }
        revived = match Health.revive(m.hero_hp, m.hero_hp.max_hp / 2) {
            Ok(h) => h
            Err(_) => make_health(m.hero_hp.max_hp, m.hero_hp.lives)
        }
        {
            ..m,
            mode: Explore,
            location: Inn,
            hero_hp: revived,
            bank: next_bank,
            events: append_event(m.events, "Fell to ${killer}; revived at Inn (-${loss.to_str()}g)."),
            notice: "Defeated by ${killer}! You wake at the Inn (-${loss.to_str()}g, ${revived.lives.to_str()} lives left).",
        }
    }
}

grant_loot_items : Inventory.State, List(Combat.LootGrant) -> Inventory.State
grant_loot_items = |inv, grants| {
    List.fold(grants, inv, |acc, g| {
        match resolve_loot_def(g.item_id) {
            Ok(def) => match Inventory.add_item(acc, def, g.quantity) {
                Ok(next) => next
                Err(_) => acc
            }
            Err(_) => acc
        }
    })
}

# ---------------------------------------------------------------------------
# Command Execution
# ---------------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = canonical_cmd(raw)
    if cmd == "" {
        { ..m, inspect: "", notice: "Empty command. Nothing happened. Type 'help' for commands or send a Buttons label verbatim." }
    } else if cmd == "tick" {
        m
    } else if cmd == "reset" {
        cmd_reset(m)
    } else if cmd == "undo" {
        cmd_undo(m)
    } else if !arity_ok(cmd) {
        record_cmd({ ..m, inspect: "", notice: "Too many words: '${cmd}' was not acted on. Send one command exactly as shown in Buttons/help (e.g. 'forest', 'go inn', 'bank deposit 10')." }, cmd)
    } else if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "Command tape full (${max_command_log.to_str()}). Type 'undo' to make room." }
    } else {
        next = dispatch(m, cmd)
        record_cmd(next, cmd)
    }
}

# Extra words are never silently ignored or acted on: zero-argument
# verbs take no arguments, 'go'/'order' take at most one, 'bank' at most
# two. 'buy'/'equip' take an item phrase (unknown phrases get a
# not-sold/not-in-bag notice); unknown verbs get the unknown notice.
arity_ok : Str -> Bool
arity_ok = |cmd| {
    parts = List.keep_if(Str.split_on(cmd, " "), |part| part != "")
    verb = List.first(parts) ?? ""
    zero_arg = ["forest", "attack", "heal", "flee", "rest", "talk", "challenge", "dragon", "nextday", "next", "hint", "forage", "brew", "repair", "story", "inv", "quests", "graph", "legend", "help", "records", "reset", "undo", "tick", "assist"]
    if List.contains(zero_arg, verb) {
        List.len(parts) == 1
    } else if verb == "go" or verb == "order" {
        List.len(parts) <= 2
    } else if verb == "bank" {
        List.len(parts) <= 3
    } else {
        Bool.True
    }
}

# Reset starts a fresh hero but preserves the saga setup: seed, wins
# (dragon difficulty/deadline), prestige, and assist debt/caps. It is
# recorded on the tape like 'next', so a snapshot replays it exactly and
# undoing it returns to the pre-reset hero (at assist cost). At a full
# tape it is refused rather than silently dropping the marker.
cmd_reset : Model -> Model
cmd_reset = |m| {
    if List.len(m.command_log) >= max_command_log {
        { ..m, inspect: "", notice: "Command tape full (${max_command_log.to_str()}); 'reset' needs room to record. Type 'undo' first." }
    } else {
        fresh = init(m.seed)
        carried = {
            ..fresh,
            wins: m.wins,
            prestige: m.prestige,
            hints_used: m.hints_used,
            undos_used: m.undos_used,
            assist_debt: m.assist_debt,
            command_log: m.command_log,
            notice: "New adventure started at the Red Dragon Inn (seed ${m.seed.to_str()}, wins ${m.wins.to_str()}, prestige ${m.prestige.to_str()}, assist debt ${m.assist_debt.to_str()} carried over).",
        }
        record_cmd(carried, "reset")
    }
}

# A hint names the next objective, capped at max_hints per saga and
# costing assist_cost score each. The 'hint' command itself is on the
# tape, so replay/restore re-charges it; undoing a hint swaps it for an
# 'assist' marker of equal cost, so the debt is never refunded.
cmd_hint : Model -> Model
cmd_hint = |m| {
    if m.hints_used >= max_hints {
        { ..m, inspect: "", notice: "No hints left (${max_hints.to_str()} used). The GOAL line, 'help', and 'legend' still show the way." }
    } else {
        {
            ..m,
            inspect: "",
            hints_used: m.hints_used + 1,
            assist_debt: m.assist_debt + assist_cost,
            notice: "${hint_text(m)} (-${assist_cost.to_str()} score; ${(max_hints - (m.hints_used + 1)).to_str()} hints left)",
        }
    }
}

# The 'assist' tape marker left by undo: replaying it re-charges the
# undo cost and cap slot. Typing it by hand only ever costs the typer.
cmd_assist : Model -> Model
cmd_assist = |m| {
    {
        ..m,
        inspect: "",
        undos_used: m.undos_used + 1,
        assist_debt: m.assist_debt + assist_cost,
        notice: "Assist marker recorded (-${assist_cost.to_str()} score; undo debt cannot be refunded).",
    }
}

last_non_assist_index : List(Str) -> Try(U64, [None])
last_non_assist_index = |cmds| {
    List.fold(List.map_with_index(cmds, |c, i| { c, i }), Err(None), |acc, e| {
        if e.c == "assist" { acc } else { Ok(e.i) }
    })
}

remove_at : List(Str), U64 -> List(Str)
remove_at = |cmds, idx| {
    List.map(List.keep_if(List.map_with_index(cmds, |c, i| { c, i }), |e| e.i != idx), |e| e.c)
}

can_undo : Model -> Bool
can_undo = |m| m.undos_used < max_undos and last_non_assist_index(m.command_log) != Err(None)

left_of : U64, U64 -> U64
left_of = |used, cap| if used >= cap { 0 } else { cap - used }

# Undo removes the last non-assist command from the tape, appends an
# 'assist' marker (the undo cost/cap slot), and replays. Capped at
# max_undos per saga; the marker stays on the tape through reset/next/
# restore, so the debt cannot be refunded. Works from terminal phases
# (undoing the killing blow or the fatal 'nextday') and on a full tape
# (the marker replaces the removed command, so length is unchanged).
cmd_undo : Model -> Model
cmd_undo = |m| {
    if m.undos_used >= max_undos {
        { ..m, inspect: "", notice: "No undos left (${max_undos.to_str()} used, -${assist_cost.to_str()} score each). Type 'next' or 'reset' to start a new hero." }
    } else {
        match last_non_assist_index(m.command_log) {
            Err(_) => { ..m, inspect: "", notice: "Nothing to undo yet. Type 'hint' for your next objective or 'help' for commands." }
            Ok(idx) => {
                removed = List.get(m.command_log, idx) ?? ""
                new_log = List.append(remove_at(m.command_log, idx), "assist")
                replayed = play(init(m.seed), new_log)
                { ..replayed, inspect: "", notice: "Undid '${removed}' (assist debt ${replayed.assist_debt.to_str()} total; ${left_of(replayed.undos_used, max_undos).to_str()} undos left)." }
            }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = canonical_cmd(line)
    if cmd == "records" {
        { ..m, inspect: "records" }
    } else {
        update(m, 1, line)
    }
}

dispatch : Model, Str -> Model
dispatch = |m, cmd| {
    # Inspect toggles (work anytime)
    if cmd == "help" or cmd == "?" {
        { ..m, inspect: if m.inspect == "help" { "" } else { "help" } }
    } else if cmd == "legend" or cmd == "map" {
        { ..m, inspect: if m.inspect == "legend" { "" } else { "legend" } }
    } else if cmd == "graph" {
        { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } }
    } else if cmd == "inv" or cmd == "inventory" or cmd == "bag" {
        { ..m, inspect: if m.inspect == "inv" { "" } else { "inv" } }
    } else if cmd == "quests" or cmd == "journal" {
        { ..m, inspect: if m.inspect == "quests" { "" } else { "quests" } }
    } else if cmd == "records" {
        { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
    } else if cmd == "hint" {
        cmd_hint(m)
    } else if cmd == "assist" {
        # Undo markers charge even in terminal phases, where play
        # commands are refused below.
        cmd_assist(m)
    } else if cmd == "next" and (m.phase == "won" or m.phase == "lost") {
        cmd_next_run(m)
    } else if m.phase == "won" {
        { ..m, notice: "Victory! Grade ${grade_of(m)} (Score ${score_of(m).to_str()}). Type 'next' (or 'rematch') for a harder hero, 'undo' to replay the final blow, 'hint' for guidance, or 'reset' to start over." }
    } else if m.phase == "lost" {
        { ..m, notice: "Game over! Grade ${grade_of(m)} (Score ${score_of(m).to_str()}). Type 'next' (or 'rematch') for a new hero, 'undo' to take back the last command, 'hint' for guidance, or 'reset' to start over." }
    } else {
        base = { ..m, inspect: "" }
        parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
        verb = List.first(parts) ?? ""
        arg1 = List.get(parts, 1) ?? ""
        arg2 = List.get(parts, 2) ?? ""
        match verb {
            "go" => cmd_go(base, arg1)
            "forest" => cmd_forest(base)
            "fight" => cmd_forest(base)
            "f" => cmd_forest(base)
            "attack" => cmd_attack(base)
            "a" => cmd_attack(base)
            "heal" => cmd_heal(base)
            "h" => cmd_heal(base)
            "flee" => cmd_flee(base)
            "run" => cmd_flee(base)
            "buy" => cmd_buy(base, Str.join_with(List.drop_first(parts, 1), " "))
            "equip" => cmd_equip(base, Str.join_with(List.drop_first(parts, 1), " "))
            "bank" => cmd_bank(base, arg1, arg2)
            "rest" => cmd_rest(base)
            "talk" => cmd_talk(base)
            "challenge" => cmd_challenge(base)
            "dragon" => cmd_dragon(base)
            "nextday" => cmd_nextday(base)
            "next" => cmd_hint(base)
            "hint" => cmd_hint(base)
            "assist" => cmd_assist(base)
            "forage" => cmd_inn_action(base, Inn.Action.Forage, "Foraged +2 wood, +1 herb.")
            "brew" => cmd_inn_action(base, Inn.Action.Batch, "Brewed a cellar batch (+4 inn coins).")
            "repair" => cmd_inn_action(base, Inn.Action.Repair, "Repaired the inn (+3 inn coins, +2 renown).")
            "story" => cmd_inn_action(base, Inn.Action.Story, "Hosted a story night (+1 renown).")
            "order" => cmd_inn_order(base, arg1)
            _ => { ..base, notice: "Unknown command '${cmd}'. Nothing happened. Type 'hint' for your next objective, 'help' for commands, or send a Buttons label verbatim." }
        }
    }
}

cmd_go : Model, Str -> Model
cmd_go = |m, dest| {
    if !exploring(m.mode) {
        { ..m, notice: "Finish or 'flee' your current fight before travelling." }
    } else {
        match canonical_place(dest) {
            "inn" => { ..m, location: Inn, notice: "You step into the warm Red Dragon Inn. Try 'talk', 'rest', or inn chores." }
            "forest" => { ..m, location: Forest, notice: "You enter the Whispering Woods (${m.fights_left.to_str()} fights left). Type 'fight'." }
            "armory" => { ..m, location: Armory, notice: "Hilda's Armory: type 'buy <item>' or 'talk'. Gold: ${hero_gold(m).to_str()}g." }
            "bank" => { ..m, location: Bank, notice: "Redbrook Bank: Purse ${hero_gold(m).to_str()}g, Vault ${vault_gold(m).to_str()}g." }
            "healer" => { ..m, location: Healer, notice: "Apothecary: type 'heal' for full restore (${healer_cost.to_str()}g)." }
            "master" => { ..m, location: Master, notice: "Master Turgon's Yard: 'challenge' to level up (need ${xp_for_next(m.level).to_str()} XP)." }
            "dragon" => { ..m, location: DragonLair, notice: "Heat scorches the cavern mouth. Type 'dragon' to face Vermithrax the Red!" }
            _ => {
                if dest == "" {
                    { ..m, notice: "Usage: go <inn|forest|armory|bank|healer|master|dragon>" }
                } else {
                    { ..m, notice: "No place '${dest}' in Redbrook. Usage: go <inn|forest|armory|bank|healer|master|dragon>" }
                }
            }
        }
    }
}

cmd_forest : Model -> Model
cmd_forest = |m| {
    match m.mode {
        Explore => {
            if m.fights_left == 0 {
                { ..m, location: Forest, notice: "No forest fights left today! Rest at the Inn or type 'nextday'." }
            } else {
                picked = pick_encounter(m)
                enc = picked.encounter
                {
                    ..m,
                    location: Forest,
                    rng: picked.rng,
                    fights_left: m.fights_left - 1,
                    mode: ForestFight(Box.box(enc)),
                    notice: "A ${enc.name} ambushes you! (HP ${enc.hp.to_str()}/${enc.max_hp.to_str()}) Type 'attack', 'heal', or 'flee'.",
                }
            }
        }
        _ => { ..m, notice: "Already in combat! Type 'attack', 'heal', or 'flee'." }
    }
}

cmd_attack : Model -> Model
cmd_attack = |m| match m.mode {
    Explore => { ..m, notice: "Nothing to attack here. Type 'forest' to hunt or 'dragon' for the boss." }
    ForestFight(stored) => resolve_forest_attack(m, Box.unbox(stored))
    MasterDuel(stored) => resolve_duel_attack(m, Box.unbox(stored))
    DragonFight(stored) => resolve_dragon_attack(m, Box.unbox(stored))
}

resolve_forest_attack : Model, Encounter -> Model
resolve_forest_attack = |m, enc| {
    dmg = Combat.compute_damage(hero_attack(m), enc.defense, 100)
    if dmg >= enc.hp {
        next_bank = treasury_transfer_to_hero(m.bank, enc.gold, "forest bounty ${enc.id}")
        next_journal = Quest.record_event(m.journal, Defeated(enc.quest_tag, 1))
        {
            ..m,
            mode: Explore,
            xp: m.xp + enc.xp,
            kills: m.kills + 1,
            bank: next_bank,
            journal: next_journal,
            events: append_event(m.events, "Slew ${enc.name} (+${enc.xp.to_str()} XP, +${enc.gold.to_str()}g)."),
            notice: "You hit ${enc.name} for ${dmg.to_str()} and slay it! +${enc.xp.to_str()} XP, +${enc.gold.to_str()}g.",
        }
    } else {
        next_enc = { ..enc, hp: enc.hp - dmg }
        foe_dmg = Combat.compute_damage(enc.attack, hero_defense(m), 100)
        hit = Health.apply_damage(m.hero_hp, foe_dmg)
        updated = { ..m, hero_hp: hit.state, mode: ForestFight(Box.box(next_enc)) }
        if hit.died {
            apply_death_penalty(updated, enc.name)
        } else {
            {
                ..updated,
                notice: "You deal ${dmg.to_str()} to ${enc.name} (${next_enc.hp.to_str()}/${enc.max_hp.to_str()}). It hits back for ${hit.hp_lost.to_str()}!",
            }
        }
    }
}

resolve_duel_attack : Model, Combat.DuelState -> Model
resolve_duel_attack = |m, duel| {
    match Combat.duel_step_round(duel) {
        Err(_) => { ..m, mode: Explore, notice: "Duel ended." }
        Ok(next_duel) => {
            synced = { ..m, hero_hp: next_duel.challenger.health, rng: next_duel.seed }
            match next_duel.outcome {
                Pending => {
                    last = List.last(next_duel.history) ?? { round: next_duel.round, first: Challenger, first_damage: 0, second_damage: 0 }
                    {
                        ..synced,
                        mode: MasterDuel(Box.box(next_duel)),
                        notice: "Duel R${last.round.to_str()}: You ${next_duel.challenger.health.hp.to_str()} HP, Turgon ${next_duel.opponent.health.hp.to_str()} HP. ('attack', 'heal', 'flee')",
                    }
                }
                Resolved(outcome) => match outcome.winner {
                    Challenger => {
                        next_level = m.level + 1
                        new_max = base_max_hp(next_level)
                        next_hp = make_health(new_max, m.hero_hp.lives)
                        next_bank = treasury_transfer_to_hero(m.bank, 50, "master duel purse")
                        next_journal = Quest.record_event(m.journal, Defeated("master", 1))
                        {
                            ..synced,
                            mode: Explore,
                            location: Master,
                            level: next_level,
                            hero_hp: next_hp,
                            bank: next_bank,
                            journal: next_journal,
                            prestige: m.prestige + 10,
                            events: append_event(m.events, "Defeated Master Turgon! Reached Level ${next_level.to_str()}."),
                            notice: "VICTORY! Master Turgon bows. You advance to Level ${next_level.to_str()} (HP ${new_max.to_str()}, +50g)!",
                        }
                    }
                    Opponent => {
                        revived = match Health.revive(next_duel.challenger.health, m.hero_hp.max_hp / 2) {
                            Ok(h) => h
                            Err(_) => make_health(m.hero_hp.max_hp, m.hero_hp.lives)
                        }
                        {
                            ..synced,
                            mode: Explore,
                            hero_hp: { ..revived, lives: m.hero_hp.lives },
                            events: append_event(m.events, "Sparred with Master Turgon and was defeated."),
                            notice: "Master Turgon bests you in training. No lives lost — gear up and try again!",
                        }
                    }
                }
            }
        }
    }
}

resolve_dragon_attack : Model, Combat.BossFight -> Model
resolve_dragon_attack = |m, fight| {
    match Combat.boss_party_attack(fight, "hero", 100) {
        Err(_) => { ..m, mode: Explore, notice: "The dragon battle has ended." }
        Ok(res1) => {
            if res1.fight.status == Defeated {
                next_bank = treasury_transfer_to_hero(m.bank, 500, "red dragon hoard")
                next_inv = grant_loot_items(Box.unbox(m.inv), res1.fight.dropped_loot)
                next_journal = Quest.record_event(m.journal, Defeated("red_dragon", 1))
                loot_note = if List.len(res1.fight.dropped_loot) > 0 {
                    " Loot: " |> Str.concat(Str.join_with(List.map(res1.fight.dropped_loot, |g| "${g.quantity.to_str()}x ${g.item_id}"), ", "))
                } else {
                    ""
                }
                {
                    ..m,
                    mode: Explore,
                    location: DragonLair,
                    inv: Box.box(next_inv),
                    bank: next_bank,
                    journal: next_journal,
                    xp: m.xp + 200,
                    kills: m.kills + 1,
                    dragon_slain: m.dragon_slain + 1,
                    prestige: m.prestige + 100,
                    rng: res1.fight.seed,
                    phase: "won",
                    events: append_event(m.events, "Slayed Vermithrax the Red! (#${(m.dragon_slain + 1).to_str()})"),
                    notice: "DRAGON SLAIN! You strike Vermithrax for ${res1.damage.to_str()}! +200 XP, +500g, +100 prestige.${loot_note} Type 'next' for a harder hero or 'reset'.",
                }
            } else {
                # Queue a telegraphed Flame Breath every 3rd tick
                f_tele = match res1.fight.telegraph {
                    None => if (res1.fight.tick + 1) % 3 == 0 {
                        match Combat.boss_queue_telegraph(res1.fight, "Flame Breath", 22, Bool.False, 2) {
                            Ok(qf) => qf
                            Err(_) => res1.fight
                        }
                    } else {
                        res1.fight
                    }
                    Charging(_) => res1.fight
                }
                match Combat.boss_tick(f_tele) {
                    Err(_) => { ..m, mode: Explore, notice: "The dragon battle has ended." }
                    Ok(res2) => {
                        synced = sync_hero_from_party(m, res2.fight.party)
                        # Standard claw counter-attack on non-telegraph resolution ticks
                        after_claw = if res2.fight.status == Active and !List.any(res2.events, |ev| match ev {
                            TelegraphResolved(_, _) => Bool.True
                            _ => Bool.False
                        }) {
                            phase_bonus = match Combat.current_boss_phase(res2.fight) {
                                Phase(p) => p.attack_bonus_pct
                                None => 0
                            }
                            enrage_bonus = if res2.fight.enraged { 50.U64 } else { 0.U64 }
                            claw_dmg = Combat.compute_damage(res2.fight.boss.attack, hero_defense(synced), 100 + phase_bonus + enrage_bonus)
                            claw_hit = Health.apply_damage(synced.hero_hp, claw_dmg)
                            next_party = match List.first(res2.fight.party) {
                                Ok(hc) => [{ ..hc, health: claw_hit.state }]
                                Err(_) => res2.fight.party
                            }
                            {
                                model: { ..synced, hero_hp: claw_hit.state },
                                fight: { ..res2.fight, party: next_party, status: if claw_hit.died { PartyWiped } else { res2.fight.status } },
                                msg: " Claw hits for ${claw_hit.hp_lost.to_str()}.",
                            }
                        } else {
                            { model: synced, fight: res2.fight, msg: "" }
                        }
                        if after_claw.fight.status == PartyWiped {
                            apply_death_penalty({ ..after_claw.model, rng: after_claw.fight.seed }, "Vermithrax the Red")
                        } else {
                            phase_note = match Combat.current_boss_phase(after_claw.fight) {
                                Phase(p) => " [${p.name}]"
                                None => ""
                            }
                            tele_note = match after_claw.fight.telegraph {
                                Charging(t) => " WARN: ${t.attack_name} in ${t.remaining_ticks.to_str()}!"
                                None => ""
                            }
                            {
                                ..after_claw.model,
                                mode: DragonFight(Box.box(after_claw.fight)),
                                rng: after_claw.fight.seed,
                                notice: "You deal ${res1.damage.to_str()} to Vermithrax (${after_claw.fight.boss.health.hp.to_str()}/${after_claw.fight.boss.health.max_hp.to_str()})${phase_note}.${after_claw.msg}${tele_note}",
                            }
                        }
                    }
                }
            }
        }
    }
}

cmd_heal : Model -> Model
cmd_heal = |m| {
    match m.mode {
        Explore => {
            if m.location == Healer {
                if m.hero_hp.hp >= m.hero_hp.max_hp {
                    { ..m, notice: "You are already at full health (${m.hero_hp.hp.to_str()}/${m.hero_hp.max_hp.to_str()})." }
                } else {
                    match hero_pay(m.bank, "healer", healer_cost, "apothecary heal") {
                        Err(_) => { ..m, notice: "Not enough gold! Healer charges ${healer_cost.to_str()}g (you have ${hero_gold(m).to_str()}g)." }
                        Ok(nb) => {
                            healed = Health.heal(m.hero_hp, m.hero_hp.max_hp)
                            {
                                ..m,
                                bank: nb,
                                hero_hp: healed.state,
                                events: append_event(m.events, "Healed to full at Apothecary (-${healer_cost.to_str()}g)."),
                                notice: "The Apothecary restores +${healed.restored.to_str()} HP for ${healer_cost.to_str()}g.",
                            }
                        }
                    }
                }
            } else {
                drink_tonic(m)
            }
        }
        ForestFight(stored) => {
            enc = Box.unbox(stored)
            after = drink_tonic(m)
            { ..after, mode: ForestFight(Box.box(enc)) }
        }
        MasterDuel(stored) => {
            duel = Box.unbox(stored)
            if duel.challenger.health.hp >= duel.challenger.health.max_hp {
                { ..m, notice: "You are already at full HP; tonic saved." }
            } else if tonic_count(m) == 0 {
                { ..m, notice: "No Red Tonics left! Buy more at the Armory." }
            } else {
                next_inv = match Inventory.remove_item(Box.unbox(m.inv), "tonic", 1) {
                    Ok(s) => s
                    Err(_) => Box.unbox(m.inv)
                }
                healed = Health.heal(duel.challenger.health, tonic_heal_amount)
                next_duel = { ..duel, challenger: { ..duel.challenger, health: healed.state } }
                {
                    ..m,
                    inv: Box.box(next_inv),
                    hero_hp: healed.state,
                    mode: MasterDuel(Box.box(next_duel)),
                    notice: "You drink a Red Tonic (+${healed.restored.to_str()} HP) during the duel!",
                }
            }
        }
        DragonFight(stored) => {
            fight = Box.unbox(stored)
            if m.hero_hp.hp >= m.hero_hp.max_hp {
                { ..m, notice: "You are already at full HP; tonic saved." }
            } else if tonic_count(m) == 0 {
                { ..m, notice: "No Red Tonics left! Buy more at the Armory." }
            } else {
                next_inv = match Inventory.remove_item(Box.unbox(m.inv), "tonic", 1) {
                    Ok(s) => s
                    Err(_) => Box.unbox(m.inv)
                }
                healed = Health.heal(m.hero_hp, tonic_heal_amount + 5)
                next_party = match List.first(fight.party) {
                    Ok(hc) => [{ ..hc, health: healed.state }]
                    Err(_) => fight.party
                }
                next_fight = { ..fight, party: next_party }
                {
                    ..m,
                    inv: Box.box(next_inv),
                    hero_hp: healed.state,
                    mode: DragonFight(Box.box(next_fight)),
                    notice: "You drink a Red Tonic (+${healed.restored.to_str()} HP) facing the dragon!",
                }
            }
        }
    }
}

drink_tonic : Model -> Model
drink_tonic = |m| {
    if tonic_count(m) == 0 {
        { ..m, notice: "No Red Tonics in your bag! Visit the Armory or Healer." }
    } else if m.hero_hp.hp >= m.hero_hp.max_hp {
        { ..m, notice: "You are already at full HP." }
    } else {
        next_inv = match Inventory.remove_item(Box.unbox(m.inv), "tonic", 1) {
            Ok(s) => s
            Err(_) => Box.unbox(m.inv)
        }
        healed = Health.heal(m.hero_hp, tonic_heal_amount)
        {
            ..m,
            inv: Box.box(next_inv),
            hero_hp: healed.state,
            notice: "You drink a Red Tonic (+${healed.restored.to_str()} HP). ${tonic_count({ ..m, inv: Box.box(next_inv) }).to_str()} left.",
        }
    }
}

cmd_flee : Model -> Model
cmd_flee = |m| match m.mode {
    Explore => { ..m, notice: "You are not in combat." }
    ForestFight(stored) => {
        enc = Box.unbox(stored)
        { ..m, mode: Explore, location: Inn, notice: "You flee from ${enc.name} back to the Red Dragon Inn." }
    }
    MasterDuel(stored) => {
        duel = Box.unbox(stored)
        _ = Combat.duel_forfeit(duel, Challenger)
        { ..m, mode: Explore, location: Inn, notice: "You forfeit the duel with Master Turgon and return to the Inn." }
    }
    DragonFight(_) => {
        { ..m, mode: Explore, location: Inn, notice: "You escape Vermithrax's fiery breath and retreat to the Inn!" }
    }
}

cmd_buy : Model, Str -> Model
cmd_buy = |m, raw_item| {
    if !exploring(m.mode) {
        { ..m, notice: "You cannot shop during combat!" }
    } else if raw_item == "" {
        { ..m, notice: "Armory: dagger(40) short_sword(90) long_sword(180) dragon_bane(360) leather(45) chain(110) plate(260) tonic(25)" }
    } else {
        match find_shop_item(raw_item) {
            Err(_) => { ..m, notice: "Hilda doesn't sell '${raw_item}'. Try: dagger, short_sword, long_sword, dragon_bane, leather, chain, plate, tonic." }
            Ok(item) => {
                armorer_res = get_npc(m.npcs, "armorer")
                gold = hero_gold(m)
                buy_check = match armorer_res {
                    Ok(armorer) => match Npc.buy_item(armorer, item.id, 1, gold) {
                        Ok(r) => Ok(r.state)
                        Err(InsufficientGold) => Err("Not enough gold! ${item.def.name} costs ${item.price.to_str()}g (you have ${gold.to_str()}g).")
                        Err(OutOfStock) => Err("${item.def.name} is sold out!")
                        Err(_) => Err("Cannot purchase ${item.def.name} right now.")
                    }
                    Err(_) => if gold < item.price { Err("Not enough gold!") } else { Ok(Npc.new({ id: "armorer", name: "Hilda", default_location: "armory", cycle_len: 0, schedule: [], dialogues: [], vendor_stock: [], quest_hooks: [] }, 0)) }
                }
                match buy_check {
                    Err(msg) => { ..m, location: Armory, notice: msg }
                    Ok(next_armorer) => {
                        match Inventory.add_item(Box.unbox(m.inv), item.def, 1) {
                            Err(DuplicateUnique) => { ..m, location: Armory, notice: "You already own the unique ${item.def.name}!" }
                            Err(BagFull) => { ..m, location: Armory, notice: "Your bag is full!" }
                            Err(OverWeight) => { ..m, location: Armory, notice: "Your bag cannot carry that weight!" }
                            Err(_) => { ..m, location: Armory, notice: "Could not add ${item.def.name} to bag." }
                            Ok(next_inv) => {
                                match hero_pay(m.bank, "armory", item.price, "buy ${item.id}") {
                                    Err(_) => { ..m, location: Armory, notice: "Not enough gold for ${item.def.name}." }
                                    Ok(next_bank) => {
                                        next_npcs = update_npc(m.npcs, "armorer", |_n| next_armorer)
                                        {
                                            ..m,
                                            location: Armory,
                                            inv: Box.box(next_inv),
                                            bank: next_bank,
                                            npcs: next_npcs,
                                            events: append_event(m.events, "Bought ${item.def.name} (-${item.price.to_str()}g)."),
                                            notice: "Bought ${item.def.name} for ${item.price.to_str()}g! Type 'equip ${item.id}' to wear it.",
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

cmd_equip : Model, Str -> Model
cmd_equip = |m, raw_item| {
    if !exploring(m.mode) {
        { ..m, notice: "No time to swap gear mid-fight! Finish or flee first." }
    } else if raw_item == "" {
        { ..m, notice: "Usage: equip <item> (type 'inv' to see your bag)." }
    } else {
    key = normalize_item_key(raw_item)
    found = List.fold_until(Box.unbox(m.inv).bag, { idx: 0.U64, hit: Bool.False, target: 0.U64 }, |acc, stack| {
        if stack.def.id == key {
            Break({ idx: acc.idx, hit: Bool.True, target: acc.idx })
        } else {
            Continue({ idx: acc.idx + 1, hit: Bool.False, target: 0 })
        }
    })
    if !found.hit {
        { ..m, notice: "No '${raw_item}' found in your bag. Type 'inv' to inspect." }
    } else {
        match Inventory.equip_from_bag(Box.unbox(m.inv), found.target) {
            Ok(next_inv) => {
                next_m = { ..m, inv: Box.box(next_inv) }
                { ..next_m, notice: "Equipped ${key}! ATK=${hero_attack(next_m).to_str()}, DEF=${hero_defense(next_m).to_str()}." }
            }
            Err(NotEquippable) => { ..m, notice: "'${raw_item}' cannot be equipped." }
            Err(BrokenItem) => { ..m, notice: "'${raw_item}' is broken." }
            Err(_) => { ..m, notice: "Could not equip '${raw_item}'." }
        }
    }
    }
}

cmd_bank : Model, Str, Str -> Model
cmd_bank = |m, action, amt_str| {
    if !exploring(m.mode) {
        { ..m, notice: "Leave combat before visiting Redbrook Bank." }
    } else {
        match U64.from_str(amt_str) {
            Err(_) => {
                if action != "deposit" and action != "withdraw" {
                    { ..m, location: Bank, notice: "Unknown bank action '${action}'. Usage: bank deposit <amt> | bank withdraw <amt> (Purse ${hero_gold(m).to_str()}g, Vault ${vault_gold(m).to_str()}g)" }
                } else if amt_str == "" {
                    { ..m, location: Bank, notice: "How much? Usage: bank deposit <amt> | bank withdraw <amt> (Purse ${hero_gold(m).to_str()}g, Vault ${vault_gold(m).to_str()}g)" }
                } else {
                    { ..m, location: Bank, notice: "Invalid amount '${amt_str}'. Usage: bank deposit <amt> | bank withdraw <amt> (Purse ${hero_gold(m).to_str()}g, Vault ${vault_gold(m).to_str()}g)" }
                }
            }
            Ok(amt) => {
                if amt == 0 {
                    { ..m, location: Bank, notice: "Amount must be greater than zero." }
                } else if action == "deposit" or action == "dep" or action == "d" {
                    match Currency.transfer(m.bank, currency_code, "hero", "vault", amt, "bank deposit") {
                        Ok(nb) => {
                            next = { ..m, location: Bank, bank: nb }
                            { ..next, notice: "Deposited ${amt.to_str()}g. Purse: ${hero_gold(next).to_str()}g, Vault: ${vault_gold(next).to_str()}g." }
                        }
                        Err(_) => { ..m, location: Bank, notice: "Insufficient gold in purse (have ${hero_gold(m).to_str()}g)." }
                    }
                } else if action == "withdraw" or action == "wd" or action == "w" {
                    match Currency.transfer(m.bank, currency_code, "vault", "hero", amt, "bank withdraw") {
                        Ok(nb) => {
                            next = { ..m, location: Bank, bank: nb }
                            { ..next, notice: "Withdrew ${amt.to_str()}g. Purse: ${hero_gold(next).to_str()}g, Vault: ${vault_gold(next).to_str()}g." }
                        }
                        Err(_) => { ..m, location: Bank, notice: "Insufficient gold in vault (have ${vault_gold(m).to_str()}g)." }
                    }
                } else {
                    { ..m, location: Bank, notice: "Unknown bank action '${action}'. Usage: bank deposit <amt> | bank withdraw <amt>" }
                }
            }
        }
    }
}

cmd_rest : Model -> Model
cmd_rest = |m| {
    if !exploring(m.mode) {
        { ..m, notice: "Cannot rest while in combat!" }
    } else {
        gold = hero_gold(m)
        if m.hero_hp.hp >= m.hero_hp.max_hp and m.hero_hp.mana >= m.hero_hp.max_mana {
            { ..m, location: Inn, notice: "You feel well rested at the Red Dragon Inn." }
        } else if gold < inn_rest_cost and m.hero_hp.hp * 2 < m.hero_hp.max_hp {
            # A broke hero may nap by the hearth, but only up to half HP:
            # full recovery still costs the room (or the healer/tonics).
            healed = Health.heal(m.hero_hp, m.hero_hp.max_hp / 2 - m.hero_hp.hp)
            { ..m, location: Inn, hero_hp: healed.state, notice: "Barnaby lets you nap by the hearth (+${healed.restored.to_str()} HP, up to half). A room (${inn_rest_cost.to_str()}g) restores fully." }
        } else if gold < inn_rest_cost {
            { ..m, location: Inn, notice: "Barnaby shakes his head: the hearth nap only mends you to half HP. A room costs ${inn_rest_cost.to_str()}g (you have ${gold.to_str()}g); earn gold in the 'forest'." }
        } else {
            next_bank = match hero_pay(m.bank, "inn", inn_rest_cost, "inn room") {
                Ok(nb) => nb
                Err(_) => m.bank
            }
            full_hp = Health.restore_stamina(Health.restore_mana(Health.heal(m.hero_hp, m.hero_hp.max_hp).state, 999), 999)
            {
                ..m,
                location: Inn,
                bank: next_bank,
                hero_hp: full_hp,
                events: append_event(m.events, "Rested at the Inn (-${inn_rest_cost.to_str()}g)."),
                notice: "You sleep soundly at the Red Dragon Inn (-${inn_rest_cost.to_str()}g). HP restored to ${full_hp.hp.to_str()}!",
            }
        }
    }
}

cmd_talk : Model -> Model
cmd_talk = |m| {
    if !exploring(m.mode) {
        { ..m, notice: "No time to chat mid-fight! 'attack', 'heal', or 'flee' first." }
    } else {
    target_id = match npc_id_at(m.location) {
        Ok(id) => id
        Err(_) => "bartender"
    }
    match get_npc(m.npcs, target_id) {
        Err(_) => { ..m, notice: "Nobody responds here." }
        Ok(npc) => {
            ctx : Npc.WorldContext
            ctx = { tick: m.inn_state.day, flags: world_flags(m) }
            line_res = Npc.talk(npc, ctx)
            talked_npc = match line_res {
                Ok(r) => r.state
                Err(_) => npc
            }
            line_text = match line_res {
                Ok(r) => r.line.text
                Err(_) => "${npc.def.name} nods quietly."
            }
            # Accept available quests & turn in completed quests tied to this NPC
            hooks = Npc.available_quest_hooks(talked_npc, world_flags(m))
            q_step = List.fold(hooks, { journal: m.journal, bank: m.bank, xp: m.xp, npcs: update_npc(m.npcs, target_id, |_n| talked_npc), notes: [] }, |acc, hook| {
                match Quest.get_quest(acc.journal, hook.quest_id) {
                    Err(_) => acc
                    Ok(entry) => match entry.status {
                        Available => match Quest.accept(acc.journal, hook.quest_id) {
                            Ok(j2) => { ..acc, journal: j2, notes: List.append(acc.notes, "Accepted '${entry.def.title}'.") }
                            Err(_) => acc
                        }
                        Active => if Quest.all_required_done(entry) {
                            match Quest.complete(acc.journal, hook.quest_id) {
                                Ok(cr) => {
                                    b2 = treasury_transfer_to_hero(acc.bank, cr.reward.gold, "quest ${hook.quest_id}")
                                    n2 = List.fold(cr.reward.reputation, acc.npcs, |nl, rep| {
                                        update_npc(nl, rep.npc_id, |one| Npc.adjust_reputation(one, rep.delta))
                                    })
                                    {
                                        journal: cr.journal,
                                        bank: b2,
                                        xp: acc.xp + cr.reward.xp,
                                        npcs: n2,
                                        notes: List.append(acc.notes, "Completed '${entry.def.title}' (+${cr.reward.xp.to_str()} XP, +${cr.reward.gold.to_str()}g)!"),
                                    }
                                }
                                Err(_) => acc
                            }
                        } else {
                            acc
                        }
                        _ => acc
                    }
                }
            })
            extra = if List.len(q_step.notes) > 0 { " " |> Str.concat(Str.join_with(q_step.notes, " ")) } else { "" }
            next_events = if List.len(q_step.notes) > 0 {
                append_event(m.events, Str.join_with(q_step.notes, " "))
            } else {
                m.events
            }
            {
                ..m,
                npcs: q_step.npcs,
                journal: q_step.journal,
                bank: q_step.bank,
                xp: q_step.xp,
                events: next_events,
                notice: "${line_text}${extra}",
            }
        }
    }
    }
}

cmd_challenge : Model -> Model
cmd_challenge = |m| {
    if !exploring(m.mode) {
        { ..m, notice: "Finish your current fight first." }
    } else {
        needed = xp_for_next(m.level)
        if m.xp < needed {
            { ..m, location: Master, notice: "Master Turgon says: 'Need ${needed.to_str()} XP for Level ${(m.level + 1).to_str()} (you have ${m.xp.to_str()}).'" }
        } else {
            hero_c = make_hero_combatant(m)
            master_c = make_master_combatant(m.level)
            match Combat.new_duel(hero_c, master_c, 0, 12, m.rng) {
                Err(_) => { ..m, location: Master, notice: "Heal up before challenging Master Turgon!" }
                Ok(d0) => {
                    d1 = match Combat.duel_set_ready(d0, Challenger, Bool.True) {
                        Ok(d) => d
                        Err(_) => d0
                    }
                    d2 = match Combat.duel_set_ready(d1, Opponent, Bool.True) {
                        Ok(d) => d
                        Err(_) => d1
                    }
                    match Combat.duel_start(d2) {
                        Ok(active) => {
                            ..m,
                            location: Master,
                            mode: MasterDuel(Box.box(active)),
                            notice: "Duel begun vs Master Turgon (HP ${master_c.health.hp.to_str()})! Type 'attack', 'heal', or 'flee'.",
                        }
                        Err(_) => { ..m, location: Master, notice: "Master Turgon is not ready." }
                    }
                }
            }
        }
    }
}

cmd_dragon : Model -> Model
cmd_dragon = |m| {
    if !exploring(m.mode) {
        { ..m, notice: "Finish your current fight first." }
    } else if m.dragon_slain > 0 {
        { ..m, notice: "Vermithrax is already slain. Type 'next' for a harder hero or 'reset' for a new run." }
    } else if !Health.is_alive(m.hero_hp) {
        { ..m, notice: "You must be alive to face the Red Dragon." }
    } else {
        fight = start_dragon_fight(m)
        {
            ..m,
            location: DragonLair,
            mode: DragonFight(Box.box(fight)),
            notice: "Vermithrax the Red roars! (HP ${fight.boss.health.hp.to_str()}/${fight.boss.health.max_hp.to_str()}, Phase 1) Type 'attack', 'heal', or 'flee'.",
        }
    }
}

cmd_nextday : Model -> Model
cmd_nextday = |m| {
    if !exploring(m.mode) {
        { ..m, notice: "Finish or flee combat before sleeping until tomorrow." }
    } else {
        ready_inn = if m.inn_state.turns > 0 { { ..m.inn_state, turns: 0 } } else { m.inn_state }
        match Inn.tomorrow(ready_inn) {
            Err(FinalDay) => { ..m, notice: "Day 366 is the final day of the year!" }
            Err(_) => { ..m, notice: "Cannot advance to the next day right now." }
            Ok(next_inn) => {
                restored_hp = Health.heal(m.hero_hp, m.hero_hp.max_hp / 2).state
                deadline_hit = next_inn.day > dragon_deadline_for(m.wins) and m.dragon_slain == 0
                {
                    ..m,
                    location: Inn,
                    inn_state: next_inn,
                    fights_left: m.max_fights,
                    hero_hp: restored_hp,
                    phase: if deadline_hit { "lost" } else { m.phase },
                    events: append_event(m.events, "Dawn of Day ${next_inn.day.to_str()}: fights & tavern turns refreshed."),
                    notice: if deadline_hit {
                        "Day ${next_inn.day.to_str()}: the dragon burned Redbrook while you tarried. Game over - type 'next' for a new hero or 'reset'."
                    } else {
                        "Day ${next_inn.day.to_str()} dawns! ${m.max_fights.to_str()} forest fights and ${next_inn.turns.to_str()} tavern turns ready. Dragon due by day ${dragon_deadline_for(m.wins).to_str()}."
                    },
                }
            }
        }
    }
}

cmd_inn_action : Model, Inn.Action, Str -> Model
cmd_inn_action = |m, action, ok_msg| {
    if !exploring(m.mode) {
        { ..m, notice: "Inn chores wait until the fight ends! 'attack', 'heal', or 'flee' first." }
    } else {
    match Inn.act(m.inn_state, action) {
        Ok(next_inn) => {
            {
                ..m,
                location: Inn,
                inn_state: next_inn,
                events: append_event(m.events, ok_msg),
                notice: "${ok_msg} (Inn turns left: ${next_inn.turns.to_str()}, renown: ${next_inn.renown.to_str()})",
            }
        }
        Err(NoTurns) => { ..m, location: Inn, notice: "No tavern turns left today. Run 'nextday'!" }
        Err(NeedWood) => { ..m, location: Inn, notice: "Need 2 wood! Try 'forage' first." }
        Err(NeedHerbs) => { ..m, location: Inn, notice: "Need 1 herb! Try 'forage' first." }
        Err(NeedCoins) => { ..m, location: Inn, notice: "Need 2 inn coins! Try 'brew' or 'repair'." }
        Err(AlreadyToday) => { ..m, location: Inn, notice: "Already done today. Run 'nextday' for tomorrow." }
        Err(_) => { ..m, location: Inn, notice: "Inn action unavailable right now." }
    }
    }
}

cmd_inn_order : Model, Str -> Model
cmd_inn_order = |m, kind| {
    if !exploring(m.mode) {
        { ..m, notice: "Cellar orders wait until the fight ends! 'attack', 'heal', or 'flee' first." }
    } else {
    order_res = match kind {
        "provisions" => Ok(Inn.Order.Provisions)
        "preserves" => Ok(Inn.Order.Preserves)
        "crates" => Ok(Inn.Order.Crates)
        _ => Err(Invalid)
    }
    match order_res {
        Err(_) => { ..m, location: Inn, notice: "Usage: order <provisions|preserves|crates> (requires renown >= 4)." }
        Ok(order) => match Inn.dispatch_order(m.inn_state, order) {
            Ok(next_inn) => {
                pay = match kind {
                    "provisions" => 10.U64
                    "preserves" => 15.U64
                    _ => 20.U64
                }
                next_bank = treasury_transfer_to_hero(m.bank, pay, "inn ${kind} order")
                { ..m, location: Inn, inn_state: next_inn, bank: next_bank, notice: "Dispatched ${kind} order! +${pay.to_str()}g wages. Inn coins: ${next_inn.coins.to_str()}." }
            }
            Err(CellarLocked) => { ..m, location: Inn, notice: "Cellar locked! Reach renown 4 via 'repair' and 'story' first." }
            Err(NoTurns) => { ..m, location: Inn, notice: "No tavern turns left today." }
            Err(NotEnoughStock) => { ..m, location: Inn, notice: "Not enough wood/herbs in cellar stock." }
            Err(_) => { ..m, location: Inn, notice: "Order could not be dispatched." }
        }
    }
    }
}

# ---------------------------------------------------------------------------
# Next Objective, Danger Warnings, Buttons, Next Run
# ---------------------------------------------------------------------------

# The single next objective, named with the exact command to type. Only
# revealed by the paid, capped 'hint' command (cmd_hint) - the main view
# shows the GOAL line and hint price/remaining count, not the objective.
hint_text : Model -> Str
hint_text = |m| {
    deadline = dragon_deadline_for(m.wins)
    if m.phase == "won" {
        "Objective complete: Vermithrax is slain! Type 'next' for a new hero against a harder dragon (${dragon_hp_for(m.wins + 1).to_str()} HP, due by day ${dragon_deadline_for(m.wins + 1).to_str()}), or 'reset'."
    } else if m.phase == "lost" {
        "This hero's tale has ended. Type 'next' for a new hero on day 1 (prestige and wins carry over), or 'reset'."
    } else {
        match m.mode {
            ForestFight(stored) => {
                enc = Box.unbox(stored)
                if m.hero_hp.hp * 4 <= m.hero_hp.max_hp and tonic_count(m) > 0 {
                    "Objective: survive ${enc.name} (${enc.hp.to_str()} HP) - 'heal' now, then 'attack'."
                } else if m.hero_hp.hp * 4 <= m.hero_hp.max_hp {
                    "Objective: survive ${enc.name} (${enc.hp.to_str()} HP) - no tonics left, consider 'flee'."
                } else {
                    "Objective: slay ${enc.name} (${enc.hp.to_str()}/${enc.max_hp.to_str()} HP) with 'attack' for ${enc.xp.to_str()} XP and ${enc.gold.to_str()}g."
                }
            }
            MasterDuel(_) => "Objective: beat Master Turgon with 'attack' ('heal' if hurt, 'flee' to forfeit) to reach level ${(m.level + 1).to_str()}."
            DragonFight(stored) => {
                fight = Box.unbox(stored)
                tele = match fight.telegraph {
                    Charging(t) => " ${t.attack_name} lands in ${t.remaining_ticks.to_str()} tick(s) - 'heal' or finish it fast!"
                    None => ""
                }
                "Objective: slay Vermithrax (${fight.boss.health.hp.to_str()}/${fight.boss.health.max_hp.to_str()} HP) with 'attack'.${tele}"
            }
            Explore => {
                if m.hero_hp.hp * 4 <= m.hero_hp.max_hp {
                    "Objective: recover first - 'rest' at the inn, 'heal' at the healer, or drink a tonic with 'heal'."
                } else {
                    quest_hint(m, deadline)
                }
            }
        }
    }
}

quest_hint : Model, U64 -> Str
quest_hint = |m, deadline| {
    forest_q = Quest.get_status(m.journal, "q_forest")
    troll_q = Quest.get_status(m.journal, "q_troll")
    if forest_q == Ok(Available) {
        "Objective: 'talk' to Barnaby at the inn to accept Clear the Whispering Woods and Slay the Red Dragon (due by day ${deadline.to_str()})."
    } else if forest_q == Ok(Active) and !quest_done(m, "q_forest") {
        if m.fights_left == 0 {
            "Objective: no forest fights left today - do inn chores ('repair', 'story') or 'nextday', then hunt goblins for Clear the Whispering Woods."
        } else {
            "Objective: 'forest' and slay goblins (${quest_progress(m, "q_forest")}) for Clear the Whispering Woods."
        }
    } else if forest_q == Ok(Active) {
        "Objective: 'talk' to Barnaby at the inn to turn in Clear the Whispering Woods and unlock the troll bounty."
    } else if m.xp >= xp_for_next(m.level) {
        "Objective: 'challenge' Master Turgon now - you have ${m.xp.to_str()}/${xp_for_next(m.level).to_str()} XP for level ${(m.level + 1).to_str()}."
    } else if troll_q == Ok(Available) {
        "Objective: 'talk' to Hilda at the armory ('go armory') to accept the Mossbridge Troll Bounty."
    } else if troll_q == Ok(Active) and !quest_done(m, "q_troll") and m.fights_left > 0 {
        "Objective: 'forest' and hunt the Mossbridge Troll for Hilda's bounty (level 2+ foes)."
    } else if troll_q == Ok(Active) and quest_done(m, "q_troll") {
        "Objective: 'talk' to Hilda at the armory ('go armory') to claim the troll bounty."
    } else if m.fights_left > 0 and (m.level < 3 or hero_attack(m) < 16) {
        "Objective: 'forest' for XP and gold - ${m.xp.to_str()}/${xp_for_next(m.level).to_str()} XP to challenge the Master, dragon due by day ${deadline.to_str()} (day ${m.inn_state.day.to_str()})."
    } else if m.inn_state.renown < 4 and m.inn_state.turns > 0 {
        "Objective: raise inn renown ${m.inn_state.renown.to_str()}/4 with 'repair' and 'story' to open the cellar, then 'order' commissions."
    } else if hero_attack(m) < 16 {
        "Objective: upgrade steel - 'buy long_sword' or 'buy dragon_bane' at the armory, then 'equip' it (ATK ${hero_attack(m).to_str()} now, ${hero_gold(m).to_str()}g in purse)."
    } else if m.fights_left == 0 and m.inn_state.turns == 0 {
        "Objective: the day is spent - 'nextday' to refresh fights and tavern turns (dragon due by day ${deadline.to_str()})."
    } else {
        "Objective: you look ready - 'dragon' to face Vermithrax (${dragon_hp_for(m.wins).to_str()} HP) before day ${deadline.to_str()} ends."
    }
}

quest_done : Model, Str -> Bool
quest_done = |m, quest_id| match Quest.get_quest(m.journal, quest_id) {
    Ok(entry) => Quest.all_required_done(entry)
    Err(_) => Bool.False
}

quest_progress : Model, Str -> Str
quest_progress = |m, quest_id| match Quest.get_quest(m.journal, quest_id) {
    Ok(entry) => Str.join_with(List.map(entry.objectives, |o| "${o.progress.to_str()}/${o.required.to_str()}"), ", ")
    Err(_) => "0/0"
}

# Live danger warnings for the header: low HP, a lethal next hit, the
# dragon deadline closing in, or a spent day.
danger_line : Model -> Str
danger_line = |m| {
    deadline = dragon_deadline_for(m.wins)
    days_left = if m.inn_state.day >= deadline { 0 } else { deadline - m.inn_state.day }
    w0 : List(Str)
    w0 = []
    w1 = if m.phase == "won" {
        List.append(w0, "run complete - type 'next' for a harder hero")
    } else if m.phase == "lost" {
        List.append(w0, "game over - type 'next' for a new hero")
    } else {
        w0
    }
    w2 = if m.phase == "in_progress" and m.hero_hp.hp * 4 <= m.hero_hp.max_hp {
        List.append(w1, "low HP ${m.hero_hp.hp.to_str()}/${m.hero_hp.max_hp.to_str()} - 'heal', 'rest', or 'flee'")
    } else {
        w1
    }
    w2b = if m.phase == "in_progress" and m.hero_hp.lives <= 1 {
        List.append(w2, "last life - one more death ends this hero")
    } else {
        w2
    }
    w3 = match m.mode {
        ForestFight(stored) => {
            enc = Box.unbox(stored)
            if Combat.compute_damage(enc.attack, hero_defense(m), 100) >= m.hero_hp.hp {
                List.append(w2b, "${enc.name}'s next hit can kill you")
            } else {
                w2b
            }
        }
        DragonFight(stored) => {
            fight = Box.unbox(stored)
            tele_w = match fight.telegraph {
                Charging(t) => List.append(w2b, "${t.attack_name} lands in ${t.remaining_ticks.to_str()} tick(s)")
                None => w2b
            }
            if fight.enraged {
                List.append(tele_w, "Vermithrax is ENRAGED - finish it or 'flee'")
            } else {
                tele_w
            }
        }
        _ => w2b
    }
    w4 = if m.phase == "in_progress" and m.dragon_slain == 0 and days_left <= 3 {
        List.append(w3, "Vermithrax burns Redbrook after day ${deadline.to_str()} (${days_left.to_str()} day(s) left)")
    } else {
        w3
    }
    w5 = if m.phase == "in_progress" and exploring(m.mode) and m.fights_left == 0 {
        List.append(w4, "no forest fights left today - inn chores or 'nextday'")
    } else {
        w4
    }
    severe_mode = match m.mode {
        DragonFight(stored) => Box.unbox(stored).enraged or Box.unbox(stored).telegraph != None
        ForestFight(stored) => Combat.compute_damage(Box.unbox(stored).attack, hero_defense(m), 100) >= m.hero_hp.hp
        _ => Bool.False
    }
    severe = m.phase == "lost" or
        (m.phase == "in_progress" and m.hero_hp.lives <= 1) or
        (m.phase == "in_progress" and m.hero_hp.hp * 4 <= m.hero_hp.max_hp) or
        (m.phase == "in_progress" and m.dragon_slain == 0 and days_left <= 1) or
        severe_mode
    if List.len(w5) == 0 {
        ""
    } else if severe {
        "\nDANGER: ${Str.join_with(w5, "; ")}"
    } else {
        "\nWARNING: ${Str.join_with(w5, "; ")}"
    }
}

# Declared button row for host default-controls decks, the text box, and
# the Quake terminal: every bracketed label is a complete command that can
# be sent verbatim (multi-word labels included, e.g. [bank deposit 10]),
# chosen for the current mode and location. [undo] is appended only
# while an undo is actually available (cap not spent, a non-assist
# command on the tape), and [hint] drops out once hints are spent. The same list is exported as records "buttons"
# for hosts that prefer structured controls over parsing the text row.
buttons_list : Model -> List(Str)
buttons_list = |m| {
    base = if m.phase == "won" or m.phase == "lost" {
        ["next", "reset", "hint", "help"]
    } else {
        match m.mode {
            ForestFight(_) => ["attack", "heal", "flee", "hint", "help"]
            MasterDuel(_) => ["attack", "heal", "flee", "hint", "help"]
            DragonFight(_) => ["attack", "heal", "flee", "hint", "help"]
            Explore => match m.location {
                Inn => ["forest", "talk", "rest", "forage", "hint", "nextday"]
                Forest => ["forest", "rest", "hint", "nextday", "help"]
                Armory => ["buy tonic", "inv", "talk", "forest", "hint"]
                Bank => if vault_gold(m) > 0 { ["bank deposit 10", "bank withdraw 10", "inv", "forest", "hint"] } else { ["bank deposit 10", "inv", "forest", "hint"] }
                Healer => ["heal", "rest", "forest", "hint", "help"]
                Master => ["challenge", "talk", "forest", "hint", "help"]
                DragonLair => ["dragon", "forest", "rest", "hint", "help"]
            }
        }
    }
    hinted = if m.hints_used >= max_hints {
        List.keep_if(base, |c| c != "hint")
    } else {
        base
    }
    if can_undo(m) {
        List.append(hinted, "undo")
    } else {
        hinted
    }
}

button_row : Model -> Str
button_row = |m| {
    labels = Str.join_with(List.map(buttons_list(m), |c| "[${c}]"), " ")
    "Buttons: ${labels}"
}

# After a win or a loss, 'next' starts a new hero on day 1 instead of a
# dead end: prestige and wins carry over, and after a win the dragon,
# forest foes, and deadline all get harder. The command log is preserved
# so the DI1 tape replays the whole saga, this command included.
cmd_next_run : Model -> Model
cmd_next_run = |m| {
    fresh = init(m.seed)
    new_wins = if m.phase == "won" { m.wins + 1 } else { m.wins }
    {
        ..fresh,
        wins: new_wins,
        prestige: m.prestige,
        hints_used: m.hints_used,
        undos_used: m.undos_used,
        assist_debt: m.assist_debt,
        rng: Combat.step_seed(m.rng),
        command_log: m.command_log,
        events: append_event(fresh.events, "A new hero arrives in Redbrook (wins ${new_wins.to_str()}, prestige ${m.prestige.to_str()} carried over)."),
        notice: if m.phase == "won" {
            "A new hero arrives! Vermithrax returns stronger (${dragon_hp_for(new_wins).to_str()} HP, ATK ${dragon_attack_for(new_wins).to_str()}), due by day ${dragon_deadline_for(new_wins).to_str()}. Type 'hint' for your first objective."
        } else {
            "A new hero arrives on day 1 (wins ${new_wins.to_str()}, prestige ${m.prestige.to_str()} carried over). Slay Vermithrax by day ${dragon_deadline_for(new_wins).to_str()} - type 'hint'."
        },
    }
}

# ---------------------------------------------------------------------------
# View & Layout (escape-free BBS ASCII)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "inv" {
        view_inventory(m)
    } else if m.inspect == "quests" {
        view_quests(m)
    } else if m.inspect == "graph" {
        view_graph(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

status_header : Model -> Str
status_header = |m| {
    conserved_tag = if Currency.conserved(m.bank) { "OK" } else { "ERR" }
    deadline = dragon_deadline_for(m.wins)
    days_left = if m.inn_state.day >= deadline { 0 } else { deadline - m.inn_state.day }
    goal = if m.phase == "won" {
        "GOAL: complete - type 'next' for a harder hero"
    } else if m.phase == "lost" {
        "GOAL: failed - type 'next' for a new hero"
    } else {
        "GOAL: slay Vermithrax by day ${deadline.to_str()} (${days_left.to_str()} day(s) left)"
    }
    banner = "=== DRAGON INN DOOR ===  Day ${m.inn_state.day.to_str()} | ${location_name(m.location)} | Fights ${m.fights_left.to_str()}/${m.max_fights.to_str()}"
    line1 = "HP ${m.hero_hp.hp.to_str()}/${m.hero_hp.max_hp.to_str()} (Lives ${m.hero_hp.lives.to_str()}) | LVL ${m.level.to_str()} | XP ${m.xp.to_str()}/${xp_for_next(m.level).to_str()} | Slain ${m.dragon_slain.to_str()}"
    line2 = "Gold ${hero_gold(m).to_str()}g | Bank ${vault_gold(m).to_str()}g [${conserved_tag}] | Wpn ${weapon_name(m)} | Arm ${armor_name(m)}"
    line3 = "Score ${score_of(m).to_str()} | Grade ${grade_of(m)} | Renown ${m.inn_state.renown.to_str()}/4 | Prestige ${m.prestige.to_str()} | Wins ${m.wins.to_str()} | ${goal}"
    "${banner}\n${line1}\n${line2}\n${line3}${danger_line(m)}"
}

view_main : Model -> Str
view_main = |m| {
    header = status_header(m)
    body = match m.mode {
        ForestFight(stored) => {
            enc = Box.unbox(stored)
            "--- FOREST ENCOUNTER ---\nFoe: ${enc.name}  HP ${enc.hp.to_str()}/${enc.max_hp.to_str()}  ATK ${enc.attack.to_str()}  DEF ${enc.defense.to_str()}\nYour ATK ${hero_attack(m).to_str()} | DEF ${hero_defense(m).to_str()} | Tonics ${tonic_count(m).to_str()}\nActions: attack (a) | heal (h) | flee"
        }
        MasterDuel(stored) => {
            duel = Box.unbox(stored)
            "--- TRAINING YARD DUEL (Round ${duel.round.to_str()}/${duel.max_rounds.to_str()}) ---\nHero HP ${duel.challenger.health.hp.to_str()}/${duel.challenger.health.max_hp.to_str()} vs Turgon HP ${duel.opponent.health.hp.to_str()}/${duel.opponent.health.max_hp.to_str()}\nActions: attack (a) | heal (h) | flee"
        }
        DragonFight(stored) => {
            fight = Box.unbox(stored)
            p_name = match Combat.current_boss_phase(fight) {
                Phase(p) => p.name
                None => "Wyrm"
            }
            enrage = if fight.enraged { " [ENRAGED]" } else { "" }
            tele = match fight.telegraph {
                Charging(t) => "\nDANGER: ${t.attack_name} lands in ${t.remaining_ticks.to_str()} tick(s)!"
                None => ""
            }
            "--- LAIR OF THE RED DRAGON ---\nVermithrax (${p_name})${enrage}  HP ${fight.boss.health.hp.to_str()}/${fight.boss.health.max_hp.to_str()} (${Combat.boss_hp_pct(fight).to_str()}%)\nHero HP ${m.hero_hp.hp.to_str()}/${m.hero_hp.max_hp.to_str()} | Tonics ${tonic_count(m).to_str()}${tele}\nActions: attack (a) | heal (h) | flee"
        }
        Explore => {
            inn_di1 = match Inn.snapshot(m.inn_state) {
                Ok(tok) => tok
                Err(_) => "invalid"
            }
            cellar = if Inn.cellar_open(m.inn_state) { "OPEN" } else { "locked (renown ${m.inn_state.renown.to_str()}/4)" }
            map_block = Str.join_with([
                "+-----------------------------------------+",
                "| [inn] Red Dragon Inn   [forest] Woods   |",
                "| [armory] Hilda's Shop  [bank]   Vault   |",
                "| [healer] Apothecary    [master] Yard    |",
                "| [dragon] Vermithrax's Lair              |",
                "+-----------------------------------------+",
                "Tavern: turns ${m.inn_state.turns.to_str()}/3 | coins ${m.inn_state.coins.to_str()} | wood ${m.inn_state.wood.to_str()} | herbs ${m.inn_state.herbs.to_str()} | cellar ${cellar}",
                "Inn save: ${inn_di1}",
            ], "\n")
            map_block
        }
    }
    cmds_line = "Cmd: go <place> | forest | talk | rest | buy | equip | bank | challenge | dragon | nextday | hint | next | undo | inv | quests | graph | help"
    assist_line = "Hint: type 'hint' for the next objective (${left_of(m.hints_used, max_hints).to_str()} left, -${assist_cost.to_str()} score each) | Undo: ${left_of(m.undos_used, max_undos).to_str()} left (-${assist_cost.to_str()} score each) | Assist debt ${m.assist_debt.to_str()}"
    "${header}\n${body}\n> ${m.notice}\n${assist_line}\n${button_row(m)}\n${cmds_line}"
}

view_inventory : Model -> Str
view_inventory = |m| {
    bag_lines = if List.len(Box.unbox(m.inv).bag) == 0 {
        ["  (bag empty)"]
    } else {
        List.map(Box.unbox(m.inv).bag, |s| "  - ${s.def.id}: ${s.def.name} x${s.quantity.to_str()} (wt ${s.def.weight.to_str()})")
    }
    lines = List.concat(
        [
            status_header(m),
            "--- INVENTORY (${Inventory.used_slots(Box.unbox(m.inv)).to_str()}/${Box.unbox(m.inv).max_slots.to_str()} slots, wt ${Inventory.bag_weight(Box.unbox(m.inv)).to_str()}/${Box.unbox(m.inv).max_weight.to_str()}) ---",
            "Equipped: Weapon=${weapon_name(m)}, Armor=${armor_name(m)} (ATK ${hero_attack(m).to_str()}, DEF ${hero_defense(m).to_str()})",
        ],
        bag_lines,
    )
    Str.join_with(List.concat(lines, ["Type 'inv' to close, or 'equip <item>'.", button_row(m)]), "\n")
}

view_quests : Model -> Str
view_quests = |m| {
    q_lines = List.map(m.journal.entries, |e| {
        st = match e.status {
            Locked => "LOCKED"
            Available => "AVAIL"
            Active => "ACTIVE"
            Completed => "DONE"
            Failed => "FAIL"
        }
        objs = Str.join_with(List.map(e.objectives, |o| "${o.progress.to_str()}/${o.required.to_str()}"), ",")
        "  [${st}] ${e.def.title} (${objs}) -> +${e.def.reward.xp.to_str()} XP, +${e.def.reward.gold.to_str()}g"
    })
    lines = List.concat([status_header(m), "--- QUEST JOURNAL ---"], q_lines)
    Str.join_with(List.concat(lines, ["Talk to NPCs at inn/armory/master to accept or turn in quests.", button_row(m)]), "\n")
}

view_graph : Model -> Str
view_graph = |m| {
    triples = graph_triples(m)
    t_lines = List.map(triples, |t| "  (${t.s}, ${t.p}, ${t.o})")
    lines = List.concat([status_header(m), "--- ID-GRAPH TRIPLES (id.dragon-inn-door/v1) ---"], t_lines)
    Str.join_with(List.concat(lines, ["Type 'graph' to close.", button_row(m)]), "\n")
}

view_help : Model -> Str
view_help = |m| {
    Str.join_with([
        status_header(m),
        "--- COMMANDS ---",
        "  go <inn|forest|armory|bank|healer|master|dragon>",
        "  forest | fight | f      Start a daily forest encounter",
        "  attack | a              Strike in forest, duel, or dragon fight",
        "  heal | h                Drink tonic (or full heal at Apothecary)",
        "  flee                    Escape combat / forfeit duel",
        "  buy <item>              Armory: dagger, short_sword, long_sword, dragon_bane, leather, chain, plate, tonic",
        "  equip <item>            Equip weapon or armor from bag",
        "  inv                     Toggle inventory view",
        "  bank deposit|withdraw <amt>",
        "  rest | talk | quests    Inn recovery, NPC dialogue & quest DAG",
        "  forage | brew | repair | story | order <provisions|preserves|crates>",
        "  challenge               Duel Master Turgon to level up",
        "  dragon                  Face Vermithrax the Red (3-phase boss)",
        "  hint                    Name your next objective (20 per saga, -25 score each)",
        "  next | rematch          After a win/loss: new hero, harder dragon (wins carry over)",
        "  undo                    Take back the last command (20 per saga, -25 score each; debt never refunded)",
        "  nextday | graph | legend | reset | help | records",
        button_row(m),
    ], "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    Str.join_with([
        status_header(m),
        "--- REDBROOK MAP & LEGEND ---",
        "  inn    : Red Dragon Inn (Barnaby, rest, daily tavern chores, cellar orders)",
        "  forest : Whispering Woods (10 daily fights for XP, gold, quest bounties)",
        "  armory : Hilda's Armory (weapons, armor, Red Tonics)",
        "  bank   : Redbrook Bank (conserved GLD ledger vault)",
        "  healer : Apothecary (15g full restore)",
        "  master : Training Yard (duel Master Turgon when XP >= level*40)",
        "  dragon : Dragon's Lair (Vermithrax the Red multi-phase boss)",
        "Type 'legend' to close.",
        button_row(m),
    ], "\n")
}

# ---------------------------------------------------------------------------
# Graph Records & JSON Export
# ---------------------------------------------------------------------------

Triple : { s : Str, p : Str, o : Str }

graph_triples : Model -> List(Triple)
graph_triples = |m| {
    hero_t = [
        { s: "id.dragon-inn-door/v1:hero", p: "level", o: m.level.to_str() },
        { s: "id.dragon-inn-door/v1:hero", p: "day", o: m.inn_state.day.to_str() },
        { s: "id.dragon-inn-door/v1:hero", p: "xp", o: m.xp.to_str() },
        { s: "id.dragon-inn-door/v1:hero", p: "gold", o: hero_gold(m).to_str() },
        { s: "id.dragon-inn-door/v1:hero", p: "vault", o: vault_gold(m).to_str() },
        { s: "id.dragon-inn-door/v1:hero", p: "location", o: location_slug(m.location) },
        { s: "id.dragon-inn-door/v1:hero", p: "prestige", o: m.prestige.to_str() },
        { s: "id.dragon-inn-door/v1:hero", p: "grade", o: grade_of(m) },
        { s: "id.dragon-inn-door/v1:hero", p: "phase", o: m.phase },
        { s: "id.dragon-inn-door/v1:hero", p: "conserved", o: if Currency.conserved(m.bank) { "true" } else { "false" } },
    ]
    quest_t = List.map(m.journal.entries, |e| {
        st = match e.status {
            Locked => "locked"
            Available => "available"
            Active => "active"
            Completed => "completed"
            Failed => "failed"
        }
        { s: "id.dragon-inn-door/v1:quest:${e.def.id}", p: "status", o: st }
    })
    slay_t = if m.dragon_slain > 0 {
        [{ s: "id.dragon-inn-door/v1:slay:${m.dragon_slain.to_str()}", p: "dragon", o: "vermithrax" }]
    } else {
        [{ s: "id.dragon-inn-door/v1:slay:0", p: "kills", o: m.kills.to_str() }]
    }
    ev_t = List.map_with_index(m.events, |ev, idx| {
        { s: "id.dragon-inn-door/v1:event:${(idx + 1).to_str()}", p: "note", o: ev }
    })
    List.concat(List.concat(hero_t, quest_t), List.concat(slay_t, ev_t))
}

score_of : Model -> U64
score_of = |m| {
    # Prestige carries across heroes, so only its first 100 points count:
    # re-levelling a fresh hero cannot farm score. Assist debt (hints +
    # undos) is subtracted, floored at zero.
    prestige_pts = if m.prestige > 100 { 100 } else { m.prestige }
    raw = m.xp + m.dragon_slain * 1000 + m.wins * 1000 + m.level * 100 + m.kills * 10 + prestige_pts
    if raw > m.assist_debt { raw - m.assist_debt } else { 0 }
}

# Arcade grade from the live score: F at the starting 100, D/C/B as the
# hero levels and kills, A for a dragon slaying, S for a slaying with
# levels, prestige, or carried wins on top.
grade_of : Model -> Str
grade_of = |m| {
    pts = score_of(m)
    if pts >= 1800 {
        "S"
    } else if pts >= 1300 {
        "A"
    } else if pts >= 800 {
        "B"
    } else if pts >= 450 {
        "C"
    } else if pts >= 200 {
        "D"
    } else {
        "F"
    }
}

records : Model -> Str
records = |m| {
    pts = score_of(m)
    conserved = Currency.conserved(m.bank)
    inn_tok = match Inn.snapshot(m.inn_state) {
        Ok(t) => t
        Err(_) => ""
    }
    summary = "Dragon Inn Door ${m.phase}, day ${m.inn_state.day.to_str()}, lvl ${m.level.to_str()}, slain ${m.dragon_slain.to_str()}, score ${pts.to_str()}, grade ${grade_of(m)}"
    buttons_json = Str.join_with(List.map(buttons_list(m), |c| JsonText.quote(c)), ",")
    app_result = Str.join_with([
        "{\"app_id\":\"dragon-inn-door\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts.to_str()}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${JsonText.quote(t.s)},\"predicate\":${JsonText.quote(t.p)},\"object\":${JsonText.quote(t.o)}}"),
        ",",
    )
    Str.join_with([
        "{\"app_id\":\"dragon-inn-door\"",
        "\"seed\":${m.seed.to_str()}",
        "\"day\":${m.inn_state.day.to_str()}",
        "\"level\":${m.level.to_str()}",
        "\"xp\":${m.xp.to_str()}",
        "\"hp\":${m.hero_hp.hp.to_str()}",
        "\"max_hp\":${m.hero_hp.max_hp.to_str()}",
        "\"gold\":${hero_gold(m).to_str()}",
        "\"bank\":${vault_gold(m).to_str()}",
        "\"conserved\":${if conserved { "true" } else { "false" }}",
        "\"fights_left\":${m.fights_left.to_str()}",
        "\"kills\":${m.kills.to_str()}",
        "\"dragon_slain\":${m.dragon_slain.to_str()}",
        "\"prestige\":${m.prestige.to_str()}",
        "\"wins\":${m.wins.to_str()}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"undos_used\":${m.undos_used.to_str()}",
        "\"assist_debt\":${m.assist_debt.to_str()}",
        "\"renown\":${m.inn_state.renown.to_str()}",
        "\"score\":${pts.to_str()}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"phase\":${JsonText.quote(m.phase)}",
        "\"buttons\":[${buttons_json}]",
        "\"inn_snapshot\":${JsonText.quote(inn_tok)}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (DI1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| CommandLog.write("DI1", m.seed, m.command_log)

# Legacy DI1 tapes recorded raw aliases (f, a, run, next day, go tavern,
# bank dep, buy sword, ...). Rewrite each taped command to canonical form
# before the strict replay check so those snapshots still restore; the
# seed and count fields are passed through untouched, so malformed or
# tampered tapes (bad seed, count mismatch) still fall back to init(0).
canonical_tape : Str -> Str
canonical_tape = |raw| {
    parts = Str.split_on(raw, ":")
    if List.len(parts) == 4 and (List.first(parts) ?? "") == "DI1" {
        seed = List.get(parts, 1) ?? ""
        count = List.get(parts, 2) ?? ""
        tape = List.get(parts, 3) ?? ""
        cmds = if tape == "" { [] } else { Str.split_on(tape, ";") }
        if count == List.len(cmds).to_str() {
            "DI1:${seed}:${count}:${Str.join_with(List.map(cmds, canonical_cmd), ";")}"
        } else {
            raw
        }
    } else {
        raw
    }
}

restore : Str -> Model
restore = |raw| CommandLog.restore(canonical_tape(raw), "DI1", max_command_log, init, |acc, cmd| update(acc, 1, cmd), snapshot)

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.rng == b.rng and
        a.fights_left == b.fights_left and
        a.level == b.level and
        a.xp == b.xp and
        a.kills == b.kills and
        a.dragon_slain == b.dragon_slain and
        a.wins == b.wins and
        a.prestige == b.prestige and
        a.hints_used == b.hints_used and
        a.undos_used == b.undos_used and
        a.assist_debt == b.assist_debt and
        a.phase == b.phase and
        a.notice == b.notice and
        hero_gold(a) == hero_gold(b) and
        vault_gold(a) == vault_gold(b)
}

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests (54 tests)
# ---------------------------------------------------------------------------

# 1. Init state invariants: health, inventory, currency conservation, day 1, full quota.
expect {
    s = init(0)
    s.inn_state.day == 1 and s.fights_left == 10 and s.level == 1 and hero_gold(s) == 120 and
        vault_gold(s) == 0 and Health.invariants_hold(s.hero_hp) and Inventory.invariants_hold(Box.unbox(s.inv)) and
        Currency.conserved(s.bank)
}

# 2. Seed normalization wraps mod 1_000_000 and stays deterministic.
expect init(1000005).seed == 5 and same_model(init(42), init(42)) and init(1).rng != init(2).rng

# 3. Town navigation covers all seven locations cleanly.
expect {
    s0 = init(0)
    update(s0, 1, "go forest").location == Forest and
        update(s0, 1, "go armory").location == Armory and
        update(s0, 1, "go bank").location == Bank and
        update(s0, 1, "go healer").location == Healer and
        update(s0, 1, "go master").location == Master and
        update(s0, 1, "go dragon").location == DragonLair and
        update(s0, 1, "go inn").location == Inn
}

# 4. Invalid go destination leaves location unchanged with usage notice.
expect {
    s = update(init(0), 1, "go volcano")
    s.location == Inn and Str.contains(s.notice, "Usage:")
}

# 5. Daily forest fight quota decrements on fight start and refuses at 0.
expect {
    s = play(init(0), ["forest", "flee", "forest", "flee", "forest", "flee", "forest", "flee", "forest", "flee", "forest", "flee", "forest", "flee", "forest", "flee", "forest", "flee", "forest", "flee"])
    blocked = update(s, 1, "forest")
    s.fights_left == 0 and blocked.fights_left == 0 and Str.contains(blocked.notice, "No forest fights left")
}

# 6. Forest encounter resolution awards XP, gold, kill count, and conserves currency.
expect {
    s = play(init(0), ["forest", "a", "a", "a", "a", "a"])
    s.kills == 1 and s.xp == 22 and hero_gold(s) == 145 and exploring(s.mode) and Currency.conserved(s.bank)
}

# 7. Forest combat damage reduces hero HP while foe lives.
expect {
    s0 = update(init(0), 1, "forest")
    s1 = update(s0, 1, "attack")
    s1.hero_hp.hp < s0.hero_hp.hp and !exploring(s1.mode)
}

# 8. Fleeing a forest encounter exits back to Explore at the Inn.
expect {
    s = play(init(0), ["f", "flee"])
    exploring(s.mode) and s.location == Inn and s.fights_left == 9
}

# 9. Cannot travel with `go` while engaged in combat.
expect {
    s = play(init(0), ["forest", "go bank"])
    s.location == Forest and Str.contains(s.notice, "Finish or 'flee'")
}

# 10. Armory purchase deducts gold, updates vendor stock, adds to bag, and conserves currency.
expect {
    s = update(init(0), 1, "buy dagger")
    hero_gold(s) == 80 and Inventory.count_by_id(Box.unbox(s.inv), "dagger") == 1 and Currency.conserved(s.bank) and
        Inventory.invariants_hold(Box.unbox(s.inv))
}

# 11. Equipping bought weapon increases hero attack and swaps old weapon to bag.
expect {
    s0 = update(init(0), 1, "buy short_sword")
    s1 = update(s0, 1, "equip short_sword")
    hero_attack(s1) > hero_attack(s0) and weapon_name(s1) == "Short Sword" and Inventory.count_by_id(Box.unbox(s1.inv), "stick") == 1
}

# 12. Buying an unaffordable item fails cleanly without altering gold or conservation.
expect {
    s = update(init(0), 1, "buy dragon_bane")
    hero_gold(s) == 120 and Inventory.count_by_id(Box.unbox(s.inv), "dragon_bane") == 0 and Currency.conserved(s.bank)
}

# 13. Buying duplicate unique item is rejected cleanly.
expect {
    rich = { ..init(0), bank: treasury_transfer_to_hero(init(0).bank, 1000, "test") }
    s1 = update(rich, 1, "buy dragon_bane")
    s2 = update(s1, 1, "buy dragon_bane")
    Inventory.count_by_id_total(Box.unbox(s2.inv), "dragon_bane") == 1 and Str.contains(s2.notice, "sold out")
}

# 14. Bank deposit and withdraw conserve total supply across hero and vault.
expect {
    s1 = update(init(0), 1, "bank deposit 70")
    s2 = update(s1, 1, "bank withdraw 25")
    hero_gold(s1) == 50 and vault_gold(s1) == 70 and hero_gold(s2) == 75 and vault_gold(s2) == 45 and
        Currency.conserved(s2.bank)
}

# 15. Bank rejects over-deposit and over-withdraw without mutating balances.
expect {
    s1 = update(init(0), 1, "bank deposit 500")
    s2 = update(init(0), 1, "bank withdraw 10")
    hero_gold(s1) == 120 and vault_gold(s1) == 0 and hero_gold(s2) == 120 and vault_gold(s2) == 0
}

# 16. Inn rest restores full HP for 10g and conserves currency.
expect {
    hurt = { ..init(0), hero_hp: Health.apply_damage(init(0).hero_hp, 20).state }
    rested = update(hurt, 1, "rest")
    rested.hero_hp.hp == rested.hero_hp.max_hp and hero_gold(rested) == 110 and Currency.conserved(rested.bank)
}

# 17. Apothecary heal restores HP for 15g and conserves currency.
expect {
    hurt = { ..init(0), hero_hp: Health.apply_damage(init(0).hero_hp, 20).state }
    healed = play(hurt, ["go healer", "heal"])
    healed.hero_hp.hp == healed.hero_hp.max_hp and hero_gold(healed) == 105 and Currency.conserved(healed.bank)
}

# 18. Drinking Red Tonic restores HP and decrements bag count.
expect {
    hurt = { ..init(0), hero_hp: Health.apply_damage(init(0).hero_hp, 20).state }
    healed = update(hurt, 1, "heal")
    healed.hero_hp.hp == healed.hero_hp.max_hp and tonic_count(healed) == 0
}

# 19. Talking to Barnaby accepts q_forest and q_dragon; quest journal stays valid.
expect {
    s = update(init(0), 1, "talk")
    Quest.get_status(s.journal, "q_forest") == Ok(Active) and
        Quest.get_status(s.journal, "q_dragon") == Ok(Active) and
        Quest.get_status(s.journal, "q_troll") == Ok(Locked)
}

# 20. Completing q_forest after 2 goblin kills unlocks q_troll and awards reward gold & XP.
expect {
    s0 = update(init(0), 1, "talk")
    s1 = { ..s0, journal: Quest.record_event(s0.journal, Defeated("goblin", 2)) }
    s2 = update(s1, 1, "talk")
    Quest.get_status(s2.journal, "q_forest") == Ok(Completed) and
        Quest.get_status(s2.journal, "q_troll") == Ok(Available) and
        s2.xp == 30 and hero_gold(s2) == 160 and Currency.conserved(s2.bank)
}

# 21. id-dragon-inn chores progress renown and unlock the cellar at renown 4.
expect {
    d1 = play(init(0), ["forage", "repair", "story", "nextday"])
    d2 = play(d1, ["forage", "repair", "order preserves"])
    d1.inn_state.day == 2 and d1.inn_state.renown == 3 and Inn.cellar_open(d2.inn_state) and
        d2.inn_state.renown == 5 and d2.inn_state.coins == 16
}

# 22. Training Master refuses challenge when XP is below threshold.
expect {
    s = update(init(0), 1, "challenge")
    exploring(s.mode) and Str.contains(s.notice, "Need 40 XP")
}

# 23. Training Master duel starts, resolves, and winning levels up hero with +50g & prestige.
expect {
    ready = {
        ..init(0),
        xp: 50,
        bank: treasury_transfer_to_hero(init(0).bank, 300, "test"),
    }
    geared = play(ready, ["buy long_sword", "equip long_sword", "buy chain", "equip chain", "challenge"])
    done = play(geared, ["a", "a", "a", "a", "a", "a", "a", "a"])
    done.level == 2 and done.prestige >= 10 and done.hero_hp.max_hp == base_max_hp(2) and Currency.conserved(done.bank)
}

# 24. Red Dragon boss fight starts with 3 phases and telegraph/phase mechanics.
expect {
    s = update(init(0), 1, "dragon")
    match s.mode {
        DragonFight(stored) => Box.unbox(stored).status == Active and List.len(Box.unbox(stored).phases) == 3 and Box.unbox(stored).boss.health.hp == 140
        _ => Bool.False
    }
}

# 25. Slaying the Red Dragon grants dragon_slain, won phase, prestige, 500g hoard, and loot.
expect {
    champ = {
        ..init(0),
        level: 6,
        hero_hp: make_health(base_max_hp(6), 3),
        bank: treasury_transfer_to_hero(init(0).bank, 700, "test"),
    }
    geared = play(champ, ["buy dragon_bane", "equip dragon_bane", "buy plate", "equip plate", "dragon"])
    won = play(geared, ["a", "a", "a", "a", "a", "a", "a", "a"])
    won.dragon_slain == 1 and won.phase == "won" and won.prestige == 100 and
        Inventory.count_by_id(Box.unbox(won.inv), "dragon_scale") >= 1 and Currency.conserved(won.bank)
}

# 26. Nextday rolls over day via Inn.tomorrow, resets fights_left, and refreshes inn turns.
expect {
    s = play(init(0), ["forest", "flee", "nextday"])
    s.inn_state.day == 2 and s.fights_left == 10 and s.inn_state.turns == 3
}

# 27. Graph view and records emit id.dragon-inn-door/v1 triples.
expect {
    s = play(init(0), ["talk", "graph"])
    gview = view(s)
    rec = records(s)
    Str.contains(gview, "id.dragon-inn-door/v1:hero") and
        Str.contains(gview, "id.dragon-inn-door/v1:quest:q_forest") and
        Str.contains(rec, "id.dragon-inn-door/v1:hero")
}

# 28. records JSON contains all required keys and app_result completion schema.
expect {
    rec = records(update(init(0), 1, "talk"))
    Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"conserved\":true") and
        Str.contains(rec, "\"day\":1") and
        Str.contains(rec, "\"level\":1") and
        Str.contains(rec, "\"dragon_slain\":0") and
        Str.contains(rec, "\"graph_records\":[")
}

# 29. Canonical DI1: snapshot/restore round-trips initial and mid-game states exactly.
expect {
    s0 = init(0)
    s1 = play(init(42), ["talk", "buy dagger", "equip dagger", "bank deposit 30", "forage", "nextday"])
    Str.starts_with(snapshot(s0), "DI1:") and
        Str.starts_with(snapshot(s1), "DI1:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 30. Malformed DI1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("DI2:0:0:"), init(0)) and
        same_model(restore("DI1:01:0:"), init(0)) and
        same_model(restore("DI1:0:2:talk"), init(0)) and
        same_model(restore("DI1:0:0:extra"), init(0)) and
        same_model(restore("DI1:1000000:0:"), init(0))
}

# 31. stdio_program toggles JSON records output on "records" and restores view on next command.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS")
}

# 32. Escape-free ASCII view, layout matches view, and wants declares v1 schema.
expect {
    s = init(0)
    v = view(s)
    !List.any(Str.to_utf8(v), |b| b == 27) and
        layout(s, 80, 24) == v and
        Str.starts_with(wants(s), "{") and
        Str.contains(v, "DRAGON INN DOOR")
}

# 33. Exact seed-0 walkthrough matches README (talk -> forest -> 3 attacks -> bank deposit 40).
expect {
    s0 = init(0)
    s1 = play(s0, ["talk", "forest"])
    s2 = play(s1, ["a", "a"])
    s3 = update(s2, 1, "a")
    s4 = update(s3, 1, "bank deposit 40")
    rec = records(s4)
    s1.fights_left == 9 and
        s2.hero_hp.hp == 32 and
        s3.kills == 1 and
        s3.xp == 22 and
        hero_gold(s3) == 145 and
        hero_gold(s4) == 105 and
        vault_gold(s4) == 40 and
        Currency.conserved(s4.bank) and
        Str.contains(rec, "\"gold\":105,\"bank\":40,\"conserved\":true,\"fights_left\":9,\"kills\":1,\"dragon_slain\":0")
}

# 34. Quarter-test regressions: level-1 pool has no troll/wyvern, nextday
# spam hits the day-30 dragon deadline, dragon cannot be re-farmed.
expect {
    pool1 = encounter_pool(1)
    List.all(pool1, |e| e.id != "troll" and e.id != "wyvern") and List.len(pool1) == 3
}
expect {
    s = play(init(0), List.repeat("nextday", 31))
    s.phase == "lost"
}
expect {
    s0 = { ..init(0), dragon_slain: 1, phase: "won" }
    s1 = update(s0, 1, "dragon")
    Str.contains(s1.notice, "Victory!") and Str.contains(s1.notice, "next") and s1.dragon_slain == 1
}

# 35. Live score/renown/goal, next objective, and declared button row in view.
expect {
    v = view(init(0))
    combat_v = view(update(init(0), 1, "forest"))
    Str.contains(v, "Score 100") and
        Str.contains(v, "Renown 0/4") and
        Str.contains(v, "GOAL: slay Vermithrax by day 30") and
        Str.contains(v, "Hint: type 'hint' for the next objective (20 left, -25 score each)") and
        Str.contains(v, "Grade F") and
        Str.contains(v, "Buttons: [forest] [talk] [rest] [forage] [hint] [nextday]") and
        Str.contains(combat_v, "Buttons: [attack] [heal] [flee] [hint] [help] [undo]")
}

# 36. Aliases canonicalise before recording; legacy alias tapes still restore.
expect {
    s = play(init(0), ["f", "a", "run"])
    t = play(init(0), ["go shop", "go tavern", "bank dep 040", "buy sword"])
    s.command_log == ["forest", "attack", "flee"] and
        snapshot(s) == "DI1:0:3:forest;attack;flee" and
        same_model(restore("DI1:0:3:f;a;run"), s) and
        t.command_log == ["go armory", "go inn", "bank deposit 40", "buy short_sword"] and
        same_model(restore("DI1:0:4:go shop;go tavern;bank dep 40;buy sword"), t)
}

# 37. Hint names the next objective as state progresses; 'goal' aliases to it.
expect {
    start = update(init(0), 1, "goal")
    talked = play(init(0), ["talk", "hint"])
    hurt = { ..init(0), hero_hp: Health.apply_damage(init(0).hero_hp, 35).state }
    s1 = update(init(0), 1, "talk")
    s2 = { ..s1, journal: Quest.record_event(s1.journal, Defeated("goblin", 2)) }
    s3 = update(s2, 1, "talk")
    ready = update({ ..s3, xp: 50 }, 1, "hint")
    Str.contains(start.notice, "talk") and
        start.command_log == ["hint"] and
        Str.contains(talked.notice, "goblins") and
        Str.contains(update(hurt, 1, "hint").notice, "recover") and
        Str.contains(ready.notice, "challenge")
}

# 38. 'next' after a win starts a harder hero; after a loss it restores cleanly.
expect {
    won = { ..init(0), phase: "won", dragon_slain: 1, prestige: 100 }
    n1 = update(won, 1, "next")
    lair = update(n1, 1, "dragon")
    harder = match lair.mode {
        DragonFight(stored) => Box.unbox(stored).boss.health.hp == 180 and Box.unbox(stored).boss.attack == 23
        _ => Bool.False
    }
    lost = play(init(0), List.repeat("nextday", 31))
    n2 = update(lost, 1, "next")
    n1.phase == "in_progress" and n1.wins == 1 and n1.prestige == 100 and
        n1.dragon_slain == 0 and n1.inn_state.day == 1 and harder and
        lost.phase == "lost" and n2.phase == "in_progress" and n2.wins == 0 and
        n2.inn_state.day == 1 and same_model(restore(snapshot(n2)), n2)
}

# 39. Illegal commands give feedback instead of acting silently.
expect {
    unknown = update(init(0), 1, "xyzzy")
    chores = play(init(0), ["forest", "forage"])
    chatting = play(init(0), ["forest", "talk"])
    bare_equip = update(init(0), 1, "equip")
    Str.contains(unknown.notice, "Unknown command") and
        Str.contains(unknown.notice, "hint") and
        Str.contains(chores.notice, "fight ends") and chores.inn_state.turns == 3 and
        Str.contains(chatting.notice, "mid-fight") and
        Str.contains(bare_equip.notice, "Usage: equip")
}

# 40. Danger warnings fire for low HP and the closing dragon deadline.
expect {
    hurt = { ..init(0), hero_hp: Health.apply_damage(init(0).hero_hp, 35).state }
    late = { ..init(0), inn_state: { ..init(0).inn_state, day: 28 } }
    Str.contains(view(hurt), "DANGER: low HP") and
        Str.contains(view(late), "Vermithrax burns Redbrook after day 30 (2 day(s) left)")
}

# 41. Score is live: it moves with play and is printed in the view.
expect {
    s = play(init(0), ["forest", "a", "a", "a"])
    score_of(s) == 132 and score_of(s) > score_of(init(0)) and
        Str.contains(view(s), "Score 132")
}

# 42. Undo replays the truncated tape: combat, purchases, empty tape, and
# snapshot/restore of the undone state; redoing the command is deterministic.
expect {
    fought = play(init(0), ["talk", "forest", "attack"])
    undone = update(fought, 1, "undo")
    redone = update(undone, 1, "attack")
    bought = update(init(0), 1, "buy dagger")
    unbought = update(bought, 1, "undo")
    empty_undo = update(init(0), 1, "undo")
    fought.hero_hp.hp == 36 and undone.hero_hp.hp == 40 and
        undone.command_log == ["talk", "forest", "assist"] and
        snapshot(undone) == "DI1:0:3:talk;forest;assist" and
        undone.assist_debt == 25 and undone.undos_used == 1 and
        restore(snapshot(undone)).command_log == undone.command_log and
        restore(snapshot(undone)).hero_hp.hp == undone.hero_hp.hp and
        Str.contains(undone.notice, "Undid 'attack'") and
        redone.hero_hp.hp == fought.hero_hp.hp and redone.command_log == ["talk", "forest", "assist", "attack"] and redone.assist_debt == 25 and
        hero_gold(unbought) == 120 and Inventory.count_by_id(Box.unbox(unbought.inv), "dagger") == 0 and
        Str.contains(empty_undo.notice, "Nothing to undo") and empty_undo.command_log == []
}

# 43. Lose to the deadline, read the hint, undo the fatal nextday, then
# lose again and rematch into a fresh hero via the 'rematch' alias.
expect {
    lost = play(init(0), List.repeat("nextday", 30))
    lost_hint = update(lost, 1, "hint")
    saved = update(lost, 1, "undo")
    relost = update(saved, 1, "nextday")
    rematched = update(relost, 1, "rematch")
    lost.phase == "lost" and lost.inn_state.day == 31 and
        Str.contains(lost_hint.notice, "next") and
        saved.phase == "in_progress" and saved.inn_state.day == 30 and
        relost.phase == "lost" and
        rematched.phase == "in_progress" and rematched.inn_state.day == 1 and
        rematched.wins == 0 and same_model(restore(snapshot(rematched)), rematched)
}

# 44. Win to completion: geared champion slays Vermithrax, hint and grade
# report the victory, post-win farming is refused, 'next' starts the
# harder rematch and its hint names the first objective again.
expect {
    champ = {
        ..init(0),
        level: 6,
        hero_hp: make_health(base_max_hp(6), 3),
        bank: treasury_transfer_to_hero(init(0).bank, 700, "test"),
    }
    geared = play(champ, ["buy dragon_bane", "equip dragon_bane", "buy plate", "equip plate", "dragon"])
    won = play(geared, ["a", "a", "a", "a", "a", "a", "a", "a"])
    won_hint = update(won, 1, "hint")
    farm = update(won, 1, "forest")
    rematch = update(won, 1, "next")
    rematch_hint = update(rematch, 1, "hint")
    won.phase == "won" and grade_of(won) == "S" and
        Str.contains(view(won), "Grade S") and
        Str.contains(records(won), "\"grade\":\"S\"") and
        Str.contains(won_hint.notice, "Objective complete") and
        Str.contains(farm.notice, "Victory!") and farm.fights_left == won.fights_left and
        rematch.phase == "in_progress" and rematch.wins == 1 and rematch.prestige == 100 and
        Str.contains(rematch_hint.notice, "talk")
}

# 45. Hint tracks a real run: quest, combat survival, and recovery.
expect {
    start_hint = update(init(0), 1, "hint")
    in_fight = play(init(0), ["talk", "forest"])
    fight_hint = update(in_fight, 1, "hint")
    hurt_fight = { ..in_fight, hero_hp: Health.apply_damage(in_fight.hero_hp, 35).state }
    hurt_hint = update(hurt_fight, 1, "hint")
    Str.contains(start_hint.notice, "talk") and
        Str.contains(fight_hint.notice, "attack") and
        Str.contains(hurt_hint.notice, "heal") and
        Str.contains(view(hurt_fight), "DANGER:")
}

# 46. Buttons are complete sendable commands per location, exported in
# records, and every button at the armory/bank actually does its job.
expect {
    armory = update(init(0), 1, "go armory")
    banked = play(init(0), ["go bank", "bank deposit 10"])
    withdrew = update(banked, 1, "bank withdraw 10")
    buttons_list(init(0)) == ["forest", "talk", "rest", "forage", "hint", "nextday"] and
        List.contains(buttons_list(armory), "buy tonic") and
        List.contains(buttons_list(armory), "undo") and
        List.contains(buttons_list(banked), "bank deposit 10") and
        List.contains(buttons_list(banked), "bank withdraw 10") and
        Str.contains(records(banked), "\"buttons\":[") and
        vault_gold(banked) == 10 and vault_gold(withdrew) == 0 and
        tonic_count(update(armory, 1, "buy tonic")) == 2
}

# 47. Invalid input echoes what was wrong and changes nothing: unknown
# place, unknown bank action, missing/invalid amount, unknown command.
expect {
    bad_place = update(init(0), 1, "go volcano")
    bad_action = update(init(0), 1, "bank steal 10")
    no_amount = update(init(0), 1, "bank deposit")
    bad_amount = update(init(0), 1, "bank deposit lots")
    unknown = update(init(0), 1, "xyzzy")
    Str.contains(bad_place.notice, "No place 'volcano'") and bad_place.location == Inn and
        Str.contains(bad_action.notice, "Unknown bank action 'steal'") and hero_gold(bad_action) == 120 and
        Str.contains(no_amount.notice, "How much?") and vault_gold(no_amount) == 0 and
        Str.contains(bad_amount.notice, "Invalid amount 'lots'") and vault_gold(bad_amount) == 0 and
        Str.contains(unknown.notice, "Nothing happened") and unknown.command_log == ["xyzzy"]
}

# 48. Extra words are rejected with a notice and never acted on (reset
# junk does not wipe, forest/go/bank/hint/undo junk do nothing, ';'
# cannot smuggle a second command); valid input is case-insensitive.
expect {
    talked = play(init(0), ["talk", "RESET JUNK"])
    f = update(init(0), 1, "forest junk")
    g = update(init(0), 1, "go armory junk")
    b = update(init(0), 1, "bank deposit 10 junk")
    h = update(init(0), 1, "hint junk")
    u = play(init(0), ["forest", "undo junk"])
    semi = update(init(0), 1, "forest;attack")
    caps = play(init(0), ["GO ARMORY", "FoReSt"])
    Quest.get_status(talked.journal, "q_forest") == Ok(Active) and
        talked.command_log == ["talk", "reset junk"] and
        Str.contains(talked.notice, "Too many words") and
        exploring(f.mode) and f.fights_left == 10 and
        g.location == Inn and vault_gold(b) == 0 and hero_gold(b) == 120 and
        h.hints_used == 0 and h.assist_debt == 0 and
        !exploring(u.mode) and u.undos_used == 0 and
        exploring(semi.mode) and Str.contains(semi.notice, "Too many words") and
        caps.location == Forest and !exploring(caps.mode) and caps.fights_left == 9
}

# 49. Hint/undo caps and cost: debt is charged, undoing a hint swaps it
# for an equal-cost assist marker (no refund), reset preserves the debt,
# and both caps refuse with a notice and drop their button.
expect {
    hinted = update(init(0), 1, "hint")
    unhinted = update(hinted, 1, "undo")
    reset = play(init(0), ["hint", "reset"])
    unreset = update(reset, 1, "undo")
    capped_hints = play(init(0), List.repeat("hint", 21))
    capped_undos = play(init(0), List.concat(List.repeat("assist", 20), ["forest"]))
    refused_undo = update(capped_undos, 1, "undo")
    won_assist = update({ ..init(0), phase: "won" }, 1, "assist")
    hinted.hints_used == 1 and hinted.assist_debt == 25 and score_of(hinted) == 75 and
        unhinted.command_log == ["assist"] and unhinted.assist_debt == 25 and
        unhinted.hints_used == 0 and unhinted.undos_used == 1 and
        reset.assist_debt == 25 and reset.hints_used == 1 and reset.inn_state.day == 1 and
        reset.command_log == ["hint", "reset"] and
        unreset.hints_used == 1 and unreset.assist_debt == 50 and
        capped_hints.hints_used == 20 and capped_hints.assist_debt == 500 and
        score_of(capped_hints) == 0 and Str.contains(capped_hints.notice, "No hints left") and
        !List.contains(buttons_list(capped_hints), "hint") and
        !exploring(refused_undo.mode) and Str.contains(refused_undo.notice, "No undos left") and
        !List.contains(buttons_list(capped_undos), "undo") and
        won_assist.assist_debt == 25 and won_assist.undos_used == 1
}

# 50. Legacy alias tapes still restore (and re-charge hints), forged
# assist markers only ever add debt, reset/next saga tapes restore
# byte-for-byte, prestige score contribution is capped, and reset
# preserves wins/prestige/debt setup.
expect {
    legacy_hint = restore("DI1:0:1:goal")
    forged = restore("DI1:0:3:assist;assist;assist")
    saga = play(init(7), ["talk", "hint", "reset", "forest"])
    lost_next = play(init(0), List.concat(List.repeat("nextday", 30), ["hint", "next"]))
    rich_prestige = { ..init(0), prestige: 1000 }
    veteran = { ..init(0), wins: 2, prestige: 150, hints_used: 1, assist_debt: 25 }
    veteran_reset = update(veteran, 1, "reset")
    legacy_hint.hints_used == 1 and legacy_hint.assist_debt == 25 and
        snapshot(legacy_hint) == "DI1:0:1:hint" and
        forged.assist_debt == 75 and forged.undos_used == 3 and score_of(forged) == 25 and
        same_model(restore(snapshot(saga)), saga) and
        lost_next.phase == "in_progress" and lost_next.assist_debt == 25 and
        lost_next.hints_used == 1 and same_model(restore(snapshot(lost_next)), lost_next) and
        score_of(rich_prestige) == 200 and grade_of(rich_prestige) == "D" and
        veteran_reset.wins == 2 and veteran_reset.prestige == 150 and
        veteran_reset.assist_debt == 25 and veteran_reset.command_log == ["reset"] and
        score_of(veteran_reset) == 2175
}

# 51. Every declared button label works verbatim from its state (no
# unknown/too-many-words rejection), and rows are state-aware: bank
# withdraw only with vault gold, terminal row, spent hints drop out.
expect {
    start = init(0)
    fight = update(start, 1, "forest")
    bank_empty = update(start, 1, "go bank")
    won = { ..init(0), phase: "won", dragon_slain: 1 }
    sendable = |from, labels| List.all(labels, |c| {
        n = update(from, 1, c).notice
        !Str.contains(n, "Unknown command") and !Str.contains(n, "Too many words") and !Str.contains(n, "No place")
    })
    sendable(start, buttons_list(start)) and
        sendable(fight, buttons_list(fight)) and
        buttons_list(bank_empty) == ["bank deposit 10", "inv", "forest", "hint", "undo"] and
        buttons_list(won) == ["next", "reset", "hint", "help"] and
        sendable(won, buttons_list(won))
}

# 52. No free full heal: the broke hearth nap mends only to half HP and
# then refuses; a tonic at full HP in the dragon fight is not consumed;
# last-life danger is flagged.
expect {
    banked = update(init(0), 1, "bank deposit 115")
    hurt = { ..banked, hero_hp: Health.apply_damage(banked.hero_hp, 30).state }
    napped = update(hurt, 1, "rest")
    renapped = update(napped, 1, "rest")
    lair = update(init(0), 1, "dragon")
    healed_full = update(lair, 1, "heal")
    last_life = { ..init(0), hero_hp: { ..init(0).hero_hp, lives: 1 } }
    hero_gold(banked) == 5 and hurt.hero_hp.hp == 10 and
        napped.hero_hp.hp == 20 and hero_gold(napped) == 5 and
        renapped.hero_hp.hp == 20 and Str.contains(renapped.notice, "only mends you to half") and
        tonic_count(healed_full) == 1 and Str.contains(healed_full.notice, "tonic saved") and
        Str.contains(view(last_life), "DANGER:") and Str.contains(view(last_life), "last life")
}

# Toggling inspection during combat preserves the active encounter and
# equipped item, including after the command tape has been restored.
expect {
    base = play(init(0), ["buy dagger", "equip dagger", "forest"])
    List.all(["?", "map", "graph", "inventory", "journal", "records"], |alias| {
        showing = update(base, 1, alias)
        closed = update(showing, 1, alias)
        showing.inspect != "" and closed.inspect == "" and
            !exploring(closed.mode) and weapon_name(closed) == weapon_name(base) and
            same_model(closed, restore(snapshot(closed)))
    })
}
