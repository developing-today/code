import lib.RocNum
import replay.Overlay
import spatial.GridLine
import spatial.Visibility
import spatial.FieldOfView
import spatial.Fog
import path.GridPath
import json.JsonText
import lib.RocText
import lib.Pointer
import lib.RocJson
import midway.CommandLog
import primitives.OptionalCap

## Vaultbreak — Dual-phase cyber-heist & counter-hack over deterministic security vault graphs.
## Integrates:
##   - id-pathfinding (GridPath.shortest) for Architect Mode solvability anti-cheat validation
##   - id-spatial (GridLine, Visibility, FieldOfView, Fog) for FOV scanning, pulse reveals, and ICE LOS
##   - id-replay-overlay (Overlay) for multi-attempt ghost playback & bust marker projection

Mode : [Breach, Build]

RunState : [Active, Cleared, Busted(Str)]

Tile : [Floor, Wall, Sensor, Relay, Core, Entry]

IceUnit : {
    id : U64,
    x : U64,
    y : U64,
    dx : I64,
    dy : I64,
    disabled : Bool,
}

VaultBlueprint : {
    slug : Str,
    name : Str,
    max_trace : U64,
    tiles : List(Tile),
    ices : List(IceUnit),
}

DisabledPos : { x : U64, y : U64 }

ValidationResult : {
    valid : Bool,
    path_len : U64,
    reason : Str,
}

Model : {
    seed : U64,
    rng : U64,
    mode : Mode,
    run_state : RunState,
    phase : Str,
    vault_index : U64,
    vault_name : Str,
    vault_slug : Str,
    tiles : List(Tile),
    ices : List(IceUnit),
    disabled_nodes : List(DisabledPos),
    player_x : U64,
    player_y : U64,
    turn : U64,
    trace_left : U64,
    max_trace : U64,
    cloak_turns : U64,
    cloak_charges : U64,
    pulse_active : Bool,
    last_fov_cost : U64,
    visible_count : U64,
    explored_count : U64,
    fog : Fog.State,
    current_frames : List(Overlay.Frame),
    timeline : Overlay.Timeline,
    overlay_on : Bool,
    overlay_tick : U64,
    attempt_seq : U64,
    vaults_cleared : U64,
    cleared_slugs : List(Str),
    busts : U64,
    score : U64,
    custom_vault : VaultBlueprint,
    custom_published : Bool,
    build_tiles : List(Tile),
    build_ices : List(IceUnit),
    build_max_trace : U64,
    valid_vault : Bool,
    valid_path_len : U64,
    valid_reason : Str,
    vaults_published : U64,
    cycle : U64,
    relief : U64,
    scored_nodes : List(Str),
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
# Constants & Geometry Helpers
# ---------------------------------------------------------------------------

grid_w : U64
grid_w = 11

grid_h : U64
grid_h = 7

grid_size : U64
grid_size = 77

max_search_nodes : U64
max_search_nodes = 256

max_fov_budget : U64
max_fov_budget = 2048

normal_fov_radius : U64
normal_fov_radius = 3

pulse_fov_radius : U64
pulse_fov_radius = 6

max_cloak_charges : U64
max_cloak_charges = 2

max_command_log : U64
max_command_log = 2000

max_event_log : U64
max_event_log = 24

preset_count : U64
preset_count = 4

grade_for : U64, Bool -> Str
grade_for = |score, won|
    if won and score >= 1050 { "S" } else if score >= 800 { "A" } else if score >= 550 { "B" } else if score >= 350 { "C" } else if score >= 150 { "D" } else if score >= 1 { "E" } else { "F" }

model_grade : Model -> Str
model_grade = |m| grade_for(m.score, m.phase == "won" or m.cycle > 0)

grid_bounds : GridLine.Bounds
grid_bounds = { columns: grid_w, rows: grid_h }

path_bounds : GridPath.Bounds
path_bounds = { columns: grid_w, rows: grid_h }

sp_cell : U64, U64 -> GridLine.Cell
sp_cell = |x, y| { x, y }

pf_cell : U64, U64 -> GridPath.Cell
pf_cell = |x, y| { x, y }

cell_index : U64, U64 -> U64
cell_index = |x, y| y * grid_w + x

in_bounds : U64, U64 -> Bool
in_bounds = |x, y| x < grid_w and y < grid_h

manhattan : U64, U64, U64, U64 -> U64
manhattan = |ax, ay, bx, by| RocNum.abs_diff(ax, bx) + RocNum.abs_diff(ay, by)

step_rng : U64 -> U64
step_rng = |state|
    U64.plus_wrap(U64.times_wrap(state, 6364136223846793005), 1442695040888963407)

seed_rng : U64 -> U64
seed_rng = |clean_seed| {
    base = if clean_seed == 0 { 9182736450123456789.U64 } else { clean_seed + 11400714819323198485 }
    step_rng(base)
}

empty_fog : Fog.State
empty_fog = Fog.empty(grid_bounds) ?? { bounds: grid_bounds, tiles: List.repeat(Fog.Tile.Unseen, grid_size) }

# ---------------------------------------------------------------------------
# Preset Vault Layouts (11x7 ASCII blueprints)
# ---------------------------------------------------------------------------

parse_blueprint : Str, Str, U64, List(Str) -> VaultBlueprint
parse_blueprint = |slug, name, max_trace, rows| {
    parsed = List.fold_with_index(rows, { tiles: [], ices: [], next_id: 1.U64 }, |acc, row, y| {
        bytes = Str.to_utf8(row)
        List.fold_with_index(bytes, acc, |inner, b, x| {
            tile = match b {
                35 => Wall   # '#'
                83 => Sensor # 'S'
                82 => Relay  # 'R'
                86 => Core   # 'V'
                69 => Entry  # 'E'
                _ => Floor   # '.' or 'I'
            }
            next_tiles = List.append(inner.tiles, tile)
            if b == 73 { # 'I'
                ice : IceUnit
                ice = {
                    id: inner.next_id,
                    x,
                    y,
                    dx: if inner.next_id % 2 == 1 { 1.I64 } else { -1.I64 },
                    dy: 0.I64,
                    disabled: Bool.False,
                }
                { tiles: next_tiles, ices: List.append(inner.ices, ice), next_id: inner.next_id + 1 }
            } else {
                { ..inner, tiles: next_tiles }
            }
        })
    })
    padded_tiles = if List.len(parsed.tiles) < grid_size {
        List.concat(parsed.tiles, List.repeat(Wall, grid_size - List.len(parsed.tiles)))
    } else {
        List.take_first(parsed.tiles, grid_size)
    }
    {
        slug,
        name,
        max_trace,
        tiles: padded_tiles,
        ices: parsed.ices,
    }
}

preset_vault : U64 -> VaultBlueprint
preset_vault = |idx| match idx {
    0 => parse_blueprint("cold-node", "1. Cold Node", 20, [
        "###########",
        "#E..#..R..#",
        "#...S..#..#",
        "#.#.##.#..#",
        "#.#...I...#",
        "#...#...V.#",
        "###########",
    ])
    1 => parse_blueprint("mirror-gate", "2. Mirror Gate", 22, [
        "###########",
        "#E.#...R..#",
        "#..S.#.#..#",
        "#.##.#.#S.#",
        "#I...#.#..#",
        "#..#...I.V#",
        "###########",
    ])
    2 => parse_blueprint("ghost-ring", "3. Ghost Ring", 24, [
        "###########",
        "#E..S..R..#",
        "#.#.###.#.#",
        "#.#.I...#.#",
        "#R#.#.#S#.#",
        "#...#.I..V#",
        "###########",
    ])
    _ => parse_blueprint("citadel-core", "4. Citadel Core", 26, [
        "###########",
        "#E.S.#R..I#",
        "##.#.#.#.##",
        "#..#...#S.#",
        "#I.#.#.#..#",
        "#R.S..I..V#",
        "###########",
    ])
}

default_custom_blueprint : VaultBlueprint
default_custom_blueprint = parse_blueprint("custom", "Custom Vault", 22, [
    "###########",
    "#E..#..R..#",
    "#..S#..#..#",
    "#...#I....#",
    "#..##..#S.#",
    "#.......V.#",
    "###########",
])

vault_at_index : Model, U64 -> VaultBlueprint
vault_at_index = |m, idx| {
    if idx >= preset_count {
        m.custom_vault
    } else {
        preset_vault(idx)
    }
}

# ---------------------------------------------------------------------------
# Grid Queries & Pathfinding Validation (id-pathfinding)
# ---------------------------------------------------------------------------

tile_at : List(Tile), U64, U64 -> Tile
tile_at = |tiles, x, y| {
    if !in_bounds(x, y) {
        Wall
    } else {
        List.get(tiles, cell_index(x, y)) ?? Wall
    }
}

set_tile : List(Tile), U64, U64, Tile -> List(Tile)
set_tile = |tiles, x, y, new_tile| {
    if !in_bounds(x, y) {
        tiles
    } else {
        idx = cell_index(x, y)
        List.map_with_index(tiles, |t, i| if i == idx { new_tile } else { t })
    }
}

find_first_tile : List(Tile), Tile -> Try((U64, U64), [NotFound])
find_first_tile = |tiles, target| {
    hit = List.fold_with_index(tiles, { found: Bool.False, x: 0.U64, y: 0.U64 }, |acc, t, idx| {
        if acc.found {
            acc
        } else if t == target {
            { found: Bool.True, x: idx % grid_w, y: idx / grid_w }
        } else {
            acc
        }
    })
    if hit.found { Ok((hit.x, hit.y)) } else { Err(NotFound) }
}

is_walkable_tile : Tile -> Bool
is_walkable_tile = |t| match t {
    Wall => Bool.False
    _ => Bool.True
}

is_opaque_tile : List(Tile), GridLine.Cell -> Bool
is_opaque_tile = |tiles, cell| match tile_at(tiles, cell.x, cell.y) {
    Wall => Bool.True
    _ => Bool.False
}

validate_blueprint : List(Tile) -> ValidationResult
validate_blueprint = |tiles| {
    if List.len(tiles) != grid_size {
        { valid: Bool.False, path_len: 0, reason: "Invalid grid size" }
    } else {
        match (find_first_tile(tiles, Entry), find_first_tile(tiles, Core)) {
            (Err(_), _) => { valid: Bool.False, path_len: 0, reason: "Missing Entry (E)" }
            (_, Err(_)) => { valid: Bool.False, path_len: 0, reason: "Missing Core Vault (V)" }
            (Ok((ex, ey)), Ok((cx, cy))) => {
                walkable : GridPath.Cell -> Bool
                walkable = |c| is_walkable_tile(tile_at(tiles, c.x, c.y))
                match GridPath.shortest(path_bounds, pf_cell(ex, ey), pf_cell(cx, cy), max_search_nodes, walkable) {
                    Ok(cells) => {
                        len = List.len(cells)
                        { valid: Bool.True, path_len: len, reason: "Solvable (${len.to_str()} steps)" }
                    }
                    Err(GridPath.Failure.Unreachable) => { valid: Bool.False, path_len: 0, reason: "Unreachable: sealed vault" }
                    Err(GridPath.Failure.BlockedEndpoint) => { valid: Bool.False, path_len: 0, reason: "Blocked endpoint" }
                    Err(GridPath.Failure.SearchLimit) => { valid: Bool.False, path_len: 0, reason: "Search limit exceeded" }
                    Err(_) => { valid: Bool.False, path_len: 0, reason: "Invalid vault bounds" }
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Spatial FOV & Fog-of-War (id-spatial)
# ---------------------------------------------------------------------------

compute_fov_update : List(Tile), Fog.State, U64, U64, U64 -> { fog : Fog.State, visible : List(GridLine.Cell), trace_cells : U64, vis_count : U64, exp_count : U64 }
compute_fov_update = |tiles, prev_fog, px, py, radius| {
    origin = sp_cell(px, py)
    opaque : GridLine.Cell -> Bool
    opaque = |c| is_opaque_tile(tiles, c)
    scan_res = FieldOfView.scan(grid_bounds, origin, radius, max_fov_budget, opaque)
    match scan_res {
        Ok(res) => {
            next_fog = match Fog.observe(prev_fog, res.visible) {
                Ok(f) => f
                Err(_) => prev_fog
            }
            summary = match Fog.summarize(next_fog) {
                Ok(s) => s
                Err(_) => { unseen: 0, explored_only: 0, visible: List.len(res.visible) }
            }
            {
                fog: next_fog,
                visible: res.visible,
                trace_cells: res.trace_cells,
                vis_count: summary.visible,
                exp_count: summary.explored_only + summary.visible,
            }
        }
        Err(_) => {
            {
                fog: prev_fog,
                visible: [origin],
                trace_cells: 1,
                vis_count: 1,
                exp_count: 1,
            }
        }
    }
}

refresh_fov : Model, U64 -> Model
refresh_fov = |m, radius| {
    fov_res = compute_fov_update(m.tiles, m.fog, m.player_x, m.player_y, radius)
    {
        ..m,
        fog: fov_res.fog,
        last_fov_cost: fov_res.trace_cells,
        visible_count: fov_res.vis_count,
        explored_count: fov_res.exp_count,
    }
}

is_node_disabled : List(DisabledPos), U64, U64 -> Bool
is_node_disabled = |nodes, x, y|
    List.any(nodes, |p| p.x == x and p.y == y)

disable_node : List(DisabledPos), U64, U64 -> List(DisabledPos)
disable_node = |nodes, x, y|
    if is_node_disabled(nodes, x, y) { nodes } else { List.append(nodes, { x, y }) }

# ---------------------------------------------------------------------------
# Initialization & Vault Loading
# ---------------------------------------------------------------------------

seed_shift_ices : List(Tile), List(IceUnit), U64 -> List(IceUnit)
seed_shift_ices = |tiles, ices, steps|
    List.fold(List.repeat(0.U64, steps), ices, |acc, _| List.map(acc, |u| step_single_ice(tiles, u)))

load_vault_into_model : Model, U64, VaultBlueprint -> Model
load_vault_into_model = |m, idx, bp| {
    (ex, ey) = match find_first_tile(bp.tiles, Entry) {
        Ok(pos) => pos
        Err(_) => (1, 1)
    }
    check = validate_blueprint(bp.tiles)
    base_frame : Overlay.Frame
    base_frame = { tick: 0, x: U64.to_i64_wrap(ex), y: U64.to_i64_wrap(ey), state: "entry" }
    fov_res = compute_fov_update(bp.tiles, empty_fog, ex, ey, normal_fov_radius)
    {
        ..m,
        mode: Breach,
        run_state: Active,
        phase: "in_progress",
        vault_index: idx,
        vault_name: bp.name,
        vault_slug: bp.slug,
        tiles: bp.tiles,
        ices: if idx < preset_count { seed_shift_ices(bp.tiles, bp.ices, m.seed % 3) } else { bp.ices },
        disabled_nodes: [],
        player_x: ex,
        player_y: ey,
        turn: 0,
        trace_left: bp.max_trace,
        max_trace: bp.max_trace,
        cloak_turns: 0,
        cloak_charges: max_cloak_charges,
        pulse_active: Bool.False,
        last_fov_cost: fov_res.trace_cells,
        visible_count: fov_res.vis_count,
        explored_count: fov_res.exp_count,
        fog: fov_res.fog,
        current_frames: [base_frame],
        overlay_tick: 0,
        valid_vault: check.valid,
        valid_path_len: check.path_len,
        valid_reason: check.reason,
        relief: 0,
        inspect: "",
    }
}

init : U64 -> Model
init = |seed| {
    clean_seed = seed % 1000000
    rng0 = seed_rng(clean_seed)
    vp0 = preset_vault(0)
    custom0 = default_custom_blueprint
    check0 = validate_blueprint(vp0.tiles)
    (ex, ey) = find_first_tile(vp0.tiles, Entry) ?? (1, 1)
    fov0 = compute_fov_update(vp0.tiles, empty_fog, ex, ey, normal_fov_radius)
    entry_frame : Overlay.Frame
    entry_frame = { tick: 0, x: U64.to_i64_wrap(ex), y: U64.to_i64_wrap(ey), state: "entry" }
    {
        seed: clean_seed,
        rng: rng0,
        mode: Breach,
        run_state: Active,
        phase: "in_progress",
        vault_index: 0,
        vault_name: vp0.name,
        vault_slug: vp0.slug,
        tiles: vp0.tiles,
        ices: seed_shift_ices(vp0.tiles, vp0.ices, clean_seed % 3),
        disabled_nodes: [],
        player_x: ex,
        player_y: ey,
        turn: 0,
        trace_left: vp0.max_trace,
        max_trace: vp0.max_trace,
        cloak_turns: 0,
        cloak_charges: max_cloak_charges,
        pulse_active: Bool.False,
        last_fov_cost: fov0.trace_cells,
        visible_count: fov0.vis_count,
        explored_count: fov0.exp_count,
        fog: fov0.fog,
        current_frames: [entry_frame],
        timeline: Overlay.empty_with_cap(16),
        overlay_on: Bool.False,
        overlay_tick: 0,
        attempt_seq: 1,
        vaults_cleared: 0,
        cleared_slugs: [],
        busts: 0,
        score: 0,
        custom_vault: custom0,
        custom_published: Bool.False,
        build_tiles: custom0.tiles,
        build_ices: custom0.ices,
        build_max_trace: custom0.max_trace,
        valid_vault: check0.valid,
        valid_path_len: check0.path_len,
        valid_reason: check0.reason,
        vaults_published: 0,
        cycle: 0,
        relief: 0,
        scored_nodes: [],
        events: ["Seed ${clean_seed.to_str()}: Entered ${vp0.name}."],
        command_log: [],
        notice: "Breach ${vp0.name}! w/a/s/d move, pulse, cloak, hack, help.",
        inspect: "",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Helpers: Logging, String Normalization, Replay Recording
# ---------------------------------------------------------------------------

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
    bytes = List.keep_if(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| b != 58 and b != 59 and b != 10 and b != 13)
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

append_frame : Model, Str -> Model
append_frame = |m, state_label| {
    frame : Overlay.Frame
    frame = {
        tick: m.turn,
        x: U64.to_i64_wrap(m.player_x),
        y: U64.to_i64_wrap(m.player_y),
        state: state_label,
    }
    { ..m, current_frames: List.append(m.current_frames, frame) }
}

record_attempt : Model, Overlay.Outcome -> Model
record_attempt = |m, outcome| {
    aid = "att-${m.attempt_seq.to_str()}"
    lbl = "${m.vault_slug}#${m.attempt_seq.to_str()}"
    attempt : Overlay.Attempt
    attempt = {
        attempt_id: aid,
        player_id: "p1",
        label: lbl,
        seed: m.seed,
        frames: m.current_frames,
        outcome,
    }
    {
        ..m,
        timeline: Overlay.add_attempt(m.timeline, attempt),
        attempt_seq: m.attempt_seq + 1,
    }
}

mark_vault_cleared : List(Str), Str -> List(Str)
mark_vault_cleared = |slugs, slug|
    if List.any(slugs, |s| s == slug) { slugs } else { List.append(slugs, slug) }

# ---------------------------------------------------------------------------
# ICE Patrol & Detection
# ---------------------------------------------------------------------------

ice_at : List(IceUnit), U64, U64 -> Try(IceUnit, [None])
ice_at = |ices, x, y| {
    found = List.fold_until(ices, Err(None), |_acc, u| {
        if !u.disabled and u.x == x and u.y == y {
            Break(Ok(u))
        } else {
            Continue(Err(None))
        }
    })
    found
}

step_coord : U64, I64 -> Try(U64, [Oob])
step_coord = |v, d| {
    if d >= 0 {
        nv = v + I64.to_u64_wrap(d)
        Ok(nv)
    } else {
        mag = I64.to_u64_wrap(0 - d)
        if mag > v { Err(Oob) } else { Ok(v - mag) }
    }
}

ice_can_enter : List(Tile), U64, U64 -> Bool
ice_can_enter = |tiles, x, y| {
    if !in_bounds(x, y) {
        Bool.False
    } else {
        match tile_at(tiles, x, y) {
            Wall => Bool.False
            Core => Bool.False
            Entry => Bool.False
            _ => Bool.True
        }
    }
}

step_single_ice : List(Tile), IceUnit -> IceUnit
step_single_ice = |tiles, ice| {
    if ice.disabled {
        ice
    } else {
        fwd = match (step_coord(ice.x, ice.dx), step_coord(ice.y, ice.dy)) {
            (Ok(nx), Ok(ny)) => if ice_can_enter(tiles, nx, ny) { Ok((nx, ny)) } else { Err(Blocked) }
            _ => Err(Blocked)
        }
        match fwd {
            Ok((nx, ny)) => { ..ice, x: nx, y: ny }
            Err(_) => {
                ndx = 0 - ice.dx
                ndy = 0 - ice.dy
                rev = match (step_coord(ice.x, ndx), step_coord(ice.y, ndy)) {
                    (Ok(rx), Ok(ry)) => if ice_can_enter(tiles, rx, ry) { Ok((rx, ry)) } else { Err(Blocked) }
                    _ => Err(Blocked)
                }
                match rev {
                    Ok((rx, ry)) => { ..ice, x: rx, y: ry, dx: ndx, dy: ndy }
                    Err(_) => { ..ice, dx: ndx, dy: ndy }
                }
            }
        }
    }
}

step_all_ices : Model -> Model
step_all_ices = |m| {
    next_ices = List.map(m.ices, |u| step_single_ice(m.tiles, u))
    { ..m, ices: next_ices }
}

check_ice_detection : Model -> Try(Str, [Safe])
check_ice_detection = |m| {
    if m.cloak_turns > 0 {
        Err(Safe)
    } else {
        opaque : GridLine.Cell -> Bool
        opaque = |c| is_opaque_tile(m.tiles, c)
        List.fold_until(m.ices, Err(Safe), |_acc, u| {
            if u.disabled {
                Continue(Err(Safe))
            } else {
                dist = manhattan(u.x, u.y, m.player_x, m.player_y)
                if dist == 0 {
                    Break(Ok("ice_intercept"))
                } else if dist == 1 {
                    los = Visibility.clear(grid_bounds, sp_cell(u.x, u.y), sp_cell(m.player_x, m.player_y), 4, opaque)
                    match los {
                        Ok(Bool.True) => Break(Ok("ice_detected"))
                        _ => Continue(Err(Safe))
                    }
                } else {
                    Continue(Err(Safe))
                }
            }
        })
    }
}

trigger_bust : Model, Str -> Model
trigger_bust = |m, cause| {
    info : Overlay.FailureInfo
    info = {
        tick: m.turn,
        x: U64.to_i64_wrap(m.player_x),
        y: U64.to_i64_wrap(m.player_y),
        cause,
    }
    m1 = append_frame(m, "busted")
    m2 = record_attempt(m1, Failed(info))
    msg = match cause {
        "trace_expired" => "TRACE EXPIRED! Busted at (${m.player_x.to_str()},${m.player_y.to_str()}). Type 'retry' (+2 trace relief, -25 pts)."
        "ice_intercept" => "ICE INTERCEPT! Busted at (${m.player_x.to_str()},${m.player_y.to_str()}). Type 'retry' (+2 trace relief, -25 pts)."
        _ => "ICE DETECTED! Busted at (${m.player_x.to_str()},${m.player_y.to_str()}). Type 'retry' (+2 trace relief, -25 pts)."
    }
    {
        ..m2,
        run_state: Busted(cause),
        phase: "busted",
        busts: m2.busts + 1,
        score: if m2.score >= 25 { m2.score - 25 } else { 0 },
        overlay_on: Bool.True,
        overlay_tick: m.turn,
        events: append_event(m2.events, "Busted (${cause}) on ${m.vault_slug} at t=${m.turn.to_str()}."),
        notice: msg,
    }
}

advance_breach_turn : Model, U64, U64, Str, Str -> Model
advance_breach_turn = |m, trace_cost, fov_radius, frame_state, base_notice| {
    next_turn = m.turn + 1
    next_trace = if m.trace_left <= trace_cost { 0 } else { m.trace_left - trace_cost }
    next_cloak = if m.cloak_turns > 0 { m.cloak_turns - 1 } else { 0 }
    m1 = {
        ..m,
        turn: next_turn,
        trace_left: next_trace,
        cloak_turns: next_cloak,
        overlay_tick: next_turn,
    }
    m2 = step_all_ices(m1)
    m3 = refresh_fov(m2, fov_radius)
    m4 = { ..m3, rng: step_rng(m3.rng), notice: base_notice }
    match check_ice_detection(m4) {
        Ok(cause) => trigger_bust(m4, cause)
        Err(Safe) =>
            if m4.trace_left == 0 {
                trigger_bust(m4, "trace_expired")
            } else {
                append_frame(m4, frame_state)
            }
    }
}

# ---------------------------------------------------------------------------
# Command Execution
# ---------------------------------------------------------------------------

## State-aware Buttons row: exact commands the default-controls deck can
## send verbatim, listing only actions valid in the current state.
can_move : Model, I64, I64 -> Bool
can_move = |m, dx, dy|
    match (step_coord(m.player_x, dx), step_coord(m.player_y, dy)) {
        (Ok(nx), Ok(ny)) => in_bounds(nx, ny) and is_walkable_tile(tile_at(m.tiles, nx, ny))
        _ => Bool.False
    }

can_hack : Model -> Bool
can_hack = |m|
    match find_adjacent_tile(m.tiles, m.disabled_nodes, m.player_x, m.player_y, Core) {
        Ok(_) => Bool.True
        Err(_) =>
            match find_adjacent_ice(m.ices, m.player_x, m.player_y) {
                Ok(_) => Bool.True
                Err(_) =>
                    match find_adjacent_tile(m.tiles, m.disabled_nodes, m.player_x, m.player_y, Sensor) {
                        Ok(_) => Bool.True
                        Err(_) =>
                            match find_adjacent_tile(m.tiles, m.disabled_nodes, m.player_x, m.player_y, Relay) {
                                Ok(_) => Bool.True
                                Err(_) => Bool.False
                            }
                    }
            }
    }

buttons_list : Model -> List(Str)
buttons_list = |m|
    match m.mode {
        Build =>
            if m.valid_vault {
                ["validate", "publish", "mode breach", "help"]
            } else {
                ["validate", "mode breach", "help"]
            }
        Breach =>
            match m.run_state {
                Active => {
                    dirs = List.concat(
                        List.concat(
                            if can_move(m, 0, -1) { ["w"] } else { [] },
                            if can_move(m, -1, 0) { ["a"] } else { [] },
                        ),
                        List.concat(
                            if can_move(m, 0, 1) { ["s"] } else { [] },
                            if can_move(m, 1, 0) { ["d"] } else { [] },
                        ),
                    )
                    acts = List.concat(
                        if can_hack(m) { ["hack"] } else { [] },
                        List.concat(
                            ["pulse"],
                            List.concat(
                                if m.cloak_charges > 0 and m.cloak_turns == 0 { ["cloak"] } else { [] },
                                ["wait", "help"],
                            ),
                        ),
                    )
                    List.concat(dirs, acts)
                }
                Cleared => ["next", "retry", "mode build", "help"]
                Busted(_) => ["retry", "mode build", "help"]
            }
    }

buttons_line : Model -> Str
buttons_line = |m| "Buttons: ${Str.join_with(buttons_list(m), " | ")}"

button_row_y : Model -> U64
button_row_y = |m|
    if m.inspect == "help" {
        14
    } else if m.inspect == "legend" {
        10
    } else if m.inspect == "graph" {
        7 + List.len(List.take_first(graph_triples(m), 12))
    } else if m.inspect == "records" {
        999
    } else {
        match m.mode {
            Build => 15
            Breach => if m.overlay_on { 15 } else { 14 }
        }
    }

button_cmd : Model, U64, U64 -> Str
button_cmd = |m, x, y| {
    if y != button_row_y(m) {
        ""
    } else {
        hit = List.fold_until(buttons_list(m), { pos: 9.U64, cmd: "" }, |acc, cmd| {
            width = List.len(Str.to_utf8(cmd))
            if x >= acc.pos and x < acc.pos + width {
                Break({ pos: acc.pos, cmd })
            } else {
                Continue({ pos: acc.pos + width + 3, cmd: "" })
            }
        })
        hit.cmd
    }
}

pointer_cmd : Model, Str -> Str
pointer_cmd = |m, raw| match RocJson.decode(raw) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        if tap.release and tap.is_click and tap.button == "primary" { button_cmd(m, tap.x, tap.y) } else { "" }
    }
    Err(_) => ""
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    cmd = if Str.contains(raw, "{") { pointer_cmd(m, raw) } else { RocText.lowercase(Str.trim(raw)) }
    if cmd == "" or cmd == "tick" {
        m
    } else if Str.starts_with(cmd, "reset ") or cmd == "seed" {
        { ..m, notice: "ERROR: usage is 'reset' or 'seed <n>' with no extra words." }
    } else if cmd == "reset" {
        fresh = init(m.seed)
        { ..fresh, notice: "Session reset (seed ${m.seed.to_str()}). Breach ${fresh.vault_name}!" }
    } else if Str.starts_with(cmd, "seed ") {
        arg = Str.trim(Str.drop_prefix(cmd, "seed "))
        match RocText.canonical_u64(arg) {
            Ok(s) => {
                fresh = init(s)
                { ..fresh, notice: "Seed set to ${fresh.seed.to_str()}. Breach ${fresh.vault_name}!" }
            }
            Err(_) => { ..m, notice: "ERROR: usage is 'seed <non-negative integer>'." }
        }
    } else if List.len(m.command_log) >= max_command_log {
        # Never execute a command the snapshot tape cannot record: replay
        # would silently restore an earlier state.
        { ..m, notice: "NOTICE: command tape full (${max_command_log.to_str()}). Type 'reset' or 'seed <n>' for a new tape." }
    } else {
        next = dispatch(m, cmd)
        record_cmd(next, cmd)
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = RocText.lowercase(Str.trim(line))
    if cmd == "records" {
        { ..m, inspect: "records" }
    } else {
        update(m, 1, line)
    }
}

zero_arg_verbs : List(Str)
zero_arg_verbs = ["build", "breach", "w", "up", "n", "s", "down", "a", "left", "d", "e", "right", "pulse", "f", "hack", "x", "cloak", "z", "wait", ".", "retry", "next", "custom", "validate", "publish"]

dispatch : Model, Str -> Model
dispatch = |m, cmd| {
    parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
    verb = List.first(parts) ?? ""
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    arg3 = List.get(parts, 3) ?? ""
    argc = List.len(parts)
    arity_ok =
        if List.any(zero_arg_verbs, |v| v == verb) or verb == "help" or verb == "?" or verb == "legend" or verb == "map" or verb == "graph" or verb == "records" {
            argc == 1
        } else if verb == "mode" or verb == "move" or verb == "vault" or verb == "preset" {
            argc == 2
        } else if verb == "overlay" {
            argc == 1 or argc == 2
        } else if verb == "set" {
            argc == 4
        } else {
            Bool.False
        }
    arg_ok =
        if verb == "mode" {
            arg1 == "build" or arg1 == "architect" or arg1 == "breach"
        } else if verb == "move" {
            List.any(["n", "north", "up", "u", "s", "south", "down", "d", "w", "west", "left", "l", "e", "east", "right", "r"], |v| v == arg1)
        } else if verb == "vault" {
            List.any(["1", "2", "3", "4", "custom"], |v| v == arg1)
        } else if verb == "preset" {
            List.any(["1", "2", "3", "4"], |v| v == arg1)
        } else if verb == "overlay" and arg1 != "" and arg1 != "on" and arg1 != "off" {
            match RocText.canonical_u64(arg1) {
                Ok(_) => Bool.True
                Err(_) => Bool.False
            }
        } else if verb == "set" {
            match (RocText.canonical_u64(arg1), RocText.canonical_u64(arg2), parse_tile_arg(arg3)) {
                (Ok(_), Ok(_), Ok(_)) => Bool.True
                _ => Bool.False
            }
        } else {
            Bool.True
        }
    if !arity_ok or !arg_ok {
        # Junk / extra-arg input: loud error, zero state change (notice only).
        { ..m, notice: "ERROR: '${cmd}' is not a valid command form. Type 'help'." }
    } else if cmd == "help" or cmd == "?" {
        { ..m, inspect: if m.inspect == "help" { "" } else { "help" } }
    } else if cmd == "legend" or cmd == "map" {
        { ..m, inspect: if m.inspect == "legend" { "" } else { "legend" } }
    } else if cmd == "graph" {
        { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } }
    } else if cmd == "records" {
        { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
    } else {
        base = { ..m, inspect: "" }
        match verb {
            "mode" => cmd_mode(base, arg1)
            "build" => cmd_mode(base, "build")
            "breach" => cmd_mode(base, "breach")
            "w" => cmd_move(base, 0, -1)
            "up" => cmd_move(base, 0, -1)
            "n" => cmd_move(base, 0, -1)
            "s" => cmd_move(base, 0, 1)
            "down" => cmd_move(base, 0, 1)
            "a" => cmd_move(base, -1, 0)
            "left" => cmd_move(base, -1, 0)
            "d" => cmd_move(base, 1, 0)
            "e" => cmd_move(base, 1, 0)
            "right" => cmd_move(base, 1, 0)
            "move" => cmd_move_dir(base, arg1)
            "pulse" => cmd_pulse(base)
            "f" => cmd_pulse(base)
            "hack" => cmd_hack(base)
            "x" => cmd_hack(base)
            "cloak" => cmd_cloak(base)
            "z" => cmd_cloak(base)
            "wait" => cmd_wait(base)
            "." => cmd_wait(base)
            "overlay" => cmd_overlay(base, arg1)
            "retry" => cmd_retry(base)
            "next" => cmd_next_vault(base)
            "vault" => cmd_select_vault(base, arg1)
            "custom" => cmd_select_vault(base, "custom")
            "set" => cmd_build_set(base, arg1, arg2, arg3)
            "validate" => cmd_build_validate(base)
            "publish" => cmd_build_publish(base)
            "preset" => cmd_build_preset(base, arg1)
            _ => { ..m, notice: "ERROR: unknown command '${cmd}'. Type 'help'." }
        }
    }
}

cmd_mode : Model, Str -> Model
cmd_mode = |m, target| match target {
    "build" => {
        check = validate_blueprint(m.build_tiles)
        {
            ..m,
            mode: Build,
            valid_vault: check.valid,
            valid_path_len: check.path_len,
            valid_reason: check.reason,
            notice: "Architect Mode: set <x> <y> <tile>, validate, publish.",
        }
    }
    "architect" => cmd_mode(m, "build")
    "breach" => {
        check = validate_blueprint(m.tiles)
        {
            ..m,
            mode: Breach,
            valid_vault: check.valid,
            valid_path_len: check.path_len,
            valid_reason: check.reason,
            notice: "Breach Mode on ${m.vault_name}.",
        }
    }
    _ => { ..m, notice: "ERROR: usage is mode <breach|build>" }
}

cmd_move_dir : Model, Str -> Model
cmd_move_dir = |m, dir| match dir {
    "n" => cmd_move(m, 0, -1)
    "north" => cmd_move(m, 0, -1)
    "up" => cmd_move(m, 0, -1)
    "u" => cmd_move(m, 0, -1)
    "s" => cmd_move(m, 0, 1)
    "south" => cmd_move(m, 0, 1)
    "down" => cmd_move(m, 0, 1)
    "d" => cmd_move(m, 0, 1)
    "w" => cmd_move(m, -1, 0)
    "west" => cmd_move(m, -1, 0)
    "left" => cmd_move(m, -1, 0)
    "l" => cmd_move(m, -1, 0)
    "e" => cmd_move(m, 1, 0)
    "east" => cmd_move(m, 1, 0)
    "right" => cmd_move(m, 1, 0)
    "r" => cmd_move(m, 1, 0)
    _ => { ..m, notice: "ERROR: usage is move <n|s|e|w>" }
}

cmd_move : Model, I64, I64 -> Model
cmd_move = |m, dx, dy| {
    if m.mode != Breach {
        { ..m, notice: "NOTICE: switch to 'mode breach' to move." }
    } else if m.run_state != Active {
        { ..m, notice: "NOTICE: run ended. Type 'retry' or 'next'." }
    } else {
        match (step_coord(m.player_x, dx), step_coord(m.player_y, dy)) {
            (Ok(nx), Ok(ny)) => {
                if !in_bounds(nx, ny) {
                    { ..m, notice: "NOTICE: Firewall boundary blocks movement." }
                } else {
                    dest = tile_at(m.tiles, nx, ny)
                    if !is_walkable_tile(dest) {
                        { ..m, notice: "NOTICE: Firewall (#) blocks (${nx.to_str()},${ny.to_str()})." }
                    } else {
                        sensor_hit = dest == Sensor and !is_node_disabled(m.disabled_nodes, nx, ny) and m.cloak_turns == 0
                        cost = if sensor_hit { 3 } else { 1 }
                        note = if sensor_hit {
                            "Sensor triggered! -3 trace."
                        } else if dest == Core {
                            "At Core Vault (V)! Type 'hack' to extract."
                        } else if dest == Relay and !is_node_disabled(m.disabled_nodes, nx, ny) {
                            "At Relay (R). Type 'hack' for +4 trace."
                        } else {
                            "Moved to (${nx.to_str()},${ny.to_str()})."
                        }
                        moved = { ..m, player_x: nx, player_y: ny, pulse_active: Bool.False }
                        ev_m = if sensor_hit {
                            { ..moved, events: append_event(moved.events, "Sensor alert at (${nx.to_str()},${ny.to_str()}) (-3 trace).") }
                        } else {
                            moved
                        }
                        state_lbl = if m.cloak_turns > 0 { "cloaked" } else if sensor_hit { "alert" } else { "move" }
                        advance_breach_turn(ev_m, cost, normal_fov_radius, state_lbl, note)
                    }
                }
            }
            _ => { ..m, notice: "NOTICE: Firewall boundary blocks movement." }
        }
    }
}

cmd_pulse : Model -> Model
cmd_pulse = |m| {
    if m.mode != Breach {
        { ..m, notice: "NOTICE: pulse works in Breach Mode." }
    } else if m.run_state != Active {
        { ..m, notice: "NOTICE: run ended. Type 'retry' or 'next'." }
    } else {
        m1 = { ..m, pulse_active: Bool.True }
        m2 = advance_breach_turn(m1, 1, pulse_fov_radius, "pulse", "Pulse scan r=6 complete.")
        if m2.run_state == Active {
            {
                ..m2,
                events: append_event(m2.events, "Pulse FOV r=6 (${m2.last_fov_cost.to_str()} rays)."),
                notice: "Pulse r=6: ${m2.visible_count.to_str()} visible, ${m2.last_fov_cost.to_str()} rays.",
            }
        } else {
            m2
        }
    }
}

cmd_cloak : Model -> Model
cmd_cloak = |m| {
    if m.mode != Breach {
        { ..m, notice: "NOTICE: cloak works in Breach Mode." }
    } else if m.run_state != Active {
        { ..m, notice: "NOTICE: run ended. Type 'retry' or 'next'." }
    } else if m.cloak_charges == 0 {
        { ..m, notice: "NOTICE: no cloak charges remaining." }
    } else if m.cloak_turns > 0 {
        { ..m, notice: "NOTICE: cloak already active (${m.cloak_turns.to_str()} turns left)." }
    } else {
        # Sets 3 before advance_breach_turn decrements by 1 -> 2 active stealth turns!
        m1 = {
            ..m,
            cloak_turns: 3,
            cloak_charges: m.cloak_charges - 1,
            pulse_active: Bool.False,
            events: append_event(m.events, "Cloak engaged (2 turns stealth)."),
        }
        advance_breach_turn(m1, 1, normal_fov_radius, "cloak", "Cloak active: 2 stealth turns.")
    }
}

cmd_wait : Model -> Model
cmd_wait = |m| {
    if m.mode != Breach {
        { ..m, notice: "NOTICE: wait works in Breach Mode." }
    } else if m.run_state != Active {
        { ..m, notice: "NOTICE: run ended. Type 'retry' or 'next'." }
    } else {
        advance_breach_turn({ ..m, pulse_active: Bool.False }, 1, normal_fov_radius, "wait", "Waited 1 tick; ICE patrolled.")
    }
}

find_adjacent_tile : List(Tile), List(DisabledPos), U64, U64, Tile -> Try((U64, U64), [None])
find_adjacent_tile = |tiles, disabled, px, py, kind| {
    offsets = [(0.I64, 0.I64), (0, -1), (1, 0), (0, 1), (-1, 0)]
    List.fold_until(offsets, Err(None), |_acc, (dx, dy)| {
        match (step_coord(px, dx), step_coord(py, dy)) {
            (Ok(cx), Ok(cy)) => {
                if in_bounds(cx, cy) and tile_at(tiles, cx, cy) == kind and !is_node_disabled(disabled, cx, cy) {
                    Break(Ok((cx, cy)))
                } else {
                    Continue(Err(None))
                }
            }
            _ => Continue(Err(None))
        }
    })
}

find_adjacent_ice : List(IceUnit), U64, U64 -> Try(U64, [None])
find_adjacent_ice = |ices, px, py| {
    List.fold_until(ices, Err(None), |_acc, u| {
        if !u.disabled and manhattan(u.x, u.y, px, py) <= 1 {
            Break(Ok(u.id))
        } else {
            Continue(Err(None))
        }
    })
}

award_once : Model, Str, U64 -> { score : U64, scored : List(Str), pts : U64 }
award_once = |m, key, pts|
    if List.any(m.scored_nodes, |k| k == key) {
        { score: m.score, scored: m.scored_nodes, pts: 0 }
    } else {
        { score: m.score + pts, scored: List.append(m.scored_nodes, key), pts }
    }

cmd_hack : Model -> Model
cmd_hack = |m| {
    if m.mode != Breach {
        { ..m, notice: "NOTICE: hack works in Breach Mode." }
    } else if m.run_state != Active {
        { ..m, notice: "NOTICE: run ended. Type 'retry' or 'next'." }
    } else {
        # Priority 1: Core Vault (V)
        match find_adjacent_tile(m.tiles, m.disabled_nodes, m.player_x, m.player_y, Core) {
            Ok((cx, cy)) => {
                already_cleared = List.any(m.cleared_slugs, |cs| cs == m.vault_slug)
                bonus = if already_cleared { 0 } else if m.vault_slug == "custom" { 50 } else { 100 + m.trace_left * 10 }
                next_turn = m.turn + 1
                next_cleared_slugs = mark_vault_cleared(m.cleared_slugs, m.vault_slug)
                next_cleared_count = List.len(List.keep_if(next_cleared_slugs, |cs|
                    List.any(["cold-node", "mirror-gate", "ghost-ring", "citadel-core"], |ps| ps == cs)))
                preset_cleared_all = List.all(["cold-node", "mirror-gate", "ghost-ring", "citadel-core"], |s|
                    List.any(next_cleared_slugs, |cs| cs == s))
                next_phase = if preset_cleared_all { "won" } else { "in_progress" }
                m1 = {
                    ..m,
                    turn: next_turn,
                    overlay_tick: next_turn,
                    disabled_nodes: disable_node(m.disabled_nodes, cx, cy),
                    score: m.score + bonus,
                    vaults_cleared: next_cleared_count,
                    cleared_slugs: next_cleared_slugs,
                    run_state: Cleared,
                    phase: next_phase,
                    pulse_active: Bool.False,
                    events: append_event(m.events, "Cleared ${m.vault_slug} (+${bonus.to_str()} pts)."),
                    notice: if preset_cleared_all {
                        "CORE EXTRACTED! All 4 vaults cleared! +${bonus.to_str()} pts."
                    } else {
                        "CORE EXTRACTED! +${bonus.to_str()} pts. Type 'next' for next vault."
                    },
                }
                m2 = append_frame(m1, "cleared")
                record_attempt(m2, Cleared)
            }
            Err(_) => {
                # Priority 2: Active Patrol ICE (I)
                match find_adjacent_ice(m.ices, m.player_x, m.player_y) {
                    Ok(ice_id) => {
                        next_ices = List.map(m.ices, |u| if u.id == ice_id { { ..u, disabled: Bool.True } } else { u })
                        award = award_once(m, "${m.vault_slug}:ice:${ice_id.to_str()}", 50)
                        m1 = {
                            ..m,
                            ices: next_ices,
                            score: award.score,
                            scored_nodes: award.scored,
                            pulse_active: Bool.False,
                            events: append_event(m.events, "Disabled ICE #${ice_id.to_str()} (+${award.pts.to_str()} pts)."),
                        }
                        advance_breach_turn(m1, 1, normal_fov_radius, "hack_ice", "ICE #${ice_id.to_str()} disabled (+${award.pts.to_str()} pts).")
                    }
                    Err(_) => {
                        # Priority 3: Active Sensor (S)
                        match find_adjacent_tile(m.tiles, m.disabled_nodes, m.player_x, m.player_y, Sensor) {
                            Ok((sx, sy)) => {
                                award = award_once(m, "${m.vault_slug}:sensor:${sx.to_str()}:${sy.to_str()}", 25)
                                m1 = {
                                    ..m,
                                    disabled_nodes: disable_node(m.disabled_nodes, sx, sy),
                                    score: award.score,
                                    scored_nodes: award.scored,
                                    pulse_active: Bool.False,
                                    events: append_event(m.events, "Disabled Sensor (${sx.to_str()},${sy.to_str()})."),
                                }
                                advance_breach_turn(m1, 1, normal_fov_radius, "hack_sensor", "Sensor (${sx.to_str()},${sy.to_str()}) disabled (+${award.pts.to_str()}).")
                            }
                            Err(_) => {
                                # Priority 4: Active Relay Decoy (R)
                                match find_adjacent_tile(m.tiles, m.disabled_nodes, m.player_x, m.player_y, Relay) {
                                    Ok((rx, ry)) => {
                                        award = award_once(m, "${m.vault_slug}:relay:${rx.to_str()}:${ry.to_str()}", 35)
                                        m1 = {
                                            ..m,
                                            disabled_nodes: disable_node(m.disabled_nodes, rx, ry),
                                            trace_left: m.trace_left + 5, # net +4 after 1 tick cost
                                            score: award.score,
                                            scored_nodes: award.scored,
                                            pulse_active: Bool.False,
                                            events: append_event(m.events, "Siphoned Relay (${rx.to_str()},${ry.to_str()}) (+4 trace)."),
                                        }
                                        advance_breach_turn(m1, 1, normal_fov_radius, "hack_relay", "Relay siphoned (+4 trace, +${award.pts.to_str()} pts).")
                                    }
                                    Err(_) => {
                                        ..m,
                                        notice: "NOTICE: nothing adjacent to hack (move near V, I, S, or R).",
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

cmd_overlay : Model, Str -> Model
cmd_overlay = |m, arg| {
    if arg == "" {
        next_on = !m.overlay_on
        cnt = List.len(m.timeline.attempts)
        {
            ..m,
            overlay_on: next_on,
            overlay_tick: if m.turn > Overlay.duration_ticks(m.timeline) { Overlay.duration_ticks(m.timeline) } else { m.turn },
            notice: if next_on {
                "Overlay ON (${cnt.to_str()} attempts, t=${m.overlay_tick.to_str()})."
            } else {
                "Overlay OFF."
            },
        }
    } else if arg == "on" {
        { ..m, overlay_on: Bool.True, notice: "Overlay ON (${List.len(m.timeline.attempts).to_str()} attempts)." }
    } else if arg == "off" {
        { ..m, overlay_on: Bool.False, notice: "Overlay OFF." }
    } else {
        match RocText.canonical_u64(arg) {
            Ok(t) => {
                dur = Overlay.duration_ticks(m.timeline)
                ctrl = Overlay.seek_clamped(Overlay.control_init, dur, t)
                st = Overlay.playhead_tick(ctrl)
                { ..m, overlay_on: Bool.True, overlay_tick: st, notice: "Overlay seek t=${st.to_str()}/${dur.to_str()}." }
            }
            Err(_) => { ..m, notice: "ERROR: usage is overlay [on|off|<tick>]" }
        }
    }
}

cmd_retry : Model -> Model
cmd_retry = |m| {
    recorded = if m.mode == Breach and m.run_state == Active and m.turn > 0 {
        info : Overlay.FailureInfo
        info = {
            tick: m.turn,
            x: U64.to_i64_wrap(m.player_x),
            y: U64.to_i64_wrap(m.player_y),
            cause: "aborted",
        }
        record_attempt(m, Failed(info))
    } else {
        m
    }
    was_busted = match m.run_state {
        Busted(_) => Bool.True
        _ => Bool.False
    }
    # Loss eases the retry (+2 trace, capped +6); score already docked at bust.
    new_relief = if was_busted {
        if m.relief + 2 > 6 { 6 } else { m.relief + 2 }
    } else {
        0
    }
    bp = vault_at_index(recorded, recorded.vault_index)
    reloaded = load_vault_into_model(recorded, recorded.vault_index, bp)
    has_ghosts = List.len(reloaded.timeline.attempts) > 0
    {
        ..reloaded,
        relief: new_relief,
        trace_left: reloaded.trace_left + new_relief,
        max_trace: reloaded.max_trace + new_relief,
        overlay_on: has_ghosts,
        notice: "Retry ${bp.name} (ghosts: ${List.len(reloaded.timeline.attempts).to_str()}, relief +${new_relief.to_str()} trace).",
    }
}

first_uncleared : Model -> U64
first_uncleared = |m|
    if !List.any(m.cleared_slugs, |cs| cs == "cold-node") { 0 } else if !List.any(m.cleared_slugs, |cs| cs == "mirror-gate") { 1 } else if !List.any(m.cleared_slugs, |cs| cs == "ghost-ring") { 2 } else if !List.any(m.cleared_slugs, |cs| cs == "citadel-core") { 3 } else { preset_count }

cmd_next_vault : Model -> Model
cmd_next_vault = |m| {
    match m.run_state {
        Cleared => {
            if m.phase == "won" {
                # New cycle: same vaults, tighter trace, fresh clear bonuses.
                next_cycle = m.cycle + 1
                cut = if next_cycle * 2 > 6 { 6 } else { next_cycle * 2 }
                fresh = { ..m, cycle: next_cycle, cleared_slugs: [], vaults_cleared: 0 }
                bp = preset_vault(0)
                reloaded = load_vault_into_model(fresh, 0, bp)
                {
                    ..reloaded,
                    trace_left: reloaded.trace_left - cut,
                    max_trace: reloaded.max_trace - cut,
                    notice: "Cycle ${next_cycle.to_str()}: ${bp.name} with -${cut.to_str()} trace. Grade ${model_grade(reloaded)} so far.",
                }
            } else {
                next_idx = first_uncleared(m)
                if next_idx >= preset_count and m.custom_published and !List.any(m.cleared_slugs, |cs| cs == "custom") {
                    bp = m.custom_vault
                    { ..load_vault_into_model(m, preset_count, bp), notice: "Breaching custom vault!" }
                } else if next_idx >= preset_count {
                    { ..m, notice: "NOTICE: all vaults cleared. Type 'next' for a new cycle." }
                } else {
                    bp = preset_vault(next_idx)
                    { ..load_vault_into_model(m, next_idx, bp), notice: "Loaded ${bp.name} (trace ${bp.max_trace.to_str()})." }
                }
            }
        }
        Busted(_) => { ..m, notice: "NOTICE: busted runners cannot advance. Type 'retry' (+2 trace relief)." }
        Active => { ..m, notice: "NOTICE: clear this vault first (hack the core), or 'retry' to restart it." }
    }
}

cmd_select_vault : Model, Str -> Model
cmd_select_vault = |m, arg| {
    wanted = match arg {
        "1" => Ok(0.U64)
        "2" => Ok(1.U64)
        "3" => Ok(2.U64)
        "4" => Ok(3.U64)
        "custom" => Ok(preset_count)
        _ => Err(Invalid)
    }
    match wanted {
        Err(_) => { ..m, notice: "ERROR: usage is 'vault <1|2|3|4|custom>'." }
        Ok(idx) =>
            if idx >= preset_count {
                if !m.custom_published {
                    { ..m, notice: "NOTICE: no custom vault published yet. Use 'mode build' then 'publish'." }
                } else {
                    { ..load_vault_into_model(m, preset_count, m.custom_vault), notice: "Breaching custom vault!" }
                }
            } else if idx > m.vaults_cleared {
                { ..m, notice: "NOTICE: vault ${(idx + 1).to_str()} is locked. Clear vault ${(m.vaults_cleared + 1).to_str()} first." }
            } else {
                bp = preset_vault(idx)
                { ..load_vault_into_model(m, idx, bp), notice: "Loaded ${bp.name}." }
            }
    }
}

# ---------------------------------------------------------------------------
# Architect Mode (Build & Anti-Cheat Pathfinding Validation)
# ---------------------------------------------------------------------------

parse_tile_arg : Str -> Try([PlaceTile(Tile), PlaceIce], [Invalid])
parse_tile_arg = |raw| match raw {
    "wall" => Ok(PlaceTile(Wall))
    "w" => Ok(PlaceTile(Wall))
    "#" => Ok(PlaceTile(Wall))
    "floor" => Ok(PlaceTile(Floor))
    "f" => Ok(PlaceTile(Floor))
    "." => Ok(PlaceTile(Floor))
    "sensor" => Ok(PlaceTile(Sensor))
    "s" => Ok(PlaceTile(Sensor))
    "relay" => Ok(PlaceTile(Relay))
    "r" => Ok(PlaceTile(Relay))
    "core" => Ok(PlaceTile(Core))
    "v" => Ok(PlaceTile(Core))
    "entry" => Ok(PlaceTile(Entry))
    "e" => Ok(PlaceTile(Entry))
    "ice" => Ok(PlaceIce)
    "i" => Ok(PlaceIce)
    _ => Err(Invalid)
}

remove_ice_at : List(IceUnit), U64, U64 -> List(IceUnit)
remove_ice_at = |ices, x, y| List.keep_if(ices, |u| u.x != x or u.y != y)

next_ice_id : List(IceUnit) -> U64
next_ice_id = |ices| List.fold(ices, 0, |best, u| if u.id > best { u.id } else { best }) + 1

cmd_build_set : Model, Str, Str, Str -> Model
cmd_build_set = |m, xs, ys, kind| {
    if m.mode != Build {
        { ..m, notice: "NOTICE: enter Architect Mode first with 'mode build'." }
    } else {
        match (RocText.canonical_u64(xs), RocText.canonical_u64(ys), parse_tile_arg(kind)) {
            (Ok(x), Ok(y), Ok(action)) => {
                if !in_bounds(x, y) {
                    { ..m, notice: "NOTICE: out of bounds (x: 0-10, y: 0-6)." }
                } else {
                    updated = match action {
                        PlaceIce => {
                            base_t = set_tile(m.build_tiles, x, y, Floor)
                            cleaned = remove_ice_at(m.build_ices, x, y)
                            new_id = next_ice_id(cleaned)
                            ice : IceUnit
                            ice = { id: new_id, x, y, dx: 1.I64, dy: 0.I64, disabled: Bool.False }
                            { tiles: base_t, ices: List.append(cleaned, ice), label: "ICE" }
                        }
                        PlaceTile(t) => {
                            cleaned_t = if t == Entry or t == Core {
                                List.map(m.build_tiles, |old| if old == t { Floor } else { old })
                            } else {
                                m.build_tiles
                            }
                            {
                                tiles: set_tile(cleaned_t, x, y, t),
                                ices: remove_ice_at(m.build_ices, x, y),
                                label: tile_name(t),
                            }
                        }
                    }
                    check = validate_blueprint(updated.tiles)
                    {
                        ..m,
                        build_tiles: updated.tiles,
                        build_ices: updated.ices,
                        valid_vault: check.valid,
                        valid_path_len: check.path_len,
                        valid_reason: check.reason,
                        notice: "Set (${x.to_str()},${y.to_str()})=${updated.label}. ${check.reason}.",
                    }
                }
            }
            _ => { ..m, notice: "ERROR: usage is set <x> <y> <wall|floor|sensor|ice|relay|core|entry>" }
        }
    }
}

cmd_build_validate : Model -> Model
cmd_build_validate = |m| {
    target_tiles = if m.mode == Build { m.build_tiles } else { m.tiles }
    check = validate_blueprint(target_tiles)
    {
        ..m,
        valid_vault: check.valid,
        valid_path_len: check.path_len,
        valid_reason: check.reason,
        notice: if check.valid {
            "VALID: ${check.reason} (GridPath OK)."
        } else {
            "INVALID: ${check.reason}."
        },
    }
}

cmd_build_publish : Model -> Model
cmd_build_publish = |m| {
    if m.mode != Build {
        { ..m, notice: "NOTICE: enter Architect Mode first with 'mode build'." }
    } else {
        check = validate_blueprint(m.build_tiles)
        if check.valid and check.path_len < 6 {
            {
                ..m,
                valid_vault: Bool.False,
                valid_path_len: check.path_len,
                valid_reason: "Too trivial: core path under 6 steps",
                notice: "PUBLISH REJECTED: too trivial (core path under 6 steps).",
            }
        } else if !check.valid {
            {
                ..m,
                valid_vault: Bool.False,
                valid_path_len: 0,
                valid_reason: check.reason,
                events: append_event(m.events, "Rejected custom vault: ${check.reason}."),
                notice: "PUBLISH REJECTED: ${check.reason}.",
            }
        } else {
            bp : VaultBlueprint
            bp = {
                slug: "custom",
                name: "Custom Vault",
                max_trace: if m.build_max_trace < check.path_len + 4 { check.path_len + 6 } else { m.build_max_trace },
                tiles: m.build_tiles,
                ices: m.build_ices,
            }
            changed = !m.custom_published or bp.tiles != m.custom_vault.tiles or bp.ices != m.custom_vault.ices or bp.max_trace != m.custom_vault.max_trace
            {
                ..m,
                custom_vault: bp,
                custom_published: Bool.True,
                vaults_published: if changed { m.vaults_published + 1 } else { m.vaults_published },
                valid_vault: Bool.True,
                valid_path_len: check.path_len,
                valid_reason: check.reason,
                score: if changed and m.vaults_published == 0 { m.score + 40 } else { m.score },
                events: append_event(m.events, "Published custom vault (${check.path_len.to_str()} steps)."),
                notice: if changed {
                    "PUBLISHED! ${check.reason}. Type 'custom' to breach."
                } else {
                    "Already published unchanged (no bonus). Edit tiles, then publish."
                },
            }
        }
    }
}

cmd_build_preset : Model, Str -> Model
cmd_build_preset = |m, arg| {
    idx = match arg {
        "1" => Ok(0.U64)
        "2" => Ok(1.U64)
        "3" => Ok(2.U64)
        "4" => Ok(3.U64)
        _ => Err(Invalid)
    }
    match idx {
        Ok(i) => {
            bp = preset_vault(i)
            check = validate_blueprint(bp.tiles)
            {
                ..m,
                mode: Build,
                build_tiles: bp.tiles,
                build_ices: bp.ices,
                build_max_trace: bp.max_trace,
                valid_vault: check.valid,
                valid_path_len: check.path_len,
                valid_reason: check.reason,
                notice: "Copied ${bp.name} into Architect Mode.",
            }
        }
        Err(_) => { ..m, notice: "ERROR: usage is preset <1|2|3|4>" }
    }
}

tile_name : Tile -> Str
tile_name = |t| match t {
    Floor => "floor"
    Wall => "wall"
    Sensor => "sensor"
    Relay => "relay"
    Core => "core"
    Entry => "entry"
}

# ---------------------------------------------------------------------------
# View & Layout (escape-free ASCII, strictly <= 78 columns)
# ---------------------------------------------------------------------------

clamp_line : Str -> Str
clamp_line = |line| {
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

clamp_lines : List(Str) -> Str
clamp_lines = |lines| Str.join_with(List.map(lines, clamp_line), "\n")

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "graph" {
        view_graph(m)
    } else {
        match m.mode {
            Build => view_build(m)
            Breach => view_breach(m)
        }
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| OptionalCap.fallback_on_refused(Unavailable, "{}")

status_header : Model -> List(Str)
status_header = |m| {
    mode_lbl = match m.mode {
        Breach => "BREACH"
        Build => "ARCHITECT"
    }
    state_lbl = match m.run_state {
        Active => "ACTIVE"
        Cleared => "CLEARED"
        Busted(_) => "BUSTED"
    }
    goal = match m.mode {
        Build => "GOAL: design a solvable vault, publish it, then breach it."
        Breach =>
            match m.run_state {
                Active => "GOAL: hack core V before trace hits 0; clear all 4 vaults."
                Cleared => "GOAL: type 'next' for the next vault (win escalates)."
                Busted(_) => "GOAL: type 'retry'; loss eases trace, costs 25 pts."
            }
    }
    danger = match m.mode {
        Build => "DANGER: sealed or trivial vaults are rejected on publish."
        Breach =>
            if m.run_state == Active and m.trace_left <= 5 {
                "DANGER: TRACE LOW (${m.trace_left.to_str()})! ICE adjacency busts; sensor -3."
            } else {
                "DANGER: ICE adjacency busts; sensor -3 trace; trace 0 busts."
            }
    }
    [
        "=== VAULTBREAK === [${mode_lbl}] Seed:${m.seed.to_str()} | ${m.vault_name}",
        "Trace:${m.trace_left.to_str()}/${m.max_trace.to_str()} | Cleared:${m.vaults_cleared.to_str()}/4 | Cloak:${m.cloak_turns.to_str()}(${m.cloak_charges.to_str()}) | ${state_lbl}",
        "Score:${m.score.to_str()} Grade:${model_grade(m)} | FOV:${m.visible_count.to_str()} Exp:${m.explored_count.to_str()} | Busts:${m.busts.to_str()}",
        goal,
        danger,
    ]
}

ghost_at : List(Overlay.GhostSample), U64, U64 -> Bool
ghost_at = |samples, x, y| {
    xi = U64.to_i64_wrap(x)
    yi = U64.to_i64_wrap(y)
    List.any(samples, |s| s.x == xi and s.y == yi and s.status != Waiting)
}

marker_at : List(Overlay.FailureMarker), U64, U64 -> Bool
marker_at = |markers, x, y| {
    xi = U64.to_i64_wrap(x)
    yi = U64.to_i64_wrap(y)
    List.any(markers, |mk| mk.x == xi and mk.y == yi)
}

breach_glyph : Model, List(Overlay.GhostSample), List(Overlay.FailureMarker), U64, U64 -> Str
breach_glyph = |m, ghosts, markers, x, y| {
    if x == m.player_x and y == m.player_y {
        if m.cloak_turns > 0 { "C" } else { "@" }
    } else if m.overlay_on and marker_at(markers, x, y) {
        "X"
    } else {
        fog_tile = match Fog.at(m.fog, sp_cell(x, y)) {
            Ok(ft) => ft
            Err(_) => Fog.Tile.Unseen
        }
        match fog_tile {
            Fog.Tile.Unseen =>
                if m.overlay_on and ghost_at(ghosts, x, y) { "g" } else { "?" }
            Fog.Tile.Explored => {
                if m.overlay_on and ghost_at(ghosts, x, y) {
                    "g"
                } else {
                    match tile_at(m.tiles, x, y) {
                        Wall => "#"
                        Core => "V"
                        Entry => "E"
                        Sensor => if is_node_disabled(m.disabled_nodes, x, y) { "." } else { "s" }
                        Relay => if is_node_disabled(m.disabled_nodes, x, y) { "." } else { "r" }
                        Floor => "."
                    }
                }
            }
            Fog.Tile.Visible => {
                match ice_at(m.ices, x, y) {
                    Ok(_) => "I"
                    Err(_) =>
                        if m.overlay_on and ghost_at(ghosts, x, y) {
                            "g"
                        } else {
                            match tile_at(m.tiles, x, y) {
                                Wall => "#"
                                Core => "V"
                                Entry => "E"
                                Sensor => if is_node_disabled(m.disabled_nodes, x, y) { "s" } else { "S" }
                                Relay => if is_node_disabled(m.disabled_nodes, x, y) { "r" } else { "R" }
                                Floor => "."
                            }
                        }
                }
            }
        }
    }
}

render_grid : (U64, U64 -> Str) -> List(Str)
render_grid = |glyph_fn| {
    col_hdr = "  01234567890"
    rows = List.map_with_index(List.repeat(0.U64, grid_h), |_, y| {
        cells = List.map_with_index(List.repeat(0.U64, grid_w), |_, x| glyph_fn(x, y))
        "${y.to_str()} ${Str.join_with(cells, "")}"
    })
    List.concat([col_hdr], rows)
}

view_breach : Model -> Str
view_breach = |m| {
    ghosts = if m.overlay_on { Overlay.sample_at(m.timeline, m.overlay_tick) } else { [] }
    dur = Overlay.duration_ticks(m.timeline)
    markers = if m.overlay_on { Overlay.failure_markers(m.timeline, dur) } else { [] }
    grid_lines = render_grid(|x, y| breach_glyph(m, ghosts, markers, x, y))
    overlay_line = if m.overlay_on {
        ["Overlay t=${m.overlay_tick.to_str()}/${dur.to_str()} | Ghosts:${List.len(ghosts).to_str()} | BustX:${List.len(markers).to_str()}"]
    } else {
        []
    }
    footer = [
        "Msg: ${m.notice}",
        buttons_line(m),
    ]
    clamp_lines(List.concat(List.concat(status_header(m), grid_lines), List.concat(overlay_line, footer)))
}

build_glyph : Model, U64, U64 -> Str
build_glyph = |m, x, y| {
    match ice_at(m.build_ices, x, y) {
        Ok(_) => "I"
        Err(_) => match tile_at(m.build_tiles, x, y) {
            Wall => "#"
            Floor => "."
            Sensor => "S"
            Relay => "R"
            Core => "V"
            Entry => "E"
        }
    }
}

view_build : Model -> Str
view_build = |m| {
    grid_lines = render_grid(|x, y| build_glyph(m, x, y))
    footer = [
        "Check: ${m.valid_reason} | Published:${m.vaults_published.to_str()}",
        "Msg: ${m.notice}",
        buttons_line(m),
    ]
    clamp_lines(List.concat(List.concat(status_header(m), grid_lines), footer))
}

view_help : Model -> Str
view_help = |m| {
    clamp_lines(List.concat(status_header(m), [
        "--- VAULTBREAK COMMANDS ---",
        "Breach: w/a/s/d/e | move <n|s|e|w> | wait | f pulse (FOV r=6)",
        "        x hack (V core / I ice / S sensor / R relay) | z cloak (2 turns)",
        "        overlay [on|off|<tick>] | retry | next | vault <1-4|custom>",
        "Build:  mode build | set <x> <y> <wall|floor|sensor|ice|relay|core|e>",
        "        validate | publish | preset <1-4> | mode breach | custom",
        "System: seed <n> | graph | legend | records | reset | help",
        "Rules: next/vault unlock by clearing; node score pays once ever;",
        "       bust = -25 pts, retry +2 trace; grades F E D C B A S.",
        buttons_line(m),
    ]))
}

view_legend : Model -> Str
view_legend = |m| {
    clamp_lines(List.concat(status_header(m), [
        "--- VAULT SYMBOLS ---",
        "  @ runner   C cloaked   # firewall wall   . floor   ? unseen fog",
        "  E entry    V core      S sensor (-3t)    s off-sensor",
        "  I patrol ICE           R relay (+4t)     r off-relay",
        "  g replay ghost path    X prior bust marker (id-replay-overlay)",
        "Type 'legend' to return.",
        buttons_line(m),
    ]))
}

view_graph : Model -> Str
view_graph = |m| {
    triples = List.take_first(graph_triples(m), 12)
    lines = List.map(triples, |t| "${t.s} ${t.p}=${t.o}")
    clamp_lines(List.concat(status_header(m), List.concat(["--- GRAPH (id.vaultbreak/v1) ---"], List.concat(lines, ["Type 'graph' to return.", buttons_line(m)]))))
}

# ---------------------------------------------------------------------------
# Graph Triples & JSON Records Export
# ---------------------------------------------------------------------------

Triple : { s : Str, p : Str, o : Str }

graph_triples : Model -> List(Triple)
graph_triples = |m| {
    mode_s = match m.mode {
        Breach => "breach"
        Build => "build"
    }
    runner_t = [
        { s: "id.vaultbreak/v1:runner", p: "mode", o: mode_s },
        { s: "id.vaultbreak/v1:runner", p: "vault", o: m.vault_slug },
        { s: "id.vaultbreak/v1:runner", p: "vaults_cleared", o: m.vaults_cleared.to_str() },
        { s: "id.vaultbreak/v1:runner", p: "trace_left", o: m.trace_left.to_str() },
        { s: "id.vaultbreak/v1:runner", p: "score", o: m.score.to_str() },
        { s: "id.vaultbreak/v1:runner", p: "seed", o: m.seed.to_str() },
        { s: "id.vaultbreak/v1:runner", p: "busts", o: m.busts.to_str() },
        { s: "id.vaultbreak/v1:runner", p: "phase", o: m.phase },
        { s: "id.vaultbreak/v1:runner", p: "grade", o: model_grade(m) },
        { s: "id.vaultbreak/v1:runner", p: "cycle", o: m.cycle.to_str() },
    ]
    vault_t = [
        { s: "id.vaultbreak/v1:vault:${m.vault_slug}", p: "valid", o: if m.valid_vault { "true" } else { "false" } },
        { s: "id.vaultbreak/v1:vault:${m.vault_slug}", p: "path_len", o: m.valid_path_len.to_str() },
        { s: "id.vaultbreak/v1:vault:${m.vault_slug}", p: "cleared", o: if List.any(m.cleared_slugs, |cs| cs == m.vault_slug) { "true" } else { "false" } },
    ]
    custom_t = [
        { s: "id.vaultbreak/v1:custom", p: "published", o: if m.custom_published { "true" } else { "false" } },
        { s: "id.vaultbreak/v1:custom", p: "count", o: m.vaults_published.to_str() },
    ]
    replay_t = List.map_with_index(m.timeline.attempts, |att, idx| {
        outcome_s = match att.outcome {
            Cleared => "cleared"
            Failed(info) => "failed:${info.cause}"
        }
        { s: "id.vaultbreak/v1:replay:${(idx + 1).to_str()}", p: att.attempt_id, o: outcome_s }
    })
    ev_t = List.map_with_index(m.events, |ev, idx| {
        { s: "id.vaultbreak/v1:event:${(idx + 1).to_str()}", p: "note", o: ev }
    })
    List.concat(
        List.concat(runner_t, vault_t),
        List.concat(custom_t, List.concat(replay_t, ev_t)),
    )
}

records : Model -> Str
records = |m| {
    mode_s = match m.mode {
        Breach => "breach"
        Build => "build"
    }
    summary = "Vaultbreak ${m.phase}, cleared ${m.vaults_cleared.to_str()}/4, trace ${m.trace_left.to_str()}, score ${m.score.to_str()}, grade ${model_grade(m)}"
    app_result = Str.join_with([
        "{\"app_id\":\"vaultbreak\"",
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
    overlay_json = Overlay.encode_json(m.timeline)
    Str.join_with([
        "{\"app_id\":\"vaultbreak\"",
        "\"seed\":${m.seed.to_str()}",
        "\"mode\":${JsonText.quote(mode_s)}",
        "\"phase\":${JsonText.quote(m.phase)}",
        "\"vault_index\":${m.vault_index.to_str()}",
        "\"vault_name\":${JsonText.quote(m.vault_name)}",
        "\"vaults_cleared\":${m.vaults_cleared.to_str()}",
        "\"trace_left\":${m.trace_left.to_str()}",
        "\"valid_vault\":${if m.valid_vault { "true" } else { "false" }}",
        "\"path_len\":${m.valid_path_len.to_str()}",
        "\"visible_tiles\":${m.visible_count.to_str()}",
        "\"explored_tiles\":${m.explored_count.to_str()}",
        "\"cloak_turns\":${m.cloak_turns.to_str()}",
        "\"busts\":${m.busts.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"grade\":${JsonText.quote(model_grade(m))}",
        "\"cycle\":${m.cycle.to_str()}",
        "\"relief\":${m.relief.to_str()}",
        "\"replay_overlay\":${overlay_json}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (VB1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| CommandLog.write("VB1", m.seed, m.command_log)

reachable_model : Model -> Bool
reachable_model = |m|
    m.seed < 1000000 and
        m.vault_index <= preset_count and
        List.len(m.tiles) == grid_size and
        List.len(m.build_tiles) == grid_size and
        in_bounds(m.player_x, m.player_y) and
        m.cloak_charges <= max_cloak_charges and
        m.cloak_turns <= 3 and
        m.relief <= 6 and
        m.vaults_cleared <= preset_count and
        m.trace_left <= m.max_trace + 40 and
        List.len(m.command_log) <= max_command_log

restore : Str -> Model
restore = |raw| {
    restored = CommandLog.restore(raw, "VB1", max_command_log, init, |acc, cmd| update(acc, 1, cmd), snapshot)
    # Legacy VB1 tapes replay under current rules; reject any replayed
    # state outside reachable bounds instead of trusting the tape.
    if snapshot(restored) == raw and reachable_model(restored) {
        restored
    } else if raw == snapshot(init(0)) {
        restored
    } else {
        init(0)
    }
}

# ---------------------------------------------------------------------------
# Test Helpers
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.seed == b.seed and
        a.rng == b.rng and
        a.player_x == b.player_x and
        a.player_y == b.player_y and
        a.trace_left == b.trace_left and
        a.vaults_cleared == b.vaults_cleared and
        a.busts == b.busts and
        a.score == b.score and
        a.valid_vault == b.valid_vault and
        a.phase == b.phase and
        a.cycle == b.cycle and
        a.relief == b.relief and
        a.scored_nodes == b.scored_nodes
}

all_lines_fit : Str, U64 -> Bool
all_lines_fit = |text, max_cols|
    List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= max_cols)

no_escape_bytes : Str -> Bool
no_escape_bytes = |text|
    !List.any(Str.to_utf8(text), |b| b == 27)

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests (34 tests)
# ---------------------------------------------------------------------------

# 1. Init invariants: seed 0, breach mode, active state, valid preset 1, entry at (1,1).
expect {
    s = init(0)
    s.seed == 0 and s.mode == Breach and s.run_state == Active and
        s.player_x == 1 and s.player_y == 1 and s.valid_vault and
        s.vaults_cleared == 0 and s.trace_left == 20 and s.phase == "in_progress"
}

# 2. Seed normalization wraps mod 1_000_000 and stays deterministic.
expect {
    init(1000042).seed == 42 and
        same_model(init(77), init(77)) and
        init(1).rng != init(2).rng
}

# 3. `seed <n>` command re-initializes deterministically with requested seed.
expect {
    s = update(init(0), 1, "seed 314")
    s.seed == 314 and s.rng == init(314).rng and s.turn == 0
}

# 4. All 4 preset vaults pass id-pathfinding solvability check.
expect {
    validate_blueprint(preset_vault(0).tiles).valid and
        validate_blueprint(preset_vault(1).tiles).valid and
        validate_blueprint(preset_vault(2).tiles).valid and
        validate_blueprint(preset_vault(3).tiles).valid
}

# 5. Default custom vault blueprint is solvable with exact path length > 0.
expect {
    res = validate_blueprint(default_custom_blueprint.tiles)
    res.valid and res.path_len > 0
}

# 6. Breach movement works with w/a/s/d and move <dir> aliases.
expect {
    s1 = play(init(0), ["d", "move e", "s", "move n", "a"])
    s1.player_x == 2 and s1.player_y == 1 and s1.turn == 5 and s1.trace_left == 15
}

# 7. Firewall walls block movement without advancing position.
expect {
    s = play(init(0), ["w", "a"])
    s.player_x == 1 and s.player_y == 1 and Str.contains(s.notice, "Firewall")
}

# 8. id-spatial FOV starts with bounded visibility and expands dramatically on pulse.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "pulse")
    s0.visible_count > 0 and s1.pulse_active and s1.last_fov_cost > s0.last_fov_cost and s1.explored_count >= s0.explored_count
}

# 9. Fog remembers explored tiles across movement via id-spatial Fog.
expect {
    s0 = init(0)
    s1 = play(s0, ["d", "d", "s", "d", "d"])
    s1.explored_count >= s1.visible_count and s1.explored_count > s0.explored_count
}

# 10. Stepping onto an unhacked Sensor uncloaked triggers alert (-3 trace).
expect {
    s0 = play(init(0), ["d", "d", "s"]) # at (3,2), trace 17
    s1 = update(s0, 1, "d") # steps onto Sensor at (4,2)
    s1.player_x == 4 and s1.player_y == 2 and s1.trace_left == s0.trace_left - 3 and Str.contains(s1.notice, "Sensor")
}

# 11. Hacking adjacent Sensor disables it and awards +25 score.
expect {
    s0 = play(init(0), ["d", "d", "s"]) # adjacent to Sensor at (4,2)
    s1 = update(s0, 1, "hack")
    is_node_disabled(s1.disabled_nodes, 4, 2) and s1.score == 25
}

# 12. Cloak activates 2 stealth turns and prevents sensor alert drain.
expect {
    s0 = play(init(0), ["d", "d", "s", "cloak"]) # cloak=2
    s1 = update(s0, 1, "d") # step onto Sensor at (4,2) while cloaked -> only -1 trace
    s0.cloak_turns == 2 and s0.cloak_charges == 1 and s1.cloak_turns == 1 and s1.trace_left == s0.trace_left - 1
}

# 13. Cloak refuses when already active or when charges exhausted.
expect {
    s0 = update(init(0), 1, "cloak")
    s1 = update(s0, 1, "cloak")
    s2 = play(s0, ["wait", "wait", "cloak", "wait", "wait", "cloak"])
    Str.contains(s1.notice, "already active") and Str.contains(s2.notice, "no cloak charges")
}

# 14. Wait advances turn, decrements trace, and moves active ICE deterministically.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "wait")
    ice0 = List.first(s0.ices)
    ice1 = List.first(s1.ices)
    match (ice0, ice1) {
        (Ok(a), Ok(b)) => s1.turn == 1 and s1.trace_left == s0.trace_left - 1 and (a.x != b.x or a.y != b.y)
        _ => Bool.False
    }
}

# 15. ICE patrols and reverses cleanly at walls without entering walls.
expect {
    s = play(init(0), ["wait", "wait", "wait", "wait", "wait", "wait", "wait"])
    List.all(s.ices, |u| is_walkable_tile(tile_at(s.tiles, u.x, u.y)))
}

# 16. Trace expiration triggers Busted state and records Failed attempt into Overlay.Timeline.
expect {
    s = play(init(0), List.repeat("wait", 22))
    s.run_state == Busted("trace_expired") and
        s.phase == "busted" and
        s.busts == 1 and
        s.overlay_on and
        List.len(s.timeline.attempts) == 1
}

# 17. Uncloaked proximity to active ICE triggers detection bust.
expect {
    s0 = init(0)
    ice = { id: 9, x: 2, y: 1, dx: 0.I64, dy: 0.I64, disabled: Bool.False }
    trapped = { ..s0, ices: [ice] }
    res = check_ice_detection(trapped)
    res == Ok("ice_detected")
}

# 18. Cloaked runner avoids ICE detection even on the same tile.
expect {
    s0 = init(0)
    ice = { id: 9, x: 1, y: 1, dx: 0.I64, dy: 0.I64, disabled: Bool.False }
    cloaked = { ..s0, ices: [ice], cloak_turns: 2 }
    check_ice_detection(cloaked) == Err(Safe)
}

# 19. Hacking adjacent ICE disables it and awards +50 score.
expect {
    s0 = init(0)
    ice = { id: 9, x: 2, y: 1, dx: 0.I64, dy: 0.I64, disabled: Bool.False }
    near = { ..s0, ices: [ice] }
    s1 = update(near, 1, "hack")
    s1.score == 50 and List.all(s1.ices, |u| u.disabled)
}

# 20. Hacking adjacent Relay siphons +4 net trace and +35 score.
expect {
    s0 = init(0)
    # Place runner adjacent to Relay at (7,1) in preset 0
    at_relay = { ..s0, player_x: 8, player_y: 1, trace_left: 10 }
    s1 = update(at_relay, 1, "hack")
    is_node_disabled(s1.disabled_nodes, 7, 1) and s1.trace_left == 14 and s1.score == 35
}

# 21. Hacking adjacent Core Vault clears the vault and records Cleared attempt.
expect {
    s0 = init(0)
    near_core = { ..s0, player_x: 8, player_y: 4, trace_left: 10, ices: [] }
    s1 = update(near_core, 1, "hack")
    s1.run_state == Cleared and s1.vaults_cleared == 1 and s1.score == 200 and
        List.len(s1.timeline.attempts) == 1
}

# 22. Clearing all 4 preset vaults transitions campaign phase to "won".
expect {
    s0 = init(0)
    clear_one = |m, idx| {
        bp = preset_vault(idx)
        m1 = load_vault_into_model(m, idx, bp)
        (cx, cy) = match find_first_tile(bp.tiles, Core) {
            Ok(p) => p
            Err(_) => (8, 5)
        }
        m2 = { ..m1, player_x: cx, player_y: cy, ices: [] }
        update(m2, 1, "hack")
    }
    s4 = clear_one(clear_one(clear_one(clear_one(s0, 0), 1), 2), 3)
    s4.vaults_cleared == 4 and s4.phase == "won" and Str.contains(s4.notice, "All 4 vaults cleared")
}

# 23. Retry preserves failed attempts in id-replay-overlay and shows bust X marker on view.
expect {
    busted = play(init(0), List.repeat("wait", 20))
    retried = update(busted, 1, "retry")
    retried.run_state == Active and
        retried.overlay_on and
        List.len(retried.timeline.attempts) == 1 and
        List.len(Overlay.failure_markers(retried.timeline, Overlay.duration_ticks(retried.timeline))) == 1 and
        Str.contains(view(retried), "X")
}

# 24. Overlay command toggles on/off and seeks playhead cleanly.
expect {
    busted = play(init(0), ["d", "s", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait", "wait"])
    off = update(busted, 1, "overlay off")
    seeked = update(off, 1, "overlay 2")
    !off.overlay_on and seeked.overlay_on and seeked.overlay_tick == 2
}

# 25. Architect Mode allows placing walls, sensors, ICE, relays, core, entry.
expect {
    s = play(init(0), ["mode build", "set 5 1 sensor", "set 6 1 relay", "set 3 3 ice"])
    s.mode == Build and
        tile_at(s.build_tiles, 5, 1) == Sensor and
        tile_at(s.build_tiles, 6, 1) == Relay and
        List.any(s.build_ices, |u| u.x == 3 and u.y == 3)
}

# 26. Anti-cheat: id-pathfinding rejects publishing a sealed/unsolvable custom vault!
expect {
    # Seal Core at (8,5) by placing walls at (7,5), (9,5), (8,4)
    s = play(init(0), ["mode build", "set 7 5 wall", "set 9 5 wall", "set 8 4 wall", "validate", "publish"])
    !s.valid_vault and !s.custom_published and s.vaults_published == 0 and
        Str.contains(s.notice, "REJECTED") and Str.contains(s.valid_reason, "Unreachable")
}

# 27. Solvable custom vault publishes cleanly and can be launched via `custom`.
expect {
    s = play(init(0), ["mode build", "set 5 1 floor", "publish", "custom"])
    s.valid_vault and s.custom_published and s.vaults_published == 1 and
        s.mode == Breach and s.vault_slug == "custom"
}

# 28. Architect Mode rejects out-of-bounds edits without corrupting state.
expect {
    s = play(init(0), ["mode build", "set 15 2 wall"])
    Str.contains(s.notice, "out of bounds") and List.len(s.build_tiles) == grid_size
}

# 29. `id.vaultbreak/v1:...` graph triples appear in both graph view and records JSON.
expect {
    s = play(init(0), ["d", "graph"])
    gv = view(s)
    rec = records(s)
    Str.contains(gv, "id.vaultbreak/v1:runner") and
        Str.contains(rec, "id.vaultbreak/v1:runner") and
        Str.contains(rec, "id.vaultbreak/v1:vault:cold-node") and
        Str.contains(rec, "\"graph_records\":[")
}

# 30. records JSON contains all required fields and app_result completion schema.
expect {
    rec = records(play(init(0), ["d", "pulse"]))
    Str.contains(rec, "\"app_id\":\"vaultbreak\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"vaults_cleared\":0") and
        Str.contains(rec, "\"trace_left\":18") and
        Str.contains(rec, "\"valid_vault\":true") and
        Str.contains(rec, "\"replay_overlay\":{\"schema\":\"id.replay-overlay/v1\"")
}

# 31. Canonical VB1: snapshot/restore round-trips initial and complex multi-mode runs.
expect {
    s0 = init(0)
    s1 = play(init(42), ["d", "pulse", "mode build", "set 5 1 floor", "publish", "custom"])
    Str.starts_with(snapshot(s0), "VB1:") and
        Str.starts_with(snapshot(s1), "VB1:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 32. Malformed VB1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("VB2:0:0:"), init(0)) and
        same_model(restore("VB1:01:0:"), init(0)) and
        same_model(restore("VB1:0:2:d"), init(0)) and
        same_model(restore("VB1:0:0:extra"), init(0)) and
        same_model(restore("VB1:1000000:0:"), init(0))
}

# 33. stdio_program toggles raw JSON records on "records" and restores view on next command.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "VAULTBREAK COMMANDS")
}

# 34. Escape-free ASCII (0x1B-free) and <= 78 columns across all views, layout matches view.
expect {
    s0 = init(0)
    sb = update(s0, 1, "mode build")
    sh = update(s0, 1, "help")
    sl = update(s0, 1, "legend")
    sg = update(s0, 1, "graph")
    so = update(play(s0, List.repeat("wait", 20)), 1, "retry")
    views = [view(s0), view(sb), view(sh), view(sl), view(sg), view(so)]
    List.all(views, |v| no_escape_bytes(v) and all_lines_fit(v, 78)) and
        layout(s0, 80, 24) == view(s0) and
        Str.starts_with(wants(s0), "{")
}

# 35. Quarter-test regressions: publish/re-clear cannot farm score, phase
# resets on vault load, cleared count is preset-only, tape-full refuses.
expect {
    s0 = init(0)
    pub1 = play(s0, ["mode build", "publish"])
    pub2 = update(pub1, 1, "publish")
    pub1.score == 40 and pub2.score == 40 and pub2.vaults_published == 1
}
expect {
    s0 = init(0)
    busted = play(s0, List.repeat("wait", 25))
    nxt = update(busted, 1, "next")
    busted.phase == "busted" and nxt.phase == "busted" and nxt.vault_index == 0 and
        Str.contains(nxt.notice, "NOTICE")
}
expect {
    s0 = init(0)
    full = { ..s0, command_log: List.repeat("wait", max_command_log) }
    refused = update(full, 1, "d")
    refused.player_x == full.player_x and Str.contains(refused.notice, "tape full") and
        same_model(restore(snapshot(full)), restore(snapshot(refused)))
}

# Lane QY oracles: single-key aliases and footer buttons drive the
# same commands as typing them; button clicks record canonically.
expect {
    east = update(init(0), 1, "e")
    dee = update(init(0), 1, "d")
    east.player_x == dee.player_x and east.player_y == dee.player_y and east.trace_left == dee.trace_left and east.notice == dee.notice
}
expect update(init(0), 1, "x").notice == update(init(0), 1, "hack").notice and update(init(0), 1, "x").score == update(init(0), 1, "hack").score
expect update(init(0), 1, "z").cloak_charges == update(init(0), 1, "cloak").cloak_charges and update(init(0), 1, "z").cloak_turns == update(init(0), 1, "cloak").cloak_turns
expect same_model(update(init(0), 1, Pointer.click("primary", 17, 14)), update(init(0), 1, "pulse"))
expect same_model(update(init(0), 1, Pointer.click("primary", 13, 14)), update(init(0), 1, "d"))
expect Str.contains(view(init(0)), "Buttons: s | d | pulse | cloak | wait | help") and same_model(restore(snapshot(update(init(0), 1, Pointer.click("primary", 17, 14)))), update(init(0), 1, "pulse"))

# --- Lane ZM tranche II regressions ---

# Genuine campaign win: play all 4 vaults to completion, grade A, then
# 'next' escalates into cycle 1 with tighter trace and fresh clears.
expect {
    v1 = ["d", "d", "s", "d", "d", "d", "s", "s", "d", "d", "hack"]
    v2 = ["d", "s", "d", "d", "s", "s", "s", "d", "cloak", "d", "d", "d", "hack"]
    v3 = ["d", "d", "d", "d", "d", "d", "d", "d", "s", "s", "s", "hack"]
    v4 = ["d", "d", "d", "s", "s", "d", "d", "s", "s", "d", "d", "hack"]
    won = play(init(0), List.concat(List.concat(v1, List.concat(["next"], v2)), List.concat(List.concat(["next"], v3), List.concat(["next"], v4))))
    ng = update(won, 1, "next")
    won.phase == "won" and won.vaults_cleared == 4 and won.score == 800 and
        model_grade(won) == "A" and ng.cycle == 1 and ng.vault_index == 0 and
        ng.trace_left == 18 and ng.vaults_cleared == 0 and ng.run_state == Active
}

# Lose to completion: bust docks 25 pts, 'next' is refused, retry eases
# with +2 trace relief (capped), second bust eases further.
expect {
    scored = play(init(0), ["d", "d", "s", "hack"])
    busted = play(scored, List.repeat("wait", 20))
    refused = update(busted, 1, "next")
    retried = update(busted, 1, "retry")
    busted2 = play(retried, List.repeat("wait", 25))
    retried2 = update(busted2, 1, "retry")
    scored.score == 25 and busted.phase == "busted" and busted.score == 0 and
        refused.vault_index == 0 and Str.contains(refused.notice, "NOTICE") and
        retried.relief == 2 and retried.trace_left == 22 and
        retried2.relief == 4 and retried2.trace_left == 24
}

# Junk / extra-arg input: loud ERROR, zero state change beyond notice.
expect {
    base = play(init(0), ["d"])
    junk = ["d junk", "hack now", "mode build please", "vault 2 x", "set 1 1 wall extra", "help me", "reset now", "seed 1 2", "frobnicate", "mode foo", "move x", "overlay bogus", "set a b wall"]
    List.all(junk, |c| {
        r = update(base, 1, c)
        Str.starts_with(r.notice, "ERROR") and r.player_x == base.player_x and
            r.player_y == base.player_y and r.trace_left == base.trace_left and
            r.score == base.score and r.mode == base.mode and r.turn == base.turn and
            r.vault_index == base.vault_index and r.inspect == base.inspect
    })
}

# Progression locks: next/vault cannot skip uncleared vaults; clearing
# vault 1 unlocks vault 2.
expect {
    s0 = init(0)
    skip_next = update(s0, 1, "next")
    skip_vault = update(s0, 1, "vault 4")
    cleared = play(s0, ["d", "d", "s", "d", "d", "d", "s", "s", "d", "d", "hack"])
    unlocked = update(cleared, 1, "vault 2")
    still_locked = update(cleared, 1, "vault 3")
    skip_next.vault_index == 0 and Str.contains(skip_next.notice, "NOTICE") and
        skip_vault.vault_index == 0 and unlocked.vault_index == 1 and
        still_locked.vault_index == 0 and Str.contains(still_locked.notice, "locked")
}

# Score farming closed: re-hacking a scored node after retry pays 0, and
# publish-edit-republish pays the 40 pt bonus only once ever.
expect {
    once = play(init(0), ["d", "d", "s", "hack"])
    twice = play(once, ["retry", "d", "d", "s", "hack"])
    pub = play(init(0), ["mode build", "publish", "set 5 1 sensor", "publish", "set 5 1 floor", "publish"])
    once.score == 25 and twice.score == 25 and pub.score == 40 and pub.vaults_published >= 2
}

# Buttons row is verbatim and state-aware: only currently-valid commands.
expect {
    s0 = init(0)
    near_sensor = play(s0, ["d", "d", "s"])
    cloaked = update(s0, 1, "cloak")
    busted = play(s0, List.repeat("wait", 20))
    build = update(s0, 1, "mode build")
    sealed = play(s0, ["mode build", "set 7 5 wall", "set 9 5 wall", "set 8 4 wall"])
    buttons_line(s0) == "Buttons: s | d | pulse | cloak | wait | help" and
        Str.contains(buttons_line(near_sensor), "hack") and
        !Str.contains(buttons_line(cloaked), "cloak") and
        buttons_line(busted) == "Buttons: retry | mode build | help" and
        Str.contains(buttons_line(build), "publish") and
        !Str.contains(buttons_line(sealed), "publish")
}

# Pointer clicks map onto the rendered Buttons row; separators and other
# rows are no-ops.
expect {
    s0 = init(0)
    same_model(update(s0, 1, Pointer.click("primary", 10, 14)), s0) and
        same_model(update(s0, 1, Pointer.click("primary", 17, 13)), s0) and
        same_model(update(s0, 1, Pointer.click("primary", 9, 14)), update(s0, 1, "s"))
}

# Every grade S-F is reachable; S also requires the win.
expect {
    grade_for(0, Bool.False) == "F" and grade_for(1, Bool.False) == "E" and
        grade_for(150, Bool.False) == "D" and grade_for(350, Bool.False) == "C" and
        grade_for(550, Bool.False) == "B" and grade_for(800, Bool.False) == "A" and
        grade_for(1050, Bool.True) == "S" and grade_for(1050, Bool.False) == "A"
}

# Seed matters: it shifts ICE patrol phase deterministically.
expect {
    ice0 = List.first(init(0).ices)
    ice1 = List.first(init(1).ices)
    match (ice0, ice1) {
        (Ok(a), Ok(b)) => a.x == 6 and b.x == 7 and init(3).ices == init(0).ices
        _ => Bool.False
    }
}

# Legacy tapes still restore under current rules; forged tapes cannot
# reach locked vaults or score.
expect {
    legacy = restore("VB1:0:1:next")
    forged = restore("VB1:0:2:vault 4;hack")
    legacy.vault_index == 0 and Str.contains(legacy.notice, "NOTICE") and
        forged.vault_index == 0 and forged.score == 0 and forged.vaults_cleared == 0
}

# Trivial custom vaults are rejected; custom clear pays a flat 50, not a
# trace-multiplied bonus.
expect {
    trivial = play(init(0), ["mode build", "set 2 1 core", "publish"])
    launched = play(init(0), ["mode build", "publish", "custom"])
    near = { ..launched, player_x: 8, player_y: 4, ices: [] }
    cleared = update(near, 1, "hack")
    !trivial.custom_published and Str.contains(trivial.notice, "trivial") and
        cleared.score == 90 and cleared.run_state == Cleared
}

# GOAL/DANGER/grade are always visible; low trace escalates the warning.
expect {
    s0 = init(0)
    low = { ..s0, trace_left: 3 }
    Str.contains(view(s0), "GOAL:") and Str.contains(view(s0), "DANGER:") and
        Str.contains(view(s0), "Grade:F") and Str.contains(view(low), "TRACE LOW") and
        Str.contains(view(update(s0, 1, "mode build")), "Buttons:")
}
