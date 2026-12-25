import replay.Overlay
import rng.Rng
import json.JsonText
import lib.RocText
import midway.CommandLog

## Pure deterministic integer slingshot ballistics puzzle across 6 escalating stages.
## Features seeded wind (id-rng), destructible Glass/Wood/Stone blocks shielding Targets,
## bridge-aware falling chain-collapse physics, 3 shot types (stone/heavy/split),
## shot budgets, 1-3 star ratings, and simultaneous multi-attempt ghost overlays
## powered by id-replay-overlay.

BlockKind : [Glass, Wood, Stone, Target]

Ammo : [StdStone, Heavy, Split]

StageState : [Playing, Cleared, Failed]

Block : {
    id : U64,
    kind : BlockKind,
    x : I64,
    y : I64,
    hp : I64,
    max_hp : I64,
    fall_dist : U64,
}

StageDef : {
    num : U64,
    name : Str,
    wind_range : I64,
    budget : U64,
    heavy_ammo : U64,
    split_ammo : U64,
    par3 : U64,
    par2 : U64,
    blocks : List(Block),
}

Projectile : {
    ox : I64,
    oy : I64,
    vx : I64,
    vy : I64,
    gravity : I64,
    ammo : Ammo,
    damage : I64,
    pierce_left : I64,
    can_split : Bool,
    start_tick : U64,
}

ShotResult : {
    blocks : List(Block),
    frames : List(Overlay.Frame),
    hit_target : Bool,
    blocks_broken : U64,
    targets_broken : U64,
    collapses : U64,
    points : U64,
    end_tick : U64,
    end_x : I64,
    end_y : I64,
    cause : Str,
    split_fired : Bool,
}

CollapseResult : {
    blocks : List(Block),
    blocks_broken : U64,
    targets_broken : U64,
    collapses : U64,
    points : U64,
}

Model : {
    seed : U64,
    stage : U64,
    stages_cleared : U64,
    stage_stars : List(U64),
    wind : I64,
    angle : I64,
    power : I64,
    ammo : Ammo,
    shots_left : U64,
    shots_used : U64,
    total_shots_fired : U64,
    heavy_left : U64,
    split_left : U64,
    blocks : List(Block),
    blocks_broken : U64,
    collapses : U64,
    score : U64,
    entry_score : U64,
    entry_blocks_broken : U64,
    entry_collapses : U64,
    show_preview : Bool,
    overlay : Overlay.Timeline,
    attempt_seq : U64,
    stage_state : StageState,
    phase : Str,
    inspect : Str,
    command_log : List(Str),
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
# Constants
# ---------------------------------------------------------------------------

grid_w : I64
grid_w = 64

grid_h : I64
grid_h = 16

scale : I64
scale = 1000

sling_gx : I64
sling_gx = 3

sling_gy : I64
sling_gy = 2

sling_ox : I64
sling_ox = 3000

sling_oy : I64
sling_oy = 2000

total_stages : U64
total_stages = 6

max_command_log : U64
max_command_log = 240

min_angle : I64
min_angle = 5

max_angle : I64
max_angle = 85

min_power : I64
min_power = 10

max_power : I64
max_power = 100

max_view_cols : U64
max_view_cols = 78

# ---------------------------------------------------------------------------
# Integer Trigonometry & Ballistics Kernel
# ---------------------------------------------------------------------------

## Exact rounded 1000 * sin(deg) on 5-degree knots from 0..90.
sin_knot : I64 -> I64
sin_knot = |k| {
    match k {
        0 => 0
        1 => 87
        2 => 174
        3 => 259
        4 => 342
        5 => 423
        6 => 500
        7 => 574
        8 => 643
        9 => 707
        10 => 766
        11 => 819
        12 => 866
        13 => 906
        14 => 940
        15 => 966
        16 => 985
        17 => 996
        _ => 1000
    }
}

## Linearly interpolated integer sin(deg) * 1000 for deg in [0, 90].
sin_x1000 : I64 -> I64
sin_x1000 = |deg| {
    d = clamp_i64(deg, 0, 90)
    k = d / 5
    rem = d % 5
    if k >= 18 {
        1000
    } else {
        a = sin_knot(k)
        b = sin_knot(k + 1)
        a + ((b - a) * rem) / 5
    }
}

## Integer cos(deg) * 1000 for deg in [0, 90].
cos_x1000 : I64 -> I64
cos_x1000 = |deg| sin_x1000(90 - clamp_i64(deg, 0, 90))

ammo_gravity : Ammo -> I64
ammo_gravity = |ammo| match ammo {
    StdStone => 140
    Heavy => 170
    Split => 135
}

ammo_damage : Ammo -> I64
ammo_damage = |ammo| match ammo {
    StdStone => 1
    Heavy => 3
    Split => 1
}

ammo_slug : Ammo -> Str
ammo_slug = |ammo| match ammo {
    StdStone => "stone"
    Heavy => "heavy"
    Split => "split"
}

wind_accel_of : I64 -> I64
wind_accel_of = |wind| wind * 10

launch_projectile : I64, I64, Ammo -> Projectile
launch_projectile = |angle, power, ammo| {
    v0 = power * 29
    vx = (v0 * cos_x1000(angle)) / scale
    vy = (v0 * sin_x1000(angle)) / scale
    pierce = match ammo {
        StdStone => 1
        Heavy => 0
        Split => 1
    }
    can_split = match ammo {
        Split => Bool.True
        _ => Bool.False
    }
    {
        ox: sling_ox,
        oy: sling_oy,
        vx,
        vy,
        gravity: ammo_gravity(ammo),
        ammo,
        damage: ammo_damage(ammo),
        pierce_left: pierce,
        can_split,
        start_tick: 0,
    }
}

## Closed-form integer parabola position at half-tick s (s >= 0).
parabola_at : Projectile, I64, I64 -> { px : I64, py : I64, gx : I64, gy : I64, vx_now : I64, vy_now : I64 }
parabola_at = |proj, wind_accel, s| {
    px = proj.ox + (proj.vx * s) / 2 + (wind_accel * s * s) / 8
    py = proj.oy + (proj.vy * s) / 2 - (proj.gravity * s * s) / 8
    vx_now = proj.vx + (wind_accel * s) / 2
    vy_now = proj.vy - (proj.gravity * s) / 2
    {
        px,
        py,
        gx: floor_div_1000(px),
        gy: floor_div_1000(py),
        vx_now,
        vy_now,
    }
}

floor_div_1000 : I64 -> I64
floor_div_1000 = |n| {
    if n >= 0 {
        n / 1000
    } else {
        -((-n + 999) / 1000)
    }
}

clamp_i64 : I64, I64, I64 -> I64
clamp_i64 = |val, lo, hi| {
    if val < lo { lo } else if val > hi { hi } else { val }
}

# ---------------------------------------------------------------------------
# Stage Definitions & Seeded Wind
# ---------------------------------------------------------------------------

mk_block : U64, BlockKind, I64, I64 -> Block
mk_block = |id, kind, x, y| {
    max_hp = match kind {
        Glass => 1
        Wood => 2
        Stone => 3
        Target => 1
    }
    { id, kind, x, y, hp: max_hp, max_hp, fall_dist: 0 }
}

block_points : BlockKind -> U64
block_points = |kind| match kind {
    Glass => 50
    Wood => 100
    Stone => 150
    Target => 500
}

stage_def : U64 -> StageDef
stage_def = |num| {
    match num {
        1 => {
            num: 1,
            name: "Glass Outpost",
            wind_range: 2,
            budget: 4,
            heavy_ammo: 1,
            split_ammo: 1,
            par3: 1,
            par2: 2,
            blocks: [
                mk_block(1, Glass, 34, 0),
                mk_block(2, Glass, 34, 1),
                mk_block(3, Glass, 38, 0),
                mk_block(4, Glass, 38, 1),
                mk_block(5, Glass, 34, 2),
                mk_block(6, Glass, 35, 2),
                mk_block(7, Glass, 36, 2),
                mk_block(8, Glass, 37, 2),
                mk_block(9, Glass, 38, 2),
                mk_block(10, Target, 36, 0),
            ],
        }
        2 => {
            num: 2,
            name: "Timber Watch",
            wind_range: 3,
            budget: 5,
            heavy_ammo: 2,
            split_ammo: 1,
            par3: 2,
            par2: 3,
            blocks: [
                mk_block(1, Wood, 38, 0),
                mk_block(2, Glass, 38, 1),
                mk_block(3, Wood, 42, 0),
                mk_block(4, Glass, 42, 1),
                mk_block(5, Wood, 38, 2),
                mk_block(6, Wood, 39, 2),
                mk_block(7, Wood, 40, 2),
                mk_block(8, Wood, 41, 2),
                mk_block(9, Wood, 42, 2),
                mk_block(10, Target, 40, 0),
                mk_block(11, Glass, 39, 3),
                mk_block(12, Glass, 41, 3),
                mk_block(13, Target, 40, 3),
                mk_block(14, Glass, 39, 4),
                mk_block(15, Glass, 40, 4),
                mk_block(16, Glass, 41, 4),
            ],
        }
        3 => {
            num: 3,
            name: "Twin Arches",
            wind_range: 4,
            budget: 5,
            heavy_ammo: 2,
            split_ammo: 2,
            par3: 2,
            par2: 3,
            blocks: [
                mk_block(1, Wood, 28, 0),
                mk_block(2, Wood, 32, 0),
                mk_block(3, Glass, 28, 1),
                mk_block(4, Glass, 29, 1),
                mk_block(5, Glass, 30, 1),
                mk_block(6, Glass, 31, 1),
                mk_block(7, Glass, 32, 1),
                mk_block(8, Target, 30, 0),
                mk_block(9, Glass, 44, 0),
                mk_block(10, Glass, 48, 0),
                mk_block(11, Wood, 44, 1),
                mk_block(12, Wood, 45, 1),
                mk_block(13, Wood, 46, 1),
                mk_block(14, Wood, 47, 1),
                mk_block(15, Wood, 48, 1),
                mk_block(16, Target, 46, 0),
            ],
        }
        4 => {
            num: 4,
            name: "Stone Bastion",
            wind_range: 4,
            budget: 6,
            heavy_ammo: 2,
            split_ammo: 2,
            par3: 2,
            par2: 4,
            blocks: [
                mk_block(1, Stone, 34, 0),
                mk_block(2, Stone, 34, 1),
                mk_block(3, Stone, 34, 2),
                mk_block(4, Stone, 34, 3),
                mk_block(5, Target, 39, 0),
                mk_block(6, Glass, 39, 1),
                mk_block(7, Stone, 39, 2),
                mk_block(8, Wood, 45, 0),
                mk_block(9, Wood, 45, 1),
                mk_block(10, Glass, 45, 2),
                mk_block(11, Target, 45, 3),
            ],
        }
        5 => {
            num: 5,
            name: "Cascade Keep",
            wind_range: 4,
            budget: 6,
            heavy_ammo: 3,
            split_ammo: 2,
            par3: 3,
            par2: 4,
            blocks: [
                mk_block(1, Glass, 36, 0),
                mk_block(2, Wood, 40, 0),
                mk_block(3, Glass, 44, 0),
                mk_block(4, Target, 38, 0),
                mk_block(5, Target, 42, 0),
                mk_block(6, Wood, 36, 1),
                mk_block(7, Wood, 37, 1),
                mk_block(8, Wood, 38, 1),
                mk_block(9, Wood, 39, 1),
                mk_block(10, Wood, 40, 1),
                mk_block(11, Wood, 41, 1),
                mk_block(12, Wood, 42, 1),
                mk_block(13, Wood, 43, 1),
                mk_block(14, Wood, 44, 1),
                mk_block(15, Stone, 38, 2),
                mk_block(16, Stone, 42, 2),
                mk_block(17, Wood, 46, 0),
                mk_block(18, Target, 46, 1),
            ],
        }
        _ => {
            num: 6,
            name: "Grand Citadel",
            wind_range: 4,
            budget: 7,
            heavy_ammo: 3,
            split_ammo: 3,
            par3: 3,
            par2: 5,
            blocks: [
                mk_block(1, Stone, 32, 0),
                mk_block(2, Stone, 32, 1),
                mk_block(3, Stone, 32, 2),
                mk_block(4, Target, 36, 0),
                mk_block(5, Glass, 36, 1),
                mk_block(6, Wood, 36, 2),
                mk_block(7, Stone, 42, 0),
                mk_block(8, Stone, 42, 1),
                mk_block(9, Wood, 43, 0),
                mk_block(10, Wood, 44, 0),
                mk_block(11, Target, 45, 0),
                mk_block(12, Glass, 46, 0),
                mk_block(13, Glass, 46, 1),
                mk_block(14, Wood, 42, 2),
                mk_block(15, Wood, 43, 2),
                mk_block(16, Wood, 44, 2),
                mk_block(17, Wood, 45, 2),
                mk_block(18, Wood, 46, 2),
                mk_block(19, Stone, 44, 3),
                mk_block(20, Glass, 44, 4),
                mk_block(21, Target, 44, 5),
            ],
        }
    }
}

stage_wind : U64, U64, I64 -> I64
stage_wind = |seed, stage_num, range| {
    if range <= 0 {
        0
    } else {
        r0 = Rng.initialize(seed)
        r1 = Rng.step(U64.plus_wrap(r0, U64.times_wrap(stage_num, 2654435761)))
        r2 = Rng.step(r1)
        span = I64.to_u64_wrap(range * 2 + 1)
        U64.to_i64_wrap(r2 % span) - range
    }
}

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    clean_seed = seed % 1000000
    def = stage_def(1)
    {
        seed: clean_seed,
        stage: 1,
        stages_cleared: 0,
        stage_stars: [0, 0, 0, 0, 0, 0],
        wind: stage_wind(clean_seed, 1, def.wind_range),
        angle: 45,
        power: 65,
        ammo: StdStone,
        shots_left: def.budget,
        shots_used: 0,
        total_shots_fired: 0,
        heavy_left: def.heavy_ammo,
        split_left: def.split_ammo,
        blocks: def.blocks,
        blocks_broken: 0,
        collapses: 0,
        score: 0,
        entry_score: 0,
        entry_blocks_broken: 0,
        entry_collapses: 0,
        show_preview: Bool.True,
        overlay: Overlay.empty_with_cap(64),
        attempt_seq: 0,
        stage_state: Playing,
        phase: "in_progress",
        inspect: "",
        command_log: [],
        notice: "Stage 1: Glass Outpost. Aim angle/power, 'fire' (or 'p' preview).",
    }
}

# Advancing to a fresh stage banks the current totals as the entry snapshot;
# retrying restores that snapshot so stage points cannot be farmed by
# clear -> retry -> re-clear (or bank-then-fail -> retry).
load_stage : Model, U64, Str -> Model
load_stage = |m, stage_num, note| {
    load_stage_with_entry(
        { ..m, entry_score: m.score, entry_blocks_broken: m.blocks_broken, entry_collapses: m.collapses },
        stage_num,
        note,
    )
}

retry_stage : Model, Str -> Model
retry_stage = |m, note| {
    load_stage_with_entry(
        { ..m, score: m.entry_score, blocks_broken: m.entry_blocks_broken, collapses: m.entry_collapses },
        m.stage,
        note,
    )
}

load_stage_with_entry : Model, U64, Str -> Model
load_stage_with_entry = |m, stage_num, note| {
    def = stage_def(stage_num)
    {
        ..m,
        stage: def.num,
        wind: stage_wind(m.seed, def.num, def.wind_range),
        ammo: StdStone,
        shots_left: def.budget,
        shots_used: 0,
        heavy_left: def.heavy_ammo,
        split_left: def.split_ammo,
        blocks: def.blocks,
        stage_state: Playing,
        phase: if m.stages_cleared >= total_stages { "won" } else { "in_progress" },
        inspect: "",
        notice: note,
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Block Helpers & Structural Collapse Engine
# ---------------------------------------------------------------------------

has_block_at : List(Block), I64, I64 -> Bool
has_block_at = |blocks, gx, gy| List.any(blocks, |b| b.x == gx and b.y == gy)

id_in_list : List(U64), U64 -> Bool
id_in_list = |ids, target| List.any(ids, |id| id == target)

targets_remaining : List(Block) -> U64
targets_remaining = |blocks| {
    List.fold(blocks, 0, |acc, b| match b.kind {
        Target => acc + 1
        _ => acc
    })
}

total_stars : List(U64) -> U64
total_stars = |stars| List.fold(stars, 0, |acc, s| acc + s)

set_stage_stars : List(U64), U64, U64 -> List(U64)
set_stage_stars = |stars, stage_num, earned| {
    idx = if stage_num >= 1 { stage_num - 1 } else { 0 }
    List.map_with_index(stars, |cur, i| {
        if i == idx and earned > cur { earned } else { cur }
    })
}

find_block_at : List(Block), I64, I64 -> Try(Block, [NotFound])
find_block_at = |blocks, gx, gy| {
    List.fold_until(blocks, Err(NotFound), |_acc, b| {
        if b.x == gx and b.y == gy { Break(Ok(b)) } else { Continue(Err(NotFound)) }
    })
}

has_supported_at : List(Block), List(U64), I64, I64 -> Bool
has_supported_at = |blocks, supported, gx, gy| {
    List.any(blocks, |b| b.x == gx and b.y == gy and id_in_list(supported, b.id))
}

## Walk left or right from (x, y) across contiguous blocks on row y up to `rem` cells,
## returning Bool.True as soon as a block resting on a supported cell at (nx, y - 1) is found.
has_anchor_dir : List(Block), List(U64), I64, I64, I64, U64 -> Bool
has_anchor_dir = |blocks, supported, x, y, step, rem| {
    if has_supported_at(blocks, supported, x, y - 1) {
        Bool.True
    } else if rem == 0 {
        Bool.False
    } else {
        nx = x + step
        if has_block_at(blocks, nx, y) {
            has_anchor_dir(blocks, supported, nx, y, step, rem - 1)
        } else {
            Bool.False
        }
    }
}

## Compute the IDs of all structurally supported blocks.
## Grounded blocks (y == 0) are supported; vertical stacks propagate support upward;
## horizontal lintel beams are supported when a contiguous span has a supported anchor
## at y - 1 within 5 cells on BOTH the left and right sides.
compute_supported : List(Block) -> List(U64)
compute_supported = |blocks| {
    base = List.fold(blocks, [], |acc, b| if b.y == 0 { List.append(acc, b.id) } else { acc })
    support_fixpoint(blocks, base, 18)
}

support_fixpoint : List(Block), List(U64), U64 -> List(U64)
support_fixpoint = |blocks, supported, passes| {
    if passes == 0 {
        supported
    } else {
        next = List.fold(blocks, supported, |acc, b| {
            if id_in_list(acc, b.id) {
                acc
            } else if has_supported_at(blocks, acc, b.x, b.y - 1) {
                List.append(acc, b.id)
            } else if b.y > 0 {
                if has_anchor_dir(blocks, acc, b.x, b.y, -1, 5) and has_anchor_dir(blocks, acc, b.x, b.y, 1, 5) {
                    List.append(acc, b.id)
                } else {
                    acc
                }
            } else {
                acc
            }
        })
        if List.len(next) == List.len(supported) {
            next
        } else {
            support_fixpoint(blocks, next, passes - 1)
        }
    }
}

all_supported : List(Block) -> Bool
all_supported = |blocks| List.len(compute_supported(blocks)) == List.len(blocks)

apply_damage_to_id : List(Block), U64, I64 -> { blocks : List(Block), broken : U64, targets_hit : U64, points : U64, destroyed : Bool }
apply_damage_to_id = |blocks, target_id, dmg| {
    if dmg <= 0 {
        { blocks, broken: 0, targets_hit: 0, points: 0, destroyed: Bool.False }
    } else {
        res = List.fold(blocks, { out: [], broken: 0.U64, targets_hit: 0.U64, points: 0.U64, destroyed: Bool.False }, |acc, b| {
            if b.id == target_id {
                nhp = b.hp - dmg
                if nhp <= 0 {
                    tb = match b.kind {
                        Target => 1.U64
                        _ => 0.U64
                    }
                    {
                        out: acc.out,
                        broken: acc.broken + 1,
                        targets_hit: acc.targets_hit + tb,
                        points: acc.points + block_points(b.kind),
                        destroyed: Bool.True,
                    }
                } else {
                    { ..acc, out: List.append(acc.out, { ..b, hp: nhp }) }
                }
            } else {
                { ..acc, out: List.append(acc.out, b) }
            }
        })
        { blocks: res.out, broken: res.broken, targets_hit: res.targets_hit, points: res.points, destroyed: res.destroyed }
    }
}

apply_splash : List(Block), I64, I64, I64 -> { blocks : List(Block), broken : U64, targets_hit : U64, points : U64 }
apply_splash = |blocks, gx, gy, dmg| {
    if dmg <= 0 {
        { blocks, broken: 0, targets_hit: 0, points: 0 }
    } else {
        res = List.fold(blocks, { out: [], broken: 0.U64, targets_hit: 0.U64, points: 0.U64 }, |acc, b| {
            dx = if b.x >= gx { b.x - gx } else { gx - b.x }
            dy = if b.y >= gy { b.y - gy } else { gy - b.y }
            if dx + dy == 1 {
                nhp = b.hp - dmg
                if nhp <= 0 {
                    tb = match b.kind {
                        Target => 1.U64
                        _ => 0.U64
                    }
                    {
                        out: acc.out,
                        broken: acc.broken + 1,
                        targets_hit: acc.targets_hit + tb,
                        points: acc.points + block_points(b.kind),
                    }
                } else {
                    { ..acc, out: List.append(acc.out, { ..b, hp: nhp }) }
                }
            } else {
                { ..acc, out: List.append(acc.out, b) }
            }
        })
        { blocks: res.out, broken: res.broken, targets_hit: res.targets_hit, points: res.points }
    }
}

fall_self_damage : BlockKind, U64 -> I64
fall_self_damage = |kind, fd| {
    if fd == 0 {
        0
    } else {
        fdi = U64.to_i64_wrap(fd)
        match kind {
            Target => fdi
            Glass => fdi
            Wood => if fd >= 2 { fdi } else { 1 }
            Stone => if fd >= 2 { 1 } else { 0 }
        }
    }
}

fall_crush_damage : BlockKind, U64 -> I64
fall_crush_damage = |_kind, fd| {
    if fd == 0 { 0 } else { 1 }
}

## Move unsupported blocks down row by row (bottom-to-top) and apply impact/crush damage.
settle_collapse : List(Block) -> CollapseResult
settle_collapse = |blocks| collapse_loop({ blocks, blocks_broken: 0, targets_broken: 0, collapses: 0, points: 0 }, 24)

collapse_loop : CollapseResult, U64 -> CollapseResult
collapse_loop = |state, passes| {
    if passes == 0 {
        state
    } else {
        supported = compute_supported(state.blocks)
        moved_res = drop_rows(state.blocks, supported, 1, Bool.False)
        landed_res = resolve_landings(moved_res.blocks)
        next = {
            blocks: landed_res.blocks,
            blocks_broken: state.blocks_broken + landed_res.blocks_broken,
            targets_broken: state.targets_broken + landed_res.targets_broken,
            collapses: state.collapses + landed_res.collapses,
            points: state.points + landed_res.points,
        }
        if moved_res.moved or landed_res.collapses > 0 or landed_res.blocks_broken > 0 {
            collapse_loop(next, passes - 1)
        } else {
            next
        }
    }
}

drop_rows : List(Block), List(U64), I64, Bool -> { blocks : List(Block), moved : Bool }
drop_rows = |blocks, supported, row, moved_any| {
    if row >= grid_h {
        { blocks, moved: moved_any }
    } else {
        step = List.fold(blocks, { out: blocks, moved: moved_any }, |acc, b| {
            if b.y == row and !id_in_list(supported, b.id) and !has_block_at(acc.out, b.x, row - 1) {
                updated = List.map(acc.out, |item| {
                    if item.id == b.id {
                        { ..item, y: row - 1, fall_dist: item.fall_dist + 1 }
                    } else {
                        item
                    }
                })
                { out: updated, moved: Bool.True }
            } else {
                acc
            }
        })
        drop_rows(step.out, supported, row + 1, step.moved)
    }
}

resolve_landings : List(Block) -> CollapseResult
resolve_landings = |blocks| {
    falling = List.keep_if(blocks, |b| b.fall_dist > 0)
    List.fold(falling, { blocks, blocks_broken: 0, targets_broken: 0, collapses: 0, points: 0 }, |acc, snap| {
        match find_block_by_id(acc.blocks, snap.id) {
            Err(_) => acc
            Ok(cur) => {
                if cur.fall_dist == 0 {
                    acc
                } else {
                    rests = cur.y == 0 or has_block_at(acc.blocks, cur.x, cur.y - 1)
                    if !rests {
                        acc
                    } else {
                        crush_dmg = fall_crush_damage(cur.kind, cur.fall_dist)
                        self_dmg = fall_self_damage(cur.kind, cur.fall_dist)
                        below_res = if cur.y > 0 and crush_dmg > 0 {
                            match find_block_at(acc.blocks, cur.x, cur.y - 1) {
                                Ok(below) => apply_damage_to_id(acc.blocks, below.id, crush_dmg)
                                Err(_) => { blocks: acc.blocks, broken: 0, targets_hit: 0, points: 0, destroyed: Bool.False }
                            }
                        } else {
                            { blocks: acc.blocks, broken: 0, targets_hit: 0, points: 0, destroyed: Bool.False }
                        }
                        cleared_fd = List.map(below_res.blocks, |item| {
                            if item.id == cur.id { { ..item, fall_dist: 0 } } else { item }
                        })
                        self_res = apply_damage_to_id(cleared_fd, cur.id, self_dmg)
                        event_hit = if self_dmg > 0 or (cur.y > 0 and crush_dmg > 0) { 1.U64 } else { 0.U64 }
                        event_pts = event_hit * 25
                        {
                            blocks: self_res.blocks,
                            blocks_broken: acc.blocks_broken + below_res.broken + self_res.broken,
                            targets_broken: acc.targets_broken + below_res.targets_hit + self_res.targets_hit,
                            collapses: acc.collapses + event_hit,
                            points: acc.points + below_res.points + self_res.points + event_pts,
                        }
                    }
                }
            }
        }
    })
}

find_block_by_id : List(Block), U64 -> Try(Block, [NotFound])
find_block_by_id = |blocks, id| {
    List.fold_until(blocks, Err(NotFound), |_acc, b| {
        if b.id == id { Break(Ok(b)) } else { Continue(Err(NotFound)) }
    })
}

# ---------------------------------------------------------------------------
# Projectile Simulation & Preview
# ---------------------------------------------------------------------------

preview_cells : I64, I64, I64, Ammo, List(Block) -> List({ gx : I64, gy : I64 })
preview_cells = |angle, power, wind, ammo, blocks| {
    proj = launch_projectile(angle, power, ammo)
    wa = wind_accel_of(wind)
    preview_loop(proj, wa, blocks, 2, [])
}

preview_loop : Projectile, I64, List(Block), I64, List({ gx : I64, gy : I64 }) -> List({ gx : I64, gy : I64 })
preview_loop = |proj, wa, blocks, s, acc| {
    if s > 84 {
        acc
    } else {
        pt = parabola_at(proj, wa, s)
        if pt.gx < 0 or pt.gx >= grid_w or pt.gy < 0 {
            acc
        } else if has_block_at(blocks, pt.gx, pt.gy) {
            List.append(acc, { gx: pt.gx, gy: pt.gy })
        } else {
            next_acc = if pt.gy < grid_h {
                List.append(acc, { gx: pt.gx, gy: pt.gy })
            } else {
                acc
            }
            preview_loop(proj, wa, blocks, s + 2, next_acc)
        }
    }
}

simulate_shot : I64, I64, I64, Ammo, List(Block) -> ShotResult
simulate_shot = |angle, power, wind, ammo, blocks| {
    proj = launch_projectile(angle, power, ammo)
    wa = wind_accel_of(wind)
    start_frame = { tick: 0, x: sling_gx, y: sling_gy, state: ammo_slug(ammo) }
    init_res = {
        blocks,
        frames: [start_frame],
        hit_target: Bool.False,
        blocks_broken: 0,
        targets_broken: 0,
        collapses: 0,
        points: 0,
        end_tick: 0,
        end_x: sling_gx,
        end_y: sling_gy,
        cause: "out_of_bounds",
        split_fired: Bool.False,
    }
    raw = step_projectile(proj, wa, 1, init_res)
    collapsed = settle_collapse(raw.blocks)
    {
        ..raw,
        blocks: collapsed.blocks,
        hit_target: raw.hit_target or collapsed.targets_broken > 0,
        blocks_broken: raw.blocks_broken + collapsed.blocks_broken,
        targets_broken: raw.targets_broken + collapsed.targets_broken,
        collapses: raw.collapses + collapsed.collapses,
        points: raw.points + collapsed.points,
    }
}

step_projectile : Projectile, I64, I64, ShotResult -> ShotResult
step_projectile = |proj, wa, s, res| {
    tick = proj.start_tick + I64.to_u64_wrap((s + 1) / 2)
    if s > 120 {
        { ..res, end_tick: tick, cause: "timeout" }
    } else {
        pt = parabola_at(proj, wa, s)
        frame_ok = (s % 2 == 0) and pt.gx >= 0 and pt.gx < grid_w
        frames1 = if frame_ok {
            List.append(res.frames, { tick, x: pt.gx, y: clamp_i64(pt.gy, 0, grid_h - 1), state: ammo_slug(proj.ammo) })
        } else {
            res.frames
        }
        if proj.can_split and s >= 6 and pt.vy_now <= 0 and pt.gx >= 0 and pt.gx < grid_w and pt.gy >= 0 {
            split_frame = { tick, x: pt.gx, y: clamp_i64(pt.gy, 0, grid_h - 1), state: "split" }
            s_frames = List.append(frames1, split_frame)
            child1 : Projectile
            child1 = {
                ox: pt.px,
                oy: pt.py,
                vx: pt.vx_now - 240,
                vy: pt.vy_now + 220,
                gravity: proj.gravity,
                ammo: Split,
                damage: 1,
                pierce_left: 1,
                can_split: Bool.False,
                start_tick: tick,
            }
            child2 : Projectile
            child2 = {
                ox: pt.px,
                oy: pt.py,
                vx: pt.vx_now,
                vy: pt.vy_now,
                gravity: proj.gravity,
                ammo: Split,
                damage: 1,
                pierce_left: 1,
                can_split: Bool.False,
                start_tick: tick,
            }
            child3 : Projectile
            child3 = {
                ox: pt.px,
                oy: pt.py,
                vx: pt.vx_now + 240,
                vy: pt.vy_now - 180,
                gravity: proj.gravity,
                ammo: Split,
                damage: 1,
                pierce_left: 1,
                can_split: Bool.False,
                start_tick: tick,
            }
            r0 = { ..res, frames: s_frames, split_fired: Bool.True, end_tick: tick, end_x: pt.gx, end_y: clamp_i64(pt.gy, 0, grid_h - 1) }
            r1 = step_projectile(child1, wa, 1, r0)
            r2 = step_projectile(child2, wa, 1, { ..r1, frames: r1.frames })
            step_projectile(child3, wa, 1, { ..r2, frames: r2.frames })
        } else if pt.gx < 0 or pt.gx >= grid_w {
            clx = clamp_i64(pt.gx, 0, grid_w - 1)
            cly = clamp_i64(pt.gy, 0, grid_h - 1)
            {
                ..res,
                frames: List.append(frames1, { tick, x: clx, y: cly, state: ammo_slug(proj.ammo) }),
                end_tick: tick,
                end_x: clx,
                end_y: cly,
                cause: "out_of_bounds",
            }
        } else if pt.gy < 0 {
            {
                ..res,
                frames: List.append(frames1, { tick, x: pt.gx, y: 0, state: ammo_slug(proj.ammo) }),
                end_tick: tick,
                end_x: pt.gx,
                end_y: 0,
                cause: "ground",
            }
        } else {
            match find_block_at(res.blocks, pt.gx, pt.gy) {
                Err(_) => step_projectile(proj, wa, s + 1, { ..res, frames: frames1 })
                Ok(hit) => {
                    hit_res = apply_damage_to_id(res.blocks, hit.id, proj.damage)
                    splash_res = match proj.ammo {
                        Heavy => apply_splash(hit_res.blocks, pt.gx, pt.gy, 1)
                        _ => { blocks: hit_res.blocks, broken: 0, targets_hit: 0, points: 0 }
                    }
                    hit_is_target = match hit.kind {
                        Target => Bool.True
                        _ => Bool.False
                    }
                    hit_is_glass = match hit.kind {
                        Glass => Bool.True
                        _ => Bool.False
                    }
                    impact_frame = { tick, x: pt.gx, y: clamp_i64(pt.gy, 0, grid_h - 1), state: "hit" }
                    next_res = {
                        ..res,
                        blocks: splash_res.blocks,
                        frames: List.append(frames1, impact_frame),
                        hit_target: res.hit_target or hit_is_target or splash_res.targets_hit > 0,
                        blocks_broken: res.blocks_broken + hit_res.broken + splash_res.broken,
                        targets_broken: res.targets_broken + hit_res.targets_hit + splash_res.targets_hit,
                        points: res.points + hit_res.points + splash_res.points,
                        end_tick: tick,
                        end_x: pt.gx,
                        end_y: clamp_i64(pt.gy, 0, grid_h - 1),
                        cause: if hit_is_target { "target" } else { "block" },
                    }
                    if hit_res.destroyed and (hit_is_glass or hit_is_target) and proj.pierce_left > 0 {
                        step_projectile({ ..proj, pierce_left: proj.pierce_left - 1 }, wa, s + 1, next_res)
                    } else {
                        next_res
                    }
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Command Handling
# ---------------------------------------------------------------------------

ascii_lower : Str -> Str
ascii_lower = |s| {
    bytes = List.map(Str.to_utf8(s), |b| {
        if b >= 65 and b <= 90 { b + 32 } else { b }
    })
    match Str.from_utf8(bytes) {
        Ok(out) => out
        Err(_) => s
    }
}

parse_i64_simple : Str -> Try(I64, [Invalid])
parse_i64_simple = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "-") {
        rest = Str.drop_prefix(trimmed, "-")
        match RocText.canonical_u64(rest) {
            Ok(n) => Ok(-U64.to_i64_wrap(n))
            Err(_) => Err(Invalid)
        }
    } else {
        match RocText.canonical_u64(trimmed) {
            Ok(n) => Ok(U64.to_i64_wrap(n))
            Err(_) => Err(Invalid)
        }
    }
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    if raw == " " {
        "space"
    } else {
        trimmed = ascii_lower(Str.trim(raw))
        bytes = List.keep_if(Str.to_utf8(trimmed), |b| b != 58 and b != 59)
        match Str.from_utf8(bytes) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

append_log : List(Str), Str -> List(Str)
append_log = |log, cmd| {
    if cmd == "" {
        log
    } else {
        next = List.append(log, cmd)
        if List.len(next) > max_command_log {
            List.sublist(next, { start: List.len(next) - max_command_log, len: max_command_log })
        } else {
            next
        }
    }
}

update : Model, U64, Str -> Model
update = |m, _tick, raw_cmd| {
    cmd = sanitize_cmd(raw_cmd)
    if cmd == "" {
        m
    } else {
        next = apply_cmd(m, cmd)
        if cmd == "records" {
            { ..next, command_log: append_log(m.command_log, cmd) }
        } else {
            { ..next, command_log: append_log(next.command_log, cmd) }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, raw_cmd| update(m, 1, raw_cmd)

apply_cmd : Model, Str -> Model
apply_cmd = |m, cmd| {
    if cmd == "records" {
        next_inspect = if m.inspect == "records" { "" } else { "records" }
        { ..m, inspect: next_inspect }
    } else if cmd == "help" or cmd == "h" or cmd == "?" {
        next_inspect = if m.inspect == "help" { "" } else { "help" }
        { ..m, inspect: next_inspect, notice: "Showing help. Type 'help' to return." }
    } else if cmd == "legend" or cmd == "l" {
        next_inspect = if m.inspect == "legend" { "" } else { "legend" }
        { ..m, inspect: next_inspect, notice: "Showing legend. Type 'legend' to return." }
    } else if cmd == "overlay" or cmd == "replays" or cmd == "replay" {
        next_inspect = if m.inspect == "overlay" { "" } else { "overlay" }
        { ..m, inspect: next_inspect, notice: "Showing multi-replay overlay. Type 'overlay' to return." }
    } else if cmd == "preview" or cmd == "p" {
        sp = !m.show_preview
        msg = if sp { "Preview arc ON." } else { "Preview arc OFF." }
        { ..m, show_preview: sp, inspect: "", notice: msg }
    } else if cmd == "up" or cmd == "u" or cmd == "w" or cmd == "^" {
        ang = clamp_i64(m.angle + 5, min_angle, max_angle)
        { ..m, angle: ang, inspect: "", notice: "Angle set to ${I64.to_str(ang)} deg." }
    } else if cmd == "down" or cmd == "s" or cmd == "v" {
        ang = clamp_i64(m.angle - 5, min_angle, max_angle)
        { ..m, angle: ang, inspect: "", notice: "Angle set to ${I64.to_str(ang)} deg." }
    } else if cmd == "right" or cmd == "+" or cmd == "d" or cmd == ">" {
        pwr = clamp_i64(m.power + 5, min_power, max_power)
        { ..m, power: pwr, inspect: "", notice: "Power set to ${I64.to_str(pwr)}%." }
    } else if cmd == "left" or cmd == "-" or cmd == "a" or cmd == "<" {
        pwr = clamp_i64(m.power - 5, min_power, max_power)
        { ..m, power: pwr, inspect: "", notice: "Power set to ${I64.to_str(pwr)}%." }
    } else if cmd == "fine-up" or cmd == "fine up" {
        ang = clamp_i64(m.angle + 1, min_angle, max_angle)
        { ..m, angle: ang, inspect: "", notice: "Angle set to ${I64.to_str(ang)} deg (fine)." }
    } else if cmd == "fine-down" or cmd == "fine down" {
        ang = clamp_i64(m.angle - 1, min_angle, max_angle)
        { ..m, angle: ang, inspect: "", notice: "Angle set to ${I64.to_str(ang)} deg (fine)." }
    } else if cmd == "fine-right" or cmd == "fine right" {
        pwr = clamp_i64(m.power + 1, min_power, max_power)
        { ..m, power: pwr, inspect: "", notice: "Power set to ${I64.to_str(pwr)}% (fine)." }
    } else if cmd == "fine-left" or cmd == "fine left" {
        pwr = clamp_i64(m.power - 1, min_power, max_power)
        { ..m, power: pwr, inspect: "", notice: "Power set to ${I64.to_str(pwr)}% (fine)." }
    } else if cmd == "fire" or cmd == "f" or cmd == "space" or cmd == "shoot" or cmd == "launch" {
        cmd_fire(m)
    } else if cmd == "hint" {
        cmd_hint(m)
    } else if cmd == "goal" {
        { ..m, inspect: "", notice: goal_line(m) }
    } else if cmd == "score" {
        { ..m, inspect: "", notice: "Score ${U64.to_str(m.score)} | stars ${U64.to_str(total_stars(m.stage_stars))}/18 | grade ${grade(m)} | cleared ${U64.to_str(m.stages_cleared)}/6." }
    } else if cmd == "stone" {
        cmd_select_ammo(m, StdStone)
    } else if cmd == "heavy" {
        cmd_select_ammo(m, Heavy)
    } else if cmd == "split" {
        cmd_select_ammo(m, Split)
    } else if cmd == "next" or cmd == "n" {
        cmd_next_stage(m)
    } else if cmd == "retry" or cmd == "restart" {
        def = stage_def(m.stage)
        retry_stage(m, "Retrying stage ${U64.to_str(def.num)}: ${def.name}. Score restored to stage entry (${U64.to_str(m.entry_score)}).")
    } else if cmd == "reset" {
        reset_campaign(m, m.seed, Bool.True)
    } else if Str.starts_with(cmd, "angle ") {
        arg = Str.drop_prefix(cmd, "angle ")
        cmd_set_angle(m, arg)
    } else if Str.starts_with(cmd, "ang ") {
        arg = Str.drop_prefix(cmd, "ang ")
        cmd_set_angle(m, arg)
    } else if Str.starts_with(cmd, "power ") {
        arg = Str.drop_prefix(cmd, "power ")
        cmd_set_power(m, arg)
    } else if Str.starts_with(cmd, "pow ") {
        arg = Str.drop_prefix(cmd, "pow ")
        cmd_set_power(m, arg)
    } else if Str.starts_with(cmd, "ammo ") {
        arg = Str.trim(Str.drop_prefix(cmd, "ammo "))
        cmd_ammo_name(m, arg)
    } else if Str.starts_with(cmd, "shot ") {
        arg = Str.trim(Str.drop_prefix(cmd, "shot "))
        cmd_ammo_name(m, arg)
    } else if Str.starts_with(cmd, "seed ") {
        arg = Str.trim(Str.drop_prefix(cmd, "seed "))
        match RocText.canonical_u64(arg) {
            Ok(n) => reset_campaign(m, n, Bool.False)
            Err(_) => { ..m, notice: "Usage: seed <non-negative integer>." }
        }
    } else if cmd == "angle" or cmd == "ang" {
        { ..m, notice: "Usage: angle <5..85> (now ${I64.to_str(m.angle)} deg)." }
    } else if cmd == "power" or cmd == "pow" {
        { ..m, notice: "Usage: power <10..100> (now ${I64.to_str(m.power)}%)." }
    } else if cmd == "ammo" or cmd == "shot" {
        { ..m, notice: "Usage: ammo <stone|heavy|split> (now ${ammo_slug(m.ammo)})." }
    } else if cmd == "seed" {
        { ..m, notice: "Usage: seed <non-negative integer> (now ${U64.to_str(m.seed)})." }
    } else {
        { ..m, inspect: "", notice: "Unknown cmd '${cmd}'. Try 'hint', 'fire', or 'help'." }
    }
}

# Lane UV: campaign restart keeps the player's setup (preview toggle, and on
# a same-seed reset the current aim) instead of silently dropping it. The
# command tape is kept too, so AS1 snapshot replay reproduces the restart
# exactly (a bare init() here would lose the preserved setup on restore).
reset_campaign : Model, U64, Bool -> Model
reset_campaign = |m, seed, keep_aim| {
    fresh = init(seed)
    {
        ..fresh,
        show_preview: m.show_preview,
        angle: if keep_aim { m.angle } else { fresh.angle },
        power: if keep_aim { m.power } else { fresh.power },
        command_log: m.command_log,
        notice: "Campaign restart, seed ${U64.to_str(fresh.seed)}: Stage 1 Glass Outpost. Goal: clear 1 target.",
    }
}

# Campaign grade from total stars (max 18): the win/lose verdict line.
grade_for : U64 -> Str
grade_for = |stars| {
    if stars >= 16 { "S" }
    else if stars >= 13 { "A" }
    else if stars >= 10 { "B" }
    else if stars >= 7 { "C" }
    else if stars >= 6 { "D" }
    else { "F" }
}

grade : Model -> Str
grade = |m| grade_for(total_stars(m.stage_stars))

# Always-visible goal / DANGER line under the playfield.
goal_line : Model -> Str
goal_line = |m| {
    def = stage_def(m.stage)
    t_left = targets_remaining(m.blocks)
    if m.phase == "won" {
        "Goal complete: campaign cleared! Grade ${grade(m)} (${U64.to_str(total_stars(m.stage_stars))}/18 stars, ${U64.to_str(m.score)} pts). Next = new seed."
    } else {
        match m.stage_state {
            Cleared => "Goal met: stage ${U64.to_str(m.stage)} cleared. Next for stage ${U64.to_str(m.stage + 1)}."
            Failed => "Goal missed: ${U64.to_str(t_left)} target(s) left. Next/retry to run it back."
            Playing =>
                if m.shots_left <= 1 {
                    "DANGER: last shot, ${U64.to_str(t_left)} target(s) left! 'hint' lines one up (-50 pts)."
                } else if m.shots_left <= t_left {
                    "DANGER: ${U64.to_str(m.shots_left)} shots for ${U64.to_str(t_left)} targets - every shot must count."
                } else {
                    "Goal: clear ${U64.to_str(t_left)} target(s) in ${U64.to_str(m.shots_left)} shots (3 stars <=${U64.to_str(def.par3)}, 2 stars <=${U64.to_str(def.par2)})."
                }
        }
    }
}

# Hint: grid-search (5 deg / 5% steps, current ammo first, then heavy,
# split, stone) for a shot that actually removes a target, and line it up.
# Costs 50 pts (floored at 0) so it is a real arcade trade, not a free win;
# the search is deterministic, so the AS1 tape replays it exactly.
hint_find : Model, Ammo, I64, I64 -> Try({ angle : I64, power : I64, ammo : Ammo }, [NoneFound])
hint_find = |m, ammo, ang, pwr| {
    if ang > 75 {
        Err(NoneFound)
    } else if pwr > 100 {
        hint_find(m, ammo, ang + 5, 45)
    } else {
        sim = simulate_shot(ang, pwr, m.wind, ammo, m.blocks)
        if targets_remaining(sim.blocks) < targets_remaining(m.blocks) {
            Ok({ angle: ang, power: pwr, ammo })
        } else {
            hint_find(m, ammo, ang, pwr + 5)
        }
    }
}

hint_search : Model -> Try({ angle : I64, power : I64, ammo : Ammo }, [NoneFound])
hint_search = |m| {
    match hint_find(m, m.ammo, 15, 45) {
        Ok(sol) => Ok(sol)
        Err(_) =>
            if m.heavy_left > 0 and m.ammo != Heavy {
                match hint_find(m, Heavy, 15, 45) {
                    Ok(sol) => Ok(sol)
                    Err(_) => hint_search_split(m)
                }
            } else {
                hint_search_split(m)
            }
    }
}

hint_search_split : Model -> Try({ angle : I64, power : I64, ammo : Ammo }, [NoneFound])
hint_search_split = |m| {
    if m.split_left > 0 and m.ammo != Split {
        match hint_find(m, Split, 15, 45) {
            Ok(sol) => Ok(sol)
            Err(_) => hint_find(m, StdStone, 15, 45)
        }
    } else if m.ammo != StdStone {
        hint_find(m, StdStone, 15, 45)
    } else {
        Err(NoneFound)
    }
}

cmd_hint : Model -> Model
cmd_hint = |m| {
    match m.stage_state {
        Cleared => { ..m, notice: "Stage cleared - no hint needed. Type 'next'." }
        Failed => { ..m, notice: "Out of shots - type 'next' to retry, then 'hint'." }
        Playing =>
            match hint_search(m) {
                Ok(sol) => {
                    cost = if m.score >= 50 { 50.U64 } else { m.score }
                    cost_note = if cost > 0 { " (-${U64.to_str(cost)} pts)" } else { "" }
                    {
                        ..m,
                        angle: sol.angle,
                        power: sol.power,
                        ammo: sol.ammo,
                        score: m.score - cost,
                        inspect: "",
                        notice: "Hint${cost_note}: ${ammo_slug(sol.ammo)} ${I64.to_str(sol.angle)}d ${I64.to_str(sol.power)}% lined up (wind ${fmt_wind_num(m.wind)}). Fire!",
                    }
                }
                Err(_) => { ..m, inspect: "", notice: "Hint: no direct target hit in the grid - break a support pillar, try heavy, mind wind ${fmt_wind_num(m.wind)}." }
            }
    }
}

cmd_set_angle : Model, Str -> Model
cmd_set_angle = |m, arg| {
    match parse_i64_simple(arg) {
        Ok(raw) => {
            ang = clamp_i64(raw, min_angle, max_angle)
            clamped_note = if raw != ang { " (clamped 5..85)" } else { "" }
            { ..m, angle: ang, inspect: "", notice: "Angle set to ${I64.to_str(ang)} deg${clamped_note}." }
        }
        Err(_) => { ..m, notice: "Usage: angle <5..85>." }
    }
}

cmd_set_power : Model, Str -> Model
cmd_set_power = |m, arg| {
    match parse_i64_simple(arg) {
        Ok(raw) => {
            pwr = clamp_i64(raw, min_power, max_power)
            clamped_note = if raw != pwr { " (clamped 10..100)" } else { "" }
            { ..m, power: pwr, inspect: "", notice: "Power set to ${I64.to_str(pwr)}%${clamped_note}." }
        }
        Err(_) => { ..m, notice: "Usage: power <10..100>." }
    }
}

cmd_ammo_name : Model, Str -> Model
cmd_ammo_name = |m, name| {
    match name {
        "stone" => cmd_select_ammo(m, StdStone)
        "heavy" => cmd_select_ammo(m, Heavy)
        "split" => cmd_select_ammo(m, Split)
        _ => { ..m, notice: "Usage: ammo <stone|heavy|split>." }
    }
}

cmd_select_ammo : Model, Ammo -> Model
cmd_select_ammo = |m, ammo| {
    match ammo {
        StdStone => { ..m, ammo: StdStone, inspect: "", notice: "Selected stone shot (1 dmg, pierces glass)." }
        Heavy =>
            if m.heavy_left == 0 {
                { ..m, notice: "No heavy shots left this stage!" }
            } else {
                { ..m, ammo: Heavy, inspect: "", notice: "Selected heavy shot (3 dmg + splash, ${U64.to_str(m.heavy_left)} left)." }
            }
        Split =>
            if m.split_left == 0 {
                { ..m, notice: "No split shots left this stage!" }
            } else {
                { ..m, ammo: Split, inspect: "", notice: "Selected split shot (3 shards at apex, ${U64.to_str(m.split_left)} left)." }
            }
    }
}

cmd_next_stage : Model -> Model
cmd_next_stage = |m| {
    match m.stage_state {
        Cleared =>
            if m.stage >= total_stages {
                # Finish no longer dead-ends: Next starts a fresh campaign
                # on the next seed (new wind), keeping the preview setup.
                fresh = reset_campaign(m, m.seed + 1, Bool.False)
                { ..fresh, notice: "Grade ${grade(m)} campaign done (${U64.to_str(total_stars(m.stage_stars))}/18 stars, ${U64.to_str(m.score)} pts). New campaign seed ${U64.to_str(fresh.seed)}!" }
            } else {
                next_num = m.stage + 1
                def = stage_def(next_num)
                load_stage(m, next_num, "Stage ${U64.to_str(def.num)}: ${def.name} (wind ${fmt_wind_num(stage_wind(m.seed, def.num, def.wind_range))}).")
            }
        # Loss no longer dead-ends either: Next runs the stage back
        # (same entry-snapshot restore as retry, ghosts retained).
        Failed => {
            def = stage_def(m.stage)
            retry_stage(m, "Next: retrying stage ${U64.to_str(def.num)}: ${def.name}. Score restored to stage entry (${U64.to_str(m.entry_score)}).")
        }
        Playing => { ..m, notice: "Clear all targets first. ${goal_line(m)}" }
    }
}

cmd_fire : Model -> Model
cmd_fire = |m| {
    match m.stage_state {
        Cleared => { ..m, notice: "Stage cleared! Type 'next' for next stage or 'retry'." }
        Failed => { ..m, notice: "Out of shots! Type 'next' to retry the stage or 'reset'." }
        Playing => {
            if m.shots_left == 0 {
                { ..m, stage_state: Failed, phase: "failed", notice: "Out of shots! Type 'retry' to try again." }
            } else {
                fired_ammo = match m.ammo {
                    Heavy => if m.heavy_left > 0 { Heavy } else { StdStone }
                    Split => if m.split_left > 0 { Split } else { StdStone }
                    StdStone => StdStone
                }
                sim = simulate_shot(m.angle, m.power, m.wind, fired_ammo, m.blocks)
                next_heavy = match fired_ammo {
                    Heavy => if m.heavy_left > 0 { m.heavy_left - 1 } else { 0 }
                    _ => m.heavy_left
                }
                next_split = match fired_ammo {
                    Split => if m.split_left > 0 { m.split_left - 1 } else { 0 }
                    _ => m.split_left
                }
                next_selected_ammo = match fired_ammo {
                    Heavy => if next_heavy == 0 { StdStone } else { Heavy }
                    Split => if next_split == 0 { StdStone } else { Split }
                    StdStone => StdStone
                }
                next_shots_left = m.shots_left - 1
                next_shots_used = m.shots_used + 1
                next_seq = m.attempt_seq + 1
                left_targets = targets_remaining(sim.blocks)
                cleared_now = left_targets == 0
                out_of_shots = !cleared_now and next_shots_left == 0
                outcome : Overlay.Outcome
                outcome = if sim.hit_target or cleared_now {
                    Cleared
                } else {
                    Failed({
                        tick: sim.end_tick,
                        x: sim.end_x,
                        y: sim.end_y,
                        cause: sim.cause,
                    })
                }
                attempt : Overlay.Attempt
                attempt = {
                    attempt_id: "s${U64.to_str(m.stage)}-a${U64.to_str(next_seq)}",
                    player_id: "stage-${U64.to_str(m.stage)}",
                    label: "S${U64.to_str(m.stage)}#${U64.to_str(next_shots_used)} ${ammo_slug(fired_ammo)} ${I64.to_str(m.angle)}@${I64.to_str(m.power)}",
                    seed: m.seed,
                    frames: sim.frames,
                    outcome,
                }
                next_overlay = Overlay.add_attempt(m.overlay, attempt)
                def = stage_def(m.stage)
                earned_stars = if cleared_now {
                    if next_shots_used <= def.par3 { 3.U64 } else if next_shots_used <= def.par2 { 2.U64 } else { 1.U64 }
                } else {
                    0.U64
                }
                clear_bonus = if cleared_now { next_shots_left * 200 + earned_stars * 300 } else { 0 }
                next_stage_stars = if cleared_now { set_stage_stars(m.stage_stars, m.stage, earned_stars) } else { m.stage_stars }
                next_cleared_count = if cleared_now and m.stage > m.stages_cleared { m.stage } else { m.stages_cleared }
                next_stage_state : StageState
                next_stage_state = if cleared_now { Cleared } else if out_of_shots { Failed } else { Playing }
                next_phase = if next_cleared_count >= total_stages {
                    "won"
                } else if out_of_shots {
                    "failed"
                } else {
                    "in_progress"
                }
                collapse_tag = if sim.collapses > 0 { " Collapse x${U64.to_str(sim.collapses)}!" } else { "" }
                split_tag = if sim.split_fired { " Split x3!" } else { "" }
                danger_tag = if !cleared_now and !out_of_shots and next_shots_left == 1 { " DANGER: last shot!" } else { "" }
                msg = if cleared_now and m.stage >= total_stages {
                    "VICTORY! Citadel cleared (${U64.to_str(earned_stars)}*). Grade ${grade_for(total_stars(next_stage_stars))} - type 'next' for a new seed."
                } else if cleared_now {
                    "STAGE ${U64.to_str(m.stage)} CLEARED! ${U64.to_str(earned_stars)}* +${U64.to_str(clear_bonus)}. Type 'next'."
                } else if out_of_shots {
                    "Out of shots (${U64.to_str(left_targets)} target left). Type 'next' to retry."
                } else {
                    "${ammo_slug(fired_ammo)} hit ${sim.cause}: broke ${U64.to_str(sim.blocks_broken)}.${split_tag}${collapse_tag} Tgt ${U64.to_str(left_targets)} left, ${U64.to_str(next_shots_left)} shot(s) left.${danger_tag}"
                }
                {
                    ..m,
                    blocks: sim.blocks,
                    ammo: next_selected_ammo,
                    shots_left: next_shots_left,
                    shots_used: next_shots_used,
                    total_shots_fired: m.total_shots_fired + 1,
                    heavy_left: next_heavy,
                    split_left: next_split,
                    blocks_broken: m.blocks_broken + sim.blocks_broken,
                    collapses: m.collapses + sim.collapses,
                    score: m.score + sim.points + clear_bonus,
                    overlay: next_overlay,
                    attempt_seq: next_seq,
                    stages_cleared: next_cleared_count,
                    stage_stars: next_stage_stars,
                    stage_state: next_stage_state,
                    phase: next_phase,
                    inspect: "",
                    notice: msg,
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Escape-Free ASCII View (<= 78 columns per line)
# ---------------------------------------------------------------------------

fmt_wind_num : I64 -> Str
fmt_wind_num = |w| if w > 0 { "+${I64.to_str(w)}" } else { I64.to_str(w) }

fmt_wind_arrow : I64 -> Str
fmt_wind_arrow = |w| {
    if w >= 3 { ">>>" }
    else if w == 2 { "-->" }
    else if w == 1 { " ->" }
    else if w == 0 { " . " }
    else if w == -1 { "<- " }
    else if w == -2 { "<--" }
    else { "<<<" }
}

clip_line : Str, U64 -> Str
clip_line = |s, limit| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= limit {
        s
    } else {
        match Str.from_utf8(List.sublist(bytes, { start: 0, len: limit })) {
            Ok(out) => out
            Err(_) => ""
        }
    }
}

pad2 : I64 -> Str
pad2 = |n| if n < 10 { " ${I64.to_str(n)}" } else { I64.to_str(n) }

block_glyph : Block -> U8
block_glyph = |b| match b.kind {
    Glass => 71 # 'G'
    Wood => if b.hp >= 2 { 87 } else { 119 } # 'W' / 'w'
    Stone => if b.hp >= 3 { 35 } else if b.hp == 2 { 83 } else { 115 } # '#' / 'S' / 's'
    Target => 84 # 'T'
}

stage_overlay_for : Model -> Overlay.Timeline
stage_overlay_for = |m| Overlay.filter_attempts(m.overlay, ByPlayer("stage-${U64.to_str(m.stage)}"))

has_point_in : List({ gx : I64, gy : I64 }), I64, I64 -> Bool
has_point_in = |pts, gx, gy| List.any(pts, |p| p.gx == gx and p.gy == gy)

has_frame_at : List(Overlay.Attempt), I64, I64, Bool -> Bool
has_frame_at = |attempts, gx, gy, want_cleared| {
    List.any(attempts, |att| {
        is_clr = match att.outcome {
            Cleared => Bool.True
            Failed(_) => Bool.False
        }
        is_clr == want_cleared and List.any(att.frames, |f| f.x == gx and f.y == gy)
    })
}

has_marker_at : List(Overlay.FailureMarker), I64, I64 -> Bool
has_marker_at = |markers, gx, gy| List.any(markers, |mk| mk.x == gx and mk.y == gy)

render_cell : Model, List({ gx : I64, gy : I64 }), List(Overlay.Attempt), List(Overlay.FailureMarker), I64, I64 -> U8
render_cell = |m, preview_pts, stage_atts, markers, gx, gy| {
    if gx == sling_gx and gy == sling_gy {
        89 # 'Y'
    } else if gx == sling_gx and (gy == 0 or gy == 1) {
        124 # '|'
    } else {
        match find_block_at(m.blocks, gx, gy) {
            Ok(b) => block_glyph(b)
            Err(_) =>
                if has_marker_at(markers, gx, gy) {
                    120 # 'x'
                } else if has_frame_at(stage_atts, gx, gy, Bool.True) {
                    42 # '*'
                } else if has_point_in(preview_pts, gx, gy) {
                    46 # '.'
                } else if has_frame_at(stage_atts, gx, gy, Bool.False) {
                    58 # ':'
                } else {
                    32 # ' '
                }
        }
    }
}

render_grid_rows : Model, List({ gx : I64, gy : I64 }), List(Overlay.Attempt), List(Overlay.FailureMarker), I64, List(Str) -> List(Str)
render_grid_rows = |m, preview_pts, stage_atts, markers, row, acc| {
    if row < 0 {
        acc
    } else {
        row_bytes = render_row_bytes(m, preview_pts, stage_atts, markers, 0, row, [])
        row_str = match Str.from_utf8(row_bytes) {
            Ok(s) => s
            Err(_) => ""
        }
        line = "${pad2(row)}|${row_str}|"
        render_grid_rows(m, preview_pts, stage_atts, markers, row - 1, List.append(acc, line))
    }
}

render_row_bytes : Model, List({ gx : I64, gy : I64 }), List(Overlay.Attempt), List(Overlay.FailureMarker), I64, I64, List(U8) -> List(U8)
render_row_bytes = |m, preview_pts, stage_atts, markers, col, row, acc| {
    if col >= grid_w {
        acc
    } else {
        ch = render_cell(m, preview_pts, stage_atts, markers, col, row)
        render_row_bytes(m, preview_pts, stage_atts, markers, col + 1, row, List.append(acc, ch))
    }
}

status_header : Model -> List(Str)
status_header = |m| {
    def = stage_def(m.stage)
    stars = total_stars(m.stage_stars)
    t_left = targets_remaining(m.blocks)
    line1 = clip_line(
        "=== ARC SLING === S${U64.to_str(m.stage)}/6 ${def.name} | Wind ${fmt_wind_arrow(m.wind)} ${fmt_wind_num(m.wind)} | Seed ${U64.to_str(m.seed)}",
        max_view_cols,
    )
    line2 = clip_line(
        "Scr ${U64.to_str(m.score)} | *${U64.to_str(stars)}/18 | Tgt ${U64.to_str(t_left)} | Shot ${U64.to_str(m.shots_left)}/${U64.to_str(def.budget)} | ${I64.to_str(m.angle)}d ${I64.to_str(m.power)}% ${ammo_slug(m.ammo)}(H${U64.to_str(m.heavy_left)} S${U64.to_str(m.split_left)})",
        max_view_cols,
    )
    [line1, line2]
}

view_main : Model -> Str
view_main = |m| {
    header = status_header(m)
    preview_pts = if m.show_preview and m.stage_state == Playing {
        preview_cells(m.angle, m.power, m.wind, m.ammo, m.blocks)
    } else {
        []
    }
    st_ov = stage_overlay_for(m)
    dur = Overlay.duration_ticks(st_ov)
    markers = Overlay.failure_markers(st_ov, dur)
    rows = render_grid_rows(m, preview_pts, st_ov.attempts, markers, grid_h - 1, [])
    ground = "  +----------------------------------------------------------------+"
    axis = "   0         10        20        30        40        50        60"
    notice_line = clip_line("> ${m.notice}", max_view_cols)
    goal = clip_line(goal_line(m), max_view_cols)
    buttons = "[^] [v] [<] [>] [FIRE] [Stone] [Heavy] [Split] [Hint] [Next] [Retry] [Reset]"
    all_lines = List.concat(List.concat(header, rows), [ground, axis, goal, notice_line, clip_line(buttons, max_view_cols)])
    Str.join_with(all_lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    header = status_header(m)
    body = [
        "--- ARC SLING COMMANDS ---",
        "  w/s or ^/v angle, a/d or </> power (+/-5; fine-up etc. = +/-1)",
        "  angle <5..85> | power <10..100>  Set aim directly",
        "  preview | p                 Toggle trajectory preview dots (.)",
        "  stone | heavy | split       Choose shot type (or: ammo <type>)",
        "  fire | shoot | launch       Launch projectile through seeded wind",
        "  hint                        Line up a target shot (-50 pts)",
        "  next | n                    Next stage; after a loss, retry it;",
        "                              after victory, a new-seed campaign",
        "  retry | reset               Retry stage / restart (keeps setup)",
        "  goal | score                Goal + DANGER line / score + grade",
        "  seed <n>                    Start deterministic run with seed n",
        "  overlay | replays           Inspect multi-replay ghost arcs",
        "  legend | records | help     Symbols, JSON export, or this help",
    ]
    Str.join_with(List.map(List.concat(header, body), |l| clip_line(l, max_view_cols)), "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    header = status_header(m)
    body = [
        "--- SYMBOLS & PHYSICS ---",
        "  Y/|  Slingshot origin (3, 2)      .  Aim preview parabola",
        "  G    Glass (1 HP, stone pierces)  :  Prior failed ghost arc",
        "  W/w  Wood  (2 HP / 1 HP cracked)  x  Failed impact marker",
        "  #/S/s Stone (3 / 2 / 1 HP)        *  Winning/target-hit arc",
        "  T    Target (1 HP, clear all!)    Collapse damages falling blocks",
        "  stone: 1 dmg, pierces glass       heavy: 3 dmg + 1 splash",
        "  split: fans into 3 shards at apex",
        "Type 'legend' to return to playfield.",
    ]
    Str.join_with(List.map(List.concat(header, body), |l| clip_line(l, max_view_cols)), "\n")
}

view_overlay : Model -> Str
view_overlay = |m| {
    header = status_header(m)
    st_ov = stage_overlay_for(m)
    winners = Overlay.filter_attempts(st_ov, WinnersOnly)
    failures = Overlay.filter_attempts(st_ov, FailuresOnly)
    dur = Overlay.duration_ticks(st_ov)
    markers = Overlay.failure_markers(st_ov, dur)
    summary = "Stage ${U64.to_str(m.stage)} attempts: ${U64.to_str(List.len(st_ov.attempts))} (hit ${U64.to_str(List.len(winners.attempts))}, miss ${U64.to_str(List.len(failures.attempts))}) | Total ${U64.to_str(List.len(m.overlay.attempts))}/64"
    dur_line = "Duration: ${U64.to_str(dur)} ticks | Failure markers: ${U64.to_str(List.len(markers))}"
    recent = Overlay.filter_attempts(st_ov, LastN(8))
    att_lines = if List.len(recent.attempts) == 0 {
        ["  (no shots fired on this stage yet)"]
    } else {
        List.map(recent.attempts, |att| {
            tag = match att.outcome {
                Cleared => "HIT "
                Failed(info) => "MISS(${info.cause}@${I64.to_str(info.x)},${I64.to_str(info.y)})"
            }
            "  ${att.label} -> ${tag}"
        })
    }
    lines = List.concat(
        List.concat(header, ["--- MULTI-REPLAY OVERLAY (id-replay-overlay) ---", summary, dur_line]),
        List.append(att_lines, "Type 'overlay' to return to playfield."),
    )
    Str.join_with(List.map(lines, |l| clip_line(l, max_view_cols)), "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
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

# ---------------------------------------------------------------------------
# JSON Export (`records`)
# ---------------------------------------------------------------------------

records : Model -> Str
records = |m| {
    stars = total_stars(m.stage_stars)
    stars_json = Str.join_with(List.map(m.stage_stars, U64.to_str), ",")
    t_left = targets_remaining(m.blocks)
    summary = "Arc Sling ${m.phase}, stage ${U64.to_str(m.stage)}/6, cleared ${U64.to_str(m.stages_cleared)}/6, stars ${U64.to_str(stars)}/18, score ${U64.to_str(m.score)}"
    app_result = Str.join_with([
        "{\"app_id\":\"arc-sling\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${U64.to_str(m.score)}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    ov_json = Overlay.encode_json(m.overlay)
    Str.join_with([
        "{\"app_id\":\"arc-sling\"",
        "\"seed\":${U64.to_str(m.seed)}",
        "\"stage\":${U64.to_str(m.stage)}",
        "\"total_stages\":${U64.to_str(total_stages)}",
        "\"stages_cleared\":${U64.to_str(m.stages_cleared)}",
        "\"stars\":${U64.to_str(stars)}",
        "\"grade\":${JsonText.quote(grade(m))}",
        "\"stage_stars\":[${stars_json}]",
        "\"score\":${U64.to_str(m.score)}",
        "\"shots_fired\":${U64.to_str(m.total_shots_fired)}",
        "\"shots_left\":${U64.to_str(m.shots_left)}",
        "\"targets_left\":${U64.to_str(t_left)}",
        "\"blocks_broken\":${U64.to_str(m.blocks_broken)}",
        "\"collapses\":${U64.to_str(m.collapses)}",
        "\"wind\":${I64.to_str(m.wind)}",
        "\"angle\":${I64.to_str(m.angle)}",
        "\"power\":${I64.to_str(m.power)}",
        "\"ammo\":${JsonText.quote(ammo_slug(m.ammo))}",
        "\"phase\":${JsonText.quote(m.phase)}",
        "\"replay_overlay\":${ov_json}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (AS1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| CommandLog.write("AS1", m.seed, m.command_log)

restore : Str -> Model
restore = |raw| CommandLog.restore(raw, "AS1", max_command_log, init, |acc, cmd| update(acc, 1, cmd), snapshot)

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.seed == b.seed and
        a.stage == b.stage and
        a.stages_cleared == b.stages_cleared and
        a.wind == b.wind and
        a.angle == b.angle and
        a.power == b.power and
        a.ammo == b.ammo and
        a.shots_left == b.shots_left and
        a.heavy_left == b.heavy_left and
        a.split_left == b.split_left and
        a.score == b.score and
        a.blocks_broken == b.blocks_broken and
        a.collapses == b.collapses and
        a.phase == b.phase
}

# Helper for unit tests: search (angle, power) grid with given ammo to find a shot
# that reduces target count on the given model.
find_clearing_shot : Model, Ammo, I64, I64 -> Try({ angle : I64, power : I64 }, [NoneFound])
find_clearing_shot = |m, ammo, ang, pwr| {
    if ang > 75 {
        Err(NoneFound)
    } else if pwr > 100 {
        find_clearing_shot(m, ammo, ang + 5, 45)
    } else {
        sim = simulate_shot(ang, pwr, m.wind, ammo, m.blocks)
        if targets_remaining(sim.blocks) < targets_remaining(m.blocks) {
            Ok({ angle: ang, power: pwr })
        } else {
            find_clearing_shot(m, ammo, ang, pwr + 5)
        }
    }
}

# Helper: check all lines in a rendered view are escape-free and <= 78 columns.
view_is_clean : Str -> Bool
view_is_clean = |text| {
    no_esc = !List.any(Str.to_utf8(text), |b| b == 27)
    lines = Str.split_on(text, "\n")
    no_esc and List.all(lines, |line| List.len(Str.to_utf8(line)) <= max_view_cols)
}

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests (36 tests)
# ---------------------------------------------------------------------------

# 1. Init state defaults & invariants.
expect {
    s = init(0)
    s.seed == 0 and s.stage == 1 and s.stages_cleared == 0 and
        s.angle == 45 and s.power == 65 and s.ammo == StdStone and
        s.shots_left == 4 and s.heavy_left == 1 and s.split_left == 1 and
        s.score == 0 and s.phase == "in_progress" and
        targets_remaining(s.blocks) == 1
}

# 2. Seed normalization wraps mod 1_000_000 and stays deterministic.
expect init(1000042).seed == 42 and same_model(init(77), init(77))

# 3. `seed <n>` command resets campaign to new seed cleanly.
expect {
    s = play(init(0), ["angle 60", "seed 123"])
    s.seed == 123 and s.angle == 45 and s.stage == 1 and s.score == 0
}

# 4. Seeded wind lies within stage bounds across multiple seeds.
expect {
    seeds = [0, 1, 2, 7, 19, 42, 99, 256, 999]
    List.all(seeds, |sd| {
        w1 = stage_wind(sd, 1, 2)
        w6 = stage_wind(sd, 6, 4)
        w1 >= -2 and w1 <= 2 and w6 >= -4 and w6 <= 4
    })
}

# 5. Different seeds produce distinct wind values on stage 1..6.
expect {
    w_a = List.map([1, 2, 3, 4, 5, 6], |st| stage_wind(1, st, stage_def(st).wind_range))
    w_b = List.map([1, 2, 3, 4, 5, 6], |st| stage_wind(42, st, stage_def(st).wind_range))
    w_a != w_b
}

# 6. All 6 stages start 100% structurally supported (no spurious turn-0 collapse).
expect {
    List.all([1, 2, 3, 4, 5, 6], |st| all_supported(stage_def(st).blocks))
}

# 7. All 6 stages have escalating budgets and non-empty target counts.
expect {
    d1 = stage_def(1)
    d2 = stage_def(2)
    d3 = stage_def(3)
    d4 = stage_def(4)
    d5 = stage_def(5)
    d6 = stage_def(6)
    d1.budget <= d2.budget and d2.budget <= d3.budget and d3.budget <= d4.budget and
        d4.budget <= d5.budget and d5.budget <= d6.budget and
        List.all([d1, d2, d3, d4, d5, d6], |d| targets_remaining(d.blocks) >= 1)
}

# 8. Angle clamping strictly enforces [5, 85].
expect {
    lo = update(init(0), 1, "angle 0")
    hi = update(init(0), 1, "angle 120")
    neg = update(init(0), 1, "angle -10")
    mid = update(init(0), 1, "angle 37")
    lo.angle == 5 and hi.angle == 85 and neg.angle == 5 and mid.angle == 37
}

# 9. Power clamping strictly enforces [10, 100].
expect {
    lo = update(init(0), 1, "power 2")
    hi = update(init(0), 1, "power 150")
    neg = update(init(0), 1, "power -5")
    mid = update(init(0), 1, "power 72")
    lo.power == 10 and hi.power == 100 and neg.power == 10 and mid.power == 72
}

# 10. Relative aim controls (`up`, `down`, `left`, `right`, `+`, `-`).
expect {
    s = play(init(0), ["up", "up", "down", "right", "+", "left", "-"])
    s.angle == 50 and s.power == 65
}

# 11. Relative aim controls clamp at bounds without wrapping.
expect {
    up_max = play(init(0), List.repeat("up", 20))
    dn_min = play(init(0), List.repeat("down", 20))
    rt_max = play(init(0), List.repeat("right", 20))
    lt_min = play(init(0), List.repeat("left", 25))
    up_max.angle == 85 and dn_min.angle == 5 and rt_max.power == 100 and lt_min.power == 10
}

# 12. Preview toggle (`preview` and `p`) switches preview rendering on/off.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "p")
    s2 = update(s1, 1, "preview")
    grid_has_dot = |m| {
        grid_lines = List.sublist(Str.split_on(view(m), "\n"), { start: 2, len: 16 })
        List.any(grid_lines, |line| Str.contains(line, "."))
    }
    s0.show_preview and !s1.show_preview and s2.show_preview and
        grid_has_dot(s0) and !grid_has_dot(s1)
}

# 13. Integer trigonometry satisfies sin/cos symmetry and Pythagorean identity within rounding.
expect {
    List.all([5, 15, 30, 45, 60, 75, 85], |deg| {
        s = sin_x1000(deg)
        c = cos_x1000(deg)
        mag = s * s + c * c
        mag >= 990000 and mag <= 1010000 and s == cos_x1000(90 - deg)
    })
}

# 14. Closed-form integer parabola is strictly deterministic and peaks where vy_now crosses 0.
expect {
    p = launch_projectile(45, 80, StdStone)
    a = parabola_at(p, 0, 12)
    b = parabola_at(p, 0, 12)
    apex = parabola_at(p, 0, 22)
    after = parabola_at(p, 0, 30)
    a == b and apex.py > p.oy and after.py < apex.py
}

# 15. Positive wind deflects trajectory right; negative wind deflects trajectory left.
expect {
    p = launch_projectile(45, 75, StdStone)
    left_pt = parabola_at(p, wind_accel_of(-3), 24)
    calm_pt = parabola_at(p, 0, 24)
    right_pt = parabola_at(p, wind_accel_of(3), 24)
    left_pt.px < calm_pt.px and calm_pt.px < right_pt.px
}

# 16. Heavy shot experiences stronger gravity than stone and split shots.
expect {
    ammo_gravity(Heavy) > ammo_gravity(StdStone) and ammo_gravity(StdStone) > ammo_gravity(Split)
}

# 17. Glass (1 HP), Wood (2 HP), Stone (3 HP) damage progression.
expect {
    glass = [mk_block(1, Glass, 10, 0)]
    wood = [mk_block(2, Wood, 10, 0)]
    stone = [mk_block(3, Stone, 10, 0)]
    g1 = apply_damage_to_id(glass, 1, 1)
    w1 = apply_damage_to_id(wood, 2, 1)
    w2 = apply_damage_to_id(w1.blocks, 2, 1)
    s1 = apply_damage_to_id(stone, 3, 1)
    s2 = apply_damage_to_id(s1.blocks, 3, 1)
    s3 = apply_damage_to_id(s2.blocks, 3, 1)
    g1.destroyed and !w1.destroyed and w2.destroyed and !s1.destroyed and !s2.destroyed and s3.destroyed
}

# 18. Heavy shot breaks Stone in 1 hit and deals splash damage to adjacent blocks.
expect {
    blocks = [
        mk_block(1, Stone, 30, 0),
        mk_block(2, Glass, 30, 1),
        mk_block(3, Wood, 31, 0),
    ]
    d = apply_damage_to_id(blocks, 1, ammo_damage(Heavy))
    sp = apply_splash(d.blocks, 30, 0, 1)
    d.destroyed and List.len(sp.blocks) == 1 and
        match List.get(sp.blocks, 0) {
            Ok(w) => w.id == 3 and w.hp == 1
            Err(_) => Bool.False
        }
}

# 19. Bridge-support collapse: breaking one Glass pillar drops roof onto Target and crushes it.
expect {
    s1_blocks = stage_def(1).blocks
    broken_pillar = apply_damage_to_id(s1_blocks, 2, 1).blocks
    collapsed = settle_collapse(broken_pillar)
    collapsed.collapses >= 1 and collapsed.targets_broken == 1 and targets_remaining(collapsed.blocks) == 0
}

# 20. Unsupported vertical stack falls and crushes glass/target underneath.
expect {
    stack = [
        mk_block(1, Target, 20, 0),
        mk_block(2, Stone, 20, 3),
    ]
    c = settle_collapse(stack)
    c.collapses >= 1 and c.targets_broken == 1 and targets_remaining(c.blocks) == 0
}

# 21. Split shot fans out into 3 shards at apex during simulation.
expect {
    sim = simulate_shot(50, 75, 0, Split, stage_def(3).blocks)
    sim.split_fired and List.len(sim.frames) >= 10
}

# 22. Ammo selection consumes heavy/split counts on fire and auto-falls back to stone at 0.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "heavy")
    s2 = update(s1, 1, "fire")
    s3 = update(s2, 1, "heavy")
    s1.ammo == Heavy and s2.heavy_left == 0 and s2.ammo == StdStone and
        Str.contains(s3.notice, "No heavy shots left")
}

# 23. Split ammo selection and consumption works accurately.
expect {
    s0 = update(init(0), 1, "split")
    s1 = update(s0, 1, "f")
    s0.ammo == Split and s1.split_left == 0 and s1.ammo == StdStone
}

# 24. Invalid ammo name keeps previous ammo with usage notice.
expect {
    s = update(init(0), 1, "ammo laser")
    s.ammo == StdStone and Str.contains(s.notice, "Usage:")
}

# 25. Fire command aliases (`fire`, `f`, `space`, literal `" "`) all fire a shot.
expect {
    s0 = init(0)
    update(s0, 1, "fire").shots_left == 3 and
        update(s0, 1, "f").shots_left == 3 and
        update(s0, 1, "space").shots_left == 3 and
        update(s0, 1, " ").shots_left == 3
}

# 26. Stage 1 is provably solvable via aimed shot command sequence, earning stars & score.
expect {
    s0 = init(0)
    match find_clearing_shot(s0, StdStone, 20, 50) {
        Err(_) => Bool.False
        Ok(sol) => {
            s1 = play(s0, ["angle ${I64.to_str(sol.angle)}", "power ${I64.to_str(sol.power)}", "fire"])
            s1.stage_state == Cleared and s1.stages_cleared == 1 and
                total_stars(s1.stage_stars) == 3 and s1.score > 0
        }
    }
}

# 27. `next` advances from cleared stage 1 to stage 2 and refuses before clearing.
expect {
    blocked = update(init(0), 1, "next")
    s0 = init(0)
    match find_clearing_shot(s0, Heavy, 15, 50) {
        Err(_) => Bool.False
        Ok(sol) => {
            cleared = play(s0, ["heavy", "angle ${I64.to_str(sol.angle)}", "power ${I64.to_str(sol.power)}", "fire"])
            s2 = update(cleared, 1, "next")
            blocked.stage == 1 and s2.stage == 2 and s2.stage_state == Playing and
                s2.shots_left == stage_def(2).budget
        }
    }
}

# 28. Full 6-stage campaign is winnable (`phase == "won"`, `stages_cleared == 6`, stars >= 6).
expect {
    find_shot = |m, ammo, ang, pwr, best| {
        if ang > 80 {
            best
        } else if pwr > 100 {
            find_shot(m, ammo, ang + 5, 45, best)
        } else {
            sim = simulate_shot(ang, pwr, m.wind, ammo, m.blocks)
            score_val = sim.targets_broken * 10000 + sim.blocks_broken * 100 + sim.points
            next_best = if score_val > best.score_val {
                { ok: Bool.True, angle: ang, power: pwr, score_val }
            } else {
                best
            }
            if sim.targets_broken > 0 {
                next_best
            } else {
                find_shot(m, ammo, ang, pwr + 5, next_best)
            }
        }
    }
    win_stage = |m| {
        if m.stage_state == Cleared or m.phase == "won" {
            m
        } else {
            ammo_choice = if m.heavy_left > 0 {
                Heavy
            } else if m.split_left > 0 and targets_remaining(m.blocks) >= 2 {
                Split
            } else {
                StdStone
            }
            empty_best = { ok: Bool.False, angle: 45, power: 75, score_val: 0 }
            pick = find_shot(m, ammo_choice, 10, 45, empty_best)
            if pick.ok {
                m1 = update(m, 1, ammo_slug(ammo_choice))
                play(m1, ["angle ${I64.to_str(pick.angle)}", "power ${I64.to_str(pick.power)}", "fire"])
            } else {
                m
            }
        }
    }
    drive = |m, steps| {
        if steps == 0 or m.phase == "won" {
            m
        } else if m.stage_state == Cleared {
            drive(update(m, 1, "next"), steps - 1)
        } else if m.stage_state == Failed {
            m
        } else {
            drive(win_stage(m), steps - 1)
        }
    }
    final = drive(init(0), 40)
    final.stage == 6 and final.stages_cleared == 6 and final.phase == "won" and
        total_stars(final.stage_stars) >= 6
}

# 29. Firing short shots until budget hits 0 triggers Failed state and refuses extra fire.
expect {
    s = play(init(0), ["angle 85", "power 10", "fire", "fire", "fire", "fire"])
    extra = update(s, 1, "fire")
    s.stage_state == Failed and s.phase == "failed" and s.shots_left == 0 and
        extra.shots_left == 0 and Str.contains(extra.notice, "Out of shots")
}

# 30. `retry` resets failed stage budget and blocks while keeping prior replay overlay ghosts.
expect {
    failed = play(init(0), ["angle 85", "power 10", "fire", "fire", "fire", "fire"])
    retried = update(failed, 1, "retry")
    retried.stage_state == Playing and retried.shots_left == 4 and
        List.len(retried.overlay.attempts) == 4
}

# 31. Multi-replay overlay records both prior failed shot arcs and winning arc via id-replay-overlay.
expect {
    s0 = init(0)
    missed = play(s0, ["angle 85", "power 10", "fire"])
    match find_clearing_shot(missed, Heavy, 15, 50) {
        Err(_) => Bool.False
        Ok(sol) => {
            won = play(missed, ["heavy", "angle ${I64.to_str(sol.angle)}", "power ${I64.to_str(sol.power)}", "fire"])
            fails = Overlay.filter_attempts(won.overlay, FailuresOnly)
            wins = Overlay.filter_attempts(won.overlay, WinnersOnly)
            markers = Overlay.failure_markers(won.overlay, Overlay.duration_ticks(won.overlay))
            ov_view = view(update(won, 1, "overlay"))
            List.len(won.overlay.attempts) == 2 and
                List.len(fails.attempts) == 1 and
                List.len(wins.attempts) == 1 and
                List.len(markers) == 1 and
                Str.contains(ov_view, "hit 1, miss 1") and
                Str.contains(view(won), ":") and
                Str.contains(view(won), "x") and
                Str.contains(view(won), "*")
        }
    }
}

# 32. Canonical AS1: snapshot/restore round-trips initial and active mid-game states exactly.
expect {
    s0 = init(0)
    s1 = play(init(42), ["angle 35", "power 70", "heavy", "fire", "angle 50", "power 65", "split", "fire"])
    Str.starts_with(snapshot(s0), "AS1:") and
        Str.starts_with(snapshot(s1), "AS1:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 33. Malformed AS1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("AS2:0:0:"), init(0)) and
        same_model(restore("AS1:01:0:"), init(0)) and
        same_model(restore("AS1:0:2:fire"), init(0)) and
        same_model(restore("AS1:0:0:extra"), init(0)) and
        same_model(restore("AS1:1000000:0:"), init(0))
}

# 34. `records` JSON emits all required keys including app_result completion & replay_overlay.
expect {
    s = play(init(0), ["angle 85", "power 10", "fire"])
    rec = records(s)
    Str.contains(rec, "\"app_id\":\"arc-sling\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"stages_cleared\":0") and
        Str.contains(rec, "\"stars\":0") and
        Str.contains(rec, "\"score\":0") and
        Str.contains(rec, "\"replay_overlay\":{\"schema\":\"id.replay-overlay/v1\"")
}

# 35. `stdio_program` toggles JSON records on "records" and restores ASCII view on next cmd.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "ARC SLING COMMANDS")
}

# 36. All views are escape-free (0x1B-free), <= 78 cols per line, layout == view, wants v1.
expect {
    s = play(init(0), ["angle 85", "power 10", "fire"])
    v_main = view(s)
    v_help = view(update(s, 1, "help"))
    v_leg = view(update(s, 1, "legend"))
    v_ov = view(update(s, 1, "overlay"))
    view_is_clean(v_main) and view_is_clean(v_help) and
        view_is_clean(v_leg) and view_is_clean(v_ov) and
        layout(s, 78, 24) == v_main and
        Str.contains(wants(s), "\"v\":1") and
        Str.contains(v_main, "ARC SLING") and
        Str.contains(v_main, "Y") and
        Str.contains(v_main, "T")
}

# 37. Retry cannot farm score: clear stage 1, retry, re-clear with the same
#     shot — score/blocks/collapses equal the first clear, never double.
#     Advancing with `next` banks the cleared totals as the new entry.
expect {
    s0 = init(0)
    match find_clearing_shot(s0, StdStone, 20, 50) {
        Err(_) => Bool.False
        Ok(sol) => {
            cmds = ["angle ${I64.to_str(sol.angle)}", "power ${I64.to_str(sol.power)}", "fire"]
            cleared = play(s0, cmds)
            retried = update(cleared, 1, "retry")
            recleared = play(retried, cmds)
            advanced = update(cleared, 1, "next")
            cleared.stage_state == Cleared and cleared.score > 0 and
                retried.score == 0 and retried.blocks_broken == 0 and retried.collapses == 0 and
                recleared.score == cleared.score and
                recleared.blocks_broken == cleared.blocks_broken and
                advanced.stage == 2 and advanced.entry_score == cleared.score and
                update(advanced, 1, "retry").score == cleared.score
        }
    }
}

# Lane RE: WASD aim (d is power, not down), fine aim, button hint.
expect {
    s0 = init(0)
    update(s0, 1, "w").angle == update(s0, 1, "up").angle and
        update(s0, 1, "d").power == update(s0, 1, "right").power and
        update(s0, 1, "fine-up").angle == s0.angle + 1 and
        Str.contains(view(s0), "[FIRE]")
}

# Lane UV: hint lines up a real target shot, costs points, replays on tape.
expect {
    hinted = update(init(0), 1, "hint")
    fired = update(hinted, 1, "fire")
    Str.contains(hinted.notice, "Hint") and hinted.score == 0 and
        targets_remaining(fired.blocks) < targets_remaining(init(0).blocks) and
        same_model(restore(snapshot(hinted)), hinted) and
        update({ ..init(0), score: 120 }, 1, "hint").score == 70
}

# Lane UV: next after a loss retries the stage; next after victory starts
# a new-seed campaign with the grade reported (no finish dead-end).
expect {
    failed = play(init(0), ["angle 85", "power 10", "fire", "fire", "fire", "fire"])
    retried = update(failed, 1, "next")
    won = { ..init(0), stage: 6, stages_cleared: 6, stage_state: Cleared, phase: "won", stage_stars: [3, 3, 3, 3, 3, 3], score: 9000 }
    fresh = update(won, 1, "next")
    failed.stage_state == Failed and retried.stage_state == Playing and
        retried.stage == 1 and retried.shots_left == 4 and
        grade(won) == "S" and grade(init(0)) == "F" and
        fresh.seed == 1 and fresh.stage == 1 and fresh.stage_state == Playing and
        fresh.score == 0 and Str.contains(fresh.notice, "Grade S") and
        Str.contains(records(won), "\"grade\":\"S\"")
}

# Lane UV: goal/DANGER line and full button row are declared in view text.
expect {
    v = view(init(0))
    danger = view({ ..init(0), shots_left: 1 })
    Str.contains(v, "Goal: clear 1 target(s) in 4 shots") and
        Str.contains(danger, "DANGER: last shot") and
        Str.contains(v, "[Hint]") and Str.contains(v, "[Retry]") and
        Str.contains(v, "[Reset]") and Str.contains(v, "[FIRE]") and
        view_is_clean(v) and view_is_clean(danger)
}

# Lane UV: word aliases fire/aim, bare words explain usage, unknown is loud.
expect {
    s0 = init(0)
    update(s0, 1, "shoot").shots_left == 3 and
        update(s0, 1, "launch").shots_left == 3 and
        update(s0, 1, "fine up").angle == s0.angle + 1 and
        Str.contains(update(s0, 1, "angle").notice, "Usage: angle") and
        Str.contains(update(s0, 1, "power").notice, "Usage: power") and
        Str.contains(update(s0, 1, "ammo").notice, "Usage: ammo") and
        Str.contains(update(s0, 1, "bogus").notice, "Unknown cmd 'bogus'") and
        Str.contains(update(s0, 1, "goal").notice, "Goal: clear") and
        Str.contains(update(s0, 1, "score").notice, "grade F")
}

# Lane UV: reset/seed keep the preview setup (reset also keeps aim) and
# the AS1 snapshot still round-trips through the restart.
expect {
    reset = play(init(0), ["preview", "angle 60", "reset"])
    reseeded = play(init(0), ["preview", "seed 7"])
    !reset.show_preview and reset.angle == 60 and reset.stage == 1 and
        reset.score == 0 and same_model(restore(snapshot(reset)), reset) and
        !reseeded.show_preview and reseeded.seed == 7 and reseeded.angle == 45 and
        same_model(restore(snapshot(reseeded)), reseeded)
}
