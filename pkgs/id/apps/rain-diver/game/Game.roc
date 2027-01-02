# ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
# Pure Roc 3-stage storm clock-tower arcade module (`Model`, `RocJson`,
# `RocText`) with zero FFI exports or Roc host ABI shims.
# Verified zero drift against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

import lib.RocJson
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Rain Diver — 3-stage storm clock-tower arcade dive.
#
# Stage 1: Bell Shaft     (depth 30, flood beat 24, updrafts, grates, bonus bells)
# Stage 2: Squall Spire   (depth 36, flood beat 28, crosswind waves, pendulum & wisp AI)
# Stage 3: Maelstrom Core (depth 42, flood beat 32, surge waves, dual pendulums, lightning)
#
# GOAL: reach the drain (=) before the flood beat, holding >=1 gust for a soft
# landing; clear all 3 stages, then loop into a harder storm (flood sooner,
# clock faster). Buttons are declared verbatim in view; every label also works
# typed (case-insensitive, bracketed, arrows/WASD, word aliases).
# Controls: A/D steer, W drift, S dive (2 rows), X gust blast (3 rows through #),
# I hint (-25 pts, max 3/stage), P/Esc pause, H/? help, V skill + 1/2/3 stage
# on a fresh run, N next stage/loop on clear, T retry stage, R restart run.
Model : {
    shift : U64,
    difficulty : U64,
    stage : U64,
    loop : U64,
    hints : U64,
    hint_debt : U64,
    mercy : U64,
    carry_pts : U64,
    notice : Str,
    x : U64,
    depth : U64,
    gusts : U64,
    caught : U64,
    ticks : U64,
    combo : U64,
    wave : U64,
    wisp_x : U64,
    wisp_y : U64,
    bells : List(U64),
    bonus_pts : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    paused : Bool,
    show_help : Bool,
    boosted : Bool,
    cues : List(Str),
    refused_caps : List(Str),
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

known_command : Str -> Bool
known_command = |key|
    command(key) or key == "i" or key == "v" or key == "1" or key == "2" or key == "3"
    or key == "n" or key == "next" or key == "t" or key == "retry" or key == "r"
    or key == "restart" or key == "reset" or key == "p" or key == "pause" or key == "resume"
    or key == "h" or key == "?" or key == "help" or key == "close" or key == "escape"
    or key == "enter" or key == "space"

# Hint charges already incurred, carried across a Restart/stage jump as debt
# (capped, so it cannot grow without bound, but never erased for free).
carried_debt : Model -> U64
carried_debt = |m| clamp(m.hint_debt + 25 * m.hints, 0, 300)

max_stage : U64
max_stage = 3

max_cues_cap : U64
max_cues_cap = 8

max_bells_cap : U64
max_bells_cap = 8

max_tape_bytes : U64
max_tape_bytes = 64

max_pending_bytes : U64
max_pending_bytes = 3

stage_depth : U64 -> U64
stage_depth = |stage|
    if stage == 1 { 30 } else if stage == 2 { 36 } else { 42 }

stage_flood : U64 -> U64
stage_flood = |stage|
    if stage == 1 { 24 } else if stage == 2 { 28 } else { 32 }

stage_name : U64 -> Str
stage_name = |stage|
    if stage == 1 { "Bell Shaft" }
    else if stage == 2 { "Squall Spire" }
    else { "Maelstrom Core" }

level_name : U64 -> Str
level_name = |diff|
    if diff == 1 { "Easy" } else if diff == 2 { "Normal" } else { "Hard" }

# Each cleared storm loops harder: flood up to 8 beats sooner, clock faster.
flood_for : U64, U64 -> U64
flood_for = |stage, loop| {
    base = stage_flood(stage)
    sooner = if loop <= 1 { 0 } else if 2 * (loop - 1) > 8 { 8 } else { 2 * (loop - 1) }
    base - sooner
}

# Mercy beats (granted on a loss retry) delay the flood but pay no bonus.
flood_limit : Model -> U64
flood_limit = |m| flood_for(m.stage, m.loop) + m.mercy

tick_ms : Model -> U64
tick_ms = |m| {
    base = if m.difficulty == 1 { 650 } else if m.difficulty == 3 { 380 } else { 510 }
    faster = if m.loop <= 1 { 0 } else if 40 * (m.loop - 1) > base - 260 { base - 260 } else { 40 * (m.loop - 1) }
    base - faster
}

fresh_run : Model -> Bool
fresh_run = |m|
    m.phase == "in_progress" and !m.paused and m.ticks == 0 and m.pending == "" and m.stage == 1 and m.loop == 1 and m.carry_pts == 0

init_stage : U64, U64, U64, U64 -> Model
init_stage = |seed, difficulty, stage, carry_bonus| {
    sh = seed % 2
    d = clamp(difficulty, 1, 3)
    st = clamp(stage, 1, max_stage)
    {
        shift: sh,
        difficulty: d,
        stage: st,
        loop: 1,
        hints: 0,
        hint_debt: 0,
        mercy: 0,
        carry_pts: carry_bonus,
        notice: "",
        x: 4,
        depth: 0,
        gusts: 0,
        caught: 0,
        ticks: 0,
        combo: 0,
        wave: st,
        wisp_x: if st >= 2 { 1 } else { 9 },
        wisp_y: if st >= 2 { 12 } else { 99 },
        bells: [],
        bonus_pts: carry_bonus,
        pending: "",
        tape: "",
        phase: "in_progress",
        paused: Bool.False,
        show_help: Bool.False,
        boosted: Bool.False,
        cues: [],
        refused_caps: [],
    }
}

init : U64 -> Model
init = |seed| init_stage(seed, 2, 1, 0)

# --- Stage geometry, waves & AI hazards --------------------------------------
shaft : U64, U64, U64 -> Str
shaft = |shift, lane, depth|
    shaft_stage(1, shift, lane, depth)

shaft_stage : U64, U64, U64, U64 -> Str
shaft_stage = |stage, shift, lane, depth| {
    target = stage_depth(stage)
    x = if shift == 1 { 8 - lane } else { lane }
    if depth >= target {
        "="
    } else if depth == 8 or depth == 24 {
        if x == 2 or x == 3 { "." } else { "#" }
    } else if depth == 16 {
        if x == 5 or x == 6 { "." } else { "#" }
    } else if stage >= 2 and depth == 30 {
        if x == 1 or x == 2 { "." } else { "#" }
    } else if stage >= 3 and depth == 36 {
        if x == 6 or x == 7 { "." } else { "#" }
    } else if x == 4 and depth % 8 == 2 {
        "^"
    } else if x == 2 and (depth == 5 or depth == 21 or (stage >= 2 and depth == 33)) {
        "^"
    } else if x == 6 and (depth == 13 or depth == 27 or (stage >= 3 and depth == 39)) {
        "^"
    } else if depth % 8 == 4 and (x == 0 or x == 1 or x == 7 or x == 8) {
        "#"
    } else if depth % 8 == 7 and depth != 23 and (x == 3 or x == 5) {
        "#"
    } else {
        "."
    }
}

# Bonus Brass Bell / Relic pickup locations (strictly off the classic center route).
is_bell_at : U64, U64, U64, U64 -> Bool
is_bell_at = |stage, shift, lane, depth| {
    x = if shift == 1 { 8 - lane } else { lane }
    (x == 1 and depth == 6)
    or (x == 7 and depth == 18)
    or (stage >= 2 and x == 1 and depth == 28)
    or (stage >= 3 and x == 7 and depth == 34)
}

bell_id : U64, U64 -> U64
bell_id = |lane, depth| depth * 10 + lane

# Swinging Pendulum AI (Stages 2–3): sweeps horizontally along hazard rows.
pendulum_pos : Model, U64, U64 -> { x : U64, y : U64 }
pendulum_pos = |m, idx, tick_num| {
    y = if idx == 0 { 12 } else { 28 }
    span = 14
    t = (tick_num + idx * 5 + m.shift * 3) % span
    raw = if t <= 7 { t } else { span - t }
    { x: clamp(raw + 1, 0, 8), y: y }
}

is_pendulum : Model, U64, U64, U64 -> Bool
is_pendulum = |m, lane, depth, tick_num|
    if m.stage < 2 {
        Bool.False
    } else {
        p0 = pendulum_pos(m, 0, tick_num)
        p1 = pendulum_pos(m, 1, tick_num)
        (lane == p0.x and depth == p0.y) or (m.stage >= 3 and lane == p1.x and depth == p1.y)
    }

# Lightning telegraph column on Stage 3 (alternates every 4 beats).
lightning_lane : Model, U64 -> U64
lightning_lane = |m, tick_num|
    if m.stage < 3 {
        9
    } else {
        ((tick_num / 4) * 3 + 1 + m.shift) % 9
    }

lightning_active : Model, U64, U64 -> Bool
lightning_active = |m, lane, tick_num|
    m.stage >= 3 and tick_num % 4 == 3 and lane == lightning_lane(m, tick_num)

lightning_telegraph : Model, U64, U64 -> Bool
lightning_telegraph = |m, lane, tick_num|
    m.stage >= 3 and tick_num % 4 == 2 and lane == lightning_lane(m, tick_num)

# Crosswind wave drift on Stages 2–3 when hovering / idle (counter by steering A/D).
wind_wave_shift : Model, U64 -> U64
wind_wave_shift = |m, tick_num|
    if m.stage < 2 {
        0
    } else if m.stage == 2 {
        if tick_num % 5 == 0 { 1 } else { 0 }
    } else {
        if tick_num % 4 == 0 { 2 } else if tick_num % 4 == 2 { 1 } else { 0 }
    }

# Homing Rain Wisp AI (Stages 2–3): drifts toward diver's lane and depth.
step_wisp : Model, U64 -> { x : U64, y : U64 }
step_wisp = |m, tick_num|
    if m.stage < 2 or m.wisp_y >= stage_depth(m.stage) {
        { x: m.wisp_x, y: m.wisp_y }
    } else if tick_num % 2 != 0 {
        { x: m.wisp_x, y: m.wisp_y }
    } else {
        nx =
            if m.wisp_x < m.x and m.wisp_x < 8 { m.wisp_x + 1 }
            else if m.wisp_x > m.x and m.wisp_x > 0 { m.wisp_x - 1 }
            else { m.wisp_x }
        ny =
            if m.wisp_y < m.depth { m.wisp_y + 1 }
            else if m.wisp_y > m.depth + 2 { m.wisp_y - 1 }
            else { m.wisp_y }
        { x: nx, y: ny }
    }

# --- Simulation step ---------------------------------------------------------
push_cue : List(Str), Str -> List(Str)
push_cue = |cues, name|
    if List.contains(cues, name) or List.len(cues) >= max_cues_cap {
        cues
    } else {
        List.append(cues, name)
    }

step : Model -> Model
step = |m| {
    target = stage_depth(m.stage)
    if m.phase != "in_progress" or m.depth >= target {
        m
    } else {
        depth = m.depth + 1
        cell = shaft_stage(m.stage, m.shift, m.x, depth)
        collected = cell == "^" and m.gusts < 3
        bid = bell_id(m.x, depth)
        got_bell = is_bell_at(m.stage, m.shift, m.x, depth) and !List.contains(m.bells, bid)
        hit_pend = is_pendulum(m, m.x, depth, m.ticks)
        hit_wisp = m.stage >= 2 and m.x == m.wisp_x and depth == m.wisp_y
        hit_bolt = lightning_active(m, m.x, m.ticks) and depth > 4
        danger = cell == "#" or hit_pend or hit_wisp or hit_bolt
        # A held gust cushions a grate or hazard hit instead of ending the dive.
        cushioned = danger and !m.boosted and m.gusts > 0
        gusts = if collected { m.gusts + 1 } else if cushioned { m.gusts - 1 } else { m.gusts }
        phase = if danger and !m.boosted and !cushioned { "crashed" } else { "in_progress" }
        bell_add = if got_bell { if m.stage >= 3 and depth >= 34 { 150 } else { 60 } } else { 0 }
        bells = if got_bell and List.len(m.bells) < max_bells_cap { List.append(m.bells, bid) } else { m.bells }
        c1 = if collected { push_cue(m.cues, "collect") } else { m.cues }
        c2 = if got_bell { push_cue(c1, "bell") } else { c1 }
        c3 = if cushioned { push_cue(c2, "cushion") } else { c2 }
        # Only an X blast is immune for the whole beat; a cushion absorbs one
        # hit and does not make the rest of the beat free.
        step_notice =
            if cushioned { "Gust cushion spent - hazard hit absorbed" }
            else if cell == "^" and m.gusts >= 3 { "Gusts full (3/3) - updraft wasted" }
            else { m.notice }
        {
            ..m,
            depth: depth,
            gusts: gusts,
            caught: if collected { m.caught + 1 } else { m.caught },
            bells: bells,
            bonus_pts: m.bonus_pts + bell_add,
            phase: phase,
            boosted: m.boosted,
            notice: step_notice,
            cues: c3,
        }
    }
}

tick : Model -> Model
tick = |m| {
    if m.phase != "in_progress" or m.paused or m.show_help or (m.ticks == 0 and m.pending == "") {
        m
    } else {
        target = stage_depth(m.stage)
        flood_at = flood_limit(m)
        key = if m.pending == "" { "." } else { RocText.text_of(List.take_first(Str.to_utf8(m.pending), 1)) }
        rest = if m.pending == "" { "" } else { RocText.text_of(List.drop_first(Str.to_utf8(m.pending), 1)) }
        ticks = m.ticks + 1
        wind = wind_wave_shift(m, ticks)
        base_x =
            if key == "a" and m.x > 0 { m.x - 1 }
            else if key == "d" and m.x < 8 { m.x + 1 }
            else if (key == "." or key == "w") and wind == 1 and m.x < 8 { m.x + 1 }
            else if (key == "." or key == "w") and wind == 2 and m.x > 0 { m.x - 1 }
            else { m.x }
        boost = key == "x" and m.gusts > 0
        gusts = if boost { m.gusts - 1 } else { m.gusts }
        combo =
            if key == "s" or boost { clamp(m.combo + 1, 1, 6) }
            else { 0 }
        tick_notice =
            if key == "x" and m.gusts == 0 { "X fizzled: no gust held - drifted 1 row instead" }
            else if (key == "a" and m.x == 0) or (key == "d" and m.x == 8) { "Edge of the shaft - stayed in lane ${m.x.to_str()}" }
            else { "" }
        c_init =
            if boost { ["gust"] }
            else if key == "s" { ["dive"] }
            else if wind > 0 { ["wave"] }
            else if m.ticks == 0 { ["start"] }
            else { [] }
        first = step({ ..m, x: base_x, gusts: gusts, boosted: boost, notice: tick_notice, cues: c_init })
        end_pos = if boost { step(step(first)) } else if key == "s" { step(first) } else { first }
        # Combo points bank only when the chain actually collects a gust, so
        # holding S/X forever cannot farm score without taking a pickup.
        banked = m.stage >= 2 and combo >= 2 and end_pos.caught > m.caught
        combo_add = if banked { 15 * combo } else { 0 }
        next_wisp = step_wisp(end_pos, ticks)
        next_wave = clamp(m.stage + (if end_pos.depth >= target / 2 { 1 } else { 0 }), 1, 4)
        # Reaching the drain on the flood beat itself is a clutch landing,
        # not a flood-out; only a crash on that beat still loses.
        phase =
            if end_pos.phase == "crashed" { "crashed" }
            else if end_pos.depth >= target { if end_pos.gusts > 0 { "landed" } else { "grounded" } }
            else if ticks >= flood_at { "flooded" }
            else { "in_progress" }
        c_bank = if banked { push_cue(end_pos.cues, "combo") } else { end_pos.cues }
        c_final =
            if phase == "landed" or phase == "grounded" { push_cue(c_bank, "win") }
            else if phase == "crashed" or phase == "flooded" { push_cue(c_bank, "loss") }
            else { c_bank }
        next_tape = append_tape(m.tape, key)
        {
            ..end_pos,
            ticks: ticks,
            combo: combo,
            wave: next_wave,
            wisp_x: next_wisp.x,
            wisp_y: next_wisp.y,
            bonus_pts: end_pos.bonus_pts + combo_add,
            phase: phase,
            pending: rest,
            tape: next_tape,
            cues: c_final,
        }
    }
}

append_tape : Str, Str -> Str
append_tape = |tape, key| {
    cand = "${tape}${key}"
    if List.len(Str.to_utf8(cand)) <= max_tape_bytes { cand } else { tape }
}

command : Str -> Bool
command = |key| key == "a" or key == "d" or key == "w" or key == "s" or key == "x"

score : Model -> U64
score = |m| {
    flood_at = flood_for(m.stage, m.loop)
    left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
    # Landing bonus pays more on Hard and in later loops (loop bonus capped
    # at +4 so endless loops cannot inflate score); Normal loop 1 keeps the
    # classic 5/beat so the seed-zero oracle stays 415. Mercy beats pay no
    # bonus. Hints cost 25 each; unpaid hint debt from a Restart or stage
    # jump is charged here too, so assist knowledge is never free.
    loop_bonus = if m.loop <= 1 { 0 } else if m.loop - 1 > 4 { 4 } else { m.loop - 1 }
    per_beat = (if m.difficulty == 1 { 3 } else if m.difficulty == 3 { 8 } else { 5 }) + loop_bonus
    bonus = if m.phase == "landed" { per_beat * left } else { 0 }
    raw = 10 * m.depth + 25 * m.gusts + 10 * m.caught + m.bonus_pts + bonus
    cost = 25 * m.hints + m.hint_debt
    if raw >= cost { raw - cost } else { 0 }
}

# Grade for the stage just finished, from points earned this stage (score
# minus the carry brought in) against 10/depth par. Rough landings cap at B;
# a crash or flood-out is an F however deep it got.
grade : Model -> Str
grade = |m|
    if m.phase == "crashed" or m.phase == "flooded" {
        "F"
    } else if m.phase == "landed" or m.phase == "grounded" {
        earned = if score(m) >= m.carry_pts { score(m) - m.carry_pts } else { 0 }
        ratio = earned * 100 / (10 * stage_depth(m.stage))
        base =
            if ratio >= 130 { "S" }
            else if ratio >= 110 { "A" }
            else if ratio >= 90 { "B" }
            else if ratio >= 70 { "C" }
            else { "D" }
        if m.phase == "grounded" and (base == "S" or base == "A") { "B" } else { base }
    } else {
        "-"
    }

# --- Input handling (Pause/Help/Esc safe) ------------------------------------
is_escape : Str -> Bool
is_escape = |key|
    key == "Escape" or key == "esc" or key == "ESC" or Str.to_utf8(key) == [27]

trim_str : Str -> Str
trim_str = |raw| {
    bytes = Str.to_utf8(raw)
    lead = List.fold(bytes, { n: 0, done: Bool.False }, |acc, b|
        if acc.done { acc }
        else if b == 32 or b == 9 { { n: acc.n + 1, done: Bool.False } }
        else { { n: acc.n, done: Bool.True } })
    kept = List.fold(bytes, { i: 0, keep: 0 }, |acc, b|
        if b == 32 or b == 9 { { i: acc.i + 1, keep: acc.keep } }
        else { { i: acc.i + 1, keep: acc.i + 1 } })
    if kept.keep <= lead.n {
        ""
    } else {
        RocText.text_of(List.sublist(bytes, { start: lead.n, len: kept.keep - lead.n }))
    }
}

# Every Buttons label works typed exactly as shown: case-insensitive,
# bracketed or bare, plus arrows/WASD and plain word aliases for terminals.
normalize_key : Str -> Str
normalize_key = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) > 512 {
        ""
    } else if is_escape(raw) {
        "escape"
    } else if raw == "ArrowLeft" or raw == "←" or bytes == [27, 91, 68] {
        "a"
    } else if raw == "ArrowRight" or raw == "→" or bytes == [27, 91, 67] {
        "d"
    } else if raw == "ArrowUp" or raw == "↑" or bytes == [27, 91, 65] {
        "w"
    } else if raw == "ArrowDown" or raw == "↓" or bytes == [27, 91, 66] {
        "s"
    } else if raw == "\n" or raw == "\r" {
        "enter"
    } else if raw == " " {
        "space"
    } else {
        lowered = RocText.text_of(List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
        trimmed = trim_str(lowered)
        tbytes = Str.to_utf8(trimmed)
        bare =
            if List.len(tbytes) >= 2 and (List.first(tbytes) ?? 0) == 91 and (List.get(tbytes, List.len(tbytes) - 1) ?? 0) == 93 {
                trim_str(RocText.text_of(List.sublist(tbytes, { start: 1, len: List.len(tbytes) - 2 })))
            } else {
                trimmed
            }
        if bare == "left" { "a" }
        else if bare == "right" { "d" }
        else if bare == "up" or bare == "drift" { "w" }
        else if bare == "down" or bare == "dive" { "s" }
        else if bare == "gust" or bare == "blast" { "x" }
        else if bare == "hint" { "i" }
        else if bare == "skill" { "v" }
        else if bare == "stage 1" or bare == "stage1" { "1" }
        else if bare == "stage 2" or bare == "stage2" { "2" }
        else if bare == "stage 3" or bare == "stage3" { "3" }
        else if bare == "next loop" or bare == "next stage" { "next" }
        else if bare == "restart run" { "restart" }
        else if bare == "close help" { "close" }
        else if bare == "esc" { "escape" }
        else { bare }
    }
}

queue : Model, Str -> Model
queue = |m, key|
    if m.phase == "in_progress" and !m.paused and !m.show_help and command(key) and List.len(Str.to_utf8(m.pending)) < max_pending_bytes {
        { ..m, pending: "${m.pending}${key}", notice: "" }
    } else if m.phase == "in_progress" and !m.paused and !m.show_help and command(key) {
        { ..m, notice: "Queue full (3 deep) - that move was dropped" }
    } else {
        m
    }

# Paid hint: simulate each candidate move one beat and name the best survivor.
hint_suggestion : Model -> Str
hint_suggestion = |m| {
    cands = if m.gusts > 0 { ["w", "a", "d", "s", "x"] } else { ["w", "a", "d", "s"] }
    best = List.fold(cands, { key: "w", value: 0, depth: m.depth, gusts: m.gusts }, |acc, k| {
        sim = tick(queue({ ..m, pending: "", notice: "" }, k))
        value =
            if sim.phase == "crashed" or sim.phase == "flooded" { 0 }
            else {
                sim.depth * 10 + sim.gusts * 25 + (if sim.bonus_pts >= m.bonus_pts { sim.bonus_pts - m.bonus_pts } else { 0 })
                + (if sim.phase == "landed" { 500 } else if sim.phase == "grounded" { 200 } else { 0 })
            }
        if value > acc.value { { key: k, value: value, depth: sim.depth, gusts: sim.gusts } } else { acc }
    })
    label = if best.key == "a" { "A" } else if best.key == "d" { "D" } else if best.key == "s" { "S" } else if best.key == "x" { "X" } else { "W" }
    if best.value == 0 {
        "Hint (-25 pts, ${(m.hints + 1).to_str()}/3): no safe move next beat - Retry after the crash keeps your setup"
    } else {
        "Hint (-25 pts, ${(m.hints + 1).to_str()}/3): press ${label} next - reaches depth ${best.depth.to_str()} holding ${best.gusts.to_str()} gust(s)"
    }
}

clock : Str -> Bool
clock = |key|
    if !Str.starts_with(key, "{") or List.len(Str.to_utf8(key)) > 512 {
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

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, ev), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw_key| {
    key = normalize_key(raw_key)
    # Host clock deliveries tick (JSON payload or bare tick token); they are
    # not Buttons and cannot be queued as steering.
    is_clock = key == "tick" or key == "time.tick" or clock(raw_key)
    if List.len(Str.to_utf8(raw_key)) > 512 {
        { ..m, notice: "ERROR: command too long - no move made; use the Buttons below" }
    } else if !is_clock and !known_command(key) {
        # Junk / wrong arity: loud ERROR, zero game-state change (notice only),
        # queued steering tokens are preserved untouched.
        { ..m, notice: "ERROR: Unknown command - no move made; use the Buttons below, or Help" }
    } else if key == "reset" or key == "restart" or key == "r" {
        # Restart the run from Stage 1, preserving seed and skill. Score and
        # mercy reset (no farming), but hint debt survives the restart.
        debt = carried_debt(m)
        {
            ..init_stage(m.shift, m.difficulty, 1, 0),
            hint_debt: debt,
            notice: if debt > 0 { "Restarted - hint debt of ${debt.to_str()} pts still charged" } else { "" },
        }
    } else if m.show_help {
        if key == "h" or key == "?" or key == "help" or key == "close" or key == "escape" or key == "enter" or key == "space" {
            close_cues = if m.paused or m.phase != "in_progress" or (m.ticks == 0 and m.pending == "") { [] } else { ["resume"] }
            { ..m, show_help: Bool.False, cues: close_cues }
        } else if is_clock {
            m
        } else {
            { ..m, notice: "Help is open - press Close (or Restart) first" }
        }
    } else if key == "h" or key == "?" or key == "help" {
        { ..m, show_help: Bool.True, cues: ["help"] }
    } else if m.paused {
        if key == "p" or key == "pause" or key == "resume" or key == "escape" or key == "enter" or key == "space" {
            { ..m, paused: Bool.False, phase: "in_progress", cues: ["resume"] }
        } else if is_clock {
            m
        } else {
            { ..m, notice: "Paused - Resume, Help, or Restart" }
        }
    } else if key == "p" or key == "pause" or key == "escape" {
        if m.phase == "in_progress" {
            { ..m, paused: Bool.True, phase: "paused", cues: ["pause"] }
        } else {
            { ..m, notice: "Pause only works during a dive - Retry, Next, or Restart" }
        }
    } else if key == "resume" {
        { ..m, notice: "Not paused - the dive is already running" }
    } else if key == "close" {
        { ..m, notice: "Help is not open - press Help to read it" }
    } else if m.phase == "landed" or m.phase == "grounded" {
        if key == "n" or key == "next" or key == "enter" or key == "space" {
            if m.stage < max_stage {
                { ..init_stage(m.shift, m.difficulty, m.stage + 1, score(m)), loop: m.loop, cues: ["start"] }
            } else {
                # Grand clear loops into a harder storm instead of dead-ending.
                {
                    ..init_stage(m.shift, m.difficulty, 1, score(m)),
                    loop: m.loop + 1,
                    notice: "Loop ${(m.loop + 1).to_str()}: flood 2 beats sooner, clock faster - carry ${score(m).to_str()} pts",
                    cues: ["start"],
                }
            }
        } else if key == "t" or key == "retry" {
            { ..init_stage(m.shift, m.difficulty, m.stage, m.carry_pts), loop: m.loop, hints: m.hints, hint_debt: m.hint_debt, mercy: m.mercy, notice: "Retry Stage ${m.stage.to_str()} - carry ${m.carry_pts.to_str()} pts preserved", cues: ["start"] }
        } else if is_clock {
            m
        } else {
            { ..m, notice: "Stage clear (grade ${grade(m)}) - Next, Retry for a better grade, or Restart" }
        }
    } else if m.phase == "crashed" or m.phase == "flooded" {
        if key == "t" or key == "retry" or key == "enter" or key == "space" {
            { ..init_stage(m.shift, m.difficulty, m.stage, m.carry_pts), loop: m.loop, hints: m.hints, hint_debt: m.hint_debt, mercy: 2, notice: "Retry Stage ${m.stage.to_str()} - mercy: flood +2 beats (no bonus for them), carry/hints/debt preserved", cues: ["start"] }
        } else if is_clock {
            m
        } else {
            { ..m, notice: "Dive over (grade F) - Retry this stage or Restart the run" }
        }
    } else if key == "v" {
        if fresh_run(m) {
            next_diff = 1 + m.difficulty % 3
            { ..m, difficulty: next_diff, notice: "Skill: ${level_name(next_diff)}" }
        } else {
            { ..m, notice: "Skill is locked once the run starts - Restart to change it" }
        }
    } else if key == "1" or key == "2" or key == "3" {
        if fresh_run(m) {
            target = if key == "1" { 1 } else if key == "2" { 2 } else { 3 }
            { ..init_stage(m.shift, m.difficulty, target, 0), hint_debt: carried_debt(m), notice: "Stage ${target.to_str()}: ${stage_name(target)} selected", cues: ["start"] }
        } else {
            { ..m, notice: "Stage jump only on a fresh run - finish or Restart first" }
        }
    } else if key == "i" {
        if Str.starts_with(m.notice, "Hint (-25") and Str.contains(m.notice, "already shown") {
            m
        } else if Str.starts_with(m.notice, "Hint (-25") {
            { ..m, notice: "${m.notice} (already shown - no extra charge)" }
        } else if m.hints >= 3 {
            { ..m, notice: "Hint cap reached (3/3 this stage) - no charge" }
        } else if m.pending != "" {
            { ..m, notice: "Hint waits until queued moves clear - no charge" }
        } else {
            { ..m, hints: m.hints + 1, notice: hint_suggestion(m), cues: ["hint"] }
        }
    } else if key == "n" or key == "next" {
        { ..m, notice: "Next unlocks after you land - reach the drain (=) first" }
    } else if key == "t" or key == "retry" {
        { ..m, notice: "Retry unlocks after a landing, crash, or flood - Restart resets the run" }
    } else if command(key) {
        queue(m, key)
    } else if key == "enter" or key == "space" {
        queue(m, "w")
    } else if is_clock {
        if clock(raw_key) or m.ticks > 0 or m.pending != "" {
            tick(m)
        } else {
            { ..m, notice: "Queue a move (A/D/W/S/X) to start the flood clock" }
        }
    } else {
        { ..m, notice: "ERROR: Unknown command - no move made; use the Buttons below, or Help" }
    }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.phase != "in_progress" or m.paused or m.show_help or (m.ticks == 0 and m.pending == "") {
        "{}"
    } else {
        "{\"v\":1,\"subscribe\":[\"time.tick:${tick_ms(m).to_str()}\"],\"requests\":[]}"
    }

# --- Multi-track chiptune MML (verified against audio-bridge.mjs parseMml) ---
music_mml : Model -> Str
music_mml = |m| {
    flood_at = flood_limit(m)
    left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
    if m.stage == 1 {
        if left <= 6 and m.ticks > 0 {
            "T158O4L8V12[D F A >C< B A G F]2[E G B >D< C B A G]2"
        } else {
            "T132O4L8V11[C E G >C< A G E D]2[D F A >D< B G E R]2"
        }
    } else if m.stage == 2 {
        "T148O3L8V12[E B >E G< F# >C# F# A<]2[D A >D F#< G >D< B G]2"
    } else {
        if left <= 7 {
            "T172O4L16V13[A >C E G< F# A >D F#< G B >E G< E4 R4]2"
        } else {
            "T160O4L16V12[A >C E A< G B >D G< F A >C F< E G# B >E<]2"
        }
    }
}

intensity_lexeme : Model -> Str
intensity_lexeme = |m| {
    flood_at = flood_limit(m)
    left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
    if m.stage >= 3 or (left <= 5 and m.ticks > 0) { "0.92" }
    else if m.stage == 2 or m.depth >= 20 { "0.68" }
    else if m.combo >= 2 { "0.50" }
    else { "0.32" }
}

# --- Declarative scene payload (scene-canvas.mjs compatible) -----------------
scene_json : Model -> RocJson
scene_json = |m| {
    target = stage_depth(m.stage)
    top = if m.depth + 8 < target { m.depth } else if target >= 8 { target - 8 } else { 0 }
    rows = List.map_with_index(List.repeat("", 9), |_z, i| {
        d = top + i
        cells = List.map_with_index(List.repeat("", 9), |_v, x| {
            ch = shaft_stage(m.stage, m.shift, x, d)
            if ch == "#" { "#" } else if ch == "=" { "=" } else { "." }
        })
        RocJson.String(Str.join_with(cells, ""))
    })
    tile_layer = RocJson.Object([
        { key: "name", value: RocJson.String("shaft") },
        { key: "w", value: RocJson.Number("9") },
        { key: "h", value: RocJson.Number("9") },
        { key: "rows", value: RocJson.Array(rows) },
        {
            key: "tileColors",
            value: RocJson.Object([
                { key: "#", value: RocJson.String(if m.stage == 3 { "#516f91" } else { "#456776" }) },
                { key: "=", value: RocJson.String("#ffc854") },
                { key: ".", value: RocJson.String(if m.stage == 3 { "#081932" } else { "#0c2542" }) },
            ]),
        },
    ])
    pickup_ents = List.fold(List.map_with_index(List.repeat(0, 9), |_z, i| top + i), [], |acc, d|
        List.fold(List.map_with_index(List.repeat(0, 9), |_v, x| x), acc, |inner, x| {
            ch = shaft_stage(m.stage, m.shift, x, d)
            if is_pendulum(m, x, d, m.ticks) {
                List.append(
                    inner,
                    RocJson.Object([
                        { key: "kind", value: RocJson.String("hazard") },
                        { key: "role", value: RocJson.String("hazard") },
                        { key: "x", value: RocJson.Number(x.to_str()) },
                        { key: "y", value: RocJson.Number((d - top).to_str()) },
                        { key: "tint", value: RocJson.String("#ff8f62") },
                        { key: "telegraph", value: RocJson.Number("1") },
                    ]),
                )
            } else if ch == "^" {
                List.append(
                    inner,
                    RocJson.Object([
                        { key: "kind", value: RocJson.String("pickup") },
                        { key: "role", value: RocJson.String("pickup") },
                        { key: "x", value: RocJson.Number(x.to_str()) },
                        { key: "y", value: RocJson.Number((d - top).to_str()) },
                        { key: "tint", value: RocJson.String("#97ffef") },
                    ]),
                )
            } else if is_bell_at(m.stage, m.shift, x, d) and !List.contains(m.bells, bell_id(x, d)) {
                List.append(
                    inner,
                    RocJson.Object([
                        { key: "kind", value: RocJson.String("bell") },
                        { key: "role", value: RocJson.String("pickup") },
                        { key: "x", value: RocJson.Number(x.to_str()) },
                        { key: "y", value: RocJson.Number((d - top).to_str()) },
                        { key: "tint", value: RocJson.String("#ffc854") },
                    ]),
                )
            } else {
                inner
            }
        }))
    wisp_ents =
        if m.stage >= 2 and m.wisp_y >= top and m.wisp_y <= top + 8 {
            [
                RocJson.Object([
                    { key: "kind", value: RocJson.String("ghost") },
                    { key: "role", value: RocJson.String("enemy") },
                    { key: "x", value: RocJson.Number(m.wisp_x.to_str()) },
                    { key: "y", value: RocJson.Number((m.wisp_y - top).to_str()) },
                    { key: "tint", value: RocJson.String("#ff7ca6") },
                    { key: "angry", value: RocJson.Bool(Bool.True) },
                ]),
            ]
        } else {
            []
        }
    entities = List.concat(pickup_ents, wisp_ents)
    flood_beams =
        if m.ticks > 0 {
            flood_at = flood_limit(m)
            ratio = if m.ticks >= flood_at { 3 } else if m.ticks * 2 >= flood_at { 2 } else { 1 }
            [
                RocJson.Object([
                    { key: "kind", value: RocJson.String("glow") },
                    { key: "x", value: RocJson.Number("0") },
                    { key: "y", value: RocJson.Number((9 - ratio).to_str()) },
                    { key: "w", value: RocJson.Number("9") },
                    { key: "h", value: RocJson.Number(ratio.to_str()) },
                    { key: "color", value: RocJson.String("#00bbdd") },
                    { key: "alpha", value: RocJson.Number("0.32") },
                ]),
            ]
        } else {
            []
        }
    bolt_beams =
        if m.stage >= 3 and (lightning_telegraph(m, lightning_lane(m, m.ticks), m.ticks) or lightning_active(m, lightning_lane(m, m.ticks), m.ticks)) {
            [
                RocJson.Object([
                    { key: "kind", value: RocJson.String("beam") },
                    { key: "x", value: RocJson.Number(lightning_lane(m, m.ticks).to_str()) },
                    { key: "y", value: RocJson.Number("0") },
                    { key: "w", value: RocJson.Number("1") },
                    { key: "h", value: RocJson.Number("9") },
                    { key: "color", value: RocJson.String(if m.ticks % 4 == 3 { "#fff6a0" } else { "#ff8f62" }) },
                    { key: "alpha", value: RocJson.Number(if m.ticks % 4 == 3 { "0.65" } else { "0.28" }) },
                ]),
            ]
        } else {
            []
        }
    py = if m.depth >= top { m.depth - top } else { 0 }
    particles = if m.boosted or List.contains(m.cues, "bell") {
        [
            RocJson.Object([
                { key: "x", value: RocJson.Number(m.x.to_str()) },
                { key: "y", value: RocJson.Number(py.to_str()) },
                { key: "size", value: RocJson.Number("0.9") },
                { key: "color", value: RocJson.String(if List.contains(m.cues, "bell") { "#ffc854" } else { "#97ffef" }) },
                { key: "shape", value: RocJson.String("ring") },
            ]),
        ]
    } else {
        []
    }
    RocJson.Object([
        { key: "w", value: RocJson.Number("9") },
        { key: "h", value: RocJson.Number("9") },
        { key: "stage", value: RocJson.Number(m.stage.to_str()) },
        { key: "zone", value: RocJson.String("arcade") },
        { key: "theme", value: RocJson.String("tide") },
        { key: "bg", value: RocJson.String(if m.stage == 3 { "#061026" } else { "#061730" }) },
        { key: "starfield", value: RocJson.Bool(Bool.False) },
        { key: "layers", value: RocJson.Array([tile_layer]) },
        {
            key: "player",
            value: RocJson.Object([
                { key: "kind", value: RocJson.String("player") },
                { key: "role", value: RocJson.String("player") },
                { key: "x", value: RocJson.Number(m.x.to_str()) },
                { key: "y", value: RocJson.Number(py.to_str()) },
                { key: "shield", value: RocJson.Bool(m.gusts > 0) },
                { key: "tint", value: RocJson.String(if m.boosted { "#fff6a0" } else { "#25b991" }) },
            ]),
        },
        { key: "entities", value: RocJson.Array(entities) },
        { key: "beams", value: RocJson.Array(List.concat(flood_beams, bolt_beams)) },
        { key: "particles", value: RocJson.Array(particles) },
    ])
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = score(m).to_str()
    d = m.depth.to_str()
    mml = music_mml(m)
    is_boss = m.stage >= 3
    cue_vals = List.map(m.cues, |c| RocJson.String(c))
    encode_or_fallback(
        RocJson.Object([
            { key: "depth", value: RocJson.Number(d) },
            { key: "gusts", value: RocJson.Number(m.gusts.to_str()) },
            { key: "ticks", value: RocJson.Number(m.ticks.to_str()) },
            { key: "score", value: RocJson.Number(pts) },
            { key: "stage", value: RocJson.Number(m.stage.to_str()) },
            { key: "wave", value: RocJson.Number(m.wave.to_str()) },
            { key: "difficulty", value: RocJson.Number(m.difficulty.to_str()) },
            { key: "combo", value: RocJson.Number(m.combo.to_str()) },
            { key: "loop", value: RocJson.Number(m.loop.to_str()) },
            { key: "hints", value: RocJson.Number(m.hints.to_str()) },
            { key: "hint_debt", value: RocJson.Number(m.hint_debt.to_str()) },
            { key: "mercy", value: RocJson.Number(m.mercy.to_str()) },
            { key: "grade", value: RocJson.String(grade(m)) },
            { key: "notice", value: RocJson.String(m.notice) },
            { key: "paused", value: RocJson.Bool(m.paused) },
            { key: "cues", value: RocJson.Array(cue_vals) },
            { key: "audio_cues", value: RocJson.Array(cue_vals) },
            { key: "mml", value: RocJson.String(mml) },
            {
                key: "music",
                value: RocJson.Object([
                    { key: "theme", value: RocJson.String("arcade") },
                    { key: "boss", value: RocJson.Bool(is_boss) },
                    { key: "intensity", value: RocJson.Number(intensity_lexeme(m)) },
                    { key: "mml", value: RocJson.String(mml) },
                ]),
            },
            { key: "scene", value: scene_json(m) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("rain-diver") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("diver")]) },
                    { key: "outcome", value: RocJson.String(m.phase) },
                    { key: "score", value: RocJson.Number(pts) },
                    { key: "summary", value: RocJson.String("Depth ${d} S${m.stage.to_str()}, ${m.phase}") },
                ]),
            },
        ]),
    )
}

# --- View & Help Overlay -----------------------------------------------------
buttons : Model -> Str
buttons = |m|
    if m.show_help { "Buttons: [Close] [Restart]" }
    else if m.paused { "Buttons: [Resume] [Help] [Restart]" }
    else if (m.phase == "landed" or m.phase == "grounded") and m.stage < max_stage { "Buttons: [Next] [Retry] [Help] [Restart]" }
    else if m.phase == "landed" or m.phase == "grounded" { "Buttons: [Next Loop] [Retry] [Help] [Restart]" }
    else if m.phase == "crashed" or m.phase == "flooded" { "Buttons: [Retry] [Help] [Restart]" }
    else {
        # No dead buttons: [X] only while a gust is held to spend, [Hint]
        # only while a hint can actually be bought (not capped/queued/shown).
        x_btn = if m.gusts > 0 { " [X]" } else { "" }
        hint_btn = if m.hints < 3 and m.pending == "" and !Str.starts_with(m.notice, "Hint (-25") { " [Hint]" } else { "" }
        if fresh_run(m) {
            "Buttons: [A] [D] [W] [S]${x_btn}${hint_btn} [Pause] [Skill] [Stage 1] [Stage 2] [Stage 3] [Help] [Restart]"
        } else {
            "Buttons: [A] [D] [W] [S]${x_btn}${hint_btn} [Pause] [Help] [Restart]"
        }
    }

hint : Model -> Str
hint = |m| {
    target = stage_depth(m.stage)
    flood_at = flood_limit(m)
    left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
    # Grate geometry mirrors on odd seeds (shift == 1), so opening sides flip.
    side_far_right = if m.shift == 1 { "far left" } else { "far right" }
    side_far_left = if m.shift == 1 { "far right" } else { "far left" }
    side_left = if m.shift == 1 { "right of centre" } else { "left of centre" }
    side_right = if m.shift == 1 { "left of centre" } else { "right of centre" }
    if m.paused { "PAUSED - Resume, Help, or Restart" }
    else if m.phase == "landed" and m.stage < max_stage { "Soft landing (grade ${grade(m)})! Next: Stage ${(m.stage + 1).to_str()} (${stage_name(m.stage + 1)}), or Retry for a better grade" }
    else if m.phase == "landed" { "GRAND DIVE CLEAR (grade ${grade(m)})! Next Loop dives a harder storm" }
    else if m.phase == "flooded" { "Exit flooded (grade F). Retry this stage - setup and carry preserved" }
    else if m.phase == "crashed" { "Hit a hazard (grade F)! Retry this stage - setup and carry preserved" }
    else if m.phase == "grounded" and m.stage < max_stage { "Rough landing (grade ${grade(m)})! Next stage, or Retry holding a gust" }
    else if m.phase == "grounded" { "Rough landing (grade ${grade(m)})! Next Loop, or Retry holding a gust" }
    else if m.ticks == 0 { "Gather ^ and land holding one gust for a soft landing" }
    else if m.depth + 1 < target and shaft_stage(m.stage, m.shift, m.x, m.depth + 1) == "#" {
        "DANGER: Grate at ${(m.depth + 1).to_str()} in your lane - steer to the opening or hold a gust cushion"
    }
    else if m.stage >= 3 and lightning_active(m, m.x, m.ticks) { "DANGER: Lightning striking your lane this beat - move now!" }
    else if m.stage >= 3 and lightning_telegraph(m, m.x, m.ticks) { "DANGER: Lightning in your lane - move before it strikes!" }
    else if m.stage >= 2 and m.wisp_x == m.x and m.wisp_y > m.depth and m.wisp_y <= m.depth + 3 {
        "DANGER: Rain Wisp ahead in your lane - steer away"
    }
    else if is_pendulum(m, m.x, m.depth + 1, m.ticks) or is_pendulum(m, m.x, m.depth + 2, m.ticks) {
        "DANGER: Pendulum sweeping your lane just ahead"
    }
    else if left <= 3 { "DANGER: Flood seals the exit in ${left.to_str()} beat(s) - dive S/X now" }
    else if m.gusts == 0 { "Find ^ before the exit - no cushion, no soft landing!" }
    else if m.depth + 5 >= target { "Save a gust for landing at =" }
    else if m.stage >= 3 and m.depth >= 32 and m.depth < 36 { "Final grate at 36: opening ${side_far_right}, gust cushions #" }
    else if m.stage >= 2 and m.depth >= 26 and m.depth < 30 {
        if m.stage == 2 { "Final grate at 30: opening ${side_far_left}, gust cushions #" }
        else { "Grate at 30: opening ${side_far_left}" }
    }
    else if m.depth >= 20 and m.depth < 24 {
        if m.stage == 1 { "Final grate at 24: opening ${side_left}, gust cushions #" }
        else { "Grate at 24: opening ${side_left}" }
    }
    else if m.depth >= 12 and m.depth < 16 { "Grate at 16: opening ${side_right}" }
    else if m.depth >= 4 and m.depth < 8 { "Grate at 8: opening ${side_left}" }
    else if m.stage >= 2 and m.combo >= 2 { "Combo x${m.combo.to_str()} - collect ^ to bank it" }
    else { "X blasts through # for 3 rows" }
}

danger_text : Model -> Str
danger_text = |m| {
    target = stage_depth(m.stage)
    flood_at = flood_limit(m)
    left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
    if m.phase == "crashed" { "dive over - hazard hit (grade F)" }
    else if m.phase == "flooded" { "dive over - flood sealed the drain (grade F)" }
    else if m.phase == "landed" { "none - soft landing" }
    else if m.phase == "grounded" { "none - rough landing, no gust held" }
    else if m.paused { "clock frozen while paused; flood in ${left.to_str()} beat(s) on Resume" }
    else if m.depth + 1 < target and shaft_stage(m.stage, m.shift, m.x, m.depth + 1) == "#" { "grate at ${(m.depth + 1).to_str()} in your lane" }
    else if m.stage >= 3 and lightning_active(m, m.x, m.ticks) { "lightning striking your lane this beat" }
    else if m.stage >= 3 and lightning_telegraph(m, m.x, m.ticks) { "lightning telegraphed in your lane" }
    else if m.stage >= 2 and m.wisp_x == m.x and m.wisp_y > m.depth and m.wisp_y <= m.depth + 3 { "Rain Wisp ahead in your lane" }
    else if is_pendulum(m, m.x, m.depth + 1, m.ticks) or is_pendulum(m, m.x, m.depth + 2, m.ticks) { "pendulum sweeping your lane just ahead" }
    else if left <= 3 { "flood seals the drain in ${left.to_str()} beat(s)" }
    else if m.gusts == 0 and m.depth + 5 >= target { "no gust held near the drain - rough landing or worse" }
    else { "none in your lane this beat; flood in ${left.to_str()} beat(s)" }
}

row : Model, U64 -> Str
row = |m, depth| {
    cells = List.map_with_index(List.repeat("", 9), |_z, x|
        if m.x == x and m.depth == depth {
            if m.phase == "crashed" { "!" } else if m.boosted { "V" } else { "v" }
        } else if is_pendulum(m, x, depth, m.ticks) {
            "P"
        } else if m.stage >= 2 and m.wisp_x == x and m.wisp_y == depth {
            "W"
        } else if lightning_active(m, x, m.ticks) and depth > 4 {
            "!"
        } else if lightning_telegraph(m, x, m.ticks) and depth > 4 {
            "+"
        } else if is_bell_at(m.stage, m.shift, x, depth) and !List.contains(m.bells, bell_id(x, depth)) {
            if m.stage >= 3 and depth >= 34 { "$" } else { "B" }
        } else {
            shaft_stage(m.stage, m.shift, x, depth)
        })
    line = Str.join_with(cells, " ")
    pad = if depth < 10 { "0" } else { "" }
    "${pad}${depth.to_str()} | ${line} |"
}

view_help : Model -> Str
view_help = |m|
    Str.join_with(
        [
            "RAIN DIVER — HELP & LEGEND (S${m.stage.to_str()}: ${stage_name(m.stage)})",
            "+------------------------------------------------+",
            "| Goal: Reach the drain (=) before rising water  |",
            "| seals the exit! Land with >=1 gust (^) for a   |",
            "| soft landing bonus. 3 Storm Stages:            |",
            "|   1. Bell Shaft     (Updrafts, Grates, Bells)  |",
            "|   2. Squall Spire   (+ Crosswinds, P, Wisp AI) |",
            "|   3. Maelstrom Core (+ Dual P & Lightning !)   |",
            "|                                                |",
            "| Symbols: v/V Diver  # Grate  ^ Gust  B/$ Bell  |",
            "|   P Pendulum  W Wisp AI  ! Bolt  + Telegraph   |",
            "|                                                |",
            "| Tactics: A held gust cushions one hit. Chain   |",
            "|   S/X on Stages 2-3, collect ^ to bank Combo.  |",
            "|   Hint 25 pts, max 3/stage; debt survives      |",
            "|   Restart. Loss Retry: flood +2 mercy beats.   |",
            "|   keeps stage/skill/carry; clearing Stage 3    |",
            "|   loops a harder storm (flood sooner). Grade   |",
            "|   S/A/B/C/D by stage points; rough caps at B.  |",
            "|                                                |",
            "| Controls: AD/Arrows Steer  W Drift  S Dive     |",
            "|   X Gust Blast  I Hint  P/Esc Pause  H/? Help  |",
            "|   V Skill  1/2/3 Stage (fresh)  N Next         |",
            "|   T Retry stage  R Restart run (keeps skill)   |",
            "+------------------------------------------------+",
            "GOAL: reach = at depth ${stage_depth(m.stage).to_str()} before flood beat ${flood_limit(m).to_str()}, holding >=1 gust.",
            "SCORE: ${score(m).to_str()} pts  GRADE: ${grade(m)}  DANGER: ${danger_text(m)}",
            if m.notice == "" { "Press Close, H, ?, Enter, Space or Esc to close help." } else { "Notice: ${m.notice}" },
            buttons(m),
        ],
        "\n",
    )

view : Model -> Str
view = |m|
    if m.show_help {
        view_help(m)
    } else {
        target = stage_depth(m.stage)
        flood_at = flood_limit(m)
        top = if m.depth + 8 < target { m.depth } else if target >= 8 { target - 8 } else { 0 }
        rows = List.map_with_index(List.repeat("", 9), |_z, i| row(m, top + i))
        grid = Str.join_with(rows, "\n")
        left = if flood_at >= m.ticks { flood_at - m.ticks } else { 0 }
        queued = if m.pending == "" { "-" } else { m.pending }
        combo_txt = if m.stage >= 2 and m.combo >= 2 { "  Combo x${m.combo.to_str()} (bank on ^)" } else { "" }
        grade_txt = if m.phase == "in_progress" or m.phase == "paused" { "" } else { "  Grade ${grade(m)}" }
        notice_txt = if m.notice == "" { "" } else { "\nNotice: ${m.notice}" }
        mercy_txt = if m.mercy > 0 { " (incl. +${m.mercy.to_str()} mercy)" } else { "" }
        debt_txt = if m.hint_debt > 0 { "  Hint debt -${m.hint_debt.to_str()}" } else { "" }
        "RAIN DIVER  Loop ${m.loop.to_str()}  S${m.stage.to_str()}: ${stage_name(m.stage)}  ${m.depth.to_str()}/${target.to_str()}  ${score(m).to_str()} pts  W${m.wave.to_str()}${combo_txt}${grade_txt}\nGOAL: reach the drain (=) at depth ${target.to_str()} before flood beat ${flood_at.to_str()}${mercy_txt}, holding >=1 gust for a soft landing\nSCORE: ${score(m).to_str()} pts  GRADE: ${grade(m)}  DANGER: ${danger_text(m)}\n${grid}\nGusts ${m.gusts.to_str()}/3  Flood in ${left.to_str()}  Queued ${queued}  ${level_name(m.difficulty)}  Hints ${m.hints.to_str()}/3${debt_txt}\n${hint(m)}${notice_txt}\n${buttons(m)}\nArrows/WASD and typed words (left, dive, gust, hint) work too."
    }

# --- Snapshot & hardened overflow-safe Restore (R1/R2 legacy + R3 JSON) ------
snapshot : Model -> Str
snapshot = |m|
    if m.stage == 1 and m.difficulty == 2 and m.loop == 1 and m.hints == 0 and m.hint_debt == 0 and m.mercy == 0 and m.carry_pts == 0 and m.notice == "" and !m.paused and !m.show_help and m.bonus_pts == 0 and List.is_empty(m.bells) and List.len(Str.to_utf8(m.tape)) <= 24 {
        "R2${m.shift.to_str()}${List.len(Str.to_utf8(m.pending)).to_str()}${m.pending}${m.tape}"
    } else {
        bell_json = List.map(List.take_first(m.bells, max_bells_cap), |b| RocJson.Number(b.to_str()))
        cue_json = List.map(List.take_first(m.cues, max_cues_cap), |c| RocJson.String(c))
        payload = encode_or_fallback(
            RocJson.Object([
                { key: "v", value: RocJson.Number("3") },
                { key: "shift", value: RocJson.Number(m.shift.to_str()) },
                { key: "difficulty", value: RocJson.Number(m.difficulty.to_str()) },
                { key: "stage", value: RocJson.Number(m.stage.to_str()) },
                { key: "loop", value: RocJson.Number(m.loop.to_str()) },
                { key: "hints", value: RocJson.Number(m.hints.to_str()) },
                { key: "hint_debt", value: RocJson.Number(m.hint_debt.to_str()) },
                { key: "mercy", value: RocJson.Number(m.mercy.to_str()) },
                { key: "carry_pts", value: RocJson.Number(m.carry_pts.to_str()) },
                { key: "notice", value: RocJson.String(sanitize_notice(m.notice)) },
                { key: "x", value: RocJson.Number(m.x.to_str()) },
                { key: "depth", value: RocJson.Number(m.depth.to_str()) },
                { key: "gusts", value: RocJson.Number(m.gusts.to_str()) },
                { key: "caught", value: RocJson.Number(m.caught.to_str()) },
                { key: "ticks", value: RocJson.Number(m.ticks.to_str()) },
                { key: "combo", value: RocJson.Number(m.combo.to_str()) },
                { key: "wave", value: RocJson.Number(m.wave.to_str()) },
                { key: "wisp_x", value: RocJson.Number(m.wisp_x.to_str()) },
                { key: "wisp_y", value: RocJson.Number(m.wisp_y.to_str()) },
                { key: "bells", value: RocJson.Array(bell_json) },
                { key: "bonus_pts", value: RocJson.Number(m.bonus_pts.to_str()) },
                { key: "pending", value: RocJson.String(sanitize_cmds(m.pending, max_pending_bytes)) },
                { key: "tape", value: RocJson.String(sanitize_tape(m.tape)) },
                { key: "phase", value: RocJson.String(m.phase) },
                { key: "paused", value: RocJson.Bool(m.paused) },
                { key: "help", value: RocJson.Bool(m.show_help) },
                { key: "boosted", value: RocJson.Bool(m.boosted) },
                { key: "cues", value: RocJson.Array(cue_json) },
            ]),
        )
        "R3${payload}"
    }

play : Model, Str -> Model
play = |start, tape|
    List.fold(Str.to_utf8(tape), start, |m, b| tick(queue(m, RocText.text_of([b]))))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    version = RocText.text_of(List.take_first(bytes, 2))
    if version == "R3" {
        if List.len(bytes) > 4096 {
            init(0)
        } else {
            restore_json(RocText.text_of(List.drop_first(bytes, 2)))
        }
    } else if List.len(bytes) < 4 or List.len(bytes) > 31 or (version != "R1" and version != "R2") {
        init(0)
    } else {
        b2 = List.get(bytes, 2) ?? 0
        if b2 < 48 or b2 > 49 {
            init(0)
        } else {
            shift = byte_digit(b2)
            if version == "R1" {
                played = play(init(shift), RocText.text_of(List.drop_first(bytes, 4)))
                key = RocText.text_of(List.sublist(bytes, { start: 3, len: 1 }))
                m = queue(played, key)
                legacy = "R1${m.shift.to_str()}${key}${m.tape}"
                if legacy == text and (key == "." or command(key)) { m } else { init(0) }
            } else {
                b3 = List.get(bytes, 3) ?? 0
                count = if b3 >= 48 and b3 <= 51 { byte_digit(b3) } else { 9 }
                if count > 3 or List.len(bytes) < 4 + count {
                    init(0)
                } else {
                    queued = RocText.text_of(List.sublist(bytes, { start: 4, len: count }))
                    played = play(init(shift), RocText.text_of(List.drop_first(bytes, 4 + count)))
                    # The last tick can end a run with commands still buffered.
                    # Restoring those bytes is not a new input to a finished run.
                    # R2 is only emitted with an empty notice. Queuing input
                    # after a tick can have cleared its transient notice.
                    m = { ..played, pending: sanitize_cmds(queued, max_pending_bytes), notice: "" }
                    if snapshot(m) == text { m } else { init(0) }
                }
            }
        }
    }
}

expect snapshot(restore("R211wsxws")) == "R211wsxws"

restore_json : Str -> Model
restore_json = |text| {
    match RocJson.decode_bounded(text, 4096) {
        Err(_) => init(0)
        Ok(doc) =>
            if json_u64(doc, "v", 0) != 3 {
                init(0)
            } else {
                stage = clamp(json_u64(doc, "stage", 1), 1, max_stage)
                loop = clamp(json_u64(doc, "loop", 1), 1, 12)
                mercy = if json_u64(doc, "mercy", 0) >= 2 { 2 } else { 0 }
                target = stage_depth(stage)
                flood_at = flood_for(stage, loop) + mercy
                ticks = clamp(json_u64(doc, "ticks", 0), 0, flood_at)
                # At most 3 rows per beat (X blast), so depth cannot outrun ticks.
                depth = clamp(json_u64(doc, "depth", 0), 0, if 3 * ticks < target { 3 * ticks } else { target })
                raw_phase = json_str(doc, "phase", "in_progress")
                caught = clamp(json_u64(doc, "caught", 0), 0, 16)
                # Held gusts can never exceed gusts actually caught.
                gusts = clamp(json_u64(doc, "gusts", 0), 0, if caught < 3 { caught } else { 3 })
                # A landing phase is only honoured at the drain, with the
                # gust count that landing requires; forged wins reopen.
                phase_ok =
                    if raw_phase == "landed" and depth >= target and gusts > 0 { "landed" }
                    else if raw_phase == "grounded" and depth >= target and gusts == 0 { "grounded" }
                    else if raw_phase == "crashed" or raw_phase == "flooded" or raw_phase == "paused" { raw_phase }
                    else { "in_progress" }
                carry = clamp(json_u64(doc, "carry_pts", clamp(json_u64(doc, "bonus_pts", 0), 0, 20000)), 0, 20000)
                # bonus_pts starts at carry and only grows by bells/combo this
                # stage (bounded), never below carry.
                bonus = clamp(json_u64(doc, "bonus_pts", carry), carry, carry + 1200)
                paused_flag = json_bool(doc, "paused", Bool.False) or phase_ok == "paused"
                active = phase_ok == "in_progress" or phase_ok == "paused"
                phase =
                    if active and depth >= target { if gusts > 0 { "landed" } else { "grounded" } }
                    else if active and ticks >= flood_at { "flooded" }
                    else if paused_flag and phase_ok == "in_progress" { "paused" }
                    else { phase_ok }
                paused = phase == "paused"
                {
                    shift: clamp(json_u64(doc, "shift", 0), 0, 1),
                    difficulty: clamp(json_u64(doc, "difficulty", 2), 1, 3),
                    stage: stage,
                    loop: loop,
                    hints: clamp(json_u64(doc, "hints", 0), 0, 3),
                    hint_debt: clamp(json_u64(doc, "hint_debt", 0), 0, 300),
                    mercy: mercy,
                    carry_pts: carry,
                    notice: sanitize_notice(json_str(doc, "notice", "")),
                    x: clamp(json_u64(doc, "x", 4), 0, 8),
                    depth: depth,
                    gusts: gusts,
                    caught: caught,
                    ticks: ticks,
                    combo: clamp(json_u64(doc, "combo", 0), 0, 6),
                    wave: clamp(json_u64(doc, "wave", stage), 1, 4),
                    wisp_x: clamp(json_u64(doc, "wisp_x", if stage >= 2 { 1 } else { 9 }), 0, if stage >= 2 { 8 } else { 9 }),
                    wisp_y: clamp(json_u64(doc, "wisp_y", if stage >= 2 { 12 } else { 99 }), 0, if stage >= 2 { target } else { 99 }),
                    bells: decode_bells(doc),
                    bonus_pts: bonus,
                    pending: sanitize_cmds(json_str(doc, "pending", ""), max_pending_bytes),
                    tape: sanitize_tape(json_str(doc, "tape", "")),
                    phase: phase,
                    paused: paused,
                    show_help: json_bool(doc, "help", Bool.False),
                    boosted: json_bool(doc, "boosted", Bool.False),
                    cues: decode_cues(doc),
                    refused_caps: [],
                }
            }
    }
}

decode_bells : RocJson -> List(U64)
decode_bells = |doc|
    match RocJson.get(doc, "bells") {
        Err(_) => []
        Ok(val) => match RocJson.as_array(val) {
            Err(_) => []
            Ok(items) => List.fold(items, [], |acc, item| {
                bid = parse_json_u64(item, 0)
                valid = bid == 61 or bid == 67 or bid == 181 or bid == 187 or bid == 281 or bid == 287 or bid == 341 or bid == 347
                if !valid or List.contains(acc, bid) or List.len(acc) >= max_bells_cap { acc } else { List.append(acc, bid) }
            })
        }
    }

decode_cues : RocJson -> List(Str)
decode_cues = |doc|
    match RocJson.get(doc, "cues") {
        Err(_) => []
        Ok(val) => match RocJson.as_array(val) {
            Err(_) => []
            Ok(items) => List.fold(items, [], |acc, item|
                if List.len(acc) >= max_cues_cap {
                    acc
                } else {
                    match RocJson.as_string(item) {
                        Ok(s) => {
                            clean = sanitize_cue(s)
                            if clean == "" { acc } else { List.append(acc, clean) }
                        }
                        Err(_) => acc
                    }
                })
        }
    }

# --- Pure helpers (overflow-safe U64 parsing & sanitization) -----------------
clamp : U64, U64, U64 -> U64
clamp = |val, lo, hi| if val < lo { lo } else if val > hi { hi } else { val }

byte_digit : U8 -> U64
byte_digit = |b|
    match b {
        48 => 0
        49 => 1
        50 => 2
        51 => 3
        52 => 4
        53 => 5
        54 => 6
        55 => 7
        56 => 8
        57 => 9
        _ => 0
    }

parse_u64_safe : Str, U64 -> U64
parse_u64_safe = |text, fallback| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n == 0 or n > 18 {
        fallback
    } else if List.all(bytes, |b| b >= 48 and b <= 57) {
        List.fold(bytes, 0, |acc, b| acc * 10 + byte_digit(b))
    } else {
        fallback
    }
}

parse_json_u64 : RocJson, U64 -> U64
parse_json_u64 = |val, fallback|
    match RocJson.as_number(val) {
        Ok(s) => parse_u64_safe(s, fallback)
        Err(_) => fallback
    }

json_u64 : RocJson, Str, U64 -> U64
json_u64 = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => parse_json_u64(val, fallback)
        Err(_) => fallback
    }

json_str : RocJson, Str, Str -> Str
json_str = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => match RocJson.as_string(val) {
            Ok(s) => s
            Err(_) => fallback
        }
        Err(_) => fallback
    }

json_bool : RocJson, Str, Bool -> Bool
json_bool = |doc, key, fallback|
    match RocJson.get(doc, key) {
        Ok(val) => match RocJson.as_bool(val) {
            Ok(b) => b
            Err(_) => fallback
        }
        Err(_) => fallback
    }

sanitize_cmds : Str, U64 -> Str
sanitize_cmds = |raw, max_len| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), max_len), [], |acc, b|
        if b == 97 or b == 100 or b == 119 or b == 115 or b == 120 { List.append(acc, b) } else { acc })
    RocText.text_of(kept)
}

sanitize_tape : Str -> Str
sanitize_tape = |raw| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), max_tape_bytes), [], |acc, b|
        if b == 97 or b == 100 or b == 119 or b == 115 or b == 120 or b == 46 { List.append(acc, b) } else { acc })
    RocText.text_of(kept)
}

sanitize_cue : Str -> Str
sanitize_cue = |raw| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), 20), [], |acc, b|
        if (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 95 { List.append(acc, b) } else { acc })
    RocText.text_of(kept)
}

sanitize_notice : Str -> Str
sanitize_notice = |raw| {
    kept = List.fold(List.take_first(Str.to_utf8(raw), 140), [], |acc, b|
        if b >= 32 and b <= 126 { List.append(acc, b) } else { acc })
    RocText.text_of(kept)
}

encode_or_fallback : RocJson -> Str
encode_or_fallback = |val|
    match RocJson.encode(val) {
        Ok(text) => text
        Err(_) => "{}"
    }

# --- Named-Oracle Expect Tests -----------------------------------------------

# Oracle 1: Legacy contracts & seed-zero winning route (exact 415 score).
expect tick(init(0)) == init(0) and wants(init(0)) == "{}"
expect Str.contains(update(init(1), 1, "z").notice, "Unknown command")
expect update(init(1), 1, "?").show_help
expect update(queue(init(0), "s"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "s")
expect update(play(init(1), "s."), 1, "reset") == init(1)
expect {
    pending = queue(play(init(1), "s."), "a")
    restore(snapshot(pending)) == pending
}
expect Str.contains(update(finish, 1, "a").notice, "Stage clear") and update(finish, 1, "a").phase == "landed" and tick(finish) == finish and wants(finish) == "{}"
expect restore(snapshot(finish)) == finish and restore("${snapshot(finish)}.") == init(0)
expect restore("R10.s?") == init(0) and restore("R12.s") == init(0) and restore("R20.s") == init(0)
expect restore("R200${finish.tape}") == finish
expect {
    buffered = queue(queue(queue(init(0), "a"), "a"), "s")
    buffered.pending == "aas" and tick(buffered).pending == "as" and restore(snapshot(buffered)) == buffered
}
expect queue(queue(queue(queue(init(0), "a"), "a"), "a"), "a").pending == "aaa"
expect play(init(0), "ssss").depth == 8 and play(init(0), "ssss").gusts == 0 and play(init(0), "ssss").phase == "in_progress"
expect Str.contains(view(play(init(0), "ssssssssss")), "Final grate") or play(init(0), "ssssssssss").depth < 20

finish : Model
finish = play(init(0), "sssxsssxssxsss")

expect finish.phase == "landed" and finish.depth == 30 and finish.gusts == 1 and finish.ticks == 14
expect finish.caught == 4 and score(finish) == 415
expect play(init(0), "sssws").depth == 9
expect play(init(0), "sssx").depth == 9
expect play(init(0), "sssxsssx").gusts == 1
expect play(init(0), "sssxsssxssxsss").phase == play(init(1), "sssxsssxssxsss").phase
expect play(init(0), "sssxsssxssxsx").phase == "grounded"
expect play(init(0), "w......x.....x.....w....").phase == "flooded"

# Oracle 2: Pause & Help overlays freeze wants() and ticks, Escape closes Help first.
expect {
    started = play(init(0), "s")
    paused = update(started, 1, "p")
    after_tick = update(paused, 1, "tick")
    resumed = update(paused, 1, "Escape")
    paused.paused
    and paused.phase == "paused"
    and after_tick.ticks == started.ticks
    and wants(paused) == "{}"
    and !resumed.paused
    and resumed.phase == "in_progress"
    and Str.contains(wants(resumed), "time.tick:510")
}
expect {
    started = play(init(0), "s")
    helped = update(started, 1, "?")
    ticked = update(helped, 1, "tick")
    closed = update(helped, 1, "Escape")
    helped.show_help
    and ticked.ticks == started.ticks
    and wants(helped) == "{}"
    and Str.contains(view(helped), "HELP & LEGEND")
    and !closed.show_help
    and !closed.paused
}

# Oracle 3: Multi-stage progression unlocks waves, pendulum, wisp AI, and lightning.
expect {
    s2 = update(finish, 1, "n")
    s3 = update(init(0), 1, "3")
    s2.stage == 2 and s2.wave == 2 and s2.bonus_pts == 415 and is_pendulum(s2, pendulum_pos(s2, 0, 0).x, 12, 0)
    and s3.stage == 3 and s3.wave == 3 and lightning_active(s3, lightning_lane(s3, 3), 3)
}

# Oracle 4: Hardened R3 JSON restore clamps overflow/negative/malformed fields and enforces flood limit.
expect {
    bad_huge = restore("R3{\"v\":3,\"stage\":99,\"depth\":999,\"ticks\":99999999999999999999,\"gusts\":99,\"phase\":\"in_progress\",\"tape\":\"sa<script>\"}")
    bad_neg = restore("R3{\"v\":3,\"stage\":-1,\"difficulty\":-3,\"x\":-5,\"gusts\":-2,\"phase\":\"paused\"}")
    bad_flood = restore("R3{\"v\":3,\"stage\":1,\"ticks\":24,\"phase\":\"in_progress\"}")
    bad_flood_paused = restore("R3{\"v\":3,\"stage\":1,\"ticks\":24,\"paused\":true,\"phase\":\"in_progress\"}")
    bad_landed = restore("R3{\"v\":3,\"stage\":1,\"depth\":30,\"gusts\":1,\"caught\":4,\"ticks\":14,\"paused\":true,\"phase\":\"in_progress\"}")
    bad_grounded = restore("R3{\"v\":3,\"stage\":1,\"depth\":30,\"gusts\":0,\"ticks\":14,\"phase\":\"in_progress\"}")
    bad_huge.stage == 3 and bad_huge.depth == 0 and bad_huge.ticks == 0 and bad_huge.gusts == 0 and bad_huge.tape == "sas" and bad_huge.phase == "in_progress"
    and bad_neg.stage == 1 and bad_neg.difficulty == 2 and bad_neg.phase == "paused"
    and bad_flood.phase == "flooded"
    and bad_flood_paused.phase == "flooded" and !bad_flood_paused.paused and wants(bad_flood_paused) == "{}"
    and bad_landed.phase == "landed" and !bad_landed.paused and wants(bad_landed) == "{}"
    and bad_grounded.phase == "grounded" and wants(bad_grounded) == "{}"
}

# Oracle 5: Records emit valid arcade MML, JSON-escaped cues, waves, and declarative scene.
expect {
    rec = records(play(init(0), "s"))
    Str.contains(rec, "\"theme\":\"arcade\"")
    and Str.contains(rec, "\"mml\":\"T132")
    and Str.contains(rec, "\"wave\":1")
    and Str.contains(rec, "\"scene\":{")
    and Str.contains(rec, "\"audio_cues\":[")
}

# Oracle 6: Stage 2/3 snapshots roundtrip identically via R3 JSON format.
expect {
    s2 = play(update(finish, 1, "n"), "ss")
    Str.starts_with(snapshot(s2), "R3") and restore(snapshot(s2)) == s2
}

# Oracle 7: Wisp AI moves toward the diver on even ticks in Stage 2+.
expect {
    s2 = { ..init_stage(0, 2, 2, 0), x: 6, depth: 15, wisp_x: 1, wisp_y: 12 }
    next_w = step_wisp(s2, 2)
    next_w.x == 2 and next_w.y == 13
}

# Oracle 8: R resets cleanly while paused, and closing Help when not resuming gameplay omits "resume" cue.
expect {
    paused = update(play(init(0), "s"), 1, "p")
    reset_m = update(paused, 1, "r")
    help_paused = update(paused, 1, "?")
    closed_paused = update(help_paused, 1, "Escape")
    closed_title = update(update(init(0), 1, "?"), 1, "Escape")
    closed_won = update(update(finish, 1, "?"), 1, "Escape")
    reset_m == init(0)
    and !reset_m.paused
    and reset_m.phase == "in_progress"
    and closed_paused.paused
    and !List.contains(closed_paused.cues, "resume")
    and !List.contains(closed_title.cues, "resume")
    and !List.contains(closed_won.cues, "resume")
}

# Oracle 9: Stage 3 pendulum at (1, 28) on tick 9 takes precedence over Bell in scene_json (matching row()).
expect {
    s3 = { ..init_stage(0, 2, 3, 0), ticks: 9, depth: 24, x: 4 }
    rec = records(s3)
    Str.contains(row(s3, 28), "P")
    and Str.contains(rec, "\"kind\":\"hazard\",\"role\":\"hazard\",\"x\":1,\"y\":4")
    and !Str.contains(rec, "\"kind\":\"bell\",\"role\":\"pickup\",\"x\":1,\"y\":4")
}

# Oracle 10: Stage 3 lightning warning is not shadowed by gusts == 0, and grate hints match S2/S3 depths.
expect {
    bolt_warn = { ..init_stage(0, 2, 3, 0), ticks: 2, x: 1, depth: 6, gusts: 0 }
    s2_22 = { ..init_stage(0, 2, 2, 0), ticks: 8, x: 4, depth: 22, gusts: 1 }
    s2_28 = { ..init_stage(0, 2, 2, 0), ticks: 10, x: 4, depth: 28, gusts: 1 }
    s3_34 = { ..init_stage(0, 2, 3, 0), ticks: 12, x: 4, depth: 34, gusts: 1 }
    Str.contains(hint(bolt_warn), "Lightning")
    and !Str.contains(hint(s2_22), "Final grate")
    and Str.contains(hint(s2_22), "Grate at 24")
    and Str.contains(hint(s2_28), "Final grate at 30")
    and Str.contains(hint(s3_34), "Final grate at 36")
}

# Oracle 11: WIN to completion. Stage 2 route cushions the depth-30 grate and
# banks combo only on gust collects (75+90+90+90): 360+25+50+760+55 = 1250.
# Stage 3 steers through the 30/36 openings: 420+50+50+1535+45 = 2100, grade S,
# then Next Loop starts a harder storm (flood beat 22, 470 ms clock).
expect {
    s2_done = play(update(finish, 1, "n"), "sssxsssxssxssssss")
    s3_done = play(update(s2_done, 1, "n"), "sssxsssxssxsaasddddssss")
    loop2 = update(s3_done, 1, "[Next Loop]")
    s2_done.phase == "landed" and s2_done.depth == 36 and s2_done.ticks == 17 and score(s2_done) == 1250
    and s3_done.phase == "landed" and s3_done.depth == 42 and s3_done.gusts == 2 and s3_done.ticks == 23
    and score(s3_done) == 2100 and grade(s3_done) == "S"
    and Str.contains(view(s3_done), "Buttons: [Next Loop]")
    and loop2.loop == 2 and loop2.stage == 1 and loop2.carry_pts == 2100 and loop2.phase == "in_progress"
    and flood_limit(loop2) == 22 and tick_ms(loop2) == 470
    and restore(snapshot(loop2)) == loop2
}

# Oracle 12: LOSE to completion. Crash (aaaa into the depth-4 grate) and flood
# both grade F; Retry preserves stage, skill, loop, and carry; Restart keeps skill.
# Flood tape drifts (w) instead of blasting (x) at beat 20: the held gust
# cushions the depth-24 grate, but depth is only 28 when flood beat 24 hits.
# (With x there it reaches depth 30 on beat 24 -- a clutch landing, Oracle 16.)
expect {
    crashed = play(init(0), "aaaa")
    flooded = play(init(0), "w......x.....x.....w....")
    s2_crashed = play(update(finish, 1, "n"), "aaaa")
    hard_crashed = play({ ..init(0), difficulty: 3 }, "aaaa")
    crashed.phase == "crashed" and crashed.ticks == 4 and grade(crashed) == "F"
    and flooded.phase == "flooded" and flooded.ticks == 24 and flooded.depth == 28 and grade(flooded) == "F"
    and Str.contains(view(crashed), "Buttons: [Retry]")
    and update(crashed, 1, "[Retry]").phase == "in_progress"
    and update(flooded, 1, "retry").depth == 0
    and update(s2_crashed, 1, "t").stage == 2
    and update(s2_crashed, 1, "t").carry_pts == 415
    and update(hard_crashed, 1, "retry").difficulty == 3
    and update(hard_crashed, 1, "restart").difficulty == 3
    and update(hard_crashed, 1, "restart").stage == 1
    and update(play(init(0), "s"), 1, "r") == init(0)
}

# Oracle 13: GOAL/Buttons are declared verbatim and every label works typed:
# bracketed, upper-case, spaced, word alias, and arrow key alike.
expect {
    helped = update(init(0), 1, "help")
    paused = update(play(init(0), "s"), 1, "pause")
    Str.contains(view(init(0)), "GOAL: reach the drain")
    and Str.contains(view(init(0)), "Buttons: [A] [D] [W] [S] [Hint] [Pause] [Skill] [Stage 1] [Stage 2] [Stage 3] [Help] [Restart]")
    and update(init(0), 1, "[Stage 3]").stage == 3
    and update(init(0), 1, "SKILL").difficulty == 3
    and update(init(0), 1, " left ").pending == "a"
    and update(init(0), 1, "ArrowLeft").pending == "a"
    and update(finish, 1, "[Next]").stage == 2
    and Str.contains(view(helped), "Buttons: [Close] [Restart]")
    and !update(helped, 1, "close").show_help
    and Str.contains(view(paused), "Buttons: [Resume] [Help] [Restart]")
    and !update(paused, 1, "[Resume]").paused
}

# Oracle 14: No silent rejections - locked skill/stage/next, queue-full,
# X with no gust, shaft edge, pause/resume out of turn all explain themselves.
expect {
    started = play(init(0), "s")
    full = queue(queue(queue(queue(init(0), "a"), "a"), "a"), "a")
    fizzled = play(init(0), "x")
    edge = play({ ..init(0), x: 0, ticks: 1 }, "a")
    Str.contains(update(started, 1, "v").notice, "Skill is locked")
    and Str.contains(update(started, 1, "3").notice, "Stage jump only")
    and Str.contains(update(started, 1, "n").notice, "Next unlocks")
    and Str.contains(full.notice, "Queue full") and full.pending == "aaa"
    and fizzled.depth == 1 and Str.contains(fizzled.notice, "X fizzled")
    and edge.x == 0 and Str.contains(edge.notice, "Edge of the shaft")
    and Str.contains(update(finish, 1, "p").notice, "Pause only")
    and Str.contains(update(started, 1, "resume").notice, "Not paused")
    and restore(snapshot(update(init(0), 1, "z"))) == update(init(0), 1, "z")
}

# Oracle 15: Paid hint names the best simulated move (-25 pts, cap 3, free
# while moves are queued); combo cannot farm without collecting a gust.
expect {
    hinted = update(init(0), 1, "[Hint]")
    repeat_hint = update(hinted, 1, "i")
    capped = update(play(update(play(update(play(hinted, "w"), 1, "i"), "w"), 1, "i"), "w"), 1, "i")
    queued_hint = update(queue(init(0), "s"), 1, "i")
    farmed = play(update(finish, 1, "n"), "ssss")
    hinted.hints == 1 and Str.contains(hinted.notice, "press S next")
    and repeat_hint.hints == 1 and Str.contains(repeat_hint.notice, "already shown")
    and update(repeat_hint, 1, "i") == repeat_hint
    and score(play(hinted, "s")) == 30
    and capped.hints == 3 and Str.contains(capped.notice, "Hint cap")
    and queued_hint.hints == 0 and Str.contains(queued_hint.notice, "no charge")
    and farmed.combo == 4 and farmed.bonus_pts == 415
}

# Oracle 16: DANGER warnings, grades, difficulty landing bonus, clutch landing
# on the flood beat, cushion without free immunity, additive R3 restore.
expect {
    grate_danger = { ..init(0), depth: 7, ticks: 5, gusts: 0 }
    flood_danger = { ..init(0), depth: 10, ticks: 21, gusts: 1 }
    clutch = play({ ..init(0), depth: 28, ticks: 23, gusts: 1 }, "s")
    clutch_tape = play(init(0), "w......x.....x.....x....")
    cushioned = play({ ..init(0), depth: 7, ticks: 5, gusts: 1 }, "s")
    legacy_r3 = restore("R3{\"v\":3,\"stage\":2,\"bonus_pts\":415,\"phase\":\"in_progress\"}")
    Str.contains(hint(grate_danger), "DANGER: Grate at 8")
    and Str.contains(hint(flood_danger), "DANGER: Flood seals")
    and grade(finish) == "S"
    and grade(play(init(0), "sssxsssxssxsx")) == "B"
    and score({ ..finish, difficulty: 3 }) == 445
    and score({ ..finish, difficulty: 1 }) == 395
    and clutch.phase == "landed" and clutch.ticks == 24
    and clutch_tape.phase == "landed" and clutch_tape.ticks == 24 and clutch_tape.depth == 30 and clutch_tape.gusts == 1
    and cushioned.depth == 9 and cushioned.gusts == 0 and !cushioned.boosted
    and Str.contains(cushioned.notice, "cushion spent")
    and legacy_r3.loop == 1 and legacy_r3.hints == 0 and legacy_r3.carry_pts == 415 and legacy_r3.notice == ""
}

# Oracle 17: Junk is a loud ERROR with zero game-state change and strict
# arity; queued steering survives junk; SCORE/GRADE/DANGER lines are shown;
# no dead [X] button without a gust, [X] appears once one is held.
expect {
    started17 = play(init(0), "s")
    queued17 = queue(started17, "a")
    junk17 = update(queued17, 1, "a d")
    junk_words17 = update(started17, 1, "next please")
    empty17 = update(started17, 1, "   ")
    gusty17 = play(init(0), "s")
    Str.starts_with(junk17.notice, "ERROR:")
    and junk17.depth == queued17.depth and junk17.ticks == queued17.ticks
    and junk17.pending == "a" and junk17.phase == queued17.phase and score(junk17) == score(queued17)
    and Str.starts_with(junk_words17.notice, "ERROR:") and junk_words17.pending == ""
    and Str.starts_with(empty17.notice, "ERROR:")
    and Str.contains(view(init(0)), "SCORE: 0 pts  GRADE: -  DANGER:")
    and Str.contains(view(finish), "SCORE: 415 pts  GRADE: S  DANGER: none - soft landing")
    and !Str.contains(view(init(0)), "[X]")
    and Str.contains(view(gusty17), "[X]")
    and Str.contains(view(play(init(0), "aaaa")), "GRADE: F")
}

# Oracle 18: Hint debt survives Restart and stage jump (capped, charged in
# score, snapshot roundtrips); loss Retry grants +2 mercy flood beats that
# pay no landing bonus and do not stack; win loop bonus is capped.
expect {
    hinted18 = update(init(0), 1, "i")
    restarted18 = update(hinted18, 1, "restart")
    jumped18 = update(hinted18, 1, "[Stage 2]")
    crashed18 = play(init(0), "aaaa")
    mercy18 = update(crashed18, 1, "retry")
    mercy_crash18 = play(mercy18, "aaaa")
    mercy_again18 = update(mercy_crash18, 1, "retry")
    mercy_land18 = play(mercy18, "sssxsssxssxsss")
    restarted18.hint_debt == 25 and restarted18.hints == 0 and restarted18.stage == 1
    and score(play(restarted18, "sssxsssxssxsss")) == 390
    and jumped18.stage == 2 and jumped18.hint_debt == 25
    and restore(snapshot(restarted18)) == restarted18
    and mercy18.mercy == 2 and flood_limit(mercy18) == 26
    and Str.contains(mercy18.notice, "mercy: flood +2")
    and mercy_again18.mercy == 2 and flood_limit(mercy_again18) == 26
    and mercy_land18.phase == "landed" and score(mercy_land18) == 415
    and restore(snapshot(mercy18)) == mercy18
    and score({ ..finish, loop: 9 }) == score({ ..finish, loop: 5 })
}

# Oracle 19: Forged R3 bounds - landing phase without the drain reopens,
# bonus cannot outrun carry by more than stage earnings, bells must be
# real and unique, wisp cannot be parked off-shaft on Stage 2+.
expect {
    forged_win19 = restore("R3{\"v\":3,\"stage\":1,\"depth\":0,\"ticks\":0,\"phase\":\"landed\",\"bonus_pts\":50000,\"carry_pts\":0}")
    forged_bells19 = restore("R3{\"v\":3,\"stage\":2,\"bells\":[61,61,999,187],\"wisp_x\":9,\"wisp_y\":99,\"phase\":\"in_progress\"}")
    forged_debt19 = restore("R3{\"v\":3,\"stage\":1,\"hint_debt\":99999,\"mercy\":99,\"loop\":99,\"phase\":\"in_progress\"}")
    forged_win19.phase == "in_progress" and forged_win19.bonus_pts == 1200 and forged_win19.carry_pts == 0
    and forged_bells19.bells == [61, 187] and forged_bells19.wisp_x == 8 and forged_bells19.wisp_y == 36
    and forged_debt19.hint_debt == 300 and forged_debt19.mercy == 2 and forged_debt19.loop == 12
    and restore(snapshot(forged_bells19)) == forged_bells19
}

# Oracle 20: grate hints follow mirrored geometry on odd seeds.
expect {
    even20 = { ..init(0), depth: 5, ticks: 3, gusts: 1 }
    odd20 = { ..init(1), depth: 5, ticks: 3, gusts: 1 }
    Str.contains(hint(even20), "Grate at 8: opening left of centre")
    and Str.contains(hint(odd20), "Grate at 8: opening right of centre")
}

expect snapshot(restore("R213assw.dsws")) == "R213assw.dsws"

# Oracle 21: Endless loop progression preserves carried score, accelerates host tick_ms, and round-trips via snapshot/restore.
expect {
    l1 = init(0)
    l2 = { ..l1, loop: 2, carry_pts: 900 }
    restored = restore(snapshot(l2))
    l2.phase == "in_progress"
        and l2.loop == 2
        and l2.carry_pts == 900
        and tick_ms(l2) < tick_ms(l1)
        and restored.loop == 2
        and restored.carry_pts == 900
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = update(init(0), 1, "s")
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:510\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:510\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}
