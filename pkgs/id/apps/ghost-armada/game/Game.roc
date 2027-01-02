import lib.RocNum
import replay.Overlay
import spatial.GridLine
import spatial.Visibility
import spatial.FieldOfView
import spatial.Fog
import json.JsonText
import lib.RocText
import midway.CommandLog
import primitives.Cohort

## Ghost Armada — Shared-seed tactical space fleet battle arena with simultaneous
## multi-replay overlay. Built on id-spatial (GridLine, Visibility, FieldOfView,
## Fog) for deterministic 16x10 asteroid/nebula geometry and id-replay-overlay
## (Overlay) for multi-ghost trajectory sampling and destruction markers.

Hull : [Dreadnought, Cruiser, Frigate, Corvette]
Stance : [Wedge, Line, Flank, Turtle]
Order : [Focus, Kite, Rush, Screen]
Side : [Player, Rival]
ReplayFilterMode : [All, Winners, Failures, LastN(U64)]

HullStats : {
    name : Str,
    code : Str,
    glyph : Str,
    cost : U64,
    max_hp : U64,
    attack : U64,
    defense : U64,
    range : U64,
    speed : U64,
    sensor : U64,
}

Ship : {
    id : U64,
    side : Side,
    hull : Hull,
    hp : U64,
    max_hp : U64,
    x : U64,
    y : U64,
    alive : Bool,
}

Arena : {
    bounds : GridLine.Bounds,
    asteroids : List(GridLine.Cell),
    nebulae : List(GridLine.Cell),
}

DestructionMarker : {
    tick : U64,
    x : U64,
    y : U64,
    hull : Str,
    side : Str,
    cause : Str,
}

RivalSpec : {
    id : U64,
    name : Str,
    stance : Stance,
    order : Order,
    fleet : List(Hull),
}

SelfGhost : {
    id : U64,
    seed : U64,
    fleet : List(Hull),
    stance : Stance,
    order : Order,
    outcome : Str,
    score : U64,
}

Battle : {
    active : Bool,
    tick : U64,
    rival_id : U64,
    rival_name : Str,
    rival_stance : Stance,
    rival_order : Order,
    player_ships : List(Ship),
    rival_ships : List(Ship),
    fog : Fog.State,
    player_frames : List(Overlay.Frame),
    rival_frames : List(Overlay.Frame),
    markers : List(DestructionMarker),
    alert : U64,
    los_blocks : U64,
    nebula_hits : U64,
    volleys : U64,
    outcome : Str,
}

Model : {
    initial_seed : U64,
    seed : U64,
    arena : Arena,
    fleet : List(Hull),
    stance : Stance,
    order : Order,
    active_rival : U64,
    use_self_ghost : Bool,
    battle : Battle,
    overlay : Overlay.Timeline,
    overlay_ctrl : Overlay.Control,
    overlay_filter : ReplayFilterMode,
    self_ghosts : List(SelfGhost),
    all_markers : List(DestructionMarker),
    wins : U64,
    beaten : List(U64),
    strikes : U64,
    losses : U64,
    draws : U64,
    skirmishes : U64,
    score : U64,
    scored_keys : List(Str),
    total_los_blocks : U64,
    total_nebula_hits : U64,
    phase : Str,
    command_log : List(Str),
    notice : Str,
    inspect : Str,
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
# Constants & Hull Catalog
# ---------------------------------------------------------------------------

arena_cols : U64
arena_cols = 16

arena_rows : U64
arena_rows = 10

arena_bounds : GridLine.Bounds
arena_bounds = { columns: arena_cols, rows: arena_rows }

max_budget : U64
max_budget = 100

max_fleet_ships : U64
max_fleet_ships = 10

max_battle_ticks : U64
max_battle_ticks = 40

max_self_ghosts : U64
max_self_ghosts = 8

max_all_markers : U64
max_all_markers = 48

max_command_log : U64
max_command_log = 2000

max_trace_cells : U64
max_trace_cells = 32

max_fov_budget : U64
max_fov_budget = 4096

hull_stats : Hull -> HullStats
hull_stats = |hull| match hull {
    Dreadnought => {
        name: "Dreadnought",
        code: "dreadnought",
        glyph: "D",
        cost: 40,
        max_hp: 90,
        attack: 24,
        defense: 6,
        range: 5,
        speed: 1,
        sensor: 6,
    }
    Cruiser => {
        name: "Cruiser",
        code: "cruiser",
        glyph: "C",
        cost: 25,
        max_hp: 56,
        attack: 15,
        defense: 4,
        range: 4,
        speed: 1,
        sensor: 5,
    }
    Frigate => {
        name: "Frigate",
        code: "frigate",
        glyph: "F",
        cost: 15,
        max_hp: 34,
        attack: 10,
        defense: 2,
        range: 4,
        speed: 2,
        sensor: 5,
    }
    Corvette => {
        name: "Corvette",
        code: "corvette",
        glyph: "V",
        cost: 10,
        max_hp: 22,
        attack: 7,
        defense: 1,
        range: 3,
        speed: 2,
        sensor: 6,
    }
}

hull_rank : Hull -> U64
hull_rank = |hull| match hull {
    Dreadnought => 4
    Cruiser => 3
    Frigate => 2
    Corvette => 1
}

parse_hull : Str -> Try(Hull, [Unknown])
parse_hull = |raw| {
    q = RocText.lowercase(Str.trim(raw))
    if q == "dreadnought" or q == "dread" or q == "d" { Ok(Dreadnought) }
    else if q == "cruiser" or q == "c" { Ok(Cruiser) }
    else if q == "frigate" or q == "f" { Ok(Frigate) }
    else if q == "corvette" or q == "v" { Ok(Corvette) }
    else { Err(Unknown) }
}

stance_code : Stance -> Str
stance_code = |s| match s {
    Wedge => "wedge"
    Line => "line"
    Flank => "flank"
    Turtle => "turtle"
}

parse_stance : Str -> Try(Stance, [Unknown])
parse_stance = |raw| {
    q = RocText.lowercase(Str.trim(raw))
    if q == "wedge" { Ok(Wedge) }
    else if q == "line" { Ok(Line) }
    else if q == "flank" { Ok(Flank) }
    else if q == "turtle" { Ok(Turtle) }
    else { Err(Unknown) }
}

order_code : Order -> Str
order_code = |o| match o {
    Focus => "focus"
    Kite => "kite"
    Rush => "rush"
    Screen => "screen"
}

parse_order : Str -> Try(Order, [Unknown])
parse_order = |raw| {
    q = RocText.lowercase(Str.trim(raw))
    if q == "focus" { Ok(Focus) }
    else if q == "kite" { Ok(Kite) }
    else if q == "rush" { Ok(Rush) }
    else if q == "screen" { Ok(Screen) }
    else { Err(Unknown) }
}

fleet_cost : List(Hull) -> U64
fleet_cost = |hulls| List.fold(hulls, 0, |acc, h| acc + hull_stats(h).cost)

budget_valid : List(Hull) -> Bool
budget_valid = |hulls| {
    c = fleet_cost(hulls)
    c > 0 and c <= max_budget and List.len(hulls) <= max_fleet_ships
}

default_fleet : List(Hull)
default_fleet = [Dreadnought, Cruiser, Frigate, Corvette, Corvette]

preset_fleet : Str -> Try((List(Hull), Stance, Order, Str), [Unknown])
preset_fleet = |raw| {
    q = RocText.lowercase(Str.trim(raw))
    if q == "balanced" {
        Ok(([Dreadnought, Cruiser, Frigate, Corvette, Corvette], Wedge, Focus, "Balanced"))
    } else if q == "swarm" {
        Ok(([Corvette, Corvette, Corvette, Corvette, Corvette, Corvette, Corvette, Corvette, Corvette, Corvette], Flank, Rush, "Swarm"))
    } else if q == "brawler" {
        Ok(([Dreadnought, Dreadnought, Corvette, Corvette], Turtle, Screen, "Brawler"))
    } else if q == "lancer" {
        Ok(([Cruiser, Cruiser, Frigate, Frigate, Corvette, Corvette], Line, Kite, "Lancer"))
    } else {
        Err(Unknown)
    }
}

# 4 seeded rival fleet ghosts, each strictly summing to 100 pts, ordered as a
# difficulty ladder: Hornet Swarm first, Iron Bastion as the final boss.
rival_spec : U64 -> RivalSpec
rival_spec = |rid| match rid {
    1 => {
        id: 1,
        name: "Hornet Swarm",
        stance: Line,
        order: Rush,
        fleet: [Cruiser, Frigate, Frigate, Frigate, Corvette, Corvette, Corvette],
    }
    2 => {
        id: 2,
        name: "Nebula Corsairs",
        stance: Flank,
        order: Kite,
        fleet: [Cruiser, Cruiser, Frigate, Frigate, Corvette, Corvette],
    }
    3 => {
        id: 3,
        name: "Spear of Vega",
        stance: Wedge,
        order: Focus,
        fleet: [Dreadnought, Cruiser, Frigate, Corvette, Corvette],
    }
    _ => {
        id: 4,
        name: "Iron Bastion",
        stance: Turtle,
        order: Screen,
        fleet: [Dreadnought, Cruiser, Cruiser, Corvette],
    }
}

# ---------------------------------------------------------------------------
# Deterministic PRNG & Spatial Terrain (16x10 via id-spatial)
# ---------------------------------------------------------------------------

step_rng : U64 -> U64
step_rng = |state| {
    s1 = if state == 0 { 2685821657736338717.U64 } else { state }
    U64.plus_wrap(U64.times_wrap(s1, 6364136223846793005.U64), 1442695040888963407.U64)
}

make_cell : U64, U64 -> GridLine.Cell
make_cell = |x, y| { x, y }

same_cell : GridLine.Cell, GridLine.Cell -> Bool
same_cell = |a, b| a.x == b.x and a.y == b.y

cell_in_list : List(GridLine.Cell), GridLine.Cell -> Bool
cell_in_list = |cells, target| List.any(cells, |c| same_cell(c, target))

is_asteroid : Arena, GridLine.Cell -> Bool
is_asteroid = |arena, cell| cell_in_list(arena.asteroids, cell)

is_nebula : Arena, GridLine.Cell -> Bool
is_nebula = |arena, cell| cell_in_list(arena.nebulae, cell)

build_arena : U64 -> Arena
build_arena = |seed| {
    r0 = step_rng(seed + 1337)
    ast_result = gen_terrain_cells(r0, [], 6, 5, 6, 0)
    neb_result = gen_terrain_cells(ast_result.rng, ast_result.cells, 8, 4, 8, 0)
    # Remove asteroid cells from nebulae so the two sets stay disjoint.
    only_neb = List.keep_if(neb_result.cells, |c| !cell_in_list(ast_result.cells, c))
    {
        bounds: arena_bounds,
        asteroids: ast_result.cells,
        nebulae: only_neb,
    }
}

gen_terrain_cells : U64, List(GridLine.Cell), U64, U64, U64, U64 -> { cells : List(GridLine.Cell), rng : U64 }
gen_terrain_cells = |rng, acc, target, min_x, width_x, attempts| {
    if List.len(acc) >= target or attempts >= 64 {
        { cells: acc, rng }
    } else {
        r1 = step_rng(rng)
        r2 = step_rng(r1)
        x = min_x + (r1 % width_x)
        # Keep rows spread so asteroids never seal off every lane.
        y = if target == 6 {
            slot = attempts % 6
            base_y = (slot * 2) % arena_rows
            (base_y + (r2 % 2)) % arena_rows
        } else {
            r2 % arena_rows
        }
        cand = make_cell(x, y)
        if cell_in_list(acc, cand) {
            gen_terrain_cells(r2, acc, target, min_x, width_x, attempts + 1)
        } else {
            gen_terrain_cells(r2, List.append(acc, cand), target, min_x, width_x, attempts + 1)
        }
    }
}

check_los : Arena, GridLine.Cell, GridLine.Cell -> Visibility.Hit
check_los = |arena, from, to| {
    opaque = |c| is_asteroid(arena, c)
    match Visibility.inspect(arena.bounds, from, to, max_trace_cells, opaque) {
        Ok(hit) => hit
        Err(_) => Visibility.Hit.Clear
    }
}

has_clear_los : Arena, GridLine.Cell, GridLine.Cell -> Bool
has_clear_los = |arena, from, to| {
    opaque = |c| is_asteroid(arena, c)
    match Visibility.clear(arena.bounds, from, to, max_trace_cells, opaque) {
        Ok(clear) => clear
        Err(_) => Bool.False
    }
}

has_nebula_on_line : Arena, GridLine.Cell, GridLine.Cell -> Bool
has_nebula_on_line = |arena, from, to| {
    match GridLine.trace(arena.bounds, from, to, max_trace_cells) {
        Ok(cells) => List.any(cells, |c| is_nebula(arena, c))
        Err(_) => Bool.False
    }
}

empty_fog : Arena -> Fog.State
empty_fog = |arena| match Fog.empty(arena.bounds) {
    Ok(f) => f
    Err(_) => { bounds: arena.bounds, tiles: [] }
}

update_player_fog : Arena, Fog.State, List(Ship) -> Fog.State
update_player_fog = |arena, prev_fog, ships| {
    living = List.keep_if(ships, |s| s.alive)
    observers : List(FieldOfView.Observer)
    observers = List.map(List.take_first(living, 16), |s| {
        { cell: make_cell(s.x, s.y), radius: hull_stats(s.hull).sensor }
    })
    opaque = |c| is_asteroid(arena, c)
    match FieldOfView.scan_many(arena.bounds, observers, max_fov_budget, opaque) {
        Ok(res) => match Fog.observe(prev_fog, res.visible) {
            Ok(next_fog) => next_fog
            Err(_) => prev_fog
        }
        Err(_) => prev_fog
    }
}

fog_counts : Fog.State -> { unseen : U64, explored : U64, visible : U64 }
fog_counts = |fog| match Fog.summarize(fog) {
    Ok(s) => { unseen: s.unseen, explored: s.explored_only, visible: s.visible }
    Err(_) => { unseen: arena_cols * arena_rows, explored: 0, visible: 0 }
}

# ---------------------------------------------------------------------------
# Formation Spawn & Fleet Sorting
# ---------------------------------------------------------------------------

sort_hulls_desc : List(Hull) -> List(Hull)
sort_hulls_desc = |hulls| List.sort_with(hulls, |a, b| {
    ra = hull_rank(a)
    rb = hull_rank(b)
    if ra > rb { Before }
    else if ra < rb { After }
    else { Same }
})

stance_slots : Stance -> List((U64, U64))
stance_slots = |stance| match stance {
    Wedge => [(3, 4), (2, 3), (2, 5), (1, 2), (1, 6), (1, 4), (0, 1), (0, 7), (0, 3), (0, 5)]
    Line => [(2, 4), (2, 5), (2, 3), (2, 6), (2, 2), (2, 7), (2, 1), (2, 8), (2, 0), (2, 9)]
    Flank => [(2, 1), (2, 8), (3, 1), (3, 8), (1, 0), (1, 9), (2, 2), (2, 7), (1, 2), (1, 7)]
    Turtle => [(1, 4), (1, 5), (0, 4), (0, 5), (1, 3), (1, 6), (0, 3), (0, 6), (2, 4), (2, 5)]
}

spawn_ships : Side, Stance, List(Hull), U64 -> List(Ship)
spawn_ships = |side, stance, hulls, hp_bonus| {
    ordered = sort_hulls_desc(hulls)
    slots = stance_slots(stance)
    List.map_with_index(ordered, |hull, idx| {
        raw_slot = List.get(slots, idx) ?? (1, idx % arena_rows)
        x = match side {
            Player => raw_slot.0
            Rival => (arena_cols - 1) - raw_slot.0
        }
        y = raw_slot.1
        stats = hull_stats(hull)
        {
            id: idx + 1,
            side,
            hull,
            hp: stats.max_hp + hp_bonus,
            max_hp: stats.max_hp + hp_bonus,
            x,
            y,
            alive: Bool.True,
        }
    })
}

centroid : List(Ship) -> (I64, I64)
centroid = |ships| {
    living = List.keep_if(ships, |s| s.alive)
    pool = if List.len(living) > 0 { living } else { ships }
    count = List.len(pool)
    if count == 0 {
        (0.I64, 0.I64)
    } else {
        sx = List.fold(pool, 0.U64, |acc, s| acc + s.x)
        sy = List.fold(pool, 0.U64, |acc, s| acc + s.y)
        (U64.to_i64_wrap(sx / count), U64.to_i64_wrap(sy / count))
    }
}

make_ready_battle : Arena, List(Hull), Stance, U64, Bool, List(SelfGhost), U64 -> Battle
make_ready_battle = |arena, player_hulls, player_stance, rival_id, use_self_ghost, self_ghosts, alert| {
    rival_info = match (use_self_ghost, List.last(self_ghosts)) {
        (Bool.True, Ok(g)) => {
            id: 0,
            name: "Self-Ghost #${g.id.to_str()}",
            stance: g.stance,
            order: g.order,
            fleet: g.fleet,
        }
        _ => rival_spec(rival_id)
    }
    p_ships = spawn_ships(Player, player_stance, player_hulls, 0)
    # Escalation: each rival already beaten raises the alert level, so later
    # foes field tougher hulls (+4 HP/ship/alert, +1 ATK per 2 alert in volleys).
    r_ships = spawn_ships(Rival, rival_info.stance, rival_info.fleet, alert * 4)
    fog0 = update_player_fog(arena, empty_fog(arena), p_ships)
    pc = centroid(p_ships)
    rc = centroid(r_ships)
    {
        active: Bool.False,
        tick: 0,
        rival_id: rival_info.id,
        rival_name: rival_info.name,
        rival_stance: rival_info.stance,
        rival_order: rival_info.order,
        player_ships: p_ships,
        rival_ships: r_ships,
        fog: fog0,
        player_frames: [{ tick: 0, x: pc.0, y: pc.1, state: "ready" }],
        rival_frames: [{ tick: 0, x: rc.0, y: rc.1, state: "ready" }],
        markers: [],
        alert,
        los_blocks: 0,
        nebula_hits: 0,
        volleys: 0,
        outcome: "ready",
    }
}

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    clean_seed = seed % 1000000
    arena = build_arena(clean_seed)
    fleet = default_fleet
    stance = Wedge
    order = Focus
    active_rival = 1
    battle = make_ready_battle(arena, fleet, stance, active_rival, Bool.False, [], 0)
    {
        initial_seed: clean_seed,
        seed: clean_seed,
        arena,
        fleet,
        stance,
        order,
        active_rival,
        use_self_ghost: Bool.False,
        battle,
        overlay: Overlay.empty,
        overlay_ctrl: Overlay.control_init,
        overlay_filter: All,
        self_ghosts: [],
        all_markers: [],
        wins: 0,
        beaten: [],
        strikes: 0,
        losses: 0,
        draws: 0,
        skirmishes: 0,
        score: 0,
        scored_keys: [],
        total_los_blocks: 0,
        total_nebula_hits: 0,
        phase: "ready",
        command_log: [],
        notice: "Fleet staged (100/100) vs Hornet Swarm. GOAL: beat all 4 rivals before 4 strikes. Buttons are exact commands.",
        inspect: "",
        difficulty: "normal",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Movement, Targeting & Simultaneous Combat Simulation
# ---------------------------------------------------------------------------

step_coord_toward : U64, U64, U64 -> U64
step_coord_toward = |cur, target, limit| {
    if cur < target and cur + 1 < limit { cur + 1 }
    else if cur > target and cur > 0 { cur - 1 }
    else { cur }
}

step_coord_away : U64, U64, U64 -> U64
step_coord_away = |cur, target, limit| {
    if cur < target and cur > 0 { cur - 1 }
    else if cur > target and cur + 1 < limit { cur + 1 }
    else { cur }
}

ship_dist : Ship, Ship -> U64
ship_dist = |a, b| GridLine.chebyshev_distance(make_cell(a.x, a.y), make_cell(b.x, b.y))

nearest_ship : Ship, List(Ship) -> Try(Ship, [None])
nearest_ship = |src, candidates| {
    living = List.keep_if(candidates, |c| c.alive and (c.side != src.side or c.id != src.id))
    List.fold(living, Err(None), |best, cand| match best {
        Err(_) => Ok(cand)
        Ok(prev) => {
            dc = ship_dist(src, cand)
            dp = ship_dist(src, prev)
            if dc < dp or (dc == dp and cand.id < prev.id) { Ok(cand) } else { Ok(prev) }
        }
    })
}

heaviest_living : List(Ship) -> Try(Ship, [None])
heaviest_living = |ships| {
    living = List.keep_if(ships, |s| s.alive)
    List.fold(living, Err(None), |best, cand| match best {
        Err(_) => Ok(cand)
        Ok(prev) => {
            rc = hull_rank(cand.hull)
            rp = hull_rank(prev.hull)
            if rc > rp or (rc == rp and cand.id < prev.id) { Ok(cand) } else { Ok(prev) }
        }
    })
}

cell_occupied : List(Ship), GridLine.Cell -> Bool
cell_occupied = |ships, cell| List.any(ships, |s| s.alive and s.x == cell.x and s.y == cell.y)

candidate_move_cells : Ship, U64, U64 -> List(GridLine.Cell)
candidate_move_cells = |s, dx_target, dy_target| {
    primary = make_cell(dx_target, dy_target)
    slide_x = make_cell(dx_target, s.y)
    slide_y = make_cell(s.x, dy_target)
    up = make_cell(s.x, if s.y > 0 { s.y - 1 } else { 0 })
    down = make_cell(s.x, if s.y + 1 < arena_rows { s.y + 1 } else { s.y })
    [primary, slide_x, slide_y, up, down]
}

pick_free_move : Arena, List(Ship), Ship, U64, U64 -> GridLine.Cell
pick_free_move = |arena, occupied, ship, goal_x, goal_y| {
    cands = candidate_move_cells(ship, goal_x, goal_y)
    List.fold_until(cands, make_cell(ship.x, ship.y), |fallback, c| {
        in_bounds = GridLine.contains(arena.bounds, c)
        blocked = is_asteroid(arena, c) or cell_occupied(occupied, c)
        if in_bounds and !blocked and !(c.x == ship.x and c.y == ship.y) {
            Break(c)
        } else {
            Continue(fallback)
        }
    })
}

move_one_step : Arena, List(Ship), Ship, List(Ship), List(Ship), Order -> Ship
move_one_step = |arena, occupied, ship, allies, enemies, order| {
    if !ship.alive {
        ship
    } else {
        stats = hull_stats(ship.hull)
        match nearest_ship(ship, enemies) {
            Err(_) => ship
            Ok(foe) => {
                dist = ship_dist(ship, foe)
                los_ok = has_clear_los(arena, make_cell(ship.x, ship.y), make_cell(foe.x, foe.y))
                goal = match order {
                    Rush => make_cell(
                        step_coord_toward(ship.x, foe.x, arena_cols),
                        step_coord_toward(ship.y, foe.y, arena_rows),
                    )
                    Kite =>
                        if dist < stats.range and dist >= 1 {
                            make_cell(
                                step_coord_away(ship.x, foe.x, arena_cols),
                                step_coord_away(ship.y, foe.y, arena_rows),
                            )
                        } else if dist > stats.range or !los_ok {
                            make_cell(
                                step_coord_toward(ship.x, foe.x, arena_cols),
                                step_coord_toward(ship.y, foe.y, arena_rows),
                            )
                        } else {
                            make_cell(ship.x, ship.y)
                        }
                    Screen =>
                        match heaviest_living(allies) {
                            Ok(anchor) =>
                                if anchor.id != ship.id and ship_dist(ship, anchor) > 2 {
                                    make_cell(
                                        step_coord_toward(ship.x, anchor.x, arena_cols),
                                        step_coord_toward(ship.y, anchor.y, arena_rows),
                                    )
                                } else if dist > stats.range or !los_ok {
                                    make_cell(
                                        step_coord_toward(ship.x, foe.x, arena_cols),
                                        step_coord_toward(ship.y, foe.y, arena_rows),
                                    )
                                } else {
                                    make_cell(ship.x, ship.y)
                                }
                            Err(_) => make_cell(ship.x, ship.y)
                        }
                    Focus =>
                        if dist > stats.range or !los_ok {
                            make_cell(
                                step_coord_toward(ship.x, foe.x, arena_cols),
                                step_coord_toward(ship.y, foe.y, arena_rows),
                            )
                        } else {
                            make_cell(ship.x, ship.y)
                        }
                }
                if goal.x == ship.x and goal.y == ship.y {
                    ship
                } else {
                    chosen = pick_free_move(arena, occupied, ship, goal.x, goal.y)
                    { ..ship, x: chosen.x, y: chosen.y }
                }
            }
        }
    }
}

move_fleet : Arena, List(Ship), List(Ship), List(Ship), Order -> List(Ship)
move_fleet = |arena, moving, other_occupied, enemies, order| {
    steps_for = |s| hull_stats(s.hull).speed
    List.fold(moving, [], |placed, ship| {
        # Keep unmoved ships from the roster in occupied check as well.
        remaining = List.keep_if(moving, |m| m.id > ship.id)
        occ = List.concat(List.concat(placed, remaining), other_occupied)
        s1 = move_one_step(arena, occ, ship, moving, enemies, order)
        s2 = if steps_for(ship) >= 2 {
            occ2 = List.concat(List.concat(placed, remaining), other_occupied)
            move_one_step(arena, occ2, s1, moving, enemies, order)
        } else {
            s1
        }
        List.append(placed, s2)
    })
}

# Stance & order attack/defense modifiers.
attack_power : Ship, Ship, Stance, Order -> U64
attack_power = |attacker, target, stance, order| {
    base = hull_stats(attacker.hull).attack
    stance_bonus = match stance {
        Wedge => 2
        Line => 1
        Flank => if attacker.y <= 2 or attacker.y >= 7 { 2 } else { 1 }
        Turtle => 0
    }
    order_bonus = match order {
        Rush => if ship_dist(attacker, target) <= 2 { 1 } else { 0 }
        _ => 0
    }
    base + stance_bonus + order_bonus
}

defense_power : Ship, List(Ship), Stance, Order -> U64
defense_power = |defender, allies, stance, order| {
    base = hull_stats(defender.hull).defense
    stance_bonus = match stance {
        Wedge => 0
        Line => 1
        Flank => 0
        Turtle => 3
    }
    screen_bonus = match order {
        Screen =>
            match heaviest_living(allies) {
                Ok(anchor) =>
                    if anchor.id == defender.id and List.any(allies, |a| a.alive and a.id != defender.id and ship_dist(a, defender) <= 2) {
                        1
                    } else {
                        0
                    }
                Err(_) => 0
            }
        _ => 0
    }
    base + stance_bonus + screen_bonus
}

# Select a visible target in weapon range and track LOS blocks encountered.
pick_target : Arena, Ship, List(Ship), Order -> { target : Try(Ship, [None]), los_blocks : U64 }
pick_target = |arena, attacker, enemies, order| {
    range = hull_stats(attacker.hull).range
    in_range = List.keep_if(enemies, |e| e.alive and ship_dist(attacker, e) <= range)
    check_res = List.fold(in_range, { clear: [], blocks: 0.U64 }, |acc, e| {
        if has_clear_los(arena, make_cell(attacker.x, attacker.y), make_cell(e.x, e.y)) {
            { ..acc, clear: List.append(acc.clear, e) }
        } else {
            { ..acc, blocks: acc.blocks + 1 }
        }
    })
    chosen = List.fold(check_res.clear, Err(None), |best, cand| match best {
        Err(_) => Ok(cand)
        Ok(prev) => match order {
            Focus =>
                if cand.hp < prev.hp or (cand.hp == prev.hp and cand.id < prev.id) { Ok(cand) } else { Ok(prev) }
            _ => {
                dc = ship_dist(attacker, cand)
                dp = ship_dist(attacker, prev)
                if dc < dp or (dc == dp and cand.id < prev.id) { Ok(cand) } else { Ok(prev) }
            }
        }
    })
    { target: chosen, los_blocks: check_res.blocks }
}

compute_shot_damage : Arena, Ship, Ship, List(Ship), Stance, Order, Stance, Order, U64 -> { dmg : U64, nebula : Bool }
compute_shot_damage = |arena, attacker, target, target_allies, atk_stance, atk_order, def_stance, def_order, atk_bonus| {
    atk = attack_power(attacker, target, atk_stance, atk_order) + atk_bonus
    def = defense_power(target, target_allies, def_stance, def_order)
    raw = if atk > def + 2 { atk - def } else { 2 }
    neb = has_nebula_on_line(arena, make_cell(attacker.x, attacker.y), make_cell(target.x, target.y))
    final_dmg = if neb {
        scaled = (raw * 3) / 4
        if scaled == 0 { 1 } else { scaled }
    } else {
        raw
    }
    { dmg: final_dmg, nebula: neb }
}

DamageHit : { id : U64, dmg : U64, nebula : Bool }

accumulate_fleet_volley : Arena, List(Ship), List(Ship), Stance, Order, Stance, Order, U64 -> { hits : List(DamageHit), los_blocks : U64, nebula_hits : U64, shots : U64 }
accumulate_fleet_volley = |arena, attackers, defenders, atk_stance, atk_order, def_stance, def_order, atk_bonus| {
    List.fold(attackers, { hits: [], los_blocks: 0.U64, nebula_hits: 0.U64, shots: 0.U64 }, |acc, ship| {
        if !ship.alive {
            acc
        } else {
            picked = pick_target(arena, ship, defenders, atk_order)
            match picked.target {
                Err(_) => { ..acc, los_blocks: acc.los_blocks + picked.los_blocks }
                Ok(target) => {
                    shot = compute_shot_damage(arena, ship, target, defenders, atk_stance, atk_order, def_stance, def_order, atk_bonus)
                    {
                        hits: List.append(acc.hits, { id: target.id, dmg: shot.dmg, nebula: shot.nebula }),
                        los_blocks: acc.los_blocks + picked.los_blocks,
                        nebula_hits: acc.nebula_hits + (if shot.nebula { 1 } else { 0 }),
                        shots: acc.shots + 1,
                    }
                }
            }
        }
    })
}

apply_damage_list : List(Ship), List(DamageHit), U64, Order -> { ships : List(Ship), markers : List(DestructionMarker) }
apply_damage_list = |ships, hits, tick, atk_order| {
    List.fold(ships, { ships: [], markers: [] }, |acc, ship| {
        if !ship.alive {
            { ..acc, ships: List.append(acc.ships, ship) }
        } else {
            info = List.fold(hits, { total: 0.U64, nebula: Bool.False }, |s, h| {
                if h.id == ship.id {
                    { total: s.total + h.dmg, nebula: s.nebula or h.nebula }
                } else {
                    s
                }
            })
            if info.total >= ship.hp {
                dead = { ..ship, hp: 0, alive: Bool.False }
                cause = if info.nebula {
                    "nebula_ambush"
                } else {
                    match atk_order {
                        Focus => "focus_fire"
                        Rush => "ram_rush"
                        Kite => "kite_snipe"
                        Screen => "escort_volley"
                    }
                }
                side_str = match ship.side {
                    Player => "player"
                    Rival => "rival"
                }
                marker = {
                    tick,
                    x: ship.x,
                    y: ship.y,
                    hull: hull_stats(ship.hull).code,
                    side: side_str,
                    cause,
                }
                {
                    ships: List.append(acc.ships, dead),
                    markers: List.append(acc.markers, marker),
                }
            } else {
                { ..acc, ships: List.append(acc.ships, { ..ship, hp: ship.hp - info.total }) }
            }
        }
    })
}

living_hp_sum : List(Ship) -> U64
living_hp_sum = |ships| List.fold(ships, 0, |acc, s| if s.alive { acc + s.hp } else { acc })

living_count : List(Ship) -> U64
living_count = |ships| List.fold(ships, 0, |acc, s| if s.alive { acc + 1 } else { acc })

step_battle_tick : Model -> Model
step_battle_tick = |m| {
    b = m.battle
    if b.outcome == "win" or b.outcome == "loss" or b.outcome == "draw" {
        m
    } else {
        next_tick = b.tick + 1
        # Simultaneous movement from the same pre-tick snapshot.
        next_p_pos = move_fleet(m.arena, b.player_ships, b.rival_ships, b.rival_ships, m.order)
        next_r_pos = move_fleet(m.arena, b.rival_ships, b.player_ships, b.player_ships, b.rival_order)
        # Simultaneous firing from post-move positions using id-spatial LOS + nebula modifiers.
        p_volley = accumulate_fleet_volley(m.arena, next_p_pos, next_r_pos, m.stance, m.order, b.rival_stance, b.rival_order, 0)
        r_volley = accumulate_fleet_volley(m.arena, next_r_pos, next_p_pos, b.rival_stance, b.rival_order, m.stance, m.order, b.alert / 2)
        p_res = apply_damage_list(next_p_pos, r_volley.hits, next_tick, b.rival_order)
        r_res = apply_damage_list(next_r_pos, p_volley.hits, next_tick, m.order)
        next_fog = update_player_fog(m.arena, b.fog, p_res.ships)
        p_alive = living_count(p_res.ships)
        r_alive = living_count(r_res.ships)
        outcome = if p_alive == 0 and r_alive == 0 {
            "draw"
        } else if r_alive == 0 {
            "win"
        } else if p_alive == 0 {
            "loss"
        } else if next_tick >= max_battle_ticks {
            php = living_hp_sum(p_res.ships)
            rhp = living_hp_sum(r_res.ships)
            if php > rhp { "win" } else if rhp > php { "loss" } else { "draw" }
        } else {
            "active"
        }
        p_state = if outcome == "win" { "cleared" } else if outcome == "loss" { "wiped" } else if outcome == "draw" { "draw" } else { "engage" }
        r_state = if outcome == "loss" { "cleared" } else if outcome == "win" { "wiped" } else if outcome == "draw" { "draw" } else { "engage" }
        pc = centroid(p_res.ships)
        rc = centroid(r_res.ships)
        p_frames = List.append(b.player_frames, { tick: next_tick, x: pc.0, y: pc.1, state: p_state })
        r_frames = List.append(b.rival_frames, { tick: next_tick, x: rc.0, y: rc.1, state: r_state })
        new_markers = List.concat(b.markers, List.concat(p_res.markers, r_res.markers))
        updated_battle = {
            ..b,
            active: outcome == "active",
            tick: next_tick,
            player_ships: p_res.ships,
            rival_ships: r_res.ships,
            fog: next_fog,
            player_frames: p_frames,
            rival_frames: r_frames,
            markers: new_markers,
            los_blocks: b.los_blocks + p_volley.los_blocks + r_volley.los_blocks,
            nebula_hits: b.nebula_hits + p_volley.nebula_hits + r_volley.nebula_hits,
            volleys: b.volleys + p_volley.shots + r_volley.shots,
            outcome,
        }
        base_m = { ..m, battle: updated_battle }
        if outcome == "active" {
            {
                ..base_m,
                phase: "active",
                notice: "Tick ${next_tick.to_str()}/${max_battle_ticks.to_str()}: you ${p_alive.to_str()} ships (${living_hp_sum(p_res.ships).to_str()} HP), ${visible_foe_count(next_fog, r_res.ships).to_str()} foe(s) in sensor view. Unseen foes stay hidden.",
            }
        } else {
            finalize_battle(base_m)
        }
    }
}

run_battle_to_end : Model, U64 -> Model
run_battle_to_end = |m, remaining| {
    if remaining == 0 or m.battle.outcome == "win" or m.battle.outcome == "loss" or m.battle.outcome == "draw" {
        m
    } else {
        run_battle_to_end(step_battle_tick(m), remaining - 1)
    }
}

last_marker_or_centroid : List(DestructionMarker), Str, List(Ship), U64 -> (I64, I64, Str)
last_marker_or_centroid = |markers, side, ships, _tick| {
    side_markers = List.keep_if(markers, |mk| mk.side == side)
    match List.last(side_markers) {
        Ok(mk) => (U64.to_i64_wrap(mk.x), U64.to_i64_wrap(mk.y), mk.cause)
        Err(_) => {
            c = centroid(ships)
            (c.0, c.1, "stalemate_draw")
        }
    }
}


# ---------------------------------------------------------------------------
# Campaign: beat all 4 rivals before 4 strikes; alert escalates per rival beaten
# ---------------------------------------------------------------------------

max_strikes : U64
max_strikes = 4

alert_level : Model -> U64
alert_level = |m| if List.len(m.beaten) > 3 { 3 } else { List.len(m.beaten) }

campaign_state : Model -> Str
campaign_state = |m| {
    if List.len(m.beaten) >= 4 { "won" }
    else if m.strikes >= max_strikes { "lost" }
    else { "active" }
}

campaign_over : Model -> Bool
campaign_over = |m| campaign_state(m) != "active"

grade_of : Model -> Str
grade_of = |m| {
    if campaign_state(m) == "lost" {
        if List.len(m.beaten) >= 2 { "C" } else if List.len(m.beaten) == 1 { "D" } else { "F" }
    } else if m.score >= 1200 { "S" }
    else if m.score >= 900 { "A" }
    else if m.score >= 650 { "B" }
    else if m.score >= 400 { "C" }
    else if m.score >= 150 { "D" }
    else { "F" }
}

ship_visible : Fog.State, Ship -> Bool
ship_visible = |fog, ship| match Fog.at(fog, make_cell(ship.x, ship.y)) {
    Ok(Fog.Tile.Visible) => Bool.True
    _ => Bool.False
}

visible_foe_count : Fog.State, List(Ship) -> U64
visible_foe_count = |fog, ships| List.fold(ships, 0, |acc, sh| if sh.alive and ship_visible(fog, sh) { acc + 1 } else { acc })

goal_line : Model -> Str
goal_line = |m| {
    beaten_str = if List.len(m.beaten) == 0 {
        "none yet"
    } else {
        "rivals ${Str.join_with(List.map(m.beaten, |r| r.to_str()), ",")}"
    }
    "GOAL: beat all 4 rivals (${List.len(m.beaten).to_str()}/4, ${beaten_str}) before ${max_strikes.to_str()} strikes (${m.strikes.to_str()}/${max_strikes.to_str()})."
}

danger_line : Model -> Str
danger_line = |m| {
    cost = fleet_cost(m.fleet)
    if campaign_state(m) == "won" {
        "DANGER: none - campaign WON. [restart] starts a fresh campaign, setup kept."
    } else if campaign_state(m) == "lost" {
        "DANGER: campaign LOST at ${m.strikes.to_str()} strikes. [restart] keeps your setup."
    } else if !budget_valid(m.fleet) {
        "DANGER: fleet ${cost.to_str()}/100 cannot engage - load a preset or add hulls."
    } else if m.battle.outcome == "active" {
        clock = if m.battle.tick >= 30 {
            " Clock: ${(max_battle_ticks - m.battle.tick).to_str()}t left, HP decides."
        } else {
            ""
        }
        "DANGER: live, setup locked; ${visible_foe_count(m.battle.fog, m.battle.rival_ships).to_str()} foe(s) seen.${clock}"
    } else if cost < 100 {
        "DANGER: understrength ${cost.to_str()}/100 vs a 100-pt ghost at alert ${alert_level(m).to_str()}."
    } else {
        "DANGER: ${m.battle.rival_name} (${stance_code(m.battle.rival_stance)}/${order_code(m.battle.rival_order)}) at alert ${alert_level(m).to_str()} (+${(alert_level(m) * 4).to_str()} HP/ship)."
    }
}

grade_line : Model -> Str
grade_line = |m| {
    suffix = if campaign_over(m) { "final" } else { "provisional" }
    "Grade: ${grade_of(m)} (${suffix}) | Score ${m.score.to_str()} | Alert ${alert_level(m).to_str()} | Campaign ${campaign_state(m)}"
}

finalize_battle : Model -> Model
finalize_battle = |m| {
    b = m.battle
    sk_id = m.skirmishes + 1
    p_fail = last_marker_or_centroid(b.markers, "player", b.player_ships, b.tick)
    r_fail = last_marker_or_centroid(b.markers, "rival", b.rival_ships, b.tick)
    p_outcome = if b.outcome == "win" {
        Cleared
    } else {
        cause = if b.outcome == "draw" { "stalemate_draw" } else { p_fail.2 }
        Failed({ tick: b.tick, x: p_fail.0, y: p_fail.1, cause })
    }
    r_outcome = if b.outcome == "loss" {
        Cleared
    } else {
        cause = if b.outcome == "draw" { "stalemate_draw" } else { r_fail.2 }
        Failed({ tick: b.tick, x: r_fail.0, y: r_fail.1, cause })
    }
    p_attempt : Overlay.Attempt
    p_attempt = {
        attempt_id: "self-${sk_id.to_str()}",
        player_id: "p1",
        label: "Self #${sk_id.to_str()} (${stance_code(m.stance)}/${order_code(m.order)})",
        seed: m.seed,
        frames: b.player_frames,
        outcome: p_outcome,
    }
    r_attempt : Overlay.Attempt
    r_attempt = {
        attempt_id: "rival-${b.rival_id.to_str()}-${sk_id.to_str()}",
        player_id: if b.rival_id == 0 { "self-ghost" } else { "rival-${b.rival_id.to_str()}" },
        label: "${b.rival_name} #${sk_id.to_str()}",
        seed: m.seed,
        frames: b.rival_frames,
        outcome: r_outcome,
    }
    next_overlay = Overlay.add_attempt(Overlay.add_attempt(m.overlay, p_attempt), r_attempt)
    dur = Overlay.duration_ticks(next_overlay)
    next_ctrl = Overlay.seek_clamped(m.overlay_ctrl, dur, dur)
    # A self-ghost built from a weak fleet is an exhibition, not a campaign
    # win: it pays a token 10 and never advances the beaten list.
    ghost_cost = match List.last(m.self_ghosts) {
        Ok(g) => fleet_cost(g.fleet)
        Err(_) => 0
    }
    exhibition = b.rival_id == 0 and ghost_cost < 80
    self_bonus = if b.rival_id == 0 and b.outcome == "win" and !exhibition { 50 } else { 0 }
    # Combat is deterministic, so score pays for the first win (or draw)
    # against each rival only: re-seeding, stance/order swaps and fleet
    # permutations against an already-beaten ghost cannot farm grade points.
    score_key = "${b.rival_id.to_str()}/${b.outcome}"
    already_scored = List.any(m.scored_keys, |k| k == score_key)
    speed_bonus = if b.tick < max_battle_ticks { (max_battle_ticks - b.tick) * 2 } else { 0 }
    delta_score = if already_scored {
        0
    } else if exhibition {
        if b.outcome == "win" { 10 } else { 0 }
    } else if b.outcome == "win" {
        100 + living_hp_sum(b.player_ships) + b.rival_id * 20 + b.alert * 25 + speed_bonus + self_bonus
    } else if b.outcome == "draw" {
        20
    } else {
        0
    }
    new_score = m.score + delta_score
    beaten_next = if b.outcome == "win" and b.rival_id >= 1 and !List.any(m.beaten, |r| r == b.rival_id) {
        List.append(m.beaten, b.rival_id)
    } else {
        m.beaten
    }
    strikes_next = m.strikes + (if b.outcome == "loss" and b.rival_id >= 1 { 1 } else { 0 })
    campaign_note = if List.len(beaten_next) >= 4 {
        " CAMPAIGN WON!"
    } else if strikes_next >= max_strikes {
        " CAMPAIGN LOST - [restart] keeps your setup."
    } else if b.outcome == "win" and b.rival_id >= 1 {
        " Rivals beaten ${List.len(beaten_next).to_str()}/4, alert rises."
    } else if b.outcome == "loss" and b.rival_id >= 1 {
        " Strike ${strikes_next.to_str()}/${max_strikes.to_str()}."
    } else if exhibition {
        " Exhibition ghost: no campaign credit."
    } else {
        ""
    }
    ghost : SelfGhost
    ghost = {
        id: sk_id,
        seed: m.seed,
        fleet: m.fleet,
        stance: m.stance,
        order: m.order,
        outcome: b.outcome,
        score: delta_score,
    }
    next_ghosts = cap_tail(List.append(m.self_ghosts, ghost), max_self_ghosts)
    next_markers = cap_tail(List.concat(m.all_markers, b.markers), max_all_markers)
    w = m.wins + (if b.outcome == "win" { 1 } else { 0 })
    l = m.losses + (if b.outcome == "loss" { 1 } else { 0 })
    d = m.draws + (if b.outcome == "draw" { 1 } else { 0 })
    verdict = if b.outcome == "win" { "VICTORY" } else if b.outcome == "loss" { "DEFEAT" } else { "DRAW" }
    {
        ..m,
        overlay: next_overlay,
        overlay_ctrl: next_ctrl,
        self_ghosts: next_ghosts,
        all_markers: next_markers,
        wins: w,
        beaten: beaten_next,
        strikes: strikes_next,
        losses: l,
        draws: d,
        skirmishes: sk_id,
        score: new_score,
        scored_keys: if already_scored or delta_score == 0 or exhibition { m.scored_keys } else { List.append(m.scored_keys, score_key) },
        total_los_blocks: m.total_los_blocks + b.los_blocks,
        total_nebula_hits: m.total_nebula_hits + b.nebula_hits,
        phase: b.outcome,
        notice: "${verdict} vs ${b.rival_name} in ${b.tick.to_str()} ticks! +${delta_score.to_str()} pts${if already_scored { " (this rival already scored - beat a new rival to score)" } else { "" }}.${campaign_note} Ghost saved.",
    }
}

cap_tail : List(a), U64 -> List(a)
cap_tail = |items, cap| {
    len = List.len(items)
    if len > cap {
        List.drop_first(items, len - cap)
    } else {
        items
    }
}

# ---------------------------------------------------------------------------
# Command Dispatch & Update
# ---------------------------------------------------------------------------
# Canonicalise input so the recorded tape always replays to the same state:
# lowercase, tabs and snapshot delimiters become spaces, runs collapse.
# An empty command is a status request, never a silent no-op.
normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    lowered = RocText.lowercase(Str.trim(raw))
    spaced = List.map(Str.to_utf8(lowered), |b| if b == 58 or b == 59 or b == 9 { 32 } else { b })
    text = match Str.from_utf8(spaced) {
        Ok(t) => t
        Err(_) => ""
    }
    parts = List.keep_if(Str.split_on(text, " "), |part| part != "")
    joined = Str.join_with(parts, " ")
    if joined == "" { "status" } else { joined }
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
id_cohort_base_update = |m, _dt, raw_cmd| {
    cmd = normalize_cmd(raw_cmd)
    if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "Command tape full (${max_command_log.to_str()}). Snapshot this run; a fresh host seed starts over." }
    } else {
        record_cmd(dispatch(m, cmd), cmd)
    }
}


# Same dispatch as the world program, so "records" toggles and is taped
# like every other command instead of living outside the snapshot.
stdio_update : Model, Str -> Model
stdio_update = |m, line| update(m, 1, line)

toggle_inspect : Model, Str -> Model
toggle_inspect = |m, mode| { ..m, inspect: if m.inspect == mode { "" } else { mode } }
dispatch : Model, Str -> Model
dispatch = |m, cmd| {
    parts = List.keep_if(Str.split_on(cmd, " "), |part| part != "")
    verb = List.first(parts) ?? ""
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    argc = List.len(parts) - 1
    no_arg = ["engage", "run", "next", "step", "mirror", "clear", "status", "close", "reset", "restart", "new", "help", "?", "legend", "map", "board", "fleet", "roster", "graph", "export", "records"]
    one_arg = ["rival", "seed", "stance", "formation", "order", "add", "remove", "rm", "preset"]
    known = List.any(no_arg, |v| v == verb) or List.any(one_arg, |v| v == verb) or verb == "overlay" or verb == "replay"
    if !known {
        { ..m, notice: "Unknown command '${cmd}'. Nothing changed - type 'help'." }
    } else if List.any(no_arg, |v| v == verb) and argc != 0 {
        { ..m, notice: "Usage: ${verb} (no arguments). Nothing changed." }
    } else if List.any(one_arg, |v| v == verb) and argc != 1 {
        { ..m, notice: "Usage: ${verb} <one argument>. Nothing changed." }
    } else if (verb == "overlay" or verb == "replay") and argc > 2 {
        { ..m, notice: "Usage: replay [<tick>|step|back|play|loop|speed <n>|filter <f>]. Nothing changed." }
    } else if verb == "help" or verb == "?" {
        toggle_inspect(m, "help")
    } else if verb == "legend" or verb == "map" or verb == "board" {
        toggle_inspect(m, "legend")
    } else if verb == "fleet" or verb == "roster" {
        toggle_inspect(m, "fleet")
    } else if verb == "graph" {
        toggle_inspect(m, "graph")
    } else if verb == "export" {
        toggle_inspect(m, "export")
    } else if verb == "records" {
        toggle_inspect(m, "records")
    } else if verb == "overlay" or verb == "replay" {
        cmd_replay(m, arg1, arg2)
    } else if verb == "close" {
        { ..m, inspect: "", notice: "Back to the arena. ${goal_line(m)}" }
    } else if verb == "status" {
        { ..m, inspect: "", notice: "${goal_line(m)} ${grade_line(m)}" }
    } else {
        base = { ..m, inspect: "" }
        match verb {
            "engage" => cmd_engage(base)
            "run" => cmd_engage(base)
            "next" => cmd_rival(base, U64.to_str(m.active_rival % 4 + 1))
            "step" => cmd_step(base)
            "rival" => cmd_rival(base, arg1)
            "mirror" => cmd_rival(base, "self")
            "seed" => cmd_seed(base, arg1)
            "stance" => cmd_stance(base, arg1)
            "formation" => cmd_stance(base, arg1)
            "order" => cmd_order(base, arg1)
            "add" => cmd_add_hull(base, arg1)
            "remove" => cmd_remove_hull(base, arg1)
            "rm" => cmd_remove_hull(base, arg1)
            "clear" => cmd_clear_fleet(base)
            "preset" => cmd_preset(base, arg1)
            "reset" => cmd_reset(base)
            "restart" => cmd_restart(base)
            "new" => cmd_restart(base)
            _ => { ..m, notice: "Unknown command '${cmd}'. Nothing changed - type 'help'." }
        }
    }
}

# reset restages the current matchup only; restart starts a fresh campaign.
# Both keep the player's setup (fleet/stance/order/rival/seed) and both are
# recorded on the tape, so snapshots replay them exactly.
cmd_reset : Model -> Model
cmd_reset = |m| {
    if setup_locked(m) {
        locked_notice(m)
    } else {
        next = restage_battle(m)
        { ..next, notice: "Battle restaged vs ${next.battle.rival_name}; campaign, score and setup kept." }
    }
}

cmd_restart : Model -> Model
cmd_restart = |m| {
    if setup_locked(m) {
        locked_notice(m)
    } else {
        fresh = init(m.seed)
        kept = {
            ..fresh,
            initial_seed: m.initial_seed,
            command_log: m.command_log,
            arena: m.arena,
            fleet: m.fleet,
            stance: m.stance,
            order: m.order,
            active_rival: m.active_rival,
        }
        next = restage_battle(kept)
        { ..next, notice: "Fresh campaign vs ${next.battle.rival_name}; fleet/stance/order/seed kept. Beat all 4 rivals before ${max_strikes.to_str()} strikes." }
    }
}

setup_locked : Model -> Bool
setup_locked = |m| m.battle.outcome == "active" and m.battle.tick > 0

locked_notice : Model -> Model
locked_notice = |m| { ..m, notice: "Battle live at tick ${m.battle.tick.to_str()}: setup locked. Finish it with [step] or [engage]; stance/order may still change." }


restage_battle : Model -> Model
restage_battle = |m| {
    b = make_ready_battle(m.arena, m.fleet, m.stance, m.active_rival, m.use_self_ghost, m.self_ghosts, alert_level(m))
    { ..m, battle: b, phase: "ready" }
}

cmd_engage : Model -> Model
cmd_engage = |m| {
    if campaign_over(m) {
        { ..m, notice: "Campaign ${campaign_state(m)} (grade ${grade_of(m)}). [restart] for a fresh campaign, setup kept." }
    } else if !budget_valid(m.fleet) {
        cost = fleet_cost(m.fleet)
        { ..m, notice: "Budget invalid (${cost.to_str()}/${max_budget.to_str()}). Fix fleet before engaging." }
    } else {
        staged = if m.battle.outcome == "active" {
            m
        } else {
            restage_battle(m)
        }
        run_battle_to_end(staged, max_battle_ticks)
    }
}

cmd_step : Model -> Model
cmd_step = |m| {
    if campaign_over(m) {
        { ..m, notice: "Campaign ${campaign_state(m)} (grade ${grade_of(m)}). [restart] for a fresh campaign, setup kept." }
    } else if !budget_valid(m.fleet) {
        cost = fleet_cost(m.fleet)
        { ..m, notice: "Budget invalid (${cost.to_str()}/${max_budget.to_str()}). Fix fleet before stepping." }
    } else {
        staged = if m.battle.outcome == "active" {
            m
        } else {
            restage_battle(m)
        }
        step_battle_tick(staged)
    }
}

cmd_rival : Model, Str -> Model
cmd_rival = |m, arg| {
    if setup_locked(m) {
        locked_notice(m)
    } else     if arg == "self" or arg == "mirror" {
        match List.last(m.self_ghosts) {
            Ok(g) => {
                next = restage_battle({ ..m, use_self_ghost: Bool.True })
                { ..next, notice: "Rival set to Self-Ghost #${g.id.to_str()} (${stance_code(g.stance)}/${order_code(g.order)})." }
            }
            Err(_) => { ..m, notice: "No self-ghost saved yet. Run 'engage' first." }
        }
    } else {
        match RocText.canonical_u64(arg) {
            Ok(n) =>
                if n >= 1 and n <= 4 {
                    spec = rival_spec(n)
                    next = restage_battle({ ..m, active_rival: n, use_self_ghost: Bool.False })
                    { ..next, notice: "Rival ${n.to_str()}: ${spec.name} (${stance_code(spec.stance)}/${order_code(spec.order)}, 100 pts)." }
                } else {
                    { ..m, notice: "Usage: rival <1..4|self>." }
                }
            Err(_) => { ..m, notice: "Usage: rival <1..4|self>." }
        }
    }
}

cmd_seed : Model, Str -> Model
cmd_seed = |m, arg| {
    if setup_locked(m) {
        locked_notice(m)
    } else     match RocText.canonical_u64(arg) {
        Ok(raw_seed) => {
            s = raw_seed % 1000000
            arena = build_arena(s)
            next = restage_battle({ ..m, seed: s, arena })
            { ..next, notice: "Arena re-seeded to ${s.to_str()} (16x10 asteroids & nebulae updated)." }
        }
        Err(_) => { ..m, notice: "Usage: seed <non-negative integer>." }
    }
}

cmd_stance : Model, Str -> Model
cmd_stance = |m, arg| {
    match parse_stance(arg) {
        Ok(s) => {
            if m.battle.outcome == "active" and m.battle.tick > 0 {
                { ..m, stance: s, notice: "Stance ${stance_code(s)} applies next tick (battle continues)." }
            } else {
                next = restage_battle({ ..m, stance: s })
                { ..next, notice: "Formation stance set to ${stance_code(s)}." }
            }
        }
        Err(_) => { ..m, notice: "Usage: stance <wedge|line|flank|turtle>." }
    }
}

cmd_order : Model, Str -> Model
cmd_order = |m, arg| {
    match parse_order(arg) {
        Ok(o) => {
            if m.battle.outcome == "active" and m.battle.tick > 0 {
                { ..m, order: o, notice: "Order ${order_code(o)} applies next tick (battle continues)." }
            } else {
                next = restage_battle({ ..m, order: o })
                { ..next, notice: "Standing order set to ${order_code(o)}." }
            }
        }
        Err(_) => { ..m, notice: "Usage: order <focus|kite|rush|screen>." }
    }
}

cmd_add_hull : Model, Str -> Model
cmd_add_hull = |m, arg| {
    if setup_locked(m) {
        locked_notice(m)
    } else     match parse_hull(arg) {
        Err(_) => { ..m, notice: "Usage: add <dreadnought|cruiser|frigate|corvette>." }
        Ok(hull) => {
            stats = hull_stats(hull)
            cur_cost = fleet_cost(m.fleet)
            if List.len(m.fleet) >= max_fleet_ships {
                { ..m, notice: "Fleet cap reached (${max_fleet_ships.to_str()} ships max)." }
            } else if cur_cost + stats.cost > max_budget {
                { ..m, notice: "Budget exceeded! Adding ${stats.name} (${stats.cost.to_str()}) hits ${(cur_cost + stats.cost).to_str()}/${max_budget.to_str()}." }
            } else {
                next = restage_battle({ ..m, fleet: List.append(m.fleet, hull) })
                { ..next, notice: "Added ${stats.name} (+${stats.cost.to_str()} pts -> ${fleet_cost(next.fleet).to_str()}/${max_budget.to_str()})." }
            }
        }
    }
}

remove_first_hull : List(Hull), Hull -> Try(List(Hull), [NotFound])
remove_first_hull = |hulls, target| {
    res = List.fold(hulls, { out: [], removed: Bool.False }, |acc, h| {
        if !acc.removed and h == target {
            { ..acc, removed: Bool.True }
        } else {
            { ..acc, out: List.append(acc.out, h) }
        }
    })
    if res.removed { Ok(res.out) } else { Err(NotFound) }
}

cmd_remove_hull : Model, Str -> Model
cmd_remove_hull = |m, arg| {
    if setup_locked(m) {
        locked_notice(m)
    } else     match parse_hull(arg) {
        Err(_) => { ..m, notice: "Usage: remove <dreadnought|cruiser|frigate|corvette>." }
        Ok(hull) => match remove_first_hull(m.fleet, hull) {
            Err(_) => { ..m, notice: "No ${hull_stats(hull).name} in fleet to remove." }
            Ok(updated) => {
                next = restage_battle({ ..m, fleet: updated })
                { ..next, notice: "Removed ${hull_stats(hull).name} (budget ${fleet_cost(updated).to_str()}/${max_budget.to_str()})." }
            }
        }
    }
}

cmd_clear_fleet : Model -> Model
cmd_clear_fleet = |m| {
    if setup_locked(m) {
        locked_notice(m)
    } else {
        next = restage_battle({ ..m, fleet: [] })
        { ..next, notice: "Fleet cleared (0/100). Add hulls before engaging." }
    }
}

cmd_preset : Model, Str -> Model
cmd_preset = |m, arg| {
    if setup_locked(m) {
        locked_notice(m)
    } else     match preset_fleet(arg) {
        Err(_) => { ..m, notice: "Usage: preset <balanced|swarm|brawler|lancer>." }
        Ok((fleet, stance, order, label)) => {
            next = restage_battle({ ..m, fleet, stance, order })
            { ..next, notice: "Loaded ${label} preset (${fleet_cost(fleet).to_str()}/100, ${stance_code(stance)}/${order_code(order)})." }
        }
    }
}

cmd_replay : Model, Str, Str -> Model
cmd_replay = |m, arg1, arg2| {
    dur = Overlay.duration_ticks(m.overlay)
    if arg1 == "" {
        toggle_inspect(m, "overlay")
    } else if arg1 == "play" {
        toggled = Overlay.toggle_play(m.overlay_ctrl)
        stepped = Overlay.step_ticks(toggled, 1)
        clamped = if Overlay.playhead_tick(stepped) > dur and toggled.loop {
            Overlay.seek_clamped(stepped, dur, 0)
        } else {
            Overlay.seek_clamped(stepped, dur, Overlay.playhead_tick(stepped))
        }
        { ..m, inspect: "overlay", overlay_ctrl: clamped, notice: "Replay playing at tick ${Overlay.playhead_tick(clamped).to_str()}/${dur.to_str()}." }
    } else if arg1 == "loop" {
        next_loop = !m.overlay_ctrl.loop
        { ..m, inspect: "overlay", overlay_ctrl: Overlay.set_loop(m.overlay_ctrl, next_loop), notice: "Replay loop: ${if next_loop { "on" } else { "off" }}." }
    } else if arg1 == "speed" {
        match RocText.canonical_u64(arg2) {
            Ok(sp) =>
                if sp < 25 or sp > 1600 {
                    { ..m, inspect: "overlay", notice: "Usage: replay speed <25..1600>. Nothing changed." }
                } else {
                    ctrl = Overlay.set_speed_x100(m.overlay_ctrl, sp)
                    { ..m, inspect: "overlay", overlay_ctrl: ctrl, notice: "Replay speed set to ${ctrl.speed_x100.to_str()}x100." }
                }
            Err(_) => { ..m, inspect: "overlay", notice: "Usage: replay speed <25..1600>." }
        }
    } else if arg1 == "step" {
        ctrl = Overlay.step_ticks(m.overlay_ctrl, 1)
        clamped = Overlay.seek_clamped(ctrl, dur, Overlay.playhead_tick(ctrl))
        { ..m, inspect: "overlay", overlay_ctrl: clamped, notice: "Replay playhead at tick ${Overlay.playhead_tick(clamped).to_str()}/${dur.to_str()}." }
    } else if arg1 == "back" {
        ctrl = Overlay.step_ticks(m.overlay_ctrl, -1)
        { ..m, inspect: "overlay", overlay_ctrl: ctrl, notice: "Replay playhead at tick ${Overlay.playhead_tick(ctrl).to_str()}/${dur.to_str()}." }
    } else if arg1 == "filter" {
        if arg2 == "all" {
            { ..m, inspect: "overlay", overlay_filter: All, notice: "Replay filter: all." }
        } else if arg2 == "winners" {
            { ..m, inspect: "overlay", overlay_filter: Winners, notice: "Replay filter: winners." }
        } else if arg2 == "failures" {
            { ..m, inspect: "overlay", overlay_filter: Failures, notice: "Replay filter: failures." }
        } else {
            match RocText.canonical_u64(arg2) {
                Ok(n) =>
                    if n < 1 or n > 64 {
                        { ..m, inspect: "overlay", notice: "Usage: replay filter <all|winners|failures|1..64>. Nothing changed." }
                    } else {
                        { ..m, inspect: "overlay", overlay_filter: LastN(n), notice: "Replay filter: last ${n.to_str()}." }
                    }
                Err(_) => { ..m, inspect: "overlay", notice: "Usage: replay filter <all|winners|failures|N>." }
            }
        }
    } else {
        match RocText.canonical_u64(arg1) {
            Ok(t) => {
                ctrl = Overlay.seek_clamped(m.overlay_ctrl, dur, t)
                { ..m, inspect: "overlay", overlay_ctrl: ctrl, notice: "Replay scrubbed to tick ${Overlay.playhead_tick(ctrl).to_str()}/${dur.to_str()}." }
            }
            Err(_) => { ..m, inspect: "overlay", notice: "Usage: replay [<tick>|step|back|play|loop|speed <n>|filter <f>]." }
        }
    }
}

filtered_overlay : Model -> Overlay.Timeline
filtered_overlay = |m| {
    f = match m.overlay_filter {
        All => All
        Winners => WinnersOnly
        Failures => FailuresOnly
        LastN(n) => LastN(n)
    }
    Overlay.filter_attempts(m.overlay, f)
}

# ---------------------------------------------------------------------------
# View & Layout (Escape-free ASCII, <= 78 cols)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "export" {
        view_export(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "fleet" {
        view_fleet(m)
    } else if m.inspect == "graph" {
        view_graph(m)
    } else if m.inspect == "overlay" {
        view_overlay(m)
    } else {
        view_main(m)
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
    cost = fleet_cost(m.fleet)
    ok_tag = if budget_valid(m.fleet) { "OK" } else { "BAD" }
    banner = "=== GHOST ARMADA === Seed ${m.seed.to_str()} | ${m.phase} | Score ${m.score.to_str()}"
    line1 = "W/L/D ${m.wins.to_str()}/${m.losses.to_str()}/${m.draws.to_str()} | Budget ${cost.to_str()}/${max_budget.to_str()} [${ok_tag}] | Ghosts ${List.len(m.self_ghosts).to_str()}"
    line2 = "Stance ${stance_code(m.stance)} | Order ${order_code(m.order)} | vs ${m.battle.rival_name}"
    "${banner}\n${line1}\n${line2}\n${goal_line(m)}\n${danger_line(m)}\n${grade_line(m)}"
}

ship_at : List(Ship), U64, U64 -> Try(Ship, [None])
ship_at = |ships, x, y| {
    List.fold_until(ships, Err(None), |_acc, s| {
        if s.alive and s.x == x and s.y == y { Break(Ok(s)) } else { Continue(Err(None)) }
    })
}

range_u64 : U64 -> List(U64)
range_u64 = |n| List.map_with_index(List.repeat(0.U64, n), |_, i| i)

render_arena_row : Model, U64 -> Str
render_arena_row = |m, y| {
    cells = List.map(range_u64(arena_cols), |x| {
        c = make_cell(x, y)
        match ship_at(m.battle.player_ships, x, y) {
            Ok(s) => hull_stats(s.hull).glyph
            Err(_) => match ship_at(m.battle.rival_ships, x, y) {
                Ok(s) =>
                    if ship_visible(m.battle.fog, s) {
                        RocText.lowercase(hull_stats(s.hull).glyph)
                    } else if is_nebula(m.arena, c) {
                        "~"
                    } else {
                        " "
                    }
                Err(_) =>
                    if is_asteroid(m.arena, c) { "#" }
                    else if is_nebula(m.arena, c) { "~" }
                    else if List.any(m.battle.markers, |mk| mk.x == x and mk.y == y) { "x" }
                    else {
                        match Fog.at(m.battle.fog, c) {
                            Ok(Fog.Tile.Visible) => "."
                            Ok(Fog.Tile.Explored) => ":"
                            _ => " "
                        }
                    }
            }
        }
    })
    row_lbl = U64.to_str(y)
    "${row_lbl}|${Str.join_with(cells, " ")}|"
}

next_stance_code : Stance -> Str
next_stance_code = |st| match st {
    Wedge => "line"
    Line => "flank"
    Flank => "turtle"
    Turtle => "wedge"
}

next_order_code : Order -> Str
next_order_code = |o| match o {
    Focus => "kite"
    Kite => "rush"
    Rush => "screen"
    Screen => "focus"
}

next_preset_code : Model -> Str
next_preset_code = |m| {
    if m.fleet == [Dreadnought, Cruiser, Frigate, Corvette, Corvette] { "swarm" }
    else if List.len(m.fleet) == 10 { "brawler" }
    else if m.fleet == [Dreadnought, Dreadnought, Corvette, Corvette] { "lancer" }
    else { "balanced" }
}

# Every label inside [] is an exact command the text box / deck / terminal
# accepts verbatim, and only commands that do something in this state appear.
buttons_line : Model -> Str
buttons_line = |m| {
    row = |cmds| "Buttons: ${Str.join_with(List.map(cmds, |c| "[${c}]"), " ")}"
    if m.inspect == "overlay" {
        "${row(["replay step", "replay back", "replay play", "close"])}\n${row(["help", "restart"])}"
    } else if m.inspect != "" {
        if campaign_over(m) or !budget_valid(m.fleet) {
            row(["close", "fleet", "help", "restart"])
        } else {
            row(["close", "engage", "fleet", "help"])
        }
    } else if campaign_over(m) {
        "${row(["restart", "overlay", "records", "help"])}\n${row(["fleet", "legend"])}"
    } else if m.battle.outcome == "active" {
        "${row(["step", "engage", "order ${next_order_code(m.order)}", "stance ${next_stance_code(m.stance)}"])}\n${row(["help", "legend"])}"
    } else if !budget_valid(m.fleet) {
        can_add = fleet_cost(m.fleet) + 10 <= max_budget and List.len(m.fleet) < max_fleet_ships
        first = if can_add {
            ["preset balanced", "preset brawler", "add corvette"]
        } else {
            ["preset balanced", "preset brawler", "clear"]
        }
        "${row(first)}\n${row(["fleet", "help", "restart"])}"
    } else if m.battle.outcome == "win" or m.battle.outcome == "loss" or m.battle.outcome == "draw" {
        first = if List.len(m.self_ghosts) > 0 {
            ["next", "engage", "mirror", "overlay"]
        } else {
            ["next", "engage", "overlay"]
        }
        "${row(first)}\n${row(["preset ${next_preset_code(m)}", "fleet", "help", "restart"])}"
    } else {
        "${row(["engage", "step", "next", "preset ${next_preset_code(m)}"])}\n${row(["stance ${next_stance_code(m.stance)}", "order ${next_order_code(m.order)}", "fleet", "help"])}"
    }
}


view_main : Model -> Str
view_main = |m| {
    header = status_header(m)
    col_hdr = "  0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5"
    top = " +-------------------------------+"
    rows = List.map(range_u64(arena_rows), |y| render_arena_row(m, y))
    fog = fog_counts(m.battle.fog)
    p_alive = living_count(m.battle.player_ships)
    r_seen = visible_foe_count(m.battle.fog, m.battle.rival_ships)
    stats = "Tick ${m.battle.tick.to_str()}/${max_battle_ticks.to_str()} | You ${p_alive.to_str()} | Foe seen ${r_seen.to_str()} | FOV ${fog.visible.to_str()}v/${fog.explored.to_str()}e | LOS ${m.battle.los_blocks.to_str()} Neb ${m.battle.nebula_hits.to_str()}"
    hint = buttons_line(m)
    short_notice = clip_ascii(m.notice, 76)
    lines = List.concat(
        [header, col_hdr, top],
        List.concat(rows, [top, stats, "> ${short_notice}", hint]),
    )
    Str.join_with(lines, "\n")
}

render_overlay_row : Model, List(Overlay.GhostSample), List(Overlay.FailureMarker), U64 -> Str
render_overlay_row = |m, samples, markers, y| {
    cells = List.map(range_u64(arena_cols), |x| {
        xi = U64.to_i64_wrap(x)
        yi = U64.to_i64_wrap(y)
        c = make_cell(x, y)
        has_fail = List.any(markers, |mk| mk.x == xi and mk.y == yi)
        p_ghost = List.any(samples, |s| s.x == xi and s.y == yi and s.player_id == "p1")
        r_ghost = List.any(samples, |s| s.x == xi and s.y == yi and s.player_id != "p1")
        if has_fail { "X" }
        else if p_ghost and r_ghost { "*" }
        else if p_ghost { "P" }
        else if r_ghost { "R" }
        else if is_asteroid(m.arena, c) { "#" }
        else if is_nebula(m.arena, c) { "~" }
        else { "." }
    })
    "${U64.to_str(y)}|${Str.join_with(cells, " ")}|"
}

view_overlay : Model -> Str
view_overlay = |m| {
    tl = filtered_overlay(m)
    dur = Overlay.duration_ticks(tl)
    play_t = Overlay.playhead_tick(m.overlay_ctrl)
    tick = if play_t > dur { dur } else { play_t }
    samples = Overlay.sample_at(tl, tick)
    fails = Overlay.failure_markers(tl, tick)
    top = " +-------------------------------+"
    rows = List.map(range_u64(arena_rows), |y| render_overlay_row(m, samples, fails, y))
    sample_lines = List.map(List.take_first(samples, 6), |s| {
        clip_ascii(" ${s.attempt_id}: (${I64.to_str(s.x)},${I64.to_str(s.y)}) ${Overlay.status_label(s.status)}", 76)
    })
    title = "--- MULTI-REPLAY OVERLAY (t=${tick.to_str()}/${dur.to_str()}, n=${List.len(tl.attempts).to_str()}, X=${List.len(fails).to_str()}) ---"
    lines = List.concat(
        [status_header(m), title, top],
        List.concat(rows, List.concat([top], List.concat(sample_lines, ["Key: P=self R=rival *=overlap X=wreck #=rock ~=neb", buttons_line(m)]))),
    )
    Str.join_with(lines, "\n")
}

view_fleet : Model -> Str
view_fleet = |m| {
    count_of = |h| List.fold(m.fleet, 0.U64, |acc, x| if x == h { acc + 1 } else { acc })
    row_for = |h| {
        st = hull_stats(h)
        n = count_of(h)
        "  [${st.glyph}] ${st.name}: x${n.to_str()} (cost ${st.cost.to_str()}, HP ${st.max_hp.to_str()}, ATK ${st.attack.to_str()}, RNG ${st.range.to_str()})"
    }
    ghost_lines = List.map(List.take_first(m.self_ghosts, 4), |g| {
        "  ghost #${g.id.to_str()} seed ${g.seed.to_str()} ${stance_code(g.stance)}/${order_code(g.order)} -> ${g.outcome}"
    })
    lines = List.concat(
        [
            status_header(m),
            "--- FLEET BUILDER (${fleet_cost(m.fleet).to_str()}/${max_budget.to_str()} pts, ${List.len(m.fleet).to_str()}/${max_fleet_ships.to_str()} ships) ---",
            row_for(Dreadnought),
            row_for(Cruiser),
            row_for(Frigate),
            row_for(Corvette),
            "Presets: balanced | swarm | brawler | lancer",
            "--- SAVED SELF-GHOSTS ---",
        ],
        if List.len(ghost_lines) == 0 { ["  (none yet — run 'engage')"] } else { ghost_lines },
    )
    Str.join_with(List.append(lines, buttons_line(m)), "\n")
}

view_graph : Model -> Str
view_graph = |m| {
    triples = graph_triples(m)
    t_lines = List.map(List.take_first(triples, 18), |t| clip_ascii(" (${t.s}, ${t.p}, ${t.o})", 76))
    lines = List.concat([status_header(m), "--- ID-GRAPH TRIPLES (id.ghost-armada/v1) ---"], t_lines)
    Str.join_with(List.append(lines, buttons_line(m)), "\n")
}

view_export : Model -> Str
view_export = |m| {
    snap = clip_ascii(snapshot(m), 72)
    ov_json = Overlay.encode_json(m.overlay)
    lines = [
        status_header(m),
        "--- EXPORT BUNDLE ---",
        "Snapshot: ${snap}",
        "Overlay attempts: ${List.len(m.overlay.attempts).to_str()} | bytes: ${List.len(Str.to_utf8(ov_json)).to_str()}",
        "Duration ticks: ${Overlay.duration_ticks(m.overlay).to_str()} | Markers: ${List.len(m.all_markers).to_str()}",
        "Full JSON available via 'records' (replay_overlay + graph_records).",
        buttons_line(m),
    ]
    Str.join_with(lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    Str.join_with([
        status_header(m),
        "--- COMMANDS ---",
        "  engage | run             Resolve full battle vs rival ghost",
        "  step                     Advance battle by 1 simultaneous tick",
        "  rival <1..4|self>        Select rival fleet or saved self-ghost",
        "  seed <n>                 Re-seed 16x10 arena & terrain",
        "  stance <wedge|line|flank|turtle>  Set formation stance",
        "  order <focus|kite|rush|screen>    Set standing order",
        "  add|remove <dreadnought|cruiser|frigate|corvette>",
        "  preset <balanced|swarm|brawler|lancer> | clear | fleet",
        "  overlay | replay [t|step|back|play|loop|speed N|filter F]",
        "  graph | export | legend | records | close | status | help",
        "  reset (restage battle) | restart (fresh campaign, setup kept)",
        "GOAL: beat all 4 rivals before 4 strikes; alert toughens later foes.",
        "Buttons rows list exact commands; type a label verbatim to run it.",
        buttons_line(m),
    ], "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    Str.join_with([
        status_header(m),
        "--- ARENA LEGEND (16x10) ---",
        "  D/C/F/V  Your Dreadnought / Cruiser / Frigate / Corvette",
        "  d/c/f/v  Rival ghost ships (same 4 hull classes)",
        "  #        Asteroid (blocks Visibility LOS & movement)",
        "  ~        Sensor Nebula (-25% dmg via GridLine.trace)",
        "  x / X    Ship wreck / overlay failure marker",
        "  . / :    Visible / explored Fog-of-War tile",
        "Budget cap: 100 pts (D=40, C=25, F=15, V=10). Max 10 ships.",
        "Rival ships outside sensor FOV are hidden by fog.",
        buttons_line(m),
    ], "\n")
}

clip_ascii : Str, U64 -> Str
clip_ascii = |s, max_len| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= max_len {
        s
    } else {
        match Str.from_utf8(List.take_first(bytes, max_len)) {
            Ok(out) => out
            Err(_) => ""
        }
    }
}

# ---------------------------------------------------------------------------
# Graph Triples & Canonical JSON Export
# ---------------------------------------------------------------------------

Triple : { s : Str, p : Str, o : Str }

graph_triples : Model -> List(Triple)
graph_triples = |m| {
    base = [
        { s: "id.ghost-armada/v1:fleet", p: "cost", o: fleet_cost(m.fleet).to_str() },
        { s: "id.ghost-armada/v1:fleet", p: "budget_valid", o: if budget_valid(m.fleet) { "true" } else { "false" } },
        { s: "id.ghost-armada/v1:fleet", p: "stance", o: stance_code(m.stance) },
        { s: "id.ghost-armada/v1:fleet", p: "order", o: order_code(m.order) },
        { s: "id.ghost-armada/v1:fleet", p: "ships", o: List.len(m.fleet).to_str() },
        { s: "id.ghost-armada/v1:arena", p: "seed", o: m.seed.to_str() },
        { s: "id.ghost-armada/v1:arena", p: "size", o: "16x10" },
        { s: "id.ghost-armada/v1:arena", p: "wins", o: m.wins.to_str() },
        { s: "id.ghost-armada/v1:arena", p: "losses", o: m.losses.to_str() },
        { s: "id.ghost-armada/v1:arena", p: "draws", o: m.draws.to_str() },
        { s: "id.ghost-armada/v1:arena", p: "score", o: m.score.to_str() },
        { s: "id.ghost-armada/v1:arena", p: "los_blocks", o: m.total_los_blocks.to_str() },
        { s: "id.ghost-armada/v1:arena", p: "nebula_hits", o: m.total_nebula_hits.to_str() },
        { s: "id.ghost-armada/v1:overlay", p: "attempts", o: List.len(m.overlay.attempts).to_str() },
        { s: "id.ghost-armada/v1:overlay", p: "duration", o: Overlay.duration_ticks(m.overlay).to_str() },
        { s: "id.ghost-armada/v1:campaign", p: "state", o: campaign_state(m) },
        { s: "id.ghost-armada/v1:campaign", p: "beaten", o: List.len(m.beaten).to_str() },
        { s: "id.ghost-armada/v1:campaign", p: "strikes", o: m.strikes.to_str() },
        { s: "id.ghost-armada/v1:campaign", p: "grade", o: grade_of(m) },
    ]
    ghost_t = List.map(m.self_ghosts, |g| {
        { s: "id.ghost-armada/v1:ghost:${g.id.to_str()}", p: "outcome", o: g.outcome }
    })
    marker_t = List.map_with_index(List.take_first(m.all_markers, 12), |mk, idx| {
        { s: "id.ghost-armada/v1:marker:${(idx + 1).to_str()}", p: "destroyed", o: "${mk.hull}@${mk.x.to_str()},${mk.y.to_str()}t${mk.tick.to_str()}" }
    })
    List.concat(base, List.concat(ghost_t, marker_t))
}

encode_marker_json : DestructionMarker -> Str
encode_marker_json = |mk| {
    Str.join_with([
        "{\"tick\":${mk.tick.to_str()}",
        "\"x\":${mk.x.to_str()}",
        "\"y\":${mk.y.to_str()}",
        "\"hull\":${JsonText.quote(mk.hull)}",
        "\"side\":${JsonText.quote(mk.side)}",
        "\"cause\":${JsonText.quote(mk.cause)}}",
    ], ",")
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
    cost = fleet_cost(m.fleet)
    valid = budget_valid(m.fleet)
    overlay_json = Overlay.encode_json(filtered_overlay(m))
    markers_json = Str.join_with(List.map(m.all_markers, encode_marker_json), ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${JsonText.quote(t.s)},\"predicate\":${JsonText.quote(t.p)},\"object\":${JsonText.quote(t.o)}}"),
        ",",
    )
    summary = "Ghost Armada ${m.phase}, seed ${m.seed.to_str()}, W/L/D ${m.wins.to_str()}/${m.losses.to_str()}/${m.draws.to_str()}, score ${m.score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"ghost-armada\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"ghost-armada\"",
        "\"seed\":${m.seed.to_str()}",
        "\"phase\":${JsonText.quote(m.phase)}",
        "\"wins\":${m.wins.to_str()}",
        "\"losses\":${m.losses.to_str()}",
        "\"draws\":${m.draws.to_str()}",
        "\"skirmishes\":${m.skirmishes.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"fleet_cost\":${cost.to_str()}",
        "\"budget_valid\":${if valid { "true" } else { "false" }}",
        "\"stance\":${JsonText.quote(stance_code(m.stance))}",
        "\"order\":${JsonText.quote(order_code(m.order))}",
        "\"active_rival\":${m.battle.rival_id.to_str()}",
        "\"self_ghosts\":${List.len(m.self_ghosts).to_str()}",
        "\"campaign\":${JsonText.quote(campaign_state(m))}",
        "\"beaten\":[${Str.join_with(List.map(m.beaten, |r| r.to_str()), ",")}]",
        "\"strikes\":${m.strikes.to_str()}",
        "\"alert\":${alert_level(m).to_str()}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"los_blocks\":${m.total_los_blocks.to_str()}",
        "\"nebula_hits\":${m.total_nebula_hits.to_str()}",
        "\"destruction_markers\":[${markers_json}]",
        "\"replay_overlay\":${overlay_json}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Snapshot / Restore (GA1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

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
id_raw_snapshot = |m| CommandLog.write("GA1", m.initial_seed, m.command_log)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| CommandLog.restore(raw, "GA1", max_command_log, init, |acc, cmd| update(acc, 1, cmd), snapshot)

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.seed == b.seed and
        a.wins == b.wins and
        a.losses == b.losses and
        a.draws == b.draws and
        a.score == b.score and
        a.skirmishes == b.skirmishes and
        a.phase == b.phase
}

max_line_len : Str -> U64
max_line_len = |text| {
    List.fold(Str.split_on(text, "\n"), 0.U64, |best, line| {
        n = List.len(Str.to_utf8(line))
        if n > best { n } else { best }
    })
}

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests (36 tests)
# ---------------------------------------------------------------------------

# 1. Default init state has valid 100-point balanced fleet, 16x10 arena, wedge/focus.
expect {
    s = init(0)
    fleet_cost(s.fleet) == 100 and budget_valid(s.fleet) and List.len(s.fleet) == 5 and
        s.arena.bounds.columns == 16 and s.arena.bounds.rows == 10 and
        s.stance == Wedge and s.order == Focus and s.wins == 0 and s.score == 0
}

# 2. Seed normalization wraps mod 1_000_000 and stays deterministic.
expect {
    coords = |cs| List.map(cs, |c| (c.x, c.y))
    init(1000042).seed == 42 and same_model(init(77), init(77)) and
        coords(init(1).arena.asteroids) != coords(init(2).arena.asteroids)
}

# 3. `seed <n>` command re-seeds arena deterministically and invalid input is rejected.
expect {
    s1 = update(init(0), 1, "seed 99")
    bad = update(init(0), 1, "seed abc")
    s1.seed == 99 and same_model(init(99), { ..s1, initial_seed: 99, command_log: [], notice: init(99).notice }) and
        bad.seed == 0 and Str.contains(bad.notice, "Usage:")
}

# 4. All 4 rival specs strictly obey the 100-point anti-cheat budget.
expect {
    budget_valid(rival_spec(1).fleet) and fleet_cost(rival_spec(1).fleet) == 100 and
        budget_valid(rival_spec(2).fleet) and fleet_cost(rival_spec(2).fleet) == 100 and
        budget_valid(rival_spec(3).fleet) and fleet_cost(rival_spec(3).fleet) == 100 and
        budget_valid(rival_spec(4).fleet) and fleet_cost(rival_spec(4).fleet) == 100
}

# 5. Hull costs match specification (D=40, C=25, F=15, V=10).
expect {
    hull_stats(Dreadnought).cost == 40 and hull_stats(Cruiser).cost == 25 and
        hull_stats(Frigate).cost == 15 and hull_stats(Corvette).cost == 10
}

# 6. Anti-cheat budget refuses adding a hull over 100 pts without mutating fleet.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "add corvette")
    s2 = update(s0, 1, "add dreadnought")
    fleet_cost(s1.fleet) == 100 and List.len(s1.fleet) == 5 and
        Str.contains(s1.notice, "Budget exceeded") and
        fleet_cost(s2.fleet) == 100
}

# 7. Clear, add, and remove manipulate fleet roster and update budget_valid accurately.
expect {
    s0 = update(init(0), 1, "clear")
    s1 = play(s0, ["add dreadnought", "add cruiser", "add frigate", "add corvette"])
    s2 = update(s1, 1, "remove corvette")
    !budget_valid(s0.fleet) and fleet_cost(s0.fleet) == 0 and
        budget_valid(s1.fleet) and fleet_cost(s1.fleet) == 90 and
        fleet_cost(s2.fleet) == 80 and List.len(s2.fleet) == 3
}

# 8. Invalid hull name and removing missing hull fail cleanly.
expect {
    s0 = update(init(0), 1, "add carrier")
    s1 = update(update(init(0), 1, "clear"), 1, "remove dreadnought")
    Str.contains(s0.notice, "Usage:") and Str.contains(s1.notice, "No Dreadnought")
}

# 9. Engage and step refuse to launch when budget_valid is false (empty fleet).
expect {
    empty = update(init(0), 1, "clear")
    e = update(empty, 1, "engage")
    st = update(empty, 1, "step")
    e.skirmishes == 0 and st.battle.tick == 0 and Str.contains(e.notice, "Budget invalid")
}

# 10. All 4 presets load valid 100-pt fleets with distinct stances/orders.
expect {
    b = update(init(0), 1, "preset balanced")
    sw = update(init(0), 1, "preset swarm")
    br = update(init(0), 1, "preset brawler")
    la = update(init(0), 1, "preset lancer")
    fleet_cost(b.fleet) == 100 and fleet_cost(sw.fleet) == 100 and List.len(sw.fleet) == 10 and
        fleet_cost(br.fleet) == 100 and br.stance == Turtle and
        fleet_cost(la.fleet) == 100 and la.order == Kite
}

# 11. Ship cap blocks adding an 11th ship even if budget math allowed it.
expect {
    sw = update(init(0), 1, "preset swarm")
    s1 = update(sw, 1, "add corvette")
    List.len(s1.fleet) == 10 and Str.contains(s1.notice, "Fleet cap")
}

# 12. All 4 formation stances switch cleanly and reposition spawn cells.
expect {
    s0 = init(0)
    w = update(s0, 1, "stance wedge")
    l = update(s0, 1, "stance line")
    fl = update(s0, 1, "stance flank")
    t = update(s0, 1, "stance turtle")
    bad = update(s0, 1, "stance circle")
    w.stance == Wedge and l.stance == Line and fl.stance == Flank and t.stance == Turtle and
        w.battle.player_ships != t.battle.player_ships and Str.contains(bad.notice, "Usage:")
}

# 13. All 4 standing orders switch cleanly and reject unknown orders.
expect {
    s0 = init(0)
    fo = update(s0, 1, "order focus")
    ki = update(s0, 1, "order kite")
    ru = update(s0, 1, "order rush")
    sc = update(s0, 1, "order screen")
    bad = update(s0, 1, "order hide")
    fo.order == Focus and ki.order == Kite and ru.order == Rush and sc.order == Screen and
        Str.contains(bad.notice, "Usage:")
}

# 14. Arena keeps left/right deployment zones (x 0..3 and 12..15) free of obstacles.
expect {
    a = build_arena(123)
    List.len(a.asteroids) == 6 and List.len(a.nebulae) > 0 and
        List.all(a.asteroids, |c| c.x >= 4 and c.x <= 11) and
        List.all(a.nebulae, |c| c.x >= 4 and c.x <= 11) and
        List.all(a.nebulae, |c| !cell_in_list(a.asteroids, c))
}

# 15. id-spatial Visibility blocks LOS through an interior asteroid and allows clear ray.
expect {
    ast = make_cell(5, 4)
    test_arena = { bounds: arena_bounds, asteroids: [ast], nebulae: [] }
    blocked = check_los(test_arena, make_cell(3, 4), make_cell(7, 4))
    clear = check_los(test_arena, make_cell(3, 2), make_cell(7, 2))
    !has_clear_los(test_arena, make_cell(3, 4), make_cell(7, 4)) and
        has_clear_los(test_arena, make_cell(3, 2), make_cell(7, 2)) and
        (match blocked { Visibility.Hit.BlockedAt(c) => c.x == 5 and c.y == 4, _ => Bool.False }) and
        (match clear { Visibility.Hit.Clear => Bool.True, _ => Bool.False })
}

# 16. id-spatial GridLine.trace detects nebula interference and scales damage by 75%.
expect {
    neb = make_cell(5, 4)
    clear_arena = { bounds: arena_bounds, asteroids: [], nebulae: [] }
    neb_arena = { bounds: arena_bounds, asteroids: [], nebulae: [neb] }
    atk = { id: 1, side: Player, hull: Dreadnought, hp: 90, max_hp: 90, x: 3, y: 4, alive: Bool.True }
    def = { id: 1, side: Rival, hull: Cruiser, hp: 56, max_hp: 56, x: 7, y: 4, alive: Bool.True }
    s_clear = compute_shot_damage(clear_arena, atk, def, [def], Wedge, Focus, Line, Screen, 0)
    s_neb = compute_shot_damage(neb_arena, atk, def, [def], Wedge, Focus, Line, Screen, 0)
    has_nebula_on_line(neb_arena, make_cell(3, 4), make_cell(7, 4)) and
        !has_nebula_on_line(clear_arena, make_cell(3, 4), make_cell(7, 4)) and
        !s_clear.nebula and s_neb.nebula and s_neb.dmg < s_clear.dmg
}

# 17. id-spatial FieldOfView + Fog reveal tiles around ships and track explored tiles.
expect {
    s0 = init(0)
    f0 = fog_counts(s0.battle.fog)
    s1 = update(s0, 1, "step")
    f1 = fog_counts(s1.battle.fog)
    f0.visible > 0 and f1.visible + f1.explored >= f0.visible
}

# 18. Stance and order combat modifiers change attack/defense deterministically.
expect {
    d = { id: 1, side: Player, hull: Dreadnought, hp: 90, max_hp: 90, x: 2, y: 1, alive: Bool.True }
    e = { id: 2, side: Player, hull: Corvette, hp: 22, max_hp: 22, x: 3, y: 1, alive: Bool.True }
    t = { id: 1, side: Rival, hull: Cruiser, hp: 56, max_hp: 56, x: 3, y: 2, alive: Bool.True }
    attack_power(d, t, Wedge, Rush) > attack_power(d, t, Turtle, Focus) and
        defense_power(d, [d, e], Turtle, Screen) > defense_power(d, [d, e], Wedge, Rush)
}

# 19. Single `step` advances battle tick by 1 and appends frames to both sides.
expect {
    s1 = update(init(0), 1, "step")
    s1.battle.tick == 1 and s1.battle.outcome == "active" and
        List.len(s1.battle.player_frames) == 2 and List.len(s1.battle.rival_frames) == 2
}

# 20. Full `engage` finishes deterministically with win/loss/draw, 1 skirmish, 2 overlay attempts.
expect {
    s1 = update(init(0), 1, "engage")
    s2 = update(init(0), 1, "engage")
    same_model(s1, s2) and s1.skirmishes == 1 and
        (s1.wins + s1.losses + s1.draws) == 1 and
        List.len(s1.overlay.attempts) == 2 and s1.score > 0
}

# 21. Running multiple rivals accumulates multiple simultaneous ghost attempts in overlay.
expect {
    s = play(init(5), ["rival 1", "engage", "rival 2", "engage", "rival 3", "engage", "rival 4", "engage"])
    s.skirmishes == 4 and List.len(s.overlay.attempts) == 8 and
        List.len(s.self_ghosts) == 4 and (s.wins + s.losses + s.draws) == 4
}

# 22. Self-ghost persistence lets player mirror-battle their own saved prior fleet.
expect {
    s0 = update(init(11), 1, "engage")
    s1 = update(s0, 1, "rival self")
    s2 = update(s1, 1, "engage")
    List.len(s0.self_ghosts) == 1 and s1.use_self_ghost and s1.battle.rival_id == 0 and
        Str.contains(s1.battle.rival_name, "Self-Ghost #1") and s2.skirmishes == 2
}

# 23. `rival self` fails cleanly before any skirmish has saved a self-ghost.
expect {
    s = update(init(0), 1, "rival self")
    !s.use_self_ghost and Str.contains(s.notice, "No self-ghost")
}

# 24. Invalid rival id is rejected cleanly.
expect {
    s = update(init(0), 1, "rival 9")
    s.active_rival == 1 and Str.contains(s.notice, "Usage:")
}

# 25. Draw outcome is produced when both fleets are simultaneously eliminated.
expect {
    p_low = [{ id: 1, side: Player, hull: Corvette, hp: 1, max_hp: 22, x: 5, y: 4, alive: Bool.True }]
    r_low = [{ id: 1, side: Rival, hull: Corvette, hp: 1, max_hp: 22, x: 7, y: 4, alive: Bool.True }]
    empty_a = { bounds: arena_bounds, asteroids: [], nebulae: [] }
    m0 = init(0)
    custom = {
        ..m0,
        arena: empty_a,
        battle: { ..m0.battle, player_ships: p_low, rival_ships: r_low, outcome: "active" },
    }
    done = step_battle_tick(custom)
    done.battle.outcome == "draw" and done.draws == 1 and done.score == 20
}

# 26. Victory path records win, +100 base score + surviving HP, and rival failure marker.
expect {
    p_hi = [{ id: 1, side: Player, hull: Dreadnought, hp: 90, max_hp: 90, x: 6, y: 4, alive: Bool.True }]
    r_low = [{ id: 1, side: Rival, hull: Corvette, hp: 1, max_hp: 22, x: 7, y: 4, alive: Bool.True }]
    empty_a = { bounds: arena_bounds, asteroids: [], nebulae: [] }
    m0 = init(0)
    custom = {
        ..m0,
        arena: empty_a,
        battle: { ..m0.battle, player_ships: p_hi, rival_ships: r_low, outcome: "active" },
    }
    done = step_battle_tick(custom)
    done.battle.outcome == "win" and done.wins == 1 and done.score > 100 and
        List.len(Overlay.failure_markers(done.overlay, done.battle.tick)) == 1
}

# 27. Defeat path records loss, no score for losing, strike, player failure marker.
expect {
    p_low = [{ id: 1, side: Player, hull: Corvette, hp: 1, max_hp: 22, x: 6, y: 4, alive: Bool.True }]
    r_hi = [{ id: 1, side: Rival, hull: Dreadnought, hp: 90, max_hp: 90, x: 7, y: 4, alive: Bool.True }]
    empty_a = { bounds: arena_bounds, asteroids: [], nebulae: [] }
    m0 = init(0)
    custom = {
        ..m0,
        arena: empty_a,
        battle: { ..m0.battle, player_ships: p_low, rival_ships: r_hi, outcome: "active" },
    }
    done = step_battle_tick(custom)
    done.battle.outcome == "loss" and done.losses == 1 and done.score == 0 and done.strikes == 1 and
        List.len(Overlay.failure_markers(done.overlay, done.battle.tick)) == 1
}

# 28. id-replay-overlay sampling, failure markers, and playback controls work cleanly.
expect {
    s0 = play(init(3), ["engage", "rival 2", "engage"])
    dur = Overlay.duration_ticks(s0.overlay)
    s1 = update(s0, 1, "replay 0")
    s2 = update(s1, 1, "replay step")
    s3 = update(s2, 1, "replay speed 400")
    s4 = update(s3, 1, "replay loop")
    samples = Overlay.sample_at(s0.overlay, dur)
    List.len(samples) == 4 and Overlay.playhead_tick(s1.overlay_ctrl) == 0 and
        Overlay.playhead_tick(s2.overlay_ctrl) == (if dur > 0 { 1 } else { 0 }) and
        s3.overlay_ctrl.speed_x100 == 400 and s4.overlay_ctrl.loop
}

# 29. Overlay filter modes (winners, failures, last N, all) slice timeline accurately.
expect {
    s0 = play(init(2), ["engage", "rival 3", "engage"])
    wf = update(s0, 1, "replay filter winners")
    ff = update(s0, 1, "replay filter failures")
    lf = update(s0, 1, "replay filter 2")
    af = update(lf, 1, "replay filter all")
    List.len(filtered_overlay(wf).attempts) + List.len(filtered_overlay(ff).attempts) == List.len(s0.overlay.attempts) and
        List.len(filtered_overlay(lf).attempts) == 2 and
        List.len(filtered_overlay(af).attempts) == 4
}

# 30. Graph view and records emit explicit id.ghost-armada/v1 triples.
expect {
    s = play(init(0), ["engage", "graph"])
    gv = view(s)
    rec = records(s)
    Str.contains(gv, "id.ghost-armada/v1:fleet") and
        Str.contains(rec, "id.ghost-armada/v1:fleet") and
        Str.contains(rec, "id.ghost-armada/v1:arena") and
        Str.contains(rec, "id.ghost-armada/v1:overlay") and
        Str.contains(rec, "id.ghost-armada/v1:ghost:1")
}

# 31. records JSON emits required keys: app_result (score), wins, fleet_cost, budget_valid, replay_overlay.
expect {
    rec = records(update(init(0), 1, "engage"))
    Str.contains(rec, "\"app_id\":\"ghost-armada\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"score\"") and
        Str.contains(rec, "\"score\":") and
        Str.contains(rec, "\"wins\":") and
        Str.contains(rec, "\"fleet_cost\":100") and
        Str.contains(rec, "\"budget_valid\":true") and
        Str.contains(rec, "\"replay_overlay\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "\"graph_records\":[")
}

# 32. Canonical GA1 snapshot/restore round-trips initial and multi-skirmish states exactly.
expect {
    s0 = init(0)
    s1 = play(init(42), ["preset lancer", "rival 3", "engage", "seed 19", "stance wedge", "engage"])
    Str.starts_with(snapshot(s0), "GA1:") and
        Str.starts_with(snapshot(s1), "GA1:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 33. Malformed GA1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("GA2:0:0:"), init(0)) and
        same_model(restore("GA1:01:0:"), init(0)) and
        same_model(restore("GA1:0:2:engage"), init(0)) and
        same_model(restore("GA1:0:0:extra"), init(0)) and
        same_model(restore("GA1:1000000:0:"), init(0))
}

# 34. stdio_program toggles JSON records on "records" and restores view on next command.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS")
}

# 35. Escape-free ASCII (no 0x1B) and <= 78 columns across every view mode.
expect {
    s0 = update(init(7), 1, "engage")
    views = [
        view(s0),
        view(update(s0, 1, "overlay")),
        view(update(s0, 1, "fleet")),
        view(update(s0, 1, "graph")),
        view(update(s0, 1, "export")),
        view(update(s0, 1, "help")),
        view(update(s0, 1, "legend")),
    ]
    layout(s0, 78, 24) == view(s0) and
        Str.starts_with(wants(s0), "{") and
        List.all(views, |v| !List.any(Str.to_utf8(v), |b| b == 27) and max_line_len(v) <= 78)
}

# 36. Reset restages only the battle; restart clears the campaign. Both keep
# the player's setup and replay exactly from snapshots.
expect {
    s0 = play(init(55), ["preset brawler", "rival 2", "engage"])
    s1 = update(s0, 1, "reset")
    s2 = update(s0, 1, "restart")
    s1.seed == 55 and s1.skirmishes == s0.skirmishes and s1.score == s0.score and
        s1.fleet == s0.fleet and s1.battle.tick == 0 and s1.battle.outcome == "ready" and
        s2.seed == 55 and s2.skirmishes == 0 and s2.score == 0 and s2.fleet == s0.fleet and
        s2.active_rival == 2 and List.len(s2.beaten) == 0 and s2.strikes == 0 and
        same_model(restore(snapshot(s1)), s1) and same_model(restore(snapshot(s2)), s2)
}

# 37. Quarter-test regressions: identical engage scores once; mid-battle
# order applies live without wiping the battle.
expect {
    s1 = update(init(0), 1, "engage")
    s2 = update(s1, 1, "engage")
    s1.score > 0 and s2.score == s1.score and s2.skirmishes == s1.skirmishes + 1
}
expect {
    s = play(init(0), ["step", "order kite", "step"])
    s.battle.tick == 2 and order_code(s.order) == "kite"
}

expect Str.contains(view(init(0)), "Buttons: [engage] [step] [next] [preset swarm]")
expect update(init(0), 1, "next").active_rival == init(0).active_rival + 1

# 38. Buttons are verbatim and state-aware: no dead engage on an invalid
# fleet, no setup buttons mid-battle, campaign-over offers restart.
expect {
    ready = view(init(0))
    invalid = view(update(init(0), 1, "clear"))
    active = view(update(init(0), 1, "step"))
    Str.contains(ready, "Buttons: [engage]") and Str.contains(ready, "[order kite]") and
        Str.contains(invalid, "[preset balanced]") and !Str.contains(invalid, "[engage]") and
        Str.contains(active, "Buttons: [step] [engage]") and !Str.contains(active, "[next]") and
        Str.contains(ready, "GOAL: beat all 4 rivals") and Str.contains(ready, "DANGER:") and
        Str.contains(ready, "Grade:")
}

# 39. Campaign WIN to completion with button-label commands only: brawler
# preset, kite order, then engage/next up the rival ladder.
expect {
    s = play(init(0), ["preset brawler", "order kite", "engage", "next", "engage", "next", "engage", "next", "engage"])
    campaign_state(s) == "won" and List.len(s.beaten) == 4 and s.wins == 4 and
        (grade_of(s) == "S" or grade_of(s) == "A") and
        Str.contains(view(s), "[restart]") and
        update(s, 1, "engage").skirmishes == s.skirmishes
}

# 40. Campaign LOSE to completion: a lone corvette strikes out, engage is
# then blocked, and restart keeps the (bad) setup while clearing strikes.
expect {
    s0 = play(init(0), ["clear", "add corvette", "engage", "engage", "engage", "engage"])
    s1 = update(s0, 1, "engage")
    s2 = update(s0, 1, "restart")
    campaign_state(s0) == "lost" and s0.strikes == 4 and s0.losses == 4 and s0.score == 0 and
        grade_of(s0) == "F" and s1.skirmishes == s0.skirmishes and
        Str.contains(s1.notice, "Campaign lost") and
        s2.strikes == 0 and List.len(s2.fleet) == 1 and campaign_state(s2) == "active"
}

# 41. Mid-battle setup is locked (no restage escape), stance/order stay live.
expect {
    s0 = update(init(0), 1, "step")
    s1 = update(s0, 1, "preset swarm")
    s2 = update(s0, 1, "seed 9")
    s3 = update(s0, 1, "rival 2")
    s4 = update(s0, 1, "order kite")
    s1.fleet == s0.fleet and s1.battle.tick == 1 and Str.contains(s1.notice, "setup locked") and
        s2.seed == 0 and s3.active_rival == 1 and s4.order == Kite
}

# 42. Re-seeding cannot farm score: the identical matchup pays once.
expect {
    s1 = update(init(0), 1, "engage")
    s2 = play(s1, ["seed 99", "engage"])
    s1.score > 0 and s2.score == s1.score and s2.skirmishes == 2
}

# 43. Weak self-ghost mirror is an exhibition: token score, no campaign credit.
expect {
    s = play(init(0), ["clear", "add corvette", "engage", "mirror", "preset balanced", "engage"])
    s.wins == 1 and s.score == 10 and List.len(s.beaten) == 0 and
        Str.contains(s.notice, "Exhibition")
}

# 44. Invalid input is loud and changes nothing; empty input is status;
# delimiter/space tricks canonicalise so snapshots still replay exactly.
expect {
    s0 = init(0)
    bad = update(s0, 1, "engage junk")
    empty = update(s0, 1, "")
    tricky = play(s0, ["  ENGAGE; junk ", "help", "close"])
    bad.skirmishes == 0 and Str.contains(bad.notice, "Usage: engage") and
        Str.contains(empty.notice, "GOAL:") and tricky.inspect == "" and
        same_model(restore(snapshot(tricky)), tricky) and
        same_model(restore(snapshot(empty)), empty)
}

# 45. Fog actually hides rivals at staging; wants is the documented envelope;
# records carry the additive campaign keys.
expect {
    s0 = init(0)
    rec = records(update(s0, 1, "engage"))
    visible_foe_count(s0.battle.fog, s0.battle.rival_ships) == 0 and
        wants(s0) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}" and
        Str.contains(rec, "\"campaign\":") and Str.contains(rec, "\"beaten\":[") and
        Str.contains(rec, "\"grade\":")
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
