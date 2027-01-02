import lib.RocNum
import lib.RocText
import replay.Overlay
import primitives.Cohort

## Deterministic laser-mirror spatial deduction puzzle ("Mirror Vault").
## Eight progressive optical chambers featuring directional colored emitters,
## angled mirrors (/ and \), half-silvered beam splitters, chromatic prisms,
## color filters, solid blockers, hazard mines, and simultaneous vault receptors.
## Includes cycle-safe worklist ray-casting, step-budget & par/star scoring,
## persistent best-star history across retries, canonical versioned snapshots,
## records JSON with app_result, and id.replay-overlay/v1 multi-attempt timelines.

Dir : [North, East, South, West]

BeamColor : [Red, Cyan, Gold]

MirrorKind : [Slash, Backslash]

Cell : [
    Empty,
    Blocker,
    Emitter(Dir, BeamColor),
    Receptor(BeamColor),
    SplitSlash,
    SplitBackslash,
    Prism(BeamColor),
    Filter(BeamColor),
    Mine,
]

PlacedMirror : {
    x : U64,
    y : U64,
    kind : MirrorKind,
}

BeamCell : {
    x : U64,
    y : U64,
    horiz : Bool,
    vert : Bool,
    color : BeamColor,
}

Ray : {
    x : U64,
    y : U64,
    dir : Dir,
    color : BeamColor,
}

TraceResult : {
    beams : List(BeamCell),
    energized : List(U64),
    hit_mines : List(U64),
    cycle_detected : Bool,
    steps_traced : U64,
}

ChamberDef : {
    id : U64,
    name : Str,
    par_steps : U64,
    par_mirrors : U64,
    step_budget : U64,
    mirror_budget : U64,
    cursor_start_x : U64,
    cursor_start_y : U64,
    cells : List(Cell),
}

Model : {
    difficulty : Str,
    seed : U64,
    base_seed : U64,
    chamber_idx : U64,
    cursor_x : U64,
    cursor_y : U64,
    mirrors : List(PlacedMirror),
    steps_used : U64,
    fires : U64,
    last_trace : TraceResult,
    has_fired : Bool,
    score : U64,
    chamber_scores : List(U64),
    chamber_score : U64,
    chamber_stars : U64,
    best_score : U64,
    best_stars : List(U64),
    attempt : U64,
    phase : Str,
    over : Bool,
    current_frames : List(Overlay.Frame),
    timeline : Overlay.Timeline,
    command_log : List(Str),
    inspect : Str,
    notice : Str,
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
# Constants & Coordinate Helpers
# ---------------------------------------------------------------------------

grid_w : U64
grid_w = 9

grid_h : U64
grid_h = 7

total_chambers : U64
total_chambers = 8

seed_mod : U64
seed_mod = 1000000

max_ray_steps : U64
max_ray_steps = 512

max_command_log : U64
max_command_log = 4096

normalize_seed : U64 -> U64
normalize_seed = |raw| raw - (raw / seed_mod) * seed_mod

cell_index : U64, U64 -> U64
cell_index = |x, y| y * grid_w + x

empty_trace : TraceResult
empty_trace = {
    beams: [],
    energized: [],
    hit_mines: [],
    cycle_detected: Bool.False,
    steps_traced: 0,
}

dir_id : Dir -> U64
dir_id = |d| match d {
    North => 0
    East => 1
    South => 2
    West => 3
}

color_id : BeamColor -> U64
color_id = |c| match c {
    Red => 0
    Cyan => 1
    Gold => 2
}

color_name : BeamColor -> Str
color_name = |c| match c {
    Red => "Red"
    Cyan => "Cyan"
    Gold => "Gold"
}

color_glyph : BeamColor -> Str
color_glyph = |c| match c {
    Red => "R"
    Cyan => "C"
    Gold => "G"
}

is_horiz : Dir -> Bool
is_horiz = |d| match d {
    East | West => Bool.True
    North | South => Bool.False
}

# Reflection off `/` mirror (bottom-left to top-right).
reflect_slash : Dir -> Dir
reflect_slash = |d| match d {
    East => North
    West => South
    North => East
    South => West
}

# Reflection off `\` mirror (top-left to bottom-right).
reflect_backslash : Dir -> Dir
reflect_backslash = |d| match d {
    East => South
    West => North
    North => West
    South => East
}

step_coord : U64, U64, Dir -> Try({ x : U64, y : U64 }, [OutOfBounds])
step_coord = |x, y, d| match d {
    North => if y == 0 { Err(OutOfBounds) } else { Ok({ x, y: y - 1 }) }
    South => if y + 1 >= grid_h { Err(OutOfBounds) } else { Ok({ x, y: y + 1 }) }
    West => if x == 0 { Err(OutOfBounds) } else { Ok({ x: x - 1, y }) }
    East => if x + 1 >= grid_w { Err(OutOfBounds) } else { Ok({ x: x + 1, y }) }
}

# ---------------------------------------------------------------------------
# Seeded Symmetry & Palette Transforms (Preserves 100% Solvability)
# ---------------------------------------------------------------------------

seed_flip_x : U64 -> Bool
seed_flip_x = |seed| {
    sym = seed % 4
    sym == 1 or sym == 3
}

seed_flip_y : U64 -> Bool
seed_flip_y = |seed| {
    sym = seed % 4
    sym == 2 or sym == 3
}

seed_color_shift : U64 -> U64
seed_color_shift = |seed| (seed / 4) % 3

shift_color : BeamColor, U64 -> BeamColor
shift_color = |c, shift| {
    idx = (color_id(c) + shift) % 3
    if idx == 0 {
        Red
    } else if idx == 1 {
        Cyan
    } else {
        Gold
    }
}

transform_dir : Dir, Bool, Bool -> Dir
transform_dir = |d, fx, fy| {
    d1 = if fx {
        match d {
            East => West
            West => East
            North => North
            South => South
        }
    } else {
        d
    }
    if fy {
        match d1 {
            North => South
            South => North
            East => East
            West => West
        }
    } else {
        d1
    }
}

transform_cell : Cell, Bool, Bool, U64 -> Cell
transform_cell = |cell, fx, fy, cshift| {
    swap_diag = (fx and !fy) or (!fx and fy)
    match cell {
        Empty => Empty
        Blocker => Blocker
        Mine => Mine
        Emitter(d, c) => Emitter(transform_dir(d, fx, fy), shift_color(c, cshift))
        Receptor(c) => Receptor(shift_color(c, cshift))
        Prism(c) => Prism(shift_color(c, cshift))
        Filter(c) => Filter(shift_color(c, cshift))
        SplitSlash => if swap_diag { SplitBackslash } else { SplitSlash }
        SplitBackslash => if swap_diag { SplitSlash } else { SplitBackslash }
    }
}

# ---------------------------------------------------------------------------
# Handcrafted 8-Chamber Vault Definitions (9x7 Grid)
# ---------------------------------------------------------------------------

build_grid : List({ x : U64, y : U64, cell : Cell }) -> List(Cell)
build_grid = |entries| {
    base = List.repeat(Empty, grid_w * grid_h)
    List.fold(entries, base, |grid, e| {
        idx = cell_index(e.x, e.y)
        List.map_with_index(grid, |cur, i| if i == idx { e.cell } else { cur })
    })
}

raw_chamber : U64 -> ChamberDef
raw_chamber = |idx| {
    if idx <= 1 {
        {
            id: 1,
            name: "First Reflection",
            par_steps: 4,
            par_mirrors: 1,
            step_budget: 12,
            mirror_budget: 2,
            cursor_start_x: 4,
            cursor_start_y: 3,
            cells: build_grid([
                { x: 0, y: 3, cell: Emitter(East, Red) },
                { x: 6, y: 3, cell: Blocker },
                { x: 4, y: 1, cell: Receptor(Red) },
            ]),
        }
    } else if idx == 2 {
        {
            id: 2,
            name: "Minefield Corner",
            par_steps: 8,
            par_mirrors: 2,
            step_budget: 20,
            mirror_budget: 3,
            cursor_start_x: 3,
            cursor_start_y: 5,
            cells: build_grid([
                { x: 0, y: 5, cell: Emitter(East, Red) },
                { x: 5, y: 5, cell: Mine },
                { x: 3, y: 1, cell: Mine },
                { x: 7, y: 2, cell: Receptor(Red) },
            ]),
        }
    } else if idx == 3 {
        {
            id: 3,
            name: "Twin Vault",
            par_steps: 6,
            par_mirrors: 1,
            step_budget: 18,
            mirror_budget: 2,
            cursor_start_x: 4,
            cursor_start_y: 2,
            cells: build_grid([
                { x: 0, y: 3, cell: Emitter(East, Cyan) },
                { x: 4, y: 3, cell: SplitSlash },
                { x: 4, y: 0, cell: Blocker },
                { x: 7, y: 3, cell: Receptor(Cyan) },
                { x: 7, y: 1, cell: Receptor(Cyan) },
            ]),
        }
    } else if idx == 4 {
        {
            id: 4,
            name: "Chromatic Shift",
            par_steps: 9,
            par_mirrors: 2,
            step_budget: 22,
            mirror_budget: 3,
            cursor_start_x: 1,
            cursor_start_y: 4,
            cells: build_grid([
                { x: 1, y: 1, cell: Emitter(South, Red) },
                { x: 4, y: 1, cell: Blocker },
                { x: 4, y: 4, cell: Prism(Gold) },
                { x: 6, y: 4, cell: Blocker },
                { x: 5, y: 1, cell: Receptor(Gold) },
                { x: 1, y: 6, cell: Mine },
            ]),
        }
    } else if idx == 5 {
        {
            id: 5,
            name: "Spectral Filter",
            par_steps: 10,
            par_mirrors: 2,
            step_budget: 24,
            mirror_budget: 3,
            cursor_start_x: 3,
            cursor_start_y: 2,
            cells: build_grid([
                { x: 0, y: 4, cell: Emitter(East, Red) },
                { x: 3, y: 4, cell: SplitSlash },
                { x: 3, y: 0, cell: Mine },
                { x: 5, y: 1, cell: Prism(Cyan) },
                { x: 6, y: 1, cell: Filter(Cyan) },
                { x: 8, y: 1, cell: Receptor(Cyan) },
                { x: 6, y: 4, cell: Mine },
                { x: 5, y: 6, cell: Receptor(Red) },
            ]),
        }
    } else if idx == 6 {
        {
            id: 6,
            name: "Crossfire Mines",
            par_steps: 11,
            par_mirrors: 2,
            step_budget: 26,
            mirror_budget: 3,
            cursor_start_x: 4,
            cursor_start_y: 3,
            cells: build_grid([
                { x: 8, y: 5, cell: Emitter(West, Gold) },
                { x: 4, y: 5, cell: SplitBackslash },
                { x: 0, y: 5, cell: Mine },
                { x: 4, y: 0, cell: Mine },
                { x: 2, y: 1, cell: Receptor(Gold) },
                { x: 7, y: 2, cell: Receptor(Gold) },
            ]),
        }
    } else if idx == 7 {
        {
            id: 7,
            name: "Dual Emitters",
            par_steps: 16,
            par_mirrors: 4,
            step_budget: 30,
            mirror_budget: 5,
            cursor_start_x: 4,
            cursor_start_y: 2,
            cells: build_grid([
                { x: 0, y: 1, cell: Emitter(East, Red) },
                { x: 0, y: 5, cell: Emitter(East, Cyan) },
                { x: 8, y: 1, cell: Mine },
                { x: 8, y: 5, cell: Mine },
                { x: 7, y: 4, cell: Receptor(Red) },
                { x: 7, y: 2, cell: Receptor(Cyan) },
            ]),
        }
    } else {
        {
            id: 8,
            name: "Grand Prism Vault",
            par_steps: 18,
            par_mirrors: 3,
            step_budget: 34,
            mirror_budget: 4,
            cursor_start_x: 4,
            cursor_start_y: 3,
            cells: build_grid([
                { x: 0, y: 3, cell: Emitter(East, Red) },
                { x: 2, y: 3, cell: SplitSlash },
                { x: 2, y: 0, cell: Mine },
                { x: 3, y: 1, cell: Prism(Cyan) },
                { x: 4, y: 1, cell: Filter(Cyan) },
                { x: 7, y: 1, cell: Receptor(Cyan) },
                { x: 4, y: 3, cell: SplitBackslash },
                { x: 7, y: 3, cell: Mine },
                { x: 6, y: 2, cell: Receptor(Red) },
                { x: 4, y: 6, cell: Mine },
                { x: 5, y: 5, cell: Prism(Gold) },
                { x: 6, y: 5, cell: Filter(Gold) },
                { x: 7, y: 5, cell: Receptor(Gold) },
            ]),
        }
    }
}

chamber_for : U64, U64 -> ChamberDef
chamber_for = |seed, idx| {
    base = raw_chamber(idx)
    fx = seed_flip_x(seed)
    fy = seed_flip_y(seed)
    cshift = seed_color_shift(seed)
    if !fx and !fy and cshift == 0 {
        base
    } else {
        new_cells = List.map_with_index(base.cells, |_, dst_i| {
            dst_x = dst_i % grid_w
            dst_y = dst_i / grid_w
            src_x = if fx { grid_w - 1 - dst_x } else { dst_x }
            src_y = if fy { grid_h - 1 - dst_y } else { dst_y }
            src_cell = List.get(base.cells, cell_index(src_x, src_y)) ?? Empty
            transform_cell(src_cell, fx, fy, cshift)
        })
        cx = if fx { grid_w - 1 - base.cursor_start_x } else { base.cursor_start_x }
        cy = if fy { grid_h - 1 - base.cursor_start_y } else { base.cursor_start_y }
        {
            ..base,
            cursor_start_x: cx,
            cursor_start_y: cy,
            cells: new_cells,
        }
    }
}

cell_at : ChamberDef, U64, U64 -> Cell
cell_at = |ch, x, y| List.get(ch.cells, cell_index(x, y)) ?? Blocker

mirror_at : List(PlacedMirror), U64, U64 -> Try(MirrorKind, [None])
mirror_at = |mirrors, x, y| {
    List.fold(mirrors, Err(None), |acc, item| {
        if item.x == x and item.y == y { Ok(item.kind) } else { acc }
    })
}

receptor_indices : ChamberDef -> List(U64)
receptor_indices = |ch| {
    List.fold(List.map_with_index(ch.cells, |c, i| { cell: c, idx: i }), [], |acc, item| {
        match item.cell {
            Receptor(_) => List.append(acc, item.idx)
            _ => acc
        }
    })
}

# ---------------------------------------------------------------------------
# Cycle-Safe Ray-Casting Engine
# ---------------------------------------------------------------------------

initial_rays : ChamberDef -> List(Ray)
initial_rays = |ch| {
    indexed = List.map_with_index(ch.cells, |c, i| { cell: c, idx: i })
    List.fold(indexed, [], |acc, item| {
        match item.cell {
            Emitter(dir, color) => {
                ex = item.idx % grid_w
                ey = item.idx / grid_w
                match step_coord(ex, ey, dir) {
                    Ok(nxt) => List.append(acc, { x: nxt.x, y: nxt.y, dir, color })
                    Err(_) => acc
                }
            }
            _ => acc
        }
    })
}

ray_state_key : Ray -> U64
ray_state_key = |r| ((cell_index(r.x, r.y) * 4) + dir_id(r.dir)) * 4 + color_id(r.color)

contains_u64 : List(U64), U64 -> Bool
contains_u64 = |xs, v| List.any(xs, |x| x == v)

add_unique_u64 : List(U64), U64 -> List(U64)
add_unique_u64 = |xs, v| if contains_u64(xs, v) { xs } else { List.append(xs, v) }

record_beam_cell : List(BeamCell), U64, U64, Dir, BeamColor -> List(BeamCell)
record_beam_cell = |beams, x, y, dir, color| {
    h = is_horiz(dir)
    v = !h
    found = List.any(beams, |b| b.x == x and b.y == y)
    if found {
        List.map(beams, |b| {
            if b.x == x and b.y == y {
                { ..b, horiz: b.horiz or h, vert: b.vert or v, color }
            } else {
                b
            }
        })
    } else {
        List.append(beams, { x, y, horiz: h, vert: v, color })
    }
}

push_step : List(Ray), U64, U64, Dir, BeamColor -> List(Ray)
push_step = |queue, x, y, dir, color| {
    match step_coord(x, y, dir) {
        Ok(nxt) => List.append(queue, { x: nxt.x, y: nxt.y, dir, color })
        Err(_) => queue
    }
}

trace_loop : ChamberDef, List(PlacedMirror), List(Ray), List(U64), TraceResult, U64 -> TraceResult
trace_loop = |ch, mirrors, queue, visited, res, fuel| {
    if fuel == 0 {
        { ..res, cycle_detected: Bool.True }
    } else {
        match List.get(queue, 0) {
            Err(_) => res
            Ok(ray) => {
                rest = List.drop_first(queue, 1)
                key = ray_state_key(ray)
                if contains_u64(visited, key) {
                    trace_loop(ch, mirrors, rest, visited, { ..res, cycle_detected: Bool.True }, fuel - 1)
                } else {
                    next_visited = List.append(visited, key)
                    idx = cell_index(ray.x, ray.y)
                    cell = cell_at(ch, ray.x, ray.y)
                    base_res = { ..res, steps_traced: res.steps_traced + 1 }
                    match mirror_at(mirrors, ray.x, ray.y) {
                        Ok(Slash) => {
                            nd = reflect_slash(ray.dir)
                            nq = push_step(rest, ray.x, ray.y, nd, ray.color)
                            trace_loop(ch, mirrors, nq, next_visited, base_res, fuel - 1)
                        }
                        Ok(Backslash) => {
                            nd = reflect_backslash(ray.dir)
                            nq = push_step(rest, ray.x, ray.y, nd, ray.color)
                            trace_loop(ch, mirrors, nq, next_visited, base_res, fuel - 1)
                        }
                        Err(_) => {
                            match cell {
                                Empty => {
                                    nb = record_beam_cell(base_res.beams, ray.x, ray.y, ray.dir, ray.color)
                                    nq = push_step(rest, ray.x, ray.y, ray.dir, ray.color)
                                    trace_loop(ch, mirrors, nq, next_visited, { ..base_res, beams: nb }, fuel - 1)
                                }
                                Blocker | Emitter(_, _) => {
                                    trace_loop(ch, mirrors, rest, next_visited, base_res, fuel - 1)
                                }
                                Mine => {
                                    nm = add_unique_u64(base_res.hit_mines, idx)
                                    trace_loop(ch, mirrors, rest, next_visited, { ..base_res, hit_mines: nm }, fuel - 1)
                                }
                                Receptor(req_c) => {
                                    ne = if req_c == ray.color {
                                        add_unique_u64(base_res.energized, idx)
                                    } else {
                                        base_res.energized
                                    }
                                    trace_loop(ch, mirrors, rest, next_visited, { ..base_res, energized: ne }, fuel - 1)
                                }
                                SplitSlash => {
                                    q1 = push_step(rest, ray.x, ray.y, ray.dir, ray.color)
                                    q2 = push_step(q1, ray.x, ray.y, reflect_slash(ray.dir), ray.color)
                                    trace_loop(ch, mirrors, q2, next_visited, base_res, fuel - 1)
                                }
                                SplitBackslash => {
                                    q1 = push_step(rest, ray.x, ray.y, ray.dir, ray.color)
                                    q2 = push_step(q1, ray.x, ray.y, reflect_backslash(ray.dir), ray.color)
                                    trace_loop(ch, mirrors, q2, next_visited, base_res, fuel - 1)
                                }
                                Prism(new_c) => {
                                    nq = push_step(rest, ray.x, ray.y, ray.dir, new_c)
                                    trace_loop(ch, mirrors, nq, next_visited, base_res, fuel - 1)
                                }
                                Filter(req_c) => {
                                    nq = if req_c == ray.color {
                                        push_step(rest, ray.x, ray.y, ray.dir, ray.color)
                                    } else {
                                        rest
                                    }
                                    trace_loop(ch, mirrors, nq, next_visited, base_res, fuel - 1)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

trace_chamber : ChamberDef, List(PlacedMirror) -> TraceResult
trace_chamber = |ch, mirrors| {
    trace_loop(ch, mirrors, initial_rays(ch), [], empty_trace, max_ray_steps)
}

# ---------------------------------------------------------------------------
# Scoring, Stars, and Persistent Best History
# ---------------------------------------------------------------------------

compute_stars : ChamberDef, U64, U64 -> U64
compute_stars = |ch, steps_used, mirrors_used| {
    if steps_used <= ch.par_steps and mirrors_used <= ch.par_mirrors {
        3
    } else if steps_used <= ch.par_steps + 4 and mirrors_used <= ch.par_mirrors + 1 {
        2
    } else {
        1
    }
}

compute_chamber_score : ChamberDef, U64, U64 -> U64
compute_chamber_score = |ch, steps_used, mirrors_used| {
    base = 300 + ch.id * 100
    step_bonus = RocNum.sub_floor(ch.step_budget, steps_used) * 15
    mirror_bonus = RocNum.sub_floor(ch.mirror_budget, mirrors_used) * 50
    base + step_bonus + mirror_bonus
}

update_best_stars : List(U64), U64, U64 -> List(U64)
update_best_stars = |stars_list, chamber_idx, earned| {
    slot = RocNum.sub_floor(chamber_idx, 1)
    List.map_with_index(stars_list, |cur, i| {
        if i == slot and earned > cur { earned } else { cur }
    })
}

update_chamber_scores : List(U64), U64, U64 -> List(U64)
update_chamber_scores = |scores_list, chamber_idx, earned| {
    slot = RocNum.sub_floor(chamber_idx, 1)
    List.map_with_index(scores_list, |cur, i| {
        if i == slot and earned > cur { earned } else { cur }
    })
}

clear_chamber_slot : List(U64), U64 -> List(U64)
clear_chamber_slot = |scores_list, chamber_idx| {
    slot = RocNum.sub_floor(chamber_idx, 1)
    List.map_with_index(scores_list, |cur, i| {
        if i == slot { 0.U64 } else { cur }
    })
}

sum_u64 : List(U64) -> U64
sum_u64 = |xs| List.fold(xs, 0.U64, |acc, v| acc + v)

cleared_chamber_count : List(U64) -> U64
cleared_chamber_count = |stars_list| {
    List.fold(stars_list, 0.U64, |acc, s| if s > 0 { acc + 1 } else { acc })
}

# ---------------------------------------------------------------------------
# Initialization & Replay Overlay Helpers
# ---------------------------------------------------------------------------

make_frame : U64, U64, U64, Str -> Overlay.Frame
make_frame = |tick, x, y, state| {
    tick,
    x: U64.to_i64_wrap(x),
    y: U64.to_i64_wrap(y),
    state,
}

archive_attempt : Model, Overlay.Outcome -> Overlay.Timeline
archive_attempt = |m, outcome| {
    if List.len(m.current_frames) == 0 {
        m.timeline
    } else {
        att : Overlay.Attempt
        att = {
            attempt_id: "att-${m.attempt.to_str()}",
            player_id: "p1",
            label: "C${m.chamber_idx.to_str()} #${m.attempt.to_str()}",
            seed: m.seed,
            frames: m.current_frames,
            outcome,
        }
        Overlay.add_attempt(m.timeline, att)
    }
}

effective_timeline : Model -> Overlay.Timeline
effective_timeline = |m| {
    if List.len(m.current_frames) == 0 {
        m.timeline
    } else if m.phase == "unlocked" or m.phase == "vault_complete" {
        archive_attempt(m, Cleared)
    } else if m.phase == "mine_hit" {
        mx = match List.get(m.last_trace.hit_mines, 0) {
            Ok(idx) => idx % grid_w
            Err(_) => m.cursor_x
        }
        my = match List.get(m.last_trace.hit_mines, 0) {
            Ok(idx) => idx / grid_w
            Err(_) => m.cursor_y
        }
        archive_attempt(m, Failed({ tick: m.steps_used, x: U64.to_i64_wrap(mx), y: U64.to_i64_wrap(my), cause: "mine_hit" }))
    } else if m.phase == "budget_exhausted" {
        archive_attempt(m, Failed({ tick: m.steps_used, x: U64.to_i64_wrap(m.cursor_x), y: U64.to_i64_wrap(m.cursor_y), cause: "budget_exhausted" }))
    } else {
        archive_attempt(m, Failed({ tick: m.steps_used, x: U64.to_i64_wrap(m.cursor_x), y: U64.to_i64_wrap(m.cursor_y), cause: "in_progress" }))
    }
}

init_chamber : U64, U64, U64, List(U64), U64, List(U64), U64, Overlay.Timeline, List(Str), Str -> Model
init_chamber = |seed, base_seed, chamber_idx, chamber_scores, best_score, best_stars, attempt, timeline, command_log, notice| {
    ch = chamber_for(seed, chamber_idx)
    start_frame = make_frame(0, ch.cursor_start_x, ch.cursor_start_y, "start")
    {
        difficulty: "normal",
        seed,
        base_seed,
        chamber_idx: ch.id,
        cursor_x: ch.cursor_start_x,
        cursor_y: ch.cursor_start_y,
        mirrors: [],
        steps_used: 0,
        fires: 0,
        last_trace: empty_trace,
        has_fired: Bool.False,
        score: sum_u64(chamber_scores),
        chamber_scores,
        chamber_score: 0,
        chamber_stars: 0,
        best_score,
        best_stars,
        attempt,
        phase: "playing",
        over: Bool.False,
        current_frames: [start_frame],
        timeline,
        command_log,
        inspect: "",
        notice,
    }
}

init : U64 -> Model
init = |raw_seed| {
    seed = normalize_seed(raw_seed)
    ch = chamber_for(seed, 1)
    init_chamber(
        seed,
        seed,
        1,
        List.repeat(0.U64, total_chambers),
        0,
        List.repeat(0.U64, total_chambers),
        1,
        Overlay.empty,
        [],
        "Chamber 1: ${ch.name}. Place mirrors (/ or \\) and [fire] to energize all receptors.",
    )
}

stdio_init : U64 -> Model
stdio_init = |raw_seed| init(raw_seed)

# ---------------------------------------------------------------------------
# Command Execution & Game Rules
# ---------------------------------------------------------------------------

log_cmd : Model, Str -> List(Str)
log_cmd = |m, cmd| List.append(m.command_log, cmd)

can_log : Model -> Bool
can_log = |m| List.len(m.command_log) < max_command_log

error_notice : Model, Str -> Model
error_notice = |m, msg| { ..m, notice: "ERROR: ${msg}" }

check_budget_after_step : Model, ChamberDef -> Model
check_budget_after_step = |m, ch| {
    if m.phase == "playing" and m.steps_used >= ch.step_budget {
        fail_frame = make_frame(m.steps_used, m.cursor_x, m.cursor_y, "budget_exhausted")
        {
            ..m,
            phase: "budget_exhausted",
            over: Bool.True,
            current_frames: List.append(m.current_frames, fail_frame),
            notice: "Step budget exhausted (${m.steps_used.to_str()}/${ch.step_budget.to_str()}). Press [reset] to retry.",
        }
    } else {
        m
    }
}

do_move : Model, Dir, Str -> Model
do_move = |m, dir, canonical| {
    if m.phase != "playing" {
        error_notice(m, "cannot move in phase ${m.phase}; use [next] or [reset].")
    } else if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        ch = chamber_for(m.seed, m.chamber_idx)
        match step_coord(m.cursor_x, m.cursor_y, dir) {
            Err(_) => error_notice(m, "cursor at vault wall.")
            Ok(nxt) => {
                steps = m.steps_used + 1
                frame = make_frame(steps, nxt.x, nxt.y, "move")
                moved = {
                    ..m,
                    cursor_x: nxt.x,
                    cursor_y: nxt.y,
                    steps_used: steps,
                    current_frames: List.append(m.current_frames, frame),
                    command_log: log_cmd(m, canonical),
                    inspect: "",
                    notice: "Moved cursor to (${nxt.x.to_str()},${nxt.y.to_str()}). Step ${steps.to_str()}/${ch.step_budget.to_str()}.",
                }
                check_budget_after_step(moved, ch)
            }
        }
    }
}

do_place : Model, MirrorKind, Str -> Model
do_place = |m, kind, canonical| {
    if m.phase != "playing" {
        error_notice(m, "cannot place mirror in phase ${m.phase}.")
    } else if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        ch = chamber_for(m.seed, m.chamber_idx)
        cell = cell_at(ch, m.cursor_x, m.cursor_y)
        if cell != Empty {
            error_notice(m, "cell (${m.cursor_x.to_str()},${m.cursor_y.to_str()}) is occupied by fixture.")
        } else {
            match mirror_at(m.mirrors, m.cursor_x, m.cursor_y) {
                Ok(_) => error_notice(m, "mirror already here; use [rot] or [take].")
                Err(_) => {
                    if List.len(m.mirrors) >= ch.mirror_budget {
                        error_notice(m, "mirror inventory empty (${ch.mirror_budget.to_str()}/${ch.mirror_budget.to_str()} placed).")
                    } else {
                        steps = m.steps_used + 1
                        new_mirrors = List.append(m.mirrors, { x: m.cursor_x, y: m.cursor_y, kind })
                        sym = match kind {
                            Slash => "/"
                            Backslash => "\\"
                        }
                        frame = make_frame(steps, m.cursor_x, m.cursor_y, "place")
                        placed = {
                            ..m,
                            mirrors: new_mirrors,
                            steps_used: steps,
                            current_frames: List.append(m.current_frames, frame),
                            command_log: log_cmd(m, canonical),
                            inspect: "",
                            notice: "Placed '${sym}' at (${m.cursor_x.to_str()},${m.cursor_y.to_str()}). Mirrors ${List.len(new_mirrors).to_str()}/${ch.mirror_budget.to_str()}.",
                        }
                        check_budget_after_step(placed, ch)
                    }
                }
            }
        }
    }
}

do_rotate : Model -> Model
do_rotate = |m| {
    if m.phase != "playing" {
        error_notice(m, "cannot rotate mirror in phase ${m.phase}.")
    } else if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        ch = chamber_for(m.seed, m.chamber_idx)
        match mirror_at(m.mirrors, m.cursor_x, m.cursor_y) {
            Err(_) => error_notice(m, "no placed mirror at (${m.cursor_x.to_str()},${m.cursor_y.to_str()}).")
            Ok(cur) => {
                nxt_kind = match cur {
                    Slash => Backslash
                    Backslash => Slash
                }
                new_mirrors = List.map(m.mirrors, |item| {
                    if item.x == m.cursor_x and item.y == m.cursor_y {
                        { ..item, kind: nxt_kind }
                    } else {
                        item
                    }
                })
                steps = m.steps_used + 1
                sym = match nxt_kind {
                    Slash => "/"
                    Backslash => "\\"
                }
                frame = make_frame(steps, m.cursor_x, m.cursor_y, "rotate")
                rotated = {
                    ..m,
                    mirrors: new_mirrors,
                    steps_used: steps,
                    current_frames: List.append(m.current_frames, frame),
                    command_log: log_cmd(m, "rotate"),
                    inspect: "",
                    notice: "Rotated mirror at (${m.cursor_x.to_str()},${m.cursor_y.to_str()}) to '${sym}'.",
                }
                check_budget_after_step(rotated, ch)
            }
        }
    }
}

do_pickup : Model -> Model
do_pickup = |m| {
    if m.phase != "playing" {
        error_notice(m, "cannot pick up mirror in phase ${m.phase}.")
    } else if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        ch = chamber_for(m.seed, m.chamber_idx)
        match mirror_at(m.mirrors, m.cursor_x, m.cursor_y) {
            Err(_) => error_notice(m, "no placed mirror at (${m.cursor_x.to_str()},${m.cursor_y.to_str()}).")
            Ok(_) => {
                new_mirrors = List.keep_if(m.mirrors, |item| !(item.x == m.cursor_x and item.y == m.cursor_y))
                steps = m.steps_used + 1
                frame = make_frame(steps, m.cursor_x, m.cursor_y, "pickup")
                picked = {
                    ..m,
                    mirrors: new_mirrors,
                    steps_used: steps,
                    current_frames: List.append(m.current_frames, frame),
                    command_log: log_cmd(m, "pickup"),
                    inspect: "",
                    notice: "Picked up mirror at (${m.cursor_x.to_str()},${m.cursor_y.to_str()}). Mirrors ${List.len(new_mirrors).to_str()}/${ch.mirror_budget.to_str()}.",
                }
                check_budget_after_step(picked, ch)
            }
        }
    }
}

do_fire : Model -> Model
do_fire = |m| {
    if m.phase != "playing" {
        error_notice(m, "cannot fire in phase ${m.phase}; use [next] or [reset].")
    } else if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        ch = chamber_for(m.seed, m.chamber_idx)
        steps = m.steps_used + 1
        tr = trace_chamber(ch, m.mirrors)
        receptors = receptor_indices(ch)
        all_lit = List.len(receptors) > 0 and List.all(receptors, |r_idx| contains_u64(tr.energized, r_idx))
        hit_mine = List.len(tr.hit_mines) > 0
        cycle_note = if tr.cycle_detected { " [cycle damped]" } else { "" }
        if hit_mine {
            mine_idx = List.get(tr.hit_mines, 0) ?? 0
            mx = mine_idx % grid_w
            my = mine_idx / grid_w
            frame = make_frame(steps, mx, my, "mine_hit")
            {
                ..m,
                steps_used: steps,
                fires: m.fires + 1,
                last_trace: tr,
                has_fired: Bool.True,
                phase: "mine_hit",
                over: Bool.True,
                current_frames: List.append(m.current_frames, frame),
                command_log: log_cmd(m, "fire"),
                inspect: "",
                notice: "ALARM! Beam detonated mine at (${mx.to_str()},${my.to_str()})${cycle_note}. Press [reset] to retry.",
            }
        } else if all_lit {
            used_mirrors = List.len(m.mirrors)
            stars = compute_stars(ch, steps, used_mirrors)
            c_score = compute_chamber_score(ch, steps, used_mirrors)
            next_chamber_scores = update_chamber_scores(m.chamber_scores, m.chamber_idx, c_score)
            new_score = sum_u64(next_chamber_scores)
            score_gain = RocNum.sub_floor(new_score, m.score)
            new_best_score = if new_score > m.best_score { new_score } else { m.best_score }
            new_best_stars = update_best_stars(m.best_stars, m.chamber_idx, stars)
            is_final = m.chamber_idx >= total_chambers
            next_phase = if is_final { "vault_complete" } else { "unlocked" }
            frame = make_frame(steps, m.cursor_x, m.cursor_y, "unlocked")
            tail = if is_final {
                "ALL 8 CHAMBERS CLEARED! Total ${new_score.to_str()} pts."
            } else {
                "Press [next] for Chamber ${(m.chamber_idx + 1).to_str()}."
            }
            {
                ..m,
                steps_used: steps,
                fires: m.fires + 1,
                last_trace: tr,
                has_fired: Bool.True,
                score: new_score,
                chamber_scores: next_chamber_scores,
                chamber_score: c_score,
                chamber_stars: stars,
                best_score: new_best_score,
                best_stars: new_best_stars,
                phase: next_phase,
                over: is_final,
                current_frames: List.append(m.current_frames, frame),
                command_log: log_cmd(m, "fire"),
                inspect: "",
                notice: "VAULT UNLOCKED! ${stars.to_str()}* (+${score_gain.to_str()} pts)${cycle_note}. ${tail}",
            }
        } else {
            frame = make_frame(steps, m.cursor_x, m.cursor_y, "fire")
            fired = {
                ..m,
                steps_used: steps,
                fires: m.fires + 1,
                last_trace: tr,
                has_fired: Bool.True,
                current_frames: List.append(m.current_frames, frame),
                command_log: log_cmd(m, "fire"),
                inspect: "",
                notice: "Fired: ${List.len(tr.energized).to_str()}/${List.len(receptors).to_str()} receptors lit${cycle_note}. Adjust mirrors.",
            }
            check_budget_after_step(fired, ch)
        }
    }
}

do_reset : Model -> Model
do_reset = |m| {
    if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        outcome = if m.phase == "unlocked" or m.phase == "vault_complete" {
            Cleared
        } else if m.phase == "mine_hit" {
            mine_idx = List.get(m.last_trace.hit_mines, 0) ?? 0
            Failed({ tick: m.steps_used, x: U64.to_i64_wrap(mine_idx % grid_w), y: U64.to_i64_wrap(mine_idx / grid_w), cause: "mine_hit" })
        } else if m.phase == "budget_exhausted" {
            Failed({ tick: m.steps_used, x: U64.to_i64_wrap(m.cursor_x), y: U64.to_i64_wrap(m.cursor_y), cause: "budget_exhausted" })
        } else {
            Failed({ tick: m.steps_used, x: U64.to_i64_wrap(m.cursor_x), y: U64.to_i64_wrap(m.cursor_y), cause: "reset" })
        }
        tl = archive_attempt(m, outcome)
        ch = chamber_for(m.seed, m.chamber_idx)
        init_chamber(
            m.seed,
            m.base_seed,
            m.chamber_idx,
            clear_chamber_slot(m.chamber_scores, m.chamber_idx),
            m.best_score,
            m.best_stars,
            m.attempt + 1,
            tl,
            log_cmd(m, "reset"),
            "Reset Chamber ${ch.id.to_str()}: ${ch.name} (attempt #${(m.attempt + 1).to_str()}).",
        )
    }
}

do_next : Model -> Model
do_next = |m| {
    if m.phase != "unlocked" {
        error_notice(m, "unlock current chamber before advancing with [next].")
    } else if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        tl = archive_attempt(m, Cleared)
        nxt_idx = m.chamber_idx + 1
        ch = chamber_for(m.seed, nxt_idx)
        init_chamber(
            m.seed,
            m.base_seed,
            nxt_idx,
            m.chamber_scores,
            m.best_score,
            m.best_stars,
            m.attempt + 1,
            tl,
            log_cmd(m, "next"),
            "Chamber ${ch.id.to_str()}: ${ch.name}. Par ${ch.par_steps.to_str()} steps, ${ch.par_mirrors.to_str()} mirrors.",
        )
    }
}

do_chamber : Model, U64 -> Model
do_chamber = |m, target_idx| {
    if target_idx < 1 or target_idx > total_chambers {
        error_notice(m, "chamber must be 1..${total_chambers.to_str()}.")
    } else if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        outcome = if m.phase == "unlocked" or m.phase == "vault_complete" {
            Cleared
        } else {
            Failed({ tick: m.steps_used, x: U64.to_i64_wrap(m.cursor_x), y: U64.to_i64_wrap(m.cursor_y), cause: "switched" })
        }
        tl = archive_attempt(m, outcome)
        ch = chamber_for(m.seed, target_idx)
        init_chamber(
            m.seed,
            m.base_seed,
            target_idx,
            m.chamber_scores,
            m.best_score,
            m.best_stars,
            m.attempt + 1,
            tl,
            log_cmd(m, "chamber ${target_idx.to_str()}"),
            "Switched to Chamber ${ch.id.to_str()}: ${ch.name}.",
        )
    }
}

do_seed : Model, U64 -> Model
do_seed = |m, raw_seed| {
    if !can_log(m) {
        error_notice(m, "command log full.")
    } else {
        new_seed = normalize_seed(raw_seed)
        outcome = if m.phase == "unlocked" or m.phase == "vault_complete" {
            Cleared
        } else {
            Failed({ tick: m.steps_used, x: U64.to_i64_wrap(m.cursor_x), y: U64.to_i64_wrap(m.cursor_y), cause: "reseeded" })
        }
        tl = archive_attempt(m, outcome)
        ch = chamber_for(new_seed, 1)
        init_chamber(
            new_seed,
            m.base_seed,
            1,
            List.repeat(0.U64, total_chambers),
            m.best_score,
            m.best_stars,
            m.attempt + 1,
            tl,
            log_cmd(m, "seed ${new_seed.to_str()}"),
            "Seed ${new_seed.to_str()} loaded. Chamber 1: ${ch.name}.",
        )
    }
}

toggle_inspect : Model, Str -> Model
toggle_inspect = |m, panel| {
    if m.inspect == panel {
        { ..m, inspect: "", notice: "Returned to Chamber ${m.chamber_idx.to_str()}." }
    } else {
        { ..m, inspect: panel, notice: "Viewing ${panel}." }
    }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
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
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _player_id, raw_input| {
    trimmed = Str.trim(raw_input)
    if trimmed == "" {
        error_notice(m, "empty command; try [help].")
    } else {
        parts = Str.split_on(trimmed, " ")
        match parts {
            ["up"] | ["w"] | ["k"] => do_move(m, North, "up")
            ["down"] | ["s"] | ["j"] => do_move(m, South, "down")
            ["left"] | ["a"] | ["h"] => do_move(m, West, "left")
            ["right"] | ["d"] | ["l"] => do_move(m, East, "right")
            ["slash"] | ["/"] | ["place", "/"] => do_place(m, Slash, "slash")
            ["backslash"] | ["\\"] | ["place", "\\"] => do_place(m, Backslash, "backslash")
            ["rotate"] | ["rot"] | ["flip"] => do_rotate(m)
            ["pickup"] | ["take"] | ["clear"] | ["rm"] => do_pickup(m)
            ["fire"] | ["shoot"] | ["test"] | ["space"] | ["enter"] => do_fire(m)
            ["next"] | ["n"] => do_next(m)
            ["reset"] | ["retry"] | ["restart"] | ["r"] => do_reset(m)
            ["chamber", arg] => {
                match parse_canonical_u64(arg) {
                    Ok(n) => do_chamber(m, n)
                    Err(_) => error_notice(m, "invalid chamber '${arg}'.")
                }
            }
            ["seed", arg] => {
                match parse_canonical_u64(arg) {
                    Ok(n) => do_seed(m, n)
                    Err(_) => error_notice(m, "invalid seed '${arg}'.")
                }
            }
            ["help"] | ["?"] => toggle_inspect(m, "help")
            ["legend"] => toggle_inspect(m, "legend")
            ["trace"] | ["replay"] => toggle_inspect(m, "trace")
            ["records"] => toggle_inspect(m, "records")
            ["back"] | ["board"] | ["look"] | ["close"] => {
                { ..m, inspect: "", notice: "Chamber ${m.chamber_idx.to_str()}." }
            }
            _ => error_notice(m, "unknown command '${trimmed}'; try [help].")
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, input| update(m, 1, input)

# ---------------------------------------------------------------------------
# Escape-Free ASCII View & Layout (<= 78 columns)
# ---------------------------------------------------------------------------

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

beam_glyph_at : List(BeamCell), U64, U64 -> Str
beam_glyph_at = |beams, x, y| {
    List.fold(beams, ".", |acc, b| {
        if b.x == x and b.y == y {
            if b.horiz and b.vert {
                "+"
            } else if b.horiz {
                "-"
            } else {
                "|"
            }
        } else {
            acc
        }
    })
}

cell_glyph : Model, ChamberDef, U64, U64 -> Str
cell_glyph = |m, ch, x, y| {
    idx = cell_index(x, y)
    match mirror_at(m.mirrors, x, y) {
        Ok(Slash) => "/"
        Ok(Backslash) => "\\"
        Err(_) => {
            match cell_at(ch, x, y) {
                Empty => if m.has_fired { beam_glyph_at(m.last_trace.beams, x, y) } else { "." }
                Blocker => "#"
                Emitter(North, _) => "^"
                Emitter(East, _) => ">"
                Emitter(South, _) => "v"
                Emitter(West, _) => "<"
                Receptor(c) => if contains_u64(m.last_trace.energized, idx) { "*" } else { color_glyph(c) }
                SplitSlash => "%"
                SplitBackslash => "$"
                Prism(_) => "P"
                Filter(_) => "F"
                Mine => if contains_u64(m.last_trace.hit_mines, idx) { "X" } else { "!" }
            }
        }
    }
}

render_row : Model, ChamberDef, U64 -> Str
render_row = |m, ch, y| {
    cells = List.map_with_index(List.repeat(0.U64, grid_w), |_, x| {
        g = cell_glyph(m, ch, x, y)
        if x == m.cursor_x and y == m.cursor_y {
            "[${g}]"
        } else {
            " ${g} "
        }
    })
    "|${Str.join_with(cells, "")}|"
}

cursor_cell_desc : Model, ChamberDef -> Str
cursor_cell_desc = |m, ch| {
    match mirror_at(m.mirrors, m.cursor_x, m.cursor_y) {
        Ok(Slash) => "Mirror '/'"
        Ok(Backslash) => "Mirror '\\'"
        Err(_) => match cell_at(ch, m.cursor_x, m.cursor_y) {
            Empty => "Empty floor"
            Blocker => "Wall blocker"
            Emitter(d, c) => {
                ds = match d {
                    North => "N"
                    East => "E"
                    South => "S"
                    West => "W"
                }
                "${color_name(c)} Emitter (${ds})"
            }
            Receptor(c) => "${color_name(c)} Receptor"
            SplitSlash => "Half-mirror '/' splitter"
            SplitBackslash => "Half-mirror '\\' splitter"
            Prism(c) => "Prism -> ${color_name(c)}"
            Filter(c) => "${color_name(c)} Filter"
            Mine => "HAZARD MINE!"
        }
    }
}

buttons_line : Model -> Str
buttons_line = |m| {
    if m.inspect != "" {
        "Buttons: [back] [legend] [trace] [records] [help]"
    } else if m.phase == "unlocked" {
        "Buttons: [next] [reset] [trace] [records] [legend] [help]"
    } else if m.over {
        "Buttons: [reset] [trace] [records] [legend] [help]"
    } else {
        "Buttons: [up] [down] [left] [right] [/] [\\] [rot] [take] [fire] [reset] [help]"
    }
}

header_line : Model, ChamberDef -> Str
header_line = |m, ch| {
    total_s = sum_u64(m.best_stars)
    clip_78("=== MIRROR VAULT === C${ch.id.to_str()}/${total_chambers.to_str()} ${ch.name} | Seed ${m.seed.to_str()} | Stars ${total_s.to_str()}/24")
}

view_main : Model -> Str
view_main = |m| {
    ch = chamber_for(m.seed, m.chamber_idx)
    receptors = receptor_indices(ch)
    lit = List.len(m.last_trace.energized)
    rem_mirrors = RocNum.sub_floor(ch.mirror_budget, List.len(m.mirrors))
    border = "+---------------------------+"
    side = [
        "Steps: ${m.steps_used.to_str()}/${ch.step_budget.to_str()} (Par ${ch.par_steps.to_str()})",
        "Mirrors: ${rem_mirrors.to_str()} left (Par ${ch.par_mirrors.to_str()})",
        "Receptors: ${lit.to_str()}/${List.len(receptors).to_str()} lit",
        "Cursor: (${m.cursor_x.to_str()},${m.cursor_y.to_str()}) ${cursor_cell_desc(m, ch)}",
        "Score: ${m.score.to_str()} | Best: ${m.best_score.to_str()}",
        "Cleared: ${cleared_chamber_count(m.best_stars).to_str()}/${total_chambers.to_str()} | Run #${m.attempt.to_str()}",
        "Phase: ${m.phase} | Fires: ${m.fires.to_str()}",
    ]
    grid_rows = List.map_with_index(List.repeat(0.U64, grid_h), |_, y| {
        left = render_row(m, ch, y)
        right = List.get(side, y) ?? ""
        clip_78("${left}  ${right}")
    })
    lines = List.concat(
        [header_line(m, ch), clip_78("> ${m.notice}"), border],
        List.concat(grid_rows, [border, buttons_line(m)]),
    )
    Str.join_with(lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    ch = chamber_for(m.seed, m.chamber_idx)
    lines = [
        header_line(m, ch),
        clip_78("> ${m.notice}"),
        "--- CONTROLS ---",
        "  up/down/left/right (or w/s/a/d) : Move cursor (1 step)",
        "  / (slash) or \\ (backslash)      : Place mirror at cursor (1 step)",
        "  rot (rotate) / take (pickup)    : Flip or reclaim mirror (1 step)",
        "  fire (space)                    : Pulse lasers & evaluate vault",
        "  next / reset / chamber <1-8>    : Advance, retry, or pick vault",
        "  seed <n> / legend / trace / records : Seed, glyphs, replay, JSON",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    ch = chamber_for(m.seed, m.chamber_idx)
    lines = [
        header_line(m, ch),
        clip_78("> ${m.notice}"),
        "--- OPTICAL LEGEND ---",
        "  ^ > v <  : Laser Emitter (fires N/E/S/W)",
        "  / and \\  : Player Mirrors (90-degree reflection)",
        "  % and $  : Half-silvered Splitters (straight + / or \\ reflect)",
        "  P / F    : Chromatic Prism (recolors) / Color Filter (gates color)",
        "  R C G *  : Vault Receptors (Red/Cyan/Gold; * = energized)",
        "  # / ! X  : Solid Blocker / Hazard Mine (! armed, X detonated)",
        "  - | +    : Laser beam trace (horizontal, vertical, crossing)",
        buttons_line(m),
    ]
    Str.join_with(List.map(lines, clip_78), "\n")
}

view_trace : Model -> Str
view_trace = |m| {
    ch = chamber_for(m.seed, m.chamber_idx)
    tl = effective_timeline(m)
    dur = Overlay.duration_ticks(tl)
    markers = Overlay.failure_markers(tl, dur)
    att_lines = if List.len(tl.attempts) == 0 {
        ["  (no recorded attempts yet)"]
    } else {
        List.map(tl.attempts, |att| {
            out_s = match att.outcome {
                Cleared => "cleared"
                Failed(info) => "failed:${info.cause}@t${info.tick.to_str()}"
            }
            "  ${att.attempt_id}: ${att.label} frames=${List.len(att.frames).to_str()} ${out_s}"
        })
    }
    marker_lines = if List.len(markers) == 0 {
        ["  Failure markers: none"]
    } else {
        List.map(markers, |mk| {
            "  FAIL ${mk.attempt_id} t${mk.tick.to_str()} (${I64.to_str(mk.x)},${I64.to_str(mk.y)}) ${mk.cause}"
        })
    }
    lines = List.concat(
        [header_line(m, ch), clip_78("> ${m.notice}"), "--- REPLAY OVERLAY TRACE (dur=${dur.to_str()}) ---"],
        List.concat(att_lines, List.concat(marker_lines, [buttons_line(m)])),
    )
    Str.join_with(List.map(lines, clip_78), "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        ch = chamber_for(m.seed, m.chamber_idx)
        "${header_line(m, ch)}\n${clip_78("> ${m.notice}")}\n${records(m)}\n${buttons_line(m)}"
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "trace" {
        view_trace(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| view(m)

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# JSON Export (records with app_result + id.replay-overlay/v1)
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
    ch = chamber_for(m.seed, m.chamber_idx)
    receptors = receptor_indices(ch)
    overlay_json = Overlay.encode_json(effective_timeline(m))
    stars_json = Str.join_with(List.map(m.best_stars, U64.to_str), ",")
    total_stars = sum_u64(m.best_stars)
    cleared = cleared_chamber_count(m.best_stars)
    summary = "Mirror Vault seed ${m.seed.to_str()}, C${m.chamber_idx.to_str()}/${total_chambers.to_str()}, score ${m.score.to_str()}, best ${m.best_score.to_str()}, stars ${total_stars.to_str()}/24, cleared ${cleared.to_str()}/${total_chambers.to_str()} (${m.phase})"
    app_result = Str.join_with([
        "{\"app_id\":\"mirror-vault\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"mirror-vault\"",
        "\"seed\":${m.seed.to_str()}",
        "\"chamber\":${m.chamber_idx.to_str()}",
        "\"chamber_name\":${json_quote(ch.name)}",
        "\"attempt\":${m.attempt.to_str()}",
        "\"steps_used\":${m.steps_used.to_str()}",
        "\"step_budget\":${ch.step_budget.to_str()}",
        "\"par_steps\":${ch.par_steps.to_str()}",
        "\"mirrors_placed\":${List.len(m.mirrors).to_str()}",
        "\"mirror_budget\":${ch.mirror_budget.to_str()}",
        "\"receptors_lit\":${List.len(m.last_trace.energized).to_str()}",
        "\"receptors_total\":${List.len(receptors).to_str()}",
        "\"cycle_detected\":${if m.last_trace.cycle_detected { "true" } else { "false" }}",
        "\"score\":${m.score.to_str()}",
        "\"best_score\":${m.best_score.to_str()}",
        "\"chamber_stars\":${m.chamber_stars.to_str()}",
        "\"total_stars\":${total_stars.to_str()}",
        "\"best_stars\":[${stars_json}]",
        "\"cleared\":${cleared.to_str()}",
        "\"phase\":${json_quote(m.phase)}",
        "\"over\":${if m.over { "true" } else { "false" }}",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (MV1:<seed>:<count>:<tape>)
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
valid_tape_cmd = |cmd| {
    match Str.split_on(cmd, " ") {
        ["up"] | ["down"] | ["left"] | ["right"] | ["slash"] | ["backslash"] | ["rotate"] | ["pickup"] | ["fire"] | ["next"] | ["reset"] => Bool.True
        ["chamber", arg] => match parse_canonical_u64(arg) {
            Ok(n) => n >= 1 and n <= total_chambers
            Err(_) => Bool.False
        }
        ["seed", arg] => match parse_canonical_u64(arg) {
            Ok(n) => n < seed_mod
            Err(_) => Bool.False
        }
        _ => Bool.False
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
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "MV1:${m.base_seed.to_str()}:${count.to_str()}:${tape}"
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    match Str.split_on(raw, ":") {
        ["MV1", seed_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= seed_mod or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| !valid_tape_cmd(c)) {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, { model: init(seed), ok: Bool.True }, |acc, cmd| {
                                if !acc.ok {
                                    acc
                                } else {
                                    before_len = List.len(acc.model.command_log)
                                    after = update(acc.model, 1, cmd)
                                    after_len = List.len(after.command_log)
                                    last = if after_len == 0 { "" } else { List.get(after.command_log, after_len - 1) ?? "" }
                                    logged = after_len == before_len + 1 and last == cmd
                                    { model: after, ok: logged }
                                }
                            })
                            m = replayed.model
                            reachable = replayed.ok and
                                m.chamber_idx >= 1 and
                                m.chamber_idx <= total_chambers and
                                m.base_seed == seed and
                                m.attempt <= count + 1
                            if reachable { m } else { init(0) }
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
# Test Helpers
# ---------------------------------------------------------------------------

play_cmds : Model, List(Str) -> Model
play_cmds = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

str_has : Str, Str -> Bool
str_has = |haystack, needle| List.len(Str.split_on(haystack, needle)) > 1

all_lines_fit : Str, U64 -> Bool
all_lines_fit = |text, max_cols| {
    List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= max_cols)
}

escape_free : Str -> Bool
escape_free = |text| !List.any(Str.to_utf8(text), |b| b == 27)

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.seed == b.seed and
        a.chamber_idx == b.chamber_idx and
        a.cursor_x == b.cursor_x and
        a.cursor_y == b.cursor_y and
        a.steps_used == b.steps_used and
        a.score == b.score and
        a.chamber_scores == b.chamber_scores and
        a.best_score == b.best_score and
        a.phase == b.phase
}

# ---------------------------------------------------------------------------
# Expect Tests (30 Genuine Physics, Puzzle, Determinism, Snapshot & JSON Tests)
# ---------------------------------------------------------------------------

# 1. Initial state invariants.
expect {
    s = init(0)
    s.seed == 0 and s.chamber_idx == 1 and s.cursor_x == 4 and s.cursor_y == 3 and
        s.steps_used == 0 and s.score == 0 and s.best_score == 0 and
        s.phase == "playing" and !s.over and List.len(s.mirrors) == 0
}

# 2. Seed normalization wraps mod 1_000_000 and is deterministic.
expect {
    init(1000042).seed == 42 and same_model(init(77), init(77))
}

# 3. Reflection off `/` mirror in all four cardinal directions.
expect {
    reflect_slash(East) == North and
        reflect_slash(West) == South and
        reflect_slash(North) == East and
        reflect_slash(South) == West
}

# 4. Reflection off `\` mirror in all four cardinal directions.
expect {
    reflect_backslash(East) == South and
        reflect_backslash(West) == North and
        reflect_backslash(North) == West and
        reflect_backslash(South) == East
}

# 5. Chamber 1 unlocks with 3 stars via `/` mirror at (4,3) + fire.
expect {
    s = play_cmds(init(0), ["/", "fire"])
    s.phase == "unlocked" and s.chamber_stars == 3 and s.steps_used == 2 and
        s.score > 0 and s.best_score == s.score and sum_u64(s.best_stars) == 3
}

# 6. Chamber 1 firing without mirror does not unlock and leaves 0/1 receptors lit.
expect {
    s = play_cmds(init(0), ["fire"])
    s.phase == "playing" and List.len(s.last_trace.energized) == 0 and s.fires == 1
}

# 7. Rotating and picking up mirrors work and reclaim inventory.
expect {
    s1 = play_cmds(init(0), ["\\", "rotate"])
    s2 = update(s1, 1, "fire")
    s3 = play_cmds(init(0), ["/", "pickup"])
    s2.phase == "unlocked" and List.len(s3.mirrors) == 0 and s3.steps_used == 2
}

# 8. Mirror inventory cap prevents placing beyond chamber budget.
expect {
    s = play_cmds(init(0), ["/", "left", "/", "left", "/"])
    List.len(s.mirrors) == 2 and str_has(s.notice, "ERROR:")
}

# 9. Cannot place mirror on a fixture cell (emitter or wall).
expect {
    s = play_cmds(init(0), ["right", "right", "/"])
    List.len(s.mirrors) == 0 and str_has(s.notice, "ERROR:")
}

# 10. Chamber 2 firing without deflection detonates hazard mine and fails run.
expect {
    s = play_cmds(init(0), ["chamber 2", "fire"])
    s.phase == "mine_hit" and s.over and List.len(s.last_trace.hit_mines) == 1
}

# 11. Chamber 2 unlocks cleanly with 2 `/` mirrors avoiding both mines.
expect {
    s = play_cmds(init(0), ["chamber 2", "/", "up", "up", "up", "/", "fire"])
    s.phase == "unlocked" and s.chamber_stars == 3 and List.len(s.last_trace.hit_mines) == 0
}

# 12. Chamber 3 half-silvered splitter energizes both Cyan receptors simultaneously.
expect {
    s = play_cmds(init(0), ["chamber 3", "up", "/", "fire"])
    s.phase == "unlocked" and List.len(s.last_trace.energized) == 2 and s.chamber_stars == 3
}

# 13. Chamber 3 without top mirror only energizes 1 of 2 receptors.
expect {
    s = play_cmds(init(0), ["chamber 3", "fire"])
    s.phase == "playing" and List.len(s.last_trace.energized) == 1
}

# 14. Chamber 4 chromatic prism shifts Red beam to Gold to unlock Gold receptor.
expect {
    s = play_cmds(init(0), ["chamber 4", "\\", "right", "right", "right", "right", "/", "fire"])
    s.phase == "unlocked" and s.chamber_stars == 3
}

# 15. Chamber 5 spectral filter passes Cyan after prism and splits Red to bottom receptor.
expect {
    s = play_cmds(init(0), ["chamber 5", "up", "/", "down", "down", "down", "right", "right", "\\", "fire"])
    s.phase == "unlocked" and List.len(s.last_trace.energized) == 2 and s.chamber_stars == 3
}

# 16. Chamber 6 backslash splitter (`$`) routes West Gold beam around two mines.
expect {
    s = play_cmds(init(0), ["chamber 6", "up", "/", "down", "down", "down", "left", "left", "\\", "fire"])
    s.phase == "unlocked" and List.len(s.last_trace.energized) == 2 and s.chamber_stars == 3
}

# 17. Chamber 7 dual emitters (Red + Cyan) cross cleanly to unlock both receptors.
expect {
    s = play_cmds(init(0), [
        "chamber 7",
        "up", "\\",
        "down", "down", "down", "\\",
        "left", "left", "down", "/",
        "up", "up", "up", "/",
        "fire",
    ])
    s.phase == "unlocked" and List.len(s.last_trace.energized) == 2 and s.chamber_stars == 3
}

# 18. Chamber 8 Grand Prism Vault unlocks all 3 colored receptors (Red, Cyan, Gold) and completes vault.
expect {
    s = play_cmds(init(0), [
        "chamber 8",
        "up", "up", "left", "left", "/",
        "down", "down", "down", "down", "right", "right", "\\",
        "right", "right", "up", "up", "/",
        "fire",
    ])
    s.phase == "vault_complete" and s.over and List.len(s.last_trace.energized) == 3 and s.chamber_stars == 3
}

# 19. Cycle detection terminates cleanly on a 4-mirror closed optical loop without hanging.
expect {
    loop_ch : ChamberDef
    loop_ch = {
        id: 99,
        name: "Loop Test",
        par_steps: 4,
        par_mirrors: 4,
        step_budget: 20,
        mirror_budget: 4,
        cursor_start_x: 0,
        cursor_start_y: 0,
        cells: build_grid([
            { x: 0, y: 2, cell: Emitter(East, Red) },
            { x: 2, y: 2, cell: SplitSlash },
        ]),
    }
    loop_mirrors = [
        { x: 2, y: 1, kind: Slash },
        { x: 4, y: 1, kind: Backslash },
        { x: 4, y: 2, kind: Slash },
    ]
    tr = trace_chamber(loop_ch, loop_mirrors)
    tr.cycle_detected and tr.steps_traced > 0 and tr.steps_traced < max_ray_steps
}

# 20. Color filter blocks mismatched beam color.
expect {
    filt_ch : ChamberDef
    filt_ch = {
        id: 98,
        name: "Filter Block",
        par_steps: 1,
        par_mirrors: 0,
        step_budget: 10,
        mirror_budget: 0,
        cursor_start_x: 0,
        cursor_start_y: 0,
        cells: build_grid([
            { x: 0, y: 3, cell: Emitter(East, Red) },
            { x: 3, y: 3, cell: Filter(Cyan) },
            { x: 6, y: 3, cell: Receptor(Red) },
        ]),
    }
    tr = trace_chamber(filt_ch, [])
    List.len(tr.energized) == 0
}

# 21. Step budget exhaustion fails the attempt cleanly.
expect {
    s = play_cmds(init(0), ["left", "right", "left", "right", "left", "right", "left", "right", "left", "right", "left", "right"])
    s.phase == "budget_exhausted" and s.over and s.steps_used == 12
}

# 22. Par vs over-par star scoring (3 stars vs 2 stars vs 1 star).
expect {
    ch = chamber_for(0, 1)
    compute_stars(ch, 2, 1) == 3 and
        compute_stars(ch, 6, 1) == 2 and
        compute_stars(ch, 11, 2) == 1
}

# 23. Multi-chamber progression with `next` advances C1 -> C2 and accumulates score.
expect {
    s1 = play_cmds(init(0), ["/", "fire"])
    s2 = update(s1, 1, "next")
    s3 = play_cmds(s2, ["/", "up", "up", "up", "/", "fire"])
    s2.chamber_idx == 2 and s2.phase == "playing" and s3.phase == "unlocked" and s3.score > s1.score
}

# 24. `next` is refused before chamber is unlocked.
expect {
    s = update(init(0), 1, "next")
    s.chamber_idx == 1 and str_has(s.notice, "ERROR:")
}

# 25. Persistent `best_score` and `best_stars` survive `reset`.
expect {
    s1 = play_cmds(init(0), ["/", "fire"])
    s2 = update(s1, 1, "reset")
    s2.phase == "playing" and s2.attempt == 2 and s2.best_score == s1.score and
        sum_u64(s2.best_stars) == 3 and s2.score == 0
}

# 26. Seeded symmetry variants (seeds 0, 1, 2, 3) transform layout deterministically and remain solvable.
expect {
    c0 = chamber_for(0, 1)
    c1 = chamber_for(1, 1)
    c2 = chamber_for(2, 1)
    c3 = chamber_for(3, 1)
    # Seed 1 flips X: emitter at (8,3) West, mirror at (4,3) is `\` (West -> North to (4,1)).
    s1 = play_cmds(init(1), ["\\", "fire"])
    # Seed 2 flips Y: emitter at (0,3) East, receptor at (4,5), mirror at (4,3) is `\` (East -> South).
    s2 = play_cmds(init(2), ["\\", "fire"])
    # Seed 3 rotates 180: emitter at (8,3) West, receptor at (4,5), mirror at (4,3) is `/` (West -> South).
    s3 = play_cmds(init(3), ["/", "fire"])
    c0.cells != c1.cells and c1.cells != c2.cells and c2.cells != c3.cells and
        s1.phase == "unlocked" and s2.phase == "unlocked" and s3.phase == "unlocked"
}

# 27. Canonical snapshot/restore round-trips exact model state.
expect {
    s = play_cmds(init(13), ["left", "right", "\\", "fire", "next", "reset"])
    snap = snapshot(s)
    restored = restore(snap)
    str_has(snap, "MV1:13:") and same_model(s, restored)
}

# 28. Tampered and malformed snapshots are strictly rejected and fall back to init(0).
expect {
    bad1 = restore("MV1:0:1:next")
    bad2 = restore("MV0:0:0:")
    bad3 = restore("MV1:00:0:")
    bad4 = restore("MV1:0:2:fire")
    bad5 = restore("MV1:0:1:bogus")
    bad6 = restore("garbage")
    same_model(bad1, init(0)) and same_model(bad2, init(0)) and
        same_model(bad3, init(0)) and same_model(bad4, init(0)) and
        same_model(bad5, init(0)) and same_model(bad6, init(0))
}

# 29. `records` JSON preserves `app_result` and `id.replay-overlay/v1` multi-attempt timeline.
expect {
    s = play_cmds(init(0), ["chamber 2", "fire", "reset", "/", "up", "up", "up", "/", "fire"])
    rec = records(s)
    str_has(rec, "\"app_id\":\"mirror-vault\"") and
        str_has(rec, "\"app_result\":{") and
        str_has(rec, "\"result_kind\":\"score\"") and
        str_has(rec, "\"replay_overlay\":{") and
        str_has(rec, "\"schema\":\"id.replay-overlay/v1\"") and
        str_has(rec, "\"cause\":\"mine_hit\"") and
        str_has(rec, "\"outcome\":\"unlocked\"")
}

# 30. All views (main, help, legend, trace) are escape-free and fit <= 78 columns.
expect {
    s = play_cmds(init(0), ["/", "fire"])
    v_main = view(s)
    v_help = view(update(s, 1, "help"))
    v_legend = view(update(s, 1, "legend"))
    v_trace = view(update(s, 1, "trace"))
    escape_free(v_main) and all_lines_fit(v_main, 78) and
        escape_free(v_help) and all_lines_fit(v_help, 78) and
        escape_free(v_legend) and all_lines_fit(v_legend, 78) and
        escape_free(v_trace) and all_lines_fit(v_trace, 78) and
        wants(s) == "{}"
}

# 31. Replaying an already-cleared chamber via `chamber <n>` cannot farm duplicate score or stars.
expect {
    s = play_cmds(init(0), ["/", "fire", "chamber 1", "/", "fire", "chamber 1", "/", "fire"])
    s.phase == "unlocked" and
        s.score == 600 and
        s.best_score == 600 and
        sum_u64(s.chamber_scores) == 600 and
        sum_u64(s.best_stars) == 3
}

# 32. Replaying a chamber with a better score upgrades its slot without double-counting, and worse replays do not reduce or add to it.
expect {
    s1 = play_cmds(init(0), ["left", "right", "/", "fire"])
    s2 = play_cmds(s1, ["chamber 1", "/", "fire"])
    s3 = play_cmds(s2, ["chamber 1", "left", "right", "/", "fire"])
    s1.score == 570 and s1.best_score == 570 and
        s2.score == 600 and s2.best_score == 600 and
        s3.score == 600 and s3.best_score == 600 and
        sum_u64(s3.best_stars) == 3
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
