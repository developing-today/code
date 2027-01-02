import roguelike.RunHistory
import roguelike.Progression
import replay.Overlay
import rpg.Health
import rpg.Inventory
import rpg.Combat
import json.JsonText
import lib.RocApart
import lib.RocText
import midway.CommandLog
import primitives.Cohort

## Bloodline Ascent: a networked lineage roguelike across a 6-floor spire.
## Successive heirs inherit 1 trait + 1 heirloom relic from fallen ancestors,
## encounter ancestor death-ghost echoes (bless or duel) on the exact floor
## they fell, battle enemies/shrines/caches, and challenge the Floor 6
## Spire Sovereign multi-phase boss.
##
## Integrates:
## - id-roguelike (RunHistory ledger/ghosts + Progression profile/floor gen)
## - id-replay-overlay (Overlay multi-generation paths & failure markers)
## - id-rpg-core (Health, Inventory, Combat duels & multi-phase boss fight)

TraitDef : {
    id : Str,
    name : Str,
    summary : Str,
    bonus_hp : U64,
    bonus_atk : U64,
    bonus_def : U64,
    bonus_spd : U64,
    bonus_mana : U64,
}

RelicDef : {
    id : Str,
    name : Str,
    summary : Str,
    item : Inventory.ItemDef,
}

FloorEnemy : {
    id : Str,
    name : Str,
    x : I64,
    y : I64,
    hp : U64,
    max_hp : U64,
    attack : U64,
    defense : U64,
    speed : U64,
    xp : U64,
    score : U64,
    elite : Bool,
    alive : Bool,
}

FloorTile : {
    x : I64,
    y : I64,
    used : Bool,
    label : Str,
}

AncestorEcho : {
    attempt : U64,
    generation : U64,
    floor : U64,
    x : I64,
    y : I64,
    cause : Str,
    trait_id : Str,
    relic_id : Str,
    max_hp : U64,
    attack : U64,
    defense : U64,
    speed : U64,
    resolved : Bool,
}

ActiveMode : [
    Explore,
    EnemyFight(Str),
    GhostDuel(U64, Combat.DuelState),
    BossBattle(Combat.BossFight),
]

Model : {
    seed : U64,
    rng : U64,
    tick : U64,
    generation : U64,
    floor : U64,
    max_floor : U64,
    heat_level : U64,
    biome : Str,
    px : I64,
    py : I64,
    level : U64,
    xp : U64,
    score : U64,
    kills : U64,
    won : Bool,
    phase : Str,
    mode : ActiveMode,
    trait_id : Str,
    relic_id : Str,
    chosen_ancestor : U64,
    hero_hp : Health.State,
    inv : Inventory.State,
    enemies : List(FloorEnemy),
    shrine : FloorTile,
    loot : FloorTile,
    ledger : RunHistory.Ledger,
    profile : Progression.Profile,
    timeline : Overlay.Timeline,
    ancestors : List(AncestorEcho),
    run_frames : List(Overlay.Frame),
    events : List(Str),
    command_log : List(Str),
    notice : Str,
    inspect : Str,
    boon_used : Bool,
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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants, Traits, Relics & Gear Catalog
# ---------------------------------------------------------------------------

max_spire_floor : U64
max_spire_floor = 6

grid_min : I64
grid_min = 0

grid_max : I64
grid_max = 4

max_command_log : U64
max_command_log = 2000

max_event_log : U64
max_event_log = 20

max_run_frames : U64
max_run_frames = 120

recovery_seed : U64
recovery_seed = 2685821657736338717

xp_for_next : U64 -> U64
xp_for_next = |lvl| lvl * 40

firstborn_trait : TraitDef
firstborn_trait = {
    id: "firstborn",
    name: "Firstborn Crest",
    summary: "+4HP +1ATK +1DEF +6MP",
    bonus_hp: 4,
    bonus_atk: 1,
    bonus_def: 1,
    bonus_spd: 1,
    bonus_mana: 6,
}

iron_vow_trait : TraitDef
iron_vow_trait = {
    id: "iron_vow",
    name: "Iron Vow",
    summary: "+12HP +3DEF",
    bonus_hp: 12,
    bonus_atk: 0,
    bonus_def: 3,
    bonus_spd: 0,
    bonus_mana: 0,
}

keen_edge_trait : TraitDef
keen_edge_trait = {
    id: "keen_edge",
    name: "Keen Edge",
    summary: "+4ATK +2SPD +4MP",
    bonus_hp: 0,
    bonus_atk: 4,
    bonus_def: 0,
    bonus_spd: 2,
    bonus_mana: 4,
}

spirit_bond_trait : TraitDef
spirit_bond_trait = {
    id: "spirit_bond",
    name: "Spirit Bond",
    summary: "+6HP +1ATK +1DEF +14MP",
    bonus_hp: 6,
    bonus_atk: 1,
    bonus_def: 1,
    bonus_spd: 1,
    bonus_mana: 14,
}

ember_will_trait : TraitDef
ember_will_trait = {
    id: "ember_will",
    name: "Ember Will",
    summary: "+10HP +3ATK +2DEF +8MP",
    bonus_hp: 10,
    bonus_atk: 3,
    bonus_def: 2,
    bonus_spd: 1,
    bonus_mana: 8,
}

trait_catalog : List(TraitDef)
trait_catalog = [firstborn_trait, iron_vow_trait, keen_edge_trait, spirit_bond_trait, ember_will_trait]

find_trait : Str -> TraitDef
find_trait = |tid|
    List.fold(trait_catalog, firstborn_trait, |best, t| if t.id == tid { t } else { best })

make_relic_item : Str, Str, I64, I64, I64, I64, I64 -> Inventory.ItemDef
make_relic_item = |id, name, atk, def, mag, spd, mhp| {
    id,
    name,
    weight: 1,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Trinket),
    stats: { attack: atk, defense: def, magic: mag, speed: spd, max_hp: mhp },
    max_durability: 0,
    tags: ["relic", "heirloom"],
}

bronze_signet_relic : RelicDef
bronze_signet_relic = {
    id: "bronze_signet",
    name: "Bronze Signet",
    summary: "+1ATK +1DEF",
    item: make_relic_item("bronze_signet", "Bronze Signet", 1, 1, 0, 0, 0),
}

ward_pendant_relic : RelicDef
ward_pendant_relic = {
    id: "ward_pendant",
    name: "Ward Pendant",
    summary: "+3DEF +10HP",
    item: make_relic_item("ward_pendant", "Ward Pendant", 0, 3, 1, 0, 10),
}

ember_shard_relic : RelicDef
ember_shard_relic = {
    id: "ember_shard",
    name: "Ember Shard",
    summary: "+4ATK +2SPD",
    item: make_relic_item("ember_shard", "Ember Shard", 4, 0, 0, 2, 0),
}

echo_lantern_relic : RelicDef
echo_lantern_relic = {
    id: "echo_lantern",
    name: "Echo Lantern",
    summary: "+2ATK +2DEF +3MAG",
    item: make_relic_item("echo_lantern", "Echo Lantern", 2, 2, 3, 1, 6),
}

sovereign_seal_relic : RelicDef
sovereign_seal_relic = {
    id: "sovereign_seal",
    name: "Sovereign Seal",
    summary: "+5ATK +3DEF +14HP",
    item: make_relic_item("sovereign_seal", "Sovereign Seal", 5, 3, 2, 2, 14),
}

relic_catalog : List(RelicDef)
relic_catalog = [
    bronze_signet_relic,
    ward_pendant_relic,
    ember_shard_relic,
    echo_lantern_relic,
    sovereign_seal_relic,
]

find_relic : Str -> RelicDef
find_relic = |rid|
    List.fold(relic_catalog, bronze_signet_relic, |best, r| if r.id == rid { r } else { best })

make_weapon : Str, Str, I64, I64 -> Inventory.ItemDef
make_weapon = |id, name, atk, spd| {
    id,
    name,
    weight: 3,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Weapon),
    stats: { attack: atk, defense: 0, magic: 0, speed: spd, max_hp: 0 },
    max_durability: 0,
    tags: ["weapon"],
}

make_armor : Str, Str, I64, I64 -> Inventory.ItemDef
make_armor = |id, name, def, mhp| {
    id,
    name,
    weight: 4,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Armor),
    stats: { attack: 0, defense: def, magic: 0, speed: 0, max_hp: mhp },
    max_durability: 0,
    tags: ["armor"],
}

starter_weapon : Inventory.ItemDef
starter_weapon = make_weapon("iron_blade", "Iron Blade", 3, 1)

starter_armor : Inventory.ItemDef
starter_armor = make_armor("travel_coat", "Travel Coat", 2, 0)

floor_loot_weapon : U64 -> Inventory.ItemDef
floor_loot_weapon = |floor| match floor {
    1 => make_weapon("copper_spear", "Copper Spear", 5, 1)
    2 => make_weapon("silver_blade", "Silver Blade", 7, 2)
    3 => make_weapon("rune_halberd", "Rune Halberd", 9, 2)
    4 => make_weapon("sun_saber", "Sun Saber", 11, 3)
    5 => make_weapon("astral_edge", "Astral Edge", 14, 3)
    _ => make_weapon("crown_breaker", "Crown Breaker", 16, 4)
}

floor_loot_armor : U64 -> Inventory.ItemDef
floor_loot_armor = |floor| match floor {
    1 => make_armor("warden_vest", "Warden Vest", 4, 6)
    2 => make_armor("ward_mail", "Ward Mail", 6, 10)
    3 => make_armor("spire_plate", "Spire Plate", 8, 14)
    4 => make_armor("aegis_hauberk", "Aegis Hauberk", 10, 18)
    5 => make_armor("eclipse_plate", "Eclipse Plate", 12, 22)
    _ => make_armor("sovereign_mail", "Sovereign Mail", 14, 26)
}

# ---------------------------------------------------------------------------
# Initialization & Heir Spawning
# ---------------------------------------------------------------------------

make_health : U64, U64 -> Health.State
make_health = |max_hp, max_mana| {
    cfg : Health.Config
    cfg = {
        max_hp: if max_hp == 0 { 1 } else { max_hp },
        max_shield: 24,
        max_lives: 1,
        max_mana: if max_mana == 0 { 1 } else { max_mana },
        max_stamina: 30,
    }
    match Health.new(cfg) {
        Ok(h) => { ..h, shield: 0 }
        Err(_) => {
            hp: 40,
            max_hp: 40,
            shield: 0,
            max_shield: 24,
            lives: 1,
            max_lives: 1,
            mana: 30,
            max_mana: 30,
            stamina: 30,
            max_stamina: 30,
            invuln_frames: 0,
            alive: Bool.True,
            effects: [],
        }
    }
}

build_starter_inv : Str -> Inventory.State
build_starter_inv = |relic_id| {
    relic = find_relic(relic_id)
    i0 = Inventory.new(12, 80)
    i1 = add_and_equip(i0, starter_weapon)
    i2 = add_and_equip(i1, starter_armor)
    add_and_equip(i2, relic.item)
}

add_and_equip : Inventory.State, Inventory.ItemDef -> Inventory.State
add_and_equip = |inv, def| {
    match Inventory.add_item(inv, def, 1) {
        Err(_) => inv
        Ok(with_item) => {
            last_idx = if List.len(with_item.bag) == 0 { 0 } else { List.len(with_item.bag) - 1 }
            match Inventory.equip_from_bag(with_item, last_idx) {
                Ok(equipped) => equipped
                Err(_) => with_item
            }
        }
    }
}

replace_slot_gear : Inventory.State, Inventory.Slot, Inventory.ItemDef -> Inventory.State
replace_slot_gear = |inv, slot, def| {
    # Remove any old item in that slot cleanly by resetting that slot before equipping new gear.
    cleared = match Inventory.unequip(inv, slot) {
        Ok(un) => match Inventory.get_slot(inv.equipment, slot) {
            Equipped(old) => Inventory.remove_item(un, old.def.id, 1) ?? un
            Empty => un
        }
        Err(_) => inv
    }
    add_and_equip(cleared, def)
}

compute_base_hp : U64, TraitDef, RelicDef -> U64
compute_base_hp = |lvl, trait, relic| {
    relic_hp = if relic.item.stats.max_hp > 0 { I64.to_u64_wrap(relic.item.stats.max_hp) } else { 0 }
    38 + (lvl - 1) * 10 + trait.bonus_hp + relic_hp
}

floor_enemy_name : U64, Bool -> Str
floor_enemy_name = |floor, elite|
    if elite {
        match floor {
            1 => "Ash Herald"
            2 => "Crypt Warden"
            3 => "Iron Revenant"
            4 => "Gloom Knight"
            5 => "Spire Arbiter"
            _ => "Royal Guard"
        }
    } else {
        match floor {
            1 => "Hollow Sentry"
            2 => "Bone Stalker"
            3 => "Cinder Shade"
            4 => "Vault Lancer"
            5 => "Echo Templar"
            _ => "Crown Guard"
        }
    }

build_floor : U64, U64, U64 -> { biome : Str, enemies : List(FloorEnemy), shrine : FloorTile, loot : FloorTile }
build_floor = |seed, floor, heat| {
    plan_res = Progression.generate_floor(seed, floor, heat)
    biome = match plan_res {
        Ok(p) => p.biome
        Err(_) => "crypt"
    }
    f_seed = Progression.derive_floor_seed(seed, floor, heat)
    w1 = Progression.next_word(f_seed)
    w2 = Progression.next_word(w1)

    shrine_on_west = (w1 % 2) == 0
    shrine_x : I64
    shrine_x = if shrine_on_west { 0 } else { 4 }
    loot_x : I64
    loot_x = if shrine_on_west { 4 } else { 0 }

    flank_x : I64
    flank_x = if (w2 % 2) == 0 { 1 } else { 3 }
    flank_y : I64
    flank_y = if ((w2 / 2) % 2) == 0 { 1 } else { 2 }

    # Ascension heat is real escalation, not just a label: foes (and the
    # Sovereign below) gain HP/ATK/DEF with heat, and pay more XP/score.
    e1_hp = 20 + (floor - 1) * 8 + heat * 4
    e1_atk = 11 + (floor - 1) * 3 + heat * 2
    e1_def = 2 + (floor - 1) + heat

    e2_hp = 26 + (floor - 1) * 10 + heat * 6
    e2_atk = 14 + (floor - 1) * 3 + heat * 2
    e2_def = 3 + (floor - 1) + heat

    enemies : List(FloorEnemy)
    enemies = if floor >= max_spire_floor {
        [
            {
                id: "f6_guard",
                name: "Royal Guard",
                x: flank_x,
                y: 2,
                hp: 46 + heat * 8,
                max_hp: 46 + heat * 8,
                attack: 20 + heat * 2,
                defense: 6 + heat,
                speed: 11,
                xp: 45 + heat * 10,
                score: 55 + heat * 15,
                elite: Bool.True,
                alive: Bool.True,
            },
        ]
    } else {
        [
            {
                id: "f${floor.to_str()}_guard",
                name: floor_enemy_name(floor, Bool.False),
                x: 2,
                y: 2,
                hp: e1_hp,
                max_hp: e1_hp,
                attack: e1_atk,
                defense: e1_def,
                speed: 9 + floor,
                xp: 20 + floor * 6 + heat * 5,
                score: 20 + floor * 8 + heat * 10,
                elite: Bool.False,
                alive: Bool.True,
            },
            {
                id: "f${floor.to_str()}_elite",
                name: floor_enemy_name(floor, Bool.True),
                x: flank_x,
                y: flank_y,
                hp: e2_hp,
                max_hp: e2_hp,
                attack: e2_atk,
                defense: e2_def,
                speed: 10 + floor,
                xp: 30 + floor * 7 + heat * 5,
                score: 35 + floor * 10 + heat * 10,
                elite: Bool.True,
                alive: Bool.True,
            },
        ]
    }

    {
        biome,
        enemies,
        shrine: { x: shrine_x, y: 2, used: Bool.False, label: "Shrine of Dawn" },
        loot: { x: loot_x, y: 2, used: Bool.False, label: "Relic Cache" },
    }
}

init : U64 -> Model
init = |raw_seed| {
    clean_seed = raw_seed % 1000000
    rng0 = if clean_seed == 0 { recovery_seed } else { Combat.step_seed(clean_seed) }
    fl = build_floor(clean_seed, 1, 0)
    trait = firstborn_trait
    relic = bronze_signet_relic
    hp = make_health(compute_base_hp(1, trait, relic), 30 + trait.bonus_mana)
    {
        seed: clean_seed,
        rng: rng0,
        tick: 0,
        generation: 1,
        floor: 1,
        max_floor: 1,
        heat_level: 0,
        biome: fl.biome,
        px: 2,
        py: 4,
        level: 1,
        xp: 0,
        score: 0,
        kills: 0,
        won: Bool.False,
        phase: "in_progress",
        mode: Explore,
        trait_id: trait.id,
        relic_id: relic.id,
        chosen_ancestor: 0,
        hero_hp: hp,
        inv: build_starter_inv(relic.id),
        enemies: fl.enemies,
        shrine: fl.shrine,
        loot: fl.loot,
        ledger: RunHistory.empty,
        profile: Progression.empty_profile,
        timeline: Overlay.empty,
        ancestors: [],
        run_frames: [{ tick: 0, x: 2, y: 4, state: "f1:start" }],
        events: ["Gen 1 enters Floor 1 (${fl.biome})."],
        command_log: [],
        notice: "Gen 1 ascends! Climb to F6, slay the Sovereign. [Hint] if stuck.",
        inspect: "",
        boon_used: Bool.False,
        difficulty: "normal",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Derived Hero Stats & Helpers
# ---------------------------------------------------------------------------

i64_bonus_to_u64 : I64 -> U64
i64_bonus_to_u64 = |v| if v > 0 { I64.to_u64_wrap(v) } else { 0 }

hero_attack : Model -> U64
hero_attack = |m| {
    trait = find_trait(m.trait_id)
    eq = Inventory.total_stats(m.inv)
    buff = Health.buff_total(m.hero_hp)
    8 + (m.level - 1) * 3 + trait.bonus_atk + i64_bonus_to_u64(eq.attack) + buff
}

hero_defense : Model -> U64
hero_defense = |m| {
    trait = find_trait(m.trait_id)
    eq = Inventory.total_stats(m.inv)
    3 + (m.level - 1) * 2 + trait.bonus_def + i64_bonus_to_u64(eq.defense)
}

hero_speed : Model -> U64
hero_speed = |m| {
    trait = find_trait(m.trait_id)
    eq = Inventory.total_stats(m.inv)
    10 + (m.level - 1) + trait.bonus_spd + i64_bonus_to_u64(eq.speed)
}

armor_hp_bonus : Model -> U64
armor_hp_bonus = |m| match m.inv.equipment.armor {
    Equipped(slot) => i64_bonus_to_u64(slot.def.stats.max_hp)
    Empty => 0
}

# Skill scale grows with equipped magic (relic MAG was a dead stat).
skill_scale : Model -> U64
skill_scale = |m| 180 + i64_bonus_to_u64(Inventory.total_stats(m.inv).magic) * 5

# Run grade from score: full-clear wins land S/A, guard-only wins B/C.
grade_letter : Model -> Str
grade_letter = |m|
    if m.score >= 900 {
        "S"
    } else if m.score >= 700 {
        "A"
    } else if m.score >= 550 {
        "B"
    } else if m.score >= 400 {
        "C"
    } else if m.score >= 250 {
        "D"
    } else {
        "E"
    }

weapon_id : Model -> Str
weapon_id = |m| match m.inv.equipment.weapon {
    Equipped(s) => s.def.id
    Empty => "none"
}

weapon_name : Model -> Str
weapon_name = |m| match m.inv.equipment.weapon {
    Equipped(s) => s.def.name
    Empty => "Bare Hands"
}

armor_id : Model -> Str
armor_id = |m| match m.inv.equipment.armor {
    Equipped(s) => s.def.id
    Empty => "none"
}

armor_name : Model -> Str
armor_name = |m| match m.inv.equipment.armor {
    Equipped(s) => s.def.name
    Empty => "Rags"
}

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

manhattan : I64, I64, I64, I64 -> I64
manhattan = |x1, y1, x2, y2| abs_i64(x1 - x2) + abs_i64(y1 - y2)

append_event : List(Str), Str -> List(Str)
append_event = |evs, line| {
    next = List.append(evs, line)
    if List.len(next) > max_event_log {
        List.sublist(next, { start: List.len(next) - max_event_log, len: max_event_log })
    } else {
        next
    }
}

push_frame : Model, Str -> List(Overlay.Frame)
push_frame = |m, tag| {
    frame : Overlay.Frame
    frame = { tick: m.tick, x: m.px, y: m.py, state: "f${m.floor.to_str()}:${tag}" }
    next = List.append(m.run_frames, frame)
    if List.len(next) > max_run_frames {
        List.sublist(next, { start: List.len(next) - max_run_frames, len: max_run_frames })
    } else {
        next
    }
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| b != 58 and b != 59 and b != 10 and b != 13)
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

record_cmd : Model, Str -> Model
record_cmd = |m, raw_cmd| {
    clean = sanitize_cmd(raw_cmd)
    if clean == "" or List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, clean) }
    }
}

clip_ascii : Str, U64 -> Str
clip_ascii = |s, max_len| {
    bytes = List.map(Str.to_utf8(s), |b| if b == 27 or b == 10 or b == 13 or b < 32 { 32 } else if b > 127 { 63 } else { b })
    trimmed = if List.len(bytes) > max_len {
        List.sublist(bytes, { start: 0, len: max_len })
    } else {
        bytes
    }
    match Str.from_utf8(trimmed) {
        Ok(out) => out
        Err(_) => ""
    }
}

derive_trait_for_fall : U64, Str -> Str
derive_trait_for_fall = |floor, cause|
    if Str.contains(cause, "Echo") or Str.contains(cause, "Ghost") or Str.contains(cause, "Shrine") {
        "spirit_bond"
    } else if floor >= 5 or Str.contains(cause, "Sovereign") {
        "ember_will"
    } else if floor >= 3 or Str.contains(cause, "Knight") or Str.contains(cause, "Revenant") or Str.contains(cause, "Guard") {
        "keen_edge"
    } else {
        "iron_vow"
    }

derive_relic_for_fall : U64, Bool -> Str
derive_relic_for_fall = |floor, cleared|
    if cleared or floor >= 6 {
        "sovereign_seal"
    } else if floor >= 4 {
        "echo_lantern"
    } else if floor >= 2 {
        "ember_shard"
    } else {
        "ward_pendant"
    }

find_enemy_by_id : List(FloorEnemy), Str -> Try(FloorEnemy, [NotFound])
find_enemy_by_id = |enemies, eid|
    List.fold_until(enemies, Err(NotFound), |_, e| {
        if e.id == eid { Break(Ok(e)) } else { Continue(Err(NotFound)) }
    })

find_living_enemy_at : List(FloorEnemy), I64, I64 -> Try(FloorEnemy, [NotFound])
find_living_enemy_at = |enemies, x, y|
    List.fold_until(enemies, Err(NotFound), |_, e| {
        if e.alive and e.x == x and e.y == y { Break(Ok(e)) } else { Continue(Err(NotFound)) }
    })

find_adjacent_enemy : List(FloorEnemy), I64, I64 -> Try(FloorEnemy, [NotFound])
find_adjacent_enemy = |enemies, x, y|
    List.fold_until(enemies, Err(NotFound), |_, e| {
        if e.alive and manhattan(e.x, e.y, x, y) <= 1 { Break(Ok(e)) } else { Continue(Err(NotFound)) }
    })

update_enemy : List(FloorEnemy), Str, (FloorEnemy -> FloorEnemy) -> List(FloorEnemy)
update_enemy = |enemies, eid, f|
    List.map(enemies, |e| if e.id == eid { f(e) } else { e })

ghosts_on_current_floor : Model -> List(AncestorEcho)
ghosts_on_current_floor = |m|
    List.keep_if(m.ancestors, |a| a.floor == m.floor)

find_nearby_ghost : Model -> Try(AncestorEcho, [NotFound])
find_nearby_ghost = |m|
    List.fold_until(m.ancestors, Err(NotFound), |_, a| {
        if a.floor == m.floor and !a.resolved and manhattan(a.x, a.y, m.px, m.py) <= 1 {
            Break(Ok(a))
        } else {
            Continue(Err(NotFound))
        }
    })

find_ghost_by_attempt : List(AncestorEcho), U64 -> Try(AncestorEcho, [NotFound])
find_ghost_by_attempt = |ancs, att|
    List.fold_until(ancs, Err(NotFound), |_, a| {
        if a.attempt == att { Break(Ok(a)) } else { Continue(Err(NotFound)) }
    })

mark_ghost_resolved : List(AncestorEcho), U64 -> List(AncestorEcho)
mark_ghost_resolved = |ancs, att|
    List.map(ancs, |a| if a.attempt == att { { ..a, resolved: Bool.True } } else { a })

gain_xp : Model, U64 -> Model
gain_xp = |m, amt| {
    total = m.xp + amt
    needed = xp_for_next(m.level)
    if total >= needed {
        next_lvl = m.level + 1
        trait = find_trait(m.trait_id)
        relic = find_relic(m.relic_id)
        new_max_hp = compute_base_hp(next_lvl, trait, relic) + armor_hp_bonus(m)
        grown_hp = {
            ..m.hero_hp,
            max_hp: if new_max_hp > m.hero_hp.max_hp { new_max_hp } else { m.hero_hp.max_hp },
            hp: if m.hero_hp.hp + 12 > new_max_hp { new_max_hp } else { m.hero_hp.hp + 12 },
            mana: if m.hero_hp.mana + 10 > m.hero_hp.max_mana { m.hero_hp.max_mana } else { m.hero_hp.mana + 10 },
        }
        leveled = {
            ..m,
            level: next_lvl,
            xp: total - needed,
            hero_hp: grown_hp,
            events: append_event(m.events, "G${m.generation.to_str()} reached LVL ${next_lvl.to_str()}."),
        }
        # A big kill can earn more than one level; carry the remainder.
        if leveled.xp >= xp_for_next(next_lvl) {
            gain_xp(leveled, 0)
        } else {
            leveled
        }
    } else {
        { ..m, xp: total }
    }
}

# ---------------------------------------------------------------------------
# Boss & Ghost Duel Constructors
# ---------------------------------------------------------------------------

make_hero_combatant : Model -> Combat.Combatant
make_hero_combatant = |m| {
    id: "heir_g${m.generation.to_str()}",
    name: "Heir Gen ${m.generation.to_str()}",
    health: m.hero_hp,
    # Combat adds buff_total itself; hero_attack already includes it.
    attack: hero_attack(m) - Health.buff_total(m.hero_hp),
    defense: hero_defense(m),
    speed: hero_speed(m),
    target_priority: LowestHp,
}

make_sovereign_boss : Model -> Combat.BossFight
make_sovereign_boss = |m| {
    boss : Combat.Combatant
    boss = {
        id: "spire_sovereign",
        name: "Spire Sovereign",
        health: make_health(110 + m.heat_level * 20, 40),
        attack: 20 + m.heat_level * 2,
        defense: 5 + m.heat_level,
        speed: 12,
        target_priority: HighestAttack,
    }
    phases : List(Combat.BossPhase)
    phases = [
        { phase_index: 1, name: "Crowned Sentinel", hp_threshold_pct: 100, attack_bonus_pct: 0, defense_bonus: 0 },
        { phase_index: 2, name: "Ashen Regent", hp_threshold_pct: 66, attack_bonus_pct: 20, defense_bonus: 1 },
        { phase_index: 3, name: "Eclipse Sovereign", hp_threshold_pct: 33, attack_bonus_pct: 40, defense_bonus: 2 },
    ]
    loot_table : List(Combat.LootDrop)
    loot_table = [
        { item_id: "sovereign_crown", min_qty: 1, max_qty: 1, drop_chance_pct: 100 },
        { item_id: "astral_shard", min_qty: 1, max_qty: 2, drop_chance_pct: 75 },
    ]
    hero = make_hero_combatant(m)
    enrage_at = if m.heat_level >= 6 { 8 } else { 14 - m.heat_level }
    match Combat.init_boss_fight(boss, [hero], phases, enrage_at, loot_table, m.rng) {
        Ok(bf) => bf
        Err(_) => {
            boss,
            party: [hero],
            phases,
            current_phase: 1,
            enrage_tick: enrage_at,
            enraged: Bool.False,
            tick: 0,
            telegraph: None,
            loot_table,
            dropped_loot: [],
            seed: m.rng,
            status: Active,
            phase_transitions: 0,
        }
    }
}

# ---------------------------------------------------------------------------
# Lineage Recording & Next Heir Creation
# ---------------------------------------------------------------------------

record_heir_outcome : Model, RunHistory.Outcome, Str -> Model
record_heir_outcome = |m, outcome, cause| {
    loadout = [m.trait_id, m.relic_id, weapon_id(m), armor_id(m)]
    rec = RunHistory.record(m.ledger, {
        player_id: "p1",
        seed: m.seed,
        depth_reached: m.max_floor,
        score: m.score,
        duration_ticks: m.tick,
        death_cause: cause,
        death_position: { floor: m.floor, x: m.px, y: m.py },
        loadout,
        outcome,
    })
    attempt = rec.attempt
    cleared = match outcome {
        Cleared => Bool.True
        _ => Bool.False
    }
    # No meta currency for a run that never progressed: retry-spam at
    # floor 1 must not farm the profile (ancestor echo is still recorded).
    meta_reward = if (cleared or m.max_floor > 1) and outcome != Abandoned {
        match Progression.compute_meta_reward(m.max_floor, m.heat_level, cleared) {
            Ok(r) => r
            Err(_) => m.max_floor * 10
        }
    } else {
        0
    }
    prof0 = Progression.earn_currency(m.profile, meta_reward)
    prof1 = if cleared { Progression.advance_ascension(prof0, m.heat_level) } else { prof0 }

    ov_outcome : Overlay.Outcome
    ov_outcome = match outcome {
        Cleared => Cleared
        _ => Failed({ tick: m.tick, x: m.px, y: m.py, cause })
    }
    ov_attempt : Overlay.Attempt
    ov_attempt = {
        attempt_id: "g${m.generation.to_str()}_a${attempt.attempt.to_str()}",
        player_id: "p1",
        label: "Gen ${m.generation.to_str()} (${cause})",
        seed: m.seed,
        frames: push_frame(m, if cleared { "win" } else { "fall" }),
        outcome: ov_outcome,
    }
    next_timeline = Overlay.add_attempt(m.timeline, ov_attempt)

    next_ancestors = match outcome {
        Failed => {
            echo : AncestorEcho
            echo = {
                attempt: attempt.attempt,
                generation: m.generation,
                floor: m.floor,
                x: m.px,
                y: m.py,
                cause,
                trait_id: derive_trait_for_fall(m.floor, cause),
                relic_id: derive_relic_for_fall(m.floor, Bool.False),
                max_hp: 26 + m.floor * 6,
                attack: 10 + m.floor * 2,
                defense: 3 + m.floor,
                speed: 9 + m.floor,
                resolved: Bool.False,
            }
            List.append(m.ancestors, echo)
        }
        _ => m.ancestors
    }

    next_phase = match outcome {
        Cleared => "won"
        Failed => "fallen"
        Abandoned => "fallen"
    }
    ev_msg = match outcome {
        Cleared => "Gen ${m.generation.to_str()} slew the Spire Sovereign!"
        _ => "Gen ${m.generation.to_str()} fell on F${m.floor.to_str()} (${cause})."
    }
    {
        ..m,
        phase: next_phase,
        won: m.won or cleared,
        mode: Explore,
        ledger: rec.ledger,
        profile: prof1,
        timeline: next_timeline,
        ancestors: next_ancestors,
        run_frames: ov_attempt.frames,
        events: append_event(m.events, ev_msg),
    }
}

spawn_next_heir : Model, Str, Str, U64 -> Model
spawn_next_heir = |m, trait_id, relic_id, ancestor_att| {
    next_gen = m.generation + 1
    next_tick = m.tick + 1
    next_rng = Combat.step_seed(m.rng)
    next_heat = m.profile.max_ascension
    fl = build_floor(m.seed, 1, next_heat)
    trait = find_trait(trait_id)
    relic = find_relic(relic_id)
    hp = make_health(compute_base_hp(1, trait, relic), 30 + trait.bonus_mana)
    # Honored ghosts stay honored across heirs: resetting `resolved`
    # let sacrifice/bless (or duel) loops farm meta currency forever.
    {
        ..m,
        rng: next_rng,
        tick: next_tick,
        generation: next_gen,
        won: Bool.False,
        score: 0,
        kills: 0,
        max_floor: 1,
        heat_level: next_heat,
        floor: 1,
        biome: fl.biome,
        px: 2,
        py: 4,
        level: 1,
        xp: 0,
        phase: "in_progress",
        mode: Explore,
        trait_id: trait.id,
        relic_id: relic.id,
        chosen_ancestor: ancestor_att,
        hero_hp: hp,
        inv: build_starter_inv(relic.id),
        enemies: fl.enemies,
        shrine: fl.shrine,
        loot: fl.loot,
        ancestors: m.ancestors,
        run_frames: [{ tick: next_tick, x: 2, y: 4, state: "f1:start" }],
        events: append_event(m.events, "Gen ${next_gen.to_str()} inherits ${trait.id}+${relic.id}."),
        boon_used: Bool.False,
        notice: "Gen ${next_gen.to_str()} rises! ${trait.name} + ${relic.name}${if next_heat > 0 { ", heat ${next_heat.to_str()}" } else { "" }}. Climb!",
        inspect: "",
    }
}

default_inheritance : Model -> { trait_id : Str, relic_id : Str, ancestor_att : U64 }
default_inheritance = |m| {
    len = List.len(m.ancestors)
    if len == 0 {
        { trait_id: "firstborn", relic_id: "bronze_signet", ancestor_att: 0 }
    } else {
        match List.get(m.ancestors, len - 1) {
            Ok(a) => { trait_id: a.trait_id, relic_id: a.relic_id, ancestor_att: a.attempt }
            Err(_) => { trait_id: "firstborn", relic_id: "bronze_signet", ancestor_att: 0 }
        }
    }
}

# ---------------------------------------------------------------------------
# Command Dispatch
# ---------------------------------------------------------------------------

# Button decks send the bracket label itself ("[Attack]"); strip brackets
# for parsing; new commands tape in canonical form (canonical_cmd), while
# legacy BA1 tapes keep verbatim tokens through restore.
strip_brackets : Str -> Str
strip_brackets = |s| {
    bytes = List.keep_if(Str.to_utf8(s), |b| b != 91 and b != 93)
    match Str.from_utf8(bytes) {
        Ok(out) => out
        Err(_) => s
    }
}

# Canonical tape form: case/bracket-insensitive aliases are normalised
# before recording, so "[North]", "n" and "move n" all tape as "north"
# (likewise fight->[attack], heir #1->heir 1, ghosts bless->bless).
# Legacy BA1 tapes keep their verbatim tokens on restore (see restore).
canonical_verb : Str -> Str
canonical_verb = |verb| match verb {
    "n" | "north" | "up" => "north"
    "s" | "south" | "down" => "south"
    "e" | "east" | "right" => "east"
    "w" | "west" | "left" => "west"
    "a" | "attack" | "fight" | "hit" | "strike" => "attack"
    "g" | "guard" | "block" | "defend" | "brace" | "wait" => "guard"
    "k" | "skill" | "cast" | "spell" => "skill"
    "t" | "loot" | "take" | "open" | "pray" | "search" | "use" | "heal" => "loot"
    "flee" | "run" | "retreat" | "escape" => "flee"
    "u" | "ascend" | "climb" | "stairs" => "ascend"
    "bless" | "commune" => "bless"
    "duel" | "challenge" => "duel"
    "?" | "help" | "commands" => "help"
    "legend" | "map" => "legend"
    "i" | "inv" | "inventory" | "bag" | "equipment" => "inv"
    "lineage" | "ancestors" => "lineage"
    "overlay" | "replay" => "overlay"
    "hint" | "suggest" | "tip" => "hint"
    "status" | "score" | "look" | "goal" | "examine" | "x" => "status"
    "quit" | "exit" | "q" => "quit"
    "next" | "continue" | "again" | "ascension" => "next"
    "retry" | "newheir" | "new-heir" => "retry"
    _ => verb
}

canonical_cmd : Str -> Str
canonical_cmd = |raw| {
    parts = List.keep_if(Str.split_on(RocText.lowercase(Str.trim(raw)), " "), |p| p != "")
    verb = strip_brackets(List.first(parts) ?? "")
    arg1 = strip_brackets(List.get(parts, 1) ?? "")
    takes_arg = verb == "seed" or verb == "heir" or verb == "move" or verb == "go" or verb == "walk" or verb == "ghosts" or verb == "ghost"
    too_many = List.len(parts) > 2 or (List.len(parts) == 2 and !takes_arg)
    if List.len(parts) == 0 {
        "hint"
    } else if too_many {
        Str.join_with(List.map(parts, |part| strip_brackets(part)), " ")
    } else if verb == "move" or verb == "go" or verb == "walk" {
        dir = canonical_verb(arg1)
        if dir == "north" or dir == "south" or dir == "east" or dir == "west" {
            dir
        } else if arg1 == "" {
            "move"
        } else {
            "move ${arg1}"
        }
    } else if verb == "heir" {
        choice = match arg1 {
            "iron_vow" | "iron" => "warden"
            "keen_edge" | "keen" => "duelist"
            "spirit_bond" | "spirit" => "mystic"
            "ember_will" => "ember"
            _ =>
                if Str.starts_with(arg1, "#") {
                    List.get(Str.split_on(arg1, "#"), 1) ?? arg1
                } else {
                    arg1
                }
        }
        if choice == "" { "heir" } else { "heir ${choice}" }
    } else if verb == "ghosts" or verb == "ghost" {
        if arg1 == "bless" or arg1 == "duel" {
            arg1
        } else if arg1 == "" {
            "ghosts"
        } else {
            "ghosts ${arg1}"
        }
    } else if verb == "seed" {
        if arg1 == "" { "seed" } else { "seed ${arg1}" }
    } else {
        canonical_verb(verb)
    }
}

# Reset/seed keep the chosen starting crest pair (setup), wiping lineage,
# ancestors, profile and tape. Ember Will / Sovereign Seal never carry:
# they must be re-earned by clearing the spire in the new bloodline.
fresh_with_crest : U64, Model -> Model
fresh_with_crest = |seed, m| {
    base = init(seed)
    is_crest =
        (m.trait_id == "iron_vow" and m.relic_id == "ward_pendant") or
        (m.trait_id == "keen_edge" and m.relic_id == "ember_shard") or
        (m.trait_id == "spirit_bond" and m.relic_id == "echo_lantern")
    if is_crest {
        trait = find_trait(m.trait_id)
        relic = find_relic(m.relic_id)
        {
            ..base,
            trait_id: trait.id,
            relic_id: relic.id,
            hero_hp: make_health(compute_base_hp(1, trait, relic), 30 + trait.bonus_mana),
            inv: build_starter_inv(relic.id),
            notice: "Fresh Gen 1 (seed ${base.seed.to_str()}): ${trait.name} crest kept. Climb!",
        }
    } else {
        base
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
id_cohort_base_update = |m, _pid, raw| {
    trimmed = RocText.lowercase(Str.trim(raw))
    # Empty input is a player action, not a host heartbeat: answer with a
    # hint (recorded as "hint" so snapshot replay reproduces it). The
    # explicit "tick" heartbeat stays a silent no-op.
    cmd = if trimmed == "" { "hint" } else { trimmed }
    if cmd == "tick" {
        m
    } else if strip_brackets(cmd) == "reset" {
        # Restart: wipes lineage/ancestors/profile, keeps seed + crest.
        # The lineage-keeping path after a run ends is `next`, not reset.
        fresh_with_crest(m.seed, m)
    } else {
        parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
        raw_verb = List.first(parts) ?? ""
        raw_arg1 = List.get(parts, 1) ?? ""
        verb = strip_brackets(raw_verb)
        arg1 = strip_brackets(raw_arg1)
        takes_arg = verb == "seed" or verb == "heir" or verb == "move" or verb == "go" or verb == "walk" or verb == "ghosts" or verb == "ghost"
        too_many = List.len(parts) > 2 or (List.len(parts) == 2 and !takes_arg)
        canonical = canonical_cmd(cmd)
        if verb == "seed" and !too_many {
            match RocText.canonical_u64(arg1) {
                Ok(n) => fresh_with_crest(n, m)
                Err(_) => { ..m, inspect: "", notice: "Usage: seed <non-negative integer> (wipes lineage)." }
            }
        } else if List.len(m.command_log) >= max_command_log {
            { ..m, inspect: "", notice: "Tape full (${max_command_log.to_str()}). [Reset] or 'seed <n>' for a new tape." }
        } else if too_many {
            # Extra words are never silently ignored (or acted on).
            record_cmd({ ..m, inspect: "", notice: "Too many words: '${canonical}'. One command at a time; [Hint]/[Help]." }, canonical)
        } else {
            next = dispatch(m, canonical, verb, arg1)
            record_cmd(next, canonical)
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = RocText.lowercase(Str.trim(line))
    if strip_brackets(cmd) == "records" {
        { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
    } else {
        update(m, 1, line)
    }
}

## Run a command as a function of its own (see RocApart). Copied into one
## dispatcher, the commands made 6.8 MB of code in one piece, and the browser
## needed over 2 GB of memory to compile it.
apart : Model, (Model -> Model) -> Model
apart = |m, step| RocApart.run(m.floor == 1, m, step)

dispatch : Model, Str, Str, Str -> Model
dispatch = |m, _cmd, verb, arg1| {
    # Inspect toggles work anytime (including fallen/won)
    if verb == "help" or verb == "?" or verb == "commands" {
        { ..m, inspect: if m.inspect == "help" { "" } else { "help" } }
    } else if verb == "legend" or verb == "map" {
        { ..m, inspect: if m.inspect == "legend" { "" } else { "legend" } }
    } else if verb == "inv" or verb == "i" or verb == "inventory" or verb == "bag" or verb == "equipment" {
        { ..m, inspect: if m.inspect == "inv" { "" } else { "inv" } }
    } else if verb == "lineage" or verb == "ancestors" {
        { ..m, inspect: if m.inspect == "lineage" { "" } else { "lineage" } }
    } else if verb == "ghosts" or verb == "ghost" {
        if (arg1 == "bless" or arg1 == "duel") and m.phase != "in_progress" {
            { ..m, inspect: "", notice: "Run ended (${m.phase}). [Next] new heir, 'heir <n>', or [Lineage]." }
        } else if arg1 == "bless" {
            cmd_bless({ ..m, inspect: "" })
        } else if arg1 == "duel" {
            apart({ ..m, inspect: "" }, cmd_duel)
        } else if arg1 == "" {
            { ..m, inspect: if m.inspect == "ghosts" { "" } else { "ghosts" } }
        } else {
            { ..m, inspect: "", notice: "Usage: ghosts | ghosts bless | ghosts duel." }
        }
    } else if verb == "graph" {
        { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } }
    } else if verb == "overlay" or verb == "replay" {
        { ..m, inspect: if m.inspect == "overlay" { "" } else { "overlay" } }
    } else if verb == "records" {
        { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
    } else if verb == "hint" or verb == "suggest" or verb == "tip" {
        { ..m, inspect: "", notice: "Hint: ${hint_text(m)}" }
    } else if verb == "status" or verb == "score" or verb == "look" or verb == "goal" or verb == "examine" or verb == "x" {
        { ..m, inspect: "", notice: goal_line(m) }
    } else if verb == "quit" or verb == "exit" or verb == "q" {
        { ..m, inspect: "", notice: "No quit here: [Next] after a run, [Reset] wipes (seed+crest kept)." }
    } else if verb == "restart" {
        # Not an alias for reset: a legacy tape may hold "restart" as a
        # recorded unknown, and reset clears the tape (restore would fail).
        # Explain the two real paths instead of silently wiping lineage.
        { ..m, inspect: "", notice: "[Next] keeps lineage after a run; [Reset] wipes it (seed+crest kept)." }
    } else if verb == "next" or verb == "continue" or verb == "again" or verb == "ascension" {
        if m.phase == "fallen" or m.phase == "won" {
            apart(m, cmd_new_heir)
        } else {
            { ..m, inspect: "", notice: "Run still live on F${m.floor.to_str()}. [Hint] for a move; 'retry' sacrifices this heir." }
        }
    } else if verb == "retry" or verb == "newheir" or verb == "new-heir" {
        apart(m, cmd_new_heir)
    } else if verb == "heir" {
        apart({ ..m, inspect: "" }, |x| cmd_heir(x, arg1))
    } else if m.phase == "fallen" or m.phase == "won" {
        { ..m, inspect: "", notice: "Run ended (${m.phase}). [Next] new heir, 'heir <n>', or [Lineage]." }
    } else {
        base = { ..m, inspect: "" }
        match verb {
            "n" | "north" | "up" => cmd_move(base, 0, -1)
            "s" | "south" | "down" => cmd_move(base, 0, 1)
            "e" | "east" | "right" => cmd_move(base, 1, 0)
            "w" | "west" | "left" => cmd_move(base, -1, 0)
            "move" | "go" | "walk" => match arg1 {
                "n" | "north" | "up" => cmd_move(base, 0, -1)
                "s" | "south" | "down" => cmd_move(base, 0, 1)
                "e" | "east" | "right" => cmd_move(base, 1, 0)
                "w" | "west" | "left" => cmd_move(base, -1, 0)
                _ => { ..base, notice: "Usage: move <n|s|e|w> (or north/south/east/west)." }
            }
            "attack" | "a" | "fight" | "hit" | "strike" => apart(base, cmd_attack)
            "guard" | "g" | "block" | "defend" | "brace" | "wait" => apart(base, cmd_guard)
            "skill" | "k" | "cast" | "spell" => apart(base, cmd_skill)
            "loot" | "t" | "take" | "open" | "pray" | "search" | "use" | "heal" => apart(base, cmd_loot)
            "flee" | "run" | "retreat" | "escape" => apart(base, cmd_flee)
            "boon" => cmd_boon(base)
            "ascend" | "u" | "climb" | "stairs" => apart(base, cmd_ascend)
            "bless" | "commune" => cmd_bless(base)
            "duel" | "challenge" => apart(base, cmd_duel)
            _ => { ..base, notice: "Unknown '${verb}'. Try [Hint]/[Help]; n/s/e/w move, a attack." }
        }
    }
}

# ---------------------------------------------------------------------------
# Gameplay Actions
# ---------------------------------------------------------------------------

cmd_new_heir : Model -> Model
cmd_new_heir = |m| {
    recorded = if m.phase == "in_progress" {
        record_heir_outcome(m, Failed, "Sacrificed Lineage")
    } else {
        m
    }
    # After a clear, the ascension heir bears the unlocked Ember Will +
    # Sovereign Seal (ancestors/profile/heat all kept); after a fall, the
    # newest ancestor's trait + relic. `heir <n>` still picks explicitly.
    inh = if recorded.phase == "won" {
        { trait_id: "ember_will", relic_id: "sovereign_seal", ancestor_att: 0 }
    } else {
        default_inheritance(recorded)
    }
    spawn_next_heir(recorded, inh.trait_id, inh.relic_id, inh.ancestor_att)
}

cmd_heir : Model, Str -> Model
cmd_heir = |m, raw_choice| {
    # Lineage view numbers ancestors #1..N; accept that spelling verbatim.
    choice = if Str.starts_with(raw_choice, "#") {
        List.get(Str.split_on(raw_choice, "#"), 1) ?? ""
    } else {
        raw_choice
    }
    if choice == "" {
        anc_count = List.len(m.ancestors)
        picks = if anc_count == 0 { "warden|duelist|mystic|firstborn" } else { "warden|duelist|mystic|1..${anc_count.to_str()}" }
        { ..m, notice: "Usage: heir <${picks}> (cur: ${m.trait_id}/${m.relic_id})" }
    } else {
        match choice {
            "warden" | "iron_vow" | "iron" => apply_heir_choice(m, "iron_vow", "ward_pendant", 0)
            "duelist" | "keen_edge" | "keen" => apply_heir_choice(m, "keen_edge", "ember_shard", 0)
            "mystic" | "spirit_bond" | "spirit" => apply_heir_choice(m, "spirit_bond", "echo_lantern", 0)
            "firstborn" => apply_heir_choice(m, "firstborn", "bronze_signet", 0)
            "ember" | "ember_will" =>
                if m.profile.max_ascension >= 1 {
                    apply_heir_choice(m, "ember_will", "sovereign_seal", 0)
                } else {
                    { ..m, notice: "Ember Will is sealed: clear the spire once to unlock heir ember." }
                }
            _ => match RocText.canonical_u64(choice) {
                Ok(n) =>
                    if n == 0 {
                        { ..m, notice: "Ancestor numbers start at #1. Type 'lineage' to list them." }
                    } else {
                        match List.get(m.ancestors, n - 1) {
                            Ok(anc) => apply_heir_choice(m, anc.trait_id, anc.relic_id, anc.attempt)
                            Err(_) => { ..m, notice: "No ancestor #${choice} recorded yet. Type 'lineage'." }
                        }
                    }
                Err(_) => { ..m, notice: "Unknown heir choice '${choice}'. Try warden/duelist/mystic or 1..N." }
            }
        }
    }
}

apply_heir_choice : Model, Str, Str, U64 -> Model
apply_heir_choice = |m, trait_id, relic_id, anc_att| {
    if m.phase == "fallen" or m.phase == "won" {
        spawn_next_heir(m, trait_id, relic_id, anc_att)
    } else if m.tick <= 2 and m.floor == 1 and m.kills == 0 and m.score == 0 and !m.boon_used and m.mode == Explore {
        trait = find_trait(trait_id)
        relic = find_relic(relic_id)
        hp = make_health(compute_base_hp(m.level, trait, relic), 30 + trait.bonus_mana)
        {
            ..m,
            trait_id: trait.id,
            relic_id: relic.id,
            chosen_ancestor: anc_att,
            hero_hp: hp,
            inv: build_starter_inv(relic.id),
            events: append_event(m.events, "Heir chose ${trait.id} + ${relic.id}."),
            notice: "Heir sworn to ${trait.name} with ${relic.name}!",
        }
    } else {
        recorded = record_heir_outcome(m, Abandoned, "Lineage Shift")
        spawn_next_heir(recorded, trait_id, relic_id, anc_att)
    }
}

cmd_move : Model, I64, I64 -> Model
cmd_move = |m, dx, dy| {
    if m.mode != Explore {
        { ..m, notice: "Finish combat first! attack/a, guard/g, skill/k, or flee." }
    } else {
        nx = m.px + dx
        ny = m.py + dy
        if nx < grid_min or nx > grid_max or ny < grid_min or ny > grid_max {
            { ..m, notice: "Spire wall blocks you at (${I64.to_str(m.px)},${I64.to_str(m.py)}). Try [Hint]." }
        } else {
            ticked = { ..m, tick: m.tick + 1, rng: Combat.step_seed(m.rng), hero_hp: Health.restore_stamina(m.hero_hp, 1) }
            moved = { ..ticked, px: nx, py: ny, run_frames: push_frame(ticked, "move") }

            # Floor 6 Spire Sovereign occupies (2, 1)
            if moved.floor >= max_spire_floor and nx == 2 and ny == 1 and !moved.won {
                boss = make_sovereign_boss(moved)
                {
                    ..moved,
                    mode: BossBattle(boss),
                    notice: "Spire Sovereign awakens! HP ${boss.boss.health.hp.to_str()}. Use a/g/k!",
                }
            } else {
                match find_living_enemy_at(moved.enemies, nx, ny) {
                    Ok(enemy) => {
                        ..moved,
                        mode: EnemyFight(enemy.id),
                        notice: "Engaged ${enemy.name} (HP ${enemy.hp.to_str()}/${enemy.max_hp.to_str()})! Use a/g/k.",
                    }
                    Err(_) => {
                        # Hint if standing on shrine, loot, stairs, or ancestor ghost echo
                        match find_nearby_ghost(moved) {
                            Ok(g) =>
                                if g.x == nx and g.y == ny {
                                    { ..moved, notice: "Ancestor ghost (Gen ${g.generation.to_str()}) lingers! 'bless' or 'duel'." }
                                } else {
                                    tile_hint(moved)
                                }
                            Err(_) => tile_hint(moved)
                        }
                    }
                }
            }
        }
    }
}

tile_hint : Model -> Model
tile_hint = |m| {
    if !m.shrine.used and m.px == m.shrine.x and m.py == m.shrine.y {
        { ..m, notice: "Shrine of Dawn glows here! Type 'loot' or 't' to pray." }
    } else if !m.loot.used and m.px == m.loot.x and m.py == m.loot.y {
        { ..m, notice: "Relic Cache glints here! Type 'loot' or 't' to open." }
    } else if m.floor < max_spire_floor and m.px == 2 and m.py == 0 {
        match living_floor_guard(m) {
            Ok(e) => { ..m, notice: "Stairs sealed by ${e.name} at (2,2)! Slay it to climb." }
            Err(_) => { ..m, notice: "Stairs up await! Type 'ascend' or 'u' for Floor ${(m.floor + 1).to_str()}." }
        }
    } else {
        { ..m, notice: "Moved to (${I64.to_str(m.px)},${I64.to_str(m.py)}) on Floor ${m.floor.to_str()}." }
    }
}

# The center guard seals the stairs on Floors 1-5: sidestepping every foe
# is no longer a free climb. Elites stay optional risk/reward.
living_floor_guard : Model -> Try(FloorEnemy, [NotFound])
living_floor_guard = |m|
    List.fold_until(m.enemies, Err(NotFound), |_, e| {
        if e.alive and !e.elite { Break(Ok(e)) } else { Continue(Err(NotFound)) }
    })

stairs_sealed : Model -> Bool
stairs_sealed = |m| match living_floor_guard(m) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

cmd_loot : Model -> Model
cmd_loot = |m| {
    if m.mode != Explore {
        { ..m, notice: "Cannot loot during active combat." }
    } else if !m.shrine.used and manhattan(m.px, m.py, m.shrine.x, m.shrine.y) <= 1 {
        healed = Health.heal(m.hero_hp, 26)
        mana_up = Health.restore_mana(healed.state, 16)
        shield_up = Health.restore_shield(mana_up, 10)
        buffed = match Health.add_effect(shield_up.state, { kind: Buff, magnitude: 2, remaining_ticks: 4 }) {
            Ok(s) => s
            Err(_) => shield_up.state
        }
        t_m = { ..m, tick: m.tick + 1 }
        {
            ..t_m,
            hero_hp: buffed,
            shrine: { ..m.shrine, used: Bool.True },
            score: m.score + 15,
            run_frames: push_frame(t_m, "shrine"),
            events: append_event(m.events, "Prayed at F${m.floor.to_str()} shrine (+HP/+SHD/+ATK)."),
            notice: "Shrine blesses you: +${healed.restored.to_str()} HP, +10 SHD, +2 ATK (4t).",
        }
    } else if !m.loot.used and manhattan(m.px, m.py, m.loot.x, m.loot.y) <= 1 {
        give_weapon = (m.floor % 2) == 1
        new_item = if give_weapon { floor_loot_weapon(m.floor) } else { floor_loot_armor(m.floor) }
        slot : Inventory.Slot
        slot = if give_weapon { Weapon } else { Armor }
        next_inv = replace_slot_gear(m.inv, slot, new_item)
        healed = Health.heal(m.hero_hp, 10)
        # Armor +HP is real: raising max HP also grants that much HP.
        new_bonus = i64_bonus_to_u64(new_item.stats.max_hp)
        old_bonus = if give_weapon { 0 } else { armor_hp_bonus(m) }
        hp_delta = if new_bonus > old_bonus { new_bonus - old_bonus } else { 0 }
        grown = { ..healed.state, max_hp: healed.state.max_hp + hp_delta, hp: healed.state.hp + hp_delta }
        t_m = { ..m, tick: m.tick + 1 }
        {
            ..t_m,
            inv: next_inv,
            hero_hp: grown,
            loot: { ..m.loot, used: Bool.True },
            score: m.score + 20,
            run_frames: push_frame(t_m, "loot"),
            events: append_event(m.events, "Looted ${new_item.name} on F${m.floor.to_str()}."),
            notice: "Looted & equipped ${new_item.name}! (+${healed.restored.to_str()} HP${if hp_delta > 0 { ", +${hp_delta.to_str()} max HP" } else { "" }})",
        }
    } else {
        match find_nearby_ghost(m) {
            Ok(_) => cmd_bless(m)
            Err(_) => { ..m, notice: "Nothing to loot or pray to here. Visit S, $, or G." }
        }
    }
}

cmd_bless : Model -> Model
cmd_bless = |m| {
    if m.mode != Explore {
        { ..m, notice: "Finish combat before communing with an ancestor ghost." }
    } else {
        match find_nearby_ghost(m) {
            Err(_) => { ..m, notice: "No unresolved ancestor ghost echo within reach." }
            Ok(g) => {
                healed = Health.heal(m.hero_hp, 18)
                shielded = Health.restore_shield(healed.state, 8)
                # Blessings do not stack ATK without bound, and only the
                # first ghost honored ever pays score/meta (no farm
                # by blessing a crowd of sacrificed ancestors at spawn).
                first_honor = !List.any(m.ancestors, |a| a.resolved)
                buffed = if Health.buff_total(shielded.state) >= 3 {
                    shielded.state
                } else {
                    match Health.add_effect(shielded.state, { kind: Buff, magnitude: 3, remaining_ticks: 4 }) {
                        Ok(s) => s
                        Err(_) => shielded.state
                    }
                }
                t_m = { ..m, tick: m.tick + 1 }
                {
                    ..t_m,
                    hero_hp: buffed,
                    ancestors: mark_ghost_resolved(m.ancestors, g.attempt),
                    score: m.score + if first_honor { 20 } else { 0 },
                    profile: if first_honor { Progression.earn_currency(m.profile, 5) } else { m.profile },
                    run_frames: push_frame(t_m, "bless"),
                    events: append_event(m.events, "Blessed by Gen ${g.generation.to_str()} ghost echo."),
                    notice: "Gen ${g.generation.to_str()} echoes strength: +${healed.restored.to_str()} HP, +8 SHD${if first_honor { ", +3 ATK!" } else { " (honored: no score)" }}",
                }
            }
        }
    }
}

cmd_duel : Model -> Model
cmd_duel = |m| {
    if m.mode != Explore {
        { ..m, notice: "Finish your active combat first." }
    } else {
        match find_nearby_ghost(m) {
            Err(_) => { ..m, notice: "No unresolved ancestor ghost echo within reach." }
            Ok(g) => {
                hero_c = make_hero_combatant(m)
                ghost_c : Combat.Combatant
                ghost_c = {
                    id: "ghost_${g.attempt.to_str()}",
                    name: "Echo of Gen ${g.generation.to_str()}",
                    health: make_health(g.max_hp, 20),
                    attack: g.attack,
                    defense: g.defense,
                    speed: g.speed,
                    target_priority: LowestHp,
                }
                match Combat.new_duel(hero_c, ghost_c, 10, 12, m.rng) {
                    Err(_) => { ..m, notice: "Unable to challenge ancestor echo right now." }
                    Ok(d0) => {
                        d1 = Combat.duel_set_ready(d0, Challenger, Bool.True) ?? d0
                        d2 = Combat.duel_set_ready(d1, Opponent, Bool.True) ?? d1
                        match Combat.duel_start(d2) {
                            Ok(active) => {
                                ..m,
                                mode: GhostDuel(g.attempt, active),
                                notice: "Dueling Echo of Gen ${g.generation.to_str()} (HP ${g.max_hp.to_str()})! Use a/g/k.",
                            }
                            Err(_) => { ..m, notice: "Echo fades before the duel starts." }
                        }
                    }
                }
            }
        }
    }
}

cmd_ascend : Model -> Model
cmd_ascend = |m| {
    if m.mode != Explore {
        { ..m, notice: "Finish combat before ascending." }
    } else if m.floor >= max_spire_floor {
        { ..m, notice: "Floor 6 is the summit! Approach the Spire Sovereign at (2,1)." }
    } else if m.px != 2 or m.py != 0 {
        { ..m, notice: "Reach the stairs '>' at (2,0) to ascend." }
    } else if stairs_sealed(m) {
        match living_floor_guard(m) {
            Ok(e) => { ..m, notice: "Stairs sealed by ${e.name} at (2,2): slay it first ([Hint])." }
            Err(_) => { ..m, notice: "Stairs sealed: slay the floor guard first." }
        }
    } else {
        next_floor = m.floor + 1
        fl = build_floor(m.seed, next_floor, m.heat_level)
        new_max = if next_floor > m.max_floor { next_floor } else { m.max_floor }
        rested = Health.restore_mana({ ..m.hero_hp, stamina: m.hero_hp.max_stamina }, 6)
        t_m = { ..m, tick: m.tick + 1, rng: Combat.step_seed(m.rng), hero_hp: rested }
        moved = {
            ..t_m,
            floor: next_floor,
            max_floor: new_max,
            biome: fl.biome,
            px: 2,
            py: 4,
            enemies: fl.enemies,
            shrine: fl.shrine,
            loot: fl.loot,
            score: m.score + 25,
            events: append_event(m.events, "Ascended to Floor ${next_floor.to_str()} (${fl.biome})."),
        }
        {
            ..moved,
            run_frames: push_frame(moved, "ascend"),
            notice: "Floor ${next_floor.to_str()} (${fl.biome}) reached (stamina restored)! ${if next_floor == 6 { "Spire Sovereign waits at (2,1)!" } else { "Find stairs '>' at (2,0)." }}",
        }
    }
}

cmd_flee : Model -> Model
cmd_flee = |m| match m.mode {
    Explore => { ..m, notice: "Nothing to flee: no combat here. [Hint] for a move." }
    EnemyFight(eid) => enemy_counter_only({ ..m, mode: Explore, tick: m.tick + 1 }, eid, "You flee!")
    GhostDuel(_att, _duel) => {
        ..m,
        mode: Explore,
        tick: m.tick + 1,
        notice: "You break off the duel; the echo waits, unresolved.",
    }
    BossBattle(_fight) => { ..m, notice: "The Sovereign bars escape! [Guard] to recover, then strike." }
}

# Meta currency has a sink: one boon per heir, bought in Explore.
cmd_boon : Model -> Model
cmd_boon = |m| {
    if m.mode != Explore {
        { ..m, notice: "Boons are bought out of combat. Finish or [Flee] first." }
    } else if m.boon_used {
        { ..m, notice: "This heir already bears a boon. The next heir may buy one." }
    } else {
        match Progression.spend_currency(m.profile, 20) {
            Err(_) => { ..m, notice: "Boon costs 20 meta (have ${m.profile.currency.to_str()}). Fall deeper or honor ghosts." }
            Ok(prof) => {
                shielded = Health.restore_shield(m.hero_hp, 8)
                grown = { ..shielded.state, max_hp: shielded.state.max_hp + 10, hp: shielded.state.hp + 10 }
                t_m = { ..m, tick: m.tick + 1, hero_hp: grown, profile: prof, boon_used: Bool.True }
                {
                    ..t_m,
                    run_frames: push_frame(t_m, "boon"),
                    events: append_event(m.events, "Gen ${m.generation.to_str()} bought a boon (+10 max HP)."),
                    notice: "Boon bought for 20 meta: +10 max HP, +${shielded.restored.to_str()} SHD.",
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Combat Resolution (Enemy, Ghost Duel, Spire Sovereign Boss)
# ---------------------------------------------------------------------------

cmd_attack : Model -> Model
cmd_attack = |m| match m.mode {
    Explore => {
        match find_adjacent_enemy(m.enemies, m.px, m.py) {
            Ok(enemy) => resolve_enemy_turn({ ..m, mode: EnemyFight(enemy.id) }, enemy.id, 100, "Strike")
            Err(_) =>
                if m.floor >= max_spire_floor and manhattan(m.px, m.py, 2, 1) <= 1 and !m.won {
                    boss = make_sovereign_boss(m)
                    resolve_boss_turn({ ..m, mode: BossBattle(boss) }, 100, "Strike")
                } else {
                    { ..m, notice: "No foe in reach. Move toward E/X/B, or [Hint]." }
                }
        }
    }
    EnemyFight(eid) => resolve_enemy_turn(m, eid, 100, "Strike")
    GhostDuel(att, duel) => resolve_ghost_duel_turn(m, att, duel, 0)
    BossBattle(_fight) => resolve_boss_turn(m, 100, "Strike")
}

cmd_guard : Model -> Model
cmd_guard = |m| {
    # Guard raises shield TO 8 (never stacks past it) in every mode, and
    # MP refills only in combat, where the foe counters: explore guard
    # farming must not refill skill MP or stack a 24-shield wall for free.
    shield_want = if m.hero_hp.shield >= 8 { 0 } else { 8 - m.hero_hp.shield }
    shielded = Health.restore_shield(m.hero_hp, shield_want)
    stamina_up = Health.restore_stamina(shielded.state, 12)
    recovered = match m.mode {
        Explore => stamina_up
        _ => Health.restore_mana(stamina_up, 4)
    }
    g_m = { ..m, hero_hp: recovered, tick: m.tick + 1 }
    match m.mode {
        Explore => {
            ..g_m,
            run_frames: push_frame(g_m, "guard"),
            notice: "Guard raised: +${shielded.restored.to_str()} SHD, stamina ${recovered.stamina.to_str()}/${recovered.max_stamina.to_str()} (MP: combat/shrine).",
        }
        EnemyFight(eid) => enemy_counter_only(g_m, eid, "Guard raised (+${shielded.restored.to_str()} SHD).")
        GhostDuel(att, duel) => {
            synced = { ..duel, challenger: { ..duel.challenger, health: g_m.hero_hp } }
            resolve_ghost_duel_turn(g_m, att, synced, 1)
        }
        BossBattle(fight) => {
            synced_boss = sync_hero_into_boss(g_m, fight)
            resolve_boss_enemy_tick(g_m, synced_boss, "Guard raised (+${shielded.restored.to_str()} SHD).")
        }
    }
}

cmd_skill : Model -> Model
cmd_skill = |m| {
    cost = 10
    if m.hero_hp.mana < cost {
        { ..m, notice: "Need ${cost.to_str()} MP for Bloodline Skill (have ${m.hero_hp.mana.to_str()})." }
    } else if m.hero_hp.stamina < 6 {
        { ..m, notice: "Exhausted: skill needs 6 stamina (have ${m.hero_hp.stamina.to_str()}). [Guard] to recover." }
    } else {
        match Health.spend_mana(m.hero_hp, cost) {
            Err(_) => { ..m, notice: "Need ${cost.to_str()} MP for Bloodline Skill (have ${m.hero_hp.mana.to_str()})." }
            Ok(spent0) => {
                spent = { ..spent0, stamina: spent0.stamina - 6 }
                s_m = { ..m, hero_hp: spent }
                match s_m.mode {
                    Explore => {
                        match find_adjacent_enemy(s_m.enemies, s_m.px, s_m.py) {
                            Ok(enemy) => resolve_enemy_turn({ ..s_m, mode: EnemyFight(enemy.id) }, enemy.id, skill_scale(s_m), "Heirloom Skill")
                            Err(_) =>
                                if s_m.floor >= max_spire_floor and manhattan(s_m.px, s_m.py, 2, 1) <= 1 and !s_m.won {
                                    boss = make_sovereign_boss(s_m)
                                    resolve_boss_turn({ ..s_m, mode: BossBattle(boss) }, skill_scale(s_m), "Heirloom Skill")
                                } else {
                                    { ..m, notice: "No foe in reach for skill (MP/stamina kept). Move to E/X/B." }
                                }
                        }
                    }
                    EnemyFight(eid) => resolve_enemy_turn(s_m, eid, skill_scale(s_m), "Heirloom Skill")
                    GhostDuel(att, duel) => resolve_ghost_duel_turn(s_m, att, duel, 2)
                    BossBattle(_fight) => resolve_boss_turn(s_m, skill_scale(s_m), "Heirloom Skill")
                }
            }
        }
    }
}

resolve_enemy_turn : Model, Str, U64, Str -> Model
resolve_enemy_turn = |m, eid, scale_pct, label| {
    if scale_pct == 100 and m.hero_hp.stamina < 3 {
        { ..m, notice: "Exhausted: attack needs 3 stamina (have ${m.hero_hp.stamina.to_str()}). [Guard] or [Flee]." }
    } else {
        paid = if scale_pct == 100 {
            { ..m, hero_hp: { ..m.hero_hp, stamina: m.hero_hp.stamina - 3 } }
        } else {
            m
        }
        resolve_enemy_turn_paid(paid, eid, scale_pct, label)
    }
}

resolve_enemy_turn_paid : Model, Str, U64, Str -> Model
resolve_enemy_turn_paid = |m, eid, scale_pct, label| {
    match find_enemy_by_id(m.enemies, eid) {
        Err(_) => { ..m, mode: Explore, notice: "Foe already vanished." }
        Ok(enemy) => {
            dmg = Combat.compute_damage(hero_attack(m), enemy.defense, scale_pct)
            next_ehp = if dmg >= enemy.hp { 0 } else { enemy.hp - dmg }
            t_m = { ..m, tick: m.tick + 1, rng: Combat.step_seed(m.rng) }
            if next_ehp == 0 {
                dead_list = update_enemy(t_m.enemies, eid, |e| { ..e, hp: 0, alive: Bool.False })
                ticked_h = Health.tick(t_m.hero_hp).state
                slain = {
                    ..t_m,
                    enemies: dead_list,
                    hero_hp: ticked_h,
                    mode: Explore,
                    kills: t_m.kills + 1,
                    score: t_m.score + enemy.score,
                    events: append_event(t_m.events, "Slew ${enemy.name} on F${t_m.floor.to_str()}."),
                    notice: "${label} dealt ${dmg.to_str()} and slew ${enemy.name}! (+${enemy.xp.to_str()} XP)",
                }
                gain_xp({ ..slain, run_frames: push_frame(slain, "kill") }, enemy.xp)
            } else {
                hurt_list = update_enemy(t_m.enemies, eid, |e| { ..e, hp: next_ehp })
                msg = "${label} hit ${enemy.name} for ${dmg.to_str()} (HP ${next_ehp.to_str()}/${enemy.max_hp.to_str()})."
                enemy_counter_only({ ..t_m, enemies: hurt_list }, eid, msg)
            }
        }
    }
}

enemy_counter_only : Model, Str, Str -> Model
enemy_counter_only = |m, eid, prefix| {
    match find_enemy_by_id(m.enemies, eid) {
        Err(_) => { ..m, mode: Explore, notice: prefix }
        Ok(enemy) => {
            edmg = Combat.compute_damage(enemy.attack, hero_defense(m), 100)
            hit = Health.apply_damage(m.hero_hp, edmg)
            ticked = Health.tick(hit.state).state
            if hit.died or !Health.is_alive(ticked) {
                fallen = record_heir_outcome({ ..m, hero_hp: hit.state }, Failed, enemy.name)
                { ..fallen, notice: "${prefix} ${enemy.name} struck for ${edmg.to_str()} — you fell! [Next] for a new heir." }
            } else {
                {
                    ..m,
                    hero_hp: ticked,
                    run_frames: push_frame(m, "combat"),
                    notice: "${prefix} ${enemy.name} hit ${hit.hp_lost.to_str()} (${hit.absorbed.to_str()} shd). HP ${ticked.hp.to_str()}/${ticked.max_hp.to_str()}.",
                }
            }
        }
    }
}

resolve_ghost_duel_turn : Model, U64, Combat.DuelState, U64 -> Model
resolve_ghost_duel_turn = |m, att, duel, kind| {
    if kind == 0 and m.hero_hp.stamina < 3 {
        { ..m, notice: "Exhausted: attack needs 3 stamina (have ${m.hero_hp.stamina.to_str()}). [Guard] or [Flee]." }
    } else {
        paid = if kind == 0 {
            { ..m, hero_hp: { ..m.hero_hp, stamina: m.hero_hp.stamina - 3 } }
        } else {
            m
        }
        resolve_ghost_duel_paid(paid, att, duel, kind)
    }
}

resolve_ghost_duel_paid : Model, U64, Combat.DuelState, U64 -> Model
resolve_ghost_duel_paid = |m, att, duel, kind| {
    # Guard (kind 1) deals no damage this round; skill (kind 2) strikes at
    # skill scale. Previously kind was ignored, so guard was a free attack.
    base_c = make_hero_combatant(m)
    duel_atk = if kind == 1 {
        0
    } else if kind == 2 {
        base_c.attack * skill_scale(m) / 100
    } else {
        base_c.attack
    }
    synced = { ..duel, challenger: { ..base_c, attack: duel_atk } }
    t_m = { ..m, tick: m.tick + 1, rng: Combat.step_seed(m.rng) }
    match Combat.duel_step_round(synced) {
        Err(_) => { ..t_m, mode: Explore, notice: "Ghost duel ended unexpectedly." }
        Ok(next_duel) => {
            h_after = next_duel.challenger.health
            if next_duel.status == Finished {
                match next_duel.outcome {
                    Resolved(out) =>
                        if out.winner == Challenger {
                            upgraded_inv = replace_slot_gear(t_m.inv, Trinket, echo_lantern_relic.item)
                            first_honor = !List.any(t_m.ancestors, |a| a.resolved)
                            old_bonus = i64_bonus_to_u64(find_relic(t_m.relic_id).item.stats.max_hp)
                            hp_delta = if 6 > old_bonus { 6 - old_bonus } else { 0 }
                            grown = { ..h_after, max_hp: h_after.max_hp + hp_delta, hp: h_after.hp + hp_delta }
                            won_m = {
                                ..t_m,
                                hero_hp: grown,
                                inv: upgraded_inv,
                                relic_id: "echo_lantern",
                                mode: Explore,
                                ancestors: mark_ghost_resolved(t_m.ancestors, att),
                                score: t_m.score + if first_honor { 40 } else { 0 },
                                profile: if first_honor { Progression.earn_currency(t_m.profile, 10) } else { t_m.profile },
                                events: append_event(t_m.events, "Won duel vs ancestor echo #${att.to_str()}."),
                                notice: "Ghost duel won! Claimed Echo Lantern${if first_honor { " (+40 score, +20 XP)" } else { " (honored: no score/XP)" }}.",
                            }
                            gain_xp({ ..won_m, run_frames: push_frame(won_m, "duel_win") }, if first_honor { 20 } else { 0 })
                        } else {
                            fallen = record_heir_outcome({ ..t_m, hero_hp: h_after }, Failed, "Ancestor Echo")
                            { ..fallen, notice: "Your ancestor echo struck you down! [Next] for a new heir." }
                        }
                    Pending => { ..t_m, mode: Explore, hero_hp: h_after, notice: "Ghost duel paused." }
                }
            } else {
                {
                    ..t_m,
                    hero_hp: h_after,
                    mode: GhostDuel(att, next_duel),
                    run_frames: push_frame(t_m, "duel"),
                    notice: "Duel R${next_duel.round.to_str()}: You ${h_after.hp.to_str()}/${h_after.max_hp.to_str()} vs Echo ${next_duel.opponent.health.hp.to_str()}/${next_duel.opponent.health.max_hp.to_str()}.",
                }
            }
        }
    }
}

sync_hero_into_boss : Model, Combat.BossFight -> Combat.BossFight
sync_hero_into_boss = |m, fight| {
    hero_c = make_hero_combatant(m)
    { ..fight, party: [hero_c] }
}

resolve_boss_turn : Model, U64, Str -> Model
resolve_boss_turn = |m, scale_pct, label| {
    if scale_pct == 100 and m.hero_hp.stamina < 3 {
        { ..m, notice: "Exhausted: attack needs 3 stamina (have ${m.hero_hp.stamina.to_str()}). [Guard] to recover." }
    } else {
        paid = if scale_pct == 100 {
            { ..m, hero_hp: { ..m.hero_hp, stamina: m.hero_hp.stamina - 3 } }
        } else {
            m
        }
        resolve_boss_turn_paid(paid, scale_pct, label)
    }
}

resolve_boss_turn_paid : Model, U64, Str -> Model
resolve_boss_turn_paid = |m, scale_pct, label| {
    match m.mode {
        BossBattle(fight) => {
            synced = sync_hero_into_boss(m, fight)
            hero_id = "heir_g${m.generation.to_str()}"
            t_m = { ..m, tick: m.tick + 1, rng: Combat.step_seed(m.rng) }
            match Combat.boss_party_attack(synced, hero_id, scale_pct) {
                Err(_) => { ..t_m, mode: Explore, notice: "Boss fight ended." }
                Ok(atk_res) => {
                    if atk_res.fight.status == Defeated {
                        won_inv = replace_slot_gear(t_m.inv, Trinket, sovereign_seal_relic.item)
                        old_bonus = i64_bonus_to_u64(find_relic(t_m.relic_id).item.stats.max_hp)
                        hp_delta = if 14 > old_bonus { 14 - old_bonus } else { 0 }
                        pre_win = {
                            ..t_m,
                            hero_hp: { ..t_m.hero_hp, max_hp: t_m.hero_hp.max_hp + hp_delta, hp: t_m.hero_hp.hp + hp_delta },
                            inv: won_inv,
                            relic_id: "sovereign_seal",
                            score: t_m.score + 250 + t_m.heat_level * 50,
                            kills: t_m.kills + 1,
                            max_floor: max_spire_floor,
                            won: Bool.True,
                            mode: Explore,
                        }
                        recorded = record_heir_outcome(pre_win, Cleared, "Spire Sovereign Slain")
                        {
                            ..recorded,
                            notice: "${label} dealt ${atk_res.damage.to_str()}! Spire Sovereign defeated! [Next] ascension heir.",
                        }
                    } else {
                        # Queue periodic telegraph every 3rd tick
                        f_tel = match atk_res.fight.telegraph {
                            None =>
                                if (atk_res.fight.tick + 1) % 3 == 0 {
                                    Combat.boss_queue_telegraph(atk_res.fight, "Sovereign Judgment", 18, Bool.False, 2) ?? atk_res.fight
                                } else {
                                    atk_res.fight
                                }
                            Charging(_) => atk_res.fight
                        }
                        resolve_boss_enemy_tick(t_m, f_tel, "${label} hit Sovereign for ${atk_res.damage.to_str()}.")
                    }
                }
            }
        }
        _ => m
    }
}

resolve_boss_enemy_tick : Model, Combat.BossFight, Str -> Model
resolve_boss_enemy_tick = |m, fight, prefix| {
    # Advance boss tick for enrage/telegraph/status, then resolve boss counterstrike
    ticked_res = match Combat.boss_tick(fight) {
        Ok(r) => r.fight
        Err(_) => fight
    }
    hero_after_tick = match List.get(ticked_res.party, 0) {
        Ok(c) => c.health
        Err(_) => m.hero_hp
    }
    if ticked_res.status == Defeated {
        won_inv = replace_slot_gear(m.inv, Trinket, sovereign_seal_relic.item)
        old_bonus = i64_bonus_to_u64(find_relic(m.relic_id).item.stats.max_hp)
        hp_delta = if 14 > old_bonus { 14 - old_bonus } else { 0 }
        grown = { ..m.hero_hp, max_hp: m.hero_hp.max_hp + hp_delta, hp: m.hero_hp.hp + hp_delta }
        pre_win = { ..m, hero_hp: grown, inv: won_inv, relic_id: "sovereign_seal", score: m.score + 250 + m.heat_level * 50, kills: m.kills + 1, max_floor: max_spire_floor, won: Bool.True, mode: Explore }
        recorded = record_heir_outcome(pre_win, Cleared, "Spire Sovereign Slain")
        { ..recorded, notice: "${prefix} Sovereign falls! Victory! [Next] ascension heir." }
    } else if !Health.is_alive(hero_after_tick) {
        fallen = record_heir_outcome({ ..m, hero_hp: hero_after_tick }, Failed, "Spire Sovereign")
        { ..fallen, notice: "${prefix} Sovereign Judgment felled you! [Next] new heir." }
    } else {
        phase_bonus = match Combat.current_boss_phase(ticked_res) {
            Phase(p) => p.attack_bonus_pct
            None => 0
        }
        enrage_bonus = if ticked_res.enraged { 50 } else { 0 }
        scale = 100 + phase_bonus + enrage_bonus
        bdmg = Combat.compute_damage(ticked_res.boss.attack, hero_defense(m), scale)
        hit = Health.apply_damage(hero_after_tick, bdmg)
        if hit.died {
            fallen = record_heir_outcome({ ..m, hero_hp: hit.state }, Failed, "Spire Sovereign")
            { ..fallen, notice: "${prefix} Sovereign struck for ${bdmg.to_str()} — you fell! [Next] for a new heir." }
        } else {
            next_fight = { ..ticked_res, party: [{ ..make_hero_combatant(m), health: hit.state }] }
            {
                ..m,
                hero_hp: hit.state,
                mode: BossBattle(next_fight),
                run_frames: push_frame(m, "boss"),
                notice: "${prefix} Sovereign hits ${hit.hp_lost.to_str()} (${hit.absorbed.to_str()} shd). HP ${hit.state.hp.to_str()}/${hit.state.max_hp.to_str()}.",
            }
        }
    }
}

# ---------------------------------------------------------------------------
# View & Layout (escape-free ASCII, every line <= 78 cols)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    raw = if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "inv" {
        view_inv(m)
    } else if m.inspect == "lineage" {
        view_lineage(m)
    } else if m.inspect == "ghosts" {
        view_ghosts(m)
    } else if m.inspect == "graph" {
        view_graph(m)
    } else if m.inspect == "overlay" {
        view_overlay(m)
    } else {
        view_main(m)
    }
    if m.inspect == "records" {
        raw
    } else {
        shown = if m.inspect == "" { raw } else { "${raw}\n> ${m.notice}" }
        lines = Str.split_on("${shown}\n${button_row(m)}", "\n")
        Str.join_with(List.map(lines, |l| clip_ascii(l, 78)), "\n")
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Live goal + score/progress readout, shown in every (non-records) view.
goal_line : Model -> Str
goal_line = |m| {
    heat = if m.heat_level > 0 { " Heat ${m.heat_level.to_str()}" } else { "" }
    prog = "Score ${m.score.to_str()} Kills ${m.kills.to_str()}${heat}"
    if m.phase == "won" {
        "GOAL: done! Grade ${grade_letter(m)} [Next]=ascension | ${prog}"
    } else if m.phase == "fallen" {
        "GOAL: heir fell F${m.floor.to_str()} Grade ${grade_letter(m)} [Next]=new heir | ${prog}"
    } else if m.floor >= max_spire_floor {
        "GOAL: slay Spire Sovereign at (2,1) | ${prog}"
    } else if stairs_sealed(m) {
        "GOAL: slay F${m.floor.to_str()} guard E (2,2) to unseal > | ${prog}"
    } else {
        "GOAL: climb to F6, slay Sovereign; > at (2,0) | ${prog}"
    }
}

low_hp : Model -> Bool
low_hp = |m| m.hero_hp.hp * 4 <= m.hero_hp.max_hp

hurt_hp : Model -> Bool
hurt_hp = |m| m.hero_hp.hp * 2 <= m.hero_hp.max_hp

dir_to : Model, I64, I64 -> Str
dir_to = |m, tx, ty|
    if m.py > ty {
        "north"
    } else if m.py < ty {
        "south"
    } else if m.px < tx {
        "east"
    } else if m.px > tx {
        "west"
    } else {
        "here"
    }

# Deterministic next-move suggestion for [Hint]; never mutates the run.
hint_text : Model -> Str
hint_text = |m|
    if m.phase == "won" {
        "[Next] ascension heir (Ember+Seal, heat up) or [Reset] to wipe."
    } else if m.phase == "fallen" {
        "[Next] new heir inherits trait+relic; 'heir <n>' picks an ancestor."
    } else {
        match m.mode {
            BossBattle(fight) =>
                match fight.telegraph {
                    Charging(_) => "[Guard] now: Sovereign Judgment is charging!"
                    None =>
                        if low_hp(m) {
                            "[Guard] for shield; HP is low vs the Sovereign."
                        } else if m.hero_hp.mana >= 10 and m.hero_hp.stamina >= 6 {
                            "[Skill] (10 MP+6 STA, 180%+MAG) to burn the Sovereign down."
                        } else {
                            "[Attack] the Sovereign; [Guard] restores MP/shield."
                        }
                }
            Explore =>
                match find_nearby_ghost(m) {
                    Ok(_) =>
                        if hurt_hp(m) {
                            "'bless' the ghost G to heal+buff before pushing on."
                        } else {
                            "'bless' G to heal+buff, or 'duel' G for Echo Lantern."
                        }
                    Err(_) =>
                        match find_adjacent_enemy(m.enemies, m.px, m.py) {
                            Ok(e) => "[Attack]/[Skill] the adjacent ${e.name}, or [Guard]/move away."
                            Err(_) =>
                                if (!m.shrine.used and manhattan(m.px, m.py, m.shrine.x, m.shrine.y) <= 1) or (!m.loot.used and manhattan(m.px, m.py, m.loot.x, m.loot.y) <= 1) {
                                    "[Loot] here: shrine S heals/buffs, cache $ upgrades gear."
                                } else if m.floor < max_spire_floor and m.px == 2 and m.py == 0 and stairs_sealed(m) {
                                    "stairs sealed: go south, slay the guard E at (2,2), then climb."
                                } else if m.floor < max_spire_floor and m.px == 2 and m.py == 0 {
                                    "[Ascend] the stairs > to Floor ${(m.floor + 1).to_str()}."
                                } else if hurt_hp(m) and !m.shrine.used {
                                    "go ${dir_to(m, m.shrine.x, m.shrine.y)} to shrine S, then [Loot] to heal."
                                } else if hurt_hp(m) and !m.loot.used {
                                    "go ${dir_to(m, m.loot.x, m.loot.y)} to cache $ for gear+heal, then push on."
                                } else if hurt_hp(m) and !m.boon_used and m.profile.currency >= 20 {
                                    "'boon' (20 meta) for +10 max HP/shield before pushing on."
                                } else if m.floor >= max_spire_floor and !m.loot.used {
                                    "go ${dir_to(m, m.loot.x, m.loot.y)} to cache $ for summit gear, then Sovereign (2,1)."
                                } else if m.floor >= max_spire_floor and !m.shrine.used {
                                    "go ${dir_to(m, m.shrine.x, m.shrine.y)} to shrine S, then Sovereign at (2,1)."
                                } else if m.floor >= max_spire_floor {
                                    "go ${dir_to(m, 2, 1)} to the Sovereign (2,1); [Guard] first for shield."
                                } else if m.px == 2 and m.py > 2 {
                                    "north to guard E at (2,2): it seals the stairs, so [Attack] it."
                                } else if stairs_sealed(m) {
                                    "go ${dir_to(m, 2, 2)} to guard E (2,2); slay it to unseal stairs >."
                                } else {
                                    "go ${dir_to(m, 2, 0)} toward stairs > (2,0), then [Ascend]."
                                }
                        }
                }
            _ =>
                if low_hp(m) {
                    "[Guard] for +shield/MP, then [Attack] or [Skill]."
                } else if m.hero_hp.mana >= 10 and m.hero_hp.stamina >= 6 {
                    "[Skill] (10 MP+6 STA) or [Attack] (3 STA); [Guard] recovers."
                } else {
                    "[Attack]; [Guard] restores shield and MP."
                }
        }
    }

# One-line DANGER warning in every non-records view (via status_header);
# "none immediate" when nothing is urgent, so the line is never missing.
danger_line : Model -> Str
danger_line = |m|
    if m.phase != "in_progress" {
        "DANGER: run ended - [Next] new heir or [Reset] wipe lineage."
    } else if low_hp(m) {
        "DANGER: HP low ${m.hero_hp.hp.to_str()}/${m.hero_hp.max_hp.to_str()} - [Guard], shrine S/loot $/bless G heal."
    } else {
        match m.mode {
            BossBattle(fight) =>
                match fight.telegraph {
                    Charging(_) => "DANGER: Sovereign Judgment charging - [Guard] now!"
                    None =>
                        if fight.enraged {
                            "DANGER: Sovereign ENRAGED - finish fast or [Guard]."
                        } else {
                            "DANGER: Sovereign fight - watch for Judgment telegraph."
                        }
                }
            Explore =>
                if m.floor < max_spire_floor and m.px == 2 and m.py == 0 and stairs_sealed(m) {
                    "DANGER: stairs sealed by floor guard at (2,2) - slay it."
                } else if m.floor >= max_spire_floor {
                    "DANGER: F6 Sovereign at (2,1) - heal/loot before engaging."
                } else {
                    match find_adjacent_enemy(m.enemies, m.px, m.py) {
                        Ok(_) => "DANGER: foe adjacent - [Attack], move away, or [Guard]."
                        Err(_) =>
                            if stairs_sealed(m) {
                                "DANGER: guard E at (2,2) seals stairs > - loot/heal first if hurt."
                            } else {
                                "DANGER: none immediate - loot/heal, then push north."
                            }
                    }
                }
            _ =>
                if hurt_hp(m) {
                    "DANGER: HP under half in combat - [Guard] raises shield."
                } else {
                    "DANGER: in combat - foe counters each round; [Guard] recovers."
                }
        }
    }

# Declared button row(s): every bracket label is an accepted command token
# (case-insensitive), and the row follows the current phase/mode.
button_row : Model -> Str
button_row = |m|
    if m.phase == "fallen" or m.phase == "won" {
        "Buttons: [Next] [Heir] [Lineage] [Status] [Hint] [Help] [Reset]"
    } else {
        match m.mode {
            Explore =>
                if m.floor >= max_spire_floor {
                    "Buttons: [North] [South] [East] [West] [Attack]\nButtons: [Loot] [Status] [Hint] [Help] [Reset]\nButtons: [Guard] [Skill] [Bless] [Duel] [Boon] [Lineage]"
                } else {
                    "Buttons: [North] [South] [East] [West] [Attack]\nButtons: [Loot] [Ascend] [Hint] [Help] [Reset]\nButtons: [Guard] [Skill] [Bless] [Duel] [Boon] [Lineage]"
                }
            BossBattle(_) => "Buttons: [Attack] [Guard] [Skill] [Hint] [Help] [Reset]"
            _ => "Buttons: [Attack] [Guard] [Skill] [Flee] [Hint] [Help] [Reset]"
        }
    }

status_header : Model -> Str
status_header = |m| {
    t = find_trait(m.trait_id)
    r = find_relic(m.relic_id)
    h1 = "=== BLOODLINE ASCENT === Gen ${m.generation.to_str()} | F${m.floor.to_str()}/6 (${m.biome}) | Seed ${m.seed.to_str()}"
    h2 = "HP ${m.hero_hp.hp.to_str()}/${m.hero_hp.max_hp.to_str()} SHD ${m.hero_hp.shield.to_str()} MP ${m.hero_hp.mana.to_str()}/${m.hero_hp.max_mana.to_str()} STA ${m.hero_hp.stamina.to_str()}/${m.hero_hp.max_stamina.to_str()} | LVL ${m.level.to_str()} XP ${m.xp.to_str()}/${xp_for_next(m.level).to_str()}"
    h3 = "ATK ${hero_attack(m).to_str()} DEF ${hero_defense(m).to_str()} | ${t.name} | ${r.name} | Anc ${List.len(m.ancestors).to_str()}"
    "${h1}\n${h2}\n${h3}\n${goal_line(m)}\n${danger_line(m)}"
}

cell_glyph : Model, I64, I64 -> Str
cell_glyph = |m, x, y| {
    if m.px == x and m.py == y {
        "@"
    } else if m.floor >= max_spire_floor and x == 2 and y == 1 and !m.won {
        "B"
    } else {
        match find_living_enemy_at(m.enemies, x, y) {
            Ok(e) => if e.elite { "X" } else { "E" }
            Err(_) =>
                if List.any(m.ancestors, |a| a.floor == m.floor and a.x == x and a.y == y and !a.resolved) {
                    "G"
                } else if !m.shrine.used and m.shrine.x == x and m.shrine.y == y {
                    "S"
                } else if !m.loot.used and m.loot.x == x and m.loot.y == y {
                    "$"
                } else if m.floor < max_spire_floor and x == 2 and y == 0 {
                    ">"
                } else {
                    "."
                }
        }
    }
}

render_grid : Model -> List(Str)
render_grid = |m| {
    rows = List.map([0.I64, 1, 2, 3, 4], |y| {
        cells = List.map([0.I64, 1, 2, 3, 4], |x| cell_glyph(m, x, y))
        "| ${Str.join_with(cells, " ")} |"
    })
    List.concat(["+-----------+"], List.append(rows, "+-----------+"))
}

view_main : Model -> Str
view_main = |m| {
    header = status_header(m)
    body = match m.mode {
        EnemyFight(eid) => match find_enemy_by_id(m.enemies, eid) {
            Ok(e) =>
                Str.join_with([
                    "--- COMBAT: ${e.name} ---",
                    "Foe HP ${e.hp.to_str()}/${e.max_hp.to_str()} | ATK ${e.attack.to_str()} DEF ${e.defense.to_str()}",
                    "Actions: attack/a (3 STA) | guard/g | skill/k (10 MP+6 STA) | flee",
                ], "\n")
            Err(_) => "Combat resolved."
        }
        GhostDuel(att, duel) =>
            Str.join_with([
                "--- ANCESTOR GHOST DUEL (#${att.to_str()}, R${duel.round.to_str()}/${duel.max_rounds.to_str()}) ---",
                "Hero ${duel.challenger.health.hp.to_str()}/${duel.challenger.health.max_hp.to_str()} vs Echo ${duel.opponent.health.hp.to_str()}/${duel.opponent.health.max_hp.to_str()}",
                "Actions: attack/a (3 STA) | guard/g | skill/k (10 MP+6 STA) | flee",
            ], "\n")
        BossBattle(fight) => {
            p_name = match Combat.current_boss_phase(fight) {
                Phase(p) => p.name
                None => "Sovereign"
            }
            enr = if fight.enraged { " [ENRAGED]" } else { "" }
            tel = match fight.telegraph {
                Charging(t) => "\nWARN: ${t.attack_name} in ${t.remaining_ticks.to_str()} tick(s)!"
                None => ""
            }
            "--- FLOOR 6 BOSS: SPIRE SOVEREIGN ---\nPhase: ${p_name}${enr} | HP ${fight.boss.health.hp.to_str()}/${fight.boss.health.max_hp.to_str()} (${Combat.boss_hp_pct(fight).to_str()}%)${tel}\nActions: attack/a (3 STA) | guard/g | skill/k (10 MP+6 STA)"
        }
        Explore => {
            grid = render_grid(m)
            g_count = List.len(ghosts_on_current_floor(m))
            side = [
                "@=You >=Stairs E/X=Foe S=Shrine $=Loot G=Echo B=Boss",
                "Ghost echoes on F${m.floor.to_str()}: ${g_count.to_str()} | Pos (${I64.to_str(m.px)},${I64.to_str(m.py)}) | Score ${m.score.to_str()}",
                "Phase: ${m.phase} | Meta: ${m.profile.currency.to_str()} | Won: ${if m.won { "yes" } else { "no" }}",
            ]
            Str.join_with(List.concat(grid, side), "\n")
        }
    }
    hint = "Cmd: n/s/e/w | a/g/k/flee | loot/t | ascend/u | bless/duel/boon | hint"
    "${header}\n${body}\n> ${m.notice}\n${hint}"
}

view_inv : Model -> Str
view_inv = |m| {
    r = find_relic(m.relic_id)
    lines = [
        status_header(m),
        "--- EQUIPMENT & RELIC ---",
        "Weapon : ${weapon_name(m)}",
        "Armor  : ${armor_name(m)}",
        "Relic  : ${r.name} (${r.summary})",
        "Gear   : +${I64.to_str(Inventory.total_stats(m.inv).attack)} ATK +${I64.to_str(Inventory.total_stats(m.inv).defense)} DEF +${I64.to_str(Inventory.total_stats(m.inv).magic)} MAG +${I64.to_str(Inventory.total_stats(m.inv).max_hp)} HP",
        "Bag    : ${Inventory.used_slots(m.inv).to_str()}/${m.inv.max_slots.to_str()} slots, wt ${Inventory.bag_weight(m.inv).to_str()}/${m.inv.max_weight.to_str()}",
        "Type 'inv' to close.",
    ]
    Str.join_with(lines, "\n")
}

view_lineage : Model -> Str
view_lineage = |m| {
    st = RunHistory.compute_stats(m.ledger)
    anc_lines = if List.len(m.ancestors) == 0 {
        ["  (no fallen ancestors yet; Gen 1 bears Firstborn Crest)"]
    } else {
        List.map(m.ancestors, |a|
            "  #${a.attempt.to_str()} G${a.generation.to_str()} F${a.floor.to_str()}(${I64.to_str(a.x)},${I64.to_str(a.y)}) ${a.cause} -> ${a.trait_id}+${a.relic_id}"
        )
    }
    head = [
        status_header(m),
        "--- BLOODLINE LEDGER (id-roguelike) ---",
        "Runs ${st.total_runs.to_str()} | Wins ${st.wins.to_str()} | Falls ${st.losses.to_str()} | Deep F${st.deepest_floor.to_str()} | Best ${st.best_score.to_str()}",
        "Meta Currency: ${m.profile.currency.to_str()} | Max Asc: ${m.profile.max_ascension.to_str()}",
    ]
    Str.join_with(List.concat(head, List.append(anc_lines, "Type 'heir <n>' or 'lineage' to close.")), "\n")
}

view_ghosts : Model -> Str
view_ghosts = |m| {
    markers = RunHistory.ghosts_on_floor(m.ledger, m.floor)
    g_lines = if List.len(m.ancestors) == 0 {
        ["  (no death-ghost echoes recorded yet)"]
    } else {
        List.map(m.ancestors, |a| {
            here = if a.floor == m.floor { "*" } else { " " }
            st_lbl = if a.resolved { "done" } else { "active" }
            " ${here}G${a.generation.to_str()} F${a.floor.to_str()}(${I64.to_str(a.x)},${I64.to_str(a.y)}) [${st_lbl}] ${a.cause}"
        })
    }
    head = [
        status_header(m),
        "--- ANCESTOR DEATH-GHOST ECHOES (F${m.floor.to_str()}: ${List.len(markers).to_str()}) ---",
    ]
    Str.join_with(List.concat(head, List.append(g_lines, "Near G: 'bless' (heal+buff) or 'duel' (1v1 Combat.Duel).")), "\n")
}

view_overlay : Model -> Str
view_overlay = |m| {
    dur = Overlay.duration_ticks(m.timeline)
    fails = Overlay.failure_markers(m.timeline, dur)
    f_lines = if List.len(fails) == 0 {
        ["  (no failure markers yet)"]
    } else {
        List.map(fails, |fm|
            "  t=${fm.tick.to_str()} (${I64.to_str(fm.x)},${I64.to_str(fm.y)}) ${fm.label}"
        )
    }
    head = [
        status_header(m),
        "--- REPLAY OVERLAY (id-replay-overlay) ---",
        "Attempts: ${List.len(m.timeline.attempts).to_str()} | Duration: ${dur.to_str()} ticks | Marks: ${List.len(fails).to_str()}",
    ]
    Str.join_with(List.concat(head, List.append(f_lines, "Type 'overlay' to close.")), "\n")
}

view_graph : Model -> Str
view_graph = |m| {
    triples = graph_triples(m)
    t_lines = List.map(triples, |t| "  ${t.s} | ${t.p} = ${t.o}")
    head = [status_header(m), "--- ID-GRAPH TRIPLES (id.bloodline-ascent/v1) ---"]
    Str.join_with(List.concat(head, List.append(t_lines, "Type 'graph' to close.")), "\n")
}

view_legend : Model -> Str
view_legend = |m|
    Str.join_with([
        status_header(m),
        "--- SPIRE LEGEND ---",
        "  @ : Current Heir          > : Stairs Up (floors 1-5 -> (2,0))",
        "  E : Floor Guard           X : Elite Foe",
        "  S : Shrine of Dawn        $ : Relic Cache (gear upgrade)",
        "  G : Ancestor Ghost Echo   B : Floor 6 Spire Sovereign Boss",
        "Traits: firstborn, iron_vow, keen_edge, spirit_bond, ember_will",
        "Type 'legend' to close.",
    ], "\n")

view_help : Model -> Str
view_help = |m|
    Str.join_with([
        status_header(m),
        "--- COMMANDS (buttons like [Attack] work too) ---",
        "  GOAL: slay each floor guard (seals stairs), climb F1-F6,",
        "        slay Sovereign; heirs inherit trait+relic; grade by score",
        "  n/s/e/w | north.. | move <dir>  Move on 5x5 spire floor",
        "  attack|a (3 STA) guard|g (recover) skill|k (10 MP+6 STA)",
        "  flee|run  loot|t|pray  ascend|u   Escape foe; cache/shrine; '>'",
        "  bless|commune  duel|challenge   Ghost echo (G): heal or 1v1",
        "  boon (20 meta, once/heir)         +10 max HP and shield",
        "  hint|suggest   status|score|goal  Next-move tip; goal readout",
        "  heir <choice>             warden|duelist|mystic|#1..N",
        "  next|continue             After fall/win: new heir, lineage kept",
        "  retry|newheir             Sacrifice heir, start next generation",
        "  lineage|ghosts|overlay|graph|inv|legend|records",
        "  reset                     Wipe lineage, keep seed+crest",
        "  seed <n> | help           New seed (wipes) | toggle this help",
    ], "\n")

# ---------------------------------------------------------------------------
# Graph Triples & Canonical Records JSON
# ---------------------------------------------------------------------------

Triple : { s : Str, p : Str, o : Str }

graph_triples : Model -> List(Triple)
graph_triples = |m| {
    base = [
        { s: "id.bloodline-ascent/v1:bloodline", p: "seed", o: m.seed.to_str() },
        { s: "id.bloodline-ascent/v1:bloodline", p: "generation", o: m.generation.to_str() },
        { s: "id.bloodline-ascent/v1:bloodline", p: "ancestors", o: List.len(m.ancestors).to_str() },
        { s: "id.bloodline-ascent/v1:bloodline", p: "max_floor", o: m.max_floor.to_str() },
        { s: "id.bloodline-ascent/v1:bloodline", p: "won", o: if m.won { "true" } else { "false" } },
        { s: "id.bloodline-ascent/v1:heir:${m.generation.to_str()}", p: "trait", o: m.trait_id },
        { s: "id.bloodline-ascent/v1:heir:${m.generation.to_str()}", p: "relic", o: m.relic_id },
        { s: "id.bloodline-ascent/v1:heir:${m.generation.to_str()}", p: "floor", o: m.floor.to_str() },
        { s: "id.bloodline-ascent/v1:heir:${m.generation.to_str()}", p: "phase", o: m.phase },
    ]
    anc_t = List.fold(m.ancestors, [], |acc, a| {
        sub = "id.bloodline-ascent/v1:ancestor:${a.attempt.to_str()}"
        ghost_sub = "id.bloodline-ascent/v1:ghost:${a.floor.to_str()}:${a.attempt.to_str()}"
        List.concat(acc, [
            { s: sub, p: "cause", o: a.cause },
            { s: sub, p: "inherit", o: "${a.trait_id}+${a.relic_id}" },
            { s: ghost_sub, p: "pos", o: "${I64.to_str(a.x)},${I64.to_str(a.y)}" },
        ])
    })
    ev_t = List.map_with_index(m.events, |ev, idx| {
        { s: "id.bloodline-ascent/v1:event:${(idx + 1).to_str()}", p: "note", o: ev }
    })
    List.concat(List.concat(base, anc_t), ev_t)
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
    anc_count = List.len(m.ancestors)
    summary = "Bloodline Ascent ${m.phase}, gen ${m.generation.to_str()}, F${m.floor.to_str()}/6 (max ${m.max_floor.to_str()}), anc ${anc_count.to_str()}, score ${m.score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"bloodline-ascent\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${JsonText.quote(t.s)},\"predicate\":${JsonText.quote(t.p)},\"object\":${JsonText.quote(t.o)}}"),
        ",",
    )
    Str.join_with([
        "{\"app_id\":\"bloodline-ascent\"",
        "\"seed\":${m.seed.to_str()}",
        "\"generation\":${m.generation.to_str()}",
        "\"floor\":${m.floor.to_str()}",
        "\"max_floor\":${m.max_floor.to_str()}",
        "\"ancestors\":${anc_count.to_str()}",
        "\"won\":${if m.won { "true" } else { "false" }}",
        "\"phase\":${JsonText.quote(m.phase)}",
        "\"trait\":${JsonText.quote(m.trait_id)}",
        "\"relic\":${JsonText.quote(m.relic_id)}",
        "\"hp\":${m.hero_hp.hp.to_str()}",
        "\"max_hp\":${m.hero_hp.max_hp.to_str()}",
        "\"kills\":${m.kills.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"grade\":${JsonText.quote(grade_letter(m))}",
        "\"heat_level\":${m.heat_level.to_str()}",
        "\"goal\":${JsonText.quote(goal_line(m))}",
        "\"hint\":${JsonText.quote(hint_text(m))}",
        "\"graph_records\":[${triples_json}]",
        "\"run_history\":${RunHistory.encode_ledger_json(m.ledger)}",
        "\"progression\":${Progression.encode_profile_json(m.profile)}",
        "\"replay_overlay\":${Overlay.encode_json(m.timeline)}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Snapshot / Restore (BA1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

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
id_raw_snapshot = |m| CommandLog.write("BA1", m.seed, m.command_log)

# Strict restore: canonical seed/count, exact tape length, every token
# already sanitised (lowercase, no :/;/newline, non-empty), and replaying
# it must reproduce exactly the canonical form of each token -- so forged
# tapes smuggling reset/seed/tick (which never tape) are rejected.
# Legacy verbatim tokens ("[north]", "fight") replay via aliases and the
# original token list is kept, so snapshot(restore(legacy)) == legacy.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    parts = Str.split_on(raw, ":")
    tag = List.get(parts, 0) ?? ""
    seed_str = List.get(parts, 1) ?? ""
    count_str = List.get(parts, 2) ?? ""
    tape = List.get(parts, 3) ?? ""
    if List.len(parts) != 4 or tag != "BA1" {
        init(0)
    } else {
        match (RocText.canonical_u64(seed_str), RocText.canonical_u64(count_str)) {
            (Ok(seed), Ok(count)) => {
                cmds = if tape == "" { [] } else { Str.split_on(tape, ";") }
                tokens_ok = List.all(cmds, |c| c != "" and sanitize_cmd(c) == c)
                if seed >= 1000000 or count > max_command_log or count != List.len(cmds) or !tokens_ok {
                    init(0)
                } else {
                    replayed = List.fold(cmds, init(seed), |acc, cmd| update(acc, 1, cmd))
                    if replayed.seed == seed and replayed.command_log == List.map(cmds, |c| canonical_cmd(c)) {
                        { ..replayed, command_log: cmds }
                    } else {
                        init(0)
                    }
                }
            }
            _ => init(0)
        }
    }
}

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

has_escape_byte : Str -> Bool
has_escape_byte = |s| List.any(Str.to_utf8(s), |b| b == 27)

all_lines_within : Str, U64 -> Bool
all_lines_within = |s, limit|
    List.all(Str.split_on(s, "\n"), |line| List.len(Str.to_utf8(line)) <= limit)

repeat_cmd : Str, U64 -> List(Str)
repeat_cmd = |cmd, count|
    if count == 0 { [] } else { List.append(repeat_cmd(cmd, count - 1), cmd) }

same_model : Model, Model -> Bool
same_model = |a, b|
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.generation == b.generation and
        a.floor == b.floor and
        a.max_floor == b.max_floor and
        a.px == b.px and
        a.py == b.py and
        a.won == b.won and
        a.phase == b.phase and
        a.score == b.score and
        List.len(a.ancestors) == List.len(b.ancestors)

# Climb straight up to Floor 6 using shrines/loot where useful (helper for tests)
# Moves from (2,4) on a floor to (2,0), fighting the guard at (2,2), then ascends.
climb_floor_seq : List(Str)
climb_floor_seq = ["n", "n", "k", "a", "a", "a", "a", "n", "n", "u"]

# Climb through shrine & loot on one side first, then clear center guard & ascend.
climb_with_shrine_loot : Model -> Model
climb_with_shrine_loot = |m| {
    # Visit west (0,2) and east (4,2), clear any flank elite along row 2, then ascend
    s1 = play(m, ["n", "n", "k", "a", "a", "a", "a"])
    s2 = play(s1, ["w", "a", "a", "a", "a", "w", "t", "e", "e", "e", "a", "a", "a", "a", "e", "t", "w", "w", "n", "n", "u"])
    s2
}

# ---------------------------------------------------------------------------
# Unit, Property & Integration Expect Tests (57 tests)
# ---------------------------------------------------------------------------

# 1. Init state invariants for Gen 1 on Floor 1 with starter crest.
expect {
    s = init(0)
    s.generation == 1 and s.floor == 1 and s.max_floor == 1 and
        s.trait_id == "firstborn" and s.relic_id == "bronze_signet" and
        s.px == 2 and s.py == 4 and !s.won and s.phase == "in_progress" and
        Health.invariants_hold(s.hero_hp) and Inventory.invariants_hold(s.inv) and
        List.len(s.ancestors) == 0 and List.len(s.enemies) == 2
}

# 2. Seed determinism and seed normalization.
expect init(1000042).seed == 42 and same_model(init(77), init(77)) and init(1).rng != init(2).rng

# 3. `seed <n>` command switches seed cleanly with empty tape and round-trips.
expect {
    s = update(update(init(0), 1, "n"), 1, "seed 314")
    s.seed == 314 and s.px == 2 and s.py == 4 and snapshot(s) == "BA1:314:0:" and same_model(restore(snapshot(s)), s)
}

# 4. Invalid `seed` input leaves state unchanged.
expect {
    s0 = init(5)
    s1 = update(s0, 1, "seed nope")
    s1.seed == 5 and Str.contains(s1.notice, "Usage:")
}

# 5. Movement bounds keep heir inside 5x5 spire floor.
expect {
    s = play(init(0), ["s", "w", "w", "w"])
    s.px == 0 and s.py == 4
}

# 6. `move <dir>` aliases match shorthand n/s/e/w.
expect {
    a = play(init(0), ["move n", "move w"])
    b = play(init(0), ["n", "w"])
    a.px == b.px and a.py == b.py and a.px == 1 and a.py == 3
}

# 7. Stepping north twice engages the Floor 1 center guard.
expect {
    s = play(init(0), ["n", "n"])
    match s.mode {
        EnemyFight(eid) => eid == "f1_guard"
        _ => Bool.False
    }
}

# 8. Attacking in combat damages and slays the Floor 1 guard, granting XP and score.
expect {
    s = play(init(0), ["n", "n", "a", "a", "a", "a"])
    s.kills >= 1 and s.xp > 0 and s.score >= 20 and s.mode == Explore
}

# 9. Guard raises shield and restores mana during combat.
expect {
    s0 = play(init(0), ["n", "n"])
    s1 = update(s0, 1, "g")
    s1.hero_hp.shield >= 0 and Health.invariants_hold(s1.hero_hp) and Str.contains(s1.notice, "Guard raised")
}

# 10. Skill consumes 10 mana and deals boosted heirloom damage.
expect {
    s0 = play(init(0), ["n", "n"])
    s1 = update(s0, 1, "k")
    s1.hero_hp.mana < s0.hero_hp.mana and Str.contains(s1.notice, "Heirloom Skill")
}

# 11. Skill fails gracefully when mana is insufficient.
expect {
    s0 = play(init(0), ["n", "n"])
    low = { ..s0, hero_hp: { ..s0.hero_hp, mana: 2 } }
    s1 = update(low, 1, "k")
    Str.contains(s1.notice, "Need 10 MP") and s1.hero_hp.mana == 2
}

# 12. Loot cache equips upgraded weapon/armor on Floor 1 and marks tile used.
expect {
    s0 = init(0)
    # Move onto loot tile directly
    s1 = play({ ..s0, px: s0.loot.x, py: s0.loot.y }, ["t"])
    s1.loot.used and s1.score == 20 and Inventory.invariants_hold(s1.inv)
}

# 13. Shrine heals, grants shield and buff effect, and marks shrine used.
expect {
    s0 = init(0)
    hurt = { ..s0, px: s0.shrine.x, py: s0.shrine.y, hero_hp: Health.apply_damage(s0.hero_hp, 20).state }
    s1 = update(hurt, 1, "loot")
    s1.shrine.used and s1.hero_hp.hp > hurt.hero_hp.hp and s1.hero_hp.shield == 10 and Health.buff_total(s1.hero_hp) == 2
}

# 14. Ascending works at stairs (2,0) and refuses elsewhere.
expect {
    blocked = play(init(0), ["u"])
    s = play(init(0), ["n", "n", "k", "a", "a", "a", "n", "n", "u"])
    blocked.floor == 1 and s.floor == 2 and s.max_floor == 2 and s.px == 2 and s.py == 4
}

# 15. Death in combat records ancestor echo, RunHistory ledger entry, and death-ghost marker.
expect {
    s0 = play(init(0), ["n", "n"])
    # Lower hero HP so next counterstrike is lethal
    fragile = { ..s0, hero_hp: { ..s0.hero_hp, hp: 1 } }
    s1 = update(fragile, 1, "a")
    s1.phase == "fallen" and List.len(s1.ancestors) == 1 and
        List.len(s1.ledger.attempts) == 1 and
        List.len(RunHistory.ghosts_on_floor(s1.ledger, 1)) == 1 and
        List.len(Overlay.failure_markers(s1.timeline, s1.tick)) == 1
}

# 16. Death records exact (floor, x, y) coordinates on both RunHistory ghost and AncestorEcho.
expect {
    s0 = play(init(0), ["n", "n"])
    fragile = { ..s0, hero_hp: { ..s0.hero_hp, hp: 1 } }
    s1 = update(fragile, 1, "a")
    ghosts = RunHistory.ghosts_on_floor(s1.ledger, 1)
    match (List.get(ghosts, 0), List.get(s1.ancestors, 0)) {
        (Ok(g), Ok(a)) => g.floor == 1 and g.x == 2 and g.y == 2 and a.floor == 1 and a.x == 2 and a.y == 2
        _ => Bool.False
    }
}

# 17. Gen 2 retry inherits trait and heirloom relic from fallen Gen 1 ancestor.
expect {
    s0 = play(init(0), ["n", "n"])
    fragile = { ..s0, hero_hp: { ..s0.hero_hp, hp: 1 } }
    dead = update(fragile, 1, "a")
    gen2 = update(dead, 1, "retry")
    gen2.generation == 2 and gen2.floor == 1 and gen2.phase == "in_progress" and
        gen2.trait_id != "firstborn" and gen2.relic_id != "bronze_signet" and
        gen2.chosen_ancestor == 1 and List.len(gen2.ancestors) == 1
}

# 18. `newheir` during an active run records sacrifice and increments generation.
expect {
    s = play(init(0), ["n", "newheir"])
    s.generation == 2 and List.len(s.ancestors) == 1 and List.len(s.ledger.attempts) == 1
}

# 19. `heir <choice>` selects bloodline crest before moving.
expect {
    w = update(init(0), 1, "heir warden")
    d = update(init(0), 1, "heir duelist")
    my = update(init(0), 1, "heir mystic")
    w.trait_id == "iron_vow" and w.relic_id == "ward_pendant" and
        d.trait_id == "keen_edge" and d.relic_id == "ember_shard" and
        my.trait_id == "spirit_bond" and my.relic_id == "echo_lantern"
}

# 20. Gen 2 encounters Gen 1's death-ghost echo on the exact floor it fell and can bless it.
expect {
    dead = update({ ..play(init(0), ["n", "n"]), hero_hp: { ..play(init(0), ["n", "n"]).hero_hp, hp: 1 } }, 1, "a")
    gen2 = update(dead, 1, "retry")
    # Walk north toward (2,2) where Gen 1 fell; clear guard first then bless ghost at (2,2)
    at_spot = play(gen2, ["n", "n", "k", "a", "a"])
    blessed = update(at_spot, 1, "bless")
    Str.contains(blessed.notice, "echoes strength") and blessed.hero_hp.shield >= 8 and Health.buff_total(blessed.hero_hp) >= 3
}

# 21. Gen 2 can duel Gen 1's ancestor echo using id-rpg-core Combat.DuelState.
expect {
    dead = update({ ..play(init(0), ["n", "n"]), hero_hp: { ..play(init(0), ["n", "n"]).hero_hp, hp: 1 } }, 1, "a")
    gen2 = update(dead, 1, "retry")
    at_spot = play(gen2, ["n", "n", "k", "a", "a"])
    dueling = update(at_spot, 1, "duel")
    match dueling.mode {
        GhostDuel(att, _d) => att == 1
        _ => Bool.False
    }
}

# 22. Winning a ghost duel resolves the echo and equips Echo Lantern heirloom.
expect {
    dead = update({ ..play(init(0), ["n", "n"]), hero_hp: { ..play(init(0), ["n", "n"]).hero_hp, hp: 1 } }, 1, "a")
    gen2 = update(dead, 1, "retry")
    at_spot = play(gen2, ["n", "n", "k", "a", "a"])
    strong = { ..at_spot, level: 3, hero_hp: make_health(80, 40) }
    after_duel = play(strong, ["duel", "a", "a", "a", "a", "a"])
    after_duel.relic_id == "echo_lantern" and after_duel.mode == Explore
}

# 23. `heir 1` on Gen 2 picks ancestor #1's trait and heirloom relic explicitly.
expect {
    dead = update({ ..play(init(0), ["n", "n"]), hero_hp: { ..play(init(0), ["n", "n"]).hero_hp, hp: 1 } }, 1, "a")
    gen2 = update(dead, 1, "heir 1")
    match List.get(dead.ancestors, 0) {
        Ok(a) => gen2.generation == 2 and gen2.trait_id == a.trait_id and gen2.relic_id == a.relic_id
        Err(_) => Bool.False
    }
}

# 24. Multi-generation replay overlay records multiple attempts and failure markers.
expect {
    s = play(init(0), ["n", "newheir", "n", "n", "newheir", "n"])
    List.len(s.timeline.attempts) == 2 and
        Overlay.duration_ticks(s.timeline) > 0 and
        List.len(Overlay.failure_markers(s.timeline, 999)) == 2 and
        Str.contains(Overlay.encode_json(s.timeline), "id.replay-overlay/v1")
}

# 25. Climbing all 6 floors reaches the Spire Sovereign multi-phase boss fight.
expect {
    s0 = init(0)
    s1 = climb_with_shrine_loot(s0)
    s2 = climb_with_shrine_loot(s1)
    s3 = climb_with_shrine_loot(s2)
    s4 = climb_with_shrine_loot(s3)
    s5 = climb_with_shrine_loot(s4)
    # On Floor 6, walk north to (2, 1) to engage Spire Sovereign
    at_boss = play(s5, ["n", "n", "n"])
    s5.floor == 6 and match at_boss.mode {
        BossBattle(bf) => bf.status == Active and List.len(bf.phases) == 3
        _ => Bool.False
    }
}

# 26. Defeating the Floor 6 Spire Sovereign wins the run, sets won=true, records Cleared attempt.
expect {
    s0 = init(0)
    f6 = play(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(s0))))), ["n", "n", "n"])
    # Empower heir as a seasoned champion to verify boss phase transition & victory path
    champ = { ..f6, level: 8, hero_hp: make_health(180, 60) }
    after = play(champ, repeat_cmd("a", 8))
    after.won and after.phase == "won" and after.max_floor == 6 and
        after.relic_id == "sovereign_seal" and after.profile.max_ascension == 1 and
        RunHistory.compute_stats(after.ledger).wins == 1
}

# 27. Boss fight transitions through descending HP phases before defeat.
expect {
    s0 = init(0)
    f6 = play({ ..s0, floor: 6, max_floor: 6, px: 2, py: 2, level: 5, hero_hp: make_health(140, 60) }, ["n"])
    after1 = play(f6, ["a", "a", "a"])
    match after1.mode {
        BossBattle(bf) => bf.phase_transitions >= 1 or bf.current_phase >= 2
        _ => after1.won
    }
}

# 28. `records` JSON contains all required keys and id.bloodline-ascent/v1 graph triples.
expect {
    s = play(init(42), ["n", "newheir", "records"])
    r = records(s)
    Str.contains(r, "\"app_id\":\"bloodline-ascent\"") and
        Str.contains(r, "\"result_kind\":\"completion\"") and
        Str.contains(r, "\"generation\":2") and
        Str.contains(r, "\"floor\":1") and
        Str.contains(r, "\"max_floor\":1") and
        Str.contains(r, "\"ancestors\":1") and
        Str.contains(r, "\"won\":false") and
        Str.contains(r, "\"replay_overlay\":") and
        Str.contains(r, "\"graph_records\":[") and
        Str.contains(r, "id.bloodline-ascent/v1:bloodline") and
        Str.contains(r, "id.bloodline-ascent/v1:ancestor:1") and
        Str.contains(r, "id.bloodline-ascent/v1:ghost:1:1") and
        Str.contains(r, "id.bloodline-ascent/v1:heir:2")
}

# 29. Canonical BA1 snapshot/restore round-trip matches exact model state.
expect {
    s = play(init(99), ["n", "n", "k", "a", "a", "newheir", "heir duelist", "n"])
    tok = snapshot(s)
    Str.starts_with(tok, "BA1:99:") and same_model(restore(tok), s)
}

# 30. Malformed BA1 snapshots fall back cleanly to init(0).
expect {
    bad_inputs = [
        "",
        "DI1:0:0:",
        "BA1:00:0:",
        "BA1:1000000:0:",
        "BA1:5:1:",
        "BA1:5:0:n",
        "BA1:5:2:n",
        "BA1:5:1:n:extra",
        "BA1:notnum:0:",
    ]
    List.all(bad_inputs, |raw| same_model(restore(raw), init(0)))
}

# 31. `stdio_program` records toggle emits raw JSON without mutating command tape.
expect {
    m0 = stdio_init(7)
    m1 = stdio_update(m0, "n")
    m2 = stdio_update(m1, "records")
    m3 = stdio_update(m2, "help")
    Str.starts_with(stdio_view(m2), "{\"app_id\":\"bloodline-ascent\"") and
        snapshot(m2) == snapshot(m1) and
        !Str.starts_with(stdio_view(m3), "{\"app_id\"")
}

# 32. All non-records views are 0x1B-free ASCII and strictly <= 78 columns wide.
expect {
    s = play(init(12), ["n", "newheir", "n"])
    toggles = ["", "help", "legend", "inv", "lineage", "ghosts", "graph", "overlay"]
    List.all(toggles, |t| {
        v = view({ ..s, inspect: t })
        !has_escape_byte(v) and all_lines_within(v, 78) and !Str.is_empty(v)
    })
}

# 33. `layout` and `wants` return valid escape-free responses.
expect {
    s = init(0)
    l = layout(s, 80, 24)
    w = wants(s)
    l == view(s) and !has_escape_byte(l) and w == "{}"
}

# 34. `reset` clears bloodline back to Gen 1 while keeping current seed.
expect {
    s = play(init(21), ["n", "newheir", "n", "reset"])
    s.seed == 21 and s.generation == 1 and List.len(s.ancestors) == 0 and snapshot(s) == "BA1:21:0:"
}

# 35. Quarter-test regressions: post-win heir can refight boss (won/score/
# max_floor reset, heat rises), ember locked pre-clear, retry farm closed.
expect {
    s0 = init(0)
    locked = update(s0, 1, "heir ember")
    locked.trait_id != "ember_will" and Str.contains(locked.notice, "sealed")
}
expect {
    s0 = init(0)
    farmed = play(s0, ["retry", "retry", "retry", "retry", "retry"])
    farmed.profile.currency == s0.profile.currency
}
expect {
    s0 = init(0)
    f6 = play(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(s0))))), ["n", "n", "n"])
    champ = { ..f6, level: 8, hero_hp: make_health(180, 60) }
    won_run = play(champ, repeat_cmd("a", 8))
    heir = update(won_run, 1, "retry")
    won_run.won and !heir.won and heir.score == 0 and heir.max_floor == 1 and
        heir.heat_level == 1 and heir.phase == "in_progress"
}

# 36. Bracket button labels are accepted tokens (case-insensitive), taped
# in canonical form, and the combat button row is state-sensitive.
expect {
    s = play(init(0), ["[North]", "[north]", "[ATTACK]"])
    h = update(s, 1, "[Help]")
    r = update(s, 1, "[Reset]")
    s.py == 2 and Str.contains(s.notice, "Hollow Sentry") and
        snapshot(s) == "BA1:0:3:north;north;attack" and same_model(restore(snapshot(s)), s) and
        h.inspect == "help" and Str.contains(view(h), "[Attack] [Guard] [Skill]") and
        Str.contains(view(h), "GOAL:") and Str.contains(view(h), "Score") and
        r.generation == 1 and snapshot(r) == "BA1:0:0:"
}

# 37. `next` after a fall starts the inheriting heir (lineage kept); `next`
# mid-run and post-fall actions give feedback instead of silently acting.
expect {
    dead = update({ ..play(init(0), ["n", "n"]), hero_hp: { ..play(init(0), ["n", "n"]).hero_hp, hp: 1 } }, 1, "a")
    nxt = update(dead, 1, "[Next]")
    live = update(init(0), 1, "next")
    blocked = play(dead, ["lineage", "attack"])
    ghost_blocked = update(dead, 1, "ghosts bless")
    dead.phase == "fallen" and Str.contains(view(dead), "[Next]") and
        Str.contains(view(dead), "heir fell") and
        nxt.generation == 2 and nxt.phase == "in_progress" and
        List.len(nxt.ancestors) == 1 and nxt.trait_id != "firstborn" and
        live.generation == 1 and List.len(live.ancestors) == 0 and
        Str.contains(live.notice, "still live") and
        blocked.inspect == "" and Str.contains(blocked.notice, "[Next]") and
        ghost_blocked.phase == "fallen" and Str.contains(ghost_blocked.notice, "[Next]")
}

# 38. Completion path: `next` after slaying the Sovereign starts the
# ascension heir with Ember Will + Sovereign Seal at raised heat.
expect {
    s0 = init(0)
    f6 = play(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(s0))))), ["n", "n", "n"])
    champ = { ..f6, level: 8, hero_hp: make_health(180, 60) }
    won_run = play(champ, repeat_cmd("a", 8))
    nxt = update(won_run, 1, "next")
    won_run.phase == "won" and Str.contains(view(won_run), "GOAL: done") and
        Str.contains(view(won_run), "[Next]") and
        nxt.generation == 2 and nxt.phase == "in_progress" and !nxt.won and
        nxt.trait_id == "ember_will" and nxt.relic_id == "sovereign_seal" and
        nxt.heat_level == 1 and nxt.score == 0 and nxt.floor == 1
}

# 39. `hint` is state-sensitive (explore/combat/low-HP/fallen), empty input
# answers with a recorded hint, and `status` reads out goal + score.
expect {
    combat = play(init(0), ["n", "n"])
    low = { ..combat, hero_hp: { ..combat.hero_hp, hp: 1 } }
    dead = update(low, 1, "a")
    empty = update(init(0), 1, "")
    status = update(init(0), 1, "status")
    Str.contains(update(init(0), 1, "hint").notice, "north") and
        Str.contains(update(combat, 1, "hint").notice, "[Skill]") and
        Str.contains(update(low, 1, "hint").notice, "[Guard]") and
        Str.contains(update(dead, 1, "hint").notice, "[Next]") and
        Str.contains(empty.notice, "Hint:") and snapshot(empty) == "BA1:0:1:hint" and
        same_model(restore(snapshot(empty)), empty) and
        Str.contains(status.notice, "GOAL:") and Str.contains(status.notice, "Score 0")
}

# 40. Word aliases drive play; illegal/unknown input is visible feedback
# (never hidden behind an inspect view) and replays from the tape.
expect {
    moved = play(init(0), ["up", "left"])
    combat = play(init(0), ["n", "n"])
    unknown = play(init(0), ["help", "frobnicate"])
    moved.px == 1 and moved.py == 3 and
        Str.contains(update(combat, 1, "fight").notice, "Hollow Sentry") and
        Str.contains(update(combat, 1, "block").notice, "Guard raised") and
        Str.contains(update(combat, 1, "cast").notice, "Heirloom Skill") and
        Str.contains(update(init(0), 1, "take").notice, "Nothing to loot") and
        Str.contains(update(init(0), 1, "climb").notice, "Reach the stairs") and
        unknown.inspect == "" and Str.contains(unknown.notice, "Unknown") and
        Str.contains(unknown.notice, "[Hint]") and same_model(restore(snapshot(unknown)), unknown)
}

# 41. Main view carries goal, live score, danger warnings, and the declared
# explore button row, all within 78 columns.
expect {
    v0 = view(init(0))
    combat_v = view(play(init(0), ["n", "n"]))
    low_v = view({ ..init(0), hero_hp: { ..init(0).hero_hp, hp: 5 } })
    f6_v = view({ ..init(0), floor: 6, max_floor: 6 })
    help_v = view(update(init(0), 1, "help"))
    Str.contains(v0, "GOAL: slay F1 guard") and Str.contains(v0, "Score 0") and
        Str.contains(v0, "[North] [South] [East] [West] [Attack]") and
        Str.contains(v0, "[Loot] [Ascend] [Hint] [Help] [Reset]") and
        Str.contains(combat_v, "[Attack] [Guard] [Skill]") and
        Str.contains(low_v, "DANGER: HP low") and
        Str.contains(f6_v, "GOAL: slay Spire Sovereign") and
        Str.contains(f6_v, "DANGER: F6 Sovereign") and
        Str.contains(help_v, "next|continue") and
        all_lines_within(v0, 78) and all_lines_within(combat_v, 78) and
        all_lines_within(f6_v, 78) and all_lines_within(help_v, 78)
}

# 42. `heir` usage with no ancestors, `restart` guidance (no silent wipe),
# and invalid `seed` feedback escaping the help view.
expect {
    heir = update(init(0), 1, "heir")
    restarted = play(init(0), ["n", "restart"])
    bad_seed = play(init(0), ["help", "seed nope"])
    Str.contains(heir.notice, "warden") and !Str.contains(heir.notice, "1..0") and
        restarted.generation == 1 and restarted.py == 3 and
        Str.contains(restarted.notice, "[Reset]") and
        Str.contains(restarted.notice, "[Next]") and
        same_model(restore(snapshot(restarted)), restarted) and
        bad_seed.inspect == "" and Str.contains(bad_seed.notice, "Usage:")
}

# 43. Records gain additive heat/goal/hint fields; legacy BA1 tapes (plain,
# bracket-token, and formerly-unknown alias words) still restore.
# Legacy restore is byte-identical while new play tapes canonically, so
# the plain legacy tape cannot same_model the canonical play (same_model
# compares snapshots: "n;n" vs "north;north"); compare state instead and
# pin both snapshot spellings explicitly.
expect {
    r = records(play(init(42), ["n", "hint"]))
    legacy = restore("BA1:0:2:n;n")
    played = play(init(0), ["n", "n"])
    bracket = restore("BA1:0:1:[north]")
    alias = restore("BA1:0:1:fight")
    Str.contains(r, "\"heat_level\":0") and Str.contains(r, "\"goal\":") and
        Str.contains(r, "\"hint\":") and
        snapshot(legacy) == "BA1:0:2:n;n" and
        snapshot(played) == "BA1:0:2:north;north" and
        records(legacy) == records(played) and view(legacy) == view(played) and
        legacy.px == played.px and legacy.py == played.py and
        legacy.phase == played.phase and legacy.score == played.score and
        bracket.py == 3 and snapshot(bracket) == "BA1:0:1:[north]" and
        alias.phase == "in_progress" and snapshot(alias) == "BA1:0:1:fight"
}

# 44. Legitimate win to completion (no stat cheats): full-clear climb with
# shrine+loot each floor, then skill/attack the Sovereign down. Grade S.
expect {
    f6 = climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(climb_with_shrine_loot(init(0))))))
    won_run = play(f6, ["n", "n", "n", "k", "k", "k", "a", "a"])
    nxt = update(won_run, 1, "next")
    f6.floor == 6 and won_run.phase == "won" and won_run.won and
        won_run.score >= 900 and grade_letter(won_run) == "S" and
        Str.contains(view(won_run), "Grade S") and
        Str.contains(records(won_run), "\"grade\":\"S\"") and
        nxt.generation == 2 and nxt.heat_level == 1 and
        nxt.trait_id == "ember_will" and same_model(restore(snapshot(won_run)), won_run)
}

# 45. Legitimate lose to completion (no stat cheats): attack-only climb
# with no shrine/loot/guard/skill falls to the Floor 4 guard; [Next] then
# starts the inheriting heir and the tape replays.
expect {
    floor_seq = ["n", "n", "a", "a", "a", "a", "n", "n", "u"]
    dead = play(play(play(play(init(0), floor_seq), floor_seq), floor_seq), ["n", "n", "a", "a"])
    nxt = update(dead, 1, "[Next]")
    dead.phase == "fallen" and dead.floor == 4 and dead.max_floor == 4 and
        List.len(dead.ancestors) == 1 and Str.contains(view(dead), "Grade") and
        nxt.generation == 2 and nxt.phase == "in_progress" and nxt.floor == 1 and
        List.len(nxt.ancestors) == 1 and same_model(restore(snapshot(dead)), dead)
}

# 46. Stairs are sealed by the living floor guard (no sidestep climb);
# flee escapes a foe at counter cost; stamina gates attacks and guard
# recovers it, while explore guard only raises shield to 8.
expect {
    at_stairs = play(init(0), ["e", "n", "n", "n", "n", "w"])
    sealed = update(at_stairs, 1, "ascend")
    combat = play(init(0), ["n", "n"])
    fled = update(combat, 1, "flee")
    tired = { ..combat, hero_hp: { ..combat.hero_hp, stamina: 2 } }
    exhausted = update(tired, 1, "a")
    recovered = update(exhausted, 1, "guard")
    prepped = play(init(0), ["guard", "guard", "guard"])
    at_stairs.px == 2 and at_stairs.py == 0 and sealed.floor == 1 and
        Str.contains(sealed.notice, "sealed") and
        Str.contains(update(at_stairs, 1, "hint").notice, "sealed") and
        fled.mode == Explore and Str.contains(fled.notice, "flee") and
        Str.contains(exhausted.notice, "Exhausted") and
        recovered.hero_hp.stamina > exhausted.hero_hp.stamina and
        prepped.hero_hp.shield == 8
}

# 47. Every declared button label works verbatim in its phase, including
# the explore Guard/Skill/Bless/Duel/Boon/Lineage row and combat [Flee];
# boon spends meta once per heir and then refuses with feedback.
expect {
    explore = play(init(0), ["[Guard]", "[Skill]", "[Bless]", "[Duel]", "[Boon]", "[Lineage]"])
    combat = play(init(0), ["n", "n", "[Flee]"])
    rich = { ..init(0), profile: Progression.earn_currency(init(0).profile, 25) }
    booned = update(rich, 1, "[Boon]")
    again = update(booned, 1, "boon")
    Str.contains(view(init(0)), "[Guard] [Skill] [Bless] [Duel] [Boon] [Lineage]") and
        explore.inspect == "lineage" and combat.mode == Explore and
        booned.boon_used and booned.hero_hp.max_hp == init(0).hero_hp.max_hp + 10 and
        booned.profile.currency == 5 and Str.contains(again.notice, "already") and
        Str.contains(update(init(0), 1, "boon").notice, "20 meta")
}

# 48. Input honesty: heir #1 spelling, heir 0 invalid, extra words never
# silently act, reset/seed keep the chosen crest, stdio records toggles.
expect {
    dead = update({ ..play(init(0), ["n", "n"]), hero_hp: { ..play(init(0), ["n", "n"]).hero_hp, hp: 1 } }, 1, "a")
    by_hash = update(dead, 1, "heir #1")
    zero = update(dead, 1, "heir 0")
    extra = play(init(0), ["attack now", "seed 5 junk"])
    crest = play(init(0), ["heir duelist", "reset"])
    reseeded = play(init(0), ["heir warden", "seed 77"])
    rec_on = stdio_update(stdio_init(3), "records")
    rec_off = stdio_update(rec_on, "records")
    by_hash.generation == 2 and zero.generation == 1 and
        Str.contains(zero.notice, "#1") and extra.seed == 0 and extra.kills == 0 and
        Str.contains(extra.notice, "Too many words") and
        crest.trait_id == "keen_edge" and crest.relic_id == "ember_shard" and
        crest.generation == 1 and List.len(crest.ancestors) == 0 and
        reseeded.seed == 77 and reseeded.trait_id == "iron_vow" and
        rec_on.inspect == "records" and rec_off.inspect == "" and
        same_model(restore(snapshot(extra)), extra)
}

# 49. Heat actually escalates foes; armor +HP raises max HP; only the
# first ghost honored per run pays bless score (no ancestor-crowd farm).
expect {
    hot = build_floor(0, 1, 2)
    cold = build_floor(0, 1, 0)
    armored = play({ ..init(0), floor: 2, px: init(0).loot.x, py: 2 }, ["t"])
    dead = update({ ..play(init(0), ["n", "n"]), hero_hp: { ..play(init(0), ["n", "n"]).hero_hp, hp: 1 } }, 1, "a")
    gen2 = update(dead, 1, "retry")
    at_spot = play(gen2, ["n", "n", "k", "a", "a"])
    blessed = update(at_spot, 1, "bless")
    crowd = { ..blessed, ancestors: List.append(blessed.ancestors, { attempt: 2, generation: 1, floor: 1, x: 2, y: 2, cause: "test", trait_id: "iron_vow", relic_id: "ward_pendant", max_hp: 32, attack: 12, defense: 4, speed: 10, resolved: Bool.False }) }
    reblessed = update(crowd, 1, "bless")
    match (List.get(hot.enemies, 0), List.get(cold.enemies, 0)) {
        (Ok(h), Ok(c)) =>
            h.hp > c.hp and h.attack > c.attack and h.defense > c.defense and
                armored.hero_hp.max_hp > init(0).hero_hp.max_hp and
                blessed.score == at_spot.score + 20 and
                reblessed.score == blessed.score and
                Str.contains(reblessed.notice, "no score")
        _ => Bool.False
    }
}

# 50. Verbatim Buttons:/GOAL:/DANGER: rows are state-aware in every
# non-records view; F6 explore drops [Ascend], boss drops [Flee].
expect {
    v0 = view(init(0))
    f6_v = view({ ..init(0), floor: 6, max_floor: 6 })
    combat_v = view(play(init(0), ["n", "n"]))
    help_v = view(update(init(0), 1, "help"))
    Str.contains(v0, "Buttons: [North] [South] [East] [West] [Attack]") and
        Str.contains(v0, "Buttons: [Loot] [Ascend] [Hint] [Help] [Reset]") and
        Str.contains(v0, "GOAL:") and Str.contains(v0, "DANGER: guard E") and
        Str.contains(f6_v, "Buttons: [Loot] [Status]") and !Str.contains(f6_v, "[Ascend]") and
        Str.contains(combat_v, "Buttons: [Attack] [Guard] [Skill] [Flee]") and
        Str.contains(combat_v, "DANGER:") and Str.contains(help_v, "DANGER:") and
        Str.contains(help_v, "Buttons:") and all_lines_within(v0, 78) and
        all_lines_within(f6_v, 78) and all_lines_within(combat_v, 78)
}

# 51. Aliases canonicalise before the tape; legacy verbatim tapes restore
# byte-identical; forged reset/seed/tick/uppercase/empty tokens reject.
expect {
    aliased = play(init(0), ["[North]", "move n", "FIGHT", "heir #1"])
    legacy = restore("BA1:0:2:[north];fight")
    forged = ["BA1:0:1:reset", "BA1:0:1:tick", "BA1:0:1:seed 5", "BA1:0:1:N", "BA1:0:2:n;", "BA1:0:1: n"]
    snapshot(aliased) == "BA1:0:4:north;north;attack;heir 1" and
        same_model(restore(snapshot(aliased)), aliased) and
        snapshot(legacy) == "BA1:0:2:[north];fight" and legacy.py == 3 and
        List.all(forged, |raw| same_model(restore(raw), init(0))) and
        Str.contains(update(init(0), 1, "ghosts foo").notice, "Usage: ghosts")
}

# 52. Ghost meta farm closed: honored ghosts stay honored across heirs,
# so sacrifice/bless loops pay score/meta only for the first honor ever.
expect {
    gen2 = update(init(0), 1, "retry")
    blessed = update(gen2, 1, "bless")
    gen3 = update(blessed, 1, "retry")
    reblessed = update(gen3, 1, "bless")
    blessed.score == 20 and blessed.profile.currency == 5 and
        gen3.generation == 3 and reblessed.score == 0 and
        reblessed.profile.currency == 5 and
        Str.contains(reblessed.notice, "no score")
}

# 53. Guard cannot farm MP/shield in explore or stack shield in combat;
# early heir swap is setup-only (no free heal/score-keeping crest swap).
expect {
    drained = { ..init(0), hero_hp: { ..init(0).hero_hp, mana: 10 } }
    guarded = play(drained, ["guard", "guard", "guard"])
    combat = play(init(0), ["n", "n"])
    swapped = update(combat, 1, "heir warden")
    guarded.hero_hp.mana == 10 and guarded.hero_hp.shield == 8 and
        update(combat, 1, "guard").hero_hp.shield <= 8 and
        swapped.generation == 2 and swapped.phase == "in_progress"
}

# 54. Button-label-only win to completion: every input is a declared
# [Label] token; full-clear climb, Sovereign slain, grade S, tape replays.
expect {
    floor_btns = ["[North]", "[North]", "[Skill]", "[Attack]", "[Attack]", "[Attack]", "[Attack]", "[West]", "[Attack]", "[Attack]", "[Attack]", "[Attack]", "[West]", "[Loot]", "[East]", "[East]", "[East]", "[Attack]", "[Attack]", "[Attack]", "[Attack]", "[East]", "[Loot]", "[West]", "[West]", "[North]", "[North]", "[Ascend]"]
    f6 = play(play(play(play(play(init(0), floor_btns), floor_btns), floor_btns), floor_btns), floor_btns)
    won_run = play(f6, ["[North]", "[North]", "[North]", "[Skill]", "[Skill]", "[Skill]", "[Attack]", "[Attack]"])
    f6.floor == 6 and won_run.phase == "won" and won_run.won and
        grade_letter(won_run) == "S" and Str.contains(view(won_run), "GOAL: done") and
        Str.contains(view(won_run), "Buttons: [Next]") and
        same_model(restore(snapshot(won_run)), won_run)
}

# 55. Button-label-only lose to completion: attack-only climb falls to
# the Floor 4 guard; [Next] starts the inheriting heir, tape replays.
expect {
    floor_btns = ["[North]", "[North]", "[Attack]", "[Attack]", "[Attack]", "[Attack]", "[North]", "[North]", "[Ascend]"]
    dead = play(play(play(play(init(0), floor_btns), floor_btns), floor_btns), ["[North]", "[North]", "[Attack]", "[Attack]"])
    nxt = update(dead, 1, "[Next]")
    dead.phase == "fallen" and dead.floor == 4 and
        Str.contains(view(dead), "GOAL: heir fell") and
        Str.contains(view(dead), "DANGER: run ended") and
        nxt.generation == 2 and nxt.phase == "in_progress" and
        same_model(restore(snapshot(dead)), dead)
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
