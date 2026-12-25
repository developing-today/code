import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocText
import lib.RocList

# Bomber Arena: a bomb-maze duel against a computer rival.
#
# The arena is 11 by 9 cells. The border and every cell with an even row and
# an even column are solid walls (#). The other cells start as floor (.) or
# soft blocks (+), drawn from a Park-Miller stream seeded by the run, except
# the three cells at each starting corner. Each soft block also hides what it
# drops when it breaks: an extra bomb (b), an extra cell of reach (r) or
# nothing. So the whole arena is a pure function of the seed.
#
# Time moves in beats. W, A, S and D choose a step and X a bomb for the next
# beat; the last key before a beat counts. On each beat both sides act at
# once: bombs are dropped first, then both step, and neither steps into the
# cell the other stood on or the cell the other is stepping into. A bomb
# bursts on the third beat after the one it was dropped on, in a cross of its
# reach: each arm stops at a wall and at the first soft block, which it
# breaks. A burst sets off every other bomb it reaches on the same beat, and
# catches anyone standing in it. Catch the rival and stay clear yourself.
#
# The rival acts on every beat on Hard, two beats in three on Normal and every
# other beat on Easy. It runs from any blast line it stands in, drops a bomb
# when you are in its line or it is next to a soft block, but only with a
# safe cell close enough to reach in time, and otherwise walks towards you,
# or towards the nearest soft block when no path reaches you.
Bomb : { at : U64, fuse : U64, reach : U64, owner : U64 }

Actor : { at : U64, alive : Bool, cap : U64, reach : U64 }

Model : {
    seed : U64, difficulty : U64, cells : List(U8), drops : List(U8),
    bombs : List(Bomb), p : Actor, r : Actor, intent : Str, beats : U64,
    fire : List(Bool), cleared : U64, phase : Str, path : Str,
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
cols = 11

rows : U64
rows = 9

cell_count : U64
cell_count = 99

wall_c : U8
wall_c = 35

soft_c : U8
soft_c = 43

floor_c : U8
floor_c = 46

bomb_up : U8
bomb_up = 98

reach_up : U8
reach_up = 114

## A bomb bursts when its fuse runs down on the third beat after it lands.
fuse_beats : U64
fuse_beats = 4

max_beats : U64
max_beats = 300

max_path : U64
max_path = 1000

seed_count : U64
seed_count = 90

player_start : U64
player_start = 12

rival_start : U64
rival_start = 86

is_wall : U64 -> Bool
is_wall = |i| {
    row = i / cols
    col = i % cols
    row == 0 or row == rows - 1 or col == 0 or col == cols - 1 or (row % 2 == 0 and col % 2 == 0)
}

## Each side starts in a corner with the two cells beside it open.
is_clear : U64 -> Bool
is_clear = |i| i == player_start or i == player_start + 1 or i == player_start + cols or i == rival_start or i == rival_start - 1 or i == rival_start - cols

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    built = List.fold(RocList.indices(cell_count), { rng: s + 1, cells: [], drops: [] }, |acc, i| {
        if is_wall(i) {
            { ..acc, cells: List.append(acc.cells, wall_c), drops: List.append(acc.drops, floor_c) }
        } else if is_clear(i) {
            { ..acc, cells: List.append(acc.cells, floor_c), drops: List.append(acc.drops, floor_c) }
        } else {
            k = Rng.park_miller_sample(acc.rng, 10)
            if k.index < 6 {
                j = Rng.park_miller_sample(k.rng, 10)
                hidden = if j.index < 2 { bomb_up } else if j.index < 4 { reach_up } else { floor_c }
                { rng: j.rng, cells: List.append(acc.cells, soft_c), drops: List.append(acc.drops, hidden) }
            } else {
                { rng: k.rng, cells: List.append(acc.cells, floor_c), drops: List.append(acc.drops, floor_c) }
            }
        }
    })
    {
        seed: s, difficulty, cells: built.cells, drops: built.drops, bombs: [],
        p: { at: player_start, alive: Bool.True, cap: 1, reach: 2 },
        r: { at: rival_start, alive: Bool.True, cap: 1, reach: 2 },
        intent: "", beats: 0, fire: List.repeat(Bool.False, cell_count), cleared: 0,
        phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the arena -----------------------------------------------------------------

kind_at : List(U8), U64 -> U8
kind_at = |cells, i| List.get(cells, i) ?? wall_c

flag_at : List(Bool), U64 -> Bool
flag_at = |flags, i| List.get(flags, i) ?? Bool.False

## The cell one step away: 0 up, 1 left, 2 down, 3 right. Only ever taken
## from inside the border.
step : U64, U64 -> U64
step = |at, dir| if dir == 0 { at - cols } else if dir == 1 { at - 1 } else if dir == 2 { at + cols } else { at + 1 }

neighbours : U64 -> List(U64)
neighbours = |at| List.map([0, 1, 2, 3], |dir| step(at, dir))

## The cells a burst at `at` reaches: the cell itself, then each arm in turn,
## up, left, down and right.
blast : List(U8), U64, U64 -> List(U64)
blast = |cells, at, reach| List.fold([0, 1, 2, 3], [at], |out, dir| {
    ray = List.fold(RocList.indices(reach), { pos: at, open: Bool.True, hit: [] }, |acc, _k| {
        if !acc.open {
            acc
        } else {
            ahead = step(acc.pos, dir)
            kind = kind_at(cells, ahead)
            if kind == wall_c {
                { ..acc, open: Bool.False }
            } else if kind == soft_c {
                { pos: ahead, open: Bool.False, hit: List.append(acc.hit, ahead) }
            } else {
                { pos: ahead, open: Bool.True, hit: List.append(acc.hit, ahead) }
            }
        }
    })
    List.concat(out, ray.hit)
})

mark : List(Bool), List(U64) -> List(Bool)
mark = |flags, hit| List.map_with_index(flags, |f, i| f or List.any(hit, |h| h == i))

no_flags : List(Bool)
no_flags = List.repeat(Bool.False, cell_count)

## Every cell some bomb would reach if it burst now.
danger : List(U8), List(Bomb) -> List(Bool)
danger = |cells, bombs| List.fold(bombs, no_flags, |f, b| mark(f, blast(cells, b.at, b.reach)))

bomb_at : List(Bomb), U64 -> Bool
bomb_at = |bombs, i| List.any(bombs, |b| b.at == i)

active : List(Bomb), U64 -> U64
active = |bombs, owner| List.len(List.keep_if(bombs, |b| b.owner == owner))

## ---- the rival -----------------------------------------------------------------

Seek : { at : U64, first : U64 }

## Breadth-first from `from`, neighbours in the order up, left, down, right:
## the first step towards the nearest goal, and how many steps it is.
search : U64, (U64 -> Bool), (U64 -> Bool) -> Try({ first : U64, depth : U64 }, [Missing])
search = |from, can_enter, goal| explore([{ at: from, first: from }], List.map_with_index(no_flags, |_f, i| i == from), 0, can_enter, goal)

explore : List(Seek), List(Bool), U64, (U64 -> Bool), (U64 -> Bool) -> Try({ first : U64, depth : U64 }, [Missing])
explore = |frontier, seen, depth, can_enter, goal| {
    if List.is_empty(frontier) {
        Err(Missing)
    } else {
        match List.first(List.keep_if(frontier, |s| goal(s.at))) {
            Ok(hit) => Ok({ first: hit.first, depth })
            Err(_) => {
                grown = List.fold(frontier, { known: seen, next: [] }, |acc, s| List.fold(neighbours(s.at), acc, |inner, nb| {
                    if flag_at(inner.known, nb) or !(can_enter(nb)) {
                        inner
                    } else {
                        lead = if depth == 0 { nb } else { s.first }
                        { known: List.map_with_index(inner.known, |f, i| f or i == nb), next: List.append(inner.next, { at: nb, first: lead }) }
                    }
                }))
                explore(grown.next, grown.known, depth + 1, can_enter, goal)
            }
        }
    }
}

acts : U64, U64 -> Bool
acts = |difficulty, beat| if difficulty == 3 { Bool.True } else if difficulty == 2 { beat % 3 != 0 } else { beat % 2 == 0 }

## Steps the rival is sure to get before its own bomb bursts.
budget : U64 -> U64
budget = |difficulty| if difficulty == 3 { 3 } else if difficulty == 2 { 2 } else { 1 }

toward : U64, U64 -> Str
toward = |at, first| if first == at - cols { "w" } else if first + 1 == at { "a" } else if first == at + cols { "s" } else if first == at + 1 { "d" } else { "" }

ai : Model -> Str
ai = |m| {
    here = m.r.at
    zone = danger(m.cells, m.bombs)
    passable = |c| {
        k = kind_at(m.cells, c)
        k != wall_c and k != soft_c and !(bomb_at(m.bombs, c)) and c != m.p.at
    }
    if flag_at(zone, here) {
        match search(here, passable, |c| !(flag_at(zone, c))) {
            Ok(way) => toward(here, way.first)
            Err(_) => ""
        }
    } else {
        mine = blast(m.cells, here, m.r.reach)
        can_bomb = active(m.bombs, 2) < m.r.cap and !(bomb_at(m.bombs, here))
        zone_if = mark(zone, mine)
        escape = match search(here, |c| passable(c) and c != here, |c| !(flag_at(zone_if, c))) {
            Ok(way) => way.depth <= budget(m.difficulty)
            Err(_) => Bool.False
        }
        safe = |c| passable(c) and !(flag_at(zone, c))
        near_soft = |c| List.any(neighbours(c), |n| kind_at(m.cells, n) == soft_c)
        beside_player = neighbours(m.p.at)
        if can_bomb and List.any(mine, |c| c == m.p.at) and escape {
            "x"
        } else {
            match search(here, safe, |c| List.any(beside_player, |n| n == c)) {
                Ok(way) => if way.depth > 0 { toward(here, way.first) } else { "" }
                Err(_) => {
                    if can_bomb and near_soft(here) and escape {
                        "x"
                    } else {
                        match search(here, safe, near_soft) {
                            Ok(way) => if way.depth > 0 { toward(here, way.first) } else { "" }
                            Err(_) => ""
                        }
                    }
                }
            }
        }
    }
}

## ---- a beat --------------------------------------------------------------------

place : List(Bomb), Actor, Str, U64 -> List(Bomb)
place = |bombs, a, want, owner| {
    if want == "x" and active(bombs, owner) < a.cap and !(bomb_at(bombs, a.at)) {
        List.append(bombs, { at: a.at, fuse: fuse_beats, reach: a.reach, owner })
    } else {
        bombs
    }
}

direction : Str -> U64
direction = |want| if want == "w" { 0 } else if want == "a" { 1 } else if want == "s" { 2 } else if want == "d" { 3 } else { 4 }

target : List(U8), List(Bomb), Actor, Str -> U64
target = |cells, bombs, a, want| {
    dir = direction(want)
    if dir == 4 {
        a.at
    } else {
        ahead = step(a.at, dir)
        k = kind_at(cells, ahead)
        if k == wall_c or k == soft_c or bomb_at(bombs, ahead) { a.at } else { ahead }
    }
}

set_cell : List(U8), U64, U8 -> List(U8)
set_cell = |cells, at, value| List.map_with_index(cells, |k, i| if i == at { value } else { k })

Pickup : { actor : Actor, cells : List(U8) }
pick : Actor, List(U8) -> Pickup
pick = |a, cells| {
    k = kind_at(cells, a.at)
    if k == bomb_up {
        { actor: { ..a, cap: if a.cap >= 5 { 5 } else { a.cap + 1 } }, cells: set_cell(cells, a.at, floor_c) }
    } else if k == reach_up {
        { actor: { ..a, reach: if a.reach >= 6 { 6 } else { a.reach + 1 } }, cells: set_cell(cells, a.at, floor_c) }
    } else {
        { actor: a, cells }
    }
}

## The cells that the bursting bombs reach.
burning : List(U8), List(Bomb), List(Bool) -> List(Bool)
burning = |cells, bombs, boom| List.fold(List.map_with_index(bombs, |b, i| { b, lit: flag_at(boom, i) }), no_flags, |f, e| if e.lit { mark(f, blast(cells, e.b.at, e.b.reach)) } else { f })

## Bombs that a burst reaches burst on the same beat.
chain : List(U8), List(Bomb), List(Bool) -> List(Bool)
chain = |cells, bombs, boom| {
    lit = burning(cells, bombs, boom)
    grown = List.map_with_index(bombs, |b, i| flag_at(boom, i) or flag_at(lit, b.at))
    if grown == boom { boom } else { chain(cells, bombs, grown) }
}

tick : Model -> Model
tick = |m| {
    beat = m.beats + 1
    rival_wants = if acts(m.difficulty, beat) { ai(m) } else { "" }
    placed = place(place(m.bombs, m.p, m.intent, 1), m.r, rival_wants, 2)
    pt0 = target(m.cells, placed, m.p, m.intent)
    rt0 = target(m.cells, placed, m.r, rival_wants)
    clash = pt0 != m.p.at and rt0 != m.r.at and pt0 == rt0
    pt1 = if clash { m.p.at } else { pt0 }
    rt1 = if clash { m.r.at } else { rt0 }
    pt = if pt1 == m.r.at { m.p.at } else { pt1 }
    rt = if rt1 == m.p.at { m.r.at } else { rt1 }
    got_p = pick({ ..m.p, at: pt }, m.cells)
    got_r = pick({ ..m.r, at: rt }, got_p.cells)
    cells = got_r.cells
    ticked = List.map(placed, |b| { ..b, fuse: b.fuse - 1 })
    boom = chain(cells, ticked, List.map(ticked, |b| b.fuse == 0))
    lit = burning(cells, ticked, boom)
    broke = List.len(List.keep_if(RocList.indices(cell_count), |i| flag_at(lit, i) and kind_at(cells, i) == soft_c))
    after = List.map_with_index(cells, |k, i| {
        if !(flag_at(lit, i)) {
            k
        } else if k == soft_c {
            List.get(m.drops, i) ?? floor_c
        } else if k == bomb_up or k == reach_up {
            floor_c
        } else {
            k
        }
    })
    kept = List.map(List.keep_if(List.map_with_index(ticked, |b, i| { b, gone: flag_at(boom, i) }), |e| !(e.gone)), |e| e.b)
    p = { ..got_p.actor, alive: got_p.actor.alive and !(flag_at(lit, pt)) }
    r = { ..got_r.actor, alive: got_r.actor.alive and !(flag_at(lit, rt)) }
    phase = if !(p.alive) { "lost" } else if !(r.alive) { "won" } else if beat >= max_beats { "lost" } else { "in_progress" }
    { ..m, cells: after, bombs: kept, p: p, r: r, intent: "", beats: beat, fire: lit, cleared: m.cleared + broke, phase: phase, path: "${m.path}." }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)


## Arrow escapes, direction words and space map onto the tape keys, so
## buttons/keyboard/text all record identically. Pause is tape parity:
## an odd count of p in the path means paused (snapshot-safe, no field).
canon : Str -> Str
canon = |key|
    if key == "up" or key == "\u(1b)[A" { "w" }
    else if key == "left" or key == "\u(1b)[D" { "a" }
    else if key == "down" or key == "\u(1b)[B" { "s" }
    else if key == "right" or key == "\u(1b)[C" { "d" }
    else if key == " " or key == "space" { "x" }
    else { key }

paused : Model -> Bool
paused = |m| List.len(List.keep_if(Str.to_utf8(m.path), |b| b == 112)) % 2 == 1

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canon(raw)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "next" and m.phase != "in_progress" { start(m.seed + 1, m.difficulty) }
    else if m.phase != "in_progress" { m }
    else if key == "p" or key == "pause" { capped({ ..m, path: "${m.path}p" }) }
    else if paused(m) { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" or key == "bomb" {
        k = if key == "bomb" { "x" } else { key }
        capped({ ..m, intent: k, path: "${m.path}${k}" })
    } else { m }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !(paused(m)), 250)

points : Model -> U64
points = |m| if m.phase == "won" { m.cleared * 10 + 500 + (max_beats - m.beats) } else { m.cleared * 10 }

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

square : Model, U64 -> List(U8)
square = |m, i| {
    if i == m.p.at {
        if m.p.alive { [80] } else { [88] }
    } else if i == m.r.at {
        if m.r.alive { [82] } else { [88] }
    } else if flag_at(m.fire, i) {
        [42]
    } else if bomb_at(m.bombs, i) {
        [111]
    } else {
        [kind_at(m.cells, i)]
    }
}

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(rows), |row| RocText.text_of(List.join(List.map(RocList.indices(cols), |col| square(m, row * cols + col))))), "\n")

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "The rival is caught in the blast! Reset to play again." }
    else if m.phase == "lost" and !(m.p.alive) { "Caught in a blast. Reset to retry." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Reset to retry." }
    else if m.phase == "lost" { "Time is up. Reset to retry." }
    else if paused(m) { "PAUSED. P resumes." }
    else if List.any(m.bombs, |b| b.fuse == 1 and List.contains(blast(m.cells, b.at, b.reach), m.p.at)) { "DANGER: you are in a blast line bursting next beat!" }
    else if m.path == "" { "WASD steps and X drops a bomb. Catch the rival (R) in a blast." }
    else { "Bombs burst three beats later in a cross. Break + blocks for b and r." }

view : Model -> Str
view = |m| {
    status = "Beat ${m.beats.to_str()} of ${max_beats.to_str()}  Bombs ${m.p.cap.to_str()} reach ${m.p.reach.to_str()}  Rival ${m.r.cap.to_str()} reach ${m.r.reach.to_str()}"
    hint = "[<][^][v][>] [Bomb X] [Pause P] [Reset]"
    "BOMBER ARENA  ${level(m)}  ${points(m).to_str()} pts\n${board(m)}\n${status}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "bomber-arena", title: "Bomber Arena", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "cleared", value: m.cleared }, { name: "beats", value: m.beats }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the arena and the duel.
snapshot : Model -> Str
snapshot = |m| Tape.write("BA1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "BA1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: open the top row, pick up a reach, clear a lane and
## corner the rival against the east wall.
route_zero : Str
route_zero = "d.x..a.s.w.d.d.s.s.d.d.x.d.d.w.s.x.a.a.s.w.d..x.d.d.w."

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.beats == 28 and out.cleared == 8 and points(out) == 852 and out.p.reach == 3 and out.r.cap == 2 and restore(snapshot(out)) == out
}
expect Str.contains(view(play(init(0), route_zero)), "#...+++b+.#\n#.#.#.#P#+#\n#+.******X#\n#.#+#.#b#.#")
expect board(init(0)) == "###########\n#P.++++++.#\n#.#.#+#.#+#\n#++.....++#\n#.#+#.#+#.#\n#++.+++.+.#\n#+#+#+#+#.#\n#+.+.++..R#\n###########"
expect List.len(List.keep_if(init(0).cells, |k| k == soft_c)) == 28 and List.len(List.keep_if(init(5).cells, |k| k == soft_c)) == 28
expect RocText.text_of(List.keep_if(init(0).drops, |k| k != floor_c)) == "rrbrbbbbrrr"
expect blast(init(0).cells, 12, 2) == [12, 23, 34, 13, 14] and blast(init(0).cells, 86, 3) == [86, 75, 64, 53, 85, 84, 83]
expect acts(2, 1) and acts(2, 2) and !(acts(2, 3)) and acts(3, 3) and !(acts(1, 1)) and acts(1, 2)
expect {
    dropped = play(init(0), "d.x.")
    dropped.bombs == [{ at: 13, fuse: 3, reach: 2, owner: 1 }] and dropped.p.at == 13 and dropped.r.at == 64
}
expect {
    stood = play(init(0), "d.x....")
    stood.phase == "lost" and stood.beats == 5 and stood.cleared == 1 and !(stood.p.alive) and Str.contains(view(stood), "#*X*+++++.#")
}
expect play(init(0), "x....").phase == "lost" and play(init(0), "....").beats == 0 and play(init(0), "....").path == ""
expect ai(init(0)) == "w" and ai(play(init(0), "d.x.")) == "" and ai(play(init(0), "d.x..a.s.")) == ""
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect play(init(0), "dq").path == "d" and play(init(0), "dddd").intent == "d"
expect restore("${snapshot(play(init(0), "d."))}q") == init(0)
expect restore("BA1104") == init(0) and restore("BA1002") == init(0) and restore("BA1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(records(play(init(0), route_zero)), "\"p1\":852")
expect Str.contains(wants(play(init(0), "d")), "time.tick:250") and !(Str.contains(wants(init(0)), "time.tick")) and !(Str.contains(wants(play(init(0), route_zero)), "time.tick"))

expect update(init(0), 1, "\u(1b)[C") == update(init(0), 1, "d") and update(init(0), 1, "right") == update(init(0), 1, "d") and update(init(0), 1, " ") == update(init(0), 1, "x")
expect {
    held = play(init(0), "dp")
    held2 = update(held, 1, "tick")
    paused(held) and held2 == held and !(Str.contains(wants(held), "time.tick")) and !(paused(play(held, "p"))) and restore(snapshot(held)) == held
}
expect {
    out = play(init(0), route_zero)
    update(out, 1, "next") == start(1, 2) and update(play(init(0), "v"), 1, "reset").difficulty == 3 and Str.contains(view(init(0)), "[Bomb X]")
}
