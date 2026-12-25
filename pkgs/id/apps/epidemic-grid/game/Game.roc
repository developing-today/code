# Epidemic Grid: an SIR outbreak sandbox on a contact grid.
#
# Every square of the grid holds one person, who is susceptible, infected
# or recovered. You set three knobs, place patient zero, and watch the
# outbreak run. Each tick, in fixed square order:
#
#   1. Mobility: each person has a mobility in 10 chance to swap places with
#      a random neighbour.
#   2. Spread: a susceptible person with k infected neighbours catches it
#      with chance k x transmission x 10%, capped at certain.
#   3. Recovery: an infected person recovers after the recovery number of
#      ticks and stays immune.
#
# Every draw comes from one Park-Miller stream on the seed, so the same
# seed, knobs and patient zero always give the same outbreak. The chart
# under the grid stacks the three compartments over time.
#
# Small is 12 by 8 people, Medium 16 by 10 and Large 20 by 12.
import rng.Rng
import lib.RocList
import kit.Tape

Person : { status : U64, days : U64 }
Count : { sick : U64, immune : U64 }
Model : {
    seed : U64, size : U64, people : List(Person), rng : U64, transmission : U64, recovery : U64, mobility : U64,
    cursor : U64, clock : U64, history : List(Count), phase : Str, path : Str,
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

missing : U64
missing = 9999

max_path : U64
max_path = 600

## An outbreak still going at this tick is called off.
tick_cap : U64
tick_cap = 500

seed_count : U64
seed_count = 90

susceptible : U64
susceptible = 0

infected : U64
infected = 1

recovered : U64
recovered = 2

chart_rows : U64
chart_rows = 6

chart_columns : U64
chart_columns = 32

width : U64 -> U64
width = |size| if size == 1 { 12 } else if size == 2 { 16 } else { 20 }

height : U64 -> U64
height = |size| if size == 1 { 8 } else if size == 2 { 10 } else { 12 }

start : U64, U64 -> Model
start = |seed, size| {
    s = seed % seed_count
    {
        seed: s, size, people: List.repeat({ status: susceptible, days: 0 }, width(size) * height(size)), rng: s + 1,
        transmission: 2, recovery: 3, mobility: 2, cursor: (height(size) / 2) * width(size) + width(size) / 2,
        clock: 0, history: [{ sick: 0, immune: 0 }], phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the outbreak --------------------------------------------------------------

## The square next door in direction 0 north, 1 east, 2 south or 3 west.
neighbour : U64, U64, U64 -> U64
neighbour = |size, c, dir| {
    w = width(size)
    x = c % w
    y = c / w
    if dir == 0 { if y > 0 { c - w } else { missing } }
    else if dir == 1 { if x + 1 < w { c + 1 } else { missing } }
    else if dir == 2 { if y + 1 < height(size) { c + w } else { missing } }
    else if x > 0 { c - 1 } else { missing }
}

person_at : List(Person), U64 -> Person
person_at = |people, c| List.get(people, c) ?? { status: susceptible, days: 0 }

tally : List(Person) -> Count
tally = |people| { sick: List.count_if(people, |p| p.status == infected), immune: List.count_if(people, |p| p.status == recovered) }

Mixing : { people : List(Person), rng : U64 }

mix : Model -> Mixing
mix = |m|
    List.fold(RocList.indices(List.len(m.people)), { people: m.people, rng: m.rng }, |acc, c| {
        roll = Rng.park_miller_sample(acc.rng, 10)
        if roll.index < m.mobility {
            way = Rng.park_miller_sample(roll.rng, 4)
            q = neighbour(m.size, c, way.index)
            if q == missing {
                { ..acc, rng: way.rng }
            } else {
                here = person_at(acc.people, c)
                there = person_at(acc.people, q)
                swapped = List.set(List.set(acc.people, c, there) ?? acc.people, q, here) ?? acc.people
                { people: swapped, rng: way.rng }
            }
        } else { { ..acc, rng: roll.rng } }
    })

Spreading : { next_people : List(Person), rng : U64 }

spread : Model, Mixing -> Spreading
spread = |m, mixed|
    List.fold(RocList.indices(List.len(mixed.people)), { next_people: [], rng: mixed.rng }, |acc, c| {
        p = person_at(mixed.people, c)
        if p.status == susceptible {
            exposed = List.count_if(RocList.indices(4), |dir| {
                q = neighbour(m.size, c, dir)
                q != missing and person_at(mixed.people, q).status == infected
            })
            if exposed == 0 {
                { ..acc, next_people: List.append(acc.next_people, p) }
            } else {
                roll = Rng.park_miller_sample(acc.rng, 100)
                odds = exposed * m.transmission * 10
                caught = roll.index < (if odds > 100 { 100 } else { odds })
                { next_people: List.append(acc.next_people, if caught { { status: infected, days: 0 } } else { p }), rng: roll.rng }
            }
        } else if p.status == infected {
            healed = if p.days + 1 >= m.recovery { { status: recovered, days: 0 } } else { { status: infected, days: p.days + 1 } }
            { ..acc, next_people: List.append(acc.next_people, healed) }
        } else {
            { ..acc, next_people: List.append(acc.next_people, p) }
        }
    })

tick : Model -> Model
tick = |m| {
    after = spread(m, mix(m))
    { ..m, people: after.next_people, rng: after.rng, clock: m.clock + 1, history: List.append(m.history, tally(after.next_people)) }
}

sick_now : Model -> U64
sick_now = |m| List.count_if(m.people, |p| p.status == infected)

## Steps until `ticks_left` run out or the outbreak is over.
advance : Model, U64 -> Model
advance = |m, ticks_left| {
    stepped = tick(m)
    if sick_now(stepped) == 0 or stepped.clock >= tick_cap { { ..stepped, phase: "ended" } }
    else if ticks_left <= 1 { stepped }
    else { advance(stepped, ticks_left - 1) }
}

## ---- play ----------------------------------------------------------------------

## Patient zero: toggle the person under the cursor before the first tick.
infect : Model -> Model
infect = |m| {
    p = person_at(m.people, m.cursor)
    flipped = if p.status == infected { { status: susceptible, days: 0 } } else { { status: infected, days: 0 } }
    people = List.set(m.people, m.cursor, flipped) ?? m.people
    { ..m, people, history: [tally(people)], path: "${m.path}x" }
}

steer : Model, Str -> Model
steer = |m, key| {
    w = width(m.size)
    x = m.cursor % w
    y = m.cursor / w
    moved =
        if key == "w" and y > 0 { m.cursor - w }
        else if key == "s" and y + 1 < height(m.size) { m.cursor + w }
        else if key == "a" and x > 0 { m.cursor - 1 }
        else if key == "d" and x + 1 < w { m.cursor + 1 }
        else { missing }
    if moved == missing { m } else { { ..m, cursor: moved, path: "${m.path}${key}" } }
}

## Goal: finish with at least three quarters of the town untouched.
goal : Model -> U64
goal = |m| List.len(m.people) * 3 / 4

grade : Model -> Str
grade = |m|
    if m.phase != "ended" { "-" }
    else if untouched(m) * 10 >= List.len(m.people) * 9 { "S" }
    else if untouched(m) >= goal(m) { "A" }
    else if untouched(m) * 2 >= List.len(m.people) { "B" }
    else { "C" }

## Undo during setup replays the tape without its last key.
undo_setup : Model -> Model
undo_setup = |m|
    if m.clock != 0 or m.path == "" { m }
    else {
        bytes = List.drop_last(Str.to_utf8(m.path), 1)
        match Str.from_utf8(bytes) {
            Ok(shorter) => play(start(m.seed, m.size), shorter)
            Err(_) => m
        }
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key =
        if raw_key == "up" or raw_key == "^" { "w" }
        else if raw_key == "down" or raw_key == "v" and m.path != "" { "s" }
        else if raw_key == "left" or raw_key == "<" { "a" }
        else if raw_key == "right" or raw_key == ">" { "d" }
        else if raw_key == "place" or raw_key == "enter" or raw_key == "space" { "x" }
        else if raw_key == "step" { "n" }
        else if raw_key == "run" { "g" }
        else { raw_key }
    if key == "reset" { start(m.seed, m.size) }
    else if key == "next" and m.phase == "ended" { start(m.seed + 1, m.size) }
    else if key == "undo" or key == "z" { undo_setup(m) }
    else if m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path { m }
    else if key == "n" or key == "g" {
        if sick_now(m) == 0 { m } else { advance({ ..m, path: "${m.path}${key}" }, if key == "n" { 1 } else { tick_cap }) }
    }
    else if m.clock != 0 { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.size % 3) }
    else if key == "x" { infect(m) }
    else if key == "t" { { ..m, transmission: (m.transmission + 1) % 10, path: "${m.path}t" } }
    else if key == "r" { { ..m, recovery: m.recovery % 9 + 1, path: "${m.path}r" } }
    else if key == "m" { { ..m, mobility: (m.mobility + 1) % 10, path: "${m.path}m" } }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { m }
}

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

peak : Model -> U64
peak = |m| List.fold(m.history, 0, |most, h| if h.sick > most { h.sick } else { most })

untouched : Model -> U64
untouched = |m| List.count_if(m.people, |p| p.status == susceptible)

## Once the outbreak ends, everyone it never reached scores 10.
points : Model -> U64
points = |m| if m.phase == "ended" { 10 * untouched(m) } else { 0 }

## ---- view ----------------------------------------------------------------------

size_name : Model -> Str
size_name = |m| if m.size == 1 { "Small" } else if m.size == 2 { "Medium" } else { "Large" }

## Susceptible o, infected *, recovered . and the cursor a > before its square.
glyph : Model, U64 -> Str
glyph = |m, c| {
    p = person_at(m.people, c)
    mark = if c == m.cursor and m.clock == 0 { ">" } else { " " }
    shown = if p.status == infected { "*" } else if p.status == recovered { "." } else { "o" }
    "${mark}${shown}"
}

board : Model -> Str
board = |m| {
    w = width(m.size)
    Str.join_with(List.map(RocList.indices(height(m.size)), |y| Str.join_with(List.map(RocList.indices(w), |x| glyph(m, y * w + x)), "")), "\n")
}

## One chart column per tick, or per group of ticks once there are more than
## 32, each showing the last tick of its group.
column_counts : Model -> List(Count)
column_counts = |m| {
    total = List.len(m.history)
    group = (total + chart_columns - 1) / chart_columns
    columns = (total + group - 1) / group
    List.map(RocList.indices(columns), |j| {
        last = if (j + 1) * group > total { total - 1 } else { (j + 1) * group - 1 }
        List.get(m.history, last) ?? { sick: 0, immune: 0 }
    })
}

## Rows filled from the bottom with infected #, from the top with recovered
## ., and susceptible left blank.
cell : U64, Count, U64 -> Str
cell = |people, count, row| {
    rounded = (count.sick * chart_rows + people / 2) / people
    sick_rows = if count.sick > 0 and rounded == 0 { 1 } else { rounded }
    immune_full = (count.immune * chart_rows + people / 2) / people
    immune_rows = if immune_full + sick_rows > chart_rows { chart_rows - sick_rows } else { immune_full }
    from_bottom = chart_rows - 1 - row
    if from_bottom < sick_rows { "#" } else if row < immune_rows { "." } else { " " }
}

chart : Model -> Str
chart = |m| {
    people = List.len(m.people)
    columns = column_counts(m)
    Str.join_with(List.map(RocList.indices(chart_rows), |row| "|${Str.join_with(List.map(columns, |count| cell(people, count, row)), "")}|"), "\n")
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "ended" and sick_now(m) > 0 { "Called off at tick ${m.clock.to_str()}. Reset to try again." }
    else if m.phase == "ended" { "Over after ${m.clock.to_str()} ticks. ${untouched(m).to_str()} were never infected." }
    else if m.clock > 0 { "N steps a tick, G runs to the end." }
    else if sick_now(m) == 0 { "Move with WASD and press X to place patient zero." }
    else { "Set the knobs, then N steps a tick or G runs the outbreak." }

view : Model -> Str
view = |m| {
    now = tally(m.people)
    knobs = "Transmission ${(m.transmission * 10).to_str()}%  Recovery ${m.recovery.to_str()} ticks  Mobility ${(m.mobility * 10).to_str()}%"
    status = "S ${untouched(m).to_str()}  I ${now.sick.to_str()}  R ${now.immune.to_str()}  Peak ${peak(m).to_str()}"
    hint =
        if m.phase != "in_progress" { "Reset to try again" }
        else if m.clock > 0 { "N step  G run" }
        else if m.path == "" { "WASD move  X patient zero  T R M knobs  N step  G run  V size" }
        else { "WASD move  X patient zero  T R M knobs  N step  G run" }
    "EPIDEMIC GRID  ${size_name(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${knobs}\n${board(m)}\n${chart(m)}\n${status}\n${notice(m)}\n${hint}\nGoal: keep ${goal(m).to_str()}+ untouched  Grade ${grade(m)}${if sick_now(m) * 4 > List.len(m.people) { "  DANGER: outbreak out of control" } else { "" }}\n[Up] [Left] [Down] [Right] [Place] [Step] [Run] [Undo] [Next] [Reset]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"epidemic-grid\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Epidemic Grid ${m.phase} on ${size_name(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.size.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"untouched\":${untouched(m).to_str()},\"peak\":${peak(m).to_str()},\"ticks\":${m.clock.to_str()},\"goal\":${goal(m).to_str()},\"grade\":\"${grade(m)}\",\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

step_key : Model, Str -> Model
step_key = |m, key| update(m, 1, key)

# The header holds the seed and the size; the tape holds every accepted
# input, so restore rebuilds the knobs, patient zero and the outbreak.
snapshot : Model -> Str
snapshot = |m| Tape.write("EG1", m.seed, m.size, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "EG1", { seeds: seed_count, levels: 3, budget: max_path }, start, step_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

expect {
    out = play(init(0), "xg")
    out.phase == "ended" and out.clock == 20 and untouched(out) == 110 and tally(out.people).immune == 50 and peak(out) == 14
    and points(out) == 1100 and out.rng == 631271176 and restore(snapshot(out)) == out
}
expect Str.contains(view(play(init(0), "xg")), "\n|        .............|\n|                .....|\n|                     |\n|                     |\n|                     |\n|#################### |\nS 110  I 0  R 50  Peak 14\nOver after 20 ticks. 110 were never infected.\n")
expect {
    five = play(init(0), "xnnnnn")
    five.clock == 5 and tally(five.people) == { sick: 11, immune: 3 } and five.phase == "in_progress" and five.rng == 1491754107
    and Str.contains(view(five), "\n o o o o o o o * * * * o o o o o\n o o o o o o o o * * * o o o o o\n") and Str.contains(view(five), "\n|######|\n")
}
expect Str.contains(view(play(init(0), "x")), "\n o o o o o o o o>* o o o o o o o\n") and sick_now(play(init(0), "xx")) == 0 and play(init(0), "xx").path == "xx"
expect untouched(play(init(0), "xtg")) == 18 and peak(play(init(0), "xtg")) == 28 and play(init(0), "xtg").clock == 32
expect untouched(play(init(0), "xmmmg")) == 96 and peak(play(init(0), "xmmmg")) == 18 and play(init(0), "xmmmg").rng == 292862777
expect untouched(play(init(0), "xaaaaxg")) == 29 and peak(play(init(0), "xaaaaxg")) == 40 and play(init(0), "xaaaaxg").clock == 28
expect {
    big = play(start(4, 3), "xg")
    untouched(big) == 185 and peak(big) == 15 and big.clock == 23 and List.len(big.history) == 24
}
expect {
    wild = play(init(0), "tttttttrrrrrrmmmmmmmmxg")
    wild.transmission == 9 and wild.recovery == 9 and wild.mobility == 0 and untouched(wild) == 0 and peak(wild) == 143 and wild.clock == 22
    and Str.contains(view(wild), "\n|            ...........|\n|         #####.........|\n|       ########........|\n|      ##########.......|\n|     #############.....|\n|######################.|\n")
}
expect play(init(0), "n") == init(0) and play(init(0), "g") == init(0) and play(init(0), "xnx").path == "xn" and play(init(0), "xnt").transmission == 2
expect play(init(0), "xg").phase == "ended" and update(play(init(0), "xg"), 1, "x") == play(init(0), "xg") and update(play(init(0), "xg"), 1, "reset") == init(0)
expect play(init(0), "v").size == 3 and play(init(0), "tv").size == 2 and play(init(0), "vvv") == init(0) and init(95) == init(5)
expect play(init(0), "wwwwwwwwww").cursor == 8 and play(init(0), "wwwwwwwwww").path == "wwwww" and play(init(0), "ddddddddddd").cursor == 95
expect Str.contains(view(init(0)), "EPIDEMIC GRID  Medium  tick 0  0 pts\nTransmission 20%  Recovery 3 ticks  Mobility 20%\n o o o")
expect Str.contains(view(init(0)), "S 160  I 0  R 0  Peak 0\nMove with WASD and press X to place patient zero.\nWASD move  X patient zero  T R M knobs  N step  G run  V size")
expect restore(snapshot(play(start(3, 1), "axtnn"))) == play(start(3, 1), "axtnn") and restore("${snapshot(play(init(0), "ax"))}q") == init(0)
expect restore("EG1104") == init(0) and restore("EG1002") == init(0) and restore("EG1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), "xg")), "\"outcome\":\"ended\"") and Str.contains(records(play(init(0), "xg")), "\"p1\":1100")

# Lane SF: goal/grade/undo/next/aliases/buttons.
expect {
    done = play(init(0), "xg")
    goal(init(0)) == 120 and grade(done) == "B"
    and update(play(init(0), "ax"), 1, "undo") == play(init(0), "a")
    and update(done, 1, "next") == start(1, 2)
    and update(init(0), 1, "down").cursor == init(0).cursor + 16
    and update(init(0), 1, "place") == play(init(0), "x")
    and Str.contains(view(init(0)), "[Place]") and Str.contains(records(done), "\"grade\":\"B\"")
}
