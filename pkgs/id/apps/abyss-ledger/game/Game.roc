import lib.RocNum
import lib.Line
import lib.RocApart
import roguelike.RunHistory
import roguelike.Progression
import rpg.Health
import rpg.Inventory
import rpg.Npc
import rpg.Quest
import rpg.Combat
import replay.Overlay
import primitives.Cohort

# =============================================================================
# Core Types & Constants
# =============================================================================

map_w : U64
map_w = 19

map_h : U64
map_h = 11

map_size : U64
map_size = 209

max_floor : U64
max_floor = 10

max_overlay_frames : U64
max_overlay_frames = 48

start_x : U64
start_x = 1

start_y : U64
start_y = 1

stairs_x : U64
stairs_x = 17

stairs_y : U64
stairs_y = 9

merchant_x : U64
merchant_x = 4

merchant_y : U64
merchant_y = 2

boss_x : U64
boss_x = 14

boss_y : U64
boss_y = 5

ClassId : [Warden, Arcanist, Scout, Artificer]

Enemy : {
    id : U64,
    name : Str,
    x : U64,
    y : U64,
    health : Health.State,
    attack : U64,
    defense : U64,
    speed : U64,
    elite : Bool,
    xp_value : U64,
    gold_value : U64,
}

Chest : {
    x : U64,
    y : U64,
    gold : U64,
    item_id : Str,
    opened : Bool,
}

Shrine : {
    x : U64,
    y : U64,
    used : Bool,
}

BossSlot : [NoBoss, ActiveBoss(Combat.BossFight), DefeatedBoss]

Panel : [Map, Bag, Shop, Quests, Ghosts, Ledger, Help]

Model : {
    base_seed : U64,
    run_seed : U64,
    run_number : U64,
    class_id : ClassId,
    heat_level : U64,
    floor : U64,
    biome : Str,
    room_summary : Str,
    tiles : List(Str),
    px : U64,
    py : U64,
    health : Health.State,
    inv : Inventory.State,
    base_attack : U64,
    base_defense : U64,
    base_magic : U64,
    base_speed : U64,
    gold : U64,
    xp : U64,
    kills : U64,
    kills_at_floor_start : U64,
    bounty : U64,
    turns : U64,
    total_ticks : U64,
    phase : Str,
    death_cause : Str,
    notice : Str,
    panel : Panel,
    enemies : List(Enemy),
    chests : List(Chest),
    shrines : List(Shrine),
    boss : BossSlot,
    npc : Npc.State,
    quests : Quest.Journal,
    ledger : RunHistory.Ledger,
    profile : Progression.Profile,
    overlay : Overlay.Timeline,
    run_frames : List(Overlay.Frame),
    seen_ghost_attempts : List(U64),
    hint_debt : U64,
    confirm_reset : Bool,
    cmd_log : List(Str),
    difficulty : Str,
}

StdioState : { state : Model, inspect : Bool }

Game := {}.{
    State : Model
    StdioModel : StdioState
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
        init : U64 -> StdioState,
        update : StdioState, Str -> StdioState,
        view : StdioState -> Str,
    }
    stdio_program = {
        init: |seed| { state: init(seed), inspect: Bool.False },
        update: |m, line|
            if lower_ascii(Str.trim(line)) == "records" {
                { ..m, inspect: Bool.True }
            } else {
                { state: update(m.state, 1, line), inspect: Bool.False }
            },
        view: |m| if m.inspect { records(m.state) } else { view(m.state) },
    }
}

# =============================================================================
# Item Catalog & Meta-Progression Unlocks
# =============================================================================

make_item : Str, Str, U64, U64, Bool, [None, Equip(Inventory.Slot)], I64, I64, I64, I64, I64, U64, List(Str) -> Inventory.ItemDef
make_item = |id, name, weight, max_stack, unique, slot, attack, defense, magic, speed, max_hp, max_durability, tags| {
    id,
    name,
    weight,
    max_stack,
    unique,
    slot,
    stats: { attack, defense, magic, speed, max_hp },
    max_durability,
    tags,
}

item_def : Str -> Inventory.ItemDef
item_def = |id| match id {
    "iron_halberd" => make_item("iron_halberd", "Iron Halberd", 6, 1, Bool.False, Equip(Weapon), 5, 1, 0, -1, 0, 40, ["weapon", "iron"])
    "runed_staff" => make_item("runed_staff", "Runed Staff", 4, 1, Bool.False, Equip(Weapon), 3, 0, 6, 0, 0, 35, ["weapon", "arcane"])
    "twin_daggers" => make_item("twin_daggers", "Twin Daggers", 3, 1, Bool.False, Equip(Weapon), 4, 0, 0, 4, 0, 35, ["weapon", "blade"])
    "brass_wrench" => make_item("brass_wrench", "Brass Wrench", 5, 1, Bool.False, Equip(Weapon), 4, 2, 2, 0, 0, 50, ["weapon", "tool"])
    "abyssal_blade" => make_item("abyssal_blade", "Abyssal Blade", 6, 1, Bool.True, Equip(Weapon), 10, 1, 2, 1, 0, 60, ["weapon", "relic"])
    "astral_scepter" => make_item("astral_scepter", "Astral Scepter", 4, 1, Bool.True, Equip(Weapon), 6, 0, 11, 1, 0, 50, ["weapon", "relic"])
    "shadow_fang" => make_item("shadow_fang", "Shadow Fang", 3, 1, Bool.True, Equip(Weapon), 8, 0, 0, 6, 0, 45, ["weapon", "relic"])
    "chain_hauberk" => make_item("chain_hauberk", "Chain Hauberk", 8, 1, Bool.False, Equip(Armor), 0, 4, 0, -1, 8, 50, ["armor"])
    "warded_cloak" => make_item("warded_cloak", "Warded Cloak", 4, 1, Bool.False, Equip(Armor), 0, 2, 3, 2, 4, 40, ["armor", "arcane"])
    "obsidian_plate" => make_item("obsidian_plate", "Obsidian Plate", 10, 1, Bool.True, Equip(Armor), 1, 8, 0, -1, 18, 75, ["armor", "relic"])
    "scholar_hood" => make_item("scholar_hood", "Scholar Hood", 2, 1, Bool.False, Equip(Helm), 0, 1, 4, 1, 2, 30, ["helm", "arcane"])
    "iron_helm" => make_item("iron_helm", "Iron Helm", 4, 1, Bool.False, Equip(Helm), 0, 3, 0, 0, 6, 40, ["helm"])
    "seer_crown" => make_item("seer_crown", "Seer Crown", 3, 1, Bool.True, Equip(Helm), 1, 3, 6, 2, 8, 45, ["helm", "relic"])
    "scout_ring" => make_item("scout_ring", "Scout Ring", 1, 1, Bool.False, Equip(Ring), 1, 0, 0, 3, 2, 0, ["ring"])
    "ember_signet" => make_item("ember_signet", "Ember Signet", 1, 1, Bool.False, Equip(Ring), 3, 1, 2, 0, 0, 0, ["ring"])
    "ledger_charm" => make_item("ledger_charm", "Ledger Charm", 1, 1, Bool.False, Equip(Trinket), 1, 1, 1, 1, 6, 0, ["trinket"])
    "soul_lantern" => make_item("soul_lantern", "Soul Lantern", 2, 1, Bool.True, Equip(Trinket), 2, 2, 5, 2, 12, 0, ["trinket", "relic"])
    "relic_pick" => make_item("relic_pick", "Relic Pick", 3, 1, Bool.False, Equip(Tool), 2, 1, 0, 0, 0, 40, ["tool"])
    "ether" => make_item("ether", "Aether Vial", 1, 5, Bool.False, None, 0, 0, 0, 0, 0, 0, ["consumable", "mana"])
    "ward_scroll" => make_item("ward_scroll", "Ward Scroll", 1, 5, Bool.False, None, 0, 0, 0, 0, 0, 0, ["consumable", "shield"])
    _ => make_item("tonic", "Crimson Tonic", 1, 5, Bool.False, None, 0, 0, 0, 0, 0, 0, ["consumable", "heal"])
}

unlock_catalog : List(Progression.UnlockDef)
unlock_catalog = [
    { id: "iron_heart", kind: Perk, cost: 40 },
    { id: "swift_boots", kind: Perk, cost: 50 },
    { id: "gilded_ledger", kind: Perk, cost: 60 },
    { id: "arcane_well", kind: Perk, cost: 60 },
    { id: "echo_blade", kind: Relic, cost: 80 },
    { id: "soul_aegis", kind: Relic, cost: 80 },
    { id: "deep_sight", kind: Perk, cost: 100 },
]

find_unlock : Str -> Try(Progression.UnlockDef, [NotFound])
find_unlock = |id| {
    found = List.fold_until(unlock_catalog, None, |_, u| {
        if u.id == id { Break(Some(u)) } else { Continue(None) }
    })
    match found {
        Some(u) => Ok(u)
        None => Err(NotFound)
    }
}

# =============================================================================
# Class Definitions
# =============================================================================

class_label : ClassId -> Str
class_label = |cid| match cid {
    Warden => "warden"
    Arcanist => "arcanist"
    Scout => "scout"
    Artificer => "artificer"
}

parse_class : Str -> Try(ClassId, [UnknownClass])
parse_class = |name| match name {
    "warden" => Ok(Warden)
    "arcanist" => Ok(Arcanist)
    "scout" => Ok(Scout)
    "artificer" => Ok(Artificer)
    _ => Err(UnknownClass)
}

class_skill_name : ClassId -> Str
class_skill_name = |cid| match cid {
    Warden => "Aegis Bash"
    Arcanist => "Void Bolt"
    Scout => "Shadow Step"
    Artificer => "Turret Pulse"
}

build_starting_inv : ClassId, Progression.Profile -> Inventory.State
build_starting_inv = |cid, profile| {
    inv0 = Inventory.new(12, 60)
    add_eq = |inv, id| {
        added = match Inventory.add_item(inv, item_def(id), 1) {
            Ok(s) => s
            Err(_) => inv
        }
        idx = if Inventory.used_slots(added) > 0 { Inventory.used_slots(added) - 1 } else { 0 }
        match Inventory.equip_from_bag(added, idx) {
            Ok(s) => s
            Err(_) => added
        }
    }
    add_bag = |inv, id, qty| match Inventory.add_item(inv, item_def(id), qty) {
        Ok(s) => s
        Err(_) => inv
    }
    base = match cid {
        Warden => add_bag(add_bag(add_eq(add_eq(inv0, "iron_halberd"), "chain_hauberk"), "tonic", 2), "ward_scroll", 1)
        Arcanist => add_bag(add_bag(add_eq(add_eq(inv0, "runed_staff"), "scholar_hood"), "tonic", 1), "ether", 2)
        Scout => add_bag(add_bag(add_eq(add_eq(inv0, "twin_daggers"), "scout_ring"), "tonic", 2), "ward_scroll", 1)
        Artificer => add_bag(add_bag(add_eq(add_eq(inv0, "brass_wrench"), "relic_pick"), "tonic", 3), "ether", 1)
    }
    if Progression.is_unlocked(profile, Perk, "arcane_well") {
        add_bag(base, "ether", 1)
    } else {
        base
    }
}

class_base_stats : ClassId, Progression.Profile -> { max_hp : U64, max_shield : U64, max_mana : U64, max_stamina : U64, atk : U64, def : U64, mag : U64, spd : U64, gold : U64 }
class_base_stats = |cid, profile| {
    hp_perk = if Progression.is_unlocked(profile, Perk, "iron_heart") { 12.U64 } else { 0.U64 }
    spd_perk = if Progression.is_unlocked(profile, Perk, "swift_boots") { 2.U64 } else { 0.U64 }
    stam_perk = if Progression.is_unlocked(profile, Perk, "swift_boots") { 8.U64 } else { 0.U64 }
    gold_perk = if Progression.is_unlocked(profile, Perk, "gilded_ledger") { 40.U64 } else { 0.U64 }
    mana_perk = if Progression.is_unlocked(profile, Perk, "arcane_well") { 12.U64 } else { 0.U64 }
    atk_perk = if Progression.is_unlocked(profile, Relic, "echo_blade") { 3.U64 } else { 0.U64 }
    shd_perk = if Progression.is_unlocked(profile, Relic, "soul_aegis") { 10.U64 } else { 0.U64 }
    def_perk = if Progression.is_unlocked(profile, Perk, "deep_sight") { 2.U64 } else { 0.U64 }
    match cid {
        Warden => { max_hp: 52 + hp_perk, max_shield: 12 + shd_perk, max_mana: 16 + mana_perk, max_stamina: 28 + stam_perk, atk: 9 + atk_perk, def: 4 + def_perk, mag: 3, spd: 8 + spd_perk, gold: 30 + gold_perk }
        Arcanist => { max_hp: 36 + hp_perk, max_shield: 8 + shd_perk, max_mana: 36 + mana_perk, max_stamina: 20 + stam_perk, atk: 6 + atk_perk, def: 2 + def_perk, mag: 9, spd: 10 + spd_perk, gold: 35 + gold_perk }
        Scout => { max_hp: 40 + hp_perk, max_shield: 6 + shd_perk, max_mana: 20 + mana_perk, max_stamina: 34 + stam_perk, atk: 8 + atk_perk, def: 2 + def_perk, mag: 4, spd: 14 + spd_perk, gold: 35 + gold_perk }
        Artificer => { max_hp: 44 + hp_perk, max_shield: 10 + shd_perk, max_mana: 26 + mana_perk, max_stamina: 26 + stam_perk, atk: 7 + atk_perk, def: 3 + def_perk, mag: 7, spd: 10 + spd_perk, gold: 60 + gold_perk }
    }
}

make_health : U64, U64, U64, U64, U64 -> Health.State
make_health = |max_hp, max_shield, max_lives, max_mana, max_stamina| {
    safe_hp = if max_hp == 0 { 1.U64 } else { max_hp }
    safe_lives = if max_lives == 0 { 1.U64 } else { max_lives }
    match Health.new({ max_hp: safe_hp, max_shield, max_lives: safe_lives, max_mana, max_stamina }) {
        Ok(h) => h
        Err(_) => {
            hp: safe_hp,
            max_hp: safe_hp,
            shield: max_shield,
            max_shield,
            lives: safe_lives,
            max_lives: safe_lives,
            mana: max_mana,
            max_mana,
            stamina: max_stamina,
            max_stamina,
            invuln_frames: 0,
            alive: Bool.True,
            effects: [],
        }
    }
}

# =============================================================================
# NPC Merchant & Quest Journal Definitions
# =============================================================================

vespera_def : Npc.NpcDef
vespera_def = {
    id: "vespera",
    name: "Vespera",
    default_location: "ledger_alcove",
    cycle_len: 20,
    schedule: [
        { start_tick: 0, end_tick: 12, location: "ledger_alcove", activity: "bartering" },
        { start_tick: 12, end_tick: 20, location: "ledger_alcove", activity: "ink-binding" },
    ],
    dialogues: [
        {
            id: "intro",
            text: "Every death writes a page. Spend gold wisely, delver.",
            priority: 1,
            condition: Npc.default_condition,
        },
        {
            id: "friendly",
            text: "You return still breathing. The Abyss remembers good patrons.",
            priority: 5,
            condition: { ..Npc.default_condition, min_reputation: 15 },
        },
        {
            id: "warden_slain",
            text: "The Iron Warden broke? Take my finest wares below.",
            priority: 10,
            condition: { ..Npc.default_condition, required_flags: ["warden_slain"] },
        },
    ],
    vendor_stock: [
        { item_id: "tonic", price: 25, stock: 6, min_reputation: -100 },
        { item_id: "ether", price: 25, stock: 5, min_reputation: -100 },
        { item_id: "ward_scroll", price: 35, stock: 4, min_reputation: -100 },
        { item_id: "iron_helm", price: 45, stock: 2, min_reputation: -100 },
        { item_id: "ember_signet", price: 55, stock: 2, min_reputation: -10 },
        { item_id: "warded_cloak", price: 65, stock: 2, min_reputation: 0 },
        { item_id: "ledger_charm", price: 75, stock: 1, min_reputation: 10 },
        { item_id: "seer_crown", price: 110, stock: 1, min_reputation: 15 },
    ],
    quest_hooks: [
        { quest_id: "q_speak_vespera", role: Both, min_reputation: -100, required_flags: [] },
        { quest_id: "q_first_blood", role: Both, min_reputation: -100, required_flags: [] },
        { quest_id: "q_boss_slayer", role: TurnIn, min_reputation: 0, required_flags: [] },
    ],
}

make_vespera : U64, I64 -> Npc.State
make_vespera = |heat_level, rep| {
    mods = get_heat_mods(heat_level)
    base_npc = Npc.new(vespera_def, rep)
    scaled_stock = List.map(base_npc.stock, |item| {
        ..item,
        price: scale_bps(item.price, mods.shop_price_bps),
    })
    { ..base_npc, stock: scaled_stock }
}

quest_defs : List(Quest.QuestDef)
quest_defs = [
    {
        id: "q_first_blood",
        title: "Clear the Threshold",
        storyline: "main",
        prerequisites: [],
        fails_if_completed: [],
        objectives: [{ id: "slay2", kind: Defeat("enemy"), required: 2, progress: 0, optional: Bool.False }],
        reward: { xp: 60, gold: 40, items: [], reputation: [{ npc_id: "vespera", delta: 8 }], unlock_flags: ["threshold_cleared"] },
        next_quests: ["q_relic_hunt", "q_boss_slayer"],
    },
    {
        id: "q_speak_vespera",
        title: "Echoes of the Ledger",
        storyline: "npc",
        prerequisites: [],
        fails_if_completed: [],
        objectives: [{ id: "talk_v", kind: Talk("vespera"), required: 1, progress: 0, optional: Bool.False }],
        reward: { xp: 30, gold: 25, items: [], reputation: [{ npc_id: "vespera", delta: 10 }], unlock_flags: ["ledger_initiated"] },
        next_quests: [],
    },
    {
        id: "q_relic_hunt",
        title: "Plunder the Vault",
        storyline: "side",
        prerequisites: ["q_first_blood"],
        fails_if_completed: [],
        objectives: [{ id: "chests2", kind: Collect("chest"), required: 2, progress: 0, optional: Bool.False }],
        reward: { xp: 80, gold: 70, items: [], reputation: [{ npc_id: "vespera", delta: 6 }], unlock_flags: ["vault_raided"] },
        next_quests: [],
    },
    {
        id: "q_boss_slayer",
        title: "Break the Warden",
        storyline: "main",
        prerequisites: ["q_first_blood"],
        fails_if_completed: [],
        objectives: [{ id: "boss5", kind: Defeat("boss"), required: 1, progress: 0, optional: Bool.False }],
        reward: { xp: 200, gold: 150, items: [], reputation: [{ npc_id: "vespera", delta: 15 }], unlock_flags: ["warden_slain"] },
        next_quests: ["q_deep_ascent"],
    },
    {
        id: "q_deep_ascent",
        title: "Seal the Abyss",
        storyline: "main",
        prerequisites: ["q_boss_slayer"],
        fails_if_completed: [],
        objectives: [{ id: "floor10", kind: Reach("floor_10"), required: 1, progress: 0, optional: Bool.False }],
        reward: { xp: 500, gold: 300, items: [], reputation: [{ npc_id: "vespera", delta: 25 }], unlock_flags: ["abyss_sealed"] },
        next_quests: [],
    },
]

make_journal : List(Quest.QuestDef) -> Quest.Journal
make_journal = |defs| match Quest.new_journal(defs) {
    Ok(j0) => {
        j1 = match Quest.accept(j0, "q_first_blood") { Ok(x) => x, Err(_) => j0 }
        match Quest.accept(j1, "q_speak_vespera") { Ok(x) => x, Err(_) => j1 }
    }
    Err(_) => { entries: [], total_xp: 0, total_gold: 0, flags: [] }
}

# =============================================================================
# Arithmetic & Helper Functions
# =============================================================================

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a < b { 0 } else { a - b }

manhattan : U64, U64, U64, U64 -> U64
manhattan = |x1, y1, x2, y2| RocNum.abs_diff(x1, x2) + RocNum.abs_diff(y1, y2)

clamp_i64_to_u64 : I64 -> U64
clamp_i64_to_u64 = |v| if v <= 0 { 0 } else { I64.to_u64_wrap(v) }

scale_bps : U64, U64 -> U64
scale_bps = |val, bps| {
    q = val / 10000
    r = val % 10000
    q * bps + (r * bps) / 10000
}

get_heat_mods : U64 -> Progression.HeatModifiers
get_heat_mods = |heat| match Progression.heat_modifiers(heat) {
    Ok(mods) => mods
    Err(_) => {
        level: 0,
        enemy_hp_bps: 10000,
        enemy_damage_bps: 10000,
        hazard_density_bps: 10000,
        elite_chance_bps: 500,
        shop_price_bps: 10000,
        healing_bps: 10000,
        score_multiplier_bps: 10000,
    }
}

cell_idx : U64, U64 -> U64
cell_idx = |x, y| y * map_w + x

tile_at : List(Str), U64, U64 -> Str
tile_at = |tiles, x, y|
    if x >= map_w or y >= map_h { "#" }
    else {
        match List.get(tiles, cell_idx(x, y)) {
            Ok(t) => t
            Err(_) => "#"
        }
    }

set_tile : List(Str), U64, U64, Str -> List(Str)
set_tile = |tiles, x, y, val|
    if x >= map_w or y >= map_h { tiles }
    else {
        match List.set(tiles, cell_idx(x, y), val) {
            Ok(updated) => updated
            Err(_) => tiles
        }
    }

# Effective player stats combine base class/perk stats + equipped Inventory.total_stats.
effective_attack : Model -> U64
effective_attack = |m| {
    bonus = Inventory.total_stats(m.inv)
    signed = U64.to_i64_wrap(m.base_attack) + bonus.attack
    eff = clamp_i64_to_u64(signed)
    if eff == 0 { 1 } else { eff + Health.buff_total(m.health) }
}

effective_defense : Model -> U64
effective_defense = |m| {
    bonus = Inventory.total_stats(m.inv)
    signed = U64.to_i64_wrap(m.base_defense) + bonus.defense
    clamp_i64_to_u64(signed)
}

effective_magic : Model -> U64
effective_magic = |m| {
    bonus = Inventory.total_stats(m.inv)
    signed = U64.to_i64_wrap(m.base_magic) + bonus.magic
    clamp_i64_to_u64(signed)
}

effective_speed : Model -> U64
effective_speed = |m| {
    bonus = Inventory.total_stats(m.inv)
    signed = U64.to_i64_wrap(m.base_speed) + bonus.speed
    eff = clamp_i64_to_u64(signed)
    if eff == 0 { 1 } else { eff }
}

sync_max_hp : Model -> Model
sync_max_hp = |m| {
    base = class_base_stats(m.class_id, m.profile)
    bonus = Inventory.total_stats(m.inv)
    signed = U64.to_i64_wrap(base.max_hp) + bonus.max_hp
    new_max = if signed < 10 { 10.U64 } else { I64.to_u64_wrap(signed) }
    cur_hp = if m.health.hp > new_max { new_max } else { m.health.hp }
    next_hp = if m.health.alive and cur_hp == 0 { 1 } else { cur_hp }
    { ..m, health: { ..m.health, max_hp: new_max, hp: next_hp } }
}

loadout_tags : Model -> List(Str)
loadout_tags = |m| {
    slots = [Weapon, Armor, Helm, Ring, Trinket, Tool]
    eq_names = List.fold(slots, [], |acc, slot| {
        match Inventory.get_slot(m.inv.equipment, slot) {
            Empty => acc
            Equipped(stack) => List.append(acc, stack.def.id)
        }
    })
    List.prepend(eq_names, class_label(m.class_id))
}

# =============================================================================
# Procedural Dungeon Generation (via Progression)
# =============================================================================

is_reserved_open : U64, U64 -> Bool
is_reserved_open = |x, y|
    # Continuous central spine corridor + entry/merchant/stairs risers.
    (y == 5 and x >= 1 and x <= 17) or
    (x == start_x and y >= 1 and y <= 5) or
    (x == stairs_x and y >= 5 and y <= 9) or
    (y >= 1 and y <= 4 and x >= 1 and x <= 5) or
    (y >= 2 and y <= 5 and x >= 7 and x <= 11) or
    (y >= 3 and y <= 7 and x >= 13 and x <= 17) or
    (y >= 6 and y <= 9 and x >= 3 and x <= 7) or
    (y >= 6 and y <= 9 and x >= 10 and x <= 14)

build_floor_tiles : U64, U64, Progression.HeatModifiers -> List(Str)
build_floor_tiles = |floor_seed, floor, mods| {
    base = List.map_with_index(List.repeat("#", map_size), |_v, idx| {
        x = idx % map_w
        y = idx / map_w
        if x == 0 or x == map_w - 1 or y == 0 or y == map_h - 1 { "#" }
        else if is_reserved_open(x, y) { "." }
        else {
            h = Progression.next_word(floor_seed + idx * 97 + floor * 31)
            if (h % 10) < 4 { "." } else { "#" }
        }
    })
    # Carve deterministic pillars in side rooms on non-boss floors, plus traps.
    with_traps = List.map_with_index(base, |cell, idx| {
        x = idx % map_w
        y = idx / map_w
        safe = (x == start_x and y == start_y) or
            (x == stairs_x and y == stairs_y) or
            (x == merchant_x and y == merchant_y) or
            (x == boss_x and y == boss_y) or
            (y == 5 and x >= 1 and x <= 17) or
            (x == 1 and y <= 5) or
            (x == 17 and y >= 5) or
            (x == 8 and y == 2) or
            (x == 5 and y == 8) or
            (x == 11 and y == 8) or
            (x == 15 and y == 3)
        if cell == "." and !safe and floor >= 1 {
            h = Progression.next_word(floor_seed + idx * 131 + 7)
            threshold = mods.hazard_density_bps / 2500
            if (h % 40) < threshold { "^" } else { "." }
        } else {
            cell
        }
    })
    with_stairs = set_tile(with_traps, stairs_x, stairs_y, ">")
    with_shrine = set_tile(with_stairs, 5, 8, "+")
    with_stairs_and_shrine = set_tile(with_shrine, merchant_x, merchant_y, "M")
    with_stairs_and_shrine
}

enemy_name_for : Str, Bool, U64 -> Str
enemy_name_for = |biome, elite, roll| {
    if elite {
        match biome {
            "crypt" => "Hollow Knight"
            "catacombs" => "Bone Sovereign"
            "foundry" => "Foundry Golem"
            "sanctum" => "Void Cantor"
            _ => "Abyssal Weaver"
        }
    } else {
        match (roll % 3) {
            0 => match biome {
                "crypt" => "Crypt Rat"
                "catacombs" => "Ash Stalker"
                "foundry" => "Slag Hound"
                "sanctum" => "Rift Acolyte"
                _ => "Shade Thrall"
            }
            1 => "Bone Acolyte"
            _ => "Grave Ghoul"
        }
    }
}

spawn_floor_enemies : U64, U64, Str, Progression.HeatModifiers, List(Progression.Room) -> List(Enemy)
spawn_floor_enemies = |floor_seed, floor, biome, mods, rooms| {
    has_elite = List.any(rooms, |r| match r.kind { Elite => Bool.True, _ => Bool.False })
    spots = [
        { x: 9, y: 5 },
        { x: 8, y: 3 },
        { x: 11, y: 7 },
        { x: 15, y: 3 },
        { x: 6, y: 7 },
        { x: 13, y: 5 },
    ]
    base_count = if (floor % 5) == 0 { 2.U64 } else { 3.U64 + (floor % 3) }
    count = if base_count > List.len(spots) { List.len(spots) } else { base_count }
    List.fold(List.sublist(spots, { start: 0, len: count }), [], |acc, sp| {
        idx = List.len(acc)
        w = Progression.next_word(floor_seed + idx * 71 + floor * 19)
        is_elite = (idx == count - 1) and (has_elite or (w % 10000) < mods.elite_chance_bps)
        raw_hp = (if is_elite { 22.U64 } else { 12.U64 }) + floor * 4
        raw_atk = (if is_elite { 8.U64 } else { 5.U64 }) + floor
        hp = scale_bps(raw_hp, mods.enemy_hp_bps)
        atk = scale_bps(raw_atk, mods.enemy_damage_bps)
        def = (if is_elite { 3.U64 } else { 1.U64 }) + floor / 3
        spd = if is_elite { 10.U64 } else { 7.U64 + (w % 4) }
        e : Enemy
        e = {
            id: floor * 100 + idx,
            name: enemy_name_for(biome, is_elite, w),
            x: sp.x,
            y: sp.y,
            health: make_health(hp, 0, 1, 0, 0),
            attack: atk,
            defense: def,
            speed: spd,
            elite: is_elite,
            xp_value: if is_elite { 45 + floor * 6 } else { 20 + floor * 4 },
            gold_value: if is_elite { 28 + floor * 5 } else { 10 + floor * 3 },
        }
        List.append(acc, e)
    })
}

pick_chest_item : U64, U64 -> Str
pick_chest_item = |floor, roll| {
    if floor >= 7 {
        match roll % 6 {
            0 => "obsidian_plate"
            1 => "astral_scepter"
            2 => "seer_crown"
            3 => "shadow_fang"
            4 => "ward_scroll"
            _ => "tonic"
        }
    } else if floor >= 4 {
        match roll % 6 {
            0 => "abyssal_blade"
            1 => "ember_signet"
            2 => "warded_cloak"
            3 => "iron_helm"
            4 => "ether"
            _ => "tonic"
        }
    } else {
        match roll % 5 {
            0 => "ember_signet"
            1 => "iron_helm"
            2 => "ledger_charm"
            3 => "ether"
            _ => "tonic"
        }
    }
}

spawn_chests : U64, U64, List(Progression.Room) -> List(Chest)
spawn_chests = |floor_seed, floor, rooms| {
    has_treasure = List.any(rooms, |r| match r.kind { Treasure => Bool.True, _ => Bool.False })
    c1 : Chest
    c1 = {
        x: 9,
        y: 2,
        gold: 25 + floor * 8,
        item_id: pick_chest_item(floor, floor_seed),
        opened: Bool.False,
    }
    if has_treasure or (floor % 2 == 0) {
        c2 : Chest
        c2 = {
            x: 13,
            y: 8,
            gold: 20 + floor * 6,
            item_id: pick_chest_item(floor, Progression.next_word(floor_seed)),
            opened: Bool.False,
        }
        [c1, c2]
    } else {
        [c1]
    }
}

build_boss : U64, U64, Progression.HeatModifiers, Model -> Combat.BossFight
build_boss = |floor, floor_seed, mods, m| {
    is_final = floor >= 10
    boss_name = if is_final { "Archivist of the Abyss" } else { "Iron Warden" }
    base_hp = if is_final { 210.U64 } else { 130.U64 }
    base_atk = if is_final { 18.U64 } else { 13.U64 }
    base_def = if is_final { 6.U64 } else { 4.U64 }
    boss_c : Combat.Combatant
    boss_c = {
        id: "boss_${floor.to_str()}",
        name: boss_name,
        health: make_health(scale_bps(base_hp, mods.enemy_hp_bps), if is_final { 25 } else { 12 }, 1, 0, 0),
        attack: scale_bps(base_atk, mods.enemy_damage_bps),
        defense: base_def,
        speed: if is_final { 12 } else { 9 },
        target_priority: Frontline,
    }
    hero_c : Combat.Combatant
    hero_c = {
        id: "p1",
        name: class_label(m.class_id),
        health: m.health,
        attack: effective_attack(m),
        defense: effective_defense(m),
        speed: effective_speed(m),
        target_priority: Frontline,
    }
    phases = [
        { phase_index: 1, name: if is_final { "Sealed Tome" } else { "Iron Gate" }, hp_threshold_pct: 100, attack_bonus_pct: 0, defense_bonus: 0 },
        { phase_index: 2, name: if is_final { "Unbound Echoes" } else { "Cracked Bastion" }, hp_threshold_pct: 66, attack_bonus_pct: 25, defense_bonus: 1 },
        { phase_index: 3, name: if is_final { "Abyss Unwritten" } else { "Furnace Wrath" }, hp_threshold_pct: 33, attack_bonus_pct: 50, defense_bonus: 2 },
    ]
    loot = if is_final {
        [
            { item_id: "obsidian_plate", min_qty: 1, max_qty: 1, drop_chance_pct: 100 },
            { item_id: "soul_lantern", min_qty: 1, max_qty: 1, drop_chance_pct: 100 },
        ]
    } else {
        [
            { item_id: "abyssal_blade", min_qty: 1, max_qty: 1, drop_chance_pct: 100 },
            { item_id: "tonic", min_qty: 1, max_qty: 2, drop_chance_pct: 100 },
        ]
    }
    enrage = if is_final { 30.U64 } else { 24.U64 }
    match Combat.init_boss_fight(boss_c, [hero_c], phases, enrage, loot, floor_seed) {
        Ok(fight) => fight
        Err(_) => {
            boss: boss_c,
            party: [hero_c],
            phases,
            current_phase: 1,
            enrage_tick: enrage,
            enraged: Bool.False,
            tick: 0,
            telegraph: None,
            loot_table: loot,
            dropped_loot: [],
            seed: floor_seed,
            status: Active,
            phase_transitions: 0,
        }
    }
}

populate_floor : Model, U64 -> Model
populate_floor = |m, target_floor| {
    mods = get_heat_mods(m.heat_level)
    plan_res = Progression.generate_floor(m.run_seed, target_floor, m.heat_level)
    plan = match plan_res {
        Ok(p) => p
        Err(_) => {
            seed: Progression.next_word(m.run_seed + target_floor),
            floor: target_floor,
            heat_level: m.heat_level,
            biome: "crypt",
            room_count: 4,
            rooms: [],
        }
    }
    tiles = build_floor_tiles(plan.seed, target_floor, mods)
    enemies = spawn_floor_enemies(plan.seed, target_floor, plan.biome, mods, plan.rooms)
    chests = spawn_chests(plan.seed, target_floor, plan.rooms)
    shrines = [{ x: 5, y: 8, used: Bool.False }]
    summary = Str.join_with(List.map(plan.rooms, |r| Progression.encounter_label(r.kind)), ",")
    is_boss_floor = (target_floor % 5) == 0
    boss_slot : BossSlot
    boss_slot = if is_boss_floor { ActiveBoss(build_boss(target_floor, plan.seed, mods, m)) } else { NoBoss }
    npc = Npc.advance_to_tick(make_vespera(m.heat_level, m.npc.reputation), m.total_ticks)
    q1 = if target_floor == 10 { Quest.record_event(m.quests, Reached("floor_10")) } else { m.quests }
    {
        ..m,
        floor: target_floor,
        biome: plan.biome,
        room_summary: summary,
        tiles,
        px: start_x,
        py: start_y,
        enemies,
        chests,
        shrines,
        boss: boss_slot,
        kills_at_floor_start: m.kills,
        npc,
        quests: q1,
    }
}

# =============================================================================
# Initialization & Run Lifecycle
# =============================================================================

fresh_run : U64, U64, U64, ClassId, U64, RunHistory.Ledger, Progression.Profile, Overlay.Timeline, I64, List(Str) -> Model
fresh_run = |base_seed, run_seed, run_number, cid, heat_level, ledger, profile, overlay, npc_rep, cmd_log| {
    stats = class_base_stats(cid, profile)
    inv = build_starting_inv(cid, profile)
    health0 = make_health(stats.max_hp, stats.max_shield, 1, stats.max_mana, stats.max_stamina)
    shell : Model
    shell = {
        base_seed,
        run_seed,
        run_number,
        class_id: cid,
        heat_level,
        floor: 1,
        biome: "crypt",
        room_summary: "",
        tiles: [],
        px: start_x,
        py: start_y,
        health: health0,
        inv,
        base_attack: stats.atk,
        base_defense: stats.def,
        base_magic: stats.mag,
        base_speed: stats.spd,
        gold: stats.gold,
        xp: 0,
        kills: 0,
        kills_at_floor_start: 0,
        bounty: 0,
        turns: 0,
        total_ticks: 0,
        phase: "in_progress",
        death_cause: "",
        notice: "Floor 1. WASD move, bump e/E/B to fight, M to talk, > descends.",
        panel: Map,
        enemies: [],
        chests: [],
        shrines: [],
        boss: NoBoss,
        npc: make_vespera(heat_level, npc_rep),
        quests: make_journal(quest_defs),
        ledger,
        profile,
        overlay,
        run_frames: [{ tick: 0, x: U64.to_i64_wrap(start_x), y: U64.to_i64_wrap(start_y), state: "floor_1" }],
        seen_ghost_attempts: [],
        hint_debt: 0,
        confirm_reset: Bool.False,
        cmd_log,
        difficulty: "normal",
    }
    sync_max_hp(populate_floor(shell, 1))
}

init : U64 -> Model
init = |seed| {
    safe_seed = if seed == 0 { 1337.U64 } else { seed % 1000000000 }
    fresh_run(safe_seed, safe_seed, 1, Warden, 0, RunHistory.empty, Progression.empty_profile, Overlay.empty, 0, [])
}

score : Model -> U64
score = |m| {
    depth_pts = sat_sub(m.floor, 1) * 120
    clear_pts = if m.phase == "won" { 500 } else { 0 }
    # Hint debt is deducted even when earned later, so hints are never
    # free at score 0; it is capped where it accrues (see update_core).
    raw = sat_sub(depth_pts + m.bounty + m.xp + m.gold + m.kills * 25 + clear_pts, m.hint_debt)
    match Progression.apply_score_multiplier(raw, m.heat_level) {
        Ok(scaled) => scaled
        Err(_) => raw
    }
}

# S-F grade for a finished run. Every band is reachable: a lean clear
# earns S/A/B/C by score, a deep fall D, a mid fall E, an early fall or
# any shallow abandon F (quitting never out-grades dying deep).
grade_for : Str, U64, U64 -> Str
grade_for = |phase, floor, pts|
    if phase == "won" {
        if pts >= 2200 { "S" } else if pts >= 1700 { "A" } else if pts >= 1200 { "B" } else { "C" }
    } else if phase == "lost" and floor >= 8 {
        "D"
    } else if (phase == "lost" and floor >= 4) or (phase == "abandoned" and floor >= 8) {
        "E"
    } else {
        "F"
    }

push_frame : Model -> Model
push_frame = |m| {
    frame : Overlay.Frame
    frame = {
        tick: m.turns,
        x: U64.to_i64_wrap(m.px),
        y: U64.to_i64_wrap(m.py),
        state: "floor_${m.floor.to_str()}",
    }
    appended = List.append(m.run_frames, frame)
    len = List.len(appended)
    capped = if len > max_overlay_frames {
        List.sublist(appended, { start: len - max_overlay_frames, len: max_overlay_frames })
    } else {
        appended
    }
    { ..m, run_frames: capped }
}

finalize_attempt : Model, RunHistory.Outcome, Str -> Model
finalize_attempt = |m, outcome, cause| {
    phase_str0 = match outcome {
        Cleared => "won"
        Failed => "lost"
        Abandoned => "abandoned"
    }
    # Score as the finished run (the clear bonus keys off phase == "won",
    # which is not set yet on m, so it used to vanish from the ledger).
    final_score = score({ ..m, phase: phase_str0 })
    grade = grade_for(phase_str0, m.floor, final_score)
    rec = RunHistory.record(m.ledger, {
        player_id: "p1",
        seed: m.run_seed,
        depth_reached: m.floor,
        score: final_score,
        duration_ticks: m.turns,
        death_cause: cause,
        death_position: { floor: m.floor, x: U64.to_i64_wrap(m.px), y: U64.to_i64_wrap(m.py) },
        loadout: loadout_tags(m),
        outcome,
    })
    cleared = match outcome { Cleared => Bool.True, _ => Bool.False }
    # Abandoning pays nothing: shards are earned by dying deep or clearing,
    # not by stair-rushing and resetting (meta-farm).
    # No-progress suicide (F1, no kills) pays nothing, so shards cannot
    # be farmed by repeatedly dying at the entrance.
    no_progress = match outcome { Failed => m.floor <= 1 and m.kills == 0, _ => Bool.False }
    shards = if no_progress {
        0
    } else {
        match outcome {
            Abandoned => 0
            _ => match Progression.compute_meta_reward(m.floor, m.heat_level, cleared) {
                Ok(n) => n
                Err(_) => m.floor * 10
            }
        }
    }
    prof1 = Progression.earn_currency(m.profile, shards)
    prof2 = if cleared { Progression.advance_ascension(prof1, m.heat_level) } else { prof1 }
    ov_outcome : Overlay.Outcome
    ov_outcome = match outcome {
        Cleared => Cleared
        _ => Failed({ tick: m.turns, x: U64.to_i64_wrap(m.px), y: U64.to_i64_wrap(m.py), cause })
    }
    ov_attempt : Overlay.Attempt
    ov_attempt = {
        attempt_id: "run-${rec.attempt.attempt.to_str()}",
        player_id: "p1",
        label: "Run #${rec.attempt.attempt.to_str()} (${class_label(m.class_id)})",
        seed: m.run_seed,
        frames: m.run_frames,
        outcome: ov_outcome,
    }
    next_overlay = Overlay.add_attempt(m.overlay, ov_attempt)
    phase_str = phase_str0
    {
        ..m,
        phase: phase_str,
        death_cause: cause,
        ledger: rec.ledger,
        profile: prof2,
        overlay: next_overlay,
        notice: match outcome {
            Cleared => "VICTORY! Abyss sealed. Grade ${grade} (${final_score.to_str()} pts). +${shards.to_str()} shards. 'next' escalates: same class, heat +1 (cap 20)."
            Failed => "FALLEN to ${cause} on F${m.floor.to_str()}. Grade ${grade} (${final_score.to_str()} pts). Ghost recorded! +${shards.to_str()} shards. Type 'next' to retry (same class/heat)."
            Abandoned => "Run abandoned on F${m.floor.to_str()}. Grade ${grade} (${final_score.to_str()} pts). +${shards.to_str()} shards. Type 'next' for a new run."
        },
    }
}

# =============================================================================
# Quests, Combat & Turn Resolution
# =============================================================================

process_quest_rewards : Model -> Model
process_quest_rewards = |m| {
    # Auto-complete any Active quest whose required objectives are done and unlock dependents.
    active = Quest.list_by_status(m.quests, Active)
    after_done = List.fold(active, { quests: m.quests, xp: m.xp, gold: m.gold, npc: m.npc, note: "" }, |acc, entry| {
        if Quest.all_required_done(entry) {
            match Quest.complete(acc.quests, entry.def.id) {
                Ok(res) => {
                    rep_delta = List.fold(res.reward.reputation, 0.I64, |d, r| if r.npc_id == "vespera" { d + r.delta } else { d })
                    next_npc = if rep_delta != 0 { Npc.adjust_reputation(acc.npc, rep_delta) } else { acc.npc }
                    {
                        quests: res.journal,
                        xp: acc.xp + res.reward.xp,
                        gold: acc.gold + res.reward.gold,
                        npc: next_npc,
                        note: " Quest done: ${entry.def.title} (+${res.reward.gold.to_str()}g).",
                    }
                }
                Err(_) => acc
            }
        } else {
            acc
        }
    })
    # Auto-accept newly Available quests so objectives track immediately.
    avail = Quest.list_by_status(after_done.quests, Available)
    final_q = List.fold(avail, after_done.quests, |j, entry| {
        match Quest.accept(j, entry.def.id) {
            Ok(j2) => j2
            Err(_) => j
        }
    })
    {
        ..m,
        quests: final_q,
        xp: after_done.xp,
        gold: after_done.gold,
        npc: after_done.npc,
        notice: "${m.notice}${after_done.note}",
    }
}

find_enemy_at : List(Enemy), U64, U64 -> Try(Enemy, [NotFound])
find_enemy_at = |enemies, x, y| {
    found = List.fold_until(enemies, None, |_, e| {
        if Health.is_alive(e.health) and e.x == x and e.y == y { Break(Some(e)) } else { Continue(None) }
    })
    match found {
        Some(e) => Ok(e)
        None => Err(NotFound)
    }
}

enemy_occupied : List(Enemy), U64, U64 -> Bool
enemy_occupied = |enemies, x, y|
    List.any(enemies, |e| Health.is_alive(e.health) and e.x == x and e.y == y)

grant_item_safe : Inventory.State, Str, U64 -> { inv : Inventory.State, ok : Bool }
grant_item_safe = |inv, item_id, qty| match Inventory.add_item(inv, item_def(item_id), qty) {
    Ok(next) => { inv: next, ok: Bool.True }
    Err(_) => { inv, ok: Bool.False }
}

wear_weapon : Inventory.State -> Inventory.State
wear_weapon = |inv| match Inventory.damage_equipped_durability(inv, Weapon, 1) {
    Ok(res) => res.state
    Err(_) => inv
}

wear_armor : Inventory.State -> Inventory.State
wear_armor = |inv| match Inventory.damage_equipped_durability(inv, Armor, 1) {
    Ok(res) => res.state
    Err(_) => inv
}

strike_enemy : Model, Enemy, U64, Bool -> Model
strike_enemy = |m, target, scale_pct, magic_pierce| {
    atk = if magic_pierce { effective_attack(m) + effective_magic(m) } else { effective_attack(m) }
    eff_def = if magic_pierce { target.defense / 2 } else { target.defense }
    dmg = Combat.compute_damage(atk, eff_def, scale_pct)
    hit = Health.apply_damage(target.health, dmg)
    inv_worn = wear_weapon(m.inv)
    if hit.died {
        kept = List.keep_if(m.enemies, |e| e.id != target.id)
        q1 = Quest.record_event(m.quests, Defeated("enemy", 1))
        m1 = {
            ..m,
            inv: inv_worn,
            enemies: kept,
            xp: m.xp + target.xp_value,
            gold: m.gold + target.gold_value,
            kills: m.kills + 1,
            bounty: m.bounty + target.xp_value,
            quests: q1,
            notice: "Slew ${target.name} (${dmg.to_str()} dmg)! +${target.gold_value.to_str()}g.",
        }
        process_quest_rewards(m1)
    } else {
        updated = List.map(m.enemies, |e| if e.id == target.id { { ..e, health: hit.state } } else { e })
        {
            ..m,
            inv: inv_worn,
            enemies: updated,
            notice: "Hit ${target.name} for ${dmg.to_str()} dmg (${hit.state.hp.to_str()}/${hit.state.max_hp.to_str()} HP).",
        }
    }
}

attack_boss : Model, U64, Bool -> Model
attack_boss = |m, scale_pct, magic_pierce| match m.boss {
    ActiveBoss(fight0) => {
        hero_c : Combat.Combatant
        hero_c = {
            id: "p1",
            name: class_label(m.class_id),
            health: m.health,
            attack: if magic_pierce { effective_attack(m) + effective_magic(m) } else { effective_attack(m) },
            defense: effective_defense(m),
            speed: effective_speed(m),
            target_priority: Frontline,
        }
        synced = { ..fight0, party: [hero_c] }
        match Combat.boss_party_attack(synced, "p1", scale_pct) {
            Err(_) => m
            Ok(res) => {
                inv_worn = wear_weapon(m.inv)
                ev_notes = List.fold(res.events, "", |acc, ev| match ev {
                    PhaseChanged(p) => "${acc} PHASE ${p.to_str()}!"
                    BossDefeated(_) => "${acc} BOSS SLAIN!"
                    _ => acc
                })
                match res.fight.status {
                    Defeated => {
                        loot_res = List.fold(res.fight.dropped_loot, { inv: inv_worn, names: [] }, |acc, drop| {
                            added = grant_item_safe(acc.inv, drop.item_id, drop.quantity)
                            if added.ok { { inv: added.inv, names: List.append(acc.names, drop.item_id) } } else { acc }
                        })
                        q1 = Quest.record_event(m.quests, Defeated("boss", 1))
                        loot_note = if List.is_empty(loot_res.names) { "" } else { " Loot: ${Str.join_with(loot_res.names, ",")}." }
                        m1 = {
                            ..m,
                            inv: loot_res.inv,
                            boss: DefeatedBoss,
                            xp: m.xp + 120 + m.floor * 15,
                            gold: m.gold + 100 + m.floor * 20,
                            bounty: m.bounty + 250,
                            kills: m.kills + 1,
                            quests: q1,
                            notice: "Struck ${res.fight.boss.name} (${res.damage.to_str()} dmg)!${ev_notes}${loot_note} > unlocked!",
                        }
                        process_quest_rewards(m1)
                    }
                    _ => {
                        {
                            ..m,
                            inv: inv_worn,
                            boss: ActiveBoss(res.fight),
                            notice: "Struck ${res.fight.boss.name} (${res.damage.to_str()} dmg, ${Combat.boss_hp_pct(res.fight).to_str()}% HP).${ev_notes}",
                        }
                    }
                }
            }
        }
    }
    _ => m
}

## Run a step as a function of its own (see RocApart). Copied into one
## dispatcher, the commands and the enemies' turn made 5.2 MB of code in one
## piece, and the browser needed over 1 GB of memory to compile it.
apart : Model, (Model -> Model) -> Model
apart = |m, step| RocApart.run(m.floor == 1, m, step)

tick_enemies_and_boss : Model -> Model
tick_enemies_and_boss = |m| {
    # 1. Tick player Health status effects (Regen, Poison, Buff, invuln frames).
    h_tick = Health.tick(m.health)
    m0 = if !Health.is_alive(h_tick.state) {
        finalize_attempt({ ..m, health: h_tick.state }, Failed, "Poison")
    } else {
        m_regen = if h_tick.regen_healed > 0 { " +${h_tick.regen_healed.to_str()} regen" } else { "" }
        m_psn = if h_tick.poison_damage > 0 { " -${h_tick.poison_damage.to_str()} poison" } else { "" }
        { ..m, health: h_tick.state, notice: "${m.notice}${m_regen}${m_psn}" }
    }
    if m0.phase != "in_progress" {
        m0
    } else {
        # 2. Restore a sliver of mana/stamina each turn.
        h_rec = Health.restore_stamina(Health.restore_mana(m0.health, 1), 1)
        m1 = { ..m0, health: h_rec }
        # 3. Advance enemy patrols & melee attacks.
        after_foes = List.fold(m1.enemies, { enemies: [], health: m1.health, inv: m1.inv, cause: "", dmg_note: "" }, |acc, e| {
            if !Health.is_alive(acc.health) {
                { ..acc, enemies: List.append(acc.enemies, e) }
            } else {
                d = manhattan(e.x, e.y, m1.px, m1.py)
                if d == 1 {
                    raw = Combat.compute_damage(e.attack, effective_defense(m1), 100)
                    hit = Health.apply_damage(acc.health, raw)
                    next_inv = if hit.hp_lost > 0 { wear_armor(acc.inv) } else { acc.inv }
                    note = if hit.blocked { " Blocked ${e.name}!" } else { " ${e.name} -${(hit.hp_lost + hit.absorbed).to_str()}!" }
                    {
                        enemies: List.append(acc.enemies, e),
                        health: hit.state,
                        inv: next_inv,
                        cause: if !Health.is_alive(hit.state) { e.name } else { acc.cause },
                        dmg_note: "${acc.dmg_note}${note}",
                    }
                } else if d <= 6 {
                    # Greedy step toward player avoiding walls, other enemies, merchant, boss.
                    best = try_move_enemy(m1, acc.enemies, e)
                    { ..acc, enemies: List.append(acc.enemies, best) }
                } else {
                    { ..acc, enemies: List.append(acc.enemies, e) }
                }
            }
        })
        m2 = {
            ..m1,
            enemies: after_foes.enemies,
            health: after_foes.health,
            inv: after_foes.inv,
            notice: "${m1.notice}${after_foes.dmg_note}",
        }
        if !Health.is_alive(m2.health) {
            finalize_attempt(m2, Failed, after_foes.cause)
        } else {
            # 4. Tick active boss fight (telegraphs, enrage, phase transitions).
            match m2.boss {
                ActiveBoss(fight0) => {
                    dist = manhattan(m2.px, m2.py, boss_x, boss_y)
                    if dist <= 6 {
                        hero_c : Combat.Combatant
                        hero_c = {
                            id: "p1",
                            name: class_label(m2.class_id),
                            health: m2.health,
                            attack: effective_attack(m2),
                            defense: effective_defense(m2),
                            speed: effective_speed(m2),
                            target_priority: Frontline,
                        }
                        queued = match fight0.telegraph {
                            None =>
                                if (fight0.tick % 3) == 1 {
                                    atk_name = if m2.floor >= 10 { "Null Verdict" } else { "Cinder Slam" }
                                    dmg = if m2.floor >= 10 { 22 } else { 15 }
                                    match Combat.boss_queue_telegraph(fight0, atk_name, dmg, Bool.True, 2) {
                                        Ok(f) => f
                                        Err(_) => fight0
                                    }
                                } else {
                                    fight0
                                }
                            Charging(_) => fight0
                        }
                        synced = { ..queued, party: [hero_c] }
                        match Combat.boss_tick(synced) {
                            Err(_) => m2
                            Ok(res) => {
                                hero_after = match List.get(res.fight.party, 0) {
                                    Ok(h) => h.health
                                    Err(_) => m2.health
                                }
                                b_note = List.fold(res.events, "", |acc, ev| match ev {
                                    BossEnraged => "${acc} BOSS ENRAGED!"
                                    TelegraphResolved(name, dmg) => "${acc} ${name} hits -${dmg.to_str()}!"
                                    PhaseChanged(p) => "${acc} PHASE ${p.to_str()}!"
                                    _ => acc
                                })
                                m3 = { ..m2, health: hero_after, boss: ActiveBoss(res.fight), notice: "${m2.notice}${b_note}" }
                                if !Health.is_alive(hero_after) {
                                    finalize_attempt(m3, Failed, res.fight.boss.name)
                                } else {
                                    m3
                                }
                            }
                        }
                    } else {
                        m2
                    }
                }
                _ => m2
            }
        }
    }
}

try_move_enemy : Model, List(Enemy), Enemy -> Enemy
try_move_enemy = |m, already_moved, e| {
    cur_d = manhattan(e.x, e.y, m.px, m.py)
    candidates = [
        { x: e.x, y: sat_sub(e.y, 1) },
        { x: e.x, y: e.y + 1 },
        { x: sat_sub(e.x, 1), y: e.y },
        { x: e.x + 1, y: e.y },
    ]
    best = List.fold(candidates, { x: e.x, y: e.y, d: cur_d }, |acc, c| {
        cand_d = manhattan(c.x, c.y, m.px, m.py)
        blocked_tile = tile_at(m.tiles, c.x, c.y) == "#" or tile_at(m.tiles, c.x, c.y) == ">" or tile_at(m.tiles, c.x, c.y) == "M"
        blocked_player = c.x == m.px and c.y == m.py
        blocked_boss = match m.boss { ActiveBoss(_) => c.x == boss_x and c.y == boss_y, _ => Bool.False }
        blocked_foe = enemy_occupied(already_moved, c.x, c.y) or enemy_occupied(m.enemies, c.x, c.y)
        if cand_d < acc.d and !blocked_tile and !blocked_player and !blocked_boss and !blocked_foe {
            { x: c.x, y: c.y, d: cand_d }
        } else {
            acc
        }
    })
    { ..e, x: best.x, y: best.y }
}

# =============================================================================
# Actions: Movement, Interactions, Skills, Gear, NPC, Meta-Progression
# =============================================================================

check_ghost_echo : Model -> Model
check_ghost_echo = |m| {
    ghosts = RunHistory.ghosts_on_floor(m.ledger, m.floor)
    hit = List.fold_until(ghosts, None, |_, g| {
        if clamp_i64_to_u64(g.x) == m.px and clamp_i64_to_u64(g.y) == m.py {
            Break(Some(g))
        } else {
            Continue(None)
        }
    })
    match hit {
        None => m
        Some(g) => {
            already = List.any(m.seen_ghost_attempts, |a| a == g.attempt)
            if already {
                { ..m, notice: "${m.notice} Echo #${g.attempt.to_str()}: fell to ${g.death_cause}." }
            } else {
                h2 = Health.restore_mana(m.health, 4)
                {
                    ..m,
                    health: h2,
                    seen_ghost_attempts: List.append(m.seen_ghost_attempts, g.attempt),
                    notice: "${m.notice} Ghost #${g.attempt.to_str()} (${g.death_cause}) lends +4 mana!",
                }
            }
        }
    }
}

try_step : Model, I64, I64 -> Model
try_step = |m, dx, dy| {
    nx_i = U64.to_i64_wrap(m.px) + dx
    ny_i = U64.to_i64_wrap(m.py) + dy
    if nx_i < 0 or ny_i < 0 {
        { ..m, notice: "Solid abyssal stone." }
    } else {
        nx = I64.to_u64_wrap(nx_i)
        ny = I64.to_u64_wrap(ny_i)
        cell = tile_at(m.tiles, nx, ny)
        boss_here = match m.boss { ActiveBoss(_) => nx == boss_x and ny == boss_y, _ => Bool.False }
        if cell == "#" {
            { ..m, notice: "Wall blocks the way." }
        } else if boss_here {
            attack_boss(m, 100, Bool.False)
        } else {
            match find_enemy_at(m.enemies, nx, ny) {
                Ok(foe) => strike_enemy(m, foe, 100, Bool.False)
                Err(_) => {
                    if cell == "M" {
                        do_talk(m)
                    } else if cell == ">" {
                        match m.boss {
                            ActiveBoss(_) => { ..m, notice: "Defeat the floor boss (B) to unlock >!" }
                            _ => if sat_sub(m.kills, m.kills_at_floor_start) < 2 {
                                { ..m, notice: "Abyssal ward seals >: slay 2 foes on this floor first (${sat_sub(m.kills, m.kills_at_floor_start).to_str()}/2)." }
                            } else {
                                if m.floor >= max_floor {
                                    finalize_attempt(m, Cleared, "")
                                } else {
                                    next_f = m.floor + 1
                                    descended = populate_floor(m, next_f)
                                    { ..descended, notice: "Descended to F${next_f.to_str()} (${descended.biome})." }
                                }
                            }
                        }
                    } else {
                        # Move onto tile, check traps, chests, shrines, ghosts.
                        moved = { ..m, px: nx, py: ny, panel: Map }
                        with_trap = if cell == "^" {
                            hit = Health.apply_damage(moved.health, 4 + m.heat_level / 2)
                            with_psn = match Health.add_effect(hit.state, { kind: Poison, magnitude: 2, remaining_ticks: 2 }) {
                                Ok(s) => s
                                Err(_) => hit.state
                            }
                            if !Health.is_alive(with_psn) {
                                finalize_attempt({ ..moved, health: with_psn }, Failed, "Spike Trap")
                            } else {
                                { ..moved, health: with_psn, notice: "Spike trap! -${(hit.hp_lost + hit.absorbed).to_str()} HP & poisoned." }
                            }
                        } else {
                            { ..moved, notice: "Moved to (${nx.to_str()},${ny.to_str()})." }
                        }
                        if with_trap.phase != "in_progress" {
                            with_trap
                        } else {
                            with_chest = apart(with_trap, open_chest_if_here)
                            with_shrine = apart(with_chest, use_shrine_if_here)
                            apart(with_shrine, check_ghost_echo)
                        }
                    }
                }
            }
        }
    }
}

open_chest_if_here : Model -> Model
open_chest_if_here = |m| {
    found = List.fold_until(m.chests, None, |_, c| {
        if !c.opened and c.x == m.px and c.y == m.py { Break(Some(c)) } else { Continue(None) }
    })
    match found {
        None => m
        Some(c) => {
            chests2 = List.map(m.chests, |ch| if ch.x == c.x and ch.y == c.y { { ..ch, opened: Bool.True } } else { ch })
            added = grant_item_safe(m.inv, c.item_id, 1)
            item_note = if added.ok { " Found ${item_def(c.item_id).name}!" } else { " Bag full (${c.item_id} left)." }
            q1 = Quest.record_event(m.quests, Collected("chest", 1))
            m1 = {
                ..m,
                chests: chests2,
                inv: added.inv,
                gold: m.gold + c.gold,
                bounty: m.bounty + 30,
                quests: q1,
                notice: "Chest! +${c.gold.to_str()}g.${item_note}",
            }
            process_quest_rewards(m1)
        }
    }
}

use_shrine_if_here : Model -> Model
use_shrine_if_here = |m| {
    found = List.fold_until(m.shrines, None, |_, s| {
        if !s.used and s.x == m.px and s.y == m.py { Break(Some(s)) } else { Continue(None) }
    })
    match found {
        None => m
        Some(s) => {
            shrines2 = List.map(m.shrines, |sh| if sh.x == s.x and sh.y == s.y { { ..sh, used: Bool.True } } else { sh })
            mods = get_heat_mods(m.heat_level)
            heal_amt = scale_bps(18, mods.healing_bps)
            healed = Health.heal(m.health, heal_amt)
            h1 = Health.restore_stamina(Health.restore_mana(healed.state, 10), 10)
            h2 = match Health.add_effect(h1, { kind: Regen, magnitude: 2, remaining_ticks: 3 }) {
                Ok(x) => x
                Err(_) => h1
            }
            {
                ..m,
                shrines: shrines2,
                health: h2,
                notice: "Shrine blesses you! +${healed.restored.to_str()} HP, +Regen(3).",
            }
        }
    }
}

use_skill : Model -> Model
use_skill = |m| {
    nearest = List.fold_until(m.enemies, None, |_, e| {
        if Health.is_alive(e.health) and manhattan(e.x, e.y, m.px, m.py) <= 2 { Break(Some(e)) } else { Continue(None) }
    })
    boss_near = match m.boss {
        ActiveBoss(_) => manhattan(boss_x, boss_y, m.px, m.py) <= 3
        _ => Bool.False
    }
    match m.class_id {
        Warden => match Health.spend_stamina(m.health, 8) {
            Err(_) => { ..m, notice: "Need 8 stamina for Aegis Bash." }
            Ok(h1) => {
                sh = Health.restore_shield(h1, 8)
                base = { ..m, health: sh.state, notice: "Aegis Bash! +${sh.restored.to_str()} shield." }
                if boss_near { attack_boss(base, 130, Bool.False) }
                else {
                    match nearest {
                        Some(e) => strike_enemy(base, e, 130, Bool.False)
                        None => base
                    }
                }
            }
        }
        Arcanist => if !boss_near and (match nearest { None => Bool.True, Some(_) => Bool.False }) {
            { ..m, notice: "Void Bolt needs a foe within 2 tiles (boss within 3) — no mana spent." }
        } else {
            match Health.spend_mana(m.health, 8) {
                Err(_) => { ..m, notice: "Need 8 mana for Void Bolt." }
                Ok(h1) => {
                    base = { ..m, health: h1, notice: "Void Bolt fizzles into shadow." }
                    if boss_near { attack_boss(base, 165, Bool.True) }
                    else {
                        match nearest {
                            Some(e) => strike_enemy(base, e, 145, Bool.True)
                            None => base
                        }
                    }
                }
            }
        }
        Scout => match Health.spend_stamina(m.health, 8) {
            Err(_) => { ..m, notice: "Need 8 stamina for Shadow Step." }
            Ok(h1) => {
                h2 = Health.grant_invuln(h1, 2)
                base = { ..m, health: h2, notice: "Shadow Step! Invulnerable (2t)." }
                if boss_near { attack_boss(base, 125, Bool.False) }
                else {
                    match nearest {
                        Some(e) => strike_enemy(base, e, 135, Bool.False)
                        None => base
                    }
                }
            }
        }
        Artificer => match Health.spend_mana(m.health, 6) {
            Err(_) => { ..m, notice: "Need 6 mana for Turret Pulse." }
            Ok(h1) => {
                sh = Health.restore_shield(h1, 5)
                base = { ..m, health: sh.state, notice: "Turret Pulse! +${sh.restored.to_str()} shield." }
                if boss_near { attack_boss(base, 125, Bool.True) }
                else {
                    match nearest {
                        Some(e) => strike_enemy(base, e, 125, Bool.True)
                        None => base
                    }
                }
            }
        }
    }
}

use_consumable : Model, Str -> Model
use_consumable = |m, raw_id| {
    item_id = if raw_id == "ward" { "ward_scroll" } else { raw_id }
    if raw_id == "" {
        { ..m, notice: "Usage: use tonic|ether|ward" }
    } else if item_id == "tonic" and m.health.hp >= m.health.max_hp {
        { ..m, notice: "Already at full HP — tonic kept." }
    } else if item_id == "ether" and m.health.mana >= m.health.max_mana {
        { ..m, notice: "Already at full mana — ether kept." }
    } else if Inventory.count_by_id(m.inv, item_id) == 0 {
        { ..m, notice: "No ${item_id} in bag." }
    } else {
        match Inventory.remove_item(m.inv, item_id, 1) {
            Err(_) => { ..m, notice: "Cannot use ${item_id}." }
            Ok(inv2) => {
                mods = get_heat_mods(m.heat_level)
                match item_id {
                    "tonic" => {
                        amt = scale_bps(22, mods.healing_bps)
                        healed = Health.heal(m.health, amt)
                        { ..m, inv: inv2, health: healed.state, notice: "Drank Tonic: +${healed.restored.to_str()} HP." }
                    }
                    "ether" => {
                        h2 = Health.restore_mana(m.health, 18)
                        { ..m, inv: inv2, health: h2, notice: "Drank Aether Vial: +18 mana." }
                    }
                    "ward_scroll" => {
                        sh = Health.restore_shield(m.health, 12)
                        h2 = match Health.add_effect(sh.state, { kind: Buff, magnitude: 3, remaining_ticks: 4 }) {
                            Ok(x) => x
                            Err(_) => sh.state
                        }
                        { ..m, inv: inv2, health: h2, notice: "Ward Scroll! +${sh.restored.to_str()} shield, +3 atk (4t)." }
                    }
                    _ => { ..m, notice: "${item_id} is not consumable." }
                }
            }
        }
    }
}

near_merchant : Model -> Bool
near_merchant = |m| manhattan(m.px, m.py, merchant_x, merchant_y) <= 1

do_talk : Model -> Model
do_talk = |m| {
    if !near_merchant(m) {
        { ..m, notice: "Vespera (M) is not here. Stand next to her to talk/shop." }
    } else {
    npc0 = Npc.advance_to_tick(m.npc, m.total_ticks)
    ctx : Npc.WorldContext
    ctx = { tick: m.total_ticks, flags: m.quests.flags }
    match Npc.talk(npc0, ctx) {
        Err(_) => { ..m, npc: npc0, panel: Shop, notice: "Vespera nods silently." }
        Ok(res) => {
            q1 = Quest.record_event(m.quests, Talked("vespera"))
            m1 = {
                ..m,
                npc: res.state,
                quests: q1,
                panel: Shop,
                notice: "Vespera: \"${res.line.text}\"",
            }
            process_quest_rewards(m1)
        }
    }
    }
}

do_buy : Model, Str -> Model
do_buy = |m, item_id| {
    if item_id == "" {
        { ..m, notice: "Usage: buy <item_id> (see shop, next to Vespera M)." }
    } else if !near_merchant(m) {
        { ..m, notice: "Vespera (M) is not here. Stand next to her to buy." }
    } else {
    match Npc.buy_item(m.npc, item_id, 1, m.gold) {
        Err(ItemNotFound) => { ..m, notice: "Vespera does not sell ${item_id}." }
        Err(InsufficientReputation) => { ..m, notice: "Vespera wants higher reputation for ${item_id}." }
        Err(OutOfStock) => { ..m, notice: "${item_id} is sold out." }
        Err(InsufficientGold) => { ..m, notice: "Not enough gold for ${item_id}." }
        Err(_) => { ..m, notice: "Purchase failed." }
        Ok(res) => {
            match Inventory.add_item(m.inv, item_def(item_id), 1) {
                Err(BagFull) => { ..m, notice: "Bag full! Purchase rolled back." }
                Err(OverWeight) => { ..m, notice: "Too heavy! Purchase rolled back." }
                Err(DuplicateUnique) => { ..m, notice: "Already own unique ${item_id}." }
                Err(_) => { ..m, notice: "Cannot store ${item_id}." }
                Ok(inv2) => {
                    npc2 = Npc.adjust_reputation(res.state, 2)
                    {
                        ..m,
                        npc: npc2,
                        inv: inv2,
                        gold: res.remaining_gold,
                        panel: Shop,
                        notice: "Bought ${item_def(item_id).name} for ${res.total_cost.to_str()}g (+2 rep).",
                    }
                }
            }
        }
    }
    }
}

parse_slot : Str -> Try(Inventory.Slot, [BadSlot])
parse_slot = |s| match s {
    "weapon" => Ok(Weapon)
    "armor" => Ok(Armor)
    "helm" => Ok(Helm)
    "ring" => Ok(Ring)
    "trinket" => Ok(Trinket)
    "tool" => Ok(Tool)
    _ => Err(BadSlot)
}

do_equip : Model, Str -> Model
do_equip = |m, idx_str| match U64.from_str(idx_str) {
    Err(_) => { ..m, notice: "Usage: equip <bag_index>" }
    Ok(idx) => match Inventory.equip_from_bag(m.inv, idx) {
        Ok(inv2) => sync_max_hp({ ..m, inv: inv2, panel: Bag, notice: "Equipped item #${idx.to_str()}." })
        Err(InvalidIndex) => { ..m, notice: "No item at index ${idx.to_str()}." }
        Err(NotEquippable) => { ..m, notice: "Item #${idx.to_str()} cannot be equipped." }
        Err(BrokenItem) => { ..m, notice: "Item #${idx.to_str()} is broken." }
        Err(BagFull) => { ..m, notice: "Bag full; cannot swap equipped item." }
        Err(OverWeight) => { ..m, notice: "Overweight; cannot swap equipped item." }
    }
}

do_unequip : Model, Str -> Model
do_unequip = |m, slot_str| match parse_slot(slot_str) {
    Err(_) => { ..m, notice: "Slot must be weapon|armor|helm|ring|trinket|tool." }
    Ok(slot) => match Inventory.unequip(m.inv, slot) {
        Ok(inv2) => sync_max_hp({ ..m, inv: inv2, panel: Bag, notice: "Unequipped ${slot_str}." })
        Err(SlotEmpty) => { ..m, notice: "${slot_str} slot is empty." }
        Err(BagFull) => { ..m, notice: "Bag full; cannot unequip." }
        Err(OverWeight) => { ..m, notice: "Overweight; cannot unequip." }
    }
}

do_drop : Model, Str -> Model
do_drop = |m, idx_str| match U64.from_str(idx_str) {
    Err(_) => { ..m, notice: "Usage: drop <bag_index>" }
    Ok(idx) => match List.get(m.inv.bag, idx) {
        Err(_) => { ..m, notice: "No item at index ${idx.to_str()}." }
        Ok(stack) => match Inventory.remove_item(m.inv, stack.def.id, 1) {
            Ok(inv2) => { ..m, inv: inv2, panel: Bag, notice: "Dropped 1x ${stack.def.name}." }
            Err(_) => { ..m, notice: "Failed to drop item." }
        }
    }
}

do_class : Model, Str -> Model
do_class = |m, name| {
    if m.phase == "in_progress" and m.turns > 0 {
        { ..m, notice: "Change class on turn 0 or between runs." }
    } else {
        match parse_class(name) {
            Err(_) => { ..m, notice: "Classes: warden, arcanist, scout, artificer." }
            Ok(cid) => {
                rebuilt = fresh_run(m.base_seed, m.run_seed, m.run_number, cid, m.heat_level, m.ledger, m.profile, m.overlay, m.npc.reputation, m.cmd_log)
                { ..rebuilt, notice: "Class set to ${name} (${class_skill_name(cid)})." }
            }
        }
    }
}

do_heat : Model, Str -> Model
do_heat = |m, val| {
    if m.phase == "in_progress" and m.turns > 0 {
        { ..m, notice: "Set heat on turn 0 or between runs." }
    } else {
        match U64.from_str(val) {
            Err(_) => { ..m, notice: "Usage: heat <0-20>" }
            Ok(lvl) => match Progression.heat_modifiers(lvl) {
                Err(_) => { ..m, notice: "Heat must be 0..${Progression.max_ascension_level.to_str()}." }
                Ok(mods) => {
                    rebuilt = fresh_run(m.base_seed, m.run_seed, m.run_number, m.class_id, lvl, m.ledger, m.profile, m.overlay, m.npc.reputation, m.cmd_log)
                    { ..rebuilt, notice: "Ascension Heat ${lvl.to_str()} (score ${mods.score_multiplier_bps.to_str()} bps)." }
                }
            }
        }
    }
}

do_unlock : Model, Str -> Model
do_unlock = |m, id| match find_unlock(id) {
    Err(_) => { ..m, panel: Ledger, notice: "Unknown perk '${id}'. Try: iron_heart, swift_boots, gilded_ledger, arcane_well, echo_blade, soul_aegis, deep_sight." }
    Ok(def) => match Progression.purchase_unlock(m.profile, def) {
        Err(AlreadyUnlocked) => { ..m, panel: Ledger, notice: "${id} is already unlocked." }
        Err(InsufficientCurrency) => { ..m, panel: Ledger, notice: "Need ${def.cost.to_str()} shards (have ${m.profile.currency.to_str()})." }
        Err(EmptyUnlockId) => { ..m, panel: Ledger, notice: "Invalid unlock id." }
        Ok(next_prof) => {
            if m.phase == "in_progress" and m.turns == 0 {
                rebuilt = fresh_run(m.base_seed, m.run_seed, m.run_number, m.class_id, m.heat_level, m.ledger, next_prof, m.overlay, m.npc.reputation, m.cmd_log)
                { ..rebuilt, panel: Ledger, notice: "Unlocked ${id}! (${next_prof.currency.to_str()} shards left)" }
            } else {
                { ..m, profile: next_prof, panel: Ledger, notice: "Unlocked ${id}! Applies next run. (${next_prof.currency.to_str()} shards left)" }
            }
        }
    }
}

do_reset : Model -> Model
do_reset = |m| {
    logged = if m.phase == "in_progress" and m.turns > 0 {
        finalize_attempt(m, Abandoned, "Abandoned")
    } else {
        m
    }
    next_seed = Progression.next_word(logged.run_seed)
    next_num = logged.run_number + 1
    # Escalation: clearing the abyss raises the heat for the next run
    # (cap 20); a fall or abandon retries at the same heat.
    next_heat = if logged.phase == "won" and logged.heat_level < 20 { logged.heat_level + 1 } else { logged.heat_level }
    fresh = fresh_run(logged.base_seed, next_seed, next_num, logged.class_id, next_heat, logged.ledger, logged.profile, logged.overlay, logged.npc.reputation, logged.cmd_log)
    heat_note = if next_heat != logged.heat_level { "heat escalated H${logged.heat_level.to_str()} -> H${next_heat.to_str()}" } else { "${class_label(logged.class_id)} H${next_heat.to_str()} kept" }
    { ..fresh, notice: "Run #${next_num.to_str()} — ${class_label(logged.class_id)}, ${heat_note}; ledger, ghosts and shards kept. GOAL: clear F${max_floor.to_str()} (ward: 2 kills per floor, then >)." }
}

# =============================================================================
# Command Dispatch & Snapshot / Restore
# =============================================================================

split_pair : Str -> { verb : Str, arg : Str, extra : Bool }
split_pair = |raw| {
    parts = List.keep_if(Str.split_on(raw, " "), |p| p != "")
    match parts {
        [] => { verb: "", arg: "", extra: Bool.False }
        [v] => { verb: v, arg: "", extra: Bool.False }
        [v, a] => { verb: v, arg: a, extra: Bool.False }
        [v, a, ..] => { verb: v, arg: a, extra: Bool.True }
    }
}

# Commands are case-insensitive, so button labels and typed capitals
# ("Help", "W", "Class Scout") reach the same verbs as lowercase text.
lower_ascii : Str -> Str
lower_ascii = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(bytes) { Ok(out) => out, Err(_) => text }
}

# A rejected action (wall, warded stairs, missing resource/item) must not
# hand the enemies a free turn.
rejected_notice : Str -> Bool
rejected_notice = |notice|
    Str.starts_with(notice, "Wall") or Str.starts_with(notice, "Solid") or
        Str.starts_with(notice, "Defeat the floor boss") or Str.starts_with(notice, "Abyssal ward") or
        Str.starts_with(notice, "Need ") or Str.starts_with(notice, "No ") or
        Str.starts_with(notice, "Cannot use") or Str.starts_with(notice, "Usage:") or
        Str.starts_with(notice, "Already at full") or Str.starts_with(notice, "Void Bolt needs") or
        Str.contains(notice, "is not consumable")

advance_unless_rejected : Model -> Model
advance_unless_rejected = |m| if rejected_notice(m.notice) { m } else { advance_turn(m) }

advance_turn : Model -> Model
advance_turn = |m| {
    stepped = { ..m, turns: m.turns + 1, total_ticks: m.total_ticks + 1 }
    if stepped.phase != "in_progress" {
        push_frame(stepped)
    } else {
        with_npc = { ..stepped, npc: Npc.advance_to_tick(stepped.npc, stepped.total_ticks) }
        ticked = apart(with_npc, tick_enemies_and_boss)
        push_frame(ticked)
    }
}

update_core : Model, Str -> Model
update_core = |m_in, raw_line| {
    line = lower_ascii(Str.trim(Line.sanitize(raw_line)))
    cmd = split_pair(line)
    # Any command other than reset itself disarms a pending reset confirm.
    m = if cmd.verb == "reset" or cmd.verb == "restart" or cmd.verb == "new" { m_in } else { { ..m_in, confirm_reset: Bool.False } }
    arg_verbs = ["class", "heat", "unlock", "use", "equip", "unequip", "drop", "buy"]
    known_verbs = List.concat(arg_verbs, ["noop", "next", "again", "continue", "hint", "reset", "restart", "new", "inv", "i", "bag", "inventory", "map", "look", "l", "shop", "quests", "q", "ghosts", "ledger", "stats", "perks", "help", "?", "menu", "controls", "abandon", "w", "up", "north", "s", "down", "south", "a", "left", "west", "d", "right", "east", "y", "u", "b", "n", "x", "wait", "f", "skill", "z", "heal", "potion", "descend", "stairs", ">", "talk"])
    if line == "" or cmd.verb == "noop" {
        { ..m, notice: "Empty command — try 'help', 'hint', or WASD to move." }
    } else if cmd.extra {
        { ..m, notice: "ERROR: too many words: '${line}'. One verb plus at most one argument (try 'help'). Nothing changed." }
    } else if cmd.arg != "" and List.any(known_verbs, |v| v == cmd.verb) and !List.any(arg_verbs, |v| v == cmd.verb) {
        # e.g. "w junk" / "reset junk" used to silently move / wipe the run.
        { ..m, notice: "ERROR: '${cmd.verb}' takes no argument (got '${cmd.arg}'). Nothing changed." }
    } else if cmd.verb == "next" or cmd.verb == "again" or cmd.verb == "continue" {
        if m.phase != "in_progress" {
            apart(m, do_reset)
        } else {
            { ..m, notice: "Run still live — 'hint' for the next step, 'reset' abandons this run." }
        }
    } else if cmd.verb == "hint" {
        if m.phase == "in_progress" {
            debt = if m.hint_debt + 15 > 150 { 150.U64 } else { m.hint_debt + 15 }
            { ..m, panel: Map, hint_debt: debt, notice: "${hint_text(m)} (hint debt ${debt.to_str()}/150 pts, deducted from score)" }
        } else {
            { ..m, panel: Map, notice: hint_text(m) }
        }
    } else if cmd.verb == "reset" or cmd.verb == "restart" or cmd.verb == "new" {
        if m.phase == "in_progress" and m.turns > 0 and !m.confirm_reset {
            { ..m, confirm_reset: Bool.True, notice: "Reset abandons this live run (F${m.floor.to_str()}, ${score(m).to_str()} pts, no shards). Press [reset] again to confirm; any other command cancels." }
        } else {
            apart(m, do_reset)
        }
    } else if cmd.verb == "class" {
        apart(m, |x| do_class(x, cmd.arg))
    } else if cmd.verb == "heat" {
        apart(m, |x| do_heat(x, cmd.arg))
    } else if cmd.verb == "unlock" {
        apart(m, |x| do_unlock(x, cmd.arg))
    } else if cmd.verb == "inv" or cmd.verb == "i" or cmd.verb == "bag" or cmd.verb == "inventory" {
        { ..m, panel: Bag, notice: "Inventory (${Inventory.used_slots(m.inv).to_str()}/${m.inv.max_slots.to_str()} slots, ${Inventory.bag_weight(m.inv).to_str()}/${m.inv.max_weight.to_str()} wt)." }
    } else if cmd.verb == "map" or cmd.verb == "look" or cmd.verb == "l" {
        { ..m, panel: Map, notice: "Step onto the stairs to descend." }
    } else if cmd.verb == "shop" {
        { ..m, panel: Shop, notice: "Vespera's wares (rep ${m.npc.reputation.to_str()})." }
    } else if cmd.verb == "quests" or cmd.verb == "q" {
        { ..m, panel: Quests, notice: "Quest journal (${List.len(Quest.list_by_status(m.quests, Completed)).to_str()}/${List.len(m.quests.entries).to_str()} done)." }
    } else if cmd.verb == "ghosts" {
        gs = RunHistory.ghosts_on_floor(m.ledger, m.floor)
        { ..m, panel: Ghosts, notice: "${List.len(gs).to_str()} ghost(s) on F${m.floor.to_str()}." }
    } else if cmd.verb == "ledger" or cmd.verb == "stats" or cmd.verb == "perks" {
        st = RunHistory.compute_stats(m.ledger)
        { ..m, panel: Ledger, notice: "Run history: ${st.total_runs.to_str()} runs, ${st.wins.to_str()}W/${st.losses.to_str()}L, ${m.profile.currency.to_str()} shards." }
    } else if cmd.verb == "help" or cmd.verb == "?" or cmd.verb == "menu" or cmd.verb == "controls" {
        { ..m, panel: Help, notice: "Commands listed below." }
    } else if m.phase != "in_progress" {
        { ..m, notice: "Run ended (${m.phase}). Use next (same class/heat), class, heat, or unlock." }
    } else if cmd.verb == "abandon" {
        finalize_attempt(m, Abandoned, "Abandoned")
    } else if cmd.verb == "w" or cmd.verb == "up" or cmd.verb == "north" {
        advance_unless_rejected(try_step(m, 0, -1))
    } else if cmd.verb == "s" or cmd.verb == "down" or cmd.verb == "south" {
        advance_unless_rejected(try_step(m, 0, 1))
    } else if cmd.verb == "a" or cmd.verb == "left" or cmd.verb == "west" {
        advance_unless_rejected(try_step(m, -1, 0))
    } else if cmd.verb == "d" or cmd.verb == "right" or cmd.verb == "east" {
        advance_unless_rejected(try_step(m, 1, 0))
    } else if cmd.verb == "y" {
        advance_unless_rejected(try_step(m, -1, -1))
    } else if cmd.verb == "u" {
        advance_unless_rejected(try_step(m, 1, -1))
    } else if cmd.verb == "b" {
        advance_unless_rejected(try_step(m, -1, 1))
    } else if cmd.verb == "n" {
        advance_unless_rejected(try_step(m, 1, 1))
    } else if cmd.verb == "x" or cmd.verb == "wait" {
        advance_turn({ ..m, panel: Map, notice: "You wait a turn." })
    } else if cmd.verb == "f" or cmd.verb == "skill" {
        advance_unless_rejected(apart(m, use_skill))
    } else if cmd.verb == "z" {
        advance_unless_rejected(apart(m, |x| use_consumable(x, "tonic")))
    } else if cmd.verb == "use" {
        advance_unless_rejected(apart(m, |x| use_consumable(x, cmd.arg)))
    } else if cmd.verb == "heal" or cmd.verb == "potion" {
        advance_unless_rejected(apart(m, |x| use_consumable(x, "tonic")))
    } else if cmd.verb == "descend" or cmd.verb == "stairs" or cmd.verb == ">" {
        if manhattan(m.px, m.py, stairs_x, stairs_y) == 1 {
            advance_unless_rejected(try_step(m, U64.to_i64_wrap(stairs_x) - U64.to_i64_wrap(m.px), U64.to_i64_wrap(stairs_y) - U64.to_i64_wrap(m.py)))
        } else {
            { ..m, panel: Map, notice: "Stairs > at (${stairs_x.to_str()},${stairs_y.to_str()}), ${direction_text(m, stairs_x, stairs_y)} of you. Ward kills ${sat_sub(m.kills, m.kills_at_floor_start).to_str()}/2 before they open." }
        }
    } else if cmd.verb == "equip" {
        apart(m, |x| do_equip(x, cmd.arg))
    } else if cmd.verb == "unequip" {
        apart(m, |x| do_unequip(x, cmd.arg))
    } else if cmd.verb == "drop" {
        apart(m, |x| do_drop(x, cmd.arg))
    } else if cmd.verb == "talk" {
        apart(m, do_talk)
    } else if cmd.verb == "buy" {
        apart(m, |x| do_buy(x, cmd.arg))
    } else {
        { ..m, notice: "ERROR: unknown command '${cmd.verb}'. Nothing changed. Try 'help'." }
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
id_cohort_base_update = |m, _pid, raw_line| {
    clean = Str.trim(Line.sanitize(raw_line))
    if clean == "" {
        # Logged as "noop" so snapshot replay reproduces this exact state;
        # an unlogged notice would silently diverge from the snapshot.
        next = update_core(m, "noop")
        { ..next, cmd_log: List.append(next.cmd_log, "noop") }
    } else {
        next = update_core(m, clean)
        { ..next, cmd_log: List.append(next.cmd_log, clean) }
    }
}

escape_cmd : Str -> Str
escape_cmd = |s| {
    bytes = List.fold(Str.to_utf8(s), [], |out, b| {
        if b == 37 { List.concat(out, [37, 50, 53]) } # % -> %25
        else if b == 124 { List.concat(out, [37, 55, 67]) } # | -> %7C
        else if b == 10 { List.concat(out, [37, 48, 65]) } # \n -> %0A
        else { List.append(out, b) }
    })
    match Str.from_utf8(bytes) { Ok(out) => out, Err(_) => "" }
}

unescape_cmd : Str -> Str
unescape_cmd = |s| {
    bytes = Str.to_utf8(s)
    decoded = unescape_loop(bytes, 0, List.len(bytes), [])
    match Str.from_utf8(decoded) { Ok(out) => out, Err(_) => "" }
}

unescape_loop : List(U8), U64, U64, List(U8) -> List(U8)
unescape_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = List.get(bytes, idx) ?? 0
        if b == 37 and idx + 2 < len {
            b1 = List.get(bytes, idx + 1) ?? 0
            b2 = List.get(bytes, idx + 2) ?? 0
            if b1 == 50 and b2 == 53 { unescape_loop(bytes, idx + 3, len, List.append(acc, 37)) }
            else if b1 == 55 and b2 == 67 { unescape_loop(bytes, idx + 3, len, List.append(acc, 124)) }
            else if b1 == 48 and b2 == 65 { unescape_loop(bytes, idx + 3, len, List.append(acc, 10)) }
            else { unescape_loop(bytes, idx + 1, len, List.append(acc, b)) }
        } else {
            unescape_loop(bytes, idx + 1, len, List.append(acc, b))
        }
    }
}

snapshot_checksum : Str -> U64
snapshot_checksum = |text|
    List.fold(Str.to_utf8(text), 14695981039346656037.U64, |h, b| {
        x = U64.bitwise_xor(h, U8.to_u64(b))
        U64.times_wrap(x, 1099511628211.U64)
    })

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
    body = Str.join_with(List.map(m.cmd_log, escape_cmd), "|")
    payload = "${m.base_seed.to_str()}|${body}"
    tag = snapshot_checksum(payload).to_str()
    "AL1|${m.base_seed.to_str()}|${tag}|${body}"
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    if !Str.starts_with(raw, "AL1|") {
        init(0)
    } else {
        parts = Str.split_on(raw, "|")
        match parts {
            [_ver, seed_s, tag_s, ..] => {
                match (U64.from_str(seed_s), U64.from_str(tag_s)) {
                    (Ok(seed), Ok(expected_tag)) => {
                        cmds = List.drop_first(parts, 3)
                        body = Str.join_with(cmds, "|")
                        payload = "${seed_s}|${body}"
                        if snapshot_checksum(payload) != expected_tag {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, init(seed), |acc, enc| {
                                if enc == "" { acc } else { update(acc, 1, unescape_cmd(enc)) }
                            })
                            if snapshot(replayed) == raw { replayed } else { init(0) }
                        }
                    }
                    _ => init(0)
                }
            }
            _ => init(0)
        }
    }
}

# =============================================================================
# Rendering & JSON Records / Replay Overlay Export
# =============================================================================

glyph_at : Model, List(RunHistory.GhostMarker), U64, U64 -> Str
glyph_at = |m, ghosts, x, y| {
    if m.px == x and m.py == y { "@" }
    else if match m.boss { ActiveBoss(_) => x == boss_x and y == boss_y, _ => Bool.False } { "B" }
    else if List.any(m.enemies, |e| Health.is_alive(e.health) and e.x == x and e.y == y and e.elite) { "E" }
    else if List.any(m.enemies, |e| Health.is_alive(e.health) and e.x == x and e.y == y) { "e" }
    else if List.any(m.chests, |c| !c.opened and c.x == x and c.y == y) { "$" }
    else if List.any(m.shrines, |s| !s.used and s.x == x and s.y == y) { "+" }
    else if List.any(ghosts, |g| clamp_i64_to_u64(g.x) == x and clamp_i64_to_u64(g.y) == y) { "g" }
    else { tile_at(m.tiles, x, y) }
}

render_map : Model -> Str
render_map = |m| {
    ghosts = RunHistory.ghosts_on_floor(m.ledger, m.floor)
    rows = List.map_with_index(List.repeat(0, map_h), |_v, y| {
        cells = List.map_with_index(List.repeat(0, map_w), |_u, x| glyph_at(m, ghosts, x, y))
        Str.join_with(cells, "")
    })
    Str.join_with(rows, "\n")
}

render_slot : Inventory.Equipment, Inventory.Slot, Str -> Str
render_slot = |eq, slot, label| match Inventory.get_slot(eq, slot) {
    Empty => "${label}: -"
    Equipped(st) => "${label}: ${st.def.name}"
}

render_panel : Model -> Str
render_panel = |m| match m.panel {
    Map => {
        boss_line = match m.boss {
            ActiveBoss(f) => {
                p_name = match Combat.current_boss_phase(f) { Phase(p) => p.name, None => "Boss" }
                tel = match f.telegraph { Charging(t) => " | NEXT: ${t.attack_name} (${t.remaining_ticks.to_str()}t)", None => "" }
                "\nBOSS ${f.boss.name} [${p_name}] ${f.boss.health.hp.to_str()}/${f.boss.health.max_hp.to_str()} HP${tel}"
            }
            _ => ""
        }
        "${render_map(m)}${boss_line}"
    }
    Bag => {
        eq = Str.join_with([
            render_slot(m.inv.equipment, Weapon, "Wpn"),
            render_slot(m.inv.equipment, Armor, "Arm"),
            render_slot(m.inv.equipment, Helm, "Hlm"),
            render_slot(m.inv.equipment, Ring, "Rng"),
            render_slot(m.inv.equipment, Trinket, "Trk"),
            render_slot(m.inv.equipment, Tool, "Tol"),
        ], " | ")
        bag_lines = List.map_with_index(m.inv.bag, |st, idx| {
            "${idx.to_str()}: ${st.def.name} x${st.quantity.to_str()} (wt ${st.def.weight.to_str()})"
        })
        items_txt = if List.is_empty(bag_lines) { "(empty)" } else { Str.join_with(bag_lines, "\n") }
        "EQUIPPED: ${eq}\nBAG:\n${items_txt}\n(equip <idx> | unequip <slot> | use tonic/ether/ward | drop <idx>)"
    }
    Shop => {
        avail = Npc.available_vendor_items(m.npc)
        lines = List.map(avail, |it| "${it.item_id}: ${it.price.to_str()}g (stock ${it.stock.to_str()})")
        body = if List.is_empty(lines) { "(no stock)" } else { Str.join_with(lines, "\n") }
        "VESPERA [${m.npc.current_activity}] Rep ${m.npc.reputation.to_str()}\n${body}\n(talk | buy <item_id>)"
    }
    Quests => {
        lines = List.map(m.quests.entries, |q| {
            st = match q.status { Locked => "locked", Available => "open", Active => "active", Completed => "done", Failed => "fail" }
            prog = match List.get(q.objectives, 0) {
                Ok(o) => "${o.progress.to_str()}/${o.required.to_str()}"
                Err(_) => ""
            }
            "[${st}] ${q.def.title} ${prog}"
        })
        "QUESTS (XP ${m.quests.total_xp.to_str()}, Flags: ${Str.join_with(m.quests.flags, ",")})\n${Str.join_with(lines, "\n")}"
    }
    Ghosts => {
        gs = RunHistory.ghosts_on_floor(m.ledger, m.floor)
        if List.is_empty(gs) {
            "No death ghosts on F${m.floor.to_str()} yet."
        } else {
            lines = List.map(gs, |g| "g #${g.attempt.to_str()} (${g.x.to_str()},${g.y.to_str()}) fell to ${g.death_cause}")
            "GHOSTS ON F${m.floor.to_str()}:\n${Str.join_with(lines, "\n")}"
        }
    }
    Ledger => {
        st = RunHistory.compute_stats(m.ledger)
        perks = if List.is_empty(m.profile.unlocked_perks) and List.is_empty(m.profile.unlocked_relics) {
            "none"
        } else {
            Str.join_with(List.concat(m.profile.unlocked_perks, m.profile.unlocked_relics), ", ")
        }
        "RUN HISTORY: ${st.total_runs.to_str()} runs (${st.wins.to_str()}W/${st.losses.to_str()}L/${st.abandoned.to_str()}A) Streak ${st.current_streak.to_str()}/${st.best_streak.to_str()} Deep F${st.deepest_floor.to_str()} Best ${st.best_score.to_str()} Nemesis: ${st.top_nemesis}\nSHARDS: ${m.profile.currency.to_str()} | Max Heat: ${m.profile.max_ascension.to_str()} | Unlocks: ${perks}\nCatalog: iron_heart(40) swift_boots(50) gilded_ledger(60) arcane_well(60) echo_blade(80) soul_aegis(80) deep_sight(100)"
    }
    Help =>
        "Goal: clear F10. Each floor: slay 2 (ward), beat any boss B, step on > (or descend beside it).\nWASD/arrows move & bump-attack, y/u/b/n diagonals | x/wait | f/skill | z/heal tonic | use ether/ward\nclass warden|arcanist|scout|artificer | heat 0..20 | unlock <perk> (turn 0 / between runs)\ninv/bag | equip <idx> | unequip <slot> | drop <idx> | talk | shop | buy <id> (beside M)\nquests/q | ghosts | ledger/stats/perks | hint | abandon | next (after run) | reset\nhint costs 15 pts of score debt (cap 150). Reset mid-run asks twice. Clearing raises heat +1 on next. Finished runs grade S-F.\nCommands are case-insensitive; walls/warded stairs/missing items cost no turn."
}

direction_text : Model, U64, U64 -> Str
direction_text = |m, tx, ty| {
    ns = if ty < m.py { "north" } else if ty > m.py { "south" } else { "" }
    ew = if tx < m.px { "west" } else if tx > m.px { "east" } else { "" }
    if ns != "" and ew != "" { "${ns}-${ew}" } else if ns != "" { ns } else if ew != "" { ew } else { "here" }
}

nearest_foe : Model -> { name : Str, x : U64, y : U64, dist : U64 }
nearest_foe = |m|
    List.fold(m.enemies, { name: "", x: m.px, y: m.py, dist: 999.U64 }, |best, e| {
        d = manhattan(e.x, e.y, m.px, m.py)
        if Health.is_alive(e.health) and d < best.dist { { name: e.name, x: e.x, y: e.y, dist: d } } else { best }
    })

hint_text : Model -> Str
hint_text = |m| {
    ward = sat_sub(m.kills, m.kills_at_floor_start)
    foe = nearest_foe(m)
    if m.phase != "in_progress" {
        "Hint: run over — 'next' starts again as ${class_label(m.class_id)} H${m.heat_level.to_str()}; 'ledger' shows shards, 'unlock <perk>' spends them."
    } else if m.health.hp * 4 <= m.health.max_hp and Inventory.count_by_id(m.inv, "tonic") > 0 {
        "Hint: HP is critical — 'z' drinks a tonic now, or retreat toward the shrine + at (5,8)."
    } else {
        match m.boss {
            ActiveBoss(f) =>
                "Hint: boss ${f.boss.name} at ${Combat.boss_hp_pct(f).to_str()}% HP — bump B or 'skill' within 3; > stays sealed until it falls (enrage tick ${f.enrage_tick.to_str()}, now ${f.tick.to_str()})."
            _ =>
                if ward < 2 and foe.dist != 999 {
                    "Hint: ward needs ${sat_sub(2, ward).to_str()} more kill(s) on F${m.floor.to_str()} — nearest foe ${foe.name}, ${foe.dist.to_str()} tile(s) ${direction_text(m, foe.x, foe.y)}; bump it or 'skill' within 2."
                } else {
                    "Hint: ward open — head ${direction_text(m, stairs_x, stairs_y)} to stairs > at (${stairs_x.to_str()},${stairs_y.to_str()}) or type 'descend' beside them; Vespera M (4,2) sells tonics."
                }
        }
    }
}

danger_line : Model -> Str
danger_line = |m| {
    foe = nearest_foe(m)
    poisoned = List.any(m.health.effects, |e| match e.kind { Poison => Bool.True, _ => Bool.False })
    if m.phase != "in_progress" {
        "Run over (${m.phase}) — [next] retries as ${class_label(m.class_id)} H${m.heat_level.to_str()}, or change class/heat/unlock first."
    } else {
        match m.boss {
            ActiveBoss(f) =>
                match f.telegraph {
                    Charging(t) => "DANGER: ${t.attack_name} lands in ${t.remaining_ticks.to_str()} turn(s) — heal, ward, or finish ${f.boss.name} (${Combat.boss_hp_pct(f).to_str()}% HP)!"
                    None => "DANGER: boss ${f.boss.name} ${Combat.boss_hp_pct(f).to_str()}% HP, enrage at tick ${f.enrage_tick.to_str()} (now ${f.tick.to_str()})."
                }
            _ =>
                if poisoned {
                    "DANGER: poisoned — HP ${m.health.hp.to_str()}/${m.health.max_hp.to_str()}; tonic (z) or shrine + before it ticks you down."
                } else if foe.dist <= 1 {
                    "DANGER: ${foe.name} is adjacent and will strike — bump to attack, 'skill', or step away."
                } else if foe.dist <= 3 {
                    "DANGER: ${foe.name} ${foe.dist.to_str()} tile(s) ${direction_text(m, foe.x, foe.y)} and closing."
                } else if foe.dist == 999 {
                    "DANGER: no foes left on F${m.floor.to_str()} — the way to > is clear."
                } else {
                    "DANGER: nearest foe ${foe.name} ${foe.dist.to_str()} tiles away."
                }
        }
    }
}

view : Model -> Str
view = |m| {
    header = "ABYSS LEDGER  F${m.floor.to_str()}/${max_floor.to_str()} (${m.biome})  ${class_label(m.class_id)}  H${m.heat_level.to_str()}  Run#${m.run_number.to_str()}"
    vitals = "HP ${m.health.hp.to_str()}/${m.health.max_hp.to_str()}  SHD ${m.health.shield.to_str()}  MP ${m.health.mana.to_str()}  ST ${m.health.stamina.to_str()}  ATK ${effective_attack(m).to_str()}  DEF ${effective_defense(m).to_str()}  G ${m.gold.to_str()}  Pts ${score(m).to_str()}"
    body = render_panel(m)
    goal = "GOAL: descend to F${max_floor.to_str()} and clear it · ward kills ${sat_sub(m.kills, m.kills_at_floor_start).to_str()}/2 · stairs > at (${stairs_x.to_str()},${stairs_y.to_str()})${if m.health.hp * 4 <= m.health.max_hp and m.phase == "in_progress" { " · LOW HP — [z] tonic or retreat" } else { "" }}${if m.hint_debt > 0 { " · hint debt ${m.hint_debt.to_str()}" } else { "" }}${if m.phase != "in_progress" { " · GRADE ${grade_for(m.phase, m.floor, score(m))} (${score(m).to_str()} pts)" } else { "" }}"
    # Verbatim state-aware buttons: only commands valid right now, spelled
    # exactly as the text box / Quake terminal accepts them.
    footer = if m.phase != "in_progress" {
        "Buttons: [next] [ledger] [quests] [help] [reset]"
    } else {
        tonic_btn = if Inventory.count_by_id(m.inv, "tonic") > 0 and m.health.hp < m.health.max_hp { " [z]" } else { "" }
        stairs_btn = if manhattan(m.px, m.py, stairs_x, stairs_y) == 1 { " [descend]" } else { "" }
        talk_btn = if near_merchant(m) { " [talk] [shop]" } else { "" }
        setup_row = if m.turns == 0 { "\nButtons: [class warden] [class arcanist] [class scout] [class artificer] [heat 0] [heat 5] [heat 10]" } else { "" }
        "Buttons: [w] [a] [s] [d] [y] [u] [b] [n] [skill] [wait]${tonic_btn}${stairs_btn}${talk_btn} [inv] [hint] [help] [reset]${setup_row}"
    }
    "${header}\n${vitals}\n${goal}\n${danger_line(m)}\n${body}\n${m.notice}\n${footer}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

overlay_for_records : Model -> Overlay.Timeline
overlay_for_records = |m|
    if m.phase == "in_progress" {
        live : Overlay.Attempt
        live = {
            attempt_id: "live-${m.run_number.to_str()}",
            player_id: "p1",
            label: "Run #${m.run_number.to_str()} (${class_label(m.class_id)})",
            seed: m.run_seed,
            frames: m.run_frames,
            outcome: Cleared,
        }
        Overlay.add_attempt(m.overlay, live)
    } else {
        m.overlay
    }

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
    st = RunHistory.compute_stats(m.ledger)
    ghosts = RunHistory.ghosts_on_floor(m.ledger, m.floor)
    ghosts_json = Str.join_with(List.map(ghosts, RunHistory.encode_ghost_json), ",")
    mods = get_heat_mods(m.heat_level)
    summary = "Abyss Ledger ${m.phase}, ${class_label(m.class_id)}, floor ${m.floor.to_str()}, heat ${m.heat_level.to_str()}, ${pts} pts"
    app_result = "{\"app_id\":\"abyss-ledger\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    boss_active = match m.boss { ActiveBoss(_) => "true", _ => "false" }
    boss_phase = match m.boss { ActiveBoss(f) => f.current_phase.to_str(), _ => "0" }
    Str.join_with([
        "{\"humans\":1",
        "\"seat\":1",
        "\"cpu\":false",
        "\"class\":\"${class_label(m.class_id)}\"",
        "\"heat\":${m.heat_level.to_str()}",
        "\"floor\":${m.floor.to_str()}",
        "\"biome\":\"${m.biome}\"",
        "\"turns\":${m.turns.to_str()}",
        "\"hp\":${m.health.hp.to_str()}",
        "\"max_hp\":${m.health.max_hp.to_str()}",
        "\"shield\":${m.health.shield.to_str()}",
        "\"mana\":${m.health.mana.to_str()}",
        "\"stamina\":${m.health.stamina.to_str()}",
        "\"gold\":${m.gold.to_str()}",
        "\"xp\":${m.xp.to_str()}",
        "\"shards\":${m.profile.currency.to_str()}",
        "\"score\":${pts}",
        "\"grade\":\"${grade_for(m.phase, m.floor, score(m))}\"",
        "\"hint_debt\":${m.hint_debt.to_str()}",
        "\"phase\":\"${m.phase}\"",
        "\"boss_active\":${boss_active}",
        "\"boss_phase\":${boss_phase}",
        "\"app_result\":${app_result}",
        "\"history\":${RunHistory.encode_ledger_json(m.ledger)}",
        "\"ghosts\":[${ghosts_json}]",
        "\"stats\":${RunHistory.encode_stats_json(st)}",
        "\"profile\":${Progression.encode_profile_json(m.profile)}",
        "\"heat_mods\":${Progression.encode_heat_json(mods)}",
        "\"overlay\":${Overlay.encode_json(overlay_for_records(m))}}",
    ], ",")
}

# =============================================================================
# Tests (Oracles verify invariants across every subsystem)
# =============================================================================

run_cmds : Model, List(Str) -> Model
run_cmds = |m0, cmds| List.fold(cmds, m0, |m, c| update(m, 1, c))

# Oracle: deterministic init, all 4 classes selectable with distinct starting gear/stats.
expect {
    a = init(42)
    b = init(42)
    arc = update(a, 1, "class arcanist")
    sct = update(a, 1, "class scout")
    art = update(a, 1, "class artificer")
    a == b and
        a.class_id == Warden and
        arc.class_id == Arcanist and
        sct.class_id == Scout and
        art.class_id == Artificer and
        arc.health.max_mana > a.health.max_mana and
        sct.base_speed > a.base_speed and
        art.gold > a.gold
}

# Oracle: heat scaling 0..20 via Progression applies multipliers and rejects >20.
expect {
    m0 = init(101)
    h10 = update(m0, 1, "heat 10")
    hbad = update(m0, 1, "heat 25")
    h10.heat_level == 10 and
        hbad.heat_level == 0 and
        score(h10) >= score(m0) and
        Str.contains(records(h10), "\"score_multiplier_bps\":25000")
}

# Oracle: browsing a panel and returning to the map never consumes a turn.
expect {
    before = init(77)
    after = run_cmds(before, ["shop", "map"])
    Str.contains(view(after), "@") and after.total_ticks == before.total_ticks and after.px == before.px and after.py == before.py
}

# Oracle: map invariants — solid border, player @, stairs >, merchant M, shrine +, enemies present.
expect {
    m = init(77)
    shown = view(m)
    tile_at(m.tiles, 0, 0) == "#" and
        tile_at(m.tiles, map_w - 1, map_h - 1) == "#" and
        tile_at(m.tiles, stairs_x, stairs_y) == ">" and
        tile_at(m.tiles, merchant_x, merchant_y) == "M" and
        List.len(m.enemies) >= 3 and
        Str.contains(shown, "@") and
        Str.contains(shown, ">") and
        Str.contains(shown, "M")
}

# Oracle: Inventory equip/unequip/drop round-trips and updates effective stats & max HP.
expect {
    m0 = init(99)
    atk_eq = effective_attack(m0)
    m1 = update(m0, 1, "unequip weapon")
    atk_un = effective_attack(m1)
    m2 = update(m1, 1, "equip 2")
    atk_eq > atk_un and
        effective_attack(m2) == atk_eq and
        Inventory.invariants_hold(m2.inv)
}

# Oracle: NPC talk advances quest objective and grants reputation/gold; buying deducts gold & adds item.
expect {
    m0 = { ..init(55), px: merchant_x, py: merchant_y - 1 }
    m1 = update(m0, 1, "talk")
    m2 = update(m1, 1, "buy tonic")
    m1.npc.talked_count == 1 and
        m1.npc.reputation == 10 and
        m1.gold == 55 and
        Inventory.count_by_id(m2.inv, "tonic") == 3 and
        m2.gold == 30 and
        m2.npc.reputation == 12
}

# Oracle: multi-phase boss spawns on floor 5 and transitions phases & drops loot when defeated.
expect {
    m0 = init(42)
    f5 = populate_floor(m0, 5)
    match f5.boss {
        ActiveBoss(fight) => {
            List.len(fight.phases) == 3 and
                fight.current_phase == 1 and
                {
                    # Hit boss hard enough to cross phase threshold.
                    boosted = { ..f5, base_attack: 60 }
                    hit1 = attack_boss(boosted, 100, Bool.False)
                    match hit1.boss {
                        ActiveBoss(f2) => f2.current_phase >= 2
                        DefeatedBoss => Bool.True
                        NoBoss => Bool.False
                    }
                }
        }
        _ => Bool.False
    }
}

# Oracle: persistent RunHistory records deaths, spawns ghost 'g' on exact death floor/coords,
# preserves stats/nemesis/streaks across reset, and awards shards for meta-progression unlocks.
expect {
    m0 = init(7)
    moved = { ..run_cmds(m0, ["d", "d", "s", "s"]), kills: 2 }
    dead = finalize_attempt(moved, Failed, "Crypt Rat")
    next_run = do_reset(dead)
    ghosts_f1 = RunHistory.ghosts_on_floor(next_run.ledger, 1)
    st = RunHistory.compute_stats(next_run.ledger)
    # Give enough shards and unlock a perk via Progression.purchase_unlock.
    funded = { ..next_run, profile: Progression.earn_currency(next_run.profile, 50) }
    unlocked = update(funded, 1, "unlock iron_heart")
    dead.phase == "lost" and
        List.len(ghosts_f1) == 1 and
        st.losses == 1 and
        st.top_nemesis == "Crypt Rat" and
        next_run.profile.currency > 0 and
        Progression.is_unlocked(unlocked.profile, Perk, "iron_heart") and
        Str.contains(render_map(next_run), "g")
}

# Oracle: records JSON exports app_result, history, ghosts, stats, profile, heat_mods, and overlay schema.
expect {
    m0 = init(123)
    m1 = finalize_attempt(run_cmds(m0, ["d", "d"]), Failed, "Bone Acolyte")
    m2 = do_reset(m1)
    rec = records(m2)
    Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"app_id\":\"abyss-ledger\"") and
        Str.contains(rec, "\"history\"") and
        Str.contains(rec, "\"ghosts\"") and
        Str.contains(rec, "\"stats\"") and
        Str.contains(rec, "\"overlay\"") and
        Str.contains(rec, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "Bone Acolyte")
}

# Oracle: full snapshot/restore round-trip matches exact state and rejects tampered/garbage strings.
expect {
    m0 = init(2026)
    m1 = run_cmds(m0, ["class scout", "heat 2", "d", "s", "talk", "buy tonic", "f", "x", "inv", "abandon", "reset", "d"])
    snap = snapshot(m1)
    restored = restore(snap)
    restored == m1 and
        restore("${snap}x") == init(0) and
        restore("garbage") == init(0) and
        Str.starts_with(wants(m1), "{") and
        layout(m1, 80, 24) == view(m1)
}

# Quarter fixes: shop needs the merchant, abandon pays no shards, stairs are
# warded until 2 floor kills, magic skills hit the boss with magic.
expect {
    m0 = init(55)
    far_buy = update(m0, 1, "buy tonic")
    far_buy.gold == m0.gold and Inventory.count_by_id(far_buy.inv, "tonic") == Inventory.count_by_id(m0.inv, "tonic") and
        Str.contains(update(m0, 1, "talk").notice, "not here")
}
expect {
    m0 = { ..init(7), floor: 4 }
    abandoned = finalize_attempt(m0, Abandoned, "Abandoned")
    abandoned.profile.currency == m0.profile.currency and abandoned.phase == "abandoned"
}
expect {
    m0 = { ..init(7), px: stairs_x - 1, py: stairs_y }
    blocked = update(m0, 1, "d")
    blocked.floor == 1 and Str.contains(blocked.notice, "ward")
}

# Lane RF: diagonals move, goal/ward line and button row declared in view.
expect {
    m0 = init(77)
    diag = update(m0, 1, "n")
    Str.contains(view(m0), "[skill]") and Str.contains(view(m0), "GOAL: descend") and Str.contains(view(m0), "Buttons: [w]") and !Str.contains(view(m0), "[next]") and
        Str.contains(view(m0), "ward kills") and
        (diag.px != m0.px or diag.py != m0.py or diag.total_ticks != m0.total_ticks)
}

# Win played to completion: ward satisfied on F10, step on > seals the
# abyss, then next restarts preserving class/heat/ledger.
expect {
    m0 = { ..init(42), class_id: Scout, heat_level: 3, floor: 10, kills: 2, kills_at_floor_start: 0, px: stairs_x - 1, py: stairs_y, boss: NoBoss }
    won = update(m0, 1, "d")
    again = update(won, 1, "next")
    won.phase == "won" and Str.contains(won.notice, "next") and
        Str.contains(view(won), "Run over") and
        again.phase == "in_progress" and again.floor == 1 and
        again.class_id == Scout and again.heat_level == 4 and
        RunHistory.compute_stats(again.ledger).wins == 1 and
        Str.contains(won.notice, "Grade ") and
        Str.contains(again.notice, "heat escalated H3 -> H4")
}

# Lose played to completion: poison ticks the last HP away on wait, then
# next retries with the same setup; a no-progress F1 fall pays no shards.
expect {
    m0 = init(7)
    poisoned = match Health.add_effect({ ..m0.health, hp: 1, shield: 0 }, { kind: Poison, magnitude: 5, remaining_ticks: 2 }) {
        Ok(h) => h
        Err(_) => m0.health
    }
    dead = update({ ..m0, health: poisoned }, 1, "wait")
    again = update(dead, 1, "next")
    dead.phase == "lost" and dead.profile.currency == m0.profile.currency and
        again.phase == "in_progress" and again.floor == 1 and
        again.class_id == m0.class_id and again.heat_level == m0.heat_level and
        Str.contains(view(dead), "[next]")
}

# Rejected input is explained and free; case, hint, descend and empty
# input all behave (empty is snapshot-safe via the logged noop).
expect {
    m0 = init(77)
    wall = update(m0, 1, "w")
    capped = update(m0, 1, "HELP")
    extra = update(m0, 1, "d junk extra")
    empty = update(m0, 1, "")
    hinted = update(m0, 1, "hint")
    far_stairs = update(m0, 1, "descend")
    full_tonic = update({ ..m0, health: { ..m0.health, hp: m0.health.max_hp } }, 1, "z")
    live_next = update(m0, 1, "next")
    wall.turns == m0.turns and Str.contains(wall.notice, "Wall") and
        capped.panel == Help and
        extra.turns == m0.turns and extra.px == m0.px and Str.contains(extra.notice, "ERROR: too many words") and
        Str.contains(empty.notice, "Empty command") and restore(snapshot(empty)) == empty and
        Str.contains(hinted.notice, "Hint:") and hinted.turns == m0.turns and
        Str.contains(far_stairs.notice, "Stairs >") and far_stairs.turns == m0.turns and
        full_tonic.turns == m0.turns and
            Inventory.count_by_id(full_tonic.inv, "tonic") == Inventory.count_by_id(m0.inv, "tonic") and
        live_next.phase == "in_progress" and Str.contains(live_next.notice, "still live") and
        Str.contains(view(m0), "DANGER:") and Str.contains(view(m0), "[hint]")
}

# Lane YL: hint debt (capped, never free), loud junk rejection with zero
# state change, two-press reset, state-aware Buttons, grades, escalation cap.
expect {
    m0 = init(77)
    h1 = update(m0, 1, "hint")
    h_many = run_cmds(m0, List.repeat("hint", 20))
    junk_move = update(m0, 1, "w junk")
    junk_reset = update(m0, 1, "reset junk")
    unknown = update(m0, 1, "frobnicate")
    h1.hint_debt == 15 and h1.turns == m0.turns and
        h_many.hint_debt == 150 and
        junk_move.px == m0.px and junk_move.turns == m0.turns and Str.contains(junk_move.notice, "ERROR:") and
        junk_reset.run_number == m0.run_number and Str.contains(junk_reset.notice, "ERROR:") and
        unknown.turns == m0.turns and Str.contains(unknown.notice, "ERROR: unknown") and
        Str.contains(view(m0), "Buttons: [class warden]") and
        wants(m0) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
}
expect {
    m0 = update(init(77), 1, "d")
    armed = update(m0, 1, "reset")
    disarmed = update(armed, 1, "hint")
    rearmed = update(disarmed, 1, "reset")
    done = update(rearmed, 1, "reset")
    m0.turns == 1 and armed.phase == "in_progress" and armed.run_number == m0.run_number and
        Str.contains(armed.notice, "again to confirm") and
        !disarmed.confirm_reset and
        done.phase == "in_progress" and done.run_number == m0.run_number + 1 and
        RunHistory.compute_stats(done.ledger).abandoned == 1 and
        restore(snapshot(done)) == done
}
expect {
    rich_win = finalize_attempt({ ..init(42), floor: 10, kills: 40, gold: 600, xp: 400, bounty: 300 }, Cleared, "")
    early_fall = finalize_attempt(init(7), Failed, "Crypt Rat")
    capped = update({ ..init(42), phase: "won", heat_level: 20 }, 1, "next")
    Str.contains(rich_win.notice, "Grade S") and
        Str.contains(early_fall.notice, "Grade F") and
        Str.contains(view(rich_win), "GRADE S") and
        Str.contains(view(rich_win), "Buttons: [next]") and
        capped.heat_level == 20 and capped.phase == "in_progress"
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
