# Artillery Duel: two hilltop cannons trade shells across seeded terrain.
#
# The field is 40 columns by 16 rows. Your cannon (P) stands on column 4 and
# the computer's (C) on column 37. Choose an angle from 15 to 75 degrees in
# steps of five and a power from 10 to 30, then fire. Shells fly a
# fixed-point arc: 64 sub-units per square, gravity 4 per step and this
# volley's wind added to the horizontal speed every step. A shell that lands
# within one column of a cannon destroys it; any other landing digs a crater.
# The computer answers each of your shots in the same wind, aiming wide at
# first and closer every volley. Win within 20 volleys.
import kit.Tape
import rng.Rng
import kit.Record
import lib.RocList

Model : {
    seed : U64, difficulty : U64, heights : List(U64), rng : U64, wind : U64,
    angle : U64, power : U64, volley : U64, trail : List(U64),
    cpu_angle : U64, cpu_power : U64, points : U64, phase : Str, notice : Str, path : Str,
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

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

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
    depth = if k == c { 2 } else if gap(k, c) == 1 { 1 } else { 0 }
    if h > depth { h - depth } else { 0 }
})

near : U64, U64 -> Bool
near = |a, b| gap(a, b) <= 1

## ---- seeded field --------------------------------------------------------------

## Two seeded hills on a flat plain, each a stepped tent.
hill : U64, U64, U64 -> U64
hill = |x, centre, height| {
    d = gap(x, centre) / 2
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
        phase: "in_progress", notice: "Set angle and power, then fire at the cannon on the right.", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

Pick : { distance : U64, angle : U64, power : U64 }

## The computer picks the angle and power whose landing is closest to its
## aim point. The aim starts 8, 6 or 4 columns wide (Easy, Normal, Hard) on
## a seeded side and closes by one column every volley.
cpu_pick : Model, List(U64) -> { rng : U64, pick : Pick }
cpu_pick = |m, heights| {
    spread = if m.difficulty == 1 { 8 } else if m.difficulty == 2 { 6 } else { 4 }
    off = if spread > m.volley - 1 { spread - (m.volley - 1) } else { 0 }
    side = Rng.park_miller_sample(m.rng, 2)
    aim = if side.index == 0 { own_column + off } else if own_column > off { own_column - off } else { 0 }
    chosen = List.fold(RocList.indices(13), { distance: 999, angle: 6, power: 20 }, |best, a|
        List.fold(RocList.indices(21), best, |inner, k| {
            p = k + 10
            landing = flight(heights, rival_column, a, p, m.wind, Bool.True).impact
            if landing == missing or near(landing, rival_column) { inner }
            else if gap(landing, aim) < inner.distance { { distance: gap(landing, aim), angle: a, power: p } }
            else { inner }
        }))
    { rng: side.rng, pick: chosen }
}

winning : Model, Str -> Model
winning = |m, why| { ..m, phase: "won", points: m.points + 300 + 20 * (volley_limit - m.volley), notice: "WIN! ${why} Press n for the next field." }

fire : Model -> Model
fire = |m0| {
    m = { ..m0, path: "${m0.path}x" }
    shot = flight(m.heights, own_column, m.angle, m.power, m.wind, Bool.False)
    if shot.impact != missing and near(shot.impact, rival_column) {
        winning({ ..m, trail: shot.trail }, "Direct hit on the enemy cannon.")
    } else if shot.impact != missing and near(shot.impact, own_column) {
        { ..m, trail: shot.trail, phase: "lost", notice: "Your shell came down on your own cannon. Reset to retry." }
    } else {
        dug = if shot.impact == missing { m.heights } else { crater(m.heights, shot.impact) }
        answer = cpu_pick(m, dug)
        reply = flight(dug, rival_column, answer.pick.angle, answer.pick.power, m.wind, Bool.True)
        after = { ..m, trail: List.concat(shot.trail, reply.trail), cpu_angle: answer.pick.angle, cpu_power: answer.pick.power }
        if reply.impact != missing and near(reply.impact, own_column) {
            { ..after, heights: dug, phase: "lost", notice: "The enemy shell found your cannon. Reset to retry." }
        } else if reply.impact != missing and near(reply.impact, rival_column) {
            winning({ ..after, heights: dug }, "The enemy shelled itself.")
        } else {
            heights = if reply.impact == missing { dug } else { crater(dug, reply.impact) }
            gust = Rng.park_miller_sample(answer.rng, 7)
            close = if shot.impact == missing or gap(shot.impact, rival_column) >= 6 { 0 } else { 30 - 5 * gap(shot.impact, rival_column) }
            settled = { ..after, heights, rng: gust.rng, wind: gust.index, points: m.points + close }
            if m.volley >= volley_limit {
                { ..settled, phase: "lost", notice: "Out of shells. Reset to retry." }
            } else {
                missed = if shot.impact == missing { "Your shell left the field." } else {
                    off = gap(shot.impact, rival_column)
                    close = if off <= 3 { " CLOSE!" } else { "" }
                    "Your shell landed in column ${(shot.impact + 1).to_str()}, ${off.to_str()} from the enemy.${close}"
                }
                scored = if close > 0 { " Close! +${close.to_str()} pts." } else { "" }
                spread = if m.difficulty == 1 { 8 } else if m.difficulty == 2 { 6 } else { 4 }
                dialled = if spread <= m.volley { " Enemy aim is dialled in!" } else { "" }
                { ..settled, volley: m.volley + 1, notice: "${missed}${scored} The enemy fired back.${dialled}" }
            }
        }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "Out of moves. Reset to retry." } } else { m }

adjust : Model, Str -> Model
adjust = |m, key|
    if key == "w" and m.angle < 12 { { ..m, angle: m.angle + 1, path: "${m.path}w" } }
    else if key == "s" and m.angle > 0 { { ..m, angle: m.angle - 1, path: "${m.path}s" } }
    else if key == "d" and m.power < 30 { { ..m, power: m.power + 1, path: "${m.path}d" } }
    else if key == "a" and m.power > 10 { { ..m, power: m.power - 1, path: "${m.path}a" } }
    else if key == "h" and m.power < 30 { { ..m, power: if m.power + 5 > 30 { 30 } else { m.power + 5 }, path: "${m.path}h" } }
    else if key == "g" and m.power > 10 { { ..m, power: if m.power < 15 { 10 } else { m.power - 5 }, path: "${m.path}g" } }
    else { m }

## Buttons, words and capitals canonicalise to the tape byte, so the
## default deck, text box and terminal all drive the same replay.
canon : Str -> Str
canon = |key|
    if key == "W" or key == "up" or key == "angle+" { "w" }
    else if key == "S" or key == "down" or key == "angle-" { "s" }
    else if key == "D" or key == "right" or key == "power+" { "d" }
    else if key == "A" or key == "left" or key == "power-" { "a" }
    else if key == "X" or key == "fire" or key == "FIRE" or key == "shoot" or key == "enter" or key == "space" { "x" }
    else if key == "n" { "next" }
    else if key == "V" or key == "level" { "v" }
    else if key == "power+5" { "h" }
    else if key == "power-5" { "g" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canon(raw)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "next" and m.phase != "in_progress" { start(m.seed + 1, m.difficulty) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "x" { capped(fire(m)) }
    else { capped(adjust(m, key)) }
}

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## ---- view ----------------------------------------------------------------------

wind_text : Model -> Str
wind_text = |m|
    if m.wind > 3 { "Wind ${Str.join_with(List.repeat(">", m.wind - 3), "")} ${(m.wind - 3).to_str()}" }
    else if m.wind < 3 { "Wind ${Str.join_with(List.repeat("<", 3 - m.wind), "")} ${(3 - m.wind).to_str()}" }
    else { "Wind calm" }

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
    aim = "Angle ${degrees(m.angle).to_str()} deg  Power ${m.power.to_str()}${reply}"
    hint = if m.phase != "in_progress" { "[next] new field  [reset] retry" } else if m.path == "" { "[angle-][angle+] [power-][power+] [FIRE]  W/S angle  A/D power  G/H power -/+5  X fire  V level" } else { "[angle-][angle+] [power-][power+] [FIRE]  W/S angle  A/D power  G/H power -/+5  X fire" }
    danger = if m.phase == "in_progress" and m.volley >= 18 { "  LAST VOLLEYS!" } else { "" }
    prize = if m.phase == "won" { m.points } else { 300 + 20 * (volley_limit - m.volley) }
    "ARTILLERY DUEL  ${level(m)}  Volley ${m.volley.to_str()} of ${volley_limit.to_str()}  ${wind_text(m)}  ${m.points.to_str()} pts  Win pays ${prize.to_str()}${danger}\n${field(m)}\n${aim}\n${m.notice}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "artillery-wind", title: "Artillery Duel", phase: m.phase, level: level(m), difficulty: m.difficulty, score: m.points,
    fields: [{ name: "volley", value: m.volley }],
})

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore recomputes the terrain, the craters and the computer's
# answers.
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
expect Str.contains(view(init(0)), "Wind <<< 3") and Str.contains(view(init(0)), "Angle 45 deg  Power 20") and Str.contains(view(init(0)), "V level")
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")
expect update(init(0), 1, "FIRE") == update(init(0), 1, "x") and update(init(0), 1, "power+5").power == 25 and update(init(0), 1, "power-5").power == 15
expect {
    done = play(init(0), route_zero)
    nxt = update(done, 1, "next")
    nxt.phase == "in_progress" and nxt.seed == 1 and nxt.difficulty == done.difficulty and update(init(0), 1, "next") == init(0)
}
expect update(play(start(0, 3), "x"), 1, "reset").difficulty == 3
expect Str.contains(view(init(0)), "[FIRE]") and Str.contains(play(init(0), "x").notice, "from the enemy")
