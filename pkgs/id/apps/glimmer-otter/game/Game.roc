# Glimmer Otter — a tactical river-foraging puzzle-action game.
# Gather all 3 pearls (*) on each river stage to unlock the den (H).
# Chain shells (s), berries (b), and pearls (*) for combo multipliers while
# managing your seven-breath meter, diving under logs (=), bracing against
# currents and whirlpools (%), and hiding in kelp (K) from heron (G) and pike (P).

Pos : { x : U64, y : U64 }

Model : {
    seed : U64,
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

# Seed shifts predator patrol phase deterministically across 0..3.
patrol_pos : List(Pos), U64, U64 -> FoundPos
patrol_pos = |path, step, seed| {
    len = List.len(path)
    if len == 0 {
        None
    } else {
        idx = (step + (seed % 4)) % len
        match List.get(path, idx) {
            Ok(p) => At(p)
            Err(_) => None
        }
    }
}

heron_at : Model -> FoundPos
heron_at = |m| patrol_pos(stage_def(m.stage).heron, m.steps, m.seed)

pike_at : Model -> FoundPos
pike_at = |m| patrol_pos(stage_def(m.stage).pike, m.steps, m.seed)

over : Model -> Bool
over = |m| m.outcome != outcome_playing

# --- Initialization ---

spawn_stage : U64, U64, U64, U64, U64, U64, U64, Str, Str -> Model
spawn_stage = |seed, stage, lives, score, best, start_best, total_steps, status, tape| {
    sd = stage_def(stage)
    {
        seed: seed,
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

max_u64 : U64, U64 -> U64
max_u64 = |a, b| if a >= b { a } else { b }

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a <= b { a } else { b }

sub_floor : U64, U64 -> U64
sub_floor = |a, b| if a >= b { a - b } else { 0 }

# --- Core movement, hazards, combos, predators ---

# Pick first open non-rock, non-log tile clockwise around a whirlpool.
whirlpool_spin : StageDef, U64, U64 -> Pos
whirlpool_spin = |sd, x, y| {
    t_up = raw_tile(sd, x, sub_floor(y, 1))
    t_rt = raw_tile(sd, x + 1, y)
    t_dn = raw_tile(sd, x, y + 1)
    t_lf = raw_tile(sd, sub_floor(x, 1), y)
    if t_up != "#" and t_up != "=" {
        { x: x, y: sub_floor(y, 1) }
    } else if t_rt != "#" and t_rt != "=" {
        { x: x + 1, y: y }
    } else if t_dn != "#" and t_dn != "=" {
        { x: x, y: y + 1 }
    } else if t_lf != "#" and t_lf != "=" {
        { x: sub_floor(x, 1), y: y }
    } else {
        { x: x, y: y }
    }
}

apply_pickup : Model, U64, U64, U64 -> Model
apply_pickup = |m, kind, idx, base_pts| {
    new_combo = if m.combo_timer > 0 { min_u64(m.combo + 1, max_combo) } else { 1 }
    diversity = if new_combo >= 2 and m.last_kind != kind_none and m.last_kind != kind { 50 } else { 0 }
    gained = base_pts * new_combo + diversity
    new_score = m.score + gained
    new_best = max_u64(m.best, new_score)
    air_after = if kind == kind_berry { min_u64(m.air + 2, max_air) } else { m.air }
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
    rem = sub_floor(m.lives, 1)
    if rem == 0 {
        {
            ..m,
            lives: 0,
            combo: 0,
            combo_timer: 0,
            braced: Bool.False,
            diving: Bool.False,
            outcome: outcome_lost,
            status: "${reason} Game over — reset to retry",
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
            final_best = max_u64(m.best, final_score)
            par_note = if par_bonus > 0 { " (PAR!)" } else { "" }
            {
                ..m,
                score: final_score,
                best: final_best,
                outcome: outcome_won,
                status: "Victory! All 3 rivers cleared! +${(stage_bonus + life_bonus).to_str()}${par_note}",
            }
        } else {
            new_score = m.score + stage_bonus
            new_best = max_u64(m.best, new_score)
            next_sd = stage_def(next_idx)
            par_note = if par_bonus > 0 { " PAR+" } else { "" }
            spawn_stage(
                m.seed,
                next_idx,
                m.lives,
                new_score,
                new_best,
                m.start_best,
                m.total_steps,
                "Stage ${(next_idx + 1).to_str()}: ${next_sd.name}! +${stage_bonus.to_str()}${par_note}",
                m.tape,
            )
        }
    } else {
        m
    }
}

swim : Model, Str -> Model
swim = |m, key| {
    sd = stage_def(m.stage)
    nx = if key == "a" { sub_floor(m.x, 1) } else if key == "d" { m.x + 1 } else { m.x }
    ny = if key == "w" { sub_floor(m.y, 1) } else if key == "s" { m.y + 1 } else { m.y }
    entered = raw_tile(sd, nx, ny)
    blocked_rock = entered == "#"
    blocked_log = entered == "=" and !m.diving
    if blocked_rock or blocked_log {
        m
    } else {
        # Current pushes once per stroke unless braced or blocked by wall/surface log.
        px = if entered == ">" { nx + 1 } else if entered == "<" { sub_floor(nx, 1) } else { nx }
        py = if entered == "^" { sub_floor(ny, 1) } else if entered == "v" { ny + 1 } else { ny }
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
        new_air = if now_dry { max_air } else { sub_floor(m.air, total_cost) }
        new_diving = if now_dry { Bool.False } else { m.diving }
        new_timer = sub_floor(m.combo_timer, 1)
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
            if drowned.outcome == outcome_playing and drowned.steps >= sd.max_steps {
                { ..drowned, outcome: outcome_lost, status: "Nightfall! reset to try again" }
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
                if cleared.outcome == outcome_playing and cleared.stage == m.stage and cleared.steps >= sd.max_steps {
                    { ..cleared, outcome: outcome_lost, status: "Nightfall! reset to try again" }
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
        m
    } else {
        now_div = !m.diving
        msg = if now_div { "Diving! Dodges Heron & slips under =" } else { "Surfaced! 1 air per stroke" }
        { ..m, diving: now_div, status: msg, tape: "${m.tape}z" }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" {
        keep_best = max_u64(m.best, m.score)
        spawn_stage(
            m.seed,
            0,
            max_lives,
            0,
            keep_best,
            keep_best,
            0,
            "Stage 1: Mossy Creek — gather 3 pearls *",
            "",
        )
    } else if over(m) {
        m
    } else if key == "x" and !m.braced {
        { ..m, braced: Bool.True, status: "Braced for next stroke (+1 air vs current/%)", tape: "${m.tape}x" }
    } else if key == "z" {
        toggle_dive(m)
    } else if key == "w" or key == "a" or key == "s" or key == "d" {
        swim(m, key)
    } else {
        m
    }

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |prior, b| update(prior, 1, letter(b)))

# --- View, Layout, Records, Wants ---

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
    left = sub_floor(sd.max_steps, m.steps)
    line1 = "GLIMMER OTTER  [${(m.stage + 1).to_str()}/${stage_count.to_str()}] ${sd.name}  Seed ${m.seed.to_str()}${mode_tag}"
    line2 = "♥${m.lives.to_str()}/${max_lives.to_str()}  Air ${m.air.to_str()}/${max_air.to_str()}  Pearls ${pearls_got(m).to_str()}/${pearl_total(m).to_str()}  Combo ${combo_txt}  Score ${m.score.to_str()}  Best ${m.best.to_str()}  Par ${sd.par.to_str()}  Left ${left.to_str()}"
    msg = if m.status != "" { m.status }
        else if all_pearls(m) { "All pearls gathered! Head to den H" }
        else { "Collect 3 pearls * and reach den H" }
    controls = "WASD move  X brace(+1 air)  Z dive/surface(2 air)  reset restart"
    legend1 = "Legend: O/@/D/C otter(land/swim/dive/kelp) *=pearl s=shell b=berry .=bank ~=water"
    legend2 = "        ><^v current  K=kelp  ==log(dive)  %=whirlpool(brace)  G=heron  P=pike  H=den"
    "${line1}\n${line2}\n${board}\n${msg}\n${controls}\n${legend1}\n${legend2}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    outcome_str =
        if m.outcome == outcome_won { "won" }
        else if m.outcome == outcome_lost { "lost" }
        else { "in_progress" }
    p_got = pearls_got(m).to_str()
    p_tot = pearl_total(m).to_str()
    st = (m.stage + 1).to_str()
    "{\"stage\":${st},\"pearls\":${p_got},\"air\":${m.air.to_str()},\"lives\":${m.lives.to_str()},\"combo\":${m.combo.to_str()},\"score\":${m.score.to_str()},\"best\":${m.best.to_str()},\"steps\":${m.total_steps.to_str()},\"app_result\":{\"app_id\":\"glimmer-otter\",\"result_kind\":\"completion\",\"players\":[\"otter\"],\"score\":${m.score.to_str()},\"outcome\":\"${outcome_str}\",\"summary\":\"Stage ${st}/${stage_count.to_str()}, ${p_got}/${p_tot} pearls, score ${m.score.to_str()}\"}}"
}

# --- Canonical Snapshot & Restore ---
# Format: GO2:<seed>:<start_best>:<tape>

snapshot : Model -> Str
snapshot = |m| "GO2:${m.seed.to_str()}:${m.start_best.to_str()}:${m.tape}"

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
restore = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    # Every stroke is in the save, so leave room for a long evening's play.
    if len < 7 or len > 20000 {
        init(0)
    } else {
        header = List.take_first(bytes, 4)
        if header != Str.to_utf8("GO2:") {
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
                            tape_bytes = List.drop_first(bytes, c2 + 1)
                            match (parse_u64_bytes(seed_bytes), parse_u64_bytes(best_bytes)) {
                                (Parsed(seed), Parsed(s_best)) => {
                                    start = spawn_stage(
                                        seed,
                                        0,
                                        max_lives,
                                        0,
                                        s_best,
                                        s_best,
                                        0,
                                        "Stage 1: Mossy Creek — gather 3 pearls *",
                                        "",
                                    )
                                    replayed = List.fold(tape_bytes, start, |prior, b| update(prior, 1, letter(b)))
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

# Test 1: Wall blocking and unchanged state/tape
expect play(init(0), "aw") == init(0)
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
expect play(init(0), "q") == init(0)

# Test 2: Current pushes once per stroke; bracing resists current at +1 air cost
expect play(init(0), "ddd").x == 5 and play(init(0), "ddd").air == 5
expect play(init(0), "ddxd").x == 4 and play(init(0), "ddxd").air == 4
expect play(init(0), "ddx").braced and play(init(0), "ddxx") == play(init(0), "ddx")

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
    blocked == before_log and under.x == 13 and under.air == 4 and surf_blocked == under and cleared.stage == 1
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
    dead.lives == 0 and dead.outcome == outcome_lost and update(dead, 1, "d") == dead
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
expect s0_mid.braced and play(s0_mid, "x") == s0_mid
expect pearls_got(s0_north) == 2 and s0_north.stage == 0 and s0_north.x == 8 and s0_north.y == 2
expect s1_start.stage == 1 and s1_start.lives == 3 and s1_start.steps == 0 and s1_start.air == 7 and s1_start.score > s0_pre_log.score
expect s0_opt.stage == 1 and s0_opt.total_steps == 24 and s0_opt.lives == 3
expect s1_opt.stage == 2 and s1_opt.total_steps == 53 and s1_opt.lives == 3 and s1_opt.score > s0_opt.score
expect s2_opt.outcome == outcome_won and s2_opt.total_steps == 103 and s2_opt.lives == 3 and s2_opt.score > s1_opt.score
expect update(s2_opt, 1, "d") == s2_opt and update(s2_opt, 1, "x") == s2_opt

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
