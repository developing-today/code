import replay.Overlay
import rng.Rng
import json.JsonText
import lib.RocText
import midway.CommandLog
import primitives.Cohort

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
    hint_debt : U64,
    entry_hint_debt : U64,
    stage_hint_cost : U64,
    campaign_hint_cost : U64,
    stage_hints : U64,
    stage_fails : U64,
    mercy_used : U64,
    show_preview : Bool,
    overlay : Overlay.Timeline,
    attempt_seq : U64,
    stage_state : StageState,
    phase : Str,
    inspect : Str,
    command_log : List(Str),
    notice : Str,
    loop : U64,
    endless : Bool,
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
max_command_log = 480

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
        hint_debt: 0,
        entry_hint_debt: 0,
        stage_hint_cost: 0,
        campaign_hint_cost: 0,
        stage_hints: 0,
        stage_fails: 0,
        mercy_used: 0,
        show_preview: Bool.True,
        overlay: Overlay.empty_with_cap(64),
        attempt_seq: 0,
        stage_state: Playing,
        phase: "in_progress",
        inspect: "",
        command_log: [],
        notice: "Stage 1: Glass Outpost. Aim angle/power, 'fire' (or 'p' preview).",
        loop: 0,
        endless: Bool.False,
        difficulty: "normal",
    }
}

# Advancing to a fresh stage banks the current totals as the entry snapshot;
# retrying restores that snapshot so stage points cannot be farmed by
# clear -> retry -> re-clear (or bank-then-fail -> retry).
load_stage : Model, U64, Str -> Model
load_stage = |m, stage_num, note| {
    load_stage_with_entry(
        {
            ..m,
            entry_score: m.score,
            entry_blocks_broken: m.blocks_broken,
            entry_collapses: m.collapses,
            entry_hint_debt: m.hint_debt,
            stage_hint_cost: 0,
            stage_hints: 0,
            stage_fails: 0,
            mercy_used: 0,
        },
        stage_num,
        note,
    )
}

# Retry restores the stage-entry snapshot, but hint cost is never refunded:
# the part paid from banked entry score stays paid, and any remainder (plus
# debt carried into the stage) is restored as debt even if stage earnings
# had temporarily paid it down. Aim is kept, so this closes hint->retry.
retry_stage : Model, Str -> Model
retry_stage = |m, note| {
    # Loss eases: each failed attempt at this stage grants one mercy shot
    # on retry (capped +2), charged 25 pts through the same assist ledger
    # as hints, so the debt survives retry/reset/seed/restore and failing
    # on purpose to stockpile shots is never free. Grants are charged
    # once per fail level (mercy_used), never re-charged on later retries.
    desired_mercy = if m.stage_fails >= 2 { 2 } else { m.stage_fails }
    new_grants = if desired_mercy > m.mercy_used { desired_mercy - m.mercy_used } else { 0 }
    mercy_cost = new_grants * 25
    assist_cost = m.stage_hint_cost + mercy_cost
    charge = if m.entry_score < assist_cost { m.entry_score } else { assist_cost }
    debt = m.entry_hint_debt + assist_cost - charge
    debt_note = if debt > 0 { " Hint debt ${U64.to_str(debt)}." } else { "" }
    mercy_note = if new_grants > 0 { " Mercy +${U64.to_str(new_grants)} shot(s) (25 debt each)." } else { "" }
    load_stage_with_entry(
        {
            ..m,
            score: m.entry_score - charge,
            blocks_broken: m.entry_blocks_broken,
            collapses: m.entry_collapses,
            hint_debt: debt,
            stage_hint_cost: assist_cost,
            campaign_hint_cost: m.campaign_hint_cost + mercy_cost,
            mercy_used: desired_mercy,
        },
        m.stage,
        "${note}${mercy_note}${debt_note}",
    )
}

load_stage_with_entry : Model, U64, Str -> Model
load_stage_with_entry = |m, stage_num, note| {
    def = stage_def(stage_num)
    eff_budget = if def.budget > 2 + m.loop { def.budget - m.loop } else if def.budget > 2 { 2 } else { def.budget }
    {
        ..m,
        stage: def.num,
        wind: stage_wind(m.seed + m.loop * 31, def.num, def.wind_range + (m.loop * 2).to_i64_wrap()),
        ammo: StdStone,
        shots_left: eff_budget + m.mercy_used,
        shots_used: 0,
        heavy_left: def.heavy_ammo,
        split_left: def.split_ammo,
        blocks: def.blocks,
        stage_state: Playing,
        phase: if !m.endless and m.stages_cleared >= total_stages { "won" } else { "in_progress" },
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
        if pt.gx < 0 or pt.gx > 25 or pt.gy < 0 {
            # Preview is launch calibration only: dots stop at x=25, well
            # short of every fortress, so it cannot be fine-nudged onto a
            # target as a free exact-impact oracle (that is the paid hint).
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

parse_i64_simple : Str -> Try(I64, [Invalid])
parse_i64_simple = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "-") {
        rest = Str.drop_prefix(trimmed, "-")
        match RocText.canonical_u64(rest) {
            # Cap magnitude before wrapping: a huge junk number clamps to
            # the bound in its own direction, never wraps to the opposite.
            Ok(n) => Ok(if n > 100000 { -100000 } else { -U64.to_i64_wrap(n) })
            Err(_) => Err(Invalid)
        }
    } else {
        match RocText.canonical_u64(trimmed) {
            Ok(n) => Ok(if n > 100000 { 100000 } else { U64.to_i64_wrap(n) })
            Err(_) => Err(Invalid)
        }
    }
}

# Canonicalise every input BEFORE it reaches the command tape, so the deck
# buttons, text box, and Quake terminal all record the same command:
# case-insensitive, one pair of [brackets] stripped, whitespace collapsed,
# aliases mapped to their canonical word, and snapshot delimiters/control
# or non-ASCII bytes neutralised to '?' (never silently dropped, so
# "reset;" is an unknown command, not a reset). Empty input becomes the
# logged placeholder "noop" so it answers loudly and replays exactly.
canonical_cmd : Str -> Str
canonical_cmd = |raw| {
    if raw == " " {
        "fire"
    } else {
        bytes = List.map(Str.to_utf8(raw), |b| {
            if b >= 65 and b <= 90 {
                b + 32
            } else if b == 58 or b == 59 {
                63 # ':' / ';' -> '?' (unknown, tape-safe)
            } else if b == 9 or b == 13 {
                32 # tab / CR are whitespace separators
            } else if b < 32 or b > 126 {
                63 # control / non-ASCII -> '?' (unknown, never silently dropped)
            } else {
                b
            }
        })
        lowered = match Str.from_utf8(bytes) {
            Ok(s) => s
            Err(_) => ""
        }
        trimmed = Str.trim(lowered)
        unbracketed = if Str.starts_with(trimmed, "[") and Str.ends_with(trimmed, "]") and List.len(Str.to_utf8(trimmed)) >= 2 {
            Str.trim(Str.drop_prefix(Str.drop_suffix(trimmed, "]"), "["))
        } else {
            trimmed
        }
        # Any brackets left over (nested or stray) become '?' so the tape
        # entry stays restore-valid and the command stays unknown.
        debracketed = match Str.from_utf8(List.map(Str.to_utf8(unbracketed), |b| if b == 91 or b == 93 { 63 } else { b })) {
            Ok(v) => v
            Err(_) => ""
        }
        words = List.keep_if(Str.split_on(debracketed, " "), |w| w != "")
        collapsed = Str.join_with(words, " ")
        mapped = match collapsed {
            "" => "noop"
            "w" | "u" | "^" | "up" => "up"
            "s" | "v" | "down" => "down"
            "a" | "<" | "-" | "left" => "left"
            "d" | ">" | "+" | "right" => "right"
            "fine up" => "fine-up"
            "fine down" => "fine-down"
            "fine left" => "fine-left"
            "fine right" => "fine-right"
            "f" | "space" | "shoot" | "launch" | "fire" => "fire"
            "p" | "preview" => "preview"
            "n" | "continue" | "next" => "next"
            "restart" | "again" | "retry" => "retry"
            "l" | "legend" => "legend"
            "h" | "?" | "help" => "help"
            "replay" | "replays" | "overlay" => "overlay"
            "ang" => "angle"
            "pow" => "power"
            "shot" => "ammo"
            _ => canonical_prefixed(words, collapsed)
        }
        if List.len(Str.to_utf8(mapped)) > 64 {
            match Str.from_utf8(List.sublist(Str.to_utf8(mapped), { start: 0, len: 64 })) {
                Ok(short) => Str.trim(short)
                Err(_) => "noop"
            }
        } else {
            mapped
        }
    }
}

# Two-word forms canonicalise their head word; extra words are kept whole
# so apply_cmd rejects them instead of ignoring the tail.
list_get_or : List(Str), U64 -> Str
list_get_or = |items, idx| {
    match List.get(items, idx) {
        Ok(v) => v
        Err(_) => ""
    }
}

canonical_prefixed : List(Str), Str -> Str
canonical_prefixed = |words, collapsed| {
    if List.len(words) == 2 {
        head = list_get_or(words, 0)
        arg = list_get_or(words, 1)
        match head {
            "ang" | "angle" => "angle ${arg}"
            "pow" | "power" => "power ${arg}"
            "seed" => "seed ${arg}"
            "ammo" | "shot" =>
                match arg {
                    "stone" | "heavy" | "split" => arg
                    _ => "ammo ${arg}"
                }
            _ => collapsed
        }
    } else {
        collapsed
    }
}

append_log : List(Str), Str -> List(Str)
append_log = |log, cmd| {
    if cmd == "" or List.len(log) >= max_command_log {
        log
    } else {
        List.append(log, cmd)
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
id_cohort_base_update = |m, _tick, raw_cmd| {
    cmd = canonical_cmd(raw_cmd)
    if List.len(m.command_log) >= max_command_log {
        # Tape full: refuse loudly with zero gameplay change rather than
        # truncating the oldest commands, which would make snapshot()
        # silently restore a different state than the one saved.
        { ..m, notice: "ERROR: command tape full (${U64.to_str(max_command_log)}). Snapshot this run; restore it or start fresh from the host to play on." }
    } else {
        next = apply_cmd(m, cmd)
        { ..next, command_log: append_log(next.command_log, cmd) }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, raw_cmd| update(m, 1, raw_cmd)

cmd_nudge_angle : Model, I64, Str -> Model
cmd_nudge_angle = |m, delta, tag| {
    ang = clamp_i64(m.angle + delta, min_angle, max_angle)
    if ang == m.angle and delta > 0 {
        { ..m, inspect: "", notice: "Angle already at max ${I64.to_str(max_angle)} deg." }
    } else if ang == m.angle {
        { ..m, inspect: "", notice: "Angle already at min ${I64.to_str(min_angle)} deg." }
    } else {
        { ..m, angle: ang, inspect: "", notice: "Angle set to ${I64.to_str(ang)} deg${tag}." }
    }
}

cmd_nudge_power : Model, I64, Str -> Model
cmd_nudge_power = |m, delta, tag| {
    pwr = clamp_i64(m.power + delta, min_power, max_power)
    if pwr == m.power and delta > 0 {
        { ..m, inspect: "", notice: "Power already at max ${I64.to_str(max_power)}%." }
    } else if pwr == m.power {
        { ..m, inspect: "", notice: "Power already at min ${I64.to_str(min_power)}%." }
    } else {
        { ..m, power: pwr, inspect: "", notice: "Power set to ${I64.to_str(pwr)}%${tag}." }
    }
}

apply_cmd : Model, Str -> Model
apply_cmd = |m, cmd| {
    if cmd == "noop" {
        { ..m, notice: "ERROR: No command given. Try 'fire', 'hint', or 'help'." }
    } else if cmd == "records" {
        if m.inspect == "records" {
            { ..m, inspect: "", notice: "Records off. Back to playfield." }
        } else {
            { ..m, inspect: "records", notice: "Records JSON on. Type 'records' to return." }
        }
    } else if cmd == "help" {
        if m.inspect == "help" {
            { ..m, inspect: "", notice: "Help closed. Back to playfield." }
        } else {
            { ..m, inspect: "help", notice: "Showing help. Type 'help' to return." }
        }
    } else if cmd == "legend" {
        if m.inspect == "legend" {
            { ..m, inspect: "", notice: "Legend closed. Back to playfield." }
        } else {
            { ..m, inspect: "legend", notice: "Showing legend. Type 'legend' to return." }
        }
    } else if cmd == "overlay" {
        if m.inspect == "overlay" {
            { ..m, inspect: "", notice: "Overlay closed. Back to playfield." }
        } else {
            { ..m, inspect: "overlay", notice: "Showing multi-replay overlay. Type 'overlay' to return." }
        }
    } else if cmd == "preview" {
        sp = !m.show_preview
        msg = if sp { "Preview arc ON." } else { "Preview arc OFF." }
        { ..m, show_preview: sp, inspect: "", notice: msg }
    } else if cmd == "up" {
        cmd_nudge_angle(m, 5, "")
    } else if cmd == "down" {
        cmd_nudge_angle(m, -5, "")
    } else if cmd == "right" {
        cmd_nudge_power(m, 5, "")
    } else if cmd == "left" {
        cmd_nudge_power(m, -5, "")
    } else if cmd == "fine-up" {
        cmd_nudge_angle(m, 1, " (fine)")
    } else if cmd == "fine-down" {
        cmd_nudge_angle(m, -1, " (fine)")
    } else if cmd == "fine-right" {
        cmd_nudge_power(m, 1, " (fine)")
    } else if cmd == "fine-left" {
        cmd_nudge_power(m, -1, " (fine)")
    } else if cmd == "fire" {
        cmd_fire(m)
    } else if cmd == "hint" {
        cmd_hint(m)
    } else if cmd == "goal" {
        { ..m, inspect: "", notice: goal_line(m) }
    } else if cmd == "score" {
        { ..m, inspect: "", notice: "Score ${U64.to_str(m.score)} | debt ${U64.to_str(m.hint_debt)} | stars ${U64.to_str(total_stars(m.stage_stars))}/18 | grade ${grade(m)} | cleared ${U64.to_str(m.stages_cleared)}/6." }
    } else if cmd == "stone" {
        cmd_select_ammo(m, StdStone)
    } else if cmd == "heavy" {
        cmd_select_ammo(m, Heavy)
    } else if cmd == "split" {
        cmd_select_ammo(m, Split)
    } else if cmd == "next" {
        cmd_next_stage(m)
    } else if cmd == "endless" {
        if m.stage_state == Cleared {
            next_loop = if m.stage >= total_stages { m.loop + 1 } else { m.loop }
            next_num = if m.stage >= total_stages { 1 } else { m.stage + 1 }
            def = stage_def(next_num)
            load_stage({ ..m, endless: Bool.True, loop: next_loop }, next_num, "Endless Loop ${U64.to_str(next_loop + 1)} Stage ${U64.to_str(def.num)}: ${def.name}!")
        } else {
            { ..m, endless: !m.endless, inspect: "", notice: if !m.endless { "Endless mode ON: clearing a citadel auto-advances with stronger wind & tighter shots." } else { "Endless mode OFF." } }
        }
    } else if cmd == "retry" {
        def = stage_def(m.stage)
        retry_stage(m, "Retry stage ${U64.to_str(def.num)} ${def.name}.")
    } else if cmd == "reset" {
        reset_campaign(m, m.seed, Bool.True, m.phase != "won")
    } else if Str.starts_with(cmd, "angle ") {
        arg = Str.drop_prefix(cmd, "angle ")
        cmd_set_angle(m, arg)
    } else if Str.starts_with(cmd, "power ") {
        arg = Str.drop_prefix(cmd, "power ")
        cmd_set_power(m, arg)
    } else if Str.starts_with(cmd, "ammo ") {
        arg = Str.trim(Str.drop_prefix(cmd, "ammo "))
        cmd_ammo_name(m, arg)
    } else if Str.starts_with(cmd, "seed ") {
        arg = Str.trim(Str.drop_prefix(cmd, "seed "))
        match RocText.canonical_u64(arg) {
            Ok(n) =>
                if n < 1000000 {
                    reset_campaign(m, n, Bool.False, m.phase != "won")
                } else {
                    { ..m, notice: "ERROR: Usage: seed <0..999999> (now ${U64.to_str(m.seed)})." }
                }
            Err(_) => { ..m, notice: "ERROR: Usage: seed <0..999999> (now ${U64.to_str(m.seed)})." }
        }
    } else if cmd == "angle" {
        { ..m, notice: "ERROR: Usage: angle <5..85> (now ${I64.to_str(m.angle)} deg)." }
    } else if cmd == "power" {
        { ..m, notice: "ERROR: Usage: power <10..100> (now ${I64.to_str(m.power)}%)." }
    } else if cmd == "ammo" {
        { ..m, notice: "ERROR: Usage: ammo <stone|heavy|split> (now ${ammo_slug(m.ammo)})." }
    } else if cmd == "seed" {
        { ..m, notice: "ERROR: Usage: seed <0..999999> (now ${U64.to_str(m.seed)})." }
    } else {
        { ..m, notice: "ERROR: Unknown cmd '${cmd}'. Try 'hint', 'fire', or 'help'." }
    }
}

# Campaign restart keeps the player's setup (preview toggle, and on a
# same-seed reset the current aim) instead of silently dropping it. The
# command tape is kept too, so AS1 snapshot replay reproduces the restart
# exactly (a bare init() here would lose the preserved setup on restore).
# Hint knowledge survives a restart, so total hint cost carries over as
# debt (paid from future shot earnings) unless the campaign was won;
# otherwise hint -> reset/seed -> re-earn would refund every hint.
reset_campaign : Model, U64, Bool, Bool -> Model
reset_campaign = |m, seed, keep_aim, carry_debt| {
    fresh = init(seed)
    debt = if carry_debt { m.campaign_hint_cost } else { 0 }
    debt_note = if debt > 0 { " Hint debt ${U64.to_str(debt)} carries." } else { "" }
    {
        ..fresh,
        show_preview: m.show_preview,
        angle: if keep_aim { m.angle } else { fresh.angle },
        power: if keep_aim { m.power } else { fresh.power },
        hint_debt: debt,
        entry_hint_debt: debt,
        campaign_hint_cost: debt,
        command_log: m.command_log,
        notice: "Restart seed ${U64.to_str(fresh.seed)}: Stage 1, clear 1 target.${debt_note}",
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
        "GOAL complete: campaign cleared! Grade ${grade(m)} (${U64.to_str(total_stars(m.stage_stars))}/18 stars, ${U64.to_str(m.score)} pts). Next = new seed."
    } else {
        match m.stage_state {
            Cleared => "GOAL met: stage ${U64.to_str(m.stage)} cleared. Next for stage ${U64.to_str(m.stage + 1)}."
            Failed => "GOAL missed: ${U64.to_str(t_left)} target(s) left. Next/retry to run it back."
            Playing =>
                if m.shots_left <= 1 {
                    "DANGER: last shot, ${U64.to_str(t_left)} target(s) left! 'hint' lines one up (50 pts/debt)."
                } else if m.shots_left <= t_left {
                    "DANGER: ${U64.to_str(m.shots_left)} shots for ${U64.to_str(t_left)} targets - every shot must count."
                } else {
                    "GOAL: clear ${U64.to_str(t_left)} target(s) in ${U64.to_str(m.shots_left)} shots (3* <=${U64.to_str(def.par3)}, 2* <=${U64.to_str(def.par2)}). Grade ${grade(m)}."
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
    current_ok = match m.ammo {
        Heavy => m.heavy_left > 0
        Split => m.split_left > 0
        StdStone => Bool.True
    }
    if !current_ok {
        hint_search_split(m)
    } else {
        hint_search_current(m)
    }
}

hint_search_current : Model -> Try({ angle : I64, power : I64, ammo : Ammo }, [NoneFound])
hint_search_current = |m| {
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

# A hint always costs the full 50: paid from score now, any remainder
# becomes debt collected from future shot earnings. Retry/reset/seed all
# preserve the obligation (see retry_stage/reset_campaign), so a hint is
# never free and never refundable. A no-solution hint lines nothing up
# and is explicitly uncharged.
cmd_hint : Model -> Model
cmd_hint = |m| {
    match m.stage_state {
        Cleared => { ..m, inspect: "", notice: "Stage cleared - no hint needed. Type 'next'." }
        Failed => { ..m, inspect: "", notice: "Out of shots - type 'next' to retry, then 'hint'." }
        Playing =>
            if m.stage_hints >= 3 {
                { ..m, notice: "ERROR: hint cap reached (3 per stage, retry does not reset it). Aim with preview/ghosts." }
            } else {
                match hint_search(m) {
                    Ok(sol) => {
                        pay = if m.score >= 50 { 50.U64 } else { m.score }
                        owed = 50 - pay
                        cost_note = if owed == 0 {
                            " (-50 pts)"
                        } else if pay > 0 {
                            " (-${U64.to_str(pay)} pts, ${U64.to_str(owed)} debt)"
                        } else {
                            " (50 pts debt)"
                        }
                        {
                            ..m,
                            angle: sol.angle,
                            power: sol.power,
                            ammo: sol.ammo,
                            score: m.score - pay,
                            hint_debt: m.hint_debt + owed,
                            stage_hint_cost: m.stage_hint_cost + 50,
                            campaign_hint_cost: m.campaign_hint_cost + 50,
                            stage_hints: m.stage_hints + 1,
                            inspect: "",
                            notice: "Hint${cost_note}: ${ammo_slug(sol.ammo)} ${I64.to_str(sol.angle)}d ${I64.to_str(sol.power)}% lined up (wind ${fmt_wind_num(m.wind)}). Fire!",
                        }
                    }
                    Err(_) => { ..m, inspect: "", notice: "Hint (no charge): no direct target hit in the grid - break a support, try heavy, mind wind ${fmt_wind_num(m.wind)}." }
                }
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
        Err(_) => { ..m, notice: "ERROR: Usage: angle <5..85>." }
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
        Err(_) => { ..m, notice: "ERROR: Usage: power <10..100>." }
    }
}

cmd_ammo_name : Model, Str -> Model
cmd_ammo_name = |m, name| {
    match name {
        "stone" => cmd_select_ammo(m, StdStone)
        "heavy" => cmd_select_ammo(m, Heavy)
        "split" => cmd_select_ammo(m, Split)
        _ => { ..m, notice: "ERROR: Usage: ammo <stone|heavy|split>." }
    }
}

cmd_select_ammo : Model, Ammo -> Model
cmd_select_ammo = |m, ammo| {
    match m.stage_state {
        Cleared => { ..m, inspect: "", notice: "Stage cleared - ammo resets on 'next'. Type 'next' or 'retry'." }
        Failed => { ..m, inspect: "", notice: "Out of shots - ammo resets on retry. Type 'next' to retry." }
        Playing => cmd_select_ammo_playing(m, ammo)
    }
}

cmd_select_ammo_playing : Model, Ammo -> Model
cmd_select_ammo_playing = |m, ammo| {
    match ammo {
        StdStone => { ..m, ammo: StdStone, inspect: "", notice: "Selected stone shot (1 dmg, pierces glass)." }
        Heavy =>
            if m.heavy_left == 0 {
                { ..m, inspect: "", notice: "No heavy shots left this stage!" }
            } else {
                { ..m, ammo: Heavy, inspect: "", notice: "Selected heavy shot (3 dmg + splash, ${U64.to_str(m.heavy_left)} left)." }
            }
        Split =>
            if m.split_left == 0 {
                { ..m, inspect: "", notice: "No split shots left this stage!" }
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
                fresh = reset_campaign(m, m.seed + 1, Bool.False, Bool.False)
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
            retry_stage(m, "Next: retry stage ${U64.to_str(def.num)} ${def.name}.")
        }
        Playing => { ..m, inspect: "", notice: "Clear all targets first. ${goal_line(m)}" }
    }
}

cmd_fire : Model -> Model
cmd_fire = |m| {
    match m.stage_state {
        Cleared => { ..m, inspect: "", notice: "Stage cleared! Type 'next' for next stage or 'retry'." }
        Failed => { ..m, inspect: "", notice: "Out of shots! Type 'next' to retry the stage or 'reset'." }
        Playing => {
            if m.shots_left == 0 {
                { ..m, stage_state: Failed, stage_fails: m.stage_fails + 1, phase: "failed", inspect: "", notice: "Out of shots! Type 'retry' to try again." }
            } else if m.ammo == Heavy and m.heavy_left == 0 {
                { ..m, inspect: "", notice: "No heavy shots left - select 'stone' or 'split' first." }
            } else if m.ammo == Split and m.split_left == 0 {
                { ..m, inspect: "", notice: "No split shots left - select 'stone' or 'heavy' first." }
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
                bonus_shots = if next_shots_used <= def.budget { def.budget - next_shots_used } else { 0 }
                clear_bonus = if cleared_now { bonus_shots * 200 + earned_stars * 300 } else { 0 }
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
                gain = sim.points + clear_bonus
                debt_pay = if m.hint_debt < gain { m.hint_debt } else { gain }
                debt_left = m.hint_debt - debt_pay
                debt_tag = if debt_pay > 0 { " Hint debt -${U64.to_str(debt_pay)} (${U64.to_str(debt_left)} left)." } else { "" }
                ammo_tag = if fired_ammo != StdStone and next_selected_ammo == StdStone { " Stone next." } else { "" }
                collapse_tag = if sim.collapses > 0 { " Collapse x${U64.to_str(sim.collapses)}!" } else { "" }
                split_tag = if sim.split_fired { " Split x3!" } else { "" }
                danger_tag = if !cleared_now and !out_of_shots and next_shots_left == 1 { " DANGER: last shot!" } else { "" }
                base_msg = if cleared_now and m.stage >= total_stages {
                    "VICTORY! Citadel cleared (${U64.to_str(earned_stars)}*). Grade ${grade_for(total_stars(next_stage_stars))} - type 'next' for a new seed."
                } else if cleared_now {
                    "STAGE ${U64.to_str(m.stage)} CLEARED! ${U64.to_str(earned_stars)}* +${U64.to_str(clear_bonus)}. Type 'next'."
                } else if out_of_shots {
                    "Out of shots (${U64.to_str(left_targets)} target left). Type 'next' to retry."
                } else {
                    "${ammo_slug(fired_ammo)} hit ${sim.cause}: broke ${U64.to_str(sim.blocks_broken)}.${split_tag}${collapse_tag} Tgt ${U64.to_str(left_targets)} left, ${U64.to_str(next_shots_left)} shot(s) left.${danger_tag}"
                }
                msg = "${base_msg}${ammo_tag}${debt_tag}"
                updated = {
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
                    score: m.score + gain - debt_pay,
                    hint_debt: debt_left,
                    overlay: next_overlay,
                    attempt_seq: next_seq,
                    stages_cleared: next_cleared_count,
                    stage_stars: next_stage_stars,
                    stage_state: next_stage_state,
                    stage_fails: if out_of_shots { m.stage_fails + 1 } else { m.stage_fails },
                    phase: next_phase,
                    inspect: "",
                    notice: msg,
                }
                if cleared_now and m.endless {
                    next_loop = if m.stage >= total_stages { m.loop + 1 } else { m.loop }
                    next_num = if m.stage >= total_stages { 1 } else { m.stage + 1 }
                    next_def = stage_def(next_num)
                    load_stage({ ..updated, loop: next_loop, endless: Bool.True }, next_num, "STAGE CLEARED! Endless Loop ${U64.to_str(next_loop + 1)} Stage ${U64.to_str(next_def.num)}: ${next_def.name} (score ${U64.to_str(updated.score)} kept).")
                } else {
                    updated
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
    debt_part = if m.hint_debt > 0 { " | Debt ${U64.to_str(m.hint_debt)}" } else { "" }
    line2 = clip_line(
        "Scr ${U64.to_str(m.score)} | *${U64.to_str(stars)}/18 | Tgt ${U64.to_str(t_left)} | Shot ${U64.to_str(m.shots_left)}/${U64.to_str(def.budget + m.mercy_used)} | ${I64.to_str(m.angle)}d ${I64.to_str(m.power)}% ${ammo_slug(m.ammo)}(H${U64.to_str(m.heavy_left)} S${U64.to_str(m.split_left)})${debt_part}",
        max_view_cols,
    )
    [line1, line2]
}

# Declared button rows for the default-controls deck: labels are exact
# commands, and the primary row is state-aware (no dead buttons: no
# [next] while playing, no aim/fire/hint once cleared or failed, and no
# [heavy]/[split] once that ammo is spent).
buttons_primary : Model -> Str
buttons_primary = |m| {
    match m.stage_state {
        Playing => {
            heavy_btn = if m.heavy_left > 0 { " [heavy]" } else { "" }
            split_btn = if m.split_left > 0 { " [split]" } else { "" }
            "Buttons: [^] [v] [<] [>] [fire] [stone]${heavy_btn}${split_btn} [hint] [retry] [reset]"
        }
        Cleared => "Buttons: [next] [retry] [reset]"
        Failed => "Buttons: [next] [retry] [reset]"
    }
}

buttons_utility : Str
buttons_utility = "Buttons: [preview] [goal] [score] [help] [legend] [overlay] [records]"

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
    all_lines = List.concat(List.concat(header, rows), [ground, axis, goal, notice_line, buttons_primary(m), buttons_utility])
    Str.join_with(all_lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    header = status_header(m)
    body = [
        "--- ARC SLING COMMANDS ---",
        "  w/s or ^/v angle, a/d or </> power (+/-5; fine-up etc. = +/-1)",
        "  angle <5..85> | power <10..100>  Set aim directly",
        "  preview | p                 Toggle preview dots (launch arc only)",
        "  stone | heavy | split       Choose shot type (or: ammo <type>)",
        "  fire | shoot | launch       Launch projectile through seeded wind",
        "  hint                        Line up a target shot (50 pts/debt,",
        "                              max 3/stage; debt survives restart)",
        "  next | n                    Next stage; after a loss, retry it;",
        "                              after victory, a new-seed campaign",
        "  retry | reset               Retry stage / restart (keeps setup;",
        "                              a loss grants +1 mercy shot, cap +2)",
        "  goal | score                GOAL + DANGER line / score + grade",
        "  seed <0..999999>            Start deterministic run with seed n",
        "  overlay | replays           Inspect multi-replay ghost arcs",
        "  legend | records | help     Symbols, JSON export, or this help",
    ]
    Str.join_with(List.map(List.concat(List.concat(header, body), [buttons_primary(m), buttons_utility]), |l| clip_line(l, max_view_cols)), "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    header = status_header(m)
    body = [
        "--- SYMBOLS & PHYSICS ---",
        "  Y/|  Slingshot origin (3, 2)      .  Preview (launch arc, x<=25)",
        "  G    Glass (1 HP, stone pierces)  :  Prior failed ghost arc",
        "  W/w  Wood  (2 HP / 1 HP cracked)  x  Failed impact marker",
        "  #/S/s Stone (3 / 2 / 1 HP)        *  Winning/target-hit arc",
        "  T    Target (1 HP, clear all!)    Collapse damages falling blocks",
        "  stone: 1 dmg, pierces glass       heavy: 3 dmg + 1 splash",
        "  split: fans into 3 shards at apex",
        "Type 'legend' to return to playfield.",
    ]
    Str.join_with(List.map(List.concat(List.concat(header, body), [buttons_primary(m), buttons_utility]), |l| clip_line(l, max_view_cols)), "\n")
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
        List.concat(att_lines, ["Type 'overlay' to return to playfield.", buttons_primary(m), buttons_utility]),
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
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# JSON Export (`records`)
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
        "\"hint_debt\":${U64.to_str(m.hint_debt)}",
        "\"campaign_hint_cost\":${U64.to_str(m.campaign_hint_cost)}",
        "\"stage_hints\":${U64.to_str(m.stage_hints)}",
        "\"stage_fails\":${U64.to_str(m.stage_fails)}",
        "\"mercy_shots\":${U64.to_str(m.mercy_used)}",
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
id_raw_snapshot = |m| CommandLog.write("AS1", m.seed, m.command_log)

# Restore validates the AS1 header, canonical seed (< 1000000) and count
# (<= max_command_log = 480, matching the tape), then replays it. New
# tapes hold only canonical commands; legacy tapes may hold alias forms
# (w, shoot, fine up, ang 45, ...) whose action is unchanged, so the
# original tape is preserved verbatim and snapshot(restored) is
# byte-identical to the input. Anything a real tape could never contain
# (uppercase, [brackets], tabs/control/non-ASCII, empty or over-long
# entries, count/seed forgery) falls back cleanly to init(0).
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    parts = Str.split_on(raw, ":")
    if List.len(Str.to_utf8(raw)) > 32000 {
        init(0)
    } else if List.len(parts) == 4 {
        restore_parts(raw, parts)
    } else if List.len(parts) == 3 {
        restore_parts(raw, List.append(parts, ""))
    } else {
        init(0)
    }
}

restore_parts : Str, List(Str) -> Model
restore_parts = |raw, parts| {
    tag = list_get_or(parts, 0)
    seed_str = list_get_or(parts, 1)
    count_str = list_get_or(parts, 2)
    tape = list_get_or(parts, 3)
    match RocText.canonical_u64(seed_str) {
        Err(_) => init(0)
        Ok(seed) =>
            match RocText.canonical_u64(count_str) {
                Err(_) => init(0)
                Ok(count) => {
                    entries = if count == 0 { [] } else { Str.split_on(tape, ";") }
                    valid = tag == "AS1" and
                        U64.to_str(seed) == seed_str and seed < 1000000 and
                        U64.to_str(count) == count_str and count <= max_command_log and
                        (count != 0 or tape == "") and
                        List.len(entries) == count and
                        List.all(entries, tape_entry_ok)
                    if valid {
                        replayed = play(init(seed), entries)
                        restored = { ..replayed, command_log: entries }
                        if snapshot(restored) == raw { restored } else { init(0) }
                    } else {
                        init(0)
                    }
                }
            }
    }
}

tape_entry_ok : Str -> Bool
tape_entry_ok = |entry| {
    bytes = Str.to_utf8(entry)
    List.len(bytes) >= 1 and List.len(bytes) <= 64 and
        !Str.starts_with(entry, " ") and !Str.ends_with(entry, " ") and
        List.all(bytes, |b| (b >= 33 and b <= 126 and !(b >= 65 and b <= 90) and b != 91 and b != 93) or b == 32)
}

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
        a.hint_debt == b.hint_debt and
        a.campaign_hint_cost == b.campaign_hint_cost and
        a.stage_hints == b.stage_hints and
        a.stage_fails == b.stage_fails and
        a.mercy_used == b.mercy_used and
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
# Unit & Property Expect Tests (56 tests)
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
    after = update(final, 1, "next")
    final.stage == 6 and final.stages_cleared == 6 and final.phase == "won" and
        total_stars(final.stage_stars) >= 6 and grade(final) != "F" and
        after.seed == 1 and after.stage == 1 and after.stage_state == Playing and after.score == 0
}

# 29. Firing short shots until budget hits 0 triggers Failed state and refuses extra fire.
expect {
    s = play(init(0), ["angle 85", "power 10", "fire", "fire", "fire", "fire"])
    extra = update(s, 1, "fire")
    s.stage_state == Failed and s.phase == "failed" and s.shots_left == 0 and
        extra.shots_left == 0 and Str.contains(extra.notice, "Out of shots")
}

# 30. `retry` after a loss restores blocks plus a mercy shot, keeping replay ghosts.
expect {
    failed = play(init(0), ["angle 85", "power 10", "fire", "fire", "fire", "fire"])
    retried = update(failed, 1, "retry")
    retried.stage_state == Playing and retried.shots_left == 5 and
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
        Str.starts_with(wants(s), "{") and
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
        Str.contains(view(s0), "Buttons:") and Str.contains(view(s0), "[fire]")
}

# Lane UV: hint lines up a real target shot, costs points, replays on tape.
expect {
    hinted = update(init(0), 1, "hint")
    fired = update(hinted, 1, "fire")
    Str.contains(hinted.notice, "Hint") and hinted.score == 0 and hinted.hint_debt == 50 and
        Str.contains(records(hinted), "\"hint_debt\":50") and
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
        retried.stage == 1 and retried.shots_left == 5 and
        grade(won) == "S" and grade(init(0)) == "F" and
        fresh.seed == 1 and fresh.stage == 1 and fresh.stage_state == Playing and
        fresh.score == 0 and Str.contains(fresh.notice, "Grade S") and
        Str.contains(records(won), "\"grade\":\"S\"")
}

# Lane UV: goal/DANGER line and full button row are declared in view text.
expect {
    v = view(init(0))
    danger = view({ ..init(0), shots_left: 1 })
    Str.contains(v, "GOAL: clear 1 target(s) in 4 shots") and
        Str.contains(danger, "DANGER: last shot") and
        Str.contains(v, "[hint]") and Str.contains(v, "[retry]") and
        Str.contains(v, "[reset]") and Str.contains(v, "[fire]") and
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
        Str.contains(update(s0, 1, "goal").notice, "GOAL: clear") and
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

# Lane XE: declared Buttons rows are state-aware with exact-command labels
# and no dead buttons (no next while playing, no fire/hint when done,
# no spent-ammo buttons); bracketed labels drive the same commands.
expect {
    s0 = init(0)
    v = view(s0)
    cleared = { ..s0, stage_state: Cleared }
    failed = { ..s0, stage_state: Failed }
    no_heavy = { ..s0, heavy_left: 0 }
    Str.contains(v, "Buttons: [^] [v] [<] [>] [fire] [stone] [heavy] [split] [hint] [retry] [reset]") and
        Str.contains(v, "Buttons: [preview] [goal] [score] [help] [legend] [overlay] [records]") and
        !Str.contains(v, "[next]") and
        Str.contains(view(cleared), "Buttons: [next] [retry] [reset]") and
        !Str.contains(view(cleared), "[fire]") and
        Str.contains(view(failed), "Buttons: [next] [retry] [reset]") and
        !Str.contains(view(failed), "[hint]") and
        !Str.contains(view(no_heavy), "[heavy]") and
        update(s0, 1, "[^]").angle == 50 and
        update(s0, 1, "[FIRE]").shots_left == 3 and
        update(cleared, 1, "[next]").stage == 2 and
        view_is_clean(v) and view_is_clean(view(cleared)) and view_is_clean(view(failed))
}

# Lane XE: aliases/brackets/case canonicalise before the tape, so alias
# play snapshots byte-identically to canonical play; legacy alias tapes
# still restore byte-identically, forged bracket/uppercase tapes do not.
expect {
    aliased = play(init(0), ["W", "[Shoot]", "fine up", "ang 50", "pow 70", "ammo stone"])
    canonical = play(init(0), ["up", "fire", "fine-up", "angle 50", "power 70", "stone"])
    legacy = restore("AS1:0:2:w;shoot")
    snapshot(aliased) == "AS1:0:6:up;fire;fine-up;angle 50;power 70;stone" and
        same_model(aliased, canonical) and
        legacy.angle == 50 and legacy.shots_left == 3 and
        snapshot(legacy) == "AS1:0:2:w;shoot" and
        same_model(restore("AS1:0:1:[fire]"), init(0)) and
        same_model(restore("AS1:0:1:FIRE"), init(0)) and
        same_model(restore("AS1:0:01:fire"), init(0)) and
        same_model(restore("AS1:0:2:fire"), init(0)) and
        same_model(restore("AS1:0:1:"), init(0))
}

# Lane XE: extra words and delimiters are never ignored, empty input is
# loud and replays, and out-of-range seeds are rejected, not wrapped.
expect {
    s0 = play(init(0), ["angle 60", "power 70"])
    reset_junk = update(s0, 1, "reset junk")
    fire_junk = update(s0, 1, "fire junk")
    hint_junk = update(s0, 1, "hint junk")
    empty = update(s0, 1, "   ")
    semi = update(s0, 1, "reset;")
    Str.contains(reset_junk.notice, "Unknown cmd") and reset_junk.angle == 60 and reset_junk.stage == 1 and
        fire_junk.shots_left == 4 and Str.contains(fire_junk.notice, "Unknown cmd") and
        hint_junk.hint_debt == 0 and hint_junk.angle == 60 and
        Str.contains(empty.notice, "No command given") and same_model(restore(snapshot(empty)), empty) and
        semi.angle == 60 and Str.contains(semi.notice, "Unknown cmd") and
        update(s0, 1, "seed 1000000").seed == 0 and
        Str.contains(update(s0, 1, "seed 1000000").notice, "Usage: seed") and
        Str.contains(update(s0, 1, "angle 45 junk").notice, "Usage: angle") and
        Str.contains(update(s0, 1, "help junk").notice, "Unknown cmd")
}

# Lane XE: hint at 0 pts is debt, and retry/reset/seed cannot refund it;
# the same shot fired manually nets exactly 50 more than via any loop.
expect {
    hinted = update(init(0), 1, "hint")
    aim = ["angle ${I64.to_str(hinted.angle)}", "power ${I64.to_str(hinted.power)}", ammo_slug(hinted.ammo)]
    manual = play(init(0), List.append(aim, "fire"))
    via_retry = play(hinted, ["retry", "fire"])
    via_reset = play(hinted, ["reset", "fire"])
    via_seed = play(hinted, List.concat(["seed 0"], List.append(aim, "fire")))
    hinted.hint_debt == 50 and manual.stage_state == Cleared and
        manual.score == via_retry.score + 50 and via_retry.hint_debt == 0 and
        manual.score == via_reset.score + 50 and via_reset.hint_debt == 0 and
        manual.score == via_seed.score + 50 and via_seed.hint_debt == 0
}

# Lane XE: a hint paid from banked score stays paid across retry (the
# entry-snapshot restore does not refund it), and aim is preserved.
expect {
    rich = { ..init(0), score: 120, entry_score: 120 }
    hinted = update(rich, 1, "hint")
    retried = update(hinted, 1, "retry")
    hinted.score == 70 and hinted.hint_debt == 0 and
        retried.score == 70 and retried.hint_debt == 0 and
        retried.angle == hinted.angle and retried.stage_state == Playing
}

# Lane XE: every rejected/silent path answers visibly - toggle-off
# notices tell the truth, commands from inspect views return to the
# playfield, aim bounds and cleared-stage ammo selection are explained.
expect {
    s0 = init(0)
    help_on = update(s0, 1, "help")
    help_off = update(help_on, 1, "help")
    fired_from_help = update(help_on, 1, "fire")
    maxed = play(s0, List.repeat("up", 20))
    at_max = update(maxed, 1, "up")
    cleared = { ..s0, stage_state: Cleared }
    ammo_cleared = update(cleared, 1, "heavy")
    Str.contains(help_on.notice, "Showing help") and
        Str.contains(help_off.notice, "Help closed") and help_off.inspect == "" and
        fired_from_help.inspect == "" and fired_from_help.shots_left == 3 and
        Str.contains(at_max.notice, "already at max") and at_max.angle == 85 and
        ammo_cleared.ammo == StdStone and Str.contains(ammo_cleared.notice, "Stage cleared") and
        Str.contains(view(help_on), "Buttons:")
}

# Lane XE: lose to completion twice (fail, next-retry, fail again with
# grade F), then recover through retry + paid hint to a stage clear.
expect {
    misses = ["angle 85", "power 10", "fire", "fire", "fire", "fire"]
    failed = play(init(0), misses)
    failed2 = play(update(failed, 1, "next"), List.append(misses, "fire"))
    recovered = play(update(failed2, 1, "retry"), ["hint", "fire"])
    failed.stage_state == Failed and failed.phase == "failed" and
        failed2.stage_state == Failed and grade(failed2) == "F" and
        Str.contains(goal_line(failed2), "GOAL missed") and
        recovered.stage_state == Cleared and recovered.stages_cleared == 1 and
        recovered.hint_debt == 0 and recovered.score > 0
}

# Lane XE: grade boundaries and debt visibility in score/header/records.
expect {
    indebted = update(init(0), 1, "hint")
    grade_for(18) == "S" and grade_for(13) == "A" and grade_for(10) == "B" and
        grade_for(7) == "C" and grade_for(6) == "D" and grade_for(5) == "F" and
        Str.contains(update(indebted, 1, "score").notice, "debt 50") and
        Str.contains(view(indebted), "Debt 50") and
        Str.contains(records(indebted), "\"campaign_hint_cost\":50") and
        view_is_clean(view(indebted))
}

# Arcade pass: loss eases with capped mercy shots charged as assist debt;
# failing on purpose cannot inflate the clear bonus or refund via reset.
expect {
    miss4 = ["angle 85", "power 10", "fire", "fire", "fire", "fire"]
    f1 = play(init(0), miss4)
    r1 = update(f1, 1, "next")
    f2 = play(r1, List.append(miss4, "fire"))
    r2 = update(f2, 1, "retry")
    f3 = play(r2, List.concat(miss4, ["fire", "fire"]))
    r3 = update(f3, 1, "retry")
    manual = play(init(0), ["hint", "fire"])
    eased = play(r3, ["hint", "fire"])
    reset_after = update(r3, 1, "reset")
    f1.stage_fails == 1 and r1.shots_left == 5 and r1.hint_debt == 25 and
        Str.contains(r1.notice, "Mercy +1") and
        f2.stage_state == Failed and r2.shots_left == 6 and r2.hint_debt == 50 and
        f3.stage_state == Failed and r3.shots_left == 6 and r3.hint_debt == 50 and
        r3.mercy_used == 2 and Str.contains(records(r2), "\"mercy_shots\":2") and
        same_model(restore(snapshot(r2)), r2) and
        eased.stage_state == Cleared and manual.score == eased.score + 50 and
        reset_after.stage == 1 and reset_after.shots_left == 4 and
        reset_after.hint_debt == 50 and reset_after.mercy_used == 0
}

# Arcade pass: hints are capped at 3 lined-up hints per stage and the cap
# survives retry; the refused hint charges nothing and moves nothing.
expect {
    h1 = update(init(0), 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "hint")
    h_retry = update(update(h4, 1, "retry"), 1, "hint")
    h3.stage_hints == 3 and h3.hint_debt == 150 and
        h4.stage_hints == 3 and h4.hint_debt == 150 and h4.angle == h3.angle and
        Str.contains(h4.notice, "ERROR: hint cap") and
        h_retry.stage_hints == 3 and Str.contains(h_retry.notice, "ERROR: hint cap")
}

# Arcade pass: junk is a loud ERROR with zero gameplay change (inspect,
# aim, shots, score all preserved), non-ASCII is not silently dropped,
# and huge numbers clamp in their own direction instead of wrapping.
expect {
    s0 = play(init(0), ["angle 60", "help"])
    junk = update(s0, 1, "fireé")
    usage = update(s0, 1, "angle xyz")
    big_hi = update(init(0), 1, "angle 18446744073709551615")
    big_lo = update(init(0), 1, "power -18446744073709551615")
    Str.starts_with(junk.notice, "ERROR:") and junk.inspect == "help" and
        junk.angle == 60 and junk.shots_left == 4 and junk.score == 0 and
        Str.starts_with(usage.notice, "ERROR:") and usage.inspect == "help" and
        usage.angle == 60 and big_hi.angle == 85 and big_lo.power == 10
}

# Arcade pass: preview dots stop at x=25 (launch calibration), so the
# free preview cannot be nudged onto a fortress target as an oracle.
expect {
    s0 = init(0)
    pts = preview_cells(45, 65, s0.wind, StdStone, s0.blocks)
    List.len(pts) > 0 and List.all(pts, |pt| pt.gx <= 25)
}

# Arcade pass: a full command tape refuses loudly instead of truncating,
# so snapshot/restore still reproduces the exact saved state at the cap.
expect {
    full = play(init(0), List.repeat("goal", 480))
    refused = update(full, 1, "fire")
    List.len(full.command_log) == 480 and refused.shots_left == 4 and
        List.len(refused.command_log) == 480 and
        Str.contains(refused.notice, "ERROR: command tape full") and
        same_model(restore(snapshot(full)), full)
}

# Endless loop progression past stage 6 preserves score and escalates shot budget & wind.
expect {
    cleared6 = { ..init(0), stage: total_stages, stages_cleared: total_stages, stage_state: Cleared, phase: "won", score: 4200 }
    loop2 = update(cleared6, 1, "endless")
    loop2.endless
        and loop2.phase == "in_progress"
        and loop2.stage == 1
        and loop2.loop == 1
        and loop2.score == 4200
        and loop2.shots_left < init(0).shots_left
        and same_model(restore(snapshot(update(init(0), 1, "endless"))), update(init(0), 1, "endless"))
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
