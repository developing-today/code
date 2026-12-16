import lib.RocCap

# Maze Race: beat the solver ghost through a seeded perfect maze.
#
# The maze is a grid of cells, carved by a depth-first backtracker that picks
# among unvisited neighbours with a Park-Miller stream from the seed, so
# there is exactly one route between any two cells. The same stream then
# places the keys. Both racers start in the top-left cell; the door is the
# bottom-right cell. The ghost walks the shortest route to each key in turn
# and then to the door, one cell every few beats. Collect every key and
# stand on the door before the ghost gets there.
#
# Easy is 7 by 5 cells with one key and a ghost step every 3 beats, Normal
# 9 by 7 with two keys and a step every 2 beats, and Hard 11 by 9 with three
# keys and a step every beat. A beat is 300 ms, and the clock starts on the
# first move.
Model : {
    seed : U64, difficulty : U64, clear : List(Bool), keys : List(U64), left : List(U64),
    route : List(U64), pos : U64, beat : U64, phase : Str, path : Str,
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
max_path = 1200

seed_count : U64
seed_count = 90

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# Park-Miller states 1..2147483646. Reject the short last block so every
# value is equally likely.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

## ---- maze ------------------------------------------------------------------------

cols : U64 -> U64
cols = |difficulty| if difficulty == 1 { 7 } else if difficulty == 2 { 9 } else { 11 }

rows : U64 -> U64
rows = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 7 } else { 9 }

key_count : U64 -> U64
key_count = |difficulty| difficulty

## Beats per ghost step.
pace : U64 -> U64
pace = |difficulty| if difficulty == 1 { 3 } else if difficulty == 2 { 2 } else { 1 }

map_width : U64 -> U64
map_width = |difficulty| 2 * cols(difficulty) + 1

map_height : U64 -> U64
map_height = |difficulty| 2 * rows(difficulty) + 1

door : U64 -> U64
door = |difficulty| cols(difficulty) * rows(difficulty) - 1

## The map square at the middle of a cell.
square : U64, U64 -> U64
square = |difficulty, cell| {
    w = cols(difficulty)
    (2 * (cell / w) + 1) * map_width(difficulty) + 2 * (cell % w) + 1
}

## The cell next door in direction 0 north, 1 east, 2 south, 3 west.
neighbour : U64, U64, U64 -> U64
neighbour = |difficulty, cell, dir| {
    w = cols(difficulty)
    x = cell % w
    y = cell / w
    if dir == 0 { if y > 0 { cell - w } else { missing } }
    else if dir == 1 { if x + 1 < w { cell + 1 } else { missing } }
    else if dir == 2 { if y + 1 < rows(difficulty) { cell + w } else { missing } }
    else if x > 0 { cell - 1 } else { missing }
}

wall_between : U64, U64, U64 -> U64
wall_between = |difficulty, a, b| (square(difficulty, a) + square(difficulty, b)) / 2

Carve : { rng : U64, clear : List(Bool), seen : List(Bool), stack : List(U64) }

carve : U64, Carve -> Carve
carve = |difficulty, s|
    if List.is_empty(s.stack) {
        s
    } else {
        top = List.last(s.stack) ?? 0
        fresh = List.keep_if(List.map(indices(4), |dir| neighbour(difficulty, top, dir)), |n| n != missing and !(List.get(s.seen, n) ?? Bool.True))
        if List.is_empty(fresh) {
            carve(difficulty, { ..s, stack: List.take_first(s.stack, List.len(s.stack) - 1) })
        } else {
            pick = sample(s.rng, List.len(fresh))
            n = List.get(fresh, pick.index) ?? 0
            opened = List.set(List.set(s.clear, wall_between(difficulty, top, n), Bool.True) ?? s.clear, square(difficulty, n), Bool.True) ?? s.clear
            carve(difficulty, { rng: pick.rng, clear: opened, seen: List.set(s.seen, n, Bool.True) ?? s.seen, stack: List.append(s.stack, n) })
        }
    }

Placing : { rng : U64, keys : List(U64) }

place_keys : U64, Placing -> Placing
place_keys = |difficulty, p|
    if List.len(p.keys) >= key_count(difficulty) {
        p
    } else {
        pick = sample(p.rng, cols(difficulty) * rows(difficulty))
        c = pick.index
        taken = c == 0 or c == door(difficulty) or List.any(p.keys, |k| k == c)
        place_keys(difficulty, { rng: pick.rng, keys: if taken { p.keys } else { List.append(p.keys, c) } })
    }

## The cell reached by stepping in a direction, if no wall is in the way.
reach : U64, List(Bool), U64, U64 -> U64
reach = |difficulty, clear, cell, dir| {
    n = neighbour(difficulty, cell, dir)
    if n == missing { missing } else if List.get(clear, wall_between(difficulty, cell, n)) ?? Bool.False { n } else { missing }
}

Spread : { dist : List(U64), frontier : List(U64) }

spread : U64, List(Bool), Spread -> Spread
spread = |difficulty, clear, s|
    if List.is_empty(s.frontier) {
        s
    } else {
        grown = List.fold(s.frontier, { dist: s.dist, frontier: [] }, |acc, f| {
            here = List.get(acc.dist, f) ?? 0
            List.fold(indices(4), acc, |inner, dir| {
                n = reach(difficulty, clear, f, dir)
                if n != missing and (List.get(inner.dist, n) ?? 0) == missing {
                    { dist: List.set(inner.dist, n, here + 1) ?? inner.dist, frontier: List.append(inner.frontier, n) }
                } else { inner }
            })
        })
        spread(difficulty, clear, grown)
    }

## Steps from every cell to `target`.
distances : U64, List(Bool), U64 -> List(U64)
distances = |difficulty, clear, target| {
    blank = List.repeat(missing, cols(difficulty) * rows(difficulty))
    grown = spread(difficulty, clear, { dist: List.set(blank, target, 0) ?? blank, frontier: [target] })
    grown.dist
}

## Cells after `from` on the shortest route to the target of `dist`.
walk : U64, List(Bool), List(U64), U64, List(U64) -> List(U64)
walk = |difficulty, clear, dist, from_cell, acc| {
    here = List.get(dist, from_cell) ?? 0
    if here == 0 or here == missing {
        acc
    } else {
        ahead = List.keep_if(List.map(indices(4), |dir| reach(difficulty, clear, from_cell, dir)), |n| n != missing and (List.get(dist, n) ?? missing) + 1 == here)
        n = List.first(ahead) ?? from_cell
        if n == from_cell { acc } else { walk(difficulty, clear, dist, n, List.append(acc, n)) }
    }
}

## The ghost's whole route: the start cell, each key in turn, then the door.
ghost_route : U64, List(Bool), List(U64) -> List(U64)
ghost_route = |difficulty, clear, keys| {
    stops = List.append(keys, door(difficulty))
    built = List.fold(stops, { at: 0, cells: [0] }, |acc, stop| {
        leg = walk(difficulty, clear, distances(difficulty, clear, stop), acc.at, [])
        { at: stop, cells: List.concat(acc.cells, leg) }
    })
    built.cells
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    count = cols(difficulty) * rows(difficulty)
    blank = List.repeat(Bool.False, map_width(difficulty) * map_height(difficulty))
    first_seen = List.set(List.repeat(Bool.False, count), 0, Bool.True) ?? []
    carved = carve(difficulty, { rng: s + 1, clear: List.set(blank, square(difficulty, 0), Bool.True) ?? blank, seen: first_seen, stack: [0] })
    placed = place_keys(difficulty, { rng: carved.rng, keys: [] })
    {
        seed: s, difficulty, clear: carved.clear, keys: placed.keys, left: placed.keys,
        route: ghost_route(difficulty, carved.clear, placed.keys), pos: 0, beat: 0, phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

ghost_steps : Model -> U64
ghost_steps = |m| {
    taken = m.beat / pace(m.difficulty)
    last = List.len(m.route) - 1
    if taken > last { last } else { taken }
}

ghost_cell : Model -> U64
ghost_cell = |m| List.get(m.route, ghost_steps(m)) ?? 0

tick : Model -> Model
tick = |m| {
    beaten = { ..m, beat: m.beat + 1, path: "${m.path}." }
    if (m.beat + 1) / pace(m.difficulty) >= List.len(m.route) - 1 { { ..beaten, phase: "lost" } } else { beaten }
}

stride : Model, Str -> Model
stride = |m, key| {
    dir = if key == "w" { 0 } else if key == "d" { 1 } else if key == "s" { 2 } else { 3 }
    n = reach(m.difficulty, m.clear, m.pos, dir)
    if n == missing {
        m
    } else {
        left = List.keep_if(m.left, |k| k != n)
        moved = { ..m, pos: n, left, path: "${m.path}${key}" }
        if n == door(m.difficulty) and List.is_empty(left) { { ..moved, phase: "won" } } else { moved }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost" } } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(stride(m, key)) }
    else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 300)

keys_found : Model -> U64
keys_found = |m| List.len(m.keys) - List.len(m.left)

## A win scores 1000 plus 10 for every step the ghost still had to go.
points : Model -> U64
points = |m| {
    behind = List.len(m.route) - 1 - ghost_steps(m)
    if m.phase == "won" { 1000 + 10 * behind } else { 100 * keys_found(m) }
}

## ---- view ----------------------------------------------------------------------

## Walls #, floor ., keys k, the door D (E once every key is found), the ghost
## G and you @.
glyph : Model, U64 -> Str
glyph = |m, i| {
    d = m.difficulty
    if square(d, m.pos) == i { "@" }
    else if square(d, ghost_cell(m)) == i { "G" }
    else if square(d, door(d)) == i { if List.is_empty(m.left) { "E" } else { "D" } }
    else if List.any(m.left, |k| square(d, k) == i) { "k" }
    else if List.get(m.clear, i) ?? Bool.False { "." }
    else { "#" }
}

board : Model -> Str
board = |m| {
    w = map_width(m.difficulty)
    Str.join_with(List.map(indices(map_height(m.difficulty)), |y| Str.join_with(List.map(indices(w), |x| glyph(m, y * w + x)), "")), "\n")
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "You beat the ghost to the door!" }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Reset to retry." }
    else if m.phase == "lost" { "The ghost reached the door first. Reset to retry." }
    else if m.path == "" { "Collect every key (k), then reach the door (D) before the ghost (G)." }
    else if List.is_empty(m.left) { "Door open! Get to E." }
    else { "Keys open the door. The ghost never takes a wrong turn." }

view : Model -> Str
view = |m| {
    status = "Keys ${keys_found(m).to_str()} of ${List.len(m.keys).to_str()}  Ghost ${(List.len(m.route) - 1 - ghost_steps(m)).to_str()} steps from the door"
    hint = if m.path == "" { "WASD move  V level before play" } else { "WASD move" }
    "MAZE RACE  ${level(m)}  ${points(m).to_str()} pts\n${board(m)}\n${status}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"maze-race\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Maze Race ${m.phase} on ${level(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"keys\":${keys_found(m).to_str()},\"beats\":${m.beat.to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| if b == 46 { update(state, 1, "tick") } else { update(state, 1, as_text([b])) })

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the maze, the keys and both racers.
snapshot : Model -> Str
snapshot = |m| "MR1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("MR1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play(start(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: follow the ghost's own route, one beat per step.
route_zero : Str
route_zero = "d.s.a.s.d.d.d.d.d.d.w.d.s.d.w.w.a.a.a.s.a.w.a.s.w.d.s.d.w.d.d.d.s.s.s.a.s.s.a.s.a.w.w.d.w.a.a.s.a.s.d.s.a.a.w.a.s.a.w.w.d.w.d.a.s.a.s.s.d.w.d.s.d.d.w.a.w.d.w.d.d.s.a.s.s.d.d.d."

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.beat == 87 and points(out) == 1450 and restore(snapshot(out)) == out
}
expect init(0).keys == [12, 29] and List.len(init(0).route) == 89 and List.take_first(init(0).route, 12) == [0, 1, 10, 9, 18, 19, 20, 21, 22, 23, 24, 15]
expect List.count_if(init(0).clear, |o| o) == 125 and List.count_if(start(5, 3).clear, |o| o) == 197 and start(5, 3).keys == [74, 71, 38] and start(7, 1).keys == [21]
expect (List.get(distances(2, init(0).clear, 62), 0) ?? 0) == 22
expect Str.contains(view(init(0)), "###################\n#@..#.#...#.......#\n###.#.#.#.#.#####.#\n#...#..k#...#...#.#\n")
expect Str.contains(view(init(0)), "#...#.....#......D#\n###################\n")
expect {
    partway = play(init(0), "d.s.a.s.d.d.d.d.d.d.w.d.s.")
    partway.pos == 25 and partway.left == [12, 29] and partway.beat == 13 and ghost_cell(partway) == 20
}
expect play(init(0), "....").beat == 0 and play(init(0), "w").path == "" and play(init(0), "s").path == ""
expect play(init(0), "d${dots(175)}").phase == "in_progress" and play(init(0), "d${dots(176)}").phase == "lost" and points(play(init(0), "d${dots(176)}")) == 0
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "d") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vd."))) == play(init(5), "vd.")
expect restore("${snapshot(play(init(0), "d."))}q") == init(0)
expect restore("MR1104") == init(0) and restore("MR1002") == init(0) and restore("MR1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(wants(play(init(0), "d")), "time.tick:300")
