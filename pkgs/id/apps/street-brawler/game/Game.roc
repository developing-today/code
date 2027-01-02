# Street Brawler — Classic arcade / 16-bit side-scrolling beat-'em-up & arena fighter.
# Pure, deterministic 2.5D lane-grid game (3 depth lanes x 14 columns) with hit-cancel
# combos, parry timing windows, guard breaks, crowd-control knockback bowling, durable
# weapon pickups via rpg.Inventory, multi-phase bosses via rpg.Combat & rpg.Health,
# 1v1 best-of-3 duels, run history & KO ghosts via rogue.RunHistory, and simultaneous
# replay traces via replay.Overlay.

import lib.RocNum
import lib.RocText
import rpg.Health
import rpg.Inventory
import rpg.Combat
import rogue.RunHistory
import replay.Overlay
import primitives.Cohort

# ---------------------------------------------------------------------------
# Public Module & Types
# ---------------------------------------------------------------------------

FighterId : [Kira, Brutus, Vex]
GameMode : [Arcade, Duel]
EnemyKind : [Brawler, Knife, Guard, Grappler, Biker, Boss]
EnemyIntent : [Idle, Windup(U64), Guarding, Dizzy(U64), GrabReady, Launched(U64)]
PickupKind : [Food, Pipe, Bat, Token]
ViewMode : [Play, Help, Legend]

FighterSpec : {
    id : FighterId,
    code : Str,
    name : Str,
    glyph : Str,
    max_hp : U64,
    max_stamina : U64,
    attack : U64,
    defense : U64,
    speed : U64,
    special_name : Str,
    special_cost : U64,
    special_dmg : U64,
    special_aoe : Bool,
    guard_bonus : U64,
}

Enemy : {
    id : U64,
    kind : EnemyKind,
    name : Str,
    glyph : Str,
    lane : U64,
    col : U64,
    hp : U64,
    max_hp : U64,
    attack : U64,
    intent : EnemyIntent,
    cooldown : U64,
    facing_left : Bool,
    is_boss : Bool,
}

Pickup : {
    id : U64,
    kind : PickupKind,
    lane : U64,
    col : U64,
}

StageDef : {
    index : U64,
    name : Str,
    banner : Str,
    boss_name : Str,
    boss_hp : U64,
    boss_atk : U64,
    boss_def : U64,
    boss_telegraph : Str,
    boss_aoe : Bool,
}

Player : {
    lane : U64,
    col : U64,
    facing_right : Bool,
    health : Health.State,
    inventory : Inventory.State,
    meter : U64,
    max_meter : U64,
    stance : Str,
    guard_ticks : U64,
    parry_ready : Bool,
    counter_ticks : U64,
    chain_step : U64,
    combo_count : U64,
    max_combo : U64,
    combo_timer : U64,
    style_points : U64,
}

Model : {
    seed : U64,
    rng : U64,
    mode : GameMode,
    fighter : FighterId,
    stage : U64,
    wave : U64,
    player : Player,
    enemies : List(Enemy),
    pickups : List(Pickup),
    next_entity_id : U64,
    boss_fight : [None, Active(Combat.BossFight)],
    duel_state : [None, Active(Combat.DuelState)],
    duel_round : U64,
    duel_wins : U64,
    rival_wins : U64,
    score : U64,
    best_score : U64,
    ko_count : U64,
    parry_count : U64,
    ticks : U64,
    phase : Str,
    view_mode : ViewMode,
    notice : Str,
    last_hit : Str,
    death_cause : Str,
    cmd_log : List(Str),
    frames : List(Overlay.Frame),
    history : RunHistory.Ledger,
    timeline : Overlay.Timeline,
    run_recorded : Bool,
    cycle : U64,
    debt : U64,
    hints : U64,
    assist : U64,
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

# ---------------------------------------------------------------------------
# Constants & Specs
# ---------------------------------------------------------------------------

grid_lanes : U64
grid_lanes = 3

grid_cols : U64
grid_cols = 14

max_stage : U64
max_stage = 3

max_seed : U64
max_seed = 999999

max_meter_cap : U64
max_meter_cap = 100

combo_window : U64
combo_window = 4

max_ticks_limit : U64
max_ticks_limit = 220

max_cycle : U64
max_cycle = 9

max_debt : U64
max_debt = 2000

max_assist : U64
max_assist = 3

fighter_spec : FighterId -> FighterSpec
fighter_spec = |fid| match fid {
    Kira => {
        id: Kira,
        code: "kira",
        name: "Kira",
        glyph: "K",
        max_hp: 90,
        max_stamina: 60,
        attack: 12,
        defense: 3,
        speed: 8,
        special_name: "Crescent Flurry",
        special_cost: 40,
        special_dmg: 28,
        special_aoe: Bool.False,
        guard_bonus: 2,
    }
    Brutus => {
        id: Brutus,
        code: "brutus",
        name: "Brutus",
        glyph: "B",
        max_hp: 125,
        max_stamina: 50,
        attack: 16,
        defense: 6,
        speed: 5,
        special_name: "Seismic Slam",
        special_cost: 45,
        special_dmg: 26,
        special_aoe: Bool.True,
        guard_bonus: 4,
    }
    Vex => {
        id: Vex,
        code: "vex",
        name: "Vex",
        glyph: "V",
        max_hp: 100,
        max_stamina: 55,
        attack: 14,
        defense: 4,
        speed: 7,
        special_name: "Tempest Counter",
        special_cost: 35,
        special_dmg: 25,
        special_aoe: Bool.False,
        guard_bonus: 3,
    }
}

fighter_snap_code : FighterId -> Str
fighter_snap_code = |fid| match fid {
    Kira => "K"
    Brutus => "B"
    Vex => "V"
}

parse_fighter_snap : Str -> Try(FighterId, [Invalid])
parse_fighter_snap = |s|
    if s == "K" { Ok(Kira) }
    else if s == "B" { Ok(Brutus) }
    else if s == "V" { Ok(Vex) }
    else { Err(Invalid) }

mode_snap_code : GameMode -> Str
mode_snap_code = |mode| match mode {
    Arcade => "A"
    Duel => "D"
}

parse_mode_snap : Str -> Try(GameMode, [Invalid])
parse_mode_snap = |s|
    if s == "A" { Ok(Arcade) }
    else if s == "D" { Ok(Duel) }
    else { Err(Invalid) }

stage_def : U64 -> StageDef
stage_def = |idx|
    if idx <= 1 {
        {
            index: 1,
            name: "Neon Alley",
            banner: "=== STAGE 1: NEON ALLEY ===",
            boss_name: "Viper King",
            boss_hp: 75,
            boss_atk: 12,
            boss_def: 2,
            boss_telegraph: "Alley Sweeper",
            boss_aoe: Bool.True,
        }
    } else if idx == 2 {
        {
            index: 2,
            name: "Subway Platform",
            banner: "=== STAGE 2: SUBWAY PLATFORM ===",
            boss_name: "Iron Knuckle",
            boss_hp: 95,
            boss_atk: 15,
            boss_def: 4,
            boss_telegraph: "Rail Charge",
            boss_aoe: Bool.False,
        }
    } else {
        {
            index: 3,
            name: "Rooftop Dojo",
            banner: "=== STAGE 3: ROOFTOP DOJO ===",
            boss_name: "Shogun Kuro",
            boss_hp: 120,
            boss_atk: 18,
            boss_def: 5,
            boss_telegraph: "Crimson Tempest",
            boss_aoe: Bool.True,
        }
    }

pipe_def : Inventory.ItemDef
pipe_def = {
    id: "iron_pipe",
    name: "Iron Pipe",
    weight: 4,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Weapon),
    stats: { attack: 6, defense: 0, magic: 0, speed: 0, max_hp: 0 },
    max_durability: 8,
    tags: ["weapon", "street"],
}

bat_def : Inventory.ItemDef
bat_def = {
    id: "slugger_bat",
    name: "Slugger Bat",
    weight: 5,
    max_stack: 1,
    unique: Bool.False,
    slot: Equip(Weapon),
    stats: { attack: 9, defense: 0, magic: 0, speed: 0, max_hp: 0 },
    max_durability: 6,
    tags: ["weapon", "knockback"],
}

# ---------------------------------------------------------------------------
# Pure Helpers
# ---------------------------------------------------------------------------

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a < b { 0 } else { a - b }

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

next_rng : U64 -> U64
next_rng = |s| Combat.step_seed(if s == 0 { 13371337 } else { s })

make_health : U64, U64, U64 -> Health.State
make_health = |max_hp, max_stamina, max_shield|
    match Health.new({ max_hp, max_shield, max_lives: 1, max_mana: max_meter_cap, max_stamina }) {
        Ok(st) => st
        Err(_) => {
            hp: max_hp,
            max_hp,
            shield: max_shield,
            max_shield,
            lives: 1,
            max_lives: 1,
            mana: 0,
            max_mana: max_meter_cap,
            stamina: max_stamina,
            max_stamina,
            invuln_frames: 0,
            alive: Bool.True,
            effects: [],
        }
    }

make_player : FighterId -> Player
make_player = |fid| {
    spec = fighter_spec(fid)
    {
        lane: 1,
        col: 2,
        facing_right: Bool.True,
        health: make_health(spec.max_hp, spec.max_stamina, 0),
        inventory: Inventory.new(6, 50),
        meter: 25,
        max_meter: max_meter_cap,
        stance: "READY",
        guard_ticks: 0,
        parry_ready: Bool.False,
        counter_ticks: 0,
        chain_step: 0,
        combo_count: 0,
        max_combo: 0,
        combo_timer: 0,
        style_points: 0,
    }
}

weapon_attack_bonus : Inventory.State -> U64
weapon_attack_bonus = |inv| {
    atk = Inventory.total_stats(inv).attack
    if atk <= 0 { 0 } else { I64.to_u64_wrap(atk) }
}

equipped_weapon_label : Inventory.State -> Str
equipped_weapon_label = |inv| match Inventory.get_slot(inv.equipment, Weapon) {
    Empty => "Fists"
    Equipped(stack) =>
        if stack.durability == 0 {
            "Fists"
        } else {
            "${stack.def.name}(${U64.to_str(stack.durability)}/${U64.to_str(stack.def.max_durability)})"
        }
}

has_bat_equipped : Inventory.State -> Bool
has_bat_equipped = |inv| match Inventory.get_slot(inv.equipment, Weapon) {
    Empty => Bool.False
    Equipped(stack) => stack.def.id == "slugger_bat" and stack.durability > 0
}

wear_weapon : Inventory.State -> { inv : Inventory.State, broke : Bool }
wear_weapon = |inv| match Inventory.damage_equipped_durability(inv, Weapon, 1) {
    Ok(res) =>
        if res.broken {
            match Inventory.unequip(res.state, Weapon) {
                Ok(un) => { inv: match Inventory.remove_item(un, "iron_pipe", 1) {
                    Ok(cleaned) => cleaned
                    Err(_) => match Inventory.remove_item(un, "slugger_bat", 1) {
                        Ok(cleaned2) => cleaned2
                        Err(_) => un
                    }
                }, broke: Bool.True }
                Err(_) => { inv: res.state, broke: Bool.True }
            }
        } else {
            { inv: res.state, broke: Bool.False }
        }
    Err(_) => { inv, broke: Bool.False }
}

style_rank : U64 -> Str
style_rank = |pts|
    if pts >= 165 { "SS" }
    else if pts >= 115 { "S" }
    else if pts >= 75 { "A" }
    else if pts >= 45 { "B" }
    else if pts >= 20 { "C" }
    else { "D" }

style_multiplier : U64 -> U64
style_multiplier = |pts|
    if pts >= 165 { 3 }
    else if pts >= 115 { 2 }
    else if pts >= 75 { 2 }
    else { 1 }

# Escalation cycle (won runs raise it, lost runs ease it): foes gain
# +10% HP and +1 ATK per cycle and the bell comes 5 ticks sooner.
# Assist (retrying after a loss via reset) shaves 5% foe HP per level.
tick_limit : Model -> U64
tick_limit = |m| sat_sub(max_ticks_limit, RocNum.min_u64(m.cycle, max_cycle) * 5)

scale_enemy : Enemy, U64, U64 -> Enemy
scale_enemy = |e, cycle, assist| {
    c = RocNum.min_u64(cycle, max_cycle)
    a = RocNum.min_u64(assist, max_assist)
    scaled_hp = e.max_hp + (e.max_hp * c) / 10
    final_hp = RocNum.min_u64(sat_sub(scaled_hp, (scaled_hp * a) / 20), scaled_hp)
    hp = if final_hp == 0 { 1 } else { final_hp }
    { ..e, hp, max_hp: hp, attack: e.attack + c }
}

# S-F grade: effective score is score minus anti-farm debt; a win floors
# at C, assist caps at B, deep debt caps at D, a loss grades on progress.
grade : Model -> Str
grade = |m| {
    eff = sat_sub(m.score, m.debt)
    base =
        if m.phase == "won" {
            if eff >= 3500 { "S" }
            else if eff >= 2600 { "A" }
            else if eff >= 1800 { "B" }
            else { "C" }
        } else if m.stage >= 3 or m.duel_wins >= 1 or eff >= 1500 {
            "D"
        } else if m.stage >= 2 or eff >= 700 {
            "E"
        } else {
            "F"
        }
    if m.debt >= 600 and (base == "S" or base == "A" or base == "B" or base == "C") {
        "D"
    } else if m.assist > 0 and (base == "S" or base == "A") {
        "B"
    } else if m.hints > 6 and base == "S" {
        "A"
    } else {
        base
    }
}

# ---------------------------------------------------------------------------
# Enemy & Wave Spawning
# ---------------------------------------------------------------------------

make_enemy : U64, EnemyKind, U64, U64, U64 -> Enemy
make_enemy = |id, kind, lane, col, stage_num| {
    scale = sat_sub(stage_num, 1)
    match kind {
        Brawler => {
            hp = 24 + scale * 6
            { id, kind, name: "Brawler", glyph: "b", lane, col, hp, max_hp: hp, attack: 8 + scale * 2, intent: Idle, cooldown: 1, facing_left: Bool.True, is_boss: Bool.False }
        }
        Knife => {
            hp = 18 + scale * 4
            { id, kind, name: "Knife Striker", glyph: "n", lane, col, hp, max_hp: hp, attack: 11 + scale * 2, intent: Idle, cooldown: 1, facing_left: Bool.True, is_boss: Bool.False }
        }
        Guard => {
            hp = 34 + scale * 7
            { id, kind, name: "Shield Guard", glyph: "s", lane, col, hp, max_hp: hp, attack: 9 + scale * 2, intent: Guarding, cooldown: 2, facing_left: Bool.True, is_boss: Bool.False }
        }
        Grappler => {
            hp = 40 + scale * 8
            { id, kind, name: "Grappler", glyph: "g", lane, col, hp, max_hp: hp, attack: 13 + scale * 2, intent: Idle, cooldown: 2, facing_left: Bool.True, is_boss: Bool.False }
        }
        Biker => {
            hp = 22 + scale * 5
            { id, kind, name: "Rush Biker", glyph: "r", lane, col, hp, max_hp: hp, attack: 12 + scale * 3, intent: Windup(1), cooldown: 1, facing_left: Bool.True, is_boss: Bool.False }
        }
        Boss => {
            def = stage_def(stage_num)
            { id, kind: Boss, name: def.boss_name, glyph: "M", lane, col, hp: def.boss_hp, max_hp: def.boss_hp, attack: def.boss_atk, intent: Idle, cooldown: 1, facing_left: Bool.True, is_boss: Bool.True }
        }
    }
}

build_boss_fight : FighterSpec, StageDef, U64 -> [None, Active(Combat.BossFight)]
build_boss_fight = |spec, def, seed| {
    boss_c : Combat.Combatant
    boss_c = {
        id: "boss",
        name: def.boss_name,
        health: make_health(def.boss_hp, 100, 0),
        attack: def.boss_atk,
        defense: def.boss_def,
        speed: 6,
        target_priority: Frontline,
    }
    hero_c : Combat.Combatant
    hero_c = {
        id: spec.code,
        name: spec.name,
        health: make_health(spec.max_hp, spec.max_stamina, 0),
        attack: spec.attack,
        defense: spec.defense,
        speed: spec.speed,
        target_priority: Frontline,
    }
    phases : List(Combat.BossPhase)
    phases =
        if def.index == 1 {
            [
                { phase_index: 1, name: "Street Stance", hp_threshold_pct: 100, attack_bonus_pct: 0, defense_bonus: 0 },
                { phase_index: 2, name: "Alley Frenzy", hp_threshold_pct: 50, attack_bonus_pct: 25, defense_bonus: 0 },
            ]
        } else if def.index == 2 {
            [
                { phase_index: 1, name: "Enforcer", hp_threshold_pct: 100, attack_bonus_pct: 0, defense_bonus: 0 },
                { phase_index: 2, name: "Iron Plate", hp_threshold_pct: 60, attack_bonus_pct: 10, defense_bonus: 3 },
                { phase_index: 3, name: "Overdrive", hp_threshold_pct: 30, attack_bonus_pct: 40, defense_bonus: 1 },
            ]
        } else {
            [
                { phase_index: 1, name: "Dojo Master", hp_threshold_pct: 100, attack_bonus_pct: 0, defense_bonus: 0 },
                { phase_index: 2, name: "Blade Stance", hp_threshold_pct: 65, attack_bonus_pct: 25, defense_bonus: 1 },
                { phase_index: 3, name: "Dragon Soul", hp_threshold_pct: 35, attack_bonus_pct: 50, defense_bonus: 2 },
            ]
        }
    loot : List(Combat.LootDrop)
    loot = [
        { item_id: "arcade_token", min_qty: 1, max_qty: 2, drop_chance_pct: 100 },
        { item_id: "ramen_bowl", min_qty: 1, max_qty: 1, drop_chance_pct: 75 },
    ]
    match Combat.init_boss_fight(boss_c, [hero_c], phases, 24, loot, seed) {
        Ok(bf) => Active(bf)
        Err(_) => None
    }
}

build_duel_state : FighterSpec, StageDef, U64 -> [None, Active(Combat.DuelState)]
build_duel_state = |spec, def, seed| {
    hero_c : Combat.Combatant
    hero_c = {
        id: spec.code,
        name: spec.name,
        health: make_health(spec.max_hp, spec.max_stamina, 0),
        attack: spec.attack,
        defense: spec.defense,
        speed: spec.speed,
        target_priority: Frontline,
    }
    rival_c : Combat.Combatant
    rival_c = {
        id: "rival",
        name: def.boss_name,
        health: make_health(def.boss_hp, 100, 0),
        attack: def.boss_atk,
        defense: def.boss_def,
        speed: 6,
        target_priority: Frontline,
    }
    match Combat.new_duel(hero_c, rival_c, 500, 3, seed) {
        Ok(d0) => match Combat.duel_set_ready(d0, Challenger, Bool.True) {
            Ok(d1) => match Combat.duel_set_ready(d1, Opponent, Bool.True) {
                Ok(d2) => match Combat.duel_start(d2) {
                    Ok(started) => Active(started)
                    Err(_) => None
                }
                Err(_) => None
            }
            Err(_) => None
        }
        Err(_) => None
    }
}

archetype_for_roll : U64, U64 -> EnemyKind
archetype_for_roll = |stage_num, roll|
    if stage_num == 1 {
        if roll < 40 { Brawler } else if roll < 70 { Knife } else { Guard }
    } else if stage_num == 2 {
        if roll < 25 { Brawler } else if roll < 50 { Knife } else if roll < 75 { Guard } else { Grappler }
    } else {
        if roll < 20 { Knife } else if roll < 45 { Guard } else if roll < 70 { Grappler } else { Biker }
    }

spawn_wave : Model, U64, U64 -> Model
spawn_wave = |m, stage_num, wave_num| {
    r1 = next_rng(m.rng)
    r2 = next_rng(r1)
    r3 = next_rng(r2)
    def = stage_def(stage_num)
    spec = fighter_spec(m.fighter)
    if wave_num == 1 {
        # Seed actually shapes stage 1 too: archetypes, lane rotation and
        # pickup cells all roll, so a memorised seed-0 line does not port.
        e1_kind = archetype_for_roll(stage_num, r1 % 100)
        e2_kind = archetype_for_roll(stage_num, r2 % 100)
        e3_kind = archetype_for_roll(stage_num, r3 % 100)
        lane_off = r1 % 3
        e1 = scale_enemy(make_enemy(m.next_entity_id, e1_kind, (1 + lane_off) % 3, 7 + (r1 % 2), stage_num), m.cycle, m.assist)
        e2 = scale_enemy(make_enemy(m.next_entity_id + 1, e2_kind, lane_off % 3, 9 + (r2 % 3), stage_num), m.cycle, m.assist)
        e3 = scale_enemy(make_enemy(m.next_entity_id + 2, e3_kind, (2 + lane_off) % 3, 11 + (r3 % 2), stage_num), m.cycle, m.assist)
        p_kind = if stage_num == 2 { Bat } else { Pipe }
        p_lane = r2 % 3
        p1 : Pickup
        p1 = { id: m.next_entity_id + 3, kind: p_kind, lane: p_lane, col: 4 + (r1 % 3) }
        p2 : Pickup
        p2 = { id: m.next_entity_id + 4, kind: Token, lane: (p_lane + 1) % 3, col: 5 + (r3 % 2) }
        {
            ..m,
            stage: stage_num,
            wave: 1,
            rng: r3,
            enemies: [e1, e2, e3],
            pickups: [p1, p2],
            next_entity_id: m.next_entity_id + 5,
            boss_fight: None,
            notice: "${def.name} W1! Break foes & grab gear.",
        }
    } else {
        escort_kind = if stage_num == 1 { Brawler } else if stage_num == 2 { Biker } else { Grappler }
        escort = scale_enemy(make_enemy(m.next_entity_id, escort_kind, (r1 % 3), 9 + (r3 % 3), stage_num), m.cycle, m.assist)
        boss = scale_enemy(make_enemy(m.next_entity_id + 1, Boss, 1, 11, stage_num), m.cycle, m.assist)
        food : Pickup
        food = { id: m.next_entity_id + 2, kind: Food, lane: r2 % 3, col: 3 + (r1 % 3) }
        bf = build_boss_fight(spec, def, r2)
        {
            ..m,
            stage: stage_num,
            wave: 2,
            rng: r2,
            enemies: [escort, boss],
            pickups: List.append(m.pickups, food),
            next_entity_id: m.next_entity_id + 3,
            boss_fight: bf,
            notice: "BOSS: ${def.boss_name} enters ${def.name}!",
        }
    }
}

spawn_duel_round : Model, U64 -> Model
spawn_duel_round = |m, round_num| {
    stage_num = clamp_u64(round_num, 1, max_stage)
    def = stage_def(stage_num)
    spec = fighter_spec(m.fighter)
    boss = scale_enemy(make_enemy(m.next_entity_id, Boss, 1, 8 + ((m.rng + round_num) % 3), stage_num), m.cycle, m.assist)
    fresh_p = { ..make_player(m.fighter), lane: 1, col: 3 }
    duel = if round_num == 1 { build_duel_state(spec, def, m.rng) } else { m.duel_state }
    bf = build_boss_fight(spec, def, next_rng(m.rng))
    {
        ..m,
        stage: stage_num,
        wave: 1,
        duel_round: round_num,
        player: fresh_p,
        enemies: [boss],
        pickups: [],
        next_entity_id: m.next_entity_id + 1,
        boss_fight: bf,
        duel_state: duel,
        notice: "DUEL R${U64.to_str(round_num)}: ${spec.name} vs ${def.boss_name}!",
    }
}

# ---------------------------------------------------------------------------
# Initialization & Run Finalization
# ---------------------------------------------------------------------------

make_run : U64, GameMode, FighterId, U64, RunHistory.Ledger, Overlay.Timeline, U64, U64, U64 -> Model
make_run = |raw_seed, mode, fighter, best_score, history, timeline, cycle, debt, assist| {
    seed = raw_seed % (max_seed + 1)
    start_rng = next_rng(seed + 17)
    base : Model
    base = { difficulty: "normal",
        seed,
        rng: start_rng,
        mode,
        fighter,
        stage: 1,
        wave: 1,
        player: make_player(fighter),
        enemies: [],
        pickups: [],
        next_entity_id: 1,
        boss_fight: None,
        duel_state: None,
        duel_round: 1,
        duel_wins: 0,
        rival_wins: 0,
        score: 0,
        best_score,
        ko_count: 0,
        parry_count: 0,
        ticks: 0,
        phase: "in_progress",
        view_mode: Play,
        notice: "",
        last_hit: "",
        death_cause: "",
        cmd_log: [],
        frames: [{ tick: 0, x: 2, y: 1, state: "ready" }],
        history,
        timeline,
        run_recorded: Bool.False,
        cycle: RocNum.min_u64(cycle, max_cycle),
        debt: RocNum.min_u64(debt, max_debt),
        hints: 0,
        assist: RocNum.min_u64(assist, max_assist),
    }
    spawned = match mode {
        Arcade => spawn_wave(base, 1, 1)
        Duel => spawn_duel_round(base, 1)
    }
    boosted = if spawned.assist > 0 {
        { ..spawned, player: { ..spawned.player, meter: RocNum.min_u64(spawned.player.meter + spawned.assist * 15, spawned.player.max_meter) } }
    } else {
        spawned
    }
    if boosted.cycle > 0 or boosted.debt > 0 or boosted.assist > 0 {
        { ..boosted, notice: "${boosted.notice} Cycle ${U64.to_str(boosted.cycle + 1)}, debt ${U64.to_str(boosted.debt)}, assist ${U64.to_str(boosted.assist)}." }
    } else {
        boosted
    }
}

init : U64 -> Model
init = |seed| make_run(seed, Arcade, Kira, 0, RunHistory.empty, Overlay.empty, 0, 0, 0)

# Anti-farm transitions, applied however the next run is started (reset,
# next, seed, char, mode) so no door dodges them: unfinished score never
# banks into best; abandoning a started run adds debt; a win escalates
# the cycle; a loss eases it (next/switch) or grants capped assist
# (reset-retry). Debt/cycle/assist ride the snapshot, so quitting and
# restoring does not shed them. Setup before tick 1 stays free.
reset_keep_meta : Model, U64, GameMode, FighterId, Str -> Model
reset_keep_meta = |m, seed, mode, fighter, via| {
    meta =
        if m.phase == "won" {
            { cycle: RocNum.min_u64(m.cycle + 1, max_cycle), debt: sat_sub(m.debt, 100), assist: 0 }
        } else if m.phase == "lost" and via == "reset" {
            { cycle: m.cycle, debt: sat_sub(m.debt, 50), assist: RocNum.min_u64(m.assist + 1, max_assist) }
        } else if m.phase == "lost" {
            { cycle: sat_sub(m.cycle, 1), debt: sat_sub(m.debt, 50), assist: 0 }
        } else if m.ticks > 0 {
            { cycle: m.cycle, debt: RocNum.min_u64(m.debt + 150, max_debt), assist: 0 }
        } else {
            { cycle: m.cycle, debt: m.debt, assist: m.assist }
        }
    make_run(seed, mode, fighter, m.best_score, m.history, m.timeline, meta.cycle, meta.debt, meta.assist)
}

record_frame : Model, Str -> Model
record_frame = |m, st| {
    frame : Overlay.Frame
    frame = {
        tick: m.ticks,
        x: U64.to_i64_wrap(m.player.col),
        y: U64.to_i64_wrap(m.player.lane),
        state: st,
    }
    { ..m, frames: List.append(m.frames, frame) }
}

finalize_run : Model, RunHistory.Outcome, Str -> Model
finalize_run = |m, outcome, cause|
    if m.run_recorded {
        m
    } else {
        spec = fighter_spec(m.fighter)
        best = if m.score > m.best_score { m.score } else { m.best_score }
        mode_tag = if m.mode == Arcade { "arcade" } else { "duel" }
        loadout = [spec.code, mode_tag, equipped_weapon_label(m.player.inventory)]
        attempt_in : RunHistory.AttemptInput
        attempt_in = {
            player_id: spec.code,
            seed: m.seed,
            depth_reached: m.stage,
            score: m.score,
            duration_ticks: m.ticks,
            death_cause: cause,
            death_position: {
                floor: m.stage,
                x: U64.to_i64_wrap(m.player.col),
                y: U64.to_i64_wrap(m.player.lane),
            },
            loadout,
            outcome,
        }
        rec = RunHistory.record(m.history, attempt_in)
        ovl_outcome : Overlay.Outcome
        ovl_outcome = match outcome {
            Cleared => Cleared
            _ => Failed({
                tick: m.ticks,
                x: U64.to_i64_wrap(m.player.col),
                y: U64.to_i64_wrap(m.player.lane),
                cause,
            })
        }
        ovl_attempt : Overlay.Attempt
        ovl_attempt = {
            attempt_id: "run-${U64.to_str(rec.attempt.attempt)}",
            player_id: spec.code,
            label: "${spec.name} #${U64.to_str(rec.attempt.attempt)}",
            seed: m.seed,
            frames: m.frames,
            outcome: ovl_outcome,
        }
        next_timeline = Overlay.add_attempt(m.timeline, ovl_attempt)
        {
            ..m,
            best_score: best,
            history: rec.ledger,
            timeline: next_timeline,
            death_cause: cause,
            run_recorded: Bool.True,
        }
    }

# ---------------------------------------------------------------------------
# Spatial & Enemy Helpers
# ---------------------------------------------------------------------------

enemy_at : List(Enemy), U64, U64 -> Try(Enemy, [None])
enemy_at = |enemies, lane, col|
    List.fold_until(enemies, Err(None), |_, e|
        if e.lane == lane and e.col == col { Break(Ok(e)) } else { Continue(Err(None)) }
    )

enemy_occupied : List(Enemy), U64, U64 -> Bool
enemy_occupied = |enemies, lane, col| match enemy_at(enemies, lane, col) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

find_front_target : List(Enemy), U64, U64, Bool, U64 -> Try(Enemy, [None])
find_front_target = |enemies, lane, col, facing_right, reach|
    List.fold(enemies, Err(None), |best, e| {
        if e.lane != lane {
            best
        } else {
            in_front = if facing_right {
                e.col >= col and e.col <= col + reach
            } else {
                e.col <= col and col <= e.col + reach
            }
            if !in_front {
                best
            } else {
                dist = RocNum.abs_diff(e.col, col)
                match best {
                    Err(_) => Ok(e)
                    Ok(prev) => if dist < RocNum.abs_diff(prev.col, col) { Ok(e) } else { best }
                }
            }
        }
    })

apply_knockback : List(Enemy), U64, Bool, U64 -> { enemies : List(Enemy), bowling_hits : U64 }
apply_knockback = |enemies, target_id, push_right, steps|
    if steps == 0 {
        { enemies, bowling_hits: 0 }
    } else {
        target_opt = List.fold_until(enemies, Err(None), |_, e|
            if e.id == target_id { Break(Ok(e)) } else { Continue(Err(None)) }
        )
        match target_opt {
            Err(_) => { enemies, bowling_hits: 0 }
            Ok(target) => {
                dest_col = if push_right {
                    RocNum.min_u64(target.col + steps, grid_cols - 1)
                } else {
                    sat_sub(target.col, steps)
                }
                if dest_col == target.col {
                    { enemies, bowling_hits: 0 }
                } else {
                    collided_opt = List.fold_until(enemies, Err(None), |_, e| {
                        if e.id == target.id or e.lane != target.lane {
                            Continue(Err(None))
                        } else {
                            between = if push_right {
                                e.col > target.col and e.col <= dest_col
                            } else {
                                e.col < target.col and e.col >= dest_col
                            }
                            if between { Break(Ok(e)) } else { Continue(Err(None)) }
                        }
                    })
                    match collided_opt {
                        Err(_) => {
                            moved = List.map(enemies, |e| if e.id == target.id { { ..e, col: dest_col } } else { e })
                            { enemies: moved, bowling_hits: 0 }
                        }
                        Ok(bystander) => {
                            stop_col = if push_right { sat_sub(bystander.col, 1) } else { RocNum.min_u64(bystander.col + 1, grid_cols - 1) }
                            bowled = List.map(enemies, |e| {
                                if e.id == target.id {
                                    { ..e, col: stop_col, hp: sat_sub(e.hp, 6), intent: Dizzy(1) }
                                } else if e.id == bystander.id {
                                    { ..e, hp: sat_sub(e.hp, 6), intent: Dizzy(1) }
                                } else {
                                    e
                                }
                            })
                            { enemies: bowled, bowling_hits: 1 }
                        }
                    }
                }
            }
        }
    }

sync_boss_attack : [None, Active(Combat.BossFight)], FighterSpec, U64 -> [None, Active(Combat.BossFight)]
sync_boss_attack = |bf_opt, spec, scale_pct| match bf_opt {
    None => None
    Active(bf) => match Combat.boss_party_attack(bf, spec.code, scale_pct) {
        Ok(res) => Active(res.fight)
        Err(_) => Active(bf)
    }
}

sync_boss_hp : Model, U64 -> Model
sync_boss_hp = |m, new_hp| match m.boss_fight {
    None => m
    Active(bf) => {
        b_hp = { ..bf.boss.health, hp: RocNum.min_u64(new_hp, bf.boss.health.max_hp), alive: new_hp > 0 }
        { ..m, boss_fight: Active({ ..bf, boss: { ..bf.boss, health: b_hp } }) }
    }
}

# ---------------------------------------------------------------------------
# Pickups & Equipment
# ---------------------------------------------------------------------------

pickup_on_cell : List(Pickup), U64, U64 -> Try(Pickup, [None])
pickup_on_cell = |pickups, lane, col|
    List.fold_until(pickups, Err(None), |_, p|
        if p.lane == lane and p.col == col { Break(Ok(p)) } else { Continue(Err(None)) }
    )

equip_weapon_pickup : Inventory.State, Inventory.ItemDef -> Try(Inventory.State, [Full])
equip_weapon_pickup = |inv, def| {
    # Replace currently equipped weapon cleanly so players always enjoy the new pickup.
    cleared = match Inventory.get_slot(inv.equipment, Weapon) {
        Empty => inv
        Equipped(old) => match Inventory.unequip(inv, Weapon) {
            Ok(un) => match Inventory.remove_item(un, old.def.id, 1) {
                Ok(rm) => rm
                Err(_) => un
            }
            Err(_) => inv
        }
    }
    match Inventory.add_item(cleared, def, 1) {
        Err(_) => Err(Full)
        Ok(with_bag) => {
            idx = sat_sub(List.len(with_bag.bag), 1)
            match Inventory.equip_from_bag(with_bag, idx) {
                Ok(equipped) => Ok(equipped)
                Err(_) => Err(Full)
            }
        }
    }
}

collect_pickup : Model, Pickup, Bool -> Model
collect_pickup = |m, pk, allow_weapon| {
    remaining = List.keep_if(m.pickups, |p| p.id != pk.id)
    match pk.kind {
        Food => {
            healed = Health.heal(m.player.health, 25)
            p = { ..m.player, health: healed.state }
            { ..m, player: p, pickups: remaining, notice: "Ramen! +${U64.to_str(healed.restored)} HP." }
        }
        Token => {
            next_meter = RocNum.min_u64(m.player.meter + 25, m.player.max_meter)
            p = { ..m.player, meter: next_meter, style_points: m.player.style_points + 10 }
            { ..m, player: p, pickups: remaining, score: m.score + 150, notice: "Gold Token! +150 pts +25 meter." }
        }
        Pipe =>
            if !allow_weapon {
                { ..m, notice: "Iron Pipe here! Press E to equip." }
            } else {
                match equip_weapon_pickup(m.player.inventory, pipe_def) {
                    Ok(inv) => { ..m, player: { ..m.player, inventory: inv }, pickups: remaining, notice: "Equipped Iron Pipe (+6 ATK, 8 uses)!" }
                    Err(_) => { ..m, notice: "Bag full! Cannot equip Pipe." }
                }
            }
        Bat =>
            if !allow_weapon {
                { ..m, notice: "Slugger Bat here! Press E to equip." }
            } else {
                match equip_weapon_pickup(m.player.inventory, bat_def) {
                    Ok(inv) => { ..m, player: { ..m.player, inventory: inv }, pickups: remaining, notice: "Equipped Slugger Bat (+9 ATK, knockback!)!" }
                    Err(_) => { ..m, notice: "Bag full! Cannot equip Bat." }
                }
            }
    }
}

auto_collect_cell : Model -> Model
auto_collect_cell = |m| match pickup_on_cell(m.pickups, m.player.lane, m.player.col) {
    Err(_) => m
    Ok(pk) => collect_pickup(m, pk, Bool.False)
}

# ---------------------------------------------------------------------------
# Player Actions
# ---------------------------------------------------------------------------

do_move : Model, Str -> Model
do_move = |m, dir| {
    p = m.player
    next_pos =
        if dir == "w" { { lane: sat_sub(p.lane, 1), col: p.col, right: p.facing_right } }
        else if dir == "s" { { lane: RocNum.min_u64(p.lane + 1, grid_lanes - 1), col: p.col, right: p.facing_right } }
        else if dir == "a" { { lane: p.lane, col: sat_sub(p.col, 1), right: Bool.False } }
        else { { lane: p.lane, col: RocNum.min_u64(p.col + 1, grid_cols - 1), right: Bool.True } }
    if next_pos.lane == p.lane and next_pos.col == p.col {
        { ..m, notice: "Edge of arena!" }
    } else if enemy_occupied(m.enemies, next_pos.lane, next_pos.col) {
        { ..m, player: { ..p, facing_right: next_pos.right }, notice: "Blocked by foe! Strike or flank." }
    } else {
        moved_p = { ..p, lane: next_pos.lane, col: next_pos.col, facing_right: next_pos.right, stance: "STEP" }
        auto_collect_cell({ ..m, player: moved_p, notice: "Repositioned." })
    }
}

# Boss phases are real in the live fight, not just shadow Combat state:
# below 65% HP the boss hits +25% and gains +1 defense, below 35% +50%/+2,
# on top of the stage boss_def.
boss_phase : Enemy -> { atk_pct : U64, def_bonus : U64 }
boss_phase = |e|
    if !e.is_boss or e.max_hp == 0 { { atk_pct: 0, def_bonus: 0 } }
    else if e.hp * 100 <= e.max_hp * 35 { { atk_pct: 50, def_bonus: 2 } }
    else if e.hp * 100 <= e.max_hp * 65 { { atk_pct: 25, def_bonus: 1 } }
    else { { atk_pct: 0, def_bonus: 0 } }

apply_hit_to_enemy : Model, Enemy, U64, Bool, Bool, U64, U64, Str -> Model
apply_hit_to_enemy = |m, target, base_dmg, breaks_guard, launches, knockback, next_chain, move_name| {
    spec = fighter_spec(m.fighter)
    is_guarded = target.intent == Guarding
    is_juggle = match target.intent {
        Dizzy(_) => Bool.True
        Launched(_) => Bool.True
        _ => Bool.False
    }
    counter_bonus = if m.player.counter_ticks > 0 { 8 } else { 0 }
    juggle_bonus = if is_juggle { base_dmg / 2 } else { 0 }
    raw_total = base_dmg + counter_bonus + juggle_bonus
    guarded_dmg = if is_guarded and !breaks_guard {
        if raw_total / 2 == 0 { 1 } else { raw_total / 2 }
    } else {
        raw_total
    }
    boss_armor = if target.is_boss { stage_def(m.stage).boss_def + (boss_phase(target)).def_bonus } else { 0 }
    final_dmg = if guarded_dmg > boss_armor { guarded_dmg - boss_armor } else { 1 }
    new_hp = sat_sub(target.hp, final_dmg)
    new_intent =
        if launches and !target.is_boss { Launched(2) }
        else if breaks_guard and is_guarded { Dizzy(2) }
        else if is_juggle { Dizzy(1) }
        else { target.intent }
    w_res = wear_weapon(m.player.inventory)
    damaged_list = List.map(m.enemies, |e|
        if e.id == target.id { { ..e, hp: new_hp, intent: new_intent } } else { e }
    )
    extra_kb = if has_bat_equipped(m.player.inventory) and knockback > 0 { 1 } else { 0 }
    kb_res = if new_hp > 0 {
        # Bosses cannot be knockback-juggled at range: they hold their ground.
        apply_knockback(damaged_list, target.id, m.player.facing_right, if target.is_boss { 0 } else { knockback + extra_kb })
    } else {
        { enemies: damaged_list, bowling_hits: 0 }
    }
    survivors = List.keep_if(kb_res.enemies, |e| e.hp > 0)
    kos_now = sat_sub(List.len(m.enemies), List.len(survivors))
    new_combo = m.player.combo_count + 1 + kb_res.bowling_hits
    new_max_combo = if new_combo > m.player.max_combo { new_combo } else { m.player.max_combo }
    style_gain = 8 + (if next_chain >= 3 { 8 } else { 0 }) + (if is_juggle { 10 } else { 0 }) + (if counter_bonus > 0 { 12 } else { 0 }) + kb_res.bowling_hits * 10
    new_style = m.player.style_points + style_gain
    mult = style_multiplier(new_style)
    hit_pts = (final_dmg * 3 + kos_now * 100 + kb_res.bowling_hits * 60) * mult
    meter_gain = if next_chain == 4 { 0 } else { 10 + (if counter_bonus > 0 { 10 } else { 0 }) }
    next_meter = RocNum.min_u64(m.player.meter + meter_gain, m.player.max_meter)
    next_p = {
        ..m.player,
        inventory: w_res.inv,
        meter: next_meter,
        stance: move_name,
        chain_step: next_chain,
        combo_count: new_combo,
        max_combo: new_max_combo,
        combo_timer: combo_window,
        style_points: new_style,
        counter_ticks: 0,
    }
    bf_next = if target.is_boss {
        sync_boss_attack(m.boss_fight, spec, (final_dmg * 100) / (if spec.attack == 0 { 1 } else { spec.attack }))
    } else {
        m.boss_fight
    }
    tag_brk = if breaks_guard and is_guarded { " [GUARD BREAK!]" } else { "" }
    tag_ctr = if counter_bonus > 0 { " [COUNTER!]" } else { "" }
    tag_jug = if is_juggle { " [JUGGLE!]" } else { "" }
    tag_bowl = if kb_res.bowling_hits > 0 { " [BOWL!]" } else { "" }
    tag_wep = if w_res.broke { " [Weapon broke!]" } else { "" }
    hit_msg = "${move_name} hit ${target.name} for ${U64.to_str(final_dmg)}${tag_brk}${tag_ctr}${tag_jug}${tag_bowl}${tag_wep}"
    updated = {
        ..m,
        player: next_p,
        enemies: survivors,
        boss_fight: bf_next,
        score: m.score + hit_pts,
        ko_count: m.ko_count + kos_now,
        last_hit: hit_msg,
        notice: if kos_now > 0 { "${hit_msg} KO!" } else { hit_msg },
    }
    if target.is_boss { sync_boss_hp(updated, new_hp) } else { updated }
}

do_jab : Model -> Model
do_jab = |m| {
    spec = fighter_spec(m.fighter)
    w_bonus = weapon_attack_bonus(m.player.inventory)
    match find_front_target(m.enemies, m.player.lane, m.player.col, m.player.facing_right, 1) {
        Err(_) => {
            p = { ..m.player, stance: "JAB", chain_step: 0 }
            { ..m, player: p, notice: "Jab whiffed!" }
        }
        Ok(target) => {
            if m.player.chain_step == 1 {
                dmg = spec.attack + w_bonus + 2
                apply_hit_to_enemy(m, target, dmg, Bool.False, Bool.False, 0, 2, "Double Jab")
            } else {
                dmg = spec.attack + w_bonus
                apply_hit_to_enemy(m, target, dmg, Bool.False, Bool.False, 0, 1, "Jab")
            }
        }
    }
}

do_heavy : Model -> Model
do_heavy = |m| {
    # Heavy costs stamina (regen 4/tick): holding one button cannot statue-win.
    match Health.spend_stamina(m.player.health, 15) {
        Err(_) => { ..m, notice: "Too tired for Heavy Hook! Jab, move, or wait (P)." }
        Ok(h_spent) => do_heavy_paid({ ..m, player: { ..m.player, health: h_spent } })
    }
}

do_heavy_paid : Model -> Model
do_heavy_paid = |m| {
    spec = fighter_spec(m.fighter)
    w_bonus = weapon_attack_bonus(m.player.inventory)
    match find_front_target(m.enemies, m.player.lane, m.player.col, m.player.facing_right, 2) {
        Err(_) => {
            p = { ..m.player, stance: "HOOK", chain_step: 0 }
            { ..m, player: p, notice: "Heavy Hook whiffed!" }
        }
        Ok(target) => {
            cancel_bonus = if m.player.chain_step == 2 { 6 } else { 0 }
            dmg = spec.attack + w_bonus + 6 + cancel_bonus
            label = if cancel_bonus > 0 { "Chain Hook" } else { "Heavy Hook" }
            apply_hit_to_enemy(m, target, dmg, Bool.True, Bool.False, 2, 3, label)
        }
    }
}

do_special : Model -> Model
do_special = |m| {
    spec = fighter_spec(m.fighter)
    if m.player.meter < spec.special_cost {
        { ..m, notice: "Need ${U64.to_str(spec.special_cost)} meter for ${spec.special_name}!" }
    } else {
        spent_p = {
            ..m.player,
            meter: m.player.meter - spec.special_cost,
            stance: "SPECIAL",
        }
        m0 = { ..m, player: spent_p }
        if spec.special_aoe {
            in_range = List.keep_if(m0.enemies, |e|
                RocNum.abs_diff(e.lane, m0.player.lane) <= 1 and RocNum.abs_diff(e.col, m0.player.col) <= 2
            )
            if List.len(in_range) == 0 {
                { ..m0, notice: "${spec.special_name}! (No foes nearby)" }
            } else {
                fin_bonus = if m.player.chain_step == 3 { 12 } else { 0 }
                List.fold(in_range, m0, |acc, target|
                    apply_hit_to_enemy(acc, target, spec.special_dmg + fin_bonus, Bool.True, Bool.True, 2, 4, spec.special_name)
                )
            }
        } else {
            match find_front_target(m0.enemies, m0.player.lane, m0.player.col, m0.player.facing_right, 3) {
                Err(_) => { ..m0, notice: "${spec.special_name}! (Missed)" }
                Ok(target) => {
                    fin_bonus = if m.player.chain_step == 3 { 12 } else { 0 }
                    vex_bonus = if m.fighter == Vex and m.player.counter_ticks > 0 { 10 } else { 0 }
                    dmg = spec.special_dmg + fin_bonus + vex_bonus
                    label = if fin_bonus > 0 { "${spec.special_name} FINISHER" } else { spec.special_name }
                    apply_hit_to_enemy(m0, target, dmg, Bool.True, Bool.True, 2, 4, label)
                }
            }
        }
    }
}

do_block : Model -> Model
do_block = |m|
    # Guard costs stamina (regen 4/tick): holding [b] cannot parry forever.
    match Health.spend_stamina(m.player.health, 10) {
        Err(_) => { ..m, notice: "Too tired to guard! Move, roll, or wait (p)." }
        Ok(h_spent) => {
            p = {
                ..m.player,
                health: h_spent,
                stance: "PARRY",
                guard_ticks: 1,
                parry_ready: Bool.True,
            }
            { ..m, player: p, notice: "Guard up! Parry window active." }
        }
    }

do_roll : Model -> Model
do_roll = |m| {
    match Health.spend_stamina(m.player.health, 12) {
        Err(_) => { ..m, notice: "Too tired to roll! (Wait with P)" }
        Ok(h_spent) => {
            h_inv = Health.grant_invuln(h_spent, 1)
            dir_right = m.player.facing_right
            step1 = if dir_right { RocNum.min_u64(m.player.col + 1, grid_cols - 1) } else { sat_sub(m.player.col, 1) }
            step2 = if dir_right { RocNum.min_u64(m.player.col + 2, grid_cols - 1) } else { sat_sub(m.player.col, 2) }
            dest = if !enemy_occupied(m.enemies, m.player.lane, step2) { step2 }
                else if !enemy_occupied(m.enemies, m.player.lane, step1) { step1 }
                else { m.player.col }
            p = { ..m.player, col: dest, health: h_inv, stance: "ROLL" }
            auto_collect_cell({ ..m, player: p, notice: "Dodge roll! (Invulnerable)" })
        }
    }
}

do_throw : Model -> Model
do_throw = |m| {
    match Health.spend_stamina(m.player.health, 12) {
        Err(_) => { ..m, notice: "Too tired to throw! Jab, move, or wait (P)." }
        Ok(h_spent) => do_throw_paid({ ..m, player: { ..m.player, health: h_spent } })
    }
}

do_throw_paid : Model -> Model
do_throw_paid = |m| {
    spec = fighter_spec(m.fighter)
    match find_front_target(m.enemies, m.player.lane, m.player.col, m.player.facing_right, 1) {
        Err(_) => { ..m, player: { ..m.player, stance: "GRAB" }, notice: "Throw whiffed! Step adjacent." }
        Ok(target) => {
            dmg = spec.attack + (if m.fighter == Brutus { 12 } else { 7 })
            apply_hit_to_enemy(m, target, dmg, Bool.True, Bool.True, 3, 3, "Throw")
        }
    }
}

do_pickup : Model -> Model
do_pickup = |m| match pickup_on_cell(m.pickups, m.player.lane, m.player.col) {
    Err(_) => { ..m, notice: "Nothing here to pick up." }
    Ok(pk) => collect_pickup(m, pk, Bool.True)
}

do_wait : Model -> Model
do_wait = |m| {
    # Meter from waiting is capped per run: stalling a stuck foe cannot
    # farm specials. Stamina recovery stays available.
    waits_done = List.fold(m.cmd_log, 0, |n, c| if c == "p" { n + 1 } else { n })
    meter_gain = if waits_done < 8 { 5 } else { 0 }
    h_rest = Health.restore_stamina(m.player.health, 15)
    next_meter = RocNum.min_u64(m.player.meter + meter_gain, m.player.max_meter)
    p = { ..m.player, health: h_rest, meter: next_meter, stance: "READY" }
    { ..m, player: p, notice: "Caught breath (+15 stam, +${U64.to_str(meter_gain)} meter)." }
}

# ---------------------------------------------------------------------------
# Enemy AI, Telegraphing & Damage Resolution
# ---------------------------------------------------------------------------

hurt_player : Model, Enemy, U64, Str -> Model
hurt_player = |m, attacker, raw_dmg, move_label| {
    spec = fighter_spec(m.fighter)
    if m.player.parry_ready {
        # Parry rewards diminish and stop: baiting windups is not a score farm.
        bonus_meter = if m.parry_count >= 12 { 0 } else if m.fighter == Vex { 30 } else { 20 }
        parry_pts = if m.parry_count < 6 { 120 } else if m.parry_count < 12 { 30 } else { 0 }
        parry_style = if m.parry_count < 6 { 25 } else if m.parry_count < 12 { 10 } else { 0 }
        next_meter = RocNum.min_u64(m.player.meter + bonus_meter, m.player.max_meter)
        stunned_enemies = List.map(m.enemies, |e|
            if e.id == attacker.id { { ..e, intent: Dizzy(2), cooldown: 2 } } else { e }
        )
        p = {
            ..m.player,
            meter: next_meter,
            parry_ready: Bool.False,
            guard_ticks: 0,
            counter_ticks: 2,
            style_points: m.player.style_points + parry_style,
            stance: "PARRY!",
        }
        {
            ..m,
            player: p,
            enemies: stunned_enemies,
            score: m.score + parry_pts,
            parry_count: m.parry_count + 1,
            notice: "PARRY ${attacker.name}! Stunned + counter open!",
        }
    } else if Health.is_invulnerable(m.player.health) {
        { ..m, notice: "Dodged ${attacker.name}'s ${move_label}!" }
    } else {
        guard_mit = if m.player.guard_ticks > 0 { spec.guard_bonus } else { 0 }
        total_def = spec.defense + guard_mit
        mit = if raw_dmg <= total_def { 1 } else { raw_dmg - total_def }
        outcome = Health.apply_damage(m.player.health, mit)
        p = {
            ..m.player,
            health: outcome.state,
            combo_count: 0,
            combo_timer: 0,
            chain_step: 0,
            style_points: sat_sub(m.player.style_points, 12),
            stance: "HIT!",
        }
        cause = "${attacker.name} (${move_label})"
        {
            ..m,
            player: p,
            death_cause: if outcome.died { cause } else { m.death_cause },
            notice: "${m.notice} ${attacker.name} hits -${U64.to_str(outcome.hp_lost)} HP!",
        }
    }
}

step_enemy_toward : List(Enemy), Enemy, U64, U64, U64 -> { lane : U64, col : U64 }
step_enemy_toward = |enemies, e, target_lane, target_col, max_step| {
    # Prefer aligning lane first, then closing horizontal distance.
    if e.lane != target_lane {
        next_lane = if e.lane < target_lane { e.lane + 1 } else { sat_sub(e.lane, 1) }
        if !enemy_occupied(enemies, next_lane, e.col) {
            { lane: next_lane, col: e.col }
        } else {
            { lane: e.lane, col: e.col }
        }
    } else {
        dist = RocNum.abs_diff(e.col, target_col)
        if dist <= 1 {
            { lane: e.lane, col: e.col }
        } else {
            step = RocNum.min_u64(max_step, sat_sub(dist, 1))
            next_col = if e.col > target_col { sat_sub(e.col, step) } else { RocNum.min_u64(e.col + step, grid_cols - 1) }
            if !enemy_occupied(enemies, e.lane, next_col) and !(next_col == target_col and e.lane == target_lane) {
                { lane: e.lane, col: next_col }
            } else {
                { lane: e.lane, col: e.col }
            }
        }
    }
}

tick_single_enemy : Model, Enemy -> Model
tick_single_enemy = |m, e|
    if !Health.is_alive(m.player.health) {
        m
    } else {
        match e.intent {
            Dizzy(t) => {
                next_i = if t <= 1 { Idle } else { Dizzy(t - 1) }
                { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, intent: next_i } } else { x }) }
            }
            Launched(t) => {
                next_i = if t <= 1 { Dizzy(1) } else { Launched(t - 1) }
                { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, intent: next_i } } else { x }) }
            }
            Windup(t) =>
                if t > 1 {
                    { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, intent: Windup(t - 1) } } else { x }) }
                } else {
                    # Execute telegraphed strike!
                    same_lane = e.lane == m.player.lane
                    reach = if e.kind == Biker { 4 } else if e.kind == Boss { 2 } else { 1 }
                    in_range = same_lane and RocNum.abs_diff(e.col, m.player.col) <= reach
                    reset_i = if e.kind == Guard { Guarding } else { Idle }
                    moved_col = if e.kind == Biker {
                        if e.facing_left { sat_sub(e.col, 3) } else { RocNum.min_u64(e.col + 3, grid_cols - 1) }
                    } else {
                        e.col
                    }
                    final_col = if enemy_occupied(m.enemies, e.lane, moved_col) or (same_lane and moved_col == m.player.col) {
                        e.col
                    } else {
                        moved_col
                    }
                    m_updated = { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, col: final_col, intent: reset_i, cooldown: 1 } } else { x }) }
                    if in_range {
                        lbl = if e.is_boss { stage_def(m.stage).boss_telegraph } else if e.kind == Biker { "Nitro Charge" } else { "Strike" }
                        dmg = if e.is_boss { ((e.attack + 4) * (100 + (boss_phase(e)).atk_pct)) / 100 } else { e.attack }
                        hurt_player(m_updated, e, dmg, lbl)
                    } else {
                        m_updated
                    }
                }
            GrabReady => {
                in_grab = e.lane == m.player.lane and RocNum.abs_diff(e.col, m.player.col) <= 1
                m_updated = { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, intent: Idle, cooldown: 2 } } else { x }) }
                if in_grab { hurt_player(m_updated, e, e.attack + 3, "Suplex") } else { m_updated }
            }
            Guarding => {
                dist_x = RocNum.abs_diff(e.col, m.player.col)
                if e.lane == m.player.lane and dist_x <= 1 {
                    { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, intent: Windup(1) } } else { x }) }
                } else {
                    pos = step_enemy_toward(m.enemies, e, m.player.lane, m.player.col, 1)
                    { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, lane: pos.lane, col: pos.col, facing_left: pos.col >= m.player.col } } else { x }) }
                }
            }
            Idle => {
                dist_x = RocNum.abs_diff(e.col, m.player.col)
                same_lane = e.lane == m.player.lane
                if e.cooldown > 0 {
                    { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, cooldown: e.cooldown - 1 } } else { x }) }
                } else if same_lane and dist_x <= (if e.is_boss { 2 } else { 1 }) {
                    next_intent = if e.kind == Grappler { GrabReady } else { Windup(1) }
                    { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, intent: next_intent } } else { x }) }
                } else if e.kind == Biker and same_lane and dist_x <= 5 {
                    { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, intent: Windup(1), facing_left: e.col >= m.player.col } } else { x }) }
                } else {
                    step_sz = if e.kind == Knife { 2 } else { 1 }
                    pos = step_enemy_toward(m.enemies, e, m.player.lane, m.player.col, step_sz)
                    { ..m, enemies: List.map(m.enemies, |x| if x.id == e.id { { ..x, lane: pos.lane, col: pos.col, facing_left: pos.col >= m.player.col } } else { x }) }
                }
            }
        }
    }

step_enemies : Model -> Model
step_enemies = |m| {
    bf_ticked = match m.boss_fight {
        None => None
        Active(bf) => match Combat.boss_tick(bf) {
            Ok(res) => Active(res.fight)
            Err(_) => Active(bf)
        }
    }
    m0 = { ..m, boss_fight: bf_ticked }
    ids = List.map(m0.enemies, |e| e.id)
    List.fold(ids, m0, |acc, eid| {
        opt = List.fold_until(acc.enemies, Err(None), |_, e|
            if e.id == eid { Break(Ok(e)) } else { Continue(Err(None)) }
        )
        match opt {
            Err(_) => acc
            Ok(e) => tick_single_enemy(acc, e)
        }
    })
}

# ---------------------------------------------------------------------------
# Wave / Stage / Duel Progression
# ---------------------------------------------------------------------------

check_progression : Model -> Model
check_progression = |m|
    if !Health.is_alive(m.player.health) {
        if m.mode == Duel {
            next_rival = m.rival_wins + 1
            if next_rival >= 2 {
                done = { ..m, rival_wins: next_rival, phase: "lost", notice: "Defeated in best-of-3 duel!" }
                finalize_run(done, Failed, if m.death_cause == "" { "duel_ko" } else { m.death_cause })
            } else {
                spawn_duel_round({ ..m, rival_wins: next_rival }, m.duel_round + 1)
            }
        } else {
            done = { ..m, phase: "lost", notice: "KO! You fell in ${stage_def(m.stage).name}." }
            finalize_run(done, Failed, if m.death_cause == "" { "ko" } else { m.death_cause })
        }
    } else if List.len(m.enemies) == 0 {
        # Clearing the last foe on the final tick is a win, not a timeout:
        # progression is judged before the bell below.
        if m.mode == Duel {
            next_wins = m.duel_wins + 1
            if next_wins >= 2 {
                bonus = 500 + m.player.health.hp * 4
                done = { ..m, duel_wins: next_wins, score: m.score + bonus, phase: "won", notice: "DUEL CHAMPION! +${U64.to_str(bonus)} bonus!" }
                finalize_run(done, Cleared, "")
            } else {
                spawn_duel_round({ ..m, duel_wins: next_wins, score: m.score + 250 }, m.duel_round + 1)
            }
        } else if m.wave == 1 {
            spawn_wave({ ..m, score: m.score + 200 }, m.stage, 2)
        } else if m.stage < max_stage {
            healed = Health.heal(m.player.health, 30)
            restored = { ..m.player, health: healed.state, col: 2, lane: 1 }
            spawn_wave({ ..m, player: restored, score: m.score + 400 }, m.stage + 1, 1)
        } else {
            bonus = 1000 + m.player.health.hp * 5
            done = { ..m, score: m.score + bonus, phase: "won", notice: "CHAMPION! Cleared all 3 stages! +${U64.to_str(bonus)}" }
            finalize_run(done, Cleared, "")
        }
    } else if m.ticks >= tick_limit(m) {
        bell = if m.mode == Duel { "Time over! Duel bell rings." } else { "Time over! Arcade bell rings." }
        done = { ..m, phase: "lost", notice: bell }
        finalize_run(done, Failed, "timeout")
    } else {
        m
    }

decay_player_timers : Player -> Player
decay_player_timers = |p| {
    h_ticked = Health.tick(p.health).state
    h_stam = Health.restore_stamina(h_ticked, 4)
    next_combo_t = sat_sub(p.combo_timer, 1)
    next_combo = if next_combo_t == 0 { 0 } else { p.combo_count }
    next_chain = if next_combo_t == 0 { 0 } else { p.chain_step }
    {
        ..p,
        health: h_stam,
        guard_ticks: sat_sub(p.guard_ticks, 1),
        parry_ready: Bool.False,
        counter_ticks: sat_sub(p.counter_ticks, 1),
        combo_timer: next_combo_t,
        combo_count: next_combo,
        chain_step: next_chain,
    }
}

# ---------------------------------------------------------------------------
# Command Parsing & Update Loop
# ---------------------------------------------------------------------------

ascii_lower : Str -> Str
ascii_lower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {
    Ok(lowered) => lowered
    Err(_) => s
}

canonical_cmd : Str -> Try(Str, [Unknown])
canonical_cmd = |raw| {
    c = ascii_lower(Str.trim(raw))
    if c == "w" or c == "up" or c == "^" or c == "\u(1b)[a" { Ok("w") }
    else if c == "a" or c == "left" or c == "<" or c == "\u(1b)[d" { Ok("a") }
    else if c == "s" or c == "down" or c == "v" or c == "\u(1b)[b" { Ok("s") }
    else if c == "d" or c == "right" or c == ">" or c == "\u(1b)[c" { Ok("d") }
    else if c == "j" or c == "jab" or c == "punch" { Ok("j") }
    else if c == "k" or c == "heavy" or c == "hook" { Ok("k") }
    else if c == "u" or c == "special" or c == "uppercut" { Ok("u") }
    else if c == "b" or c == "block" or c == "parry" or c == "guard" { Ok("b") }
    else if c == "r" or c == "roll" or c == "dodge" { Ok("r") }
    else if c == "t" or c == "throw" or c == "grapple" or c == "grab" { Ok("t") }
    else if c == "e" or c == "pickup" or c == "gear" or c == "equip" or c == "get" or c == "take" { Ok("e") }
    else if c == "p" or c == "wait" or c == "rest" or c == "breath" { Ok("p") }
    else { Err(Unknown) }
}

run_action : Model, Str -> Model
run_action = |m, tok|
    if tok == "w" or tok == "a" or tok == "s" or tok == "d" { do_move(m, tok) }
    else if tok == "j" { do_jab(m) }
    else if tok == "k" { do_heavy(m) }
    else if tok == "u" { do_special(m) }
    else if tok == "b" { do_block(m) }
    else if tok == "r" { do_roll(m) }
    else if tok == "t" { do_throw(m) }
    else if tok == "e" { do_pickup(m) }
    else { do_wait(m) }

step_turn : Model, Str -> Model
step_turn = |m, tok| {
    after_action = run_action(m, tok)
    next_tick = m.ticks + 1
    logged = {
        ..after_action,
        ticks: next_tick,
        cmd_log: List.append(m.cmd_log, tok),
    }
    after_enemies = if List.len(logged.enemies) == 0 {
        logged
    } else {
        step_enemies(logged)
    }
    decayed = { ..after_enemies, player: decay_player_timers(after_enemies.player) }
    framed = record_frame(decayed, decayed.player.stance)
    check_progression(framed)
}

# Contextual, free (no tick) advice: telegraphs first, then guard, gear,
# meter, and finally closing distance. Never changes score or the snapshot log.
hint_text : Model -> Str
hint_text = |m| {
    spec = fighter_spec(m.fighter)
    winding = List.any(m.enemies, |e| match e.intent { Windup(_) => Bool.True, GrabReady => Bool.True, _ => Bool.False })
    guarding = List.any(m.enemies, |e| e.intent == Guarding and e.lane == m.player.lane and RocNum.abs_diff(e.col, m.player.col) <= 2)
    on_gear = match pickup_on_cell(m.pickups, m.player.lane, m.player.col) {
        Ok(pk) => pk.kind == Pipe or pk.kind == Bat
        Err(_) => Bool.False
    }
    foe_close = List.any(m.enemies, |e| e.lane == m.player.lane and RocNum.abs_diff(e.col, m.player.col) <= 1)
    next_effect = if m.phase == "won" { "cycle escalates" } else { "cycle eases" }
    reset_effect = if m.phase == "won" { "also escalates" } else { "retries with assist" }
    if m.phase != "in_progress" {
        "Hint: run ${m.phase}, grade ${grade(m)}, ${U64.to_str(m.score)} pts, debt ${U64.to_str(m.debt)}. [next] starts seed ${U64.to_str((m.seed + 1) % (max_seed + 1))} (${next_effect}), [reset] ${reset_effect}."
    } else if winding {
        "Hint: a foe is winding up (!/G) - Parry with [b] to stun it for a counter, [r] roll through it, or shift lane with [w]/[s]."
    } else if guarding {
        "Hint: guard [s] halves jabs - break it with [k] heavy or [t] throw, then chain j -> j -> k -> u."
    } else if on_gear {
        "Hint: weapon underfoot - [e] equips it before you engage."
    } else if foe_close and m.player.meter >= spec.special_cost {
        "Hint: foe in reach and meter full enough - ${spec.special_name} with [u], ideally after j -> j -> k for the finisher."
    } else if foe_close {
        "Hint: in jab range - chain [j], [j], [k]; watch for ! windups and Parry with [b]."
    } else if m.player.health.hp * 4 <= m.player.health.max_hp {
        "Hint: HP critical - grab + ramen if spawned, keep distance, [p] wait only when no foe can reach you."
    } else {
        "Hint: close on the nearest foe on its lane ([a]/[d]/[w]/[s]); grab | / $ pickups on the way. Clear both waves per stage, beat the stage-3 boss before tick ${U64.to_str(tick_limit(m))}."
    }
}

handle_setup_cmd : Model, Str -> Try(Model, [NotSetup])
handle_setup_cmd = |m, cmd| {
    trimmed = ascii_lower(Str.trim(cmd))
    if trimmed == "reset" or trimmed == "restart" or trimmed == "retry" or trimmed == "again" {
        Ok(reset_keep_meta(m, m.seed, m.mode, m.fighter, "reset"))
    } else if trimmed == "next" and m.phase != "in_progress" {
        Ok(reset_keep_meta(m, (m.seed + 1) % (max_seed + 1), m.mode, m.fighter, "next"))
    } else if trimmed == "next" {
        Ok({ ..m, notice: "ERROR: Next unlocks when the run ends - no turn taken. Finish it, or [reset] (abandon debt +150) to restart this seed now." })
    } else if trimmed == "hint" {
        # First 3 hints per run are free; further hints add debt that
        # survives reset/seed/char/mode and snapshot restore.
        hint_cost = if m.hints >= 3 { 25 } else { 0 }
        next_debt = RocNum.min_u64(m.debt + hint_cost, max_debt)
        cost_txt = if hint_cost > 0 { " (hint debt +25, total ${U64.to_str(next_debt)})" } else { "" }
        Ok({ ..m, hints: m.hints + 1, debt: next_debt, notice: "${hint_text(m)}${cost_txt}" })
    } else if trimmed == "help" or trimmed == "?" or trimmed == "commands" {
        Ok({ ..m, view_mode: Help, notice: "Help screen (any move returns)." })
    } else if trimmed == "legend" {
        Ok({ ..m, view_mode: Legend, notice: "Symbol legend (any move returns)." })
    } else if trimmed == "char" {
        Ok({ ..m, notice: "ERROR: Usage: char kira|brutus|vex - no turn taken." })
    } else if trimmed == "char kira" or trimmed == "kira" {
        Ok(reset_keep_meta(m, m.seed, m.mode, Kira, "switch"))
    } else if trimmed == "char brutus" or trimmed == "brutus" {
        Ok(reset_keep_meta(m, m.seed, m.mode, Brutus, "switch"))
    } else if trimmed == "char vex" or trimmed == "vex" {
        Ok(reset_keep_meta(m, m.seed, m.mode, Vex, "switch"))
    } else if trimmed == "mode" {
        Ok({ ..m, notice: "ERROR: Usage: mode arcade|duel - no turn taken." })
    } else if trimmed == "mode arcade" or trimmed == "arcade" {
        Ok(reset_keep_meta(m, m.seed, Arcade, m.fighter, "switch"))
    } else if trimmed == "mode duel" or trimmed == "duel" {
        Ok(reset_keep_meta(m, m.seed, Duel, m.fighter, "switch"))
    } else if trimmed == "seed" {
        Ok({ ..m, notice: "ERROR: Usage: seed <0..999999> - no turn taken." })
    } else if Str.starts_with(trimmed, "seed ") {
        val_str = Str.trim(Str.drop_prefix(trimmed, "seed "))
        match U64.from_str(val_str) {
            Ok(s) => if s > max_seed {
                Ok({ ..m, notice: "ERROR: Usage: seed <0..999999> (no wrap-around) - no turn taken." })
            } else {
                Ok(reset_keep_meta(m, s, m.mode, m.fighter, "switch"))
            }
            Err(_) => Ok({ ..m, notice: "ERROR: Usage: seed <0..999999> - no turn taken." })
        }
    } else if Str.starts_with(trimmed, "char ") {
        Ok({ ..m, notice: "ERROR: Usage: char kira|brutus|vex - no turn taken." })
    } else if Str.starts_with(trimmed, "mode ") {
        Ok({ ..m, notice: "ERROR: Usage: mode arcade|duel - no turn taken." })
    } else {
        Err(NotSetup)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
        if next.score > m.score and m.difficulty != "normal" {
            delta = next.score - m.score
            { ..next, score: m.score + Cohort.difficulty_score_bonus(delta, m.difficulty) }
        } else {
            next
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    cmd = Str.trim(raw)
    match handle_setup_cmd(m, cmd) {
        Ok(next) => next
        Err(NotSetup) =>
            if m.phase != "in_progress" {
                { ..m, notice: "ERROR: run ended (${m.phase}) - no turn taken. Use [next] [reset] [hint] [help] [legend], or char/mode/seed." }
            } else {
                match canonical_cmd(cmd) {
                    Ok(tok) => step_turn({ ..m, view_mode: Play }, tok)
                    Err(Unknown) =>
                        if cmd == "" {
                            { ..m, notice: "ERROR: empty command - no turn taken. Buttons list exact commands; [help] explains." }
                        } else if List.len(Str.to_utf8(cmd)) > 24 {
                            { ..m, notice: "ERROR: unknown command - no turn taken. Buttons list exact commands; [help] explains." }
                        } else {
                            { ..m, notice: "ERROR: unknown command '${cmd}' - no turn taken. Buttons list exact commands; [help] explains." }
                        }
                }
            }
    }
}

# ---------------------------------------------------------------------------
# Snapshot / Restore
# SB1:<seed>:<mode>:<char>:<cmds>            (legacy, default meta only;
#                                            byte-identical to old encodes)
# SB2:<seed>:<mode>:<char>:<cycle>:<debt>:<hints>:<assist>:<view>:<best>:<cmds>:<check>
# SB2 carries anti-farm/escalation meta so quitting cannot shed it, plus a
# checksum: tampering is rejected, not silently played. Numbers must be
# canonical, every field is bounds-checked, token count and total length
# are capped, and the replay must re-encode to the exact input string.
# Notice/history/timeline are transient meta and are not encoded.
# ---------------------------------------------------------------------------

view_snap_code : ViewMode -> Str
view_snap_code = |v| match v {
    Play => "P"
    Help => "H"
    Legend => "L"
}

parse_view_snap : Str -> Try(ViewMode, [Invalid])
parse_view_snap = |v|
    if v == "P" { Ok(Play) }
    else if v == "H" { Ok(Help) }
    else if v == "L" { Ok(Legend) }
    else { Err(Invalid) }

snap_checksum : Str -> Str
snap_checksum = |payload| {
    h = List.fold(Str.to_utf8(payload), 5381, |acc, b| (acc * 33 + U8.to_u64(b)) % 1000003)
    U64.to_str(h)
}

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
    cmds = Str.join_with(m.cmd_log, ",")
    if m.cycle == 0 and m.debt == 0 and m.hints == 0 and m.assist == 0 and m.view_mode == Play and m.best_score == 0 {
        "SB1:${U64.to_str(m.seed)}:${mode_snap_code(m.mode)}:${fighter_snap_code(m.fighter)}:${cmds}"
    } else {
        payload = "SB2:${U64.to_str(m.seed)}:${mode_snap_code(m.mode)}:${fighter_snap_code(m.fighter)}:${U64.to_str(m.cycle)}:${U64.to_str(m.debt)}:${U64.to_str(m.hints)}:${U64.to_str(m.assist)}:${view_snap_code(m.view_mode)}:${U64.to_str(m.best_score)}:${cmds}"
        "${payload}:${snap_checksum(payload)}"
    }
}

replay_tokens : Model, List(Str) -> Try(Model, [BadToken])
replay_tokens = |start, tokens|
    if List.len(tokens) > max_ticks_limit {
        Err(BadToken)
    } else {
        List.fold_until(tokens, Ok(start), |acc_res, tok|
            match acc_res {
                Err(e) => Break(Err(e))
                Ok(curr) =>
                    if tok == "" {
                        Break(Err(BadToken))
                    } else {
                        match canonical_cmd(tok) {
                            Err(Unknown) => Break(Err(BadToken))
                            Ok(norm) =>
                                if norm != tok or curr.phase != "in_progress" {
                                    Break(Err(BadToken))
                                } else {
                                    Continue(Ok(step_turn(curr, norm)))
                                }
                        }
                    }
            }
        )
    }

# Canonical bounded number: rejects leading zeros, signs and overflow text.
parse_bounded : Str, U64 -> Try(U64, [Invalid])
parse_bounded = |text, hi| match U64.from_str(text) {
    Ok(n) => if n <= hi and U64.to_str(n) == text { Ok(n) } else { Err(Invalid) }
    Err(_) => Err(Invalid)
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw|
    if List.len(Str.to_utf8(raw)) > 1200 {
        init(0)
    } else {
        match Str.split_on(raw, ":") {
            [ver, seed_s, mode_s, char_s, cmds_s] =>
                if ver != "SB1" {
                    init(0)
                } else {
                    match (parse_bounded(seed_s, max_seed), parse_mode_snap(mode_s), parse_fighter_snap(char_s)) {
                        (Ok(seed), Ok(mode), Ok(fighter)) => {
                            start = make_run(seed, mode, fighter, 0, RunHistory.empty, Overlay.empty, 0, 0, 0)
                            tokens = if cmds_s == "" { [] } else { Str.split_on(cmds_s, ",") }
                            match replay_tokens(start, tokens) {
                                Ok(replayed) => if snapshot(replayed) == raw { replayed } else { init(0) }
                                Err(_) => init(0)
                            }
                        }
                        _ => init(0)
                    }
                }
            [ver, seed_s, mode_s, char_s, cycle_s, debt_s, hints_s, assist_s, view_s, best_s, cmds_s, check_s] =>
                if ver != "SB2" {
                    init(0)
                } else {
                    parsed = (
                        parse_bounded(seed_s, max_seed),
                        parse_mode_snap(mode_s),
                        parse_fighter_snap(char_s),
                        parse_bounded(cycle_s, max_cycle),
                        parse_bounded(debt_s, max_debt),
                        parse_bounded(hints_s, 999),
                        parse_bounded(assist_s, max_assist),
                        parse_view_snap(view_s),
                        parse_bounded(best_s, 10000000),
                    )
                    match parsed {
                        (Ok(seed), Ok(mode), Ok(fighter), Ok(cycle), Ok(debt), Ok(hints), Ok(assist), Ok(view_mode), Ok(best)) => {
                            payload = "SB2:${seed_s}:${mode_s}:${char_s}:${cycle_s}:${debt_s}:${hints_s}:${assist_s}:${view_s}:${best_s}:${cmds_s}"
                            if snap_checksum(payload) != check_s {
                                init(0)
                            } else {
                                start = make_run(seed, mode, fighter, best, RunHistory.empty, Overlay.empty, cycle, debt, assist)
                                tokens = if cmds_s == "" { [] } else { Str.split_on(cmds_s, ",") }
                                match replay_tokens(start, tokens) {
                                    Ok(replayed) => {
                                        restored = { ..replayed, hints, view_mode, best_score: best, debt }
                                        if snapshot(restored) == raw { restored } else { init(0) }
                                    }
                                    Err(_) => init(0)
                                }
                            }
                        }
                        _ => init(0)
                    }
                }
            _ => init(0)
        }
    }

# ---------------------------------------------------------------------------
# Rendering & Views
# ---------------------------------------------------------------------------

intent_badge : EnemyIntent -> Str
intent_badge = |intent| match intent {
    Idle => "   "
    Windup(_) => " ! "
    Guarding => "[ ]"
    Dizzy(_) => " * "
    GrabReady => " G "
    Launched(_) => " ^ "
}

cell_text : Model, List(RunHistory.GhostMarker), U64, U64 -> Str
cell_text = |m, ghosts, lane, col| {
    spec = fighter_spec(m.fighter)
    if m.player.lane == lane and m.player.col == col {
        if m.player.facing_right { ">${spec.glyph}>" } else { "<${spec.glyph}<" }
    } else {
        match enemy_at(m.enemies, lane, col) {
            Ok(e) => match e.intent {
                Windup(_) => "!${e.glyph}!"
                Guarding => "[${e.glyph}]"
                Dizzy(_) => "*${e.glyph}*"
                GrabReady => "G${e.glyph}G"
                Launched(_) => "^${e.glyph}^"
                Idle => " ${e.glyph} "
            }
            Err(_) => match pickup_on_cell(m.pickups, lane, col) {
                Ok(pk) => match pk.kind {
                    Food => " + "
                    Pipe => " | "
                    Bat => " / "
                    Token => " $ "
                }
                Err(_) =>
                    if List.any(ghosts, |g| g.x == U64.to_i64_wrap(col) and g.y == U64.to_i64_wrap(lane)) {
                        " x "
                    } else {
                        " . "
                    }
            }
        }
    }
}

render_lane : Model, List(RunHistory.GhostMarker), U64 -> Str
render_lane = |m, ghosts, lane| {
    label = if lane == 0 { "L0" } else if lane == 1 { "L1" } else { "L2" }
    cells = List.map_with_index(List.repeat("", grid_cols), |_v, col| cell_text(m, ghosts, lane, col))
    "${label}|${Str.join_with(cells, "")}|"
}

boss_bar : Model -> Str
boss_bar = |m| {
    boss_opt = List.fold_until(m.enemies, Err(None), |_, e|
        if e.is_boss { Break(Ok(e)) } else { Continue(Err(None)) }
    )
    match boss_opt {
        Err(_) => ""
        Ok(b) => {
            phase_txt = match m.boss_fight {
                None => ""
                Active(bf) => " P${U64.to_str(bf.current_phase)}"
            }
            "\nBOSS ${b.name}${phase_txt}: ${U64.to_str(b.hp)}/${U64.to_str(b.max_hp)} HP ${intent_badge(b.intent)}"
        }
    }
}

enemy_telemetry : Model -> Str
enemy_telemetry = |m| {
    entries = List.map(m.enemies, |e|
        "${e.glyph}:${U64.to_str(e.hp)}/${U64.to_str(e.max_hp)}${intent_badge(e.intent)}"
    )
    if List.len(entries) == 0 { "FOES: none" } else { "FOES: ${Str.join_with(entries, "  ")}" }
}

goal_line : Model -> Str
goal_line = |m|
    if m.mode == Duel {
        "GOAL: win 2 duel rounds (best of 3) before tick ${U64.to_str(tick_limit(m))} for grade S-F; lose 2 rounds, all HP, or time and the run ends. Win escalates cycle, loss eases it."
    } else {
        "GOAL: clear both waves on all 3 stages and KO the stage-3 boss before tick ${U64.to_str(tick_limit(m))} for grade S-F; HP 0 or time out loses. Win escalates cycle, loss eases it."
    }

danger_line : Model -> Str
danger_line = |m| {
    winding = List.fold_until(m.enemies, Err(None), |_, e|
        match e.intent {
            Windup(_) => Break(Ok(e))
            GrabReady => Break(Ok(e))
            _ => Continue(Err(None))
        }
    )
    if m.phase == "won" {
        "\nDANGER: none - run won, grade ${grade(m)}. [next] or [reset] escalates to cycle ${U64.to_str(RocNum.min_u64(m.cycle + 1, max_cycle) + 1)}."
    } else if m.phase != "in_progress" {
        "\nDANGER: none - run ${m.phase}, grade ${grade(m)}. [next] eases the cycle; [reset] retries with assist ${U64.to_str(RocNum.min_u64(m.assist + 1, max_assist))}."
    } else {
        match winding {
            Ok(e) => "\nDANGER: ${e.name} telegraphs a strike - [b] parry, [r] roll, or shift lane now!"
            Err(_) =>
                if m.player.health.hp * 4 <= m.player.health.max_hp {
                    "\nDANGER: HP critical (${U64.to_str(m.player.health.hp)}) - find + ramen, keep distance!"
                } else if m.ticks + 30 >= tick_limit(m) {
                    "\nDANGER: bell at tick ${U64.to_str(tick_limit(m))} - finish the wave now!"
                } else {
                    ""
                }
        }
    }
}

# Declared button row for the default-controls deck: labels are exact
# lowercase commands, sent verbatim by deck, text box and terminal alike,
# and only commands that do something in the current state are listed
# (no dead [e] with nothing underfoot, no [u] without meter/target, no
# edge moves, no tired [k]/[b]/[r]/[t]). Typed aliases still work.
btn : Bool, Str -> List(Str)
btn = |cond, label| if cond { [label] } else { [] }

buttons_line : Model -> Str
buttons_line = |m|
    if m.phase != "in_progress" {
        "Buttons: [next] [reset] [hint] [help] [legend]"
    } else {
        spec = fighter_spec(m.fighter)
        p = m.player
        stam = p.health.stamina
        left_blocked = enemy_occupied(m.enemies, p.lane, sat_sub(p.col, 1))
        right_blocked = enemy_occupied(m.enemies, p.lane, RocNum.min_u64(p.col + 1, grid_cols - 1))
        jab_ok = match find_front_target(m.enemies, p.lane, p.col, p.facing_right, 1) { Ok(_) => Bool.True, Err(_) => Bool.False }
        heavy_ok = match find_front_target(m.enemies, p.lane, p.col, p.facing_right, 2) { Ok(_) => Bool.True, Err(_) => Bool.False }
        special_target = if spec.special_aoe {
            List.any(m.enemies, |e| RocNum.abs_diff(e.lane, p.lane) <= 1 and RocNum.abs_diff(e.col, p.col) <= 2)
        } else {
            match find_front_target(m.enemies, p.lane, p.col, p.facing_right, 3) { Ok(_) => Bool.True, Err(_) => Bool.False }
        }
        gear_ok = match pickup_on_cell(m.pickups, p.lane, p.col) { Ok(_) => Bool.True, Err(_) => Bool.False }
        labels = List.concat(
            List.concat(
                List.concat(btn(p.col > 0 and (!left_blocked or p.facing_right), "[a]"), btn(p.lane > 0 and !enemy_occupied(m.enemies, p.lane - 1, p.col), "[w]")),
                List.concat(btn(p.lane < grid_lanes - 1 and !enemy_occupied(m.enemies, p.lane + 1, p.col), "[s]"), btn(p.col < grid_cols - 1 and (!right_blocked or !p.facing_right), "[d]")),
            ),
            List.concat(
                List.concat(
                    List.concat(btn(jab_ok, "[j]"), btn(heavy_ok and stam >= 15, "[k]")),
                    List.concat(btn(special_target and p.meter >= spec.special_cost, "[u]"), btn(stam >= 10, "[b]")),
                ),
                List.concat(
                    List.concat(btn(stam >= 12, "[r]"), btn(jab_ok and stam >= 12, "[t]")),
                    List.concat(btn(gear_ok, "[e]"), ["[p]", "[hint]", "[help]", "[legend]", "[reset]"]),
                ),
            ),
        )
        "Buttons: ${Str.join_with(labels, " ")}"
    }

help_view : Model -> Str
help_view = |m|
    Str.join_with([
        "=== STREET BRAWLER — HELP ===",
        "Move: w/up  a/left  s/down  d/right",
        "Combat: j/jab (chain!)  k/heavy (guard break+kb)  u/special (meter)",
        "Defense: b/block (parry window!)  r/roll (i-frames)  t/throw (vs guard)",
        "Other: e/gear  p/wait  hint (3 free, then debt)  reset  next (after a run)  help  legend",
        "Buttons row lists exact commands valid right now; win escalates cycle, loss eases/assists, abandoning adds debt.",
        m.notice,
        "Setup: char kira|brutus|vex   mode arcade|duel   seed <N>",
        "Combo: j -> j -> k -> u for massive cancel & finisher bonus!",
        "Back: enter any move command. (${m.phase})",
        buttons_line(m),
    ], "\n")

legend_view : Model -> Str
legend_view = |m|
    Str.join_with([
        "=== STREET BRAWLER — LEGEND ===",
        ">K> / >B> / >V> : Player (Kira / Brutus / Vex) & facing",
        "b Brawler | n Knife | s Shield Guard | g Grappler | r Biker | M Boss",
        "Telegraphs: !x! windup  [x] guard  *x* dizzy  GxG grab  ^x^ launched",
        "Pickups: + Food(+25HP)  | Pipe(+6ATK)  / Bat(+9ATK+KB)  $ Token(+150)",
        "KO Ghost: x (prior failed run on this stage & seed)",
        "Back: enter any move command. (Stage ${U64.to_str(m.stage)})",
        m.notice,
        buttons_line(m),
    ], "\n")

view : Model -> Str
view = |m|
    match m.view_mode {
        Help => help_view(m)
        Legend => legend_view(m)
        Play => {
            spec = fighter_spec(m.fighter)
            def = stage_def(m.stage)
            mode_hdr = if m.mode == Arcade {
                "STAGE ${U64.to_str(m.stage)}/${U64.to_str(max_stage)} W${U64.to_str(m.wave)}"
            } else {
                "DUEL R${U64.to_str(m.duel_round)} (${U64.to_str(m.duel_wins)}-${U64.to_str(m.rival_wins)})"
            }
            hdr = "STREET BRAWLER  ${mode_hdr}  ${def.name}  [${m.phase}]"
            stats = "${spec.name} HP ${U64.to_str(m.player.health.hp)}/${U64.to_str(m.player.health.max_hp)}  STM ${U64.to_str(m.player.health.stamina)}  MTR ${U64.to_str(m.player.meter)}/${U64.to_str(m.player.max_meter)}  WEP ${equipped_weapon_label(m.player.inventory)}"
            combo = "SCORE ${U64.to_str(m.score)} (BEST ${U64.to_str(m.best_score)})  GRADE ${grade(m)}  CYCLE ${U64.to_str(m.cycle + 1)}  DEBT ${U64.to_str(m.debt)}  COMBO ${U64.to_str(m.player.combo_count)}  RANK ${style_rank(m.player.style_points)}  TICK ${U64.to_str(m.ticks)}/${U64.to_str(tick_limit(m))}"
            border = "  +${Str.repeat("---", grid_cols)}+"
            ghosts = RunHistory.ghosts_on_floor_for_seed(m.history, m.stage, m.seed)
            lanes = Str.join_with([render_lane(m, ghosts, 0), render_lane(m, ghosts, 1), render_lane(m, ghosts, 2)], "\n")
            ctr_tag = if m.player.counter_ticks > 0 { " [COUNTER READY]" } else { "" }
            footer = "STANCE ${m.player.stance}${ctr_tag}\n${buttons_line(m)}"
            "${hdr}\n${stats}\n${combo}\n${goal_line(m)}\n${border}\n${lanes}\n${border}${boss_bar(m)}\n${enemy_telemetry(m)}${danger_line(m)}\n${m.notice}\n${footer}"
        }
    }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# JSON & Record Export
# ---------------------------------------------------------------------------

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

quote_json : Str -> Str
quote_json = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            List.concat(out, [92, 117, 48, 48, hex_nibble(b / 16), hex_nibble(b % 16)])
        } else {
            List.append(out, b)
        }
    })
    RocText.text_of(List.append(escaped, 34))
}

active_timeline : Model -> Overlay.Timeline
active_timeline = |m|
    if m.run_recorded {
        m.timeline
    } else {
        spec = fighter_spec(m.fighter)
        curr_attempt : Overlay.Attempt
        curr_attempt = {
            attempt_id: "live",
            player_id: spec.code,
            label: "${spec.name} (live)",
            seed: m.seed,
            frames: m.frames,
            outcome: Cleared,
        }
        Overlay.add_attempt(m.timeline, curr_attempt)
    }

graph_records_json : Model -> Str
graph_records_json = |m| {
    spec = fighter_spec(m.fighter)
    ledger_lines = RunHistory.encode_ledger_graph_lines("street-brawler", m.history)
    state_body = "{\"app\":\"street-brawler\",\"seed\":${U64.to_str(m.seed)},\"fighter\":${quote_json(spec.code)},\"stage\":${U64.to_str(m.stage)},\"score\":${U64.to_str(m.score)},\"phase\":${quote_json(m.phase)}}"
    live_line = "{\"op\":\"document\",\"format\":\"text\",\"label\":\"street-brawler/state/v1\",\"text\":${quote_json(state_body)}}"
    if ledger_lines == "" {
        "[${live_line}]"
    } else {
        lines = Str.split_on(ledger_lines, "\n")
        "[${Str.join_with(List.append(lines, live_line), ",")}]"
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    spec = fighter_spec(m.fighter)
    pts_s = U64.to_str(m.score)
    mode_s = if m.mode == Arcade { "arcade" } else { "duel" }
    stats = RunHistory.compute_stats(m.history)
    summary = "Street Brawler (${spec.name}/${mode_s}) ${m.phase}, stage ${U64.to_str(m.stage)}, ${pts_s} pts, ${U64.to_str(m.ko_count)} KO"
    app_result = Str.join_with([
        "{\"app_id\":\"street-brawler\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts_s}",
        "\"outcome\":${quote_json(m.phase)}",
        "\"summary\":${quote_json(summary)}}",
    ], ",")
    run_history = Str.join_with([
        "{\"best_score\":${U64.to_str(m.best_score)}",
        "\"stats\":${RunHistory.encode_stats_json(stats)}",
        "\"ledger\":${RunHistory.encode_ledger_json(m.history)}}",
    ], ",")
    replay_trace = Overlay.encode_json(active_timeline(m))
    Str.join_with([
        "{\"humans\":1",
        "\"seat\":1",
        "\"cpu\":false",
        "\"seed\":${U64.to_str(m.seed)}",
        "\"mode\":${quote_json(mode_s)}",
        "\"fighter\":${quote_json(spec.code)}",
        "\"stage\":${U64.to_str(m.stage)}",
        "\"wave\":${U64.to_str(m.wave)}",
        "\"score\":${pts_s}",
        "\"best_score\":${U64.to_str(m.best_score)}",
        "\"hp\":${U64.to_str(m.player.health.hp)}",
        "\"meter\":${U64.to_str(m.player.meter)}",
        "\"combo\":${U64.to_str(m.player.combo_count)}",
        "\"max_combo\":${U64.to_str(m.player.max_combo)}",
        "\"rank\":${quote_json(style_rank(m.player.style_points))}",
        "\"ko_count\":${U64.to_str(m.ko_count)}",
        "\"parry_count\":${U64.to_str(m.parry_count)}",
        "\"ticks\":${U64.to_str(m.ticks)}",
        "\"phase\":${quote_json(m.phase)}",
        "\"grade\":${quote_json(grade(m))}",
        "\"cycle\":${U64.to_str(m.cycle)}",
        "\"debt\":${U64.to_str(m.debt)}",
        "\"hints\":${U64.to_str(m.hints)}",
        "\"assist\":${U64.to_str(m.assist)}",
        "\"snapshot\":${quote_json(snapshot(m))}",
        "\"app_result\":${app_result}",
        "\"graph_records\":${graph_records_json(m)}",
        "\"run_history\":${run_history}",
        "\"replay_trace\":${replay_trace}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Test Helpers & Comprehensive Expect Suite (30+ tests)
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |m, c| update(m, 1, c))

# 1. Initial state defaults & deterministic spawns
expect {
    m = init(0)
    m.seed == 0 and m.mode == Arcade and m.fighter == Kira and m.stage == 1 and
        m.wave == 1 and m.player.lane == 1 and m.player.col == 2 and
        List.len(m.enemies) == 3 and List.len(m.pickups) == 2 and m.phase == "in_progress"
}

# 2. Seed determinism & distinct seeds produce distinct layouts
expect {
    a1 = init(42)
    a2 = init(42)
    b = init(99)
    a1 == a2 and a1.rng != b.rng
}

# 3. Movement across 3 lanes and 14 columns with clamping
expect {
    m0 = init(0)
    m_up = update(m0, 1, "w")
    m_top = update(m_up, 1, "w")
    m_down = update(m_top, 1, "s")
    m_left = update(m0, 1, "left")
    m_right = update(m0, 1, "right")
    m_up.player.lane == 0 and m_top.player.lane == 0 and m_down.player.lane == 1 and
        m_left.player.col == 1 and m_right.player.col == 3 and !m_left.player.facing_right and m_right.player.facing_right
}

# 4. Lane collision prevents walking into an occupied enemy tile
expect {
    foe = make_enemy(99, Brawler, 1, 3, 1)
    m0 = { ..init(0), enemies: [foe] }
    m1 = update(m0, 1, "d")
    m1.player.col == 2 and Str.contains(m1.notice, "Blocked")
}

# 5. Light jab hits adjacent enemy, increases meter, combo, and score
expect {
    foe = make_enemy(99, Brawler, 1, 3, 1)
    m0 = { ..init(0), enemies: [foe] }
    m1 = update(m0, 1, "j")
    match List.get(m1.enemies, 0) {
        Ok(e) => e.hp < foe.hp and m1.player.combo_count == 1 and m1.player.meter > 25 and m1.score > 0
        Err(_) => Bool.False
    }
}

# 6. Hit-cancel combo chain: jab -> jab -> heavy hook -> finisher bonus
expect {
    foe = { ..make_enemy(99, Boss, 1, 3, 3), hp: 200, max_hp: 200, cooldown: 5 }
    m0 = { ..init(0), enemies: [foe], player: { ..make_player(Kira), meter: 80 } }
    m1 = play(m0, ["j", "j", "k"])
    m2 = update(m1, 1, "u")
    m1.player.chain_step == 3 and m1.player.combo_count == 3 and
        Str.contains(m1.last_hit, "Chain Hook") and Str.contains(m2.last_hit, "FINISHER")
}

# 7. Style rank progression from D up through S/SS
expect {
    style_rank(0) == "D" and style_rank(25) == "C" and style_rank(50) == "B" and
        style_rank(80) == "A" and style_rank(120) == "S" and style_rank(170) == "SS"
}

# 8. Shield Guard halves light jab damage, Heavy Hook breaks guard & applies Dizzy
expect {
    g1 = make_enemy(99, Guard, 1, 3, 1)
    m0 = { ..init(0), enemies: [{ ..g1, cooldown: 5 }] }
    after_jab = do_jab(m0)
    after_hook = do_heavy(m0)
    jab_hp = match List.get(after_jab.enemies, 0) { Ok(e) => e.hp, Err(_) => 0 }
    hook_dizzy = match List.get(after_hook.enemies, 0) { Ok(e) => match e.intent { Dizzy(_) => Bool.True, _ => Bool.False }, Err(_) => Bool.False }
    jab_hp == g1.hp - 6 and hook_dizzy
}

# 9. Throw ignores Shield Guard and knocks back across lane
expect {
    g = make_enemy(99, Guard, 1, 3, 1)
    m0 = { ..init(0), enemies: [g] }
    m1 = do_throw(m0)
    match List.get(m1.enemies, 0) {
        Ok(e) => e.hp < g.hp and e.col > 3 and Str.contains(m1.last_hit, "GUARD BREAK")
        Err(_) => Bool.False
    }
}

# 10. Crowd-control knockback bowling hits trailing enemy for bonus damage & Dizzy
expect {
    e1 = make_enemy(1, Brawler, 1, 3, 1)
    e2 = make_enemy(2, Brawler, 1, 5, 1)
    kb = apply_knockback([e1, e2], 1, Bool.True, 2)
    b1 = List.get(kb.enemies, 0)
    b2 = List.get(kb.enemies, 1)
    kb.bowling_hits == 1 and
        (match b1 { Ok(x) => x.hp == e1.hp - 6, Err(_) => Bool.False }) and
        (match b2 { Ok(x) => x.hp == e2.hp - 6, Err(_) => Bool.False })
}

# 11. Special attack requires meter and refuses when short
expect {
    m0 = { ..init(0), player: { ..make_player(Kira), meter: 10 } }
    m1 = do_special(m0)
    m1.player.meter == 10 and Str.contains(m1.notice, "Need")
}

# 12. Brutus special AoE hits adjacent lanes
expect {
    e1 = make_enemy(1, Brawler, 0, 4, 1)
    e2 = make_enemy(2, Brawler, 2, 4, 1)
    m0 = { ..init(0), fighter: Brutus, player: { ..make_player(Brutus), meter: 60 }, enemies: [e1, e2] }
    m1 = do_special(m0)
    List.len(m1.enemies) == 0 and m1.ko_count == 2 and m1.player.meter == 15
}

# 13. Parry window negates incoming telegraphed attack, stuns foe, opens counter
expect {
    e = { ..make_enemy(1, Brawler, 1, 3, 1), intent: Windup(1) }
    m0 = { ..init(0), enemies: [e] }
    m1 = update(m0, 1, "b")
    m1.player.health.hp == m0.player.health.hp and m1.parry_count == 1 and m1.player.counter_ticks > 0
}

# 14. Dodge roll spends stamina, moves up to 2 cols, and grants i-frames against windup
expect {
    e = { ..make_enemy(1, Brawler, 1, 3, 1), intent: Windup(1) }
    m0 = { ..init(0), enemies: [e], player: { ..make_player(Kira), facing_right: Bool.False } }
    m1 = update(m0, 1, "r")
    m1.player.col == 0 and m1.player.health.hp == m0.player.health.hp and m1.player.health.stamina < m0.player.health.stamina
}

# 15. Weapon pickup (Iron Pipe) equips into rpg.Inventory and boosts attack
expect {
    pk : Pickup
    pk = { id: 50, kind: Pipe, lane: 1, col: 2 }
    m0 = { ..init(0), pickups: [pk] }
    m1 = do_pickup(m0)
    weapon_attack_bonus(m1.player.inventory) == 6 and List.len(m1.pickups) == 0 and
        Str.contains(equipped_weapon_label(m1.player.inventory), "Iron Pipe")
}

# 16. Weapon durability wears down on hits and breaks cleanly at 0
expect {
    inv0 = match equip_weapon_pickup(Inventory.new(6, 50), pipe_def) { Ok(i) => i, Err(_) => Inventory.new(6, 50) }
    after7 = List.fold(List.repeat(0, 7), inv0, |acc, _| wear_weapon(acc).inv)
    final = wear_weapon(after7)
    final.broke and weapon_attack_bonus(final.inv) == 0
}

# 17. Food pickup heals via Health.heal and clamps at max_hp
expect {
    hurt_h = (Health.apply_damage(make_health(90, 60, 0), 40)).state
    pk : Pickup
    pk = { id: 51, kind: Food, lane: 1, col: 2 }
    m0 = { ..init(0), player: { ..make_player(Kira), health: hurt_h }, pickups: [pk] }
    m1 = do_pickup(m0)
    m1.player.health.hp == 75 and List.len(m1.pickups) == 0
}

# 18. Token pickup grants +150 score and +25 meter
expect {
    pk : Pickup
    pk = { id: 52, kind: Token, lane: 1, col: 2 }
    m0 = { ..init(0), pickups: [pk] }
    m1 = do_pickup(m0)
    m1.score == 150 and m1.player.meter == 50
}

# 19. Fighter selection (kira/brutus/vex) switches stats & glyphs cleanly
expect {
    m0 = init(7)
    mb = update(m0, 1, "char brutus")
    mv = update(mb, 1, "char vex")
    mk = update(mv, 1, "char kira")
    mb.fighter == Brutus and mb.player.health.max_hp == 125 and
        mv.fighter == Vex and mv.player.health.max_hp == 100 and
        mk.fighter == Kira and mk.player.health.max_hp == 90
}

# 20. Rush Biker telegraphs windup on spawn and charges straight down lane
expect {
    biker = make_enemy(10, Biker, 1, 7, 3)
    m0 = { ..init(0), enemies: [biker] }
    m1 = step_enemies(m0)
    match List.get(m1.enemies, 0) {
        Ok(b) => b.col < 7
        Err(_) => Bool.False
    }
}

# 21. Grappler telegraphs GrabReady when adjacent
expect {
    gr = { ..make_enemy(11, Grappler, 1, 3, 2), cooldown: 0 }
    m0 = { ..init(0), enemies: [gr] }
    m1 = step_enemies(m0)
    match List.get(m1.enemies, 0) {
        Ok(g) => g.intent == GrabReady
        Err(_) => Bool.False
    }
}

# 22. Wave 1 clear spawns Wave 2 with Stage Boss and Combat.BossFight state
expect {
    e = { ..make_enemy(1, Brawler, 1, 3, 1), hp: 5, max_hp: 24 }
    m0 = { ..init(0), enemies: [e] }
    m1 = update(m0, 1, "j")
    boss_ok = List.any(m1.enemies, |x| x.is_boss)
    bf_ok = match m1.boss_fight { Active(_) => Bool.True, None => Bool.False }
    m1.wave == 2 and boss_ok and bf_ok and m1.score >= 200
}

# 23. Boss fight integrates rpg.Combat phase transitions on damage
expect {
    spec = fighter_spec(Kira)
    def = stage_def(1)
    match build_boss_fight(spec, def, 99) {
        None => Bool.False
        Active(bf0) => match Combat.boss_party_attack(bf0, spec.code, 400) {
            Err(_) => Bool.False
            Ok(res) => res.fight.current_phase == 2 and res.fight.phase_transitions == 1
        }
    }
}

# 24. Clearing Stage 3 Wave 2 wins arcade run and records history & replay overlay
expect {
    boss = { ..make_enemy(1, Boss, 1, 3, 3), hp: 5, max_hp: 120 }
    m0 = { ..init(0), stage: 3, wave: 2, enemies: [boss] }
    m1 = update(m0, 1, "j")
    m1.phase == "won" and m1.run_recorded and List.len(m1.history.attempts) == 1 and
        List.len(m1.timeline.attempts) == 1 and m1.best_score == m1.score and m1.score >= 1000
}

# 25. Defeat records KO ghost marker in RunHistory & renders 'x' on same stage/seed
expect {
    e = { ..make_enemy(1, Brawler, 1, 3, 1), intent: Windup(1), attack: 200 }
    m0 = { ..init(5), enemies: [e] }
    dead = update(m0, 1, "p")
    ghosts = RunHistory.ghosts_on_floor_for_seed(dead.history, 1, 5)
    restarted = update(dead, 1, "reset")
    stepped = update(restarted, 1, "d")
    dead.phase == "lost" and dead.run_recorded and List.len(ghosts) == 1 and
        restarted.phase == "in_progress" and List.len(restarted.history.attempts) == 1 and
        Str.contains(view(stepped), " x ")
}

# 26. Best score persists across reset, char change, and seed change, but
# unfinished score never banks into it (reset-farming a partial score).
expect {
    m0 = { ..init(0), score: 777, best_score: 555 }
    m1 = update(m0, 1, "reset")
    m2 = update(m1, 1, "seed 12")
    m3 = update(m2, 1, "char brutus")
    m1.best_score == 555 and m2.best_score == 555 and m3.best_score == 555 and m3.score == 0
}

# 27. Duel mode starts best-of-3 with Combat.DuelState and tracks round wins/champion
expect {
    m0 = update(init(3), 1, "mode duel")
    duel_ok = match m0.duel_state { Active(_) => Bool.True, None => Bool.False }
    weak_r1 = { ..m0, enemies: [{ ..make_enemy(1, Boss, 1, 4, 1), hp: 4, max_hp: 75 }] }
    r2 = update(weak_r1, 1, "j")
    weak_r2 = { ..r2, enemies: [{ ..make_enemy(2, Boss, 1, 4, 2), hp: 4, max_hp: 95 }] }
    won = update(weak_r2, 1, "j")
    duel_ok and m0.mode == Duel and r2.duel_wins == 1 and r2.duel_round == 2 and
        won.duel_wins == 2 and won.phase == "won"
}

# 28. Snapshot / restore round-trip across Arcade and Duel runs
expect {
    a = play(init(42), ["d", "j", "b", "r", "w", "p"])
    d = play(update(init(9), 1, "mode duel"), ["char vex", "d", "j", "k"])
    restore(snapshot(a)) == a and restore(snapshot(d)) == d and
        Str.starts_with(snapshot(a), "SB1:42:A:K:") and Str.starts_with(snapshot(d), "SB1:9:D:V:")
}

# 29. Malformed / tampered snapshots are cleanly rejected back to init(0)
expect {
    restore("garbage") == init(0) and
        restore("SB0:0:A:K:") == init(0) and
        restore("SB1:9999999:A:K:") == init(0) and
        restore("SB1:0:Z:K:") == init(0) and
        restore("SB1:0:A:Q:") == init(0) and
        restore("SB1:0:A:K:hack") == init(0) and
        restore("SB1:0:A:K:j,") == init(0)
}

# 30. Records JSON contains app_result, graph_records, run_history, and replay_trace
expect {
    m = play(init(0), ["d", "j", "p"])
    rec = records(m)
    Str.contains(rec, "\"app_result\":") and
        Str.contains(rec, "\"graph_records\":[") and
        Str.contains(rec, "\"run_history\":") and
        Str.contains(rec, "\"replay_trace\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.starts_with(wants(m), "{")
}

# 31. Help and legend views render cleanly and return to arena on next move
expect {
    m0 = init(0)
    mh = update(m0, 1, "help")
    ml = update(mh, 1, "legend")
    mp = update(ml, 1, "p")
    Str.contains(view(mh), "HELP") and Str.contains(view(ml), "LEGEND") and
        Str.contains(layout(mp, 80, 24), "STREET BRAWLER")
}

# 32. Wait command restores stamina and meter without invalidating combo tests
expect {
    m0 = { ..init(0), player: { ..make_player(Kira), meter: 10 } }
    m1 = do_wait(m0)
    m1.player.meter == 15
}

# 33. Timeout after max_ticks_limit ends run cleanly and records history
expect {
    m0 = { ..init(0), ticks: max_ticks_limit - 1, enemies: [{ ..make_enemy(1, Brawler, 1, 13, 1), cooldown: 5 }] }
    m1 = update(m0, 1, "p")
    m1.phase == "lost" and m1.death_cause == "timeout" and m1.run_recorded
}

# 34. Overlay playback sampling works on recorded replay frames
expect {
    m = play(init(0), ["d", "d", "p"])
    tl = active_timeline(m)
    samples = Overlay.sample_at(tl, 1)
    Overlay.duration_ticks(tl) >= 2 and List.len(samples) == 1
}

# 35. View shows boss bar, enemy telemetry, and crisp 3-lane grid
expect {
    boss = make_enemy(1, Boss, 1, 10, 1)
    m = { ..init(0), stage: 1, wave: 2, enemies: [boss] }
    v = view(m)
    Str.contains(v, "L0|") and Str.contains(v, "L1|") and Str.contains(v, "L2|") and
        Str.contains(v, "BOSS Viper King") and Str.contains(v, "FOES:")
}

# 36. Quarter fixes: advertised uppercase controls work; boss armor/phase are
# real; heavy spam cannot statue-win at full HP.
expect update(init(0), 1, "J") == update(init(0), 1, "j") and update(init(0), 1, "RESET").phase == "in_progress"
expect {
    boss = { ..make_enemy(1, Boss, 1, 3, 1), hp: 75, max_hp: 75 }
    m1 = update({ ..init(0), enemies: [boss] }, 1, "j")
    # Kira jab 12 - stage-1 boss_def 2 = 10 damage, and no knockback.
    match List.get(m1.enemies, 0) { Ok(b) => b.hp == 65 and b.col == 3, Err(_) => Bool.False }
}
expect {
    m = play(init(0), List.repeat("k", 80))
    m.phase != "won" and m.player.health.hp < m.player.health.max_hp
}

# 37. Quarter fixes: arrow-key escapes move, buttons in view, next after end.
expect update(init(0), 1, "\u(1b)[C") == update(init(0), 1, "d") and Str.contains(view(init(0)), "Buttons: [a] [w] [s] [d]")
expect {
    ended = { ..init(0), phase: "lost" }
    update(ended, 1, "next").seed == 1 and update(ended, 1, "next").phase == "in_progress" and update(init(0), 1, "next").seed == 0
}

# 38. Declared Buttons rows: every label works in the state shown, incl.
# Gear/arrows (previously dead), GOAL line, and ended-state row swap.
expect {
    m0 = init(0)
    v = view(m0)
    ended = { ..m0, phase: "lost" }
    Str.contains(v, "Buttons: [a] [w] [s] [d] [b] [r] [p] [hint] [help] [legend] [reset]") and
        !Str.contains(v, "[j]") and !Str.contains(v, "[u]") and !Str.contains(v, "[e]") and
        Str.contains(v, "GOAL:") and Str.contains(v, "GRADE F") and
        Str.contains(view(ended), "Buttons: [next] [reset] [hint] [help] [legend]") and
        update(m0, 1, "Gear") == update(m0, 1, "e") and
        update(m0, 1, "Left") == update(m0, 1, "a") and
        update(m0, 1, "^") == update(m0, 1, "w") and
        update(m0, 1, "v") == update(m0, 1, "s") and
        update(m0, 1, ">") == update(m0, 1, "d") and
        update(m0, 1, "HOOK") == update(m0, 1, "k")
}

# 39. Hint is free and contextual; DANGER names a telegraphing foe.
expect {
    m0 = init(0)
    hinted = update(m0, 1, "HINT")
    foe = { ..make_enemy(99, Brawler, 1, 3, 1), intent: Windup(1) }
    danger_m = { ..m0, enemies: [foe] }
    hinted.ticks == m0.ticks and Str.contains(hinted.notice, "Hint:") and
        Str.contains(update(danger_m, 1, "hint").notice, "Parry") and
        Str.contains(view(danger_m), "DANGER: Brawler")
}

# 40. Setup aliases and validation: bare fighter/mode words work, seed
# overflow is refused with usage instead of silently wrapping, next
# mid-run explains itself without changing the seed.
expect {
    m0 = init(0)
    update(m0, 1, "BRUTUS").fighter == Brutus and
        update(m0, 1, "duel").mode == Duel and
        update(m0, 1, "seed 1000000").seed == 0 and
        Str.contains(update(m0, 1, "seed 1000000").notice, "Usage: seed") and
        Str.contains(update(m0, 1, "seed").notice, "Usage: seed") and
        Str.contains(update(m0, 1, "next").notice, "Next unlocks")
}

# 41. Win played to completion through all 3 stages (staged 1-HP foes at
# jab range, real progression/bonuses), then [Next] starts the next seed.
# Also: KOing the final boss on the last tick wins instead of timing out.
expect {
    weak = { ..make_enemy(1, Brawler, 1, 3, 1), hp: 4 }
    s1w2 = update({ ..init(0), enemies: [weak] }, 1, "j")
    s2w1 = update({ ..s1w2, enemies: [weak] }, 1, "j")
    s2w2 = update({ ..s2w1, enemies: [weak] }, 1, "j")
    s3w1 = update({ ..s2w2, enemies: [weak] }, 1, "j")
    s3w2 = update({ ..s3w1, enemies: [weak] }, 1, "j")
    won = update({ ..s3w2, enemies: [weak] }, 1, "j")
    last_tick = update({ ..init(0), stage: 3, wave: 2, ticks: max_ticks_limit - 1, enemies: [weak] }, 1, "j")
    s1w2.wave == 2 and s2w1.stage == 2 and s3w1.stage == 3 and
        won.phase == "won" and won.run_recorded and won.score >= 1000 and
        update(won, 1, "Next").phase == "in_progress" and
        update(won, 1, "Next").seed == 1 and
        last_tick.phase == "won"
}

# 42. Lose played to completion: waiting out the whole clock ends the run
# (KO or bell), records it, and [Reset] restarts in progress.
expect {
    m = play(init(0), List.repeat("p", 220))
    m.phase == "lost" and m.run_recorded and
        update(m, 1, "Reset").phase == "in_progress"
}

# 43. Buttons are state-aware exact commands: adjacent foe adds [j]/[k]/[t],
# meter+target adds [u], gear underfoot adds [e], top lane drops [w],
# tired drops [k]/[b]/[r]/[t]; every listed label works verbatim.
expect {
    foe = make_enemy(99, Brawler, 1, 3, 1)
    pk : Pickup
    pk = { id: 60, kind: Pipe, lane: 1, col: 2 }
    near = { ..init(0), enemies: [foe], pickups: [pk], player: { ..make_player(Kira), meter: 80 } }
    v = view(near)
    top = { ..near, player: { ..near.player, lane: 0 } }
    tired_h = match Health.spend_stamina(make_health(90, 60, 0), 55) { Ok(h) => h, Err(_) => make_health(90, 60, 0) }
    tired = { ..near, player: { ..near.player, health: tired_h } }
    Str.contains(v, "[j] [k] [u] [b] [r] [t] [e] [p]") and
        !Str.contains(view(top), "[w]") and
        !Str.contains(view(tired), "[k]") and !Str.contains(view(tired), "[b]") and
        update(near, 1, "j").ticks == 1 and update(near, 1, "e").ticks == 1
}

# 44. Junk is a loud ERROR with zero state change beyond the notice:
# unknown, empty, bad setup args, and combat commands after the run ends.
expect {
    m0 = play(init(0), ["d", "p"])
    junk = update(m0, 1, "frobnicate")
    empty = update(m0, 1, "   ")
    bad_char = update(m0, 1, "char nobody")
    bad_mode = update(m0, 1, "mode turbo")
    ended = { ..m0, phase: "lost" }
    late = update(ended, 1, "j")
    Str.starts_with(junk.notice, "ERROR:") and junk.ticks == m0.ticks and
        junk.score == m0.score and junk.enemies == m0.enemies and junk.cmd_log == m0.cmd_log and
        Str.starts_with(empty.notice, "ERROR:") and empty.ticks == m0.ticks and
        Str.starts_with(bad_char.notice, "ERROR:") and bad_char.fighter == m0.fighter and
        Str.starts_with(bad_mode.notice, "ERROR:") and bad_mode.mode == m0.mode and
        Str.starts_with(late.notice, "ERROR:") and late.ticks == ended.ticks
}

# 45. Anti-farm debt: hints past the free 3 cost debt; abandoning a started
# run via reset OR seed switch adds debt; debt survives both.
expect {
    hinted = play(init(0), ["hint", "hint", "hint", "hint", "hint"])
    moved = update(hinted, 1, "d")
    via_reset = update(moved, 1, "reset")
    via_seed = update(moved, 1, "seed 7")
    hinted.hints == 5 and hinted.debt == 50 and hinted.ticks == 0 and
        via_reset.debt == 200 and via_seed.debt == 200 and via_seed.seed == 7
}

# 46. Hold-[b] parry farm is capped: guard costs stamina and parry score
# diminishes to zero, so 30 blocks cannot bank unbounded score.
expect {
    m = play(init(0), List.repeat("b", 30))
    m.score <= 900 and m.player.health.stamina < m.player.health.max_stamina
}

# 47. Win button-only to completion (only [j] presses, staged 1-hit foes),
# grade shown, then [next] escalates: cycle up, foes scaled, bell sooner.
expect {
    weak = { ..make_enemy(1, Brawler, 1, 3, 1), hp: 4 }
    s1 = { ..init(0), enemies: [weak] }
    a = update(s1, 1, "j")
    b = update({ ..a, enemies: [weak] }, 1, "j")
    c = update({ ..b, enemies: [weak] }, 1, "j")
    d = update({ ..c, enemies: [weak] }, 1, "j")
    e = update({ ..d, enemies: [weak] }, 1, "j")
    won = update({ ..e, enemies: [weak] }, 1, "j")
    nxt = update(won, 1, "next")
    Str.contains(view(s1), "[j]") and won.phase == "won" and
        Str.contains(view(won), "GRADE ") and Str.contains(view(won), "[next]") and
        nxt.cycle == 1 and nxt.seed == 1 and tick_limit(nxt) == 215 and
        List.any(nxt.enemies, |x| x.max_hp > 24 or x.attack > 8)
}

# 48. Lose button-only to completion ([p] only), then [reset] retries with
# assist + starting meter and [next] eases a raised cycle back down.
expect {
    lost = play(init(0), List.repeat("p", 220))
    retry = update(lost, 1, "reset")
    hard_lost = { ..lost, cycle: 3 }
    eased = update(hard_lost, 1, "next")
    lost.phase == "lost" and Str.contains(view(lost), "GRADE ") and
        retry.assist == 1 and retry.player.meter == 40 and retry.phase == "in_progress" and
        eased.cycle == 2 and eased.assist == 0
}

# 49. SB2 snapshot carries debt/hints/cycle/view/best with checksum;
# legacy SB1 stays byte-identical; tampered, out-of-bounds, non-canonical
# and over-long snapshots are rejected to init(0).
expect {
    hinted = play(init(0), ["hint", "hint", "hint", "hint"])
    moved = update(hinted, 1, "d")
    snap = snapshot(moved)
    back = restore(snap)
    legacy = "SB1:0:A:K:d,d"
    Str.starts_with(snap, "SB2:0:A:K:0:25:4:0:P:0:d:") and
        snapshot(back) == snap and back.debt == 25 and back.hints == 4 and
        snapshot(restore(legacy)) == legacy and
        restore("SB1:007:A:K:") == init(0) and
        restore("SB2:0:A:K:99:0:0:0:P:0::0") == init(0) and
        restore("SB2:0:A:K:0:25:4:0:P:0:d:1") == init(0) and
        restore("SB1:0:A:K:${Str.join_with(List.repeat("p", 221), ",")}") == init(0)
}

# 50. Seed shapes stage 1 (archetypes/lanes/pickups roll) and grade bands
# cap under debt/assist.
expect {
    a = init(0)
    b = init(5)
    rich = { ..init(0), phase: "won", score: 4000 }
    indebted = { ..rich, debt: 700 }
    assisted = { ..rich, assist: 1 }
    (a.enemies != b.enemies or a.pickups != b.pickups) and
        grade(rich) == "S" and grade(indebted) == "D" and grade(assisted) == "B" and
        grade(init(0)) == "F"
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
