import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

## Gravity Slalom: steer a probe through a course of gates using planetary
## gravity and at most three thrust pulses.
##
## The field is 48 by 24 cells; positions and velocities are integers in
## thousandths of a cell (per tick). Before launch the player picks one of
## 16 headings (22.5 degrees apart, 0 is east, 4 is north) and a power from
## 1 to 9 (60 thousandths of a cell per tick per step). A dotted preview
## shows the first 120 ticks of the coasting path, through the last gate.
##
## Each tick, every well in course order pulls the probe toward its centre
## with acceleration mass * 10^7 / r^2 (r in thousandths of a cell, at
## least one cell), split along x and y with integer division rounding
## toward zero; then the velocity is added to the position. Crossing a gate
## column inside its opening clears it; gates must be cleared in order.
## The flight ends when the last gate is cleared, the probe touches a well
## or leaves the field, or after the tick limit (600, shrinking
## from level 4).
##
## A pulse adds 120 thousandths of a cell per tick in one of 8 directions.
## Score: 100 per gate plus up to 49 progress points toward the next
## gate, plus 100 and 50 per unused pulse on arrival.
##
## Winning and taking NEXT banks the course score into the total, raises
## the level and shrinks the pulse allowance (3, then 2, then 1); from
## level 4 the tick limit also shrinks (540 down to a 120 floor). Losing
## and taking NEXT skips to the next course at the same level with nothing
## banked. A hint costs 50 once per course (reset/retry keep the charge,
## so a hinted launch cannot be kept for free by resetting): while aiming
## it sets a known pulse-free heading and power; in flight it names the
## pulse direction toward the next gate without firing it. A bare pulse
## never auto-aims: the direction must be chosen. Terminal flights are
## graded S (perfect score inside par) through F.

Pulse : { t : U64, d : U64 }

Model : {
    seed : U64,
    course : U64,
    aim : U64,
    power : U64,
    phase : Str,
    t : U64,
    px : I64,
    py : I64,
    vx : I64,
    vy : I64,
    gate : U64,
    pulses : U64,
    log : List(Pulse),
    paused : Bool,
    show_help : Bool,
    level : U64,
    total : U64,
    notice : Str,
    hint_used : Bool,
    endless_mode : Bool,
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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init, update: |st, ev| update(st, 1, ev), view }
}

## ---- the courses -----------------------------------------------------------------

unit : I64
unit = 1000

field_w : I64
field_w = 48

field_h : I64
field_h = 24

max_ticks : U64
max_ticks = 600

start_x : I64
start_x = 2

start_y : I64
start_y = 12

Well : { x : I64, y : I64, mass : I64, radius : I64 }

Gate : { x : I64, y0 : I64, y1 : I64 }

Course : { wells : List(Well), gates : List(Gate) }

## Four courses; the seed picks one. Each was laid along a coasting path,
## so every course can be flown without a pulse.
courses : List(Course)
courses = [
    {
        wells: [{ x: 14, y: 6, mass: 160, radius: 1 }, { x: 26, y: 18, mass: 220, radius: 2 }, { x: 37, y: 8, mass: 140, radius: 1 }],
        gates: [{ x: 11, y0: 4, y1: 8 }, { x: 21, y0: 3, y1: 7 }, { x: 31, y0: 3, y1: 7 }, { x: 42, y0: 12, y1: 16 }],
    },
    {
        wells: [{ x: 18, y: 12, mass: 260, radius: 2 }, { x: 33, y: 5, mass: 150, radius: 1 }, { x: 33, y: 19, mass: 150, radius: 1 }],
        gates: [{ x: 11, y0: 18, y1: 22 }, { x: 21, y0: 17, y1: 21 }, { x: 31, y0: 12, y1: 16 }, { x: 42, y0: 7, y1: 11 }],
    },
    {
        wells: [{ x: 12, y: 17, mass: 180, radius: 1 }, { x: 24, y: 7, mass: 240, radius: 2 }, { x: 36, y: 16, mass: 180, radius: 1 }],
        gates: [{ x: 11, y0: 21, y1: 23 }, { x: 21, y0: 19, y1: 23 }, { x: 31, y0: 10, y1: 14 }, { x: 42, y0: 3, y1: 7 }],
    },
    {
        wells: [{ x: 20, y: 12, mass: 300, radius: 2 }, { x: 36, y: 12, mass: 200, radius: 1 }],
        gates: [{ x: 11, y0: 0, y1: 3 }, { x: 21, y0: 0, y1: 3 }, { x: 31, y0: 9, y1: 13 }, { x: 42, y0: 10, y1: 14 }],
    },
]

course_of : U64 -> Course
course_of = |k| List.get(courses, k) ?? { wells: [], gates: [] }

## Cosine and sine of the 16 headings, in thousandths (y up).
cosines : List(I64)
cosines = [1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383, 0, 383, 707, 924]

sines : List(I64)
sines = [0, 383, 707, 924, 1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383]

cos_of : U64 -> I64
cos_of = |k| List.get(cosines, k) ?? 0

sin_of : U64 -> I64
sin_of = |k| List.get(sines, k) ?? 0

## ---- integer arithmetic ----------------------------------------------------------

abs : I64 -> I64
abs = |v| if v < 0 { 0 - v } else { v }

## c * k / 1000, rounding toward zero.
scaled : I64, I64 -> I64
scaled = |c, k| if c >= 0 { c * k / 1000 } else { 0 - (0 - c) * k / 1000 }

## The integer square root by bisection; values stay below 2^32.
root : I64 -> I64
root = |value| {
    bounds = List.fold(List.repeat(0, 17), { lo: 0, hi: 65536 }, |span, _k| {
        mid = (span.lo + span.hi) / 2
        if mid * mid > value { { lo: span.lo, hi: mid } } else { { lo: mid, hi: span.hi } }
    })
    bounds.lo
}

## The cell of a coordinate; anything left of or above the field is -1.
cell_of : I64 -> I64
cell_of = |v| if v < 0 { -1 } else { v / unit }

## ---- flight ------------------------------------------------------------------------

init : U64 -> Model
init = |seed| fresh(seed, 0, 5)

## Pulses per flight shrink as the level rises: 3, then 2, then 1.
pulses_for : U64 -> U64
pulses_for = |level| if level <= 1 { 3 } else if level == 2 { 2 } else { 1 }

## Escalation past the pulse floor: from level 4 the tick limit shrinks
## by 60 a level to a 120 floor (every known pulse-free flight lands in
## 53-91 ticks, so arrival stays possible; loitering in orbit does not).
tick_limit : U64 -> U64
tick_limit = |level| if level <= 3 { max_ticks } else if level >= 11 { 120 } else { max_ticks - 60 * (level - 3) }

## Par ticks per course for an S grade, just past the known pulse-free
## arrivals (53, 72, 77, 91).
par_of : U64 -> U64
par_of = |k| List.get([60, 80, 85, 100], k) ?? 100

fresh : U64, U64, U64 -> Model
fresh = |seed, aim, power| fresh_level(seed, aim, power, 1, 0)

fresh_level : U64, U64, U64, U64, U64 -> Model
fresh_level = |seed, aim, power, level, total| {
    seed: seed,
    course: seed % 4,
    aim: aim,
    power: power,
    phase: "aiming",
    t: 0,
    px: start_x * unit,
    py: start_y * unit,
    vx: 0,
    vy: 0,
    gate: 0,
    pulses: pulses_for(level),
    log: [],
    paused: Bool.False,
    show_help: Bool.False,
    level: level,
    total: total,
    notice: "",
    hint_used: Bool.False,
    endless_mode: Bool.False,
    refused_caps: [],
    difficulty: "normal",
}

## A known pulse-free launch for each course, in course order; the hint
## sets these while aiming.
solutions : List({ aim : U64, power : U64 })
solutions = [{ aim: 2, power: 4 }, { aim: 13, power: 6 }, { aim: 12, power: 8 }, { aim: 4, power: 5 }]

solution_of : U64 -> { aim : U64, power : U64 }
solution_of = |k| List.get(solutions, k) ?? { aim: 0, power: 5 }

launch : Model -> Model
launch = |m| {
    speed = 60 * m.power.to_i64_wrap()
    { ..m, phase: "flying", vx: scaled(cos_of(m.aim), speed), vy: 0 - scaled(sin_of(m.aim), speed), notice: "", show_help: Bool.False }
}

fire : Model, U64 -> Model
fire = |m, d| {
    { ..m, vx: m.vx + scaled(cos_of(2 * d), 120), vy: m.vy - scaled(sin_of(2 * d), 120), pulses: m.pulses - 1, log: List.append(m.log, { t: m.t, d }), notice: "", show_help: Bool.False }
}

## The pull of one well, added to an acceleration.
pull : { ax : I64, ay : I64 }, I64, I64, Well -> { ax : I64, ay : I64 }
pull = |acc, px, py, w| {
    dx = w.x * unit - px
    dy = w.y * unit - py
    d2 = dx * dx + dy * dy
    r2 = if d2 < unit * unit { unit * unit } else { d2 }
    den = r2 * root(r2)
    mx = w.mass * 10000000 * abs(dx) / den
    my = w.mass * 10000000 * abs(dy) / den
    { ax: if dx >= 0 { acc.ax + mx } else { acc.ax - mx }, ay: if dy >= 0 { acc.ay + my } else { acc.ay - my } }
}

touches : List(Well), I64, I64 -> Bool
touches = |wells, x, y| List.any(wells, |w| {
    dx = w.x * unit - x
    dy = w.y * unit - y
    dx * dx + dy * dy < w.radius * unit * w.radius * unit
})

step : Model -> Model
step = |m| {
    c = course_of(m.course)
    a = List.fold(c.wells, { ax: 0, ay: 0 }, |acc, w| pull(acc, m.px, m.py, w))
    vx = m.vx + a.ax
    vy = m.vy + a.ay
    nx = m.px + vx
    ny = m.py + vy
    gate = match List.get(c.gates, m.gate) {
        Ok(g) => {
            gx = g.x * unit
            crossed = (m.px < gx and gx <= nx) or (nx < gx and gx <= m.px)
            if crossed and ny >= g.y0 * unit and ny < (g.y1 + 1) * unit { m.gate + 1 } else { m.gate }
        }
        Err(_) => m.gate
    }
    t = m.t + 1
    phase = if gate == List.len(c.gates) {
        "arrived"
    } else if touches(c.wells, nx, ny) {
        "crashed"
    } else if nx < 0 or nx >= field_w * unit or ny < 0 or ny >= field_h * unit {
        "lost"
    } else if t >= tick_limit(m.level) {
        "lost"
    } else {
        "flying"
    }
    hit_obs = phase == "flying" and slalom_obstacle_at(m.course, cell_of(nx), cell_of(ny))
    scrub_obs = hit_obs and (m.endless_mode or m.difficulty != "normal")
    final_vx = if scrub_obs { vx * 85 / 100 } else { vx }
    final_vy = if scrub_obs { vy * 85 / 100 } else { vy }
    course_score = score({ ..m, px: nx, gate: gate, phase: phase })
    course_grade = grade_for(phase, gate, course_score, m.level, t, m.course)
    hint_note = if m.hint_used { ", hint -50" } else { "" }
    notice = if phase == "arrived" {
        "Arrived in ${t.to_str()} ticks (par ${par_of(m.course).to_str()}): score ${course_score.to_str()}/${max_score(m).to_str()}, grade ${course_grade} (gates ${(100 * gate).to_str()}, arrival and unused pulses ${(100 + 50 * m.pulses).to_str()}${hint_note}). NEXT banks ${course_score.to_str()} and raises the level; Retry reflys this course and forfeits the unbanked score."
    } else if phase == "crashed" {
        "Crashed into a well at tick ${t.to_str()}: score ${course_score.to_str()}/${max_score(m).to_str()}, grade ${course_grade}; ${gate.to_str()} gates is not banked. Retry reflys this course; NEXT skips ahead with nothing banked."
    } else if phase == "lost" {
        "Lost at tick ${t.to_str()}: score ${course_score.to_str()}/${max_score(m).to_str()}, grade ${course_grade}; ${gate.to_str()} gates is not banked. Retry reflys this course; NEXT skips ahead with nothing banked."
    } else if gate > m.gate {
        "Gate ${gate.to_str()} cleared."
    } else if hit_obs {
        "Grazed slalom obstacle at (${cell_of(nx).to_str()},${cell_of(ny).to_str()}) - speed scrubbed!"
    } else {
        m.notice
    }
    { ..m, px: nx, py: ny, vx: final_vx, vy: final_vy, gate: gate, t: t, phase: phase, notice: notice }
}

advance : Model, U64 -> Model
advance = |model, n| List.fold(RocList.range(0, n), model, |m, _k| if m.phase == "flying" { step(m) } else { m })

## The coasting path from the launch, as cells, for up to n ticks.
preview : Model, U64 -> List({ x : I64, y : I64 })
preview = |m, n| {
    walk = List.fold(RocList.range(0, n), { m: launch(m), cells: [] }, |acc, _k| {
        if acc.m.phase == "flying" {
            next = step(acc.m)
            { m: next, cells: List.append(acc.cells, { x: cell_of(next.px), y: cell_of(next.py) }) }
        } else {
            acc
        }
    })
    List.keep_if(walk.cells, |p| p.x >= 0 and p.x < field_w and p.y >= 0 and p.y < field_h)
}

## Course score; a used hint costs 50, floored at zero.
score : Model -> U64
score = |m| {
    progress = match List.get(course_of(m.course).gates, m.gate) {
        Ok(gt) => if m.px <= 0 { 0 } else if m.px >= gt.x * unit { 49 } else { (m.px * 49 / (gt.x * unit)).to_u64_wrap() }
        Err(_) => 0
    }
    base = 100 * m.gate + progress + (if m.phase == "arrived" { 100 + 50 * m.pulses } else { 0 })
    if m.hint_used and base >= 50 { base - 50 } else if m.hint_used { 0 } else { base }
}

## Best course score at this level: 400 gates + 100 arrival + 50 per
## pulse in the allowance (650, then 600, then 550).
max_score : Model -> U64
max_score = |m| 500 + 50 * pulses_for(m.level)

## Grade S-F. S is a perfect score inside par; each 50 points below the
## maximum drops a band to D. A crash/loss earns D only with 3 gates
## cleared, else F. Unfinished flights grade "-".
grade_for : Str, U64, U64, U64, U64, U64 -> Str
grade_for = |phase, gate, pts, level, t, course| {
    best = 500 + 50 * pulses_for(level)
    if phase == "arrived" {
        if pts >= best and t <= par_of(course) {
            "S"
        } else if pts + 50 >= best {
            "A"
        } else if pts + 100 >= best {
            "B"
        } else if pts + 150 >= best {
            "C"
        } else {
            "D"
        }
    } else if phase == "crashed" or phase == "lost" {
        if gate >= 3 { "D" } else { "F" }
    } else {
        "-"
    }
}

grade : Model -> Str
grade = |m| grade_for(m.phase, m.gate, score(m), m.level, m.t, m.course)

## ---- input ---------------------------------------------------------------------

## Button labels arrive as their bracketed text; update strips the
## brackets from every word first (so multi-word labels like [pulse 7]
## type verbatim), and this folds any surviving bracketed word onto the
## bare command so [Hint], [LAUNCH], [<] and friends all work.
canonical : Str -> Str
canonical = |word|
    if word == "[hint]" {
        "hint"
    } else if word == "[launch]" {
        "launch"
    } else if word == "[<]" {
        "<"
    } else if word == "[>]" {
        ">"
    } else if word == "[^]" {
        "^"
    } else if word == "[v]" {
        "v"
    } else if word == "[pause]" {
        "pause"
    } else if word == "[resume]" {
        "resume"
    } else if word == "[reset]" {
        "reset"
    } else if word == "[retry]" {
        "retry"
    } else if word == "[next]" {
        "next"
    } else if word == "[help]" {
        "help"
    } else if word == "[pulse]" {
        "pulse"
    } else if word == "[tick]" {
        "tick"
    } else if word == "[score]" {
        "score"
    } else {
        word
    }

## Compass aliases for pulse directions; 99 means not a compass word. The
## log always records the canonical numeric direction.
compass : Str -> U64
compass = |word|
    if word == "east" {
        0
    } else if word == "ne" or word == "northeast" or word == "north-east" {
        1
    } else if word == "north" {
        2
    } else if word == "nw" or word == "northwest" or word == "north-west" {
        3
    } else if word == "west" {
        4
    } else if word == "sw" or word == "southwest" or word == "south-west" {
        5
    } else if word == "south" {
        6
    } else if word == "se" or word == "southeast" or word == "south-east" {
        7
    } else {
        99
    }

direction_name : U64 -> Str
direction_name = |d| List.get(["east", "northeast", "north", "northwest", "west", "southwest", "south", "southeast"], d) ?? "east"

heading_name : U64 -> Str
heading_name = |k| List.get(["east", "east-northeast", "northeast", "north-northeast", "north", "north-northwest", "northwest", "west-northwest", "west", "west-southwest", "southwest", "south-southwest", "south", "south-southeast", "southeast", "east-southeast"], k) ?? "unknown"

## The pulse direction (of 8) from the probe toward the next gate's centre.
pulse_toward_gate : Model -> U64
pulse_toward_gate = |m| match List.get(course_of(m.course).gates, m.gate) {
    Ok(g) => heading_toward(g.x - cell_of(m.px), cell_of(m.py) - (g.y0 + g.y1) / 2, 2)
    Err(_) => 0
}

## Reset/retry works in every phase, keeping seed, heading, power, level
## and banked total. The hint charge stays with the course: keeping a
## hinted heading/power while dropping hint_used would make the hint free.
reset_model : Model -> Model
reset_model = |m| {
    hint_note = if m.hint_used { " Hint charge kept for this course." } else { "" }
    bank_note = if m.phase == "arrived" {
        " Unbanked score ${score(m).to_str()} forfeited; NEXT would have banked it."
    } else if m.gate > 0 {
        " Unbanked gate score ${score(m).to_str()} not banked."
    } else {
        ""
    }
    { ..fresh_level(m.seed, m.aim, m.power, m.level, m.total), hint_used: m.hint_used, endless_mode: m.endless_mode, notice: "Course reset: heading ${m.aim.to_str()} and power ${m.power.to_str()} kept.${hint_note}${bank_note}" }
}

## NEXT after arrival banks the score and raises the level (fewer pulses);
## after a crash or loss it skips to the next course at the same level
## with nothing banked. The seed wraps instead of overflowing.
## Wrapping U64 addition (this Roc has no add_wrap method).
wrap_add : U64, U64 -> U64
wrap_add = |a, b| if a > 18446744073709551615 - b { b - (18446744073709551615 - a) - 1 } else { a + b }

next_model : Model -> Model
next_model = |m| {
    seed = wrap_add(m.seed, 1)
    if m.phase == "arrived" {
        banked = score(m)
        ## Saturate instead of wrapping the banked total back to a small
        ## number, and cap the level at the largest level restore accepts
        ## so a snapshot taken after NEXT always restores.
        total = if m.total > 18446744073709551615 - banked { 18446744073709551615 } else { m.total + banked }
        level = if m.level >= 100000 { 100000 } else { m.level + 1 }
        cap_note = if m.level >= 100000 { " (level cap)" } else { "" }
        { ..fresh_level(seed, 0, 5, level, total), endless_mode: m.endless_mode, notice: "Banked ${banked.to_str()}: level ${level.to_str()}${cap_note}, total ${total.to_str()}, ${pulses_for(level).to_str()} pulses. Heading 0, power 5." }
    } else {
        { ..fresh_level(seed, 0, 5, m.level, m.total), endless_mode: m.endless_mode, notice: "Skipped ahead: nothing banked, still level ${m.level.to_str()} with ${pulses_for(m.level).to_str()} pulses. Heading 0, power 5." }
    }
}

## The hint, once per course for 50 points (floored at zero): aiming sets
## a known pulse-free launch, flying names the pulse toward the next gate
## without firing it. Already holding the known launch is free to confirm.
hint_model : Model -> Model
hint_model = |m|
    if m.hint_used {
        { ..m, notice: "Hint already used on this course; no extra charge." }
    } else if m.phase == "aiming" {
        known = solution_of(m.course)
        if m.aim == known.aim and m.power == known.power {
            { ..m, notice: "Hint: heading ${known.aim.to_str()}, power ${known.power.to_str()} already flies this course pulse-free; no charge." }
        } else {
            { ..m, aim: known.aim, power: known.power, hint_used: Bool.True, notice: "Hint (-50): heading ${known.aim.to_str()}, power ${known.power.to_str()} flies this course pulse-free." }
        }
    } else if m.pulses == 0 {
        { ..m, notice: "Hint: no pulses left to aim at the next gate." }
    } else {
        d = pulse_toward_gate(m)
        { ..m, hint_used: Bool.True, notice: "Hint (-50): pulse ${d.to_str()} (${direction_name(d)}) toward gate ${(m.gate + 1).to_str()}." }
    }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else if (trimmed_diff_ev == "carve left" or trimmed_diff_ev == "carve right") and m.phase == "flying" {
        imp = carve_impulse(m.vx, m.vy, trimmed_diff_ev)
        step({ ..m, vx: m.vx + imp.dvx - imp.drag, vy: m.vy + imp.dvy, notice: "Carved edge (${trimmed_diff_ev})." })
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
id_raw_update = |model, _player, raw| {
    text = Str.trim(raw)
    if Str.contains(text, "{") {
        update_event(model, text)
    } else {
        args = List.map(List.keep_if(Str.split_on(text, " "), |part| part != ""), |part| Str.replace_first(Str.replace_first(part, "[", ""), "]", ""))
        named = canonical(RocText.lowercase(List.get(args, 0) ?? ""))
        command = if named == "thrust" { "pulse" } else { named }
        word = RocText.lowercase(List.get(args, 1) ?? "")
        nums = List.map(List.drop_first(args, 1), |a| match U64.from_str(a) { Ok(v) => v Err(_) => 1000000 })
        arg = |k| List.get(nums, k) ?? 1000000
        ## Seeds are full U64s; the 1000000 sentinel above would reject a
        ## valid seed of 1000000 or more, so parse the seed separately.
        seed_arg = match U64.from_str(word) { Ok(v) => v Err(_) => 0 }
        seed_ok = match U64.from_str(word) { Ok(_) => Bool.True Err(_) => Bool.False }
        count = List.len(args)
        aiming = model.phase == "aiming"
        flying = model.phase == "flying"
        active = aiming or flying
        terminal = model.phase == "arrived" or model.phase == "crashed" or model.phase == "lost"
        if count == 1 and (command == "help" or command == "?") {
            { ..model, show_help: !model.show_help }
        } else if count == 1 and (command == "score" or command == "grade" or command == "status") {
            { ..model, notice: "Score ${score(model).to_str()}/${max_score(model).to_str()}, grade ${grade(model)}, par ${par_of(model.course).to_str()} ticks, tick ${model.t.to_str()}/${tick_limit(model.level).to_str()}, gates ${model.gate.to_str()}/4, pulses ${model.pulses.to_str()} left, level ${model.level.to_str()}, banked total ${model.total.to_str()}." }
        } else if count == 1 and (command == "reset" or command == "retry" or command == "restart" or command == "r") {
            reset_model(model)
        } else if Cohort.is_endless_cmd(text) {
            if model.phase == "arrived" {
                next_model({ ..model, endless_mode: Bool.True })
            } else {
                { ..model, endless_mode: Bool.True, notice: "Endless slalom active: arrivals bank score and escalate level & speed!" }
            }
        } else if active and count == 1 and command == "p" {
            { ..model, paused: !model.paused, notice: if model.paused { "Resumed." } else { "Paused." } }
        } else if active and count == 1 and command == "pause" and !model.paused {
            { ..model, paused: Bool.True, notice: "Paused." }
        } else if active and count == 1 and command == "resume" and model.paused {
            { ..model, paused: Bool.False, notice: "Resumed." }
        } else if count == 1 and (command == "pause" or command == "resume" or command == "p") {
            { ..model, notice: if terminal and command == "resume" { "Nothing to resume: the flight is ${model.phase}. Retry or NEXT." } else if terminal { "Nothing to pause: the flight is ${model.phase}. Retry or NEXT." } else if command == "resume" { "Not paused." } else { "Already paused. [resume] to continue." } }
        } else if model.paused {
            { ..model, notice: "Paused: [resume], [reset] or [help] only." }
        } else if command == "new" and count == 1 {
            { ..init(wrap_add(model.seed, 1)), notice: "New game: seed ${wrap_add(model.seed, 1).to_str()}, level 1, total 0, heading 0, power 5." }
        } else if command == "new" and count == 2 and seed_ok {
            { ..init(seed_arg), notice: "New game: seed ${seed_arg.to_str()}, level 1, total 0, heading 0, power 5." }
        } else if count == 1 and (command == "hint" or command == "h") and active {
            hint_model(model)
        } else if count == 1 and (command == "next" or command == "n") and terminal {
            next_model(model)
        } else if count == 1 and (command == "next" or command == "n") {
            { ..model, notice: "NEXT comes after arrival (banks the score) or a crash/loss (skips, no bank)." }
        } else if aiming and count == 1 and (command == "<" or command == "a" or command == "left") {
            { ..model, aim: (model.aim + 15) % 16, show_help: Bool.False, notice: "" }
        } else if aiming and count == 1 and (command == ">" or command == "d" or command == "right") {
            { ..model, aim: (model.aim + 1) % 16, show_help: Bool.False, notice: "" }
        } else if aiming and count == 1 and (command == "^" or command == "w" or command == "up") and model.power < 9 {
            { ..model, power: model.power + 1, show_help: Bool.False, notice: "" }
        } else if aiming and count == 1 and (command == "^" or command == "w" or command == "up") {
            { ..model, notice: "Power already at maximum 9." }
        } else if aiming and count == 1 and (command == "v" or command == "s" or command == "down") and model.power > 1 {
            { ..model, power: model.power - 1, show_help: Bool.False, notice: "" }
        } else if aiming and count == 1 and (command == "v" or command == "s" or command == "down") {
            { ..model, notice: "Power already at minimum 1." }
        } else if aiming and count == 1 and (command == "launch" or command == "l" or command == "space" or command == "enter" or command == "fire") {
            launch(model)
        } else if command == "aim" and count == 2 and aiming and arg(0) < 16 and arg(0) != model.aim {
            { ..model, aim: arg(0), show_help: Bool.False, notice: "" }
        } else if command == "aim" and count == 2 and aiming and arg(0) < 16 {
            { ..model, notice: "Already heading ${model.aim.to_str()}." }
        } else if command == "aim" and aiming {
            { ..model, notice: "Usage: aim <0-15>." }
        } else if command == "power" and count == 2 and aiming and arg(0) >= 1 and arg(0) <= 9 and arg(0) != model.power {
            { ..model, power: arg(0), show_help: Bool.False, notice: "" }
        } else if command == "power" and count == 2 and aiming and arg(0) >= 1 and arg(0) <= 9 {
            { ..model, notice: "Power already ${model.power.to_str()}." }
        } else if command == "power" and aiming {
            { ..model, notice: "Usage: power <1-9>." }
        } else if aiming and count == 1 and (command == "+" or command == "-") {
            { ..model, power: if command == "+" { if model.power < 9 { model.power + 1 } else { 9 } } else if model.power > 1 { model.power - 1 } else { 1 }, show_help: Bool.False, notice: "" }
        } else if (command == "pulse" or command == "fire") and count == 1 and flying and model.pulses > 0 {
            { ..model, notice: "Choose a pulse direction: [pulse 0] to [pulse 7], pulse <compass>, or a bare compass word. No pulse fired." }
        } else if (command == "pulse" or command == "fire") and count == 2 and flying and model.pulses > 0 and arg(0) < 8 {
            fire(model, arg(0))
        } else if (command == "pulse" or command == "fire") and count == 2 and flying and model.pulses > 0 and compass(word) < 8 {
            fire(model, compass(word))
        } else if count == 1 and flying and model.pulses > 0 and compass(command) < 8 {
            fire(model, compass(command))
        } else if flying and model.pulses == 0 and (command == "pulse" or command == "fire" or compass(command) < 8) {
            { ..model, notice: "No pulses left; coast, or Reset to refly." }
        } else if (command == "pulse" or command == "fire") and flying {
            { ..model, notice: "Usage: pulse <0-7> or pulse <ne|north|sw|...> (a bare pulse does not auto-aim; no pulse fired)." }
        } else if command == "tick" and count == 1 and flying {
            step(model)
        } else if command == "tick" and count == 2 and flying and arg(0) >= 1 and arg(0) <= max_ticks {
            advance(model, arg(0))
        } else if command == "tick" and flying {
            { ..model, notice: "Usage: tick or tick <1-600>." }
        } else if command == "new" {
            { ..model, notice: "Usage: new or new <seed>." }
        } else if command == "" {
            { ..model, notice: "Empty command. ? shows help." }
        } else {
            { ..model, notice: "Cannot ${command} while ${model.phase}. ? shows help." }
        }
    }
}

## The heading (of 16, or of the 8 even ones) closest to a direction.
heading_toward : I64, I64, U64 -> U64
heading_toward = |dx, dy, stride| {
    best = List.fold(RocList.range(0, 16 / stride), { k: 0, dot: -2000000000 }, |acc, j| {
        k = j * stride
        dot = cos_of(k) * dx + sin_of(k) * dy
        if dot > acc.dot { { k: k, dot: dot } } else { acc }
    })
    best.k / stride
}

## A host tick advances the flight. Before launch a primary click aims at
## the clicked cell and a secondary click launches; in flight a primary
## click fires a pulse toward the clicked cell.
update_event : Model, Str -> Model
update_event = |model, raw|
    match RocJson.decode(raw) {
        Ok(doc) => {
            if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
                if model.phase == "flying" and !model.paused { step(model) } else { model }
            } else if model.paused {
                { ..model, notice: "Paused: [resume], [reset] or [help] only." }
            } else {
                tap = Pointer.read(doc)
                button = tap.button
                valid = tap.release
                x = tap.x.to_i64_wrap()
                y = tap.y.to_i64_wrap()
                inside = x >= 0 and x < field_w and y >= 0 and y < field_h
                if !valid {
                    model
                } else if !inside {
                    { ..model, notice: "That tap was outside the field." }
                } else if model.phase == "aiming" and button == "primary" {
                    dx = x - start_x
                    dy = start_y - y
                    if dx == 0 and dy == 0 { { ..model, notice: "Tap a cell away from the pad to aim." } } else { { ..model, aim: heading_toward(dx, dy, 1), show_help: Bool.False, notice: "" } }
                } else if model.phase == "aiming" and button == "secondary" {
                    launch(model)
                } else if model.phase == "flying" and button == "primary" and model.pulses > 0 {
                    dx = x - cell_of(model.px)
                    dy = cell_of(model.py) - y
                    if dx == 0 and dy == 0 { { ..model, notice: "Tap a cell away from the probe to pulse toward it." } } else { fire(model, heading_toward(dx, dy, 2)) }
                } else if model.phase == "flying" and button == "primary" {
                    { ..model, notice: "No pulses left; coast, or Reset to refly." }
                } else {
                    { ..model, notice: "That tap does nothing while ${model.phase}. ? shows help." }
                }
            }
        }
        Err(_) => { ..model, notice: "Unrecognised event. ? shows help." }
    }

## ---- views -----------------------------------------------------------------------

## The field: O and o for wells, | for gates still to clear and : for
## cleared ones, S for the launch pad, dots for the preview, @ for the probe.
rows_text : Model -> List(Str)
rows_text = |m| {
    c = course_of(m.course)
    w = field_w.to_u64_wrap()
    put = |cells, x, y, glyph| {
        if x >= 0 and x < field_w and y >= 0 and y < field_h {
            match List.set(cells, (y * field_w + x).to_u64_wrap(), glyph) {
                Ok(next) => next
                Err(_) => cells
            }
        } else {
            cells
        }
    }
    blank = List.repeat(" ", (field_w * field_h).to_u64_wrap())
    ## Preview dots go down first so they never hide a gate or a well.
    dotted = if m.phase == "aiming" { List.fold(preview(m, 120), blank, |cells, p| put(cells, p.x, p.y, ".")) } else { blank }
    gated = List.fold(List.map_with_index(c.gates, |g, k| { g: g, k: k }), dotted, |cells, e| {
        glyph = if e.k < m.gate { ":" } else { "|" }
        List.fold(RocList.range(e.g.y0.to_u64_wrap(), e.g.y1.to_u64_wrap() + 1), cells, |acc, y| put(acc, e.g.x, y.to_i64_wrap(), glyph))
    })
    welled = List.fold(c.wells, gated, |cells, wl| {
        ring = if wl.radius > 1 { List.fold([{ dx: -1, dy: 0 }, { dx: 1, dy: 0 }, { dx: 0, dy: -1 }, { dx: 0, dy: 1 }], cells, |acc, o| put(acc, wl.x + o.dx, wl.y + o.dy, "o")) } else { cells }
        put(ring, wl.x, wl.y, "O")
    })
    padded = put(welled, start_x, start_y, "S")
    drawn = if m.phase == "aiming" { padded } else { put(padded, cell_of(m.px), cell_of(m.py), "@") }
    List.map(RocList.range(0, field_h.to_u64_wrap()), |y| Str.join_with(List.sublist(drawn, { start: y * w, len: w }), ""))
}

## The next gate to clear, in order.
goal_line : Model -> Str
goal_line = |m| {
    gates = List.len(course_of(m.course).gates)
    match List.get(course_of(m.course).gates, m.gate) {
        Ok(g) => "GOAL: clear gate ${(m.gate + 1).to_str()}/${gates.to_str()} at x=${g.x.to_str()}, rows ${g.y0.to_str()}-${g.y1.to_str()} (gates in order); par ${par_of(m.course).to_str()} ticks, max score ${max_score(m).to_str()}"
        Err(_) => "GOAL: all ${gates.to_str()} gates cleared - score ${score(m).to_str()}/${max_score(m).to_str()}, grade ${grade(m)}"
    }
}

## Coasting danger: while aiming, a preview crash/loss/arrival inside
## the 40-tick preview; in flight, a crash or loss within 20 ticks with
## the countdown, or the next gate already behind the probe. The advice
## matches what is actually possible (paused, or out of pulses).
danger_line : Model -> Str
danger_line = |m|
    if m.phase == "aiming" {
        coast = advance(launch(m), 40)
        if coast.phase == "crashed" or coast.phase == "lost" {
            kind = if coast.phase == "crashed" { "crash" } else { "loss" }
            advice = if m.paused { "Resume to adjust, or Reset" } else { "adjust heading/power or take a Hint" }
            "DANGER: preview ${kind} in ${coast.t.to_str()} ticks - ${advice}"
        } else if coast.phase == "arrived" {
            "PREVIEW: this launch arrives in ${coast.t.to_str()} ticks - LAUNCH to fly it"
        } else {
            ""
        }
    } else if m.phase != "flying" {
        ""
    } else {
        advice = if m.paused {
            "Resume to pulse, or Reset"
        } else if m.pulses == 0 {
            "no pulses left - Reset to refly"
        } else {
            "pulse now or Reset"
        }
        coast = advance(m, 20)
        if coast.phase == "crashed" or coast.phase == "lost" {
            kind = if coast.phase == "crashed" { "crash" } else { "loss" }
            "DANGER: coasting ${kind} in ${(coast.t - m.t).to_str()} ticks - ${advice}"
        } else {
            match List.get(course_of(m.course).gates, m.gate) {
                Ok(g) => if m.px > g.x * unit { "DANGER: gate ${(m.gate + 1).to_str()} at x=${g.x.to_str()} is behind you - ${advice}" } else { "" }
                Err(_) => ""
            }
        }
    }

view : Model -> Str
view = |m| {
    gates = List.len(course_of(m.course).gates)
    paused_note = if m.paused { "  PAUSED" } else { "" }
    head = "GRAVITY SLALOM seed=${m.seed.to_str()} course ${(m.course + 1).to_str()} level ${m.level.to_str()} total ${m.total.to_str()} - ${m.phase}, tick ${m.t.to_str()}/${tick_limit(m.level).to_str()}, gates ${m.gate.to_str()}/${gates.to_str()}, pulses ${m.pulses.to_str()} left, score ${score(m).to_str()}/${max_score(m).to_str()} grade ${grade(m)}${paused_note}"
    edge = "+${Str.join_with(List.repeat("-", field_w.to_u64_wrap()), "")}+"
    body = List.map(rows_text(m), |row| "|${row}|")
    aim = "heading ${m.aim.to_str()} (of 16, 0 east, 4 north), power ${m.power.to_str()} (${heading_name(m.aim)})"
    buttons = if m.paused {
        "Buttons: [resume] [reset] [help] [score]\nCommands: p/resume, reset, ? help"
    } else if m.phase == "aiming" {
        "Buttons: [hint] [launch] [<] [>] [^] [v] [pause] [reset] [help] [score]\nCommands: a/d aim, w/s or +/- power, aim <0-15>, power <1-9>, h hint, l launch, restart, new [seed]"
    } else if m.phase == "flying" {
        "Buttons: [hint] [tick] [pause] [reset] [help] [score]\nButtons: [pulse 0] [pulse 1] [pulse 2] [pulse 3] [pulse 4] [pulse 5] [pulse 6] [pulse 7]\nCommands: pulse/fire/thrust <0-7|ne|north|sw|...> or a bare compass word (a bare pulse does not auto-aim), tick [n]"
    } else if m.phase == "arrived" {
        "Buttons: [next] [retry] [help] [score]\nCommands: n next course (banks score, level up), r retry"
    } else {
        "Buttons: [retry] [next] [help] [score]\nCommands: r retry this course, n skip ahead (nothing banked)"
    }
    danger = danger_line(m)
    alerts = List.concat(if danger == "" { [] } else { [danger] }, if m.notice == "" { [] } else { [Str.concat("NOTICE: ", m.notice)] })
    extra = if m.show_help { ["Help: clear the gates in order within ${tick_limit(m.level).to_str()} ticks (par ${par_of(m.course).to_str()}, max score ${max_score(m).to_str()}, grade S is a perfect score inside par, then A-D by 50s, F for a crash/loss under 3 gates); touching a well crashes and leaving the field loses. Buttons rows are exact typed commands. [<] [>] or A/D/left/right or aim <0-15> steers, [^] [v] or W/S/up/down or power <1-9> sets speed, [launch]/l/space/enter flies (secondary click too; primary click aims), click or [pulse 0]-[pulse 7]/pulse/fire/thrust <0-7|compass> thrusts in flight (a bare pulse does not auto-aim), [tick] advances one tick, [hint]/h costs 50 once per course and reset keeps that charge, P/[pause]/[resume] pause and resume, ?/[help] help, [score] reports score/grade, [retry]/r/reset/restart reflys keeping heading/power/level/total, [next]/n after arrival banks the score and raises the level (3 then 2 then 1 pulses, tick limit shrinking from level 4) or after a crash/loss skips with nothing banked, new [seed] starts over at level 1 with total 0. Commands are case-insensitive."] } else { [] }
    Str.join_with(List.concat(List.concat([head, edge], body), List.concat([edge, aim, goal_line(m)], List.concat(alerts, List.concat([buttons], extra)))), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

tick_ms : Model -> U64
tick_ms = |m| {
    drop = if m.endless_mode and m.level > 1 { (m.level - 1) * 4 } else { 0 }
    if drop >= 20 { 30 } else { 50 - drop }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| if m.phase == "flying" and !m.paused { "{\"v\":1,\"subscribe\":[\"time.tick:${tick_ms(m).to_str()}\"],\"requests\":[]}" } else { "{}" }

int_json : I64 -> RocJson
int_json = |n| RocJson.Number(n.to_str())

outcome : Model -> Str
outcome = |m| if m.phase == "arrived" { "won" } else if m.phase == "crashed" or m.phase == "lost" { "lost" } else { "in_progress" }

records : Model -> Str
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty)), m.endless_mode, m.level)

id_raw_records : Model -> Str
id_raw_records = |m| {
    c = course_of(m.course)
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("gravity-slalom") },
            { key: "seed", value: RocJson.Number(m.seed.to_str()) },
            { key: "course", value: RocJson.Number(m.course.to_str()) },
            { key: "phase", value: RocJson.String(m.phase) },
            { key: "paused", value: RocJson.Bool(m.paused) },
            { key: "tick", value: RocJson.Number(m.t.to_str()) },
            { key: "aim", value: RocJson.Number(m.aim.to_str()) },
            { key: "power", value: RocJson.Number(m.power.to_str()) },
            { key: "probe", value: RocJson.Array([int_json(m.px), int_json(m.py), int_json(m.vx), int_json(m.vy)]) },
            { key: "gate", value: RocJson.Number(m.gate.to_str()) },
            { key: "gates", value: RocJson.Array(List.map(c.gates, |g| RocJson.Array([int_json(g.x), int_json(g.y0), int_json(g.y1)]))) },
            { key: "wells", value: RocJson.Array(List.map(c.wells, |w| RocJson.Array([int_json(w.x), int_json(w.y), int_json(w.mass), int_json(w.radius)]))) },
            { key: "pulses", value: RocJson.Number(m.pulses.to_str()) },
            { key: "log", value: RocJson.Array(List.map(m.log, |p| RocJson.Array([RocJson.Number(p.t.to_str()), RocJson.Number(p.d.to_str())]))) },
            { key: "score", value: RocJson.Number(score(m).to_str()) },
            { key: "max_score", value: RocJson.Number(max_score(m).to_str()) },
            { key: "grade", value: RocJson.String(grade(m)) },
            { key: "par", value: RocJson.Number(par_of(m.course).to_str()) },
            { key: "tick_limit", value: RocJson.Number(tick_limit(m.level).to_str()) },
            { key: "level", value: RocJson.Number(m.level.to_str()) },
            { key: "total", value: RocJson.Number(m.total.to_str()) },
            { key: "notice", value: RocJson.String(m.notice) },
            { key: "hint_used", value: RocJson.Bool(m.hint_used) },
            { key: "show_help", value: RocJson.Bool(m.show_help) },
            { key: "rows", value: RocJson.from_strings(rows_text(m)) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("gravity-slalom") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("pilot")]) },
                    { key: "score", value: RocJson.Number(score(m).to_str()) },
                    { key: "max_score", value: RocJson.Number(max_score(m).to_str()) },
                    { key: "grade", value: RocJson.String(grade(m)) },
                    { key: "level", value: RocJson.Number(m.level.to_str()) },
                    { key: "total", value: RocJson.Number(m.total.to_str()) },
                    { key: "outcome", value: RocJson.String(outcome(m)) },
                    { key: "summary", value: RocJson.String("course ${(m.course + 1).to_str()} level ${m.level.to_str()} total ${m.total.to_str()}: ${m.gate.to_str()} of ${List.len(c.gates).to_str()} gates, ${m.pulses.to_str()} pulses left (${m.phase})") },
                ]),
            },
        ]),
        "{}",
    )
}

## ---- snapshot and restore ------------------------------------------------------

## A snapshot is the seed, the launch settings, the pulses with their ticks
## and the tick reached, plus level, banked total, notice, hint and help
## state; restore replays the flight. Legacy snapshots without the newer
## fields restore at level 1 with total 0 and no notice/hint/help.
snapshot : Model -> Str
snapshot = |m| {
    base = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "aim", value: RocJson.Number(m.aim.to_str()) },
        { key: "power", value: RocJson.Number(m.power.to_str()) },
        { key: "launched", value: RocJson.Bool(m.phase != "aiming") },
        { key: "pulses", value: RocJson.Array(List.map(m.log, |p| RocJson.Array([RocJson.Number(p.t.to_str()), RocJson.Number(p.d.to_str())]))) },
        { key: "tick", value: RocJson.Number(m.t.to_str()) },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "level", value: RocJson.Number(m.level.to_str()) },
        { key: "total", value: RocJson.Number(m.total.to_str()) },
        { key: "notice", value: RocJson.String(m.notice) },
        { key: "hint_used", value: RocJson.Bool(m.hint_used) },
        { key: "show_help", value: RocJson.Bool(m.show_help) },
    ]
    fields0 = if m.paused { List.append(base, { key: "paused", value: RocJson.Bool(Bool.True) }) } else { base }
    fields = if m.difficulty != "normal" { List.append(fields0, { key: "difficulty", value: RocJson.String(m.difficulty) }) } else { fields0 }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

## Replay pulses in order: fly to each pulse's tick, fire, continue.
replay : Model, List(Pulse), U64 -> Try(Model, [Bad])
replay = |launched, log, t| {
    flown = List.fold(log, Ok(launched), |acc, p| { match acc {
        Ok(m) => {
            if p.t < m.t or p.d >= 8 or m.pulses == 0 {
                Err(Bad)
            } else {
                at = advance(m, p.t - m.t)
                if at.t == p.t and at.phase == "flying" { Ok(fire(at, p.d)) } else { Err(Bad) }
            }
        }
        Err(e) => Err(e)
    } })
    match flown {
        Ok(m) => if t >= m.t { Ok(advance(m, t - m.t)) } else { Err(Bad) }
        Err(e) => Err(e)
    }
}

## Wrong-typed or missing pulse fields decode to sentinels (tick past the
## limit, direction past 7) that restore validation then refuses, instead
## of silently becoming a pulse at tick 0 toward east.
pair_of : RocJson -> Pulse
pair_of = |json| match RocJson.as_array(json) {
    Ok(values) => { t: RocJson.as_number_u64_or(List.get(values, 0) ?? RocJson.Null, 1000000), d: if List.len(values) == 2 { RocJson.as_number_u64_or(List.get(values, 1) ?? RocJson.Null, 99) } else { 99 } }
    Err(_) => { t: 1000000, d: 99 }
}

## Largest banked total reachable at a level: each banked arrival pays
## at most the maximum for the level it was flown at (650, then 600,
## then 550) and raises the level, so level 1 holds 0, level 2 at most
## 650, level 3 at most 1250, and 550 more per level after that. A
## forged snapshot cannot bank more than perfect play could have.
max_banked : U64 -> U64
max_banked = |level| if level <= 1 { 0 } else if level == 2 { 650 } else { 1250 + 550 * (level - 3) }

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        aim = RocJson.get_number_u64_or(doc, "aim", 0)
        power = RocJson.get_number_u64_or(doc, "power", 0)
        launched = match RocJson.as_bool(RocJson.get_or_null(doc, "launched")) {
            Ok(b) => b
            Err(_) => Bool.False
        }
        paused_ok = !RocJson.has_key(doc, "paused") or match RocJson.get_bool(doc, "paused") {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        paused = RocJson.get_bool_or(doc, "paused", Bool.False)
        level_ok = !RocJson.has_key(doc, "level") or RocJson.has_number_u64(doc, "level")
        total_ok = !RocJson.has_key(doc, "total") or RocJson.has_number_u64(doc, "total")
        notice_ok = !RocJson.has_key(doc, "notice") or RocJson.get_string_or(doc, "notice", "__not_a_string__") != "__not_a_string__"
        hint_ok = !RocJson.has_key(doc, "hint_used") or match RocJson.get_bool(doc, "hint_used") {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        help_ok = !RocJson.has_key(doc, "show_help") or match RocJson.get_bool(doc, "show_help") {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        level = RocJson.get_number_u64_or(doc, "level", 1)
        total = RocJson.get_number_u64_or(doc, "total", 0)
        notice = RocJson.get_string_or(doc, "notice", "")
        hint_used = RocJson.get_bool_or(doc, "hint_used", Bool.False)
        show_help = RocJson.get_bool_or(doc, "show_help", Bool.False)
        launched_ok = match RocJson.get_bool(doc, "launched") {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        pulses_ok = match RocJson.as_array(RocJson.get_or_null(doc, "pulses")) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        log = match RocJson.as_array(RocJson.get_or_null(doc, "pulses")) {
            Ok(values) => List.map(values, pair_of)
            Err(_) => []
        }
        t = RocJson.get_number_u64_or(doc, "tick", 0)
        (diff_ok, difficulty) = if !RocJson.has_key(doc, "difficulty") {
            (Bool.True, "normal")
        } else {
            match Cohort.parse_difficulty(RocJson.get_string_or(doc, "difficulty", "__bad__")) {
                Ok(d) => (Bool.True, d)
                Err(_) => (Bool.False, "normal")
            }
        }
        base = { ..fresh_level(RocJson.get_number_u64_or(doc, "seed", 0), aim, power, level, total), difficulty: difficulty }
        ## The base fields are in every snapshot this game (or its legacy
        ## form) writes, so a missing or wrong-typed one is corruption,
        ## not a default: refuse rather than replay a different flight.
        ok = diff_ok and paused_ok and level_ok and total_ok and notice_ok and hint_ok and help_ok and launched_ok and pulses_ok and RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "aim") and RocJson.has_number_u64(doc, "power") and RocJson.has_number_u64(doc, "tick") and aim < 16 and power >= 1 and power <= 9 and t <= max_ticks and level >= 1 and level <= 100000 and total <= max_banked(level) and total % 50 == 0 and List.len(log) <= pulses_for(level) and List.all(log, |p| p.t <= max_ticks and p.d < 8)
        if !ok {
            init(0)
        } else if !launched {
            if t == 0 and List.is_empty(log) and RocJson.get_string_or(doc, "phase", "") == "aiming" { { ..base, paused: paused, notice: notice, hint_used: hint_used, show_help: show_help, difficulty: difficulty } } else { init(0) }
        } else {
            match replay(launch(base), log, t) {
                Ok(m) => if m.t == t and m.phase == RocJson.get_string_or(doc, "phase", "") and (!paused or m.phase == "flying") { { ..m, paused: paused, notice: notice, hint_used: hint_used, show_help: show_help, difficulty: difficulty } } else { init(0) }
                Err(_) => init(0)
            }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------


## ---- deterministic test oracle -------------------------------------------------

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

host_tick : Str
host_tick = "{\"cap\":\"time.tick\"}"

state : Model -> { phase : Str, t : U64, px : I64, py : I64, vx : I64, vy : I64, gate : U64, pulses : U64, score : U64 }
state = |m| { phase: m.phase, t: m.t, px: m.px, py: m.py, vx: m.vx, vy: m.vy, gate: m.gate, pulses: m.pulses, score: score(m) }

flight : U64, U64, U64 -> Model
flight = |seed, aim, power| play(init(seed), ["aim ${aim.to_str()}", "power ${power.to_str()}", "launch", "tick 600"])

## Each course can be flown without a pulse; the end states match an
## independent reference model of the same integer physics.
expect state(flight(0, 2, 4)) == { phase: "arrived", t: 53, px: 42549, py: 14348, vx: 748, vy: 1110, gate: 4, pulses: 3, score: 650 }
expect state(flight(1, 13, 6)) == { phase: "arrived", t: 72, px: 42404, py: 9490, vx: 499, vy: -280, gate: 4, pulses: 3, score: 650 }
expect state(flight(2, 12, 8)) == { phase: "arrived", t: 77, px: 42315, py: 5511, vx: 473, vy: -209, gate: 4, pulses: 3, score: 650 }
expect state(flight(3, 4, 5)) == { phase: "arrived", t: 91, px: 42501, py: 12623, vx: 580, vy: -428, gate: 4, pulses: 3, score: 650 }

## Wrong launches crash into a well or leave the field.
expect state(flight(1, 0, 5)) == { phase: "crashed", t: 25, px: 17460, py: 12000, vx: 1759, vy: 0, gate: 0, pulses: 3, score: 49 }
expect state(flight(0, 0, 5)) == { phase: "lost", t: 35, px: 15983, py: -45, vx: -217, vy: -632, gate: 0, pulses: 3, score: 49 }

## Pulses change the course; each is logged with its tick.
expect {
    m = play(init(0), ["aim 2", "power 4", "launch", "tick 20"])
    pulsed = play(m, ["pulse 1", "tick 600"])
    state(m) == { phase: "flying", t: 20, px: 8637, py: 7766, vx: 568, vy: -271, gate: 0, pulses: 3, score: 38 } and pulsed.pulses == 2 and pulsed.gate >= 1 and pulsed.log == [{ t: 20, d: 1 }]
}
expect {
    m = play(init(3), ["aim 4", "launch", "tick 30", "pulse 7", "tick 5", "pulse 2", "tick 600"])
    m.phase != "flying" and m.pulses == 1 and score(m) >= 200
}

## Clicks aim, launch and pulse; host ticks equal tick commands.
expect List.map([{ dx: 8, dy: 8 }, { dx: -3, dy: 0 }, { dx: 0, dy: -5 }, { dx: 10, dy: 1 }], |v| heading_toward(v.dx, v.dy, 1)) == [2, 8, 12, 0]
expect heading_toward(5, -5, 2) == 7 and heading_toward(1, 9, 2) == 2
expect {
    aimed = play(init(0), [Pointer.click("primary", 10, 4), "power 4", Pointer.click("secondary", 0, 0)])
    aimed.aim == 2 and aimed.phase == "flying" and state(advance(aimed, 600)).phase == "arrived"
}
expect {
    m = play(init(2), ["aim 12", "power 8", "launch", host_tick, "tick 8", host_tick])
    clicked = update(m, 0, Pointer.click("primary", 8, 12))
    m.t == 10 and clicked.log == [{ t: 10, d: 1 }] and advance(clicked, 15).pulses == 2
}

## Pulses run out; the flight ends; reset keeps the launch settings.
## Refused input sets a notice and leaves the flight untouched.
expect {
    m = play(init(1), ["aim 3", "power 2", "launch", "pulse 0", "pulse 0", "pulse 0"])
    refused = update(m, 0, "pulse 0")
    clicked = update(m, 0, Pointer.click("primary", 40, 2))
    m.pulses == 0 and refused.notice != "" and state(refused) == state(m) and refused.log == m.log and clicked.notice != "" and state(clicked) == state(m)
}
expect {
    done = flight(1, 13, 6)
    again = update(done, 0, "reset")
    List.all(["tick", "pulse 1", "aim 3", "launch"], |bad| {
        refused = update(done, 0, bad)
        refused.notice != "" and state(refused) == state(done)
    }) and update(done, 0, host_tick) == done and again.phase == "aiming" and again.seed == 1 and again.aim == 13 and again.power == 6 and again.level == 1 and again.total == 0 and again.notice != "" and (wants(done) == "{}") and Str.contains(wants(launch(init(1))), "time.tick:50")
}

## Illegal input sets a notice and leaves the flight unchanged; a mere
## pointer press (not a release) stays silent.
expect {
    m = init(2)
    List.all(["", "fly", "aim 16", "aim 0", "power 0", "power 10", "power 5", "pulse 1", "tick", "tick 5", "new x", Pointer.click("primary", 2, 12), Pointer.click("primary", 48, 3), Pointer.click("middle", 4, 4), "{bad"], |bad| {
        refused = update(m, 0, bad)
        refused.notice != "" and state(refused) == state(m) and refused.aim == m.aim and refused.power == m.power
    }) and update(m, 0, "{\"type\":\"pointer\",\"event\":\"press\",\"button\":\"primary\",\"x\":4,\"y\":4}") == m
}
expect {
    m = play(init(0), ["launch", "tick 3"])
    List.all(["aim 3", "power 2", "launch", "pulse 8", "pulse up", "tick 0", "tick 601", Pointer.click("secondary", 9, 9)], |bad| {
        refused = update(m, 0, bad)
        refused.notice != "" and state(refused) == state(m) and refused.log == m.log
    })
}

## Snapshot and restore replay the flight, before and after the end.
expect {
    m = play(init(3), ["aim 4", "launch", "tick 30", "pulse 7", "tick 5", "pulse 2", "tick 12"])
    back = restore(snapshot(m))
    back == m and advance(back, 600) == advance(m, 600)
}
expect {
    m = flight(2, 12, 8)
    restore(snapshot(m)) == m and restore(snapshot(play(init(5), ["aim 7"]))) == play(init(5), ["aim 7"])
}
expect restore("{}") == init(0)
expect {
    m = play(init(3), ["aim 4", "launch", "tick 30", "pulse 7"])
    restore(snapshot(m)) == m and restore(snapshot({ ..m, phase: "arrived" })) == init(0) and restore(snapshot({ ..m, t: 900 })) == init(0)
}

## The view shows the course, launch preview, goal and button row.
expect {
    v = view(play(init(0), ["aim 2", "power 4"]))
    Str.contains(v, "GRAVITY SLALOM seed=0 course 1 level 1 total 0 - aiming") and Str.contains(v, "S") and Str.contains(v, "O") and Str.contains(v, "heading 2 (of 16, 0 east, 4 north), power 4") and Str.contains(v, ".") and Str.contains(v, "GOAL: clear gate 1/4 at x=11, rows 4-8") and Str.contains(v, "Buttons: [hint] [launch] [<] [>] [^] [v] [pause] [reset] [help] [score]")
}

# Single-key aiming + next-course progression (lane RG oracle): NEXT
# after arrival banks the score, raises the level and cuts the pulses.
expect {
    aimed = play(init(0), ["d", "d", "w"])
    done = flight(0, 2, 4)
    advanced = update(done, 0, "next")
    early = update(init(0), 0, "next")
    aimed.aim == (init(0).aim + 2) % 16 and aimed.power == init(0).power + 1
        and advanced.seed == 1 and advanced.level == 2 and advanced.total == 650 and advanced.pulses == 2 and advanced.phase == "aiming"
        and early.phase == "aiming" and early.level == 1 and early.notice != ""
        and Str.contains(view(done), "Buttons: [next] [retry] [help] [score]")
        and Str.contains(view(init(0)), "[launch]")
}

# Oracle: pause freezes flying ticks/pulses/clicks and drops time.tick,
# persists across snapshot/restore with strict bool validation, and help toggles.
expect {
    flying = play(init(0), ["aim 2", "power 4", "launch", "tick 5"])
    paused = update(flying, 0, "pause")
    resumed = update(paused, 0, "resume")
    toggled = update(resumed, 0, "P")
    untoggled = update(toggled, 0, "p")
    helped = update(paused, 0, "help")
    closed = update(helped, 0, "?")
    p_snap = snapshot(paused)
    bad_num = Str.replace_first(p_snap, "\"paused\":true", "\"paused\":123")
    bad_str = Str.replace_first(p_snap, "\"paused\":true", "\"paused\":\"true\"")
    bad_null = Str.replace_first(p_snap, "\"paused\":true", "\"paused\":null")
    done = flight(0, 2, 4)
    forged_done = snapshot({ ..done, paused: Bool.True })
    aim_paused = update(init(0), 0, "p")
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 0, "tick").notice != "" and update(paused, 0, "tick").t == paused.t
        and update(paused, 0, host_tick) == paused
        and update(paused, 0, "pulse 0").notice != "" and update(paused, 0, "pulse 0").pulses == paused.pulses
        and update(paused, 0, Pointer.click("primary", 10, 4)).notice != "" and update(paused, 0, Pointer.click("primary", 10, 4)).t == paused.t
        and (wants(paused) == "{}")
        and Str.contains(wants(flying), "time.tick:50")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[resume]")
        and Str.contains(records(paused), "\"paused\":true")
        and helped.paused and helped.show_help
        and Str.contains(view(helped), "Help:")
        and Str.contains(view(helped), "PAUSED")
        and closed == paused
        and restore(p_snap) == paused
        and restore(bad_num) == init(0)
        and restore(bad_str) == init(0)
        and restore(bad_null) == init(0)
        and restore(forged_done) == init(0)
        and aim_paused.paused and update(aim_paused, 0, "launch").notice != "" and update(aim_paused, 0, "launch").phase == "aiming"
        and update(aim_paused, 0, "reset").phase == "aiming" and !update(aim_paused, 0, "reset").paused and update(aim_paused, 0, "reset").seed == 0
        and restore(snapshot(aim_paused)) == aim_paused
        and update(done, 0, "pause").notice != "" and update(done, 0, "pause").phase == "arrived"
        and Str.contains(view(paused), "Buttons: [resume] [reset] [help] [score]")
}

## Buttons and hint: [Hint] sets the pulse-free launch for 50, [<][>][^][v]
## nudge heading/power, [LAUNCH] flies; a hinted win scores 600, NEXT
## banks it at level 2 with 2 pulses, a second hinted win scores 550 and
## NEXT reaches level 3 with total 1150 and 1 pulse, snapshot intact.
expect {
    hinted = update(init(0), 0, "[Hint]")
    nudged = play(hinted, ["[<]", "[>]", "[^]", "[v]"])
    won = play(nudged, ["[LAUNCH]", "tick 600"])
    level2 = update(won, 0, "[NEXT]")
    hinted2 = update(level2, 0, "h")
    won2 = play(hinted2, ["l", "tick 600"])
    level3 = update(won2, 0, "n")
    hinted.aim == 2 and hinted.power == 4 and hinted.hint_used
        and update(hinted, 0, "hint").notice != "" and score(update(hinted, 0, "hint")) == 0
        and nudged.aim == 2 and nudged.power == 4
        and won.phase == "arrived" and score(won) == 600
        and level2.seed == 1 and level2.level == 2 and level2.total == 600 and level2.pulses == 2
        and hinted2.aim == 13 and hinted2.power == 6
        and won2.phase == "arrived" and score(won2) == 550
        and level3.seed == 2 and level3.level == 3 and level3.total == 1150 and level3.pulses == 1
        and restore(snapshot(level3)) == level3
        and Str.contains(view(level3), "level 3 total 1150")
        and Str.contains(records(level3), "\"total\":1150")
}

## A crash offers [Retry][NEXT][Help]: Retry keeps seed/heading/power/
## level/total, NEXT skips to the next course at the same level with
## nothing banked.
expect {
    level2 = update(flight(0, 2, 4), 0, "next")
    crashed = play(level2, ["launch", "tick 600"])
    retried = update(crashed, 0, "[Retry]")
    skipped = update(crashed, 0, "n")
    crashed.phase == "crashed"
        and Str.contains(view(crashed), "Buttons: [retry] [next] [help] [score]")
        and retried.phase == "aiming" and retried.seed == 1 and retried.aim == 0 and retried.power == 5 and retried.level == 2 and retried.total == 650 and retried.pulses == 2
        and skipped.phase == "aiming" and skipped.seed == 2 and skipped.level == 2 and skipped.total == 650 and skipped.pulses == 2
        and Str.contains(skipped.notice, "nothing banked")
}

## DANGER counts down a coasting crash and flags a gate behind; the
## flying hint names the pulse toward the gate; bare pulse, [Pulse],
## pulse <n> and compass aliases all fire the same canonical direction;
## power refuses past its maximum with a notice.
expect {
    m = play(init(1), ["launch", "tick 10"])
    hinted = update(m, 0, "hint")
    behind = { ..m, px: 15000, py: 20000, vx: 300, vy: 0 }
    maxed = play(init(0), ["power 9", "^"])
    Str.contains(view(m), "DANGER: coasting crash in 15 ticks")
        and Str.contains(view(m), "Buttons: [hint] [tick] [pause] [reset] [help] [score]") and Str.contains(view(m), "Buttons: [pulse 0] [pulse 1] [pulse 2] [pulse 3] [pulse 4] [pulse 5] [pulse 6] [pulse 7]")
        and Str.contains(view(behind), "is behind you")
        and hinted.hint_used and hinted.pulses == m.pulses and hinted.t == m.t
        and Str.contains(hinted.notice, "Hint (-50): pulse 7 (southeast) toward gate 1")
        and update(m, 0, "pulse").notice != "" and state(update(m, 0, "pulse")) == state(m) and update(m, 0, "pulse").log == m.log
        and update(m, 0, "[pulse 7]") == update(m, 0, "pulse 7")
        and update(m, 0, "[PULSE 7]") == update(m, 0, "pulse se")
        and update(m, 0, "pulse 7") == update(m, 0, "se")
        and update(m, 0, "[pulse 7]").log == [{ t: 10, d: 7 }]
        and maxed.power == 9 and Str.contains(maxed.notice, "maximum 9")
}

## Notice and help survive snapshot/restore; forged new fields are
## refused; a legacy snapshot restores at level 1; bare new advances the
## seed and wraps at the U64 ceiling instead of overflowing.
expect {
    m = play(init(0), ["aim 2", "power 4", "launch", "tick 5"])
    refused = update(m, 0, "bogus")
    helped = update(refused, 0, "[Help]")
    forged = Str.replace_first(snapshot(helped), "\"level\":1", "\"level\":\"1\"")
    legacy = restore("{\"version\":1,\"seed\":5,\"aim\":7,\"power\":5,\"launched\":false,\"pulses\":[],\"tick\":0,\"phase\":\"aiming\"}")
    wrapped = update(init(18446744073709551615), 0, "new")
    refused.notice != "" and state(refused) == state(m)
        and helped.show_help and helped.notice == refused.notice
        and Str.contains(view(helped), "NOTICE:")
        and restore(snapshot(helped)) == helped
        and restore(forged) == init(0)
        and legacy == play(init(5), ["aim 7"]) and legacy.level == 1 and legacy.total == 0 and !legacy.hint_used and !legacy.show_help
        and update(init(0), 0, "new").seed == 1
        and wrapped.seed == 0 and wrapped.level == 1
}

## Second pass: a hinted launch kept through reset still pays the 50 (no
## free hint by resetting), while confirming a launch already held is
## free; both then play the win to completion.
expect {
    hinted = update(init(0), 0, "hint")
    reset = update(hinted, 0, "reset")
    won = play(reset, ["launch", "tick 600"])
    already = play(init(0), ["aim 2", "power 4", "hint"])
    free_won = play(already, ["launch", "tick 600"])
    reset.hint_used and reset.aim == 2 and reset.power == 4
        and Str.contains(reset.notice, "Hint charge kept")
        and restore(snapshot(reset)) == reset
        and won.phase == "arrived" and score(won) == 600
        and !already.hint_used and Str.contains(already.notice, "already")
        and Str.contains(already.notice, "no charge")
        and free_won.phase == "arrived" and score(free_won) == 650
        and Str.contains(free_won.notice, "score 650")
        and Str.contains(free_won.notice, "NEXT banks 650")
}

## Second pass: new cannot escape pause, takes a full-size seed, and
## discloses the level/total reset; uppercase word commands, restart,
## fire/thrust and hyphenated compass aliases all work; extra arguments
## and a terminal resume give feedback without touching the flight.
expect {
    paused = play(init(0), ["aim 2", "power 4", "launch", "tick 5", "pause"])
    blocked = update(paused, 0, "new")
    big = update(init(0), 0, "new 1000000")
    huge = update(init(0), 0, "new 18446744073709551615")
    m = play(init(1), ["launch", "tick 10"])
    shouted = play(init(0), ["HINT", "LAUNCH", "TICK 600"])
    done = flight(0, 2, 4)
    blocked.paused and blocked.seed == 0 and Str.contains(blocked.notice, "Paused")
        and big.seed == 1000000 and Str.contains(big.notice, "level 1, total 0")
        and huge.seed == 18446744073709551615
        and update(m, 0, "FIRE SE") == update(m, 0, "pulse 7")
        and update(m, 0, "THRUST NORTH-EAST").log == [{ t: 10, d: 1 }]
        and update(m, 0, "RESTART").phase == "aiming" and update(m, 0, "RESTART").seed == 1
        and shouted.phase == "arrived" and score(shouted) == 600
        and update(shouted, 0, "NEXT").level == 2
        and Str.contains(update(done, 0, "resume").notice, "Nothing to resume")
        and List.all(["pulse 1 extra", "tick 5 extra", "hint extra", "fire 9", "thrust up"], |bad| {
            refused = update(m, 0, bad)
            refused.notice != "" and state(refused) == state(m) and refused.log == m.log
        })
        and List.all(["launch extra", "reset extra", "help extra"], |bad| {
            refused = update(init(0), 0, bad)
            refused.notice != "" and state(refused) == state(init(0)) and !refused.show_help
        })
}

## Second pass: aiming DANGER previews the crash, flying DANGER advice
## matches paused / out-of-pulses reality, preview dots never hide a
## well ring, and the view names the heading and the tick limit.
expect {
    bad_aim = play(init(1), ["aim 0", "power 5"])
    m = play(init(1), ["launch", "tick 10"])
    dry = { ..m, pulses: 0 }
    paused = update(m, 0, "pause")
    row12 = List.get(rows_text(bad_aim), 12) ?? ""
    Str.contains(view(bad_aim), "DANGER: preview crash in 25 ticks")
        and Str.contains(view(dry), "DANGER: coasting crash in 15 ticks - no pulses left")
        and Str.contains(view(paused), "Resume to pulse")
        and Str.contains(row12, "o") and Str.contains(row12, ".")
        and Str.contains(view(play(init(0), ["aim 2"])), "power 5 (northeast)")
        and Str.contains(view(init(0)), "tick 0/600")
        and Str.contains(view(update(init(0), 0, "help")), "within 600 ticks")
}

## Second pass: snapshot base fields are strict (wrong-typed launched /
## pulses / pulse entries and missing aim/tick are refused, not defaulted
## into a different flight), NEXT caps the level at what restore accepts
## and saturates the banked total instead of wrapping it.
expect {
    m = play(init(3), ["aim 4", "launch", "tick 30", "pulse 7"])
    snap = snapshot(m)
    capped = update({ ..flight(0, 2, 4), level: 100000 }, 0, "next")
    rich = update({ ..flight(0, 2, 4), total: 18446744073709551610 }, 0, "next")
    restore(snap) == m
        and restore(Str.replace_first(snap, "\"launched\":true", "\"launched\":\"true\"")) == init(0)
        and restore(Str.replace_first(snap, "\"pulses\":[[30,7]]", "\"pulses\":\"x\"")) == init(0)
        and restore(Str.replace_first(snap, "[[30,7]]", "[[\"30\",7]]")) == init(0)
        and restore(Str.replace_first(snap, "[[30,7]]", "[[30,\"7\"]]")) == init(0)
        and restore(Str.replace_first(snap, "\"aim\":4,", "")) == init(0)
        and restore(Str.replace_first(snap, "\"tick\":30,", "")) == init(0)
        and capped.level == 100000 and Str.contains(capped.notice, "level cap")
        and restore(snapshot(capped)) == capped
        and rich.total == 18446744073709551615
}

## Second pass: a loss plays to completion with its unbanked score named,
## NEXT skips disclosing the heading/power reset, and the next course
## then wins and banks; a gated crash names the score it does not bank
## (100 for the gate plus 31 progress points toward the next).
expect {
    lost = flight(0, 0, 5)
    skipped = update(lost, 0, "next")
    won = play(skipped, ["hint", "launch", "tick 600"])
    banked = update(won, 0, "next")
    crashed = play(init(0), ["aim 2", "power 4", "launch", "tick 20", "pulse 1", "tick 600"])
    retried = update(crashed, 0, "retry")
    lost.phase == "lost" and Str.contains(lost.notice, "not banked")
        and skipped.seed == 1 and skipped.level == 1 and skipped.total == 0
        and Str.contains(skipped.notice, "Heading 0, power 5")
        and won.phase == "arrived" and score(won) == 600
        and banked.level == 2 and banked.total == 600 and banked.pulses == 2
        and crashed.phase == "crashed" and Str.contains(crashed.notice, "score 131")
        and Str.contains(crashed.notice, "not banked")
        and retried.aim == 2 and retried.power == 4
        and Str.contains(retried.notice, "not banked")
}

# +/- adjust power like w/s, clamped to 1..9.
expect {
    up = update(init(0), 0, "+")
    up.power == init(0).power + 1 and update(up, 0, "-").power == init(0).power
        and update({ ..init(0), power: 9 }, 0, "+").power == 9
        and update({ ..init(0), power: 1 }, 0, "-").power == 1
}

## Arcade-quarter: button-only win and lose to completion. Every input
## is a verbatim Buttons label; [tick] is the flying clock button.
expect {
    won = play(init(0), List.concat(["[>]", "[>]", "[v]", "[launch]"], List.repeat("[tick]", 53)))
    hinted = play(init(0), List.concat(["[hint]", "[launch]"], List.repeat("[tick]", 53)))
    banked = update(won, 0, "[next]")
    won.phase == "arrived" and won.t == 53 and score(won) == 650 and grade(won) == "S"
        and Str.contains(won.notice, "grade S") and Str.contains(view(won), "grade S")
        and Str.contains(view(won), "Buttons: [next] [retry] [help] [score]")
        and hinted.phase == "arrived" and score(hinted) == 600 and grade(hinted) == "A"
        and banked.level == 2 and banked.total == 650 and banked.pulses == 2
        and Str.contains(records(won), "\"grade\":\"S\"")
        and Str.contains(records(won), "\"max_score\":650")
}
expect {
    lost = play(init(0), List.concat(["[launch]"], List.repeat("[tick]", 35)))
    skipped = update(lost, 0, "[next]")
    retried = update(lost, 0, "[retry]")
    lost.phase == "lost" and lost.t == 35 and score(lost) == 49 and grade(lost) == "F"
        and Str.contains(lost.notice, "grade F")
        and Str.contains(view(lost), "Buttons: [retry] [next] [help] [score]")
        and skipped.seed == 1 and skipped.level == 1 and skipped.total == 0
        and retried.phase == "aiming" and retried.seed == 0 and retried.aim == 0 and retried.power == 5
}

## Arcade-quarter: grade bands, score command, and state-aware Buttons
## rows in every phase; refusals change only the notice.
expect {
    won = flight(0, 2, 4)
    m = play(init(1), ["launch", "tick 10"])
    queried = update(m, 0, "[score]")
    grade(won) == "S"
        and grade({ ..won, t: 61 }) == "A"
        and grade({ ..won, hint_used: Bool.True }) == "A"
        and grade({ ..won, pulses: 1 }) == "B"
        and grade({ ..won, pulses: 0 }) == "C"
        and grade({ ..won, pulses: 0, hint_used: Bool.True }) == "D"
        and grade({ ..m, phase: "crashed", gate: 3 }) == "D"
        and grade({ ..m, phase: "crashed", gate: 2 }) == "F"
        and grade(init(0)) == "-" and grade(m) == "-"
        and max_score(init(0)) == 650 and max_score({ ..init(0), level: 2 }) == 600 and max_score({ ..init(0), level: 9 }) == 550
        and state(queried) == state(m) and queried.log == m.log and Str.contains(queried.notice, "Score 25/650, grade -")
        and update(m, 0, "grade").notice == queried.notice
        and Str.contains(view(init(0)), "Buttons: [hint] [launch]")
        and Str.contains(view(update(m, 0, "pause")), "Buttons: [resume] [reset] [help] [score]")
        and Str.contains(view(won), "GOAL: all 4 gates cleared - score 650/650, grade S")
}

## Arcade-quarter: tick-limit escalation past level 3, and a forged
## banked total beyond what perfect play could reach is refused while
## a legitimately banked snapshot still restores byte-identically.
expect {
    late = { ..play(init(0), ["launch"]), level: 11, pulses: 1, t: 119 }
    timed_out = update(late, 0, "[tick]")
    banked = update(flight(0, 2, 4), 0, "next")
    forged = Str.replace_first(snapshot(init(0)), "\"total\":0", "\"total\":650")
    forged_odd = Str.replace_first(snapshot(banked), "\"total\":650", "\"total\":625")
    forged_over = Str.replace_first(snapshot(banked), "\"total\":650", "\"total\":700")
    tick_limit(1) == 600 and tick_limit(3) == 600 and tick_limit(4) == 540 and tick_limit(10) == 180 and tick_limit(11) == 120 and tick_limit(100000) == 120
        and par_of(0) == 60 and par_of(3) == 100
        and timed_out.phase == "lost" and timed_out.t == 120 and Str.contains(timed_out.notice, "grade F")
        and Str.contains(view(late), "tick 119/120")
        and max_banked(1) == 0 and max_banked(2) == 650 and max_banked(3) == 1250 and max_banked(4) == 1800
        and restore(snapshot(banked)) == banked
        and restore(forged) == init(0)
        and restore(forged_odd) == init(0)
        and restore(forged_over) == init(0)
}

# Genuine in-loop endless escalation: arrival banks score into total, advances level, shrinks pulses & tick_ms.
expect {
    em = update(init(0), 1, "endless")
    arrived = { ..em, phase: "arrived", gate: 4, t: 55, pulses: 3 }
    lvl2 = update(arrived, 1, "next")
    em.endless_mode
    and lvl2.endless_mode
    and lvl2.level == 2
    and lvl2.total > 0
    and lvl2.pulses < em.pulses
    and tick_ms(lvl2) < tick_ms(em)
    and Str.contains(records(lvl2), "\"endless_mode\":true")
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

## R4.18 Slalom Physics: deterministic course obstacles and lateral edge-carving impulse with speed drag.

slalom_obstacle_at : U64, I64, I64 -> Bool
slalom_obstacle_at = |course, cell_x, cell_y| {
    cx = course.to_i64_wrap()
    cell_x >= 6
        and cell_x <= 42
        and cell_y >= 2
        and cell_y <= 21
        and ((cell_x * 7 + cell_y * 13 + cx * 5) % 29 == 0)
}

## Carving redirects lateral velocity (-90 north for carve left, +90 south for carve right)
## while shedding 15% forward speed as edge-bite snow/ice drag.
carve_impulse : I64, I64, Str -> { dvx : I64, dvy : I64, drag : I64 }
carve_impulse = |vx, _vy, cmd| {
    dvy = if cmd == "carve left" { -90 } else { 90 }
    drag = if vx > 0 { vx * 15 / 100 } else { 0 }
    { dvx: 0, dvy: dvy, drag: drag }
}

expect {
    # R4.18 Slalom obstacles and edge-carving physics verification.
    launched = update(init(1), 1, "launch")
    imp_l = carve_impulse(400, 0, "carve left")
    imp_r = carve_impulse(400, 0, "carve right")
    carved = update(launched, 1, "carve left")
    obs_probe = { ..launched, course: 0, difficulty: "hard", px: 11 * unit - 100, py: 3 * unit, vx: 100, vy: 0 }
    after_obs = step(obs_probe)
    after_unscrubbed = step({ ..obs_probe, difficulty: "normal" })
    imp_l.dvy == -90
        and imp_r.dvy == 90
        and imp_l.drag == 60
        and carved.t == launched.t + 1
        and slalom_obstacle_at(0, 11, 3)
        and !slalom_obstacle_at(0, 1, 1)
        and Str.contains(after_obs.notice, "slalom obstacle")
        and after_obs.vx < after_unscrubbed.vx
}

# Regression (P4-I3): difficulty persists additively across snapshot/restore while normal stays byte-identical.
expect {
    m_norm = init(2)
    m_hard = update(m_norm, 1, "difficulty hard")
    r_hard = restore(snapshot(m_hard))
    !Str.contains(snapshot(m_norm), "\"difficulty\"")
        and r_hard.difficulty == "hard"
        and r_hard.seed == 2
}

