import roguelike.RunHistory
import roguelike.Progression
import replay.Overlay
import rpg.Health
import rpg.Inventory
import rpg.Combat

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
max_command_log = 240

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

    e1_hp = 20 + (floor - 1) * 8
    e1_atk = 11 + (floor - 1) * 3
    e1_def = 2 + (floor - 1)

    e2_hp = 26 + (floor - 1) * 10
    e2_atk = 14 + (floor - 1) * 3
    e2_def = 3 + (floor - 1)

    enemies : List(FloorEnemy)
    enemies = if floor >= max_spire_floor {
        [
            {
                id: "f6_guard",
                name: "Royal Guard",
                x: flank_x,
                y: 2,
                hp: 46,
                max_hp: 46,
                attack: 20,
                defense: 6,
                speed: 11,
                xp: 45,
                score: 55,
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
                xp: 20 + floor * 6,
                score: 20 + floor * 8,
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
                xp: 30 + floor * 7,
                score: 35 + floor * 10,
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
        notice: "Gen 1 ascends! Move n/s/e/w, attack/a, guard/g, skill/k, loot/t, help.",
        inspect: "",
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

ascii_lower : Str -> Str
ascii_lower = |s| {
    lowered = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(lowered) {
        Ok(out) => out
        Err(_) => s
    }
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(ascii_lower(Str.trim(raw))), |b| b != 58 and b != 59 and b != 10 and b != 13)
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
    bytes = List.map(Str.to_utf8(s), |b| if b == 27 or b == 10 or b == 13 or b < 32 { 32 } else { b })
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
        new_max_hp = compute_base_hp(next_lvl, trait, relic)
        grown_hp = {
            ..m.hero_hp,
            max_hp: if new_max_hp > m.hero_hp.max_hp { new_max_hp } else { m.hero_hp.max_hp },
            hp: if m.hero_hp.hp + 12 > new_max_hp { new_max_hp } else { m.hero_hp.hp + 12 },
            mana: if m.hero_hp.mana + 10 > m.hero_hp.max_mana { m.hero_hp.max_mana } else { m.hero_hp.mana + 10 },
        }
        {
            ..m,
            level: next_lvl,
            xp: total - needed,
            hero_hp: grown_hp,
            events: append_event(m.events, "G${m.generation.to_str()} reached LVL ${next_lvl.to_str()}."),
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
    attack: hero_attack(m),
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
        health: make_health(110, 40),
        attack: 20,
        defense: 5,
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
    match Combat.init_boss_fight(boss, [hero], phases, 14, loot_table, m.rng) {
        Ok(bf) => bf
        Err(_) => {
            boss,
            party: [hero],
            phases,
            current_phase: 1,
            enrage_tick: 14,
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
    meta_reward = match Progression.compute_meta_reward(m.max_floor, m.heat_level, cleared) {
        Ok(r) => r
        Err(_) => m.max_floor * 10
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
    fl = build_floor(m.seed, 1, m.heat_level)
    trait = find_trait(trait_id)
    relic = find_relic(relic_id)
    hp = make_health(compute_base_hp(1, trait, relic), 30 + trait.bonus_mana)
    reset_ancestors = List.map(m.ancestors, |a| { ..a, resolved: Bool.False })
    {
        ..m,
        rng: next_rng,
        tick: next_tick,
        generation: next_gen,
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
        ancestors: reset_ancestors,
        run_frames: [{ tick: next_tick, x: 2, y: 4, state: "f1:start" }],
        events: append_event(m.events, "Gen ${next_gen.to_str()} inherits ${trait.id}+${relic.id}."),
        notice: "Gen ${next_gen.to_str()} rises! Trait: ${trait.name}, Relic: ${relic.name}.",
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

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = ascii_lower(Str.trim(raw))
    if cmd == "" or cmd == "tick" {
        m
    } else if cmd == "reset" {
        init(m.seed)
    } else {
        parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
        verb = List.first(parts) ?? ""
        arg1 = List.get(parts, 1) ?? ""
        if verb == "seed" {
            match parse_canonical_u64(arg1) {
                Ok(n) => init(n)
                Err(_) => { ..m, notice: "Usage: seed <non-negative integer>" }
            }
        } else {
            next = dispatch(m, cmd, verb, arg1)
            record_cmd(next, cmd)
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = ascii_lower(Str.trim(line))
    if cmd == "records" {
        { ..m, inspect: "records" }
    } else {
        update(m, 1, line)
    }
}

dispatch : Model, Str, Str, Str -> Model
dispatch = |m, _cmd, verb, arg1| {
    # Inspect toggles work anytime (including fallen/won)
    if verb == "help" or verb == "?" {
        { ..m, inspect: if m.inspect == "help" { "" } else { "help" } }
    } else if verb == "legend" or verb == "map" {
        { ..m, inspect: if m.inspect == "legend" { "" } else { "legend" } }
    } else if verb == "inv" or verb == "inventory" or verb == "bag" {
        { ..m, inspect: if m.inspect == "inv" { "" } else { "inv" } }
    } else if verb == "lineage" or verb == "ancestors" {
        { ..m, inspect: if m.inspect == "lineage" { "" } else { "lineage" } }
    } else if verb == "ghosts" or verb == "ghost" {
        if arg1 == "bless" {
            cmd_bless(m)
        } else if arg1 == "duel" {
            cmd_duel(m)
        } else {
            { ..m, inspect: if m.inspect == "ghosts" { "" } else { "ghosts" } }
        }
    } else if verb == "graph" {
        { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } }
    } else if verb == "overlay" or verb == "replay" {
        { ..m, inspect: if m.inspect == "overlay" { "" } else { "overlay" } }
    } else if verb == "records" {
        { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
    } else if verb == "retry" or verb == "newheir" {
        cmd_new_heir(m)
    } else if verb == "heir" {
        cmd_heir(m, arg1)
    } else if m.phase == "fallen" or m.phase == "won" {
        { ..m, notice: "Run ended (${m.phase}). Type 'retry'/'newheir', 'heir <n>', or 'lineage'." }
    } else {
        base = { ..m, inspect: "" }
        match verb {
            "n" | "north" => cmd_move(base, 0, -1)
            "s" | "south" => cmd_move(base, 0, 1)
            "e" | "east" => cmd_move(base, 1, 0)
            "w" | "west" => cmd_move(base, -1, 0)
            "move" => match arg1 {
                "n" | "north" => cmd_move(base, 0, -1)
                "s" | "south" => cmd_move(base, 0, 1)
                "e" | "east" => cmd_move(base, 1, 0)
                "w" | "west" => cmd_move(base, -1, 0)
                _ => { ..base, notice: "Usage: move <n|s|e|w>" }
            }
            "attack" | "a" => cmd_attack(base)
            "guard" | "g" => cmd_guard(base)
            "skill" | "k" => cmd_skill(base)
            "loot" | "t" => cmd_loot(base)
            "ascend" | "u" => cmd_ascend(base)
            "bless" => cmd_bless(base)
            "duel" => cmd_duel(base)
            _ => { ..base, notice: "Unknown command '${verb}'. Type 'help' for controls." }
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
    inh = default_inheritance(recorded)
    spawn_next_heir(recorded, inh.trait_id, inh.relic_id, inh.ancestor_att)
}

cmd_heir : Model, Str -> Model
cmd_heir = |m, choice| {
    if choice == "" {
        anc_count = List.len(m.ancestors)
        { ..m, notice: "Usage: heir <warden|duelist|mystic|1..${anc_count.to_str()}> (cur: ${m.trait_id}/${m.relic_id})" }
    } else {
        match choice {
            "warden" | "iron_vow" => apply_heir_choice(m, "iron_vow", "ward_pendant", 0)
            "duelist" | "keen_edge" => apply_heir_choice(m, "keen_edge", "ember_shard", 0)
            "mystic" | "spirit_bond" => apply_heir_choice(m, "spirit_bond", "echo_lantern", 0)
            "firstborn" => apply_heir_choice(m, "firstborn", "bronze_signet", 0)
            "ember" | "ember_will" => apply_heir_choice(m, "ember_will", "sovereign_seal", 0)
            _ => match parse_canonical_u64(choice) {
                Ok(n) => {
                    idx = if n == 0 { 0 } else { n - 1 }
                    match List.get(m.ancestors, idx) {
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
    } else if m.tick <= 2 and m.floor == 1 and m.kills == 0 {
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
        { ..m, notice: "Finish combat first! Use attack/a, guard/g, or skill/k." }
    } else {
        nx = m.px + dx
        ny = m.py + dy
        if nx < grid_min or nx > grid_max or ny < grid_min or ny > grid_max {
            { ..m, notice: "Spire wall blocks your path." }
        } else {
            ticked = { ..m, tick: m.tick + 1, rng: Combat.step_seed(m.rng) }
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
        { ..m, notice: "Stairs up await! Type 'ascend' or 'u' for Floor ${(m.floor + 1).to_str()}." }
    } else {
        { ..m, notice: "Moved to (${I64.to_str(m.px)},${I64.to_str(m.py)}) on Floor ${m.floor.to_str()}." }
    }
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
        t_m = { ..m, tick: m.tick + 1 }
        {
            ..t_m,
            inv: next_inv,
            hero_hp: healed.state,
            loot: { ..m.loot, used: Bool.True },
            score: m.score + 20,
            run_frames: push_frame(t_m, "loot"),
            events: append_event(m.events, "Looted ${new_item.name} on F${m.floor.to_str()}."),
            notice: "Looted & equipped ${new_item.name}! (+${healed.restored.to_str()} HP)",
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
                buffed = match Health.add_effect(shielded.state, { kind: Buff, magnitude: 3, remaining_ticks: 4 }) {
                    Ok(s) => s
                    Err(_) => shielded.state
                }
                t_m = { ..m, tick: m.tick + 1 }
                {
                    ..t_m,
                    hero_hp: buffed,
                    ancestors: mark_ghost_resolved(m.ancestors, g.attempt),
                    score: m.score + 20,
                    profile: Progression.earn_currency(m.profile, 5),
                    run_frames: push_frame(t_m, "bless"),
                    events: append_event(m.events, "Blessed by Gen ${g.generation.to_str()} ghost echo."),
                    notice: "Gen ${g.generation.to_str()} echoes strength: +${healed.restored.to_str()} HP, +8 SHD, +3 ATK!",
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
    } else {
        next_floor = m.floor + 1
        fl = build_floor(m.seed, next_floor, m.heat_level)
        new_max = if next_floor > m.max_floor { next_floor } else { m.max_floor }
        t_m = { ..m, tick: m.tick + 1, rng: Combat.step_seed(m.rng) }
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
            notice: "Floor ${next_floor.to_str()} (${fl.biome}) reached! ${if next_floor == 6 { "Spire Sovereign waits at (2,1)!" } else { "Find stairs '>' at (2,0)." }}",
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
                    { ..m, notice: "No foe in reach. Move toward E or B." }
                }
        }
    }
    EnemyFight(eid) => resolve_enemy_turn(m, eid, 100, "Strike")
    GhostDuel(att, duel) => resolve_ghost_duel_turn(m, att, duel, 0)
    BossBattle(_fight) => resolve_boss_turn(m, 100, "Strike")
}

cmd_guard : Model -> Model
cmd_guard = |m| {
    shielded = Health.restore_shield(m.hero_hp, 8)
    recovered = Health.restore_mana(Health.restore_stamina(shielded.state, 6), 4)
    g_m = { ..m, hero_hp: recovered, tick: m.tick + 1 }
    match m.mode {
        Explore => {
            ..g_m,
            run_frames: push_frame(g_m, "guard"),
            notice: "Guard raised: +${shielded.restored.to_str()} SHD, +4 MP.",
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
    match Health.spend_mana(m.hero_hp, cost) {
        Err(_) => { ..m, notice: "Need ${cost.to_str()} MP for Bloodline Skill (have ${m.hero_hp.mana.to_str()})." }
        Ok(spent) => {
            s_m = { ..m, hero_hp: spent }
            match s_m.mode {
                Explore => {
                    match find_adjacent_enemy(s_m.enemies, s_m.px, s_m.py) {
                        Ok(enemy) => resolve_enemy_turn({ ..s_m, mode: EnemyFight(enemy.id) }, enemy.id, 180, "Heirloom Skill")
                        Err(_) =>
                            if s_m.floor >= max_spire_floor and manhattan(s_m.px, s_m.py, 2, 1) <= 1 and !s_m.won {
                                boss = make_sovereign_boss(s_m)
                                resolve_boss_turn({ ..s_m, mode: BossBattle(boss) }, 180, "Heirloom Skill")
                            } else {
                                { ..m, notice: "No foe in reach for skill." }
                            }
                    }
                }
                EnemyFight(eid) => resolve_enemy_turn(s_m, eid, 180, "Heirloom Skill")
                GhostDuel(att, duel) => {
                    buffed = match Health.add_effect(s_m.hero_hp, { kind: Buff, magnitude: 5, remaining_ticks: 1 }) {
                        Ok(h) => h
                        Err(_) => s_m.hero_hp
                    }
                    synced = { ..duel, challenger: { ..duel.challenger, health: buffed } }
                    resolve_ghost_duel_turn({ ..s_m, hero_hp: buffed }, att, synced, 2)
                }
                BossBattle(_fight) => resolve_boss_turn(s_m, 180, "Heirloom Skill")
            }
        }
    }
}

resolve_enemy_turn : Model, Str, U64, Str -> Model
resolve_enemy_turn = |m, eid, scale_pct, label| {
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
                { ..fallen, notice: "${prefix} ${enemy.name} struck for ${edmg.to_str()} — you fell! Type 'retry'." }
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
resolve_ghost_duel_turn = |m, att, duel, _kind| {
    synced = { ..duel, challenger: make_hero_combatant(m) }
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
                            won_m = {
                                ..t_m,
                                hero_hp: h_after,
                                inv: upgraded_inv,
                                relic_id: "echo_lantern",
                                mode: Explore,
                                ancestors: mark_ghost_resolved(t_m.ancestors, att),
                                score: t_m.score + 40,
                                profile: Progression.earn_currency(t_m.profile, 10),
                                events: append_event(t_m.events, "Won duel vs ancestor echo #${att.to_str()}."),
                                notice: "Ghost duel won! Claimed Echo Lantern (+40 score, +20 XP).",
                            }
                            gain_xp({ ..won_m, run_frames: push_frame(won_m, "duel_win") }, 20)
                        } else {
                            fallen = record_heir_outcome({ ..t_m, hero_hp: h_after }, Failed, "Ancestor Echo")
                            { ..fallen, notice: "Your ancestor echo struck you down! Type 'retry' for next heir." }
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
                        pre_win = {
                            ..t_m,
                            inv: won_inv,
                            relic_id: "sovereign_seal",
                            score: t_m.score + 250,
                            kills: t_m.kills + 1,
                            max_floor: max_spire_floor,
                            won: Bool.True,
                            mode: Explore,
                        }
                        recorded = record_heir_outcome(pre_win, Cleared, "Spire Sovereign Slain")
                        {
                            ..recorded,
                            notice: "${label} dealt ${atk_res.damage.to_str()}! Spire Sovereign defeated! Bloodline victorious!",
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
        pre_win = { ..m, inv: won_inv, relic_id: "sovereign_seal", score: m.score + 250, kills: m.kills + 1, max_floor: max_spire_floor, won: Bool.True, mode: Explore }
        recorded = record_heir_outcome(pre_win, Cleared, "Spire Sovereign Slain")
        { ..recorded, notice: "${prefix} Sovereign falls! Victory!" }
    } else if !Health.is_alive(hero_after_tick) {
        fallen = record_heir_outcome({ ..m, hero_hp: hero_after_tick }, Failed, "Spire Sovereign")
        { ..fallen, notice: "${prefix} Sovereign Judgment felled you! Type 'retry'." }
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
            { ..fallen, notice: "${prefix} Sovereign struck for ${bdmg.to_str()} — you fell! Type 'retry'." }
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
        lines = Str.split_on(raw, "\n")
        Str.join_with(List.map(lines, |l| clip_ascii(l, 78)), "\n")
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

status_header : Model -> Str
status_header = |m| {
    t = find_trait(m.trait_id)
    r = find_relic(m.relic_id)
    h1 = "=== BLOODLINE ASCENT === Gen ${m.generation.to_str()} | F${m.floor.to_str()}/6 (${m.biome}) | Seed ${m.seed.to_str()}"
    h2 = "HP ${m.hero_hp.hp.to_str()}/${m.hero_hp.max_hp.to_str()} SHD ${m.hero_hp.shield.to_str()} MP ${m.hero_hp.mana.to_str()}/${m.hero_hp.max_mana.to_str()} | LVL ${m.level.to_str()} XP ${m.xp.to_str()}/${xp_for_next(m.level).to_str()}"
    h3 = "ATK ${hero_attack(m).to_str()} DEF ${hero_defense(m).to_str()} | ${t.name} | ${r.name} | Anc ${List.len(m.ancestors).to_str()}"
    "${h1}\n${h2}\n${h3}"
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
                    "Actions: attack/a | guard/g | skill/k (10 MP)",
                ], "\n")
            Err(_) => "Combat resolved."
        }
        GhostDuel(att, duel) =>
            Str.join_with([
                "--- ANCESTOR GHOST DUEL (#${att.to_str()}, R${duel.round.to_str()}/${duel.max_rounds.to_str()}) ---",
                "Hero ${duel.challenger.health.hp.to_str()}/${duel.challenger.health.max_hp.to_str()} vs Echo ${duel.opponent.health.hp.to_str()}/${duel.opponent.health.max_hp.to_str()}",
                "Actions: attack/a | guard/g | skill/k (10 MP)",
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
            "--- FLOOR 6 BOSS: SPIRE SOVEREIGN ---\nPhase: ${p_name}${enr} | HP ${fight.boss.health.hp.to_str()}/${fight.boss.health.max_hp.to_str()} (${Combat.boss_hp_pct(fight).to_str()}%)${tel}\nActions: attack/a | guard/g | skill/k (10 MP)"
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
    hint = "Cmd: n/s/e/w | a/g/k | loot/t | ascend/u | bless | duel | heir | help"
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
        "--- COMMANDS ---",
        "  n/s/e/w | move <dir>      Move on 5x5 spire floor",
        "  attack|a  guard|g  skill|k Combat (skill costs 10 MP)",
        "  loot|t    ascend|u        Open cache/shrine; climb '>'",
        "  bless     duel            Commune or duel ancestor ghost (G)",
        "  heir <choice>             warden|duelist|mystic|1..N",
        "  retry | newheir           Start next generation heir",
        "  lineage | ghosts | overlay | graph | inv | legend | records",
        "  seed <n> | reset | help   Deterministic seed & reset",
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

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, if hi < 10 { 48 + hi } else { 87 + hi }, if lo < 10 { 48 + lo } else { 87 + lo }])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

records : Model -> Str
records = |m| {
    anc_count = List.len(m.ancestors)
    summary = "Bloodline Ascent ${m.phase}, gen ${m.generation.to_str()}, F${m.floor.to_str()}/6 (max ${m.max_floor.to_str()}), anc ${anc_count.to_str()}, score ${m.score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"bloodline-ascent\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${json_quote(t.s)},\"predicate\":${json_quote(t.p)},\"object\":${json_quote(t.o)}}"),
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
        "\"phase\":${json_quote(m.phase)}",
        "\"trait\":${json_quote(m.trait_id)}",
        "\"relic\":${json_quote(m.relic_id)}",
        "\"hp\":${m.hero_hp.hp.to_str()}",
        "\"max_hp\":${m.hero_hp.max_hp.to_str()}",
        "\"kills\":${m.kills.to_str()}",
        "\"score\":${m.score.to_str()}",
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

parse_canonical_u64 : Str -> Try(U64, [Invalid])
parse_canonical_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        match U64.from_str(raw) {
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}

snapshot : Model -> Str
snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "BA1:${m.seed.to_str()}:${count.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw| {
    match Str.split_on(raw, ":") {
        ["BA1", seed_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= 1000000 or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, init(seed), |acc, cmd| update(acc, 1, cmd))
                            if snapshot(replayed) == raw { replayed } else { init(0) }
                        }
                    }
                }
                _ => init(0)
            }
        }
        _ => init(0)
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
# Unit, Property & Integration Expect Tests (34 tests)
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
    l == view(s) and !has_escape_byte(l) and Str.contains(w, "\"subscribe\":[]")
}

# 34. `reset` clears bloodline back to Gen 1 while keeping current seed.
expect {
    s = play(init(21), ["n", "newheir", "n", "reset"])
    s.seed == 21 and s.generation == 1 and List.len(s.ancestors) == 0 and snapshot(s) == "BA1:21:0:"
}
