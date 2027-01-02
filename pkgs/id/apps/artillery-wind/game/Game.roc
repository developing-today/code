# Artillery Duel: two hilltop cannons trade shells across seeded terrain.
#
# The field is 40 columns by 16 rows. Your cannon (P) stands on column 4 and
# the computer's (C) on column 37. Choose an angle from 15 to 75 degrees in
# steps of five and a power from 10 to 30, then fire. Shells fly a
# fixed-point arc: 64 sub-units per square, gravity 4 per step and this
# volley's wind added to the horizontal speed every step. A shell that lands
# within one column of a cannon destroys it; any other landing digs a crater.
# The computer answers each of your shots in the same wind, aiming wide at
# first and closer every volley; the view shows its aim offset and warns
# when it is dialled in, and warns before a shot that would land on your
# own cannon or leave the field. Near misses score live points and the
# closest miss is tracked. Win a round to bank your score and take [Next]:
# a new field, a tighter enemy aim and fewer volleys. Lose and [Retry]
# replays the round with banked score kept; Reset starts over.
#
# Controls are the on-screen buttons ([Angle+] [Angle-] [Power-] [Power+]
# [Fire] [Level] [Next] [Retry] [Reset]), the keys W/S, A/D, X, V, N, R, or
# plain words (fire, angle+, power-, level, next, retry, restart); every
# alias canonicalises to the same single tape character, so snapshots stay
# in the original AW1 format and old snapshots restore unchanged.
import lib.RocNum
import kit.Tape
import rng.Rng
import kit.Record
import lib.RocList
import primitives.Cohort

Model : {
    seed : U64, difficulty : U64, heights : List(U64), rng : U64, wind : U64,
    angle : U64, power : U64, volley : U64, trail : List(U64),
    cpu_angle : U64, cpu_power : U64, points : U64, phase : Str, notice : Str, path : Str,
    round : U64, total : U64, best : U64, endless : Bool,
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

columns : U64
columns = 40

rows : U64
rows = 16

gravity : I64
gravity = 4

own_column : U64
own_column = 3

rival_column : U64
rival_column = 36

volley_limit : U64
volley_limit = 20

max_steps : U64
max_steps = 400

## Accepted inputs before the run ends.
max_path : U64
max_path = 2400

seed_count : U64
seed_count = 90

missing : U64
missing = 99

at : List(U64), U64 -> U64
at = |items, i| List.get(items, i) ?? 0

## ---- ballistics ----------------------------------------------------------------

## Cosine and sine times 256 for 15, 20, ... 75 degrees.
cosines : List(U64)
cosines = [247, 241, 232, 222, 210, 196, 181, 165, 147, 128, 108, 88, 66]

sines : List(U64)
sines = [66, 88, 108, 128, 147, 165, 181, 196, 210, 222, 232, 241, 247]

degrees : U64 -> U64
degrees = |angle| 15 + 5 * angle

Flight : { impact : U64, trail : List(U64) }

## Flies a shell from `col` and reports the landing column (or `missing`
## when it leaves the field) and the squares it passed through.
flight : List(U64), U64, U64, U64, U64, Bool -> Flight
flight = |heights, col, angle, power, wind, leftward| {
    speed_x = (power * at(cosines, angle) * 7 / 512).to_i64_wrap()
    speed_y = (power * at(sines, angle) * 7 / 512).to_i64_wrap()
    push = wind.to_i64_wrap() - 3
    width = (columns * 64).to_i64_wrap()
    first = {
        x: (col * 64 + 32).to_i64_wrap(),
        y: ((at(heights, col) + 1) * 64).to_i64_wrap(),
        vx: if leftward { 0 - speed_x } else { speed_x },
        vy: speed_y,
        trail: [],
    }
    ended = List.fold_until(RocList.indices(max_steps), { shell: first, impact: missing }, |acc, _step| {
        s = acc.shell
        x = s.x + s.vx
        y = s.y + s.vy
        moved = { ..s, x, y, vx: s.vx + push, vy: s.vy - gravity }
        if x < 0 or x >= width {
            Break({ ..acc, shell: moved })
        } else {
            c = (x / 64).to_u64_wrap()
            if y <= (at(heights, c) * 64).to_i64_wrap() {
                Break({ shell: moved, impact: c })
            } else if y < (rows * 64).to_i64_wrap() {
                Continue({ ..acc, shell: { ..moved, trail: List.append(s.trail, (y / 64).to_u64_wrap() * columns + c) } })
            } else {
                Continue({ ..acc, shell: moved })
            }
        }
    })
    { impact: ended.impact, trail: ended.shell.trail }
}

crater : List(U64), U64 -> List(U64)
crater = |heights, c| List.map_with_index(heights, |h, k| {
    depth = if k == c { 2 } else if RocNum.abs_diff(k, c) == 1 { 1 } else { 0 }
    if h > depth { h - depth } else { 0 }
})

near : U64, U64 -> Bool
near = |a, b| RocNum.abs_diff(a, b) <= 1

## ---- seeded field --------------------------------------------------------------

## Two seeded hills on a flat plain, each a stepped tent.
hill : U64, U64, U64 -> U64
hill = |x, centre, height| {
    d = RocNum.abs_diff(x, centre) / 2
    if d < height { height - d } else { 0 }
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    c1 = Rng.park_miller_sample(s + 1, 8)
    c2 = Rng.park_miller_sample(c1.rng, 8)
    a1 = Rng.park_miller_sample(c2.rng, 5)
    a2 = Rng.park_miller_sample(a1.rng, 5)
    heights = List.map(RocList.indices(columns), |x| {
        raised = 3 + hill(x, c1.index + 12, a1.index + 4) + hill(x, c2.index + 21, a2.index + 4)
        if raised > 13 { 13 } else { raised }
    })
    wind = Rng.park_miller_sample(a2.rng, 7)
    {
        seed: s, difficulty, heights, rng: wind.rng, wind: wind.index,
        angle: 6, power: 20, volley: 1, trail: [], cpu_angle: 0, cpu_power: 0, points: 0,
        phase: "in_progress", notice: "Set angle and power, then fire at the cannon on the right (column 37; you are column 4).", path: "",
        round: 1, total: 0, best: missing, endless: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

## Rounds escalate past the chosen level: the seed and difficulty fields
## stay the snapshot header's origin values, while the effective level,
## the enemy spread and the volley limit all tighten with the round.
effective_difficulty : Model -> U64
effective_difficulty = |m| {
    raised = m.difficulty + m.round - 1
    if raised > 3 { 3 } else { raised }
}

level : Model -> Str
level = |m| Record.level_name(effective_difficulty(m))

round_limit : Model -> U64
round_limit = |m| {
    cut = (m.round - 1) * 2
    if cut > 6 { volley_limit - 6 } else { volley_limit - cut }
}

## How wide of your cannon the enemy aims on volley one; it closes by one
## column every volley, so offset 1 means the next reply can kill.
cpu_spread : Model -> U64
cpu_spread = |m| {
    raised = m.difficulty + m.round - 1
    if raised == 1 { 8 } else if raised == 2 { 6 } else if raised == 3 { 4 } else if raised == 4 { 3 } else { 2 }
}

cpu_offset : Model -> U64
cpu_offset = |m| {
    spread = cpu_spread(m)
    if spread > m.volley - 1 { spread - (m.volley - 1) } else { 0 }
}

Pick : { distance : U64, angle : U64, power : U64 }

## The computer picks the angle and power whose landing is closest to its
## aim point. The aim starts `cpu_spread` columns wide on a seeded side
## and closes by one column every volley.
cpu_pick : Model, List(U64) -> { rng : U64, pick : Pick }
cpu_pick = |m, heights| {
    off = cpu_offset(m)
    side = Rng.park_miller_sample(m.rng, 2)
    aim = if side.index == 0 { own_column + off } else if own_column > off { own_column - off } else { 0 }
    chosen = List.fold(RocList.indices(13), { distance: 999, angle: 6, power: 20 }, |best, a|
        List.fold(RocList.indices(21), best, |inner, k| {
            p = k + 10
            landing = flight(heights, rival_column, a, p, m.wind, Bool.True).impact
            if landing == missing or near(landing, rival_column) { inner }
            else if RocNum.abs_diff(landing, aim) < inner.distance { { distance: RocNum.abs_diff(landing, aim), angle: a, power: p } }
            else { inner }
        }))
    { rng: side.rng, pick: chosen }
}

winning : Model, Str -> Model
winning = |m, why| {
    gained = m.points + 300 + 20 * (round_limit(m) - m.volley)
    if m.endless {
        base = start(m.seed + m.round * 17, m.difficulty)
        { ..base, seed: m.seed, round: m.round + 1, total: m.total + gained, path: m.path, endless: Bool.True, notice: "WIN! ${why} Endless round ${(m.round + 1).to_str()}: banked score ${(m.total + gained).to_str()}, tighter aim & fewer volleys!" }
    } else {
        { ..m, phase: "won", points: gained, notice: "WIN! ${why} Next banks this score into round ${(m.round + 1).to_str()} on a new field with a tighter enemy aim; Reset starts over." }
    }
}

fire : Model -> Model
fire = |m0| {
    m = { ..m0, path: "${m0.path}x" }
    shot = flight(m.heights, own_column, m.angle, m.power, m.wind, Bool.False)
    gap_rival = if shot.impact == missing { missing } else { RocNum.abs_diff(shot.impact, rival_column) }
    bonus = if gap_rival <= 15 and gap_rival > 1 { (16 - gap_rival) * 5 } else { 0 }
    best = if gap_rival < m.best { gap_rival } else { m.best }
    scored = { ..m, best, points: m.points + bonus }
    if shot.impact != missing and near(shot.impact, rival_column) {
        winning({ ..scored, trail: shot.trail }, "Direct hit on the enemy cannon.")
    } else if shot.impact != missing and near(shot.impact, own_column) {
        { ..scored, trail: shot.trail, phase: "lost", notice: "Your shell came down on your own cannon. Retry this round or Reset." }
    } else {
        dug = if shot.impact == missing { scored.heights } else { crater(scored.heights, shot.impact) }
        answer = cpu_pick(scored, dug)
        reply = flight(dug, rival_column, answer.pick.angle, answer.pick.power, scored.wind, Bool.True)
        after = { ..scored, trail: List.concat(shot.trail, reply.trail), cpu_angle: answer.pick.angle, cpu_power: answer.pick.power }
        if reply.impact != missing and near(reply.impact, own_column) {
            { ..after, heights: dug, phase: "lost", notice: "The enemy shell found your cannon. Retry this round or Reset." }
        } else if reply.impact != missing and near(reply.impact, rival_column) {
            winning({ ..after, heights: dug }, "The enemy shelled itself.")
        } else {
            heights = if reply.impact == missing { dug } else { crater(dug, reply.impact) }
            gust = Rng.park_miller_sample(answer.rng, 7)
            settled = { ..after, heights, rng: gust.rng, wind: gust.index }
            if scored.volley >= round_limit(scored) {
                { ..settled, phase: "lost", notice: "Out of shells. Retry this round or Reset." }
            } else {
                missed = if shot.impact == missing { "Your shell left the field." }
                    else if shot.impact < rival_column { "Your shell landed in column ${(shot.impact + 1).to_str()}, ${gap_rival.to_str()} short of the enemy cannon." }
                    else { "Your shell landed in column ${(shot.impact + 1).to_str()}, ${gap_rival.to_str()} past the enemy cannon." }
                scored_text = if bonus > 0 { " Near miss: +${bonus.to_str()} points." } else { "" }
                replied = if reply.impact == missing { "The enemy shell left the field." }
                    else { "Enemy shell landed in column ${(reply.impact + 1).to_str()}, ${RocNum.abs_diff(reply.impact, own_column).to_str()} from your cannon." }
                close = if reply.impact != missing and RocNum.abs_diff(reply.impact, own_column) <= 2 { " WARNING: the enemy is ranging in on you!" } else { "" }
                { ..settled, volley: scored.volley + 1, notice: "${missed}${scored_text} ${replied}${close}" }
            }
        }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "Out of moves. Reset to start over." } } else { m }

adjust : Model, Str -> Model
adjust = |m, key|
    if key == "w" and m.angle < 12 { { ..m, angle: m.angle + 1, path: "${m.path}w" } }
    else if key == "s" and m.angle > 0 { { ..m, angle: m.angle - 1, path: "${m.path}s" } }
    else if key == "d" and m.power < 30 { { ..m, power: m.power + 1, path: "${m.path}d" } }
    else if key == "a" and m.power > 10 { { ..m, power: m.power - 1, path: "${m.path}a" } }
    else { m }

## Buttons, plain words and capitals all canonicalise to the one tape
## character the game has always recorded, so the path (and therefore the
## AW1 snapshot) is identical however the input was spelled.
canonical : Str -> Str
canonical = |key|
    if key == "w" or key == "W" or key == "angle+" or key == "Angle+" or key == "[Angle+]" or key == "up" or key == "Up" or key == "raise" { "w" }
    else if key == "s" or key == "S" or key == "angle-" or key == "Angle-" or key == "[Angle-]" or key == "down" or key == "Down" or key == "lower" { "s" }
    else if key == "d" or key == "D" or key == "power+" or key == "Power+" or key == "[Power+]" or key == "right" or key == "Right" or key == "stronger" { "d" }
    else if key == "a" or key == "A" or key == "power-" or key == "Power-" or key == "[Power-]" or key == "left" or key == "Left" or key == "weaker" { "a" }
    else if key == "x" or key == "X" or key == "fire" or key == "Fire" or key == "[Fire]" or key == "shoot" or key == "Shoot" or key == "enter" or key == "space" { "x" }
    else if key == "v" or key == "V" or key == "level" or key == "Level" or key == "[Level]" or key == "difficulty" { "v" }
    else if key == "n" or key == "N" or key == "next" or key == "Next" or key == "[Next]" or key == "continue" { "n" }
    else if key == "r" or key == "R" or key == "retry" or key == "Retry" or key == "[Retry]" { "r" }
    else if key == "reset" or key == "Reset" or key == "[Reset]" or key == "restart" or key == "Restart" { "reset" }
    else if key == "e" or key == "E" or key == "endless" or key == "Endless" or key == "[Endless]" { "e" }
    else { key }

## A fresh field for `round`, derived from the origin seed so the snapshot
## header never changes; only the appended "n"/"r" tape character records
## the transition, and old tapes (which contain neither) replay as before.
round_model : Model, U64, U64, Str, Str -> Model
round_model = |m, round, total, path, notice| {
    base = start(m.seed + (round - 1) * 17, m.difficulty)
    { ..base, seed: m.seed, round, total, path, endless: m.endless, notice }
}

next_round : Model -> Model
next_round = |m| round_model(m, m.round + 1, m.total + m.points, "${m.path}n", "Round ${(m.round + 1).to_str()}: new field, tighter enemy aim, fewer volleys. Banked score ${(m.total + m.points).to_str()}.")

retry_round : Model -> Model
retry_round = |m| round_model(m, m.round, m.total, "${m.path}r", "Round ${m.round.to_str()} again: same field, banked score ${m.total.to_str()} kept.")

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, raw| {
    key = canonical(raw)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "e" and Str.count_utf8_bytes(m.path) < max_path {
        if m.phase == "won" {
            next_round({ ..m, endless: Bool.True })
        } else {
            { ..m, endless: !m.endless, path: "${m.path}e", notice: if !m.endless { "Endless mode ON: wins auto-advance to harder rounds while keeping score." } else { "Endless mode OFF." } }
        }
    }
    else if key == "n" and m.phase == "won" and Str.count_utf8_bytes(m.path) < max_path { next_round(m) }
    else if key == "r" and m.phase == "lost" and Str.count_utf8_bytes(m.path) < max_path { retry_round(m) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "x" { capped(fire(m)) }
    else { capped(adjust(m, key)) }
}

wants : Model -> Str
wants = |_m| "{}"

## ---- view ----------------------------------------------------------------------

wind_text : Model -> Str
wind_text = |m|
    if m.wind > 3 { "Wind ${Str.join_with(List.repeat(">", m.wind - 3), "")} ${(m.wind - 3).to_str()} (pushes right)" }
    else if m.wind < 3 { "Wind ${Str.join_with(List.repeat("<", 3 - m.wind), "")} ${(3 - m.wind).to_str()} (pushes left)" }
    else { "Wind calm" }

angle_bar : Model -> Str
angle_bar = |m| "${Str.join_with(List.repeat("-", m.angle), "")}*${Str.join_with(List.repeat("-", 12 - m.angle), "")}"

power_bar : Model -> Str
power_bar = |m| "${Str.join_with(List.repeat("-", m.power - 10), "")}*${Str.join_with(List.repeat("-", 30 - m.power), "")}"

## One warning at a time, most urgent first: a shot that would land on
## your own cannon, an enemy reply that can kill, a shot off the field.
warning_text : Model -> Str
warning_text = |m| {
    impact = if m.phase == "in_progress" { flight(m.heights, own_column, m.angle, m.power, m.wind, Bool.False).impact } else { missing }
    if impact != missing and near(impact, own_column) { "\nWARNING: that shot lands on your own cannon - change angle or power." }
    else if m.phase == "in_progress" and cpu_offset(m) <= 1 { "\nWARNING: enemy aim is dialled in - this may be your last volley." }
    else if m.phase == "in_progress" and impact == missing { "\nWARNING: that shot leaves the field." }
    else { "" }
}

button_row : Model -> Str
button_row = |m|
    if m.phase == "won" { "[Next] [Reset]" }
    else if m.phase == "lost" { "[Retry] [Reset]" }
    else if m.path == "" { "[Angle+] [Angle-] [Power-] [Power+] [Fire] [Level]" }
    else { "[Angle+] [Angle-] [Power-] [Power+] [Fire]" }

square : Model, U64, U64 -> Str
square = |m, row, col| {
    ground = at(m.heights, col)
    if col == own_column and row == ground { "P" }
    else if col == rival_column and row == ground { "C" }
    else if row < ground { "#" }
    else if List.any(m.trail, |t| t == row * columns + col) { "." }
    else { " " }
}

field : Model -> Str
field = |m| Str.join_with(List.map(RocList.indices(rows), |k| Str.join_with(List.map(RocList.indices(columns), |col| square(m, rows - 1 - k, col)), "")), "\n")

view : Model -> Str
view = |m| {
    reply = if m.volley == 1 and m.cpu_power == 0 { "" } else { "  Enemy ${degrees(m.cpu_angle).to_str()} deg, power ${m.cpu_power.to_str()}" }
    aim = "Angle ${degrees(m.angle).to_str()} deg  Power ${m.power.to_str()}${reply}  (${angle_bar(m)}) (${power_bar(m)})"
    closest = if m.best == missing { "none yet" } else { "${m.best.to_str()} columns" }
    progress = "Closest miss: ${closest}  Enemy aim offset: ${cpu_offset(m).to_str()}${warning_text(m)}"
    hint = if m.phase == "won" { "N next round  Reset restart" }
        else if m.phase == "lost" { "R retry round  Reset restart" }
        else if m.path == "" { "W/S angle  A/D power  X fire  V level before play" }
        else { "W/S angle  A/D power  X fire" }
    "ARTILLERY DUEL  ${level(m)}  Round ${m.round.to_str()}  Volley ${m.volley.to_str()} of ${round_limit(m).to_str()}  Score ${(m.total + m.points).to_str()}  ${wind_text(m)}\n${field(m)}\n${aim}\n${progress}\n${m.notice}\n${button_row(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_diff = effective_difficulty(m)
    ar_lvl = level(m)
    ar_pts = (m.total + m.points).to_str()
    ar_summary = "Artillery Duel ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"artillery-wind\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":true,\"level\":\"${ar_lvl}\",\"difficulty\":${ar_diff.to_str()},\"round\":${m.round.to_str()},\"moves\":${m.volley.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${ar_diff.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"volley\":${m.volley.to_str()},\"round\":${m.round.to_str()},\"closest\":${m.best.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the origin seed and level; the tape holds every accepted
# input as its canonical character, so restore recomputes the terrain, the
# craters, the computer's answers and any round transitions ("n"/"r").
# The format is unchanged (AW1): snapshots taken before buttons, aliases,
# live scoring and rounds contain none of the new characters and restore
# exactly as they did.
snapshot : Model -> Str
snapshot = |m| Tape.write("AW1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "AW1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: two ranging shots, then six more power for a hit.
route_zero : Str
route_zero = "xxddddddx"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.points == 640 and out.volley == 3 and restore(snapshot(out)) == out
}
expect init(0).heights == [3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 4, 4, 6, 6, 8, 8, 10, 10, 11, 10, 11, 10, 10, 8, 8, 6, 6, 5, 5, 4, 4, 3, 3, 3, 3, 3, 3, 3, 3]
expect init(0).wind == 0 and init(0).rng == 2078669041
expect {
    calm = flight(init(0).heights, own_column, 6, 20, 0, Bool.False)
    calm.impact == 7 and List.len(calm.trail) == 26 and List.first(calm.trail) == Ok(164) and List.last(calm.trail) == Ok(128)
}
expect {
    one = play(init(0), "x")
    one.volley == 2 and one.wind == 6 and one.cpu_angle == 12 and one.cpu_power == 19 and List.take_first(one.heights, 10) == [2, 1, 2, 3, 3, 3, 2, 1, 2, 3]
}
expect {
    two = play(init(0), "xx")
    two.volley == 3 and two.wind == 3 and two.cpu_angle == 4 and two.cpu_power == 30
}
expect play(start(0, 1), "x").cpu_power == 30 and play(start(0, 1), "x").cpu_angle == 4 and play(start(0, 3), "x").cpu_angle == 12
expect {
    own = play(init(0), "aaaaaaaaaax")
    own.phase == "lost" and own.power == 10 and Str.contains(own.notice, "own cannon")
}
expect {
    worn = play(init(0), Str.join_with(List.repeat("x", 20), ""))
    worn.phase == "lost" and worn.volley == 6 and worn.cpu_angle == 5 and worn.cpu_power == 28
}
expect play(init(0), "wwwwwwwwwwwwwwwwwwww").angle == 12 and play(init(0), "wwwwwwwwwwwwwwwwwwww").path == "wwwwww"
expect play(init(0), "ssssssssssssssssssss").angle == 0 and play(init(0), "dddddddddddddddddddd").power == 30 and play(init(0), "aaaaaaaaaaaaaaaaaaaa").power == 10
expect crater(init(0).heights, 1) == List.concat([2, 1, 2], List.drop_first(init(0).heights, 3))
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "wv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("AW1104") == init(0) and restore("AW1002") == init(0) and restore("AW1") == init(0) and restore("bad") == init(0)
expect Str.contains(view(init(0)), "Wind <<< 3") and Str.contains(view(init(0)), "Angle 45 deg  Power 20") and Str.contains(view(init(0)), "V level before play")
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")

## Buttons and plain words canonicalise to the recorded tape characters.
expect update(init(0), 1, "[Fire]") == play(init(0), "x") and update(init(0), 1, "fire") == play(init(0), "x") and update(init(0), 1, "Shoot") == play(init(0), "x")
expect update(init(0), 1, "[Angle+]") == play(init(0), "w") and update(init(0), 1, "angle-") == play(init(0), "s") and update(init(0), 1, "Power+") == play(init(0), "d") and update(init(0), 1, "power-") == play(init(0), "a")
expect update(init(0), 1, "level") == play(init(0), "v") and update(init(0), 1, "W") == play(init(0), "w") and snapshot(update(init(0), 1, "fire")) == snapshot(play(init(0), "x"))
expect Str.contains(view(init(0)), "[Angle+] [Angle-] [Power-] [Power+] [Fire] [Level]") and Str.contains(view(play(init(0), "x")), "[Fire]") and Str.contains(view(play(init(0), "x")), "[Level]") == Bool.False
## Reset keeps the chosen level instead of dropping back to Normal.
expect update(play(init(0), "v"), 1, "reset") == start(0, 3) and update(play(init(0), route_zero), 1, "restart") == init(0)

## Live score and progress: 35 degrees at full power lands 15 short.
expect {
    near_miss = play(init(0), "ssddddddddddx")
    near_miss.points == 5 and near_miss.best == 15 and Str.contains(view(near_miss), "Score 5") and Str.contains(view(near_miss), "Closest miss: 15 columns")
}
expect play(init(0), route_zero).best <= 1 and Str.contains(view(init(0)), "Score 0") and Str.contains(view(init(0)), "Closest miss: none yet")

## Warnings: self-hit aim, enemy dialled in, and none at the start.
expect Str.contains(view(play(init(0), "aaaaaaaaaa")), "WARNING: that shot lands on your own cannon")
expect Str.contains(view({ ..init(0), volley: 6 }), "WARNING: enemy aim is dialled in")
expect Str.contains(view(init(0)), "WARNING") == Bool.False and Str.contains(view(init(0)), "Enemy aim offset: 6")

## Win, then [Next]: score banked, round 2 escalates, snapshot replays.
expect {
    won = play(init(0), route_zero)
    round_two = update(won, 1, "[Next]")
    won.phase == "won" and Str.contains(view(won), "[Next] [Reset]")
        and round_two.phase == "in_progress" and round_two.round == 2 and round_two.total == 640 and round_two.points == 0 and round_two.volley == 1
        and round_two.seed == 0 and round_two.difficulty == 2 and cpu_spread(round_two) == 4 and cpu_spread(init(0)) == 6
        and Str.contains(view(round_two), "Round 2") and Str.contains(view(round_two), "Volley 1 of 18") and Str.contains(view(round_two), "Score 640")
        and restore(snapshot(round_two)) == round_two and update(init(0), 1, "next") == init(0)
}
## Lose, then [Retry]: same round and field, and the route wins from there.
expect {
    lost = play(init(0), "aaaaaaaaaax")
    retried = update(lost, 1, "retry")
    lost.phase == "lost" and Str.contains(view(lost), "[Retry] [Reset]")
        and retried.phase == "in_progress" and retried.round == 1 and retried.volley == 1 and retried.heights == init(0).heights
        and restore(snapshot(retried)) == retried and play(retried, route_zero).phase == "won"
        and update(init(0), 1, "retry") == init(0)
}

## Endless mode auto-advances past round 1 without stopping on "won", banking score and tightening enemy aim/volleys.
expect {
    e0 = update(init(0), 1, "endless")
    e2 = play(e0, route_zero)
    e0.endless
        and e2.phase == "in_progress"
        and e2.round == 2
        and e2.total == 640
        and cpu_spread(e2) < cpu_spread(init(0))
        and round_limit(e2) < round_limit(init(0))
        and restore(snapshot(e2)) == e2
}

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"artillery-wind\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
}
