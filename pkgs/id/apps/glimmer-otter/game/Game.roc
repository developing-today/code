import lib.RocNum
import primitives.Cohort
# Glimmer Otter — a tactical river-foraging puzzle-action game.
# Gather all 3 pearls (*) on each river stage to unlock the den (H).
# Chain shells (s), berries (b), and pearls (*) for combo multipliers while
# managing your seven-breath meter, diving under logs (=), bracing against
# currents and whirlpools (%), and hiding in kelp (K) from heron (G) and pike (P).
# Controls: WASD, arrows, plain words, or the state-aware Buttons row all
# canonicalise to tape keys (w/a/s/d/x/z, plus . wait, h hint, n next, u undo).
# Junk and inapplicable commands are a loud ERROR with zero game change.
# Hints cost score and are capped per stage; undo is taped and costs an
# escalating score penalty, so neither can brute-force a perfect run for
# free. Next after a win starts a harder lap with score carried; next
# after a loss retries eased (mercy: +1 life, later nightfall).

Pos : { x : U64, y : U64 }

Model : {
    seed : U64,
    base_seed : U64,
    lap : U64,
    stage : U64,
    x : U64,
    y : U64,
    air : U64,
    lives : U64,
    steps : U64,
    total_steps : U64,
    braced : Bool,
    diving : Bool,
    score : U64,
    best : U64,
    start_best : U64,
    combo : U64,
    combo_timer : U64,
    last_kind : U64,
    pearls_bit : U64,
    shells_bit : U64,
    berries_bit : U64,
    status : Str,
    outcome : U64,
    tape : Str,
    mercy : U64,
    undos : U64,
    hints : U64,
    legacy : Bool,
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

max_air : U64
max_air = 7

max_lives : U64
max_lives = 3

max_combo : U64
max_combo = 5

combo_window : U64
combo_window = 7

stage_count : U64
stage_count = 3

# Stage outcome codes: 0 = playing, 1 = won, 2 = lost
outcome_playing : U64
outcome_playing = 0

outcome_won : U64
outcome_won = 1

outcome_lost : U64
outcome_lost = 2

# Forage kind codes: 0 = none, 1 = shell, 2 = berry, 3 = pearl
kind_none : U64
kind_none = 0

kind_shell : U64
kind_shell = 1

kind_berry : U64
kind_berry = 2

kind_pearl : U64
kind_pearl = 3

StageDef : {
    name : Str,
    spawn : Pos,
    den : Pos,
    par : U64,
    max_steps : U64,
    rows : List(Str),
    pearls : List(Pos),
    shells : List(Pos),
    berries : List(Pos),
    heron : List(Pos),
    pike : List(Pos),
}

# Stage 0: Mossy Creek — currents, kelp cover, log dive, and heron patrol.
stage_creek : StageDef
stage_creek = {
    name: "Mossy Creek",
    spawn: { x: 1, y: 6 },
    den: { x: 14, y: 1 },
    par: 28,
    max_steps: 72,
    rows: [
        "#################",
        "#...~~~K~>~~~=H.#",
        "#...~~~>..#~~##.#",
        "#...^#~K..#^~##.#",
        "#...~~>~~~..~##.#",
        "#####~####..#####",
        "#..~>~~...K~~..##",
        "#..~~~~~~<~....##",
        "#..~#~~###.###.##",
        "#..~~~~~...~~~.##",
        "#################",
    ],
    pearls: [{ x: 5, y: 7 }, { x: 5, y: 2 }, { x: 11, y: 1 }],
    shells: [{ x: 4, y: 7 }, { x: 12, y: 4 }],
    berries: [{ x: 12, y: 3 }, { x: 12, y: 6 }],
    heron: [
        { x: 7, y: 1 },
        { x: 8, y: 1 },
        { x: 9, y: 1 },
        { x: 10, y: 1 },
        { x: 11, y: 1 },
        { x: 10, y: 1 },
        { x: 9, y: 1 },
        { x: 8, y: 1 },
    ],
    pike: [],
}

# Stage 1: Whirlpool Bend — adds whirlpools (%), heron + pike dual patrols.
stage_whirlpool : StageDef
stage_whirlpool = {
    name: "Whirlpool Bend",
    spawn: { x: 1, y: 5 },
    den: { x: 13, y: 1 },
    par: 34,
    max_steps: 88,
    rows: [
        "#################",
        "#...~>~~K~~~=H..#",
        "#..~~~.~~#~~~##.#",
        "#..^#%~~..^~##..#",
        "#..~~~..~~~~##..#",
        "#.~##K##..###...#",
        "#.~>~~~~~%~~~...#",
        "#.~~~~~~..~~~...#",
        "#..#~~~##~~#~~..#",
        "#..~~~K~~~~~~~..#",
        "#################",
    ],
    pearls: [{ x: 5, y: 2 }, { x: 10, y: 1 }, { x: 10, y: 9 }],
    shells: [{ x: 4, y: 2 }, { x: 5, y: 6 }],
    berries: [{ x: 2, y: 1 }, { x: 10, y: 4 }],
    heron: [
        { x: 6, y: 1 },
        { x: 7, y: 1 },
        { x: 8, y: 1 },
        { x: 9, y: 1 },
        { x: 10, y: 1 },
        { x: 9, y: 1 },
        { x: 8, y: 1 },
        { x: 7, y: 1 },
    ],
    pike: [
        { x: 5, y: 9 },
        { x: 6, y: 9 },
        { x: 7, y: 9 },
        { x: 8, y: 9 },
        { x: 9, y: 9 },
        { x: 10, y: 9 },
        { x: 9, y: 9 },
        { x: 8, y: 9 },
        { x: 7, y: 9 },
        { x: 6, y: 9 },
    ],
}

# Stage 2: Rapids Gorge — NW den behind log jam, twin whirlpools, dual predators.
stage_gorge : StageDef
stage_gorge = {
    name: "Rapids Gorge",
    spawn: { x: 1, y: 5 },
    den: { x: 1, y: 1 },
    par: 56,
    max_steps: 96,
    rows: [
        "#################",
        "#H=~~~K~~<~~~~..#",
        "#.##~##~~~#~~~#.#",
        "#...^~~~%~~~=^~.#",
        "#..~~#~~K~~#~~~.#",
        "#...~~#...#~~...#",
        "#..~>~~~~~%~~~..#",
        "#..~~#~~~v~~#~..#",
        "#..~~K~#~~~#~~..#",
        "#..~~~~~~>~~~~..#",
        "#################",
    ],
    pearls: [{ x: 5, y: 9 }, { x: 13, y: 2 }, { x: 4, y: 1 }],
    shells: [{ x: 6, y: 6 }, { x: 12, y: 1 }, { x: 12, y: 9 }],
    berries: [{ x: 4, y: 4 }, { x: 13, y: 7 }],
    heron: [
        { x: 4, y: 1 },
        { x: 5, y: 1 },
        { x: 6, y: 1 },
        { x: 7, y: 1 },
        { x: 8, y: 1 },
        { x: 7, y: 1 },
        { x: 6, y: 1 },
        { x: 5, y: 1 },
    ],
    pike: [
        { x: 5, y: 3 },
        { x: 6, y: 3 },
        { x: 7, y: 3 },
        { x: 8, y: 3 },
        { x: 9, y: 3 },
        { x: 10, y: 3 },
        { x: 9, y: 3 },
        { x: 8, y: 3 },
        { x: 7, y: 3 },
        { x: 6, y: 3 },
    ],
}

stage_def : U64 -> StageDef
stage_def = |idx|
    if idx == 0 {
        stage_creek
    } else if idx == 1 {
        stage_whirlpool
    } else {
        stage_gorge
    }

# --- Bitmask helpers (safe pure integer arithmetic) ---

pow2 : U64 -> U64
pow2 = |idx|
    if idx == 0 { 1 }
    else if idx == 1 { 2 }
    else if idx == 2 { 4 }
    else if idx == 3 { 8 }
    else if idx == 4 { 16 }
    else { 32 }

has_bit : U64, U64 -> Bool
has_bit = |mask, idx| {
    bit = pow2(idx)
    ((mask // bit) % 2) == 1
}

set_bit : U64, U64 -> U64
set_bit = |mask, idx|
    if has_bit(mask, idx) { mask } else { mask + pow2(idx) }

count_bits : U64, U64 -> U64
count_bits = |mask, total| {
    b0 = if total > 0 and has_bit(mask, 0) { 1 } else { 0 }
    b1 = if total > 1 and has_bit(mask, 1) { 1 } else { 0 }
    b2 = if total > 2 and has_bit(mask, 2) { 1 } else { 0 }
    b3 = if total > 3 and has_bit(mask, 3) { 1 } else { 0 }
    b0 + b1 + b2 + b3
}

manhattan : U64, U64, U64, U64 -> U64
manhattan = |x1, y1, x2, y2|
    (if x1 >= x2 { x1 - x2 } else { x2 - x1 }) + (if y1 >= y2 { y1 - y2 } else { y2 - y1 })

# --- Grid & entity queries ---

letter : U8 -> Str
letter = |b| match Str.from_utf8([b]) {
    Ok(s) => s
    Err(_) => ""
}

raw_tile : StageDef, U64, U64 -> Str
raw_tile = |sd, x, y|
    match List.get(sd.rows, y) {
        Err(_) => "#"
        Ok(row) => match List.get(Str.to_utf8(row), x) {
            Err(_) => "#"
            Ok(b) => letter(b)
        }
    }

FoundIdx : [Found(U64), Missing]

FoundPos : [At(Pos), None]

find_item_idx : List(Pos), U64, U64 -> FoundIdx
find_item_idx = |items, x, y| {
    res = List.fold(items, { idx: 0, found: Missing }, |st, p| {
        next = match st.found {
            Found(_) => st.found
            Missing => if p.x == x and p.y == y { Found(st.idx) } else { Missing }
        }
        { idx: st.idx + 1, found: next }
    })
    res.found
}

uncollected_at : List(Pos), U64, U64, U64 -> Bool
uncollected_at = |items, mask, x, y|
    match find_item_idx(items, x, y) {
        Found(idx) => !has_bit(mask, idx)
        Missing => Bool.False
    }

tile_char : Model, U64, U64 -> Str
tile_char = |m, x, y| {
    sd = stage_def(m.stage)
    if uncollected_at(sd.pearls, m.pearls_bit, x, y) {
        "*"
    } else if uncollected_at(sd.shells, m.shells_bit, x, y) {
        "s"
    } else if uncollected_at(sd.berries, m.berries_bit, x, y) {
        "b"
    } else {
        raw_tile(sd, x, y)
    }
}

dry : Str -> Bool
dry = |cell| cell == "." or cell == "H"

is_current : Str -> Bool
is_current = |cell| cell == ">" or cell == "<" or cell == "^" or cell == "v"

pearl_total : Model -> U64
pearl_total = |m| List.len(stage_def(m.stage).pearls)

pearls_got : Model -> U64
pearls_got = |m| count_bits(m.pearls_bit, pearl_total(m))

all_pearls : Model -> Bool
all_pearls = |m| pearls_got(m) >= pearl_total(m)

# Seed shifts predator patrol phase deterministically: 12 phases for new
# (GO3) runs, the original 4 for legacy GO2 saves replayed bit-exactly.
patrol_pos : List(Pos), U64, U64, Bool -> FoundPos
patrol_pos = |path, patrol_step, seed, legacy| {
    len = List.len(path)
    if len == 0 {
        None
    } else {
        phase = if legacy { seed % 4 } else { seed % 12 }
        idx = (patrol_step + phase) % len
        match List.get(path, idx) {
            Ok(p) => At(p)
            Err(_) => None
        }
    }
}

heron_at : Model -> FoundPos
heron_at = |m| patrol_pos(stage_def(m.stage).heron, m.steps, m.seed, m.legacy)

pike_at : Model -> FoundPos
pike_at = |m| patrol_pos(stage_def(m.stage).pike, m.steps, m.seed, m.legacy)

over : Model -> Bool
over = |m| m.outcome != outcome_playing

# Each extra lap brings nightfall 4 steps sooner (capped at 20) on top of
# the seed shift that re-phases the predator patrols; each mercy level
# after a loss pushes nightfall 8 steps later (loss eases, win escalates).
step_limit : Model, StageDef -> U64
step_limit = |m, sd| {
    cut = if m.lap >= 5 { 20 } else { m.lap * 4 }
    base = if sd.max_steps >= cut { sd.max_steps - cut } else { 0 }
    base + m.mercy * 8
}

# S-F grade. S/A demand a clean win: no mercy easing, few/no undos, par-ish
# pace (118 = sum of stage pars, per lap). A loss grades D/E/F by depth.
grade : Model -> Str
grade = |m|
    if m.outcome == outcome_won {
        pace = 118 * (m.lap + 1)
        if m.mercy == 0 and m.undos == 0 and m.lives >= 3 and m.total_steps <= pace {
            "S"
        } else if m.mercy == 0 and m.undos <= 3 and m.lives >= 2 and m.total_steps <= pace + 40 * (m.lap + 1) {
            "A"
        } else if m.lives >= 2 {
            "B"
        } else {
            "C"
        }
    } else if m.outcome == outcome_lost {
        if m.stage >= 2 { "D" } else if m.stage == 1 { "E" } else { "F" }
    } else {
        "-"
    }

# --- Initialization ---

spawn_stage : U64, U64, U64, U64, U64, U64, U64, Str, Str -> Model
spawn_stage = |seed, stage, lives, score, best, start_best, total_steps, status, tape| {
    sd = stage_def(stage)
    {
        seed: seed,
        base_seed: seed,
        lap: 0,
        stage: stage,
        x: sd.spawn.x,
        y: sd.spawn.y,
        air: max_air,
        lives: lives,
        steps: 0,
        total_steps: total_steps,
        braced: Bool.False,
        diving: Bool.False,
        score: score,
        best: best,
        start_best: start_best,
        combo: 0,
        combo_timer: 0,
        last_kind: kind_none,
        pearls_bit: 0,
        shells_bit: 0,
        berries_bit: 0,
        status: status,
        outcome: outcome_playing,
        tape: tape,
        mercy: 0,
        undos: 0,
        hints: 0,
        legacy: Bool.False,
        difficulty: "normal",
    }
}

init : U64 -> Model
init = |seed|
    spawn_stage(
        seed,
        0,
        max_lives,
        0,
        0,
        0,
        0,
        "Stage 1: Mossy Creek — gather 3 pearls *",
        "",
    )

# --- Core movement, hazards, combos, predators ---

# Pick first open non-rock, non-log tile clockwise around a whirlpool.
whirlpool_spin : StageDef, U64, U64 -> Pos
whirlpool_spin = |sd, x, y| {
    t_up = raw_tile(sd, x, RocNum.sub_floor(y, 1))
    t_rt = raw_tile(sd, x + 1, y)
    t_dn = raw_tile(sd, x, y + 1)
    t_lf = raw_tile(sd, RocNum.sub_floor(x, 1), y)
    if t_up != "#" and t_up != "=" {
        { x: x, y: RocNum.sub_floor(y, 1) }
    } else if t_rt != "#" and t_rt != "=" {
        { x: x + 1, y: y }
    } else if t_dn != "#" and t_dn != "=" {
        { x: x, y: y + 1 }
    } else if t_lf != "#" and t_lf != "=" {
        { x: RocNum.sub_floor(x, 1), y: y }
    } else {
        { x: x, y: y }
    }
}

apply_pickup : Model, U64, U64, U64 -> Model
apply_pickup = |m, kind, idx, base_pts| {
    new_combo = if m.combo_timer > 0 { RocNum.min_u64(m.combo + 1, max_combo) } else { 1 }
    diversity = if new_combo >= 2 and m.last_kind != kind_none and m.last_kind != kind { 50 } else { 0 }
    gained = base_pts * new_combo + diversity
    new_score = m.score + gained
    new_best = RocNum.max_u64(m.best, new_score)
    air_after = if kind == kind_berry { RocNum.min_u64(m.air + 2, max_air) } else { m.air }
    p_bit = if kind == kind_pearl { set_bit(m.pearls_bit, idx) } else { m.pearls_bit }
    s_bit = if kind == kind_shell { set_bit(m.shells_bit, idx) } else { m.shells_bit }
    b_bit = if kind == kind_berry { set_bit(m.berries_bit, idx) } else { m.berries_bit }
    label = if kind == kind_pearl {
        "Pearl!"
    } else if kind == kind_shell {
        "Shell!"
    } else {
        "Berry! +2 air"
    }
    div_note = if diversity > 0 { " chain+50" } else { "" }
    msg = "${label} x${new_combo.to_str()} +${gained.to_str()}${div_note}"
    {
        ..m,
        air: air_after,
        score: new_score,
        best: new_best,
        combo: new_combo,
        combo_timer: combo_window,
        last_kind: kind,
        pearls_bit: p_bit,
        shells_bit: s_bit,
        berries_bit: b_bit,
        status: msg,
    }
}

collect_at : Model -> Model
collect_at = |m| {
    sd = stage_def(m.stage)
    match find_item_idx(sd.pearls, m.x, m.y) {
        Found(idx) if !has_bit(m.pearls_bit, idx) => apply_pickup(m, kind_pearl, idx, 200)
        _ =>
            match find_item_idx(sd.shells, m.x, m.y) {
                Found(idx) if !has_bit(m.shells_bit, idx) => apply_pickup(m, kind_shell, idx, 100)
                _ =>
                    match find_item_idx(sd.berries, m.x, m.y) {
                        Found(idx) if !has_bit(m.berries_bit, idx) => apply_pickup(m, kind_berry, idx, 75)
                        _ => m
                    }
            }
    }
}

lose_life : Model, Str -> Model
lose_life = |m, reason| {
    sd = stage_def(m.stage)
    rem = RocNum.sub_floor(m.lives, 1)
    if rem == 0 {
        {
            ..m,
            lives: 0,
            combo: 0,
            combo_timer: 0,
            braced: Bool.False,
            diving: Bool.False,
            outcome: outcome_lost,
            status: "${reason} Game over — next to retry, undo takes it back",
        }
    } else {
        {
            ..m,
            lives: rem,
            x: sd.spawn.x,
            y: sd.spawn.y,
            air: max_air,
            braced: Bool.False,
            diving: Bool.False,
            combo: 0,
            combo_timer: 0,
            last_kind: kind_none,
            status: "${reason} -1 life! Back at bank",
        }
    }
}

check_predators : Model -> Model
check_predators = |m| {
    ground = raw_tile(stage_def(m.stage), m.x, m.y)
    in_kelp = ground == "K"
    on_dry = dry(ground)
    hit_heron =
        if in_kelp or on_dry or m.diving {
            Bool.False
        } else {
            match heron_at(m) {
                At(hp) => hp.x == m.x and hp.y == m.y
                None => Bool.False
            }
        }
    hit_pike =
        if in_kelp or on_dry {
            Bool.False
        } else {
            match pike_at(m) {
                At(pp) => pp.x == m.x and pp.y == m.y
                None => Bool.False
            }
        }
    if hit_heron {
        lose_life(m, "Heron swooped!")
    } else if hit_pike {
        lose_life(m, "Pike snapped!")
    } else {
        m
    }
}

check_stage_clear : Model -> Model
check_stage_clear = |m| {
    sd = stage_def(m.stage)
    if m.x == sd.den.x and m.y == sd.den.y and all_pearls(m) {
        par_bonus = if m.steps <= sd.par { 150 + (sd.par - m.steps) * 10 } else { 0 }
        air_bonus = m.air * 15
        stage_bonus = 100 + air_bonus + par_bonus
        next_idx = m.stage + 1
        if next_idx >= stage_count {
            life_bonus = m.lives * 100
            final_score = m.score + stage_bonus + life_bonus
            final_best = RocNum.max_u64(m.best, final_score)
            par_note = if par_bonus > 0 { " (PAR!)" } else { "" }
            {
                ..m,
                score: final_score,
                best: final_best,
                outcome: outcome_won,
                status: "Victory! All 3 rivers cleared! +${(stage_bonus + life_bonus).to_str()}${par_note} — next: harder lap",
            }
        } else {
            new_score = m.score + stage_bonus
            new_best = RocNum.max_u64(m.best, new_score)
            next_sd = stage_def(next_idx)
            par_note = if par_bonus > 0 { " PAR+" } else { "" }
            {
                ..spawn_stage(
                    m.seed,
                    next_idx,
                    m.lives,
                    new_score,
                    new_best,
                    m.start_best,
                    m.total_steps,
                    "Stage ${(next_idx + 1).to_str()}: ${next_sd.name}! +${stage_bonus.to_str()}${par_note}",
                    m.tape,
                ),
                base_seed: m.base_seed,
                lap: m.lap,
                mercy: m.mercy,
                undos: m.undos,
                legacy: m.legacy,
            }
        }
    } else {
        m
    }
}

swim : Model, Str -> Model
swim = |m, key| {
    sd = stage_def(m.stage)
    nx = if key == "a" { RocNum.sub_floor(m.x, 1) } else if key == "d" { m.x + 1 } else { m.x }
    ny = if key == "w" { RocNum.sub_floor(m.y, 1) } else if key == "s" { m.y + 1 } else { m.y }
    entered = raw_tile(sd, nx, ny)
    blocked_rock = entered == "#"
    blocked_log = entered == "=" and !m.diving
    if blocked_rock or blocked_log {
        error_model(m, Bool.False)
    } else {
        # Current pushes once per stroke unless braced or blocked by wall/surface log.
        px = if entered == ">" { nx + 1 } else if entered == "<" { RocNum.sub_floor(nx, 1) } else { nx }
        py = if entered == "^" { RocNum.sub_floor(ny, 1) } else if entered == "v" { ny + 1 } else { ny }
        push_tile = raw_tile(sd, px, py)
        push_ok = !m.braced and push_tile != "#" and (push_tile != "=" or m.diving)
        cx = if push_ok { px } else { nx }
        cy = if push_ok { py } else { ny }
        after_curr = raw_tile(sd, cx, cy)

        # Whirlpool spins surface unbraced otter 1 tile clockwise around vortex.
        is_whirl = after_curr == "%"
        spun = is_whirl and !m.braced and !m.diving
        final_pos = if spun { whirlpool_spin(sd, cx, cy) } else { { x: cx, y: cy } }
        fx = final_pos.x
        fy = final_pos.y
        ground = raw_tile(sd, fx, fy)

        # Breath cost: 1 surface, 2 diving, +1 bracing current/whirl, +1 diving whirl, +2 surface whirl.
        base_cost = if m.diving { 2 } else { 1 }
        brace_cost = if m.braced and (is_current(entered) or is_whirl) { 1 } else { 0 }
        whirl_cost = if spun { 2 } else if is_whirl and m.diving { 1 } else { 0 }
        total_cost = base_cost + brace_cost + whirl_cost

        now_dry = dry(ground)
        new_air = if now_dry { max_air } else { RocNum.sub_floor(m.air, total_cost) }
        new_diving = if now_dry { Bool.False } else { m.diving }
        new_timer = RocNum.sub_floor(m.combo_timer, 1)
        new_combo = if new_timer == 0 { 0 } else { m.combo }
        new_last = if new_timer == 0 { kind_none } else { m.last_kind }
        new_steps = m.steps + 1
        new_total = m.total_steps + 1
        default_msg = if spun {
            "Whirlpool spun you! -${total_cost.to_str()} air"
        } else if is_whirl and m.braced {
            "Braced through whirlpool!"
        } else if ground == "K" {
            "Hidden in kelp K"
        } else if ground == "=" {
            "Slipping under log ="
        } else if now_dry and ground == "H" and !all_pearls(m) {
            "Need all 3 pearls * to clear den"
        } else if now_dry {
            "Rested on bank — air full"
        } else if new_air <= 2 and new_air > 0 {
            "Low air! Find bank . or berry b"
        } else {
            ""
        }

        moved = {
            ..m,
            x: fx,
            y: fy,
            air: new_air,
            steps: new_steps,
            total_steps: new_total,
            braced: Bool.False,
            diving: new_diving,
            combo: new_combo,
            combo_timer: new_timer,
            last_kind: new_last,
            status: default_msg,
            tape: "${m.tape}${key}",
        }

        if moved.air == 0 {
            drowned = lose_life(moved, "Out of air!")
            if drowned.outcome == outcome_playing and drowned.steps >= step_limit(m, sd) {
                { ..drowned, outcome: outcome_lost, status: "Nightfall! next to retry, undo takes it back" }
            } else {
                drowned
            }
        } else {
            picked = collect_at(moved)
            pred_checked = check_predators(picked)
            if pred_checked.outcome != outcome_playing {
                pred_checked
            } else {
                cleared = check_stage_clear(pred_checked)
                if cleared.outcome == outcome_playing and cleared.stage == m.stage and cleared.steps >= step_limit(m, sd) {
                    { ..cleared, outcome: outcome_lost, status: "Nightfall! next to retry, undo takes it back" }
                } else {
                    cleared
                }
            }
        }
    }
}

toggle_dive : Model -> Model
toggle_dive = |m| {
    ground = raw_tile(stage_def(m.stage), m.x, m.y)
    if dry(ground) or ground == "=" {
        # Cannot dive on dry ground, nor surface underneath a log jam.
        error_model(m, Bool.False)
    } else {
        now_div = !m.diving
        msg = if now_div { "Diving! Dodges Heron & slips under =" } else { "Surfaced! 1 air per stroke" }
        { ..m, diving: now_div, status: msg, tape: "${m.tape}z" }
    }
}

# Every input spelling — WASD, arrow glyphs, plain words, button labels —
# canonicalises to one tape key, so the tape (and snapshot replay) only ever
# holds w/a/s/d/x/z plus . (wait), h (hint), n (next), u (undo), and error markers
# ! (unknown) / e (inapplicable). Reset clears the tape. Unknown or
# inapplicable input is a loud ERROR: status only, zero game change.
canonical : Str -> Str
canonical = |key|
    if List.contains(["w", "W", "up", "Up", "UP", "ArrowUp", "^", "[^]"], key) {
        "w"
    } else if List.contains(["s", "S", "down", "Down", "DOWN", "ArrowDown", "v", "V", "[v]"], key) {
        "s"
    } else if List.contains(["a", "A", "left", "Left", "LEFT", "ArrowLeft", "<", "[<]"], key) {
        "a"
    } else if List.contains(["d", "D", "right", "Right", "RIGHT", "ArrowRight", ">", "[>]"], key) {
        "d"
    } else if List.contains(["x", "X", "brace", "Brace", "BRACE", "[Brace]"], key) {
        "x"
    } else if List.contains(["z", "Z", "dive", "Dive", "DIVE", "surface", "Surface", "[Dive]"], key) {
        "z"
    } else if List.contains([".", "wait", "Wait", "WAIT", "[Wait]"], key) {
        "."
    } else if List.contains(["h", "H", "hint", "Hint", "HINT", "[Hint]"], key) {
        "h"
    } else if List.contains(["u", "U", "undo", "Undo", "UNDO", "[Undo]"], key) {
        "u"
    } else if List.contains(["n", "N", "next", "Next", "NEXT", "[Next]", "retry", "Retry", "lap"], key) {
        "n"
    } else if List.contains(["reset", "Reset", "RESET", "[Reset]", "restart", "Restart"], key) {
        "reset"
    } else {
        ""
    }

HintTarget : { pos : Pos, dist : U64, found : Bool }

# Nearest uncollected pearl by Manhattan distance; ties keep list order,
# so the hint is deterministic for a given state.
nearest_pearl : Model -> HintTarget
nearest_pearl = |m| {
    sd = stage_def(m.stage)
    res = List.fold(sd.pearls, { idx: 0, pos: sd.den, dist: 0, found: Bool.False }, |st, p| {
        dist = manhattan(m.x, m.y, p.x, p.y)
        take = !has_bit(m.pearls_bit, st.idx) and (!st.found or dist < st.dist)
        {
            idx: st.idx + 1,
            pos: if take { p } else { st.pos },
            dist: if take { dist } else { st.dist },
            found: st.found or take,
        }
    })
    { pos: res.pos, dist: res.dist, found: res.found }
}

# Hint: names the nearest uncollected pearl (or the den once all pearls
# are gathered), its distance, and the first heading toward it. It costs
# 25 score (floored at 0) and is capped at 3 per stage, so it is not a
# free oracle; legacy GO2 replays keep the old free hint bit-exactly.
# Taped as "h" so snapshot replay and undo reproduce it exactly.
do_hint : Model -> Model
do_hint = |m| {
    sd = stage_def(m.stage)
    near = nearest_pearl(m)
    target = if near.found { near.pos } else { sd.den }
    dist = manhattan(m.x, m.y, target.x, target.y)
    label = if near.found { "pearl *" } else { "den H" }
    east = RocNum.sub_floor(target.x, m.x)
    west = RocNum.sub_floor(m.x, target.x)
    south = RocNum.sub_floor(target.y, m.y)
    north = RocNum.sub_floor(m.y, target.y)
    horiz = if east > 0 { "right" } else if west > 0 { "left" } else { "" }
    vert = if south > 0 { "down" } else if north > 0 { "up" } else { "" }
    heading =
        if dist == 0 { "you are here" }
        else if east + west >= south + north and horiz != "" { horiz }
        else { vert }
    cost = if m.legacy { 0 } else { RocNum.min_u64(25, m.score) }
    cost_note = if m.legacy { "" } else { " (${cost.to_str()} pts paid, no debt, ${(3 - RocNum.min_u64(m.hints + 1, 3)).to_str()} left)" }
    msg = "Hint: nearest ${label} at (${target.x.to_str()},${target.y.to_str()}), ${dist.to_str()} tiles — head ${heading}${cost_note}"
    { ..m, score: m.score - cost, hints: m.hints + 1, status: msg, tape: "${m.tape}h" }
}

# Next is the way out of a terminal state. After a win it starts a new lap:
# seed +1 re-phases the patrols, nightfall comes sooner (step_limit), lives
# refill, and score/best/total steps carry over. After a loss it retries
# the run from Stage 1 at the base seed with score reset, best kept, and
# mercy easing (+1 life and +8 nightfall steps per loss, capped at 2;
# legacy GO2 replays retry exactly as before).
# Either way "n" is taped, so replay reproduces it and undo can take it back.
do_next : Model -> Model
do_next = |m|
    if m.outcome == outcome_won {
        {
            ..spawn_stage(
                m.seed + 1,
                0,
                max_lives,
                m.score,
                m.best,
                m.start_best,
                m.total_steps,
                "Lap ${(m.lap + 2).to_str()}: Mossy Creek — score carried, patrols shifted, nightfall sooner",
                "${m.tape}n",
            ),
            base_seed: m.base_seed,
            lap: m.lap + 1,
            undos: m.undos,
            legacy: m.legacy,
        }
    } else {
        mercy = if m.legacy { 0 } else { RocNum.min_u64(m.mercy + 1, 2) }
        {
            ..spawn_stage(
                m.base_seed,
                0,
                max_lives + mercy,
                0,
                RocNum.max_u64(m.best, m.score),
                m.start_best,
                0,
                "Retry eased (mercy ${mercy.to_str()}): Stage 1 Mossy Creek, +${mercy.to_str()} life, nightfall later",
                "${m.tape}n",
            ),
            base_seed: m.base_seed,
            lap: 0,
            mercy: mercy,
            undos: m.undos,
            legacy: m.legacy,
        }
    }

# Loud error, zero game change: only status and an error marker on the
# tape change, so snapshot replay reproduces the exact error state.
# "!" = unknown command, "e" = known but inapplicable here.
error_model : Model, Bool -> Model
error_model = |m, unknown|
    if unknown {
        { ..m, status: "ERROR: unknown command — use the Buttons row (no change)", tape: "${m.tape}!" }
    } else {
        { ..m, status: "ERROR: that command does nothing here — use Buttons (no change)", tape: "${m.tape}e" }
    }

# Effective action stack of a tape: u pops, error markers never push.
effective_stack : Str -> List(U8)
effective_stack = |tape|
    List.fold(Str.to_utf8(tape), [], |stack, b|
        if b == 117 {
            List.take_first(stack, RocNum.sub_floor(List.len(stack), 1))
        } else if b == 33 or b == 101 {
            stack
        } else {
            List.append(stack, b)
        }
    )

# Undo takes back the last effective action (stroke, brace, dive, hint,
# or next) by replaying the effective stack without it from the run's
# base. It is taped as "u" and costs an escalating cumulative penalty
# (25 * undos*(undos+1)/2 total), capped at 20 undos, so trial-and-error
# brute force cannot farm a clean score/grade. Works after win/loss;
# nothing to undo (or budget spent) is a loud ERROR, zero change.
do_undo : Model -> Model
do_undo = |m| {
    stack = effective_stack(m.tape)
    if List.is_empty(stack) or m.undos >= 20 {
        error_model(m, Bool.False)
    } else {
        base = {
            ..spawn_stage(
                m.base_seed,
                0,
                max_lives,
                0,
                m.start_best,
                m.start_best,
                0,
                "Stage 1: Mossy Creek — gather 3 pearls *",
                "",
            ),
            legacy: m.legacy,
        }
        replayed = replay_tape(base, List.take_first(stack, List.len(stack) - 1))
        new_undos = m.undos + 1
        penalty = 25 * new_undos * (new_undos + 1) // 2
        {
            ..replayed,
            score: RocNum.sub_floor(replayed.score, penalty),
            best: RocNum.max_u64(m.best, replayed.best),
            undos: new_undos,
            status: "Undo (${RocNum.min_u64(replayed.score, penalty).to_str()} pts off restored score, ${penalty.to_str()} cap, no debt, ${(20 - new_undos).to_str()} left)",
            tape: "${m.tape}u",
        }
    }
}

# One canonical tape key. Inapplicable keys are a loud ERROR (zero game
# change); every effective key is taped, keeping snapshot validation strict.
step : Model, Str -> Model
step = |m, key|
    if key == "!" {
        error_model(m, Bool.True)
    } else if key == "e" {
        error_model(m, Bool.False)
    } else if key == "u" {
        do_undo(m)
    } else if key == "n" and over(m) {
        do_next(m)
    } else if over(m) {
        error_model(m, Bool.False)
    } else if key == "x" and !m.braced {
        { ..m, braced: Bool.True, status: "Braced for next stroke (+1 air vs current/%)", tape: "${m.tape}x" }
    } else if key == "x" {
        error_model(m, Bool.False)
    } else if key == "z" {
        toggle_dive(m)
    } else if key == "h" and (m.legacy or m.hints < 3) {
        do_hint(m)
    } else if key == "h" {
        error_model(m, Bool.False)
    } else if key == "w" or key == "a" or key == "s" or key == "d" or key == "." {
        # "." waits in place: a stroke that spends air and advances patrols.
        swim(m, key)
    } else {
        error_model(m, Bool.True)
    }

replay_tape : Model, List(U8) -> Model
replay_tape = |base, tape_bytes|
    List.fold(tape_bytes, base, |prior, b| step(prior, letter(b)))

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
id_cohort_base_update = |m, _pid, key| {
    tok = canonical(key)
    if tok == "reset" {
        keep_best = RocNum.max_u64(m.best, m.score)
        spawn_stage(
            m.base_seed,
            0,
            max_lives,
            0,
            keep_best,
            keep_best,
            0,
            "Stage 1: Mossy Creek — gather 3 pearls *",
            "",
        )
    } else if tok == "" {
        error_model(m, Bool.True)
    } else {
        step(m, tok)
    }
}

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |prior, b| update(prior, 1, letter(b)))

# --- View, Layout, Records, Wants ---

# Warn when a predator's next patrol tile is the otter's tile (it strikes
# there on the next stroke), else when it is already adjacent.
warn_predator : Model, List(Pos), Str, Str -> Str
warn_predator = |m, path, name, escape| {
    cur = patrol_pos(path, m.steps, m.seed, m.legacy)
    nxt = patrol_pos(path, m.steps + 1, m.seed, m.legacy)
    strikes = match nxt {
        At(p) => p.x == m.x and p.y == m.y
        None => Bool.False
    }
    adjacent = match cur {
        At(p) => manhattan(m.x, m.y, p.x, p.y) == 1
        None => Bool.False
    }
    if strikes {
        "DANGER: ${name} strikes this tile next step — ${escape}"
    } else if adjacent {
        "DANGER: ${name} adjacent — ${escape}"
    } else {
        ""
    }
}

# Persistent warning/prompt line: low air in the water, a predator threat
# the otter is actually exposed to (kelp and dry bank shelter from both;
# diving shelters only from the heron), or the way out of a terminal state.
danger_line : Model -> Str
danger_line = |m|
    if over(m) {
        if m.outcome == outcome_won {
            "GOAL reached! Type next for a harder lap, undo, or reset"
        } else {
            "DANGER: run over — type next to retry eased, undo, or reset"
        }
    } else {
        sd = stage_def(m.stage)
        ground = raw_tile(sd, m.x, m.y)
        sheltered = ground == "K" or dry(ground)
        low =
            if m.air <= 2 and !dry(ground) {
                "DANGER: low air ${m.air.to_str()}/${max_air.to_str()} — reach bank . or berry b"
            } else {
                ""
            }
        heron_w =
            if sheltered or m.diving {
                ""
            } else {
                warn_predator(m, sd.heron, "heron G", "dive Z or hide in kelp K")
            }
        pike_w =
            if sheltered {
                ""
            } else {
                warn_predator(m, sd.pike, "pike P", "kelp K or bank . (dive will not help)")
            }
        Str.join_with(List.keep_if([low, heron_w, pike_w], |s| s != ""), "\n")
    }

cell_glyph : Model, U64, U64 -> Str
cell_glyph = |m, x, y| {
    sd = stage_def(m.stage)
    if x == m.x and y == m.y {
        if m.outcome == outcome_lost {
            "X"
        } else if raw_tile(sd, x, y) == "K" {
            "C"
        } else if m.diving {
            "D"
        } else if dry(raw_tile(sd, x, y)) {
            "O"
        } else {
            "@"
        }
    } else {
        is_heron = match heron_at(m) {
            At(hp) => hp.x == x and hp.y == y
            None => Bool.False
        }
        is_pike = match pike_at(m) {
            At(pp) => pp.x == x and pp.y == y
            None => Bool.False
        }
        if is_heron {
            "G"
        } else if is_pike {
            "P"
        } else {
            tile_char(m, x, y)
        }
    }
}

# State-aware Buttons row: only commands that do something right now,
# spelled exactly as accepted (deck / text box / terminal all drive these).
can_swim : Model, Str -> Bool
can_swim = |m, key| {
    sd = stage_def(m.stage)
    nx = if key == "a" { RocNum.sub_floor(m.x, 1) } else if key == "d" { m.x + 1 } else { m.x }
    ny = if key == "w" { RocNum.sub_floor(m.y, 1) } else if key == "s" { m.y + 1 } else { m.y }
    entered = raw_tile(sd, nx, ny)
    entered != "#" and (entered != "=" or m.diving)
}

button_list : Model -> List(Str)
button_list = |m| {
    undo_btn = if List.is_empty(effective_stack(m.tape)) or m.undos >= 20 { [] } else { ["undo"] }
    if over(m) {
        List.concat(List.concat(["next"], undo_btn), ["reset"])
    } else {
        ground = raw_tile(stage_def(m.stage), m.x, m.y)
        moves = List.concat(
            List.concat(
                if can_swim(m, "w") { ["up"] } else { [] },
                if can_swim(m, "a") { ["left"] } else { [] },
            ),
            List.concat(
                if can_swim(m, "s") { ["down"] } else { [] },
                if can_swim(m, "d") { ["right"] } else { [] },
            ),
        )
        brace_btn = if m.braced { [] } else { ["brace"] }
        dive_btn = if dry(ground) or ground == "=" { [] } else if m.diving { ["surface"] } else { ["dive"] }
        hint_btn = if m.legacy or m.hints < 3 { ["hint", "wait"] } else { ["wait"] }
        List.concat(List.concat(List.concat(List.concat(moves, brace_btn), dive_btn), hint_btn), List.concat(undo_btn, ["reset"]))
    }
}

view : Model -> Str
view = |m| {
    sd = stage_def(m.stage)
    grid = List.map_with_index(sd.rows, |row, y| {
        cells = List.map_with_index(Str.to_utf8(row), |_b, x| cell_glyph(m, x, y))
        Str.join_with(cells, " ")
    })
    board = Str.join_with(grid, "\n")
    mode_tag =
        if m.diving and m.braced { " [DIVE+BRACE]" }
        else if m.diving { " [DIVE]" }
        else if m.braced { " [BRACED]" }
        else { "" }
    combo_txt =
        if m.combo > 0 { "x${m.combo.to_str()}(${m.combo_timer.to_str()}t)" } else { "x0" }
    left = RocNum.sub_floor(step_limit(m, sd), m.steps)
    line1 = "GLIMMER OTTER  [${(m.stage + 1).to_str()}/${stage_count.to_str()}] ${sd.name}  Seed ${m.seed.to_str()}${mode_tag}"
    line2 = "♥${m.lives.to_str()}/${(max_lives + m.mercy).to_str()}  Air ${m.air.to_str()}/${max_air.to_str()}  Pearls ${pearls_got(m).to_str()}/${pearl_total(m).to_str()}  Combo ${combo_txt}"
    line3 = "Score ${m.score.to_str()}  Best ${m.best.to_str()}  Par ${sd.par.to_str()}  Left ${left.to_str()}  Lap ${(m.lap + 1).to_str()}  Grade ${grade(m)}"
    over_label = if m.outcome == outcome_won { "all rivers cleared" } else { "run lost" }
    goal = if over(m) {
        "GOAL: ${over_label} — grade ${grade(m)}, next/undo/reset"
    } else if all_pearls(m) {
        "GOAL: reach den H before nightfall (Left ${left.to_str()})"
    } else {
        "GOAL: gather ${(pearl_total(m) - pearls_got(m)).to_str()} more pearl(s) *, then den H"
    }
    msg = if m.status != "" { m.status }
        else if all_pearls(m) { "All pearls gathered! Head to den H" }
        else { "Collect 3 pearls * and reach den H" }
    danger = danger_line(m)
    danger_txt = if danger == "" { "" } else { "${danger}\n" }
    buttons = "Buttons: ${Str.join_with(button_list(m), " ")}"
    controls = "Type a Buttons command exactly (WASD/arrows also work); junk = ERROR"
    legend1 = "Legend: O/@/D/C otter *=pearl s=shell b=berry .=bank ~=water K=kelp"
    legend2 = "        ><^v current ==log(dive) %=whirlpool G=heron P=pike H=den"
    "${line1}\n${line2}\n${line3}\n${goal}\n${board}\n${msg}\n${danger_txt}${buttons}\n${controls}\n${legend1}\n${legend2}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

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
    outcome_str =
        if m.outcome == outcome_won { "won" }
        else if m.outcome == outcome_lost { "lost" }
        else { "in_progress" }
    p_got = pearls_got(m).to_str()
    p_tot = pearl_total(m).to_str()
    st = (m.stage + 1).to_str()
    "{\"stage\":${st},\"pearls\":${p_got},\"air\":${m.air.to_str()},\"lives\":${m.lives.to_str()},\"combo\":${m.combo.to_str()},\"score\":${m.score.to_str()},\"best\":${m.best.to_str()},\"steps\":${m.total_steps.to_str()},\"lap\":${(m.lap + 1).to_str()},\"grade\":\"${grade(m)}\",\"mercy\":${m.mercy.to_str()},\"undos\":${m.undos.to_str()},\"app_result\":{\"app_id\":\"glimmer-otter\",\"result_kind\":\"completion\",\"players\":[\"otter\"],\"score\":${m.score.to_str()},\"outcome\":\"${outcome_str}\",\"summary\":\"Stage ${st}/${stage_count.to_str()}, ${p_got}/${p_tot} pearls, score ${m.score.to_str()}\"}}"
}

# --- Canonical Snapshot & Restore ---
# New format: GO3:<base_seed>:<start_best>:<tape>:<checksum>, where the
# checksum covers everything before it, so editing start_best (or seed /
# tape) by hand no longer forges a save. The tape holds canonical keys
# (w/a/s/d/x/z, . wait, h hint, n next, u undo, !/e error markers) and restore
# validates by full replay. Legacy GO2:<seed>:<best>:<tape> saves still
# restore bit-exactly under the old rules (free hint, 4 patrol phases,
# un-eased retry) and re-snapshot as GO2; reset starts a fresh GO3 run.

checksum_bytes : List(U8) -> U64
checksum_bytes = |bytes|
    List.fold(bytes, 7, |acc, b| (acc * 131 + b.to_u64()) % 1000003)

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
    if m.legacy {
        "GO2:${m.base_seed.to_str()}:${m.start_best.to_str()}:${m.tape}"
    } else {
        prefix = "GO3:${m.base_seed.to_str()}:${m.start_best.to_str()}:${m.tape}"
        "${prefix}:${checksum_bytes(Str.to_utf8(prefix)).to_str()}"
    }

ParsedU64 : [Parsed(U64), BadNum]

parse_u64_bytes : List(U8) -> ParsedU64
parse_u64_bytes = |bytes| {
    if List.is_empty(bytes) {
        BadNum
    } else {
        List.fold(bytes, Parsed(0), |acc, b|
            match acc {
                BadNum => BadNum
                Parsed(n) =>
                    if b >= 48 and b <= 57 {
                        # Room for a clock-sized seed, and still no overflow.
                        if n > 1000000000000000000 { BadNum }
                        else { Parsed(n * 10 + (b - 48).to_u64()) }
                    } else {
                        BadNum
                    }
            }
        )
    }
}

find_colon : List(U8), U64 -> FoundIdx
find_colon = |bytes, start| {
    res = List.fold(bytes, { idx: 0, found: Missing }, |st, b| {
        next = match st.found {
            Found(_) => st.found
            Missing => if st.idx >= start and b == 58 { Found(st.idx) } else { Missing }
        }
        { idx: st.idx + 1, found: next }
    })
    res.found
}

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
    # Every stroke is in the save, so leave room for a long evening's play.
    if len < 7 or len > 20000 {
        init(0)
    } else {
        header = List.take_first(bytes, 4)
        is_legacy = header == Str.to_utf8("GO2:")
        is_new = header == Str.to_utf8("GO3:")
        if !is_legacy and !is_new {
            init(0)
        } else {
            match find_colon(bytes, 4) {
                Missing => init(0)
                Found(c1) =>
                    match find_colon(bytes, c1 + 1) {
                        Missing => init(0)
                        Found(c2) => {
                            seed_bytes = List.sublist(bytes, { start: 4, len: c1 - 4 })
                            best_bytes = List.sublist(bytes, { start: c1 + 1, len: c2 - c1 - 1 })
                            # GO3 tape ends at the checksum colon; GO2 tape is the rest.
                            tape_end = if is_legacy {
                                len
                            } else {
                                match find_colon(bytes, c2 + 1) {
                                    Found(c3) => c3
                                    Missing => 0
                                }
                            }
                            check_ok = if is_legacy {
                                Bool.True
                            } else if tape_end == 0 {
                                Bool.False
                            } else {
                                match parse_u64_bytes(List.drop_first(bytes, tape_end + 1)) {
                                    Parsed(check) => check == checksum_bytes(List.take_first(bytes, tape_end))
                                    BadNum => Bool.False
                                }
                            }
                            tape_bytes = List.sublist(bytes, { start: c2 + 1, len: RocNum.sub_floor(tape_end, c2 + 1) })
                            match (parse_u64_bytes(seed_bytes), parse_u64_bytes(best_bytes)) {
                                (Parsed(seed), Parsed(s_best)) if check_ok => {
                                    start = {
                                        ..spawn_stage(
                                            seed,
                                            0,
                                            max_lives,
                                            0,
                                            s_best,
                                            s_best,
                                            0,
                                            "Stage 1: Mossy Creek — gather 3 pearls *",
                                            "",
                                        ),
                                        legacy: is_legacy,
                                    }
                                    replayed = replay_tape(start, tape_bytes)
                                    if snapshot(replayed) == text { replayed } else { init(0) }
                                }
                                _ => init(0)
                            }
                        }
                    }
            }
        }
    }
}

# --- Tests ---

# Verified full 3-stage seed-0 playthrough (also serves as regression oracle).
# Stage 0 (Mossy Creek): spawn (1,6), pearls (5,7), (5,2), (11,1), den (14,1).
s0_south : Model
s0_south = play(init(0), "dddsddw")

s0_mid : Model
s0_mid = play(s0_south, "dddwwaawwx")

s0_north : Model
s0_north = play(s0_mid, "aaadd")

# Duck under heron at (11,1) to grab pearl 3, surface, then dive under log at (13,1) to den (14,1)!
s0_pre_log : Model
s0_pre_log = play(s0_north, "ssdddwzwzdz")

s1_start : Model
s1_start = play(s0_pre_log, "dd")

# Stage 1 (Whirlpool Bend): spawn (1,5), pearls (5,2), (10,1), (10,9), den (13,1).
# Verified BFS-optimal 29-step clear from Stage 1 start (plus Stage 0 24-step clear):
s0_opt : Model
s0_opt = play(init(0), "dddswddaawwawaddddwdddzdd")

s1_opt : Model
s1_opt = play(s0_opt, "wwdddddssddsssdssdwwwawwdwzddd")

s2_opt : Model
s2_opt = play(s1_opt, "ssssddddwaaawwddddwddsdwddwwxsssaasxaawaawwaaxaadwzaaa")

# Test 1: Wall blocking is a loud ERROR, zero game change (status+marker only)
expect {
    blocked = play(init(0), "aw")
    blocked.x == 1 and blocked.y == 6 and blocked.steps == 0 and blocked.score == 0 and blocked.tape == "ee" and Str.contains(blocked.status, "ERROR") and restore(snapshot(blocked)) == blocked
}
# A browser starts the run with the clock as its seed, and a save keeps it.
expect {
    m = play(init(1766560007919), "dd")
    m.tape == "dd" and restore(snapshot(m)) == m
}
# So does a run of a thousand keys: diving and surfacing count too.
expect {
    long = play(init(0), "dd${Str.join_with(List.repeat("z", 1000), "")}")
    Str.count_utf8_bytes(long.tape) > 700 and restore(snapshot(long)) == long
}
expect {
    junk = play(init(0), "q")
    junk.x == 1 and junk.steps == 0 and junk.score == 0 and junk.tape == "!" and Str.contains(junk.status, "ERROR: unknown") and restore(snapshot(junk)) == junk
}
expect Str.contains(update(init(0), 1, "frobnicate").status, "ERROR: unknown")

# Test 2: Current pushes once per stroke; bracing resists current at +1 air cost
expect play(init(0), "ddd").x == 5 and play(init(0), "ddd").air == 5
expect play(init(0), "ddxd").x == 4 and play(init(0), "ddxd").air == 4
# Re-bracing is inapplicable: loud ERROR, zero game change (status + "e" marker only)
expect {
    braced_m = play(init(0), "ddx")
    rebraced = play(init(0), "ddxx")
    braced_m.braced and rebraced == { ..braced_m, status: rebraced.status, tape: "ddxe" } and Str.contains(rebraced.status, "ERROR") and restore(snapshot(rebraced)) == rebraced
}

# Test 3: Diving toggles underwater state, costs 2 air/stroke, cannot dive on dry ground
expect play(init(0), "z").diving == Bool.False
expect play(init(0), "ddz").diving == Bool.True
expect play(init(0), "ddzd").x == 5 and play(init(0), "ddzd").air == 4
expect play(init(0), "ddzz").diving == Bool.False

# Test 4: Dry bank refills air and automatically surfaces
expect play(init(0), "ddzd").diving == Bool.True
expect play(init(0), "ddzdsddw").air == 7 and play(init(0), "ddzdsddw").diving == Bool.False

# Test 5: Log jam blocks surface swimmer, allows diving otter, forbids surfacing under log
expect {
    at_door = spawn_stage(0, 0, 3, 0, 0, 0, 0, "", "")
    before_log = { ..at_door, x: 12, y: 1, air: 6, pearls_bit: 7 }
    blocked = update(before_log, 1, "d")
    dove = update(before_log, 1, "z")
    under = update(dove, 1, "d")
    surf_blocked = update(under, 1, "z")
    cleared = update(under, 1, "d")
    blocked.x == before_log.x and Str.contains(blocked.status, "ERROR") and under.x == 13 and under.air == 4 and surf_blocked.x == under.x and surf_blocked.diving and Str.contains(surf_blocked.status, "ERROR") and cleared.stage == 1
}

# Test 6: Whirlpool spins unbraced surface otter +2 air, brace holds position +1 air, dive avoids spin +1 air
expect {
    st1 = spawn_stage(0, 1, 3, 0, 0, 0, 0, "", "")
    at_w = { ..st1, x: 8, y: 6, air: 7 }
    unbraced = update(at_w, 1, "d")
    braced_m = play(at_w, "xd")
    dived_m = play(at_w, "zd")
    # (9,6) is whirlpool %. Clockwise spin from (9,6) picks (9,5) = '.' (dry bank refill!)
    unbraced.x == 9 and unbraced.y == 5 and unbraced.air == 7 and braced_m.x == 9 and braced_m.y == 6 and braced_m.air == 5 and dived_m.x == 9 and dived_m.y == 6 and dived_m.air == 4
}

# Test 7: Combo foraging chains multiply score, give type-diversity +50 bonus, cap at x5, berry restores +2 air
expect {
    m = init(0)
    # Grab shell (4,7) then pearl (5,7)
    after_shell = play(m, "ddsd")
    after_pearl = update(after_shell, 1, "d")
    # Shell: 100*1 = 100; Pearl: 200*2 + 50 diversity = 450 -> total 550
    after_shell.score == 100 and after_shell.combo == 1 and after_pearl.score == 550 and after_pearl.combo == 2 and after_pearl.best == 550
}
expect {
    st = spawn_stage(0, 0, 3, 0, 0, 0, 0, "", "")
    near_berry = { ..st, x: 11, y: 3, air: 3 }
    ate = update(near_berry, 1, "d")
    ate.air == 4 and ate.combo == 1 and ate.score == 75
}
# Combo caps at max_combo (5)
expect {
    base = spawn_stage(0, 0, 3, 500, 500, 0, 0, "", "")
    hot = { ..base, combo: 5, combo_timer: 5, last_kind: kind_shell }
    chained = apply_pickup(hot, kind_pearl, 0, 200)
    chained.combo == 5 and chained.score == 500 + 200 * 5 + 50
}
# Combo decays to 0 after combo_window (7) steps without pickup
expect {
    m = play(init(0), "ddsd")
    decayed = play(m, "aawswsd")
    m.combo == 1 and decayed.combo == 0 and decayed.combo_timer == 0
}

# Test 8: Out of air costs 1 life and respawns at bank; 0 lives triggers game over; nightfall triggers loss
expect {
    drowned = play(init(0), "dddswsws")
    drowned.lives == 2 and drowned.air == 7 and drowned.x == 1 and drowned.y == 6 and drowned.outcome == outcome_playing
}
expect {
    one_life = spawn_stage(0, 0, 1, 0, 0, 0, 0, "", "")
    dead = play(one_life, "dddswsws")
    dead.lives == 0 and dead.outcome == outcome_lost and update(dead, 1, "d").outcome == outcome_lost and Str.contains(update(dead, 1, "d").status, "ERROR")
}
expect {
    dusk = { ..init(0), steps: 71 }
    fallen = update(dusk, 1, "d")
    fallen.outcome == outcome_lost and Str.contains(fallen.status, "Nightfall")
}

# Test 9: Heron dodged by diving AND kelp; Pike dodged ONLY by kelp (bites diving otter!)
expect {
    st0 = spawn_stage(0, 0, 3, 0, 0, 0, 0, "", "")
    # At seed 0, step 0 heron is (7,1); after 1 step heron moves to (8,1).
    # Stepping exposed onto (8,1) gets hit by Heron.
    exposed = check_predators({ ..st0, x: 8, y: 1, steps: 1 })
    diving_safe = check_predators({ ..st0, x: 8, y: 1, steps: 1, diving: Bool.True })
    # Kelp tile at (7,1) at step 0 hides even when heron is at (7,1).
    kelp_safe = check_predators({ ..st0, x: 7, y: 1, steps: 0 })
    exposed.lives == 2 and diving_safe.lives == 3 and kelp_safe.lives == 3
}
expect {
    st1 = spawn_stage(0, 1, 3, 0, 0, 0, 0, "", "")
    # At seed 0, step 1 pike is at (6,9), which is kelp K! So kelp saves you.
    # At step 2 pike is at (7,9) which is water '~'. Diving does NOT save you from Pike!
    kelp_vs_pike = check_predators({ ..st1, x: 6, y: 9, steps: 1 })
    swim_vs_pike = check_predators({ ..st1, x: 7, y: 9, steps: 2 })
    dive_vs_pike = check_predators({ ..st1, x: 7, y: 9, steps: 2, diving: Bool.True })
    kelp_vs_pike.lives == 3 and swim_vs_pike.lives == 2 and dive_vs_pike.lives == 2
}

# Test 10: Seed shifts predator patrol phase deterministically
expect {
    h0 = heron_at(init(0))
    h1 = heron_at(init(1))
    h2 = heron_at(init(2))
    h0 != h1 and h1 != h2
}

# Test 11: Stage 0 -> Stage 1 -> Stage 2 -> Victory full verified run from init(0)
expect s0_south.air == 7 and pearls_got(s0_south) == 1
expect s0_mid.braced and Str.contains(play(s0_mid, "x").status, "ERROR") and play(s0_mid, "x").tape == "${s0_mid.tape}e"
expect pearls_got(s0_north) == 2 and s0_north.stage == 0 and s0_north.x == 8 and s0_north.y == 2
expect s1_start.stage == 1 and s1_start.lives == 3 and s1_start.steps == 0 and s1_start.air == 7 and s1_start.score > s0_pre_log.score
expect s0_opt.stage == 1 and s0_opt.total_steps == 24 and s0_opt.lives == 3
expect s1_opt.stage == 2 and s1_opt.total_steps == 53 and s1_opt.lives == 3 and s1_opt.score > s0_opt.score
expect s2_opt.outcome == outcome_won and s2_opt.total_steps == 103 and s2_opt.lives == 3 and s2_opt.score > s1_opt.score
expect update(s2_opt, 1, "d").outcome == outcome_won and Str.contains(update(s2_opt, 1, "d").status, "ERROR") and Str.contains(update(s2_opt, 1, "x").status, "ERROR")

# Test 12: Reset keeps best score while restarting stage 0 at same seed
expect {
    scored = play(init(2), "ddsd")
    restarted = update(scored, 1, "reset")
    restarted.stage == 0 and restarted.score == 0 and restarted.best == scored.score and restarted.seed == 2 and restarted.lives == 3 and restore(snapshot(restarted)) == restarted
}

# Test 13: Snapshot & restore round-trip invariants and invalid rejection
expect restore(snapshot(init(0))) == init(0)
expect restore(snapshot(s0_south)) == s0_south
expect restore(snapshot(s0_mid)) == s0_mid
expect restore(snapshot(s0_opt)) == s0_opt
expect restore(snapshot(s1_opt)) == s1_opt
expect restore(snapshot(s2_opt)) == s2_opt
expect restore(snapshot(s1_start)) == s1_start
expect restore(snapshot(play(init(3), "ddzd"))) == play(init(3), "ddzd")
expect restore("GO1aw") == init(0)
expect restore("GO2:0:0:aw") == init(0)
expect restore("GO2:bad:0:") == init(0)
expect restore("GO2:0:") == init(0)
expect restore("${snapshot(s2_opt)}d") == init(0)

# Test 14: View HUD, legend, par target, and records JSON
expect {
    hud = view(s0_mid)
    Str.contains(hud, "Mossy Creek") and Str.contains(hud, "Air ") and Str.contains(hud, "Combo ") and Str.contains(hud, "Best ") and Str.contains(hud, "Par ") and Str.contains(hud, "Legend:") and Str.contains(hud, "whirlpool")
}
expect {
    hud2 = view(s1_opt)
    Str.contains(hud2, "Rapids Gorge") and Str.contains(hud2, "[3/3]") and Str.contains(hud2, "Par 56")
}
expect {
    rec = records(s2_opt)
    Str.contains(rec, "\"app_id\":\"glimmer-otter\"") and Str.contains(rec, "\"stage\":3") and Str.contains(rec, "\"outcome\":\"won\"") and Str.contains(rec, "\"lives\":3") and Str.contains(rec, "\"best\":")
}

# Test 15: Arrows, plain words, and button labels canonicalise to tape keys
expect update(play(init(0), "dd"), 1, "right") == play(init(0), "ddd")
expect update(play(init(0), "dd"), 1, ">") == play(init(0), "ddd")
expect update(play(init(0), "dd"), 1, "left") == update(play(init(0), "dd"), 1, "a")
expect update(play(init(0), "dd"), 1, "<") == update(play(init(0), "dd"), 1, "a")
expect update(play(init(0), "dd"), 1, "down") == update(play(init(0), "dd"), 1, "s")
expect update(play(init(0), "dd"), 1, "v") == update(play(init(0), "dd"), 1, "s")
expect update(play(init(0), "dd"), 1, "up") == update(play(init(0), "dd"), 1, "w")
expect update(play(init(0), "dd"), 1, "^") == update(play(init(0), "dd"), 1, "w")
expect update(play(init(0), "dd"), 1, "Brace") == play(init(0), "ddx")
expect update(play(init(0), "dd"), 1, "Dive") == play(init(0), "ddz")
expect update(play(init(0), "dd"), 1, "hint") == update(play(init(0), "dd"), 1, "h")
expect update(play(init(0), "dd"), 1, "Reset") == update(play(init(0), "dd"), 1, "reset")
expect Str.contains(update(init(0), 1, "next").status, "ERROR") and update(init(0), 1, "next").steps == 0

# Test 16: Hint costs 25, is capped at 3/stage, deterministic, real target
expect {
    hinted = update(init(0), 1, "hint")
    hinted.score == 0 and hinted.steps == 0 and hinted.tape == "h" and Str.contains(hinted.status, "(5,7)") and Str.contains(hinted.status, "right") and restore(snapshot(hinted)) == hinted
}
expect {
    den_hint = update({ ..init(0), pearls_bit: 7 }, 1, "hint")
    Str.contains(den_hint.status, "den H") and Str.contains(den_hint.status, "(14,1)")
}
expect update(init(0), 1, "hint") == update(init(0), 1, "hint")
expect {
    scored = play(init(0), "ddsd")
    hinted = update(scored, 1, "hint")
    scored.score == 100 and hinted.score == 75 and hinted.hints == 1 and restore(snapshot(hinted)) == hinted
}
expect {
    capped = play(init(0), "hhh")
    fourth = update(capped, 1, "hint")
    capped.hints == 3 and fourth.hints == 3 and Str.contains(fourth.status, "ERROR") and !Str.contains(view(capped), "hint")
}

expect {
    low = update({ ..init(0), score: 12 }, 1, "hint")
    low.score == 0 and Str.contains(low.status, "12 pts paid, no debt, 2 left")
}
expect {
    early = play(init(0), "dhu")
    early.score == 0 and early.hints == 0 and Str.contains(early.status, "0 pts off restored score, 25 cap, no debt, 19 left") and play(restore(snapshot(early)), "dsd").score == 100
}
expect {
    low = play(init(0), "ddsdhhh..uu")
    low.score == 0 and Str.contains(low.status, "25 pts off restored score, 75 cap, no debt, 18 left") and restore(snapshot(low)) == low
}

# Test 17: Undo is taped and penalised (25, escalating); redo nets a loss.
# Nothing to undo is a loud ERROR, zero game change.
expect {
    before = play(init(0), "ddsd")
    after = update(before, 1, "d")
    undone = update(after, 1, "undo")
    redo = update(undone, 1, "d")
    undone.x == before.x and undone.y == before.y and undone.score == 75 and undone.undos == 1 and undone.tape == "ddsddu" and redo.score == 525 and redo.score < after.score and restore(snapshot(redo)) == redo
}
expect {
    empty_undo = update(init(0), 1, "undo")
    empty_undo.steps == 0 and empty_undo.tape == "e" and Str.contains(empty_undo.status, "ERROR")
}
expect {
    undone_dive = update(play(init(0), "ddz"), 1, "undo")
    undone_dive.diving == Bool.False and undone_dive.tape == "ddzu" and restore(snapshot(undone_dive)) == undone_dive
}
expect {
    twice = update(update(play(init(0), "ddsd"), 1, "undo"), 1, "undo")
    twice.undos == 2 and twice.tape == "ddsduu" and restore(snapshot(twice)) == twice
}

# Test 18: Next after a win starts a harder lap; after a loss it retries.
# Both are taped, so snapshot replay reproduces them and undo takes them back.
expect {
    lap2 = update(s2_opt, 1, "next")
    lap2.stage == 0 and lap2.lap == 1 and lap2.score == s2_opt.score and lap2.lives == 3 and lap2.outcome == outcome_playing and lap2.seed == s2_opt.seed + 1 and restore(snapshot(lap2)) == lap2 and update(lap2, 1, "undo").outcome == outcome_won and update(lap2, 1, "undo").score == s2_opt.score - 25
}
expect {
    lap2 = update(s2_opt, 1, "Next")
    moved = play(lap2, "dd")
    step_limit(lap2, stage_def(0)) == 68 and heron_at(lap2) != heron_at(init(0)) and restore(snapshot(moved)) == moved
}
expect {
    dead = play(init(0), "dddswswsdddswswsdddswsws")
    retry = update(dead, 1, "next")
    dead.outcome == outcome_lost and retry.stage == 0 and retry.lives == 4 and retry.mercy == 1 and step_limit(retry, stage_def(0)) == 80 and retry.score == 0 and retry.best == dead.best and retry.outcome == outcome_playing and restore(snapshot(retry)) == retry and update(retry, 1, "undo").outcome == outcome_lost
}
expect {
    dead = play(init(0), "dddswswsdddswswsdddswsws")
    back = update(dead, 1, "undo")
    back.outcome == outcome_playing and back.tape == "dddswswsdddswswsdddswswsu" and restore(snapshot(back)) == back
}

# Test 19: Scripted plain-word play reaches a loss, identical to tape keys
# (scripted stage clears are covered by s0_opt/s1_opt/s2_opt above)
expect {
    words = ["right", "right", "right", "down", "up", "down", "up", "down"]
    once = List.fold(words, init(0), |m, word| update(m, 1, word))
    thrice = List.fold(List.repeat(words, 3), init(0), |m, seq| List.fold(seq, m, |prior, word| update(prior, 1, word)))
    once.lives == 2 and thrice.outcome == outcome_lost and thrice == play(init(0), "dddswswsdddswswsdddswsws")
}

# Test 20: Legacy GO2 snapshots restore unchanged; danger warnings; button row
# Bit-exact legacy: identical to a fresh run except legacy stays set, so it
# keeps the old rules (free hint, 4 patrol phases) and re-snapshots as GO2.
expect {
    restored = restore("GO2:0:0:ddsd")
    restored.legacy and restored == { ..play(init(0), "ddsd"), legacy: Bool.True } and restored.score == 100 and snapshot(restored) == "GO2:0:0:ddsd"
}
expect {
    legacy = restore("GO2:2:500:dd")
    legacy.seed == 2 and legacy.best == 500 and legacy.tape == "dd" and legacy.lap == 0
}
expect {
    low_air = { ..init(0), x: 3, y: 6, air: 2 }
    Str.contains(view(low_air), "DANGER: low air")
}
expect {
    heron_near = { ..init(0), x: 7, y: 2 }
    Str.contains(view(heron_near), "heron G adjacent")
}
expect {
    strike = { ..init(0), x: 8, y: 1 }
    Str.contains(view(strike), "heron G strikes this tile next step")
}
expect {
    kelp = { ..init(0), x: 7, y: 1 }
    !Str.contains(view(kelp), "DANGER")
}
expect {
    st1 = spawn_stage(0, 1, 3, 0, 0, 0, 0, "", "")
    pike_near = { ..st1, x: 5, y: 8 }
    Str.contains(view(pike_near), "pike P adjacent")
}
expect Str.contains(view(init(0)), "Buttons: down right brace hint wait reset")
expect Str.contains(view(init(0)), "GOAL: gather 3 more pearl(s) *, then den H")
expect Str.contains(view(s2_opt), "Buttons: next undo reset") and Str.contains(view(s2_opt), "Grade S")
expect !Str.contains(view(s0_mid), "brace") and Str.contains(view(play(init(0), "dd")), "dive")
expect List.all(button_list(init(0)), |btn| canonical(btn) != "")
expect List.all(button_list(s2_opt), |btn| canonical(btn) != "")
expect Str.contains(view(init(0)), "Score 0") and Str.contains(view(init(0)), "Lap 1")
expect List.all(Str.split_on(view(init(0)), "\n"), |line| Str.count_utf8_bytes(line) <= 78)
expect List.all(Str.split_on(view(s2_opt), "\n"), |line| Str.count_utf8_bytes(line) <= 78)
expect Str.contains(records(update(s2_opt, 1, "next")), "\"lap\":2")

# Test 21: Wait (".") spends a stroke in place; taped, replayable, undoable
expect play(init(0), "dd.").x == play(init(0), "dd").x
expect play(init(0), "dd.").steps == 3
expect play(init(0), "ddd.").air == 4 and play(init(0), "ddd.").x == play(init(0), "ddd").x
expect play(init(0), "dd.").tape == "dd."
expect restore(snapshot(play(init(0), "dd."))) == play(init(0), "dd.")
expect update(play(init(0), "dd."), 1, "undo").x == play(init(0), "dd").x and update(play(init(0), "dd."), 1, "undo").steps == 2 and update(play(init(0), "dd."), 1, "undo").tape == "dd.u"
expect update(play(init(0), "dd"), 1, "wait") == play(init(0), "dd.")
expect update(init(0), 1, "D") == play(init(0), "d")
# Test 21: Grade S-F, GO3 checksum anti-forge, legacy GO2 bit-exact, seed phases
expect grade(s2_opt) == "S" and Str.contains(records(s2_opt), "\"grade\":\"S\"")
expect {
    dead = play(init(0), "dddswswsdddswswsdddswsws")
    grade(dead) == "F" and Str.contains(view(dead), "Buttons: next undo reset") and Str.contains(view(dead), "DANGER: run over")
}
expect Str.contains(snapshot(init(0)), "GO3:0:0::")
expect restore("GO3:0:9999::0") == init(0)
expect restore("GO3:0:0:dd:0") == init(0)
expect {
    legacy = restore("GO2:0:0:ddsdh")
    legacy.legacy and legacy.score == 100 and snapshot(legacy) == "GO2:0:0:ddsdh" and restore(snapshot(legacy)) == legacy
}
expect heron_at(init(4)) != heron_at(init(0))
expect heron_at(restore("GO2:4:0:")) == heron_at(init(0))
expect {
    # Mercy caps at 2 and a mercy win cannot grade above B.
    eased = { ..s2_opt, mercy: 1 }
    grade(eased) == "B"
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
