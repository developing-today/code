import replay.Overlay
import rng.Rng
import json.JsonText
import lib.RocText
import primitives.Cohort

## Classic 6x12 gravity-chain falling-pair blob puzzler ("Puyo Puyo" / "Dr. Mario" inspired).
## Pure, zero-I/O, escape-free ASCII across all 8 platforms with:
## - 4 blob colors (R, G, B, Y) plus nuisance/stone blobs (#) in higher stages
## - Rotation (CW/CCW) with classic wall kicks and strict bounds checking
## - Independent-blob gravity when pairs split over ledges
## - BFS/flood-fill connected component detection for 4+ same-color pops
## - Adjacent nuisance clearing and escalating chain multipliers (1x, 4x, 8x, 16x, ...)
## - Stage (1..5), Endless, and Fever (pre-built 3-chain) modes
## - Deterministic seed (id-rng) and multi-attempt replay overlay (id-replay-overlay)
## - Canonical versioned CB1:<seed>:<count>:<tape> snapshot/restore
## - Declared state-aware Buttons: rows, GOAL line, grade at completion,
##   pause toggle, `next` after clear/top-out, DANGER stack warning
## - Paid, capped hints (debt at score 0); reset/seed preserve setup

Cell : [Empty, Red, Green, Blue, Yellow, Nuisance]
Dir : [Up, Right, Down, Left]
GameMode : [Stage, Endless, Fever]
Phase : [InProgress, Won, Lost]

Coord : { col : U64, row : U64 }

Pair : {
    col : U64,
    row : U64,
    dir : Dir,
    pivot : Cell,
    sat : Cell,
}

NextPair : {
    pivot : Cell,
    sat : Cell,
}

StageSpec : {
    stage : U64,
    name : Str,
    target_score : U64,
    nuisance_cells : List(Coord),
}

WaveResult : {
    board : List(Cell),
    popped_colors : U64,
    cleared_nuisance : U64,
}

CascadeResult : {
    board : List(Cell),
    chains : U64,
    popped_colors : U64,
    cleared_nuisance : U64,
    score_gained : U64,
    frames : List(Overlay.Frame),
}

HintMove : {
    col : U64,
    dir : Dir,
    score_gained : U64,
    chains : U64,
    nuisance_cleared : U64,
    heuristic : U64,
}

Model : {
    seed : U64,
    rng : U64,
    mode : GameMode,
    stage : U64,
    phase : Phase,
    paused : Bool,
    board : List(Cell),
    active : Pair,
    next : NextPair,
    score : U64,
    stage_score : U64,
    target_score : U64,
    max_chain : U64,
    last_chain : U64,
    pops : U64,
    nuisance_cleared : U64,
    pieces_locked : U64,
    hints_used : U64,
    hint_debt : U64,
    tick : U64,
    attempt_num : U64,
    current_frames : List(Overlay.Frame),
    overlay : Overlay.Timeline,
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
# Constants
# ---------------------------------------------------------------------------

well_cols : U64
well_cols = 6

well_rows : U64
well_rows = 12

well_size : U64
well_size = 72

spawn_col : U64
spawn_col = 2

spawn_row : U64
spawn_row = 1

# Tape bound. Consecutive host ticks merge into one `tick <n>` entry, so
# this covers a long run; restore rejects counts above it.
max_command_log : U64
max_command_log = 960

hint_cost : U64
hint_cost = 25

max_hints_per_board : U64
max_hints_per_board = 3

max_replay_attempts : U64
max_replay_attempts = 16

max_replay_frames : U64
max_replay_frames = 120

max_view_cols : U64
max_view_cols = 78

seed_modulus : U64
seed_modulus = 1000000

# ---------------------------------------------------------------------------
# Board & Cell Helpers
# ---------------------------------------------------------------------------

empty_board : List(Cell)
empty_board = List.repeat(Empty, well_size)

cell_idx : U64, U64 -> U64
cell_idx = |col, row| row * well_cols + col

in_bounds : U64, U64 -> Bool
in_bounds = |col, row| col < well_cols and row < well_rows

cell_at : List(Cell), U64, U64 -> Cell
cell_at = |board, col, row| {
    if in_bounds(col, row) {
        List.get(board, cell_idx(col, row)) ?? Empty
    } else {
        Nuisance
    }
}

list_set_or : List(a), U64, a -> List(a)
list_set_or = |list, idx, val| List.set(list, idx, val) ?? list

range_u64_loop : U64, U64, List(U64) -> List(U64)
range_u64_loop = |cur, end_excl, acc| {
    if cur >= end_excl {
        acc
    } else {
        range_u64_loop(cur + 1, end_excl, List.append(acc, cur))
    }
}

range_u64 : U64, U64 -> List(U64)
range_u64 = |start, end_excl| range_u64_loop(start, end_excl, [])

set_cell : List(Cell), U64, U64, Cell -> List(Cell)
set_cell = |board, col, row, cell| {
    if in_bounds(col, row) {
        list_set_or(board, cell_idx(col, row), cell)
    } else {
        board
    }
}

is_color : Cell -> Bool
is_color = |c| match c {
    Red => Bool.True
    Green => Bool.True
    Blue => Bool.True
    Yellow => Bool.True
    _ => Bool.False
}

count_nuisance : List(Cell) -> U64
count_nuisance = |board| {
    List.fold(board, 0, |acc, c| if c == Nuisance { acc + 1 } else { acc })
}

cell_color_char : Cell -> Str
cell_color_char = |c| match c {
    Empty => "."
    Red => "R"
    Green => "G"
    Blue => "B"
    Yellow => "Y"
    Nuisance => "#"
}

active_color_char : Cell -> Str
active_color_char = |c| match c {
    Red => "r"
    Green => "g"
    Blue => "b"
    Yellow => "y"
    _ => "?"
}

color_from_index : U64 -> Cell
color_from_index = |idx| match idx % 4 {
    0 => Red
    1 => Green
    2 => Blue
    _ => Yellow
}

# ---------------------------------------------------------------------------
# Stage Definitions & Preset Boards
# ---------------------------------------------------------------------------

stage_spec : U64 -> StageSpec
stage_spec = |stage| match stage {
    1 => {
        stage: 1,
        name: "Starter Well",
        target_score: 80,
        nuisance_cells: [],
    }
    2 => {
        stage: 2,
        name: "Pebble Floor",
        target_score: 160,
        nuisance_cells: [
            { col: 0, row: 11 },
            { col: 2, row: 11 },
            { col: 3, row: 11 },
            { col: 5, row: 11 },
        ],
    }
    3 => {
        stage: 3,
        name: "Twin Pillars",
        target_score: 280,
        nuisance_cells: [
            { col: 1, row: 11 },
            { col: 1, row: 10 },
            { col: 1, row: 9 },
            { col: 1, row: 8 },
            { col: 4, row: 11 },
            { col: 4, row: 10 },
            { col: 4, row: 9 },
            { col: 4, row: 8 },
        ],
    }
    4 => {
        stage: 4,
        name: "Checker Ridge",
        target_score: 400,
        nuisance_cells: [
            { col: 0, row: 11 },
            { col: 2, row: 11 },
            { col: 4, row: 11 },
            { col: 1, row: 10 },
            { col: 3, row: 10 },
            { col: 5, row: 10 },
            { col: 0, row: 9 },
            { col: 2, row: 9 },
            { col: 4, row: 9 },
            { col: 1, row: 8 },
            { col: 3, row: 8 },
            { col: 5, row: 8 },
        ],
    }
    _ => {
        stage: 5,
        name: "Stone Citadel",
        target_score: 600,
        nuisance_cells: [
            { col: 0, row: 11 },
            { col: 1, row: 11 },
            { col: 4, row: 11 },
            { col: 5, row: 11 },
            { col: 0, row: 10 },
            { col: 2, row: 10 },
            { col: 3, row: 10 },
            { col: 5, row: 10 },
            { col: 1, row: 9 },
            { col: 2, row: 9 },
            { col: 3, row: 9 },
            { col: 4, row: 9 },
            { col: 0, row: 8 },
            { col: 1, row: 8 },
            { col: 4, row: 8 },
            { col: 5, row: 8 },
        ],
    }
}

build_stage_board : U64 -> List(Cell)
build_stage_board = |stage| {
    spec = stage_spec(stage)
    List.fold(spec.nuisance_cells, empty_board, |b, pt| set_cell(b, pt.col, pt.row, Nuisance))
}

color_index : Cell -> U64
color_index = |c| match c {
    Red => 0
    Green => 1
    Blue => 2
    _ => 3
}

rotate_color : Cell, U64 -> Cell
rotate_color = |c, shift| {
    if is_color(c) {
        color_from_index(color_index(c) + shift)
    } else {
        c
    }
}

## Pre-built 3-chain stair pattern with an adjacent nuisance stone.
## The seed varies it (odd seeds mirror the well, colors rotate by
## seed % 4; seed 0 is the base form below) so a memorised drop from
## one seed does not solve every seed. The opening pair rotates with
## the board, so the chain is always triggerable.
build_fever_board : U64 -> List(Cell)
build_fever_board = |seed| {
    placements : List({ col : U64, row : U64, cell : Cell })
    placements = [
        # Row 11: B B G G G Y
        { col: 0, row: 11, cell: Blue },
        { col: 1, row: 11, cell: Blue },
        { col: 2, row: 11, cell: Green },
        { col: 3, row: 11, cell: Green },
        { col: 4, row: 11, cell: Green },
        { col: 5, row: 11, cell: Yellow },
        # Row 10: B . R R R #
        { col: 0, row: 10, cell: Blue },
        { col: 2, row: 10, cell: Red },
        { col: 3, row: 10, cell: Red },
        { col: 4, row: 10, cell: Red },
        { col: 5, row: 10, cell: Nuisance },
        # Row 9: . . G . . .
        { col: 2, row: 9, cell: Green },
        # Row 8: . . B . . .
        { col: 2, row: 8, cell: Blue },
    ]
    mirror = seed % 2 == 1
    List.fold(
        placements,
        empty_board,
        |b, p| set_cell(b, if mirror { well_cols - 1 - p.col } else { p.col }, p.row, rotate_color(p.cell, seed % 4)),
    )
}

# ---------------------------------------------------------------------------
# Deterministic RNG Helpers (via id-rng)
# ---------------------------------------------------------------------------

draw_pair : U64 -> { pair : NextPair, rng : U64 }
draw_pair = |rng0| {
    r1 = Rng.step(rng0)
    r2 = Rng.step(r1)
    {
        pair: {
            pivot: color_from_index(r1),
            sat: color_from_index(r2),
        },
        rng: r2,
    }
}

spawn_pair : NextPair -> Pair
spawn_pair = |np| {
    col: spawn_col,
    row: spawn_row,
    dir: Up,
    pivot: np.pivot,
    sat: np.sat,
}

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

init_with_mode : U64, GameMode, U64, Overlay.Timeline, U64 -> Model
init_with_mode = |seed, mode, raw_stage, overlay, attempt_num| {
    clean_seed = seed % seed_modulus
    stage = if raw_stage < 1 { 1 } else if raw_stage > 5 { 5 } else { raw_stage }
    mode_salt = match mode {
        Stage => stage * 131
        Endless => 7919
        Fever => 4243
    }
    rng0 = Rng.initialize(clean_seed + mode_salt)
    d1 = draw_pair(rng0)
    d2 = draw_pair(d1.rng)
    board = match mode {
        Stage => build_stage_board(stage)
        Endless => empty_board
        Fever => build_fever_board(clean_seed)
    }
    first_pair = match mode {
        Fever => {
            col: spawn_col,
            row: spawn_row,
            dir: Up,
            pivot: rotate_color(Red, clean_seed % 4),
            sat: rotate_color(Yellow, clean_seed % 4),
        }
        _ => spawn_pair(d1.pair)
    }
    target = match mode {
        Stage => stage_spec(stage).target_score
        Endless => 0
        Fever => 500
    }
    notice = match mode {
        Stage => "Stage ${stage.to_str()}: ${stage_spec(stage).name}. Target ${target.to_str()} pts."
        Endless => "Endless mode. Build 4+ matches and chain cascades!"
        Fever => "Fever chain ready! Clear the stone with a 2+ chain."
    }
    initial_frame : Overlay.Frame
    initial_frame = {
        tick: 0,
        x: U64.to_i64_wrap(first_pair.col),
        y: U64.to_i64_wrap(first_pair.row),
        state: "spawn",
    }
    {
        seed: clean_seed,
        rng: d2.rng,
        mode,
        stage,
        phase: InProgress,
        paused: Bool.False,
        board,
        active: first_pair,
        next: d2.pair,
        score: 0,
        stage_score: 0,
        target_score: target,
        max_chain: 0,
        last_chain: 0,
        pops: 0,
        nuisance_cleared: 0,
        pieces_locked: 0,
        hints_used: 0,
        hint_debt: 0,
        tick: 0,
        attempt_num,
        current_frames: [initial_frame],
        overlay,
        command_log: [],
        notice,
        inspect: "",
        difficulty: "normal",
    }
}

init : U64 -> Model
init = |seed| init_with_mode(seed, Stage, 1, Overlay.empty_with_cap(max_replay_attempts), 1)

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Rotation, Bounds & Wall Kicks
# ---------------------------------------------------------------------------

rotate_cw : Dir -> Dir
rotate_cw = |dir| match dir {
    Up => Right
    Right => Down
    Down => Left
    Left => Up
}

rotate_ccw : Dir -> Dir
rotate_ccw = |dir| match dir {
    Up => Left
    Left => Down
    Down => Right
    Right => Up
}

dir_name : Dir -> Str
dir_name = |dir| match dir {
    Up => "Up"
    Right => "Right"
    Down => "Down"
    Left => "Left"
}

sat_pos : U64, U64, Dir -> Try(Coord, [OutOfBounds])
sat_pos = |col, row, dir| match dir {
    Up => if row == 0 { Err(OutOfBounds) } else { Ok({ col, row: row - 1 }) }
    Right => if col + 1 >= well_cols { Err(OutOfBounds) } else { Ok({ col: col + 1, row }) }
    Down => if row + 1 >= well_rows { Err(OutOfBounds) } else { Ok({ col, row: row + 1 }) }
    Left => if col == 0 { Err(OutOfBounds) } else { Ok({ col: col - 1, row }) }
}

## Opposite of satellite offset: classic Puyo Puyo single-step wall/obstacle kick.
kick_pivot : U64, U64, Dir -> Try(Coord, [OutOfBounds])
kick_pivot = |col, row, dir| match dir {
    Up => if row + 1 >= well_rows { Err(OutOfBounds) } else { Ok({ col, row: row + 1 }) }
    Right => if col == 0 { Err(OutOfBounds) } else { Ok({ col: col - 1, row }) }
    Down => if row == 0 { Err(OutOfBounds) } else { Ok({ col, row: row - 1 }) }
    Left => if col + 1 >= well_cols { Err(OutOfBounds) } else { Ok({ col: col + 1, row }) }
}

can_place : List(Cell), U64, U64, Dir -> Bool
can_place = |board, col, row, dir| {
    if !in_bounds(col, row) or cell_at(board, col, row) != Empty {
        Bool.False
    } else {
        match sat_pos(col, row, dir) {
            Ok(sp) => in_bounds(sp.col, sp.row) and cell_at(board, sp.col, sp.row) == Empty
            Err(_) => Bool.False
        }
    }
}

try_rotate : List(Cell), Pair, Dir -> Try({ pair : Pair, kicked : Bool }, [Blocked])
try_rotate = |board, pair, next_dir| {
    if can_place(board, pair.col, pair.row, next_dir) {
        Ok({ pair: { ..pair, dir: next_dir }, kicked: Bool.False })
    } else {
        match kick_pivot(pair.col, pair.row, next_dir) {
            Ok(kp) =>
                if can_place(board, kp.col, kp.row, next_dir) {
                    Ok({ pair: { ..pair, col: kp.col, row: kp.row, dir: next_dir }, kicked: Bool.True })
                } else {
                    Err(Blocked)
                }
            Err(_) => Err(Blocked)
        }
    }
}

drop_pair_row : List(Cell), U64, U64, Dir -> U64
drop_pair_row = |board, col, row, dir| {
    if can_place(board, col, row + 1, dir) {
        drop_pair_row(board, col, row + 1, dir)
    } else {
        row
    }
}

place_pair_on_board : List(Cell), Pair -> List(Cell)
place_pair_on_board = |board, pair| {
    b1 = set_cell(board, pair.col, pair.row, pair.pivot)
    match sat_pos(pair.col, pair.row, pair.dir) {
        Ok(sp) => set_cell(b1, sp.col, sp.row, pair.sat)
        Err(_) => b1
    }
}

# ---------------------------------------------------------------------------
# Independent-Blob Gravity
# ---------------------------------------------------------------------------

compact_column : List(Cell), U64, U64, U64, List(Cell) -> List(Cell)
compact_column = |src, col, read_row, write_row, dst| {
    c = cell_at(src, col, read_row)
    next_dst = if c != Empty { set_cell(dst, col, write_row, c) } else { dst }
    next_write = if c != Empty and write_row > 0 { write_row - 1 } else { write_row }
    if read_row == 0 {
        next_dst
    } else {
        compact_column(src, col, read_row - 1, next_write, next_dst)
    }
}

apply_gravity : List(Cell) -> List(Cell)
apply_gravity = |board| {
    apply_gravity_col(board, 0, empty_board)
}

apply_gravity_col : List(Cell), U64, List(Cell) -> List(Cell)
apply_gravity_col = |src, col, dst| {
    if col >= well_cols {
        dst
    } else {
        updated = compact_column(src, col, well_rows - 1, well_rows - 1, dst)
        apply_gravity_col(src, col + 1, updated)
    }
}

# ---------------------------------------------------------------------------
# BFS / Flood-Fill 4+ Same-Color Pop & Adjacent Nuisance Clearing
# ---------------------------------------------------------------------------

orthogonal_neighbors : U64 -> List(U64)
orthogonal_neighbors = |idx| {
    col = idx % well_cols
    row = idx / well_cols
    n0 = if row > 0 { [idx - well_cols] } else { [] }
    n1 = if row + 1 < well_rows { List.append(n0, idx + well_cols) } else { n0 }
    n2 = if col > 0 { List.append(n1, idx - 1) } else { n1 }
    if col + 1 < well_cols { List.append(n2, idx + 1) } else { n2 }
}

bfs_component : List(Cell), Cell, List(U64), U64, List(U64), List(Bool) -> { comp : List(U64), visited : List(Bool) }
bfs_component = |board, color, queue, head, comp, visited| {
    if head >= List.len(queue) {
        { comp, visited }
    } else {
        cur = List.get(queue, head) ?? 0
        step = List.fold(
            orthogonal_neighbors(cur),
            { queue, comp, visited },
            |acc, nb| {
                seen = List.get(acc.visited, nb) ?? Bool.True
                cell = List.get(board, nb) ?? Empty
                if !seen and cell == color {
                    {
                        queue: List.append(acc.queue, nb),
                        comp: List.append(acc.comp, nb),
                        visited: list_set_or(acc.visited, nb, Bool.True),
                    }
                } else {
                    acc
                }
            },
        )
        bfs_component(board, color, step.queue, head + 1, step.comp, step.visited)
    }
}

find_pop_mask_loop : List(Cell), U64, List(Bool), List(Bool) -> List(Bool)
find_pop_mask_loop = |board, idx, visited, pop_mask| {
    if idx >= well_size {
        pop_mask
    } else {
        seen = List.get(visited, idx) ?? Bool.True
        cell = List.get(board, idx) ?? Empty
        if seen or !is_color(cell) {
            find_pop_mask_loop(board, idx + 1, visited, pop_mask)
        } else {
            v0 = list_set_or(visited, idx, Bool.True)
            res = bfs_component(board, cell, [idx], 0, [idx], v0)
            next_mask = if List.len(res.comp) >= 4 {
                List.fold(res.comp, pop_mask, |m, p_idx| list_set_or(m, p_idx, Bool.True))
            } else {
                pop_mask
            }
            find_pop_mask_loop(board, idx + 1, res.visited, next_mask)
        }
    }
}

find_pop_mask : List(Cell) -> List(Bool)
find_pop_mask = |board| {
    find_pop_mask_loop(board, 0, List.repeat(Bool.False, well_size), List.repeat(Bool.False, well_size))
}

clear_wave : List(Cell) -> WaveResult
clear_wave = |board| {
    pop_mask = find_pop_mask(board)
    res = List.fold(
        range_u64(0, well_size),
        { next_board: board, popped_colors: 0, cleared_nuisance: 0 },
        |acc, idx| {
            is_pop = List.get(pop_mask, idx) ?? Bool.False
            cell = List.get(board, idx) ?? Empty
            if is_pop {
                {
                    next_board: list_set_or(acc.next_board, idx, Empty),
                    popped_colors: acc.popped_colors + 1,
                    cleared_nuisance: acc.cleared_nuisance,
                }
            } else if cell == Nuisance and List.any(orthogonal_neighbors(idx), |nb| List.get(pop_mask, nb) ?? Bool.False) {
                {
                    next_board: list_set_or(acc.next_board, idx, Empty),
                    popped_colors: acc.popped_colors,
                    cleared_nuisance: acc.cleared_nuisance + 1,
                }
            } else {
                acc
            }
        },
    )
    {
        board: res.next_board,
        popped_colors: res.popped_colors,
        cleared_nuisance: res.cleared_nuisance,
    }
}

# ---------------------------------------------------------------------------
# Escalating Chain Cascade Multipliers (1x, 4x, 8x, 16x, 32x, ...)
# ---------------------------------------------------------------------------

chain_multiplier : U64 -> U64
chain_multiplier = |step| {
    if step <= 1 {
        1
    } else if step >= 20 {
        1048576
    } else {
        pow2_mult(step - 2, 4)
    }
}

pow2_mult : U64, U64 -> U64
pow2_mult = |remaining, acc| {
    if remaining == 0 { acc } else { pow2_mult(remaining - 1, acc * 2) }
}

wave_points : U64, U64, U64 -> U64
wave_points = |popped_colors, cleared_nuisance, chain_step| {
    base = popped_colors * 10 + cleared_nuisance * 15
    base * chain_multiplier(chain_step)
}

resolve_cascades_loop : List(Cell), U64, U64, U64, U64, U64, U64, List(Overlay.Frame) -> CascadeResult
resolve_cascades_loop = |board, chain_step, popped_acc, nuis_acc, score_acc, tick, pivot_col, frames| {
    if chain_step > 32 {
        {
            board,
            chains: chain_step - 1,
            popped_colors: popped_acc,
            cleared_nuisance: nuis_acc,
            score_gained: score_acc,
            frames,
        }
    } else {
        wave = clear_wave(board)
        if wave.popped_colors == 0 {
            {
                board,
                chains: chain_step - 1,
                popped_colors: popped_acc,
                cleared_nuisance: nuis_acc,
                score_gained: score_acc,
                frames,
            }
        } else {
            pts = wave_points(wave.popped_colors, wave.cleared_nuisance, chain_step)
            settled = apply_gravity(wave.board)
            ev_frame : Overlay.Frame
            ev_frame = {
                tick: tick + chain_step,
                x: U64.to_i64_wrap(pivot_col),
                y: U64.to_i64_wrap(chain_step),
                state: "chain_${chain_step.to_str()}",
            }
            resolve_cascades_loop(
                settled,
                chain_step + 1,
                popped_acc + wave.popped_colors,
                nuis_acc + wave.cleared_nuisance,
                score_acc + pts,
                tick,
                pivot_col,
                List.append(frames, ev_frame),
            )
        }
    }
}

resolve_cascades : List(Cell), U64, U64 -> CascadeResult
resolve_cascades = |board, tick, pivot_col| {
    settled = apply_gravity(board)
    resolve_cascades_loop(settled, 1, 0, 0, 0, tick, pivot_col, [])
}

# ---------------------------------------------------------------------------
# Replay Overlay Recording Helpers
# ---------------------------------------------------------------------------

append_frame : List(Overlay.Frame), Overlay.Frame -> List(Overlay.Frame)
append_frame = |frames, frame| {
    if List.len(frames) >= max_replay_frames {
        frames
    } else {
        List.append(frames, frame)
    }
}

append_frames : List(Overlay.Frame), List(Overlay.Frame) -> List(Overlay.Frame)
append_frames = |base, extra| {
    List.fold(extra, base, |acc, f| append_frame(acc, f))
}

commit_attempt : Model, Overlay.Outcome -> Model
commit_attempt = |m, outcome| {
    label_mode = mode_slug(m.mode)
    attempt : Overlay.Attempt
    attempt = {
        attempt_id: "a${m.attempt_num.to_str()}",
        player_id: "p1",
        label: "${label_mode}-s${m.stage.to_str()}-#${m.attempt_num.to_str()}",
        seed: m.seed,
        frames: m.current_frames,
        outcome,
    }
    {
        ..m,
        overlay: Overlay.add_attempt(m.overlay, attempt),
        attempt_num: m.attempt_num + 1,
    }
}

## Completion grade from the (hint-adjusted) score. Target modes grade
## against the target; endless against fixed survival thresholds. A win
## with a 3+ chain is an S even at the bare target.
grade_for : U64, U64, U64, Bool -> Str
grade_for = |score, target, max_chain, won| {
    if target > 0 {
        pct = score * 100 / target
        if pct >= 180 or (won and max_chain >= 3 and pct >= 100) {
            "S"
        } else if pct >= 140 {
            "A"
        } else if pct >= 110 {
            "B"
        } else if pct >= 80 {
            "C"
        } else if pct >= 40 {
            "D"
        } else {
            "F"
        }
    } else if score >= 1500 {
        "S"
    } else if score >= 1000 {
        "A"
    } else if score >= 600 {
        "B"
    } else if score >= 300 {
        "C"
    } else if score >= 100 {
        "D"
    } else {
        "F"
    }
}

grade_letter : Model -> Str
grade_letter = |m| {
    effective = m.score - if m.hint_debt < m.score { m.hint_debt } else { m.score }
    grade_for(effective, m.target_score, m.max_chain, m.phase == Won)
}

# ---------------------------------------------------------------------------
# Lock Piece, Check Win / Top-Out, Spawn Next
# ---------------------------------------------------------------------------

is_topped_out : List(Cell) -> Bool
# Top-out is spawn blockage, not just row 0: if either spawn cell (col 2,
# rows 0-1) is settled, the next pair cannot enter and must not overwrite it.
is_topped_out = |board| !can_place(board, spawn_col, spawn_row, Up)

lock_active_pair : Model -> Model
lock_active_pair = |m| {
    raw_placed = place_pair_on_board(m.board, m.active)
    casc = resolve_cascades(raw_placed, m.tick, m.active.col)
    # Hint debt is repaid out of this lock's gains before score grows.
    # The stage-clear check uses stage_score, so debt never makes a
    # clear unreachable; it only lowers the score/grade.
    debt_paid = if m.hint_debt < casc.score_gained { m.hint_debt } else { casc.score_gained }
    remaining_debt = m.hint_debt - debt_paid
    provisional_score = m.score + (casc.score_gained - debt_paid)
    new_stage_score = m.stage_score + casc.score_gained
    new_max_chain = if casc.chains > m.max_chain { casc.chains } else { m.max_chain }
    new_pops = m.pops + casc.popped_colors
    new_nuis_cleared = m.nuisance_cleared + casc.cleared_nuisance
    new_locked = m.pieces_locked + 1
    new_tick = m.tick + 1 + casc.chains
    lock_frame : Overlay.Frame
    lock_frame = {
        tick: m.tick + 1,
        x: U64.to_i64_wrap(m.active.col),
        y: U64.to_i64_wrap(m.active.row),
        state: if casc.chains > 0 { "pop" } else { "lock" },
    }
    frames1 = append_frames(append_frame(m.current_frames, lock_frame), casc.frames)
    nuis_left = count_nuisance(casc.board)
    won = match m.mode {
        Stage => nuis_left == 0 and new_stage_score >= m.target_score
        Fever => nuis_left == 0 and casc.chains >= 2 and new_stage_score >= m.target_score
        Endless => Bool.False
    }
    topped = is_topped_out(casc.board)
    # At a terminal lock any unpaid hint debt settles against the score
    # (floored at 0) so the final score/grade cannot dodge it.
    terminal = won or topped
    debt_settled = if terminal and remaining_debt < provisional_score { remaining_debt } else if terminal { provisional_score } else { 0 }
    new_score = provisional_score - debt_settled
    new_hint_debt = if terminal { 0 } else { remaining_debt }
    grade = grade_for(new_score, m.target_score, new_max_chain, won)
    chain_note = if casc.chains == 0 {
        "Locked pair at col ${m.active.col.to_str()}."
    } else if casc.cleared_nuisance > 0 {
        "${casc.chains.to_str()}-CHAIN! Popped ${casc.popped_colors.to_str()} + ${casc.cleared_nuisance.to_str()} stones (+${casc.score_gained.to_str()})."
    } else {
        "${casc.chains.to_str()}-CHAIN! Popped ${casc.popped_colors.to_str()} blobs (+${casc.score_gained.to_str()})."
    }
    base = {
        ..m,
        board: casc.board,
        score: new_score,
        stage_score: new_stage_score,
        max_chain: new_max_chain,
        last_chain: casc.chains,
        pops: new_pops,
        nuisance_cleared: new_nuis_cleared,
        pieces_locked: new_locked,
        hint_debt: new_hint_debt,
        tick: new_tick,
        current_frames: frames1,
    }
    if won {
        win_note = if m.mode == Fever {
            "FEVER CLEAR! ${casc.chains.to_str()}-chain, score ${new_score.to_str()}, grade ${grade}! Type 'next'."
        } else {
            "STAGE ${m.stage.to_str()} CLEAR! Score ${new_score.to_str()}, grade ${grade}! Type 'next'."
        }
        commit_attempt({ ..base, phase: Won, notice: clip_str(win_note, 74) }, Cleared)
    } else if topped {
        fail_info : Overlay.FailureInfo
        fail_info = {
            tick: new_tick,
            x: U64.to_i64_wrap(spawn_col),
            y: 0,
            cause: "top_out",
        }
        commit_attempt(
            {
                ..base,
                phase: Lost,
                notice: "TOP OUT! Score ${new_score.to_str()}, grade ${grade}. Type 'next' to retry.",
            },
            Failed(fail_info),
        )
    } else {
        drawn = draw_pair(m.rng)
        {
            ..base,
            active: spawn_pair(m.next),
            next: drawn.pair,
            rng: drawn.rng,
            notice: clip_str(chain_note, 74),
        }
    }
}

# ---------------------------------------------------------------------------
# Deterministic Greedy Hint Engine
# ---------------------------------------------------------------------------

count_color_adjacencies : List(Cell) -> U64
count_color_adjacencies = |board| {
    List.fold(
        range_u64(0, well_size),
        0,
        |acc, idx| {
            c = List.get(board, idx) ?? Empty
            if !is_color(c) {
                acc
            } else {
                col = idx % well_cols
                row = idx / well_cols
                right_match = if col + 1 < well_cols and (List.get(board, idx + 1) ?? Empty) == c { 1 } else { 0 }
                down_match = if row + 1 < well_rows and (List.get(board, idx + well_cols) ?? Empty) == c { 1 } else { 0 }
                acc + right_match + down_match
            }
        },
    )
}

evaluate_hint_candidate : Model, U64, Dir -> Try(HintMove, [Invalid])
evaluate_hint_candidate = |m, col, dir| {
    start_row = if dir == Up { 1 } else { 0 }
    if !can_place(m.board, col, start_row, dir) {
        Err(Invalid)
    } else {
        lock_row = drop_pair_row(m.board, col, start_row, dir)
        placed = place_pair_on_board(m.board, { ..m.active, col, row: lock_row, dir })
        casc = resolve_cascades(placed, 0, col)
        adj = count_color_adjacencies(casc.board)
        height_bonus = lock_row * 3
        heur = casc.score_gained * 100 + casc.chains * 500 + casc.cleared_nuisance * 200 + adj * 20 + height_bonus
        Ok({
            col,
            dir,
            score_gained: casc.score_gained,
            chains: casc.chains,
            nuisance_cleared: casc.cleared_nuisance,
            heuristic: heur,
        })
    }
}

compute_hint : Model -> Try(HintMove, [None])
compute_hint = |m| {
    dirs = [Up, Right, Down, Left]
    cols = range_u64(0, well_cols)
    List.fold(dirs, Err(None), |best_outer, dir| {
        List.fold(cols, best_outer, |best, col| {
            match evaluate_hint_candidate(m, col, dir) {
                Err(_) => best
                Ok(cand) => match best {
                    Err(_) => Ok(cand)
                    Ok(cur) => if cand.heuristic > cur.heuristic { Ok(cand) } else { best }
                }
            }
        })
    })
}

# ---------------------------------------------------------------------------
# Command Handling
# ---------------------------------------------------------------------------

mode_slug : GameMode -> Str
mode_slug = |mode| match mode {
    Stage => "stage"
    Endless => "endless"
    Fever => "fever"
}

phase_slug : Phase -> Str
phase_slug = |phase| match phase {
    InProgress => "in_progress"
    Won => "won"
    Lost => "lost"
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| b != 58 and b != 59 and b != 10 and b != 13)
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

tick_entry_count : Str -> U64
tick_entry_count = |entry| {
    if entry == "tick" {
        1
    } else if Str.starts_with(entry, "tick ") {
        match RocText.canonical_u64(List.get(Str.split_on(entry, " "), 1) ?? "") {
            Ok(n) => n
            Err(_) => 0
        }
    } else {
        0
    }
}

## Record the canonical command on the tape. Consecutive host ticks
## merge into one `tick <n>` entry so a real-time host cannot flood
## the bounded tape; replaying `tick <n>` applies n ticks in order.
record_cmd : Model, Str -> Model
record_cmd = |m, raw_cmd| {
    clean = sanitize_cmd(raw_cmd)
    log_len = List.len(m.command_log)
    added_ticks = tick_entry_count(clean)
    last_entry = if log_len == 0 { "" } else { List.get(m.command_log, log_len - 1) ?? "" }
    last_ticks = tick_entry_count(last_entry)
    if clean == "" {
        m
    } else if added_ticks > 0 and added_ticks <= 10000 and last_ticks > 0 {
        total = last_ticks + added_ticks
        merged = "tick ${(if total > 10000 { 10000 } else { total }).to_str()}"
        { ..m, command_log: list_set_or(m.command_log, log_len - 1, merged) }
    } else if log_len >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, clean) }
    }
}

clip_str : Str, U64 -> Str
clip_str = |s, max_len| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= max_len {
        s
    } else {
        clipped = List.sublist(bytes, { start: 0, len: max_len })
        match Str.from_utf8(clipped) {
            Ok(out) => out
            Err(_) => s
        }
    }
}

archive_if_active : Model, Str -> Model
archive_if_active = |m, cause| {
    if m.phase == InProgress and m.pieces_locked > 0 {
        fail_info : Overlay.FailureInfo
        fail_info = {
            tick: m.tick,
            x: U64.to_i64_wrap(m.active.col),
            y: U64.to_i64_wrap(m.active.row),
            cause,
        }
        commit_attempt(m, Failed(fail_info))
    } else {
        m
    }
}

switch_board : Model, GameMode, U64 -> Model
switch_board = |m, next_mode, next_stage| {
    archived = archive_if_active(m, "switched")
    fresh = init_with_mode(m.seed, next_mode, next_stage, archived.overlay, archived.attempt_num)
    { ..fresh, command_log: m.command_log }
}

## Reset restarts the SAME setup (seed/mode/stage), archiving a live
## attempt and keeping the overlay record and tape. It must not wipe
## the player back to stage 1 or erase their record.
cmd_reset : Model -> Model
cmd_reset = |m| {
    fresh = switch_board(m, m.mode, m.stage)
    { ..fresh, notice: clip_str("Reset. ${fresh.notice}", 74) }
}

## Tape prefix that rebuilds the current mode/stage from init(seed),
## so a re-seeded game still snapshot/restores to the same setup.
setup_log : Model -> List(Str)
setup_log = |m| match m.mode {
    Stage => if m.stage == 1 { [] } else { ["stage ${m.stage.to_str()}"] }
    Endless =>
        if m.stage == 1 {
            ["mode endless"]
        } else {
            ["stage ${m.stage.to_str()}", "mode endless"]
        }
    Fever =>
        if m.stage == 1 {
            ["mode fever"]
        } else {
            ["stage ${m.stage.to_str()}", "mode fever"]
        }
}

## Re-seed keeps the current mode/stage; the fresh tape starts with
## the setup prefix so restore reproduces this exact setup.
cmd_seed : Model, U64 -> Model
cmd_seed = |m, new_seed| {
    fresh = init_with_mode(new_seed, m.mode, m.stage, Overlay.empty_with_cap(max_replay_attempts), 1)
    { ..fresh, command_log: setup_log(m) }
}

cmd_move_horiz : Model, I64 -> Model
cmd_move_horiz = |m, delta| {
    target_opt = if delta < 0 {
        if m.active.col == 0 { Err(Blocked) } else { Ok(m.active.col - 1) }
    } else {
        if m.active.col + 1 >= well_cols { Err(Blocked) } else { Ok(m.active.col + 1) }
    }
    match target_opt {
        Err(_) => { ..m, notice: "Blocked by wall." }
        Ok(nc) =>
            if can_place(m.board, nc, m.active.row, m.active.dir) {
                next_tick = m.tick + 1
                f : Overlay.Frame
                f = { tick: next_tick, x: U64.to_i64_wrap(nc), y: U64.to_i64_wrap(m.active.row), state: "move" }
                {
                    ..m,
                    active: { ..m.active, col: nc },
                    tick: next_tick,
                    current_frames: append_frame(m.current_frames, f),
                    notice: "Moved to col ${nc.to_str()}.",
                }
            } else {
                { ..m, notice: "Blocked by stack." }
            }
    }
}

cmd_rotate : Model, Bool -> Model
cmd_rotate = |m, cw| {
    next_dir = if cw { rotate_cw(m.active.dir) } else { rotate_ccw(m.active.dir) }
    label = if cw { "CW" } else { "CCW" }
    match try_rotate(m.board, m.active, next_dir) {
        Err(_) => { ..m, notice: "Rotation ${label} blocked." }
        Ok(res) => {
            next_tick = m.tick + 1
            kick_tag = if res.kicked { " (kicked)" } else { "" }
            f : Overlay.Frame
            f = {
                tick: next_tick,
                x: U64.to_i64_wrap(res.pair.col),
                y: U64.to_i64_wrap(res.pair.row),
                state: if res.kicked { "kick" } else { "rot" },
            }
            {
                ..m,
                active: res.pair,
                tick: next_tick,
                current_frames: append_frame(m.current_frames, f),
                notice: "Rotated ${label} -> ${dir_name(next_dir)}${kick_tag}.",
            }
        }
    }
}

cmd_down : Model -> Model
cmd_down = |m| {
    next_row = m.active.row + 1
    if can_place(m.board, m.active.col, next_row, m.active.dir) {
        next_tick = m.tick + 1
        f : Overlay.Frame
        f = { tick: next_tick, x: U64.to_i64_wrap(m.active.col), y: U64.to_i64_wrap(next_row), state: "down" }
        {
            ..m,
            active: { ..m.active, row: next_row },
            tick: next_tick,
            current_frames: append_frame(m.current_frames, f),
            notice: "Soft drop to row ${next_row.to_str()}.",
        }
    } else {
        lock_active_pair(m)
    }
}

cmd_drop : Model -> Model
cmd_drop = |m| {
    lock_row = drop_pair_row(m.board, m.active.col, m.active.row, m.active.dir)
    dropped = { ..m, active: { ..m.active, row: lock_row } }
    lock_active_pair(dropped)
}

## Paid, capped hint oracle: hint_cost per use, at most
## max_hints_per_board per board. Paid from score when possible; any
## shortfall becomes hint_debt repaid from future lock gains. A hint
## with no legal drop, or past the cap, is refused free of charge.
cmd_hint : Model -> Model
cmd_hint = |m| {
    if m.hints_used >= max_hints_per_board {
        {
            ..m,
            notice: "No hints left this board (${max_hints_per_board.to_str()} max).",
        }
    } else {
        match compute_hint(m) {
            Err(_) => { ..m, notice: "Hint: no legal drop found (not charged)." }
            Ok(h) => {
                paid = if m.score < hint_cost { m.score } else { hint_cost }
                used = m.hints_used + 1
                left = max_hints_per_board - used
                charged = {
                    ..m,
                    score: m.score - paid,
                    hint_debt: m.hint_debt + (hint_cost - paid),
                    hints_used: used,
                }
                if h.chains > 0 {
                    { ..charged, notice: clip_str("Hint (-${hint_cost.to_str()}): col ${h.col.to_str()}, rot ${dir_name(h.dir)} (+${h.score_gained.to_str()}, ${h.chains.to_str()}-chain). ${left.to_str()} left.", 74) }
                } else {
                    { ..charged, notice: clip_str("Hint (-${hint_cost.to_str()}): col ${h.col.to_str()}, rot ${dir_name(h.dir)} (stack/pair). ${left.to_str()} left.", 74) }
                }
            }
        }
    }
}

tick_gravity : Model, U64 -> Model
tick_gravity = |m, steps| {
    if steps == 0 or m.phase != InProgress {
        m
    } else {
        tick_gravity(cmd_down(m), steps - 1)
    }
}

## `next` after Won: next stage; after stage 5 / Fever clear, fast
## Endless (stage 5 gravity: 2 rows per tick) as the escalation.
## `next` after Lost: retry the same mode/stage. Recorded on the tape via
## dispatch, so snapshot replay reproduces it; switch_board keeps the log
## and overlay (the finished attempt was already committed on win/loss).
cmd_next : Model -> Model
cmd_next = |m| {
    if m.phase == InProgress {
        { ..m, inspect: "", notice: "'next' works after a clear or top-out." }
    } else if m.phase == Lost {
        switch_board(m, m.mode, m.stage)
    } else if m.mode == Stage and m.stage < 5 {
        switch_board(m, Stage, m.stage + 1)
    } else {
        fresh = switch_board(m, Endless, 5)
        { ..fresh, notice: "Fast endless! Gravity is 2 rows per tick." }
    }
}

## Input canonicalisation, applied before dispatch AND before recording,
## so the tape (and snapshot) only ever holds the plain canonical verb:
## case-insensitive, whitespace/`;`/`:`-separated, bracketed button
## labels and one-letter aliases all fold to the same command.
normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    bytes = List.map(
        Str.to_utf8(RocText.lowercase(Str.trim(raw))),
        |b| if b == 59 or b == 58 or b == 9 or b == 13 or b == 10 or b == 33 or b == 46 or b == 44 { 32 } else { b },
    )
    spaced = match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
    Str.join_with(List.keep_if(Str.split_on(spaced, " "), |p| p != ""), " ")
}

canonical_token : Str -> Str
canonical_token = |tok| {
    if tok == "left" or tok == "l" or tok == "a" or tok == "<" or tok == "[<]" or tok == "[left]" or tok == "(left)" {
        "left"
    } else if tok == "right" or tok == "r" or tok == "d" or tok == ">" or tok == "[>]" or tok == "[right]" or tok == "(right)" {
        "right"
    } else if tok == "rot" or tok == "cw" or tok == "w" or tok == "rotate" or tok == "[rot]" or tok == "[cw]" or tok == "(rot)" {
        "rot"
    } else if tok == "ccw" or tok == "q" or tok == "[ccw]" or tok == "(ccw)" {
        "ccw"
    } else if tok == "down" or tok == "s" or tok == "soft" or tok == "[down]" or tok == "(down)" {
        "down"
    } else if tok == "drop" or tok == "space" or tok == "hard" or tok == "[drop]" or tok == "(drop)" {
        "drop"
    } else if tok == "hint" or tok == "[hint]" or tok == "(hint)" {
        "hint"
    } else if tok == "pause" or tok == "p" or tok == "[pause]" or tok == "(pause)" {
        "pause"
    } else if tok == "resume" or tok == "unpause" or tok == "[resume]" or tok == "(resume)" {
        "resume"
    } else if tok == "reset" or tok == "restart" or tok == "retry" or tok == "[reset]" or tok == "(reset)" {
        "reset"
    } else if tok == "next" or tok == "[next]" or tok == "(next)" {
        "next"
    } else if tok == "help" or tok == "?" or tok == "[help]" or tok == "(help)" {
        "help"
    } else if tok == "records" or tok == "[records]" {
        "records"
    } else if tok == "replay" or tok == "[replay]" {
        "replay"
    } else {
        tok
    }
}

canonical_arg : Str -> Str
canonical_arg = |tok| {
    if tok == "[stage]" {
        "stage"
    } else if tok == "[endless]" {
        "endless"
    } else if tok == "[fever]" {
        "fever"
    } else {
        tok
    }
}

canonical_cmd : Str -> Str
canonical_cmd = |cmd| {
    if cmd == "" {
        "noop"
    } else if cmd == "hard drop" {
        "drop"
    } else if cmd == "soft drop" {
        "down"
    } else {
        parts = Str.split_on(cmd, " ")
        verb = canonical_token(List.first(parts) ?? "")
        rest = List.map(
            List.sublist(parts, { start: 1, len: List.len(parts) - 1 }),
            canonical_arg,
        )
        if List.len(rest) == 0 {
            verb
        } else {
            "${verb} ${Str.join_with(rest, " ")}"
        }
    }
}

## Apply n host ticks in order. Each tick drops the pair one row (two
## rows once the run heats up: stage 3+ or 20+ pieces locked), locking
## when blocked. Paused/terminal ticks change nothing (the standing
## PAUSED / clear / game-over notice already explains why).
apply_ticks : Model, U64 -> Model
apply_ticks = |m, n| {
    if n == 0 or m.phase != InProgress or m.paused {
        { ..m, inspect: "" }
    } else {
        steps = if m.stage >= 3 or m.pieces_locked >= 20 { 2 } else { 1 }
        apply_ticks(tick_gravity({ ..m, inspect: "" }, steps), n - 1)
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
id_cohort_base_update = |m, _pid, raw| {
    cmd = canonical_cmd(normalize_cmd(raw))
    parts = Str.split_on(cmd, " ")
    verb = List.first(parts) ?? ""
    arg1 = List.get(parts, 1) ?? ""
    argc = List.len(parts)
    tape_full = List.len(m.command_log) >= max_command_log
    last_ticks = if List.len(m.command_log) == 0 {
        0
    } else {
        tick_entry_count(List.get(m.command_log, List.len(m.command_log) - 1) ?? "")
    }
    if verb == "seed" {
        if argc != 2 {
            record_cmd({ ..m, inspect: "", notice: "Usage: seed <non-negative integer>." }, cmd)
        } else {
            match RocText.canonical_u64(arg1) {
                Ok(new_seed) => cmd_seed(m, new_seed)
                Err(_) => record_cmd({ ..m, inspect: "", notice: "Usage: seed <non-negative integer>." }, cmd)
            }
        }
    } else if verb == "tick" {
        if tape_full and last_ticks == 0 {
            {
                ..m,
                inspect: "",
                notice: "Tape full (${max_command_log.to_str()}). Type 'reset' or 'seed <n>'.",
            }
        } else if argc == 1 {
            record_cmd(apply_ticks(m, 1), cmd)
        } else if argc == 2 {
            match RocText.canonical_u64(arg1) {
                Ok(n) =>
                    if n >= 1 and n <= 10000 {
                        record_cmd(apply_ticks(m, n), cmd)
                    } else {
                        record_cmd({ ..m, inspect: "", notice: "Usage: tick [1..10000]." }, cmd)
                    }
                Err(_) => record_cmd({ ..m, inspect: "", notice: "Usage: tick [1..10000]." }, cmd)
            }
        } else {
            record_cmd({ ..m, inspect: "", notice: "Usage: tick [1..10000]." }, cmd)
        }
    } else if tape_full and verb == "reset" and argc == 1 {
        # Tape-full escape hatch: fresh tape, same setup. (A normal
        # reset preserves the tape and overlay; see cmd_reset.)
        fresh = cmd_seed(m, m.seed)
        { ..fresh, notice: clip_str("Reset. ${fresh.notice}", 74) }
    } else if tape_full and verb != "help" and verb != "records" and verb != "replay" and !(verb == "tick" and last_ticks > 0) {
        {
            ..m,
            inspect: "",
            notice: "Tape full (${max_command_log.to_str()}). Type 'reset' or 'seed <n>'.",
        }
    } else {
        record_cmd(dispatch(m, cmd, verb, arg1), cmd)
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| update(m, 1, line)

dispatch : Model, Str, Str, Str -> Model
dispatch = |m, cmd, verb, arg1| {
    argc = List.len(Str.split_on(cmd, " "))
    extra_words = {
        ..m,
        inspect: "",
        notice: "'${verb}' takes no extra words. Type 'help'.",
    }
    if verb == "noop" {
        if argc == 1 {
            { ..m, inspect: "", notice: "Type a command. Type 'help'." }
        } else {
            extra_words
        }
    } else if verb == "help" {
        if argc != 1 {
            extra_words
        } else {
            { ..m, inspect: if m.inspect == "help" { "" } else { "help" } }
        }
    } else if verb == "records" {
        if argc != 1 {
            extra_words
        } else {
            { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
        }
    } else if verb == "replay" {
        if argc != 1 {
            extra_words
        } else {
            { ..m, inspect: if m.inspect == "replay" { "" } else { "replay" } }
        }
    } else if verb == "reset" {
        if argc != 1 { extra_words } else { cmd_reset(m) }
    } else if verb == "next" {
        if argc != 1 { extra_words } else { cmd_next(m) }
    } else if verb == "stage" {
        if argc != 2 {
            { ..m, inspect: "", notice: "Usage: stage <1..5>." }
        } else {
            match RocText.canonical_u64(arg1) {
                Ok(n) =>
                    if n >= 1 and n <= 5 {
                        switch_board(m, Stage, n)
                    } else {
                        { ..m, inspect: "", notice: "Usage: stage <1..5>." }
                    }
                Err(_) => { ..m, inspect: "", notice: "Usage: stage <1..5>." }
            }
        }
    } else if verb == "mode" {
        if argc != 2 {
            { ..m, inspect: "", notice: "Usage: mode <endless|fever|stage>." }
        } else {
            match arg1 {
                "stage" => switch_board(m, Stage, m.stage)
                "endless" => switch_board(m, Endless, m.stage)
                "fever" => switch_board(m, Fever, m.stage)
                _ => { ..m, inspect: "", notice: "Usage: mode <endless|fever|stage>." }
            }
        }
    } else if m.phase != InProgress {
        msg = match m.phase {
            Won => "Cleared! Type 'next', 'stage <1..5>', 'mode <...>', or 'reset'."
            Lost => "Game over! Type 'next' to retry, 'reset', or 'stage <1..5>'."
            InProgress => ""
        }
        { ..m, inspect: "", notice: msg }
    } else if verb == "pause" {
        if argc != 1 {
            extra_words
        } else {
            {
                ..m,
                inspect: "",
                paused: !m.paused,
                notice: if m.paused { "Resumed." } else { "PAUSED. Type 'pause' to resume." },
            }
        }
    } else if verb == "resume" {
        if argc != 1 {
            extra_words
        } else if m.paused {
            { ..m, inspect: "", paused: Bool.False, notice: "Resumed." }
        } else {
            { ..m, inspect: "", notice: "Not paused." }
        }
    } else if m.paused {
        { ..m, inspect: "", notice: "PAUSED. Type 'pause' to resume." }
    } else if argc != 1 and List.any(["left", "right", "rot", "ccw", "down", "drop", "hint"], |v| v == verb) {
        extra_words
    } else {
        base = { ..m, inspect: "" }
        match verb {
            "left" => cmd_move_horiz(base, -1)
            "right" => cmd_move_horiz(base, 1)
            "rot" => cmd_rotate(base, Bool.True)
            "ccw" => cmd_rotate(base, Bool.False)
            "down" => cmd_down(base)
            "drop" => cmd_drop(base)
            "hint" => cmd_hint(base)
            _ => { ..base, notice: "Unknown cmd '${clip_str(verb, 16)}'. Type 'help'." }
        }
    }
}

# ---------------------------------------------------------------------------
# Escape-Free ASCII View (0x1B-free, <= 78 cols)
# ---------------------------------------------------------------------------

## Declared, state-aware button row. Every label is exactly a command
## that works when typed in that state (canonicalised on the tape).
buttons_row : Model -> Str
buttons_row = |m| {
    if m.inspect == "replay" {
        "Buttons: [replay] [help] [reset]"
    } else if m.inspect == "help" {
        if m.phase != InProgress {
            "Buttons: [help] [next] [reset]"
        } else if m.paused {
            "Buttons: [help] [resume] [reset]"
        } else {
            "Buttons: [help] [reset]"
        }
    } else if m.phase != InProgress {
        "Buttons: [next] [reset] [help]"
    } else if m.paused {
        "Buttons: [resume] [reset] [help]"
    } else {
        "Buttons: [<] [>] [rot] [down] [drop] [hint] [pause] [reset] [help]"
    }
}

goal_line : Model -> Str
goal_line = |m| {
    stones = count_nuisance(m.board)
    clip_str(
        match m.mode {
            Stage =>
                "GOAL: clear all # (${stones.to_str()} left) + reach ${m.target_score.to_str()} pts (${m.stage_score.to_str()}/${m.target_score.to_str()})."
            Fever =>
                "GOAL: 2+ chain, clear all # (${stones.to_str()} left), reach ${m.target_score.to_str()} pts (${m.stage_score.to_str()}/${m.target_score.to_str()})."
            Endless => "GOAL: survive + chain for score. Grades: C 300, B 600, A 1000, S 1500."
        },
        max_view_cols,
    )
}

## Settled stack in the top 4 rows (row 3 or higher) is within ~3 rows of
## the spawn top-out. Settled board only: the active pair spawns at rows 0-1.
is_danger : List(Cell) -> Bool
is_danger = |board| {
    List.any(range_u64(0, well_cols * 4), |idx| (List.get(board, idx) ?? Empty) != Empty)
}

render_cell : Model, U64, U64 -> Str
render_cell = |m, col, row| {
    if m.phase == InProgress and col == m.active.col and row == m.active.row {
        "${active_color_char(m.active.pivot)}*"
    } else {
        sat_hit = if m.phase == InProgress {
            match sat_pos(m.active.col, m.active.row, m.active.dir) {
                Ok(sp) => col == sp.col and row == sp.row
                Err(_) => Bool.False
            }
        } else {
            Bool.False
        }
        if sat_hit {
            "${active_color_char(m.active.sat)} "
        } else {
            "${cell_color_char(cell_at(m.board, col, row))} "
        }
    }
}

render_well_row : Model, U64 -> Str
render_well_row = |m, row| {
    cells = Str.join_with(
        List.map(range_u64(0, well_cols), |col| render_cell(m, col, row)),
        "",
    )
    "|${cells}|"
}

side_panel_lines : Model -> List(Str)
side_panel_lines = |m| {
    [
        "NEXT     LEGEND",
        "[${cell_color_char(m.next.sat)}]      R Red   G Green",
        "[${cell_color_char(m.next.pivot)}]      B Blue  Y Yellow",
        "         # Stone  . Empty",
        "PIVOT    r*/g*/b*/y* active",
        "(${m.active.col.to_str()},${m.active.row.to_str()})    Top-out: spawn blocked",
        "${RocText.pad_right(dir_name(m.active.dir), 9)}Attempts: ${U64.to_str(List.len(m.overlay.attempts))}",
        "",
        "KEYS",
        "a/d l/r: move  w/q: cw/ccw",
        "s/down: soft   space/drop",
        "hint | stage <1..5> | seed <n>",
        "mode endless|fever|stage",
        "replay | records | reset | ?",
    ]
}

status_banner : Model -> Str
status_banner = |m| {
    tag = match m.mode {
        Stage => "STAGE ${m.stage.to_str()}: ${stage_spec(m.stage).name}"
        Endless => "ENDLESS"
        Fever => "FEVER CHAIN"
    }
    clip_str("=== CHAIN BLOBS | ${tag} | SEED ${m.seed.to_str()} ===", max_view_cols)
}

status_stats : Model -> Str
status_stats = |m| {
    st = phase_slug(m.phase)
    paused_txt = if m.paused { " | PAUSED" } else { "" }
    grade_txt = if m.phase != InProgress { " | Grade: ${grade_letter(m)}" } else { "" }
    debt_txt = if m.hint_debt > 0 { " | Debt: ${m.hint_debt.to_str()}" } else { "" }
    clip_str(
        "Score: ${m.score.to_str()}${grade_txt}${debt_txt} | Chain: ${m.last_chain.to_str()}/${m.max_chain.to_str()} | Pops: ${m.pops.to_str()} | #:${U64.to_str(count_nuisance(m.board))} | ${st}${paused_txt}",
        max_view_cols,
    )
}

view_board : Model -> Str
view_board = |m| {
    sides = side_panel_lines(m)
    top_border = "+------------+  ${List.get(sides, 0) ?? ""}"
    rows = List.map(
        range_u64(0, well_rows),
        |r| "${render_well_row(m, r)}  ${List.get(sides, r + 1) ?? ""}",
    )
    bot_border = "+------------+  ${List.get(sides, 13) ?? ""}"
    col_labels = " 0 1 2 3 4 5"
    notice_line = clip_str("> ${m.notice}", max_view_cols)
    danger_lines = if m.phase == InProgress and is_danger(m.board) {
        ["!! DANGER: stack near top-out !!"]
    } else {
        []
    }
    all_lines = List.concat(
        [status_banner(m), goal_line(m), status_stats(m), top_border],
        List.concat(
            rows,
            List.concat(
                [bot_border, col_labels, notice_line],
                List.concat(danger_lines, [buttons_row(m)]),
            ),
        ),
    )
    Str.join_with(List.map(all_lines, |l| clip_str(l, max_view_cols)), "\n")
}

view_help : Model -> Str
view_help = |m| {
    lines = [
        status_banner(m),
        goal_line(m),
        "--- CHAIN BLOBS HELP ---",
        "Match 4+ orthogonally connected same-color blobs (R,G,B,Y) to pop.",
        "Adjacent # stones clear with pops. Chains scale 1x, 4x, 8x, 16x, ...",
        "Split pairs over ledges drop independently. Top-out: spawn (col 2) blocked.",
        "Gravity: each tick drops the pair (2 rows at stage 3+/20+ pieces).",
        "  left | l | a      Move falling pair left",
        "  right | r | d     Move falling pair right",
        "  rot | cw | w      Rotate clockwise (with wall kick)",
        "  ccw | q           Rotate counter-clockwise (with wall kick)",
        "  down | s          Soft drop one row (locks when blocked)",
        "  drop | space      Hard drop and resolve cascades",
        "  stage <1..5>      Load stage 1..5 in stage mode",
        "  mode <m>          Switch mode: endless | fever | stage",
        "  hint              Best drop: -25 pts, max 3/board (debt at 0)",
        "  reset             Restart same seed/mode/stage (keeps record)",
        "  pause | p         Toggle pause (tick/moves frozen while paused)",
        "  resume            Unpause",
        "  next              After clear: next stage/fast endless; loss: retry",
        "  DANGER warns when the settled stack reaches row 3 or higher.",
        "  seed <n>          Re-seed, keeping mode/stage",
        "  replay | records  Toggle replay overlay summary | JSON records",
        "  help | ?          Toggle this help screen",
        buttons_row(m),
    ]
    Str.join_with(List.map(lines, |l| clip_str(l, max_view_cols)), "\n")
}

view_replay : Model -> Str
view_replay = |m| {
    dur = Overlay.duration_ticks(m.overlay)
    samples = Overlay.sample_at(m.overlay, dur)
    markers = Overlay.failure_markers(m.overlay, dur)
    attempt_lines = if List.len(m.overlay.attempts) == 0 {
        ["  (no completed or failed attempts recorded yet)"]
    } else {
        List.map(samples, |s| {
            st = Overlay.status_label(s.status)
            "  ${s.attempt_id} ${s.label} [${st}] tick=${s.tick.to_str()} pos=(${s.x.to_str()},${s.y.to_str()})"
        })
    }
    marker_lines = if List.len(markers) == 0 {
        ["  Failure markers: none"]
    } else {
        List.map(markers, |mk| {
            "  FAIL ${mk.attempt_id} t=${mk.tick.to_str()} (${mk.x.to_str()},${mk.y.to_str()}) ${mk.cause}"
        })
    }
    header = [
        status_banner(m),
        "--- REPLAY OVERLAY (id.replay-overlay/v1) ---",
        "Attempts: ${U64.to_str(List.len(m.overlay.attempts))}/${m.overlay.max_attempts.to_str()} | Duration: ${dur.to_str()} ticks | Live frames: ${U64.to_str(List.len(m.current_frames))}",
    ]
    all = List.concat(
        header,
        List.concat(attempt_lines, List.concat(marker_lines, ["Type 'replay' to close.", buttons_row(m)])),
    )
    Str.join_with(List.map(all, |l| clip_str(l, max_view_cols)), "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "replay" {
        view_replay(m)
    } else if m.inspect == "records" {
        records(m)
    } else {
        view_board(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# JSON Records Export
# ---------------------------------------------------------------------------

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
    mode_s = mode_slug(m.mode)
    phase_s = phase_slug(m.phase)
    nuis_left = count_nuisance(m.board)
    paused_json = if m.paused { "true" } else { "false" }
    summary = "Chain Blobs ${mode_s} stage ${m.stage.to_str()}, score ${m.score.to_str()}, max chain ${m.max_chain.to_str()}, pops ${m.pops.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"chain-blobs\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${JsonText.quote(phase_s)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    overlay_json = Overlay.encode_json(m.overlay)
    Str.join_with([
        "{\"app_id\":\"chain-blobs\"",
        "\"seed\":${m.seed.to_str()}",
        "\"mode\":${JsonText.quote(mode_s)}",
        "\"stage\":${m.stage.to_str()}",
        "\"phase\":${JsonText.quote(phase_s)}",
        "\"paused\":${paused_json}",
        "\"score\":${m.score.to_str()}",
        "\"max_chain\":${m.max_chain.to_str()}",
        "\"pops\":${m.pops.to_str()}",
        "\"nuisance_left\":${nuis_left.to_str()}",
        "\"nuisance_cleared\":${m.nuisance_cleared.to_str()}",
        "\"pieces_locked\":${m.pieces_locked.to_str()}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"hint_debt\":${m.hint_debt.to_str()}",
        "\"grade\":${JsonText.quote(grade_letter(m))}",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (CB1:<seed>:<count>:<tape>)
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
id_raw_snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "CB1:${m.seed.to_str()}:${count.to_str()}:${tape}"
}

## Canonical form of a tape, for restore validation. Legacy tapes may
## hold alias verbs (`l`, `cw`, `space`, `?`, ...) and unmerged host
## ticks; they canonicalise to exactly the log replay produces today,
## so they still restore, with their original tape preserved verbatim
## (snapshot bytes unchanged).
canonical_tape : List(Str) -> List(Str)
canonical_tape = |cmds| {
    List.fold(cmds, [], |acc, raw_cmd| {
        clean = canonical_cmd(normalize_cmd(raw_cmd))
        added_ticks = tick_entry_count(clean)
        acc_len = List.len(acc)
        last_ticks = if acc_len == 0 {
            0
        } else {
            tick_entry_count(List.get(acc, acc_len - 1) ?? "")
        }
        if added_ticks > 0 and added_ticks <= 10000 and last_ticks > 0 {
            total = last_ticks + added_ticks
            list_set_or(acc, acc_len - 1, "tick ${(if total > 10000 { 10000 } else { total }).to_str()}")
        } else {
            List.append(acc, clean)
        }
    })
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
        ["CB1", seed_str, count_str, tape] => {
            match (RocText.canonical_u64(seed_str), RocText.canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= seed_modulus or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, init(seed), |acc, cmd| update(acc, 1, cmd))
                            if replayed.seed == seed and replayed.command_log == canonical_tape(cmds) {
                                { ..replayed, command_log: cmds }
                            } else {
                                init(0)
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
# Test Helpers
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.rng == b.rng and
        a.score == b.score and
        a.max_chain == b.max_chain and
        a.pops == b.pops and
        a.nuisance_cleared == b.nuisance_cleared and
        a.pieces_locked == b.pieces_locked and
        a.hints_used == b.hints_used and
        a.hint_debt == b.hint_debt and
        a.seed == b.seed and
        a.mode == b.mode and
        a.stage == b.stage and
        a.command_log == b.command_log and
        a.phase == b.phase and
        a.paused == b.paused and
        a.board == b.board and
        a.active == b.active and
        a.next == b.next
}

all_lines_within : Str, U64 -> Bool
all_lines_within = |text, limit| {
    List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= limit)
}

has_no_escape : Str -> Bool
has_no_escape = |text| !List.any(Str.to_utf8(text), |b| b == 27)

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests (52 tests)
# ---------------------------------------------------------------------------

# 1. Init invariants: 6x12 board, stage 1, seed 0, spawn at (2,1) Up.
expect {
    s = init(0)
    List.len(s.board) == 72 and
        s.mode == Stage and
        s.stage == 1 and
        s.phase == InProgress and
        s.active.col == 2 and
        s.active.row == 1 and
        s.active.dir == Up and
        s.score == 0 and
        count_nuisance(s.board) == 0
}

# 2. Seed determinism and normalization mod 1_000_000.
expect {
    same_model(init(42), init(42)) and
        init(1000007).seed == 7 and
        init(1).rng != init(2).rng
}

# 3. `seed <n>` command deterministically re-seeds and resets state.
expect {
    s0 = play(init(0), ["left", "drop"])
    s1 = update(s0, 1, "seed 99")
    same_model(s1, init(99))
}

# 4. Invalid `seed` leaves state intact with usage notice.
expect {
    s = update(init(5), 1, "seed abc")
    s.seed == 5 and Str.contains(s.notice, "Usage:")
}

# 5. Horizontal movement controls (left/l/a and right/r/d) and wall bounds.
expect {
    s0 = init(0)
    s_l = play(s0, ["left", "l", "a"])
    s_r = play(s0, ["right", "r", "d", "d", "d"])
    s_l.active.col == 0 and s_r.active.col == 5
}

# 6. Horizontal movement blocked by settled stack.
expect {
    b = set_cell(empty_board, 1, 1, Red)
    s0 = { ..init(0), board: b }
    s1 = update(s0, 1, "left")
    s1.active.col == 2 and Str.contains(s1.notice, "Blocked")
}

# 7. CW rotation cycle (Up -> Right -> Down -> Left -> Up).
expect {
    s0 = init(0)
    s1 = update(s0, 1, "cw")
    s2 = update(s1, 1, "rot")
    s3 = update(s2, 1, "w")
    s4 = update(s3, 1, "cw")
    s1.active.dir == Right and s2.active.dir == Down and s3.active.dir == Left and s4.active.dir == Up
}

# 8. CCW rotation cycle (Up -> Left -> Down -> Right -> Up).
expect {
    s0 = init(0)
    s1 = update(s0, 1, "ccw")
    s2 = update(s1, 1, "q")
    s3 = update(s2, 1, "ccw")
    s4 = update(s3, 1, "q")
    s1.active.dir == Left and s2.active.dir == Down and s3.active.dir == Right and s4.active.dir == Up
}

# 9. Right-wall kick: rotating CW at col 5 (Up -> Right) kicks pivot to col 4.
expect {
    s0 = { ..init(0), active: { col: 5, row: 3, dir: Up, pivot: Red, sat: Blue } }
    s1 = update(s0, 1, "cw")
    s1.active.dir == Right and s1.active.col == 4 and s1.active.row == 3 and Str.contains(s1.notice, "kicked")
}

# 10. Left-wall kick: rotating CCW at col 0 (Up -> Left) kicks pivot to col 1.
expect {
    s0 = { ..init(0), active: { col: 0, row: 3, dir: Up, pivot: Red, sat: Blue } }
    s1 = update(s0, 1, "ccw")
    s1.active.dir == Left and s1.active.col == 1 and s1.active.row == 3 and Str.contains(s1.notice, "kicked")
}

# 11. Floor kick: rotating CW at row 11 (Right -> Down) kicks pivot to row 10.
expect {
    s0 = { ..init(0), active: { col: 2, row: 11, dir: Right, pivot: Red, sat: Blue } }
    s1 = update(s0, 1, "cw")
    s1.active.dir == Down and s1.active.row == 10 and s1.active.col == 2
}

# 12. Ceiling kick: rotating CCW at row 0 (Right -> Up) kicks pivot to row 1.
expect {
    s0 = { ..init(0), active: { col: 2, row: 0, dir: Right, pivot: Red, sat: Blue } }
    s1 = update(s0, 1, "ccw")
    s1.active.dir == Up and s1.active.row == 1 and s1.active.col == 2
}

# 13. Rotation blocked when both target and kick cell are occupied.
expect {
    b = set_cell(set_cell(empty_board, 3, 4, Green), 1, 4, Green)
    s0 = { ..init(0), board: b, active: { col: 2, row: 4, dir: Up, pivot: Red, sat: Blue } }
    s1 = update(s0, 1, "cw")
    s1.active.dir == Up and s1.active.col == 2 and Str.contains(s1.notice, "blocked")
}

# 14. Soft drop (down/s) steps down by 1 row without locking while clear.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "down")
    s2 = update(s1, 1, "s")
    s1.active.row == 2 and s2.active.row == 3 and s2.pieces_locked == 0
}

# 15. Independent-blob gravity when horizontal pair splits over a ledge.
expect {
    b0 = set_cell(set_cell(empty_board, 2, 11, Yellow), 2, 10, Green)
    s0 = { ..init(0), board: b0, active: { col: 2, row: 2, dir: Right, pivot: Red, sat: Blue } }
    s1 = update(s0, 1, "drop")
    cell_at(s1.board, 2, 9) == Red and cell_at(s1.board, 3, 11) == Blue and s1.pieces_locked == 1
}

# 16. Soft drop locks pair immediately when pivot is blocked over a ledge, splitting sat.
expect {
    b0 = set_cell(empty_board, 2, 11, Yellow)
    s0 = { ..init(0), board: b0, active: { col: 2, row: 10, dir: Right, pivot: Red, sat: Blue } }
    s1 = update(s0, 1, "s")
    cell_at(s1.board, 2, 10) == Red and cell_at(s1.board, 3, 11) == Blue and s1.pieces_locked == 1
}

# 17. Hard drop via `space` alias locks pair to floor.
expect {
    s0 = { ..init(0), active: { col: 4, row: 1, dir: Up, pivot: Red, sat: Blue } }
    s1 = update(s0, 1, "space")
    cell_at(s1.board, 4, 11) == Red and cell_at(s1.board, 4, 10) == Blue and s1.pieces_locked == 1
}

# 18. 3 same-color blobs do NOT pop.
expect {
    b = set_cell(set_cell(set_cell(empty_board, 0, 11, Red), 1, 11, Red), 2, 11, Red)
    casc = resolve_cascades(b, 0, 0)
    casc.chains == 0 and casc.popped_colors == 0 and casc.score_gained == 0 and cell_at(casc.board, 0, 11) == Red
}

# 19. BFS flood-fill pops an L-shaped connected component of 4 same-color blobs.
expect {
    b = List.fold(
        [{ col: 0, row: 11 }, { col: 1, row: 11 }, { col: 2, row: 11 }, { col: 2, row: 10 }],
        empty_board,
        |acc, pt| set_cell(acc, pt.col, pt.row, Blue),
    )
    casc = resolve_cascades(b, 0, 0)
    casc.chains == 1 and casc.popped_colors == 4 and casc.score_gained == 40 and cell_at(casc.board, 2, 11) == Empty
}

# 20. Nuisance stones do NOT connect for pops, but adjacent nuisance stones clear.
expect {
    b0 = List.fold(
        [
            { col: 0, row: 11, cell: Red },
            { col: 1, row: 11, cell: Red },
            { col: 2, row: 11, cell: Red },
            { col: 3, row: 11, cell: Red },
            { col: 4, row: 11, cell: Nuisance }, # adjacent -> cleared
            { col: 5, row: 11, cell: Nuisance }, # not adjacent -> kept
        ],
        empty_board,
        |acc, p| set_cell(acc, p.col, p.row, p.cell),
    )
    casc = resolve_cascades(b0, 0, 0)
    casc.popped_colors == 4 and
        casc.cleared_nuisance == 1 and
        casc.score_gained == 55 and
        cell_at(casc.board, 4, 11) == Empty and
        cell_at(casc.board, 5, 11) == Nuisance
}

# 21. Diagonal nuisance stones are NOT cleared (orthogonal adjacency only).
expect {
    b0 = List.fold(
        [
            { col: 0, row: 11, cell: Green },
            { col: 1, row: 11, cell: Green },
            { col: 2, row: 11, cell: Green },
            { col: 3, row: 11, cell: Green },
            { col: 4, row: 11, cell: Blue },
            { col: 4, row: 10, cell: Nuisance }, # diagonal to (3,11) only
        ],
        empty_board,
        |acc, p| set_cell(acc, p.col, p.row, p.cell),
    )
    casc = resolve_cascades(b0, 0, 0)
    casc.cleared_nuisance == 0 and count_nuisance(casc.board) == 1
}

# 22. Chain multiplier scaling math: 1x, 4x, 8x, 16x, 32x.
expect {
    chain_multiplier(1) == 1 and
        chain_multiplier(2) == 4 and
        chain_multiplier(3) == 8 and
        chain_multiplier(4) == 16 and
        chain_multiplier(5) == 32
}

# 23. Multi-step 3-chain fever board triggers exact 1x -> 4x -> 8x cascade and wins!
expect {
    f0 = update(init(0), 1, "mode fever")
    f1 = play(f0, ["right", "right", "drop"])
    f1.last_chain == 3 and
        f1.max_chain == 3 and
        f1.pops == 12 and
        f1.nuisance_cleared == 1 and
        f1.score == 535 and
        f1.phase == Won
}

# 24. Stage 1..5 load distinct nuisance counts and clear targets.
expect {
    count_nuisance(update(init(0), 1, "stage 1").board) == 0 and
        count_nuisance(update(init(0), 1, "stage 2").board) == 4 and
        count_nuisance(update(init(0), 1, "stage 3").board) == 8 and
        count_nuisance(update(init(0), 1, "stage 4").board) == 12 and
        count_nuisance(update(init(0), 1, "stage 5").board) == 16
}

# 25. Stage clear requires clearing all nuisance stones AND reaching target score.
expect {
    b0 = List.fold(
        [
            { col: 0, row: 11, cell: Red },
            { col: 1, row: 11, cell: Red },
            { col: 2, row: 11, cell: Red },
            { col: 0, row: 10, cell: Nuisance },
        ],
        empty_board,
        |acc, p| set_cell(acc, p.col, p.row, p.cell),
    )
    # Only 55 pts gained (< 80 target) -> not won yet even with 0 nuisance left.
    s0 = {
        ..init(0),
        mode: Stage,
        stage: 1,
        target_score: 80,
        board: b0,
        active: { col: 3, row: 1, dir: Up, pivot: Red, sat: Blue },
    }
    s1 = update(s0, 1, "drop")
    # Second pop reaches >= 95 pts with 0 nuisance -> Won!
    s2 = {
        ..s1,
        board: List.fold([{ col: 0, row: 11 }, { col: 1, row: 11 }, { col: 2, row: 11 }], empty_board, |b, pt| set_cell(b, pt.col, pt.row, Yellow)),
        active: { col: 3, row: 1, dir: Up, pivot: Yellow, sat: Green },
    }
    s3 = update(s2, 1, "drop")
    s1.phase == InProgress and count_nuisance(s1.board) == 0 and s3.phase == Won
}

# 26. Top-out detection at column 2 row 0 transitions to Lost and logs failure marker.
expect {
    full_col2 = List.fold(
        range_u64(2, 12),
        empty_board,
        |b, r| set_cell(b, 2, r, color_from_index(r)),
    )
    s0 = {
        ..init(0),
        board: full_col2,
        active: { col: 2, row: 1, dir: Up, pivot: Green, sat: Yellow },
    }
    s1 = update(s0, 1, "drop")
    markers = Overlay.failure_markers(s1.overlay, Overlay.duration_ticks(s1.overlay))
    s1.phase == Lost and
        cell_at(s1.board, 2, 0) != Empty and
        List.len(markers) == 1 and
        Str.contains(s1.notice, "TOP OUT")
}

# 27. Multi-attempt replay overlay preserves multiple runs and encodes valid schema.
expect {
    s0 = update(init(0), 1, "mode fever")
    s1 = play(s0, ["right", "right", "drop"]) # attempt 1: Cleared (3-chain!)
    s2 = update(s1, 1, "stage 2")
    s3 = update(s2, 1, "drop")
    s4 = update(s3, 1, "stage 3") # archives attempt 2 as Failed("switched")
    ov_json = Overlay.encode_json(s4.overlay)
    List.len(s4.overlay.attempts) == 2 and
        Str.contains(ov_json, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(ov_json, "\"kind\":\"cleared\"") and
        Str.contains(ov_json, "\"kind\":\"failed\"")
}

# 28. `replay` inspect view renders overlay attempts & toggles closed.
expect {
    s0 = play(init(0), ["mode fever", "right", "right", "drop", "replay"])
    rv = view(s0)
    closed = update(s0, 1, "replay")
    Str.contains(rv, "REPLAY OVERLAY") and
        Str.contains(rv, "cleared") and
        has_no_escape(rv) and
        all_lines_within(rv, 78) and
        closed.inspect == ""
}

# 29. `hint` recommends col 4 on the Fever 3-chain setup, charged as debt.
expect {
    f0 = update(init(0), 1, "mode fever")
    f1 = update(f0, 1, "hint")
    Str.contains(f1.notice, "col 4") and Str.contains(f1.notice, "3-chain") and
        f1.hints_used == 1 and f1.hint_debt == 25 and f1.score == 0
}

# 30. `mode endless` starts empty with target_score 0 and never auto-wins.
expect {
    e0 = update(init(0), 1, "mode endless")
    e0.mode == Endless and e0.target_score == 0 and count_nuisance(e0.board) == 0
}

# 31. Canonical CB1: snapshot/restore round-trips initial and active game states.
expect {
    s0 = init(0)
    s1 = play(init(77), ["mode fever", "hint", "right", "right", "drop", "stage 2", "left", "cw", "down"])
    Str.starts_with(snapshot(s0), "CB1:") and
        Str.starts_with(snapshot(s1), "CB1:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 32. Malformed CB1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("CB2:0:0:"), init(0)) and
        same_model(restore("CB1:01:0:"), init(0)) and
        same_model(restore("CB1:0:2:left"), init(0)) and
        same_model(restore("CB1:0:0:extra"), init(0)) and
        same_model(restore("CB1:1000000:0:"), init(0))
}

# 33. `records` JSON contains app_result (result_kind:score), score, max_chain, pops, replay_overlay.
expect {
    s = play(init(0), ["mode fever", "right", "right", "drop"])
    rec = records(s)
    Str.contains(rec, "\"app_id\":\"chain-blobs\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"score\"") and
        Str.contains(rec, "\"score\":535") and
        Str.contains(rec, "\"max_chain\":3") and
        Str.contains(rec, "\"pops\":12") and
        Str.contains(rec, "\"replay_overlay\":{\"schema\":\"id.replay-overlay/v1\"")
}

# 34. stdio_program toggles JSON records output on "records" and restores board on next cmd.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    m3 = stdio_update(m1, "records")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "CHAIN BLOBS HELP") and
        m3.inspect == "" and Str.contains(stdio_view(m3), "CHAIN BLOBS")
}

# 35. Escape-free ASCII views (<= 78 cols), layout matches view, wants declares v1 schema.
expect {
    s0 = init(0)
    s_help = update(s0, 1, "help")
    s_s5 = update(s0, 1, "stage 5")
    s_fv = play(s0, ["mode fever", "right", "drop"])
    v0 = view(s0)
    vh = view(s_help)
    v5 = view(s_s5)
    vf = view(s_fv)
    has_no_escape(v0) and all_lines_within(v0, 78) and
        has_no_escape(vh) and all_lines_within(vh, 78) and
        has_no_escape(v5) and all_lines_within(v5, 78) and
        has_no_escape(vf) and all_lines_within(vf, 78) and
        layout(s0, 80, 24) == v0 and
        Str.starts_with(wants(s0), "{")
}

# 36. Spawn blockage is top-out even when row 0 is empty: a settled blob at
#     (2,1) must end the run instead of being overwritten by the next pair.
#     Host ticks apply gravity (pair falls, then locks when blocked).
expect {
    s0 = init(0)
    blocked_board = set_cell(empty_board, spawn_col, spawn_row, Red)
    is_topped_out(blocked_board) and !is_topped_out(empty_board) and
        update(s0, 1, "tick").active.row == s0.active.row + 1
}

# 37. Declared button row renders in view and every label parses as its
#     command (canonicalized on the tape, so alias parity is exact).
expect {
    s0 = init(0)
    moved = play(s0, ["left"])
    Str.contains(view(s0), "Buttons: [<] [>] [rot] [down] [drop] [hint] [pause] [reset] [help]") and
        Str.contains(view(s0), "GOAL:") and
        same_model(update(s0, 1, "[<]"), update(s0, 1, "left")) and
        same_model(update(s0, 1, "<"), update(s0, 1, "left")) and
        same_model(update(s0, 1, "[>]"), update(s0, 1, "right")) and
        same_model(update(s0, 1, ">"), update(s0, 1, "right")) and
        same_model(update(s0, 1, "[Rot]"), update(s0, 1, "rot")) and
        same_model(update(s0, 1, "[Down]"), update(s0, 1, "down")) and
        same_model(update(s0, 1, "[Drop]"), update(s0, 1, "drop")) and
        same_model(update(s0, 1, "[Hint]"), update(s0, 1, "hint")) and
        same_model(update(s0, 1, "[Pause]"), update(s0, 1, "pause")) and
        same_model(update(moved, 1, "[Reset]"), update(moved, 1, "reset"))
}

# 38. Pause freezes tick/moves/drop; toggling (or resume) unfreezes.
#     Paused state is tape-derived, so snapshot/restore round-trips it.
expect {
    p = update(init(0), 1, "pause")
    frozen = play(p, ["tick", "left", "right", "rot", "down", "drop", "hint"])
    resumed = update(frozen, 1, "pause")
    moved = update(resumed, 1, "left")
    p.paused and
        Str.contains(view(p), "PAUSED") and
        frozen.paused and
        frozen.active == p.active and
        frozen.board == p.board and
        frozen.tick == p.tick and
        frozen.score == p.score and
        frozen.pieces_locked == 0 and
        !resumed.paused and
        !update(p, 1, "resume").paused and
        moved.active.col == 1 and
        same_model(restore(snapshot(frozen)), frozen) and
        same_model(restore(snapshot(moved)), moved)
}

# 39. `next`: Won advances a stage (Endless after stage 5 / Fever clear),
#     Lost retries the same mode/stage, InProgress is a no-op. A real
#     Fever clear + `next` round-trips through snapshot/restore.
expect {
    won2 = update({ ..init(0), phase: Won, stage: 2 }, 1, "next")
    won5 = update({ ..init(0), phase: Won, stage: 5 }, 1, "next")
    lost3 = update({ ..init(0), phase: Lost, stage: 3 }, 1, "next")
    lost_fever = update({ ..init(0), mode: Fever, phase: Lost }, 1, "next")
    fever_next = play(init(0), ["mode fever", "right", "right", "drop", "next"])
    noop = update(init(0), 1, "next")
    won2.stage == 3 and won2.mode == Stage and won2.phase == InProgress and
        count_nuisance(won2.board) == 8 and
        won5.mode == Endless and won5.phase == InProgress and
        lost3.stage == 3 and lost3.mode == Stage and lost3.phase == InProgress and
        count_nuisance(lost3.board) == 8 and lost3.score == 0 and
        lost_fever.mode == Fever and lost_fever.phase == InProgress and
        count_nuisance(lost_fever.board) == 1 and
        fever_next.mode == Endless and fever_next.phase == InProgress and
        same_model(restore(snapshot(fever_next)), fever_next) and
        noop.stage == 1 and noop.phase == InProgress and
        Str.contains(noop.notice, "next")
}

# 40. DANGER warning when the settled stack reaches row 3 or higher
#     (within ~3 rows of spawn top-out); absent for lower stacks/spawn.
expect {
    high = { ..init(0), board: set_cell(empty_board, 0, 3, Red) }
    safe = { ..init(0), board: set_cell(empty_board, 0, 4, Red) }
    hv = view(high)
    is_danger(high.board) and !is_danger(safe.board) and !is_danger(init(0).board) and
        Str.contains(hv, "DANGER") and
        Str.contains(hv, buttons_row(high)) and
        !Str.contains(view(safe), "DANGER") and
        !Str.contains(view(init(0)), "DANGER") and
        has_no_escape(hv) and all_lines_within(hv, 78)
}

# 41. Hints are paid and capped: debt at score 0, paid from score when
#     possible, 4th hint refused free, debt repaid from the winning lock
#     (535 - 25 = 510, still a clear because stage_score is untouched).
expect {
    f0 = update(init(0), 1, "mode fever")
    h1 = update(f0, 1, "hint")
    h3 = play(h1, ["hint", "hint"])
    h4 = update(h3, 1, "hint")
    win = play(h1, ["right", "right", "drop"])
    paid = update({ ..init(0), score: 100 }, 1, "hint")
    h1.hints_used == 1 and h1.hint_debt == 25 and Str.contains(h1.notice, "2 left") and
        h3.hints_used == 3 and h3.hint_debt == 75 and
        h4.hints_used == 3 and h4.hint_debt == 75 and Str.contains(h4.notice, "No hints left") and
        win.phase == Won and win.score == 510 and win.stage_score == 535 and
        win.hint_debt == 0 and Str.contains(win.notice, "grade S") and
        paid.score == 75 and paid.hint_debt == 0 and paid.hints_used == 1
}

# 42. Fever is seed-variant (odd seeds mirror, colors rotate) with no
#     solution leaked in the notice; seed 1 and seed 2 both still clear
#     for the full 535 through the real input path.
expect {
    f1 = update(init(1), 1, "mode fever")
    hint1 = update(f1, 1, "hint")
    win1 = play(f1, ["left", "drop"])
    win2 = play(init(2), ["mode fever", "right", "right", "drop"])
    Str.contains(hint1.notice, "col 1") and Str.contains(hint1.notice, "3-chain") and
        win1.phase == Won and win1.score == 535 and win1.max_chain == 3 and
        win2.phase == Won and win2.score == 535 and win2.max_chain == 3 and
        !Str.contains(f1.notice, "right") and !Str.contains(f1.notice, "drop")
}

# 43. `reset` restarts the same seed/mode/stage, archives a live attempt,
#     and keeps the overlay record and tape (snapshot round-trips).
expect {
    s = play(init(7), ["stage 3", "drop"])
    r = update(s, 1, "reset")
    fever_r = play(init(0), ["mode fever", "right", "reset"])
    endless_r = play(init(0), ["stage 5", "mode endless", "drop", "reset"])
    r.seed == 7 and r.mode == Stage and r.stage == 3 and r.phase == InProgress and
        r.score == 0 and r.pieces_locked == 0 and count_nuisance(r.board) == 8 and
        List.len(r.overlay.attempts) == 1 and
        same_model(restore(snapshot(r)), r) and
        fever_r.mode == Fever and fever_r.phase == InProgress and
        count_nuisance(fever_r.board) == 1 and
        endless_r.mode == Endless and endless_r.stage == 5 and endless_r.phase == InProgress
}

# 44. `seed <n>` keeps mode/stage and the fresh tape encodes the setup,
#     so snapshot/restore reproduces the exact re-seeded game.
expect {
    seeded_stage = play(init(0), ["stage 3", "drop", "seed 42"])
    seeded_fever = play(init(0), ["mode fever", "seed 1"])
    seeded_endless = play(init(0), ["stage 5", "mode endless", "seed 9"])
    seeded_stage.seed == 42 and seeded_stage.mode == Stage and seeded_stage.stage == 3 and
        snapshot(seeded_stage) == "CB1:42:1:stage 3" and
        same_model(restore(snapshot(seeded_stage)), seeded_stage) and
        seeded_fever.seed == 1 and seeded_fever.mode == Fever and
        cell_at(seeded_fever.board, 0, 10) == Nuisance and
        same_model(restore(snapshot(seeded_fever)), seeded_fever) and
        seeded_endless.seed == 9 and seeded_endless.mode == Endless and
        seeded_endless.stage == 5 and
        same_model(restore(snapshot(seeded_endless)), seeded_endless)
}

# 45. Input canonicalisation (case/brackets/aliases/spacing) is exact on
#     the tape; extra words, empty and unknown inputs get explanatory
#     notices and change nothing else.
expect {
    s0 = init(0)
    extra_drop = update(s0, 1, "drop now")
    extra_hint = update(s0, 1, "hint please")
    semi = update(s0, 1, "left;right")
    empty = update(s0, 1, "   ")
    unknown = update(s0, 1, "frobnicate")
    same_model(update(s0, 1, "  LEFT  "), update(s0, 1, "left")) and
        same_model(update(s0, 1, "[Left]"), update(s0, 1, "left")) and
        same_model(update(s0, 1, "(left)"), update(s0, 1, "l")) and
        same_model(update(s0, 1, "hard drop"), update(s0, 1, "drop")) and
        same_model(update(s0, 1, "soft drop"), update(s0, 1, "down")) and
        same_model(update(s0, 1, "MODE [Fever]"), update(s0, 1, "mode fever")) and
        same_model(update(s0, 1, "stage   3"), update(s0, 1, "stage 3")) and
        extra_drop.pieces_locked == 0 and Str.contains(extra_drop.notice, "extra words") and
        extra_hint.hints_used == 0 and extra_hint.hint_debt == 0 and
        update(s0, 1, "stage 2 extra").stage == 1 and
        Str.contains(update(s0, 1, "stage 2 extra").notice, "Usage:") and
        update(s0, 1, "seed 5 extra").seed == 0 and
        update(s0, 1, "mode fever extra").mode == Stage and
        update(s0, 1, "help me").inspect == "" and
        semi.active.col == 2 and Str.contains(semi.notice, "extra words") and
        same_model(restore(snapshot(semi)), semi) and
        Str.contains(empty.notice, "Type a command") and empty.command_log == ["noop"] and
        same_model(restore(snapshot(empty)), empty) and
        Str.contains(unknown.notice, "Unknown cmd") and unknown.active == s0.active and
        Str.contains(update(s0, 1, "resume").notice, "Not paused")
}

# 46. Buttons rows are state-aware and every label works when typed:
#     terminal [next]/[reset]/[help], paused [resume], help/replay rows.
expect {
    won = play(init(0), ["mode fever", "right", "right", "drop"])
    paused = update(init(0), 1, "pause")
    lost = { ..init(0), phase: Lost }
    help_open = update(won, 1, "[help]")
    replay_open = update(init(0), 1, "replay")
    Str.contains(view(won), "Buttons: [next] [reset] [help]") and
        update(won, 1, "[next]").mode == Endless and
        update(won, 1, "[reset]").mode == Fever and
        update(won, 1, "[reset]").phase == InProgress and
        help_open.inspect == "help" and
        Str.contains(view(help_open), "Buttons: [help] [next] [reset]") and
        Str.contains(view(paused), "Buttons: [resume] [reset] [help]") and
        !update(paused, 1, "[resume]").paused and
        Str.contains(view(lost), "Buttons: [next] [reset] [help]") and
        update(lost, 1, "[next]").phase == InProgress and
        Str.contains(view(replay_open), "Buttons: [replay] [help] [reset]") and
        update(replay_open, 1, "[replay]").inspect == "" and
        Str.contains(update(won, 1, "hint").notice, "Cleared") and
        update(won, 1, "hint").hints_used == 0 and
        update(paused, 1, "hint").hints_used == 0
}

# 47. GOAL line per mode and S-F grade at completion.
expect {
    won = play(init(0), ["mode fever", "right", "right", "drop"])
    Str.contains(view(init(0)), "GOAL: clear all # (0 left) + reach 80 pts (0/80)") and
        Str.contains(view(update(init(0), 1, "stage 2")), "GOAL: clear all # (4 left) + reach 160 pts") and
        Str.contains(view(update(init(0), 1, "mode endless")), "GOAL: survive") and
        Str.contains(view(update(init(0), 1, "mode fever")), "GOAL: 2+ chain") and
        grade_for(535, 500, 3, Bool.True) == "S" and
        grade_for(400, 500, 1, Bool.True) == "C" and
        grade_for(200, 500, 0, Bool.False) == "D" and
        grade_for(100, 500, 0, Bool.False) == "F" and
        grade_for(1500, 0, 0, Bool.False) == "S" and
        grade_for(999, 0, 0, Bool.False) == "B" and
        grade_for(99, 0, 0, Bool.False) == "F" and
        Str.contains(view(won), "Grade: S") and
        Str.contains(records(won), "\"grade\":\"S\"") and
        Str.contains(records(won), "\"hints_used\":0")
}

# 48. Lose to completion through the real input path: dropping onto a
#     near-full spawn column tops out, grades F, and `next` retries
#     the same stage.
expect {
    full_col2 = List.fold(
        range_u64(2, 12),
        empty_board,
        |b, r| set_cell(b, 2, r, color_from_index(r)),
    )
    s0 = {
        ..init(0),
        stage: 3,
        target_score: 280,
        board: full_col2,
        active: { col: 2, row: 1, dir: Up, pivot: Green, sat: Yellow },
    }
    lost = update(s0, 1, "drop")
    retry = update(lost, 1, "next")
    lost.phase == Lost and lost.score == 0 and
        Str.contains(lost.notice, "TOP OUT") and Str.contains(lost.notice, "grade F") and
        Str.contains(view(lost), "Grade: F") and
        retry.phase == InProgress and retry.mode == Stage and retry.stage == 3 and
        count_nuisance(retry.board) == 8 and retry.score == 0
}

# 49. Host ticks merge on the tape (`tick <n>`); legacy alias/unmerged
#     tapes still restore with their snapshot bytes preserved verbatim;
#     a forged tape containing a bare `seed` entry is rejected.
expect {
    ticks = play(init(0), ["tick", "tick", "tick"])
    legacy_alias = restore("CB1:0:3:l;cw;space")
    legacy_ticks = restore("CB1:0:2:tick;tick")
    ticks.command_log == ["tick 3"] and ticks.active.row == 4 and
        snapshot(ticks) == "CB1:0:1:tick 3" and
        same_model(restore(snapshot(ticks)), ticks) and
        same_model(play(init(0), ["tick", "tick"]), update(init(0), 1, "tick 2")) and
        snapshot(legacy_alias) == "CB1:0:3:l;cw;space" and
        legacy_alias.pieces_locked == 1 and
        legacy_alias.board == play(init(0), ["left", "rot", "drop"]).board and
        snapshot(legacy_ticks) == "CB1:0:2:tick;tick" and
        legacy_ticks.active.row == 3 and
        same_model(restore("CB1:0:1:seed 5"), init(0)) and
        same_model(restore("CB1:0:2:left;seed 5"), init(0))
}

# 50. Snapshot round-trip across a mixed run (hint debt, reset, pause,
#     mode switch) and across a re-seed that preserves the setup.
expect {
    s = play(
        init(9),
        ["stage 2", "left", "hint", "drop", "reset", "right", "drop", "pause", "tick", "resume", "mode fever", "hint"],
    )
    reseeded = play(update(s, 1, "seed 3"), ["left", "drop"])
    same_model(restore(snapshot(s)), s) and
        reseeded.seed == 3 and reseeded.mode == Fever and reseeded.stage == 2 and
        same_model(restore(snapshot(reseeded)), reseeded)
}

# 51. Escalation after a clear: stage 5 / Fever clear go to fast
#     endless (stage-5 gravity, 2 rows per tick), not a soft reset.
expect {
    fever_next = play(init(0), ["mode fever", "right", "right", "drop", "next"])
    won5_next = update({ ..init(0), phase: Won, stage: 5 }, 1, "next")
    fever_next.mode == Endless and fever_next.stage == 5 and
        Str.contains(fever_next.notice, "Fast endless") and
        update(fever_next, 1, "tick").active.row == fever_next.active.row + 2 and
        won5_next.mode == Endless and won5_next.stage == 5 and
        same_model(restore(snapshot(fever_next)), fever_next)
}

# 52. Win to completion through the real input path from a fresh seed,
#     then keep playing: clear -> next -> drop locks a piece in endless
#     with no dead-end, and the whole run snapshot round-trips.
expect {
    run = play(
        init(0),
        ["mode fever", "right", "right", "drop", "next", "left", "drop", "right", "drop"],
    )
    run.mode == Endless and run.phase == InProgress and
        run.pieces_locked == 2 and
        List.len(run.overlay.attempts) == 1 and
        same_model(restore(snapshot(run)), run)
}

# 53. Endless mode never terminates on stage target, preserving score across drops and snapshot/restore.
expect {
    e0 = update(init(0), 1, "mode endless")
    e1 = update({ ..e0, score: 5000, stage_score: 5000 }, 1, "drop")
    e0.mode == Endless
        and e1.mode == Endless
        and e1.phase == InProgress
        and e1.score >= 5000
        and same_model(restore(snapshot(e0)), e0)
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
