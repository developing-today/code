import lib.RocCap
import kit.Tape
import rng.Rng
import lib.RocText
import kit.Record
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

# Berzerk Rooms: shoot your way through a run of robot rooms.
#
# Each room is 17 by 11 cells inside an electrified wall (#) with a door in
# the middle of each side. The door you came in by is sealed. Six wall posts
# stand inside, and each grows a short wall arm in a seeded direction; a
# layout that cuts any door off from the others is drawn again. Robots (R)
# stand on seeded cells at least six steps from you: three in the first room,
# then one more in each room after. So every room is a pure function of the
# seed and how far you have come.
#
# Time moves in beats. W, A, S and D choose a step and X a shot for the next
# beat; the last key before a beat counts. On each beat you act first, then
# the robots, then every shot in flight, then Otto. Touching a wall, a robot
# or Otto ends the run. Your shot (*) flies two cells a beat; robot shots (!)
# one. A shot that meets a wall turns back once and is gone at the second
# wall; any shot kills the first robot or player it meets, and robots that
# are shot, collide or walk into a wall all count for you.
#
# Robots act every third beat on Easy, every second on Normal and two beats
# in three on Hard. A robot in line with you and with a clear view fires if
# fewer robot shots than the level number are in flight; otherwise it walks
# straight towards you, along the longer gap first. After 60, 45 or 30 beats
# in a room Otto (O) comes in through your door and walks straight at you,
# through walls. Leave by an open door; get out of the third room to win.
Shot : { at : U64, dir : U64, own : U64, bounced : Bool }

Model : {
    seed : U64, difficulty : U64, room : U64, entry : U64, cells : List(U8),
    robots : List(U64), at : U64, alive : Bool, facing : U64, shots : List(Shot),
    otto : U64, rbeats : U64, beats : U64, kills : U64, score : U64, intent : Str,
    phase : Str, path : Str, paused : Bool,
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

cols : U64
cols = 17

rows : U64
rows = 11

cell_count : U64
cell_count = 187

wall_c : U8
wall_c = 35

floor_c : U8
floor_c = 46

## Doors and the cell just inside each, in the order left, top, right, bottom.
doors : List(U64)
doors = [85, 8, 101, 178]

inside : List(U64)
inside = [86, 25, 100, 161]

posts : List(U64)
posts = [55, 59, 63, 123, 127, 131]

## A robot that is gone, and Otto before he comes in.
gone : U64
gone = 999

rooms_to_win : U64
rooms_to_win = 3

max_beats : U64
max_beats = 600

max_path : U64
max_path = 2400

seed_count : U64
seed_count = 90

on_border : U64 -> Bool
on_border = |i| {
    row = i / cols
    col = i % cols
    row == 0 or row == rows - 1 or col == 0 or col == cols - 1
}

is_door : U64 -> Bool
is_door = |i| List.any(doors, |d| d == i)

door_index : U64 -> U64
door_index = |i| if i == 85 { 0 } else if i == 8 { 1 } else if i == 101 { 2 } else { 3 }

pick : List(U64), U64 -> U64
pick = |xs, k| List.get(xs, k) ?? gone

opposite : U64 -> U64
opposite = |side| (side + 2) % 4

kind_at : List(U8), U64 -> U8
kind_at = |cells, i| List.get(cells, i) ?? wall_c

## The cell one step away: 0 up, 1 left, 2 down, 3 right. Only ever taken
## from inside the walls.
step : U64, U64 -> U64
step = |at, dir| if dir == 0 { at - cols } else if dir == 1 { at - 1 } else if dir == 2 { at + cols } else { at + 1 }

dist : U64, U64 -> U64
dist = |a, b| {
    dr = if a / cols > b / cols { a / cols - b / cols } else { b / cols - a / cols }
    dc = if a % cols > b % cols { a % cols - b % cols } else { b % cols - a % cols }
    dr + dc
}

## ---- rooms ---------------------------------------------------------------------

set_walls : List(U8), List(U64) -> List(U8)
set_walls = |cells, hit| List.map_with_index(cells, |k, i| if List.any(hit, |h| h == i) { wall_c } else { k })

open_from : List(U8), U64 -> List(U64)
open_from = |cells, at| {
    up = if at >= cols { [at - cols] } else { [] }
    down = if at + cols < cell_count { [at + cols] } else { [] }
    right = if at + 1 < cell_count { [at + 1] } else { [] }
    List.keep_if(List.join([up, [at - 1], down, right]), |n| kind_at(cells, n) != wall_c)
}

## Every cell a walk from the frontier can reach.
flood : List(U8), List(U64), List(Bool) -> List(Bool)
flood = |cells, frontier, seen| {
    grown = List.fold(frontier, { known: seen, next: [] }, |acc, c| List.fold(open_from(cells, c), acc, |inner, n| {
        if List.get(inner.known, n) ?? Bool.True {
            inner
        } else {
            { known: List.map_with_index(inner.known, |f, i| f or i == n), next: List.append(inner.next, n) }
        }
    }))
    if List.is_empty(grown.next) { grown.known } else { flood(cells, grown.next, grown.known) }
}

Layout : { rng : U64, cells : List(U8) }

## Draws posts until every door can be reached from the way in.
layout_room : U64, U64 -> Layout
layout_room = |rng, entry| {
    shell = List.map(RocList.indices(cell_count), |i| if (on_border(i) and !(is_door(i))) or i == pick(doors, entry) { wall_c } else { floor_c })
    drawn = List.fold(posts, { rng, cells: shell }, |acc, post| {
        d = Rng.park_miller_sample(acc.rng, 4)
        { rng: d.rng, cells: set_walls(acc.cells, List.map([0, 1, 2], |k| if k == 0 { post } else if k == 1 { step(post, d.index) } else { step(step(post, d.index), d.index) })) }
    })
    way_in = pick(inside, entry)
    seen = flood(drawn.cells, [way_in], List.map(RocList.indices(cell_count), |i| i == way_in))
    if List.all(inside, |c| List.get(seen, c) ?? Bool.False) { drawn } else { layout_room(drawn.rng, entry) }
}

Room : { cells : List(U8), robots : List(U64), at : U64 }

build_room : U64, U64, U64 -> Room
build_room = |seed, idx, entry| {
    drawn = layout_room(seed + 1 + idx * 7919, entry)
    at = pick(inside, entry)
    want = 3 + idx
    placed = place_robots(drawn.cells, at, want, drawn.rng, [], 0)
    { cells: drawn.cells, robots: placed, at }
}

place_robots : List(U8), U64, U64, U64, List(U64), U64 -> List(U64)
place_robots = |cells, at, want, rng, placed, tries| {
    if List.len(placed) >= want or tries >= 400 {
        placed
    } else {
        d = Rng.park_miller_sample(rng, cell_count)
        k = d.index
        fits = kind_at(cells, k) == floor_c and !(on_border(k)) and dist(k, at) >= 6 and !(List.any(placed, |p| p == k))
        place_robots(cells, at, want, d.rng, if fits { List.append(placed, k) } else { placed }, tries + 1)
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    first = build_room(s, 0, 0)
    {
        seed: s, difficulty, room: 0, entry: 0, cells: first.cells, robots: first.robots,
        at: first.at, alive: Bool.True, facing: 3, shots: [], otto: gone, rbeats: 0, beats: 0,
        kills: 0, score: 0, intent: "", phase: "in_progress", path: "", paused: Bool.False,
        refused_caps: [],
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- a beat --------------------------------------------------------------------

acts : U64, U64 -> Bool
acts = |difficulty, beat| if difficulty == 1 { beat % 3 == 0 } else if difficulty == 2 { beat % 2 == 0 } else { beat % 3 != 0 }

## Robot shots that may be in flight at once.
shot_cap : U64 -> U64
shot_cap = |difficulty| difficulty

## Beats in a room before Otto comes in.
budget : U64 -> U64
budget = |difficulty| if difficulty == 1 { 60 } else if difficulty == 2 { 45 } else { 30 }

## The direction from `a` that looks straight at `b` with no wall between,
## or 4 when there is none.
aim : List(U8), U64, U64 -> U64
aim = |cells, a, b| {
    dir = if a / cols == b / cols {
        if b % cols > a % cols { 3 } else { 1 }
    } else if a % cols == b % cols {
        if b / cols > a / cols { 2 } else { 0 }
    } else { 4 }
    if dir == 4 { 4 } else if clear(cells, step(a, dir), b, dir) { dir } else { 4 }
}

clear : List(U8), U64, U64, U64 -> Bool
clear = |cells, c, b, dir| if c == b { Bool.True } else if kind_at(cells, c) == wall_c { Bool.False } else { clear(cells, step(c, dir), b, dir) }

## One step from `a` straight towards `b`, along the longer gap first.
toward : U64, U64 -> U64
toward = |a, b| {
    ar = a / cols
    ac = a % cols
    br = b / cols
    bc = b % cols
    dr = if ar > br { ar - br } else { br - ar }
    dc = if ac > bc { ac - bc } else { bc - ac }
    if dr == 0 and dc == 0 { a }
    else if dc >= dr { if bc > ac { a + 1 } else { a - 1 } }
    else if br > ar { a + cols } else { a - cols }
}

key_dir : Str -> U64
key_dir = |key| if key == "w" { 0 } else if key == "a" { 1 } else if key == "s" { 2 } else if key == "d" { 3 } else { 4 }

robot_at : List(U64), U64 -> Bool
robot_at = |robots, cell| List.any(robots, |r| r == cell)

kill_at : List(U64), U64 -> List(U64)
kill_at = |robots, cell| List.map(robots, |r| if r == cell { gone } else { r })

robot_shots : List(Shot) -> U64
robot_shots = |shots| List.len(List.keep_if(shots, |s| s.own == 2))

next_room : Model, U64 -> Model
next_room = |m, door| {
    bonus = if List.all(m.robots, |r| r == gone) { 100 } else { 0 }
    milestone = if m.room + 1 >= rooms_to_win and (m.room + 1) % rooms_to_win == 0 { 500 } else { 0 }
    idx = m.room + 1
    entry = opposite(door)
    fresh = build_room(m.seed, idx, entry)
    {
        ..m, room: idx, entry: entry, cells: fresh.cells, robots: fresh.robots, at: fresh.at,
        facing: 3 - entry, shots: [], otto: gone, rbeats: 0, score: m.score + bonus + milestone,
    }
}

Crowd : { robots : List(U64), alive : Bool, shots : List(Shot), kills : U64, score : U64 }

robots_act : Model -> Crowd
robots_act = |m| List.fold(RocList.indices(List.len(m.robots)), { robots: m.robots, alive: m.alive, shots: m.shots, kills: m.kills, score: m.score }, |acc, i| {
    r = pick(acc.robots, i)
    if r == gone or !(acc.alive) {
        acc
    } else {
        dir = aim(m.cells, r, m.at)
        if dir < 4 and robot_shots(acc.shots) < shot_cap(m.difficulty) {
            { ..acc, shots: List.append(acc.shots, { at: r, dir, own: 2, bounced: Bool.False }) }
        } else {
            t = toward(r, m.at)
            if t == m.at {
                { ..acc, alive: Bool.False, robots: List.map_with_index(acc.robots, |x, k| if k == i { t } else { x }) }
            } else if kind_at(m.cells, t) == wall_c or is_door(t) {
                { ..acc, robots: List.map_with_index(acc.robots, |x, k| if k == i { gone } else { x }), kills: acc.kills + 1, score: acc.score + 50 }
            } else if robot_at(acc.robots, t) {
                { ..acc, robots: List.map_with_index(acc.robots, |x, k| if k == i or x == t { gone } else { x }), kills: acc.kills + 2, score: acc.score + 100 }
            } else {
                { ..acc, robots: List.map_with_index(acc.robots, |x, k| if k == i { t } else { x }) }
            }
        }
    }
})

Flight : { robots : List(U64), alive : Bool, kills : U64, score : U64, kept : List(Shot) }

## Moves every shot in turn, two cells a beat for yours and one for a robot's.
fly : List(U8), U64, Crowd -> Flight
fly = |cells, player, crowd| List.fold(crowd.shots, { robots: crowd.robots, alive: crowd.alive, kills: crowd.kills, score: crowd.score, kept: [] }, |acc, shot| {
    strides = if shot.own == 1 { 2 } else { 1 }
    out = List.fold(RocList.indices(strides), { shot, live: Bool.True, robots: acc.robots, alive: acc.alive, kills: acc.kills, score: acc.score }, |st, _k| {
        if !(st.live) or !(st.alive) {
            st
        } else {
            ahead = step(st.shot.at, st.shot.dir)
            if kind_at(cells, ahead) == wall_c or is_door(ahead) {
                if st.shot.bounced {
                    { ..st, live: Bool.False }
                } else {
                    { ..st, shot: { ..st.shot, bounced: Bool.True, dir: opposite(st.shot.dir) } }
                }
            } else if robot_at(st.robots, ahead) {
                { ..st, shot: { ..st.shot, at: ahead }, live: Bool.False, robots: kill_at(st.robots, ahead), kills: st.kills + 1, score: st.score + 50 }
            } else if ahead == player {
                { ..st, shot: { ..st.shot, at: ahead }, live: Bool.False, alive: Bool.False }
            } else {
                { ..st, shot: { ..st.shot, at: ahead } }
            }
        }
    })
    kept = if out.live { List.append(acc.kept, out.shot) } else { acc.kept }
    { robots: out.robots, alive: out.alive, kills: out.kills, score: out.score, kept }
})

## Robots, shots and Otto take their turns after yours.
others : Model -> Model
others = |m| {
    crowd = if m.alive and acts(m.difficulty, m.rbeats) { robots_act(m) } else { { robots: m.robots, alive: m.alive, shots: m.shots, kills: m.kills, score: m.score } }
    flown = fly(m.cells, m.at, crowd)
    otto_in = flown.alive and m.rbeats >= budget(m.difficulty)
    otto = if !otto_in { m.otto } else if m.otto == gone { pick(inside, m.entry) } else { toward(m.otto, m.at) }
    alive = flown.alive and !(otto_in and otto == m.at)
    phase = if !alive or m.beats >= max_beats { "lost" } else { "in_progress" }
    { ..m, robots: flown.robots, alive: alive, shots: flown.kept, kills: flown.kills, score: flown.score, otto: otto, phase: phase }
}

tick : Model -> Model
tick = |m| {
    beat = { ..m, beats: m.beats + 1, rbeats: m.rbeats + 1, path: "${m.path}.", intent: "" }
    dir = key_dir(m.intent)
    if dir < 4 {
        t = step(m.at, dir)
        if is_door(t) and kind_at(m.cells, t) != wall_c {
            next_room({ ..beat, facing: dir }, door_index(t))
        } else {
            hit = kind_at(m.cells, t) == wall_c or robot_at(m.robots, t) or t == m.otto
            others({ ..beat, facing: dir, at: t, alive: !hit })
        }
    } else if m.intent == "x" and !(List.any(m.shots, |s| s.own == 1)) {
        others({ ..beat, shots: List.append(m.shots, { at: m.at, dir: m.facing, own: 1, bounced: Bool.False }) })
    } else {
        others(beat)
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

canon : Str -> Str
canon = |key|
    if key == "up" or key == "k" { "w" }
    else if key == "left" or key == "h" { "a" }
    else if key == "down" or key == "j" { "s" }
    else if key == "right" or key == "l" { "d" }
    else if key == "fire" or key == "enter" or key == "space" { "x" }
    else if key == "pause" { "p" }
    else { key }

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
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    key = canon(raw)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if (key == "next" or key == "n") and m.phase == "won" {
        ## Endless: room four and beyond, robots keep growing, score carries.
        entry = opposite(m.entry)
        fresh = build_room(m.seed, m.room, entry)
        capped({ ..m, entry: entry, cells: fresh.cells, robots: fresh.robots, at: fresh.at, facing: 3 - entry, shots: [], otto: gone, rbeats: 0, phase: "in_progress", paused: Bool.False, path: "${m.path}n" })
    }
    else if m.phase != "in_progress" { m }
    else if key == "p" { capped({ ..m, paused: !m.paused, path: "${m.path}p" }) }
    else if m.paused { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" { capped({ ..m, intent: key, path: "${m.path}${key}" }) }
    else { m }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 250)

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

square : Model, U64 -> List(U8)
square = |m, i| {
    if i == m.at {
        if m.alive { [64] } else { [88] }
    } else if i == m.otto {
        [79]
    } else if robot_at(m.robots, i) {
        [82]
    } else {
        match List.last(List.keep_if(m.shots, |s| s.at == i)) {
            Ok(s) => if s.own == 1 { [42] } else { [33] }
            Err(_) => [kind_at(m.cells, i)]
        }
    }
}

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(rows), |row| RocText.text_of(List.join(List.map(RocList.indices(cols), |col| square(m, row * cols + col))))), "\n")

robots_left : Model -> U64
robots_left = |m| List.len(List.keep_if(m.robots, |r| r != gone))

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "Out of the third room! Press n / [next] for endless rooms, reset to play again." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Reset to retry." }
    else if m.phase == "lost" and m.alive { "Time is up. Reset to retry." }
    else if m.phase == "lost" { "Zapped. Reset to retry." }
    else if m.paused { "Paused. P or [Pause] to resume." }
    else if List.any(m.robots, |r| r != gone and aim(m.cells, r, m.at) < 4) { "In a robot's sights - move or fire!" }
    else if m.path == "" { "WASD steps and X fires the way you face. Walls are live; leave by a door." }
    else if m.otto != gone { "Otto is in the room. Get out!" }
    else { "Shots turn back once off a wall. Robots that bump into walls are gone." }

view : Model -> Str
view = |m| {
    shown = m.room + 1
    room_label = if m.room >= rooms_to_win { "Room ${shown.to_str()} endless" } else { "Room ${shown.to_str()} of ${rooms_to_win.to_str()}" }
    queued = if m.intent == "x" { "  Next: fire" } else if m.intent != "" { "  Next: step" } else { "" }
    otto = if m.otto != gone { "Otto is in" } else if m.rbeats >= budget(m.difficulty) { "Otto is due" } else { "Otto in ${(budget(m.difficulty) - m.rbeats).to_str()}" }
    status = "Beat ${m.beats.to_str()}  Robots left ${robots_left(m).to_str()}  ${otto}${queued}"
    hint = "[^ up] [< left] [v down] [> right] [FIRE fire] [next] [Pause pause] [Reset reset]"
    "BERZERK ROOMS  ${level(m)}  ${room_label}  ${m.score.to_str()} pts\n${board(m)}\n${status}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = m.score.to_str()
    ar_summary = "Berzerk Rooms ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"berzerk-rooms\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":true,\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"kills\":${m.kills.to_str()},\"rooms\":${m.room.to_str()},\"ticks\":${m.beats.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"kills\":${m.kills.to_str()},\"rooms\":${m.room.to_str()},\"beats\":${m.beats.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else if key == "n" { update(m, 1, "next") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the rooms and the run.
snapshot : Model -> Str
snapshot = |m| Tape.write("BR1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "BR1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: clear all three rooms, leaving by the top, then the
## right, then the left door.
route_zero : Str
route_zero = "w.w.w.d.x..w.d.d.x.d.d.d.d.w.w..a.w.x..w.w.w.w.w.w.d.w..a.a.a.w.a.a.w.w.w.a.a.a."

expect {
    out = play(init(0), route_zero)
    out.phase == "in_progress" and out.beats == 42 and out.kills == 12 and out.score == 1400 and out.room == 3 and restore(snapshot(out)) == out
}
expect board(init(0)) == "########.########\n#............R..#\n#...........R...#\n#...#.###.###...#\n#...#...........#\n#@..#..R#........\n#...#...#.......#\n#...#...#...#...#\n#...........#...#\n#...........#...#\n########.########"
expect init(0).robots == [92, 30, 46] and init(1).robots == [48, 160, 46] and init(5).robots == [110, 108, 147]
expect {
    second = build_room(0, 1, 3)
    third = build_room(0, 2, 3)
    second.robots == [41, 45, 64, 105] and second.at == 161 and third.robots == [39, 105, 47, 74, 43] and List.len(List.keep_if(third.cells, |k| k == wall_c)) == 66
}
expect {
    mid = play(init(0), "w.w.w.d.x..w.d.d.x.d.d.d.d.w.")
    mid.room == 1 and mid.at == 161 and mid.entry == 3 and mid.score == 250 and mid.robots == [41, 45, 64, 105] and mid.rbeats == 0 and mid.beats == 15 and mid.facing == 0
}
expect aim(init(0).cells, 46, 36) == 1 and aim(init(0).cells, 92, 86) == 4 and toward(92, 86) == 91 and toward(30, 86) == 29 and toward(86, 120) == 103
expect acts(2, 2) and !(acts(2, 3)) and acts(1, 3) and !(acts(1, 2)) and acts(3, 2) and !(acts(3, 3)) and budget(1) == 60 and budget(3) == 30
expect {
    zapped = play(init(0), "a.")
    zapped.phase == "lost" and !(zapped.alive) and zapped.at == 85 and Str.contains(view(zapped), "Zapped")
}
expect {
    out = play(init(0), "x.")
    back = play(init(0), "x..")
    out.shots == [{ at: 88, dir: 3, own: 1, bounced: Bool.False }] and back.shots == [{ at: 87, dir: 1, own: 1, bounced: Bool.True }] and play(init(0), "x...").phase == "lost"
}
expect play(init(0), "w.x.").shots == [{ at: 35, dir: 0, own: 1, bounced: Bool.False }] and play(init(0), "w.x.").facing == 0
expect {
    walked = play(init(0), "s.s.s.")
    walked.at == 137 and walked.robots == [91, 29, 45] and Str.contains(view(walked), "#@..........#...#")
}
expect {
    fired = play(init(0), "w.w.w.d.")
    fired.shots == [{ at: 44, dir: 1, own: 2, bounced: Bool.False }] and fired.robots == [90, 28, 45]
}
expect {
    waited = { ..init(0), robots: [], rbeats: 44, at: 120, path: "x" }
    once = tick(waited)
    twice = tick(once)
    thrice = tick(twice)
    once.otto == 86 and once.alive and twice.otto == 103 and thrice.otto == 120 and thrice.phase == "lost" and Str.contains(view(twice), "Otto is in")
}
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "q") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect play(init(0), "....").beats == 0 and play(init(0), "dq").path == "d" and play(init(0), "dddd").intent == "d"
expect restore("${snapshot(play(init(0), "d."))}q") == init(0)
expect restore("BR1104") == init(0) and restore("BR1002") == init(0) and restore("BR1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"in_progress\"") and Str.contains(records(play(init(0), route_zero)), "\"p1\":1400")
expect Str.contains(wants(play(init(0), "d")), "time.tick:250") and !(Str.contains(wants(init(0)), "time.tick")) and Str.contains(wants(play(init(0), route_zero)), "time.tick:250")

expect update(start(0, 1), 1, "reset").difficulty == 1
expect update(init(0), 1, "up") == update(init(0), 1, "w") and update(init(0), 1, "fire") == update(init(0), 1, "x")
expect Str.contains(view(init(0)), "[FIRE fire]")
expect {
    won = play(init(0), route_zero)
    again = update(won, 1, "next")
    won.phase == "in_progress" and again.phase == "in_progress" and won.room == 3 and List.len(won.robots) == 6
    and restore(snapshot(again)) == again
}

## Lane RS union: pause freezes beats and round-trips through snapshot.
expect {
    paused = play(init(0), "dp")
    paused.paused and update(paused, 1, "tick") == paused and restore(snapshot(paused)) == paused
        and !(Str.contains(wants(paused), "time.tick"))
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
    and Str.contains(ar_init_rec, "\"app_id\":\"berzerk-rooms\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_won_rec, "\"score\":1400")
}
