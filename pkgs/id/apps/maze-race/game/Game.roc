import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList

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
# first move (or bump). The view shows your optimal steps to finish, the
# beats until the ghost is home, and the slack between them; H toggles a
# next-step hint along an optimal route. R restarts the same seed and level,
# N moves to the next seed keeping the level, and word, arrow and capital
# aliases (Up, ArrowUp, W, and so on) canonicalise to the tape tokens below.
Model : {
    seed : U64, difficulty : U64, clear : List(Bool), keys : List(U64), left : List(U64),
    route : List(U64), pos : U64, beat : U64, bumps : U64, phase : Str, path : Str, hint : Bool,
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
        fresh = List.keep_if(List.map(RocList.indices(4), |dir| neighbour(difficulty, top, dir)), |n| n != missing and !(List.get(s.seen, n) ?? Bool.True))
        if List.is_empty(fresh) {
            carve(difficulty, { ..s, stack: List.take_first(s.stack, List.len(s.stack) - 1) })
        } else {
            pick = Rng.park_miller_sample(s.rng, List.len(fresh))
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
        pick = Rng.park_miller_sample(p.rng, cols(difficulty) * rows(difficulty))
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
            List.fold(RocList.indices(4), acc, |inner, dir| {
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
        ahead = List.keep_if(List.map(RocList.indices(4), |dir| reach(difficulty, clear, from_cell, dir)), |n| n != missing and (List.get(dist, n) ?? missing) + 1 == here)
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
        route: ghost_route(difficulty, carved.clear, placed.keys), pos: 0, beat: 0, bumps: 0, phase: "in_progress", path: "", hint: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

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

## Every step costs a beat, and so does walking into a wall: the ghost
## advances on your inputs as well as on the clock, so spamming keys
## cannot outrun it and wall-bumps are never free.
stride : Model, Str -> Model
stride = |m, key| {
    dir = if key == "w" { 0 } else if key == "d" { 1 } else if key == "s" { 2 } else { 3 }
    n = reach(m.difficulty, m.clear, m.pos, dir)
    if n == missing {
        bumped = { ..m, beat: m.beat + 1, bumps: m.bumps + 1, path: "${m.path}${key}" }
        if ghost_steps(bumped) >= List.len(m.route) - 1 { { ..bumped, phase: "lost" } } else { bumped }
    } else {
        left = List.keep_if(m.left, |k| k != n)
        moved = { ..m, pos: n, left, beat: m.beat + 1, path: "${m.path}${key}" }
        if n == door(m.difficulty) and List.is_empty(left) { { ..moved, phase: "won" } }
        else if ghost_steps(moved) >= List.len(m.route) - 1 { { ..moved, phase: "lost" } }
        else { moved }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Word, arrow and capital aliases canonicalise to the existing tape tokens
## (w/a/s/d, v, h), so snapshots and replay only ever see those tokens.
canon : Str -> Str
canon = |key|
    if key == "w" or key == "W" or key == "up" or key == "Up" or key == "UP" or key == "ArrowUp" or key == "north" or key == "North" or key == "↑" { "w" }
    else if key == "s" or key == "S" or key == "down" or key == "Down" or key == "DOWN" or key == "ArrowDown" or key == "south" or key == "South" or key == "↓" { "s" }
    else if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "ArrowLeft" or key == "west" or key == "West" or key == "←" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == "ArrowRight" or key == "east" or key == "East" or key == "→" { "d" }
    else if key == "v" or key == "V" or key == "level" or key == "Level" or key == "LEVEL" { "v" }
    else if key == "h" or key == "H" or key == "hint" or key == "Hint" or key == "HINT" { "h" }
    else if key == "n" or key == "N" or key == "next" or key == "Next" or key == "NEXT" { "next" }
    else if key == "r" or key == "R" or key == "restart" or key == "Restart" or key == "RESTART" or key == "reset" or key == "Reset" or key == "RESET" { "reset" }
    else { key }

## Restart keeps the seed and level; Next is seed + 1 (wrapping in start)
## keeping the level. Both work mid-race and after a win or loss. The clock
## and the level picker key off beat == 0, not an empty tape, so toggling
## the hint before play neither starts the clock nor locks the level.
update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canon(raw)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "next" { start(m.seed + 1, m.difficulty) }
    else if m.phase != "in_progress" { m }
    else if RocCap.is_beat(key) { if m.beat == 0 { m } else { capped(tick(m)) } }
    else if key == "v" and m.beat == 0 { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "h" { if Str.count_utf8_bytes(m.path) >= max_path { m } else { { ..m, hint: !m.hint, path: "${m.path}h" } } }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(stride(m, key)) }
    else { m }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.beat > 0 and m.phase == "in_progress", 300)

keys_found : Model -> U64
keys_found = |m| List.len(m.keys) - List.len(m.left)

## A win scores 1000 plus 10 for every step the ghost still had to go;
## every wall-bump costs 5, win or lose.
points : Model -> U64
points = |m| {
    behind = List.len(m.route) - 1 - ghost_steps(m)
    base = if m.phase == "won" { 1000 + 10 * behind } else { 100 * keys_found(m) }
    if 5 * m.bumps >= base { 0 } else { base - 5 * m.bumps }
}

## Shortest route from a cell that collects every target key (in the best
## order) and then reaches the door.
best_route : U64, List(Bool), U64, List(U64) -> U64
best_route = |difficulty, clear, from_cell, goals|
    if List.is_empty(goals) {
        List.get(distances(difficulty, clear, door(difficulty)), from_cell) ?? missing
    } else {
        List.fold(goals, missing, |best, t| {
            leg = List.get(distances(difficulty, clear, t), from_cell) ?? missing
            total = leg + best_route(difficulty, clear, t, List.keep_if(goals, |k| k != t))
            if total < best { total } else { best }
        })
    }

## The first key to head for on an optimal route, or the door once every
## key is found.
best_target : U64, List(Bool), U64, List(U64) -> U64
best_target = |difficulty, clear, from_cell, goals|
    if List.is_empty(goals) {
        door(difficulty)
    } else {
        picked = List.fold(goals, { target: door(difficulty), total: missing * 2 }, |acc, t| {
            leg = List.get(distances(difficulty, clear, t), from_cell) ?? missing
            total = leg + best_route(difficulty, clear, t, List.keep_if(goals, |k| k != t))
            if total < acc.total { { target: t, total } } else { acc }
        })
        picked.target
    }

## Optimal steps for you to finish from here.
your_steps : Model -> U64
your_steps = |m| best_route(m.difficulty, m.clear, m.pos, m.left)

## Beats until the ghost stands on the door: it loses you the race when
## beat reaches (route steps * pace), matching tick and stride.
ghost_beats : Model -> U64
ghost_beats = |m| {
    total = (List.len(m.route) - 1) * pace(m.difficulty)
    if m.beat >= total { 0 } else { total - m.beat }
}

## The next step on an optimal route, for the hint line. Compared by
## addition so no U64 subtraction can underflow at the top row.
hint_step : Model -> Str
hint_step = |m| {
    target = best_target(m.difficulty, m.clear, m.pos, m.left)
    leg = walk(m.difficulty, m.clear, distances(m.difficulty, m.clear, target), m.pos, [])
    n = List.first(leg) ?? m.pos
    if n + cols(m.difficulty) == m.pos { "North (W)" }
    else if n == m.pos + 1 { "East (D)" }
    else if n == m.pos + cols(m.difficulty) { "South (S)" }
    else if n + 1 == m.pos { "West (A)" }
    else { "onward" }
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
    Str.join_with(List.map(RocList.indices(map_height(m.difficulty)), |y| Str.join_with(List.map(RocList.indices(w), |x| glyph(m, y * w + x)), "")), "\n")
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "You beat the ghost to the door! Press N for the next seed or R to restart." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Press R to retry or N for the next seed." }
    else if m.phase == "lost" { "The ghost reached the door first. Press R to retry or N for the next seed." }
    else if m.beat == 0 { "Collect every key (k), then reach the door (D) before the ghost (G). First move starts the clock; H hints the next step." }
    else if m.pos == door(m.difficulty) and !(List.is_empty(m.left)) { "The door is locked: ${List.len(m.left).to_str()} key(s) still out there." }
    else if your_steps(m) > ghost_beats(m) and m.hint { "Behind pace: at least ${your_steps(m).to_str()} steps to go, ghost home in ${ghost_beats(m).to_str()} beats. Follow the hint, no wrong turns!" }
    else if your_steps(m) > ghost_beats(m) { "Behind pace: at least ${your_steps(m).to_str()} steps to go, ghost home in ${ghost_beats(m).to_str()} beats. Press H for the next step!" }
    else if ghost_beats(m) - your_steps(m) <= 10 { "Close race: only ${(ghost_beats(m) - your_steps(m)).to_str()} beats of slack left." }
    else if List.len(m.route) - 1 - ghost_steps(m) <= 5 { "The ghost is nearly home — hurry!" }
    else if List.is_empty(m.left) { "Door open! Get to E." }
    else if keys_found(m) > 0 { "Key found: ${keys_found(m).to_str()} of ${List.len(m.keys).to_str()}. Keep racing the ghost." }
    else { "Keys open the door. The ghost never takes a wrong turn." }

view : Model -> Str
view = |m| {
    behind = List.len(m.route) - 1 - ghost_steps(m)
    ys = your_steps(m)
    gb = ghost_beats(m)
    bonus = if m.phase == "in_progress" { "  Win bonus +${(10 * behind).to_str()}" } else { "" }
    status = "Keys ${keys_found(m).to_str()} of ${List.len(m.keys).to_str()}  Ghost ${behind.to_str()} steps from the door  Bumps ${m.bumps.to_str()}${bonus}"
    slack = if gb >= ys { "Slack ${(gb - ys).to_str()} beats" } else { "Behind by ${(ys - gb).to_str()} beats" }
    race = if m.phase == "won" { "Finished with ${gb.to_str()} beat(s) to spare" } else if m.phase == "lost" { "Race over: ${keys_found(m).to_str()} of ${List.len(m.keys).to_str()} keys found" } else { "You ${ys.to_str()} steps from finishing  Ghost home in ${gb.to_str()} beats  ${slack}" }
    hint_line = if m.hint and m.phase == "in_progress" { "\nHint: head ${hint_step(m)} on an optimal route (${ys.to_str()} steps left)" } else { "" }
    buttons = if m.phase != "in_progress" { "[Next] [Restart]" } else if m.beat == 0 { "[Up] [Down] [Left] [Right] [Hint] [Level] [Restart] [Next]" } else { "[Up] [Down] [Left] [Right] [Hint] [Restart] [Next]" }
    controls = if m.beat == 0 and m.phase == "in_progress" { "WASD/arrows move - H hint - V level before play - R restart - N next seed - bumps cost a beat and 5 pts" } else { "WASD/arrows move - H hint - R restart - N next seed - bumps cost a beat and 5 pts" }
    "MAZE RACE  ${level(m)}  ${points(m).to_str()} pts\n${board(m)}\n${status}\n${race}\n${notice(m)}${hint_line}\n${buttons}\n${controls}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "maze-race", title: "Maze Race", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "keys", value: keys_found(m) }, { name: "beats", value: m.beat }, { name: "bumps", value: m.bumps }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the maze, the keys and both racers. The format
# is unchanged: aliases canonicalise before reaching the tape, and the only
# new tape token is h (hint toggle), which legacy tapes simply never hold,
# restoring with the hint off. Restart and Next start a fresh tape.
snapshot : Model -> Str
snapshot = |m| Tape.write("MR1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "MR1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: follow the ghost's own route, one beat per step.
route_zero : Str
route_zero = "d.s.a.s.d.d.d.d.d.d.w.d.s.d.w.w.a.a.a.s.a.w.a.s.w.d.s.d.w.d.d.d.s.s.s.a.s.s.a.s.a.w.w.d.w.a.a.s.a.s.d.s.a.a.w.a.s.a.w.w.d.w.d.a.s.a.s.s.d.w.d.s.d.d.w.a.w.d.w.d.d.s.a.s.s.d.d.d"

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.beat == 175 and points(out) == 1010 and restore(snapshot(out)) == out
}
expect init(0).keys == [12, 29] and List.len(init(0).route) == 89 and List.take_first(init(0).route, 12) == [0, 1, 10, 9, 18, 19, 20, 21, 22, 23, 24, 15]
expect List.count_if(init(0).clear, |o| o) == 125 and List.count_if(start(5, 3).clear, |o| o) == 197 and start(5, 3).keys == [74, 71, 38] and start(7, 1).keys == [21]
expect (List.get(distances(2, init(0).clear, 62), 0) ?? 0) == 22
expect Str.contains(view(init(0)), "###################\n#@..#.#...#.......#\n###.#.#.#.#.#####.#\n#...#..k#...#...#.#\n")
expect Str.contains(view(init(0)), "#...#.....#......D#\n###################\n")
expect {
    partway = play(init(0), "d.s.a.s.d.d.d.d.d.d.w.d.s.")
    partway.pos == 25 and partway.left == [12, 29] and partway.beat == 26 and ghost_steps(partway) == 13
}
expect play(init(0), "....").beat == 0
## Walking into a wall costs a beat and 5 points; it is never free.
expect {
    bumped = play(init(0), "w")
    bumped.path == "w" and bumped.beat == 1 and bumped.bumps == 1 and bumped.pos == 0 and points(bumped) == 0
}
expect play(init(0), "d${dots(174)}").phase == "in_progress" and play(init(0), "d${dots(175)}").phase == "lost" and points(play(init(0), "d${dots(175)}")) == 0
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "d") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vd."))) == play(init(5), "vd.")
expect restore("${snapshot(play(init(0), "d."))}q") == init(0)
expect restore("MR1104") == init(0) and restore("MR1002") == init(0) and restore("MR1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(wants(play(init(0), "d")), "time.tick:300")
## Aliases canonicalise to the existing tape tokens, so the tape is unchanged.
expect update(init(0), 1, "Up") == update(init(0), 1, "w") and update(init(0), 1, "ArrowRight") == update(init(0), 1, "d") and update(init(0), 1, "D") == update(init(0), 1, "d") and update(init(0), 1, "→").path == "d" and update(init(0), 1, "←").path == "a"
expect update(init(0), 1, "Level") == play(init(0), "v") and update(init(0), 1, "Hint").hint
## Play to completion, then Next: seed + 1 keeping the level, fresh race.
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "Next")
    won.phase == "won" and nxt == start(1, 2) and nxt.phase == "in_progress" and Str.contains(view(won), "[Next] [Restart]") and !(Str.contains(view(won), "[Up]"))
}
## Restart keeps seed and level (even mid-race on Hard); Next wraps the seed.
expect update(play(start(5, 3), "d"), 1, "Restart") == start(5, 3) and update(start(5, 3), 1, "next") == start(6, 3) and update(start(89, 1), 1, "n") == start(0, 1)
## The hint toggles on the tape, restores, and neither starts the clock nor
## locks the level picker before play.
expect {
    hinted = play(init(0), "h")
    hinted.hint and hinted.beat == 0 and play(hinted, "....").beat == 0 and play(hinted, "v").difficulty == 3 and Str.contains(view(hinted), "Hint: head") and restore(snapshot(play(init(0), "hd."))) == play(init(0), "hd.")
}
## Live race maths: optimal steps never beat the ghost's own route length,
## and the winning tape finishes with one beat to spare.
expect your_steps(init(0)) <= 88 and ghost_beats(init(0)) == 176 and your_steps(play(init(0), route_zero)) == 0 and ghost_beats(play(init(0), route_zero)) == 1
expect Str.contains(view(init(0)), "[Up] [Down] [Left] [Right] [Hint] [Level] [Restart] [Next]") and Str.contains(view(init(0)), "Slack") and !(Str.contains(view(play(init(0), "d")), "[Level]"))
expect Str.contains(notice(play(init(0), "d${dots(170)}")), "Behind pace")
expect {
    m0 = init(0)
    locked = { ..m0, pos: door(2), beat: 10 }
    found = { ..m0, left: [29], beat: 10 }
    Str.contains(notice(locked), "door is locked") and Str.contains(notice(found), "Key found")
}
