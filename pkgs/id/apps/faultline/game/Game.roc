# Tectonic grid puzzle-strategy campaign across 5 shifting mine strata.
# Cross moving fault planes, read aftershock forecasts before committing a move,
# place structural braces to halt cascading chain collapses, and bring all three
# miners home to the lift (H) with high structural integrity and minimal bracing.
# Snapshots are deterministic replays: F1 preserves classic stage-1 saves, while
# F2 records multi-stage campaign state (stage, fault shift, cleared mask, path).
import lib.RocText
import primitives.Cohort


FaultLane : {
    row : U64,
    dir : U64,      # 0 = east (+col), 1 = west (-col)
    speed : U64,
    phase : U64,
}

Quake : {
    epicenter : U64,
    dir : U64,      # 0 = N^, 1 = E>, 2 = Sv, 3 = W<
    mag : U64,
}

StageSpec : {
    id : U64,
    name : Str,
    air : U64,
    braces : U64,
    par_braces : U64,
    quake_period : U64,
    lanes : List(FaultLane),
    seams : List(U64),
    miners : List(U64),
    tanks : List(U64),
    veins : List(U64),
    hubs : List(U64),
    dirs : List(U64),
    base_mag : U64,
}

WaveStep : {
    p : U64,
    rem : U64,
}

CascadeState : {
    queue : List(WaveStep),
    visited : List(U64),
    collapsed : List(U64),
    blocked : List(U64),
}

Model : {
    stage : U64,
    cleared : U64,
    shift : U64,
    pos : U64,
    opened : List(Bool),
    braced : List(Bool),
    rubble : List(Bool),
    undo_stack : List(U64),
    air : U64,
    braces : U64,
    braces_used : U64,
    saved : U64,
    turns : U64,
    integrity : U64,
    collapses : U64,
    blocked_waves : U64,
    cave_ins : U64,
    hints : U64,
    phase : Str,
    path : Str,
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

grid_w : U64
grid_w = 13

grid_cells : U64
grid_cells = 117

max_stage : U64
max_stage = 5

max_path_bytes : U64
max_path_bytes = 180

clamp_stage : U64 -> U64
clamp_stage = |s|
    if s < 1 { 1 }
    else if s > max_stage { max_stage }
    else { s }

stage_spec : U64 -> StageSpec
stage_spec = |s|
    match clamp_stage(s) {
        1 => {
            id: 1,
            name: "Shallow Drift",
            air: 74,
            braces: 3,
            par_braces: 1,
            quake_period: 6,
            lanes: [
                { row: 2, dir: 0, speed: 1, phase: 0 },
                { row: 6, dir: 1, speed: 1, phase: 9 },
            ],
            seams: [16, 17, 47, 48, 70, 71, 72, 100, 101],
            miners: [5, 64, 105],
            tanks: [54, 114],
            veins: [18, 19, 20, 21, 22, 42, 43, 44, 45, 46, 67, 68, 69, 73, 74, 75, 95, 96, 97, 98, 99],
            hubs: [44, 69, 43, 96],
            dirs: [1, 3, 1, 1],
            base_mag: 2,
        }
        2 => {
            id: 2,
            name: "Twin Shear",
            air: 82,
            braces: 4,
            par_braces: 1,
            quake_period: 5,
            lanes: [
                { row: 2, dir: 0, speed: 1, phase: 0 },
                { row: 4, dir: 1, speed: 1, phase: 7 },
                { row: 6, dir: 0, speed: 1, phase: 5 },
            ],
            seams: [15, 16, 21, 22, 43, 44, 49, 68, 73, 74, 94, 99, 100],
            miners: [9, 51, 107],
            tanks: [41, 76],
            veins: [17, 18, 19, 20, 45, 46, 47, 48, 69, 70, 71, 72, 95, 96, 97, 98],
            hubs: [46, 70, 18, 96],
            dirs: [1, 3, 1, 3],
            base_mag: 2,
        }
        3 => {
            id: 3,
            name: "Shatter Basin",
            air: 88,
            braces: 5,
            par_braces: 2,
            quake_period: 4,
            lanes: [
                { row: 2, dir: 0, speed: 1, phase: 0 },
                { row: 4, dir: 1, speed: 2, phase: 4 },
                { row: 6, dir: 0, speed: 1, phase: 9 },
            ],
            seams: [14, 18, 19, 23, 41, 42, 47, 67, 71, 72, 76, 93, 98, 102],
            miners: [7, 50, 106],
            tanks: [39, 75, 114],
            veins: [17, 20, 21, 43, 44, 45, 46, 68, 69, 70, 73, 74, 94, 95, 96, 97],
            hubs: [44, 69, 45, 95],
            dirs: [1, 0, 2, 1],
            base_mag: 3,
        }
        4 => {
            id: 4,
            name: "Basalt Chasm",
            air: 94,
            braces: 5,
            par_braces: 2,
            quake_period: 4,
            lanes: [
                { row: 1, dir: 0, speed: 1, phase: 2 },
                { row: 3, dir: 1, speed: 1, phase: 7 },
                { row: 5, dir: 0, speed: 2, phase: 4 },
                { row: 7, dir: 1, speed: 1, phase: 10 },
            ],
            seams: [28, 29, 34, 35, 54, 55, 58, 59, 62, 80, 81, 86, 87],
            miners: [11, 60, 109],
            tanks: [32, 83, 116],
            veins: [30, 31, 32, 33, 56, 57, 60, 61, 82, 83, 84, 85],
            hubs: [31, 57, 83, 60],
            dirs: [1, 2, 3, 0],
            base_mag: 3,
        }
        _ => {
            id: 5,
            name: "Core Rupture",
            air: 98,
            braces: 6,
            par_braces: 3,
            quake_period: 3,
            lanes: [
                { row: 1, dir: 1, speed: 2, phase: 1 },
                { row: 3, dir: 0, speed: 1, phase: 6 },
                { row: 5, dir: 1, speed: 2, phase: 11 },
                { row: 7, dir: 0, speed: 2, phase: 3 },
            ],
            seams: [27, 31, 32, 36, 53, 57, 61, 63, 79, 82, 83, 88, 108, 112],
            miners: [12, 58, 115],
            tanks: [29, 55, 86],
            veins: [28, 30, 33, 34, 35, 54, 56, 59, 60, 62, 80, 81, 84, 85, 87, 106, 107, 109, 110, 111, 113, 114],
            hubs: [34, 59, 84, 109],
            dirs: [2, 1, 0, 3],
            base_mag: 3,
        }
    }

init_stage : U64, U64, U64 -> Model
init_stage = |stage_num, seed, cleared_mask| {
    s = clamp_stage(stage_num)
    spec = stage_spec(s)
    {
        stage: s,
        cleared: cleared_mask % 32,
        shift: seed % grid_w,
        pos: 0,
        opened: List.repeat(Bool.False, grid_cells),
        braced: List.repeat(Bool.False, grid_cells),
        rubble: List.repeat(Bool.False, grid_cells),
        undo_stack: [],
        air: spec.air,
        braces: spec.braces,
        braces_used: 0,
        saved: 0,
        turns: 0,
        integrity: 100,
        collapses: 0,
        blocked_waves: 0,
        cave_ins: 0,
        hints: 0,
        phase: "in_progress",
        path: "",
        difficulty: "normal",
    }
}

init : U64 -> Model
init = |seed| init_stage(1, seed, 0)

get_flag : List(Bool), U64 -> Bool
get_flag = |flags, p|
    match List.get(flags, p) {
        Ok(val) => val
        Err(_) => Bool.False
    }

set_flag : List(Bool), U64, Bool -> List(Bool)
set_flag = |flags, p, val|
    match List.set(flags, p, val) {
        Ok(next) => next
        Err(_) => flags
    }

has_cell : List(U64), U64 -> Bool
has_cell = |cells, p| List.contains(cells, p)

get_u64 : List(U64), U64, U64 -> U64
get_u64 = |xs, idx, fallback|
    match List.get(xs, idx) {
        Ok(v) => v
        Err(_) => fallback
    }

is_seam : StageSpec, U64 -> Bool
is_seam = |spec, p| has_cell(spec.seams, p)

is_miner : StageSpec, U64 -> Bool
is_miner = |spec, p| has_cell(spec.miners, p)

is_tank : StageSpec, U64 -> Bool
is_tank = |spec, p| has_cell(spec.tanks, p)

is_vein : StageSpec, U64 -> Bool
is_vein = |spec, p| has_cell(spec.veins, p)

is_dug : Model, U64 -> Bool
is_dug = |m, p| get_flag(m.opened, p)

is_braced : Model, U64 -> Bool
is_braced = |m, p| get_flag(m.braced, p)

is_rubble : Model, U64 -> Bool
is_rubble = |m, p| get_flag(m.rubble, p)

is_fault_lane_row : StageSpec, U64 -> Bool
is_fault_lane_row = |spec, p| {
    r = p // grid_w
    List.any(spec.lanes, |lane| lane.row == r)
}

is_tunnel : StageSpec, Model, U64 -> Bool
is_tunnel = |spec, m, p|
    p == 0 or (is_fault_lane_row(spec, p) and !is_rubble(m, p)) or (is_dug(m, p) and !is_rubble(m, p))

lane_boulder : FaultLane, U64, U64 -> U64
lane_boulder = |lane, shift, t| {
    step = (t * lane.speed) % grid_w
    col =
        if lane.dir == 0 {
            (shift + lane.phase + step) % grid_w
        } else {
            (2 * grid_w + shift + lane.phase - step) % grid_w
        }
    lane.row * grid_w + col
}

is_fault : StageSpec, U64, U64, U64 -> Bool
is_fault = |spec, p, shift, t|
    List.any(spec.lanes, |lane| lane_boulder(lane, shift, t) == p)

# Aftershock forecast: deterministic from (stage, shift, wave index).
quake_in : StageSpec, U64 -> U64
quake_in = |spec, turns| spec.quake_period - (turns % spec.quake_period)

next_quake : StageSpec, U64, U64 -> Quake
next_quake = |spec, shift, turns| {
    wave = turns // spec.quake_period
    hub_len = List.len(spec.hubs)
    dir_len = List.len(spec.dirs)
    hub_idx = if hub_len == 0 { 0 } else { (wave + shift) % hub_len }
    dir_idx = if dir_len == 0 { 0 } else { (wave + shift + spec.id) % dir_len }
    epicenter = get_u64(spec.hubs, hub_idx, 44)
    dir = get_u64(spec.dirs, dir_idx, 1)
    mag = spec.base_mag
    { epicenter, dir, mag }
}

dir_tag : U64 -> Str
dir_tag = |d|
    match d {
        0 => "N^"
        1 => "E>"
        2 => "Sv"
        _ => "W<"
    }

coord_tag : U64 -> Str
coord_tag = |p| {
    c = p % grid_w
    r = p // grid_w
    "c${c.to_str()}r${r.to_str()}"
}

step_dir : U64, U64 -> U64
step_dir = |p, d|
    match d {
        0 => if p >= grid_w { p - grid_w } else { p }
        1 => if p % grid_w != grid_w - 1 { p + 1 } else { p }
        2 => if p < grid_cells - grid_w { p + grid_w } else { p }
        _ => if p % grid_w != 0 { p - 1 } else { p }
    }

neighbors : U64 -> List(U64)
neighbors = |p| {
    n0 = if p >= grid_w { [p - grid_w] } else { [] }
    n1 = if p % grid_w != grid_w - 1 { List.append(n0, p + 1) } else { n0 }
    n2 = if p < grid_cells - grid_w { List.append(n1, p + grid_w) } else { n1 }
    if p % grid_w != 0 { List.append(n2, p - 1) } else { n2 }
}

# Iterative cascade propagation: bounded to 18 steps for total determinism.
# Shockwaves follow the quake vector and branch across adjacent fracture veins.
# Any placed brace (B) absorbs the wave and stops downstream propagation cold.
resolve_quake : StageSpec, List(Bool), Quake -> { collapsed : List(U64), blocked : List(U64) }
resolve_quake = |spec, brace_flags, q| {
    start : CascadeState
    start = {
        queue: [{ p: q.epicenter, rem: q.mag }],
        visited: [],
        collapsed: [],
        blocked: [],
    }
    final = List.fold(List.repeat(0, 18), start, |st, _tick|
        match List.get(st.queue, 0) {
            Err(_) => st
            Ok(item) => {
                rest = List.drop_first(st.queue, 1)
                p = item.p
                if p == 0 or is_seam(spec, p) or List.contains(st.visited, p) {
                    { ..st, queue: rest }
                } else {
                    visited = List.append(st.visited, p)
                    if get_flag(brace_flags, p) {
                        { ..st, queue: rest, visited, blocked: List.append(st.blocked, p) }
                    } else {
                        collapsed = List.append(st.collapsed, p)
                        if item.rem == 0 {
                            { ..st, queue: rest, visited, collapsed }
                        } else {
                            next_rem = item.rem - 1
                            fwd = step_dir(p, q.dir)
                            q1 =
                                if fwd != p and fwd != 0 and !is_seam(spec, fwd) and !List.contains(visited, fwd) {
                                    List.append(rest, { p: fwd, rem: next_rem })
                                } else {
                                    rest
                                }
                            q2 =
                                if is_vein(spec, p) {
                                    List.fold(neighbors(p), q1, |acc, nb|
                                        if nb != 0 and is_vein(spec, nb) and !List.contains(visited, nb) {
                                            List.append(acc, { p: nb, rem: next_rem })
                                        } else {
                                            acc
                                        },
                                    )
                                } else {
                                    q1
                                }
                            { queue: q2, visited, collapsed, blocked: st.blocked }
                        }
                    }
                }
            }
        },
    )
    { collapsed: final.collapsed, blocked: final.blocked }
}

destination : U64, Str -> U64
destination = |p, key|
    if key == "w" and p >= grid_w { p - grid_w }
    else if key == "s" and p < grid_cells - grid_w { p + grid_w }
    else if key == "a" and p % grid_w != 0 { p - 1 }
    else if key == "d" and p % grid_w != grid_w - 1 { p + 1 }
    else { p }

place_brace : Model -> Model
place_brace = |m| {
    can_place =
        m.phase == "in_progress"
        and m.braces > 0
        and m.pos != 0
        and !is_braced(m, m.pos)
        and List.len(Str.to_utf8(m.path)) < max_path_bytes
    if can_place {
        {
            ..m,
            braced: set_flag(m.braced, m.pos, Bool.True),
            undo_stack: List.append(m.undo_stack, m.pos),
            braces: m.braces - 1,
            braces_used: m.braces_used + 1,
            path: "${m.path}b",
        }
    } else {
        m
    }
}

undo_brace : Model -> Model
undo_brace = |m| {
    n = List.len(m.undo_stack)
    can_undo =
        m.phase == "in_progress"
        and n > 0
        and List.len(Str.to_utf8(m.path)) < max_path_bytes
    if can_undo {
        last_idx = n - 1
        match List.get(m.undo_stack, last_idx) {
            Err(_) => m
            Ok(cell) => {
                next_stack = List.sublist(m.undo_stack, { start: 0, len: last_idx })
                {
                    ..m,
                    braced: set_flag(m.braced, cell, Bool.False),
                    undo_stack: next_stack,
                    braces: m.braces + 1,
                    braces_used: if m.braces_used > 0 { m.braces_used - 1 } else { 0 },
                    path: "${m.path}u",
                }
            }
        }
    } else {
        m
    }
}

mark_stage_bit : U64, U64 -> U64
mark_stage_bit = |mask, stage_num| {
    bit = match clamp_stage(stage_num) {
        1 => 1
        2 => 2
        3 => 4
        4 => 8
        _ => 16
    }
    if (mask // bit) % 2 == 1 { mask } else { mask + bit }
}

stages_cleared_count : Model -> U64
stages_cleared_count = |m| {
    mask = if m.phase == "rescued" { mark_stage_bit(m.cleared, m.stage) } else { m.cleared }
    (mask % 2)
    + ((mask // 2) % 2)
    + ((mask // 4) % 2)
    + ((mask // 8) % 2)
    + ((mask // 16) % 2)
}

parse_stage_select : Str -> U64
parse_stage_select = |key|
    if key == "1" { 1 }
    else if key == "2" { 2 }
    else if key == "3" { 3 }
    else if key == "4" { 4 }
    else if key == "5" { 5 }
    else { 0 }

step_move : Model, Str -> Model
step_move = |m, key| {
    spec = stage_spec(m.stage)
    p = destination(m.pos, key)
    if m.phase != "in_progress" or is_seam(spec, p) or (p == m.pos and key != "x") or List.len(Str.to_utf8(m.path)) >= max_path_bytes {
        m
    } else {
        t = m.turns + 1
        hit = is_fault(spec, p, m.shift, m.turns) or is_fault(spec, p, m.shift, t)
        cost =
            if is_rubble(m, p) { 3 }
            else if is_tunnel(spec, m, p) { 1 }
            else { 2 }
        enough = m.air >= cost
        fresh = enough and !hit and !is_dug(m, p)
        bonus = if fresh and is_tank(spec, p) { 12 } else { 0 }
        base_air = if enough { m.air - cost + bonus } else { 0 }
        saved = if fresh and is_miner(spec, p) { m.saved + 1 } else { m.saved }

        # Resolve aftershock using the exact forecast that was active at m.turns.
        quake_fires = t % spec.quake_period == 0
        q_eval =
            if quake_fires {
                resolve_quake(spec, m.braced, next_quake(spec, m.shift, m.turns))
            } else {
                { collapsed: [], blocked: [] }
            }

        after_rubble =
            List.fold(q_eval.collapsed, m.rubble, |acc, c| set_flag(acc, c, Bool.True))
        new_collapses =
            List.fold(q_eval.collapsed, 0, |acc, c| if is_rubble(m, c) { acc } else { acc + 1 })
        blocked_n = List.len(q_eval.blocked)
        quake_hit = List.contains(q_eval.collapsed, p)
        cave_in_penalty = 6
        cave_in_fatal = quake_hit and base_air <= cave_in_penalty
        air =
            if quake_hit {
                if base_air > cave_in_penalty { base_air - cave_in_penalty } else { 0 }
            } else {
                base_air
            }
        integrity_drop = new_collapses * 5 + (if quake_hit { 10 } else { 0 })
        integrity = if m.integrity > integrity_drop { m.integrity - integrity_drop } else { 0 }
        phase =
            if hit or cave_in_fatal { "crushed" }
            else if p == 0 and saved == 3 { "rescued" }
            else if integrity == 0 { "crushed" }
            else if air == 0 { "out_of_air" }
            else { "in_progress" }
        opened = set_flag(m.opened, p, Bool.True)
        # Clear rubble if player dug/entered it safely; keep new quake rubble elsewhere.
        rubble = if !quake_hit { set_flag(after_rubble, p, Bool.False) } else { after_rubble }
        # Lock undo stack once an aftershock tests placed braces.
        undo_stack = if quake_fires { [] } else { m.undo_stack }
        {
            ..m,
            pos: p,
            turns: t,
            opened,
            rubble,
            undo_stack,
            air,
            saved,
            integrity,
            collapses: m.collapses + new_collapses,
            blocked_waves: m.blocked_waves + blocked_n,
            cave_ins: m.cave_ins + (if quake_hit { 1 } else { 0 }),
            phase,
            path: "${m.path}${key}",
        }
    }
}

# Text-box / terminal aliases normalize to the canonical command before
# dispatch, so the replay path only ever records canonical bytes.
normalize_key : Str -> Str
normalize_key = |key|
    if key == "W" or key == "north" { "w" }
    else if key == "A" or key == "west" { "a" }
    else if key == "S" or key == "south" { "s" }
    else if key == "D" or key == "east" { "d" }
    else if key == "X" or key == "wait" { "x" }
    else if key == "B" or key == "brace" { "b" }
    else if key == "U" or key == "undo" { "u" }
    else if key == "N" or key == "next" { "n" }
    else if key == "h" or key == "help" { "hint" }
    else if key == "retry" { "reset" }
    else { key }

# A hint reveals brace/objective advice in the view. It is recorded as an
# `h` path byte so snapshots replay it exactly (legacy F1/F2 saves without
# `h` restore unchanged); each hint costs 25 score and forfeits Gold.
apply_hint : Model -> Model
apply_hint = |m|
    if m.phase == "in_progress" and List.len(Str.to_utf8(m.path)) < max_path_bytes {
        { ..m, hints: m.hints + 1, path: "${m.path}h" }
    } else {
        m
    }

# `next` always has a job once a stage ends: advance after a rescue, wrap
# stage 5 into a new cycle with the fault schedule shifted by one, and
# retry the same stage after a loss. Mid-stage it stays a no-op.
next_stage : Model -> Model
next_stage = |m|
    if m.phase == "rescued" and m.stage < max_stage {
        init_stage(m.stage + 1, m.shift, mark_stage_bit(m.cleared, m.stage))
    } else if m.phase == "rescued" {
        init_stage(1, m.shift + 1, mark_stage_bit(m.cleared, m.stage))
    } else if m.phase == "crushed" or m.phase == "out_of_air" {
        init_stage(m.stage, m.shift, m.cleared)
    } else {
        m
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
id_cohort_base_update = |m, _pid, raw_key| {
    key = normalize_key(raw_key)
    sel = parse_stage_select(key)
    if key == "reset" {
        init_stage(m.stage, m.shift, m.cleared)
    } else if sel > 0 and (sel == 1 or sel <= m.stage or mark_stage_bit(m.cleared, sel - 1) == m.cleared) {
        init_stage(sel, m.shift, m.cleared)
    } else if key == "n" {
        next_stage(m)
    } else if key == "hint" {
        apply_hint(m)
    } else if key == "b" {
        place_brace(m)
    } else if key == "u" {
        undo_brace(m)
    } else {
        step_move(m, key)
    }
}

## Gold certifies what the player controls. First-cycle quake waves fire
## before any brace can reach their footprints, so integrity loss is an
## unavoidable tax and gating Gold on it made Gold unattainable on every
## stage; instead Gold requires par braces, all of them on quake hubs,
## each proven by a blocked wave, no cave-ins, and no hints taken.
hub_braces_of : Model -> U64
hub_braces_of = |m| {
    spec = stage_spec(m.stage)
    List.fold(spec.hubs, 0, |acc, cell| if is_braced(m, cell) { acc + 1 } else { acc })
}

medal : Model -> Str
medal = |m| {
    spec = stage_spec(m.stage)
    hub_braces = hub_braces_of(m)
    if m.phase != "rescued" {
        "none"
    } else if m.braces_used <= spec.par_braces and hub_braces >= spec.par_braces and m.blocked_waves >= spec.par_braces and m.cave_ins == 0 and m.hints == 0 {
        "Gold"
    } else if m.braces_used <= spec.par_braces + 1 and (hub_braces >= 1 or m.integrity >= 60) {
        "Silver"
    } else {
        "Bronze"
    }
}

score_of : Model -> U64
score_of = |m| {
    rescue_bonus = if m.phase == "rescued" { 100 + m.air + m.integrity } else { 0 }
    medal_bonus =
        match medal(m) {
            "Gold" => 150
            "Silver" => 75
            "Bronze" => 25
            _ => 0
        }
    base = 100 * m.saved + m.blocked_waves * 25 + rescue_bonus + medal_bonus
    hint_cost = 25 * m.hints
    if base > hint_cost { base - hint_cost } else { 0 }
}

tile : StageSpec, Model, Quake, Bool, List(U64), List(U64), U64 -> Str
tile = |spec, m, q, imminent, q_collapsed, q_blocked, p|
    if p == m.pos { if m.phase == "crushed" { "!" } else { "@" } }
    else if p == 0 { "H" }
    else if is_fault(spec, p, m.shift, m.turns) { "O" }
    else if is_fault(spec, p, m.shift, m.turns + 1) { "+" }
    else if imminent and List.contains(q_blocked, p) { "=" }
    else if imminent and p == q.epicenter and !is_seam(spec, p) { "*" }
    else if imminent and List.contains(q_collapsed, p) { "~" }
    else if is_seam(spec, p) { "#" }
    else if is_braced(m, p) { "B" }
    else if is_rubble(m, p) { "R" }
    else if is_miner(spec, p) and !is_dug(m, p) { "M" }
    else if is_tank(spec, p) and !is_dug(m, p) { "T" }
    else if is_tunnel(spec, m, p) { "." }
    else if is_vein(spec, p) { "%" }
    else { ":" }

grid_rows : Model -> List(Str)
grid_rows = |m| {
    spec = stage_spec(m.stage)
    q = next_quake(spec, m.shift, m.turns)
    imminent = m.phase == "in_progress" and quake_in(spec, m.turns) == 1
    q_preview =
        if imminent {
            resolve_quake(spec, m.braced, q)
        } else {
            { collapsed: [], blocked: [] }
        }
    List.fold(
        List.repeat(0, 9),
        { row: 0, lines: [] },
        |acc, _tick| {
            r = acc.row
            line = List.fold(
                List.repeat(0, grid_w),
                { col: 0, text: "" },
                |col_acc, _ctick| {
                    p = r * grid_w + col_acc.col
                    sym = tile(spec, m, q, imminent, q_preview.collapsed, q_preview.blocked, p)
                    { col: col_acc.col + 1, text: "${col_acc.text} ${sym}" }
                },
            )
            { row: r + 1, lines: List.append(acc.lines, line.text) }
        },
    ).lines
}

diff_u64 : U64, U64 -> U64
diff_u64 = |a, b| if a >= b { a - b } else { b - a }

first_unbraced_hub : Model -> U64
first_unbraced_hub = |m| {
    spec = stage_spec(m.stage)
    List.fold(spec.hubs, grid_cells, |acc, cell|
        if acc == grid_cells and !is_braced(m, cell) { cell } else { acc },
    )
}

nearest_miner : Model -> U64
nearest_miner = |m| {
    spec = stage_spec(m.stage)
    best = List.fold(
        spec.miners,
        { cell: grid_cells, dist: 999 },
        |acc, cell| {
            dist = diff_u64(cell % grid_w, m.pos % grid_w) + diff_u64(cell // grid_w, m.pos // grid_w)
            if !is_dug(m, cell) and dist < acc.dist { { cell, dist } } else { acc }
        },
    )
    best.cell
}

# Advice revealed once a hint is paid for: brace the next quake hub while
# Gold is still in reach, otherwise head for the nearest miner / lift.
suggestion : Model -> Str
suggestion = |m| {
    spec = stage_spec(m.stage)
    q = next_quake(spec, m.shift, m.turns)
    hub =
        if !is_braced(m, q.epicenter) { q.epicenter }
        else { first_unbraced_hub(m) }
    miner = nearest_miner(m)
    if m.braces > 0 and hub != grid_cells and hub_braces_of(m) < spec.par_braces {
        hub_tag = coord_tag(hub)
        pos_tag = coord_tag(m.pos)
        "Hint: brace hub ${hub_tag} (stand there, press b before its quake); you at ${pos_tag}"
    } else if m.saved < 3 and miner != grid_cells {
        miner_tag = coord_tag(miner)
        dx = diff_u64(miner % grid_w, m.pos % grid_w)
        dy = diff_u64(miner // grid_w, m.pos // grid_w)
        heading =
            if dx >= dy and miner % grid_w > m.pos % grid_w { "east (d)" }
            else if dx >= dy and miner % grid_w < m.pos % grid_w { "west (a)" }
            else if miner // grid_w > m.pos // grid_w { "south (s)" }
            else if miner // grid_w < m.pos // grid_w { "north (w)" }
            else { "here" }
        "Hint: nearest miner ${miner_tag}, head ${heading}; watch O/+ faults and the Q forecast"
    } else {
        "Hint: all crew aboard - return to H (c0r0); brace only if a quake wave blocks the way"
    }
}

medal_pace : Model -> Str
medal_pace = |m| {
    spec = stage_spec(m.stage)
    hub_braces = hub_braces_of(m)
    gold_possible =
        m.braces_used <= spec.par_braces
        and m.cave_ins == 0
        and m.hints == 0
        and hub_braces + m.braces >= spec.par_braces
        and m.blocked_waves + hub_braces + m.braces >= spec.par_braces
    silver_possible =
        m.braces_used <= spec.par_braces + 1
        and (hub_braces >= 1 or m.integrity >= 60 or m.braces > 0)
    if m.phase == "rescued" { medal(m) }
    else if gold_possible { "Gold" }
    else if silver_possible { "Silver" }
    else { "Bronze" }
}

goal_line : Model -> Str
goal_line = |m| {
    spec = stage_spec(m.stage)
    pace = medal_pace(m)
    hub_braces = hub_braces_of(m)
    "Goal: crew ${m.saved.to_str()}/3 -> H | Score ${score_of(m).to_str()} | Medal pace ${pace} (hub braces ${hub_braces.to_str()}/${spec.par_braces.to_str()}, blocked ${m.blocked_waves.to_str()}/${spec.par_braces.to_str()}, used ${m.braces_used.to_str()}/${spec.par_braces.to_str()}, hints ${m.hints.to_str()})"
}

# State-derived warnings; empty when nothing is about to hurt.
danger_line : Model -> Str
danger_line = |m| {
    spec = stage_spec(m.stage)
    q = next_quake(spec, m.shift, m.turns)
    qin = quake_in(spec, m.turns)
    epi_tag = coord_tag(q.epicenter)
    preview =
        if qin == 1 { resolve_quake(spec, m.braced, q) }
        else { { collapsed: [], blocked: [] } }
    parts0 : List(Str)
    parts0 = []
    parts1 =
        if m.phase == "in_progress" and qin == 1 and is_braced(m, q.epicenter) {
            List.append(parts0, "QUAKE NEXT at ${epi_tag} - brace will block the wave")
        } else if m.phase == "in_progress" and qin == 1 {
            List.append(parts0, "QUAKE NEXT at ${epi_tag} - unbraced hub, wave will collapse ~ tiles")
        } else if m.phase == "in_progress" and qin == 2 and !is_braced(m, q.epicenter) {
            List.append(parts0, "quake in 2 at ${epi_tag} - hub unbraced")
        } else {
            parts0
        }
    parts2 =
        if m.phase == "in_progress" and List.contains(preview.collapsed, m.pos) {
            List.append(parts1, "you are in the collapse path - move!")
        } else {
            parts1
        }
    parts3 =
        if m.phase == "in_progress" and is_fault(spec, m.pos, m.shift, m.turns + 1) {
            List.append(parts2, "fault boulder moves onto you next turn")
        } else {
            parts2
        }
    parts4 =
        if m.phase == "in_progress" and m.integrity <= 30 {
            List.append(parts3, "integrity low ${m.integrity.to_str()}%")
        } else {
            parts3
        }
    parts5 =
        if m.phase == "in_progress" and m.air <= 12 {
            List.append(parts4, "air low ${m.air.to_str()} - tank T adds +12")
        } else {
            parts4
        }
    joined = List.fold(parts5, "", |acc, part| if acc == "" { part } else { "${acc} | ${part}" })
    if joined == "" { "" } else { "DANGER: ${joined}" }
}

# Why an action would fail right now, plus the valid command set. Derived
# from state (not stored) so snapshot replay stays exact; unknown input
# is a no-op and this line is the standing explanation.
feedback_line : Model -> Str
feedback_line = |m|
    if m.phase == "rescued" and m.stage < max_stage {
        "Stage clear - [next] advances, [reset] replays, 1-5 jumps. Unknown commands are ignored."
    } else if m.phase == "rescued" {
        "Campaign clear - [next] starts a new cycle (faults shifted), [reset] replays, 1-5 jumps. Unknown commands are ignored."
    } else if m.phase == "crushed" or m.phase == "out_of_air" {
        "Stage lost - [next] or [reset] retries this stage, 1-5 jumps. Unknown commands are ignored."
    } else if List.len(Str.to_utf8(m.path)) >= max_path_bytes {
        "Note: replay path full (${max_path_bytes.to_str()} bytes) - moves locked so the snapshot stays restorable; [reset] restarts. Unknown commands are ignored."
    } else if m.pos == 0 {
        "Note: b cannot brace the lift H - move onto a tile (ideally a quake hub) first. Unknown commands are ignored."
    } else if is_braced(m, m.pos) {
        "Note: already braced here - u undoes the last unlocked brace. Unknown commands are ignored."
    } else if m.braces == 0 and List.len(m.undo_stack) == 0 {
        "Note: no braces left and undo is locked/empty - play around the ~ forecast. Unknown commands are ignored."
    } else {
        "Commands: w a s d move/dig, x wait, b brace, u undo, hint advice (-25 score, forfeits Gold), next after rescue/retry, reset, 1-5 stage. Unknown commands are ignored."
    }

# Declared button row for the host controls deck; contextual per phase.
button_row : Model -> Str
button_row = |m|
    if m.phase == "in_progress" {
        "[w] [a] [s] [d] [x] [b] [u] [hint] [next] [reset]"
    } else {
        "[next] [reset] [1] [2] [3] [4] [5]"
    }

hint_line : Model -> Str
hint_line = |m| {
    spec = stage_spec(m.stage)
    md = medal(m)
    advice =
        if m.hints > 0 { suggestion(m) }
        else { "[hint] advice -25 score, forfeits Gold" }
    if m.phase == "rescued" and m.stage < max_stage {
        "S${m.stage.to_str()} rescued (${md}, ${m.integrity.to_str()}%)! N next stage | RESET replay"
    } else if m.phase == "rescued" {
        "Campaign clear ${stages_cleared_count(m).to_str()}/5 (${md})! N new cycle (faults shifted) | 1-5 stage | RESET replay"
    } else if m.phase == "crushed" {
        "Collapsed! Check O/+ and *~/= forecast. N/RESET retry stage."
    } else if m.phase == "out_of_air" {
        "Out of air! Tanks T add +12 once. N/RESET retry stage."
    } else if m.saved == 3 {
        "S${m.stage.to_str()} ${spec.name}: All crew aboard — return to H! | ${advice}"
    } else {
        q = next_quake(spec, m.shift, m.turns)
        qin = quake_in(spec, m.turns)
        qwarn = if qin == 1 { "QUAKE NEXT" } else { "Q in ${qin.to_str()}" }
        "S${m.stage.to_str()} ${spec.name} | ${qwarn}: ${dir_tag(q.dir)}@${coord_tag(q.epicenter)} mag${q.mag.to_str()} | ${advice}"
    }
}

header_line : Model -> Str
header_line = |m| {
    spec = stage_spec(m.stage)
    q = next_quake(spec, m.shift, m.turns)
    qin = quake_in(spec, m.turns)
    "FAULTLINE S${m.stage.to_str()}/5 AIR:${m.air.to_str()} CREW:${m.saved.to_str()}/3 BR:${m.braces.to_str()}(${m.braces_used.to_str()}/${spec.par_braces.to_str()}) INT:${m.integrity.to_str()}% Q:${qin.to_str()} ${dir_tag(q.dir)}"
}

view : Model -> Str
view = |m| {
    rows = List.fold(grid_rows(m), "", |acc, r| "${acc}\n${r}")
    danger = danger_line(m)
    danger_part = if danger == "" { "" } else { "\n${danger}" }
    "${header_line(m)}${rows}\n${goal_line(m)}${danger_part}\n${hint_line(m)}\n${feedback_line(m)}\n${button_row(m)}\nO/+ fault  * epicenter  ~/= quake/braced  % vein  R rubble  B strut  T air  # wall"
}

layout : Model, U64, U64 -> Str
layout = |m, width, _height|
    if width < 76 {
        view(m)
    } else {
        spec = stage_spec(m.stage)
        q = next_quake(spec, m.shift, m.turns)
        qin = quake_in(spec, m.turns)
        rows = grid_rows(m)
        danger = danger_line(m)
        danger_row = if danger == "" { "DANGER  none right now - watch the Q forecast" } else { danger }
        hint_row =
            if m.hints > 0 { suggestion(m) }
            else { "HINT    [hint] advice -25 score, forfeits Gold" }
        side = [
            "STAGE   ${m.stage.to_str()}/5 ${spec.name}  CLEAR ${stages_cleared_count(m).to_str()}/5",
            "CREW    ${m.saved.to_str()}/3 -> H  AIR ${m.air.to_str()}  TURN ${m.turns.to_str()}",
            "BRACES  ${m.braces.to_str()} left  used ${m.braces_used.to_str()} (par ${spec.par_braces.to_str()})  hub ${hub_braces_of(m).to_str()}/${spec.par_braces.to_str()}",
            "STRUCT  ${m.integrity.to_str()}%  blocked ${m.blocked_waves.to_str()}/${spec.par_braces.to_str()}  caves ${m.collapses.to_str()}",
            "QUAKE   in ${qin.to_str()}  ${dir_tag(q.dir)} @ ${coord_tag(q.epicenter)}  mag ${q.mag.to_str()}",
            "SCORE   ${score_of(m).to_str()}  MEDAL pace ${medal_pace(m)} (now ${medal(m)})  hints ${m.hints.to_str()}",
            "GOAL    rescue 3 miners, return to H; Gold = par hub braces proven, no cave-ins/hints",
            danger_row,
            hint_row,
        ]
        body = List.fold(
            List.repeat(0, 9),
            { idx: 0, text: "" },
            |acc, _tick| {
                left = match List.get(rows, acc.idx) { Ok(s) => s, Err(_) => "" }
                right = match List.get(side, acc.idx) { Ok(s) => s, Err(_) => "" }
                { idx: acc.idx + 1, text: "${acc.text}\n${left}   | ${right}" }
            },
        ).text
        "${header_line(m)}${body}\n${hint_line(m)} | ${button_row(m)}"
    }

wants : Model -> Str
wants = |_m| "{}"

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
    spec = stage_spec(m.stage)
    q = next_quake(spec, m.shift, m.turns)
    qin = quake_in(spec, m.turns)
    sc = score_of(m)
    md = medal(m)
    cl = stages_cleared_count(m)
    "{\"air\":${m.air.to_str()},\"saved\":${m.saved.to_str()},\"turns\":${m.turns.to_str()},\"stage\":${m.stage.to_str()},\"stages_cleared\":${cl.to_str()},\"braces\":${m.braces.to_str()},\"braces_used\":${m.braces_used.to_str()},\"par_braces\":${spec.par_braces.to_str()},\"integrity\":${m.integrity.to_str()},\"blocked\":${m.blocked_waves.to_str()},\"collapses\":${m.collapses.to_str()},\"hints\":${m.hints.to_str()},\"medal\":\"${md}\",\"quake_in\":${qin.to_str()},\"quake_vec\":\"${dir_tag(q.dir)}@${coord_tag(q.epicenter)}\",\"app_result\":{\"app_id\":\"faultline\",\"result_kind\":\"completion\",\"players\":[\"guide\"],\"outcome\":\"${m.phase}\",\"score\":${sc.to_str()},\"summary\":\"${m.saved.to_str()}/3 miners, ${m.phase} (${md}, S${m.stage.to_str()})\"}}"
}

pad2 : U64 -> Str
pad2 = |n| RocText.zero_pad(n, 2)

# F1<shift:2><path> preserves classic stage-1 replay saves.
# F2<stage:1><shift:2><cleared:2><path> encodes full multi-stage campaign state.
# Path bytes are w/a/s/d/x/b/u plus h for a paid hint; legacy saves without
# h restore exactly as before, and the 180-byte cap is unchanged.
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
id_raw_snapshot = |m|
    if m.stage == 1 and m.cleared == 0 {
        "F1${pad2(m.shift)}${m.path}"
    } else {
        "F2${m.stage.to_str()}${pad2(m.shift)}${pad2(m.cleared)}${m.path}"
    }

all_digits : List(U8) -> Bool
all_digits = |bytes| List.all(bytes, |b| b >= 48 and b <= 57)

parse_digits : List(U8) -> U64
parse_digits = |bytes|
    if all_digits(bytes) {
        match U64.from_str(RocText.text_of(bytes)) {
            Ok(n) => n
            Err(_) => 999
        }
    } else {
        999
    }

is_path_byte : U8 -> Bool
is_path_byte = |b|
    b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 98 or b == 117 or b == 104

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    prefix = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
    if prefix == "F1" and len >= 4 and len <= 4 + max_path_bytes {
        shift = parse_digits(List.sublist(bytes, { start: 2, len: 2 }))
        path_bytes = List.drop_first(bytes, 4)
        if shift < grid_w and List.all(path_bytes, is_path_byte) {
            m = List.fold(path_bytes, init_stage(1, shift, 0), |acc, b| update(acc, 1, RocText.text_of([b])))
            if snapshot(m) == text { m } else { init(0) }
        } else {
            init(0)
        }
    } else if prefix == "F2" and len >= 7 and len <= 7 + max_path_bytes {
        stage_num = parse_digits(List.sublist(bytes, { start: 2, len: 1 }))
        shift = parse_digits(List.sublist(bytes, { start: 3, len: 2 }))
        cl = parse_digits(List.sublist(bytes, { start: 5, len: 2 }))
        path_bytes = List.drop_first(bytes, 7)
        if stage_num >= 1 and stage_num <= max_stage and shift < grid_w and cl < 32 and List.all(path_bytes, is_path_byte) {
            m = List.fold(path_bytes, init_stage(stage_num, shift, cl), |acc, b| update(acc, 1, RocText.text_of([b])))
            if snapshot(m) == text { m } else { init(0) }
        } else {
            init(0)
        }
    } else {
        init(0)
    }
}

run : Model, List(Str) -> Model
run = |m, moves| List.fold(moves, m, |acc, key| update(acc, 1, key))

# Oracle 1: classic stage-1 map geometry, fault timing, air economy, and 40-turn rescue.
expect run(init(0), ["a", "w", "tick", "?"]) == init(0)
expect run(init(0), ["s", "d", "d", "d"]).pos == 15
expect run(init(0), ["d", "a", "d"]).air == 70
expect run(init(0), ["s", "s"]).phase == "in_progress"
expect run(init(0), ["s", "s", "x", "x", "x", "x", "x", "x", "x", "x", "x", "x", "x"]).phase == "crushed"
expect run(init(0), List.repeat("x", 74)).phase == "out_of_air"
expect run(init(0), ["d", "d", "s", "s"]).phase == "in_progress"
expect run(init(0), ["s", "s", "s", "s", "d", "d", "a", "d"]).air == 73

# The perimeter crosses the sliding lanes on turns 14, 30, 34 and 38.
first_leg = run(run(init(0), List.repeat("d", 12)), List.repeat("s", 4))
last_leg = run(run(first_leg, List.repeat("a", 11)), List.repeat("s", 4))
home = run(update(last_leg, 1, "a"), List.repeat("w", 8))

expect first_leg.saved == 2 and last_leg.saved == 3
expect home.phase == "rescued" and home.turns == 40 and home.pos == 0
expect update(home, 1, "d") == home and update(home, 1, "reset") == init(0)
expect restore(snapshot(last_leg)) == last_leg and restore(snapshot(home)) == home
expect restore(snapshot(run(init(12), ["d", "x"]))) == run(init(12), ["d", "x"])
expect restore("F113d") == init(0) and restore("F101!") == init(0)
expect restore("${snapshot(home)}x") == init(0)
expect Str.contains(records(home), "\"outcome\":\"rescued\"")

# Oracle 2: aftershock forecast matches actual cascade resolution deterministically.
s1 = stage_spec(1)
q0 = next_quake(s1, 0, 0)
expect quake_in(s1, 0) == 6 and quake_in(s1, 5) == 1
expect next_quake(s1, 0, 5) == q0
s1_after_q0 = run(init(0), List.repeat("x", 6))
expect s1_after_q0.collapses > 0 and s1_after_q0.integrity < 100
expect Str.contains(view(run(init(0), List.repeat("x", 5))), "QUAKE NEXT")

# Oracle 3: cascade determinism (identical inputs always produce identical collapse state).
expect run(init(3), List.repeat("x", 12)) == run(init(3), List.repeat("x", 12))
expect resolve_quake(s1, List.repeat(Bool.False, grid_cells), q0) == resolve_quake(s1, List.repeat(Bool.False, grid_cells), q0)

# Oracle 4: strategic bracing stops chain collapses and undo-last-brace refunds budget.
unbraced_res = resolve_quake(s1, List.repeat(Bool.False, grid_cells), q0)
braced_at_hub = resolve_quake(s1, set_flag(List.repeat(Bool.False, grid_cells), q0.epicenter, Bool.True), q0)
expect List.len(unbraced_res.collapsed) > 1
expect List.len(braced_at_hub.collapsed) == 0 and List.len(braced_at_hub.blocked) == 1

moved = run(init(0), ["s", "d"])
braced = update(moved, 1, "b")
expect braced.braces == moved.braces - 1 and braced.braces_used == 1 and is_braced(braced, moved.pos)
expect update(braced, 1, "b") == braced
undone = update(braced, 1, "u")
expect undone.braces == moved.braces and undone.braces_used == 0 and !is_braced(undone, moved.pos)
expect restore(snapshot(braced)) == braced and restore(snapshot(undone)) == undone

# Braces locked by a quake cannot be retroactively undone.
locked_state = run(braced, List.repeat("x", 6))
expect List.len(locked_state.undo_stack) == 0 and update(locked_state, 1, "u") == locked_state

# Oracle 5: multi-stage campaign (5 handcrafted stages, direct select, progression, F2 snapshots).
s2 = update(home, 1, "n")
expect s2.stage == 2 and s2.cleared == 1 and stages_cleared_count(s2) == 1
expect restore(snapshot(s2)) == s2
s3 = update(init_stage(1, 4, 3), 1, "3")
s4 = update(init_stage(1, 4, 7), 1, "4")
s5 = update(init_stage(1, 4, 15), 1, "5")
expect s3.stage == 3 and s4.stage == 4 and s5.stage == 5
expect update(init(4), 1, "5").stage == 1
expect stage_spec(3).quake_period == 4 and List.len(stage_spec(4).lanes) == 4 and stage_spec(5).braces == 6
expect restore(snapshot(run(s5, ["d", "b", "x"]))) == run(s5, ["d", "b", "x"])
expect restore("F260000") == init(0) and restore("F220032") == init(0) and restore("F220000!") == init(0)

# Oracle 6: Gold/Silver/Bronze medal ratings & structural integrity.
expect home.collapses == 12 and home.integrity == 40
expect medal(home) == "Bronze"
gold_home = { ..home, braces_used: 1, blocked_waves: 1, cave_ins: 0, braced: set_flag(home.braced, 96, Bool.True) }
silver_home = { ..home, braces_used: 2, integrity: 70, cave_ins: 0 }
expect medal(gold_home) == "Gold" and medal(silver_home) == "Silver" and medal(home) == "Bronze"
expect score_of(gold_home) > score_of(silver_home) and score_of(silver_home) > score_of(home)
expect Str.contains(records(gold_home), "\"medal\":\"Gold\"")
expect Str.contains(records(home), "\"medal\":\"Bronze\"")

# Oracle 7: live in-game brace intercepts quake #2 on turn 12, showing '=' preview before firing.
approach_hub = run(init(0), ["s", "s", "s", "s", "s", "d", "d", "d", "d", "b", "x", "x"])
expect quake_in(s1, approach_hub.turns) == 1 and approach_hub.pos == 69
expect Str.contains(view(run(init(0), ["s", "s", "s", "s", "s", "d", "d", "d", "d", "b", "a", "x"])), "=")
blocked_run = update(approach_hub, 1, "x")
unbraced_run = run(init(0), ["s", "s", "s", "s", "s", "d", "d", "d", "d", "x", "x", "x"])
expect blocked_run.blocked_waves == 1 and blocked_run.cave_ins == 0
expect blocked_run.collapses == 5 and unbraced_run.collapses == 8
expect blocked_run.integrity > unbraced_run.integrity

# Oracle 8: view/layout preserve 9-row board below header and widen cleanly at >= 76 cols.
narrow_lines = Str.split_on(view(init(0)), "\n")
wide_lines = Str.split_on(layout(init(0), 100, 24), "\n")
expect List.len(narrow_lines) >= 12
expect layout(init(0), 60, 24) == view(init(0))
expect Str.contains(layout(init(0), 100, 24), "| STAGE") and List.len(wide_lines) == 11

# Oracle 9: all 5 campaign stages pass geometry & reachability invariants.
stage_ok = |s| {
    sp = stage_spec(s)
    miners_ok = List.len(sp.miners) == 3 and List.all(sp.miners, |p| p > 0 and p < grid_cells and !is_seam(sp, p) and !is_fault_lane_row(sp, p))
    tanks_ok = List.all(sp.tanks, |p| p > 0 and p < grid_cells and !is_seam(sp, p))
    hubs_ok = List.len(sp.hubs) >= 4 and List.all(sp.hubs, |p| p > 0 and p < grid_cells and !is_seam(sp, p))
    lanes_ok = List.len(sp.lanes) >= 2 and List.all(sp.lanes, |l| l.row >= 1 and l.row <= 7 and l.speed >= 1)
    !is_seam(sp, 0) and miners_ok and tanks_ok and hubs_ok and lanes_ok
}
expect List.all([1, 2, 3, 4, 5], stage_ok)
expect restore(snapshot(run(update(init(2), 1, "2"), ["d", "s", "b", "u", "x"]))) == run(update(init(2), 1, "2"), ["d", "s", "b", "u", "x"])
expect restore(snapshot(run(update(init(7), 1, "4"), ["s", "b", "x", "x", "x", "x"]))) == run(update(init(7), 1, "4"), ["s", "b", "x", "x", "x", "x"])

# Gold is earned by par hub braces proven by blocked waves, not by an
# integrity level first-cycle quakes make unreachable; an untested hub
# brace is Silver. Moves also stop at the snapshot path cap, so a save
# can never be made unrestorable by playing on.
expect medal({ ..gold_home, blocked_waves: 0 }) == "Silver" and home.integrity == 40 and medal(gold_home) == "Gold"
expect {
    capped = run(init(0), List.concat(["s"], List.concat(List.fold(List.repeat(["b", "u"], 89), [], List.concat), ["b"])))
    List.len(Str.to_utf8(capped.path)) == max_path_bytes and update(capped, 1, "d") == capped and restore(snapshot(capped)) == capped
}

# Second pass: declared buttons, goal/score/medal pace, DANGER warnings,
# paid hint, next-after-loss / new-cycle wrap, and input feedback.
expect Str.contains(view(init(0)), "[w] [a] [s] [d] [x] [b] [u] [hint] [next] [reset]")
expect Str.contains(view(home), "[next] [reset] [1] [2] [3] [4] [5]")
expect Str.contains(view(init(0)), "Goal: crew 0/3 -> H") and Str.contains(view(init(0)), "Medal pace Gold")
expect medal_pace(init(0)) == "Gold" and medal_pace(home) == "Bronze"
expect Str.contains(layout(init(0), 100, 24), "SCORE") and Str.contains(layout(init(0), 100, 24), "[hint]")
expect Str.contains(view(run(init(0), List.repeat("x", 5))), "DANGER: QUAKE NEXT")
expect Str.contains(view(approach_hub), "brace will block the wave")
fresh_state = init(0)
low_integrity = { ..fresh_state, integrity: 20 }
low_air = { ..fresh_state, air: 5 }
expect Str.contains(view(low_integrity), "integrity low 20%")
expect Str.contains(view(low_air), "air low 5")
expect danger_line(init(0)) == ""

hinted = update(init(0), 1, "hint")
expect hinted.hints == 1 and hinted.path == "h" and snapshot(hinted) == "F100h"
expect restore(snapshot(hinted)) == hinted and restore("F100h") == hinted
expect Str.contains(view(hinted), "Hint: brace hub c5r3")
expect medal_pace(hinted) == "Silver"
expect medal({ ..gold_home, hints: 1 }) == "Silver"
expect score_of({ ..home, hints: 1 }) == score_of(home) - 25
expect update(home, 1, "hint") == home
expect Str.contains(records(hinted), "\"hints\":1")

crushed_state = run(init(0), ["s", "s", "x", "x", "x", "x", "x", "x", "x", "x", "x", "x", "x"])
expect crushed_state.phase == "crushed" and update(crushed_state, 1, "next") == init(0)
expect update(run(init(0), List.repeat("x", 74)), 1, "n") == init(0)
expect update(init(0), 1, "next") == init(0)
stage5_fresh = init_stage(5, 0, 0)
rescued5 = { ..stage5_fresh, phase: "rescued" }
new_cycle = update(rescued5, 1, "next")
expect new_cycle.stage == 1 and new_cycle.cleared == 16 and new_cycle.shift == 1 and new_cycle.phase == "in_progress"
expect restore(snapshot(new_cycle)) == new_cycle

expect update(init(0), 1, "bogus") == init(0)
expect Str.contains(view(init(0)), "Unknown commands are ignored")
expect Str.contains(view(init(0)), "cannot brace the lift H")
expect update(init(0), 1, "south") == update(init(0), 1, "s")
expect update(init(0), 1, "S") == update(init(0), 1, "s")
expect update(run(init(0), ["s"]), 1, "brace") == update(run(init(0), ["s"]), 1, "b")
expect update(init(0), 1, "help") == hinted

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
