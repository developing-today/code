import lib.RocNum
import rpg.Health
import rogue.RunHistory
import rogue.Progression
import replay.Overlay
import lib.RocText
import primitives.Cohort

## Horde Vanguard — Bullet-Heaven Arena Survivors-Like.
##
## A deterministic, pure-Roc survivors arena inspired by Vampire Survivors,
## Brotato, and Risk of Rain. Choose Vanguard, Arcanist, or Bulwark; survive
## 10 escalating waves (Mini-Boss at Wave 5, Final Warden Boss at Wave 10) or
## push into Endless mode; draft 6 auto-attacking weapons and 5 passives;
## unlock named Weapon Evolutions; earn persistent Meta-Shards & Run History;
## and export simultaneous replay overlays + ID-graph records.
##
## No wall-clock or host RNG is used: every run is 100% seed-deterministic.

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

# ── Arena & Balance Constants ───────────────────────────────────────────

arena_w : U64
arena_w = 21

arena_h : U64
arena_h = 13

spawn_x : U64
spawn_x = 10

spawn_y : U64
spawn_y = 6

wave_len : U64
wave_len = 12

max_waves : U64
max_waves = 10

max_weapon_lv : U64
max_weapon_lv = 5

max_passive_lv : U64
max_passive_lv = 5

max_past_attempts : U64
max_past_attempts = 8

max_frames : U64
max_frames = 120

max_u64 : U64
max_u64 = 18446744073709551615

# ── Core Domain Types ───────────────────────────────────────────────────

CharId : [Vanguard, Arcanist, Bulwark]

Dir : [Up, Down, Left, Right]

WeaponId : [Blade, Bolt, Nova, Chain, Mortar, Frost]

PassiveId : [Might, Haste, Magnet, Armor, Luck]

EnemyKind : [Shambler, Runner, Charger, Shooter, Swarmer, Elite, MiniBoss, FinalBoss]

PickupKind : [GemSmall, GemBig, Heart, MagnetOrb, Chest]

DraftKind : [AddWeapon(WeaponId), AddPassive(PassiveId), Evolve(WeaponId), BonusHeal, BonusPower]

DraftOption : {
    kind : DraftKind,
    title : Str,
    detail : Str,
}

WeaponSlot : {
    id : WeaponId,
    level : U64,
    cd : U64,
    evolved : Bool,
}

PassiveSlot : {
    id : PassiveId,
    level : U64,
}

Enemy : {
    id : U64,
    kind : EnemyKind,
    x : U64,
    y : U64,
    hp : U64,
    max_hp : U64,
    dmg : U64,
    xp : U64,
    chill : U64,
    charge_cd : U64,
    shoot_cd : U64,
}

Pickup : {
    kind : PickupKind,
    x : U64,
    y : U64,
    val : U64,
}

Projectile : {
    x : U64,
    y : U64,
    dx : I64,
    dy : I64,
    dmg : U64,
    ttl : U64,
}

Fx : {
    x : U64,
    y : U64,
    glyph : Str,
}

Model : {
    difficulty : Str,
    # Identity & persistence
    init_seed : U64,
    seed : U64,
    rng : U64,
    char_id : CharId,
    heat : U64,
    path : List(Str),
    history : RunHistory.Ledger,
    meta : Progression.Profile,
    past_attempts : List(Overlay.Attempt),
    best_wave : U64,
    best_kills : U64,
    # Current run state
    px : U64,
    py : U64,
    facing : Dir,
    health : Health.State,
    dash_cd : U64,
    ticks : U64,
    wave : U64,
    endless : Bool,
    mini_boss_spawned : Bool,
    final_boss_spawned : Bool,
    final_boss_defeated : Bool,
    wave_cleared : Bool,
    # Progression
    level : U64,
    xp : U64,
    kills : U64,
    score : U64,
    bonus_dmg_pct : U64,
    # Loadout
    weapons : List(WeaponSlot),
    passives : List(PassiveSlot),
    pending_draft : List(DraftOption),
    draft_from_chest : Bool,
    # Entities
    next_enemy_id : U64,
    enemies : List(Enemy),
    pickups : List(Pickup),
    bolts : List(Projectile),
    fx : List(Fx),
    # Lifecycle & telemetry
    phase : Str,
    notice : Str,
    death_cause : Str,
    recorded_end : Bool,
    frames : List(Overlay.Frame),
}

# ── Pure Math, Geometry, RNG & String Helpers ───────────────────────────

sat_add : U64, U64 -> U64
sat_add = |a, b| if a > max_u64 - b { max_u64 } else { a + b }

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a < b { 0 } else { a - b }




manhattan : U64, U64, U64, U64 -> U64
manhattan = |ax, ay, bx, by| RocNum.abs_diff(ax, bx) + RocNum.abs_diff(ay, by)

chebyshev : U64, U64, U64, U64 -> U64
chebyshev = |ax, ay, bx, by| RocNum.max_u64(RocNum.abs_diff(ax, bx), RocNum.abs_diff(ay, by))

is_wall : U64, U64 -> Bool
is_wall = |x, y| x == 0 or y == 0 or x >= arena_w - 1 or y >= arena_h - 1

clamp_x : U64 -> U64
clamp_x = |x| if x < 1 { 1 } else if x > arena_w - 2 { arena_w - 2 } else { x }

clamp_y : U64 -> U64
clamp_y = |y| if y < 1 { 1 } else if y > arena_h - 2 { arena_h - 2 } else { y }

move_xy : U64, U64, Dir, U64 -> { x : U64, y : U64 }
move_xy = |x, y, dir, dist| match dir {
    Up => { x, y: clamp_y(sat_sub(y, dist)) }
    Down => { x, y: clamp_y(sat_add(y, dist)) }
    Left => { x: clamp_x(sat_sub(x, dist)), y }
    Right => { x: clamp_x(sat_add(x, dist)), y }
}

dir_delta : Dir -> { dx : I64, dy : I64 }
dir_delta = |dir| match dir {
    Up => { dx: 0, dy: -1 }
    Down => { dx: 0, dy: 1 }
    Left => { dx: -1, dy: 0 }
    Right => { dx: 1, dy: 0 }
}

rng_next : U64 -> U64
rng_next = |state| Progression.next_word(state)

rng_range : U64, U64 -> { rng : U64, val : U64 }
rng_range = |state, bound| {
    next = rng_next(state)
    val = if bound == 0 { 0 } else { next % bound }
    { rng: next, val }
}

is_ws_byte : U8 -> Bool
is_ws_byte = |b| b == 32 or b == 9 or b == 10 or b == 13

trim_str : Str -> Str
trim_str = |s| {
    bytes = Str.to_utf8(s)
    start = trim_left_idx(bytes, 0)
    end = trim_right_len(bytes, List.len(bytes))
    if start >= end { "" } else { RocText.text_of(List.sublist(bytes, { start, len: end - start })) }
}

trim_left_idx : List(U8), U64 -> U64
trim_left_idx = |bytes, idx| match List.get(bytes, idx) {
    Ok(b) => if is_ws_byte(b) { trim_left_idx(bytes, idx + 1) } else { idx }
    Err(_) => idx
}

trim_right_len : List(U8), U64 -> U64
trim_right_len = |bytes, len|
    if len == 0 { 0 }
    else {
        match List.get(bytes, len - 1) {
            Ok(b) => if is_ws_byte(b) { trim_right_len(bytes, len - 1) } else { len }
            Err(_) => len
        }
    }

lower_str : Str -> Str
lower_str = |s|
    RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

split_on_byte : Str, U8 -> List(Str)
split_on_byte = |s, sep| {
    bytes = Str.to_utf8(s)
    acc = List.fold(bytes, { cur: [], parts: [] }, |st, b|
        if b == sep {
            { cur: [], parts: List.append(st.parts, RocText.text_of(st.cur)) }
        } else {
            { ..st, cur: List.append(st.cur, b) }
        }
    )
    List.append(acc.parts, RocText.text_of(acc.cur))
}

is_all_digits : Str -> Bool
is_all_digits = |s| {
    bytes = Str.to_utf8(s)
    !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57)
}

parse_u64_strict : Str -> Try(U64, [Invalid])
parse_u64_strict = |s|
    if is_all_digits(s) {
        match U64.from_str(s) {
            Ok(n) => Ok(n)
            Err(_) => Err(Invalid)
        }
    } else {
        Err(Invalid)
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

# ── Character, Weapon, Passive & Evolution Catalogs ─────────────────────

char_idx : CharId -> U64
char_idx = |c| match c {
    Vanguard => 0
    Arcanist => 1
    Bulwark => 2
}

char_from_idx : U64 -> Try(CharId, [Invalid])
char_from_idx = |i| match i {
    0 => Ok(Vanguard)
    1 => Ok(Arcanist)
    2 => Ok(Bulwark)
    _ => Err(Invalid)
}

char_name : CharId -> Str
char_name = |c| match c {
    Vanguard => "Vanguard"
    Arcanist => "Arcanist"
    Bulwark => "Bulwark"
}

char_id_str : CharId -> Str
char_id_str = |c| match c {
    Vanguard => "vanguard"
    Arcanist => "arcanist"
    Bulwark => "bulwark"
}

char_stats : CharId -> { hp : U64, shield : U64, armor : U64, thorns : U64, range_bonus : U64, xp_pct : U64, starter : WeaponId }
char_stats = |c| match c {
    Vanguard => { hp: 100, shield: 0, armor: 0, thorns: 0, range_bonus: 0, xp_pct: 0, starter: Blade }
    Arcanist => { hp: 80, shield: 10, armor: 0, thorns: 0, range_bonus: 1, xp_pct: 25, starter: Bolt }
    Bulwark => { hp: 130, shield: 20, armor: 2, thorns: 4, range_bonus: 0, xp_pct: 0, starter: Nova }
}

weapon_id_str : WeaponId -> Str
weapon_id_str = |w| match w {
    Blade => "blade"
    Bolt => "bolt"
    Nova => "nova"
    Chain => "chain"
    Mortar => "mortar"
    Frost => "frost"
}

weapon_name : WeaponId -> Str
weapon_name = |w| match w {
    Blade => "Orbiting Blade"
    Bolt => "Twin Bolt"
    Nova => "Nova Pulse"
    Chain => "Chain Arc"
    Mortar => "Mortar Lob"
    Frost => "Frost Aura"
}

weapon_short : WeaponId -> Str
weapon_short = |w| match w {
    Blade => "Blade"
    Bolt => "Bolt"
    Nova => "Nova"
    Chain => "Chain"
    Mortar => "Mortar"
    Frost => "Frost"
}

evo_name : WeaponId -> Str
evo_name = |w| match w {
    Blade => "Cyclone Reaver"
    Bolt => "Homing Volley"
    Nova => "Solar Cataclysm"
    Chain => "Storm Conductor"
    Mortar => "Meteor Barrage"
    Frost => "Glacial Bastion"
}

evo_pair : WeaponId -> PassiveId
evo_pair = |w| match w {
    Blade => Haste
    Bolt => Magnet
    Nova => Might
    Chain => Luck
    Mortar => Might
    Frost => Armor
}

weapon_base_cd : WeaponId -> U64
weapon_base_cd = |w| match w {
    Blade => 2
    Bolt => 2
    Nova => 4
    Chain => 3
    Mortar => 4
    Frost => 3
}

weapon_base_dmg : WeaponId -> U64
weapon_base_dmg = |w| match w {
    Blade => 4
    Bolt => 5
    Nova => 6
    Chain => 6
    Mortar => 8
    Frost => 3
}

all_weapons : List(WeaponId)
all_weapons = [Blade, Bolt, Nova, Chain, Mortar, Frost]

passive_id_str : PassiveId -> Str
passive_id_str = |p| match p {
    Might => "might"
    Haste => "haste"
    Magnet => "magnet"
    Armor => "armor"
    Luck => "luck"
}

passive_name : PassiveId -> Str
passive_name = |p| match p {
    Might => "Might"
    Haste => "Haste"
    Magnet => "Magnet"
    Armor => "Armor"
    Luck => "Luck"
}

passive_desc : PassiveId -> Str
passive_desc = |p| match p {
    Might => "+20% weapon dmg"
    Haste => "faster cooldowns, +1 dmg per level"
    Magnet => "+1 pickup radius"
    Armor => "-1 dmg taken, +10 shield"
    Luck => "+10% crit & better drops"
}

all_passives : List(PassiveId)
all_passives = [Might, Haste, Magnet, Armor, Luck]

MetaPerk : {
    idx : U64,
    id : Str,
    name : Str,
    cost : U64,
    desc : Str,
}

meta_shop : List(MetaPerk)
meta_shop = [
    { idx: 0, id: "might_core", name: "Might Core", cost: 25, desc: "+15% base dmg" },
    { idx: 1, id: "vitality", name: "Vitality", cost: 20, desc: "+20 max HP" },
    { idx: 2, id: "swift_dash", name: "Swift Dash", cost: 30, desc: "-1 dash cd" },
    { idx: 3, id: "lucky_star", name: "Lucky Star", cost: 25, desc: "+10% crit" },
    { idx: 4, id: "shard_magnet", name: "Shard Magnet", cost: 20, desc: "+1 pickup radius" },
]

find_perk_by_id : Str -> Try(MetaPerk, [NotFound])
find_perk_by_id = |id|
    List.fold(meta_shop, Err(NotFound), |acc, p| if p.id == id { Ok(p) } else { acc })

find_perk_by_idx : U64 -> Try(MetaPerk, [NotFound])
find_perk_by_idx = |idx|
    List.fold(meta_shop, Err(NotFound), |acc, p| if p.idx == idx { Ok(p) } else { acc })

has_perk : Progression.Profile, Str -> Bool
has_perk = |meta, id| Progression.is_unlocked(meta, Perk, id)

# ── Loadout & Stat Queries ──────────────────────────────────────────────

passive_level : Model, PassiveId -> U64
passive_level = |m, pid|
    List.fold(m.passives, 0, |acc, s| if s.id == pid { s.level } else { acc })

weapon_level : Model, WeaponId -> U64
weapon_level = |m, wid|
    List.fold(m.weapons, 0, |acc, s| if s.id == wid { s.level } else { acc })

weapon_evolved : Model, WeaponId -> Bool
weapon_evolved = |m, wid|
    List.any(m.weapons, |s| s.id == wid and s.evolved)

can_evolve : Model, WeaponId -> Bool
can_evolve = |m, wid|
    List.any(m.weapons, |s| s.id == wid and s.level >= 3 and !s.evolved) and
        passive_level(m, evo_pair(wid)) >= 1

pickup_radius : Model -> U64
pickup_radius = |m| {
    perk = if has_perk(m.meta, "shard_magnet") { 1 } else { 0 }
    1 + passive_level(m, Magnet) + perk
}

player_armor : Model -> U64
player_armor = |m| char_stats(m.char_id).armor + passive_level(m, Armor)

dash_cooldown_max : Model -> U64
dash_cooldown_max = |m| if has_perk(m.meta, "swift_dash") { 3 } else { 4 }

crit_chance_bps : Model -> U64
crit_chance_bps = |m| {
    base = 500 + passive_level(m, Luck) * 1000
    perk = if has_perk(m.meta, "lucky_star") { 1000 } else { 0 }
    RocNum.min_u64(8500, base + perk)
}

effective_cd : Model, WeaponSlot -> U64
effective_cd = |m, slot| {
    base = weapon_base_cd(slot.id)
    evo_cut = if slot.evolved and (slot.id == Blade or slot.id == Nova or slot.id == Bolt) { 1 } else { 0 }
    haste_cut = (passive_level(m, Haste) + 1) / 2
    total_cut = evo_cut + haste_cut
    if base > total_cut { base - total_cut } else { 1 }
}

effective_dmg : Model, WeaponSlot -> U64
effective_dmg = |m, slot| {
    base = weapon_base_dmg(slot.id) + sat_sub(slot.level, 1) * 2
    evo_mult = if slot.evolved { 16500 } else { 10000 }
    # Haste levels that do not cut cooldown (2, 4) still pay +1 damage each,
    # so no draft pick is dead.
    might_bonus = passive_level(m, Might) * 2000
    perk_bonus = if has_perk(m.meta, "might_core") { 1500 } else { 0 }
    draft_bonus = m.bonus_dmg_pct * 100
    scaled_evo = (base * evo_mult) / 10000
    raw = (scaled_evo * (10000 + might_bonus + perk_bonus + draft_bonus)) / 10000 + passive_level(m, Haste)
    if raw == 0 { 1 } else { raw }
}

xp_needed : U64 -> U64
xp_needed = |lv| 5 + sat_sub(lv, 1) * 4

enemy_glyph : EnemyKind -> Str
enemy_glyph = |kind| match kind {
    Shambler => "s"
    Runner => "r"
    Charger => "c"
    Shooter => "x"
    Swarmer => "w"
    Elite => "E"
    MiniBoss => "B"
    FinalBoss => "B"
}

enemy_label : EnemyKind -> Str
enemy_label = |kind| match kind {
    Shambler => "shambler"
    Runner => "runner"
    Charger => "charger"
    Shooter => "shooter"
    Swarmer => "swarmer"
    Elite => "elite"
    MiniBoss => "iron_juggernaut"
    FinalBoss => "warden_of_ash"
}

pickup_glyph : PickupKind -> Str
pickup_glyph = |kind| match kind {
    GemSmall => "o"
    GemBig => "O"
    Heart => "+"
    MagnetOrb => "*"
    Chest => "$"
}

# ── Initialization & Fresh Run ──────────────────────────────────────────

make_health : U64, U64 -> Health.State
make_health = |max_hp, max_shield|
    match Health.new({ max_hp, max_shield, max_lives: 1, max_mana: 0, max_stamina: 0 }) {
        Ok(h) => h
        Err(_) => {
            hp: 100,
            max_hp: 100,
            shield: 0,
            max_shield: 0,
            lives: 1,
            max_lives: 1,
            mana: 0,
            max_mana: 0,
            stamina: 0,
            max_stamina: 0,
            invuln_frames: 0,
            alive: Bool.True,
            effects: [],
        }
    }

init : U64 -> Model
init = |seed|
    fresh_run(seed, Vanguard, 0, Progression.empty_profile, RunHistory.empty, [], 0, 0, seed, [])

fresh_run : U64, CharId, U64, Progression.Profile, RunHistory.Ledger, List(Overlay.Attempt), U64, U64, U64, List(Str) -> Model
fresh_run = |seed, cid, heat, meta, history, past_attempts, best_wave, best_kills, init_seed, path| {
    cs = char_stats(cid)
    bonus_hp = if has_perk(meta, "vitality") { 20 } else { 0 }
    h = make_health(cs.hp + bonus_hp, cs.shield)
    base_rng = rng_next(Progression.derive_floor_seed(seed, 1, heat))
    starter_slot : WeaponSlot
    starter_slot = { id: cs.starter, level: 1, cd: 0, evolved: Bool.False }
    # Seed a small opening trio of shamblers so tick 1 immediately shows action
    e1 : Enemy
    e1 = { id: 1, kind: Shambler, x: 4, y: 4, hp: 6, max_hp: 6, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    e2 : Enemy
    e2 = { id: 2, kind: Shambler, x: 16, y: 4, hp: 6, max_hp: 6, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    e3 : Enemy
    e3 = { id: 3, kind: Swarmer, x: 10, y: 1, hp: 3, max_hp: 3, dmg: 2, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    start_frame : Overlay.Frame
    start_frame = { tick: 0, x: U64.to_i64_wrap(spawn_x), y: U64.to_i64_wrap(spawn_y), state: "run" }
    {
        difficulty: "normal",
        init_seed,
        seed,
        rng: base_rng,
        char_id: cid,
        heat,
        path,
        history,
        meta,
        past_attempts,
        best_wave,
        best_kills,
        px: spawn_x,
        py: spawn_y,
        facing: Right,
        health: h,
        dash_cd: 0,
        ticks: 0,
        wave: 1,
        endless: Bool.False,
        mini_boss_spawned: Bool.False,
        final_boss_spawned: Bool.False,
        final_boss_defeated: Bool.False,
        wave_cleared: Bool.False,
        level: 1,
        xp: 0,
        kills: 0,
        score: 0,
        bonus_dmg_pct: 0,
        weapons: [starter_slot],
        passives: [],
        pending_draft: [],
        draft_from_chest: Bool.False,
        next_enemy_id: 4,
        enemies: [e1, e2, e3],
        pickups: [{ kind: GemSmall, x: 13, y: 6, val: 2 }],
        bolts: [],
        fx: [],
        phase: "playing",
        notice: "${char_name(cid)} ready! Goal: clear or survive 10 waves, kill the Warden. Buttons below; [hint] advises, [pause] freezes, [help] for legend.",
        death_cause: "",
        recorded_end: Bool.False,
        frames: [start_frame],
    }
}

# ── Combat & Damage Resolution ──────────────────────────────────────────

roll_crit : Model, U64 -> { m : Model, dmg : U64, crit : Bool }
roll_crit = |m, base_dmg| {
    r = rng_range(m.rng, 10000)
    is_crit = r.val < crit_chance_bps(m)
    dmg = if is_crit { RocNum.max_u64(1, (base_dmg * 175) / 100) } else { base_dmg }
    { m: { ..m, rng: r.rng }, dmg, crit: is_crit }
}

damage_enemy_at : Model, U64, U64, Bool -> Model
damage_enemy_at = |m, eid, base_dmg, apply_chill| {
    cr = roll_crit(m, base_dmg)
    m1 = cr.m
    List.fold(m1.enemies, { ..m1, enemies: [] }, |acc, e| {
        if e.id != eid {
            { ..acc, enemies: List.append(acc.enemies, e) }
        } else {
            next_chill = if apply_chill { RocNum.max_u64(e.chill, 2) } else { e.chill }
            if cr.dmg >= e.hp {
                on_enemy_killed(acc, e)
            } else {
                { ..acc, enemies: List.append(acc.enemies, { ..e, hp: e.hp - cr.dmg, chill: next_chill }) }
            }
        }
    })
}

on_enemy_killed : Model, Enemy -> Model
on_enemy_killed = |m, e| {
    is_elite = e.kind == Elite
    is_mini = e.kind == MiniBoss
    is_final = e.kind == FinalBoss
    kill_pts = if is_final { 500 } else if is_mini { 250 } else if is_elite { 80 } else { 15 + e.xp * 5 }
    r1 = rng_range(m.rng, 100)
    luck = passive_level(m, Luck)
    gem_pickup = if is_elite or is_mini or is_final or r1.val < 12 + luck * 6 {
        { kind: GemBig, x: e.x, y: e.y, val: RocNum.max_u64(5, e.xp) }
    } else {
        { kind: GemSmall, x: e.x, y: e.y, val: RocNum.max_u64(1, e.xp) }
    }
    p1 = List.append(m.pickups, gem_pickup)
    # Guaranteed chest on Elite / Boss kills
    p2 = if is_elite or is_mini or is_final {
        List.append(p1, { kind: Chest, x: clamp_x(e.x + 1), y: e.y, val: 1 })
    } else {
        p1
    }
    r2 = rng_range(r1.rng, 100)
    p3 = if is_mini or is_final {
        List.append(p2, { kind: MagnetOrb, x: clamp_x(sat_sub(e.x, 1)), y: e.y, val: 1 })
    } else if r2.val < 3 + luck * 2 {
        List.append(p2, { kind: MagnetOrb, x: e.x, y: e.y, val: 1 })
    } else if r2.val < 9 + luck * 3 {
        List.append(p2, { kind: Heart, x: e.x, y: e.y, val: 25 })
    } else {
        p2
    }
    boss_msg = if is_final {
        "Warden of Ash defeated! Extraction ready."
    } else if is_mini {
        "Iron Juggernaut down! Chest & Magnet dropped."
    } else if is_elite {
        "Elite slain! Chest dropped."
    } else {
        m.notice
    }
    {
        ..m,
        rng: r2.rng,
        kills: sat_add(m.kills, 1),
        score: sat_add(m.score, kill_pts),
        pickups: p3,
        final_boss_defeated: m.final_boss_defeated or is_final,
        notice: boss_msg,
    }
}

hurt_player : Model, U64, Str -> Model
hurt_player = |m, raw_dmg, cause| {
    if raw_dmg == 0 or !Health.is_alive(m.health) {
        m
    } else {
        armor = player_armor(m)
        mitigated = if raw_dmg > armor { raw_dmg - armor } else { 1 }
        outcome = Health.apply_damage(m.health, mitigated)
        if outcome.blocked {
            { ..m, notice: "Dashed through ${cause}!" }
        } else if outcome.died {
            {
                ..m,
                health: outcome.state,
                death_cause: cause,
                phase: "dead",
                notice: "Fell to ${cause} on wave ${U64.to_str(m.wave)}!",
            }
        } else {
            {
                ..m,
                health: outcome.state,
                notice: "Hit by ${cause} (-${U64.to_str(mitigated)})",
            }
        }
    }
}

# ── Auto-Attacking Weapons & VFX ────────────────────────────────────────

nearest_enemies : Model, U64, U64 -> List(Enemy)
nearest_enemies = |m, max_range, limit| {
    in_range = List.keep_if(m.enemies, |e| chebyshev(m.px, m.py, e.x, e.y) <= max_range)
    sorted = List.fold(in_range, [], |acc, e| insert_by_dist(acc, e, m.px, m.py))
    List.sublist(sorted, { start: 0, len: limit })
}

insert_by_dist : List(Enemy), Enemy, U64, U64 -> List(Enemy)
insert_by_dist = |sorted, item, px, py| {
    d = manhattan(px, py, item.x, item.y)
    split = find_dist_split(sorted, d, px, py, 0)
    pre = List.sublist(sorted, { start: 0, len: split })
    suf = List.sublist(sorted, { start: split, len: sat_sub(List.len(sorted), split) })
    List.concat(List.append(pre, item), suf)
}

find_dist_split : List(Enemy), U64, U64, U64, U64 -> U64
find_dist_split = |sorted, d, px, py, idx|
    match List.get(sorted, idx) {
        Err(_) => idx
        Ok(e) =>
            if manhattan(px, py, e.x, e.y) > d { idx }
            else { find_dist_split(sorted, d, px, py, idx + 1) }
    }

add_fx : Model, U64, U64, Str -> Model
add_fx = |m, x, y, glyph|
    if is_wall(x, y) or (x == m.px and y == m.py) {
        m
    } else {
        { ..m, fx: List.append(m.fx, { x, y, glyph }) }
    }

fire_all_weapons : Model -> Model
fire_all_weapons = |m| {
    cleared = { ..m, fx: [] }
    res = List.fold(cleared.weapons, { st: cleared, updated: [] }, |acc, slot| {
        if slot.cd > 0 {
            { st: acc.st, updated: List.append(acc.updated, { ..slot, cd: slot.cd - 1 }) }
        } else {
            after_fire = fire_weapon(acc.st, slot)
            next_cd = sat_sub(effective_cd(after_fire, slot), 1)
            { st: after_fire, updated: List.append(acc.updated, { ..slot, cd: next_cd }) }
        }
    })
    { ..res.st, weapons: res.updated }
}

fire_weapon : Model, WeaponSlot -> Model
fire_weapon = |m, slot| {
    dmg = effective_dmg(m, slot)
    rb = char_stats(m.char_id).range_bonus
    match slot.id {
        Blade => fire_blade(m, slot, dmg)
        Bolt => fire_bolt(m, slot, dmg, 6 + rb)
        Nova => fire_nova(m, slot, dmg)
        Chain => fire_chain(m, slot, dmg, 6 + rb)
        Mortar => fire_mortar(m, slot, dmg, 8 + rb)
        Frost => fire_frost(m, slot, dmg)
    }
}

blade_offsets : U64, Bool -> List({ dx : I64, dy : I64, g : Str })
blade_offsets = |ticks, evolved| {
    phase = ticks % 4
    inner = if phase == 0 {
        [{ dx: 1, dy: 0, g: "|" }, { dx: -1, dy: 0, g: "|" }, { dx: 0, dy: -1, g: "-" }, { dx: 0, dy: 1, g: "-" }]
    } else if phase == 1 {
        [{ dx: 1, dy: -1, g: "/" }, { dx: -1, dy: 1, g: "/" }, { dx: -1, dy: -1, g: "\\" }, { dx: 1, dy: 1, g: "\\" }]
    } else if phase == 2 {
        [{ dx: 0, dy: -1, g: "-" }, { dx: 0, dy: 1, g: "-" }, { dx: 1, dy: 0, g: "|" }, { dx: -1, dy: 0, g: "|" }]
    } else {
        [{ dx: -1, dy: -1, g: "\\" }, { dx: 1, dy: 1, g: "\\" }, { dx: 1, dy: -1, g: "/" }, { dx: -1, dy: 1, g: "/" }]
    }
    if evolved {
        outer = [
            { dx: 2, dy: 0, g: ")" },
            { dx: -2, dy: 0, g: "(" },
            { dx: 0, dy: -2, g: "=" },
            { dx: 0, dy: 2, g: "=" },
        ]
        List.concat(inner, outer)
    } else {
        inner
    }
}

offset_pos : U64, U64, I64, I64 -> Try({ x : U64, y : U64 }, [Out])
offset_pos = |px, py, dx, dy| {
    ix = U64.to_i64_wrap(px) + dx
    iy = U64.to_i64_wrap(py) + dy
    if ix < 1 or iy < 1 or ix >= U64.to_i64_wrap(arena_w - 1) or iy >= U64.to_i64_wrap(arena_h - 1) {
        Err(Out)
    } else {
        Ok({ x: I64.to_u64_wrap(ix), y: I64.to_u64_wrap(iy) })
    }
}

fire_blade : Model, WeaponSlot, U64 -> Model
fire_blade = |m, slot, dmg| {
    offsets = blade_offsets(m.ticks, slot.evolved)
    radius = if slot.evolved { 2 } else { 1 }
    with_fx = List.fold(offsets, m, |acc, o|
        match offset_pos(acc.px, acc.py, o.dx, o.dy) {
            Ok(p) => add_fx(acc, p.x, p.y, o.g)
            Err(_) => acc
        }
    )
    hit_ids = List.fold(with_fx.enemies, [], |acc, e|
        if chebyshev(with_fx.px, with_fx.py, e.x, e.y) <= radius {
            List.append(acc, e.id)
        } else {
            acc
        }
    )
    List.fold(hit_ids, with_fx, |acc, eid| damage_enemy_at(acc, eid, dmg, Bool.False))
}

fire_bolt : Model, WeaponSlot, U64, U64 -> Model
fire_bolt = |m, slot, dmg, max_range| {
    count = if slot.evolved { 4 } else if slot.level >= 4 { 3 } else { 2 }
    aims = nearest_enemies(m, max_range, count)
    List.fold(aims, m, |acc, t| {
        with_fx = add_bolt_trail(acc, acc.px, acc.py, t.x, t.y, if slot.evolved { "^" } else { "~" })
        damage_enemy_at(with_fx, t.id, dmg, Bool.False)
    })
}

add_bolt_trail : Model, U64, U64, U64, U64, Str -> Model
add_bolt_trail = |m, px, py, tx, ty, g| {
    mx = (px + tx) / 2
    my = (py + ty) / 2
    add_fx(add_fx(m, mx, my, g), tx, ty, g)
}

fire_nova : Model, WeaponSlot, U64 -> Model
fire_nova = |m, slot, dmg| {
    radius = if slot.evolved { 3 } else { 2 }
    g = if slot.evolved { "*" } else { "=" }
    with_fx = add_ring_fx(m, radius, g)
    hit_ids = List.fold(with_fx.enemies, [], |acc, e|
        if chebyshev(with_fx.px, with_fx.py, e.x, e.y) <= radius {
            List.append(acc, e.id)
        } else {
            acc
        }
    )
    List.fold(hit_ids, with_fx, |acc, eid| damage_enemy_at(acc, eid, dmg, Bool.False))
}

add_ring_fx : Model, U64, Str -> Model
add_ring_fx = |m, radius, g| {
    r = U64.to_i64_wrap(radius)
    xs = [-r, r]
    m1 = List.fold(xs, m, |acc, dx|
        match offset_pos(acc.px, acc.py, dx, 0) {
            Ok(p) => add_fx(acc, p.x, p.y, g)
            Err(_) => acc
        }
    )
    m2 = List.fold(xs, m1, |acc, dy|
        match offset_pos(acc.px, acc.py, 0, dy) {
            Ok(p) => add_fx(acc, p.x, p.y, g)
            Err(_) => acc
        }
    )
    diags = [{ dx: r, dy: r }, { dx: r, dy: -r }, { dx: -r, dy: r }, { dx: -r, dy: -r }]
    List.fold(diags, m2, |acc, d|
        match offset_pos(acc.px, acc.py, d.dx, d.dy) {
            Ok(p) => add_fx(acc, p.x, p.y, g)
            Err(_) => acc
        }
    )
}

fire_chain : Model, WeaponSlot, U64, U64 -> Model
fire_chain = |m, slot, dmg, max_range| {
    jumps = if slot.evolved { 6 } else { 2 + (slot.level / 2) }
    aims = nearest_enemies(m, max_range, jumps)
    List.fold(aims, m, |acc, t| {
        with_fx = add_fx(acc, t.x, t.y, "z")
        damage_enemy_at(with_fx, t.id, dmg, Bool.False)
    })
}

fire_mortar : Model, WeaponSlot, U64, U64 -> Model
fire_mortar = |m, slot, dmg, max_range| {
    shells = if slot.evolved { 2 } else { 1 }
    candidates = nearest_enemies(m, max_range, shells)
    List.fold(candidates, m, |acc, center| {
        blast_offsets = [
            { dx: 0, dy: 0 }, { dx: 1, dy: 0 }, { dx: -1, dy: 0 },
            { dx: 0, dy: 1 }, { dx: 0, dy: -1 },
        ]
        with_fx = List.fold(blast_offsets, acc, |st, o|
            match offset_pos(center.x, center.y, o.dx, o.dy) {
                Ok(p) => add_fx(st, p.x, p.y, "%")
                Err(_) => st
            }
        )
        hit_ids = List.fold(with_fx.enemies, [], |ids, e|
            if chebyshev(center.x, center.y, e.x, e.y) <= 1 {
                List.append(ids, e.id)
            } else {
                ids
            }
        )
        List.fold(hit_ids, with_fx, |st, eid| damage_enemy_at(st, eid, dmg, Bool.False))
    })
}

fire_frost : Model, WeaponSlot, U64 -> Model
fire_frost = |m, slot, dmg| {
    radius = if slot.evolved { 3 } else { 2 }
    with_fx = add_ring_fx(m, radius, ";")
    hit_ids = List.fold(with_fx.enemies, [], |acc, e|
        if chebyshev(with_fx.px, with_fx.py, e.x, e.y) <= radius {
            List.append(acc, e.id)
        } else {
            acc
        }
    )
    after_hits = List.fold(hit_ids, with_fx, |acc, eid| damage_enemy_at(acc, eid, dmg, Bool.True))
    if slot.evolved and after_hits.health.max_shield > 0 {
        sh = Health.restore_shield(after_hits.health, 2)
        { ..after_hits, health: sh.state }
    } else if slot.evolved {
        hh = Health.heal(after_hits.health, 1)
        { ..after_hits, health: hh.state }
    } else {
        after_hits
    }
}

# ── Wave Director & Enemy Spawning ──────────────────────────────────────

edge_spawn_pos : U64 -> { rng : U64, x : U64, y : U64 }
edge_spawn_pos = |rng| {
    r1 = rng_range(rng, 4)
    r2 = rng_range(r1.rng, arena_w - 2)
    r3 = rng_range(r2.rng, arena_h - 2)
    match r1.val {
        0 => { rng: r3.rng, x: 1 + r2.val, y: 1 }
        1 => { rng: r3.rng, x: 1 + r2.val, y: arena_h - 2 }
        2 => { rng: r3.rng, x: 1, y: 1 + r3.val }
        _ => { rng: r3.rng, x: arena_w - 2, y: 1 + r3.val }
    }
}

make_enemy : U64, EnemyKind, U64, U64, U64, U64 -> Enemy
make_enemy = |id, kind, x, y, wave, heat| {
    mods = match Progression.heat_modifiers(heat) {
        Ok(hm) => hm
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
    base = match kind {
        Shambler => { hp: 6, dmg: 3, xp: 1 }
        Runner => { hp: 4, dmg: 2, xp: 1 }
        Charger => { hp: 10, dmg: 5, xp: 2 }
        Shooter => { hp: 7, dmg: 3, xp: 2 }
        Swarmer => { hp: 3, dmg: 2, xp: 1 }
        Elite => { hp: 28, dmg: 6, xp: 6 }
        MiniBoss => { hp: 90, dmg: 8, xp: 18 }
        FinalBoss => { hp: 180, dmg: 11, xp: 30 }
    }
    wave_hp_bps = 10000 + sat_sub(wave, 1) * 1000
    hp = RocNum.max_u64(1, (((base.hp * wave_hp_bps) / 10000) * mods.enemy_hp_bps) / 10000)
    dmg = RocNum.max_u64(1, (base.dmg * mods.enemy_damage_bps) / 10000)
    { id, kind, x, y, hp, max_hp: hp, dmg, xp: base.xp, chill: 0, charge_cd: 0, shoot_cd: 2 }
}

# Past the Wave-10 timer the Warden fight cannot plateau: after a 12-tick
# grace period, fresh spawns scale as if the wave kept rising (enrage).
overtime_tier : Model -> U64
overtime_tier = |m|
    if m.endless or m.wave < max_waves { 0 } else { sat_sub(m.ticks, max_waves * wave_len) / wave_len }

spawn_one : Model, EnemyKind -> Model
spawn_one = |m, kind| {
    pos = edge_spawn_pos(m.rng)
    e = make_enemy(m.next_enemy_id, kind, pos.x, pos.y, m.wave + overtime_tier(m), m.heat)
    {
        ..m,
        rng: pos.rng,
        next_enemy_id: sat_add(m.next_enemy_id, 1),
        enemies: List.append(m.enemies, e),
    }
}

pick_wave_kind : U64, U64 -> { rng : U64, kind : EnemyKind }
pick_wave_kind = |rng, wave| {
    r = rng_range(rng, 100)
    kind = if wave <= 1 {
        if r.val < 65 { Shambler } else { Swarmer }
    } else if wave == 2 {
        if r.val < 45 { Shambler } else if r.val < 75 { Runner } else { Swarmer }
    } else if wave == 3 {
        if r.val < 30 { Shambler } else if r.val < 55 { Runner } else if r.val < 80 { Charger } else { Swarmer }
    } else if wave == 4 {
        if r.val < 25 { Shambler } else if r.val < 50 { Runner } else if r.val < 72 { Charger } else { Shooter }
    } else if wave <= 6 {
        if r.val < 20 { Shambler } else if r.val < 42 { Runner } else if r.val < 65 { Charger } else if r.val < 85 { Shooter } else { Swarmer }
    } else {
        if r.val < 20 { Runner } else if r.val < 45 { Charger } else if r.val < 72 { Shooter } else { Swarmer }
    }
    { rng: r.rng, kind }
}

spawn_pack : Model, U64 -> Model
spawn_pack = |m, count|
    if count == 0 or List.len(m.enemies) >= 24 {
        m
    } else {
        picked = pick_wave_kind(m.rng, m.wave)
        spawn_pack(spawn_one({ ..m, rng: picked.rng }, picked.kind), count - 1)
    }

run_wave_director : Model -> Model
run_wave_director = |m| {
    raw_wave = 1 + (sat_sub(m.ticks, 1) / wave_len)
    next_wave = if m.endless { raw_wave } else { RocNum.min_u64(max_waves, raw_wave) }
    m_w = if next_wave > m.wave {
        { ..m, wave: next_wave, notice: "Wave ${U64.to_str(next_wave)} begins!" }
    } else {
        m
    }
    # Timed Boss spawns at Wave 5 & Wave 10
    m_mb = if m_w.wave >= 5 and !m_w.mini_boss_spawned {
        sp = spawn_one(m_w, MiniBoss)
        { ..sp, mini_boss_spawned: Bool.True, notice: "MINI-BOSS: Iron Juggernaut enters!" }
    } else {
        m_w
    }
    m_fb = if m_mb.wave >= 10 and !m_mb.final_boss_spawned {
        sp = spawn_one(m_mb, FinalBoss)
        { ..sp, final_boss_spawned: Bool.True, notice: "FINAL BOSS: Warden of Ash appears!" }
    } else if m_mb.endless and m_mb.wave > 10 and m_mb.wave % 5 == 0 and next_wave > m.wave and !List.any(m_mb.enemies, |e| e.kind == FinalBoss or e.kind == MiniBoss) {
        # Endless keeps its teeth: a fresh boss every 5 waves, HP-scaled by wave.
        sp = spawn_one(m_mb, FinalBoss)
        { ..sp, notice: "ENDLESS BOSS: Warden of Ash returns (Wave ${U64.to_str(m_mb.wave)})!" }
    } else {
        m_mb
    }
    # Keep arena bounded so ASCII view stays crisp and fast
    if List.len(m_fb.enemies) >= 24 {
        m_fb
    } else {
        cadence = if m_fb.wave >= 7 { 1 } else if m_fb.ticks % 2 == 1 { 1 } else { 0 }
        if cadence == 0 {
            m_fb
        } else {
            picked = pick_wave_kind(m_fb.rng, m_fb.wave)
            m1 = spawn_one({ ..m_fb, rng: picked.rng }, picked.kind)
            # Pack bonus for swarmer or high waves
            m2 = if picked.kind == Swarmer and List.len(m1.enemies) < 23 {
                spawn_one(m1, Swarmer)
            } else {
                m1
            }
            # Periodic Elite every 12 ticks from Wave 3 onward
            if m2.wave >= 3 and (m2.ticks % 12) == 6 and List.len(m2.enemies) < 24 {
                spawn_one(m2, Elite)
            } else {
                m2
            }
        }
    }
}

# ── Enemy Movement, Bolts & Contact Damage ──────────────────────────────

step_toward : U64, U64, U64, U64, U64 -> { x : U64, y : U64 }
step_toward = |ex, ey, tx, ty, dist| {
    dx = if tx > ex { 1 } else if tx < ex { -1 } else { 0 }
    dy = if ty > ey { 1 } else if ty < ey { -1 } else { 0 }
    nx = clamp_x(I64.to_u64_wrap(U64.to_i64_wrap(ex) + dx * U64.to_i64_wrap(dist)))
    ny = clamp_y(I64.to_u64_wrap(U64.to_i64_wrap(ey) + dy * U64.to_i64_wrap(dist)))
    { x: nx, y: ny }
}

enemy_moves_this_tick : Enemy, U64 -> Bool
enemy_moves_this_tick = |e, ticks| {
    slowed = e.chill > 0
    match e.kind {
        Runner | Swarmer => if slowed { (ticks % 2) == 0 } else { Bool.True }
        Shambler => if slowed { (ticks % 3) == 0 } else { (ticks % 2) == 0 }
        Charger => if slowed { (ticks % 2) == 0 } else { Bool.True }
        Shooter => if slowed { (ticks % 3) == 0 } else { (ticks % 2) == 0 }
        Elite | MiniBoss | FinalBoss => if slowed { (ticks % 2) == 0 } else { Bool.True }
    }
}

step_enemies : Model -> Model
step_enemies = |m| {
    thorns = char_stats(m.char_id).thorns
    batch = List.fold(m.enemies, { m, moved: [], thorns_hits: [] }, |acc, e| {
        next_chill = sat_sub(e.chill, 1)
        d = chebyshev(e.x, e.y, acc.m.px, acc.m.py)
        should_move = enemy_moves_this_tick(e, acc.m.ticks)
        # Movement
        pos_and_cd = match e.kind {
            Shooter =>
                if should_move and d < 3 {
                    ax = if e.x < acc.m.px { clamp_x(sat_sub(e.x, 1)) } else { clamp_x(sat_add(e.x, 1)) }
                    ay = if e.y < acc.m.py { clamp_y(sat_sub(e.y, 1)) } else { clamp_y(sat_add(e.y, 1)) }
                    { x: ax, y: ay, ccd: e.charge_cd }
                } else if should_move and d > 5 {
                    p = step_toward(e.x, e.y, acc.m.px, acc.m.py, 1)
                    { x: p.x, y: p.y, ccd: e.charge_cd }
                } else {
                    { x: e.x, y: e.y, ccd: e.charge_cd }
                }
            Charger =>
                if e.charge_cd == 1 {
                    p = step_toward(e.x, e.y, acc.m.px, acc.m.py, 2)
                    { x: p.x, y: p.y, ccd: 0 }
                } else if d >= 2 and d <= 4 and should_move {
                    { x: e.x, y: e.y, ccd: 1 }
                } else if should_move and d > 1 {
                    p = step_toward(e.x, e.y, acc.m.px, acc.m.py, 1)
                    { x: p.x, y: p.y, ccd: 0 }
                } else {
                    { x: e.x, y: e.y, ccd: e.charge_cd }
                }
            _ =>
                if should_move and d > 0 {
                    p = step_toward(e.x, e.y, acc.m.px, acc.m.py, 1)
                    { x: p.x, y: p.y, ccd: 0 }
                } else {
                    { x: e.x, y: e.y, ccd: 0 }
                }
        }
        # Shooting (Shooters & Bosses)
        can_shoot = e.kind == Shooter or e.kind == MiniBoss or e.kind == FinalBoss
        shoot_res = if can_shoot and e.shoot_cd == 0 {
            sdx = if acc.m.px > pos_and_cd.x { 1 } else if acc.m.px < pos_and_cd.x { -1 } else { 0 }
            sdy = if acc.m.py > pos_and_cd.y { 1 } else if acc.m.py < pos_and_cd.y { -1 } else { 0 }
            bolt : Projectile
            bolt = { x: pos_and_cd.x, y: pos_and_cd.y, dx: sdx, dy: sdy, dmg: RocNum.max_u64(2, e.dmg / 2), ttl: 6 }
            { bolts: List.append(acc.m.bolts, bolt), scd: if e.kind == FinalBoss { 2 } else { 3 } }
        } else {
            { bolts: acc.m.bolts, scd: sat_sub(e.shoot_cd, 1) }
        }
        moved_e = { ..e, x: pos_and_cd.x, y: pos_and_cd.y, chill: next_chill, charge_cd: pos_and_cd.ccd, shoot_cd: shoot_res.scd }
        m_after_bolt = { ..acc.m, bolts: shoot_res.bolts }
        # Contact damage if adjacent/same tile
        if chebyshev(moved_e.x, moved_e.y, m_after_bolt.px, m_after_bolt.py) == 0 {
            hurt_m = hurt_player(m_after_bolt, moved_e.dmg, enemy_label(moved_e.kind))
            next_thorns = if thorns > 0 { List.append(acc.thorns_hits, moved_e.id) } else { acc.thorns_hits }
            { m: hurt_m, moved: List.append(acc.moved, moved_e), thorns_hits: next_thorns }
        } else {
            { m: m_after_bolt, moved: List.append(acc.moved, moved_e), thorns_hits: acc.thorns_hits }
        }
    })
    with_moved = { ..batch.m, enemies: batch.moved }
    if thorns == 0 or List.is_empty(batch.thorns_hits) {
        with_moved
    } else {
        List.fold(batch.thorns_hits, with_moved, |acc, eid| damage_enemy_at(acc, eid, thorns, Bool.False))
    }
}

step_bolts : Model -> Model
step_bolts = |m| {
    res = List.fold(m.bolts, { m, kept: [] }, |acc, b| {
        if b.ttl == 0 {
            acc
        } else {
            nx = U64.to_i64_wrap(b.x) + b.dx
            ny = U64.to_i64_wrap(b.y) + b.dy
            if nx < 1 or ny < 1 or nx >= U64.to_i64_wrap(arena_w - 1) or ny >= U64.to_i64_wrap(arena_h - 1) {
                acc
            } else {
                ux = I64.to_u64_wrap(nx)
                uy = I64.to_u64_wrap(ny)
                if ux == acc.m.px and uy == acc.m.py {
                    { m: hurt_player(acc.m, b.dmg, "enemy_bolt"), kept: acc.kept }
                } else {
                    { m: acc.m, kept: List.append(acc.kept, { ..b, x: ux, y: uy, ttl: b.ttl - 1 }) }
                }
            }
        }
    })
    { ..res.m, bolts: res.kept }
}

# ── Pickups, XP, Level-Up Draft & Weapon Evolutions ─────────────────────

gain_xp : Model, U64 -> Model
gain_xp = |m, base_xp| {
    bonus = char_stats(m.char_id).xp_pct
    gained = RocNum.max_u64(1, (base_xp * (100 + bonus)) / 100)
    next_xp = sat_add(m.xp, gained)
    need = xp_needed(m.level)
    if next_xp >= need and List.is_empty(m.pending_draft) and Health.is_alive(m.health) {
        next_lv = sat_add(m.level, 1)
        m1 = { ..m, level: next_lv, xp: next_xp - need, draft_from_chest: Bool.False }
        open_draft(m1, Bool.False)
    } else {
        { ..m, xp: next_xp }
    }
}

collect_pickups : Model -> Model
collect_pickups = |m| {
    rad = pickup_radius(m)
    res = List.fold(m.pickups, { m, kept: [], magnet: Bool.False, chest: Bool.False }, |acc, p| {
        if chebyshev(acc.m.px, acc.m.py, p.x, p.y) <= rad {
            match p.kind {
                GemSmall | GemBig =>
                    { ..acc, m: gain_xp({ ..acc.m, score: sat_add(acc.m.score, p.val * 3) }, p.val) }
                Heart => {
                    heal_amt = RocNum.max_u64(10, (acc.m.health.max_hp * p.val) / 100)
                    hh = Health.heal(acc.m.health, heal_amt)
                    { ..acc, m: { ..acc.m, health: hh.state, notice: "Heart restored +${U64.to_str(hh.restored)} HP!" } }
                }
                MagnetOrb =>
                    { ..acc, magnet: Bool.True, m: { ..acc.m, notice: "Magnet orb pulled all loot!" } }
                Chest =>
                    { ..acc, chest: Bool.True, m: { ..acc.m, score: sat_add(acc.m.score, 60) } }
            }
        } else {
            { ..acc, kept: List.append(acc.kept, p) }
        }
    })
    # If MagnetOrb picked up, vacuum every gem and heart left on the map
    after_mag = if res.magnet {
        List.fold(res.kept, { m: res.m, kept: [] }, |acc, p| match p.kind {
            GemSmall | GemBig => { ..acc, m: gain_xp({ ..acc.m, score: sat_add(acc.m.score, p.val * 3) }, p.val) }
            Heart => {
                hh = Health.heal(acc.m.health, RocNum.max_u64(10, (acc.m.health.max_hp * p.val) / 100))
                { ..acc, m: { ..acc.m, health: hh.state } }
            }
            _ => { ..acc, kept: List.append(acc.kept, p) }
        })
    } else {
        { m: res.m, kept: res.kept }
    }
    m_with_pickups = { ..after_mag.m, pickups: after_mag.kept }
    if res.chest and Health.is_alive(m_with_pickups.health) {
        if List.is_empty(m_with_pickups.pending_draft) {
            open_draft({ ..m_with_pickups, draft_from_chest: Bool.True }, Bool.True)
        } else {
            # A level draft opened this sweep: bank the chest instead of
            # silently replacing (and losing) that draft.
            { ..m_with_pickups, score: sat_add(m_with_pickups.score, 120), notice: "Chest banked +120 pts — finish this draft first: [1] [2] [3]" }
        }
    } else {
        m_with_pickups
    }
}

build_draft_pool : Model, Bool -> { evolutions : List(DraftOption), regulars : List(DraftOption) }
build_draft_pool = |m, _prioritize_evo| {
    evos = List.fold(all_weapons, [], |acc, wid|
        if can_evolve(m, wid) {
            opt : DraftOption
            opt = {
                kind: Evolve(wid),
                title: "[EVOLVE] ${evo_name(wid)}",
                detail: "${weapon_name(wid)} + ${passive_name(evo_pair(wid))}",
            }
            List.append(acc, opt)
        } else {
            acc
        }
    )
    w_opts = List.fold(all_weapons, [], |acc, wid| {
        lv = weapon_level(m, wid)
        if lv == 0 {
            opt : DraftOption
            opt = {
                kind: AddWeapon(wid),
                title: "${weapon_name(wid)} Lv 1",
                detail: "new weapon (evo w/ ${passive_name(evo_pair(wid))})",
            }
            List.append(acc, opt)
        } else if lv < max_weapon_lv {
            opt : DraftOption
            opt = {
                kind: AddWeapon(wid),
                title: "${weapon_name(wid)} Lv ${U64.to_str(lv + 1)}",
                detail: "+2 dmg (evo Lv3+${passive_name(evo_pair(wid))})",
            }
            List.append(acc, opt)
        } else {
            acc
        }
    })
    p_opts = List.fold(all_passives, [], |acc, pid| {
        lv = passive_level(m, pid)
        if lv < max_passive_lv {
            opt : DraftOption
            opt = {
                kind: AddPassive(pid),
                title: "${passive_name(pid)} Lv ${U64.to_str(lv + 1)}",
                detail: passive_desc(pid),
            }
            List.append(acc, opt)
        } else {
            acc
        }
    })
    { evolutions: evos, regulars: List.concat(w_opts, p_opts) }
}

open_draft : Model, Bool -> Model
open_draft = |m, from_chest| {
    pool = build_draft_pool(m, from_chest)
    # Deterministic Fisher-Yates style pick of up to 3 options, evolutions first!
    picked_evos = List.sublist(pool.evolutions, { start: 0, len: RocNum.min_u64(3, List.len(pool.evolutions)) })
    need = sat_sub(3, List.len(picked_evos))
    shuffled = pick_distinct(m.rng, pool.regulars, need, [])
    fallback_heal : DraftOption
    fallback_heal = { kind: BonusHeal, title: "Field Ration", detail: "restore 40% HP" }
    fallback_pow : DraftOption
    fallback_pow = { kind: BonusPower, title: "War Surge", detail: "+10% weapon dmg" }
    combined = List.concat(picked_evos, shuffled.picked)
    padded = if List.len(combined) < 3 {
        List.sublist(List.concat(combined, [fallback_heal, fallback_pow]), { start: 0, len: 3 })
    } else {
        combined
    }
    tag = if from_chest { "Chest opened! Choose an upgrade (pick 1/2/3)." } else { "Level ${U64.to_str(m.level)}! Choose an upgrade (pick 1/2/3)." }
    {
        ..m,
        rng: shuffled.rng,
        pending_draft: padded,
        phase: "draft",
        notice: tag,
    }
}

pick_distinct : U64, List(DraftOption), U64, List(DraftOption) -> { rng : U64, picked : List(DraftOption) }
pick_distinct = |rng, pool, count, acc|
    if count == 0 or List.is_empty(pool) {
        { rng, picked: acc }
    } else {
        r = rng_range(rng, List.len(pool))
        match List.get(pool, r.val) {
            Err(_) => { rng: r.rng, picked: acc }
            Ok(opt) => {
                pre = List.sublist(pool, { start: 0, len: r.val })
                suf = List.sublist(pool, { start: r.val + 1, len: sat_sub(List.len(pool), r.val + 1) })
                pick_distinct(r.rng, List.concat(pre, suf), count - 1, List.append(acc, opt))
            }
        }
    }

apply_draft_choice : Model, U64 -> Try(Model, [NoDraft, BadChoice])
apply_draft_choice = |m, idx|
    if List.is_empty(m.pending_draft) {
        Err(NoDraft)
    } else {
        match List.get(m.pending_draft, idx) {
            Err(_) => Err(BadChoice)
            Ok(opt) => {
                applied = match opt.kind {
                    AddWeapon(wid) => add_or_upgrade_weapon(m, wid)
                    AddPassive(pid) => add_or_upgrade_passive(m, pid)
                    Evolve(wid) => evolve_weapon(m, wid)
                    BonusHeal => {
                        hh = Health.heal(m.health, RocNum.max_u64(15, (m.health.max_hp * 40) / 100))
                        { ..m, health: hh.state, notice: "Field Ration restored +${U64.to_str(hh.restored)} HP." }
                    }
                    BonusPower => {
                        { ..m, bonus_dmg_pct: sat_add(m.bonus_dmg_pct, 10), notice: "War Surge! +10% weapon dmg." }
                    }
                }
                settled = {
                    ..applied,
                    pending_draft: [],
                    draft_from_chest: Bool.False,
                    phase: "playing",
                }
                if settled.xp >= xp_needed(settled.level) and Health.is_alive(settled.health) {
                    # Overflow XP (big gem / magnet vacuum) earns its draft now,
                    # not whenever the next gem happens to drop.
                    chained = open_draft({ ..settled, level: settled.level + 1, xp: settled.xp - xp_needed(settled.level) }, Bool.False)
                    Ok({ ..chained, notice: "${settled.notice} ${chained.notice}" })
                } else {
                    Ok(settled)
                }
            }
        }
    }

add_or_upgrade_weapon : Model, WeaponId -> Model
add_or_upgrade_weapon = |m, wid| {
    exists = List.any(m.weapons, |s| s.id == wid)
    next_weapons = if exists {
        List.map(m.weapons, |s| if s.id == wid { { ..s, level: RocNum.min_u64(max_weapon_lv, s.level + 1) } } else { s })
    } else {
        List.append(m.weapons, { id: wid, level: 1, cd: 0, evolved: Bool.False })
    }
    { ..m, weapons: next_weapons, notice: "Equipped ${weapon_name(wid)}!" }
}

add_or_upgrade_passive : Model, PassiveId -> Model
add_or_upgrade_passive = |m, pid| {
    exists = List.any(m.passives, |s| s.id == pid)
    next_passives = if exists {
        List.map(m.passives, |s| if s.id == pid { { ..s, level: RocNum.min_u64(max_passive_lv, s.level + 1) } } else { s })
    } else {
        List.append(m.passives, { id: pid, level: 1 })
    }
    # Armor passive also grants +10 max shield and restores it immediately
    next_health = if pid == Armor {
        h = m.health
        { ..h, max_shield: sat_add(h.max_shield, 10), shield: sat_add(h.shield, 10) }
    } else {
        m.health
    }
    { ..m, passives: next_passives, health: next_health, notice: "Gained ${passive_name(pid)}!" }
}

evolve_weapon : Model, WeaponId -> Model
evolve_weapon = |m, wid| {
    next_weapons = List.map(m.weapons, |s|
        if s.id == wid { { ..s, level: RocNum.max_u64(s.level, 3), evolved: Bool.True, cd: 0 } } else { s }
    )
    { ..m, weapons: next_weapons, score: sat_add(m.score, 150), notice: "EVOLVED into ${evo_name(wid)}!" }
}

# ── Turn-Tick Engine, Recording & Finalization ──────────────────────────

record_frame : Model, Str -> Model
record_frame = |m, state_lbl| {
    frame : Overlay.Frame
    frame = {
        tick: m.ticks,
        x: U64.to_i64_wrap(m.px),
        y: U64.to_i64_wrap(m.py),
        state: state_lbl,
    }
    appended = List.append(m.frames, frame)
    len = List.len(appended)
    capped = if len > max_frames {
        List.sublist(appended, { start: len - max_frames, len: max_frames })
    } else {
        appended
    }
    { ..m, frames: capped }
}

current_loadout_tags : Model -> List(Str)
current_loadout_tags = |m| {
    wt = List.map(m.weapons, |w|
        if w.evolved { "evo:${weapon_id_str(w.id)}" } else { "${weapon_id_str(w.id)}:v${U64.to_str(w.level)}" }
    )
    pt = List.map(m.passives, |p| "${passive_id_str(p.id)}:v${U64.to_str(p.level)}")
    List.concat([char_id_str(m.char_id)], List.concat(wt, pt))
}

build_current_attempt : Model -> Overlay.Attempt
build_current_attempt = |m| {
    outcome : Overlay.Outcome
    outcome = if m.phase == "dead" {
        Failed({
            tick: m.ticks,
            x: U64.to_i64_wrap(m.px),
            y: U64.to_i64_wrap(m.py),
            cause: if Str.is_empty(m.death_cause) { "swarm" } else { m.death_cause },
        })
    } else {
        Cleared
    }
    {
        attempt_id: "hv-${U64.to_str(m.seed)}-${U64.to_str(m.history.next_attempt)}",
        player_id: "p1",
        label: "${char_name(m.char_id)} W${U64.to_str(m.wave)}",
        seed: m.seed,
        frames: m.frames,
        outcome,
    }
}

finalize_run : Model, Bool -> Model
finalize_run = |m, cleared| {
    if m.recorded_end {
        m
    } else {
        run_outcome : RunHistory.Outcome
        run_outcome = if cleared { Cleared } else { Failed }
        cause = if cleared { "" } else if Str.is_empty(m.death_cause) { "swarm" } else { m.death_cause }
        rec = RunHistory.record(m.history, {
            player_id: "p1",
            seed: m.seed,
            depth_reached: m.wave,
            score: m.score,
            duration_ticks: m.ticks,
            death_cause: cause,
            death_position: { floor: m.wave, x: U64.to_i64_wrap(m.px), y: U64.to_i64_wrap(m.py) },
            loadout: current_loadout_tags(m),
            outcome: run_outcome,
        })
        base_shards = match Progression.compute_meta_reward(m.wave, m.heat, cleared) {
            Ok(s) => s
            Err(_) => m.wave * 10
        }
        total_shards = sat_add(base_shards, m.kills / 5)
        meta1 = Progression.earn_currency(m.meta, total_shards)
        meta2 = if cleared { Progression.advance_ascension(meta1, m.heat) } else { meta1 }
        att = build_current_attempt(m)
        past1 = List.append(m.past_attempts, att)
        plen = List.len(past1)
        past_capped = if plen > max_past_attempts {
            List.sublist(past1, { start: plen - max_past_attempts, len: max_past_attempts })
        } else {
            past1
        }
        end_notice = if cleared {
            "VICTORY! +${U64.to_str(total_shards)} shards. [endless] push on or [reset] new run."
        } else {
            "${m.notice} (+${U64.to_str(total_shards)} shards) [reset] retry."
        }
        {
            ..m,
            history: rec.ledger,
            meta: meta2,
            past_attempts: past_capped,
            best_wave: RocNum.max_u64(m.best_wave, m.wave),
            best_kills: RocNum.max_u64(m.best_kills, m.kills),
            recorded_end: Bool.True,
            pending_draft: [],
            draft_from_chest: Bool.False,
            phase: if cleared { "victory" } else { "dead" },
            notice: end_notice,
        }
    }
}

Action : [Move(Dir), Wait, Dash(Dir)]

# Emptying the arena is the fast lane: bonus points and the next wave's pack
# right now, instead of waiting out the wave timer. wave_cleared stops the
# same empty arena re-triggering before the pack lands; it re-arms once foes
# are on the field again (see step_one_tick).
maybe_wave_clear : Model -> Model
maybe_wave_clear = |m| {
    if m.phase != "playing" or !List.is_empty(m.enemies) or !List.is_empty(m.pending_draft) or m.wave_cleared or !Health.is_alive(m.health) or (!m.endless and m.final_boss_defeated) {
        m
    } else {
        bonus = 25 + m.wave * 10
        next_wave = if m.endless { m.wave + 1 } else { RocNum.min_u64(max_waves, m.wave + 1) }
        cleared = {
            ..m,
            wave: next_wave,
            wave_cleared: Bool.True,
            score: sat_add(m.score, bonus),
            notice: if next_wave == m.wave { "Wave ${U64.to_str(m.wave)} cleared! +${U64.to_str(bonus)} pts — boss incoming!" } else { "Wave ${U64.to_str(m.wave)} cleared! +${U64.to_str(bonus)} pts — Wave ${U64.to_str(next_wave)} pack incoming!" },
        }
        if next_wave == m.wave { cleared } else { spawn_pack(cleared, 2) }
    }
}

step_one_tick : Model, Action -> Model
step_one_tick = |m, action| {
    if m.phase != "playing" {
        m
    } else {
        # 1. Tick player health (decrements i-frames from previous dash)
        ht = Health.tick(m.health)
        m0 = { ..m, health: ht.state, dash_cd: sat_sub(m.dash_cd, 1), ticks: sat_add(m.ticks, 1) }
        # 2. Player action
        m1 = match action {
            Move(dir) => {
                p = move_xy(m0.px, m0.py, dir, 1)
                if p.x == m0.px and p.y == m0.py {
                    { ..m0, facing: dir, notice: "Arena wall — turn or [dash] away." }
                } else {
                    { ..m0, px: p.x, py: p.y, facing: dir }
                }
            }
            Wait => m0
            Dash(dir) => {
                if m0.dash_cd > 0 {
                    p = move_xy(m0.px, m0.py, dir, 1)
                    { ..m0, px: p.x, py: p.y, facing: dir, notice: "Dash on cooldown (${U64.to_str(m0.dash_cd)})." }
                } else {
                    p = move_xy(m0.px, m0.py, dir, 3)
                    inv = Health.grant_invuln(m0.health, 2)
                    {
                        ..m0,
                        px: p.x,
                        py: p.y,
                        facing: dir,
                        health: inv,
                        dash_cd: dash_cooldown_max(m0),
                        notice: "Dashed! (i-frames active)",
                    }
                }
            }
        }
        # 3. Collect pickups before attacks (grab nearby gems/hearts/chests)
        m2 = collect_pickups(m1)
        # 4. Auto-attack weapons
        m3 = fire_all_weapons(m2)
        # 5. Enemy projectiles & enemy AI
        m4 = step_bolts(m3)
        m5 = if Health.is_alive(m4.health) { step_enemies(m4) } else { m4 }
        # 6. Post-combat pickup sweep (pick up newly dropped adjacent loot if not already drafting)
        m6 = if List.is_empty(m5.pending_draft) and Health.is_alive(m5.health) {
            collect_pickups(m5)
        } else {
            m5
        }
        # 7. Wave-clear fast lane, then the wave director
        m6b = if List.is_empty(m6.enemies) { m6 } else { { ..m6, wave_cleared: Bool.False } }
        m_clear = maybe_wave_clear(m6b)
        m7 = if Health.is_alive(m_clear.health) { run_wave_director(m_clear) } else { m_clear }
        # 8. Survival score & best tracking
        m8 = {
            ..m7,
            score: sat_add(m7.score, 2),
            best_wave: RocNum.max_u64(m7.best_wave, m7.wave),
            best_kills: RocNum.max_u64(m7.best_kills, m7.kills),
        }
        # 9. Record replay frame & check victory / death
        state_lbl = match action {
            Dash(_) => "dash"
            _ => if !Health.is_alive(m8.health) { "failed" } else if m8.phase == "draft" { "draft" } else { "run" }
        }
        m9 = record_frame(m8, state_lbl)
        if !Health.is_alive(m9.health) {
            finalize_run(m9, Bool.False)
        } else if !m9.endless and m9.final_boss_spawned and m9.final_boss_defeated {
            finalize_run(m9, Bool.True)
        } else {
            m9
        }
    }
}

run_steps : Model, U64 -> Model
run_steps = |m, count|
    if count == 0 or m.phase != "playing" {
        m
    } else {
        run_steps(step_one_tick(m, Wait), count - 1)
    }

# ── Command Handling & Canonical Snapshot / Restore ─────────────────────

push_path : Model, Str -> Model
push_path = |m, tok| { ..m, path: List.append(m.path, tok) }

parse_dir_word : Str -> Try(Dir, [Invalid])
parse_dir_word = |w| match w {
    "w" | "k" | "up" | "n" | "north" => Ok(Up)
    "s" | "j" | "down" | "south" => Ok(Down)
    "a" | "h" | "left" | "west" => Ok(Left)
    "d" | "l" | "right" | "e" | "east" => Ok(Right)
    _ => Err(Invalid)
}

dir_code : Dir -> Str
dir_code = |d| match d {
    Up => "w"
    Down => "s"
    Left => "a"
    Right => "d"
}

dir_from_code : Str -> Try(Dir, [Invalid])
dir_from_code = |s| match s {
    "w" => Ok(Up)
    "s" => Ok(Down)
    "a" => Ok(Left)
    "d" => Ok(Right)
    _ => Err(Invalid)
}

parse_char_word : Str -> Try(CharId, [Invalid])
parse_char_word = |w| match w {
    "vanguard" | "1" | "0" => Ok(Vanguard)
    "arcanist" | "2" => Ok(Arcanist)
    "bulwark" | "3" => Ok(Bulwark)
    _ => Err(Invalid)
}


# Contextual hint: one concrete next action for the current phase. Pure
# advice from live state (nearest foe/loot, draft contents, HP, dash cd);
# tokenized in the snapshot path ("I") so restore reproduces it exactly.
dir_toward : U64, U64, U64, U64 -> Str
dir_toward = |px, py, tx, ty|
    if tx > px { "d" } else if tx < px { "a" } else if ty > py { "s" } else if ty < py { "w" } else { "." }

dir_away : U64, U64, U64, U64 -> Str
dir_away = |px, py, tx, ty|
    if tx < px { "d" } else if tx > px { "a" } else if ty < py { "s" } else if ty > py { "w" } else { "d" }

hint_notice : Model -> Str
hint_notice = |m| {
    if m.phase == "draft" {
        scan = List.fold(m.pending_draft, { idx: 0, evo_pick: 0, heal_pick: 0 }, |acc, opt| {
            next_idx = acc.idx + 1
            match opt.kind {
                Evolve(_) => { idx: next_idx, evo_pick: next_idx, heal_pick: acc.heal_pick }
                BonusHeal => { idx: next_idx, evo_pick: acc.evo_pick, heal_pick: next_idx }
                _ => { idx: next_idx, evo_pick: acc.evo_pick, heal_pick: acc.heal_pick }
            }
        })
        if scan.evo_pick > 0 {
            "Hint: [pick ${U64.to_str(scan.evo_pick)}] evolves a weapon — evolutions outscale plain levels."
        } else if m.health.hp * 2 <= m.health.max_hp and scan.heal_pick > 0 {
            "Hint: HP is low — [pick ${U64.to_str(scan.heal_pick)}] heals now; dead heroes draft nothing."
        } else {
            "Hint: [pick 1] is safe; prefer a new weapon early, passives that pair for evolution later."
        }
    } else if m.phase == "dead" {
        "Hint: [next] starts seed ${U64.to_str(sat_add(m.seed, 1))} at heat+1, [reset] retries this seed/heat, [shop] spends shards first."
    } else if m.phase == "victory" {
        "Hint: [next] (or [endless]) pushes Wave 11+ for score; [reset] banks the win and reruns."
    } else if m.phase == "paused" {
        "Hint: paused — [resume] when ready, [reset] abandons the run, [shop] still works."
    } else {
        adjacent = List.len(List.keep_if(m.enemies, |e| chebyshev(m.px, m.py, e.x, e.y) <= 1))
        nearest_foe = List.fold(m.enemies, { found: Bool.False, x: m.px, y: m.py, dist: 999 }, |acc, e| {
            d = chebyshev(m.px, m.py, e.x, e.y)
            if d < acc.dist { { found: Bool.True, x: e.x, y: e.y, dist: d } } else { acc }
        })
        nearest_loot = List.fold(m.pickups, { found: Bool.False, x: m.px, y: m.py, dist: 999, kind: GemSmall }, |acc, pk| {
            d = chebyshev(m.px, m.py, pk.x, pk.y)
            if d < acc.dist { { found: Bool.True, x: pk.x, y: pk.y, dist: d, kind: pk.kind } } else { acc }
        })
        boss_up = List.any(m.enemies, |e| e.kind == FinalBoss or e.kind == MiniBoss)
        if adjacent >= 2 and m.dash_cd == 0 {
            "Hint: ${U64.to_str(adjacent)} foes adjacent — [dash ${dir_away(m.px, m.py, nearest_foe.x, nearest_foe.y)}] out before contact damage stacks."
        } else if m.health.hp * 4 <= m.health.max_hp and nearest_loot.found and nearest_loot.kind == Heart {
            "Hint: LOW HP — head [${dir_toward(m.px, m.py, nearest_loot.x, nearest_loot.y)}] toward the + heart."
        } else if boss_up {
            "Hint: boss up — keep 2-3 tiles of range, [dash] through bolts, clear adds so weapons focus."
        } else if nearest_loot.found and nearest_loot.dist <= 4 {
            "Hint: loot ${U64.to_str(nearest_loot.dist)} tiles away — head [${dir_toward(m.px, m.py, nearest_loot.x, nearest_loot.y)}] to bank it before the next pack."
        } else if !nearest_foe.found {
            "Hint: arena clear — [step 5] fast-forwards to the next pack (stops on draft/death)."
        } else if nearest_foe.dist > 3 {
            "Hint: nearest foe ${U64.to_str(nearest_foe.dist)} tiles away — close [${dir_toward(m.px, m.py, nearest_foe.x, nearest_foe.y)}] so auto-weapons connect, or [step 5]."
        } else {
            "Hint: weapons are in range — kite with w/a/s/d, save [dash] for chargers and surrounds."
        }
    }
}

# Phase-blocked inputs used to be silent no-ops (looks like a soft-lock);
# every phase now answers with its actual buttons. Notice-only, never pushed
# to the snapshot path, like help/shop.
blocked_notice : Model -> Str
blocked_notice = |m|
    if m.phase == "draft" {
        "Draft open — time frozen. Pick [1] [2] [3]."
    } else if m.phase == "paused" {
        "Paused — [resume] to continue or [reset] to abandon the run."
    } else if m.phase == "dead" {
        "Run over — [next] fresh seed, [reset] to retry, or [new ${U64.to_str(sat_add(m.seed, 1))}]."
    } else if m.phase == "victory" {
        "Victory — [next]/[endless] to push on or [reset] for a new run."
    } else {
        "Not now — [help] lists the buttons."
    }

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
        Err(_) => {
            next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and next.difficulty == "normal" {
                { ..next, difficulty: m.difficulty }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _actor, raw| {
    line = RocText.text_of(List.map(Str.to_utf8(lower_str(trim_str(raw))), |b| if b == 9 { 32 } else { b }))
    if line == "tick" {
        m
    } else if Str.is_empty(line) {
        { ..m, notice: "No command — use the Buttons row below, or [help]." }
    } else if line == "help" or line == "?" or line == "commands" or line == "controls" {
        { ..m, notice: "Goal: clear/survive 10 waves, kill the Warden. Move w/a/s/d or north/south/west/east, . wait, dash/dodge [dir], step 1-50, pick 1-3, hint (-5 pts live), pause/resume, char/heat at T0, shop/buy, next/endless after victory, next (seed+1, heat+1) / reset after death. HUD Grade S-F tracks score/kills/level/heat. Foes s/r/c/x/w/E/B; loot o/O gem + heart * magnet $ chest." }
    } else if line == "shop" or line == "store" {
        items = Str.join_with(List.map(meta_shop, |p| {
            tag = if has_perk(m.meta, p.id) { "[owned]" } else { "${U64.to_str(p.cost)}sh" }
            "${p.id}(${tag})"
        }), " ")
        { ..m, notice: "Shards ${U64.to_str(m.meta.currency)}: ${items}" }
    } else if line == "hint" or line == "tip" {
        # Advice is not free while a run is live: -5 pts (grade pressure),
        # frozen once the run has ended so final score/grade cannot move.
        cost = if m.phase == "dead" or m.phase == "victory" { 0 } else { 5 }
        push_path({ ..m, score: sat_sub(m.score, cost), notice: "${hint_notice(m)} (-${U64.to_str(cost)} pts)" }, "I")
    } else if line == "pause" or line == "p" {
        if m.phase == "playing" {
            push_path({ ..m, phase: "paused", notice: "Paused — time frozen. [resume] to continue, [hint] for advice, [reset] to abandon." }, "P")
        } else if m.phase == "draft" {
            { ..m, notice: "Draft already freezes time — pick [1] [2] [3]." }
        } else {
            { ..m, notice: blocked_notice(m) }
        }
    } else if line == "resume" or line == "unpause" {
        if m.phase == "paused" {
            push_path({ ..m, phase: "playing", notice: "Resumed — Wave ${U64.to_str(m.wave)}, ${U64.to_str(List.len(m.enemies))} foes on the field." }, "U")
        } else {
            { ..m, notice: "Not paused — [pause] freezes a live run." }
        }
    } else if line == "next" {
        # Canonicalizes to the legacy tokens (E / N<seed>) so old snapshots
        # and restore equality are untouched.
        if m.phase == "victory" {
            m1 = { ..m, endless: Bool.True, phase: "playing", recorded_end: Bool.False, notice: "Endless mode engaged! Push beyond Wave 10." }
            push_path(m1, "E")
        } else if m.phase == "dead" {
            # Next escalates: fresh seed AND heat+1 (cap 20). Canonicalised
            # as legacy N<seed> then H<heat>, so old N-only snapshots (heat
            # unchanged) still restore exactly and new ones round-trip.
            ns = sat_add(m.seed, 1)
            nh = RocNum.min_u64(Progression.max_ascension_level, sat_add(m.heat, 1))
            npath = if nh == m.heat { List.append(m.path, "N${U64.to_str(ns)}") } else { List.append(List.append(m.path, "N${U64.to_str(ns)}"), "H${U64.to_str(nh)}") }
            fresh_run(ns, m.char_id, nh, m.meta, m.history, m.past_attempts, m.best_wave, m.best_kills, m.init_seed, npath)
        } else if m.phase == "draft" {
            { ..m, notice: "Draft open — time frozen. Pick [1] [2] [3]." }
        } else if m.phase == "paused" {
            { ..m, notice: blocked_notice(m) }
        } else {
            { ..m, notice: "Next unlocks at run end — clear Wave 10, or [step 5] to fast-forward." }
        }
    } else if line == "reset" or line == "restart" or line == "retry" or line == "again" or line == "r" {
        fresh_run(m.seed, m.char_id, m.heat, m.meta, m.history, m.past_attempts, m.best_wave, m.best_kills, m.init_seed, List.append(m.path, "R"))
    } else if line == "endless" or line == "continue" {
        if m.phase == "victory" {
            m1 = { ..m, endless: Bool.True, phase: "playing", recorded_end: Bool.False, notice: "Endless mode engaged! Push beyond Wave 10." }
            push_path(m1, "E")
        } else if m.phase == "playing" {
            { ..m, notice: "Clear Wave 10 first to unlock Endless mode." }
        } else {
            { ..m, notice: blocked_notice(m) }
        }
    } else {
        parts = List.keep_if(split_on_byte(line, 32), |s| !Str.is_empty(s))
        match List.get(parts, 0) {
            Err(_) => m
            Ok(cmd) => dispatch_cmd(m, cmd, parts)
        }
    }
}

dispatch_cmd : Model, Str, List(Str) -> Model
dispatch_cmd = |m, cmd, parts| {
    # Extra words are never silently ignored: one-word commands take no
    # argument, two-word commands take exactly one (dash/step/new: optional).
    two_word = cmd == "move" or cmd == "go" or cmd == "dash" or cmd == "space" or cmd == "shift" or cmd == "dodge" or cmd == "roll" or cmd == "step" or cmd == "advance" or cmd == "fast" or cmd == "ff" or cmd == "pick" or cmd == "choose" or cmd == "draft" or cmd == "char" or cmd == "character" or cmd == "hero" or cmd == "heat" or cmd == "ascension" or cmd == "buy" or cmd == "unlock" or cmd == "new" or cmd == "seed"
    if List.len(parts) > 2 or (List.len(parts) == 2 and !two_word) {
        { ..m, notice: if two_word { "Usage: '${cmd}' takes one argument — [help] lists commands." } else { "Usage: ${cmd} (no extra words) — [help] lists commands." } }
    } else {
        dispatch_cmd_inner(m, cmd, parts)
    }
}

dispatch_cmd_inner : Model, Str, List(Str) -> Model
dispatch_cmd_inner = |m, cmd, parts| match cmd {
    "help" | "?" | "commands" | "controls" | "shop" | "store" | "hint" | "tip" | "pause" | "p" | "resume" | "unpause" | "next" | "reset" | "restart" | "retry" | "again" | "r" | "endless" | "continue" =>
        { ..m, notice: "Usage: ${cmd} (no extra words) — [help] lists commands." }
    "w" | "a" | "s" | "d" | "h" | "j" | "k" | "l" | "n" | "e" | "up" | "down" | "left" | "right" | "north" | "south" | "west" | "east" =>
        match parse_dir_word(cmd) {
            Ok(dir) =>
                if m.phase == "playing" {
                    push_path(step_one_tick(m, Move(dir)), dir_code(dir))
                } else {
                    { ..m, notice: blocked_notice(m) }
                }
            Err(_) => m
        }
    "move" | "go" =>
        match List.get(parts, 1) {
            Ok(dw) => match parse_dir_word(dw) {
                Ok(dir) =>
                    if m.phase == "playing" {
                        push_path(step_one_tick(m, Move(dir)), dir_code(dir))
                    } else {
                        { ..m, notice: blocked_notice(m) }
                    }
                Err(_) => { ..m, notice: "Usage: move w|a|s|d (or north/south/west/east)" }
            }
            Err(_) => { ..m, notice: "Usage: move w|a|s|d (or north/south/west/east)" }
        }
    "." | "wait" | "x" | "stay" | "hold" | "z" =>
        if m.phase == "playing" {
            push_path(step_one_tick(m, Wait), ".")
        } else {
            { ..m, notice: blocked_notice(m) }
        }
    "dash" | "space" | "shift" | "dodge" | "roll" =>
        if m.phase != "playing" {
            { ..m, notice: blocked_notice(m) }
        } else {
            match List.get(parts, 1) {
                Ok(dw) => match parse_dir_word(dw) {
                    Ok(dir) => push_path(step_one_tick(m, Dash(dir)), "D${dir_code(dir)}")
                    Err(_) => { ..m, notice: "Usage: dash w|a|s|d (bad direction — no tick spent)" }
                }
                Err(_) => push_path(step_one_tick(m, Dash(m.facing)), "D${dir_code(m.facing)}")
            }
        }
    "step" | "advance" | "fast" | "ff" =>
        if m.phase != "playing" {
            { ..m, notice: blocked_notice(m) }
        } else {
            match List.get(parts, 1) {
                Ok(ns) => match parse_u64_strict(ns) {
                    Ok(v) =>
                        if v >= 1 and v <= 50 {
                            push_path(run_steps(m, v), "T${U64.to_str(v)}")
                        } else {
                            { ..m, notice: "Usage: step 1..50 (no ticks spent)" }
                        }
                    Err(_) => { ..m, notice: "Usage: step 1..50 (no ticks spent)" }
                }
                Err(_) => push_path(run_steps(m, 1), "T1")
            }
        }
    "1" | "2" | "3" =>
        handle_pick(m, cmd)
    "pick1" => handle_pick(m, "1")
    "pick2" => handle_pick(m, "2")
    "pick3" => handle_pick(m, "3")
    "pick" | "choose" | "draft" =>
        match List.get(parts, 1) {
            Ok(ns) => handle_pick(m, ns)
            Err(_) => { ..m, notice: "Usage: pick 1 | 2 | 3" }
        }
    "char" | "character" | "hero" =>
        if m.ticks > 0 or m.phase != "playing" {
            { ..m, notice: "Switch character at tick 0 (or after reset)." }
        } else {
            match List.get(parts, 1) {
                Ok(cw) => match parse_char_word(cw) {
                    Ok(cid) => {
                        tok = "C${U64.to_str(char_idx(cid))}"
                        fresh_run(m.seed, cid, m.heat, m.meta, m.history, m.past_attempts, m.best_wave, m.best_kills, m.init_seed, List.append(m.path, tok))
                    }
                    Err(_) => { ..m, notice: "Chars: vanguard, arcanist, bulwark" }
                }
                Err(_) => { ..m, notice: "Usage: char vanguard|arcanist|bulwark" }
            }
        }
    "heat" | "ascension" =>
        if m.ticks > 0 or m.phase != "playing" {
            { ..m, notice: "Set heat 0..20 at tick 0 (or after reset)." }
        } else {
            match List.get(parts, 1) {
                Ok(hs) => match parse_u64_strict(hs) {
                    Ok(hv) =>
                        if hv > Progression.max_ascension_level {
                            { ..m, notice: "Heat must be 0..20." }
                        } else {
                            tok = "H${U64.to_str(hv)}"
                            fresh_run(m.seed, m.char_id, hv, m.meta, m.history, m.past_attempts, m.best_wave, m.best_kills, m.init_seed, List.append(m.path, tok))
                        }
                    Err(_) => { ..m, notice: "Heat must be a number 0..20." }
                }
                Err(_) => { ..m, notice: "Usage: heat <0..20>" }
            }
        }
    "buy" | "unlock" =>
        match List.get(parts, 1) {
            Ok(pid) => match find_perk_by_id(pid) {
                Err(_) => { ..m, notice: "Unknown perk '${pid}'. Type 'shop'." }
                Ok(perk) => match Progression.purchase_unlock(m.meta, { id: perk.id, kind: Perk, cost: perk.cost }) {
                    Err(AlreadyUnlocked) => { ..m, notice: "${perk.name} already owned." }
                    Err(InsufficientCurrency) => { ..m, notice: "Need ${U64.to_str(perk.cost)} shards for ${perk.name}." }
                    Err(EmptyUnlockId) => m
                    Ok(next_meta) => {
                        tok = "B${U64.to_str(perk.idx)}"
                        # Vitality applies now, not only on the next run.
                        next_health = if perk.id == "vitality" and Health.is_alive(m.health) and m.phase != "dead" and m.phase != "victory" {
                            { ..m.health, max_hp: m.health.max_hp + 20, hp: m.health.hp + 20 }
                        } else { m.health }
                        push_path({ ..m, meta: next_meta, health: next_health, notice: "Unlocked ${perk.name} (${perk.desc})!" }, tok)
                    }
                }
            }
            Err(_) => { ..m, notice: "Usage: buy <perk_id> (type 'shop')" }
        }
    "new" | "seed" =>
        match List.get(parts, 1) {
            Ok(ss) => match parse_u64_strict(ss) {
                Ok(ns) => {
                    tok = "N${U64.to_str(ns)}"
                    fresh_run(ns, m.char_id, m.heat, m.meta, m.history, m.past_attempts, m.best_wave, m.best_kills, m.init_seed, List.append(m.path, tok))
                }
                Err(_) => { ..m, notice: "Usage: new [seed_number]" }
            }
            Err(_) => {
                ns = sat_add(m.seed, 1)
                tok = "N${U64.to_str(ns)}"
                fresh_run(ns, m.char_id, m.heat, m.meta, m.history, m.past_attempts, m.best_wave, m.best_kills, m.init_seed, List.append(m.path, tok))
            }
        }
    _ => { ..m, notice: "Unknown command '${cmd}'. Type 'help'." }
}

handle_pick : Model, Str -> Model
handle_pick = |m, ns|
    match parse_u64_strict(ns) {
        Ok(n) =>
            if n < 1 or n > 3 {
                { ..m, notice: "Pick 1, 2, or 3." }
            } else {
                match apply_draft_choice(m, n - 1) {
                    Ok(next_m) => push_path(next_m, U64.to_str(n))
                    Err(NoDraft) => { ..m, notice: "No draft active." }
                    Err(BadChoice) => { ..m, notice: "Pick 1, 2, or 3." }
                }
            }
        Err(_) => { ..m, notice: "Pick 1, 2, or 3." }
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
    ops = Str.join_with(m.path, ",")
    "HV1:${U64.to_str(m.init_seed)}:${U64.to_str(char_idx(m.char_id))}:${U64.to_str(m.heat)}:${ops}"
}

replay_token : Model, Str -> Try(Model, [BadToken])
replay_token = |m, tok| {
    if tok == "w" { Ok(update(m, 1, "w")) }
    else if tok == "a" { Ok(update(m, 1, "a")) }
    else if tok == "s" { Ok(update(m, 1, "s")) }
    else if tok == "d" { Ok(update(m, 1, "d")) }
    else if tok == "." { Ok(update(m, 1, ".")) }
    else if tok == "1" or tok == "2" or tok == "3" { Ok(update(m, 1, tok)) }
    else if tok == "R" { Ok(update(m, 1, "reset")) }
    else if tok == "I" { Ok(update(m, 1, "hint")) }
    else if tok == "P" { Ok(update(m, 1, "pause")) }
    else if tok == "U" { Ok(update(m, 1, "resume")) }
    else if tok == "E" { Ok(update(m, 1, "endless")) }
    else {
        bytes = Str.to_utf8(tok)
        match List.get(bytes, 0) {
            Err(_) => Err(BadToken)
            Ok(head) => {
                tail = RocText.text_of(List.drop_first(bytes, 1))
                if head == 68 { # 'D' + dir
                    match dir_from_code(tail) {
                        Ok(d) => Ok(update(m, 1, "dash ${dir_code(d)}"))
                        Err(_) => Err(BadToken)
                    }
                } else if head == 84 { # 'T' + N
                    match parse_u64_strict(tail) {
                        Ok(n) => if n >= 1 and n <= 50 { Ok(update(m, 1, "step ${U64.to_str(n)}")) } else { Err(BadToken) }
                        Err(_) => Err(BadToken)
                    }
                } else if head == 67 { # 'C' + char idx
                    match parse_u64_strict(tail) {
                        Ok(ci) => match char_from_idx(ci) {
                            Ok(cid) => Ok(update(m, 1, "char ${char_id_str(cid)}"))
                            Err(_) => Err(BadToken)
                        }
                        Err(_) => Err(BadToken)
                    }
                } else if head == 72 { # 'H' + heat
                    match parse_u64_strict(tail) {
                        Ok(hv) => if hv <= Progression.max_ascension_level { Ok(update(m, 1, "heat ${U64.to_str(hv)}")) } else { Err(BadToken) }
                        Err(_) => Err(BadToken)
                    }
                } else if head == 66 { # 'B' + perk idx
                    match parse_u64_strict(tail) {
                        Ok(bi) => match find_perk_by_idx(bi) {
                            Ok(pk) => Ok(update(m, 1, "buy ${pk.id}"))
                            Err(_) => Err(BadToken)
                        }
                        Err(_) => Err(BadToken)
                    }
                } else if head == 78 { # 'N' + seed
                    match parse_u64_strict(tail) {
                        Ok(ns) => Ok(update(m, 1, "new ${U64.to_str(ns)}"))
                        Err(_) => Err(BadToken)
                    }
                } else {
                    Err(BadToken)
                }
            }
        }
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |s| {
    parts = split_on_byte(s, 58) # ':'
    if List.len(parts) != 5 {
        init(0)
    } else {
        match (List.get(parts, 0), List.get(parts, 1), List.get(parts, 2), List.get(parts, 3), List.get(parts, 4)) {
            (Ok(ver), Ok(seed_s), Ok(char_s), Ok(heat_s), Ok(ops_s)) =>
                if ver != "HV1" {
                    init(0)
                } else {
                    match (parse_u64_strict(seed_s), parse_u64_strict(char_s), parse_u64_strict(heat_s)) {
                        (Ok(seed), Ok(ci), Ok(hv)) =>
                            if ci > 2 or hv > Progression.max_ascension_level {
                                init(0)
                            } else {
                                start = init(seed)
                                tokens = if Str.is_empty(ops_s) { [] } else { split_on_byte(ops_s, 44) }
                                replayed = List.fold(tokens, Ok(start), |acc, tok|
                                    match acc {
                                        Err(e) => Err(e)
                                        Ok(st) => replay_token(st, tok)
                                    }
                                )
                                match replayed {
                                    Ok(final_m) =>
                                        if snapshot(final_m) == s { final_m } else { init(0) }
                                    Err(_) => init(0)
                                }
                            }
                        _ => init(0)
                    }
                }
            _ => init(0)
        }
    }
}

# ── ASCII Rendering, Records & Platform Hooks ───────────────────────────

find_fx_glyph : List(Fx), U64, U64 -> Try(Str, [None])
find_fx_glyph = |fxs, x, y|
    List.fold(fxs, Err(None), |acc, f| if f.x == x and f.y == y { Ok(f.glyph) } else { acc })

cell_glyph : Model, U64, U64 -> Str
cell_glyph = |m, x, y| {
    if is_wall(x, y) {
        "#"
    } else if x == m.px and y == m.py {
        "@"
    } else {
        enemy_hit = List.fold(m.enemies, Err(None), |acc, e| if e.x == x and e.y == y { Ok(enemy_glyph(e.kind)) } else { acc })
        match enemy_hit {
            Ok(g) => g
            Err(_) => {
                bolt_hit = List.any(m.bolts, |b| b.x == x and b.y == y)
                if bolt_hit {
                    ":"
                } else {
                    pickup_hit = List.fold(m.pickups, Err(None), |acc, p| if p.x == x and p.y == y { Ok(pickup_glyph(p.kind)) } else { acc })
                    match pickup_hit {
                        Ok(g) => g
                        Err(_) => match find_fx_glyph(m.fx, x, y) {
                            Ok(g) => g
                            Err(_) => {
                                ghosts = RunHistory.ghosts_on_floor(m.history, m.wave)
                                is_ghost = List.any(ghosts, |gh| gh.x == U64.to_i64_wrap(x) and gh.y == U64.to_i64_wrap(y))
                                if is_ghost { "X" } else { "." }
                            }
                        }
                    }
                }
            }
        }
    }
}

render_row : Model, U64 -> Str
render_row = |m, y| {
    cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20]
    Str.join_with(List.map(cols, |x| cell_glyph(m, x, y)), "")
}

render_loadout : Model -> Str
render_loadout = |m| {
    ws = Str.join_with(List.map(m.weapons, |w|
        if w.evolved { "${evo_name(w.id)}*" } else { "${weapon_short(w.id)}${U64.to_str(w.level)}" }
    ), " ")
    ps = if List.is_empty(m.passives) {
        "none"
    } else {
        Str.join_with(List.map(m.passives, |p| "${passive_name(p.id)}${U64.to_str(p.level)}"), " ")
    }
    "W: ${ws}  |  P: ${ps}"
}


# Run grade: projected live, frozen at victory/death (hint cost stops then).
# Points reward score, kills, level, heat risk, and actually winning.
run_grade : Model -> Str
run_grade = |m| {
    pts = sat_add(sat_add(m.score, m.kills * 10 + m.level * 25 + m.heat * 50), if m.phase == "victory" or m.final_boss_defeated { 1000 } else { 0 })
    if pts >= 2500 { "S" } else if pts >= 1800 { "A" } else if pts >= 1200 { "B" } else if pts >= 700 { "C" } else if pts >= 300 { "D" } else { "F" }
}

# Live score / wave progress: where the run stands and what ends the wave.
progress_line : Model -> Str
progress_line = |m| {
    next_at = m.wave * wave_len + 1
    remaining = sat_sub(next_at, m.ticks)
    elapsed = sat_sub(wave_len, RocNum.min_u64(wave_len, remaining))
    bar = Str.join_with(List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], |i| if i < elapsed { "=" } else { "-" }), "")
    wave_of = if m.endless { "" } else { "/${U64.to_str(max_waves)}" }
    next_label = if remaining == 0 { "overtime" } else { "next in ${U64.to_str(remaining)}t" }
    goal = if m.endless {
        "endless — boss every 5 waves"
    } else if m.wave >= max_waves {
        if m.final_boss_defeated { "extract ready" } else { "kill the Warden to win" }
    } else if m.wave == 4 {
        "Mini-Boss next wave"
    } else if m.wave == 9 {
        "Final Boss next wave"
    } else {
        "clear arena or survive to advance"
    }
    "Grade ${run_grade(m)}  Score ${U64.to_str(m.score)}  Wave ${U64.to_str(m.wave)}${wave_of} [${bar}] ${U64.to_str(elapsed)}/${U64.to_str(wave_len)}  Foes ${U64.to_str(List.len(m.enemies))}  ${next_label}  Goal: ${goal}  Best W${U64.to_str(m.best_wave)}/${U64.to_str(m.best_kills)}k"
}

# One prioritized warning line ("" when nothing is about to hurt).
warning_line : Model -> Str
warning_line = |m| {
    boss = List.fold(m.enemies, { found: Bool.False, label: "", hp: 0, max_hp: 0 }, |acc, e|
        if e.kind == FinalBoss or e.kind == MiniBoss {
            { found: Bool.True, label: if e.kind == FinalBoss { "Warden of Ash" } else { "Iron Juggernaut" }, hp: e.hp, max_hp: e.max_hp }
        } else {
            acc
        }
    )
    adjacent = List.len(List.keep_if(m.enemies, |e| chebyshev(m.px, m.py, e.x, e.y) <= 1))
    charger = List.any(m.enemies, |e| e.kind == Charger and e.charge_cd == 1)
    tier = overtime_tier(m)
    enrage_at = (max_waves + 1) * wave_len
    w1 = if m.phase == "playing" and Health.is_alive(m.health) and m.health.hp * 4 <= m.health.max_hp {
        ["LOW HP ${U64.to_str(m.health.hp)}/${U64.to_str(m.health.max_hp)} — [dash] out, grab + hearts"]
    } else {
        []
    }
    w2 = List.concat(w1, if boss.found { ["BOSS ${boss.label} HP ${U64.to_str(boss.hp)}/${U64.to_str(boss.max_hp)}"] } else { [] })
    w3 = List.concat(w2, if charger { ["Charger winding up — move or [dash]!"] } else { [] })
    w4 = List.concat(w3, if adjacent >= 3 { ["Surrounded by ${U64.to_str(adjacent)} foes!"] } else { [] })
    w5 = List.concat(w4, if tier > 0 {
        ["ENRAGE +${U64.to_str(tier)}: new spawns scale as Wave ${U64.to_str(m.wave + tier)}"]
    } else if !m.endless and m.wave >= max_waves and !m.final_boss_defeated and m.ticks < enrage_at and enrage_at - m.ticks <= 6 {
        ["Warden enrages in ${U64.to_str(enrage_at - m.ticks)}t — finish it!"]
    } else {
        []
    })
    if List.is_empty(w5) { "" } else { "! DANGER: ${Str.join_with(w5, " | ")}\n" }
}

# Declared actions for the current phase: every bracket is a real command,
# verbatim, and state-aware (other chars only at tick 0, heat advances,
# draft picks match the options dealt, affordable unowned perks are
# buyable by button alone in every phase where buy is accepted).
buy_buttons : Model -> Str
buy_buttons = |m|
    Str.join_with(List.fold(meta_shop, [], |acc, p|
        if !has_perk(m.meta, p.id) and m.meta.currency >= p.cost {
            List.append(acc, " [buy ${p.id}]")
        } else {
            acc
        }
    ), "")

button_row : Model -> Str
button_row = |m| {
    buys = buy_buttons(m)
    if m.phase == "draft" {
        picks = if List.len(m.pending_draft) >= 3 { "[1] [2] [3]" } else if List.len(m.pending_draft) == 2 { "[1] [2]" } else { "[1]" }
        "${picks} [hint] [help]${buys} [reset]"
    } else if m.phase == "paused" {
        "[resume] [hint] [shop]${buys} [help] [reset]"
    } else if m.phase == "victory" {
        "[next] [endless] [reset] [new ${U64.to_str(sat_add(m.seed, 1))}] [hint] [shop]${buys} [help]"
    } else if m.phase == "dead" {
        "[next] [reset] [new ${U64.to_str(sat_add(m.seed, 1))}] [hint] [shop]${buys} [help]"
    } else if m.ticks == 0 {
        chars = match m.char_id {
            Vanguard => "[char arcanist] [char bulwark]"
            Arcanist => "[char vanguard] [char bulwark]"
            Bulwark => "[char vanguard] [char arcanist]"
        }
        heat_next = if m.heat >= Progression.max_ascension_level { 0 } else { m.heat + 1 }
        "[w] [a] [s] [d] [.] [dash] [step 5] ${chars} [heat ${U64.to_str(heat_next)}] [hint] [pause] [shop]${buys} [help]"
    } else {
        "[w] [a] [s] [d] [.] [dash] [step 5] [hint] [pause] [shop]${buys} [help] [reset]"
    }
}

view : Model -> Str
view = |m| {
    mode = if m.endless { "ENDLESS" } else { "Wave ${U64.to_str(m.wave)}/${U64.to_str(max_waves)}" }
    header = "HORDE VANGUARD  ${char_name(m.char_id)}  ${mode}  Heat ${U64.to_str(m.heat)}  T${U64.to_str(m.ticks)}"
    inv_tag = if Health.is_invulnerable(m.health) { " [I]" } else { "" }
    sh_tag = if m.health.max_shield > 0 { " SH ${U64.to_str(m.health.shield)}/${U64.to_str(m.health.max_shield)}" } else { "" }
    stats = "HP ${U64.to_str(m.health.hp)}/${U64.to_str(m.health.max_hp)}${sh_tag}${inv_tag}  Lv ${U64.to_str(m.level)} (${U64.to_str(m.xp)}/${U64.to_str(xp_needed(m.level))})  Kills ${U64.to_str(m.kills)}  Pts ${U64.to_str(m.score)}  Sh ${U64.to_str(m.meta.currency)}"
    rows = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    board = Str.join_with(List.map(rows, |y| render_row(m, y)), "\n")
    loadout = render_loadout(m)
    footer = if m.phase == "draft" {
        choices = List.map_with_index(m.pending_draft, |opt, i|
            "  [${U64.to_str(i + 1)}] ${opt.title} — ${opt.detail}"
        )
        "DRAFT (time frozen):\n${Str.join_with(choices, "\n")}"
    } else if m.phase == "victory" {
        "VICTORY! Grade ${run_grade(m)} — [next]/[endless] for Wave 11+ or [reset] for a new run."
    } else if m.phase == "dead" {
        "GAME OVER Grade ${run_grade(m)} (Best W${U64.to_str(m.best_wave)}, ${U64.to_str(m.best_kills)} kills). [next] seed+1/heat+1 or [reset] to retry."
    } else if m.phase == "paused" {
        "PAUSED — time frozen. [resume] to continue."
    } else {
        dash_label = if m.dash_cd == 0 { "READY" } else { "cd ${U64.to_str(m.dash_cd)}" }
        "Dash ${dash_label} | move w/a/s/d, . wait, dash [dir], step N fast-forward"
    }
    "${header}\n${stats}\n${progress_line(m)}\n${board}\n${loadout}\n${warning_line(m)}${m.notice}\n${footer}\nButtons: ${button_row(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

build_timeline : Model -> Overlay.Timeline
build_timeline = |m| {
    with_past = List.fold(m.past_attempts, Overlay.empty_with_cap(16), |tl, att| Overlay.add_attempt(tl, att))
    if m.recorded_end {
        with_past
    } else {
        Overlay.add_attempt(with_past, build_current_attempt(m))
    }
}

build_graph_records : Model -> Str
build_graph_records = |m| {
    attempt_lines = List.map(m.history.attempts, |a| RunHistory.encode_attempt_graph_line("horde-vanguard", a))
    ghost_lines = List.fold(m.history.attempts, [], |acc, a|
        match a.outcome {
            Failed => {
                gh : RunHistory.GhostMarker
                gh = {
                    attempt: a.attempt,
                    player_id: a.player_id,
                    seed: a.seed,
                    floor: a.death_position.floor,
                    x: a.death_position.x,
                    y: a.death_position.y,
                    death_cause: a.death_cause,
                    outcome: a.outcome,
                }
                List.append(acc, RunHistory.encode_ghost_graph_line("horde-vanguard", gh))
            }
            _ => acc
        }
    )
    "[${Str.join_with(List.concat(attempt_lines, ghost_lines), ",")}]"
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
    stats = RunHistory.compute_stats(m.history)
    pts = U64.to_str(m.score)
    summary = "Horde Vanguard: ${char_name(m.char_id)} ${m.phase}, wave ${U64.to_str(m.wave)}, ${U64.to_str(m.kills)} kills, ${pts} pts"
    app_result = Str.join_with([
        "{\"app_id\":\"horde-vanguard\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts}",
        "\"outcome\":${quote_json(m.phase)}",
        "\"summary\":${quote_json(summary)}}",
    ], ",")
    evos = List.keep_if(m.weapons, |w| w.evolved)
    evo_json = Str.join_with(List.map(evos, |w| quote_json(evo_name(w.id))), ",")
    replay_json = Overlay.encode_json(build_timeline(m))
    graph_json = build_graph_records(m)
    Str.join_with([
        "{\"humans\":1",
        "\"seat\":1",
        "\"cpu\":false",
        "\"seed\":${U64.to_str(m.seed)}",
        "\"char\":${quote_json(char_id_str(m.char_id))}",
        "\"heat\":${U64.to_str(m.heat)}",
        "\"wave\":${U64.to_str(m.wave)}",
        "\"endless\":${if m.endless { "true" } else { "false" }}",
        "\"ticks\":${U64.to_str(m.ticks)}",
        "\"level\":${U64.to_str(m.level)}",
        "\"kills\":${U64.to_str(m.kills)}",
        "\"score\":${pts}",
        "\"grade\":${quote_json(run_grade(m))}",
        "\"hp\":${U64.to_str(m.health.hp)}",
        "\"max_hp\":${U64.to_str(m.health.max_hp)}",
        "\"shield\":${U64.to_str(m.health.shield)}",
        "\"best_wave\":${U64.to_str(m.best_wave)}",
        "\"best_kills\":${U64.to_str(m.best_kills)}",
        "\"evolutions\":[${evo_json}]",
        "\"phase\":${quote_json(m.phase)}",
        "\"meta\":${Progression.encode_profile_json(m.meta)}",
        "\"stats\":${RunHistory.encode_stats_json(stats)}",
        "\"history\":${RunHistory.encode_ledger_json(m.history)}",
        "\"replay_trace\":${replay_json}",
        "\"graph_records\":${graph_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ── Test Suite (53 Oracles) ─────────────────────────────────────────────

play_cmds : Model, List(Str) -> Model
play_cmds = |start, cmds| List.fold(cmds, start, |m, c| update(m, 1, c))

# 1. Initial state & arena geometry
expect {
    m = init(0)
    m.px == 10 and m.py == 6 and m.wave == 1 and m.phase == "playing" and
        m.health.hp == 100 and List.len(m.weapons) == 1 and List.len(m.enemies) == 3
}

# 2. Outer walls rendered cleanly and interior walkable
expect {
    m = init(0)
    render_row(m, 0) == "#####################" and
        render_row(m, 12) == "#####################" and
        Str.contains(render_row(m, 6), "@")
}

# 3. Movement WASD and vim HJKL + clamping to walls
expect {
    m = init(0)
    moved = play_cmds(m, ["d", "d", "w", "h", "j"])
    moved.px == 11 and moved.py == 6 and moved.ticks == 5
}

# 4. Wall clamping prevents leaving arena interior
expect {
    m = init(0)
    west = play_cmds(m, ["a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a"])
    west.px == 1
}

# 5. Wait command and tick no-op
expect {
    m = init(0)
    update(m, 1, "tick") == m and update(m, 1, "").ticks == 0 and update(m, 1, ".").ticks == 1
}

# 6. Dash moves 3 tiles, grants i-frames, and enforces cooldown
expect {
    m = init(0)
    dashed = update(m, 1, "dash d")
    # Note: Health.tick runs before Dash, so invuln is 2 after dash tick
    dashed.px == 13 and dashed.py == 6 and dashed.health.invuln_frames == 2 and dashed.dash_cd == 4
}

# 7. Dash cooldown prevents immediate second dash (steps 1 tile instead)
expect {
    m = init(0)
    d1 = update(m, 1, "dash d")
    d2 = update(d1, 1, "dash d")
    d2.px == 14 and d2.dash_cd == 3
}

# 8. I-frames block incoming damage via rpg.Health
expect {
    m = init(0)
    inv = { ..m, health: Health.grant_invuln(m.health, 2) }
    hit = hurt_player(inv, 25, "shambler")
    hit.health.hp == 100 and Str.contains(hit.notice, "Dashed through")
}

# 9. Armor reduces flat damage with minimum of 1
expect {
    m = add_or_upgrade_passive(add_or_upgrade_passive(init(0), Armor), Armor)
    # 20 shield absorbs first
    h1 = hurt_player(m, 5, "shambler")
    h2 = hurt_player({ ..m, health: { ..m.health, shield: 0 } }, 2, "shambler")
    h1.health.shield == 17 and h2.health.hp == 99
}

# 10. Character switching (Vanguard, Arcanist, Bulwark)
expect {
    v = init(0)
    a = update(v, 1, "char arcanist")
    b = update(v, 1, "char bulwark")
    v.char_id == Vanguard and a.char_id == Arcanist and a.health.hp == 80 and a.health.max_shield == 10 and
        b.char_id == Bulwark and b.health.hp == 130 and b.health.max_shield == 20 and char_stats(b.char_id).thorns == 4
}

# 11. Cannot switch character after tick 0
expect {
    m = update(init(0), 1, ".")
    update(m, 1, "char arcanist").char_id == Vanguard
}

# 12. Bulwark Thorns deals counter-damage on contact
expect {
    b0 = update(init(0), 1, "char bulwark")
    foe = { id: 99, kind: Shambler, x: 10, y: 6, hp: 10, max_hp: 10, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    after = step_enemies({ ..b0, enemies: [foe], ticks: 1 })
    hp_left = List.fold(after.enemies, 0, |acc, e| if e.id == 99 { e.hp } else { acc })
    hp_left == 6
}

# 13. Orbiting Blade emits VFX and hits adjacent enemy
expect {
    m0 = init(0)
    foe = { id: 50, kind: Shambler, x: 11, y: 6, hp: 20, max_hp: 20, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    after = fire_all_weapons({ ..m0, enemies: [foe] })
    hp_left = List.fold(after.enemies, 0, |acc, e| if e.id == 50 { e.hp } else { acc })
    !List.is_empty(after.fx) and hp_left < 20
}

# 14. Twin Bolt auto-targets nearest enemies within range
expect {
    m0 = update(init(0), 1, "char arcanist")
    foe = { id: 51, kind: Shambler, x: 14, y: 6, hp: 20, max_hp: 20, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    after = fire_all_weapons({ ..m0, enemies: [foe] })
    hp_left = List.fold(after.enemies, 0, |acc, e| if e.id == 51 { e.hp } else { acc })
    hp_left < 20 and List.any(after.fx, |f| f.glyph == "~")
}

# 15. Nova Pulse damages ring around player
expect {
    m0 = update(init(0), 1, "char bulwark")
    foe = { id: 52, kind: Shambler, x: 12, y: 8, hp: 20, max_hp: 20, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    after = fire_all_weapons({ ..m0, enemies: [foe] })
    hp_left = List.fold(after.enemies, 0, |acc, e| if e.id == 52 { e.hp } else { acc })
    hp_left < 20 and List.any(after.fx, |f| f.glyph == "=")
}

# 16. Chain Arc zaps multiple targets
expect {
    m0 = { ..init(0), weapons: [{ id: Chain, level: 2, cd: 0, evolved: Bool.False }] }
    f1 = { id: 60, kind: Shambler, x: 12, y: 6, hp: 20, max_hp: 20, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    f2 = { id: 61, kind: Shambler, x: 14, y: 6, hp: 20, max_hp: 20, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    after = fire_all_weapons({ ..m0, enemies: [f1, f2] })
    damaged = List.keep_if(after.enemies, |e| e.hp < 20)
    List.len(damaged) == 2 and List.any(after.fx, |f| f.glyph == "z")
}

# 17. Mortar Lob hits AoE cluster with crater VFX
expect {
    m0 = { ..init(0), weapons: [{ id: Mortar, level: 1, cd: 0, evolved: Bool.False }] }
    f1 = { id: 70, kind: Shambler, x: 15, y: 6, hp: 20, max_hp: 20, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    f2 = { id: 71, kind: Shambler, x: 16, y: 6, hp: 20, max_hp: 20, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    after = fire_all_weapons({ ..m0, enemies: [f1, f2] })
    damaged = List.keep_if(after.enemies, |e| e.hp < 20)
    List.len(damaged) == 2 and List.any(after.fx, |f| f.glyph == "%")
}

# 18. Frost Aura chills nearby enemies and slows movement
expect {
    m0 = { ..init(0), weapons: [{ id: Frost, level: 1, cd: 0, evolved: Bool.False }] }
    f1 = { id: 72, kind: Runner, x: 12, y: 6, hp: 20, max_hp: 20, dmg: 3, xp: 1, chill: 0, charge_cd: 0, shoot_cd: 0 }
    after = fire_all_weapons({ ..m0, enemies: [f1] })
    chilled = List.any(after.enemies, |e| e.chill == 2)
    chilled and List.any(after.fx, |f| f.glyph == ";")
}

# 19. XP collection & level-up triggers 3-choice draft
expect {
    m0 = { ..init(0), pickups: [{ kind: GemBig, x: 10, y: 6, val: 6 }] }
    after = collect_pickups(m0)
    after.level == 2 and after.phase == "draft" and List.len(after.pending_draft) == 3
}

# 20. Drafting stops time until pick 1/2/3 is chosen
expect {
    m0 = open_draft({ ..init(0), level: 2 }, Bool.False)
    stuck = update(m0, 1, "d")
    picked = update(m0, 1, "pick 1")
    stuck.ticks == m0.ticks and stuck.phase == "draft" and picked.phase == "playing" and List.is_empty(picked.pending_draft)
}

# 21. Magnet orb vacuums all XP gems across the arena
expect {
    m0 = {
        ..init(0),
        pickups: [
            { kind: MagnetOrb, x: 10, y: 6, val: 1 },
            { kind: GemSmall, x: 1, y: 1, val: 2 },
            { kind: GemSmall, x: 19, y: 11, val: 2 },
        ],
    }
    after = collect_pickups(m0)
    List.is_empty(after.pickups) and after.xp == 4
}

# 22. Healing heart restores HP clamped to max_hp
expect {
    m0 = {
        ..init(0),
        health: (Health.apply_damage(init(0).health, 10)).state,
        pickups: [{ kind: Heart, x: 10, y: 6, val: 25 }],
    }
    after = collect_pickups(m0)
    after.health.hp == 100 and List.is_empty(after.pickups)
}

# 23. Weapon Evolution unlocked by Blade Lv3 + Haste Lv1 -> Cyclone Reaver
expect {
    m0 = {
        ..init(0),
        weapons: [{ id: Blade, level: 3, cd: 0, evolved: Bool.False }],
        passives: [{ id: Haste, level: 1 }],
    }
    drafted = open_draft(m0, Bool.True)
    evolved = update(drafted, 1, "pick 1")
    can_evolve(m0, Blade) and weapon_evolved(evolved, Blade) and Str.contains(render_loadout(evolved), "Cyclone Reaver*")
}

# 24. All 6 evolutions map cleanly to valid paired passives
expect {
    List.all(all_weapons, |w| {
        m = {
            ..init(0),
            weapons: [{ id: w, level: 3, cd: 0, evolved: Bool.False }],
            passives: [{ id: evo_pair(w), level: 1 }],
        }
        can_evolve(m, w) and !Str.is_empty(evo_name(w))
    })
}

# 25. Evolved Frost Aura restores shield on pulse
expect {
    m0 = {
        ..init(0),
        health: (Health.apply_damage((init(0) |> update(1, "char bulwark")).health, 10)).state,
        weapons: [{ id: Frost, level: 3, cd: 0, evolved: Bool.True }],
    }
    after = fire_all_weapons(m0)
    after.health.shield == 12
}

# 26. Elite kill guarantees Chest drop
expect {
    m0 = { ..init(0), pickups: [] }
    elite = make_enemy(80, Elite, 11, 6, 3, 0)
    after = on_enemy_killed(m0, elite)
    List.any(after.pickups, |p| p.kind == Chest) and after.kills == 1
}

# 27. Wave 5 spawns Mini-Boss Iron Juggernaut
expect {
    m0 = { ..init(0), ticks: 4 * wave_len + 1, wave: 4, enemies: [] }
    after = run_wave_director(m0)
    after.wave == 5 and after.mini_boss_spawned and List.any(after.enemies, |e| e.kind == MiniBoss)
}

# 28. Wave 10 spawns Final Boss Warden of Ash
expect {
    m0 = { ..init(0), ticks: 9 * wave_len + 1, wave: 9, mini_boss_spawned: Bool.True, enemies: [] }
    after = run_wave_director(m0)
    after.wave == 10 and after.final_boss_spawned and List.any(after.enemies, |e| e.kind == FinalBoss)
}

# 29. Defeating Final Boss triggers Victory Extraction & Endless unlock
expect {
    m0 = {
        ..init(0),
        ticks: 110,
        wave: 10,
        mini_boss_spawned: Bool.True,
        final_boss_spawned: Bool.True,
        final_boss_defeated: Bool.True,
        enemies: [],
    }
    won = finalize_run(m0, Bool.True)
    endless = update(won, 1, "endless")
    won.phase == "victory" and won.meta.currency > 0 and won.meta.max_ascension == 1 and
        endless.endless and endless.phase == "playing"
}

# 30. Death records RunHistory, ghost marker, meta-shards & persists across reset
expect {
    m0 = { ..init(42), ticks: 15, wave: 2, px: 7, py: 9, kills: 10, death_cause: "charger" }
    dead = finalize_run({ ..m0, health: (Health.apply_true_damage(m0.health, 999)).state }, Bool.False)
    restarted = update(dead, 1, "reset")
    ghosts = RunHistory.ghosts_on_floor(restarted.history, 2)
    dead.phase == "dead" and restarted.phase == "playing" and restarted.ticks == 0 and
        restarted.meta.currency == dead.meta.currency and restarted.meta.currency > 0 and
        List.len(restarted.history.attempts) == 1 and List.len(ghosts) == 1 and
        restarted.best_wave == 2 and restarted.best_kills == 10
}

# 31. Meta shop rejects unaffordable/duplicate buys and applies Vitality perk on reset
expect {
    m0 = init(0)
    broke = update(m0, 1, "buy vitality")
    rich = { ..m0, meta: Progression.earn_currency(m0.meta, 50) }
    bought = update(rich, 1, "buy vitality")
    dup = update(bought, 1, "buy vitality")
    next_run = update(bought, 1, "reset")
    !has_perk(broke.meta, "vitality") and has_perk(bought.meta, "vitality") and
        dup.meta.currency == bought.meta.currency and next_run.health.max_hp == 120
}

# 32. Heat scaling increases enemy HP and rejects out-of-range heat
expect {
    e0 = make_enemy(1, Shambler, 5, 5, 1, 0)
    e5 = make_enemy(1, Shambler, 5, 5, 1, 5)
    m_bad = update(init(0), 1, "heat 25")
    e5.max_hp > e0.max_hp and m_bad.heat == 0 and update(init(0), 1, "heat 4").heat == 4
}

# 33. step N advances ticks and stops early on draft
expect {
    m0 = init(0)
    s = update(m0, 1, "step 20")
    s.ticks > 0 and s.ticks <= 20
}

# 34. records emits replay_trace, graph_records, and app_result
expect {
    m0 = { ..init(7), ticks: 10, wave: 2, px: 8, py: 5, kills: 5, death_cause: "runner" }
    dead = finalize_run({ ..m0, health: (Health.apply_true_damage(m0.health, 999)).state }, Bool.False)
    rec = records(dead)
    Str.contains(rec, "\"replay_trace\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "\"graph_records\":[{\"op\":\"document\"") and
        Str.contains(rec, "\"app_result\":{\"app_id\":\"horde-vanguard\"") and
        Str.contains(rec, "\"outcome\":\"dead\"")
}

# 35. Snapshot / restore round-trip across complex multi-command run
expect {
    run = play_cmds(init(12345), ["char arcanist", "heat 2", "d", "dash w", ".", "step 5"])
    snap = snapshot(run)
    Str.contains(snap, "HV1:12345:1:2:") and restore(snap) == run
}

# 36. Strict malformed snapshot rejection
expect {
    base = init(0)
    restore("") == base and
        restore("garbage") == base and
        restore("HV1:0:0") == base and
        restore("HV1:abc:0:0:") == base and
        restore("HV1:0:9:0:") == base and
        restore("HV1:0:0:99:") == base and
        restore("HV1:0:0:0:ZZZ") == base and
        restore("HV1:0:2:0:w,d") == base and
        restore("HV2:0:0:0:") == base
}

# 37. view, layout, wants contracts and deterministic seed-0 run
expect {
    run = play_cmds(init(0), ["d", "d", "dash d", "step 4"])
    layout(run, 80, 24) == view(run) and
        Str.contains(view(run), "HORDE VANGUARD") and
        Str.contains(wants(run), "subscribe") and
        run == play_cmds(init(0), ["d", "d", "dash d", "step 4"])
}

# 38. Quarter fixes: every Haste level pays (damage), Vitality applies on buy,
# endless mode spawns a boss every 5 waves.
expect {
    slot = { id: Nova, level: 1, cd: 0, evolved: Bool.False }
    h1 = { ..init(0), passives: [{ id: Haste, level: 1 }] }
    h2 = { ..init(0), passives: [{ id: Haste, level: 2 }] }
    effective_dmg(h2, slot) > effective_dmg(h1, slot) and effective_cd(h2, slot) <= effective_cd(h1, slot)
}
expect {
    rich = { ..init(0), meta: Progression.earn_currency(init(0).meta, 50) }
    bought = update(rich, 1, "buy vitality")
    bought.health.max_hp == rich.health.max_hp + 20 and bought.health.hp == rich.health.hp + 20 and
        update(bought, 1, "reset").health.max_hp == bought.health.max_hp
}
expect {
    m0 = { ..init(0), endless: Bool.True, wave: 14, ticks: 15 * wave_len, phase: "playing", enemies: [], mini_boss_spawned: Bool.True, final_boss_spawned: Bool.True }
    m1 = run_wave_director(m0)
    m1.wave == 15 and List.any(m1.enemies, |e| e.kind == FinalBoss)
}

# 39. Button row declares real actions; aliases canonicalize for snapshots;
# phase-blocked inputs answer instead of silently no-oping.
expect {
    m = init(0)
    alias = play_cmds(m, ["north", "move d", "hold", "dodge"])
    drafted = open_draft({ ..m, level: 2 }, Bool.False)
    blocked = update(drafted, 1, "d")
    dead_blocked = update({ ..m, phase: "dead" }, 1, "d")
    Str.contains(view(m), "Buttons: [w] [a] [s] [d] [.] [dash] [step 5]") and
        Str.contains(view(m), "Score 0") and Str.contains(view(m), "Wave 1/10") and
        alias.ticks == 4 and restore(snapshot(alias)) == alias and
        blocked.ticks == drafted.ticks and Str.contains(blocked.notice, "Draft open") and
        Str.contains(dead_blocked.notice, "[reset]")
}

# 40. Wave-clear oracle: emptying the arena pays a bonus, advances the wave
# at once with a fresh pack, and cannot chain-skip the next wave.
expect {
    m0 = { ..init(0), enemies: [], pickups: [] }
    cleared = update(m0, 1, ".")
    again = update(cleared, 1, ".")
    cleared.wave == 2 and cleared.score == 37 and Str.contains(cleared.notice, "cleared") and
        List.len(cleared.enemies) >= 2 and again.wave == 2
}

# 41. Completion oracle: killing the Warden in a real tick wins the run,
# clears any draft the loot opened, and endless/continue re-enters cleanly.
expect {
    boss = { id: 99, kind: FinalBoss, x: 11, y: 6, hp: 1, max_hp: 180, dmg: 11, xp: 30, chill: 0, charge_cd: 0, shoot_cd: 0 }
    m0 = {
        ..init(0),
        ticks: 110,
        wave: 10,
        mini_boss_spawned: Bool.True,
        final_boss_spawned: Bool.True,
        enemies: [boss],
        pickups: [],
    }
    won = update(m0, 1, ".")
    endless = update(won, 1, "continue")
    won.phase == "victory" and won.final_boss_defeated and List.is_empty(won.pending_draft) and
        won.score >= 500 and Str.contains(view(won), "[endless]") and
        endless.endless and endless.phase == "playing" and List.is_empty(endless.pending_draft)
}

# 42. Overflow XP chains drafts; a chest in the same sweep as a level-up is
# banked for points instead of overwriting the level draft.
expect {
    drafted = open_draft({ ..init(0), level: 2, xp: 20 }, Bool.False)
    picked = update(drafted, 1, "pick 1")
    chest_sweep = collect_pickups({
        ..init(0),
        pickups: [{ kind: GemBig, x: 10, y: 6, val: 6 }, { kind: Chest, x: 10, y: 6, val: 1 }],
    })
    picked.level == 3 and picked.phase == "draft" and List.len(picked.pending_draft) == 3 and
        chest_sweep.level == 2 and chest_sweep.phase == "draft" and chest_sweep.score == 198
}

# 43. Wave-10 overtime enrage scales fresh spawns; warnings surface low HP,
# a winding charger, and the live foe count.
expect {
    base = spawn_one({ ..init(0), wave: 10, ticks: 110, enemies: [] }, Shambler)
    late_m = { ..init(0), wave: 10, ticks: 200, enemies: [] }
    late = spawn_one(late_m, Shambler)
    base_hp = List.fold(base.enemies, 0, |_acc, e| e.max_hp)
    late_hp = List.fold(late.enemies, 0, |_acc, e| e.max_hp)
    charger = { id: 98, kind: Charger, x: 12, y: 6, hp: 10, max_hp: 10, dmg: 5, xp: 2, chill: 0, charge_cd: 1, shoot_cd: 0 }
    hurt = { ..init(0), health: (Health.apply_damage(init(0).health, 80)).state, enemies: [charger] }
    overtime_tier(late_m) == 6 and late_hp > base_hp and
        Str.contains(view(hurt), "LOW HP") and Str.contains(view(hurt), "Charger winding") and
        Str.contains(view(hurt), "Foes 1")
}

# 44. Restart/new aliases keep snapshot round-trips (canonical path tokens).
expect {
    run = play_cmds(init(9), ["d", "restart", "d"])
    fresh = update(run, 1, "new")
    run.ticks == 1 and run.px == 11 and restore(snapshot(run)) == run and
        fresh.seed == 10 and fresh.ticks == 0 and restore(snapshot(fresh)) == fresh
}

# 45. Lose to completion in a real tick: contact damage at 1 HP ends the
# run, GAME OVER offers [next], and next starts the fresh seed cleanly.
expect {
    brute = { id: 97, kind: Elite, x: 10, y: 6, hp: 500, max_hp: 500, dmg: 50, xp: 6, chill: 0, charge_cd: 0, shoot_cd: 0 }
    m0 = {
        ..init(7),
        ticks: 30,
        wave: 3,
        health: (Health.apply_damage(init(7).health, 99)).state,
        enemies: [brute],
        pickups: [],
    }
    dead = update(m0, 1, ".")
    nxt = update(dead, 1, "next")
    dead.phase == "dead" and dead.health.hp == 0 and Str.contains(view(dead), "GAME OVER") and
        Str.contains(view(dead), "[next]") and nxt.phase == "playing" and nxt.ticks == 0 and
        nxt.seed == 8 and nxt.health.hp == 100
}

# 46. Hint/pause/resume: advice costs no tick, pause freezes movement,
# resume re-enters, and the whole sequence snapshot-round-trips (I/P/U).
expect {
    m0 = init(0)
    hinted = update(m0, 1, "hint")
    paused = update(hinted, 1, "pause")
    blocked = update(paused, 1, "d")
    resumed = update(paused, 1, "resume")
    seq = play_cmds(m0, ["hint", "d", "pause", "resume", "hint"])
    hinted.ticks == 0 and Str.contains(hinted.notice, "Hint:") and
        paused.phase == "paused" and Str.contains(view(paused), "[resume]") and
        blocked.ticks == paused.ticks and blocked.px == paused.px and
        Str.contains(blocked.notice, "Paused") and resumed.phase == "playing" and
        restore(snapshot(seq)) == seq and Str.contains(snapshot(seq), "I,d,P,U,I")
}

# 47. Dropped inputs now answer without spending a tick (bad dash dir,
# step 0 / step 51 / step abc); DANGER banner and draft hint surface.
expect {
    m0 = init(0)
    bad_dash = update(m0, 1, "dash q")
    bad_step = update(m0, 1, "step 0")
    big_step = update(m0, 1, "step 51")
    word_step = update(m0, 1, "step abc")
    charger = { id: 96, kind: Charger, x: 12, y: 6, hp: 10, max_hp: 10, dmg: 5, xp: 2, chill: 0, charge_cd: 1, shoot_cd: 0 }
    hurt = { ..init(0), health: (Health.apply_damage(init(0).health, 80)).state, enemies: [charger] }
    drafted = open_draft({ ..m0, level: 2 }, Bool.False)
    draft_hint = update(drafted, 1, "hint")
    bad_dash.ticks == 0 and Str.contains(bad_dash.notice, "Usage: dash") and
        bad_step.ticks == 0 and big_step.ticks == 0 and word_step.ticks == 0 and
        Str.contains(big_step.notice, "step 1..50") and
        Str.contains(view(hurt), "DANGER:") and Str.contains(view(hurt), "LOW HP") and
        draft_hint.phase == "draft" and Str.contains(draft_hint.notice, "Hint:") and
        Str.contains(view(m0), "[hint] [pause]")
}

# 48. Button-only win to completion: every command pressed is a verbatim
# bracket from the current Buttons row; victory carries a grade, and
# [next] escalates into Endless.
expect {
    boss = { id: 99, kind: FinalBoss, x: 11, y: 6, hp: 1, max_hp: 180, dmg: 11, xp: 30, chill: 0, charge_cd: 0, shoot_cd: 0 }
    m0 = { ..init(0), ticks: 110, wave: 10, mini_boss_spawned: Bool.True, final_boss_spawned: Bool.True, enemies: [boss], pickups: [] }
    won = update(m0, 1, ".")
    nxt = update(won, 1, "next")
    Str.contains(view(m0), "Buttons: [w] [a] [s] [d] [.]") and won.phase == "victory" and
        Str.contains(view(won), "VICTORY! Grade B") and Str.contains(view(won), "[next] [endless]") and
        Str.contains(records(won), "\"grade\":\"B\"") and nxt.endless and nxt.phase == "playing"
}

# 49. Button-only lose to completion: [.] into contact death, GAME OVER
# grade F, [next] escalates seed+1 AND heat+1 (canonical N8,H1 tape).
expect {
    brute = { id: 97, kind: Elite, x: 10, y: 6, hp: 500, max_hp: 500, dmg: 50, xp: 6, chill: 0, charge_cd: 0, shoot_cd: 0 }
    m0 = { ..init(7), ticks: 30, wave: 3, health: (Health.apply_damage(init(7).health, 99)).state, enemies: [brute], pickups: [] }
    dead = update(m0, 1, ".")
    nxt = update(dead, 1, "next")
    dead.phase == "dead" and Str.contains(view(dead), "GAME OVER Grade F") and
        Str.contains(view(dead), "Buttons: [next] [reset]") and nxt.phase == "playing" and
        nxt.seed == 8 and nxt.heat == 1 and Str.contains(snapshot(nxt), "N8,H1") and
        restore(snapshot(nxt)).seed == 8 and restore(snapshot(nxt)).heat == 1
}

# 50. State-aware buttons (no dead same-char/heat buttons, affordable buys
# offered), hint costs live points but not after death, extra words and
# empty input answer without a tick, tabs/case/aliases canonicalise.
expect {
    arc = update(init(0), 1, "char arcanist")
    heated = update(init(0), 1, "heat 1")
    rich_dead = { ..init(0), phase: "dead", health: (Health.apply_true_damage(init(0).health, 999)).state, meta: Progression.earn_currency(init(0).meta, 50) }
    bought_dead = update(rich_dead, 1, "buy vitality")
    hinted = update({ ..init(0), score: 100 }, 1, "hint")
    hinted_dead = update({ ..rich_dead, score: 100 }, 1, "hint")
    alias = play_cmds(init(0), ["NORTH", "Hold", "dash\td"])
    Str.contains(view(arc), "[char vanguard] [char bulwark]") and !Str.contains(view(arc), "[char arcanist]") and
        Str.contains(view(heated), "[heat 2]") and !Str.contains(view(heated), "[heat 1]") and
        Str.contains(view(rich_dead), "[buy vitality]") and has_perk(bought_dead.meta, "vitality") and
        bought_dead.health.hp == 0 and hinted.score == 95 and hinted_dead.score == 100 and
        update(init(0), 1, "w junk").ticks == 0 and Str.contains(update(init(0), 1, "hint now").notice, "Usage: hint") and
        Str.contains(update(init(0), 1, "").notice, "No command") and alias.ticks == 3 and
        Str.contains(snapshot(alias), ":w,.,Dd") and restore(snapshot(alias)) == alias
}

# 51. Reset preserves setup (char/heat/seed/meta) mid-run; legacy tapes
# restore exactly, forged headers / leading-zero / unaffordable-buy tapes
# fall back to init(0) instead of minting state.
expect {
    run = play_cmds(init(5), ["char bulwark", "heat 3", "d", "reset"])
    legacy = play_cmds(init(0), ["d", "d", "dash d", "step 4"])
    run.char_id == Bulwark and run.heat == 3 and run.seed == 5 and run.ticks == 0 and
        restore(snapshot(run)) == run and restore("HV1:0:0:0:d,d,Dd,T4") == legacy and
        restore("HV1:0:0:1:") == init(0) and restore("HV1:0:0:0:T05") == init(0) and
        restore("HV1:0:0:0:B0") == init(0) and restore("HV1:0:0:0:C0,H0") != init(0)
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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
