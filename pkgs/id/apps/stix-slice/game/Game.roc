import lib.RocNum
import overlay.Overlay
import rng.Rng
import json.JsonText
import lib.RocText
import midway.CommandLog
import primitives.Cohort

## Stix Slice — deterministic Qix-style area-slicing arcade game across 5
## escalating stages. Integrates id-replay-overlay for simultaneous multi-attempt
## ghost replays and failure markers, and id-rng for deterministic hazard seeding.

DrawMode : [Fast, Slow]

Qix : {
    x : U64,
    y : U64,
    dx : I64,
    dy : I64,
}

Sparx : {
    x : U64,
    y : U64,
    prev_x : U64,
    prev_y : U64,
    dir : I64,
}

StageConfig : {
    stage : U64,
    title : Str,
    qix_speed : U64,
    sparx_count : U64,
    target_pct : U64,
}

Model : {
    seed : U64,
    rng : U64,
    stage : U64,
    grid : List(U8),
    px : U64,
    py : U64,
    drawing : Bool,
    draw_mode : DrawMode,
    trail_len : U64,
    qix : Qix,
    sparx : List(Sparx),
    claimed_interior : U64,
    claimed_pct : U64,
    score : U64,
    over_bonus : U64,
    lives : U64,
    deaths : U64,
    tick : U64,
    attempt_num : U64,
    attempt_tick : U64,
    current_frames : List(Overlay.Frame),
    overlay : Overlay.Timeline,
    replay_ctrl : Overlay.Control,
    phase : Str,
    paused : Bool,
    cycle : U64,
    hints_used : U64,
    debt : U64,
    quits : U64,
    notice : Str,
    inspect : Str,
    command_log : List(Str),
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

    stdio_program = { init, update: |st, ev| update(st, 1, ev), view }
}

# ---------------------------------------------------------------------------
# Arena Constants & Stage Configuration
# ---------------------------------------------------------------------------

grid_w : U64
grid_w = 24

grid_h : U64
grid_h = 14

grid_len : U64
grid_len = grid_w * grid_h

total_interior : U64
total_interior = (grid_w - 2) * (grid_h - 2)

cell_unclaimed : U8
cell_unclaimed = 0

cell_claimed : U8
cell_claimed = 1

cell_trail : U8
cell_trail = 2

max_stages : U64
max_stages = 5

target_claim_pct : U64
target_claim_pct = 75

starting_lives : U64
starting_lives = 3

fast_pts_per_cell : U64
fast_pts_per_cell = 10

slow_pts_per_cell : U64
slow_pts_per_cell = 20

over_85_bonus : U64
over_85_bonus = 500

over_90_bonus : U64
over_90_bonus = 1000

max_command_log : U64
max_command_log = 400

max_attempt_frames : U64
max_attempt_frames = 64

max_overlay_attempts : U64
max_overlay_attempts = 16

max_step_repeat : U64
max_step_repeat = 30

max_cycle : U64
max_cycle = 3

max_hints : U64
max_hints = 5

hint_cost : U64
hint_cost = 100

# Lane JC: assist/abandon debt. Hint and quit/abandon charges are paid
# from score first; any unpaid remainder is debt (capped), repaid from
# future capture/stage earnings, and carried across reset/seed/loop/
# next/quit and snapshot restore via a canonical setup-prefix token.
max_debt : U64
max_debt = 1500

quit_cost : U64
quit_cost = 100

max_command_chars : U64
max_command_chars = 64

spawn_x : U64
spawn_x = grid_w / 2

spawn_y : U64
spawn_y = 0

stage_config : U64 -> StageConfig
stage_config = |stage| {
    if stage <= 1 {
        { stage: 1, title: "Grid Entry", qix_speed: 1, sparx_count: 1, target_pct: target_claim_pct }
    } else if stage == 2 {
        { stage: 2, title: "Twin Sparks", qix_speed: 1, sparx_count: 2, target_pct: target_claim_pct }
    } else if stage == 3 {
        { stage: 3, title: "Hyper Vector", qix_speed: 2, sparx_count: 2, target_pct: target_claim_pct }
    } else if stage == 4 {
        { stage: 4, title: "Arc Cage", qix_speed: 2, sparx_count: 3, target_pct: target_claim_pct }
    } else {
        { stage: max_stages, title: "Core Overload", qix_speed: 3, sparx_count: 4, target_pct: target_claim_pct }
    }
}

# Escalation cycle (lane XW): `next` after won/lost (or `loop <n>`) raises
# the cycle, capped at max_cycle. Each cycle adds Qix speed, one Sparx
# (cap 6), and +5% claim target (cap 90%). Cycle 0 is the original game, so
# legacy SS1 tapes without a setup prefix replay at the original difficulty.
cycle_capped : U64 -> U64
cycle_capped = |cycle| if cycle > max_cycle { max_cycle } else { cycle }

target_pct_for_cycle : U64 -> U64
target_pct_for_cycle = |cycle| {
    pct = target_claim_pct + cycle_capped(cycle) * 5
    if pct > 90 { 90 } else { pct }
}

sparx_count_for : U64, U64 -> U64
sparx_count_for = |stage, cycle| {
    count = stage_config(stage).sparx_count + cycle_capped(cycle)
    if count > 6 { 6 } else { count }
}

cfg_for : Model -> StageConfig
cfg_for = |m| {
    base = stage_config(m.stage)
    {
        ..base,
        qix_speed: base.qix_speed + cycle_capped(m.cycle),
        sparx_count: sparx_count_for(m.stage, m.cycle),
        target_pct: target_pct_for_cycle(m.cycle),
    }
}

# ---------------------------------------------------------------------------
# Grid & Coordinate Helpers
# ---------------------------------------------------------------------------

idx_of : U64, U64 -> U64
idx_of = |x, y| y * grid_w + x

is_border_coord : U64, U64 -> Bool
is_border_coord = |x, y| x == 0 or x == grid_w - 1 or y == 0 or y == grid_h - 1

is_interior_coord : U64, U64 -> Bool
is_interior_coord = |x, y| x > 0 and x < grid_w - 1 and y > 0 and y < grid_h - 1

get_cell : List(U8), U64, U64 -> U8
get_cell = |grid, x, y| {
    if x >= grid_w or y >= grid_h {
        cell_claimed
    } else {
        List.get(grid, idx_of(x, y)) ?? cell_claimed
    }
}

set_cell : List(U8), U64, U64, U8 -> List(U8)
set_cell = |grid, x, y, val| {
    if x >= grid_w or y >= grid_h {
        grid
    } else {
        List.set(grid, idx_of(x, y), val) ?? grid
    }
}

fresh_grid : List(U8)
fresh_grid = fresh_grid_loop(0, List.repeat(cell_unclaimed, grid_len))

fresh_grid_loop : U64, List(U8) -> List(U8)
fresh_grid_loop = |i, acc| {
    if i >= grid_len {
        acc
    } else {
        x = i % grid_w
        y = i / grid_w
        next = if is_border_coord(x, y) { List.set(acc, i, cell_claimed) ?? acc } else { acc }
        fresh_grid_loop(i + 1, next)
    }
}

step_coord : U64, U64, I64, I64 -> Try({ x : U64, y : U64 }, [OutOfBounds])
step_coord = |x, y, dx, dy| {
    nx = U64.to_i64_wrap(x) + dx
    ny = U64.to_i64_wrap(y) + dy
    if nx < 0 or ny < 0 or nx >= U64.to_i64_wrap(grid_w) or ny >= U64.to_i64_wrap(grid_h) {
        Err(OutOfBounds)
    } else {
        Ok({ x: I64.to_u64_wrap(nx), y: I64.to_u64_wrap(ny) })
    }
}

count_claimed_interior : List(U8) -> U64
count_claimed_interior = |grid| count_claimed_loop(grid, 0, 0)

count_claimed_loop : List(U8), U64, U64 -> U64
count_claimed_loop = |grid, i, acc| {
    if i >= grid_len {
        acc
    } else {
        x = i % grid_w
        y = i / grid_w
        hit = if is_interior_coord(x, y) and (List.get(grid, i) ?? cell_unclaimed) == cell_claimed { 1 } else { 0 }
        count_claimed_loop(grid, i + 1, acc + hit)
    }
}

calc_claimed_pct : U64 -> U64
calc_claimed_pct = |claimed| (claimed * 100) / total_interior

over_capture_bonus_for : U64 -> U64
over_capture_bonus_for = |pct| {
    if pct >= 90 { over_90_bonus }
    else if pct >= 85 { over_85_bonus }
    else { 0 }
}

clear_trail_cells : List(U8) -> List(U8)
clear_trail_cells = |grid| List.map(grid, |c| if c == cell_trail { cell_unclaimed } else { c })

draw_mode_label : DrawMode -> Str
draw_mode_label = |mode| match mode {
    Fast => "fast"
    Slow => "slow"
}

draw_mode_upper : DrawMode -> Str
draw_mode_upper = |mode| match mode {
    Fast => "FAST(1x)"
    Slow => "SLOW(2x)"
}

points_per_cell : DrawMode -> U64
points_per_cell = |mode| match mode {
    Fast => fast_pts_per_cell
    Slow => slow_pts_per_cell
}

# ---------------------------------------------------------------------------
# Initialization & Stage Setup
# ---------------------------------------------------------------------------

spawn_qix : U64, U64 -> { qix : Qix, rng : U64 }
spawn_qix = |rng0, stage| {
    d1 = Rng.draw_index(rng0, 10) ?? { state: Rng.step(rng0), index: 5 }
    d2 = Rng.draw_index(d1.state, 6) ?? { state: Rng.step(d1.state), index: 3 }
    d3 = Rng.draw_index(d2.state, 2) ?? { state: Rng.step(d2.state), index: 0 }
    d4 = Rng.draw_index(d3.state, 2) ?? { state: Rng.step(d3.state), index: 1 }
    qx = 7 + ((d1.index + stage) % 10)
    qy = 4 + ((d2.index + stage) % 6)
    qdx = if d3.index == 0 { 1.I64 } else { -1.I64 }
    qdy = if d4.index == 0 { 1.I64 } else { -1.I64 }
    { qix: { x: qx, y: qy, dx: qdx, dy: qdy }, rng: d4.state }
}

spawn_sparx_for_stage : U64, U64 -> List(Sparx)
spawn_sparx_for_stage = |stage, cycle| {
    all = [
        { x: 12, y: 13, prev_x: 11, prev_y: 13, dir: 1 },
        { x: 0, y: 7, prev_x: 0, prev_y: 6, dir: -1 },
        { x: 23, y: 7, prev_x: 23, prev_y: 8, dir: 1 },
        { x: 4, y: 13, prev_x: 5, prev_y: 13, dir: -1 },
        { x: 18, y: 0, prev_x: 19, prev_y: 0, dir: -1 },
        { x: 5, y: 0, prev_x: 4, prev_y: 0, dir: 1 },
    ]
    List.sublist(all, { start: 0, len: sparx_count_for(stage, cycle) })
}

initial_frame : U64, U64, U64, DrawMode -> Overlay.Frame
initial_frame = |tick, x, y, mode| {
    tick,
    x: U64.to_i64_wrap(x),
    y: U64.to_i64_wrap(y),
    state: draw_mode_label(mode),
}

init_stage_model : Model, U64, Str -> Model
init_stage_model = |m, next_stage, notice| {
    q = spawn_qix(m.rng, next_stage)
    mode = m.draw_mode
    {
        ..m,
        rng: q.rng,
        stage: next_stage,
        grid: fresh_grid,
        px: spawn_x,
        py: spawn_y,
        drawing: Bool.False,
        trail_len: 0,
        qix: q.qix,
        sparx: spawn_sparx_for_stage(next_stage, m.cycle),
        claimed_interior: 0,
        claimed_pct: 0,
        attempt_tick: 0,
        current_frames: [initial_frame(0, spawn_x, spawn_y, mode)],
        notice,
    }
}

init : U64 -> Model
init = |raw_seed| {
    clean_seed = raw_seed % 1000000
    rng0 = Rng.initialize(clean_seed)
    q = spawn_qix(rng0, 1)
    { difficulty: "normal",
        seed: clean_seed,
        rng: q.rng,
        stage: 1,
        grid: fresh_grid,
        px: spawn_x,
        py: spawn_y,
        drawing: Bool.False,
        draw_mode: Fast,
        trail_len: 0,
        qix: q.qix,
        sparx: spawn_sparx_for_stage(1, 0),
        claimed_interior: 0,
        claimed_pct: 0,
        score: 0,
        over_bonus: 0,
        lives: starting_lives,
        deaths: 0,
        tick: 0,
        attempt_num: 1,
        attempt_tick: 0,
        current_frames: [initial_frame(0, spawn_x, spawn_y, Fast)],
        overlay: Overlay.empty_with_cap(max_overlay_attempts),
        replay_ctrl: Overlay.control_init,
        phase: "in_progress",
        paused: Bool.False,
        cycle: 0,
        hints_used: 0,
        debt: 0,
        quits: 0,
        notice: "Stage 1: Grid Entry. Move with u/d/l/r [n], slice 75% to clear!",
        inspect: "",
        command_log: [],
    }
}

## Canonical setup prefix for the command log: replaying it from init(seed)
## reproduces cycle + draw mode, so reset/next/seed/loop snapshots restore
## exactly under the legacy SS1 tape format. Defaults need no prefix, so
## pre-XW tapes (no prefix) still mean cycle 0 / fast.
setup_log : U64, DrawMode, U64, U64, U64 -> List(Str)
setup_log = |cycle, mode, debt, hints, quits| {
    cycle_part = if cycle > 0 { ["loop ${cycle_capped(cycle).to_str()}"] } else { [] }
    debt_part = if debt > 0 or hints > 0 or quits > 0 {
        ["debt ${debt.to_str()} ${hints.to_str()} ${quits.to_str()}"]
    } else {
        []
    }
    mode_part = if mode == Slow { ["slow"] } else { [] }
    List.concat(cycle_part, List.concat(debt_part, mode_part))
}

carried_notice : U64, U64, U64 -> Str
carried_notice = |debt, hints, quits|
    "Carried debt ${debt.to_str()}, hints used ${hints.to_str()}/${max_hints.to_str()}, quits ${quits.to_str()} (survives reset/quit/restore)."

## Fresh run preserving the player's setup (cycle + draw mode) unless the
## caller explicitly escalates the cycle. Reset/restart therefore retry
## the same seed at the same difficulty in the same draw mode. The notice
## is canonical - exactly what replaying the setup prefix from init(seed)
## produces - so snapshot/restore of a restarted run is exact; the header
## and GOAL line carry the seed/cycle/target the restart landed on.
restart_model : U64, U64, DrawMode, U64, U64, U64 -> Model
restart_model = |seed, cycle, mode, debt, hints, quits| {
    base = init(seed)
    capped = cycle_capped(cycle)
    capped_debt = if debt > max_debt { max_debt } else { debt }
    capped_hints = if hints > max_hints { max_hints } else { hints }
    notice = if mode == Slow {
        "Draw mode: SLOW (20 pts/cell, 2x bonus, hazards move 2x while drawing)."
    } else if capped_debt > 0 or capped_hints > 0 or quits > 0 {
        carried_notice(capped_debt, capped_hints, quits)
    } else if capped > 0 {
        "Loop ${capped.to_str()}: seed ${base.seed.to_str()} restarted (target ${target_pct_for_cycle(capped).to_str()}%, ${draw_mode_upper(mode)} preserved)."
    } else {
        base.notice
    }
    {
        ..base,
        cycle: capped,
        draw_mode: mode,
        debt: capped_debt,
        hints_used: capped_hints,
        quits,
        sparx: spawn_sparx_for_stage(1, capped),
        current_frames: [initial_frame(0, spawn_x, spawn_y, mode)],
        command_log: setup_log(capped, mode, capped_debt, capped_hints, quits),
        notice,
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Flood-Fill Territory Capture (Non-Qix Side)
# ---------------------------------------------------------------------------

## Mark all unclaimed (.) cells reachable from (qix.x, qix.y) via 4-neighbors,
## treating claimed (#) and trail (+) cells as walls.
flood_from_qix : List(U8), Qix -> List(U8)
flood_from_qix = |grid, qix| {
    start_idx = idx_of(qix.x, qix.y)
    visited0 = List.repeat(0.U8, grid_len)
    if get_cell(grid, qix.x, qix.y) != cell_unclaimed {
        visited0
    } else {
        visited1 = List.set(visited0, start_idx, 1) ?? visited0
        bfs_loop(grid, [start_idx], 0, visited1)
    }
}

bfs_loop : List(U8), List(U64), U64, List(U8) -> List(U8)
bfs_loop = |grid, queue, head, visited| {
    if head >= List.len(queue) {
        visited
    } else {
        curr = List.get(queue, head) ?? 0
        cx = curr % grid_w
        cy = curr / grid_w
        n0 = bfs_try_neighbor(grid, cx, cy, 0, -1, queue, visited)
        n1 = bfs_try_neighbor(grid, cx, cy, 0, 1, n0.queue, n0.visited)
        n2 = bfs_try_neighbor(grid, cx, cy, -1, 0, n1.queue, n1.visited)
        n3 = bfs_try_neighbor(grid, cx, cy, 1, 0, n2.queue, n2.visited)
        bfs_loop(grid, n3.queue, head + 1, n3.visited)
    }
}

bfs_try_neighbor : List(U8), U64, U64, I64, I64, List(U64), List(U8) -> { queue : List(U64), visited : List(U8) }
bfs_try_neighbor = |grid, cx, cy, dx, dy, queue, visited| {
    match step_coord(cx, cy, dx, dy) {
        Err(_) => { queue, visited }
        Ok(pos) => {
            ni = idx_of(pos.x, pos.y)
            already = (List.get(visited, ni) ?? 1) != 0
            if already or get_cell(grid, pos.x, pos.y) != cell_unclaimed {
                { queue, visited }
            } else {
                { queue: List.append(queue, ni), visited: List.set(visited, ni, 1) ?? visited }
            }
        }
    }
}

capture_territory : List(U8), Qix -> { grid : List(U8), newly_claimed : U64, claimed_interior : U64, claimed_pct : U64 }
capture_territory = |grid, qix| {
    reachable = flood_from_qix(grid, qix)
    res = capture_apply_loop(grid, reachable, 0, List.repeat(cell_claimed, grid_len), 0, 0)
    {
        grid: res.grid,
        newly_claimed: res.newly_claimed,
        claimed_interior: res.claimed_interior,
        claimed_pct: calc_claimed_pct(res.claimed_interior),
    }
}

capture_apply_loop : List(U8), List(U8), U64, List(U8), U64, U64 -> { grid : List(U8), newly_claimed : U64, claimed_interior : U64 }
capture_apply_loop = |old_grid, reachable, i, out, newly, interior_claimed| {
    if i >= grid_len {
        { grid: out, newly_claimed: newly, claimed_interior: interior_claimed }
    } else {
        old_c = List.get(old_grid, i) ?? cell_claimed
        reach = (List.get(reachable, i) ?? 0) != 0
        x = i % grid_w
        y = i / grid_w
        new_c = if old_c == cell_claimed {
            cell_claimed
        } else if old_c == cell_trail {
            cell_claimed
        } else if reach {
            cell_unclaimed
        } else {
            cell_claimed
        }
        delta_new = if old_c != cell_claimed and new_c == cell_claimed { 1 } else { 0 }
        delta_int = if is_interior_coord(x, y) and new_c == cell_claimed { 1 } else { 0 }
        capture_apply_loop(
            old_grid,
            reachable,
            i + 1,
            List.set(out, i, new_c) ?? out,
            newly + delta_new,
            interior_claimed + delta_int,
        )
    }
}

# ---------------------------------------------------------------------------
# Frontier & Sparx Patrol Logic
# ---------------------------------------------------------------------------

has_unclaimed_8neighbor : List(U8), U64, U64 -> Bool
has_unclaimed_8neighbor = |grid, x, y| {
    offsets = [
        (-1.I64, -1.I64), (0, -1), (1, -1),
        (-1, 0),                   (1, 0),
        (-1, 1),          (0, 1),  (1, 1),
    ]
    List.any(offsets, |(dx, dy)| {
        match step_coord(x, y, dx, dy) {
            Ok(p) => get_cell(grid, p.x, p.y) != cell_claimed
            Err(_) => Bool.False
        }
    })
}

is_frontier_cell : List(U8), U64, U64 -> Bool
is_frontier_cell = |grid, x, y| {
    get_cell(grid, x, y) == cell_claimed and has_unclaimed_8neighbor(grid, x, y)
}

snap_sparx_to_frontier : List(U8), Sparx -> Sparx
snap_sparx_to_frontier = |grid, sp| {
    if is_frontier_cell(grid, sp.x, sp.y) {
        sp
    } else {
        best = find_nearest_frontier(grid, sp.x, sp.y, 0, { found: Bool.False, x: sp.x, y: sp.y, dist: 999999 })
        if best.found {
            { ..sp, x: best.x, y: best.y, prev_x: best.x, prev_y: best.y }
        } else {
            sp
        }
    }
}

find_nearest_frontier : List(U8), U64, U64, U64, { found : Bool, x : U64, y : U64, dist : U64 } -> { found : Bool, x : U64, y : U64, dist : U64 }
find_nearest_frontier = |grid, tx, ty, i, best| {
    if i >= grid_len {
        best
    } else {
        x = i % grid_w
        y = i / grid_w
        if is_frontier_cell(grid, x, y) {
            d = RocNum.abs_diff(x, tx) + RocNum.abs_diff(y, ty)
            next_best = if !best.found or d < best.dist {
                { found: Bool.True, x, y, dist: d }
            } else {
                best
            }
            find_nearest_frontier(grid, tx, ty, i + 1, next_best)
        } else {
            find_nearest_frontier(grid, tx, ty, i + 1, best)
        }
    }
}

normalize_unit_dir : I64, I64 -> { dx : I64, dy : I64 }
normalize_unit_dir = |dx, dy| {
    if dx == 0 and dy == 0 {
        { dx: 1, dy: 0 }
    } else if dx != 0 and dy != 0 {
        { dx: if dx > 0 { 1 } else { -1 }, dy: 0 }
    } else if dx > 0 {
        { dx: 1, dy: 0 }
    } else if dx < 0 {
        { dx: -1, dy: 0 }
    } else if dy > 0 {
        { dx: 0, dy: 1 }
    } else {
        { dx: 0, dy: -1 }
    }
}

sparx_candidate_dirs : { dx : I64, dy : I64 }, I64 -> List({ dx : I64, dy : I64 })
sparx_candidate_dirs = |hd, turn| {
    right = { dx: 0 - hd.dy, dy: hd.dx }
    left = { dx: hd.dy, dy: 0 - hd.dx }
    back = { dx: 0 - hd.dx, dy: 0 - hd.dy }
    if turn >= 0 {
        [right, hd, left, back]
    } else {
        [left, hd, right, back]
    }
}

step_one_sparx : List(U8), Sparx -> Sparx
step_one_sparx = |grid, sp0| {
    sp = snap_sparx_to_frontier(grid, sp0)
    raw_dx = U64.to_i64_wrap(sp.x) - U64.to_i64_wrap(sp.prev_x)
    raw_dy = U64.to_i64_wrap(sp.y) - U64.to_i64_wrap(sp.prev_y)
    hd = normalize_unit_dir(raw_dx, raw_dy)
    dirs = sparx_candidate_dirs(hd, sp.dir)
    # Prefer a frontier neighbor that isn't immediately reversing.
    non_rev = List.fold_until(dirs, Err(None), |_acc, d| {
        match step_coord(sp.x, sp.y, d.dx, d.dy) {
            Ok(p) =>
                if is_frontier_cell(grid, p.x, p.y) and !(p.x == sp.prev_x and p.y == sp.prev_y) {
                    Break(Ok(p))
                } else {
                    Continue(Err(None))
                }
            Err(_) => Continue(Err(None))
        }
    })
    chosen = match non_rev {
        Ok(p) => Ok(p)
        Err(_) =>
            List.fold_until(dirs, Err(None), |_acc, d| {
                match step_coord(sp.x, sp.y, d.dx, d.dy) {
                    Ok(p) => if is_frontier_cell(grid, p.x, p.y) { Break(Ok(p)) } else { Continue(Err(None)) }
                    Err(_) => Continue(Err(None))
                }
            })
    }
    match chosen {
        Ok(p) => { ..sp, x: p.x, y: p.y, prev_x: sp.x, prev_y: sp.y }
        Err(_) => sp
    }
}

# ---------------------------------------------------------------------------
# Qix Movement & Bounce
# ---------------------------------------------------------------------------

step_qix_once : List(U8), Qix, U64 -> { qix : Qix, rng : U64, hit_trail : Bool }
step_qix_once = |grid, qix, rng0| {
    # Deterministic minor heading nudge every ~16 draws for lively arcade feel.
    rng1 = Rng.step(rng0)
    base_dx = if rng1 % 17 == 0 { 0 - qix.dx } else { qix.dx }
    base_dy = if rng1 % 23 == 0 { 0 - qix.dy } else { qix.dy }

    can_diag = can_qix_enter(grid, qix.x, qix.y, base_dx, base_dy)
    can_x = can_qix_enter(grid, qix.x, qix.y, base_dx, 0)
    can_y = can_qix_enter(grid, qix.x, qix.y, 0, base_dy)

    chosen = if can_diag.ok {
        { dx: base_dx, dy: base_dy, next_dx: base_dx, next_dy: base_dy, hit_trail: can_diag.hit_trail }
    } else if can_x.ok and !can_y.ok {
        { dx: base_dx, dy: 0, next_dx: base_dx, next_dy: 0 - base_dy, hit_trail: can_x.hit_trail }
    } else if can_y.ok and !can_x.ok {
        { dx: 0, dy: base_dy, next_dx: 0 - base_dx, next_dy: base_dy, hit_trail: can_y.hit_trail }
    } else if can_x.ok and can_y.ok {
        if rng1 % 2 == 0 {
            { dx: base_dx, dy: 0, next_dx: base_dx, next_dy: 0 - base_dy, hit_trail: can_x.hit_trail }
        } else {
            { dx: 0, dy: base_dy, next_dx: 0 - base_dx, next_dy: base_dy, hit_trail: can_y.hit_trail }
        }
    } else {
        # Reflect both axes if cornered.
        rev_dx = 0 - base_dx
        rev_dy = 0 - base_dy
        can_rev = can_qix_enter(grid, qix.x, qix.y, rev_dx, rev_dy)
        if can_rev.ok {
            { dx: rev_dx, dy: rev_dy, next_dx: rev_dx, next_dy: rev_dy, hit_trail: can_rev.hit_trail }
        } else {
            # Fallback: try any 4-neighbor unclaimed/trail cell so Qix never freezes in tight pockets.
            any4 = [
                (1.I64, 0.I64),
                (-1, 0),
                (0, 1),
                (0, -1),
            ]
            List.fold_until(
                any4,
                { dx: 0, dy: 0, next_dx: rev_dx, next_dy: rev_dy, hit_trail: Bool.False },
                |acc, (adx, ady)| {
                    chk = can_qix_enter(grid, qix.x, qix.y, adx, ady)
                    if chk.ok {
                        Break({ dx: adx, dy: ady, next_dx: rev_dx, next_dy: rev_dy, hit_trail: chk.hit_trail })
                    } else {
                        Continue(acc)
                    }
                },
            )
        }
    }

    match step_coord(qix.x, qix.y, chosen.dx, chosen.dy) {
        Ok(p) =>
            {
                qix: { x: p.x, y: p.y, dx: chosen.next_dx, dy: chosen.next_dy },
                rng: rng1,
                hit_trail: chosen.hit_trail,
            }
        Err(_) =>
            {
                qix: { ..qix, dx: chosen.next_dx, dy: chosen.next_dy },
                rng: rng1,
                hit_trail: Bool.False,
            }
    }
}

can_qix_enter : List(U8), U64, U64, I64, I64 -> { ok : Bool, hit_trail : Bool }
can_qix_enter = |grid, x, y, dx, dy| {
    if dx == 0 and dy == 0 {
        { ok: Bool.False, hit_trail: Bool.False }
    } else {
        match step_coord(x, y, dx, dy) {
            Err(_) => { ok: Bool.False, hit_trail: Bool.False }
            Ok(p) => {
                c = get_cell(grid, p.x, p.y)
                if c == cell_unclaimed {
                    { ok: Bool.True, hit_trail: Bool.False }
                } else if c == cell_trail {
                    { ok: Bool.True, hit_trail: Bool.True }
                } else {
                    { ok: Bool.False, hit_trail: Bool.False }
                }
            }
        }
    }
}

is_adjacent_to_trail : List(U8), U64, U64 -> Bool
is_adjacent_to_trail = |grid, x, y| {
    get_cell(grid, x, y) == cell_trail
}

# ---------------------------------------------------------------------------
# Replay Overlay & Attempt Recording
# ---------------------------------------------------------------------------

append_frame : List(Overlay.Frame), U64, U64, U64, DrawMode -> List(Overlay.Frame)
append_frame = |frames, tick, x, y, mode| {
    fr = initial_frame(tick, x, y, mode)
    next = List.append(frames, fr)
    if List.len(next) > max_attempt_frames {
        List.sublist(next, { start: List.len(next) - max_attempt_frames, len: max_attempt_frames })
    } else {
        next
    }
}

record_attempt_outcome : Model, Overlay.Outcome -> Model
record_attempt_outcome = |m, outcome| {
    attempt : Overlay.Attempt
    attempt = {
        attempt_id: "a${m.attempt_num.to_str()}",
        player_id: "p1",
        label: "S${m.stage.to_str()} Run #${m.attempt_num.to_str()}",
        seed: m.seed,
        frames: m.current_frames,
        outcome,
    }
    next_overlay = Overlay.add_attempt(m.overlay, attempt)
    {
        ..m,
        overlay: next_overlay,
        attempt_num: m.attempt_num + 1,
        attempt_tick: 0,
        current_frames: [],
    }
}

safe_respawn_coord : List(Sparx) -> { x : U64, y : U64 }
safe_respawn_coord = |sparx_list| {
    candidates = [
        { x: spawn_x, y: spawn_y },
        { x: 1, y: 0 },
        { x: grid_w - 2, y: 0 },
        { x: 0, y: 1 },
    ]
    List.fold_until(candidates, { x: spawn_x, y: spawn_y }, |fallback, pos| {
        near = List.any(sparx_list, |sp| RocNum.abs_diff(sp.x, pos.x) + RocNum.abs_diff(sp.y, pos.y) <= 1)
        if !near { Break(pos) } else { Continue(fallback) }
    })
}

trigger_death : Model, Str, U64, U64 -> Model
trigger_death = |m, cause, fail_x, fail_y| {
    fail_tick = m.attempt_tick
    with_frame = { ..m, current_frames: append_frame(m.current_frames, fail_tick, fail_x, fail_y, m.draw_mode) }
    fail_info : Overlay.FailureInfo
    fail_info = {
        tick: fail_tick,
        x: U64.to_i64_wrap(fail_x),
        y: U64.to_i64_wrap(fail_y),
        cause,
    }
    recorded = record_attempt_outcome(with_frame, Failed(fail_info))
    new_lives = if m.lives > 0 { m.lives - 1 } else { 0 }
    cleaned_grid = clear_trail_cells(m.grid)
    resp = safe_respawn_coord(m.sparx)
    new_phase = if new_lives == 0 { "lost" } else { "in_progress" }
    cause_text = match cause {
        "qix" => "Qix struck your line"
        "sparx" => "Sparx caught you on the border"
        "trail" => "You crossed your own fuse trail"
        _ => "Hazard collision"
    }
    msg = if new_lives == 0 {
        "${cause_text}! Game over (score ${m.score.to_str()}, grade ${grade_capped("lost", m.score, m.stage, m.debt)}). 'next' eases, 'reset' retries setup."
    } else {
        "${cause_text}! Lives left: ${new_lives.to_str()}. Ghost saved to replay."
    }
    {
        ..recorded,
        grid: cleaned_grid,
        px: resp.x,
        py: resp.y,
        drawing: Bool.False,
        trail_len: 0,
        lives: new_lives,
        deaths: m.deaths + 1,
        phase: new_phase,
        current_frames: [initial_frame(0, resp.x, resp.y, m.draw_mode)],
        notice: msg,
    }
}

sparx_hit_player : List(Sparx), U64, U64 -> Bool
sparx_hit_player = |sparx_list, px, py| List.any(sparx_list, |sp| sp.x == px and sp.y == py)

# ---------------------------------------------------------------------------
# Grade, Proximity & Hint (lane VL)
# ---------------------------------------------------------------------------

grade_for_phase : Str, U64, U64 -> Str
grade_for_phase = |phase, score, stage| {
    if phase == "won" {
        if score >= 15000 { "S" } else if score >= 11000 { "A" } else if score >= 8000 { "B" } else { "C" }
    } else if phase == "lost" {
        if stage >= 4 or score >= 6000 { "C" } else if stage >= 3 or score >= 4000 { "D" } else { "F" }
    } else {
        "-"
    }
}

## Unpaid debt caps a winning grade at B: assisted wins cannot grade S/A
## until the debt is repaid from earnings.
grade_capped : Str, U64, U64, U64 -> Str
grade_capped = |phase, score, stage, debt| {
    base = grade_for_phase(phase, score, stage)
    if debt > 0 and (base == "S" or base == "A") { "B" } else { base }
}

grade_of : Model -> Str
grade_of = |m| grade_capped(m.phase, m.score, m.stage, m.debt)

## Charge `amount`: paid from score first, unpaid remainder becomes
## capped debt. A hint at score 0 is therefore never free.
charge_debt : Model, U64 -> Model
charge_debt = |m, amount| {
    paid = if m.score >= amount { amount } else { m.score }
    unpaid = amount - paid
    new_debt = m.debt + unpaid
    {
        ..m,
        score: m.score - paid,
        debt: if new_debt > max_debt { max_debt } else { new_debt },
    }
}

## Earnings repay outstanding debt before they raise the score.
apply_earnings : Model, U64 -> { score : U64, debt : U64, repaid : U64 }
apply_earnings = |m, amount| {
    repaid = if m.debt >= amount { amount } else { m.debt }
    { score: m.score + (amount - repaid), debt: m.debt - repaid, repaid }
}

manhattan : U64, U64, U64, U64 -> U64
manhattan = |ax, ay, bx, by| RocNum.abs_diff(ax, bx) + RocNum.abs_diff(ay, by)

min_dist_to_cell : List(U8), U8, U64, U64 -> U64
min_dist_to_cell = |grid, want, tx, ty| min_dist_loop(grid, want, tx, ty, 0, 999)

min_dist_loop : List(U8), U8, U64, U64, U64, U64 -> U64
min_dist_loop = |grid, want, tx, ty, i, best| {
    if i >= grid_len {
        best
    } else {
        hit = (List.get(grid, i) ?? cell_claimed) == want
        d = manhattan(i % grid_w, i / grid_w, tx, ty)
        min_dist_loop(grid, want, tx, ty, i + 1, if hit and d < best { d } else { best })
    }
}

nearest_cell_of : List(U8), U8, U64, U64 -> { found : Bool, x : U64, y : U64, dist : U64 }
nearest_cell_of = |grid, want, tx, ty| nearest_cell_loop(grid, want, tx, ty, 0, { found: Bool.False, x: tx, y: ty, dist: 999 })

nearest_cell_loop : List(U8), U8, U64, U64, U64, { found : Bool, x : U64, y : U64, dist : U64 } -> { found : Bool, x : U64, y : U64, dist : U64 }
nearest_cell_loop = |grid, want, tx, ty, i, best| {
    if i >= grid_len {
        best
    } else {
        x = i % grid_w
        y = i / grid_w
        hit = (List.get(grid, i) ?? cell_claimed) == want
        d = manhattan(x, y, tx, ty)
        next = if hit and (!best.found or d < best.dist) { { found: Bool.True, x, y, dist: d } } else { best }
        nearest_cell_loop(grid, want, tx, ty, i + 1, next)
    }
}

sparx_min_dist : List(Sparx), U64, U64 -> U64
sparx_min_dist = |sparx_list, tx, ty|
    List.fold(sparx_list, 999, |best, sp| {
        d = manhattan(sp.x, sp.y, tx, ty)
        if d < best { d } else { best }
    })

dir_label : I64, I64 -> Str
dir_label = |dx, dy| {
    if dy < 0 { "u" } else if dy > 0 { "d" } else if dx < 0 { "l" } else { "r" }
}

cells_needed_for_target : Model -> U64
cells_needed_for_target = |m| {
    need_total = (total_interior * target_pct_for_cycle(m.cycle) + 99) / 100
    if m.claimed_interior >= need_total { 0 } else { need_total - m.claimed_interior }
}

## Tactical advice, no hazard tick (the hint command charges hint_cost
## points and caps at max_hints per run; see update): while drawing, the
## safest step back to
## claimed ground (with the exact capture payoff if it lands now); while
## riding the border, the entry cell farthest from Qix and Sparx.
hint_text : Model -> Str
hint_text = |m| {
    if m.phase != "in_progress" {
        "Hint: run ${m.phase} (grade ${grade_of(m)}). 'next' ${if m.phase == "won" { "escalates" } else { "eases" }}, 'reset' retries setup."
    } else if m.paused {
        "Hint: paused - 'resume' to unfreeze hazards; no hint charge while paused."
    } else if m.drawing {
        near = nearest_cell_of(m.grid, cell_claimed, m.px, m.py)
        dirs = [(0.I64, -1.I64), (0, 1), (-1, 0), (1, 0)]
        best = List.fold(dirs, { found: Bool.False, dx: 0.I64, dy: -1.I64, cost: 9999 }, |acc, (dx, dy)| {
            match step_coord(m.px, m.py, dx, dy) {
                Err(_) => acc
                Ok(t) => {
                    tc = get_cell(m.grid, t.x, t.y)
                    blocked = tc == cell_trail or (t.x == m.qix.x and t.y == m.qix.y) or sparx_hit_player(m.sparx, t.x, t.y)
                    cost = if tc == cell_claimed { 0 } else { 10 + manhattan(t.x, t.y, near.x, near.y) }
                    if !blocked and (!acc.found or cost < acc.cost) {
                        { found: Bool.True, dx, dy, cost }
                    } else {
                        acc
                    }
                }
            }
        })
        if !best.found {
            "Hint: boxed in by your own fuse - every step is lethal; wait is no safer."
        } else if best.cost == 0 {
            cap = capture_territory(m.grid, m.qix)
            pts = cap.newly_claimed * points_per_cell(m.draw_mode)
            "Hint: step ${dir_label(best.dx, best.dy)} onto # to capture ~${cap.newly_claimed.to_str()} cells (+${pts.to_str()} pts, ${cap.claimed_pct.to_str()}%)."
        } else {
            qd = min_dist_to_cell(m.grid, cell_trail, m.qix.x, m.qix.y)
            "Hint: head ${dir_label(best.dx, best.dy)} toward # (${near.dist.to_str()} away); Qix is ${qd.to_str()} from your fuse."
        }
    } else {
        dirs = [(0.I64, -1.I64), (0, 1), (-1, 0), (1, 0)]
        best = List.fold(dirs, { found: Bool.False, dx: 0.I64, dy: 1.I64, safety: 0 }, |acc, (dx, dy)| {
            match step_coord(m.px, m.py, dx, dy) {
                Err(_) => acc
                Ok(t) => {
                    if get_cell(m.grid, t.x, t.y) != cell_unclaimed {
                        acc
                    } else {
                        qd = manhattan(t.x, t.y, m.qix.x, m.qix.y)
                        sd = sparx_min_dist(m.sparx, t.x, t.y)
                        safety = if qd < sd { qd } else { sd }
                        if !acc.found or safety > acc.safety {
                            { found: Bool.True, dx, dy, safety }
                        } else {
                            acc
                        }
                    }
                }
            }
        })
        need = cells_needed_for_target(m)
        if best.found {
            "Hint: slice ${dir_label(best.dx, best.dy)} into . (nearest hazard ${best.safety.to_str()} away); ${need.to_str()} more cells for ${target_pct_for_cycle(m.cycle).to_str()}%."
        } else {
            near = nearest_cell_of(m.grid, cell_unclaimed, m.px, m.py)
            "Hint: ride # toward unclaimed ground near (${near.x.to_str()},${near.y.to_str()}); ${need.to_str()} more cells for ${target_pct_for_cycle(m.cycle).to_str()}%."
        }
    }
}

# ---------------------------------------------------------------------------
# Hazard Step & Player Step
# ---------------------------------------------------------------------------

# Slow draw pays double but is genuinely slower: while drawing, hazards
# advance twice per player step (Fast: once). Without this, Slow strictly
# dominated Fast and the choice was dead.
advance_hazards : Model -> Model
advance_hazards = |m| {
    stepped = advance_hazards_once(m)
    if m.drawing and m.draw_mode == Slow and stepped.phase == "in_progress" {
        advance_hazards_once(stepped)
    } else {
        stepped
    }
}

advance_hazards_once : Model -> Model
advance_hazards_once = |m| {
    if m.phase != "in_progress" {
        m
    } else {
        cfg = cfg_for(m)
        q_res = advance_qix_steps(m.grid, m.qix, m.rng, cfg.qix_speed, m.px, m.py, m.drawing)
        if q_res.dead {
            trigger_death({ ..m, qix: q_res.qix, rng: q_res.rng }, "qix", q_res.hit_x, q_res.hit_y)
        } else {
            next_sparx = List.map(m.sparx, |sp| step_one_sparx(m.grid, sp))
            if sparx_hit_player(next_sparx, m.px, m.py) {
                trigger_death({ ..m, qix: q_res.qix, rng: q_res.rng, sparx: next_sparx }, "sparx", m.px, m.py)
            } else {
                { ..m, qix: q_res.qix, rng: q_res.rng, sparx: next_sparx }
            }
        }
    }
}

advance_qix_steps : List(U8), Qix, U64, U64, U64, U64, Bool -> { qix : Qix, rng : U64, dead : Bool, hit_x : U64, hit_y : U64 }
advance_qix_steps = |grid, qix, rng, remaining, px, py, drawing| {
    if remaining == 0 {
        { qix, rng, dead: Bool.False, hit_x: qix.x, hit_y: qix.y }
    } else {
        st = step_qix_once(grid, qix, rng)
        hit_p = drawing and st.qix.x == px and st.qix.y == py
        hit_t = drawing and (st.hit_trail or is_adjacent_to_trail(grid, st.qix.x, st.qix.y))
        if hit_p or hit_t {
            { qix: st.qix, rng: st.rng, dead: Bool.True, hit_x: st.qix.x, hit_y: st.qix.y }
        } else {
            advance_qix_steps(grid, st.qix, st.rng, remaining - 1, px, py, drawing)
        }
    }
}

apply_capture_and_progress : Model, List(U8), U64, U64 -> Model
apply_capture_and_progress = |m, grid_with_player, new_px, new_py| {
    cap = capture_territory(grid_with_player, m.qix)
    rate = points_per_cell(m.draw_mode)
    pts = cap.newly_claimed * rate
    earn = apply_earnings(m, pts)
    new_score = earn.score
    new_tick = m.attempt_tick + 1
    frames1 = append_frame(m.current_frames, new_tick, new_px, new_py, m.draw_mode)
    snapped_sparx = List.map(m.sparx, |sp| snap_sparx_to_frontier(cap.grid, sp))
    cfg = cfg_for(m)

    if cap.claimed_pct >= cfg.target_pct {
        over = over_capture_bonus_for(cap.claimed_pct)
        stage_bonus = m.stage * 500 + over
        bonus_earn = apply_earnings({ ..m, score: new_score, debt: earn.debt }, stage_bonus)
        total_score = bonus_earn.score
        new_lives = if m.lives < 5 { m.lives + 1 } else { 5 }
        recorded = record_attempt_outcome(
            { ..m, current_frames: frames1, score: total_score, debt: bonus_earn.debt, over_bonus: m.over_bonus + over, lives: new_lives },
            Cleared,
        )
        over_msg = if over > 0 { " +${over.to_str()} over-capture!" } else { "" }
        if m.stage < max_stages {
            next_st = m.stage + 1
            next_cfg = stage_config(next_st)
            init_stage_model(
                { ..recorded, tick: m.tick + 1 },
                next_st,
                "Stage ${m.stage.to_str()} cleared at ${cap.claimed_pct.to_str()}%! +${stage_bonus.to_str()}${over_msg} +1 life (${new_lives.to_str()}). Next: ${next_cfg.title} (target ${cfg.target_pct.to_str()}%).",
            )
        } else {
            next_cycle = m.cycle + 1
            init_stage_model(
                { ..recorded, tick: m.tick + 1, cycle: next_cycle },
                1,
                "Cycle ${m.cycle.to_str()} cleared (${cap.claimed_pct.to_str()}%)! +${stage_bonus.to_str()}${over_msg} Entering Cycle ${next_cycle.to_str()}!",
            )
        }
    } else {
        mode_tag = if m.draw_mode == Slow { " (2x slow)" } else { "" }
        repaid_tag = if earn.repaid > 0 { ", debt repaid ${earn.repaid.to_str()}" } else { "" }
        {
            ..m,
            grid: cap.grid,
            px: new_px,
            py: new_py,
            drawing: Bool.False,
            trail_len: 0,
            sparx: snapped_sparx,
            claimed_interior: cap.claimed_interior,
            claimed_pct: cap.claimed_pct,
            score: new_score,
            debt: earn.debt,
            tick: m.tick + 1,
            attempt_tick: new_tick,
            current_frames: frames1,
            notice: "Captured ${cap.newly_claimed.to_str()} cells (+${pts.to_str()}${mode_tag}${repaid_tag}). Area: ${cap.claimed_pct.to_str()}%/${cfg.target_pct.to_str()}%.",
        }
    }
}

step_player_once : Model, I64, I64 -> Model
step_player_once = |m, dx, dy| {
    if m.phase != "in_progress" {
        m
    } else {
        match step_coord(m.px, m.py, dx, dy) {
            Err(_) => { ..m, notice: "ERROR: arena edge wall - no move, hazards held." }
            Ok(target) => {
                tc = get_cell(m.grid, target.x, target.y)
                next_tick = m.tick + 1
                next_at = m.attempt_tick + 1
                if tc == cell_trail {
                    trigger_death({ ..m, tick: next_tick, attempt_tick: next_at }, "trail", target.x, target.y)
                } else if target.x == m.qix.x and target.y == m.qix.y {
                    trigger_death({ ..m, tick: next_tick, attempt_tick: next_at }, "qix", target.x, target.y)
                } else if sparx_hit_player(m.sparx, target.x, target.y) {
                    trigger_death({ ..m, tick: next_tick, attempt_tick: next_at }, "sparx", target.x, target.y)
                } else if tc == cell_unclaimed {
                    g1 = set_cell(m.grid, target.x, target.y, cell_trail)
                    f1 = append_frame(m.current_frames, next_at, target.x, target.y, m.draw_mode)
                    moved = {
                        ..m,
                        grid: g1,
                        px: target.x,
                        py: target.y,
                        drawing: Bool.True,
                        trail_len: m.trail_len + 1,
                        tick: next_tick,
                        attempt_tick: next_at,
                        current_frames: f1,
                        notice: "Drawing ${draw_mode_label(m.draw_mode)} line (len ${(m.trail_len + 1).to_str()}). Return to # to capture!",
                    }
                    advance_hazards(moved)
                } else if m.drawing {
                    apply_capture_and_progress(m, m.grid, target.x, target.y)
                } else {
                    f1 = append_frame(m.current_frames, next_at, target.x, target.y, m.draw_mode)
                    moved = {
                        ..m,
                        px: target.x,
                        py: target.y,
                        tick: next_tick,
                        attempt_tick: next_at,
                        current_frames: f1,
                        notice: "Riding safe edge (${target.x.to_str()},${target.y.to_str()}). Enter '.' to slice!",
                    }
                    advance_hazards(moved)
                }
            }
        }
    }
}

step_player_repeat : Model, I64, I64, U64 -> Model
step_player_repeat = |m, dx, dy, count| {
    if count == 0 or m.phase != "in_progress" {
        m
    } else {
        start_stage = m.stage
        start_deaths = m.deaths
        next_m = step_player_once(m, dx, dy)
        # Stop a multi-step command on death, stage clear, capture (drawing
        # just ended - continuing would blindly launch a second slice), or
        # a wall (position unchanged).
        captured = m.drawing and !next_m.drawing and next_m.deaths == start_deaths
        walled = next_m.px == m.px and next_m.py == m.py and next_m.deaths == start_deaths
        if next_m.stage != start_stage or next_m.deaths != start_deaths or next_m.phase != "in_progress" or captured or walled {
            next_m
        } else {
            step_player_repeat(next_m, dx, dy, count - 1)
        }
    }
}

# ---------------------------------------------------------------------------
# Command Parsing & Update
# ---------------------------------------------------------------------------
#
# Lane XW input contract (default-controls deck, text box, and Quake
# terminal all drive this same update):
# - Every Buttons: label typed verbatim works (see buttons_lines).
# - Input is case-insensitive; aliases are canonicalised before logging,
#   so the SS1 tape holds one canonical spelling per command (up/north/^
#   all log as "u", h as "hint", restart/new as "reset", p as the
#   pause/resume it performed, draw as the mode it selected, counts
#   without leading zeros). Legacy tapes with alias spellings still
#   replay through the same parser.
# - Every refusal sets a notice and changes nothing else: empty input,
#   over-long input, unknown commands, wrong arity, bad counts, locked
#   draw mode, paused/terminal gates, exhausted hints, and a full
#   command log all answer instead of silently doing nothing (or
#   silently doing something else, as resume-while-running once did).

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    # Lowercase, and turn tape separators / list punctuation into spaces
    # so "u;reset" can never smuggle a second command into the log: it
    # becomes two tokens and is refused for arity.
    bytes = List.map(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| {
        if b == 58 or b == 59 or b == 44 or b == 124 or b == 9 or b == 10 or b == 13 { 32 } else { b }
    })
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

parse_dir : Str -> Try({ dx : I64, dy : I64 }, [NotDir])
parse_dir = |tok| match tok {
    "u" | "up" | "w" | "n" | "north" | "^" => Ok({ dx: 0, dy: -1 })
    "d" | "down" | "s" | "south" | "v" => Ok({ dx: 0, dy: 1 })
    "l" | "left" | "a" | "west" | "<" => Ok({ dx: -1, dy: 0 })
    "r" | "right" | "e" | "east" | ">" => Ok({ dx: 1, dy: 0 })
    _ => Err(NotDir)
}

canonical_dir : Str -> Str
canonical_dir = |tok| match tok {
    "u" | "up" | "w" | "n" | "north" | "^" => "u"
    "d" | "down" | "s" | "south" | "v" => "d"
    "l" | "left" | "a" | "west" | "<" => "l"
    "r" | "right" | "e" | "east" | ">" => "r"
    _ => tok
}

is_dir_tok : Str -> Bool
is_dir_tok = |tok| match parse_dir(tok) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

parse_step_count : Str -> Try(U64, [Invalid])
parse_step_count = |tok| {
    match U64.from_str(tok) {
        # Out-of-range counts are refused with a notice, never silently
        # clamped to a different move than the one typed.
        Ok(n) => if n == 0 or n > max_step_repeat { Err(Invalid) } else { Ok(n) }
        Err(_) => Err(Invalid)
    }
}

is_valid_count : Str -> Bool
is_valid_count = |tok| match parse_step_count(tok) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

canonical_num : Str -> Str
canonical_num = |tok| match U64.from_str(tok) {
    Ok(n) => n.to_str()
    Err(_) => tok
}

arg_suffix : Str -> Str
arg_suffix = |tok| if tok == "" { "" } else { " ${tok}" }

## One canonical spelling per command for the snapshot tape. Needs the
## model for state-dependent aliases: p means pause or resume, and draw
## means the mode it selects (kept as "draw" while locked, where the
## refusal replays identically).
canonical_cmd : Model, Str, Str, Str, Str -> Str
canonical_cmd = |m, head, arg1, arg2, arg3| {
    next_mode = if m.draw_mode == Fast { Slow } else { Fast }
    if is_dir_tok(head) {
        "${canonical_dir(head)}${arg_suffix(canonical_num(arg1))}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else if head == "fast" or head == "slow" {
        "${head}${arg_suffix(canonical_dir(arg1))}${arg_suffix(canonical_num(arg2))}${arg_suffix(arg3)}"
    } else if head == "draw" {
        if m.drawing or arg1 != "" {
            "draw${arg_suffix(arg1)}${arg_suffix(arg2)}${arg_suffix(arg3)}"
        } else {
            "${draw_mode_label(next_mode)}${arg_suffix(arg1)}${arg_suffix(arg2)}${arg_suffix(arg3)}"
        }
    } else if head == "h" {
        "hint${arg_suffix(arg1)}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else if head == "p" {
        "${if m.paused { "resume" } else { "pause" }}${arg_suffix(arg1)}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else if head == "tick" or head == "." {
        "wait${arg_suffix(canonical_num(arg1))}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else if head == "wait" {
        "wait${arg_suffix(canonical_num(arg1))}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else if head == "restart" or head == "new" {
        "reset${arg_suffix(arg1)}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else if head == "?" {
        "help${arg_suffix(arg1)}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else if head == "forfeit" {
        "quit${arg_suffix(arg1)}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else if head == "debt" {
        "debt${arg_suffix(canonical_num(arg1))}${arg_suffix(canonical_num(arg2))}${arg_suffix(canonical_num(arg3))}"
    } else if head == "seed" or head == "replay" or head == "loop" {
        "${head}${arg_suffix(canonical_num(arg1))}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    } else {
        "${head}${arg_suffix(arg1)}${arg_suffix(arg2)}${arg_suffix(arg3)}"
    }
}

split_tokens : Str -> List(Str)
split_tokens = |s| List.keep_if(Str.split_on(RocText.lowercase(Str.trim(s)), " "), |t| t != "")

wait_repeat : Model, U64 -> Model
wait_repeat = |m, count| {
    if count == 0 or m.phase != "in_progress" {
        m
    } else {
        f1 = append_frame(m.current_frames, m.attempt_tick + 1, m.px, m.py, m.draw_mode)
        ticked = { ..m, inspect: "", tick: m.tick + 1, attempt_tick: m.attempt_tick + 1, current_frames: f1, notice: "Tick advanced." }
        next_m = advance_hazards(ticked)
        if next_m.deaths != m.deaths or next_m.phase != "in_progress" {
            next_m
        } else {
            wait_repeat(next_m, count - 1)
        }
    }
}

## Abandoning a started run via reset/seed/loop is a quit: it charges
## quit_cost (score first, then debt) and counts a quit, so reset
## farming cannot erase hint debt, the hint cap, or a losing run for
## free. Restarting before the first tick is free setup. Terminal
## reset/next are not abandons. Debt/hints/quits then ride the setup
## prefix into the new run and its snapshot.
parse_debt_args : Str, Str, Str -> Try({ d : U64, h : U64, q : U64 }, [Invalid])
parse_debt_args = |a, b, c| {
    match U64.from_str(a) {
        Ok(d) =>
            match U64.from_str(b) {
                Ok(h) =>
                    match U64.from_str(c) {
                        Ok(q) => Ok({ d, h, q })
                        Err(_) => Err(Invalid)
                    }
                Err(_) => Err(Invalid)
            }
        Err(_) => Err(Invalid)
    }
}

abandoned : Model -> Model
abandoned = |m| {
    if m.phase == "in_progress" and m.tick > 0 {
        charged = charge_debt(m, quit_cost)
        { ..charged, quits: m.quits + 1 }
    } else {
        m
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
id_raw_update = |m, _ts, raw_input| {
    clean = sanitize_cmd(raw_input)
    raw_tokens = split_tokens(clean)
    # Empty and over-long input get canonical spellings so the refusal
    # itself is logged and snapshot/restore reproduces it exactly.
    tokens = if List.len(raw_tokens) == 0 {
        ["noop"]
    } else if List.len(Str.to_utf8(clean)) > max_command_chars {
        ["toolong"]
    } else {
        raw_tokens
    }
    head = List.first(tokens) ?? ""
    arg1 = List.get(tokens, 1) ?? ""
    arg2 = List.get(tokens, 2) ?? ""
    arg3 = List.get(tokens, 3) ?? ""
    arity = List.len(tokens)
    canon = canonical_cmd(m, head, arg1, arg2, arg3)
    # A full log must never execute unlogged commands (the snapshot
    # would silently diverge from the live model). Restart-family
    # commands clear the log, so they stay available.
    restarts = head == "reset" or head == "restart" or head == "new" or head == "seed" or head == "next" or head == "loop"
    if List.len(m.command_log) >= max_command_log and !restarts {
        { ..m, notice: "ERROR: command log full (${max_command_log.to_str()}): 'reset', 'seed <n>', 'loop <n>' or 'next' to continue." }
    } else if head == "noop" {
        record_cmd({ ..m, notice: "ERROR: empty command: type a Buttons label or 'help'." }, canon)
    } else if head == "toolong" {
        record_cmd({ ..m, notice: "ERROR: command too long (max ${max_command_chars.to_str()} chars): nothing done. Type 'help'." }, canon)
    } else if head == "seed" {
        if arity != 2 {
            record_cmd({ ..m, notice: "ERROR: usage: seed <number>" }, canon)
        } else {
            match U64.from_str(arg1) {
                Ok(n) => {
                    a = abandoned(m)
                    restart_model(n, m.cycle, m.draw_mode, a.debt, a.hints_used, a.quits)
                }
                Err(_) => record_cmd({ ..m, notice: "ERROR: usage: seed <number>" }, canon)
            }
        }
    } else if head == "next" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: next (after won/lost; win escalates, loss eases)" }, canon)
        } else if m.phase == "in_progress" {
            record_cmd({ ..m, notice: "ERROR: finish this run first (or 'quit'): slice ${target_pct_for_cycle(m.cycle).to_str()}% per stage. Next: win escalates, loss eases." }, canon)
        } else {
            # Win escalates the cycle, loss (incl. quit) eases it. The
            # hint cap refills for the new run; unpaid debt and the
            # quit tally carry, so losing on purpose cannot erase debt.
            next_cycle = if m.phase == "won" {
                cycle_capped(m.cycle + 1)
            } else if m.cycle > 0 {
                m.cycle - 1
            } else {
                0
            }
            restart_model(m.seed + 1, next_cycle, m.draw_mode, m.debt, 0, m.quits)
        }
    } else if head == "reset" or head == "restart" or head == "new" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: reset (retry same seed, cycle and draw mode)" }, canon)
        } else {
            a = abandoned(m)
            restart_model(m.seed, m.cycle, m.draw_mode, a.debt, a.hints_used, a.quits)
        }
    } else if head == "loop" {
        if arity != 2 {
            record_cmd({ ..m, notice: "ERROR: usage: loop <0-${max_cycle.to_str()}> (restart at that escalation cycle)" }, canon)
        } else {
            match U64.from_str(arg1) {
                Ok(n) =>
                    if n > max_cycle {
                        record_cmd({ ..m, notice: "ERROR: loop cycle must be 0-${max_cycle.to_str()}: nothing done." }, canon)
                    } else {
                        a = abandoned(m)
                        restart_model(m.seed, n, m.draw_mode, a.debt, a.hints_used, a.quits)
                    }
                Err(_) => record_cmd({ ..m, notice: "ERROR: usage: loop <0-${max_cycle.to_str()}> (restart at that escalation cycle)" }, canon)
            }
        }
    } else if head == "quit" or head == "forfeit" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: quit (forfeit this run: counted loss + ${quit_cost.to_str()} debt)" }, canon)
        } else if m.phase != "in_progress" {
            record_cmd({ ..m, notice: "ERROR: run ${m.phase}: nothing to quit. 'next' ${if m.phase == "won" { "escalates" } else { "eases" }}, 'reset' retries." }, canon)
        } else {
            charged = charge_debt(m, quit_cost)
            fail_info : Overlay.FailureInfo
            fail_info = { tick: m.attempt_tick, x: U64.to_i64_wrap(m.px), y: U64.to_i64_wrap(m.py), cause: "quit" }
            recorded = record_attempt_outcome(charged, Failed(fail_info))
            record_cmd(
                {
                    ..recorded,
                    grid: clear_trail_cells(m.grid),
                    drawing: Bool.False,
                    trail_len: 0,
                    lives: 0,
                    quits: m.quits + 1,
                    phase: "lost",
                    paused: Bool.False,
                    inspect: "",
                    current_frames: [initial_frame(0, m.px, m.py, m.draw_mode)],
                    notice: "Quit: counted loss (grade ${grade_capped("lost", charged.score, m.stage, charged.debt)}, debt ${charged.debt.to_str()}). 'next' eases, 'reset' retries setup.",
                },
                canon,
            )
        }
    } else if head == "debt" {
        # Setup-prefix token only: restores carried debt/hints/quits on a
        # fresh run. Monotonic and capped, so typing it can only worsen
        # your own state (more debt, fewer hints) - never an advantage.
        fresh = m.phase == "in_progress" and m.tick == 0 and m.stage == 1 and m.score == 0 and m.deaths == 0
        match parse_debt_args(arg1, arg2, arg3) {
            Ok(v) =>
                if arity == 4 and fresh and v.d >= m.debt and v.d <= max_debt and v.h >= m.hints_used and v.h <= max_hints and v.q >= m.quits and v.q <= 999 {
                    record_cmd(
                        { ..m, debt: v.d, hints_used: v.h, quits: v.q, notice: carried_notice(v.d, v.h, v.q) },
                        canon,
                    )
                } else {
                    record_cmd({ ..m, notice: "ERROR: debt is a snapshot setup token (fresh run, monotonic, capped): nothing done." }, canon)
                }
            Err(_) =>
                record_cmd({ ..m, notice: "ERROR: debt is a snapshot setup token (fresh run, monotonic, capped): nothing done." }, canon)
        }
    } else if head == "pause" or head == "resume" or head == "p" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: pause | resume" }, canon)
        } else if m.phase != "in_progress" {
            record_cmd({ ..m, notice: "ERROR: run ${m.phase}: nothing to pause. 'next' ${if m.phase == "won" { "escalates" } else { "eases" }}, 'reset' retries." }, canon)
        } else if head == "pause" and m.paused {
            record_cmd({ ..m, notice: "ERROR: already PAUSED: 'resume' to unfreeze hazards." }, canon)
        } else if head == "resume" and !m.paused {
            record_cmd({ ..m, notice: "ERROR: not paused: hazards are live. 'pause' to freeze them." }, canon)
        } else if head == "resume" or (head == "p" and m.paused) {
            record_cmd({ ..m, paused: Bool.False, inspect: "", notice: "Resumed - hazards live again." }, canon)
        } else {
            record_cmd({ ..m, paused: Bool.True, inspect: "", notice: "PAUSED - hazards frozen. 'resume' to continue." }, canon)
        }
    } else if head == "hint" or head == "h" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: hint (${hint_cost.to_str()} pts/debt, max ${max_hints.to_str()} per run)" }, canon)
        } else if m.phase != "in_progress" or m.paused {
            # Status advice only: no tactical information, so no charge.
            record_cmd({ ..m, inspect: "", notice: hint_text(m) }, canon)
        } else if m.hints_used >= max_hints {
            record_cmd({ ..m, notice: "ERROR: no hints left (${max_hints.to_str()} per run used; reset does not refill): trust the DANGER line." }, canon)
        } else if m.score < hint_cost and m.debt >= max_debt {
            record_cmd({ ..m, notice: "ERROR: debt at cap (${max_debt.to_str()}): repay it by capturing before hinting again." }, canon)
        } else {
            charged = charge_debt(m, hint_cost)
            left = max_hints - (m.hints_used + 1)
            record_cmd(
                {
                    ..charged,
                    inspect: "",
                    hints_used: m.hints_used + 1,
                    notice: "${hint_text(m)} (-${hint_cost.to_str()} pts/debt, debt ${charged.debt.to_str()}; ${left.to_str()} hints left)",
                },
                canon,
            )
        }
    } else if m.paused and head != "records" and head != "help" and head != "?" and head != "legend" and head != "replay" {
        record_cmd({ ..m, notice: "ERROR: PAUSED - hazards frozen. 'resume' to continue, 'hint' for status, 'quit' to forfeit." }, canon)
    } else if head == "records" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: records" }, canon)
        } else {
            next_i = if m.inspect == "records" { "" } else { "records" }
            msg = if next_i == "records" { "Records open (JSON). 'records' again to close." } else { "Records closed." }
            record_cmd({ ..m, inspect: next_i, notice: msg }, canon)
        }
    } else if head == "help" or head == "?" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: help" }, canon)
        } else {
            next_i = if m.inspect == "help" { "" } else { "help" }
            msg = if next_i == "help" { "Help open. 'help' again to close." } else { "Help closed." }
            record_cmd({ ..m, inspect: next_i, notice: msg }, canon)
        }
    } else if head == "legend" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: legend" }, canon)
        } else {
            next_i = if m.inspect == "legend" { "" } else { "legend" }
            msg = if next_i == "legend" { "Legend open. 'legend' again to close." } else { "Legend closed." }
            record_cmd({ ..m, inspect: next_i, notice: msg }, canon)
        }
    } else if head == "replay" {
        if arity > 2 {
            record_cmd({ ..m, notice: "ERROR: usage: replay [tick]" }, canon)
        } else if arg1 == "" {
            next_i = if m.inspect == "replay" { "" } else { "replay" }
            dur = Overlay.duration_ticks(m.overlay)
            ctrl = Overlay.seek_clamped(Overlay.control_init, dur, dur)
            msg = if next_i == "replay" {
                "Replay open at tick ${dur.to_str()}/${dur.to_str()} (${List.len(m.overlay.attempts).to_str()} attempts). 'replay' closes."
            } else {
                "Replay closed."
            }
            record_cmd({ ..m, inspect: next_i, replay_ctrl: ctrl, notice: msg }, canon)
        } else {
            match U64.from_str(arg1) {
                Ok(tk) => {
                    dur = Overlay.duration_ticks(m.overlay)
                    ctrl = Overlay.seek_clamped(m.replay_ctrl, dur, tk)
                    shown = Overlay.playhead_tick(ctrl)
                    msg = if tk > dur {
                        "Replay tick ${tk.to_str()} clamped to ${shown.to_str()}/${dur.to_str()}."
                    } else {
                        "Replay at tick ${shown.to_str()}/${dur.to_str()}."
                    }
                    record_cmd({ ..m, inspect: "replay", replay_ctrl: ctrl, notice: msg }, canon)
                }
                Err(_) => record_cmd({ ..m, notice: "ERROR: usage: replay [tick]" }, canon)
            }
        }
    } else if head == "fast" or head == "slow" {
        want_mode = if head == "fast" { Fast } else { Slow }
        dir_ok = arg1 == "" or is_dir_tok(arg1)
        count_ok = arg2 == "" or is_valid_count(arg2)
        if arity > 3 or !dir_ok or !count_ok {
            record_cmd({ ..m, notice: "ERROR: usage: ${head} [u|d|l|r] [1-${max_step_repeat.to_str()}]" }, canon)
        } else if m.phase != "in_progress" and arg1 != "" {
            record_cmd({ ..m, notice: "ERROR: run ${m.phase}: '${head}' alone sets next-run mode; 'next' or 'reset' to play." }, canon)
        } else if m.drawing {
            # Mode locks once a fuse is lit: otherwise draw fast, flip to
            # slow on the last step, and collect 2x for a 1x-risk line.
            # A combo move still happens, but the lock refusal is named
            # in the resulting notice instead of being overwritten.
            if arg1 == "" {
                record_cmd({ ..m, notice: "ERROR: draw mode locked (${draw_mode_upper(m.draw_mode)}) until capture or death." }, canon)
            } else {
                moved = dispatch_move(record_cmd({ ..m, inspect: "" }, canon), arg1, arg2)
                { ..moved, notice: "Mode locked (${draw_mode_upper(m.draw_mode)}); ${moved.notice}" }
            }
        } else {
            already = m.draw_mode == want_mode
            mode_msg = if m.phase != "in_progress" {
                "Next-run draw mode: ${draw_mode_upper(want_mode)} (preserved by next/reset)."
            } else if already {
                "Already ${draw_mode_upper(want_mode)}."
            } else if want_mode == Fast {
                "Draw mode: FAST (10 pts/cell, hazards move 1x while drawing)."
            } else {
                "Draw mode: SLOW (20 pts/cell, 2x bonus, hazards move 2x while drawing)."
            }
            base = { ..m, inspect: "", draw_mode: want_mode, notice: mode_msg }
            if arg1 == "" {
                record_cmd(base, canon)
            } else {
                dispatch_move(record_cmd(base, canon), arg1, arg2)
            }
        }
    } else if head == "draw" {
        if arity != 1 {
            record_cmd({ ..m, notice: "ERROR: usage: draw (toggle fast/slow)" }, canon)
        } else if m.drawing {
            record_cmd({ ..m, notice: "ERROR: draw mode locked (${draw_mode_upper(m.draw_mode)}) until capture or death." }, canon)
        } else {
            next_mode = if m.draw_mode == Fast { Slow } else { Fast }
            msg = if m.phase != "in_progress" {
                "Next-run draw mode: ${draw_mode_upper(next_mode)} (preserved by next/reset)."
            } else {
                "Draw mode: ${draw_mode_upper(next_mode)}."
            }
            record_cmd({ ..m, inspect: "", draw_mode: next_mode, notice: msg }, canon)
        }
    } else if head == "wait" or head == "tick" or head == "." {
        if arity > 2 {
            record_cmd({ ..m, notice: "ERROR: usage: wait [1-${max_step_repeat.to_str()}]" }, canon)
        } else if m.phase != "in_progress" {
            record_cmd({ ..m, notice: "ERROR: run ${m.phase}: nothing to wait for. 'next' ${if m.phase == "won" { "escalates" } else { "eases" }}, 'reset' retries." }, canon)
        } else {
            count_res = if arg1 == "" { Ok(1) } else { parse_step_count(arg1) }
            match count_res {
                Err(_) => record_cmd({ ..m, notice: "ERROR: usage: wait [1-${max_step_repeat.to_str()}]" }, canon)
                Ok(count) => {
                    waited = wait_repeat({ ..m, inspect: "" }, count)
                    done = if waited.deaths == m.deaths and waited.phase == "in_progress" {
                        { ..waited, notice: "Waited ${count.to_str()} tick(s); hazards advanced." }
                    } else {
                        waited
                    }
                    record_cmd(done, canon)
                }
            }
        }
    } else if arity > 2 {
        if is_dir_tok(head) {
            record_cmd({ ..m, notice: "ERROR: usage: ${canonical_dir(head)} [1-${max_step_repeat.to_str()}]" }, canon)
        } else {
            record_cmd({ ..m, notice: "ERROR: unknown command '${head}'. Type 'help' or a Buttons label." }, canon)
        }
    } else if !is_dir_tok(head) {
        # Junk: ERROR, and zero gameplay change (only the notice and the
        # canonical tape entry that lets restore reproduce it).
        record_cmd({ ..m, notice: "ERROR: unknown command '${head}'. Type 'help' or a Buttons label." }, canon)
    } else if m.phase != "in_progress" {
        record_cmd({ ..m, notice: "ERROR: run ended (${m.phase}). 'next' ${if m.phase == "won" { "escalates" } else { "eases" }}, 'reset' retries setup." }, canon)
    } else if arg1 != "" and !is_valid_count(arg1) {
        record_cmd({ ..m, notice: "ERROR: step count must be 1-${max_step_repeat.to_str()}." }, canon)
    } else {
        dispatch_move(record_cmd({ ..m, inspect: "" }, canon), head, arg1)
    }
}

dispatch_move : Model, Str, Str -> Model
dispatch_move = |m, dir_tok, count_tok| {
    if m.phase != "in_progress" {
        { ..m, notice: "ERROR: run ended (${m.phase}). 'next' ${if m.phase == "won" { "escalates" } else { "eases" }}, 'reset' retries setup." }
    } else {
        match parse_dir(dir_tok) {
            Err(_) => { ..m, notice: "ERROR: unknown command '${dir_tok}'. Type 'help' or a Buttons label." }
            Ok(d) => {
                if count_tok == "" {
                    step_player_once(m, d.dx, d.dy)
                } else {
                    match parse_step_count(count_tok) {
                        Ok(n) => step_player_repeat(m, d.dx, d.dy, n)
                        Err(_) => { ..m, notice: "ERROR: step count must be 1-${max_step_repeat.to_str()}." }
                    }
                }
            }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, cmd| update(m, m.tick + 1, cmd)


# ---------------------------------------------------------------------------
# Escape-Free ASCII Views (<= 78 cols, 0x1B-free)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "replay" {
        view_replay(m)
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
    cfg = cfg_for(m)
    l1 = "=== STIX SLICE ===  Stage ${m.stage.to_str()}/${max_stages.to_str()} (${cfg.title}) | Seed ${m.seed.to_str()}"
    l2 = "SCORE: ${m.score.to_str()} (debt ${m.debt.to_str()}, hints ${m.hints_used.to_str()}/${max_hints.to_str()}) | Area ${m.claimed_pct.to_str()}%/${cfg.target_pct.to_str()}% | Lives ${m.lives.to_str()} | ${draw_mode_upper(m.draw_mode)}"
    paused_tag = if m.paused { " PAUSED" } else { "" }
    l3 = "GRADE: ${grade_of(m)} | Cycle ${m.cycle.to_str()} | QixSpd ${cfg.qix_speed.to_str()} | Sparx ${List.len(m.sparx).to_str()} | Ghosts ${List.len(m.overlay.attempts).to_str()} | ${m.phase}${paused_tag}"
    "${l1}\n${l2}\n${l3}"
}

cell_glyph : Model, U64, U64, List(Overlay.FailureMarker), List(Overlay.GhostSample) -> Str
cell_glyph = |m, x, y, markers, ghosts| {
    is_player = x == m.px and y == m.py
    is_qix = x == m.qix.x and y == m.qix.y
    is_sparx = List.any(m.sparx, |sp| sp.x == x and sp.y == y)
    is_ghost = List.any(ghosts, |g| g.status == Active and g.x == U64.to_i64_wrap(x) and g.y == U64.to_i64_wrap(y))
    is_fail = List.any(markers, |mk| mk.x == U64.to_i64_wrap(x) and mk.y == U64.to_i64_wrap(y))
    if is_player {
        "@"
    } else if is_qix {
        "Q"
    } else if is_sparx {
        "*"
    } else if is_ghost {
        "g"
    } else if get_cell(m.grid, x, y) == cell_trail {
        "+"
    } else if is_fail {
        "x"
    } else if get_cell(m.grid, x, y) == cell_claimed {
        "#"
    } else {
        "."
    }
}

render_grid_lines : Model, List(Overlay.FailureMarker), List(Overlay.GhostSample) -> List(Str)
render_grid_lines = |m, markers, ghosts| {
    border = "+-------------------------------------------------+"
    rows = render_rows_loop(m, markers, ghosts, 0, [])
    List.concat([border], List.append(rows, border))
}

render_rows_loop : Model, List(Overlay.FailureMarker), List(Overlay.GhostSample), U64, List(Str) -> List(Str)
render_rows_loop = |m, markers, ghosts, y, acc| {
    if y >= grid_h {
        acc
    } else {
        cells = render_cols_loop(m, markers, ghosts, y, 0, [])
        line = "| ${Str.join_with(cells, " ")} |"
        render_rows_loop(m, markers, ghosts, y + 1, List.append(acc, line))
    }
}

render_cols_loop : Model, List(Overlay.FailureMarker), List(Overlay.GhostSample), U64, U64, List(Str) -> List(Str)
render_cols_loop = |m, markers, ghosts, y, x, acc| {
    if x >= grid_w {
        acc
    } else {
        g = cell_glyph(m, x, y, markers, ghosts)
        render_cols_loop(m, markers, ghosts, y, x + 1, List.append(acc, g))
    }
}

## Wrap a notice to <= 76 cols so long feedback (lock + move, hint
## payoff + charge, refusals) never breaks the 78-col view contract.
wrap_words : List(Str), U64, Str, List(Str) -> List(Str)
wrap_words = |words, i, cur, acc| {
    if i >= List.len(words) {
        if cur == "" { acc } else { List.append(acc, cur) }
    } else {
        word = List.get(words, i) ?? ""
        if cur == "" {
            wrap_words(words, i + 1, word, acc)
        } else if List.len(Str.to_utf8(cur)) + 1 + List.len(Str.to_utf8(word)) <= 74 {
            wrap_words(words, i + 1, "${cur} ${word}", acc)
        } else {
            wrap_words(words, i + 1, word, List.append(acc, cur))
        }
    }
}

notice_lines : Model -> List(Str)
notice_lines = |m| {
    wrapped = wrap_words(List.keep_if(Str.split_on(m.notice, " "), |t| t != ""), 0, "", [])
    lines = if List.len(wrapped) == 0 { [""] } else { wrapped }
    prefix_notice_lines(lines, 0, [])
}

prefix_notice_lines : List(Str), U64, List(Str) -> List(Str)
prefix_notice_lines = |lines, i, acc| {
    if i >= List.len(lines) {
        acc
    } else {
        line = List.get(lines, i) ?? ""
        prefix = if i == 0 { "> " } else { "  " }
        prefix_notice_lines(lines, i + 1, List.append(acc, "${prefix}${line}"))
    }
}

goal_line : Model -> Str
goal_line = |m| {
    target = target_pct_for_cycle(m.cycle)
    if m.phase == "won" {
        if m.cycle >= max_cycle {
            "GOAL: run won (grade ${grade_of(m)}): next = fresh seed at max cycle, reset retries setup."
        } else {
            "GOAL: run won (grade ${grade_of(m)}): next escalates to cycle ${(m.cycle + 1).to_str()}, reset retries setup."
        }
    } else if m.phase == "lost" {
        eased = if m.cycle > 0 { m.cycle - 1 } else { 0 }
        "GOAL: lost (grade ${grade_of(m)}): next eases to cycle ${eased.to_str()}; reset retries, debt carries."
    } else if m.paused {
        "GOAL: resume, then claim ${target.to_str()}% of stage ${m.stage.to_str()}/${max_stages.to_str()} (${cells_needed_for_target(m).to_str()} cells to go)."
    } else {
        "GOAL: claim ${target.to_str()}% of stage ${m.stage.to_str()}/${max_stages.to_str()} (${cells_needed_for_target(m).to_str()} cells; 85%+ bonus, clear +1 life)."
    }
}

danger_line : Model -> Str
danger_line = |m| {
    qix_fuse_dist = if m.drawing { min_dist_to_cell(m.grid, cell_trail, m.qix.x, m.qix.y) } else { 999 }
    sparx_dist = sparx_min_dist(m.sparx, m.px, m.py)
    sparx_part = if List.len(m.sparx) == 0 { "no Sparx" } else { "Sparx ${sparx_dist.to_str()} away" }
    if m.paused {
        "DANGER: frozen while PAUSED - resume when ready; reset retries setup."
    } else if m.phase != "in_progress" {
        "DANGER: none - run ${m.phase}; next ${if m.phase == "won" { "escalates" } else { "eases" }}, reset retries setup."
    } else if m.drawing and qix_fuse_dist <= 3 {
        "DANGER: Qix ${qix_fuse_dist.to_str()} from your fuse line - reach # now!"
    } else if sparx_dist <= 2 {
        "DANGER: Sparx ${sparx_dist.to_str()} away on the frontier - move or slice!"
    } else if m.drawing {
        "DANGER: fuse line exposed (len ${m.trail_len.to_str()}, Qix ${qix_fuse_dist.to_str()} away) - reach #!"
    } else if m.lives == 1 {
        "DANGER: last life! ${cells_needed_for_target(m).to_str()} cells to ${target_pct_for_cycle(m.cycle).to_str()}%; clear a stage for +1 life."
    } else {
        "DANGER: Qix ${manhattan(m.px, m.py, m.qix.x, m.qix.y).to_str()} away, ${sparx_part}; safe on # until you slice."
    }
}

## Declared controls for the default-controls deck. State-aware: dead
## buttons are omitted (no fast/slow while a fuse locks the mode, no
## moves while paused or after the run ends, resume only while paused).
## Every label between the | separators, typed verbatim into the text
## box or Quake terminal, is a working command - including "loop 0".
buttons_lines : Model -> Str
buttons_lines = |m| {
    hint_part = if m.hints_used < max_hints { " | hint" } else { "" }
    if m.phase != "in_progress" {
        loop_part = if m.cycle > 0 { " | loop 0" } else { "" }
        "Buttons: next | reset${loop_part} | records | replay | legend | help"
    } else if m.paused {
        "Buttons: resume | hint | quit | reset | records | legend | help"
    } else if m.drawing {
        "Buttons: u | d | l | r${hint_part} | pause | wait\nButtons: quit | reset | replay | records | legend | help"
    } else {
        "Buttons: u | d | l | r | fast | slow | draw${hint_part} | records\nButtons: pause | wait | quit | reset | replay | legend | help"
    }
}

view_main : Model -> Str
view_main = |m| {
    dur = Overlay.duration_ticks(m.overlay)
    markers = Overlay.failure_markers(m.overlay, dur)
    grid_lines = render_grid_lines(m, markers, [])
    lines = List.concat(
        [status_header(m)],
        List.concat(
            grid_lines,
            List.concat(notice_lines(m), [goal_line(m), danger_line(m), buttons_lines(m)]),
        ),
    )
    Str.join_with(lines, "\n")
}


view_replay : Model -> Str
view_replay = |m| {
    dur = Overlay.duration_ticks(m.overlay)
    playhead = Overlay.playhead_tick(m.replay_ctrl)
    markers = Overlay.failure_markers(m.overlay, playhead)
    ghosts = Overlay.sample_at(m.overlay, playhead)
    grid_lines = render_grid_lines(m, markers, ghosts)
    att_lines = if List.len(m.overlay.attempts) == 0 {
        ["  (no recorded attempts yet)"]
    } else {
        List.map(ghosts, |g| {
            st = Overlay.status_label(g.status)
            cause_s = if g.cause == "" { "" } else { " [${g.cause}]" }
            "  ${g.label}: ${st} @ (${I64.to_str(g.x)},${I64.to_str(g.y)})${cause_s}"
        })
    }
    head = "--- REPLAY OVERLAY (tick ${playhead.to_str()}/${dur.to_str()}, markers ${List.len(markers).to_str()}) ---"
    foot = "Type 'replay <tick>' to scrub, or 'replay' to close."
    lines = List.concat(
        [status_header(m), head],
        List.concat(
            grid_lines,
            List.concat(
                att_lines,
                List.concat(notice_lines(m), [foot, goal_line(m), danger_line(m), buttons_lines(m)]),
            ),
        ),
    )
    Str.join_with(lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    Str.join_with(List.concat([
        status_header(m),
        "--- COMMANDS ---",
        "  u|d|l|r [n]      Move 1..30 steps (also up/down/left/right/w/a/s/e)",
        "  fast [dir] [n]   Fast draw mode (10 pts/cell), optionally move",
        "  slow [dir] [n]   Slow draw mode (20 pts/cell, 2x), optionally move",
        "  draw             Toggle fast/slow draw mode",
        "  wait [n]         Advance hazards n ticks (also tick | .)",
        "  hint | h         Safest step + payoff (100 pts/debt, max 5 per run)",
        "  pause | resume   Freeze/unfreeze hazards (p toggles)",
        "  replay [tick]    Toggle multi-attempt replay overlay (or scrub tick)",
        "  seed <n>         Restart seed n, preserving cycle + draw mode",
        "  reset            Retry same setup (abandoning a started run = quit debt)",
        "  quit | forfeit   Forfeit run: counted loss + 100 debt (next eases)",
        "  next             After won/lost: seed+1; win escalates, loss eases cycle",
        "  loop <0-3>       Restart at that escalation cycle",
        "  legend | records | help",
        goal_line(m),
        danger_line(m),
        "Draw mode locks while a fuse is lit - pick fast/slow before slicing.",
        buttons_lines(m),
    ], notice_lines(m)), "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    Str.join_with(List.concat([
        status_header(m),
        "--- SYMBOLS ---",
        "  @  Player cursor",
        "  #  Claimed safe territory / border",
        "  .  Unclaimed arena space",
        "  +  Active fuse line trail",
        "  Q  Bouncing Qix hazard (cuts trail or kills on contact)",
        "  *  Sparx border hazard (patrols frontier # edges)",
        "  x  Prior failed attempt death marker (replay overlay)",
        "  g  Ghost cursor during replay scrub",
        "Type 'legend' to close.",
        goal_line(m),
        danger_line(m),
        buttons_lines(m),
    ], notice_lines(m)), "\n")
}

# ---------------------------------------------------------------------------
# JSON Records Export
# ---------------------------------------------------------------------------

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    cfg = cfg_for(m)
    hints_left = if m.hints_used >= max_hints { 0 } else { max_hints - m.hints_used }
    overlay_json = Overlay.encode_json(m.overlay)
    summary = "Stix Slice ${m.phase}, stage ${m.stage.to_str()}/${max_stages.to_str()}, area ${m.claimed_pct.to_str()}%, score ${m.score.to_str()}, lives ${m.lives.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"stix-slice\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"stix-slice\"",
        "\"seed\":${m.seed.to_str()}",
        "\"stage\":${m.stage.to_str()}",
        "\"claimed_pct\":${m.claimed_pct.to_str()}",
        "\"claimed_interior\":${m.claimed_interior.to_str()}",
        "\"total_interior\":${total_interior.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"over_bonus\":${m.over_bonus.to_str()}",
        "\"lives\":${m.lives.to_str()}",
        "\"deaths\":${m.deaths.to_str()}",
        "\"tick\":${m.tick.to_str()}",
        "\"draw_mode\":${JsonText.quote(draw_mode_label(m.draw_mode))}",
        "\"qix_speed\":${cfg.qix_speed.to_str()}",
        "\"sparx_count\":${List.len(m.sparx).to_str()}",
        "\"phase\":${JsonText.quote(m.phase)}",
        "\"paused\":${if m.paused { "true" } else { "false" }}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"cycle\":${m.cycle.to_str()}",
        "\"target_pct\":${cfg.target_pct.to_str()}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"hints_left\":${hints_left.to_str()}",
        "\"debt\":${m.debt.to_str()}",
        "\"quits\":${m.quits.to_str()}",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (SS1:<seed>:<count>:<tape>)
# Legacy SS1 tapes are preserved: the format is unchanged (debt-free
# snapshots are byte-identical; carried debt/hints/quits ride the tape
# as a monotonic capped `debt <d> <h> <q>` setup-prefix token), commands are
# logged in one canonical spelling, and setup (cycle/draw mode) rides in
# the tape as a "loop <n>" / "slow" prefix. Forgery is bounded by
# CommandLog (count must match, re-snapshot must match), max_command_log,
# max_command_chars, the cycle cap, and per-command arity/range checks:
# a forged tape can only name a state reachable by typing those commands.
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
id_raw_snapshot = |m| CommandLog.write("SS1", m.seed, m.command_log)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| CommandLog.restore(raw, "SS1", max_command_log, init, |acc, cmd| update(acc, 1, cmd), snapshot)

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.rng == b.rng and
        a.stage == b.stage and
        a.px == b.px and
        a.py == b.py and
        a.drawing == b.drawing and
        a.claimed_pct == b.claimed_pct and
        a.score == b.score and
        a.lives == b.lives and
        a.deaths == b.deaths and
        a.phase == b.phase and
        a.paused == b.paused and
        a.cycle == b.cycle and
        a.hints_used == b.hints_used and
        a.debt == b.debt and
        a.quits == b.quits
}

## Test support: box the Qix in a claimed ring at (21,6) with no Sparx, so
## a scripted vertical cut at x=18 deterministically clears the stage.
## The ring isolates the Qix, so flood-fill from it reaches only its own
## cell: every other interior cell is captured, 263 of 264 (99%), of which
## 255 are newly claimed (the 8 ring cells were already claimed). Used to
## play a full five-stage win through update commands below.
box_qix_model : Model -> Model
box_qix_model = |m| {
    ring = [(20, 5), (21, 5), (22, 5), (20, 6), (22, 6), (20, 7), (21, 7), (22, 7)]
    grid = List.fold(ring, m.grid, |acc, (x, y)| set_cell(acc, x, y, cell_claimed))
    { ..m, sparx: [], qix: { x: 21, y: 6, dx: 1, dy: 1 }, grid }
}

# ---------------------------------------------------------------------------
# Expect Tests
# ---------------------------------------------------------------------------

# 1. Initial grid invariants: 24x14, border claimed, interior unclaimed, 3 lives, stage 1.
expect {
    s = init(0)
    List.len(s.grid) == grid_len and
        s.stage == 1 and
        s.lives == 3 and
        s.score == 0 and
        s.claimed_interior == 0 and
        s.claimed_pct == 0 and
        !s.drawing and
        get_cell(s.grid, 0, 0) == cell_claimed and
        get_cell(s.grid, 23, 13) == cell_claimed and
        get_cell(s.grid, 1, 1) == cell_unclaimed and
        get_cell(s.grid, 12, 7) == cell_unclaimed and
        is_interior_coord(s.qix.x, s.qix.y)
}

# 2. Seed normalization wraps mod 1_000_000 and stays deterministic.
expect init(1000042).seed == 42 and same_model(init(77), init(77)) and init(1).rng != init(2).rng

# 3. `seed <n>` command resets with new deterministic seed.
expect {
    s0 = play(init(0), ["r 3", "seed 123"])
    # Abandoning a started run charges quit debt that rides the prefix.
    s0.seed == 123 and s0.tick == 0 and s0.debt == 100 and s0.quits == 1 and
        s0.command_log == ["debt 100 0 1"] and same_model(restore(snapshot(s0)), s0) and
        same_model(update(init(0), 1, "seed 123"), init(123))
}

# 4. Perimeter riding stays safe and does not launch a trail.
expect {
    s = play(init(0), ["l 2", "r 5"])
    s.px == 15 and s.py == 0 and !s.drawing and s.trail_len == 0 and s.lives == 3
}

# 5. Edge bounds clamp safely without losing a life.
expect {
    s = update(init(0), 1, "u")
    s.px == 12 and s.py == 0 and s.lives == 3 and Str.contains(s.notice, "wall")
}

# 6. Stepping into unclaimed interior launches a trail marked `+`.
expect {
    s = update(init(0), 1, "d")
    s.px == 12 and s.py == 1 and s.drawing and s.trail_len == 1 and get_cell(s.grid, 12, 1) == cell_trail
}

# 7. Fast vs slow draw mode toggle and explicit commands.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "slow")
    s2 = update(s1, 1, "fast")
    s3 = update(s2, 1, "draw")
    s0.draw_mode == Fast and s1.draw_mode == Slow and s2.draw_mode == Fast and s3.draw_mode == Slow
}

# 8. Fast draw awards 10 pts per newly captured cell.
expect {
    s0 = { ..init(0), qix: { x: 18, y: 7, dx: 1, dy: 1 }, sparx: [] }
    g1 = set_cell(set_cell(set_cell(s0.grid, 2, 1, cell_trail), 2, 2, cell_trail), 1, 2, cell_trail)
    s1 = apply_capture_and_progress({ ..s0, px: 1, py: 2, drawing: Bool.True, draw_mode: Fast }, g1, 0, 2)
    s1.claimed_interior == 4 and s1.score == 40 and !s1.drawing
}

# 9. Slow draw awards 20 pts per newly captured cell (double fast bonus).
expect {
    s0 = { ..init(0), qix: { x: 18, y: 7, dx: 1, dy: 1 }, sparx: [] }
    g1 = set_cell(set_cell(set_cell(s0.grid, 2, 1, cell_trail), 2, 2, cell_trail), 1, 2, cell_trail)
    s1 = apply_capture_and_progress({ ..s0, px: 1, py: 2, drawing: Bool.True, draw_mode: Slow }, g1, 0, 2)
    s1.claimed_interior == 4 and s1.score == 80 and !s1.drawing
}

# 10. Flood-fill capture chooses the side NOT containing the Qix (Qix on right).
expect {
    # Draw vertical wall at x=12 from y=1..12; Qix is on the right at (18, 7).
    g = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], fresh_grid, |acc, y| set_cell(acc, 12, y, cell_trail))
    cap = capture_territory(g, { x: 18, y: 7, dx: 1, dy: 1 })
    get_cell(cap.grid, 5, 6) == cell_claimed and
        get_cell(cap.grid, 12, 6) == cell_claimed and
        get_cell(cap.grid, 18, 7) == cell_unclaimed and
        cap.newly_claimed == 12 * 12 and
        cap.claimed_pct == 54
}

# 11. Flood-fill capture chooses the side NOT containing the Qix (Qix on left).
expect {
    g = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], fresh_grid, |acc, y| set_cell(acc, 12, y, cell_trail))
    cap = capture_territory(g, { x: 4, y: 6, dx: -1, dy: 1 })
    get_cell(cap.grid, 4, 6) == cell_unclaimed and
        get_cell(cap.grid, 12, 6) == cell_claimed and
        get_cell(cap.grid, 19, 7) == cell_claimed and
        cap.newly_claimed == 11 * 12
}

# 12. Flood-fill preserves Qix pocket while capturing multiple isolated pockets.
expect {
    g0 = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], fresh_grid, |acc, y| set_cell(acc, 5, y, cell_trail))
    g1 = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], g0, |acc, y| set_cell(acc, 18, y, cell_trail))
    cap = capture_territory(g1, { x: 11, y: 6, dx: 1, dy: 1 })
    get_cell(cap.grid, 2, 6) == cell_claimed and
        get_cell(cap.grid, 20, 6) == cell_claimed and
        get_cell(cap.grid, 11, 6) == cell_unclaimed
}

# 13. Full live vertical cut with player commands triggers flood-fill and awards score.
expect {
    s0 = { ..init(5), qix: { x: 19, y: 6, dx: 1, dy: 1 }, sparx: [] }
    s1 = play(s0, ["r 2", "d 13"])
    s1.claimed_interior > 0 and s1.score > 0 and !s1.drawing
}

# 14. Crossing own trail costs a life, clears active trail, and saves failure to replay overlay.
expect {
    s0 = { ..init(0), qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }
    s1 = play(s0, ["d", "d", "u"])
    s1.lives == 2 and s1.deaths == 1 and !s1.drawing and
        List.len(s1.overlay.attempts) == 1 and
        get_cell(s1.grid, 12, 1) == cell_unclaimed
}

# 15. Qix bounces inside unclaimed arena walls deterministically.
expect {
    q0 = { x: 22, y: 1, dx: 1, dy: -1 }
    st = step_qix_once(fresh_grid, q0, 42)
    is_interior_coord(st.qix.x, st.qix.y) and (st.qix.dx != q0.dx or st.qix.dy != q0.dy)
}

# 16. Qix stays strictly inside unclaimed space across 40 consecutive ticks.
expect {
    q_final = List.fold(List.repeat(0.U8, 40), { qix: init(9).qix, rng: init(9).rng }, |acc, _| {
        st = step_qix_once(fresh_grid, acc.qix, acc.rng)
        { qix: st.qix, rng: st.rng }
    })
    get_cell(fresh_grid, q_final.qix.x, q_final.qix.y) == cell_unclaimed
}

# 17. Qix colliding with active fuse trail kills player and records "qix" failure cause.
expect {
    s0 = { ..init(0), px: 12, py: 3, drawing: Bool.True, grid: set_cell(set_cell(set_cell(fresh_grid, 12, 1, cell_trail), 12, 2, cell_trail), 12, 3, cell_trail), qix: { x: 11, y: 2, dx: 1, dy: 1 }, sparx: [] }
    s1 = advance_hazards(s0)
    markers = Overlay.failure_markers(s1.overlay, 999)
    s1.lives == 2 and s1.deaths == 1 and
        match List.first(markers) {
            Ok(mk) => mk.cause == "qix"
            Err(_) => Bool.False
        }
}

# 18. Stepping directly onto the Qix causes death with cause "qix".
expect {
    s0 = { ..init(0), px: 12, py: 0, qix: { x: 12, y: 1, dx: 1, dy: 1 }, sparx: [] }
    s1 = step_player_once(s0, 0, 1)
    markers = Overlay.failure_markers(s1.overlay, 999)
    s1.lives == 2 and match List.first(markers) {
        Ok(mk) => mk.cause == "qix"
        Err(_) => Bool.False
    }
}

# 19. Sparx patrols strictly along frontier `#` cells without leaving the border.
expect {
    sp0 = { x: 12, y: 13, prev_x: 11, prev_y: 13, dir: 1 }
    sp_final = List.fold(List.repeat(0.U8, 30), sp0, |acc, _| step_one_sparx(fresh_grid, acc))
    is_frontier_cell(fresh_grid, sp_final.x, sp_final.y) and (sp_final.x != sp0.x or sp_final.y != sp0.y)
}

# 20. Sparx collision on border costs a life and records "sparx" failure cause.
expect {
    s0 = { ..init(0), px: 12, py: 0, sparx: [{ x: 13, y: 0, prev_x: 14, prev_y: 0, dir: 1 }], qix: { x: 18, y: 8, dx: 1, dy: 1 } }
    s1 = step_player_once(s0, 1, 0)
    markers = Overlay.failure_markers(s1.overlay, 999)
    s1.lives == 2 and match List.first(markers) {
        Ok(mk) => mk.cause == "sparx"
        Err(_) => Bool.False
    }
}

# 21. Sparx stepping into player during hazard tick causes death.
expect {
    s0 = { ..init(0), px: 10, py: 0, sparx: [{ x: 11, y: 0, prev_x: 12, prev_y: 0, dir: 1 }], qix: { x: 18, y: 8, dx: 1, dy: 1 } }
    s1 = advance_hazards(s0)
    s1.lives == 2 and s1.deaths == 1
}

# 22. Sparx trapped inside newly claimed area snaps to nearest frontier cell.
expect {
    g = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], fresh_grid, |acc, y| set_cell(acc, 12, y, cell_trail))
    cap = capture_territory(g, { x: 18, y: 7, dx: 1, dy: 1 })
    snapped = snap_sparx_to_frontier(cap.grid, { x: 4, y: 5, prev_x: 4, prev_y: 4, dir: 1 })
    is_frontier_cell(cap.grid, snapped.x, snapped.y)
}

# 23. Losing all 3 lives transitions phase to "lost" and locks further moves.
expect {
    s0 = { ..init(0), qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }
    d1 = play(s0, ["d", "d", "u"])
    d2 = play(d1, ["d", "d", "u"])
    d3 = play(d2, ["d", "d", "u"])
    blocked = update(d3, 1, "r")
    d3.lives == 0 and d3.deaths == 3 and d3.phase == "lost" and
        List.len(d3.overlay.attempts) == 3 and
        Str.contains(blocked.notice, "lost")
}

# 24. Over-capture bonuses trigger cleanly at >=85% (+500) and >=90% (+1000).
expect over_capture_bonus_for(74) == 0 and over_capture_bonus_for(75) == 0 and
    over_capture_bonus_for(84) == 0 and over_capture_bonus_for(85) == 500 and
    over_capture_bonus_for(89) == 500 and over_capture_bonus_for(90) == 1000 and
    over_capture_bonus_for(99) == 1000

# 25. Clearing stage 1 at >=75% advances to stage 2 with escalated hazards.
expect {
    # Claim x=1..17 (17*12 = 204 interior cells = 77%) via wall at x=18.
    s0 = { ..init(0), qix: { x: 20, y: 6, dx: 1, dy: 1 }, sparx: [] }
    g1 = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], s0.grid, |acc, y| set_cell(acc, 18, y, cell_trail))
    s1 = apply_capture_and_progress({ ..s0, px: 18, py: 12, drawing: Bool.True }, g1, 18, 13)
    s1.stage == 2 and s1.phase == "in_progress" and List.len(s1.sparx) == 2 and
        s1.score >= 2000 and List.len(s1.overlay.attempts) == 1
}

# 26. Over-capture >=90% awards +1000 over_bonus on stage clear.
expect {
    # Claim x=1..20 (20*12 = 240/264 = 90%) via wall at x=20.
    s0 = { ..init(0), qix: { x: 21, y: 6, dx: 1, dy: 1 }, sparx: [] }
    g1 = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], s0.grid, |acc, y| set_cell(acc, 20, y, cell_trail))
    s1 = apply_capture_and_progress({ ..s0, px: 20, py: 12, drawing: Bool.True }, g1, 20, 13)
    s1.stage == 2 and s1.over_bonus == 1000
}

# 27. Escalating stage config strictly grows Qix speed and Sparx count across stages 1..5.
expect {
    c1 = stage_config(1)
    c2 = stage_config(2)
    c3 = stage_config(3)
    c4 = stage_config(4)
    c5 = stage_config(5)
    c1.qix_speed <= c2.qix_speed and c2.qix_speed <= c3.qix_speed and
        c3.qix_speed <= c4.qix_speed and c4.qix_speed <= c5.qix_speed and
        c5.qix_speed > c1.qix_speed and
        c1.sparx_count <= c2.sparx_count and c2.sparx_count <= c3.sparx_count and
        c3.sparx_count <= c4.sparx_count and c4.sparx_count <= c5.sparx_count and
        c5.sparx_count == 4
}

# 28. Completing stage 5 at >=75% sets phase to "won" with victory notice.
expect {
    s0 = { ..init(0), stage: 5, qix: { x: 21, y: 6, dx: 1, dy: 1 }, sparx: [] }
    g1 = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], s0.grid, |acc, y| set_cell(acc, 19, y, cell_trail))
    s1 = apply_capture_and_progress({ ..s0, px: 19, py: 12, drawing: Bool.True }, g1, 19, 13)
    s1.stage == 1 and s1.cycle == 1 and s1.phase == "in_progress" and Str.contains(s1.notice, "Entering Cycle 1")
}

# 29. Multi-replay overlay preserves prior death paths across attempts and stages.
expect {
    s0 = { ..init(0), qix: { x: 21, y: 6, dx: 1, dy: 1 }, sparx: [] }
    s1 = play(s0, ["d", "d", "u"])
    g1 = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], s1.grid, |acc, y| set_cell(acc, 18, y, cell_trail))
    s2 = apply_capture_and_progress({ ..s1, px: 18, py: 12, drawing: Bool.True }, g1, 18, 13)
    s2.stage == 2 and List.len(s2.overlay.attempts) == 2 and
        List.len(Overlay.failure_markers(s2.overlay, 999)) == 1
}

# 30. Replay view and scrub command render active ghosts mid-run and failure markers at death tick.
expect {
    s0 = { ..init(0), qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }
    s_mid = play(s0, ["d", "d", "u", "replay 1"])
    s_end = update(s_mid, 1, "replay 3")
    rv_mid = view(s_mid)
    rv_end = view(s_end)
    within_78 = List.all(Str.split_on(rv_end, "\n"), |line| List.len(Str.to_utf8(line)) <= 78)
    Str.contains(rv_mid, "REPLAY OVERLAY") and
        Str.contains(rv_mid, "active") and
        Str.contains(rv_end, "Run #1") and
        Str.contains(rv_end, "failed") and
        Str.contains(rv_end, "[trail]") and
        within_78
}

# 31. `records` JSON contains app_result completion schema and all required game keys.
expect {
    s = play(init(42), ["d", "d", "u"])
    rec = records(s)
    Str.contains(rec, "\"app_id\":\"stix-slice\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"stage\":1") and
        Str.contains(rec, "\"claimed_pct\":0") and
        Str.contains(rec, "\"score\":0") and
        Str.contains(rec, "\"lives\":2") and
        Str.contains(rec, "\"replay_overlay\":{\"schema\":\"id.replay-overlay/v1\"")
}

# 32. Canonical SS1: snapshot/restore round-trips initial and mid-game states exactly.
expect {
    s0 = init(0)
    s1 = play(init(42), ["r 2", "slow", "d 2", "wait", "fast"])
    Str.starts_with(snapshot(s0), "SS1:0:0:") and
        Str.starts_with(snapshot(s1), "SS1:42:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 33. Malformed SS1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("SS2:0:0:"), init(0)) and
        same_model(restore("SS1:01:0:"), init(0)) and
        same_model(restore("SS1:0:2:r"), init(0)) and
        same_model(restore("SS1:0:0:extra"), init(0)) and
        same_model(restore("SS1:1000000:0:"), init(0))
}

# 34. stdio_program toggles JSON records on "records" and restores view on next command.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS")
}

# 35. All views are escape-free (0x1B-free), <= 78 cols per line, and layout matches view.
expect {
    s_main = init(0)
    s_help = update(s_main, 1, "help")
    s_leg = update(s_main, 1, "legend")
    s_rep = update(s_main, 1, "replay")
    all_views = [view(s_main), view(s_help), view(s_leg), view(s_rep)]
    no_esc = List.all(all_views, |v| !List.any(Str.to_utf8(v), |b| b == 27))
    within_78 = List.all(all_views, |v| List.all(Str.split_on(v, "\n"), |line| List.len(Str.to_utf8(line)) <= 78))
    no_esc and within_78 and layout(s_main, 80, 24) == view(s_main) and Str.starts_with(wants(s_main), "{")
}

# 36. Slow draw is a real tradeoff: while drawing, hazards advance twice per
#     step in Slow mode and once in Fast mode (Sparx position proves it).
expect {
    s0 = init(0)
    drawing_fast = { ..s0, drawing: Bool.True, draw_mode: Fast }
    drawing_slow = { ..s0, drawing: Bool.True, draw_mode: Slow }
    idle_slow = { ..s0, drawing: Bool.False, draw_mode: Slow }
    fast1 = advance_hazards(drawing_fast)
    slow1 = advance_hazards(drawing_slow)
    slow2 = advance_hazards(advance_hazards(drawing_fast))
    idle1 = advance_hazards(idle_slow)
    # Slow-while-drawing equals two Fast hazard steps; idle Slow is one step.
    slow1.sparx == slow2.sparx and slow1.qix == slow2.qix and
        idle1.sparx == fast1.sparx
}

# Lane SW: next-after-end, arrow moves, danger/button row in view.
# (Lane XW: next now escalates the cycle instead of a plain fresh seed,
# and the declared controls are verbatim Buttons: rows.)
expect {
    nxt = update({ ..init(0), phase: "won" }, 1, "next")
    nxt.seed == 1 and nxt.cycle == 1 and nxt.stage == 1 and
        List.len(nxt.sparx) == 2 and target_pct_for_cycle(nxt.cycle) == 80
}
expect {
    nxt = update({ ..init(3), phase: "lost", cycle: 2 }, 1, "next")
    nxt.seed == 4 and nxt.cycle == 1 and nxt.phase == "in_progress"
}
expect update(init(0), 1, "next").phase == "in_progress"
expect update(init(0), 1, "^").py == update(init(0), 1, "u").py
expect Str.contains(view({ ..init(0), phase: "won" }), "Buttons: next | reset | records") and
    !Str.contains(view({ ..init(0), phase: "won" }), "loop 0") and
    Str.contains(view({ ..init(0), phase: "won", cycle: 2 }), "Buttons: next | reset | loop 0") and
    Str.contains(view({ ..init(0), drawing: Bool.True }), "DANGER: fuse line exposed")

# Lane VL: draw-mode lock, repeat-stop, pause, hint, grade, extra life, danger.
expect {
    s0 = { ..init(0), qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }
    locked_fast = play(s0, ["d", "slow"])
    locked_slow = play(s0, ["slow", "d", "fast"])
    locked_fast.draw_mode == Fast and Str.contains(locked_fast.notice, "locked") and
        locked_slow.draw_mode == Slow
}
expect {
    # Overshooting a capture stops there: notice stays the capture, and the
    # spare steps do not blindly launch a second slice or hit the wall.
    s0 = { ..init(0), qix: { x: 19, y: 6, dx: 1, dy: 1 }, sparx: [] }
    s1 = play(s0, ["r 2", "d 20"])
    s1.py == 13 and !s1.drawing and s1.claimed_interior > 0 and
        Str.contains(s1.notice, "Captured")
}
expect {
    s0 = { ..init(0), qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }
    frozen = play(s0, ["pause", "d", "wait"])
    resumed = play(frozen, ["resume", "d"])
    frozen.paused and frozen.px == 12 and frozen.py == 0 and frozen.tick == 0 and
        Str.contains(view(frozen), "PAUSED") and
        !resumed.paused and resumed.py == 1 and resumed.drawing and
        restore(snapshot(frozen)).paused
}
expect {
    s0 = { ..init(0), qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }
    border_hint = update(s0, 1, "hint")
    drawing_hint = play(s0, ["d", "hint"])
    Str.contains(border_hint.notice, "Hint: slice d") and
        Str.contains(drawing_hint.notice, "Hint: step u onto # to capture ~1 cells") and
        drawing_hint.tick == 1
}
expect grade_for_phase("won", 20000, 5) == "S" and grade_for_phase("won", 9000, 5) == "B" and
    grade_for_phase("lost", 100, 1) == "F" and grade_for_phase("lost", 7000, 4) == "C" and
    grade_for_phase("in_progress", 20000, 5) == "-" and
    Str.contains(records({ ..init(0), phase: "won", score: 20000 }), "\"grade\":\"S\"") and
    Str.contains(records(update(init(0), 1, "pause")), "\"paused\":true")
expect {
    # Stage clear grants +1 life, capped at 5.
    s0 = { ..init(0), qix: { x: 20, y: 6, dx: 1, dy: 1 }, sparx: [] }
    g1 = List.fold([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], s0.grid, |acc, y| set_cell(acc, 18, y, cell_trail))
    s1 = apply_capture_and_progress({ ..s0, px: 18, py: 12, drawing: Bool.True }, g1, 18, 13)
    s2 = apply_capture_and_progress({ ..s0, lives: 5, px: 18, py: 12, drawing: Bool.True }, g1, 18, 13)
    s1.stage == 2 and s1.lives == 4 and Str.contains(s1.notice, "+1 life") and s2.lives == 5
}
expect {
    # Proximity danger names the Qix distance to the fuse; buttons expose
    # Hint/Pause for default-controls.
    s0 = { ..init(0), px: 12, py: 2, drawing: Bool.True, trail_len: 2, sparx: [], qix: { x: 13, y: 2, dx: 1, dy: 1 }, grid: set_cell(set_cell(fresh_grid, 12, 1, cell_trail), 12, 2, cell_trail) }
    Str.contains(view(s0), "DANGER: Qix 1 from your fuse") and
        Str.contains(view(init(0)), "Buttons: u | d | l | r | fast | slow | draw | hint") and
        Str.contains(view(init(0)), "Buttons: pause | wait | quit | reset | replay | legend | help") and
        cells_needed_for_target(init(0)) == 198
}

# Lane XW: win played to completion through update commands, all five
# stages, then next escalates and reset retries the same setup.
expect {
    cut = ["r 6", "d 13"]
    s1 = play(box_qix_model(init(0)), cut)
    s2 = play(box_qix_model(s1), cut)
    s3 = play(box_qix_model(s2), cut)
    s4 = play(box_qix_model(s3), cut)
    s5 = play(box_qix_model(s4), cut)
    _nxt = update(s5, 1, "next")
    rst = update(s5, 1, "reset")
    # Per stage: 255 newly claimed * 10 fast pts + stage*500 + 1000
    # over-90 bonus (99% claimed), so s1 = 2550+500+1000 and the five
    # stages total 5*2550 + (500+1000+1500+2000+2500) + 5*1000.
    s1.stage == 2 and s1.lives == 4 and s1.score == 4050 and
        s3.stage == 4 and s4.stage == 5 and
        s5.phase == "in_progress" and s5.stage == 1 and s5.cycle == 1 and s5.lives == 5 and
        s5.score == 25250 and
        Str.contains(s5.notice, "Entering Cycle 1") and
        Str.contains(view(s5), "GOAL:") and Str.contains(view(s5), "DANGER:") and
        Str.contains(view(s5), "SCORE: 25250") and
        rst.seed == 0 and rst.stage == 1 and rst.phase == "in_progress"
}

# Lane XW: lose played to completion through update commands.
expect {
    s0 = { ..init(0), qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }
    lost = play(s0, ["d", "d", "u", "d", "d", "u", "d", "d", "u"])
    blocked = update(lost, 1, "r")
    nxt = update(lost, 1, "next")
    lost.phase == "lost" and lost.lives == 0 and lost.deaths == 3 and
        Str.contains(lost.notice, "Game over") and
        Str.contains(records(lost), "\"grade\":\"F\"") and
        Str.contains(blocked.notice, "lost") and blocked.px == lost.px and
        nxt.seed == 1 and nxt.cycle == 0 and nxt.phase == "in_progress" and
        Str.contains(view(lost), "Buttons: next | reset | records") and
        Str.contains(view(lost), "next eases")
}

# Lane XW: every Buttons label, typed verbatim, works in its state, and
# dead buttons are omitted per state.
expect {
    idle = init(0)
    idle_labels = ["u", "d", "l", "r", "fast", "slow", "draw", "hint", "records", "pause", "wait", "quit", "reset", "replay", "legend", "help"]
    paused = update(idle, 1, "pause")
    paused_labels = ["resume", "hint", "quit", "reset", "records", "legend", "help"]
    drawing = play({ ..idle, qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }, ["d"])
    drawing_labels = ["u", "d", "l", "r", "hint", "pause", "wait", "quit", "reset", "replay", "records", "legend", "help"]
    won = { ..idle, phase: "won" }
    won_labels = ["next", "reset", "records", "replay", "legend", "help"]
    works = |m, labels| List.all(labels, |label| {
        r = update(m, 1, label)
        r.notice != "" and !Str.contains(r.notice, "unknown command")
    })
    works(idle, idle_labels) and works(paused, paused_labels) and
        works(drawing, drawing_labels) and works(won, won_labels) and
        Str.contains(view(paused), "Buttons: resume | hint | quit | reset | records | legend | help") and
        !Str.contains(view(paused), "Buttons: u |") and
        !Str.contains(view(drawing), "| fast |") and
        !Str.contains(view(won), "Buttons: u |")
}

# Lane XW: case-insensitive aliases canonicalise in the snapshot tape,
# and the canonical tape restores exactly.
expect {
    s1 = play(init(0), ["UP", "North", "^", "H"])
    s2 = play(s1, ["P", "Resume"])
    s3 = play(init(0), ["DRAW"])
    s4 = play(init(0), ["r 02"])
    s1.command_log == ["u", "u", "u", "hint"] and s1.hints_used == 1 and s1.debt == 100 and
        s2.command_log == ["u", "u", "u", "hint", "pause", "resume"] and
        !s2.paused and same_model(restore(snapshot(s2)), s2) and
        s3.draw_mode == Slow and s3.command_log == ["slow"] and
        s4.px == 14 and s4.command_log == ["r 2"] and
        same_model(restore(snapshot(s4)), s4)
}

# Lane XW: no silent input - empty, unknown, wrong arity, bad counts and
# ranges all refuse with a notice and change nothing.
expect {
    s0 = play(init(0), ["r 2", "help"])
    refusals = [
        "", "bogus", "u;reset", "u 0", "u 31", "u 2 extra", "hint extra",
        "seed", "seed x", "next extra", "reset extra", "fast bogus",
        "slow u 99", "wait 0", "wait 31", "loop 9", "loop x",
        "pause extra", "records extra", "replay x", "draw extra",
        "quit extra", "debt 0 0 0", "debt 9999 0 0", "forfeit extra",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ]
    s0.px == 14 and s0.tick == 2 and
        List.all(refusals, |cmd| {
            r = update(s0, 1, cmd)
            r.px == 14 and r.py == 0 and r.tick == 2 and r.score == 0 and
                r.debt == 0 and r.hints_used == 0 and r.quits == 0 and
                r.inspect == "help" and r.draw_mode == Fast and
                Str.starts_with(r.notice, "ERROR:") and r.notice != s0.notice
        }) and
        same_model(restore(snapshot(update(s0, 1, "bogus"))), update(s0, 1, "bogus"))
}

# Lane XW: hint is capped and costly; pause/resume are distinct; wait
# takes a bounded count; a locked combo move names the lock.
expect {
    rich = { ..init(0), score: 1000, qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }
    hinted = play(rich, ["hint", "hint", "hint", "hint", "hint", "hint"])
    waited = update(rich, 1, "wait 3")
    locked_combo = play(rich, ["d", "slow u"])
    hinted.hints_used == 5 and hinted.score == 500 and
        Str.contains(hinted.notice, "no hints left") and hinted.debt == 0 and
        Str.contains(records(hinted), "\"hints_left\":0") and
        waited.tick == 3 and Str.contains(waited.notice, "Waited 3") and
        Str.contains(update(init(0), 1, "resume").notice, "not paused") and
        !update(init(0), 1, "resume").paused and
        Str.contains(play(init(0), ["pause", "pause"]).notice, "already PAUSED") and
        play(init(0), ["p", "p"]).command_log == ["pause", "resume"] and
        Str.contains(locked_combo.notice, "Mode locked") and
        Str.contains(locked_combo.notice, "Captured") and
        locked_combo.draw_mode == Fast
}

# Lane XW: setup-preserving reset/seed/next, loop escalation, snapshot
# prefix round-trip, and the full-log bound.
expect {
    looped = update(init(0), 1, "loop 2")
    reset = play(looped, ["slow", "r 2", "reset"])
    seeded = play(init(0), ["loop 1", "slow", "seed 9"])
    nxt = update({ ..init(0), phase: "won", draw_mode: Slow }, 1, "next")
    full = { ..init(0), command_log: List.repeat("wait", 400) }
    looped.cycle == 2 and List.len(looped.sparx) == 3 and
        Str.contains(records(looped), "\"cycle\":2") and
        Str.contains(records(looped), "\"target_pct\":85") and
        same_model(restore(snapshot(looped)), looped) and
        reset.seed == 0 and reset.cycle == 2 and reset.draw_mode == Slow and
        reset.debt == 100 and reset.quits == 1 and
        reset.command_log == ["loop 2", "debt 100 0 1", "slow"] and
        same_model(restore(snapshot(reset)), reset) and
        seeded.seed == 9 and seeded.cycle == 1 and seeded.draw_mode == Slow and
        nxt.seed == 1 and nxt.cycle == 1 and nxt.draw_mode == Slow and
        nxt.command_log == ["loop 1", "slow"] and
        same_model(restore(snapshot(nxt)), nxt) and
        Str.contains(update(full, 1, "u").notice, "command log full") and
        update(full, 1, "u").px == 12 and
        List.len(update(full, 1, "reset").command_log) == 0 and
        update(full, 1, "seed 7").seed == 7
}

# Lane XW: GOAL, DANGER and Buttons lines in every non-records view,
# all within 78 cols.
expect {
    idle = init(0)
    states = [
        view(idle),
        view(update(idle, 1, "pause")),
        view(play({ ..idle, qix: { x: 20, y: 10, dx: 1, dy: 1 }, sparx: [] }, ["d"])),
        view({ ..idle, phase: "won" }),
        view(update(idle, 1, "help")),
        view(update(idle, 1, "legend")),
        view(update(idle, 1, "replay")),
    ]
    List.all(states, |v| {
        Str.contains(v, "GOAL:") and Str.contains(v, "DANGER:") and
        Str.contains(v, "SCORE:") and Str.contains(v, "GRADE:") and
            Str.contains(v, "Buttons:") and
            List.all(Str.split_on(v, "\n"), |line| List.len(Str.to_utf8(line)) <= 78)
    })
}

# Lane JC: a hint at score 0 is debt, not free; debt + hint cap survive
# reset/seed/loop and snapshot restore, and earnings repay debt first.
expect {
    hinted = update(init(0), 1, "hint")
    reset = update(hinted, 1, "reset")
    seeded = update(reset, 1, "seed 9")
    looped = update(seeded, 1, "loop 0")
    hinted2 = update(looped, 1, "hint")
    cap0 = { ..init(0), qix: { x: 18, y: 7, dx: 1, dy: 1 }, sparx: [], debt: 100 }
    g1 = set_cell(set_cell(set_cell(cap0.grid, 2, 1, cell_trail), 2, 2, cell_trail), 1, 2, cell_trail)
    repaid = apply_capture_and_progress({ ..cap0, px: 1, py: 2, drawing: Bool.True }, g1, 0, 2)
    hinted.score == 0 and hinted.debt == 100 and hinted.hints_used == 1 and
        reset.debt == 100 and reset.hints_used == 1 and
        reset.command_log == ["debt 100 1 0"] and
        same_model(restore(snapshot(reset)), reset) and
        seeded.seed == 9 and seeded.debt == 100 and seeded.hints_used == 1 and
        looped.debt == 100 and hinted2.hints_used == 2 and hinted2.debt == 200 and
        repaid.score == 0 and repaid.debt == 60 and
        Str.contains(records(hinted), "\"debt\":100")
}

# Lane JC: quit is a counted loss with debt; next eases and refills the
# hint cap but never erases debt/quits. Forfeit canonicalises to quit.
expect {
    quit = play(init(0), ["hint", "r 2", "forfeit"])
    nxt = update(quit, 1, "next")
    quit_again = update(quit, 1, "quit")
    eased = play(init(0), ["loop 2", "quit", "next"])
    quit.phase == "lost" and quit.quits == 1 and quit.debt == 200 and
        List.any(quit.command_log, |c| c == "quit") and
        Str.contains(records(quit), "\"quits\":1") and
        Str.contains(quit.notice, "counted loss") and
        nxt.seed == 1 and nxt.cycle == 0 and nxt.hints_used == 0 and
        nxt.debt == 200 and nxt.quits == 1 and
        nxt.command_log == ["debt 200 0 1"] and
        same_model(restore(snapshot(nxt)), nxt) and
        Str.starts_with(quit_again.notice, "ERROR:") and quit_again.quits == 1 and
        eased.cycle == 1 and eased.quits == 1
}

# Lane JC: win escalates / loss eases; unpaid debt caps grade at B;
# exhausted hint button is omitted; loop 0 only when it would ease.
expect {
    won_next = update({ ..init(0), phase: "won", cycle: 1 }, 1, "next")
    lost_next = update({ ..init(0), phase: "lost", cycle: 2 }, 1, "next")
    exhausted = { ..init(0), hints_used: 5 }
    won_next.cycle == 2 and lost_next.cycle == 1 and
        grade_capped("won", 20000, 5, 100) == "B" and
        grade_capped("won", 20000, 5, 0) == "S" and
        Str.contains(records({ ..init(0), phase: "won", score: 20000, debt: 100 }), "\"grade\":\"B\"") and
        !Str.contains(view(exhausted), "| hint") and
        Str.starts_with(update(exhausted, 1, "hint").notice, "ERROR:") and
        Str.contains(view({ ..init(0), phase: "lost", cycle: 2 }), "| loop 0 |") and
        !Str.contains(view({ ..init(0), phase: "lost" }), "loop 0")
}

# Lane JC: debt setup token is monotonic/capped/fresh-only (typing it
# can only worsen your state); legacy debt-free SS1 is byte-identical.
expect {
    forged = update(init(0), 1, "debt 9999 0 0")
    self_harm = update(init(0), 1, "debt 100 5 0")
    mid_game = play(init(0), ["r 2", "debt 0 0 0"])
    snapshot(init(0)) == "SS1:0:0:" and same_model(restore("SS1:0:0:"), init(0)) and
        Str.starts_with(forged.notice, "ERROR:") and forged.debt == 0 and
        self_harm.debt == 100 and self_harm.hints_used == 5 and
        Str.starts_with(update(self_harm, 1, "hint").notice, "ERROR:") and
        Str.starts_with(mid_game.notice, "ERROR:") and mid_game.px == 14 and
        same_model(restore(snapshot(self_harm)), self_harm)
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
