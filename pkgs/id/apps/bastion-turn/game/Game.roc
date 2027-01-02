import lib.RocNum
import lib.RocJson
import bastion.Bastion
import rogue.RunHistory
import rogue.Progression
import primitives.Cohort

## Bastion Turn: deterministic Into-the-Breach / FTL-inspired tactical squad
## roguelike wrapping `id-bastion-turn` (flood-lock puzzle & forecast subsystem)
## and `id-roguelike` (persistent run history, death ghosts, meta-progression).
##
## Public API exported by package `[Game]`:
##   - `Game.State`
##   - `Game.program` (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`)
##   - `Game.stdio_program` (`init`, `update`, `view` with `"records"` toggle)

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
        update: stdio_update,
        view: stdio_view,
    }
}

# ---------------------------------------------------------------------------
# Types
# ---------------------------------------------------------------------------

Dir : [North, East, South, West]

TileKind : [Floor, Wall, Building(U64), Core(U64), Flood, Chasm]

MechKind : [Vanguard, Rammer, Mortar]

Mech : {
    id : U64,
    kind : MechKind,
    name : Str,
    x : I64,
    y : I64,
    hp : U64,
    max_hp : U64,
    dmg : U64,
    move_range : U64,
    moved : Bool,
    acted : Bool,
    braced : Bool,
}

EnemyKind : [Raider, Spitter, Brute, Dreadnought]

Enemy : {
    id : U64,
    kind : EnemyKind,
    name : Str,
    x : I64,
    y : I64,
    hp : U64,
    max_hp : U64,
    atk_dmg : U64,
    intent_dir : Dir,
    intent_range : I64,
}

Tactics : {
    shots_fired : U64,
    pushes_used : U64,
    bump_damage : U64,
    hazard_kills : U64,
    friendly_fire : U64,
    redirects : U64,
    valves_sealed : U64,
    buildings_saved : U64,
    grid_hits : U64,
    enemies_defeated : U64,
}

TurnBackup : {
    available : Bool,
    mechs : List(Mech),
    enemies : List(Enemy),
    tiles : List(TileKind),
    grid_power : U64,
    score : U64,
    bastion : Bastion.State,
    selected : U64,
    tactics : Tactics,
    turn : U64,
    phase : Str,
    next_enemy_id : U64,
}

Model : {
    seed : U64,
    tape_seed : U64,
    sector : U64,
    wave : U64,
    turn : U64,
    total_turns : U64,
    phase : Str,
    grid_power : U64,
    max_grid_power : U64,
    score : U64,
    best_score : U64,
    tiles : List(TileKind),
    mechs : List(Mech),
    enemies : List(Enemy),
    selected : U64,
    next_enemy_id : U64,
    bastion : Bastion.State,
    tactics : Tactics,
    undo : TurnBackup,
    ledger : RunHistory.Ledger,
    profile : Progression.Profile,
    inspect : Str,
    notice : Str,
    last_cause : Str,
    last_pos : { x : I64, y : I64 },
    recorded : Bool,
    tape : Str,
    hints_left : U64,
    ascension : U64,
    debt : U64,
    relief : U64,
    claimed : U64,
    difficulty : Str,
}

PerkDef : { id : Str, cost : U64, desc : Str }

# ---------------------------------------------------------------------------
# Constants
# ---------------------------------------------------------------------------

grid_w : I64
grid_w = 6

grid_h : I64
grid_h = 6

total_sectors : U64
total_sectors = 4

## Arcade clock: clearing a sector at or before par earns a speed bonus
## (+10 pts per turn under par, counted in elapsed end-turns). From the
## breach turn onward every end-turn costs 1 Grid Power ("LOCK BREACH"),
## so a sector can no longer be stalled forever behind parked enemies:
## valves are finite, breach pressure is not.
par_turns : U64 -> U64
par_turns = |sector| 3 + sector

breach_turn : U64 -> U64
breach_turn = |sector| 6 + sector

grade_for : U64 -> Str
grade_for = |score|
    if score >= 1100 { "S" }
    else if score >= 900 { "A" }
    else if score >= 700 { "B" }
    else { "C" }

## Priced-help debt: hints/route cost 15, a real undo costs 20. Debt is
## never wiped by reset/retry/seed/quit and is replayed from the tape, so
## it survives snapshot restore too. Grade/best/app_result use the
## effective score, so buying help cannot inflate a result.
hint_debt : U64
hint_debt = 15

undo_debt : U64
undo_debt = 20

effective_score : Model -> U64
effective_score = |m| if m.score > m.debt { m.score - m.debt } else { 0 }

## One-time shard claims (bits 1/2/4/8 = sector clears, 16/32/64/128 =
## loss consolation per sector). Preserved across retry/reset/seed so a
## cleared sector or a deliberate loss cannot be farmed for perks; only
## starting a harder Ascension level re-arms them.
sector_bit : U64 -> U64
sector_bit = |sector| match sector {
    1 => 1
    2 => 2
    3 => 4
    _ => 8
}

has_claimed : U64, U64 -> Bool
has_claimed = |claimed, bit| U64.bitwise_and(claimed, bit) != 0

app_id : Str
app_id = "bastion-turn"

max_snapshot_bytes : U64
max_snapshot_bytes = 8192

perk_catalog : List(PerkDef)
perk_catalog = [
    { id: "armor", cost: 20, desc: "+1 max HP for all mechs" },
    { id: "boost", cost: 25, desc: "+1 move range for all mechs" },
    { id: "railgun", cost: 30, desc: "+1 fire damage for all mechs" },
    { id: "capacitor", cost: 35, desc: "+1 max Grid Power" },
]

empty_tactics : Tactics
empty_tactics = {
    shots_fired: 0,
    pushes_used: 0,
    bump_damage: 0,
    hazard_kills: 0,
    friendly_fire: 0,
    redirects: 0,
    valves_sealed: 0,
    buildings_saved: 0,
    grid_hits: 0,
    enemies_defeated: 0,
}

empty_backup : TurnBackup
empty_backup = {
    available: Bool.False,
    mechs: [],
    enemies: [],
    tiles: [],
    grid_power: 0,
    score: 0,
    bastion: Bastion.start(Bastion.Mission.Canal),
    selected: 1,
    tactics: empty_tactics,
    turn: 0,
    phase: "in_progress",
    next_enemy_id: 1,
}

# ---------------------------------------------------------------------------
# Grid & Coordinate Helpers
# ---------------------------------------------------------------------------

in_bounds : I64, I64 -> Bool
in_bounds = |x, y| x >= 0 and x < grid_w and y >= 0 and y < grid_h

idx_of : I64, I64 -> U64
idx_of = |x, y| I64.to_u64_wrap(y * grid_w + x)

bastion_cell_xy : U64 -> { x : I64, y : I64 }
bastion_cell_xy = |cell| {
    x: 1 + U64.to_i64_wrap(cell % 4),
    y: 1 + U64.to_i64_wrap(cell / 4),
}

xy_to_bastion_cell : I64, I64 -> Try(U64, [OutsideLock])
xy_to_bastion_cell = |x, y|
    if x >= 1 and x <= 4 and y >= 1 and y <= 4 {
        Ok(I64.to_u64_wrap((y - 1) * 4 + (x - 1)))
    } else {
        Err(OutsideLock)
    }

dir_delta : Dir -> { dx : I64, dy : I64 }
dir_delta = |d| match d {
    North => { dx: 0, dy: -1 }
    East => { dx: 1, dy: 0 }
    South => { dx: 0, dy: 1 }
    West => { dx: -1, dy: 0 }
}

dir_label : Dir -> Str
dir_label = |d| match d {
    North => "north"
    East => "east"
    South => "south"
    West => "west"
}

dir_arrow : Dir -> Str
dir_arrow = |d| match d {
    North => "^"
    East => ">"
    South => "v"
    West => "<"
}

parse_dir : Str -> Try(Dir, [InvalidDir])
parse_dir = |raw| match raw {
    "n" | "north" | "up" => Ok(North)
    "e" | "east" | "right" => Ok(East)
    "s" | "south" | "down" => Ok(South)
    "w" | "west" | "left" => Ok(West)
    _ => Err(InvalidDir)
}

manhattan : I64, I64, I64, I64 -> U64
manhattan = |x1, y1, x2, y2| {
    dx = if x1 >= x2 { x1 - x2 } else { x2 - x1 }
    dy = if y1 >= y2 { y1 - y2 } else { y2 - y1 }
    I64.to_u64_wrap(dx + dy)
}

tile_at : List(TileKind), I64, I64 -> TileKind
tile_at = |tiles, x, y|
    if !in_bounds(x, y) {
        Wall
    } else {
        List.get(tiles, idx_of(x, y)) ?? Floor
    }

set_tile : List(TileKind), I64, I64, TileKind -> List(TileKind)
set_tile = |tiles, x, y, kind|
    if !in_bounds(x, y) {
        tiles
    } else {
        target = idx_of(x, y)
        List.map_with_index(tiles, |old, i| if i == target { kind } else { old })
    }

is_structure : TileKind -> Bool
is_structure = |t| match t {
    Building(_) | Core(_) => Bool.True
    _ => Bool.False
}

is_walkable_tile : TileKind -> Bool
is_walkable_tile = |t| match t {
    Floor | Flood | Chasm => Bool.True
    Wall | Building(_) | Core(_) => Bool.False
}

mech_at : List(Mech), I64, I64 -> Try(Mech, [None])
mech_at = |mechs, x, y|
    List.fold(mechs, Err(None), |acc, u|
        if u.hp > 0 and u.x == x and u.y == y { Ok(u) } else { acc }
    )

enemy_at : List(Enemy), I64, I64 -> Try(Enemy, [None])
enemy_at = |enemies, x, y|
    List.fold(enemies, Err(None), |acc, e|
        if e.hp > 0 and e.x == x and e.y == y { Ok(e) } else { acc }
    )

find_mech : List(Mech), U64 -> Try(Mech, [None])
find_mech = |mechs, id|
    List.fold(mechs, Err(None), |acc, u|
        if u.id == id { Ok(u) } else { acc }
    )

update_mech : List(Mech), Mech -> List(Mech)
update_mech = |mechs, updated|
    List.map(mechs, |u| if u.id == updated.id { updated } else { u })

update_enemy : List(Enemy), Enemy -> List(Enemy)
update_enemy = |enemies, updated|
    List.map(enemies, |e| if e.id == updated.id { updated } else { e })

prune_dead_enemies : List(Enemy) -> List(Enemy)
prune_dead_enemies = |enemies| List.keep_if(enemies, |e| e.hp > 0)

living_mechs : List(Mech) -> List(Mech)
living_mechs = |mechs| List.keep_if(mechs, |u| u.hp > 0)

sat_add : U64, U64 -> U64
sat_add = |a, b| {
    max_u64 = 18446744073709551615.U64
    if a > max_u64 - b { max_u64 } else { a + b }
}

# ---------------------------------------------------------------------------
# Sector Definitions & Deterministic Generation (uses id-bastion-turn + id-roguelike)
# ---------------------------------------------------------------------------

sector_mission : U64 -> Bastion.Mission
sector_mission = |sector| match sector {
    1 => Bastion.Mission.Canal
    2 => Bastion.Mission.Relay
    3 => Bastion.Mission.Tidegate
    _ => Bastion.Mission.Tidegate
}

mission_label : Bastion.Mission -> Str
mission_label = |mission| match mission {
    Bastion.Mission.Canal => "Canal"
    Bastion.Mission.Relay => "Relay"
    Bastion.Mission.Tidegate => "Tidegate"
}

sector_name : U64 -> Str
sector_name = |sector| match sector {
    1 => "Canal Break"
    2 => "Relay Ridge"
    3 => "Tidegate Lock"
    4 => "Bastion Spire"
    _ => "Outer Grid"
}

has_perk : Progression.Profile, Str -> Bool
has_perk = |profile, id| Progression.is_unlocked(profile, Perk, id)

calc_max_grid : Progression.Profile -> U64
calc_max_grid = |profile| if has_perk(profile, "capacitor") { 6 } else { 5 }

make_squad : Progression.Profile -> List(Mech)
make_squad = |profile| {
    hp_bonus = if has_perk(profile, "armor") { 1 } else { 0 }
    mv_bonus = if has_perk(profile, "boost") { 1 } else { 0 }
    dmg_bonus = if has_perk(profile, "railgun") { 1 } else { 0 }
    [
        {
            id: 1,
            kind: Vanguard,
            name: "Vanguard",
            x: 1,
            y: 1,
            hp: 3 + hp_bonus,
            max_hp: 3 + hp_bonus,
            dmg: 2 + dmg_bonus,
            move_range: 2 + mv_bonus,
            moved: Bool.False,
            acted: Bool.False,
            braced: Bool.False,
        },
        {
            id: 2,
            kind: Rammer,
            name: "Rammer",
            x: 1,
            y: 3,
            hp: 4 + hp_bonus,
            max_hp: 4 + hp_bonus,
            dmg: 1 + dmg_bonus,
            move_range: 2 + mv_bonus,
            moved: Bool.False,
            acted: Bool.False,
            braced: Bool.False,
        },
        {
            id: 3,
            kind: Mortar,
            name: "Mortar",
            x: 1,
            y: 4,
            hp: 2 + hp_bonus,
            max_hp: 2 + hp_bonus,
            dmg: 2 + dmg_bonus,
            move_range: 2 + mv_bonus,
            moved: Bool.False,
            acted: Bool.False,
            braced: Bool.False,
        },
    ]
}

build_sector_tiles : U64, U64 -> List(TileKind)
build_sector_tiles = |seed, sector| {
    base = List.repeat(Floor, 36)
    s_seed = Progression.derive_floor_seed(seed, sector, 0)
    w1 = Progression.next_word(s_seed)
    w2 = Progression.next_word(w1)
    # Deterministic minor rock / hazard variance for seeds > 0 while keeping core layout clean.
    t1 = match sector {
        1 =>
            base
            |> set_tile(2, 0, Wall)
            |> set_tile(2, 2, Building(2))
            |> set_tile(3, 3, Core(2))
            |> set_tile(3, 4, Building(2))
            |> set_tile(4, 2, Flood)
            |> set_tile(4, 4, Chasm)
        2 =>
            base
            |> set_tile(3, 0, Wall)
            |> set_tile(2, 1, Building(2))
            |> set_tile(2, 3, Core(2))
            |> set_tile(3, 5, Building(2))
            |> set_tile(4, 1, Flood)
            |> set_tile(4, 3, Chasm)
            |> set_tile(2, 4, Flood)
        3 =>
            base
            |> set_tile(0, 2, Wall)
            |> set_tile(5, 0, Wall)
            |> set_tile(2, 2, Building(2))
            |> set_tile(2, 3, Core(2))
            |> set_tile(3, 4, Building(2))
            |> set_tile(4, 2, Chasm)
            |> set_tile(3, 1, Flood)
            |> set_tile(4, 4, Flood)
        _ =>
            base
            |> set_tile(0, 0, Wall)
            |> set_tile(5, 5, Wall)
            |> set_tile(2, 1, Building(2))
            |> set_tile(2, 3, Core(2))
            |> set_tile(3, 2, Building(2))
            |> set_tile(4, 0, Flood)
            |> set_tile(4, 4, Chasm)
            |> set_tile(3, 5, Flood)
    }
    # Add 1 extra seeded hazard on non-zero seeds without overwriting structures or spawn zones.
    if seed == 0 {
        t1
    } else {
        hx = 3 + U64.to_i64_wrap(w1 % 3)
        hy = U64.to_i64_wrap(w2 % 6)
        existing = tile_at(t1, hx, hy)
        if existing == Floor and !(hx == 4 and hy == 1) and !(hx == 5 and hy == 3) and !(hx == 4 and hy == 2) {
            haz = if (w1 % 2) == 0 { Flood } else { Chasm }
            set_tile(t1, hx, hy, haz)
        } else {
            t1
        }
    }
}

build_sector_enemies : U64, U64, List(TileKind) -> { enemies : List(Enemy), next_id : U64 }
build_sector_enemies = |seed, sector, tiles| {
    s_seed = Progression.derive_floor_seed(seed, sector, 1)
    shift = if seed == 0 { 0.I64 } else { U64.to_i64_wrap(Progression.next_word(s_seed) % 2) }
    raw = match sector {
        1 => [
            { id: 1, kind: Raider, name: "Raider#1", x: 3, y: 2, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 },
            { id: 2, kind: Spitter, name: "Spitter#2", x: 5, y: 3, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 2 },
        ]
        2 => [
            { id: 1, kind: Raider, name: "Raider#1", x: 3, y: 1, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 },
            { id: 2, kind: Spitter, name: "Spitter#2", x: 5, y: 3, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 3 },
            { id: 3, kind: Raider, name: "Raider#3", x: 4, y: 5 - shift, hp: 3, max_hp: 3, atk_dmg: 1, intent_dir: West, intent_range: 2 },
        ]
        3 => [
            { id: 1, kind: Brute, name: "Brute#1", x: 3, y: 2, hp: 3, max_hp: 3, atk_dmg: 2, intent_dir: West, intent_range: 1 },
            { id: 2, kind: Spitter, name: "Spitter#2", x: 5, y: 3, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 3 },
            { id: 3, kind: Raider, name: "Raider#3", x: 4, y: 4, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 },
        ]
        _ => [
            { id: 1, kind: Dreadnought, name: "Dreadnought", x: 4, y: 3, hp: 5, max_hp: 5, atk_dmg: 2, intent_dir: West, intent_range: 2 },
            { id: 2, kind: Brute, name: "Brute#2", x: 3, y: 1, hp: 3, max_hp: 3, atk_dmg: 2, intent_dir: West, intent_range: 1 },
            { id: 3, kind: Spitter, name: "Spitter#3", x: 5, y: 2, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 2 },
            { id: 4, kind: Raider, name: "Raider#4", x: 4, y: 5, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: North, intent_range: 1 },
        ]
    }
    # Ensure enemy spawn tile is never a wall/structure/hazard (safe fallback).
    safe = List.map(raw, |e| {
        t = tile_at(tiles, e.x, e.y)
        if t == Floor { e } else { { ..e, x: 5, y: e.y } }
    })
    oriented = List.map(safe, |e| orient_enemy_intent(e, tiles, []))
    { enemies: oriented, next_id: List.len(safe) + 1 }
}

# ---------------------------------------------------------------------------
# Intent Planning & Targeting
# ---------------------------------------------------------------------------

## Pick the first occupied target tile along an enemy's intent ray (up to intent_range),
## or the farthest in-bounds tile along the ray if empty.
enemy_target_tile : Enemy, List(TileKind), List(Mech), List(Enemy) -> { x : I64, y : I64, hit : Bool }
enemy_target_tile = |enemy, tiles, mechs, enemies| {
    d = dir_delta(enemy.intent_dir)
    trace_enemy_ray(enemy.id, enemy.x + d.dx, enemy.y + d.dy, d.dx, d.dy, enemy.intent_range, tiles, mechs, enemies, { x: enemy.x + d.dx, y: enemy.y + d.dy, hit: Bool.False })
}

trace_enemy_ray : U64, I64, I64, I64, I64, I64, List(TileKind), List(Mech), List(Enemy), { x : I64, y : I64, hit : Bool } -> { x : I64, y : I64, hit : Bool }
trace_enemy_ray = |self_id, cx, cy, dx, dy, remaining, tiles, mechs, enemies, fallback| {
    if remaining <= 0 or !in_bounds(cx, cy) {
        fallback
    } else {
        t = tile_at(tiles, cx, cy)
        hit_struct = is_structure(t) or t == Wall
        hit_mech = match mech_at(mechs, cx, cy) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        hit_enemy = List.any(enemies, |other| other.id != self_id and other.hp > 0 and other.x == cx and other.y == cy)
        if hit_struct or hit_mech or hit_enemy {
            { x: cx, y: cy, hit: Bool.True }
        } else {
            trace_enemy_ray(self_id, cx + dx, cy + dy, dx, dy, remaining - 1, tiles, mechs, enemies, { x: cx, y: cy, hit: Bool.True })
        }
    }
}

## Choose a smart deterministic intent direction toward the closest building/core or mech.
orient_enemy_intent : Enemy, List(TileKind), List(Mech) -> Enemy
orient_enemy_intent = |enemy, tiles, mechs| {
    best_goal = find_priority_target(enemy, tiles, mechs)
    dx = best_goal.x - enemy.x
    dy = best_goal.y - enemy.y
    adx = if dx >= 0 { dx } else { -dx }
    ady = if dy >= 0 { dy } else { -dy }
    new_dir : Dir
    new_dir = if adx >= ady {
        if dx < 0 { West } else { East }
    } else {
        if dy < 0 { North } else { South }
    }
    { ..enemy, intent_dir: new_dir }
}

find_priority_target : Enemy, List(TileKind), List(Mech) -> { x : I64, y : I64 }
find_priority_target = |enemy, tiles, mechs| {
    structs = List.fold_with_index(tiles, [], |acc, t, i|
        if is_structure(t) {
            List.append(acc, { x: U64.to_i64_wrap(i % 6), y: U64.to_i64_wrap(i / 6) })
        } else {
            acc
        }
    )
    mech_pts = List.fold(mechs, [], |acc, u|
        if u.hp > 0 { List.append(acc, { x: u.x, y: u.y }) } else { acc }
    )
    candidates = if List.is_empty(structs) { mech_pts } else { structs }
    best = List.fold(candidates, { x: 2, y: 3, dist: 999.U64 }, |acc, pt| {
        d = manhattan(enemy.x, enemy.y, pt.x, pt.y)
        if d < acc.dist { { x: pt.x, y: pt.y, dist: d } } else { acc }
    })
    { x: best.x, y: best.y }
}

# ---------------------------------------------------------------------------
# Initialization & Backup
# ---------------------------------------------------------------------------

save_backup : Model -> TurnBackup
save_backup = |m| {
    available: Bool.True,
    mechs: m.mechs,
    enemies: m.enemies,
    tiles: m.tiles,
    grid_power: m.grid_power,
    score: m.score,
    bastion: m.bastion,
    selected: m.selected,
    tactics: m.tactics,
    turn: m.turn,
    phase: m.phase,
    next_enemy_id: m.next_enemy_id,
}

start_sector : U64, U64, RunHistory.Ledger, Progression.Profile, U64, U64, U64, Str, U64 -> Model
start_sector = |seed, sector, ledger, profile, prev_score, best_score, total_turns, tape, ascension| {
    clean_seed = seed % 1000000
    # Replay variation: a fresh campaign (no recorded attempts) is the
    # canonical seed layout; every recorded attempt shifts the hazard /
    # spawn derivation, so a rematch is not an identical replay. The
    # shift is a pure function of the ledger, hence of the tape.
    var_seed = (clean_seed + List.len(ledger.attempts) * 101) % 1000000
    tiles = build_sector_tiles(var_seed, sector)
    spawned = build_sector_enemies(var_seed, sector, tiles)
    mechs = make_squad(profile)
    max_gp = calc_max_grid(profile)
    # Ascension (next-after-victory escalation): every enemy gains +1 HP
    # per ascension level, applied before the turn backup is saved so
    # undo can never strip the escalation back off.
    enemies = List.map(spawned.enemies, |e| orient_enemy_intent({ ..e, hp: e.hp + ascension, max_hp: e.max_hp + ascension }, tiles, mechs))
    bastion = Bastion.start(sector_mission(sector))
    base : Model
    base = {
        seed: clean_seed,
        tape_seed: clean_seed,
        sector,
        wave: 1,
        turn: 0,
        total_turns,
        phase: "in_progress",
        grid_power: max_gp,
        max_grid_power: max_gp,
        score: prev_score,
        best_score,
        tiles,
        mechs,
        enemies,
        selected: 1,
        next_enemy_id: spawned.next_id,
        bastion,
        tactics: empty_tactics,
        undo: empty_backup,
        ledger,
        profile,
        inspect: "",
        notice: "Sector ${sector.to_str()}/${total_sectors.to_str()}: ${sector_name(sector)}. Stop enemy intents before Grid Power hits 0.",
        last_cause: "",
        last_pos: { x: 2, y: 3 },
        recorded: Bool.False,
        tape,
        hints_left: 3,
        ascension,
        debt: 0,
        relief: 0,
        claimed: 0,
        difficulty: "normal",
    }
    { ..base, undo: save_backup(base) }
}

init : U64 -> Model
init = |seed|
    start_sector(seed, 1, RunHistory.empty, Progression.empty_profile, 0, 0, 0, "", 0)

## Carry debt/claimed/relief into a freshly started sector. Relief is
## the loss-easing counterpart of Ascension: each level (max 3, earned
## only by a recorded loss/forfeit) strips 1 HP from every enemy
## (floor 1) and adds 1 Grid Power, paid for by -25 clear bonus per
## level per sector in handle_sector_cleared. Applied before the turn
## backup is re-saved, so undo cannot strip or restore it.
carry_meta : Model, U64, U64, U64 -> Model
carry_meta = |fresh, debt, relief, claimed| {
    eased = List.map(fresh.enemies, |e| {
        hp1 = if e.hp > relief { e.hp - relief } else { 1 }
        max1 = if e.max_hp > relief { e.max_hp - relief } else { 1 }
        { ..e, hp: hp1, max_hp: if max1 > hp1 { max1 } else { hp1 } }
    })
    m1 = {
        ..fresh,
        debt,
        relief,
        claimed,
        enemies: eased,
        grid_power: fresh.grid_power + relief,
        max_grid_power: fresh.max_grid_power + relief,
    }
    { ..m1, undo: save_backup(m1) }
}

# ---------------------------------------------------------------------------
# Combat, Displacement & Hazard Physics
# ---------------------------------------------------------------------------

## Apply displacement (push/knockback) of 1 tile in `dir` to an enemy,
## resolving bump/collision damage against walls, buildings, mechs, other enemies,
## and hazard damage from Flood (~) or Chasm (^).
displace_enemy : Model, U64, Dir -> { model : Model, msg : Str }
displace_enemy = |m, target_id, dir| {
    match List.fold(m.enemies, Err(None), |acc, e| if e.id == target_id and e.hp > 0 { Ok(e) } else { acc }) {
        Err(_) => { model: m, msg: "Target already neutralized." }
        Ok(enemy) => {
            old_target = enemy_target_tile(enemy, m.tiles, m.mechs, m.enemies)
            d = dir_delta(dir)
            nx = enemy.x + d.dx
            ny = enemy.y + d.dy
            if !in_bounds(nx, ny) {
                # Rim wall collision -> +1 bump damage
                hurt = { ..enemy, hp: RocNum.sub_floor(enemy.hp, 1) }
                killed = hurt.hp == 0
                t0 = m.tactics
                t1 = { ..t0, bump_damage: t0.bump_damage + 1, enemies_defeated: t0.enemies_defeated + (if killed { 1 } else { 0 }) }
                sc = m.score + (if killed { 25 } else { 5 })
                msg = "${enemy.name} slammed rim wall (+1 bump${if killed { ", DESTROYED" } else { "" }})."
                { model: { ..m, enemies: prune_dead_enemies(update_enemy(m.enemies, hurt)), tactics: t1, score: sc }, msg }
            } else {
                dest_tile = tile_at(m.tiles, nx, ny)
                hit_other_enemy = enemy_at(m.enemies, nx, ny)
                hit_mech = mech_at(m.mechs, nx, ny)
                if dest_tile == Wall {
                    hurt = { ..enemy, hp: RocNum.sub_floor(enemy.hp, 1) }
                    killed = hurt.hp == 0
                    t0 = m.tactics
                    t1 = { ..t0, bump_damage: t0.bump_damage + 1, enemies_defeated: t0.enemies_defeated + (if killed { 1 } else { 0 }) }
                    sc = m.score + (if killed { 25 } else { 5 })
                    msg = "${enemy.name} crashed into wall # (+1 bump${if killed { ", DESTROYED" } else { "" }})."
                    { model: { ..m, enemies: prune_dead_enemies(update_enemy(m.enemies, hurt)), tactics: t1, score: sc }, msg }
                } else if is_structure(dest_tile) {
                    hurt = { ..enemy, hp: RocNum.sub_floor(enemy.hp, 1) }
                    killed = hurt.hp == 0
                    m_dmg = damage_structure(m, nx, ny, "collision_bump")
                    t0 = m_dmg.tactics
                    t1 = { ..t0, bump_damage: t0.bump_damage + 1, enemies_defeated: t0.enemies_defeated + (if killed { 1 } else { 0 }) }
                    sc = m_dmg.score + (if killed { 25 } else { 0 })
                    msg = "${enemy.name} bumped building (+1 enemy bump, -1 grid)."
                    { model: { ..m_dmg, enemies: prune_dead_enemies(update_enemy(m_dmg.enemies, hurt)), tactics: t1, score: sc }, msg }
                } else {
                    match (hit_other_enemy, hit_mech) {
                        (Ok(other), _) => {
                            hurt_a = { ..enemy, hp: RocNum.sub_floor(enemy.hp, 1) }
                            hurt_b = { ..other, hp: RocNum.sub_floor(other.hp, 1) }
                            kills = (if hurt_a.hp == 0 { 1.U64 } else { 0.U64 }) + (if hurt_b.hp == 0 { 1.U64 } else { 0.U64 })
                            t0 = m.tactics
                            t1 = {
                                ..t0,
                                bump_damage: t0.bump_damage + 2,
                                friendly_fire: t0.friendly_fire + 1,
                                enemies_defeated: t0.enemies_defeated + kills,
                            }
                            sc = m.score + 10 + kills * 25
                            es1 = update_enemy(m.enemies, hurt_a)
                            es2 = prune_dead_enemies(update_enemy(es1, hurt_b))
                            msg = "${enemy.name} slammed ${other.name} (+1 bump each${if kills > 0 { ", ${kills.to_str()} KO" } else { "" }})."
                            { model: { ..m, enemies: es2, tactics: t1, score: sc }, msg }
                        }
                        (_, Ok(mech)) => {
                            hurt_e = { ..enemy, hp: RocNum.sub_floor(enemy.hp, 1) }
                            m_dmg = if mech.braced { 0 } else { 1 }
                            hurt_u = { ..mech, hp: RocNum.sub_floor(mech.hp, m_dmg) }
                            killed = hurt_e.hp == 0
                            t0 = m.tactics
                            t1 = { ..t0, bump_damage: t0.bump_damage + 1, enemies_defeated: t0.enemies_defeated + (if killed { 1 } else { 0 }) }
                            sc = m.score + (if killed { 25 } else { 5 })
                            msg = "${enemy.name} collided with ${mech.name} (+1 bump to enemy, ${m_dmg.to_str()} to mech)."
                            {
                                model: {
                                    ..m,
                                    enemies: prune_dead_enemies(update_enemy(m.enemies, hurt_e)),
                                    mechs: update_mech(m.mechs, hurt_u),
                                    tactics: t1,
                                    score: sc,
                                },
                                msg,
                            }
                        }
                        _ => {
                            moved = { ..enemy, x: nx, y: ny }
                            new_target = enemy_target_tile(moved, m.tiles, m.mechs, update_enemy(m.enemies, moved))
                            redirected = (old_target.x != new_target.x or old_target.y != new_target.y)
                            t_redir = if redirected { { ..m.tactics, redirects: m.tactics.redirects + 1 } } else { m.tactics }
                            match dest_tile {
                                Flood => {
                                    hurt = { ..moved, hp: RocNum.sub_floor(moved.hp, 2) }
                                    killed = hurt.hp == 0
                                    t1 = {
                                        ..t_redir,
                                        hazard_kills: t_redir.hazard_kills + (if killed { 1 } else { 0 }),
                                        enemies_defeated: t_redir.enemies_defeated + (if killed { 1 } else { 0 }),
                                    }
                                    sc = m.score + (if killed { 35 } else { 10 })
                                    msg = "${enemy.name} pushed into flood ~ (+2 dmg${if killed { ", DROWNED" } else { "" }})."
                                    { model: { ..m, enemies: prune_dead_enemies(update_enemy(m.enemies, hurt)), tactics: t1, score: sc }, msg }
                                }
                                Chasm => {
                                    is_boss = enemy.kind == Dreadnought
                                    hurt = if is_boss { { ..moved, hp: RocNum.sub_floor(moved.hp, 3) } } else { { ..moved, hp: 0 } }
                                    killed = hurt.hp == 0
                                    t1 = {
                                        ..t_redir,
                                        hazard_kills: t_redir.hazard_kills + (if killed { 1 } else { 0 }),
                                        enemies_defeated: t_redir.enemies_defeated + (if killed { 1 } else { 0 }),
                                    }
                                    sc = m.score + (if killed { 45 } else { 15 })
                                    msg = if is_boss {
                                        "${enemy.name} plunged into chasm ^ (-3 boss dmg${if killed { ", DESTROYED" } else { "" }})."
                                    } else {
                                        "${enemy.name} hurled into chasm ^ (INSTANT KILL!)."
                                    }
                                    { model: { ..m, enemies: prune_dead_enemies(update_enemy(m.enemies, hurt)), tactics: t1, score: sc }, msg }
                                }
                                _ => {
                                    # No points for a bare redirect: pushing an
                                    # enemy back and forth across its intent
                                    # line must not farm score. Damage, hazard
                                    # and kill points are bounded by enemy HP.
                                    redir_note = if redirected { " [intent redirected!]" } else { "" }
                                    msg = "${enemy.name} pushed ${dir_label(dir)} to (${I64.to_str(nx)},${I64.to_str(ny)})${redir_note}."
                                    { model: { ..m, enemies: update_enemy(m.enemies, moved), tactics: t_redir, score: m.score }, msg }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

damage_structure : Model, I64, I64, Str -> Model
damage_structure = |m, x, y, cause| {
    t = tile_at(m.tiles, x, y)
    match t {
        Building(hp) => {
            next_hp = RocNum.sub_floor(hp, 1)
            next_tile = if next_hp == 0 { Floor } else { Building(next_hp) }
            {
                ..m,
                tiles: set_tile(m.tiles, x, y, next_tile),
                grid_power: RocNum.sub_floor(m.grid_power, 1),
                tactics: { ..m.tactics, grid_hits: m.tactics.grid_hits + 1 },
                last_cause: cause,
                last_pos: { x, y },
            }
        }
        Core(hp) => {
            next_hp = RocNum.sub_floor(hp, 1)
            next_tile = if next_hp == 0 { Floor } else { Core(next_hp) }
            {
                ..m,
                tiles: set_tile(m.tiles, x, y, next_tile),
                grid_power: RocNum.sub_floor(m.grid_power, 1),
                tactics: { ..m.tactics, grid_hits: m.tactics.grid_hits + 1 },
                last_cause: cause,
                last_pos: { x, y },
            }
        }
        _ => m
    }
}

## Find first enemy along a player's firing/pushing ray.
find_ray_enemy : I64, I64, I64, I64, I64, Bool, List(TileKind), List(Enemy) -> Try(Enemy, [None])
find_ray_enemy = |cx, cy, dx, dy, range_left, arc, tiles, enemies| {
    if range_left <= 0 or !in_bounds(cx, cy) {
        Err(None)
    } else {
        match enemy_at(enemies, cx, cy) {
            Ok(e) => Ok(e)
            Err(_) => {
                t = tile_at(tiles, cx, cy)
                blocked = !arc and (t == Wall or is_structure(t))
                if blocked {
                    Err(None)
                } else {
                    find_ray_enemy(cx + dx, cy + dy, dx, dy, range_left - 1, arc, tiles, enemies)
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# End-of-Turn Enemy Resolution, Bastion Flood Lock, and Run Recording
# ---------------------------------------------------------------------------

resolve_end_turn : Model -> Model
resolve_end_turn = |m| {
    # 1. Execute every living enemy's telegraphed intent.
    after_attacks = List.fold(m.enemies, { model: m, notes: [] }, |acc, snapshot_e| {
        cur_m = acc.model
        match List.fold(cur_m.enemies, Err(None), |found, live| if live.id == snapshot_e.id and live.hp > 0 { Ok(live) } else { found }) {
            Err(_) => acc
            Ok(enemy) => {
                tgt = enemy_target_tile(enemy, cur_m.tiles, cur_m.mechs, cur_m.enemies)
                if !in_bounds(tgt.x, tgt.y) {
                    acc
                } else {
                    cause = enemy_cause_label(enemy.kind)
                    dest_tile = tile_at(cur_m.tiles, tgt.x, tgt.y)
                    hit_mech = mech_at(cur_m.mechs, tgt.x, tgt.y)
                    hit_other = List.fold(cur_m.enemies, Err(None), |found, o| if o.id != enemy.id and o.hp > 0 and o.x == tgt.x and o.y == tgt.y { Ok(o) } else { found })
                    if is_structure(dest_tile) {
                        m1 = damage_structure(cur_m, tgt.x, tgt.y, cause)
                        note = "${enemy.name} hit Grid (${I64.to_str(tgt.x)},${I64.to_str(tgt.y)}) -1 power"
                        { model: m1, notes: List.append(acc.notes, note) }
                    } else {
                        match (hit_mech, hit_other) {
                            (Ok(u), _) => {
                                dmg = if u.braced { RocNum.sub_floor(enemy.atk_dmg, 1) } else { enemy.atk_dmg }
                                u1 = { ..u, hp: RocNum.sub_floor(u.hp, dmg) }
                                note = "${enemy.name} hit ${u.name} for ${dmg.to_str()}${if u.braced { " (braced)" } else { "" }}"
                                { model: { ..cur_m, mechs: update_mech(cur_m.mechs, u1), last_cause: cause, last_pos: { x: u.x, y: u.y } }, notes: List.append(acc.notes, note) }
                            }
                            (_, Ok(other)) => {
                                o1 = { ..other, hp: RocNum.sub_floor(other.hp, enemy.atk_dmg) }
                                killed = o1.hp == 0
                                t1 = {
                                    ..cur_m.tactics,
                                    friendly_fire: cur_m.tactics.friendly_fire + 1,
                                    enemies_defeated: cur_m.tactics.enemies_defeated + (if killed { 1 } else { 0 }),
                                }
                                sc = cur_m.score + 10 + (if killed { 25 } else { 0 })
                                note = "FRIENDLY FIRE! ${enemy.name} hit ${other.name} for ${enemy.atk_dmg.to_str()}"
                                { model: { ..cur_m, enemies: prune_dead_enemies(update_enemy(cur_m.enemies, o1)), tactics: t1, score: sc }, notes: List.append(acc.notes, note) }
                            }
                            _ => acc
                        }
                    }
                }
            }
        }
    })
    # 2. Advance Bastion flood-lock subsystem (wrapping id-bastion-turn).
    m_atk = after_attacks.model
    flood_cells = Bastion.next_flood(m_atk.bastion)
    after_flood = List.fold(flood_cells, { model: m_atk, notes: after_attacks.notes }, |acc, fcell| {
        pt = bastion_cell_xy(fcell)
        match enemy_at(acc.model.enemies, pt.x, pt.y) {
            Err(_) => acc
            Ok(e) => {
                e1 = { ..e, hp: RocNum.sub_floor(e.hp, 1) }
                killed = e1.hp == 0
                t1 = {
                    ..acc.model.tactics,
                    hazard_kills: acc.model.tactics.hazard_kills + (if killed { 1 } else { 0 }),
                    enemies_defeated: acc.model.tactics.enemies_defeated + (if killed { 1 } else { 0 }),
                }
                sc = acc.model.score + (if killed { 25 } else { 5 })
                note = "Lock surge hit ${e.name} at (${I64.to_str(pt.x)},${I64.to_str(pt.y)}) -1"
                { model: { ..acc.model, enemies: prune_dead_enemies(update_enemy(acc.model.enemies, e1)), tactics: t1, score: sc }, notes: List.append(acc.notes, note) }
            }
        }
    })
    next_bastion = match Bastion.play(after_flood.model.bastion, Bastion.Order.Wait) {
        Ok(bs) => bs
        Err(_) => after_flood.model.bastion
    }
    m_turn = {
        ..after_flood.model,
        bastion: next_bastion,
        turn: after_flood.model.turn + 1,
        total_turns: after_flood.model.total_turns + 1,
    }
    # Escalation: from the breach turn, flood pressure drains 1 Grid Power
    # per end-turn while enemies remain. A sector already emptied by the
    # flood surge still clears; breach never steals a finished clear.
    breaching = m_turn.turn >= breach_turn(m_turn.sector) and !List.is_empty(m_turn.enemies)
    m1 =
        if breaching {
            { ..m_turn, grid_power: RocNum.sub_floor(m_turn.grid_power, 1), last_cause: "lock_breach" }
        } else {
            m_turn
        }
    notes =
        if breaching {
            List.append(after_flood.notes, "LOCK BREACH! Flood pressure -1 Grid Power")
        } else {
            after_flood.notes
        }
    summary = if List.is_empty(notes) {
        "Enemy phase quiet. Grid held!"
    } else {
        Str.join_with(notes, " | ")
    }
    # 3. Check Defeat / Sector Clear / Continue.
    if m1.grid_power == 0 {
        cause = if m1.last_cause == "" { "grid_collapse" } else { m1.last_cause }
        finalize_loss(m1, cause, "GRID COLLAPSED! ${summary}")
    } else if List.is_empty(living_mechs(m1.mechs)) {
        finalize_loss(m1, "squad_wiped", "SQUAD DESTROYED! ${summary}")
    } else if List.is_empty(m1.enemies) {
        handle_sector_cleared(m1, summary)
    } else {
        refreshed_mechs = List.map(m1.mechs, |u| { ..u, moved: Bool.False, acted: Bool.False, braced: Bool.False })
        refreshed_enemies = List.map(m1.enemies, |e| orient_enemy_intent(e, m1.tiles, refreshed_mechs))
        m2 = ensure_selected({
            ..m1,
            mechs: refreshed_mechs,
            enemies: refreshed_enemies,
            notice: "Turn ${m1.turn.to_str()}: ${summary}",
        })
        { ..m2, undo: save_backup(m2) }
    }
}

enemy_cause_label : EnemyKind -> Str
enemy_cause_label = |kind| match kind {
    Raider => "raider_strike"
    Spitter => "spitter_acid"
    Brute => "brute_slam"
    Dreadnought => "dreadnought_siege"
}

## If the selected mech is dead, hand selection to the first living mech
## so the next command does not dead-end on a wreck.
ensure_selected : Model -> Model
ensure_selected = |m| {
    selected_alive = match find_mech(m.mechs, m.selected) {
        Ok(u) => u.hp > 0
        Err(_) => Bool.False
    }
    if selected_alive {
        m
    } else {
        match List.get(living_mechs(m.mechs), 0) {
            Ok(u) => { ..m, selected: u.id }
            Err(_) => m
        }
    }
}

## Resolve terminal states the moment a player action creates them, not
## only at end-turn: pushing an enemy through a building at Grid Power 1
## collapses the grid now (it cannot be sealed back above 0 afterwards),
## and a pyrrhic clear at Grid Power 0 is a loss, not a win.
check_immediate_clear : Model, Str -> Model
check_immediate_clear = |m, base_msg|
    if m.phase != "in_progress" {
        { ..m, notice: base_msg }
    } else if m.grid_power == 0 {
        finalize_loss(m, "grid_collapse", "GRID COLLAPSED! ${base_msg}")
    } else if List.is_empty(living_mechs(m.mechs)) {
        finalize_loss(m, "squad_wiped", "SQUAD DESTROYED! ${base_msg}")
    } else if List.is_empty(m.enemies) {
        handle_sector_cleared(m, base_msg)
    } else {
        { ..ensure_selected(m), notice: base_msg }
    }

## Append the points a fire/push just earned to its notice, so scoring
## feedback is visible without opening records. Clear/win notices already
## carry their bonus, so they are left alone.
with_score_note : Model, U64 -> Model
with_score_note = |m, before|
    if m.phase == "in_progress" and m.score > before {
        { ..m, notice: "${m.notice} (+${(m.score - before).to_str()} pts)" }
    } else {
        m
    }

count_structures : List(TileKind) -> U64
count_structures = |tiles|
    List.fold(tiles, 0, |acc, t| if is_structure(t) { acc + 1 } else { acc })

handle_sector_cleared : Model, Str -> Model
handle_sector_cleared = |m, summary| {
    saved = count_structures(m.tiles)
    speed_bonus = RocNum.sub_floor(par_turns(m.sector), m.turn) * 10
    bonus_raw = 100 + m.grid_power * 20 + saved * 15 + speed_bonus + m.ascension * 50
    bonus = RocNum.sub_floor(bonus_raw, m.relief * 25)
    speed_note = if speed_bonus > 0 { " (incl +${speed_bonus.to_str()} speed bonus)" } else { "" }
    new_score = sat_add(m.score, bonus)
    eff = if new_score > m.debt { new_score - m.debt } else { 0 }
    new_best = if eff > m.best_score { eff } else { m.best_score }
    bit = sector_bit(m.sector)
    claimed1 = U64.bitwise_or(m.claimed, bit)
    t1 = { ..m.tactics, buildings_saved: m.tactics.buildings_saved + saved }
    if m.sector >= total_sectors {
        reward =
            if has_claimed(m.claimed, bit) {
                0
            } else {
                match Progression.compute_meta_reward(m.sector, 0, Bool.True) {
                    Ok(r) => r
                    Err(_) => 50
                }
            }
        p1 = Progression.earn_currency(Progression.advance_ascension(m.profile, 0), reward)
        res = RunHistory.record(m.ledger, {
            player_id: "p1",
            seed: m.seed,
            depth_reached: m.sector,
            score: eff,
            duration_ticks: m.total_turns,
            death_cause: "",
            death_position: { floor: m.sector, x: 0, y: 0 },
            loadout: active_loadout(m.profile),
            outcome: Cleared,
        })
        {
            ..m,
            phase: "won",
            score: new_score,
            best_score: new_best,
            tactics: t1,
            profile: p1,
            ledger: res.ledger,
            recorded: Bool.True,
            claimed: claimed1,
            undo: empty_backup,
            notice: "VICTORY! All ${total_sectors.to_str()} sectors defended! +${bonus.to_str()} pts${speed_note}, +${reward.to_str()} shards. Final score ${eff.to_str()} (raw ${new_score.to_str()} - debt ${m.debt.to_str()}) - Grade ${grade_for(eff)}. Type 'next' for Ascension ${(m.ascension + 1).to_str()} (enemies +${(m.ascension + 1).to_str()} HP) or 'retry' to rerun this level. (${summary})",
        }
    } else {
        reward =
            if has_claimed(m.claimed, bit) {
                0
            } else {
                match Progression.compute_meta_reward(m.sector, 0, Bool.False) {
                    Ok(r) => r
                    Err(_) => 10
                }
            }
        p1 = Progression.earn_currency(m.profile, reward)
        {
            ..m,
            claimed: claimed1,
            phase: "sector_cleared",
            score: new_score,
            best_score: new_best,
            tactics: t1,
            profile: p1,
            undo: empty_backup,
            notice: "SECTOR ${m.sector.to_str()} CLEARED! +${bonus.to_str()} pts${speed_note}, +${reward.to_str()} shards${if reward == 0 { " (already claimed this cycle)" } else { "" }}. Type 'next' for Sector ${(m.sector + 1).to_str()}.",
        }
    }
}

finalize_loss : Model, Str, Str -> Model
finalize_loss = |m, cause, msg| {
    loss_bit = sector_bit(m.sector) * 16
    # No consolation shards for a turn-0 forfeit, and only once per
    # sector per cycle: deliberate losses cannot farm perks.
    reward =
        if m.total_turns == 0 or has_claimed(m.claimed, loss_bit) {
            0
        } else {
            match Progression.compute_meta_reward(m.sector, 0, Bool.False) {
                Ok(r) => r
                Err(_) => 10
            }
        }
    p1 = Progression.earn_currency(m.profile, reward)
    eff = effective_score(m)
    new_best = if eff > m.best_score { eff } else { m.best_score }
    relief_next = if m.relief < 3 { m.relief + 1 } else { 3 }
    res = RunHistory.record(m.ledger, {
        player_id: "p1",
        seed: m.seed,
        depth_reached: m.sector,
            score: eff,
            duration_ticks: m.total_turns,
        death_cause: cause,
        death_position: { floor: m.sector, x: m.last_pos.x, y: m.last_pos.y },
        loadout: active_loadout(m.profile),
        outcome: Failed,
    })
    {
        ..m,
        phase: "lost",
        best_score: new_best,
        profile: p1,
        ledger: res.ledger,
        last_cause: cause,
        recorded: Bool.True,
        claimed: U64.bitwise_or(m.claimed, loss_bit),
        undo: empty_backup,
        notice: "${msg} +${reward.to_str()} shards. Final score ${eff.to_str()} (raw ${m.score.to_str()} - debt ${m.debt.to_str()}, Best ${new_best.to_str()}). Type 'next' or 'retry' to redeploy with Relief ${relief_next.to_str()} (enemies -${relief_next.to_str()} HP, +${relief_next.to_str()} Grid, clear bonus -${(relief_next * 25).to_str()}/sector; ghost kept), or 'history'.",
    }
}

active_loadout : Progression.Profile -> List(Str)
active_loadout = |profile| List.concat(["vanguard", "rammer", "mortar"], profile.unlocked_perks)

# ---------------------------------------------------------------------------
# Command Parsing & Execution
# ---------------------------------------------------------------------------

tokenize : Str -> List(Str)
tokenize = |raw| {
    # Tabs are word separators too, so a pasted "move\t1\t2" parses the
    # same as the spaced form instead of one unknown mega-token.
    spaced = match Str.from_utf8(List.map(Str.to_utf8(raw), |b| if b == 9 { 32 } else { b })) {
        Ok(out) => out
        Err(_) => raw
    }
    spaced
    |> Str.trim()
    |> Str.split_on(" ")
    |> List.keep_if(|tok| tok != "")
    |> List.map(to_lower_ascii)
}

to_lower_ascii : Str -> Str
to_lower_ascii = |s| {
    bytes = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(out) => out
        Err(_) => s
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
id_cohort_base_update = |m, _seat, raw| {
    tokens = tokenize(raw)
    if List.is_empty(tokens) {
        { ..m, notice: "ERROR: No command given. Type 'help' for commands, or tap a [button]." }
    } else {
        canon = canonical_cmd(tokens)
        cmd = List.get(tokens, 0) ?? ""
        next = apply_tokens(m, tokens)
        # Junk / soft no-ops (unknown words, extra words, illegal or
        # already-done actions) are ERRORs with zero state change: the
        # tape, snapshot, inspect overlay and every gameplay field stay
        # byte-identical; only the notice explains the rejection.
        # Informational overlays and a successful hint/route are exempt.
        informational =
            cmd == "help" or cmd == "[help]" or cmd == "legend" or cmd == "[legend]" or
                cmd == "history" or cmd == "[history]" or cmd == "graph" or cmd == "[graph]" or
                ((cmd == "back" or cmd == "[back]" or cmd == "close" or cmd == "[close]" or
                    cmd == "play" or cmd == "[play]") and m.inspect != "") or
                ((cmd == "hint" or cmd == "[hint]" or cmd == "route" or cmd == "[route]") and
                    !Str.contains(next.notice, "No hints left"))
        unchanged = model_eq({ ..next, notice: m.notice, inspect: m.inspect, tape: m.tape }, m)
        if unchanged and !informational {
            {
                ..m,
                notice: if Str.starts_with(next.notice, "ERROR:") {
                    next.notice
                } else {
                    "ERROR: ${next.notice}"
                },
            }
        } else {
            { ..next, tape: append_tape(m.tape, canon) }
        }
    }
}

## Canonical tape form of a parsed command: aliases that mean the same
## thing record identically, so [fire-east], fire-east, FIRE E and
## fire east are one tape entry. Junk/unknown commands are ERRORs and
## are not taped at all (zero state change).
canonical_cmd : List(Str) -> Str
canonical_cmd = |tokens| {
    cmd = List.get(tokens, 0) ?? ""
    arg1 = List.get(tokens, 1) ?? ""
    arg2 = List.get(tokens, 2) ?? ""
    argc = RocNum.sub_floor(List.len(tokens), 1)
    dir_word = |raw|
        match parse_dir(raw) {
            Ok(dir) => dir_label(dir)
            Err(_) => raw
        }
    match cmd {
        "1" | "[1]" => "select 1"
        "2" | "[2]" => "select 2"
        "3" | "[3]" => "select 3"
        "select" => if argc == 1 { "select ${arg1}" } else { Str.join_with(tokens, " ") }
        "fire" => if argc == 1 { "fire ${dir_word(arg1)}" } else { Str.join_with(tokens, " ") }
        "push" => if argc == 1 { "push ${dir_word(arg1)}" } else { Str.join_with(tokens, " ") }
        "[fire-north]" => "fire north"
        "[fire-east]" => "fire east"
        "[fire-south]" => "fire south"
        "[fire-west]" => "fire west"
        "fire-north" => "fire north"
        "fire-east" => "fire east"
        "fire-south" => "fire south"
        "fire-west" => "fire west"
        "[push-north]" => "push north"
        "[push-east]" => "push east"
        "[push-south]" => "push south"
        "[push-west]" => "push west"
        "push-north" => "push north"
        "push-east" => "push east"
        "push-south" => "push south"
        "push-west" => "push west"
        "[move-north]" => "move-north"
        "[move-east]" => "move-east"
        "[move-south]" => "move-south"
        "[move-west]" => "move-west"
        "[wait]" => "wait"
        "[seal]" => "seal"
        "[hint]" => "hint"
        "[route]" => "route"
        "[end]" => "end"
        "[undo]" => "undo"
        "[next]" => "next"
        "[quit]" => "quit"
        "[reset]" => "reset"
        "[retry]" => "retry"
        "[help]" => "help"
        "[legend]" => "legend"
        "[history]" => "history"
        "[graph]" => "graph"
        "[back]" | "close" | "[close]" | "play" | "[play]" => "back"
        "seed" =>
            if argc == 1 {
                match U64.from_str(arg1) {
                    Ok(n) => "seed ${n.to_str()}"
                    Err(_) => "seed ${arg1}"
                }
            } else {
                Str.join_with(tokens, " ")
            }
        "unlock" =>
            if argc == 2 and arg1 == "perk" { "unlock ${arg2}" } else { Str.join_with(tokens, " ") }
        _ => Str.join_with(tokens, " ")
    }
}

bastion_eq : Bastion.State, Bastion.State -> Bool
bastion_eq = |a, b|
    mission_label(a.mission) == mission_label(b.mission) and
        a.cell == b.cell and a.turn == b.turn and
        a.first == b.first and a.second == b.second

model_eq : Model, Model -> Bool
model_eq = |a, b|
    a.seed == b.seed and a.tape_seed == b.tape_seed and a.sector == b.sector and a.wave == b.wave and
        a.turn == b.turn and a.total_turns == b.total_turns and
        a.phase == b.phase and a.grid_power == b.grid_power and
        a.max_grid_power == b.max_grid_power and a.score == b.score and
        a.best_score == b.best_score and a.tiles == b.tiles and
        a.mechs == b.mechs and a.enemies == b.enemies and
        a.selected == b.selected and a.next_enemy_id == b.next_enemy_id and
        bastion_eq(a.bastion, b.bastion) and a.tactics == b.tactics and
        a.undo.available == b.undo.available and
        a.ledger == b.ledger and a.profile == b.profile and
        a.inspect == b.inspect and a.notice == b.notice and
        a.last_cause == b.last_cause and a.last_pos == b.last_pos and
        a.recorded == b.recorded and a.tape == b.tape and
        a.hints_left == b.hints_left and a.ascension == b.ascension and
        a.debt == b.debt and a.relief == b.relief and a.claimed == b.claimed

stdio_update : Model, Str -> Model
stdio_update = |m, raw| {
    norm = Str.join_with(tokenize(raw), " ")
    if norm == "records" {
        { ..m, inspect: "records" }
    } else {
        cleared = if m.inspect == "records" { { ..m, inspect: "" } } else { m }
        update(cleared, 1, raw)
    }
}

stdio_view : Model -> Str
stdio_view = |m|
    if m.inspect == "records" { records(m) } else { view(m) }

## How many argument words each command takes. Extra words are rejected
## with a usage notice instead of being silently ignored, so a stray
## "reset junk" / "end junk" / "retry junk" can never wipe or advance a
## run the player did not mean to touch. Unknown commands return a large
## allowance so they keep their dedicated unknown-command notice.
allowed_args : Str -> U64
allowed_args = |cmd|
    match cmd {
        "select" | "seed" | "fire" | "push" => 1
        "move" | "unlock" => 2
        "help" | "[help]" | "legend" | "[legend]" | "history" | "[history]" |
        "graph" | "[graph]" | "back" | "[back]" | "close" | "[close]" |
        "play" | "[play]" | "reset" | "retry" | "[retry]" | "hint" | "[hint]" |
        "route" | "[route]" | "next" | "[next]" | "undo" | "[undo]" |
        "1" | "[1]" | "2" | "[2]" | "3" | "[3]" |
        "move-north" | "[move-north]" | "move-east" | "[move-east]" |
        "move-south" | "[move-south]" | "move-west" | "[move-west]" |
        "fire-north" | "[fire-north]" | "fire-east" | "[fire-east]" |
        "fire-south" | "[fire-south]" | "fire-west" | "[fire-west]" |
        "push-north" | "[push-north]" | "push-east" | "[push-east]" |
        "push-south" | "[push-south]" | "push-west" | "[push-west]" |
        "wait" | "[wait]" | "seal" | "[seal]" | "end" | "[end]" |
        "quit" | "[quit]" | "[reset]" => 0
        _ => 99
    }

usage_for : Str -> Str
usage_for = |cmd|
    match cmd {
        "select" => "select <1|2|3>"
        "seed" => "seed <0-999999>"
        "fire" => "fire <north|east|south|west>"
        "push" => "push <north|east|south|west>"
        "move" => "move <x> <y>"
        "unlock" => "unlock <armor|boost|railgun|capacitor>"
        _ => cmd
    }

apply_tokens : Model, List(Str) -> Model
apply_tokens = |m, tokens| {
    cmd = List.get(tokens, 0) ?? ""
    arg1 = List.get(tokens, 1) ?? ""
    arg2 = List.get(tokens, 2) ?? ""
    argc = RocNum.sub_floor(List.len(tokens), 1)
    if argc > allowed_args(cmd) {
        { ..m, inspect: "", notice: "Too many words for '${cmd}' - nothing done. Usage: ${usage_for(cmd)}" }
    } else {
    # Every declared button label parses verbatim here (the deck sends the
    # bracketed label, the Quake terminal accepts the same text typed), and
    # the un-bracketed hyphen forms are accepted too. Legacy commands above
    # the directional aliases are unchanged.
    match cmd {
        "help" | "[help]" => { ..m, inspect: if m.inspect == "help" { "" } else { "help" } }
        "legend" | "[legend]" => { ..m, inspect: if m.inspect == "legend" { "" } else { "legend" } }
        "history" | "[history]" => { ..m, inspect: if m.inspect == "history" { "" } else { "history" } }
        "graph" | "[graph]" => { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } }
        "back" | "[back]" | "close" | "[close]" | "play" | "[play]" => { ..m, inspect: "" }
        "reset" | "[reset]" => cmd_reset(m)
        "quit" | "[quit]" => cmd_quit(m)
        "seed" => cmd_seed(m, arg1)
        "retry" | "[retry]" => cmd_retry(m)
        "unlock" => cmd_unlock(m, arg1, arg2)
        "hint" | "[hint]" => cmd_hint(m)
        "route" | "[route]" => cmd_route(m)
        "next" | "[next]" => cmd_next(m)
        "undo" | "[undo]" => cmd_undo(m)
        "select" => cmd_select(m, arg1)
        "1" | "[1]" => cmd_select(m, "1")
        "2" | "[2]" => cmd_select(m, "2")
        "3" | "[3]" => cmd_select(m, "3")
        "move" => cmd_move(m, arg1, arg2)
        "move-north" | "[move-north]" => cmd_move_dir(m, North)
        "move-east" | "[move-east]" => cmd_move_dir(m, East)
        "move-south" | "[move-south]" => cmd_move_dir(m, South)
        "move-west" | "[move-west]" => cmd_move_dir(m, West)
        "fire" => cmd_fire(m, arg1)
        "fire-north" | "[fire-north]" => cmd_fire(m, "north")
        "fire-east" | "[fire-east]" => cmd_fire(m, "east")
        "fire-south" | "[fire-south]" => cmd_fire(m, "south")
        "fire-west" | "[fire-west]" => cmd_fire(m, "west")
        "push" => cmd_push(m, arg1)
        "push-north" | "[push-north]" => cmd_push(m, "north")
        "push-east" | "[push-east]" => cmd_push(m, "east")
        "push-south" | "[push-south]" => cmd_push(m, "south")
        "push-west" | "[push-west]" => cmd_push(m, "west")
        "wait" | "[wait]" => cmd_wait(m)
        "seal" | "[seal]" => cmd_seal(m)
        "end" | "[end]" => cmd_end(m)
        _ => { ..m, inspect: "", notice: "Unknown command '${cmd}'. Type 'help' for commands." }
    }
    }
}

## Leaving a live run unfinished (retry / seed jump) logs it as
## Abandoned exactly once, so escaping a doomed sector cannot dodge
## the ledger (or farm a fresh sector-clear reward unrecorded).
record_abandoned : Model -> RunHistory.Ledger
record_abandoned = |m|
    if m.phase == "in_progress" and !m.recorded and m.total_turns > 0 {
        RunHistory.record(m.ledger, {
            player_id: "p1",
            seed: m.seed,
            depth_reached: m.sector,
            score: effective_score(m),
            duration_ticks: m.total_turns,
            death_cause: "abandoned",
            death_position: { floor: m.sector, x: m.last_pos.x, y: m.last_pos.y },
            loadout: active_loadout(m.profile),
            outcome: Abandoned,
        }).ledger
    } else {
        m.ledger
    }

cmd_seed : Model, Str -> Model
cmd_seed = |m, arg1|
    match U64.from_str(arg1) {
        Ok(n) =>
            if n >= 1000000 {
                { ..m, inspect: "", notice: "Seed must be 0-999999 (got ${n.to_str()}); nothing changed." }
            } else {
                eff = effective_score(m)
                best1 = if eff > m.best_score { eff } else { m.best_score }
                fresh0 = carry_meta(start_sector(n, 1, record_abandoned(m), m.profile, 0, best1, 0, m.tape, 0), m.debt, 0, m.claimed)
                fresh = { ..fresh0, tape_seed: m.tape_seed }
                { ..fresh, notice: "Seed ${n.to_str()}: Sector 1/4 ${sector_name(1)}. History, unlocks, debt (${m.debt.to_str()}) & shard claims preserved; ascension and relief reset." }
            }
        Err(_) => { ..m, inspect: "", notice: "Usage: seed <0-999999>" }
    }

cmd_retry : Model -> Model
cmd_retry = |m| {
    ledger1 = record_abandoned(m)
    eff = effective_score(m)
    best1 = if eff > m.best_score { eff } else { m.best_score }
    # Relief eases only after a recorded loss/forfeit; retrying a live
    # run (logged Abandoned) never buys an easier board.
    relief1 =
        if m.phase == "lost" and m.relief < 3 {
            m.relief + 1
        } else {
            m.relief
        }
    fresh0 = carry_meta(start_sector(m.seed, 1, ledger1, m.profile, 0, best1, 0, m.tape, m.ascension), m.debt, relief1, m.claimed)
    fresh = { ..fresh0, tape_seed: m.tape_seed }
    { ..fresh, notice: "New run started on seed ${fresh.seed.to_str()}${if relief1 > 0 { " with Relief ${relief1.to_str()} (enemies -${relief1.to_str()} HP, +${relief1.to_str()} Grid)" } else { "" }}. History, unlocks, debt (${m.debt.to_str()}) & shard claims preserved." }
}

## Reset is a redeploy, not an amnesty: ledger, profile, best, debt,
## relief, shard claims and ascension all survive, and abandoning a
## live run is recorded. There is no way to reset away priced help.
cmd_reset : Model -> Model
cmd_reset = |m| {
    eff = effective_score(m)
    best1 = if eff > m.best_score { eff } else { m.best_score }
    fresh0 = carry_meta(start_sector(m.seed, 1, record_abandoned(m), m.profile, 0, best1, 0, m.tape, m.ascension), m.debt, m.relief, m.claimed)
    fresh = { ..fresh0, tape_seed: m.tape_seed }
    { ..fresh, notice: "Reset to Sector 1/4 on seed ${m.seed.to_str()}. History, unlocks, debt (${m.debt.to_str()}), relief (${m.relief.to_str()}) & shard claims preserved." }
}

## Quit is a forfeit: a recorded loss (ghost kept, relief earned for
## the redeploy), never a silent escape from a doomed sector.
cmd_quit : Model -> Model
cmd_quit = |m|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase} - nothing to forfeit. Use 'next' or 'retry'." }
    } else {
        finalize_loss({ ..m, inspect: "" }, "forfeit", "FORFEIT! Squad recalled from Sector ${m.sector.to_str()}.")
    }

cmd_unlock : Model, Str, Str -> Model
cmd_unlock = |m, arg1, arg2| {
    perk_id = if arg1 == "perk" and arg2 != "" { arg2 } else { arg1 }
    match find_perk(perk_id) {
        Err(_) => { ..m, notice: "Unknown perk '${perk_id}'. Choices: armor(20) boost(25) railgun(30) capacitor(35)" }
        Ok(def) =>
            match Progression.purchase_unlock(m.profile, { id: def.id, kind: Perk, cost: def.cost }) {
                Err(AlreadyUnlocked) => { ..m, notice: "Perk '${def.id}' is already unlocked." }
                Err(InsufficientCurrency) => { ..m, notice: "Need ${def.cost.to_str()} shards for '${def.id}' (have ${m.profile.currency.to_str()})." }
                Err(EmptyUnlockId) => { ..m, notice: "Specify a perk id." }
                Ok(p1) => {
                    # Apply immediately only before the squad has done
                    # anything this run: rebuilding the squad after mechs
                    # have moved/acted/taken damage would refund their
                    # actions and heal them mid-turn. A later purchase
                    # applies from the next sector (fresh squad there).
                    untouched = !List.any(m.mechs, |u| u.moved or u.acted or u.hp != u.max_hp)
                    apply_now = m.sector == 1 and m.turn == 0 and m.phase == "in_progress" and untouched
                    mechs1 = if apply_now { make_squad(p1) } else { m.mechs }
                    max_gp1 = calc_max_grid(p1)
                    # Capacitor grants its +1 Grid Power, never a refill
                    # of damage already taken.
                    gp1 = if apply_now and def.id == "capacitor" and m.grid_power < max_gp1 { m.grid_power + 1 } else { m.grid_power }
                    next_m = {
                        ..m,
                        profile: p1,
                        mechs: mechs1,
                        grid_power: gp1,
                        max_grid_power: max_gp1,
                        notice: "Unlocked '${def.id}' (${def.desc})!${if apply_now { "" } else { " Applies from the next sector." }} Shards left: ${p1.currency.to_str()}.",
                    }
                    if apply_now { { ..next_m, undo: save_backup(next_m) } } else { next_m }
                }
            }
    }
}

find_perk : Str -> Try(PerkDef, [NotFound])
find_perk = |id|
    List.fold(perk_catalog, Err(NotFound), |acc, p| if p.id == id { Ok(p) } else { acc })

## Tactical hint: a killing shot if one exists, else a hazard push, else
## a ready seal, else the clock/pressure situation. Purely a notice; the
## command tape records "hint" and replay recomputes the same text.
hint_shot : Model -> Str
hint_shot = |m|
    List.fold(m.mechs, "", |acc, u|
        if acc != "" or u.hp == 0 or u.acted {
            acc
        } else {
            List.fold([North, East, South, West], acc, |acc2, dir|
                if acc2 != "" {
                    acc2
                } else {
                    d = dir_delta(dir)
                    range = if u.kind == Mortar { 5 } else { 4 }
                    match find_ray_enemy(u.x + d.dx, u.y + d.dy, d.dx, d.dy, range, u.kind == Mortar, m.tiles, m.enemies) {
                        Err(_) => acc2
                        Ok(e) =>
                            if e.hp <= u.dmg {
                                "Hint: ${u.name} has a killing line on ${e.name} - check its row and column before firing."
                            } else {
                                acc2
                            }
                    }
                }
            )
        }
    )

hint_push : Model -> Str
hint_push = |m|
    List.fold(m.mechs, "", |acc, u|
        if acc != "" or u.hp == 0 or u.acted {
            acc
        } else {
            List.fold([North, East, South, West], acc, |acc2, dir|
                if acc2 != "" {
                    acc2
                } else {
                    d = dir_delta(dir)
                    match find_ray_enemy(u.x + d.dx, u.y + d.dy, d.dx, d.dy, 4, u.kind == Mortar, m.tiles, m.enemies) {
                        Err(_) => acc2
                        Ok(e) => {
                            nx = e.x + d.dx
                            ny = e.y + d.dy
                            dest = tile_at(m.tiles, nx, ny)
                            if !in_bounds(nx, ny) or dest == Flood or dest == Chasm or dest == Wall {
                                "Hint: ${u.name} can shove ${e.name} toward a hazard or wall - check its row and column."
                            } else {
                                acc2
                            }
                        }
                    }
                }
            )
        }
    )

cmd_hint : Model -> Model
cmd_hint = |m| {
    # Hints are a per-sector budget (3), not a free oracle: undo does
    # not refund them (hints_left is not in the turn backup), and the
    # button row drops [hint]/[route] when the budget is spent.
    # Navigation hints on a finished sector are free.
    if m.phase == "in_progress" and m.hints_left == 0 {
        { ..m, inspect: "", notice: "No hints left this sector (3 per sector). Push enemies into ~ flood / ^ chasm, seal valves +, and watch the DANGER line." }
    } else {
    shot = hint_shot(m)
    push = hint_push(m)
    seal_ready = List.any(m.mechs, |u| u.hp > 0 and !u.acted and is_valve_tile(m, u.x, u.y))
    all_acted = !List.any(living_mechs(m.mechs), |u| !u.acted)
    text =
        if m.phase == "sector_cleared" {
            "Hint: sector clear - 'next' advances to Sector ${(m.sector + 1).to_str()}, 'retry' starts over."
        } else if m.phase == "won" {
            "Hint: campaign won with ${m.score.to_str()} pts (Grade ${grade_for(m.score)}). 'next' starts Ascension ${(m.ascension + 1).to_str()} (enemies +${(m.ascension + 1).to_str()} HP, +50 pts/sector clear), 'retry' reruns this level, 'seed <N>' changes the board."
        } else if m.phase == "lost" {
            "Hint: run lost in Sector ${m.sector.to_str()}. 'next' rematches this seed (death ghost stays on the grid); 'retry' is the same redeploy."
        } else if shot != "" {
            shot
        } else if push != "" {
            push
        } else if seal_ready {
            "Hint: a mech is standing on a valve + - 'seal' for +50 pts and +1 Grid Power."
        } else if all_acted {
            "Hint: every mech has acted - 'end' resolves the telegraphed intents. Check the DANGER line first."
        } else if m.grid_power <= 2 {
            "Hint: Grid Power is critical - seal a valve (+1 Grid) or redirect every intent aimed at a building/core. 'route' shows the lock path."
        } else if m.turn + 2 >= breach_turn(m.sector) {
            "Hint: LOCK BREACH starts at turn ${breach_turn(m.sector).to_str()} (-1 Grid per end-turn). Finish Sector ${m.sector.to_str()} now - push enemies into ~ flood or ^ chasm."
        } else {
            "Hint: push enemies into ~ flood / ^ chasm or off their intent line; Mortar arcs over buildings. 'route' shows the flood-lock path, 'legend' the symbols."
        }
    spent = if m.phase == "in_progress" { RocNum.sub_floor(m.hints_left, 1) } else { m.hints_left }
    debt1 = if m.phase == "in_progress" { m.debt + hint_debt } else { m.debt }
    suffix = if m.phase == "in_progress" { " (${spent.to_str()} hint(s) left this sector, +${hint_debt.to_str()} debt = ${debt1.to_str()})" } else { "" }
    { ..m, inspect: "", hints_left: spent, debt: debt1, notice: "${text}${suffix}" }
    }
}

## Directional move for the button deck: advance up to move_range tiles in
## one direction, stopping before walls, structures, and units. Typed
## "move <x> <y>" keeps its exact legacy behaviour.
move_dest : Model, Mech, Dir, I64, I64, U64 -> { x : I64, y : I64 }
move_dest = |m, u, dir, x, y, remaining|
    if remaining == 0 {
        { x, y }
    } else {
        d = dir_delta(dir)
        nx = x + d.dx
        ny = y + d.dy
        blocked_mech = match mech_at(m.mechs, nx, ny) {
            Ok(other) => other.id != u.id
            Err(_) => Bool.False
        }
        blocked_enemy = match enemy_at(m.enemies, nx, ny) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        if !in_bounds(nx, ny) or !is_walkable_tile(tile_at(m.tiles, nx, ny)) or blocked_mech or blocked_enemy {
            { x, y }
        } else {
            move_dest(m, u, dir, nx, ny, remaining - 1)
        }
    }

cmd_move_dir : Model, Dir -> Model
cmd_move_dir = |m, dir|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase}. Use 'next' or 'retry'." }
    } else {
        match find_mech(m.mechs, m.selected) {
            Err(_) => { ..m, inspect: "", notice: "No mech selected." }
            Ok(u) => {
                dest = move_dest(m, u, dir, u.x, u.y, u.move_range)
                if dest.x == u.x and dest.y == u.y {
                    { ..m, inspect: "", notice: "${u.name} cannot move ${dir_label(dir)} - blocked." }
                } else {
                    cmd_move(m, I64.to_str(dest.x), I64.to_str(dest.y))
                }
            }
        }
    }

cmd_route : Model -> Model
cmd_route = |m| {
    if m.phase == "in_progress" and m.hints_left == 0 {
        { ..m, inspect: "", notice: "No hints left this sector (3 per sector, shared with 'hint') - the lock route solver is offline until the next sector." }
    } else {
    text = match Bastion.route(m.bastion) {
        Ok(orders) => {
            if List.is_empty(orders) {
                "Lock route: already evacuated!"
            } else {
                labels = List.map(orders, |o| match o {
                    Bastion.Order.Step(Bastion.Direction.North) => "north"
                    Bastion.Order.Step(Bastion.Direction.East) => "east"
                    Bastion.Order.Step(Bastion.Direction.South) => "south"
                    Bastion.Order.Step(Bastion.Direction.West) => "west"
                    Bastion.Order.Wait => "wait"
                    Bastion.Order.Seal => "seal"
                })
                first = List.get(labels, 0) ?? "wait"
                "Bastion.route: ${List.len(orders).to_str()} steps to evacuate; first step ${first} (full route withheld - priced hint, not an oracle)"
            }
        }
        Err(_) => "Bastion.route: no evacuation route within remaining lock turns."
    }
    spent = if m.phase == "in_progress" { RocNum.sub_floor(m.hints_left, 1) } else { m.hints_left }
    debt1 = if m.phase == "in_progress" { m.debt + hint_debt } else { m.debt }
    suffix = if m.phase == "in_progress" { " (${spent.to_str()} hint(s) left this sector, +${hint_debt.to_str()} debt = ${debt1.to_str()})" } else { "" }
    { ..m, inspect: "", hints_left: spent, debt: debt1, notice: "${text}${suffix}" }
    }
}

cmd_next : Model -> Model
cmd_next = |m|
    if m.phase == "sector_cleared" {
        if m.sector < total_sectors {
            next = carry_meta(start_sector(m.seed, m.sector + 1, m.ledger, m.profile, m.score, m.best_score, m.total_turns, m.tape, m.ascension), m.debt, m.relief, m.claimed)
            { ..next, tape_seed: m.tape_seed }
        } else {
            { ..m, inspect: "", notice: "Campaign already cleared! Type 'next' after victory for ascension, or 'retry'." }
        }
    } else if m.phase == "won" {
        # Escalation, not a dead end: same seed, one ascension level up
        # (every enemy +1 HP, +50 pts per sector clear), meta kept.
        level = m.ascension + 1
        # Win escalates: Ascension +1, relief wiped, shard claims
        # re-armed for the harder cycle; debt still survives.
        fresh0 = carry_meta(start_sector(m.seed, 1, m.ledger, m.profile, 0, m.best_score, 0, m.tape, level), m.debt, 0, 0)
        fresh = { ..fresh0, tape_seed: m.tape_seed }
        { ..fresh, notice: "ASCENSION ${level.to_str()}: Sector 1/4 ${sector_name(1)} on seed ${m.seed.to_str()} - every enemy +${level.to_str()} HP, sector clears +${(level * 50).to_str()} pts, relief reset. History, unlocks & debt (${m.debt.to_str()}) preserved." }
    } else if m.phase == "lost" {
        # Rematch: redeploy on the same seed/ascension, ghost kept.
        fresh = cmd_retry(m)
        { ..fresh, notice: "Rematch on seed ${m.seed.to_str()}${if m.ascension > 0 { " at Ascension ${m.ascension.to_str()}" } else { "" }} with Relief ${fresh.relief.to_str()} (enemies -${fresh.relief.to_str()} HP, +${fresh.relief.to_str()} Grid) - your death ghost stays on the grid. History, unlocks & debt (${m.debt.to_str()}) preserved." }
    } else {
        { ..m, inspect: "", notice: "Defeat all enemies in Sector ${m.sector.to_str()} first (${List.len(m.enemies).to_str()} left)." }
    }

turn_changed : Model -> Bool
turn_changed = |m| {
    b = m.undo
    b.available and
        (m.mechs != b.mechs or m.enemies != b.enemies or m.tiles != b.tiles or
            m.grid_power != b.grid_power or m.score != b.score or
            m.tactics != b.tactics or m.selected != b.selected or
            m.turn != b.turn or !bastion_eq(m.bastion, b.bastion))
}

cmd_undo : Model -> Model
cmd_undo = |m|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Cannot undo after sector ends." }
    } else if !m.undo.available {
        { ..m, inspect: "", notice: "No turn backup available to undo." }
    } else if !turn_changed(m) {
        { ..m, notice: "ERROR: Nothing to undo - this turn is still at its start (no debt charged)." }
    } else {
        b = m.undo
        {
            ..m,
            mechs: b.mechs,
            enemies: b.enemies,
            tiles: b.tiles,
            grid_power: b.grid_power,
            score: b.score,
            bastion: b.bastion,
            selected: b.selected,
            tactics: b.tactics,
            turn: b.turn,
            phase: b.phase,
            next_enemy_id: b.next_enemy_id,
            undo: empty_backup,
            debt: m.debt + undo_debt,
            inspect: "",
            notice: "Turn reset to start of Turn ${b.turn.to_str()} (+${undo_debt.to_str()} debt = ${(m.debt + undo_debt).to_str()}; hints and debt are not refunded).",
        }
    }

cmd_select : Model, Str -> Model
cmd_select = |m, arg1|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase} - no squad to select. Use 'next' or 'retry'." }
    } else {
    match U64.from_str(arg1) {
        Err(_) => { ..m, inspect: "", notice: "Usage: select <1|2|3>" }
        Ok(id) =>
            match find_mech(m.mechs, id) {
                Err(_) => { ..m, inspect: "", notice: "No mech #${id.to_str()} in squad (choose 1-3)." }
                Ok(u) =>
                    if u.hp == 0 {
                        { ..m, inspect: "", notice: "Mech #${id.to_str()} (${u.name}) is destroyed." }
                    } else {
                        { ..m, selected: id, inspect: "", notice: "Selected #${id.to_str()} ${u.name} at (${I64.to_str(u.x)},${I64.to_str(u.y)})." }
                    }
            }
    }
    }

cmd_move : Model, Str, Str -> Model
cmd_move = |m, ax, ay|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase}. Use 'next' or 'retry'." }
    } else {
        match (I64.from_str(ax), I64.from_str(ay)) {
            (Ok(tx), Ok(ty)) =>
                match find_mech(m.mechs, m.selected) {
                    Err(_) => { ..m, inspect: "", notice: "No mech selected." }
                    Ok(u) =>
                        if u.hp == 0 {
                            { ..m, inspect: "", notice: "${u.name} is destroyed." }
                        } else if tx == u.x and ty == u.y {
                            { ..m, inspect: "", notice: "${u.name} is already at (${I64.to_str(tx)},${I64.to_str(ty)}) - move not spent." }
                        } else if u.moved {
                            { ..m, inspect: "", notice: "${u.name} already moved this turn." }
                        } else if !in_bounds(tx, ty) {
                            { ..m, inspect: "", notice: "Out of bounds (0..5, 0..5)." }
                        } else if manhattan(u.x, u.y, tx, ty) > u.move_range {
                            { ..m, inspect: "", notice: "Too far! ${u.name} move range is ${u.move_range.to_str()}." }
                        } else if !is_walkable_tile(tile_at(m.tiles, tx, ty)) {
                            { ..m, inspect: "", notice: "Tile (${I64.to_str(tx)},${I64.to_str(ty)}) is blocked." }
                        } else {
                            occ_mech = match mech_at(m.mechs, tx, ty) {
                                Ok(other) => other.id != u.id
                                Err(_) => Bool.False
                            }
                            occ_enemy = match enemy_at(m.enemies, tx, ty) {
                                Ok(_) => Bool.True
                                Err(_) => Bool.False
                            }
                            if occ_mech or occ_enemy {
                                { ..m, inspect: "", notice: "Tile (${I64.to_str(tx)},${I64.to_str(ty)}) is occupied." }
                            } else {
                                u1 = { ..u, x: tx, y: ty, moved: Bool.True }
                                hazard_note = match tile_at(m.tiles, tx, ty) {
                                    Flood => " (standing in flood ~)"
                                    Chasm => " (hovering over chasm ^)"
                                    _ => ""
                                }
                                {
                                    ..m,
                                    mechs: update_mech(m.mechs, u1),
                                    inspect: "",
                                    notice: "${u.name} moved to (${I64.to_str(tx)},${I64.to_str(ty)})${hazard_note}.",
                                }
                            }
                        }
                }
            _ => { ..m, inspect: "", notice: "Usage: move <x> <y> (0..5)" }
        }
    }

cmd_fire : Model, Str -> Model
cmd_fire = |m, arg1|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase}. Use 'next' or 'retry'." }
    } else {
        match parse_dir(arg1) {
            Err(_) => { ..m, inspect: "", notice: "Usage: fire <north|east|south|west|n|e|s|w>" }
            Ok(dir) =>
                match find_mech(m.mechs, m.selected) {
                    Err(_) => { ..m, inspect: "", notice: "No mech selected." }
                    Ok(u) =>
                        if u.hp == 0 {
                            { ..m, inspect: "", notice: "${u.name} is destroyed." }
                        } else if u.acted {
                            { ..m, inspect: "", notice: "${u.name} already acted this turn." }
                        } else {
                            d = dir_delta(dir)
                            is_arc = u.kind == Mortar
                            range = match u.kind {
                                Vanguard => 5
                                Rammer => 4
                                Mortar => 5
                            }
                            u_done = { ..u, acted: Bool.True }
                            m_spent = {
                                ..m,
                                mechs: update_mech(m.mechs, u_done),
                                tactics: { ..m.tactics, shots_fired: m.tactics.shots_fired + 1 },
                                inspect: "",
                            }
                            match find_ray_enemy(u.x + d.dx, u.y + d.dy, d.dx, d.dy, range, is_arc, m.tiles, m.enemies) {
                                Err(_) => { ..m_spent, notice: "${u.name} fired ${dir_label(dir)} — no target hit." }
                                Ok(e) => {
                                    hurt = { ..e, hp: RocNum.sub_floor(e.hp, u.dmg) }
                                    killed = hurt.hp == 0
                                    t1 = {
                                        ..m_spent.tactics,
                                        enemies_defeated: m_spent.tactics.enemies_defeated + (if killed { 1 } else { 0 }),
                                    }
                                    sc = m_spent.score + (if killed { 25 } else { 5 })
                                    m_hit = {
                                        ..m_spent,
                                        enemies: prune_dead_enemies(update_enemy(m_spent.enemies, hurt)),
                                        tactics: t1,
                                        score: sc,
                                    }
                                    if killed {
                                        with_score_note(check_immediate_clear(m_hit, "${u.name} hit ${e.name} for ${u.dmg.to_str()} (DESTROYED!)."), m.score)
                                    } else {
                                        pushed = displace_enemy(m_hit, e.id, dir)
                                        with_score_note(check_immediate_clear(pushed.model, "${u.name} hit ${e.name} for ${u.dmg.to_str()}. ${pushed.msg}"), m.score)
                                    }
                                }
                            }
                        }
                }
        }
    }

cmd_push : Model, Str -> Model
cmd_push = |m, arg1|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase}. Use 'next' or 'retry'." }
    } else {
        match parse_dir(arg1) {
            Err(_) => { ..m, inspect: "", notice: "Usage: push <north|east|south|west|n|e|s|w>" }
            Ok(dir) =>
                match find_mech(m.mechs, m.selected) {
                    Err(_) => { ..m, inspect: "", notice: "No mech selected." }
                    Ok(u) =>
                        if u.hp == 0 {
                            { ..m, inspect: "", notice: "${u.name} is destroyed." }
                        } else if u.acted {
                            { ..m, inspect: "", notice: "${u.name} already acted this turn." }
                        } else {
                            d = dir_delta(dir)
                            u_done = { ..u, acted: Bool.True }
                            m_spent = {
                                ..m,
                                mechs: update_mech(m.mechs, u_done),
                                tactics: { ..m.tactics, pushes_used: m.tactics.pushes_used + 1 },
                                inspect: "",
                            }
                            is_arc = u.kind == Mortar
                            match find_ray_enemy(u.x + d.dx, u.y + d.dy, d.dx, d.dy, 4, is_arc, m.tiles, m.enemies) {
                                Err(_) => { ..m_spent, notice: "${u.name} pulsed ${dir_label(dir)} — no unit in range." }
                                Ok(e) => {
                                    pushed = displace_enemy(m_spent, e.id, dir)
                                    with_score_note(check_immediate_clear(pushed.model, pushed.msg), m.score)
                                }
                            }
                        }
                }
        }
    }

cmd_wait : Model -> Model
cmd_wait = |m|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase}. Use 'next' or 'retry'." }
    } else {
        match find_mech(m.mechs, m.selected) {
            Err(_) => { ..m, inspect: "", notice: "No mech selected." }
            Ok(u) =>
                if u.hp == 0 {
                    { ..m, inspect: "", notice: "${u.name} is destroyed." }
                } else if u.acted {
                    { ..m, inspect: "", notice: "${u.name} already acted this turn - cannot also brace." }
                } else {
                    u1 = { ..u, moved: Bool.True, acted: Bool.True, braced: Bool.True }
                    { ..m, mechs: update_mech(m.mechs, u1), inspect: "", notice: "${u.name} braced (-1 incoming dmg)." }
                }
        }
    }

cmd_seal : Model -> Model
cmd_seal = |m|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase}." }
    } else {
        match find_mech(m.mechs, m.selected) {
            Err(_) => { ..m, inspect: "", notice: "No mech selected." }
            Ok(u) =>
                if u.acted {
                    { ..m, inspect: "", notice: "${u.name} already acted this turn - cannot also seal." }
                } else {
                    match xy_to_bastion_cell(u.x, u.y) {
                        Err(_) => { ..m, inspect: "", notice: "Move into the 4x4 flood-lock (1..4, 1..4) onto a valve + to seal." }
                        Ok(cell) => {
                            moved_b = { ..m.bastion, cell }
                            match Bastion.play(moved_b, Bastion.Order.Seal) {
                                Err(_) => { ..m, inspect: "", notice: "No unsealed valve at (${I64.to_str(u.x)},${I64.to_str(u.y)})." }
                                Ok(next_b) => {
                                    gp1 = if m.grid_power < m.max_grid_power { m.grid_power + 1 } else { m.grid_power }
                                    u1 = { ..u, acted: Bool.True }
                                    {
                                        ..m,
                                        bastion: next_b,
                                        mechs: update_mech(m.mechs, u1),
                                        grid_power: gp1,
                                        score: m.score + 50,
                                        tactics: { ..m.tactics, valves_sealed: m.tactics.valves_sealed + 1 },
                                        inspect: "",
                                        notice: "Valve SEALED! +50 pts & Grid Power restored to ${gp1.to_str()}/${m.max_grid_power.to_str()}.",
                                    }
                                }
                            }
                        }
                    }
                }
        }
    }

cmd_end : Model -> Model
cmd_end = |m|
    if m.phase != "in_progress" {
        { ..m, inspect: "", notice: "Sector is ${m.phase}. Use 'next' or 'retry'." }
    } else {
        resolve_end_turn({ ..m, inspect: "" })
    }

# ---------------------------------------------------------------------------
# Snapshot / Restore (BT1:<replay-seed>:<escaped-command-tape>)
# ---------------------------------------------------------------------------

append_tape : Str, Str -> Str
append_tape = |tape, cmd| {
    enc = encode_cmd(cmd)
    if tape == "" { enc } else { "${tape};${enc}" }
}

encode_cmd : Str -> Str
encode_cmd = |cmd| {
    out = List.fold(Str.to_utf8(cmd), [], |acc, b|
        if b == 92 { List.concat(acc, [92, 92]) }
        else if b == 59 { List.concat(acc, [92, 115]) }
        else if b == 58 { List.concat(acc, [92, 107]) }
        else { List.append(acc, b) }
    )
    match Str.from_utf8(out) {
        Ok(s) => s
        Err(_) => ""
    }
}

decode_cmd : Str -> Try(Str, [BadEscape])
decode_cmd = |enc| {
    bytes = Str.to_utf8(enc)
    step = List.fold(bytes, { out: [], esc: Bool.False, ok: Bool.True }, |st, b|
        if !st.ok {
            st
        } else if st.esc {
            if b == 92 { { out: List.append(st.out, 92), esc: Bool.False, ok: Bool.True } }
            else if b == 115 { { out: List.append(st.out, 59), esc: Bool.False, ok: Bool.True } }
            else if b == 107 { { out: List.append(st.out, 58), esc: Bool.False, ok: Bool.True } }
            else { { ..st, esc: Bool.False, ok: Bool.False } }
        } else if b == 92 {
            { ..st, esc: Bool.True }
        } else {
            { ..st, out: List.append(st.out, b) }
        }
    )
    if !step.ok or step.esc {
        Err(BadEscape)
    } else {
        match Str.from_utf8(step.out) {
            Ok(s) => Ok(s)
            Err(_) => Err(BadEscape)
        }
    }
}

fnv1a_32_hex : Str -> Str
fnv1a_32_hex = |text| {
    hash = List.fold(Str.to_utf8(text), 2166136261.U64, |h, b| {
        x = U64.bitwise_xor(h, U8.to_u64(b))
        U64.bitwise_and(U64.times_wrap(x, 16777619.U64), 4294967295.U64)
    })
    digits = List.map([28.U8, 24, 20, 16, 12, 8, 4, 0], |shift| {
        nib = U64.to_u8_wrap(U64.bitwise_and(U64.shr_zf_wrap(hash, shift), 15.U64))
        if nib < 10 { 48 + nib } else { 87 + nib }
    })
    match Str.from_utf8(digits) {
        Ok(s) => s
        Err(_) => "00000000"
    }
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
    payload = "${m.tape_seed.to_str()}:${m.tape}"
    "BT1:${m.tape_seed.to_str()}:${fnv1a_32_hex(payload)}:${m.tape}"
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) < 14 or List.len(bytes) > max_snapshot_bytes {
        init(0)
    } else if !Str.starts_with(raw, "BT1:") {
        init(0)
    } else {
        rest = Str.drop_prefix(raw, "BT1:")
        parts = Str.split_on(rest, ":")
        if List.len(parts) != 3 {
            init(0)
        } else {
            seed_str = List.get(parts, 0) ?? ""
            chk_str = List.get(parts, 1) ?? ""
            tape_str = List.get(parts, 2) ?? ""
            if chk_str != fnv1a_32_hex("${seed_str}:${tape_str}") {
                init(0)
            } else {
                match U64.from_str(seed_str) {
                    Err(_) => init(0)
                    Ok(seed) =>
                        if seed.to_str() != seed_str or seed >= 1000000 {
                            init(0)
                        } else if tape_str == "" {
                            if snapshot(init(seed)) == raw { init(seed) } else { init(0) }
                        } else {
                            enc_cmds = Str.split_on(tape_str, ";")
                            has_control = List.any(Str.to_utf8(tape_str), |b| b < 32 or b == 127)
                            decoded = List.fold(enc_cmds, { cmds: [], ok: Bool.True }, |st, ec|
                                if !st.ok or ec == "" {
                                    { ..st, ok: Bool.False }
                                } else {
                                    match decode_cmd(ec) {
                                        Ok(c) => { cmds: List.append(st.cmds, c), ok: Bool.True }
                                        Err(_) => { ..st, ok: Bool.False }
                                    }
                                }
                            )
                            if !decoded.ok or has_control {
                                init(0)
                            } else {
                                # Replay is authoritative: the FNV is an
                                # integrity check, not a signature, so a
                                # hand-forged tape earns only what its
                                # commands actually earn when replayed
                                # (debt, shard claims and relief are all
                                # recomputed). Legacy alias tapes and
                                # tapes containing now-rejected junk
                                # replay to their canonical state.
                                List.fold(decoded.cmds, init(seed), |cur, cmd| update(cur, 1, cmd))
                            }
                        }
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# JSON & Graph Record Export
# ---------------------------------------------------------------------------

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b|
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
    )
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

triple_json : Str, Str, Str, Str -> Str
triple_json = |id, subj, pred, obj|
    "{\"id\":${json_quote(id)},\"subject\":${json_quote(subj)},\"predicate\":${json_quote(pred)},\"object\":${json_quote(obj)}}"

graph_triples_json_list : Model -> List(Str)
graph_triples_json_list = |m| {
    m_name = mission_label(m.bastion.mission)
    sector_triples = [
        triple_json("id.bastion-turn/v1:sector:${m.sector.to_str()}:${m_name}", "sector:${m.sector.to_str()}", "mission", m_name),
        triple_json("id.bastion-turn/v1:outcome:${m.seed.to_str()}:${m.sector.to_str()}", "run:${m.seed.to_str()}", "phase", m.phase),
        triple_json("id.bastion-turn/v1:tactic:pushes:${m.seed.to_str()}:${m.sector.to_str()}", "run:${m.seed.to_str()}", "pushes_used", m.tactics.pushes_used.to_str()),
        triple_json("id.bastion-turn/v1:tactic:bumps:${m.seed.to_str()}:${m.sector.to_str()}", "run:${m.seed.to_str()}", "bump_damage", m.tactics.bump_damage.to_str()),
        triple_json("id.bastion-turn/v1:tactic:redirects:${m.seed.to_str()}:${m.sector.to_str()}", "run:${m.seed.to_str()}", "redirects", m.tactics.redirects.to_str()),
        triple_json("id.bastion-turn/v1:tactic:hazards:${m.seed.to_str()}:${m.sector.to_str()}", "run:${m.seed.to_str()}", "hazard_kills", m.tactics.hazard_kills.to_str()),
    ]
    attempt_triples = List.map(m.ledger.attempts, |att|
        triple_json(
            "id.bastion-turn/v1:outcome:attempt:${att.attempt.to_str()}",
            "attempt:${att.attempt.to_str()}",
            "outcome",
            RunHistory.outcome_label(att.outcome)
        )
    )
    ghost_triples = List.map(RunHistory.ghosts_on_floor(m.ledger, m.sector), |g|
        triple_json(
            "id.bastion-turn/v1:ghost:${g.floor.to_str()}:${g.attempt.to_str()}",
            "sector:${g.floor.to_str()}",
            "death_ghost",
            "${g.death_cause}@(${I64.to_str(g.x)},${I64.to_str(g.y)})"
        )
    )
    List.concat(sector_triples, List.concat(attempt_triples, ghost_triples))
}

encode_tactics_json : Tactics -> Str
encode_tactics_json = |t|
    Str.join_with([
        "{\"shots_fired\":${t.shots_fired.to_str()}",
        "\"pushes_used\":${t.pushes_used.to_str()}",
        "\"bump_damage\":${t.bump_damage.to_str()}",
        "\"hazard_kills\":${t.hazard_kills.to_str()}",
        "\"friendly_fire\":${t.friendly_fire.to_str()}",
        "\"redirects\":${t.redirects.to_str()}",
        "\"valves_sealed\":${t.valves_sealed.to_str()}",
        "\"buildings_saved\":${t.buildings_saved.to_str()}",
        "\"grid_hits\":${t.grid_hits.to_str()}",
        "\"enemies_defeated\":${t.enemies_defeated.to_str()}}",
    ], ",")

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
    stats = RunHistory.compute_stats(m.ledger)
    ghosts = RunHistory.ghosts_on_floor(m.ledger, m.sector)
    ghosts_json = Str.join_with(List.map(ghosts, RunHistory.encode_ghost_json), ",")
    triples_json = Str.join_with(graph_triples_json_list(m), ",")
    valves_n = (if m.bastion.first { 1.U64 } else { 0.U64 }) + (if m.bastion.second { 1.U64 } else { 0.U64 })
    summary = "Bastion Turn ${m.phase}, sector ${m.sector.to_str()}/${total_sectors.to_str()}, score ${effective_score(m).to_str()} (raw ${m.score.to_str()} - debt ${m.debt.to_str()}), grid ${m.grid_power.to_str()}/${m.max_grid_power.to_str()}"
    app_result = "{\"app_id\":\"${app_id}\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${effective_score(m).to_str()},\"outcome\":${json_quote(m.phase)},\"summary\":${json_quote(summary)}}"
    Str.join_with([
        "{\"app_id\":\"${app_id}\"",
        "\"seed\":${m.seed.to_str()}",
        "\"sector\":${m.sector.to_str()}",
        "\"wave\":${m.wave.to_str()}",
        "\"turn\":${m.turn.to_str()}",
        "\"phase\":${json_quote(m.phase)}",
        "\"grid_power\":${m.grid_power.to_str()}",
        "\"max_grid_power\":${m.max_grid_power.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"best_score\":${m.best_score.to_str()}",
        "\"hints_left\":${m.hints_left.to_str()}",
        "\"ascension\":${m.ascension.to_str()}",
        "\"debt\":${m.debt.to_str()}",
        "\"relief\":${m.relief.to_str()}",
        "\"effective_score\":${effective_score(m).to_str()}",
        "\"claimed\":${m.claimed.to_str()}",
        "\"bastion_mission\":${json_quote(mission_label(m.bastion.mission))}",
        "\"bastion_turn\":${m.bastion.turn.to_str()}",
        "\"bastion_valves\":${valves_n.to_str()}",
        "\"tactics\":${encode_tactics_json(m.tactics)}",
        "\"run_history\":${RunHistory.encode_ledger_json(m.ledger)}",
        "\"stats\":${RunHistory.encode_stats_json(stats)}",
        "\"ghosts\":[${ghosts_json}]",
        "\"progression\":${Progression.encode_profile_json(m.profile)}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

wants : Model -> Str
wants = |_m| "{}"

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

# ---------------------------------------------------------------------------
# Rendering (ASCII Tactical Grid + Intent Arrows + Overlays)
# ---------------------------------------------------------------------------

is_targeted_tile : Model, I64, I64 -> Bool
is_targeted_tile = |m, x, y|
    List.any(m.enemies, |e| {
        if e.hp == 0 { Bool.False }
        else {
            tgt = enemy_target_tile(e, m.tiles, m.mechs, m.enemies)
            tgt.hit and tgt.x == x and tgt.y == y
        }
    })

is_valve_tile : Model, I64, I64 -> Bool
is_valve_tile = |m, x, y| {
    cfg = Bastion.layout(m.bastion.mission)
    v1 = bastion_cell_xy(cfg.firstValve)
    v2 = bastion_cell_xy(cfg.secondValve)
    (!m.bastion.first and v1.x == x and v1.y == y) or (!m.bastion.second and v2.x == x and v2.y == y)
}

is_flood_forecast_tile : Model, I64, I64 -> Bool
is_flood_forecast_tile = |m, x, y|
    List.any(Bastion.next_flood(m.bastion), |c| {
        pt = bastion_cell_xy(c)
        pt.x == x and pt.y == y
    })

## Verbatim state-aware button row: every label is the exact lowercase
## command token the parser accepts (deck, text box and Quake terminal
## all send/type the same text), and only currently-legal actions are
## offered - no dead [next] mid-sector, no [seal] off a valve, no
## fire/push direction with no target, no [undo] at an untouched turn
## start, no select button for the already-selected or a dead mech.
buttons_line : Model -> Str
buttons_line = |m| {
    labels =
        if m.inspect != "" {
            List.concat(
                ["[back]"],
                List.keep_if(["[help]", "[legend]", "[history]", "[graph]"], |l| l != "[${m.inspect}]")
            )
        } else if m.phase != "in_progress" {
            ["[next]", "[retry]", "[hint]", "[history]", "[help]"]
        } else {
            selects = List.map(
                List.keep_if(m.mechs, |u| u.hp > 0 and u.id != m.selected),
                |u| "[${u.id.to_str()}]"
            )
            sel = find_mech(m.mechs, m.selected)
            dirs = [North, East, South, West]
            moves =
                match sel {
                    Ok(u) =>
                        if u.hp == 0 or u.moved {
                            []
                        } else {
                            List.map(
                                List.keep_if(dirs, |dir| {
                                    dest = move_dest(m, u, dir, u.x, u.y, u.move_range)
                                    dest.x != u.x or dest.y != u.y
                                }),
                                |dir| "[move-${dir_label(dir)}]"
                            )
                        }
                    Err(_) => []
                }
            shots = |verb, range|
                match sel {
                    Ok(u) =>
                        if u.hp == 0 or u.acted {
                            []
                        } else {
                            List.map(
                                List.keep_if(dirs, |dir| {
                                    d = dir_delta(dir)
                                    match find_ray_enemy(u.x + d.dx, u.y + d.dy, d.dx, d.dy, range, u.kind == Mortar, m.tiles, m.enemies) {
                                        Ok(_) => Bool.True
                                        Err(_) => Bool.False
                                    }
                                }),
                                |dir| "[${verb}-${dir_label(dir)}]"
                            )
                        }
                    Err(_) => []
                }
            fire_range =
                match sel {
                    Ok(u) => if u.kind == Rammer { 4 } else { 5 }
                    Err(_) => 4
                }
            can_act =
                match sel {
                    Ok(u) => u.hp > 0 and !u.acted
                    Err(_) => Bool.False
                }
            wait_btn = if can_act { ["[wait]"] } else { [] }
            seal_btn =
                match sel {
                    Ok(u) => if can_act and is_valve_tile(m, u.x, u.y) { ["[seal]"] } else { [] }
                    Err(_) => []
                }
            hint_btns = if m.hints_left > 0 { ["[hint]", "[route]"] } else { [] }
            undo_btn = if turn_changed(m) { ["[undo]"] } else { [] }
            List.concat(
                selects,
                List.concat(
                    moves,
                    List.concat(
                        shots("fire", fire_range),
                        List.concat(
                            shots("push", 4),
                            List.concat(wait_btn, List.concat(seal_btn, List.concat(hint_btns, List.concat(["[end]"], List.concat(undo_btn, ["[quit]", "[help]"])))))
                        )
                    )
                )
            )
        }
    "Buttons: ${Str.join_with(labels, " ")}"
}

cell_glyph : Model, I64, I64 -> Str
cell_glyph = |m, x, y| {
    threat = is_targeted_tile(m, x, y)
    match mech_at(m.mechs, x, y) {
        Ok(u) => {
            mark = if u.id == m.selected { "*" } else if u.acted and u.moved { "." } else if threat { "!" } else { " " }
            "${u.id.to_str()}${mark}"
        }
        Err(_) =>
            match enemy_at(m.enemies, x, y) {
                Ok(e) => {
                    sym = match e.kind {
                        Raider => "E"
                        Spitter => "V"
                        Brute => "T"
                        Dreadnought => "D"
                    }
                    "${sym}${dir_arrow(e.intent_dir)}"
                }
                Err(_) => {
                    t = tile_at(m.tiles, x, y)
                    has_ghost = List.any(RunHistory.ghosts_on_floor(m.ledger, m.sector), |g| g.x == x and g.y == y)
                    match t {
                        Wall => "# "
                        Building(hp) => {
                            b = if hp >= 2 { "B" } else { "b" }
                            "${b}${if threat { "!" } else { " " }}"
                        }
                        Core(hp) => {
                            c = if hp >= 2 { "C" } else { "c" }
                            "${c}${if threat { "!" } else { " " }}"
                        }
                        Flood => "~${if threat { "!" } else { " " }}"
                        Chasm => "^${if threat { "!" } else { " " }}"
                        Floor =>
                            if has_ghost { "G " }
                            else if is_valve_tile(m, x, y) { "+${if threat { "!" } else { " " }}" }
                            else if is_flood_forecast_tile(m, x, y) { "~?" }
                            else if threat { "! " }
                            else { ". " }
                    }
                }
            }
    }
}

render_grid : Model -> Str
render_grid = |m| {
    header = "   0  1  2  3  4  5"
    rows = List.map([0.I64, 1, 2, 3, 4, 5], |y| {
        cells = List.map([0.I64, 1, 2, 3, 4, 5], |x| cell_glyph(m, x, y))
        "${I64.to_str(y)}  ${Str.join_with(cells, " ")}"
    })
    Str.join_with(List.concat([header], rows), "\n")
}

grid_bar : U64, U64 -> Str
grid_bar = |cur, max_gp| {
    filled = Str.join_with(List.repeat("#", cur), "")
    empty = Str.join_with(List.repeat("-", RocNum.sub_floor(max_gp, cur)), "")
    "[${filled}${empty}]"
}

## Arcade feedback: one DANGER line when Grid Power is low (<= 2), any living
## mech is at half HP or less, an enemy intent targets a building/core while
## Grid Power is already dented (<= 3), or lock breach is within 2 turns.
## A targeted building at full Grid Power is the normal opening position,
## not an emergency, so it does not cry wolf. View-only, so snapshots and
## the command tape are unaffected.
danger_lines : Model -> List(Str)
danger_lines = |m| {
    if m.phase != "in_progress" {
        ["DANGER: none - sector ${m.phase}; use [next] or [retry]"]
    } else {
        low_grid =
            if m.grid_power <= 2 {
                ["Grid Power low (${m.grid_power.to_str()}/${m.max_grid_power.to_str()})"]
            } else {
                []
            }
        low_mechs = List.map(
            List.keep_if(m.mechs, |u| u.hp > 0 and u.hp * 2 <= u.max_hp),
            |u| "${u.name} low HP (${u.hp.to_str()}/${u.max_hp.to_str()})"
        )
        struct_intents = List.keep_if(m.enemies, |e| {
            if e.hp == 0 {
                Bool.False
            } else {
                tgt = enemy_target_tile(e, m.tiles, m.mechs, m.enemies)
                tgt.hit and is_structure(tile_at(m.tiles, tgt.x, tgt.y))
            }
        })
        struct_warn =
            if List.is_empty(struct_intents) or m.grid_power > 3 {
                []
            } else {
                ["building/core targeted (${List.len(struct_intents).to_str()} intent(s))"]
            }
        breach_warn =
            if m.turn + 2 >= breach_turn(m.sector) {
                ["lock breach at turn ${breach_turn(m.sector).to_str()} (now turn ${m.turn.to_str()})"]
            } else {
                []
            }
        warns = List.concat(low_grid, List.concat(low_mechs, List.concat(struct_warn, breach_warn)))
        if List.is_empty(warns) {
            ["DANGER: none immediate - Grid ${m.grid_power.to_str()}/${m.max_grid_power.to_str()}, lock breach from turn ${breach_turn(m.sector).to_str()}"]
        } else {
            ["DANGER: ${Str.join_with(warns, "; ")}!"]
        }
    }
}

view_history : Model -> Str
view_history = |m| {
    stats = RunHistory.compute_stats(m.ledger)
    ghosts = RunHistory.ghosts_on_floor(m.ledger, m.sector)
    perks = if List.is_empty(m.profile.unlocked_perks) { "none" } else { Str.join_with(m.profile.unlocked_perks, ", ") }
    nemesis = if stats.top_nemesis == "" { "none" } else { "${stats.top_nemesis} (${stats.top_nemesis_count.to_str()})" }
    ghost_lines =
        if List.is_empty(ghosts) { ["  (none on Sector ${m.sector.to_str()})"] }
        else { List.map(ghosts, |g| "  #${g.attempt.to_str()} at (${I64.to_str(g.x)},${I64.to_str(g.y)}) cause=${g.death_cause}") }
    catalog_lines = List.map(perk_catalog, |p| {
        owned = if has_perk(m.profile, p.id) { "[OWNED]" } else { "(${p.cost.to_str()} shards)" }
        "  unlock ${p.id}  ${owned} - ${p.desc}"
    })
    lines = [
        "=== BASTION TURN :: RUN HISTORY & META ===",
        "Runs: ${stats.total_runs.to_str()}  W:${stats.wins.to_str()} L:${stats.losses.to_str()} A:${stats.abandoned.to_str()}  Streak:${stats.current_streak.to_str()}/${stats.best_streak.to_str()}",
        "Best Score: ${m.best_score.to_str()}  Deepest Sector: ${stats.deepest_floor.to_str()}/${total_sectors.to_str()}  Nemesis: ${nemesis}",
        "Shards: ${m.profile.currency.to_str()} (earned ${m.profile.total_earned.to_str()})  Max Ascension: ${m.profile.max_ascension.to_str()}",
        "Unlocked Perks: [${perks}]",
        "Death Ghosts on Sector ${m.sector.to_str()}:",
    ]
    Str.join_with(
        List.concat(
            lines,
            List.concat(ghost_lines, List.concat(["Perk Catalog:"], List.concat(catalog_lines, ["Type 'back' to return to tactical grid."])))
        ),
        "\n"
    )
}

view_graph : Model -> Str
view_graph = |m| {
    triples = Str.join_with(graph_triples_json_list(m), "\n")
    ledger_lines = RunHistory.encode_ledger_graph_lines(app_id, m.ledger)
    ghost_lines = Str.join_with(List.map(RunHistory.ghosts_on_floor(m.ledger, m.sector), |g| RunHistory.encode_ghost_graph_line(app_id, g)), "\n")
    parts = List.keep_if([triples, ledger_lines, ghost_lines], |s| s != "")
    "=== BASTION TURN :: GRAPH RECORDS (id.bastion-turn/v1) ===\n${Str.join_with(parts, "\n")}\nType 'back' to return to tactical grid."
}

view_help : Str
view_help =
    Str.join_with([
        "=== BASTION TURN :: COMMANDS ===",
        "  select <1-3>   Select active squad mech (or bare 1|2|3)",
        "  buttons        Every [Button] label in the view is a command: type it",
        "                 verbatim lowercase, or drop the brackets (fire-east)",
        "  move <x> <y>   Move selected mech within move range (0..5)",
        "  move-<dir>     Advance up to move range in one direction (buttons)",
        "  fire <dir>     Fire weapon (n/e/s/w) - damages & pushes 1 tile",
        "  push <dir>     Kinetic shove (n/e/s/w) - displaces & redirects",
        "  wait           Hold position and brace (-1 incoming dmg)",
        "  seal           Seal active Bastion valve (+) under selected mech",
        "  hint           Vague tactical hint (3/sector, +15 debt, shared",
        "                 with route; undo/reset never refund debt)",
        "  route          Bastion.route length + first step only (+15 debt)",
        "  end            End turn: resolve enemy intents & flood pulse",
        "  clock          Clear by par turn for +10/turn speed bonus; from the",
        "                 breach turn each end-turn costs 1 Grid Power",
        "  undo           Reset current turn to turn start (+20 debt)",
        "  next           Next sector after a clear; after victory, Ascension",
        "                 +1 (enemies +1 HP, relief reset); after a loss,",
        "                 redeploy with Relief +1 (enemies -1 HP, +1 Grid)",
        "  quit           Forfeit: recorded loss, ghost kept, relief earned",
        "  retry          Start new run (keeps history, ghosts, unlocks,",
        "                 debt & shard claims; relief only after a loss)",
        "  history        Toggle run history, death ghosts & perks",
        "  unlock <perk>  Buy perk (armor|boost|railgun|capacitor)",
        "  seed <N>       Jump to seed N (0-999999; unfinished run is logged",
        "                 abandoned, ascension resets)",
        "  reset          Redeploy Sector 1 (meta, debt, relief, claims and\n                 ascension all preserved - not an amnesty)",
        "  graph          Toggle id.bastion-turn/v1 graph triple export",
        "  legend         Toggle ASCII tactical symbol legend",
        "  help           Toggle this help screen",
    ], "\n")

view_legend : Str
view_legend =
    Str.join_with([
        "=== BASTION TURN :: LEGEND ===",
        "  1 2 3   Player mechs (* selected, . done, ! targeted)",
        "  E V T D Enemies: Raider(E), Spitter(V), Brute(T), Dreadnought(D)",
        "  ^ > v < Enemy intent arrow beside unit",
        "  B / b   Grid Building (intact / damaged)",
        "  C / c   Power Core (intact / damaged)",
        "  #       Impassable wall (bump +1 dmg)",
        "  ~       Flood/acid hazard (push +2 dmg)",
        "  ~?      Next Bastion flood-lock pulse warning (-1 dmg)",
        "  ^       Chasm pit (instant kill non-boss, -3 boss)",
        "  +       Unsealed Bastion valve (use 'seal' for +50 & +1 grid)",
        "  G       Death ghost memorial from a previous failed run",
        "  !       Tile currently targeted by an enemy intent",
    ], "\n")

view : Model -> Str
view = |m| {
    if m.inspect == "history" {
        "${view_history(m)}\n${buttons_line(m)}"
    } else if m.inspect == "graph" {
        "${view_graph(m)}\n${buttons_line(m)}"
    } else if m.inspect == "help" {
        "${view_help}\n${buttons_line(m)}"
    } else if m.inspect == "legend" {
        "${view_legend}\n${buttons_line(m)}"
    } else {
        stats = RunHistory.compute_stats(m.ledger)
        valves_n = (if m.bastion.first { 1.U64 } else { 0.U64 }) + (if m.bastion.second { 1.U64 } else { 0.U64 })
        fcells = List.map(Bastion.next_flood(m.bastion), |c| {
            pt = bastion_cell_xy(c)
            "(${I64.to_str(pt.x)},${I64.to_str(pt.y)})"
        })
        flood_txt = if List.is_empty(fcells) { "none" } else { Str.join_with(fcells, ",") }
        hdr = "=== BASTION TURN  S${m.sector.to_str()}/${total_sectors.to_str()} ${sector_name(m.sector)}  W${m.wave.to_str()}  T${m.turn.to_str()}  [${m.phase}] ==="
        eff = effective_score(m)
        best_shown = if eff > m.best_score { eff } else { m.best_score }
        hud = "Grid: ${grid_bar(m.grid_power, m.max_grid_power)} (${m.grid_power.to_str()}/${m.max_grid_power.to_str()})  Score: ${eff.to_str()}  Best: ${best_shown.to_str()}  Shards: ${m.profile.currency.to_str()}  Runs: ${stats.total_runs.to_str()} (W${stats.wins.to_str()} L${stats.losses.to_str()})"
        goal = "GOAL: clear Sector ${m.sector.to_str()}/${total_sectors.to_str()} (${sector_name(m.sector)}) - defeat all enemies, keep Grid Power above 0  |  Score: ${eff.to_str()}  |  Grid Power: ${m.grid_power.to_str()}/${m.max_grid_power.to_str()}  |  Enemies left: ${List.len(m.enemies).to_str()}  |  Par turn ${par_turns(m.sector).to_str()} (+10/turn speed bonus)  |  Lock breach from turn ${breach_turn(m.sector).to_str()} (-1 Grid/end-turn)  |  Hints: ${m.hints_left.to_str()}/3  |  Debt: ${m.debt.to_str()}  |  Relief: ${m.relief.to_str()}${if m.ascension > 0 { "  |  Ascension ${m.ascension.to_str()} (enemies +${m.ascension.to_str()} HP)" } else { "" }}"
        buttons = buttons_line(m)
        score_line = "SCORE: ${eff.to_str()} effective (raw ${m.score.to_str()} - debt ${m.debt.to_str()})  |  Best: ${best_shown.to_str()}  |  Shards: ${m.profile.currency.to_str()}"
        grade_line = "GRADE: ${grade_for(eff)} at current effective score (S>=1100 A>=900 B>=700; hint/route +${hint_debt.to_str()} debt, undo +${undo_debt.to_str()} debt, relief -25 clear bonus/level/sector)"
        lock = "Lock [${mission_label(m.bastion.mission)}]: flood->${flood_txt}  valves:${valves_n.to_str()}/2  turn:${m.bastion.turn.to_str()}/${Bastion.layout(m.bastion.mission).limit.to_str()}"
        squad_lines = List.map(m.mechs, |u| {
            sel = if u.id == m.selected { "*" } else { " " }
            st = if u.hp == 0 { "DEAD" } else if u.braced { "braced" } else if u.acted and u.moved { "done" } else if u.moved { "can-act" } else if u.acted { "can-move" } else { "ready" }
            "  ${sel}${u.id.to_str()} ${u.name} (${I64.to_str(u.x)},${I64.to_str(u.y)}) HP ${u.hp.to_str()}/${u.max_hp.to_str()} MV ${u.move_range.to_str()} DMG ${u.dmg.to_str()} [${st}]"
        })
        enemy_lines =
            if List.is_empty(m.enemies) {
                ["  (all threats neutralized)"]
            } else {
                List.map(m.enemies, |e| {
                    tgt = enemy_target_tile(e, m.tiles, m.mechs, m.enemies)
                    sym = match e.kind {
                        Raider => "E"
                        Spitter => "V"
                        Brute => "T"
                        Dreadnought => "D"
                    }
                    "  ${sym}${dir_arrow(e.intent_dir)} ${e.name} (${I64.to_str(e.x)},${I64.to_str(e.y)}) HP ${e.hp.to_str()}/${e.max_hp.to_str()} -> (${I64.to_str(tgt.x)},${I64.to_str(tgt.y)}) ${e.atk_dmg.to_str()}dmg"
                })
            }
        ghosts = RunHistory.ghosts_on_floor(m.ledger, m.sector)
        ghost_note = if List.is_empty(ghosts) { [] } else { ["Memorials: ${List.len(ghosts).to_str()} ghost(s) on Sector ${m.sector.to_str()} (type 'history')"] }
        base_lines = List.concat(
            List.concat([hdr, hud, goal, score_line, grade_line, lock], danger_lines(m)),
            List.concat(
                ["", render_grid(m), "", "Squad:"],
                List.concat(
                    squad_lines,
                    List.concat(
                        ["Enemies (telegraphed intents):"],
                        List.concat(
                            enemy_lines,
                            List.concat(
                                ghost_note,
                                [
                                    "Notice: ${m.notice}",
                                    "Cmd: select <1-3> | move <x> <y> | fire <dir> | push <dir> | wait | seal | hint | route | end | undo | quit | next | retry | reset | help",
                                    buttons,
                                ]
                            )
                        )
                    )
                )
            )
        )
        Str.join_with(base_lines, "\n")
    }
}

# ---------------------------------------------------------------------------
# Tests (25+ thorough deterministic expectations)
# ---------------------------------------------------------------------------

run_cmds : Model, List(Str) -> Model
run_cmds = |start, cmds| List.fold(cmds, start, |m, c| update(m, 1, c))

is_valid_json : Str -> Bool
is_valid_json = |s| RocJson.decode(s).is_ok()

# 1. Initial state & deterministic seed-0 invariants
expect {
    m = init(0)
    m.seed == 0 and m.sector == 1 and m.wave == 1 and m.turn == 0 and
        m.grid_power == 5 and m.max_grid_power == 5 and m.phase == "in_progress" and
        List.len(m.mechs) == 3 and List.len(m.enemies) == 2 and m.selected == 1
}

# 2. Bastion package integration (mission mapping, flood forecast, route solver)
expect {
    m1 = init(0)
    m2 = start_sector(0, 2, RunHistory.empty, Progression.empty_profile, 0, 0, 0, "", 0)
    m3 = start_sector(0, 3, RunHistory.empty, Progression.empty_profile, 0, 0, 0, "", 0)
    mission_label(m1.bastion.mission) == "Canal" and
        mission_label(m2.bastion.mission) == "Relay" and
        mission_label(m3.bastion.mission) == "Tidegate" and
        !List.is_empty(Bastion.next_flood(m1.bastion)) and
        Str.contains(update(m1, 1, "route").notice, "Bastion.route") and
        Str.contains(update(m1, 1, "route").notice, "first step") and
        !Str.contains(update(m1, 1, "route").notice, "->")
}

# 3. Select valid and invalid squad units
expect {
    m0 = init(0)
    m2 = update(m0, 1, "select 2")
    m3 = update(m2, 1, "select 3")
    bad = update(m3, 1, "select 9")
    m2.selected == 2 and m3.selected == 3 and bad.selected == 3 and Str.contains(bad.notice, "No mech")
}

# 4. Move command respects range, bounds, obstacles, and occupancy
expect {
    m0 = init(0)
    ok_move = update(m0, 1, "move 2 1")
    u1 = find_mech(ok_move.mechs, 1)
    too_far = update(m0, 1, "move 5 5")
    blocked = update(m0, 1, "move 2 0")
    occupied = update(m0, 1, "move 1 3")
    match u1 {
        Ok(u) => u.x == 2 and u.y == 1 and u.moved and
            Str.contains(too_far.notice, "Too far") and
            Str.contains(blocked.notice, "blocked") and
            Str.contains(occupied.notice, "occupied")
        Err(_) => Bool.False
    }
}

# 5. Moving twice in one turn is rejected
expect {
    m1 = run_cmds(init(0), ["move 2 1", "move 3 1"])
    Str.contains(m1.notice, "already moved")
}

# 6. Enemy intent telegraph is visible on ASCII grid and matches target coordinates
expect {
    m0 = init(0)
    rendered = view(m0)
    raider = List.get(m0.enemies, 0)
    match raider {
        Ok(e) => {
            tgt = enemy_target_tile(e, m0.tiles, m0.mechs, m0.enemies)
            tgt.x == 2 and tgt.y == 2 and
                Str.contains(rendered, "E<") and
                Str.contains(rendered, "B!") and
                Str.contains(rendered, "-> (2,2)")
        }
        Err(_) => Bool.False
    }
}

# 7. Enemy intent resolution damages grid building when uncountered
expect {
    m0 = init(0)
    m1 = update(m0, 1, "end")
    m1.turn == 1 and m1.grid_power < m0.grid_power and m1.tactics.grid_hits >= 1
}

# 8. Wait command braces mech and reduces incoming enemy damage
expect {
    m0 = init(0)
    m_wait = update(m0, 1, "wait")
    match find_mech(m_wait.mechs, 1) {
        Ok(u) => u.braced and u.moved and u.acted and Str.contains(view(m_wait), "[braced]")
        Err(_) => Bool.False
    }
}

# 9. Fire command damages and kills enemy (Mortar arcs over B(2,2) to hit Raider#1 at (3,2))
expect {
    m0 = init(0)
    m_blocked = run_cmds(m0, ["move 1 2", "fire east"])
    m1 = run_cmds(m0, ["select 3", "move 1 2", "fire east"])
    List.len(m_blocked.enemies) == 2 and
        m1.tactics.shots_fired == 1 and m1.tactics.enemies_defeated == 1 and List.len(m1.enemies) == 1
}

# 10. Push command displaces enemy into Flood (~) hazard for +2 hazard kill
expect {
    m0 = init(0)
    # Raider#1 at (3,2) hp=2, Flood ~ at (4,2). Mortar arcs over B(2,2) to push Raider#1 east!
    m1 = run_cmds(m0, ["select 3", "move 1 2", "push east"])
    m1.tactics.pushes_used == 1 and m1.tactics.hazard_kills == 1 and
        m1.tactics.enemies_defeated == 1 and List.len(m1.enemies) == 1
}

# 11. Push command redirects enemy telegraphed intent off Building
expect {
    e : Enemy
    e = { id: 1, kind: Raider, name: "Raider#1", x: 3, y: 2, hp: 3, max_hp: 3, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    tiles = build_sector_tiles(0, 1) |> set_tile(3, 1, Floor)
    m0 = { ..init(0), tiles, enemies: [e] }
    res = displace_enemy(m0, 1, North)
    res.model.tactics.redirects == 1 and Str.contains(res.msg, "intent redirected")
}

# 12. Push collision against wall # deals +1 bump damage
expect {
    e : Enemy
    e = { id: 1, kind: Raider, name: "Raider#1", x: 3, y: 0, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    m0 = { ..init(0), enemies: [e] }
    res = displace_enemy(m0, 1, West) # wall is at (2,0)
    res.model.tactics.bump_damage == 1 and
        match List.get(res.model.enemies, 0) {
            Ok(after) => after.hp == 1 and after.x == 3
            Err(_) => Bool.False
        }
}

# 13. Push collision into another enemy deals +1 bump damage to both (friendly collision)
expect {
    e1 : Enemy
    e1 = { id: 1, kind: Raider, name: "R1", x: 3, y: 1, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    e2 : Enemy
    e2 = { id: 2, kind: Raider, name: "R2", x: 4, y: 1, hp: 1, max_hp: 1, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    m0 = { ..init(0), enemies: [e1, e2] }
    res = displace_enemy(m0, 1, East)
    res.model.tactics.bump_damage == 2 and res.model.tactics.friendly_fire == 1 and
        res.model.tactics.enemies_defeated == 1 and List.len(res.model.enemies) == 1
}

# 14. Push into Chasm (^) instant-kills non-boss enemies and deals -3 to Dreadnought boss
expect {
    e_norm : Enemy
    e_norm = { id: 1, kind: Brute, name: "Brute", x: 3, y: 4, hp: 4, max_hp: 4, atk_dmg: 2, intent_dir: West, intent_range: 1 }
    e_boss : Enemy
    e_boss = { id: 2, kind: Dreadnought, name: "Boss", x: 3, y: 4, hp: 5, max_hp: 5, atk_dmg: 2, intent_dir: West, intent_range: 2 }
    tiles = build_sector_tiles(0, 1) # Chasm at (4,4)
    r1 = displace_enemy({ ..init(0), tiles, enemies: [e_norm] }, 1, East)
    r2 = displace_enemy({ ..init(0), tiles, enemies: [e_boss] }, 2, East)
    r1.model.tactics.hazard_kills == 1 and List.is_empty(r1.model.enemies) and
        match List.get(r2.model.enemies, 0) {
            Ok(b) => b.hp == 2
            Err(_) => Bool.False
        }
}

# 15. Enemy pushed off-axis delivers friendly fire during enemy intent phase
expect {
    e1 : Enemy
    e1 = { id: 1, kind: Raider, name: "R1", x: 4, y: 1, hp: 2, max_hp: 2, atk_dmg: 2, intent_dir: West, intent_range: 1 }
    e2 : Enemy
    e2 = { id: 2, kind: Raider, name: "R2", x: 3, y: 1, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    m0 = { ..init(0), enemies: [e1, e2] }
    m1 = resolve_end_turn(m0)
    m1.tactics.friendly_fire == 1 and m1.tactics.enemies_defeated == 1
}

# 16. Mortar arcs over buildings to hit enemies behind cover
expect {
    m0 = init(0)
    # Mortar is at (1,4); Building at (3,4). Put enemy at (5,4).
    e : Enemy
    e = { id: 9, kind: Raider, name: "CoverRaider", x: 5, y: 4, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    m1 = run_cmds({ ..m0, enemies: [e] }, ["select 3", "fire east"])
    List.is_empty(m1.enemies) and m1.phase == "sector_cleared"
}

# 17. Undo restores tactical state for current turn and consumes backup
expect {
    m0 = init(0)
    m1 = run_cmds(m0, ["select 3", "move 1 2", "push east"])
    m_undo = update(m1, 1, "undo")
    m_undo2 = update(m_undo, 1, "undo")
    List.len(m1.enemies) == 1 and List.len(m_undo.enemies) == 2 and
        m_undo.tactics.pushes_used == 0 and m_undo.score == 0 and m_undo.debt == 20 and
        !m_undo.undo.available and Str.contains(m_undo2.notice, "ERROR:") and
        Str.contains(m_undo2.notice, "No turn backup") and m_undo2.debt == 20
}

# 18. Sector clear awards bonus + shards and `next` advances to Sector 2..4
expect {
    m0 = init(0)
    e_solo : Enemy
    e_solo = { id: 1, kind: Raider, name: "Last", x: 3, y: 2, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    cleared = run_cmds({ ..m0, enemies: [e_solo] }, ["select 3", "move 1 2", "fire east"])
    s2 = update(cleared, 1, "next")
    cleared.phase == "sector_cleared" and cleared.score > 100 and cleared.profile.currency > 0 and
        s2.sector == 2 and s2.phase == "in_progress" and s2.score == cleared.score
}

# 19. Full campaign victory on Sector 4 records RunHistory win, ascension, and shards
expect {
    e_last : Enemy
    e_last = { id: 1, kind: Raider, name: "Final", x: 3, y: 0, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    s4 = start_sector(0, 4, RunHistory.empty, Progression.empty_profile, 500, 500, 12, "", 0)
    won = run_cmds({ ..s4, enemies: [e_last] }, ["move 1 0", "fire east"])
    stats = RunHistory.compute_stats(won.ledger)
    won.phase == "won" and won.recorded and won.profile.max_ascension == 1 and
        stats.total_runs == 1 and stats.wins == 1 and won.best_score == won.score
}

# 20. Defeat records RunHistory loss & death ghost persists across `retry`
expect {
    m0 = { ..init(0), grid_power: 1 }
    lost = update(m0, 1, "end")
    retried = update(lost, 1, "retry")
    ghosts = RunHistory.ghosts_on_floor(retried.ledger, 1)
    lost.phase == "lost" and lost.recorded and
        retried.phase == "in_progress" and retried.sector == 1 and retried.turn == 0 and
        List.len(retried.ledger.attempts) == 1 and List.len(ghosts) == 1 and
        Str.contains(view(retried), "G ") and
        Str.contains(view(retried), "Memorials: 1 ghost")
}

# 21. Meta-progression perk unlocks apply stats and reject duplicates/insufficient funds
expect {
    funded = { ..init(0), profile: Progression.earn_currency(Progression.empty_profile, 60) }
    p_arm = update(funded, 1, "unlock armor")
    dup = update(p_arm, 1, "unlock armor")
    p_cap = update(p_arm, 1, "unlock capacitor")
    broke = update(p_cap, 1, "unlock railgun")
    has_perk(p_arm.profile, "armor") and p_cap.max_grid_power == 6 and
        p_cap.grid_power == 6 and p_cap.profile.currency == 5 and
        Str.contains(dup.notice, "already unlocked") and
        Str.contains(broke.notice, "Need 30 shards") and
        match find_mech(p_arm.mechs, 1) {
            Ok(u) => u.max_hp == 4
            Err(_) => Bool.False
        }
}

# 22. Bastion valve seal command restores grid power and adds score
expect {
    m0 = init(0)
    v1 = bastion_cell_xy(Bastion.layout(m0.bastion.mission).firstValve) # Canal firstValve = 4 -> (1,2)
    m_damaged = { ..m0, grid_power: 3 }
    sealed = run_cmds(m_damaged, ["move ${I64.to_str(v1.x)} ${I64.to_str(v1.y)}", "seal"])
    sealed.bastion.first and sealed.grid_power == 4 and sealed.score == 50 and
        sealed.tactics.valves_sealed == 1
}

# 23. Overlay toggles: help, legend, history, graph, back
expect {
    m0 = init(0)
    vh = view(update(m0, 1, "help"))
    vl = view(update(m0, 1, "legend"))
    vhi = view(update(m0, 1, "history"))
    vg = view(update(m0, 1, "graph"))
    vb = view(update(update(m0, 1, "help"), 1, "back"))
    Str.contains(vh, "COMMANDS") and Str.contains(vl, "LEGEND") and
        Str.contains(vhi, "RUN HISTORY") and Str.contains(vg, "id.bastion-turn/v1:") and
        Str.contains(vb, "Squad:")
}

# 24. `seed <N>` and `reset` semantics
expect {
    m0 = run_cmds(init(0), ["move 1 2", "push east"])
    m_seed = update(m0, 1, "seed 42")
    m_reset = run_cmds(m_seed, ["move 1 2", "reset"])
    m_seed.seed == 42 and m_seed.turn == 0 and m_seed.score == 0 and
        m_reset.seed == 42 and m_reset.turn == 0 and m_reset.selected == 1 and
        Str.contains(m_reset.tape, "reset") and !model_eq(m_reset, init(42))
}

# 25. `records` emits valid JSON with all required top-level schemas & triples
expect {
    lost = update({ ..init(0), grid_power: 1 }, 1, "end")
    retried = update(lost, 1, "retry")
    rec = records(retried)
    is_valid_json(rec) and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"run_history\"") and
        Str.contains(rec, "\"stats\"") and
        Str.contains(rec, "\"progression\"") and
        Str.contains(rec, "\"graph_records\"") and
        Str.contains(rec, "id.bastion-turn/v1:sector:1:Canal") and
        Str.contains(rec, "id.bastion-turn/v1:ghost:1:1") and
        Str.contains(rec, "id.bastion-turn/v1:outcome:attempt:1") and
        Str.contains(rec, "id.bastion-turn/v1:tactic:pushes:")
}

# 26. Canonical `snapshot` / `restore` exact round-trip across combat, retry, and unlocks
expect {
    m0 = init(0)
    m1 = run_cmds(m0, ["move 1 2", "push east", "end", "retry", "history"])
    snap = snapshot(m1)
    Str.starts_with(snap, "BT1:0:") and model_eq(restore(snap), m1)
}

# 27. Malformed snapshots strictly fall back to init(0)
expect {
    valid = snapshot(run_cmds(init(7), ["move 1 2"]))
    model_eq(restore("garbage"), init(0)) and
        model_eq(restore(""), init(0)) and
        model_eq(restore("BT1:"), init(0)) and
        model_eq(restore("BT1:abc:"), init(0)) and
        model_eq(restore("BT1:00:"), init(0)) and
        model_eq(restore("BT1:9999999:"), init(0)) and
        model_eq(restore("${valid}x"), init(0)) and
        model_eq(restore("BT1:0:\\z"), init(0)) and
        model_eq(restore("BT1:0:move 1 2;invalid_trailing;"), init(0))
}

# 28. `stdio_program` toggles JSON `records` view cleanly without mutating game tape
expect {
    m0 = (Game.stdio_program.init)(0)
    m_rec = (Game.stdio_program.update)(m0, "records")
    m_play = (Game.stdio_program.update)(m_rec, "help")
    is_valid_json((Game.stdio_program.view)(m_rec)) and
        Str.contains((Game.stdio_program.view)(m_rec), "\"app_result\"") and
        Str.contains((Game.stdio_program.view)(m_play), "COMMANDS")
}

# 29. `layout` and `wants` contracts
expect {
    m0 = init(0)
    layout(m0, 80, 24) == view(m0) and is_valid_json(wants(m0)) and Str.starts_with(wants(m0), "{")
}

# 30. Unknown command preserves tactical state and gives helpful notice
expect {
    m0 = init(0)
    m1 = update(m0, 1, "frobnicate")
    m1.turn == 0 and m1.score == 0 and Str.contains(m1.notice, "ERROR: Unknown command") and
        m1.tape == m0.tape and snapshot(m1) == snapshot(m0)
}

# 31. Determinism: identical seeds produce identical boards, different seeds diverge
expect {
    model_eq(init(0), init(0)) and init(123).tiles != init(456).tiles
}

# 32. `seed <N>` keeps meta-progression and ledger intact, `reset` clears cleanly
expect {
    lost = update({ ..init(0), grid_power: 1 }, 1, "end")
    switched = update(lost, 1, "seed 99")
    reset = run_cmds(switched, ["move 1 2", "reset"])
    List.len(switched.ledger.attempts) == 1 and switched.seed == 99 and
        switched.profile.currency == lost.profile.currency and
        reset.seed == 99 and List.len(reset.ledger.attempts) == 1 and
        reset.profile.currency == lost.profile.currency and !model_eq(reset, init(99))
}

# 33. Arcade aliases: bare digits select, bracketed button labels match bare
# words, every button word parses, and alias tapes snapshot-round-trip
expect {
    m0 = init(0)
    digit = update(m0, 1, "2")
    spelled = update(m0, 1, "select 2")
    bracketed = update(m0, 1, "[2]")
    waited = update(m0, 1, "wait")
    button_waited = update(m0, 1, "[Wait]")
    aliased = run_cmds(m0, ["2", "[Wait]"])
    digit.selected == 2 and spelled.selected == 2 and bracketed.selected == 2 and
        digit.notice == spelled.notice and bracketed.notice == spelled.notice and
        waited.mechs == button_waited.mechs and waited.notice == button_waited.notice and
        !Str.contains(update(m0, 1, "seal").notice, "Unknown command") and
        !Str.contains(update(m0, 1, "route").notice, "Unknown command") and
        !Str.contains(update(m0, 1, "end").notice, "Unknown command") and
        !Str.contains(update(m0, 1, "undo").notice, "Unknown command") and
        !Str.contains(update(m0, 1, "next").notice, "Unknown command") and
        model_eq(restore(snapshot(aliased)), aliased)
}

# 34. DANGER warning appears in a constructed low state (grid <= 2, mech at
# half HP or less, building/core targeted) and stays off when all is safe
expect {
    m0 = init(0)
    low = {
        ..m0,
        grid_power: 2,
        mechs: List.map(m0.mechs, |u| if u.id == 1 { { ..u, hp: 1 } } else { u }),
    }
    rendered = view(low)
    Str.contains(rendered, "DANGER:") and
        Str.contains(rendered, "Grid Power low (2/5)") and
        Str.contains(rendered, "Vanguard low HP (1/3)") and
        Str.contains(rendered, "building/core targeted") and
        Str.contains(view({ ..m0, enemies: [] }), "DANGER: none")
}

# 35. Goal/score header and declared button row are present in tactical view
expect {
    rendered = view(init(0))
    Str.contains(rendered, "GOAL: clear Sector 1/4") and
        Str.contains(rendered, "Score: 0") and
        Str.contains(rendered, "Grid Power: 5/5") and
        Str.contains(rendered, "Enemies left: 2") and
        Str.contains(rendered, "Par turn 4") and
        Str.contains(rendered, "Lock breach from turn 7") and
        Str.contains(rendered, "Buttons: [2] [3] [move-north] [move-east] [move-south] [move-west] [wait] [hint] [route] [end] [quit] [help]") and
        Str.contains(rendered, "DANGER: none immediate") and
        Str.contains(rendered, "SCORE: 0 effective (raw 0 - debt 0)") and
        Str.contains(rendered, "GRADE: C")
}

# 36. Full campaign WIN played start-to-finish with typed commands only on
# seed 0 (no constructed state): Mortar arcs, Rammer rim-bump on the
# Dreadnought, sector by sector through `next` to the Sector 4 clear.
expect {
    won = run_cmds(init(0), [
        # Sector 1 Canal Break: Mortar arcs over the building, twice
        "select 3", "move 1 2", "fire east", "end",
        "select 2", "move 1 5", "select 3", "move 1 3", "fire east", "next",
        # Sector 2 Relay Ridge: Spitter, Raider#1 from the north, Raider#3
        "select 1", "move 1 2", "select 2", "move 1 5", "select 3", "move 1 3", "fire east", "end",
        "select 1", "move 3 2", "fire north", "select 2", "move 2 4", "select 3", "move 1 5", "fire east", "end",
        "select 3", "fire east", "next",
        # Sector 3 Tidegate Lock: Brute shoved south into Mortar's line,
        # then Raider#3 and Spitter#2 finishers on the next turn
        "select 1", "move 3 1", "fire south", "select 2", "move 1 5", "select 3", "move 1 3", "fire east", "end",
        "select 3", "move 1 4", "fire east", "select 1", "move 3 3", "fire east", "next",
        # Sector 4 Bastion Spire: Spitter, Dreadnought rim-bumped and finished,
        # Brute, then Rammer drops the last Raider into the rim
        "select 3", "move 1 2", "fire east", "select 2", "move 3 3", "fire east", "end",
        "select 3", "move 1 3", "fire east", "select 2", "fire east", "end",
        "select 1", "move 2 2", "select 3", "move 1 1", "fire east", "select 2", "move 3 1", "fire east", "end",
        "select 2", "move 4 2", "fire south",
    ])
    stats = RunHistory.compute_stats(won.ledger)
    retried = update(won, 1, "[Retry]")
    won.phase == "won" and won.sector == 4 and won.recorded and
        stats.total_runs == 1 and stats.wins == 1 and stats.losses == 0 and
        won.score > 800 and won.best_score == won.score and
        Str.contains(won.notice, "VICTORY!") and Str.contains(won.notice, "Grade ") and
        Str.contains(view(won), "Buttons: [next] [retry] [hint] [history] [help]") and
        model_eq(restore(snapshot(won)), won) and
        retried.phase == "in_progress" and retried.sector == 1 and retried.turn == 0
}

# 37. Full LOSS played start-to-finish with typed commands only: doing
# nothing lets the intents wreck two structures, then lock breach drains
# the last Grid Power at turn 7. Retry redeploys with the ghost kept.
expect {
    lost = run_cmds(init(0), ["end", "end", "end", "end", "end", "end", "end"])
    stats = RunHistory.compute_stats(lost.ledger)
    retried = update(lost, 1, "retry")
    lost.phase == "lost" and lost.recorded and lost.grid_power == 0 and
        lost.turn == 7 and Str.contains(lost.notice, "LOCK BREACH") and
        stats.total_runs == 1 and stats.losses == 1 and stats.wins == 0 and
        Str.contains(view(lost), "Buttons: [next] [retry] [hint] [history] [help]") and
        model_eq(restore(snapshot(lost)), lost) and
        retried.phase == "in_progress" and retried.sector == 1 and
        List.len(RunHistory.ghosts_on_floor(retried.ledger, 1)) == 1
}

# 38. Hint names a real killing shot, directional button labels play the
# game (move-east advances the full move range, fire-south kills), and
# bracketed labels typed in the terminal match the deck exactly
expect {
    m0 = init(0)
    generic = update(m0, 1, "hint")
    aimed = run_cmds(m0, ["select 3", "move 1 2", "[Hint]"])
    buttoned = run_cmds(m0, ["[Move-East]", "[Fire-South]"])
    typed = run_cmds(m0, ["move-east", "fire-south"])
    Str.contains(generic.notice, "Hint:") and
        Str.contains(aimed.notice, "killing line") and
        !Str.contains(aimed.notice, "then fire") and aimed.debt == 15 and
        List.len(buttoned.enemies) == 1 and buttoned.score > 0 and
        buttoned.mechs == typed.mechs and buttoned.enemies == typed.enemies and
        model_eq(restore(snapshot(buttoned)), buttoned) and
        !Str.contains(update(m0, 1, "[Retry]").notice, "Unknown command") and
        !Str.contains(update(m0, 1, "[Help]").notice, "Unknown command")
}

# 39. Acted mechs cannot stack wait/seal, and grid collapse during the
# player phase is an immediate loss (no sealing back from 0 afterwards)
expect {
    braced = run_cmds(init(0), ["select 1", "move 1 2", "wait"])
    seal_after_wait = update(braced, 1, "seal")
    e : Enemy
    e = { id: 1, kind: Raider, name: "Raider#1", x: 3, y: 2, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    staged = {
        ..init(0),
        grid_power: 1,
        enemies: [e],
        mechs: List.map(init(0).mechs, |u| if u.id == 3 { { ..u, x: 4, y: 2 } } else { u }),
    }
    collapsed = run_cmds(staged, ["select 3", "push west"])
    Str.contains(seal_after_wait.notice, "already acted") and
        seal_after_wait.tactics.valves_sealed == 0 and
        collapsed.phase == "lost" and collapsed.grid_power == 0 and collapsed.recorded and
        Str.contains(collapsed.notice, "GRID COLLAPSED!")
}

# 40. Extra words are rejected with a usage notice and do nothing (a stray
# "reset junk" must not wipe a run, "end junk" must not advance a turn);
# empty input explains itself; caps/tabs/button labels canonicalise to
# the same tape as the typed command
expect {
    moved = update(init(0), 1, "move 1 2")
    reset_junk = update(moved, 1, "reset junk")
    end_junk = update(init(0), 1, "end junk")
    fire_junk = update(init(0), 1, "fire east junk")
    empty = update(init(0), 1, "   ")
    tabbed = update(init(0), 1, "move\t1\t2")
    aliased = run_cmds(init(0), ["2", "[Wait]"])
    typed = run_cmds(init(0), ["select 2", "wait"])
    Str.contains(reset_junk.notice, "ERROR: Too many words") and
        reset_junk.mechs == moved.mechs and reset_junk.turn == 0 and
        reset_junk.tape == moved.tape and snapshot(reset_junk) == snapshot(moved) and
        Str.contains(end_junk.notice, "Too many words") and end_junk.turn == 0 and
        Str.contains(fire_junk.notice, "Too many words") and fire_junk.tactics.shots_fired == 0 and
        Str.contains(empty.notice, "ERROR: No command given") and empty.tape == "" and
        tabbed.mechs == moved.mechs and
        update(init(0), 1, "SELECT 2").selected == 2 and
        model_eq(aliased, typed) and aliased.tape == "select 2;wait"
}

# 41. Hints (and the route solver) share a 3-per-sector budget: the 4th
# is refused with an explanation, the button row drops [hint]/[route],
# and undo does not refund a spent hint
expect {
    hinted = run_cmds(init(0), ["hint", "hint", "route"])
    refused = update(hinted, 1, "hint")
    route_refused = update(hinted, 1, "route")
    undone = run_cmds(init(0), ["hint", "undo"])
    hinted.hints_left == 0 and hinted.debt == 45 and
        Str.contains(refused.notice, "ERROR:") and Str.contains(refused.notice, "No hints left") and
        Str.contains(route_refused.notice, "No hints left") and refused.debt == 45 and
        !Str.contains(view(hinted), "[hint]") and !Str.contains(view(hinted), "[route]") and
        Str.contains(view(hinted), "Hints: 0/3") and
        undone.hints_left == 2 and undone.debt == 15 and
        Str.contains(undone.notice, "ERROR: Nothing to undo")
}

# 42. Buying a perk after acting does not rebuild/heal/refund the squad,
# and capacitor grants +1 Grid Power rather than a refill
expect {
    funded = { ..init(0), profile: Progression.earn_currency(Progression.empty_profile, 60) }
    acted = update(funded, 1, "fire east")
    bought_late = update(acted, 1, "unlock armor")
    dented = { ..funded, grid_power: 3 }
    bought_cap = update(dented, 1, "unlock capacitor")
    Str.contains(bought_late.notice, "Applies from the next sector") and
        bought_late.mechs == acted.mechs and
        bought_cap.max_grid_power == 6 and bought_cap.grid_power == 4
}

# 43. Terminal states are not dead ends: [next] after victory starts
# Ascension 1 (enemies +1 HP, meta kept), [next] after a loss rematches
# with the ghost kept, and selecting a mech after the sector ends is
# explained instead of silently changing selection
expect {
    e_last : Enemy
    e_last = { id: 1, kind: Raider, name: "Final", x: 3, y: 0, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    s4 = start_sector(0, 4, RunHistory.empty, Progression.empty_profile, 500, 500, 12, "", 0)
    won = run_cmds({ ..s4, enemies: [e_last] }, ["move 1 0", "fire east"])
    ascended = update(won, 1, "[Next]")
    lost = update({ ..init(0), grid_power: 1 }, 1, "end")
    rematch = update(lost, 1, "[Next]")
    select_late = update(lost, 1, "select 2")
    won.phase == "won" and
        ascended.phase == "in_progress" and ascended.sector == 1 and
        ascended.ascension == 1 and ascended.score == 0 and
        Str.contains(ascended.notice, "ASCENSION 1") and
        !List.any(ascended.enemies, |e| e.hp != 3) and
        lost.phase == "lost" and rematch.phase == "in_progress" and
        rematch.relief == 1 and rematch.grid_power == 6 and rematch.max_grid_power == 6 and
        !List.any(rematch.enemies, |e| e.hp != 1) and
        Str.contains(rematch.notice, "Rematch") and
        List.len(RunHistory.ghosts_on_floor(rematch.ledger, 1)) == 1 and
        Str.contains(select_late.notice, "no squad to select") and
        select_late.selected == lost.selected
}

# 44. Seed range is enforced (no silent wrap), jumping seed mid-run logs
# the abandoned run, and moving onto your own tile does not spend the move
expect {
    played = update(init(0), 1, "end")
    bad_seed = update(played, 1, "seed 1000000")
    jumped = update(played, 1, "seed 42")
    seeded = update(init(0), 1, "seed 5")
    own_tile = update(init(0), 1, "move 1 1")
    then_moved = update(own_tile, 1, "move 1 2")
    Str.contains(bad_seed.notice, "Seed must be 0-999999") and
        bad_seed.seed == 0 and bad_seed.turn == 1 and
        jumped.seed == 42 and List.len(jumped.ledger.attempts) == 1 and
        seeded.seed == 5 and snapshot(restore(snapshot(seeded))) == snapshot(seeded) and
        snapshot(restore(snapshot(jumped))) == snapshot(jumped) and
        Str.contains(own_tile.notice, "already at (1,1)") and
        match find_mech(then_moved.mechs, 1) {
            Ok(u) => u.x == 1 and u.y == 2 and u.moved
            Err(_) => Bool.False
        }
}

# 45. Legacy snapshots whose tape recorded button aliases verbatim still
# restore (replay canonicalises the tape); a tape edited without fixing
# the checksum still falls back to init(0)
expect {
    legacy = "BT1:0:${fnv1a_32_hex("0:[wait]")}:[wait]"
    restored = restore(legacy)
    tampered = "BT1:0:${fnv1a_32_hex("0:[wait]")}:wait"
    restored.tape == "wait" and restored.phase == "in_progress" and
        match find_mech(restored.mechs, 1) {
            Ok(u) => u.braced
            Err(_) => Bool.False
        } and
        model_eq(restore(tampered), init(0))
}

# 46. Quit is a recorded forfeit; priced debt survives undo/quit/reset/
# restore, and the redeploy eases (Relief 1) instead of repeating the loss
expect {
    played = run_cmds(init(0), ["hint", "move 1 2", "undo"])
    quit = update(played, 1, "quit")
    redeployed = update(quit, 1, "[next]")
    reset = run_cmds(redeployed, ["move 1 2", "reset"])
    restored = restore(snapshot(reset))
    played.debt == 35 and quit.phase == "lost" and quit.recorded and
        quit.last_cause == "forfeit" and quit.debt == 35 and
        redeployed.relief == 1 and redeployed.debt == 35 and
        redeployed.grid_power == 6 and !List.any(redeployed.enemies, |e| e.hp != 1) and
        reset.debt == 35 and reset.relief == 1 and
        List.len(reset.ledger.attempts) == 1 and
        model_eq(restored, reset) and restored.debt == 35 and restored.relief == 1
}

# 47. Junk is an ERROR with zero state change (snapshot byte-identical),
# and the fresh/default snapshot format is unchanged
expect {
    moved = update(init(0), 1, "move 1 2")
    junks = ["frobnicate", "end junk", "select 9", "select 1", "next", "quit junk", "", "move 1 2"]
    snapshot(init(0)) == "BT1:0:${fnv1a_32_hex("0:")}:" and
        List.all(junks, |j| {
            r = update(moved, 1, j)
            Str.starts_with(r.notice, "ERROR:") and snapshot(r) == snapshot(moved) and r.tape == moved.tape
        })
}

# 48. Shards cannot be farmed: re-clearing a claimed sector pays 0, and
# turn-0 forfeits pay no consolation however often they repeat
expect {
    e_solo : Enemy
    e_solo = { id: 1, kind: Raider, name: "Last", x: 3, y: 2, hp: 2, max_hp: 2, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    cleared = run_cmds({ ..init(0), enemies: [e_solo] }, ["select 3", "move 1 2", "fire east"])
    again = run_cmds({ ..update(cleared, 1, "retry"), enemies: [e_solo] }, ["select 3", "move 1 2", "fire east"])
    forfeits = run_cmds(init(0), ["quit", "next", "quit", "next"])
    cleared.profile.currency > 0 and again.phase == "sector_cleared" and
        again.profile.currency == cleared.profile.currency and
        Str.contains(again.notice, "already claimed") and
        forfeits.profile.currency == 0 and forfeits.relief == 2 and forfeits.phase == "in_progress"
}

# 49. A bare redirect pays no points, so shoving an enemy back and forth
# across its intent line cannot farm score
expect {
    e : Enemy
    e = { id: 1, kind: Raider, name: "Raider#1", x: 3, y: 2, hp: 3, max_hp: 3, atk_dmg: 1, intent_dir: West, intent_range: 1 }
    tiles = build_sector_tiles(0, 1) |> set_tile(3, 1, Floor)
    res = displace_enemy({ ..init(0), tiles, enemies: [e] }, 1, North)
    res.model.tactics.redirects == 1 and res.model.score == 0
}

# 50. Buttons are verbatim lowercase and state-aware: aimed directions,
# seal only on a valve, no dead next/retry mid-sector, overlay navigation
expect {
    aimed = run_cmds(init(0), ["select 3", "move 1 2"])
    rendered = view(aimed)
    overlay = view(update(init(0), 1, "[help]"))
    Str.contains(rendered, "[fire-east]") and Str.contains(rendered, "[push-east]") and
        Str.contains(rendered, "[seal]") and Str.contains(rendered, "[undo]") and
        !Str.contains(rendered, "[3]") and !Str.contains(rendered, "[next]") and
        !Str.contains(rendered, "[retry]") and !Str.contains(rendered, "[Fire") and
        Str.contains(overlay, "Buttons: [back] [legend] [history] [graph]") and
        update(aimed, 1, "[seal]").tactics.valves_sealed == 1
}

# 51. Debt prices the grade: three hints at score 0 leave effective 0
# and the SCORE/GRADE lines say so
expect {
    hinted = run_cmds(init(0), ["hint", "route", "hint"])
    hinted.debt == 45 and effective_score(hinted) == 0 and
        Str.contains(view(hinted), "SCORE: 0 effective (raw 0 - debt 45)") and
        Str.contains(view(hinted), "GRADE: C")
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
