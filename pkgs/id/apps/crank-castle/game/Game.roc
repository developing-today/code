import lib.RocNum
import lib.RocJson
import primitives.OptionalCap
import primitives.Cohort

# Crank Castle: Two clocksmiths share one sliding floor inside a clocktower.
# Amber (A/S/D/W/X) and Blue (J/K/L/I/M) coordinate winding, braking drift,
# heavy-gear double winds, and coil grapples to catch both rings on every floor.

FloorSpec : {
    name : Str,
    left : U64,
    right : U64,
    sprocket : U64,
    drift : U64,
    heavy : Bool,
}

ModeSpec : {
    id : U64,
    key : Str,
    label : Str,
    total_floors : U64,
    max_beats : U64,
    par_beats : U64,
    start_charges : U64,
}

Model : {
    mode : U64,
    floors : U64,
    gear : U64,
    amber : Bool,
    blue : Bool,
    beats : U64,
    a : Str,
    b : Str,
    missed : Bool,
    miss_reason : Str,
    tape : Str,
    charges : U64,
    combo : U64,
    best_combo : U64,
    misses : U64,
    syncs : U64,
    sprockets : U64,
    sprocket_taken : Bool,
    combo_bonus : U64,
    undos : U64,
    retries : U64,
    notice : Str,
    panel : Str,
    solo : Bool,
    paused : Bool,
    seed : U64,
    level : U64,
    hints : U64,
    debt : U64,
    abandons : U64,
    refused_caps : List(Str),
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

max_charges : U64
max_charges = 3

max_hints : U64
max_hints = 5

max_undos : U64
max_undos = 5

max_level : U64
max_level = 5

board_width : U64
board_width = 64

mode_spec : U64 -> ModeSpec
mode_spec = |mode|
    if mode == 1 {
        {
            id: 1,
            key: "clockwork",
            label: "CLOCKWORK",
            total_floors: 6,
            max_beats: 52,
            par_beats: 30,
            start_charges: 2,
        }
    } else if mode == 2 {
        {
            id: 2,
            key: "master",
            label: "MASTER",
            total_floors: 7,
            max_beats: 56,
            par_beats: 36,
            start_charges: 1,
        }
    } else {
        {
            id: 0,
            key: "classic",
            label: "CLASSIC",
            total_floors: 5,
            max_beats: 45,
            par_beats: 24,
            start_charges: 3,
        }
    }

# Classic floor table preserves the original seed-0 puzzle rings exactly.
# Drift: 0 = steady, 1 = pull right (+1), 2 = pull left (-1).
floor_spec : U64, U64 -> FloorSpec
floor_spec = |mode, floor|
    if mode == 1 {
        if floor == 0 {
            { name: "Foundry Landing", left: 0, right: 4, sprocket: 1, drift: 0, heavy: Bool.False }
        } else if floor == 1 {
            { name: "Pendulum Gallery", left: 4, right: 1, sprocket: 3, drift: 1, heavy: Bool.False }
        } else if floor == 2 {
            { name: "Bellows Arch", left: 1, right: 3, sprocket: 0, drift: 2, heavy: Bool.False }
        } else if floor == 3 {
            { name: "Ratchet Loft", left: 0, right: 2, sprocket: 4, drift: 1, heavy: Bool.False }
        } else if floor == 4 {
            { name: "Escapement Bridge", left: 3, right: 0, sprocket: 2, drift: 2, heavy: Bool.False }
        } else {
            { name: "Clockwork Spire", left: 4, right: 0, sprocket: 1, drift: 1, heavy: Bool.False }
        }
    } else if mode == 2 {
        if floor == 0 {
            { name: "Foundry Landing", left: 0, right: 4, sprocket: 1, drift: 0, heavy: Bool.False }
        } else if floor == 1 {
            { name: "Pendulum Gallery", left: 4, right: 0, sprocket: 3, drift: 1, heavy: Bool.False }
        } else if floor == 2 {
            { name: "Bellows Arch", left: 1, right: 4, sprocket: 0, drift: 2, heavy: Bool.False }
        } else if floor == 3 {
            { name: "Ratchet Loft", left: 0, right: 3, sprocket: 1, drift: 0, heavy: Bool.True }
        } else if floor == 4 {
            { name: "Escapement Bridge", left: 4, right: 1, sprocket: 3, drift: 2, heavy: Bool.False }
        } else if floor == 5 {
            { name: "Balance Wheel", left: 3, right: 0, sprocket: 4, drift: 0, heavy: Bool.True }
        } else {
            { name: "Grand Carillon", left: 0, right: 4, sprocket: 3, drift: 1, heavy: Bool.False }
        }
    } else {
        if floor == 0 {
            { name: "Foundry Landing", left: 1, right: 3, sprocket: 0, drift: 0, heavy: Bool.False }
        } else if floor == 1 {
            { name: "Pendulum Gallery", left: 4, right: 2, sprocket: 1, drift: 0, heavy: Bool.False }
        } else if floor == 2 {
            { name: "Bellows Arch", left: 0, right: 4, sprocket: 2, drift: 0, heavy: Bool.False }
        } else if floor == 3 {
            { name: "Ratchet Loft", left: 3, right: 0, sprocket: 4, drift: 0, heavy: Bool.False }
        } else {
            { name: "Crown Belfry", left: 1, right: 4, sprocket: 3, drift: 0, heavy: Bool.False }
        }
    }

# Seed 0 / level 0 is the legacy layout. Any other seed (or an
# escalated level) rotates every ring and sprocket by a per-floor
# shift, so the tower genuinely changes while staying winnable.
seeded_spec : U64, U64, U64, U64 -> FloorSpec
seeded_spec = |mode, floor, seed, level| {
    base = floor_spec(mode, floor)
    shift = if seed == 0 and level == 0 { 0 } else { (seed + level * 2 + floor * 3) % 5 }
    {
        name: base.name,
        left: (base.left + shift) % 5,
        right: (base.right + shift) % 5,
        sprocket: (base.sprocket + shift) % 5,
        drift: base.drift,
        heavy: base.heavy,
    }
}

init_run : U64, U64, U64, U64, U64, Bool, U64, U64 -> Model
init_run = |mode, undos, retries, seed, level, solo, debt, abandons| {
    spec = mode_spec(mode)
    start_charges = if level >= 2 and spec.start_charges > 1 { spec.start_charges - 1 } else { spec.start_charges }
    {
        mode: spec.id,
        floors: 0,
        gear: 2,
        amber: Bool.False,
        blue: Bool.False,
        beats: 0,
        a: "-",
        b: "-",
        missed: Bool.False,
        miss_reason: "",
        tape: "",
        charges: start_charges,
        combo: 0,
        best_combo: 0,
        misses: 0,
        syncs: 0,
        sprockets: 0,
        sprocket_taken: Bool.False,
        combo_bonus: 0,
        undos,
        retries,
        notice: "",
        panel: "",
        solo,
        paused: Bool.False,
        seed,
        level,
        hints: 0,
        debt,
        abandons,
        refused_caps: [],
        difficulty: "normal",
    }
}

init_mode : U64, U64, U64 -> Model
init_mode = |mode, undos, retries| init_run(mode, undos, retries, 0, 0, Bool.False, 0, 0)

init : U64 -> Model
init = |seed| init_run(0, 0, 0, seed % 1000, 0, Bool.False, 0, 0)

current_spec : Model -> ModeSpec
current_spec = |m| mode_spec(m.mode)

current_floor : Model -> FloorSpec
current_floor = |m| seeded_spec(m.mode, m.floors, m.seed, m.level)

# Escalated levels tighten the beat limit and par.
max_beats_eff : Model -> U64
max_beats_eff = |m| {
    spec = current_spec(m)
    cut = if m.level * 3 > 15 { 15 } else { m.level * 3 }
    spec.max_beats - cut
}

par_beats_eff : Model -> U64
par_beats_eff = |m| {
    spec = current_spec(m)
    cut = if m.level * 2 > 10 { 10 } else { m.level * 2 }
    spec.par_beats - cut
}

live_run : Model -> Bool
live_run = |m| m.beats > 0 and !over(m)

won : Model -> Bool
won = |m| m.floors >= current_spec(m).total_floors

timed_out : Model -> Bool
timed_out = |m| !won(m) and m.beats >= max_beats_eff(m)

over : Model -> Bool
over = |m| won(m) or timed_out(m)

idle : Model -> Bool
idle = |m| m.beats == 0 and m.a == "-" and m.b == "-"

hooks : Model -> U64
hooks = |m| {
    amber_hook = if m.amber { 1 } else { 0 }
    blue_hook = if m.blue { 1 } else { 0 }
    m.floors * 2 + amber_hook + blue_hook
}

total_hooks : Model -> U64
total_hooks = |m| current_spec(m).total_floors * 2

par_bonus : Model -> U64
par_bonus = |m| {
    par = par_beats_eff(m)
    if won(m) and m.beats <= par {
        (par - m.beats) * 30 + 200
    } else {
        0
    }
}

clean_bonus : Model -> U64
clean_bonus = |m|
    if won(m) and m.misses == 0 { 250 } else { 0 }

bonus_score : Model -> U64
bonus_score = |m|
    m.combo_bonus + m.syncs * 200 + m.sprockets * 150 + par_bonus(m) + clean_bonus(m)

# Hint/undo/abandon debt is subtracted saturatingly; unpaid debt
# carries into later runs, so it can never be farmed away.
total_score : Model -> U64
total_score = |m| {
    gross = hooks(m) * 100 + bonus_score(m)
    if gross > m.debt { gross - m.debt } else { 0 }
}

rank_label : Model -> Str
rank_label = |m| {
    par = par_beats_eff(m)
    if won(m) {
        if m.misses == 0 and m.hints == 0 and m.beats <= par {
            "S"
        } else if m.beats <= par + 4 {
            "A"
        } else {
            "B"
        }
    } else if timed_out(m) {
        if hooks(m) * 2 >= total_hooks(m) { "D" }
        else if hooks(m) > 0 { "E" }
        else { "F" }
    } else if hooks(m) > 0 {
        "C"
    } else {
        "-"
    }
}

left_ring : U64, U64 -> U64
left_ring = |mode, n| floor_spec(mode, n).left

right_ring : U64, U64 -> U64
right_ring = |mode, n| floor_spec(mode, n).right


clamp_gear : U64 -> U64
clamp_gear = |offset_val|
    if offset_val <= 2 { 0 }
    else if offset_val >= 6 { 4 }
    else { offset_val - 2 }

# Offset the floor by two before summing so two left turns are safe at the
# western end. Apply brake/drift and heavy-gear double-wind rules cleanly.
position : Model -> U64
position = |m| {
    spec = current_floor(m)
    left = if m.a == "a" { 0 } else if m.a == "d" { 2 } else { 1 }
    right = if m.b == "j" { 0 } else if m.b == "l" { 2 } else { 1 }
    braked = m.a == "s" or m.b == "k"
    raw_sum = left + right
    # raw_sum is 0 (-2), 1 (-1), 2 (0), 3 (+1), 4 (+2)
    wind_offset =
        if spec.heavy {
            if raw_sum == 0 { 1 }
            else if raw_sum == 4 { 3 }
            else { 2 }
        } else {
            raw_sum
        }
    drift_shift =
        if braked or spec.heavy { 0 }
        else if spec.drift == 1 { 1 }
        else if spec.drift == 2 { 2 }
        else { 0 }
    with_wind = m.gear + wind_offset
    with_drift =
        if drift_shift == 1 { with_wind + 1 }
        else if drift_shift == 2 { if with_wind > 0 { with_wind - 1 } else { 0 } }
        else { with_wind }
    clamp_gear(with_drift)
}

resolve_beat : Model -> Model
resolve_beat = |m| {
    spec = current_floor(m)
    gear = position(m)
    braked = m.a == "s" or m.b == "k"

    # Standard hook catches directly overhead; coil grapple reaches +-1 notch.
    amber_wants_std = !m.amber and m.a == "x"
    amber_wants_coil = !m.amber and m.a == "w"
    amber_coil_ok = amber_wants_coil and m.charges > 0
    amber_catch =
        (amber_wants_std and gear == spec.left)
        or (amber_coil_ok and RocNum.abs_diff(gear, spec.left) <= 1)
    charges_after_a = if amber_coil_ok { m.charges - 1 } else { m.charges }

    blue_wants_std = !m.blue and m.b == "m"
    blue_wants_coil = !m.blue and m.b == "i"
    blue_coil_ok = blue_wants_coil and charges_after_a > 0
    blue_catch =
        (blue_wants_std and gear == spec.right)
        or (blue_coil_ok and RocNum.abs_diff(gear, spec.right) <= 1)
    charges_after_b = if blue_coil_ok { charges_after_a - 1 } else { charges_after_a }

    amber_miss = (amber_wants_std or amber_wants_coil) and !amber_catch
    blue_miss = (blue_wants_std or blue_wants_coil) and !blue_catch
    any_miss = amber_miss or blue_miss

    amber_now = m.amber or amber_catch
    blue_now = m.blue or blue_catch
    climb = amber_now and blue_now
    sync_climb = climb and !m.amber and !m.blue

    catches_now = (if amber_catch { 1 } else { 0 }) + (if blue_catch { 1 } else { 0 })
    next_combo =
        if any_miss { 0 }
        else if catches_now > 0 { m.combo + catches_now }
        else { m.combo }
    next_best = if next_combo > m.best_combo { next_combo } else { m.best_combo }
    combo_gain =
        if any_miss or catches_now == 0 { 0 }
        else if catches_now == 2 { 25 * (m.combo + 1) + 25 * (m.combo + 2) }
        else { 25 * (m.combo + 1) }

    got_sprocket = !m.sprocket_taken and gear == spec.sprocket
    next_sprockets = if got_sprocket { m.sprockets + 1 } else { m.sprockets }
    next_charges_raw = if sync_climb { charges_after_b + 1 } else { charges_after_b }
    next_charges = if next_charges_raw > max_charges { max_charges } else { next_charges_raw }

    miss_reason =
        if amber_wants_coil and m.charges == 0 {
            "Amber coil empty! Use X or earn a Sync Climb"
        } else if blue_wants_coil and charges_after_a == 0 {
            "Blue coil empty! Use M or earn a Sync Climb"
        } else if amber_miss and blue_miss {
            "Both hooks missed! Check gear alignment"
        } else if amber_miss {
            "Amber missed! Align under o before hooking"
        } else if blue_miss {
            "Blue missed! Align under o before hooking"
        } else {
            ""
        }

    notice =
        if any_miss {
            miss_reason
        } else if sync_climb {
            "SYNC CLIMB! +200 bonus, +1 coil charge"
        } else if climb {
            "Floor cleared! Climbing to next landing"
        } else if got_sprocket {
            "Brass sprocket collected! +150 bonus"
        } else if amber_catch {
            "Amber hooked! Blue can still wind the gear"
        } else if blue_catch {
            "Blue hooked! Amber can still wind the gear"
        } else if braked and spec.drift != 0 {
            "Brake engaged! Escapement drift held"
        } else if spec.heavy and gear == m.gear and (m.a == "a" or m.a == "d" or m.b == "j" or m.b == "l") {
            "Heavy gear stalled! Wind together (A+J / D+L)"
        } else {
            ""
        }

    {
        mode: m.mode,
        floors: if climb { m.floors + 1 } else { m.floors },
        gear: if climb { 2 } else { gear },
        amber: amber_now and !climb,
        blue: blue_now and !climb,
        beats: m.beats + 1,
        a: "-",
        b: "-",
        missed: any_miss,
        miss_reason,
        tape: "${m.tape}${m.a}${m.b}.",
        charges: next_charges,
        combo: next_combo,
        best_combo: next_best,
        misses: if any_miss { m.misses + 1 } else { m.misses },
        syncs: if sync_climb { m.syncs + 1 } else { m.syncs },
        sprockets: next_sprockets,
        sprocket_taken: if climb { Bool.False } else { m.sprocket_taken or got_sprocket },
        combo_bonus: m.combo_bonus + combo_gain,
        undos: m.undos,
        retries: m.retries,
        notice,
        panel: "",
        solo: m.solo,
        paused: m.paused,
        seed: m.seed,
        level: m.level,
        hints: m.hints,
        debt: m.debt,
        abandons: m.abandons,
        refused_caps: m.refused_caps,
        difficulty: m.difficulty,
    }
}

clock : Str -> Bool
clock = |key|
    if key == "tick" or key == "time.tick" {
        Bool.True
    } else if List.len(Str.to_utf8(key)) < 2 {
        Bool.False
    } else {
        match RocJson.decode(key) {
            Ok(doc) => match RocJson.get(doc, "cap") {
                Ok(cap) => match RocJson.as_string(cap) {
                    Ok(name) => name == "time.tick"
                    Err(_) => Bool.False
                }
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
    }

# Canonicalise typed input: lowercase, trim, collapse inner spaces,
# strip one pair of [brackets] (button labels typed verbatim work).
canonical : Str -> Str
canonical = |raw| {
    lowered = List.map(Str.to_utf8(raw), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    spaced = List.fold(lowered, { out: [], space: Bool.True }, |acc, b|
        if b == 32 or b == 9 {
            if acc.space { acc } else { { out: List.append(acc.out, 32), space: Bool.True } }
        } else {
            { out: List.append(acc.out, b), space: Bool.False }
        })
    trimmed =
        if List.last(spaced.out) == Ok(32) { List.drop_last(spaced.out, 1) } else { spaced.out }
    n = List.len(trimmed)
    unbracketed =
        if n >= 2 and List.first(trimmed) == Ok(91) and List.last(trimmed) == Ok(93) {
            List.drop_last(List.drop_first(trimmed, 1), 1)
        } else {
            trimmed
        }
    match Str.from_utf8(unbracketed) {
        Ok(text) => text
        Err(_) => ""
    }
}

normalize_single : Str -> Str
normalize_single = |key|
    if key == "A" { "a" }
    else if key == "D" { "d" }
    else if key == "S" { "s" }
    else if key == "W" { "w" }
    else if key == "X" { "x" }
    else if key == "J" { "j" }
    else if key == "L" { "l" }
    else if key == "K" { "k" }
    else if key == "I" { "i" }
    else if key == "M" { "m" }
    else if key == "U" { "u" }
    else if key == "R" { "r" }
    else if key == "H" { "h" }
    else if key == "left" or key == "<" { "a" }
    else if key == "right" or key == ">" { "d" }
    else if key == "brake" or key == "v" { "s" }
    else if key == "hook" { "x" }
    else if key == "coil" or key == "^" { "w" }
    else if key == "bleft" { "j" }
    else if key == "bright" { "l" }
    else if key == "bbrake" { "k" }
    else if key == "bhook" { "m" }
    else if key == "bcoil" { "i" }
    else { key }

is_amber_cmd : Str -> Bool
is_amber_cmd = |key|
    key == "a" or key == "d" or key == "s" or key == "w" or key == "x"

is_blue_cmd : Str -> Bool
is_blue_cmd = |key|
    key == "j" or key == "l" or key == "k" or key == "i" or key == "m"

replay_tape : Model, Str -> Model
replay_tape = |m, tape| {
    start = init_run(m.mode, 0, m.retries, m.seed, m.level, m.solo, m.debt, m.abandons)
    List.fold(Str.to_utf8(tape), start, |prior, b| send_raw(prior, b))
}

# Fresh run keeping setup (mode/seed/level/solo) and unpaid debt.
# Abandoning a live run is recorded and costed, never free.
fresh_run : Model, U64, U64 -> Model
fresh_run = |m, mode, level| {
    abandoned = live_run(m)
    debt = m.debt + (if abandoned { 100 } else { 0 })
    abandons = m.abandons + (if abandoned { 1 } else { 0 })
    init_run(mode, 0, m.retries, m.seed, level, m.solo, debt, abandons)
}

undo_step : Model -> Model
undo_step = |m|
    if over(m) {
        { ..m, notice: "Run over: undo cannot rewrite a finished tower", panel: "" }
    } else if m.a != "-" or m.b != "-" {
        { ..m, a: "-", b: "-", notice: "Cleared queued orders", panel: "" }
    } else if m.undos >= max_undos {
        { ..m, notice: "Undo spent: ${max_undos.to_str()} rewinds max per run", panel: "" }
    } else {
        bytes = Str.to_utf8(m.tape)
        n = List.len(bytes)
        if n < 3 {
            { ..m, notice: "Nothing to undo yet", panel: "" }
        } else {
            shorter_bytes = List.take_first(bytes, n - 3)
            match Str.from_utf8(shorter_bytes) {
                Ok(shorter_tape) => {
                    rewound = replay_tape(m, shorter_tape)
                    # Hints/misses/debt are never refunded by a rewind.
                    { ..rewound, undos: m.undos + 1, hints: m.hints, debt: m.debt + 30, paused: m.paused, notice: "Undid last beat (-30 debt)", panel: "" }
                }
                Err(_) => m
            }
        }
    }

# Solo CPU plays Blue cooperatively: hook/coil when the floor will
# land under Blue's ring, otherwise wind toward whichever ring is
# still open (Amber's first), braking to hold position/drift.
cpu_order : Model -> Str
cpu_order = |m| {
    spec = current_floor(m)
    target = if !m.amber { spec.left } else { spec.right }
    # Floor position if Blue brakes: the baseline Amber alone produces.
    held = position({ ..m, b: "k" })
    if !m.blue and held == spec.right {
        "m"
    } else if !m.blue and m.amber and RocNum.abs_diff(held, spec.right) == 1 and m.charges > 0 {
        "i"
    } else if held < target {
        "l"
    } else if held > target {
        "j"
    } else {
        "k"
    }
}

unknown_notice : Str -> Str
unknown_notice = |key| {
    bytes = Str.to_utf8(key)
    printable = List.all(bytes, |b| b >= 32 and b <= 126)
    if printable and List.len(bytes) <= 24 and List.len(bytes) > 0 {
        "Unknown command '${key}': type help (no beat spent)"
    } else {
        "Unknown command: type help (no beat spent)"
    }
}

hint_step : Model -> Model
hint_step = |m|
    if over(m) or m.panel == "hint" {
        { ..m, panel: "hint" }
    } else if m.hints >= max_hints {
        { ..m, notice: "Hints spent: ${max_hints.to_str()} max per run", panel: "" }
    } else {
        { ..m, hints: m.hints + 1, debt: m.debt + 50, panel: "hint", notice: "" }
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
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw_key|
    if List.len(Str.to_utf8(raw_key)) > 512 {
        { ..m, notice: "Unknown command: too long (no beat spent)", panel: "" }
    } else if clock(raw_key) or canonical(raw_key) == "tick" or canonical(raw_key) == "beat" {
        # Host clock: silent no-op while idle, paused, or finished.
        if idle(m) or over(m) or m.paused { m } else { resolve_beat(m) }
    } else {
        key = normalize_single(canonical(raw_key))
        if key == "reset" {
            # Restart keeps mode/seed/level/solo and unpaid debt.
            { ..fresh_run(m, m.mode, m.level), retries: m.retries + 1 }
        } else if key == "solo" or key == "cpu" {
            next = { ..m, solo: !m.solo, notice: if m.solo { "Two players: Blue is human" } else { "Solo: CPU plays Blue" }, panel: "" }
            if next.solo and next.a != "-" and !over(next) and !next.paused { { ..next, b: cpu_order(next) } } else { next }
        } else if key == "retry" or key == "r" {
            { ..fresh_run(m, m.mode, m.level), retries: m.retries + 1 }
        } else if key == "classic" or key == "mode classic" or key == "mode 0" {
            fresh_run(m, 0, 0)
        } else if key == "clockwork" or key == "mode clockwork" or key == "mode 1" {
            fresh_run(m, 1, 0)
        } else if key == "master" or key == "mode master" or key == "mode 2" {
            fresh_run(m, 2, 0)
        } else if key == "mode" {
            next_mode = if m.mode == 0 { 1 } else if m.mode == 1 { 2 } else { 0 }
            fresh_run(m, next_mode, 0)
        } else if key == "hint" or key == "?" {
            hint_step(m)
        } else if key == "help" or key == "h" {
            { ..m, panel: "help" }
        } else if key == "legend" {
            { ..m, panel: "legend" }
        } else if key == "status" or key == "score" {
            { ..m, panel: "status" }
        } else if key == "undo" or key == "u" {
            undo_step(m)
        } else if key == "next" {
            if won(m) {
                # Escalate: harder tower, then tighter Master levels.
                if m.mode < 2 { fresh_run(m, m.mode + 1, 0) }
                else { fresh_run(m, 2, if m.level < max_level { m.level + 1 } else { max_level }) }
            } else if timed_out(m) {
                # Ease one level and retry the same tower.
                { ..fresh_run(m, m.mode, if m.level > 0 { m.level - 1 } else { 0 }), retries: m.retries + 1 }
            } else {
                { ..m, notice: "Next unlocks after a win or timeout", panel: "" }
            }
        } else if over(m) {
            { ..m, notice: "Run over: next, retry, or pick a mode", panel: "" }
        } else if key == "pause" {
            { ..m, paused: Bool.True, panel: "" }
        } else if key == "resume" {
            { ..m, paused: Bool.False, panel: "" }
        } else if key == "p" {
            { ..m, paused: !m.paused, panel: "" }
        } else if m.paused {
            { ..m, notice: "PAUSED: resume before queueing orders", panel: "" }
        } else if is_amber_cmd(key) {
            queued = { ..m, a: key, notice: "", panel: "" }
            if m.solo { { ..queued, b: cpu_order(queued) } } else { queued }
        } else if is_blue_cmd(key) {
            { ..m, b: key, notice: "", panel: "" }
        } else {
            { ..m, notice: unknown_notice(key), panel: "" }
        }
    }

# --- Dynamic tactical hint engine ---

hint_line : Model -> Str
hint_line = |m| {
    spec = current_floor(m)
    if won(m) {
        "All chimes ring! next climbs to a harder tower"
    } else if timed_out(m) {
        "Time ran out! next retries eased, retry restarts"
    } else if !m.amber and !m.blue and RocNum.abs_diff(m.gear, spec.left) <= 1 and RocNum.abs_diff(m.gear, spec.right) <= 1 and m.charges >= 2 and spec.left != m.gear and spec.right != m.gear {
        "SYNC! Queue W+I to grapple both rings (+200 & +1 coil)"
    } else if !m.amber and !m.blue and m.gear == spec.left and m.gear == spec.right {
        "SYNC! Queue X+M now for double catch (+200 & +1 coil)"
    } else if !m.amber and m.gear == spec.left {
        "Amber aligned at ${spec.left.to_str()}! Queue X to hook"
    } else if !m.blue and m.gear == spec.right {
        "Blue aligned at ${spec.right.to_str()}! Queue M to hook"
    } else if !m.amber and RocNum.abs_diff(m.gear, spec.left) == 1 and m.charges > 0 {
        "Amber 1 off ring ${spec.left.to_str()}: W coils now, or wind"
    } else if !m.blue and RocNum.abs_diff(m.gear, spec.right) == 1 and m.charges > 0 {
        "Blue 1 off ring ${spec.right.to_str()}: I coils now, or wind"
    } else {
        target = if !m.amber { spec.left } else { spec.right }
        who = if !m.amber { "Amber" } else { "Blue" }
        dir_hint =
            if target < m.gear {
                if spec.heavy { "wind together left (A+J)" }
                else if spec.drift == 1 { "brake (S/K) or double-left (A+J)" }
                else { "wind left (A/J)" }
            } else {
                if spec.heavy { "wind together right (D+L)" }
                else if spec.drift == 2 { "brake (S/K) or double-right (D+L)" }
                else { "wind right (D/L)" }
            }
        "Move to ${who} ring @${target.to_str()}: ${dir_hint}"
    }
}

# --- Pure ASCII, escape-free framed UI (<= 66 cols, well under 78) ---

pad_spaces : U64 -> Str
pad_spaces = |count|
    Str.join_with(List.repeat(" ", count), "")

truncate_bytes : Str, U64 -> Str
truncate_bytes = |text, max_len| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) <= max_len {
        text
    } else {
        match Str.from_utf8(List.take_first(bytes, max_len)) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

pad_line : Str, U64 -> Str
pad_line = |text, width| {
    clipped = truncate_bytes(text, width)
    len = List.len(Str.to_utf8(clipped))
    if len >= width { clipped } else { "${clipped}${pad_spaces(width - len)}" }
}

box_row : Str -> Str
box_row = |content| "| ${pad_line(content, board_width - 2)} |"

border_heavy : Str
border_heavy = "+${Str.join_with(List.repeat("=", board_width), "")}+"

border_split : Str
border_split = "+-------------------------------+--------------------------------+"

lane_row : Model, U64, Str, U64, Bool, Bool -> Str
lane_row = |m, row, player, ring, held, show_sprocket| {
    sp = current_floor(m).sprocket
    cells = List.map([0, 1, 2, 3, 4], |x|
        if row == 0 {
            if ring == x { if held { "@" } else { "o" } }
            else { "." }
        } else if row == 1 {
            if held and x == ring { player }
            else if !held and ring == x { "|" }
            else { "." }
        } else if row == 2 {
            if !held and x == m.gear { player }
            else { "." }
        } else {
            if x == m.gear { "=" }
            else if show_sprocket and !m.sprocket_taken and x == sp { "*" }
            else { "-" }
        })
    Str.join_with(cells, "   ")
}

modifier_label : FloorSpec -> Str
modifier_label = |spec|
    if spec.heavy { "Mod: HEAVY (A+J or D+L)" }
    else if spec.drift == 1 { "Mod: DRIFT -> (S/K brake)" }
    else if spec.drift == 2 { "Mod: DRIFT <- (S/K brake)" }
    else { "Mod: Steady gear" }

panel_lines : Model -> List(Str)
panel_lines = |m|
    if m.panel == "help" {
        [
            border_heavy,
            box_row("AMBER: A left | S brake | D right | X hook | W coil"),
            box_row("BLUE : J left | K brake | L right | M hook | I coil"),
            box_row("CLOCK: tick advances beat (or wait 1.2s live tick)"),
            box_row("TOOLS: hint(-50,max5) undo(-30,max5) retry reset mode"),
            box_row("WORDS: left/brake/right/hook/coil, bleft..bcoil, tick"),
            box_row("MODES: classic (5f) | clockwork (6f) | master (7f)"),
        ]
    } else if m.panel == "legend" {
        [
            border_heavy,
            box_row("o = open ring    @ = caught ring   | = hook chain"),
            box_row("A/B = smiths     = = sliding floor * = sprocket +150"),
            box_row("HEAVY: needs double-wind (A+J / D+L) to turn 1 notch"),
            box_row("DRIFT: pulls floor 1 notch unless S or K brakes it"),
            box_row("COIL (W/I): catches ring +/-1 off; Sync Climb +1"),
        ]
    } else if m.panel == "status" {
        spec = current_spec(m)
        [
            border_heavy,
            box_row("SCORE ${total_score(m).to_str()}  RANK ${rank_label(m)}  MODE ${spec.label}  PAR ${par_beats_eff(m).to_str()}"),
            box_row("Rings: ${hooks(m).to_str()}/${total_hooks(m).to_str()}  Combo: x${m.combo.to_str()} (best x${m.best_combo.to_str()})  +${m.combo_bonus.to_str()}"),
            box_row("Syncs: ${m.syncs.to_str()} (+${(m.syncs * 200).to_str()})  Sprockets: ${m.sprockets.to_str()} (+${(m.sprockets * 150).to_str()})"),
            box_row("Par+: ${par_bonus(m).to_str()}  Clean+: ${clean_bonus(m).to_str()}  Miss: ${m.misses.to_str()}  Undo: ${m.undos.to_str()}  R: ${m.retries.to_str()}"),
            box_row("Hints: ${m.hints.to_str()}/${max_hints.to_str()}  Debt: -${m.debt.to_str()}  Abandoned: ${m.abandons.to_str()}  Lv: ${m.level.to_str()}  Seed: ${m.seed.to_str()}"),
        ]
    } else if m.panel == "hint" {
        [
            border_heavy,
            box_row("HINT ${m.hints.to_str()}/${max_hints.to_str()} (-50 debt each; S grade needs none)"),
            box_row(hint_line(m)),
        ]
    } else {
        []
    }

status_tip : Model -> Str
status_tip = |m| {
    if str_contains(m.notice, "Unknown") or str_contains(m.notice, "Run over") or str_contains(m.notice, "PAUSED:") or str_contains(m.notice, "spent") or str_contains(m.notice, "Next unlocks") {
        m.notice
    } else if won(m) {
        "VICTORY! Grade ${rank_label(m)} | Score ${total_score(m).to_str()} | next climbs"
    } else if timed_out(m) {
        "TIME UP! Grade ${rank_label(m)} | next retries eased, retry restarts"
    } else if m.paused {
        "PAUSED - P/pause resume, retry/reset restart"
    } else if m.notice != "" {
        m.notice
    } else if idle(m) {
        "Wind under o then hook both rings before beats run out"
    } else if m.amber {
        "Amber caught! Blue needs hook   [W/I coil, hint]"
    } else if m.blue {
        "Blue caught! Amber needs hook   [W/I coil, hint]"
    } else {
        "Same way moves 2; opposites stop.  [hint|help|mode]"
    }
}

view : Model -> Str
view = |m| {
    spec = current_spec(m)
    floor_idx = if m.floors >= spec.total_floors { spec.total_floors - 1 } else { m.floors }
    fspec = seeded_spec(m.mode, floor_idx, m.seed, m.level)
    max_beats = max_beats_eff(m)
    left_beats = if max_beats >= m.beats { max_beats - m.beats } else { 0 }
    all_done = won(m)

    paused_tag = if m.paused { " PAUSED" } else { "" }
    title_line = "CRANK CASTLE [${spec.label}]${paused_tag} F${m.floors.to_str()}/${spec.total_floors.to_str()}: ${fspec.name}"
    stats_line = "Beats ${m.beats.to_str()}/${max_beats.to_str()} (${left_beats.to_str()} left)  Hooks ${hooks(m).to_str()}/${total_hooks(m).to_str()}  Coil ${m.charges.to_str()}/${max_charges.to_str()}  x${m.combo.to_str()}"
    score_line = "Score ${total_score(m).to_str()}  Grade ${rank_label(m)}  Par ${par_beats_eff(m).to_str()}  Lv ${m.level.to_str()}  A[${m.a}] B[${m.b}]"
    goal_line = "GOAL: catch both rings on all ${spec.total_floors.to_str()} floors in ${max_beats.to_str()} beats"
    danger_rows = if !over(m) and !idle(m) and left_beats <= 5 { [box_row("DANGER: only ${left_beats.to_str()} beats left - hook now or lose")] } else { [] }
    hint_btn = if m.hints < max_hints { "[hint]" } else { "" }
    undo_btn = if m.undos < max_undos or m.a != "-" or m.b != "-" { "[undo]" } else { "" }
    button_rows =
        if over(m) {
            [box_row("Buttons: [next][retry][reset][classic][clockwork][master]"), box_row("Buttons: [status][help][legend][solo]")]
        } else if m.paused {
            [box_row("Buttons: [resume]${undo_btn}[retry][reset][help][status]")]
        } else if idle(m) {
            [box_row("Buttons: [left][brake][right][hook][coil]${hint_btn}"), box_row("Buttons: [j][k][l][m][i][solo][classic][clockwork][master]")]
        } else {
            [box_row("Buttons: [left][brake][right][hook][coil][tick]${hint_btn}${undo_btn}"), box_row("Buttons: [j][k][l][m][i][pause][solo][help][status]")]
        }
    mod_line = modifier_label(fspec)

    header_row = "| ${pad_line("AMBER: A/S/D X/W", 29)} | ${pad_line(if m.solo { "BLUE: CPU (solo)" } else { "BLUE: J/K/L M/I" }, 30)} |"
    board_rows = List.map([0, 1, 2, 3], |row| {
        a_lane = lane_row(m, row, "A", fspec.left, m.amber or all_done, Bool.True)
        b_lane = lane_row(m, row, "B", fspec.right, m.blue or all_done, Bool.False)
        "| ${pad_line("  ${a_lane}", 29)} | ${pad_line("  ${b_lane}", 30)} |"
    })
    idx_row = "| ${pad_line("  0   1   2   3   4", 29)} | ${pad_line("  0   1   2   3   4", 30)} |"

    core = [
        border_heavy,
        box_row(title_line),
        box_row(stats_line),
        box_row(score_line),
        box_row(mod_line),
        box_row(goal_line),
        border_split,
        header_row,
        Str.join_with(board_rows, "\n"),
        idx_row,
        border_split,
        box_row(status_tip(m)),
    ]
    extra = panel_lines(m)
    controls_row = [box_row("Controls: A/S/D X/W amber, J/K/L M/I blue, P pause, ? help")]
    footer = [border_heavy]
    Str.join_with(List.concat(List.concat(List.concat(core, danger_rows), List.concat(button_rows, controls_row)), List.concat(extra, footer)), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if idle(m) or over(m) or m.paused {
        "{}"
    } else {
        ms : U64
        ms = if m.difficulty == "easy" { 1400 } else if m.difficulty == "hard" { 1000 } else if m.difficulty == "insane" { 850 } else { 1200 }
        "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
    }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    spec = current_spec(m)
    outcome = if won(m) { "won" } else if timed_out(m) { "lost" } else { "in_progress" }
    paused_json = if m.paused { "true" } else { "false" }
    solo_json = if m.solo { "true" } else { "false" }
    caught = hooks(m).to_str()
    cap = total_hooks(m).to_str()
    sc = total_score(m).to_str()
    bon = bonus_score(m).to_str()
    rk = rank_label(m)
    summary = "${caught} of ${cap} rings caught (${spec.key}, score ${sc}, rank ${rk})"
    "{\"floors\":${m.floors.to_str()},\"hooks\":${caught},\"beats\":${m.beats.to_str()},\"gear\":${m.gear.to_str()},\"mode\":\"${spec.key}\",\"paused\":${paused_json},\"score\":${sc},\"bonus\":${bon},\"combo\":${m.combo.to_str()},\"best_combo\":${m.best_combo.to_str()},\"syncs\":${m.syncs.to_str()},\"sprockets\":${m.sprockets.to_str()},\"misses\":${m.misses.to_str()},\"charges\":${m.charges.to_str()},\"par_beats\":${par_beats_eff(m).to_str()},\"rank\":\"${rk}\",\"undos\":${m.undos.to_str()},\"retries\":${m.retries.to_str()},\"hints\":${m.hints.to_str()},\"debt\":${m.debt.to_str()},\"abandons\":${m.abandons.to_str()},\"seed\":${m.seed.to_str()},\"level\":${m.level.to_str()},\"solo\":${solo_json},\"app_result\":{\"app_id\":\"crank-castle\",\"result_kind\":\"completion\",\"players\":[\"Amber\",\"Blue\"],\"score\":${sc},\"outcome\":\"${outcome}\",\"summary\":\"${summary}\"}}"
}

# --- Canonical snapshot & strict malformed-safe restore ---
# CC2 format: "CC2<mode>:<undos>:<retries>:<tape><a><b>[P]"
# Legacy CC1 format is also accepted strictly in Classic mode for compatibility.
# New state is an additive suffix ";<hints>,<debt>,<abandons>,<seed>,<level>"
# present only when any of those is nonzero, so legacy saves restore and
# re-snapshot byte-identically.

snapshot_base : Model -> Str
snapshot_base = |m| {
    suffix = if m.paused { "P" } else { "" }
    if m.solo {
        "CC3${m.mode.to_str()}:${m.undos.to_str()}:${m.retries.to_str()}:1:${m.tape}${m.a}${m.b}${suffix}"
    } else {
        "CC2${m.mode.to_str()}:${m.undos.to_str()}:${m.retries.to_str()}:${m.tape}${m.a}${m.b}${suffix}"
    }
}

snapshot : Model -> Str
snapshot = |m| {
    core = if m.hints == 0 and m.debt == 0 and m.abandons == 0 and m.seed == 0 and m.level == 0 {
        snapshot_base(m)
    } else {
        "${snapshot_base(m)};${m.hints.to_str()},${m.debt.to_str()},${m.abandons.to_str()},${m.seed.to_str()},${m.level.to_str()}"
    }
    if m.difficulty == "normal" { core } else { "${core}|diff:${m.difficulty}" }
}

legacy_cc1 : Model -> Str
legacy_cc1 = |m| "CC1${m.tape}${m.a}${m.b}"

is_valid_amber_byte : U8 -> Bool
is_valid_amber_byte = |b|
    b == 45 or b == 97 or b == 100 or b == 115 or b == 119 or b == 120

is_valid_blue_byte : U8 -> Bool
is_valid_blue_byte = |b|
    b == 45 or b == 106 or b == 108 or b == 107 or b == 105 or b == 109

is_valid_cc1_byte : U8 -> Bool
is_valid_cc1_byte = |b|
    b == 45 or b == 46 or b == 97 or b == 100 or b == 120 or b == 106 or b == 108 or b == 109

send_raw : Model, U8 -> Model
send_raw = |m, b|
    if b == 46 { update(m, 1, "tick") }
    else if b == 45 { m }
    else {
        match Str.from_utf8([b]) {
            Ok(key) => update(m, 1, key)
            Err(_) => m
        }
    }

play : Model, Str -> Model
play = |m, text| List.fold(Str.to_utf8(text), m, |prior, b| send_raw(prior, b))

parse_u64_strict : List(U8) -> Try(U64, [Invalid])
parse_u64_strict = |bytes| {
    len = List.len(bytes)
    if len == 0 or len > 4 {
        Err(Invalid)
    } else {
        first_ok =
            if len > 1 {
                match List.first(bytes) {
                    Ok(48) => Bool.False
                    Ok(_) => Bool.True
                    Err(_) => Bool.False
                }
            } else {
                Bool.True
            }
        if !first_ok {
            Err(Invalid)
        } else {
            List.fold(bytes, Ok(0), |acc, b|
                match acc {
                    Err(e) => Err(e)
                    Ok(val) =>
                        if b >= 48 and b <= 57 {
                            Ok(val * 10 + (b - 48).to_u64())
                        } else {
                            Err(Invalid)
                        }
                })
        }
    }
}

split_once_byte : List(U8), U8 -> Try({ head : List(U8), tail : List(U8) }, [Invalid])
split_once_byte = |bytes, byte| {
    state = List.fold(bytes, { found: Bool.False, head: [], tail: [] }, |acc, b|
        if acc.found {
            { ..acc, tail: List.append(acc.tail, b) }
        } else if b == byte {
            { ..acc, found: Bool.True }
        } else {
            { ..acc, head: List.append(acc.head, b) }
        })
    if state.found { Ok({ head: state.head, tail: state.tail }) } else { Err(Invalid) }
}

split_once_colon : List(U8) -> Try({ head : List(U8), tail : List(U8) }, [Invalid])
split_once_colon = |bytes| split_once_byte(bytes, 58)

validate_script : List(U8) -> Bool
validate_script = |bytes| {
    n = List.len(bytes)
    if n < 2 or (n - 2) % 3 != 0 {
        Bool.False
    } else {
        checked = List.fold(bytes, { idx: 0, ok: Bool.True }, |acc, b| {
            mod3 = acc.idx % 3
            byte_ok =
                if mod3 == 0 { is_valid_amber_byte(b) }
                else if mod3 == 1 { is_valid_blue_byte(b) }
                else { b == 46 }
            { idx: acc.idx + 1, ok: acc.ok and byte_ok }
        })
        checked.ok
    }
}

restore_cc1 : Str, List(U8) -> Model
restore_cc1 = |text, bytes| {
    n = List.len(bytes)
    script = List.drop_first(bytes, 3)
    if n < 5 or n > 140 or (n - 5) % 3 != 0 or !List.all(script, is_valid_cc1_byte) {
        init(0)
    } else {
        candidate = List.fold(script, init(0), |prior, b| send_raw(prior, b))
        if legacy_cc1(candidate) == text { candidate } else { init(0) }
    }
}

restore_cc2 : Str, List(U8), U64, U64, U64, U64, U64 -> Model
restore_cc2 = |text, bytes, hints, debt, abandons, seed, level| {
    if List.len(bytes) < 10 or List.len(bytes) > 200 {
        init(0)
    } else {
        after_hdr = List.drop_first(bytes, 3)
        match split_once_colon(after_hdr) {
            Err(_) => init(0)
            Ok(p1) => match parse_u64_strict(p1.head) {
                Err(_) => init(0)
                Ok(mode) =>
                    if mode > 2 {
                        init(0)
                    } else {
                        match split_once_colon(p1.tail) {
                            Err(_) => init(0)
                            Ok(p2) => match parse_u64_strict(p2.head) {
                                Err(_) => init(0)
                                Ok(undos) =>
                                    if undos > 999 {
                                        init(0)
                                    } else {
                                        match split_once_colon(p2.tail) {
                                            Err(_) => init(0)
                                            Ok(p3) => match parse_u64_strict(p3.head) {
                                                Err(_) => init(0)
                                                Ok(retries) => {
                                                    max_script = mode_spec(mode).max_beats * 3 + 2
                                                    if retries > 999 or List.len(p3.tail) > max_script or !validate_script(p3.tail) {
                                                        init(0)
                                                    } else {
                                                        replayed = List.fold(p3.tail, init_run(mode, undos, retries, seed, level, Bool.False, debt, abandons), |prior, b| send_raw(prior, b))
                                                        candidate = { ..replayed, hints }
                                                        if snapshot_base(candidate) == text { candidate } else { init(0) }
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
    }
}

restore_cc3 : Str, List(U8), U64, U64, U64, U64, U64 -> Model
restore_cc3 = |text, bytes, hints, debt, abandons, seed, level| {
    # CC3 = CC2 fields plus a solo flag field before the script.
    if List.len(bytes) < 12 or List.len(bytes) > 202 {
        init(0)
    } else {
        after_hdr = List.drop_first(bytes, 3)
        match split_once_colon(after_hdr) {
            Err(_) => init(0)
            Ok(p1) => match parse_u64_strict(p1.head) {
                Err(_) => init(0)
                Ok(mode) =>
                    if mode > 2 {
                        init(0)
                    } else {
                        match split_once_colon(p1.tail) {
                            Err(_) => init(0)
                            Ok(p2) => match parse_u64_strict(p2.head) {
                                Err(_) => init(0)
                                Ok(undos) => match split_once_colon(p2.tail) {
                                    Err(_) => init(0)
                                    Ok(p3) => match parse_u64_strict(p3.head) {
                                        Err(_) => init(0)
                                        Ok(retries) => match split_once_colon(p3.tail) {
                                            Err(_) => init(0)
                                            Ok(p4) =>
                                                if p4.head != [49] or undos > 999 or retries > 999 or List.len(p4.tail) > mode_spec(mode).max_beats * 3 + 2 or !validate_script(p4.tail) {
                                                    init(0)
                                                } else {
                                                    # Both orders are already in the tape. Solo may have
                                                    # been enabled after earlier two-player beats.
                                                    replayed = List.fold(p4.tail, init_run(mode, undos, retries, seed, level, Bool.False, debt, abandons), |prior, b| send_raw(prior, b))
                                                    candidate = { ..replayed, solo: Bool.True, hints }
                                                    if snapshot_base(candidate) == text { candidate } else { init(0) }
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
}

restore_with_pause : Str, List(U8), (Str, List(U8), U64, U64, U64, U64, U64 -> Model), U64, U64, U64, U64, U64, U64 -> Model
restore_with_pause = |text, bytes, decode, min_paused_len, hints, debt, abandons, seed, level| {
    size = List.len(bytes)
    is_paused = size >= min_paused_len and (List.get(bytes, size - 1) ?? 0) == 80
    body_bytes = if is_paused { List.drop_last(bytes, 1) } else { bytes }
    body_text = if is_paused {
        match Str.from_utf8(body_bytes) {
            Ok(s) => s
            Err(_) => ""
        }
    } else {
        text
    }
    base = decode(body_text, body_bytes, hints, debt, abandons, seed, level)
    resumed = if is_paused and !over(base) { { ..base, paused: Bool.True } } else { base }
    if snapshot_base(resumed) == text { resumed } else { init(0) }
}

# Parse the additive ";hints,debt,abandons,seed,level" suffix.
# Forged values are range-checked and debt must cover the recorded
# hint/undo/abandon costs, so costs cannot be edited away.
parse_extra : List(U8) -> Try({ hints : U64, debt : U64, abandons : U64, seed : U64, level : U64 }, [Invalid])
parse_extra = |bytes|
    match split_once_byte(bytes, 44) {
        Err(_) => Err(Invalid)
        Ok(p1) => match parse_u64_strict(p1.head) {
            Err(_) => Err(Invalid)
            Ok(hints) => match split_once_byte(p1.tail, 44) {
                Err(_) => Err(Invalid)
                Ok(p2) => match parse_u64_strict(p2.head) {
                    Err(_) => Err(Invalid)
                    Ok(debt) => match split_once_byte(p2.tail, 44) {
                        Err(_) => Err(Invalid)
                        Ok(p3) => match parse_u64_strict(p3.head) {
                            Err(_) => Err(Invalid)
                            Ok(abandons) => match split_once_byte(p3.tail, 44) {
                                Err(_) => Err(Invalid)
                                Ok(p4) => match (parse_u64_strict(p4.head), parse_u64_strict(p4.tail)) {
                                    (Ok(seed), Ok(level)) =>
                                        if hints > max_hints or debt > 9999 or abandons > 999 or seed > 999 or level > max_level {
                                            Err(Invalid)
                                        } else {
                                            Ok({ hints, debt, abandons, seed, level })
                                        }
                                    _ => Err(Invalid)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

restore : Str -> Model
restore = |text| {
    (core_text, diff, diff_ok) = match Str.split_last(text, "|diff:") {
        Ok(parts) => match Cohort.parse_difficulty(parts.after) {
            Ok(d) => if d != "normal" { (parts.before, d, Bool.True) } else { (parts.before, "normal", Bool.False) }
            Err(_) => (parts.before, "normal", Bool.False)
        }
        Err(_) => (text, "normal", Bool.True)
    }
    if !diff_ok {
        init(0)
    } else {
        bytes = Str.to_utf8(core_text)
        split = split_once_byte(bytes, 59)
        body_bytes = match split {
            Ok(parts) => parts.head
            Err(_) => bytes
        }
        body_text = match Str.from_utf8(body_bytes) {
            Ok(s) => s
            Err(_) => ""
        }
        extra = match split {
            Ok(parts) => parse_extra(parts.tail)
            Err(_) => Ok({ hints: 0, debt: 0, abandons: 0, seed: 0, level: 0 })
        }
        prefix = List.take_first(body_bytes, 3)
        match extra {
            Err(_) => init(0)
            Ok(x) => {
                candidate0 =
                    if prefix == Str.to_utf8("CC1") {
                        if x.hints == 0 and x.debt == 0 and x.abandons == 0 and x.seed == 0 and x.level == 0 {
                            restore_cc1(body_text, body_bytes)
                        } else {
                            init(0)
                        }
                    } else if prefix == Str.to_utf8("CC2") {
                        restore_with_pause(body_text, body_bytes, restore_cc2, 11, x.hints, x.debt, x.abandons, x.seed, x.level)
                    } else if prefix == Str.to_utf8("CC3") {
                        restore_with_pause(body_text, body_bytes, restore_cc3, 13, x.hints, x.debt, x.abandons, x.seed, x.level)
                    } else {
                        init(0)
                    }
                candidate = { ..candidate0, difficulty: diff }
                min_debt = x.hints * 50 + x.abandons * 100 + candidate.undos * 30
                # Legacy saves (no suffix) are grandfathered: their undos
                # predated undo debt. Suffixed saves must cover all costs.
                debt_ok = match split {
                    Ok(_) => x.debt >= min_debt
                    Err(_) => Bool.True
                }
                if prefix == Str.to_utf8("CC1") {
                    if diff == "normal" { candidate0 } else { init(0) }
                } else if debt_ok and snapshot(candidate) == text {
                    candidate
                } else {
                    init(0)
                }
            }
        }
    }
}

# --- Test helpers & authored expect suite ---

all_ascii_and_narrow : Str -> Bool
all_ascii_and_narrow = |text| {
    bytes = Str.to_utf8(text)
    clean_bytes = List.all(bytes, |b| b == 10 or (b >= 32 and b <= 126))
    line_stats : { cur : U64, max : U64 }
    line_stats = List.fold(bytes, { cur: 0, max: 0 }, |acc, b|
        if b == 10 {
            { cur: 0, max: acc.max }
        } else {
            next = acc.cur + 1
            { cur: next, max: if next > acc.max { next } else { acc.max } }
        })
    clean_bytes and line_stats.max <= 78
}

str_contains : Str, Str -> Bool
str_contains = |haystack, needle| {
    hay = Str.to_utf8(haystack)
    ndl = Str.to_utf8(needle)
    hn = List.len(hay)
    nn = List.len(ndl)
    if nn == 0 {
        Bool.True
    } else if nn > hn {
        Bool.False
    } else {
        max_steps = hn - nn + 1
        scan = List.fold(List.repeat(0, max_steps), { idx: 0, found: Bool.False }, |acc, _| {
            hit = acc.found or List.take_first(List.drop_first(hay, acc.idx), nn) == ndl
            { idx: acc.idx + 1, found: hit }
        })
        scan.found
    }
}

pending : Model
pending = play(init(0), "a.x.dl")

first_floor : Model
first_floor = play(pending, ".m.")

chimes : Model
chimes = play(first_floor, "m.dl.x.aj.x.dl.dl.m.d.x.aj.j.m.dl.m.aj.j.x.")

timeout : Model
timeout = List.fold(List.repeat("tick", 45), play(init(0), "a"), |m, event| update(m, 1, event))

cw_start : Model
cw_start = update(init(0), 1, "clockwork")

# Clockwork full 6-floor victory route (30 beats, right on par!):
# F0 (A=0,B=4,steady):  aj.x.dl.dl.m.
# F1 (A=4,B=1,drift->): d.x.aj.aj.aj.am.
# F2 (A=1,B=3,drift<-): x.dl.dl.dm.
# F3 (A=0,B=2,drift->): am.aj.aj.xj.
# F4 (A=3,B=0,drift<-): dl.xl.aj.m.
# F5 (A=4,B=0,drift->): d.x.aj.aj.aj.aj.am.
cw_floor0 : Model
cw_floor0 = play(cw_start, "aj.x.dl.dl.m.")

cw_floor1 : Model
cw_floor1 = play(cw_floor0, "d.x.aj.aj.aj.am.")

cw_win : Model
cw_win = play(cw_floor1, "x.dl.dl.dm.am.aj.aj.xj.dl.xl.aj.m.d.x.aj.aj.aj.aj.am.")

master_start : Model
master_start = update(init(0), 1, "master")

# Master F3 is heavy (A=0,B=3,gear=2): single wind stalls, double wind moves 1.
master_heavy : Model
master_heavy = { ..master_start, floors: 3, gear: 2 }

# Master full 7-floor victory route (41 beats <= 56 max):
# F0 (A=0,B=4,steady):  aj.x.dl.dl.m.
# F1 (A=4,B=0,drift->): d.x.aj.aj.aj.aj.am.
# F2 (A=1,B=4,drift<-): x.dl.dl.dl.dm.
# F3 (A=0,B=3,heavy):   aj.aj.x.dl.dl.dl.m.
# F4 (A=4,B=1,drift<-): dl.dl.xl.aj.sm.
# F5 (A=3,B=0,heavy):   dl.x.aj.aj.aj.m.
# F6 (A=0,B=4,drift->): aj.aj.xj.dl.d.m.
master_win : Model
master_win = play(master_start, "aj.x.dl.dl.m.d.x.aj.aj.aj.aj.am.x.dl.dl.dl.dm.aj.aj.x.dl.dl.dl.m.dl.dl.xl.aj.sm.dl.x.aj.aj.aj.m.aj.aj.xj.dl.d.m.")

# 1. Idle clock invariance & empty wants
expect play(init(0), "...") == init(0) and wants(init(0)) == "{}"
# 2. Opposing winds cancel even at rest
expect play(init(0), "al.").gear == 2 and play(init(0), "dj.").gear == 2
# 3. Wall clamping at notch 0 and notch 4
expect play(init(0), "aj.aj.al.").gear == 0 and play(init(0), "dl.dl.al.").gear == 4
# 4. Simultaneous move+hook catches ring; unaligned hook misses
expect play(init(0), "xj.").amber and play(init(0), "x.").missed
# 5. Offset arithmetic for mixed opposing/single orders
expect play(init(0), "ad.").gear == 3 and play(init(0), "d..").gear == 3
# 6. JSON capability tick payload resolves beat identically
expect update(pending, 0, "{\"cap\":\"time.tick\"}") == play(pending, ".")
# 7. First floor progression & gear reset
expect first_floor.floors == 1 and first_floor.gear == 2 and hooks(first_floor) == 2
# 8. Classic seed-0 full victory preserved identically (5f, 10h, 22b)
expect chimes.floors == 5 and hooks(chimes) == 10 and chimes.beats == 22 and won(chimes)
# 9. Timeout state stops wants and preserves floor 0
expect over(timeout) and timed_out(timeout) and timeout.floors == 0 and wants(timeout) == "{}"
# 10. Post-win input lock and hard reset back to init(0)
expect play(chimes, ".") == chimes and str_contains(update(chimes, 1, "m").notice, "Run over") and update(chimes, 1, "reset").retries == 1 and update(chimes, 1, "reset").mode == 0
# 11. CC2 snapshot/restore round-trip on pending, win, and timeout
expect restore(snapshot(pending)) == pending and play(restore(snapshot(pending)), ".m.") == first_floor
expect restore(snapshot(chimes)) == chimes and restore(snapshot(timeout)) == timeout
# 12. Legacy CC1 snapshot restore compatibility
expect restore(legacy_cc1(pending)) == pending and restore(legacy_cc1(chimes)) == chimes
# 13. Malformed CC1 and CC2 fall back safely to init(0)
expect restore("CC2a-") == init(0) and restore("CC1aa.") == init(0) and restore("junk") == init(0)
expect restore("CC29:0:0:--") == init(0) and restore("CC20:00:0:--") == init(0)
expect restore("CC20:0:0:ja.--") == init(0) and restore("CC20:0:0:z-.--") == init(0)
expect restore("CC20:0:0:a") == init(0) and restore("CC21:0:0:a-x") == init(0)
# 14. Coil grapple catches ring 1 notch away and spends 1 charge
expect play(init(0), "w.").amber and play(init(0), "w.").charges == 2
# 15. Coil grapple misses when 2 notches away or when out of charges
expect play(init(0), "d.w.").missed and play(init(0), "d.w.").charges == 2
expect play({ ..init(0), charges: 0 }, "w.").missed and play({ ..init(0), charges: 0 }, "w.").misses == 1
# 16. Already-caught smith queuing coil does not spend a charge
expect play(play(init(0), "xj."), "w.").charges == 3 and !play(play(init(0), "xj."), "w.").missed
# 17. Sync climb grants +200 bonus and +1 coil charge (capped at 3)
sync_state : Model
sync_state = play(init(0), "wi.")
expect sync_state.floors == 1 and sync_state.syncs == 1 and sync_state.charges == 2
expect sync_state.combo == 2 and sync_state.combo_bonus == 75
# 18. Combo builds on consecutive catches and resets cleanly on miss
expect chimes.combo == 10 and chimes.best_combo == 10 and chimes.misses == 0
expect play(play(init(0), "xj."), "x.").combo == 1 and play(play(init(0), "xj."), "m.").combo == 0
expect play(play(init(0), "xj."), "m.").best_combo == 1
# 19. Brass sprocket bonus collected once per floor on landing beat
expect play(init(0), "aj.").sprockets == 1 and play(init(0), "aj.").sprocket_taken
expect play(init(0), "aj.a.").sprockets == 1 and bonus_score(play(init(0), "aj.")) == 150
# 20. Mode switching and cycling commands
expect cw_start.mode == 1 and current_spec(cw_start).total_floors == 6
expect master_start.mode == 2 and current_spec(master_start).total_floors == 7
expect update(init(0), 1, "mode").mode == 1 and update(cw_start, 1, "mode").mode == 2
expect update(master_start, 1, "mode").mode == 0 and update(init(0), 1, "mode 2").mode == 2
# 21. Clockwork drift pulls floor automatically, brake S/K holds it, full 6-floor win
expect play(cw_floor0, "d.").gear == 4
expect play(cw_floor0, "s.").gear == 2 and play(cw_floor0, "k.").gear == 2
expect cw_floor0.floors == 1 and cw_floor1.floors == 2
expect won(cw_win) and cw_win.floors == 6 and hooks(cw_win) == 12 and cw_win.beats == 30
expect rank_label(cw_win) == "S" and restore(snapshot(cw_win)) == cw_win
# 22. Master heavy gear stalls on single wind, turns on double wind, full 7-floor win
expect play(master_heavy, "a.").gear == 2 and play(master_heavy, "d.").gear == 2
expect play(master_heavy, "aj.").gear == 1 and play(master_heavy, "dl.").gear == 3
expect won(master_win) and master_win.floors == 7 and hooks(master_win) == 14 and master_win.beats == 41
expect restore(snapshot(master_win)) == master_win
# 23. Undo clears pending orders first, then rewinds completed beats accurately
expect update(pending, 1, "undo").a == "-" and update(pending, 1, "undo").b == "-"
expect update(pending, 1, "undo").beats == pending.beats
undo_beat : Model
undo_beat = update(first_floor, 1, "undo")
expect undo_beat.floors == 0 and undo_beat.amber and !undo_beat.blue and undo_beat.undos == 1
# 24. Undo cannot rewrite a finished (timed-out) tower; retry restarts mode
expect timed_out(update(timeout, 1, "undo")) and update(timeout, 1, "undo").beats == timeout.beats
expect update(cw_floor0, 1, "retry").mode == 1 and update(cw_floor0, 1, "retry").beats == 0
expect update(cw_floor0, 1, "retry").retries == 1
# 25. CC2 snapshot/restore preserves Clockwork mode, undos, and retries
cw_meta : Model
cw_meta = play(update(cw_floor0, 1, "undo"), "m.")
expect restore(snapshot(cw_meta)) == cw_meta and cw_meta.undos == 1
# 26. Uppercase single-key inputs normalize properly
expect update(init(0), 1, "A").a == "a" and update(init(0), 1, "L").b == "l"
expect update(init(0), 1, "X").a == "x" and update(init(0), 1, "M").b == "m"
# 27. Utility panels toggle cleanly and clear on next game action
expect update(init(0), 1, "hint").panel == "hint" and update(init(0), 1, "help").panel == "help"
expect update(init(0), 1, "legend").panel == "legend" and update(init(0), 1, "status").panel == "status"
expect update(update(init(0), 1, "help"), 1, "a").panel == ""
# 28. Dynamic hint adapts to alignment, heavy gear, and won/lost states
expect str_contains(hint_line(play(init(0), "a.")), "Amber aligned")
expect str_contains(hint_line(master_heavy), "coils now")
expect str_contains(hint_line({ ..master_heavy, charges: 0 }), "wind together")
expect str_contains(hint_line(chimes), "All chimes ring")
expect str_contains(hint_line(timeout), "Time ran out")
# 29. Victory rank & par/clean bonuses
expect rank_label(chimes) == "S" and par_bonus(chimes) == 260 and clean_bonus(chimes) == 250
expect rank_label(init(0)) == "-" and rank_label(first_floor) == "C"
expect total_score(chimes) == 1000 + chimes.combo_bonus + 150 + 260 + 250
# 30. Records JSON decodes cleanly with app_result result_kind=completion & no flagship
expect
    match RocJson.decode(records(chimes)) {
        Ok(doc) => match RocJson.get(doc, "app_result") {
            Ok(ar) => match (RocJson.get(ar, "result_kind"), RocJson.get(ar, "outcome")) {
                (Ok(rk), Ok(oc)) => {
                    rk_ok = match RocJson.as_string(rk) {
                        Ok(s) => s == "completion"
                        Err(_) => Bool.False
                    }
                    oc_ok = match RocJson.as_string(oc) {
                        Ok(s) => s == "won"
                        Err(_) => Bool.False
                    }
                    rk_ok and oc_ok
                }
                _ => Bool.False
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
expect !str_contains(records(chimes), "flagship") and str_contains(records(timeout), "\"outcome\":\"lost\"")
expect str_contains(records(init(0)), "\"outcome\":\"in_progress\"") and str_contains(records(cw_start), "\"mode\":\"clockwork\"")
# 31. Every view and panel is escape-free printable ASCII and <= 78 columns wide
expect all_ascii_and_narrow(view(init(0)))
expect all_ascii_and_narrow(view(pending))
expect all_ascii_and_narrow(view(chimes))
expect all_ascii_and_narrow(view(timeout))
expect all_ascii_and_narrow(view(cw_floor0))
expect all_ascii_and_narrow(view(master_heavy))
expect all_ascii_and_narrow(view(update(master_heavy, 1, "hint")))
expect all_ascii_and_narrow(view(update(init(0), 1, "help")))
expect all_ascii_and_narrow(view(update(init(0), 1, "legend")))
expect all_ascii_and_narrow(view(update(chimes, 1, "status")))
# 32. Over-long command inputs are safely ignored
expect str_contains(update(init(0), 1, Str.join_with(List.repeat("a", 513), "")).notice, "Unknown")
# 33. Seed varies the tower (seed 0 is legacy); wants while active
expect init(0) != init(42) and current_floor(init(42)).left != current_floor(init(0)).left and wants(pending) != "{}" and wants(chimes) == "{}"

# Lane RY oracles: solo CPU queues Blue, words canonicalise, CC3
# round-trips and CC2 legacy still restores solo-off.
expect {
    solo_game = update(init(0), 1, "solo")
    queued = update(solo_game, 1, "left")
    solo_game.solo and queued.a == "a" and queued.b != "-"
}
expect update(init(0), 1, "left").a == "a" and update(init(0), 1, "hook").a == "x"
expect {
    played = play(update(init(0), 1, "solo"), "a.d.x.")
    restore(snapshot(played)) == played and played.solo
}
expect restore(snapshot(first_floor)) == first_floor and !first_floor.solo
expect str_contains(view(update(init(0), 1, "solo")), "BLUE: CPU (solo)")
expect str_contains(view(init(0)), "[solo]")

# Lane SF: next climbs after a win; danger warning near the limit.
expect {
    danger = { ..init(0), beats: 41, a: "a" }
    update(chimes, 1, "next").mode == 1
    and str_contains(update(init(0), 1, "next").notice, "Next unlocks")
    and str_contains(view(danger), "DANGER")
    and !str_contains(view(init(0)), "[next]") and str_contains(view(chimes), "[next]")
}

# Oracle: pause freezes ticks and orders, drops time.tick subscription,
# resumes cleanly, persists CC2/CC3 trailing P suffix, and rejects double-P/won-P.
expect {
    paused = update(pending, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    solo_paused = update(play(update(init(0), 1, "solo"), "a."), 1, "p")
    near_end = { ..pending, beats: current_spec(pending).max_beats - 3 }
    near_end_paused = update(near_end, 1, "pause")
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 0, "tick") == paused
        and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
        and update(paused, 1, "a").a == paused.a and str_contains(update(paused, 1, "a").notice, "PAUSED")
        and wants(paused) == "{}"
        and wants(pending) != "{}"
        and str_contains(view(paused), "PAUSED")
        and str_contains(view(near_end_paused), "PAUSED")
        and str_contains(view(near_end_paused), "[resume]")
        and all_ascii_and_narrow(view(near_end_paused))
        and str_contains(view(init(0)), "GOAL:") and str_contains(view(init(0)), "Buttons: [left]")
        and all_ascii_and_narrow(view(paused))
        and all_ascii_and_narrow(view(init(0)))
        and str_contains(records(paused), "\"paused\":true")
        and restore(snapshot(paused)) == paused
        and restore(snapshot(solo_paused)) == solo_paused
        and restore("${snapshot(paused)}P") == init(0)
        and restore("${snapshot(chimes)}P") == init(0)
        and update(paused, 1, "reset").abandons == 1 and update(paused, 1, "reset").debt == 100
        and str_contains(update(chimes, 1, "pause").notice, "Run over")
}

expect snapshot(restore("CC30:0:0:1:a-.--")) == "CC30:0:0:1:a-.--"

# --- Second arcade pass oracles ---

# Canonical input: case, brackets, padding, Blue word aliases; junk
# and extra words are rejected with a notice and spend no beat.
expect update(init(0), 1, "[LEFT]").a == "a" and update(init(0), 1, "  Right ").a == "d"
expect update(init(0), 1, "BHOOK").b == "m" and update(init(0), 1, "mode  2").mode == 2
expect {
    junk = update(pending, 1, "left please")
    junk.beats == pending.beats and junk.a == pending.a and str_contains(junk.notice, "Unknown")
    and str_contains(update(pending, 1, "mode 9").notice, "Unknown")
    and update(pending, 1, "xyz").beats == pending.beats
}

# GOAL always, DANGER beside (not instead of) live Buttons, and
# finished towers offer only live controls.
expect str_contains(view(init(0)), "GOAL:") and str_contains(view(chimes), "GOAL:")
expect {
    danger = { ..init(0), beats: 41, a: "a" }
    str_contains(view(danger), "DANGER") and str_contains(view(danger), "Buttons: [left]")
    and !str_contains(view(chimes), "[left]") and str_contains(view(timeout), "[next]")
    and all_ascii_and_narrow(view(danger)) and all_ascii_and_narrow(view(chimes))
}

# Hint is capped and costed; debt survives retry, reset, and undo,
# and score saturates at zero instead of underflowing.
expect {
    hinted = update(init(0), 1, "HINT")
    again = update({ ..hinted, panel: "" }, 1, "hint")
    capped = List.fold(List.repeat("hint", 8), init(0), |m, cmd| update({ ..m, panel: "" }, 1, cmd))
    hinted.hints == 1 and hinted.debt == 50 and total_score(hinted) == 0
    and again.hints == 2 and capped.hints == max_hints
    and str_contains(update(capped, 1, "hint").notice, "Hints spent")
    and update(hinted, 1, "retry").debt == 50
    and update(hinted, 1, "reset").debt == 50
    and snapshot(restore(snapshot(hinted))) == snapshot(hinted) and restore(snapshot(hinted)).hints == 1
}

# Undo is capped/costed, never refunds hints, and keeps solo setup.
expect {
    solo_played = play(update(init(0), 1, "solo"), "a.d.")
    undone = update(solo_played, 1, "undo")
    hinted_undone = update(update(first_floor, 1, "hint"), 1, "undo")
    undone.solo and undone.undos == 1 and undone.debt == 30
    and hinted_undone.hints == 1 and hinted_undone.debt == 80
    and str_contains(update({ ..first_floor, undos: max_undos }, 1, "undo").notice, "Undo spent")
    and snapshot(restore(snapshot(undone))) == snapshot(undone)
}

# Abandoning a live run via retry/reset/mode is recorded and costed;
# reset preserves mode, solo, and seed instead of wiping setup.
expect {
    setup = play(update(init(7), 1, "clockwork"), "aj.")
    solo_setup = { ..setup, solo: Bool.True }
    reset = update(solo_setup, 1, "reset")
    reset.mode == 1 and reset.solo and reset.seed == 7
    and reset.abandons == 1 and reset.debt == 100
    and update(setup, 1, "master").abandons == 1
    and update(setup, 1, "retry").debt == 100
    and update(cw_start, 1, "master").abandons == 0
}

# Next escalates past Master into tighter levels and eases after a
# timeout instead of wrapping down to Classic.
expect {
    escalated = update(master_win, 1, "next")
    eased = update({ ..timeout, level: 2 }, 1, "next")
    escalated.mode == 2 and escalated.level == 1
    and max_beats_eff(escalated) == 53 and par_beats_eff(escalated) == 34
    and eased.level == 1 and eased.mode == 0
    and update(chimes, 1, "next").mode == 1
    and restore(snapshot(escalated)) == escalated
}

# Lose grades D/E/F by progress; seeded saves round-trip and forged
# suffixes (over-cap hints, edited-away debt) are rejected.
expect rank_label(timeout) == "F" and rank_label({ ..timeout, floors: 1 }) == "E" and rank_label({ ..timeout, floors: 3 }) == "D"
expect {
    seeded = play(init(42), "aj.")
    restore(snapshot(seeded)) == seeded and seeded.seed == 42
    and snapshot(restore("CC20:0:0:--")) == "CC20:0:0:--"
    and restore("CC20:0:0:--;9,450,0,0,0") == init(0)
    and restore("CC20:0:0:--;1,0,0,0,0") == init(0)
    and restore("CC20:0:0:--;0,0,0,0,9") == init(0)
}

# Button-only solo win: every label below is a declared Buttons
# label typed verbatim (Amber words + tick, CPU plays Blue).
expect {
    labels = ["solo", "right", "tick", "coil", "tick", "brake", "tick", "coil", "tick", "coil", "tick", "right", "tick", "right", "tick", "hook", "tick", "left", "tick", "left", "tick", "hook", "tick", "right", "tick", "right", "tick"]
    finished = List.fold(labels, init(0), |m, cmd| update(m, 1, cmd))
    won(finished) and finished.beats == 13 and hooks(finished) == 10
}

# Button-only lose: queue one order, then tick to the beat limit.
expect {
    labels = List.concat(["left"], List.repeat("tick", 45))
    finished = List.fold(labels, init(0), |m, cmd| update(m, 1, cmd))
    timed_out(finished) and rank_label(finished) == "F"
    and str_contains(view(finished), "Grade F")
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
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

# Regression (P4-I3): difficulty persists additively across snapshot/restore while normal stays byte-identical.
expect {
    m_norm = init(1)
    m_hard = update(m_norm, 1, "difficulty hard")
    r_hard = restore(snapshot(m_hard))
    r_bad = restore("${snapshot(m_norm)}|diff:bogus")
    !Str.contains(snapshot(m_norm), "|diff:")
        and r_hard.difficulty == "hard"
        and r_hard.seed == 1
        and r_bad.difficulty == "normal"
}

