import lib.RocNum
import lib.RocText
import replay.Overlay
import primitives.Cohort

## Well Plunge — Downwell-inspired vertical shaft descent roguelike.
## Pure, deterministic, escape-free 8-platform Roc game featuring recoil
## gunboots (ammo refills on landing and stomps), aerial stomp combo chains,
## destructible sandstone blocks, wall gems, enemy archetypes (Bat, Turtle,
## Jellyfish), four depth zones, side shop caverns with boot/stat upgrades,
## persistent best/history across retries, canonical versioned snapshot/restore,
## and id.replay-overlay/v1 multi-attempt timelines.

Tile : [
    Empty,
    Solid,
    Block,
    Gem,
    Spike,
    ShopDoor,
]

EnemyKind : [
    Bat,
    Turtle,
    Jelly,
]

Enemy : {
    id : U64,
    kind : EnemyKind,
    x : U64,
    y : U64,
    hp : U64,
    dir : U64,
}

Row : {
    y : U64,
    tiles : List(Tile),
}

RunSummary : {
    attempt : U64,
    seed : U64,
    depth : U64,
    score : U64,
    best_combo : U64,
    phase : Str,
}

Model : {
    seed : U64,
    base_seed : U64,
    attempt : U64,
    tick : U64,
    player_x : U64,
    player_y : U64,
    max_depth_run : U64,
    hp : U64,
    max_hp : U64,
    ammo : U64,
    max_ammo : U64,
    boot_style : Str,
    magnet_level : U64,
    gems : U64,
    score : U64,
    combo : U64,
    best_combo : U64,
    on_ground : Bool,
    invuln_ticks : U64,
    kills : U64,
    stomps : U64,
    shots_fired : U64,
    blocks_broken : U64,
    shop_buys : U64,
    in_shop : Bool,
    rows : List(Row),
    enemies : List(Enemy),
    generated_to : U64,
    next_enemy_id : U64,
    over : Bool,
    phase : Str,
    last_cause : Str,
    best_score : U64,
    best_depth : U64,
    best_combo_ever : U64,
    wins : U64,
    history : List(RunSummary),
    current_frames : List(Overlay.Frame),
    timeline : Overlay.Timeline,
    command_log : List(Str),
    inspect : Str,
    notice : Str,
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
# Constants & Tuning
# ---------------------------------------------------------------------------

seed_mod : U64
seed_mod = 1000000

shaft_width : U64
shaft_width = 9

view_rows : U64
view_rows = 12

win_depth : U64
win_depth = 100

zone_height : U64
zone_height = 25

shop_interval : U64
shop_interval = 20

max_command_log : U64
max_command_log = 4096

max_history : U64
max_history = 16

start_hp : U64
start_hp = 4

cap_hp : U64
cap_hp = 8

start_ammo : U64
start_ammo = 8

cap_ammo : U64
cap_ammo = 16

cap_magnet : U64
cap_magnet = 3

cost_hp : U64
cost_hp = 15

cost_ammo : U64
cost_ammo = 20

cost_shotgun : U64
cost_shotgun = 30

cost_laser : U64
cost_laser = 35

cost_magnet : U64
cost_magnet = 25

zone_index : U64 -> U64
zone_index = |depth| {
    z = depth / zone_height + 1
    if z > 4 { 4 } else { z }
}

zone_name : U64 -> Str
zone_name = |depth| match zone_index(depth) {
    1 => "Cavern"
    2 => "Catacombs"
    3 => "Aquifer"
    _ => "Abyssal Core"
}

is_shop_row : U64 -> Bool
is_shop_row = |y| y > 0 and y < win_depth and (y % shop_interval) == 0

boot_ammo_cost : Str -> U64
boot_ammo_cost = |style|
    if style == "shotgun" or style == "laser" {
        2
    } else {
        1
    }

boot_label : Str -> Str
boot_label = |style|
    if style == "shotgun" {
        "Shotgun"
    } else if style == "laser" {
        "Laser"
    } else {
        "Standard"
    }

# ---------------------------------------------------------------------------
# Deterministic Integer PRNG & Procedural Shaft Generation
# ---------------------------------------------------------------------------

mix_u64 : U64, U64 -> U64
mix_u64 = |a, b| {
    am = a % 2147483647
    bm = b % 2147483647
    x = (am * 1664525 + bm * 22695477 + 1013904223) % 2147483647
    ((x / 17) + x * 48271) % 2147483647
}

row_rng : U64, U64, U64 -> U64
row_rng = |seed, y, salt| mix_u64(seed + y * 97 + 13, y * 31 + salt * 53 + 7)

empty_row_tiles : List(Tile)
empty_row_tiles = List.repeat(Empty, shaft_width)

is_solid_tile : Tile -> Bool
is_solid_tile = |t| match t {
    Solid | Block => Bool.True
    _ => Bool.False
}

generate_row_and_enemies : U64, U64, U64 -> { row : Row, enemies : List(Enemy), next_id : U64 }
generate_row_and_enemies = |seed, y, next_id| {
    if y <= 2 {
        # Safe entry chamber at the top of the well.
        tiles = if y == 1 {
            [Solid, Solid, Empty, Empty, Empty, Empty, Empty, Solid, Solid]
        } else {
            empty_row_tiles
        }
        { row: { y, tiles }, enemies: [], next_id }
    } else if y == win_depth {
        # Open victory chamber / bottom landing at depth 100.
        { row: { y, tiles: empty_row_tiles }, enemies: [], next_id }
    } else if y > win_depth {
        # Indestructible solid bedrock floor below depth 100.
        tiles = List.repeat(Solid, shaft_width)
        { row: { y, tiles }, enemies: [], next_id }
    } else if is_shop_row(y) {
        # Side shop cavern doorway on the left wall with open central shaft.
        tiles = [Solid, ShopDoor, Empty, Empty, Empty, Empty, Empty, Solid, Solid]
        { row: { y, tiles }, enemies: [], next_id }
    } else if y > 1 and is_shop_row(y - 1) {
        # Safe floor under the shop doorway so the diver can stand and enter.
        tiles = [Solid, Solid, Solid, Empty, Empty, Empty, Empty, Empty, Solid]
        { row: { y, tiles }, enemies: [], next_id }
    } else {
        zone = zone_index(y)
        # Guaranteed 2-column vertical passage so every row is traversable.
        gap_col = 1 + (row_rng(seed, y, 1) % (shaft_width - 3))
        is_ledge_row = (y % 3) == 0 or (row_rng(seed, y, 2) % 10) < (3 + zone)
        tiles = List.map_with_index(empty_row_tiles, |_, cx| {
            r = row_rng(seed, y, 10 + cx) % 100
            if cx == gap_col or cx == gap_col + 1 {
                if r < 14 { Gem } else { Empty }
            } else if is_ledge_row {
                if r < 24 {
                    Solid
                } else if r < 52 {
                    Block
                } else if r < 60 and zone >= 1 {
                    Spike
                } else if r < 74 {
                    Gem
                } else {
                    Empty
                }
            } else {
                if r < 14 {
                    Block
                } else if r < 26 {
                    Gem
                } else {
                    Empty
                }
            }
        })
        # Spawn 0..2 enemies in empty cells depending on zone density.
        spawn_roll = row_rng(seed, y, 40) % 100
        spawn_threshold = 42 + zone * 10
        if spawn_roll < spawn_threshold {
            ex1 = row_rng(seed, y, 41) % shaft_width
            t1 = match List.get(tiles, ex1) {
                Ok(t) => t
                Err(_) => Solid
            }
            if t1 == Empty {
                kind1 = pick_enemy_kind(seed, y, zone, 42)
                hp1 = if kind1 == Turtle { 2 } else { 1 }
                dir1 = row_rng(seed, y, 43) % 2
                e1 : Enemy
                e1 = { id: next_id, kind: kind1, x: ex1, y, hp: hp1, dir: dir1 }
                # Optional second enemy in deeper zones.
                second_roll = row_rng(seed, y, 44) % 100
                if zone >= 3 and second_roll < 35 {
                    ex2 = (ex1 + 3 + (row_rng(seed, y, 45) % 4)) % shaft_width
                    t2 = match List.get(tiles, ex2) {
                        Ok(t) => t
                        Err(_) => Solid
                    }
                    if t2 == Empty and ex2 != ex1 {
                        kind2 = pick_enemy_kind(seed, y, zone, 46)
                        hp2 = if kind2 == Turtle { 2 } else { 1 }
                        dir2 = row_rng(seed, y, 47) % 2
                        e2 : Enemy
                        e2 = { id: next_id + 1, kind: kind2, x: ex2, y, hp: hp2, dir: dir2 }
                        { row: { y, tiles }, enemies: [e1, e2], next_id: next_id + 2 }
                    } else {
                        { row: { y, tiles }, enemies: [e1], next_id: next_id + 1 }
                    }
                } else {
                    { row: { y, tiles }, enemies: [e1], next_id: next_id + 1 }
                }
            } else {
                { row: { y, tiles }, enemies: [], next_id }
            }
        } else {
            { row: { y, tiles }, enemies: [], next_id }
        }
    }
}

pick_enemy_kind : U64, U64, U64, U64 -> EnemyKind
pick_enemy_kind = |seed, y, zone, salt| {
    r = row_rng(seed, y, salt) % 100
    if zone == 1 {
        if r < 80 { Bat } else { Jelly }
    } else if zone == 2 {
        if r < 45 { Bat } else if r < 85 { Turtle } else { Jelly }
    } else if zone == 3 {
        if r < 30 { Bat } else if r < 60 { Turtle } else { Jelly }
    } else {
        if r < 30 { Bat } else if r < 68 { Turtle } else { Jelly }
    }
}

ensure_generated : Model, U64 -> Model
ensure_generated = |m, target_y| {
    capped = RocNum.min_u64(target_y, win_depth + 2)
    if m.generated_to >= capped {
        m
    } else {
        gen_loop(m, capped)
    }
}

gen_loop : Model, U64 -> Model
gen_loop = |m, limit| {
    if m.generated_to >= limit {
        m
    } else {
        next_y = m.generated_to
        gen = generate_row_and_enemies(m.seed, next_y, m.next_enemy_id)
        updated = {
            ..m,
            rows: List.append(m.rows, gen.row),
            enemies: List.concat(m.enemies, gen.enemies),
            generated_to: next_y + 1,
            next_enemy_id: gen.next_id,
        }
        gen_loop(updated, limit)
    }
}

tile_at : List(Row), U64, U64 -> Tile
tile_at = |rows, x, y| {
    if x >= shaft_width {
        Solid
    } else {
        match List.get(rows, y) {
            Ok(row) => match List.get(row.tiles, x) {
                Ok(t) => t
                Err(_) => Solid
            }
            Err(_) => Empty
        }
    }
}

set_tile : List(Row), U64, U64, Tile -> List(Row)
set_tile = |rows, x, y, new_tile| {
    if x >= shaft_width {
        rows
    } else {
        match List.get(rows, y) {
            Ok(row) => {
                new_tiles = match List.set(row.tiles, x, new_tile) {
                    Ok(ts) => ts
                    Err(_) => row.tiles
                }
                match List.set(rows, y, { ..row, tiles: new_tiles }) {
                    Ok(rs) => rs
                    Err(_) => rows
                }
            }
            Err(_) => rows
        }
    }
}

enemy_at : List(Enemy), U64, U64 -> Try(Enemy, [None])
enemy_at = |enemies, x, y| {
    List.fold(enemies, Err(None), |acc, e| {
        match acc {
            Ok(_) => acc
            Err(_) => if e.x == x and e.y == y { Ok(e) } else { Err(None) }
        }
    })
}

remove_enemy_by_id : List(Enemy), U64 -> List(Enemy)
remove_enemy_by_id = |enemies, eid| List.keep_if(enemies, |e| e.id != eid)

damage_enemy_by_id : List(Enemy), U64, U64 -> { enemies : List(Enemy), killed : Bool, kind : EnemyKind }
damage_enemy_by_id = |enemies, eid, dmg| {
    List.fold(enemies, { enemies: [], killed: Bool.False, kind: Bat }, |acc, e| {
        if e.id == eid {
            if e.hp <= dmg {
                { enemies: acc.enemies, killed: Bool.True, kind: e.kind }
            } else {
                { ..acc, enemies: List.append(acc.enemies, { ..e, hp: e.hp - dmg }), kind: e.kind }
            }
        } else {
            { ..acc, enemies: List.append(acc.enemies, e) }
        }
    })
}

# ---------------------------------------------------------------------------
# Initialization & Persistent Run History / Replay Overlay
# ---------------------------------------------------------------------------

frame_of : U64, U64, U64, Str -> Overlay.Frame
frame_of = |tick, x, y, state| {
    tick,
    x: U64.to_i64_wrap(x),
    y: U64.to_i64_wrap(y),
    state,
}

init : U64 -> Model
init = |raw_seed| {
    seed = raw_seed % seed_mod
    base : Model
    base = { difficulty: "normal",
        seed,
        base_seed: seed,
        attempt: 1,
        tick: 0,
        player_x: 4,
        player_y: 0,
        max_depth_run: 0,
        hp: start_hp,
        max_hp: start_hp,
        ammo: start_ammo,
        max_ammo: start_ammo,
        boot_style: "standard",
        magnet_level: 0,
        gems: 0,
        score: 0,
        combo: 0,
        best_combo: 0,
        on_ground: Bool.False,
        invuln_ticks: 0,
        kills: 0,
        stomps: 0,
        shots_fired: 0,
        blocks_broken: 0,
        shop_buys: 0,
        in_shop: Bool.False,
        rows: [],
        enemies: [],
        generated_to: 0,
        next_enemy_id: 1,
        over: Bool.False,
        phase: "playing",
        last_cause: "",
        best_score: 0,
        best_depth: 0,
        best_combo_ever: 0,
        wins: 0,
        history: [],
        current_frames: [frame_of(0, 4, 0, "start")],
        timeline: Overlay.empty,
        command_log: [],
        inspect: "",
        notice: "Plunge to 100m! [left]/[right]/[fall] move, [shoot] gunboots, [shop] at caverns.",
    }
    ensure_generated(base, view_rows + 8)
}

stdio_init : U64 -> Model
stdio_init = init

archive_attempt : Model -> Overlay.Timeline
archive_attempt = |m| {
    if List.len(m.current_frames) == 0 and !m.over {
        m.timeline
    } else {
        outcome : Overlay.Outcome
        outcome = if m.phase == "won" {
            Cleared
        } else if m.phase == "dead" {
            cause = if m.last_cause == "" { "hazard" } else { m.last_cause }
            Failed({
                tick: m.tick,
                x: U64.to_i64_wrap(m.player_x),
                y: U64.to_i64_wrap(m.player_y),
                cause,
            })
        } else {
            Failed({
                tick: m.tick,
                x: U64.to_i64_wrap(m.player_x),
                y: U64.to_i64_wrap(m.player_y),
                cause: "abandoned",
            })
        }
        att : Overlay.Attempt
        att = {
            attempt_id: "a${m.attempt.to_str()}",
            player_id: "p1",
            label: "Run #${m.attempt.to_str()} (s${m.seed.to_str()} ${m.max_depth_run.to_str()}m)",
            seed: m.seed,
            frames: m.current_frames,
            outcome,
        }
        Overlay.add_attempt(m.timeline, att)
    }
}

effective_timeline : Model -> Overlay.Timeline
effective_timeline = |m| archive_attempt(m)

append_history : Model -> List(RunSummary)
append_history = |m| {
    if m.tick == 0 and !m.over {
        m.history
    } else {
        entry : RunSummary
        entry = {
            attempt: m.attempt,
            seed: m.seed,
            depth: m.max_depth_run,
            score: m.score,
            best_combo: m.best_combo,
            phase: m.phase,
        }
        next_h = List.append(m.history, entry)
        len = List.len(next_h)
        if len > max_history {
            List.sublist(next_h, { start: len - max_history, len: max_history })
        } else {
            next_h
        }
    }
}

sync_bests : Model -> Model
sync_bests = |m| {
    best_score = RocNum.max_u64(m.best_score, m.score)
    best_depth = RocNum.max_u64(m.best_depth, m.max_depth_run)
    best_combo_ever = RocNum.max_u64(m.best_combo_ever, m.best_combo)
    { ..m, best_score, best_depth, best_combo_ever }
}

start_new_run : Model, U64, Str, Str -> Model
start_new_run = |m, next_seed, log_entry, note| {
    synced = sync_bests(m)
    fresh_base = init(next_seed)
    {
        ..fresh_base,
        base_seed: synced.base_seed,
        attempt: synced.attempt + 1,
        best_score: synced.best_score,
        best_depth: synced.best_depth,
        best_combo_ever: synced.best_combo_ever,
        wins: synced.wins,
        history: append_history(synced),
        timeline: archive_attempt(synced),
        command_log: append_log(synced.command_log, log_entry),
        notice: note,
    }
}

append_log : List(Str), Str -> List(Str)
append_log = |log, cmd| {
    if List.len(log) >= max_command_log {
        log
    } else {
        List.append(log, cmd)
    }
}

# ---------------------------------------------------------------------------
# Gameplay Mechanics: Collection, Combo Cashout, Damage, Movement, Gunboots
# ---------------------------------------------------------------------------

collect_gems_at : Model -> Model
collect_gems_at = |m| {
    # Always collect gem on player's own tile, plus magnet radius if upgraded.
    rad = m.magnet_level
    min_x = RocNum.sub_floor(m.player_x, rad)
    max_x = RocNum.min_u64(m.player_x + rad, shaft_width - 1)
    min_y = RocNum.sub_floor(m.player_y, rad)
    max_y = RocNum.min_u64(m.player_y + rad, win_depth)
    collect_y_loop(m, min_y, max_y, min_x, max_x, rad)
}

collect_y_loop : Model, U64, U64, U64, U64, U64 -> Model
collect_y_loop = |m, cy, max_y, min_x, max_x, rad| {
    if cy > max_y {
        m
    } else {
        m2 = collect_x_loop(m, cy, min_x, max_x, rad)
        collect_y_loop(m2, cy + 1, max_y, min_x, max_x, rad)
    }
}

collect_x_loop : Model, U64, U64, U64, U64 -> Model
collect_x_loop = |m, cy, cx, max_x, rad| {
    if cx > max_x {
        m
    } else {
        dist = RocNum.abs_diff(cx, m.player_x) + RocNum.abs_diff(cy, m.player_y)
        m2 = if dist <= rad and tile_at(m.rows, cx, cy) == Gem {
            {
                ..m,
                rows: set_tile(m.rows, cx, cy, Empty),
                gems: m.gems + 3,
                score: m.score + 15,
            }
        } else {
            m
        }
        collect_x_loop(m2, cy, cx + 1, max_x, rad)
    }
}

apply_landing : Model, Str -> Model
apply_landing = |m, base_note| {
    reloaded = { ..m, on_ground: Bool.True, ammo: m.max_ammo }
    if reloaded.combo >= 8 {
        healed = RocNum.min_u64(reloaded.hp + 1, reloaded.max_hp)
        {
            ..reloaded,
            hp: healed,
            score: reloaded.score + 100,
            combo: 0,
            notice: "${base_note} COMBO x${reloaded.combo.to_str()} cashout: +1 HP, +100 pts! Ammo refilled.",
        }
    } else if reloaded.combo >= 5 {
        {
            ..reloaded,
            gems: reloaded.gems + 15,
            score: reloaded.score + 50,
            combo: 0,
            notice: "${base_note} COMBO x${reloaded.combo.to_str()} cashout: +15 gems, +50 pts! Ammo refilled.",
        }
    } else if reloaded.combo >= 3 {
        {
            ..reloaded,
            gems: reloaded.gems + 5,
            score: reloaded.score + 25,
            combo: 0,
            notice: "${base_note} COMBO x${reloaded.combo.to_str()} cashout: +5 gems, +25 pts! Ammo refilled.",
        }
    } else {
        {
            ..reloaded,
            combo: 0,
            notice: base_note,
        }
    }
}

hurt_player : Model, Str, Str -> Model
hurt_player = |m, cause, msg| {
    if m.invuln_ticks > 0 or m.over {
        m
    } else {
        next_hp = RocNum.sub_floor(m.hp, 1)
        if next_hp == 0 {
            dead_m = sync_bests({
                ..m,
                hp: 0,
                combo: 0,
                over: Bool.True,
                phase: "dead",
                last_cause: cause,
                notice: "${msg} You fell at ${m.player_y.to_str()}m! [reset] retry or [next] new well.",
            })
            dead_m
        } else {
            {
                ..m,
                hp: next_hp,
                combo: 0,
                invuln_ticks: 2,
                last_cause: cause,
                notice: "${msg} (-1 HP, ${next_hp.to_str()}/${m.max_hp.to_str()} left, combo reset).",
            }
        }
    }
}

step_enemies : Model -> Model
step_enemies = |m| {
    if m.over or m.in_shop {
        m
    } else {
        res = List.fold(m.enemies, { enemies: [], hit_cause: "", hit_msg: "" }, |acc, e| {
            if RocNum.abs_diff(e.y, m.player_y) > 10 {
                { ..acc, enemies: List.append(acc.enemies, e) }
            } else {
                moved = move_one_enemy(e, m.rows, m.tick)
                if moved.x == m.player_x and moved.y == m.player_y {
                    cname = enemy_name(moved.kind)
                    {
                        enemies: List.append(acc.enemies, moved),
                        hit_cause: "enemy_${cname}",
                        hit_msg: "Hit by ${cname}!",
                    }
                } else {
                    { ..acc, enemies: List.append(acc.enemies, moved) }
                }
            }
        })
        m2 = { ..m, enemies: res.enemies }
        if res.hit_cause != "" {
            hurt_player(m2, res.hit_cause, res.hit_msg)
        } else {
            m2
        }
    }
}

enemy_name : EnemyKind -> Str
enemy_name = |k| match k {
    Bat => "bat"
    Turtle => "turtle"
    Jelly => "jellyfish"
}

move_one_enemy : Enemy, List(Row), U64 -> Enemy
move_one_enemy = |e, rows, tick| {
    should_move = match e.kind {
        Jelly => (tick % 2) == 0
        _ => Bool.True
    }
    if !should_move {
        e
    } else {
        going_right = e.dir == 1
        can_step = if going_right { e.x + 1 < shaft_width } else { e.x > 0 }
        if !can_step {
            { ..e, dir: if going_right { 0 } else { 1 } }
        } else {
            nx = if going_right { e.x + 1 } else { e.x - 1 }
            target_tile = tile_at(rows, nx, e.y)
            below_tile = tile_at(rows, nx, e.y + 1)
            valid = match e.kind {
                Turtle => target_tile == Empty and is_solid_tile(below_tile)
                _ => target_tile == Empty
            }
            if valid {
                { ..e, x: nx }
            } else {
                { ..e, dir: if going_right { 0 } else { 1 } }
            }
        }
    }
}

finalize_turn : Model, Str, Str -> Model
finalize_turn = |m, frame_state, log_cmd| {
    m_gen = ensure_generated(m, m.player_y + view_rows + 6)
    m_col = collect_gems_at(m_gen)
    next_tick = m_col.tick + 1
    next_invuln = RocNum.sub_floor(m_col.invuln_ticks, 1)
    # Award depth progress score for new deepest row reached.
    depth_gain = if m_col.player_y > m_col.max_depth_run {
        (m_col.player_y - m_col.max_depth_run) * 2
    } else {
        0
    }
    next_max_depth = RocNum.max_u64(m_col.max_depth_run, m_col.player_y)
    m_prog = {
        ..m_col,
        tick: next_tick,
        invuln_ticks: next_invuln,
        max_depth_run: next_max_depth,
        score: m_col.score + depth_gain,
    }
    # Check victory at well floor.
    m_win = if !m_prog.over and m_prog.player_y >= win_depth {
        sync_bests({
            ..m_prog,
            score: m_prog.score + 500,
            over: Bool.True,
            phase: "won",
            wins: m_prog.wins + 1,
            notice: "WELL FLOOR REACHED (100m)! +500 win bonus! [next] new well or [reset] replay.",
        })
    } else {
        m_prog
    }
    m_ai = step_enemies(m_win)
    m_shop_hint = if !m_ai.over and !m_ai.in_shop and is_shop_row(m_ai.player_y) {
        { ..m_ai, notice: "${m_ai.notice} [shop] cavern open at ${m_ai.player_y.to_str()}m!" }
    } else {
        m_ai
    }
    m_sync = sync_bests(m_shop_hint)
    fstate = if m_sync.phase == "won" {
        "won"
    } else if m_sync.phase == "dead" {
        "dead"
    } else {
        frame_state
    }
    {
        ..m_sync,
        current_frames: List.append(m_sync.current_frames, frame_of(m_sync.tick, m_sync.player_x, m_sync.player_y, fstate)),
        command_log: append_log(m_sync.command_log, log_cmd),
    }
}

do_move : Model, I64, Bool, Str -> Model
do_move = |m, dx, is_jump, canonical| {
    # Horizontal target
    nx = if dx < 0 {
        if m.player_x > 0 { m.player_x - 1 } else { 0 }
    } else if dx > 0 {
        if m.player_x + 1 < shaft_width { m.player_x + 1 } else { shaft_width - 1 }
    } else {
        m.player_x
    }
    horiz_blocked = is_solid_tile(tile_at(m.rows, nx, m.player_y))
    px = if horiz_blocked { m.player_x } else { nx }
    if is_jump {
        if m.on_ground and m.player_y > 0 and !is_solid_tile(tile_at(m.rows, px, m.player_y - 1)) {
            jumped = {
                ..m,
                player_x: px,
                player_y: m.player_y - 1,
                on_ground: Bool.False,
                notice: "Hopped upward to (${px.to_str()},${(m.player_y - 1).to_str()}m).",
            }
            finalize_turn(jumped, "jump", canonical)
        } else if m.ammo >= boot_ammo_cost(m.boot_style) {
            # Airborne jump auto-fires gunboots!
            do_shoot(m, canonical)
        } else {
            do_descend(m, px, "Out of ammo to hover; plunging!", canonical)
        }
    } else {
        do_descend(m, px, "", canonical)
    }
}

do_descend : Model, U64, Str, Str -> Model
do_descend = |m, px, prefix_note, canonical| {
    ny = m.player_y + 1
    # Check enemy directly below at (px, ny) for stomp!
    match enemy_at(m.enemies, px, ny) {
        Ok(e) => {
            if e.kind == Turtle {
                # Armored turtle has a spiky shell!
                m_moved = { ..m, player_x: px, on_ground: Bool.False }
                m_hurt = hurt_player(m_moved, "turtle_spikes", "Spiky turtle shell! Shoot turtles with gunboots.")
                finalize_turn(m_hurt, "hurt", canonical)
            } else {
                # Stomp Bat or Jellyfish: kill enemy, refill ammo, increment aerial combo, bounce/hover!
                next_combo = m.combo + 1
                next_best_combo = RocNum.max_u64(m.best_combo, next_combo)
                base_gems = if e.kind == Jelly { 5 } else { 3 }
                gem_gain = base_gems + m.magnet_level * 2 + next_combo
                pts = (if e.kind == Jelly { 35 } else { 25 }) * next_combo
                stomped = {
                    ..m,
                    player_x: px,
                    enemies: remove_enemy_by_id(m.enemies, e.id),
                    ammo: m.max_ammo,
                    combo: next_combo,
                    best_combo: next_best_combo,
                    kills: m.kills + 1,
                    stomps: m.stomps + 1,
                    gems: m.gems + gem_gain,
                    score: m.score + pts,
                    on_ground: Bool.False,
                    notice: "STOMP ${enemy_name(e.kind)}! Combo x${next_combo.to_str()}, +${pts.to_str()} pts, +${gem_gain.to_str()} gems, ammo full!",
                }
                finalize_turn(stomped, "stomp", canonical)
            }
        }
        Err(_) => {
            below = tile_at(m.rows, px, ny)
            if is_solid_tile(below) {
                # Land on solid ledge/block at (px, m.player_y)
                landed_base = { ..m, player_x: px }
                note = if prefix_note != "" {
                    prefix_note
                } else {
                    "Landed on ledge at (${px.to_str()},${m.player_y.to_str()}m)."
                }
                landed = apply_landing(landed_base, note)
                # Check if standing on spike at (px, m.player_y)
                checked = if tile_at(landed.rows, px, landed.player_y) == Spike {
                    hurt_player(landed, "spike", "Stepped on spikes!")
                } else {
                    landed
                }
                finalize_turn(checked, "land", canonical)
            } else {
                # Fall into (px, ny)
                fallen = {
                    ..m,
                    player_x: px,
                    player_y: ny,
                    on_ground: Bool.False,
                    notice: if prefix_note != "" {
                        prefix_note
                    } else {
                        "Plunged to ${ny.to_str()}m (${zone_name(ny)})."
                    },
                }
                # Check if new tile is Spike
                after_spike = if tile_at(fallen.rows, px, ny) == Spike {
                    hurt_player(fallen, "spike", "Impaled on cavern spikes!")
                } else {
                    fallen
                }
                # Check if resting on ground at ny + 1
                after_land = if !after_spike.over and is_solid_tile(tile_at(after_spike.rows, px, ny + 1)) {
                    apply_landing(after_spike, after_spike.notice)
                } else {
                    after_spike
                }
                finalize_turn(after_land, "fall", canonical)
            }
        }
    }
}

ShotResult : {
    rows : List(Row),
    enemies : List(Enemy),
    kills : U64,
    blocks : U64,
    gems : U64,
    score : U64,
    hits : U64,
}

fire_column : ShotResult, U64, U64, U64, U64, Bool, U64, U64 -> ShotResult
fire_column = |acc, cx, cy, max_y, dmg, pierce, magnet_lvl, combo_base| {
    if cy > max_y or cy > win_depth {
        acc
    } else {
        # Check enemy first
        match enemy_at(acc.enemies, cx, cy) {
            Ok(e) => {
                dmg_res = damage_enemy_by_id(acc.enemies, e.id, dmg)
                next_kills = acc.kills + (if dmg_res.killed { 1 } else { 0 })
                gem_add = if dmg_res.killed {
                    (if dmg_res.kind == Turtle { 6 } else if dmg_res.kind == Jelly { 5 } else { 3 }) + magnet_lvl * 2
                } else {
                    0
                }
                pts_add = if dmg_res.killed {
                    (if dmg_res.kind == Turtle { 40 } else { 25 }) * RocNum.max_u64(1, combo_base + next_kills)
                } else {
                    10
                }
                updated = {
                    ..acc,
                    enemies: dmg_res.enemies,
                    kills: next_kills,
                    gems: acc.gems + gem_add,
                    score: acc.score + pts_add,
                    hits: acc.hits + 1,
                }
                if pierce {
                    fire_column(updated, cx, cy + 1, max_y, dmg, pierce, magnet_lvl, combo_base)
                } else {
                    updated
                }
            }
            Err(_) => {
                t = tile_at(acc.rows, cx, cy)
                match t {
                    Solid => acc
                    Block => {
                        updated = {
                            ..acc,
                            rows: set_tile(acc.rows, cx, cy, Empty),
                            blocks: acc.blocks + 1,
                            gems: acc.gems + 1,
                            score: acc.score + 10,
                            hits: acc.hits + 1,
                        }
                        if pierce {
                            fire_column(updated, cx, cy + 1, max_y, dmg, pierce, magnet_lvl, combo_base)
                        } else {
                            updated
                        }
                    }
                    Gem => {
                        updated = {
                            ..acc,
                            rows: set_tile(acc.rows, cx, cy, Empty),
                            gems: acc.gems + 3,
                            score: acc.score + 15,
                        }
                        fire_column(updated, cx, cy + 1, max_y, dmg, pierce, magnet_lvl, combo_base)
                    }
                    _ => fire_column(acc, cx, cy + 1, max_y, dmg, pierce, magnet_lvl, combo_base)
                }
            }
        }
    }
}

do_shoot : Model, Str -> Model
do_shoot = |m, canonical| {
    cost = boot_ammo_cost(m.boot_style)
    if m.ammo < cost {
        do_descend(m, m.player_x, "Click! Gunboots need ${cost.to_str()} ammo (have ${m.ammo.to_str()}).", canonical)
    } else {
        m_gen = ensure_generated(m, m.player_y + view_rows + 6)
        init_res : ShotResult
        init_res = {
            rows: m_gen.rows,
            enemies: m_gen.enemies,
            kills: 0,
            blocks: 0,
            gems: 0,
            score: 0,
            hits: 0,
        }
        shot = if m_gen.boot_style == "shotgun" {
            cols = shotgun_cols(m_gen.player_x)
            List.fold(cols, init_res, |acc, cx| {
                fire_column(acc, cx, m_gen.player_y + 1, m_gen.player_y + 3, 2, Bool.False, m_gen.magnet_level, m_gen.combo)
            })
        } else if m_gen.boot_style == "laser" {
            fire_column(init_res, m_gen.player_x, m_gen.player_y + 1, m_gen.player_y + 6, 2, Bool.True, m_gen.magnet_level, m_gen.combo)
        } else {
            fire_column(init_res, m_gen.player_x, m_gen.player_y + 1, m_gen.player_y + 4, 1, Bool.False, m_gen.magnet_level, m_gen.combo)
        }
        next_combo = if !m_gen.on_ground and shot.kills > 0 {
            m_gen.combo + shot.kills
        } else {
            m_gen.combo
        }
        next_best_combo = RocNum.max_u64(m_gen.best_combo, next_combo)
        fired = {
            ..m_gen,
            rows: shot.rows,
            enemies: shot.enemies,
            ammo: m_gen.ammo - cost,
            shots_fired: m_gen.shots_fired + 1,
            kills: m_gen.kills + shot.kills,
            blocks_broken: m_gen.blocks_broken + shot.blocks,
            gems: m_gen.gems + shot.gems,
            score: m_gen.score + shot.score,
            combo: next_combo,
            best_combo: next_best_combo,
            on_ground: Bool.False,
            notice: "${boot_label(m_gen.boot_style)} fired! Hits: ${shot.hits.to_str()}, kills: ${shot.kills.to_str()}, blocks: ${shot.blocks.to_str()} (ammo ${(m_gen.ammo - cost).to_str()}/${m_gen.max_ammo.to_str()}).",
        }
        finalize_turn(fired, "shoot", canonical)
    }
}

shotgun_cols : U64 -> List(U64)
shotgun_cols = |px| {
    if px == 0 {
        [0, 1]
    } else if px >= shaft_width - 1 {
        [shaft_width - 2, shaft_width - 1]
    } else {
        [px - 1, px, px + 1]
    }
}

# ---------------------------------------------------------------------------
# Side Shop Cavern Purchases
# ---------------------------------------------------------------------------

enter_shop : Model -> Model
enter_shop = |m| {
    if m.over {
        { ..m, notice: "ERROR: run ended (${m.phase}). Use [reset] or [next]." }
    } else if m.in_shop {
        { ..m, inspect: "", notice: "Already inside the Shop Cavern." }
    } else if !is_shop_row(m.player_y) {
        next_shop = ((m.player_y / shop_interval) + 1) * shop_interval
        { ..m, notice: "ERROR: no shop cavern here (next shop at ${next_shop.to_str()}m)." }
    } else {
        {
            ..m,
            in_shop: Bool.True,
            inspect: "",
            ammo: m.max_ammo,
            command_log: append_log(m.command_log, "shop"),
            notice: "Entered Shop Cavern at ${m.player_y.to_str()}m! Gems: ${m.gems.to_str()}. Choose an upgrade or [leave].",
        }
    }
}

leave_shop : Model -> Model
leave_shop = |m| {
    if !m.in_shop {
        { ..m, inspect: "", notice: "Returned to shaft view." }
    } else {
        {
            ..m,
            in_shop: Bool.False,
            inspect: "",
            ammo: m.max_ammo,
            command_log: append_log(m.command_log, "leave"),
            notice: "Left Shop Cavern with full ammo (${m.max_ammo.to_str()}). Keep plunging!",
        }
    }
}

buy_item : Model, Str -> Model
buy_item = |m, item| {
    if m.over {
        { ..m, notice: "ERROR: run ended (${m.phase})." }
    } else if !m.in_shop {
        { ..m, notice: "ERROR: enter a Shop Cavern first ([shop] at 20m/40m/60m/80m)." }
    } else if item == "hp" or item == "1" {
        if m.gems < cost_hp {
            { ..m, notice: "ERROR: need ${cost_hp.to_str()} gems for Vitality Draught (have ${m.gems.to_str()})." }
        } else if m.hp >= cap_hp and m.max_hp >= cap_hp {
            { ..m, notice: "ERROR: HP already at maximum (${cap_hp.to_str()})." }
        } else {
            next_max = if m.hp >= m.max_hp { RocNum.min_u64(m.max_hp + 1, cap_hp) } else { m.max_hp }
            next_hp = RocNum.min_u64(m.hp + 1, next_max)
            {
                ..m,
                gems: m.gems - cost_hp,
                hp: next_hp,
                max_hp: next_max,
                shop_buys: m.shop_buys + 1,
                command_log: append_log(m.command_log, "buy hp"),
                notice: "Bought Vitality Draught! HP ${next_hp.to_str()}/${next_max.to_str()} (gems: ${(m.gems - cost_hp).to_str()}).",
            }
        }
    } else if item == "ammo" or item == "2" {
        if m.gems < cost_ammo {
            { ..m, notice: "ERROR: need ${cost_ammo.to_str()} gems for Extended Mag (have ${m.gems.to_str()})." }
        } else if m.max_ammo >= cap_ammo {
            { ..m, notice: "ERROR: max ammo already capped at ${cap_ammo.to_str()}." }
        } else {
            next_max = RocNum.min_u64(m.max_ammo + 2, cap_ammo)
            {
                ..m,
                gems: m.gems - cost_ammo,
                max_ammo: next_max,
                ammo: next_max,
                shop_buys: m.shop_buys + 1,
                command_log: append_log(m.command_log, "buy ammo"),
                notice: "Bought Extended Mag! Max ammo now ${next_max.to_str()} (gems: ${(m.gems - cost_ammo).to_str()}).",
            }
        }
    } else if item == "shotgun" or item == "3" {
        if m.gems < cost_shotgun {
            { ..m, notice: "ERROR: need ${cost_shotgun.to_str()} gems for Shotgun Boots (have ${m.gems.to_str()})." }
        } else if m.boot_style == "shotgun" {
            { ..m, notice: "ERROR: Shotgun Boots already equipped." }
        } else {
            {
                ..m,
                gems: m.gems - cost_shotgun,
                boot_style: "shotgun",
                shop_buys: m.shop_buys + 1,
                command_log: append_log(m.command_log, "buy shotgun"),
                notice: "Equipped Shotgun Boots (3-wide blast, 2 ammo/shot)! Gems: ${(m.gems - cost_shotgun).to_str()}.",
            }
        }
    } else if item == "laser" or item == "4" {
        if m.gems < cost_laser {
            { ..m, notice: "ERROR: need ${cost_laser.to_str()} gems for Laser Boots (have ${m.gems.to_str()})." }
        } else if m.boot_style == "laser" {
            { ..m, notice: "ERROR: Laser Boots already equipped." }
        } else {
            {
                ..m,
                gems: m.gems - cost_laser,
                boot_style: "laser",
                shop_buys: m.shop_buys + 1,
                command_log: append_log(m.command_log, "buy laser"),
                notice: "Equipped Laser Boots (6-row piercing beam, 2 ammo/shot)! Gems: ${(m.gems - cost_laser).to_str()}.",
            }
        }
    } else if item == "magnet" or item == "5" {
        if m.gems < cost_magnet {
            { ..m, notice: "ERROR: need ${cost_magnet.to_str()} gems for Gem Magnet (have ${m.gems.to_str()})." }
        } else if m.magnet_level >= cap_magnet {
            { ..m, notice: "ERROR: Gem Magnet already at max level ${cap_magnet.to_str()}." }
        } else {
            next_mag = m.magnet_level + 1
            {
                ..m,
                gems: m.gems - cost_magnet,
                magnet_level: next_mag,
                shop_buys: m.shop_buys + 1,
                command_log: append_log(m.command_log, "buy magnet"),
                notice: "Upgraded Gem Magnet to Lv${next_mag.to_str()}! Gems: ${(m.gems - cost_magnet).to_str()}.",
            }
        }
    } else {
        { ..m, notice: "ERROR: unknown shop item '${item}'. Try: buy hp|ammo|shotgun|laser|magnet." }
    }
}

# ---------------------------------------------------------------------------
# Command Dispatch & Update
# ---------------------------------------------------------------------------

normalize_cmd : Str -> Str
normalize_cmd = |raw| RocText.lowercase(RocText.trim(raw))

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
id_raw_update = |m, _player_id, raw_input| {
    cmd = normalize_cmd(raw_input)
    if cmd == "" {
        { ..m, notice: "ERROR: empty command. Type [help] for controls." }
    } else if cmd == "help" or cmd == "?" or cmd == "menu" {
        next_i = if m.inspect == "help" { "" } else { "help" }
        { ..m, inspect: next_i, notice: "Viewing help reference." }
    } else if cmd == "legend" {
        next_i = if m.inspect == "legend" { "" } else { "legend" }
        { ..m, inspect: next_i, notice: "Viewing tile and enemy legend." }
    } else if cmd == "trace" or cmd == "replay" {
        next_i = if m.inspect == "trace" { "" } else { "trace" }
        { ..m, inspect: next_i, notice: "Viewing id.replay-overlay/v1 attempt trace." }
    } else if cmd == "records" {
        next_i = if m.inspect == "records" { "" } else { "records" }
        { ..m, inspect: next_i, notice: "Viewing canonical records JSON." }
    } else if cmd == "look" or cmd == "board" or cmd == "close" {
        { ..m, inspect: "", notice: "Returned to main view." }
    } else if cmd == "back" or cmd == "leave" or cmd == "exit" {
        if m.inspect != "" {
            { ..m, inspect: "", notice: "Closed inspector." }
        } else if m.in_shop {
            leave_shop(m)
        } else {
            { ..m, notice: "Already in the shaft." }
        }
    } else if cmd == "reset" or cmd == "retry" or cmd == "restart" or cmd == "r" {
        if List.len(m.command_log) >= max_command_log {
            { ..m, notice: "ERROR: command log cap reached." }
        } else {
            start_new_run(m, m.seed, "reset", "Retrying seed ${m.seed.to_str()} (Run #${(m.attempt + 1).to_str()}).")
        }
    } else if cmd == "next" or cmd == "again" or cmd == "n" {
        if List.len(m.command_log) >= max_command_log {
            { ..m, notice: "ERROR: command log cap reached." }
        } else {
            next_seed = (m.seed * 1103515245 + 12345 + m.attempt * 97) % seed_mod
            start_new_run(m, next_seed, "next", "New well seed ${next_seed.to_str()} (Run #${(m.attempt + 1).to_str()}).")
        }
    } else if cmd == "shop" or cmd == "enter" {
        enter_shop(m)
    } else if cmd == "hp" or cmd == "ammo" or cmd == "shotgun" or cmd == "laser" or cmd == "magnet" {
        buy_item(m, cmd)
    } else if Str.starts_with(cmd, "buy ") {
        parts = Str.split_on(cmd, " ")
        match parts {
            ["buy", item] => buy_item(m, item)
            _ => { ..m, notice: "ERROR: usage: buy hp|ammo|shotgun|laser|magnet." }
        }
    } else if Str.starts_with(cmd, "seed ") {
        parts = Str.split_on(cmd, " ")
        match parts {
            ["seed", raw_n] => match parse_canonical_u64(raw_n) {
                Ok(n) => {
                    ns = n % seed_mod
                    start_new_run(m, ns, "seed ${ns.to_str()}", "Started well on seed ${ns.to_str()} (Run #${(m.attempt + 1).to_str()}).")
                }
                Err(_) => { ..m, notice: "ERROR: invalid seed '${raw_n}'. Use a non-negative integer." }
            }
            _ => { ..m, notice: "ERROR: usage: seed <number>." }
        }
    } else if m.over {
        { ..m, notice: "ERROR: run ended (${m.phase}). Use [reset] or [next]." }
    } else if m.in_shop {
        { ..m, notice: "ERROR: inside Shop Cavern. Use [buy hp|ammo|shotgun|laser|magnet] or [leave]." }
    } else if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "ERROR: command log cap reached." }
    } else if cmd == "left" or cmd == "a" or cmd == "h" {
        do_move({ ..m, inspect: "" }, -1, Bool.False, "left")
    } else if cmd == "right" or cmd == "d" or cmd == "l" {
        do_move({ ..m, inspect: "" }, 1, Bool.False, "right")
    } else if cmd == "fall" or cmd == "down" or cmd == "s" or cmd == "j" or cmd == "wait" {
        do_move({ ..m, inspect: "" }, 0, Bool.False, "fall")
    } else if cmd == "jump" or cmd == "up" or cmd == "w" or cmd == "k" {
        do_move({ ..m, inspect: "" }, 0, Bool.True, "jump")
    } else if cmd == "shoot" or cmd == "fire" or cmd == "f" or cmd == "space" {
        do_shoot({ ..m, inspect: "" }, "shoot")
    } else {
        { ..m, notice: "ERROR: unknown command '${cmd}'. Type [help] for controls." }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, raw| update(m, 0, raw)

# ---------------------------------------------------------------------------
# View & Layout (Escape-Free ASCII, <= 78 columns)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        "> ${clip_78(m.notice)}\n${records(m)}\n${buttons_line(m)}"
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "trace" {
        view_trace(m)
    } else if m.in_shop {
        view_shop(m)
    } else {
        view_shaft(m)
    }
}

stdio_view : Model -> Str
stdio_view = view

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

clip_78 : Str -> Str
clip_78 = |line| {
    bytes = Str.to_utf8(line)
    if List.len(bytes) <= 78 {
        line
    } else {
        match Str.from_utf8(List.take_first(bytes, 78)) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

header_line : Model -> Str
header_line = |m|
    clip_78("=== WELL PLUNGE === Seed ${m.seed.to_str()} | ${m.player_y.to_str()}/${win_depth.to_str()}m (${zone_name(m.player_y)}) | Pts ${m.score.to_str()}")

tile_glyph : Tile -> Str
tile_glyph = |t| match t {
    Empty => "."
    Solid => "="
    Block => "#"
    Gem => "*"
    Spike => "^"
    ShopDoor => "S"
}

enemy_glyph : EnemyKind -> Str
enemy_glyph = |k| match k {
    Bat => "B"
    Turtle => "T"
    Jelly => "J"
}

render_row : Model, U64 -> Str
render_row = |m, ry| {
    cells = List.map_with_index(empty_row_tiles, |_, cx| {
        if m.player_x == cx and m.player_y == ry {
            "@"
        } else {
            match enemy_at(m.enemies, cx, ry) {
                Ok(e) => enemy_glyph(e.kind)
                Err(_) => tile_glyph(tile_at(m.rows, cx, ry))
            }
        }
    })
    depth_tag = if ry < 10 {
        "00${ry.to_str()}"
    } else if ry < 100 {
        "0${ry.to_str()}"
    } else {
        ry.to_str()
    }
    "${depth_tag} |${Str.join_with(cells, "")}|"
}

side_panel : Model -> List(Str)
side_panel = |m| {
    ground_str = if m.on_ground { "GROUND" } else { "AIRBORNE" }
    shop_str = if is_shop_row(m.player_y) { "OPEN NOW ([shop])" } else { "at 20/40/60/80m" }
    [
        "HP:    ${m.hp.to_str()}/${m.max_hp.to_str()}   Gems: ${m.gems.to_str()}",
        "Ammo:  ${m.ammo.to_str()}/${m.max_ammo.to_str()} (${boot_label(m.boot_style)})",
        "State: ${ground_str}  Mag: Lv${m.magnet_level.to_str()}",
        "Combo: x${m.combo.to_str()} (best x${m.best_combo.to_str()})",
        "Kills: ${m.kills.to_str()} (stomps ${m.stomps.to_str()})",
        "Shots: ${m.shots_fired.to_str()}  Blocks: ${m.blocks_broken.to_str()}",
        "Shop:  ${shop_str}",
        "-------------------------",
        "Run #${m.attempt.to_str()}  Phase: ${m.phase}",
        "Best:  ${m.best_score.to_str()} pts / ${m.best_depth.to_str()}m",
        "Wins:  ${m.wins.to_str()}  MaxCombo: x${m.best_combo_ever.to_str()}",
        "Zone:  Z${zone_index(m.player_y).to_str()} ${zone_name(m.player_y)}",
    ]
}

view_shaft : Model -> Str
view_shaft = |m| {
    cam_y = if m.player_y > 3 { m.player_y - 3 } else { 0 }
    panel = side_panel(m)
    body = List.map_with_index(List.repeat(0.U64, view_rows), |_, idx| {
        left_part = render_row(m, cam_y + idx)
        right_part = match List.get(panel, idx) {
            Ok(s) => s
            Err(_) => ""
        }
        clip_78("${left_part}   ${right_part}")
    })
    lines = List.concat(
        [header_line(m), "> ${m.notice}"],
        List.concat(body, [buttons_line(m)]),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_shop : Model -> Str
view_shop = |m| {
    lines = [
        header_line(m),
        "> ${clip_78(m.notice)}",
        "--- SIDE SHOP CAVERN (${m.player_y.to_str()}m) | Gems: ${m.gems.to_str()} ---",
        "  [buy hp]      15g : Vitality Draught (+1 HP, or +1 max HP up to 8)",
        "  [buy ammo]    20g : Extended Mag (+2 max ammo up to 16 + full reload)",
        "  [buy shotgun] 30g : Shotgun Boots (3-wide blast, 2 dmg, 2 ammo/shot)",
        "  [buy laser]   35g : Laser Boots (6-row piercing beam, 2 dmg, 2 ammo)",
        "  [buy magnet]  25g : Gem Magnet (+1 pull radius up to 3, +2 gems/kill)",
        "Current: HP ${m.hp.to_str()}/${m.max_hp.to_str()} | Ammo ${m.ammo.to_str()}/${m.max_ammo.to_str()} | Boots ${boot_label(m.boot_style)} | Mag Lv${m.magnet_level.to_str()}",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_help : Model -> Str
view_help = |m| {
    lines = [
        header_line(m),
        "> ${clip_78(m.notice)}",
        "--- WELL PLUNGE CONTROLS ---",
        "  left/a/h   : Move left and descend 1 row (or land on ledge)",
        "  right/d/l  : Move right and descend 1 row (or land on ledge)",
        "  fall/s/j   : Plunge straight down 1 row (stomps B/J below!)",
        "  jump/w/k   : Hop up 1 row from ground, or fire gunboots midair",
        "  shoot/f    : Fire gunboots downward & hover (recoil arrests fall)",
        "  shop/enter : Enter Side Shop Cavern at depth 20m, 40m, 60m, 80m",
        "  buy <item> : Buy hp | ammo | shotgun | laser | magnet in shop",
        "  reset/next : Retry same seed or plunge a fresh seed (keeps bests)",
        "  seed <n>   : Jump to deterministic seed n | legend | trace | records",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    lines = [
        header_line(m),
        "> ${clip_78(m.notice)}",
        "--- TILES & ENEMIES ---",
        "  @ : Diver (you)      = : Solid stone ledge (refills ammo on land)",
        "  # : Sandstone block  * : Wall gem (+3 gems, +15 pts)",
        "  ^ : Spikes (-1 HP)   S : Side Shop Cavern doorway (20/40/60/80m)",
        "  B : Bat (1 HP, stomp refills ammo & builds aerial combo)",
        "  T : Armored Turtle (2 HP, SPIKY SHELL - shoot, do not stomp!)",
        "  J : Jellyfish (1 HP, floater, stomp for bonus gems & ammo refill)",
        "Combos: x3 (+5g +25pts), x5 (+15g +50pts), x8 (+1 HP +100pts) on land.",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_trace : Model -> Str
view_trace = |m| {
    tl = effective_timeline(m)
    dur = Overlay.duration_ticks(tl)
    markers = Overlay.failure_markers(tl, dur)
    att_lines = List.map(tl.attempts, |att| {
        out_s = match att.outcome {
            Cleared => "cleared"
            Failed(info) => "failed:${info.cause}@t${info.tick.to_str()}"
        }
        "  ${att.attempt_id}: ${att.label} frames=${List.len(att.frames).to_str()} ${out_s}"
    })
    marker_lines = if List.len(markers) == 0 {
        ["  Failure markers: none"]
    } else {
        List.map(markers, |mk| {
            "  FAIL ${mk.attempt_id} t${mk.tick.to_str()} (${I64.to_str(mk.x)},${I64.to_str(mk.y)}) ${mk.cause}"
        })
    }
    lines = List.concat(
        [header_line(m), "> ${clip_78(m.notice)}", "--- REPLAY OVERLAY TRACE (dur=${dur.to_str()}) ---"],
        List.concat(att_lines, List.concat(marker_lines, [buttons_line(m)])),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

buttons_line : Model -> Str
buttons_line = |m| {
    if m.inspect != "" {
        "Buttons: [back] [help] [legend] [trace] [records]"
    } else if m.in_shop {
        "Buttons: [buy hp] [buy ammo] [buy shotgun] [buy laser] [buy magnet] [leave]"
    } else if m.over {
        "Buttons: [next] [reset] [trace] [records] [help]"
    } else if is_shop_row(m.player_y) {
        "Buttons: [left] [fall] [right] [shoot] [shop] [reset] [help]"
    } else {
        "Buttons: [left] [fall] [right] [shoot] [jump] [reset] [help]"
    }
}

# ---------------------------------------------------------------------------
# JSON Export (records + app_result + id.replay-overlay/v1)
# ---------------------------------------------------------------------------

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 {
            List.concat(out, [92, 34])
        } else if b == 92 {
            List.concat(out, [92, 92])
        } else if b == 10 {
            List.concat(out, [92, 110])
        } else if b == 13 {
            List.concat(out, [92, 114])
        } else if b == 9 {
            List.concat(out, [92, 116])
        } else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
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
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    overlay_json = Overlay.encode_json(effective_timeline(m))
    summary = "Well Plunge seed ${m.seed.to_str()}, depth ${m.max_depth_run.to_str()}m (${zone_name(m.player_y)}), score ${m.score.to_str()}, best ${m.best_score.to_str()}, combo x${m.best_combo.to_str()}, kills ${m.kills.to_str()} (${m.phase})"
    app_result = Str.join_with([
        "{\"app_id\":\"well-plunge\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"well-plunge\"",
        "\"seed\":${m.seed.to_str()}",
        "\"base_seed\":${m.base_seed.to_str()}",
        "\"attempt\":${m.attempt.to_str()}",
        "\"tick\":${m.tick.to_str()}",
        "\"depth\":${m.player_y.to_str()}",
        "\"max_depth\":${m.max_depth_run.to_str()}",
        "\"zone\":${zone_index(m.player_y).to_str()}",
        "\"hp\":${m.hp.to_str()}",
        "\"max_hp\":${m.max_hp.to_str()}",
        "\"ammo\":${m.ammo.to_str()}",
        "\"max_ammo\":${m.max_ammo.to_str()}",
        "\"boot_style\":${json_quote(m.boot_style)}",
        "\"magnet_level\":${m.magnet_level.to_str()}",
        "\"gems\":${m.gems.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"best_score\":${m.best_score.to_str()}",
        "\"best_depth\":${m.best_depth.to_str()}",
        "\"best_combo_ever\":${m.best_combo_ever.to_str()}",
        "\"wins\":${m.wins.to_str()}",
        "\"combo\":${m.combo.to_str()}",
        "\"best_combo\":${m.best_combo.to_str()}",
        "\"kills\":${m.kills.to_str()}",
        "\"stomps\":${m.stomps.to_str()}",
        "\"shots_fired\":${m.shots_fired.to_str()}",
        "\"blocks_broken\":${m.blocks_broken.to_str()}",
        "\"shop_buys\":${m.shop_buys.to_str()}",
        "\"in_shop\":${if m.in_shop { "true" } else { "false" }}",
        "\"over\":${if m.over { "true" } else { "false" }}",
        "\"phase\":${json_quote(m.phase)}",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (WP1:<base_seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

parse_canonical_u64 : Str -> Try(U64, [Invalid])
parse_canonical_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        match U64.from_str(raw) {
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}

valid_tape_cmd : Str -> Bool
valid_tape_cmd = |cmd| match Str.split_on(cmd, " ") {
    ["left"] | ["right"] | ["fall"] | ["jump"] | ["shoot"] | ["shop"] | ["leave"] | ["reset"] | ["next"] => Bool.True
    ["buy", "hp"] | ["buy", "ammo"] | ["buy", "shotgun"] | ["buy", "laser"] | ["buy", "magnet"] => Bool.True
    ["seed", arg] => match parse_canonical_u64(arg) {
        Ok(n) => n < seed_mod
        Err(_) => Bool.False
    }
    _ => Bool.False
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
    tape = Str.join_with(m.command_log, ";")
    "WP1:${m.base_seed.to_str()}:${List.len(m.command_log).to_str()}:${tape}"
}

replay_tape_strict : Model, List(Str), U64 -> Try(Model, [Tampered])
replay_tape_strict = |m, cmds, idx| {
    match List.get(cmds, idx) {
        Err(_) => Ok(m)
        Ok(cmd) => {
            if !valid_tape_cmd(cmd) {
                Err(Tampered)
            } else {
                prev_len = List.len(m.command_log)
                next_m = update(m, 0, cmd)
                if List.len(next_m.command_log) != prev_len + 1 {
                    Err(Tampered)
                } else {
                    replay_tape_strict(next_m, cmds, idx + 1)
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
id_raw_restore = |raw| {
    parts = Str.split_on(raw, ":")
    match parts {
        ["WP1", seed_s, count_s, tape_s] => {
            match (parse_canonical_u64(seed_s), parse_canonical_u64(count_s)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= seed_mod or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape_s == "" { init(seed) } else { init(0) }
                    } else if tape_s == "" {
                        init(0)
                    } else {
                        cmds = Str.split_on(tape_s, ";")
                        if List.len(cmds) != count {
                            init(0)
                        } else {
                            match replay_tape_strict(init(seed), cmds, 0) {
                                Ok(restored) => restored
                                Err(_) => init(0)
                            }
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
# Inline Expect Tests (>= 25 genuine behavioral tests)
# ---------------------------------------------------------------------------

# 1. Initial state invariants
expect {
    m = init(42)
    m.seed == 42
    and m.player_x == 4
    and m.player_y == 0
    and m.hp == start_hp
    and m.ammo == start_ammo
    and m.boot_style == "standard"
    and m.phase == "playing"
    and !m.over
}

# 2. Seeded determinism: identical seeds and inputs produce identical state & records
expect {
    a = update(update(update(init(777), 0, "left"), 0, "shoot"), 0, "fall")
    b = update(update(update(init(777), 0, "left"), 0, "shoot"), 0, "fall")
    a.player_x == b.player_x
    and a.player_y == b.player_y
    and a.score == b.score
    and a.ammo == b.ammo
    and records(a) == records(b)
    and snapshot(a) == snapshot(b)
}

# 3. Different seeds diverge in procedural shaft generation
expect {
    a = init(101)
    b = init(202)
    a.enemies != b.enemies or a.rows != b.rows
}

# 4. Seed normalization mod 1_000_000
expect init(1000042).seed == 42

# 5. Movement: left, right, fall update coordinates and depth
expect {
    m0 = init(12)
    m1 = update(m0, 0, "left")
    m2 = update(m1, 0, "right")
    m1.player_x == 3 and m1.player_y == 1 and m2.player_x == 4 and m2.player_y == 2
}

# 6. Gunboots standard shot consumes 1 ammo and hovers (player_y unchanged)
expect {
    m0 = init(15)
    m1 = update(m0, 0, "shoot")
    m1.ammo == start_ammo - 1
    and m1.player_y == m0.player_y
    and m1.shots_fired == 1
    and !m1.on_ground
}

# 7. Dry gunboots click when ammo == 0 forces descent
expect {
    m0 = init(15)
    m_empty = { ..m0, ammo: 0 }
    m1 = update(m_empty, 0, "shoot")
    m1.player_y == m0.player_y + 1 and m1.shots_fired == 0
}

# 8. Landing on a solid ledge refills ammo to max_ammo
expect {
    m0 = init(20)
    # Row 1 has Solid at x=0,1. Place player at (1, 0) with low ammo and fall.
    m_low = { ..m0, player_x: 1, player_y: 0, ammo: 2 }
    m1 = update(m_low, 0, "fall")
    m1.on_ground == Bool.True and m1.ammo == m1.max_ammo and m1.player_y == 0
}

# 9. Stomping a Bat kills it, refills ammo, increments combo & stomps, and hovers
expect {
    m0 = init(25)
    bat : Enemy
    bat = { id: 901, kind: Bat, x: 4, y: 1, hp: 1, dir: 1 }
    m_setup = { ..m0, ammo: 1, enemies: [bat] }
    m1 = update(m_setup, 0, "fall")
    m1.kills == 1
    and m1.stomps == 1
    and m1.combo == 1
    and m1.ammo == m1.max_ammo
    and m1.player_y == 0
    and !m1.on_ground
}

# 10. Stomping a Jellyfish awards higher base gems & score than a Bat
expect {
    m0 = init(25)
    jelly : Enemy
    jelly = { id: 902, kind: Jelly, x: 4, y: 1, hp: 1, dir: 0 }
    m_setup = { ..m0, ammo: 2, enemies: [jelly] }
    m1 = update(m_setup, 0, "fall")
    m1.kills == 1 and m1.stomps == 1 and m1.gems >= 6 and m1.score >= 35 and m1.ammo == m1.max_ammo
}

# 11. Stomping an armored Turtle hurts the player and resets combo (spiky shell!)
expect {
    m0 = init(25)
    turtle : Enemy
    turtle = { id: 903, kind: Turtle, x: 4, y: 1, hp: 2, dir: 1 }
    m_setup = { ..m0, combo: 4, enemies: [turtle] }
    m1 = update(m_setup, 0, "fall")
    m1.hp == start_hp - 1 and m1.combo == 0 and m1.kills == 0 and m1.last_cause == "turtle_spikes"
}

# 12. Shooting an armored Turtle with standard gunboots twice kills it
expect {
    m0 = init(25)
    turtle : Enemy
    turtle = { id: 904, kind: Turtle, x: 4, y: 2, hp: 2, dir: 1 }
    m_setup = { ..m0, enemies: [turtle] }
    m1 = update(m_setup, 0, "shoot")
    # Put turtle back at x=4 in case it patrolled
    m1_aligned = { ..m1, enemies: List.map(m1.enemies, |e| { ..e, x: 4 }) }
    m2 = update(m1_aligned, 0, "shoot")
    m1.kills == 0 and m2.kills == 1 and m2.gems >= 6
}

# 13. Aerial combo chain cashout on landing (x3 -> +5 gems +25 pts; x8 -> +1 HP +100 pts)
expect {
    m0 = init(30)
    m_c3 = { ..m0, player_x: 1, player_y: 0, combo: 3, gems: 0, score: 0 }
    m_land3 = update(m_c3, 0, "fall")
    m_c8 = { ..m0, player_x: 1, player_y: 0, hp: 2, combo: 8, score: 0 }
    m_land8 = update(m_c8, 0, "fall")
    m_land3.combo == 0
    and m_land3.gems == 5
    and m_land3.score == 25
    and m_land8.combo == 0
    and m_land8.hp == 3
    and m_land8.score == 100
}

# 14. Destructible sandstone Block shatters on gunboot shot and drops gem + points
expect {
    m0 = init(35)
    rows1 = set_tile(m0.rows, 4, 2, Block)
    m_setup = { ..m0, rows: rows1, enemies: [] }
    m1 = update(m_setup, 0, "shoot")
    tile_at(m1.rows, 4, 2) == Empty and m1.blocks_broken == 1 and m1.gems >= 1
}

# 15. Shotgun boots fire 3-wide blast costing 2 ammo and one-shotting armored Turtle
expect {
    m0 = init(40)
    t_left : Enemy
    t_left = { id: 910, kind: Turtle, x: 3, y: 2, hp: 2, dir: 0 }
    t_right : Enemy
    t_right = { id: 911, kind: Bat, x: 5, y: 2, hp: 1, dir: 0 }
    m_setup = { ..m0, boot_style: "shotgun", enemies: [t_left, t_right] }
    m1 = update(m_setup, 0, "shoot")
    m1.ammo == start_ammo - 2 and m1.kills == 2
}

# 16. Laser boots pierce through multiple blocks and enemies down 6 rows
expect {
    m0 = init(41)
    rows1 = set_tile(set_tile(m0.rows, 4, 2, Block), 4, 3, Block)
    e1 : Enemy
    e1 = { id: 920, kind: Bat, x: 4, y: 4, hp: 1, dir: 0 }
    e2 : Enemy
    e2 = { id: 921, kind: Turtle, x: 4, y: 5, hp: 2, dir: 0 }
    m_setup = { ..m0, boot_style: "laser", rows: rows1, enemies: [e1, e2] }
    m1 = update(m_setup, 0, "shoot")
    m1.ammo == start_ammo - 2 and m1.blocks_broken == 2 and m1.kills == 2
}

# 17. Side Shop Cavern entry rejected off shop rows, allowed at depth 20m
expect {
    m0 = init(50)
    m_err = update(m0, 0, "shop")
    m_at20 = ensure_generated({ ..m0, player_y: 20, gems: 100 }, 26)
    m_in = update(m_at20, 0, "shop")
    !m_err.in_shop
    and Str.starts_with(m_err.notice, "ERROR:")
    and m_in.in_shop == Bool.True
}

# 18. Shop cavern purchases: HP, Ammo, Shotgun, Laser, Magnet and leaving
expect {
    m0 = ensure_generated({ ..init(55), player_y: 20, hp: 3, gems: 200 }, 26)
    s1 = update(m0, 0, "shop")
    s2 = update(s1, 0, "buy hp")
    s3 = update(s2, 0, "buy ammo")
    s4 = update(s3, 0, "buy shotgun")
    s5 = update(s4, 0, "buy laser")
    s6 = update(s5, 0, "buy magnet")
    s7 = update(s6, 0, "leave")
    s2.hp == 4
    and s3.max_ammo == start_ammo + 2
    and s4.boot_style == "shotgun"
    and s5.boot_style == "laser"
    and s6.magnet_level == 1
    and s7.shop_buys == 5
    and !s7.in_shop
    and s7.gems == 200 - cost_hp - cost_ammo - cost_shotgun - cost_laser - cost_magnet
}

# 19. Gem Magnet automatically pulls adjacent wall gems
expect {
    m0 = init(60)
    rows1 = set_tile(m0.rows, 5, 1, Gem)
    m_setup = { ..m0, rows: rows1, magnet_level: 1, enemies: [] }
    m1 = update(m_setup, 0, "fall")
    tile_at(m1.rows, 5, 1) == Empty and m1.gems >= 3
}

# 20. Depth zones progress across 0..24, 25..49, 50..74, 75..99 and reaching 100m wins
expect {
    zone_name(0) == "Cavern"
    and zone_name(25) == "Catacombs"
    and zone_name(50) == "Aquifer"
    and zone_name(75) == "Abyssal Core"
    and {
        m_near = ensure_generated({ ..init(70), player_y: 99, enemies: [] }, 102)
        m_win = update(m_near, 0, "fall")
        tile_at(m_near.rows, 4, 100) == Empty
        and tile_at(m_near.rows, 4, 101) == Solid
        and m_win.player_y == 100
        and m_win.on_ground
        and m_win.over
        and m_win.phase == "won"
        and m_win.wins == 1
        and m_win.score >= 500
    }
}

# 21. Persistent best score, best depth, history, and replay overlay across reset & next
expect {
    m0 = init(80)
    m1 = update(update(m0, 0, "fall"), 0, "fall")
    m2 = update(m1, 0, "reset")
    m3 = update(update(m2, 0, "left"), 0, "next")
    m2.attempt == 2
    and m2.seed == 80
    and m2.best_depth >= m1.max_depth_run
    and List.len(m2.history) == 1
    and m3.attempt == 3
    and m3.seed != 80
    and Overlay.attempt_count(effective_timeline(m3)) >= 2
}

# 22. Canonical snapshot and restore round-trip exact state
expect {
    m0 = init(1234)
    m1 = update(update(update(update(m0, 0, "left"), 0, "shoot"), 0, "fall"), 0, "right")
    snap = snapshot(m1)
    restored = restore(snap)
    Str.starts_with(snap, "WP1:1234:4:")
    and restored.player_x == m1.player_x
    and restored.player_y == m1.player_y
    and restored.score == m1.score
    and restored.ammo == m1.ammo
    and restored.tick == m1.tick
    and records(restored) == records(m1)
}

# 23. Snapshot restore rejects malformed, wrong-prefix, count-mismatch, and tampered tapes
expect {
    m_bad_prefix = restore("XX1:42:0:")
    m_bad_count = restore("WP1:42:2:left")
    m_bad_cmd = restore("WP1:42:1:teleport")
    m_forged_shop = restore("WP1:42:1:buy hp")
    m_leading_zero = restore("WP1:042:0:")
    m_bad_prefix.seed == 0
    and m_bad_count.seed == 0
    and m_bad_cmd.seed == 0
    and m_forged_shop.seed == 0
    and m_leading_zero.seed == 0
}

# 24. records JSON includes app_id, app_result, and id.replay-overlay/v1 fields
expect {
    m1 = update(update(init(99), 0, "fall"), 0, "shoot")
    rec = records(m1)
    Str.contains(rec, "\"app_id\":\"well-plunge\"")
    and Str.contains(rec, "\"app_result\":")
    and Str.contains(rec, "\"result_kind\":\"score\"")
    and Str.contains(rec, "\"replay_overlay\":")
    and Str.contains(rec, "\"attemptId\":\"a1\"")
    and Str.contains(rec, "\"playerId\":\"p1\"")
    and Str.contains(rec, "\"frames\":[")
    and Str.contains(rec, "\"outcome\":")
}

# 25. Death at 0 HP marks phase="dead" and records a Failed marker in replay overlay
expect {
    m0 = init(111)
    rows_spike = set_tile(m0.rows, 4, 1, Spike)
    m_low = { ..m0, hp: 1, rows: rows_spike, enemies: [] }
    m_dead = update(m_low, 0, "fall")
    tl = effective_timeline(m_dead)
    m_dead.over
    and m_dead.phase == "dead"
    and Overlay.failed_count(tl) == 1
    and List.len(Overlay.failure_markers(tl, Overlay.duration_ticks(tl))) == 1
}

# 26. View stays escape-free (no 0x1B byte) and <= 78 columns across all modes
expect {
    m0 = init(222)
    views = [
        view(m0),
        view(update(m0, 0, "help")),
        view(update(m0, 0, "legend")),
        view(update(m0, 0, "trace")),
        view(ensure_generated({ ..m0, player_y: 20, in_shop: Bool.True }, 25)),
    ]
    List.all(views, |v| {
        has_esc = List.any(Str.to_utf8(v), |b| b == 27)
        within_78 = List.all(Str.split_on(v, "\n"), |line| List.len(Str.to_utf8(line)) <= 78)
        !has_esc and within_78
    })
}

# 27. Pure wants protocol returns empty JSON object
expect wants(init(0)) == "{}"

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = stdio_init(0)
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
