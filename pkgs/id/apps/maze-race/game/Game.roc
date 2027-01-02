import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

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
# first move (or bump). The view shows the keys, the score and the beats
# until the ghost is home, but never your optimal route or slack: that
# solver information is only sold as a hint. A hint names one next step,
# clears on your next move or beat, is capped at three per seed, and costs
# escalating debt (50, then 100, then 150 points) that survives restart,
# quit, a loss and a snapshot. Restart is a new attempt (-50 points each;
# after a loss or quit it also eases one level, floor Easy), Next is earned
# only by winning and deals the next seed one level harder (cap Hard), and
# word, arrow and capital aliases (Up, ArrowUp, W, and so on) canonicalise
# to the tape tokens below. Unknown or extra-word commands are loud errors
# that change no race state.
Model : {
    refused_caps : List(Str),
    seed : U64, difficulty : U64, clear : List(Bool), keys : List(U64), left : List(U64),
    route : List(U64), pos : U64, beat : U64, bumps : U64, phase : Str, path : Str, hint : Bool,
    hints : U64, resets : U64, note : Str, paused : Bool,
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
        refused_caps: [],
        seed: s, difficulty, clear: carved.clear, keys: placed.keys, left: placed.keys,
        route: ghost_route(difficulty, carved.clear, placed.keys), pos: 0, beat: 0, bumps: 0, phase: "in_progress", path: "", hint: Bool.False,
        hints: 0, resets: 0, note: "", paused: Bool.False,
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
    beaten = { ..m, beat: m.beat + 1, path: "${m.path}.", hint: Bool.False, note: "" }
    if (m.beat + 1) / pace(m.difficulty) >= List.len(m.route) - 1 {
        { ..beaten, phase: "lost", note: "The ghost reached the door first. Restart retries one level easier (attempt and hint debt kept)." }
    } else { beaten }
}

## Every step costs a beat, and so does walking into a wall: the ghost
## advances on your inputs as well as on the clock, so spamming keys
## cannot outrun it and wall-bumps are never free.
stride : Model, Str -> Model
stride = |m, key| {
    dir = if key == "w" { 0 } else if key == "d" { 1 } else if key == "s" { 2 } else { 3 }
    n = reach(m.difficulty, m.clear, m.pos, dir)
    if n == missing {
        bumped = { ..m, beat: m.beat + 1, bumps: m.bumps + 1, path: "${m.path}${key}", hint: Bool.False, note: "Bump! A wall: that beat is spent and 5 points are gone." }
        if ghost_steps(bumped) >= List.len(m.route) - 1 {
            { ..bumped, phase: "lost", note: "Bump! The ghost reached the door first. Restart retries one level easier (attempt and hint debt kept)." }
        } else { bumped }
    } else {
        left = List.keep_if(m.left, |k| k != n)
        found = List.len(left) < List.len(m.left)
        moved = { ..m, pos: n, left, beat: m.beat + 1, path: "${m.path}${key}", hint: Bool.False,
            note: if found { "Key found: ${(List.len(m.keys) - List.len(left)).to_str()} of ${List.len(m.keys).to_str()}." } else { "" } }
        if n == door(m.difficulty) and List.is_empty(left) {
            { ..moved, phase: "won", note: "You beat the ghost to the door! Next deals the next seed one level harder; Restart replays this seed." }
        }
        else if ghost_steps(moved) >= List.len(m.route) - 1 {
            { ..moved, phase: "lost", note: "The ghost reached the door first. Restart retries one level easier (attempt and hint debt kept)." }
        }
        else { moved }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Word, arrow and capital aliases canonicalise to the tape tokens
## (w/a/s/d, v, h, n, r, x quit, g help, q unknown), so snapshots and
## replay only ever see those tokens. Anything else, including a known
## word with extra arguments ("up extra"), is the unknown token q.
canon : Model, Str -> Str
canon = |m, key|
    if key == "w" or key == "W" or key == "up" or key == "Up" or key == "UP" or key == "ArrowUp" or key == "north" or key == "North" or key == "↑" { "w" }
    else if key == "s" or key == "S" or key == "down" or key == "Down" or key == "DOWN" or key == "ArrowDown" or key == "south" or key == "South" or key == "↓" { "s" }
    else if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "ArrowLeft" or key == "west" or key == "West" or key == "←" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == "ArrowRight" or key == "east" or key == "East" or key == "→" { "d" }
    else if key == "v" or key == "V" or key == "level" or key == "Level" or key == "LEVEL" { "v" }
    else if key == "h" or key == "H" or key == "hint" or key == "Hint" or key == "HINT" { "h" }
    else if key == "n" or key == "N" or key == "next" or key == "Next" or key == "NEXT" { "n" }
    else if key == "r" or key == "R" or key == "restart" or key == "Restart" or key == "RESTART" or key == "reset" or key == "Reset" or key == "RESET" or key == "retry" or key == "Retry" { "r" }
    else if key == "x" or key == "quit" or key == "Quit" or key == "QUIT" or key == "forfeit" or key == "Forfeit" { "x" }
    else if key == "g" or key == "help" or key == "Help" or key == "HELP" or key == "goal" or key == "?" { "g" }
    else if key == "p" or key == "P" or key == "pause" or key == "Pause" or key == "PAUSE" { "pause" }
    else if key == "resume" or key == "Resume" or key == "RESUME" { "resume" }
    else if key == "~" and m.resets >= 90 { "~" }
    else if key == "!" and m.phase == "in_progress" and m.resets > 0 and m.beat == 0 and m.pos == 0 and !m.hint and m.hints < hint_limit and Str.count_utf8_bytes(m.path) == m.resets + m.hints { "!" }
    else { "q" }

hint_limit : U64
hint_limit = 3

## The next hint costs 50, then 100, then 150: escalating debt, capped.
hint_cost : Model -> U64
hint_cost = |m| 50 * (m.hints + 1)

hint_debt : Model -> U64
hint_debt = |m| 25 * m.hints * (m.hints + 1)

## The level may change only before the first move and before any hint,
## so it cannot walk away from a spoiled attempt or shed hint debt;
## resets are kept across it.
can_level : Model -> Bool
can_level = |m| m.phase == "in_progress" and m.beat == 0 and m.hints == 0

## Record a canonical key and its feedback note, unless the tape is full.
## Every note is set by a key on the tape, so a replay shows the same note.
noted : Model, Str, Str -> Model
noted = |m, key, note|
    if Str.count_utf8_bytes(m.path) >= max_path { m } else { { ..m, path: "${m.path}${key}", note } }

## One `r` on the tape per reset, so the attempt count (and its 50-point
## cost) survives a snapshot and cannot be cycled away.
reset_path : U64 -> Str
reset_path = |n| if n == 0 { "" } else { "r${reset_path(n - 1)}" }

reset_note : U64 -> Str
reset_note = |resets| "Attempt ${(resets + 1).to_str()} on this seed. Each restart costs 50 pts; hint debt is kept."

## Hint debt on the tape: one `!` per hint already spent, after the `r`
## codes, so a snapshot replay rebuilds the carried debt exactly and
## Restart (or a loss or quit, then Restart) never refreshes the hints.
debt_path : U64 -> Str
debt_path = |n| if n == 0 { "" } else { "!${debt_path(n - 1)}" }

debt_note : U64, U64 -> Str
debt_note = |resets, hints| "Attempt ${(resets + 1).to_str()} on this seed: ${hints.to_str()} hint(s) of debt carried over (Restart does not refresh hints)."

restart_carry : Model, U64, U64 -> Model
restart_carry = |m, seed, difficulty|
    { ..start(seed, difficulty), resets: m.resets, hints: m.hints, path: "${reset_path(m.resets)}${debt_path(m.hints)}",
        note: if m.hints > 0 { debt_note(m.resets, m.hints) } else if m.resets == 0 { "" } else { reset_note(m.resets) } }

## Restart keeps the seed and the debt; after a loss or quit it eases one
## level (floor Easy) so a stuck racer can retry, at the attempt cost.
reset_game : Model -> Model
reset_game = |m|
    if m.resets >= 90 {
        noted(m, "~", "NOTICE: Restart limit reached on this seed. Win it, or quit and take the grade.")
    } else {
        k = m.resets + 1
        eased = if m.phase == "lost" and m.difficulty > 1 { m.difficulty - 1 } else { m.difficulty }
        { ..start(m.seed, eased), resets: k, hints: m.hints, path: "${reset_path(k)}${debt_path(m.hints)}",
            note: if m.hints > 0 { debt_note(k, m.hints) } else { reset_note(k) } }
    }

help_note : Model -> Str
help_note = |m| {
    cost_text = if m.hints >= hint_limit { "none left" } else { "-${hint_cost(m).to_str()} pts" }
    "GOAL: collect every key (k), then stand on the door before the ghost (G). DANGER: the ghost never takes a wrong turn and every move, bump and beat brings it home. up/down/left/right (WASD/arrows) move, tick waits a beat, hint buys one next step (${cost_text}, ${m.hints.to_str()} of ${hint_limit.to_str()} used, debt survives restart), level before play, restart is a new attempt (-50, eases after a loss), quit forfeits, next only after a win (next seed, one level harder). Grades S-F."
}

## A hint is one bought next step, not a solver left running: it clears
## on the next move or beat, re-asking while it shows is free, and the
## allowance never refreshes on this seed.
buy_hint : Model -> Model
buy_hint = |m|
    if m.hint {
        noted(m, "h", "That hint is already showing: head ${hint_step(m)}. No extra charge; it clears when you move or a beat passes.")
    } else if m.hints >= hint_limit {
        noted(m, "h", "NOTICE: No hints left on this seed (${hint_limit.to_str()} used, debt kept). Race the ghost, restart, or quit.")
    } else {
        { ..m, hint: Bool.True, hints: m.hints + 1, path: "${m.path}h",
            note: "Hint bought (-${hint_cost(m).to_str()} pts debt, ${(m.hints + 1).to_str()} of ${hint_limit.to_str()}): head ${hint_step(m)}. It clears when you move or a beat passes." }
    }

## Restart keeps the seed and debt (easing after a loss); Next is earned
## only by a win and escalates. The clock and the level picker key off
## beat == 0, not an empty tape, so a pre-play hint neither starts the
## clock nor (now) leaves the level picker open. Junk and blocked
## commands are loud and change no race state, only the note and its
## tape code, so a replay shows the same refusal.
update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps, note: cap_res.notice }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps }
        }
    } else {
        { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    key = canon(m, raw)
    if key == "r" or key == "~" { reset_game(m) }
    else if key == "!" { capped({ ..m, hints: m.hints + 1, path: "${m.path}!", note: debt_note(m.resets, m.hints + 1) }) }
    else if key == "g" { capped(noted(m, "g", help_note(m))) }
    else if key == "pause" or key == "resume" {
        if m.phase != "in_progress" {
            { ..m, note: "NOTICE: The race is over. Restart retries; Next opens only after a win." }
        } else if key == "resume" or m.paused {
            { ..m, paused: Bool.False, note: "Resumed. Race the ghost to the door!" }
        } else {
            { ..m, paused: Bool.True, note: "PAUSED - press [p] or resume to continue." }
        }
    }
    else if RocCap.is_beat(raw) or raw == "tick" or raw == "Tick" or raw == "TICK" {
        if m.paused { m }
        else if m.phase != "in_progress" { capped(noted(m, ".", "NOTICE: The race is over. Restart retries; Next opens only after a win.")) }
        else if m.beat == 0 { capped(noted(m, ".", "NOTICE: The clock has not started. Your first move or bump starts it; tick waits once racing.")) }
        else { capped(tick(m)) }
    }
    else if m.paused { { ..m, note: "PAUSED - press [p] or resume to continue." } }
    else if key == "q" { capped(noted(m, "q", "ERROR: Unknown command. Use up, down, left, right, tick, pause, hint, level, restart, quit, next, or help.")) }
    else if key == "n" and m.phase == "won" { start(m.seed + 1, if m.difficulty < 3 { m.difficulty + 1 } else { 3 }) }
    else if key == "n" { capped(noted(m, "n", "NOTICE: Next is earned by winning. Beat the ghost to the door first; restart retries this seed.")) }
    else if key == "x" and m.phase == "in_progress" {
        capped({ ..m, phase: "lost", hint: Bool.False, path: "${m.path}x",
            note: "QUIT: You forfeited the race. Restart retries one level easier (attempt and hint debt kept); Next stays locked." })
    }
    else if m.phase != "in_progress" {
        capped(noted(m, key, if m.phase == "won" { "NOTICE: Race already won. Next deals a harder seed; Restart replays this one." } else { "NOTICE: Race already lost. Restart retries one level easier; Next stays locked." }))
    }
    else if key == "v" and can_level(m) { restart_carry(m, m.seed, 1 + m.difficulty % 3) }
    else if key == "v" { capped(noted(m, "v", "NOTICE: Level locks after the first move or hint. Restart retries this seed at this level.")) }
    else if key == "h" { capped(buy_hint(m)) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(stride(m, key)) }
    else { m }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.beat > 0 and m.phase == "in_progress" and !m.paused, 300)

keys_found : Model -> U64
keys_found = |m| List.len(m.keys) - List.len(m.left)

## A win scores 1000 plus 10 for every step the ghost still had to go;
## otherwise each key found is worth 100. Every wall-bump costs 5, hint
## debt and 50 per restart come off too, win or lose, floored at 0.
points : Model -> U64
points = |m| {
    behind = List.len(m.route) - 1 - ghost_steps(m)
    base = if m.phase == "won" { 1000 + 10 * behind } else { 100 * keys_found(m) }
    cost = 5 * m.bumps + hint_debt(m) + 50 * m.resets
    if cost >= base { 0 } else { base - cost }
}

## S-F, both ends reachable: S is a clean win (no bumps, hints or
## restarts, 1000+ pts), a debt-heavy win can fall to F, and a loss is
## D with every key, E with some, F with none or on a quit.
grade : Model -> Str
grade = |m|
    if m.phase == "in_progress" { "-" }
    else if Str.contains(m.path, "x") { "F" }
    else if m.phase == "lost" {
        if List.is_empty(m.left) { "D" } else if keys_found(m) > 0 { "E" } else { "F" }
    }
    else if points(m) >= 1000 and m.bumps == 0 and m.hints == 0 and m.resets == 0 { "S" }
    else if points(m) >= 900 { "A" }
    else if points(m) >= 750 { "B" }
    else if points(m) >= 600 { "C" }
    else if points(m) >= 450 { "D" }
    else if points(m) >= 300 { "E" }
    else { "F" }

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

## The message line is the note the last command left, or a hint worked
## out from the state; either way a replay shows the same line. It never
## reports optimal steps or slack: that solver information is hint-only.
notice : Model -> Str
notice = |m|
    if m.note != "" { m.note }
    else if m.phase == "won" { "You beat the ghost to the door! Next deals a harder seed; Restart replays this one." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Restart retries one level easier (attempt and hint debt kept)." }
    else if m.phase == "lost" { "The ghost reached the door first. Restart retries one level easier (attempt and hint debt kept)." }
    else if m.beat == 0 { "Collect every key (k), then reach the door (D) before the ghost (G). First move starts the clock; hint buys one next step." }
    else if m.pos == door(m.difficulty) and !(List.is_empty(m.left)) { "The door is locked: ${List.len(m.left).to_str()} key(s) still out there." }
    else if ghost_beats(m) <= 10 { "Close race: the ghost is home in ${ghost_beats(m).to_str()} beats. No wrong turns!" }
    else if List.len(m.route) - 1 - ghost_steps(m) <= 5 { "The ghost is nearly home — hurry!" }
    else if List.is_empty(m.left) { "Door open! Get to E." }
    else if keys_found(m) > 0 { "Key found: ${keys_found(m).to_str()} of ${List.len(m.keys).to_str()}. Keep racing the ghost." }
    else { "Keys open the door. The ghost never takes a wrong turn." }

## Declared controls, verbatim for the default-controls deck: every label
## is a command update accepts exactly as typed, in the phase shown.
## Level only before play, tick only once racing, hint only while one
## remains and none is showing, next only after a win.
buttons : Model -> Str
buttons = |m|
    if m.phase == "won" { "Buttons: [next] [restart] [help]" }
    else if m.phase == "lost" { "Buttons: [restart] [help]" }
    else if m.paused { "Buttons: [resume] [restart] [help]" }
    else {
        hint_btn = if m.hints < hint_limit and !m.hint { " [hint]" } else { "" }
        level_btn = if can_level(m) { " [level]" } else { "" }
        tick_btn = if m.beat > 0 { " [tick]" } else { "" }
        "Buttons: [up] [down] [left] [right]${tick_btn}${hint_btn}${level_btn} [restart] [quit] [help]"
    }

view : Model -> Str
view = |m| {
    gb = ghost_beats(m)
    banner = if m.phase == "won" { "*** YOU WIN — Grade ${grade(m)} — ${points(m).to_str()} pts ***" }
        else if m.phase == "lost" { "*** GAME OVER — Grade ${grade(m)} — ${points(m).to_str()} pts ***" }
        else if m.paused { "*** PAUSED — press [p]/resume to continue ***" }
        else { "Keys ${keys_found(m).to_str()} of ${List.len(m.keys).to_str()}  Ghost home in ${gb.to_str()} beats" }
    hint_line = if m.hint and m.phase == "in_progress" { "\nHint: head ${hint_step(m)} (one bought step; clears on your next move or beat)" } else { "" }
    hint_status = if m.hints >= hint_limit { "hints exhausted" } else { "next hint -${hint_cost(m).to_str()} pts" }
    status = "Score ${points(m).to_str()} pts  Bumps ${m.bumps.to_str()}  Hints ${m.hints.to_str()}/${hint_limit.to_str()} (${hint_status})  Hint debt ${hint_debt(m).to_str()}  Attempt ${(m.resets + 1).to_str()}"
    lines = [
        "MAZE RACE  ${level(m)}  Seed ${m.seed.to_str()}  ${points(m).to_str()} pts",
        "GOAL: collect every key (k), then stand on the door (D, then E) before the ghost (G) gets there.",
        "DANGER: the ghost walks the shortest route and never takes a wrong turn; every move, bump and beat brings it home.",
        board(m),
        banner,
        status,
        "${notice(m)}${hint_line}",
        buttons(m),
        "Commands: up/down/left/right (WASD/arrows) move - tick waits - p/pause pauses - hint buys one step - level before play - restart new attempt - quit forfeits - next after a win - help",
    ]
    Str.join_with(lines, "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = points(m).to_str()
    ar_debt = hint_debt(m)
    ar_elig_json = if m.hints == 0 and ar_debt == 0 { "true" } else { "false" }
    ar_summary = "Maze Race ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"maze-race\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"ticks\":${m.beat.to_str()},\"bumps\":${m.bumps.to_str()},\"hints\":${m.hints.to_str()},\"debt\":${ar_debt.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"keys\":${keys_found(m).to_str()},\"beats\":${m.beat.to_str()},\"bumps\":${m.bumps.to_str()},\"hints\":${m.hints.to_str()},\"resets\":${m.resets.to_str()},\"debt\":${ar_debt.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input as one canonical key, so restore rebuilds the maze, both racers,
# the attempt count and the hint debt. The format is unchanged: legacy
# tapes (moves, beats and h hint toggles) restore as the same race, with
# each legacy h now read as one bought hint (a second h while one shows
# is the free re-ask). Additive codes: r per restart and ! per carried
# hint at the head of the tape, x quit, g help, q unknown, and v/n for a
# blocked level/next, so refused inputs replay as the same refusal and a
# forged tape padded with unreachable codes fails the replay check.
snapshot : Model -> Str
snapshot = |m| {
    base = Tape.write("MR1", m.seed, m.difficulty, m.path)
    if m.paused { "${base}|paused" } else { base }
}

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    base = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    match Tape.replay(base, "MR1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) {
        Ok(replayed) => if was_paused and replayed.phase == "in_progress" { { ..replayed, paused: Bool.True } } else { replayed }
        Err(_) => init(0)
    }
}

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
## Restart after a win is a new attempt on the same seed and level, and a
## move after the win is a loud refusal, not silence.
expect {
    won = play(init(0), route_zero)
    again = update(won, 1, "reset")
    refused = update(won, 1, "d")
    again.seed == 0 and again.difficulty == 2 and again.resets == 1 and again.path == "r" and again.phase == "in_progress"
    and refused.pos == won.pos and refused.beat == won.beat and Str.contains(refused.note, "already won")
    and restore(snapshot(again)) == again and restore(snapshot(refused)) == refused
}
expect init(95) == init(5) and restore(snapshot(play(init(5), "vd."))) == play(init(5), "vd.")
## A trailing q is the unknown-command code and replays as that refusal;
## a trailing z is unreachable on any tape and falls back to seed 0.
expect {
    m = play(init(0), "d.")
    restore("${snapshot(m)}q") == update(m, 1, "frobnicate") and restore("${snapshot(m)}z") == init(0)
}
expect restore("MR1104") == init(0) and restore("MR1002") == init(0) and restore("MR1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(wants(play(init(0), "d")), "time.tick:300")
## Aliases canonicalise to the existing tape tokens, so the tape is unchanged.
expect update(init(0), 1, "Up") == update(init(0), 1, "w") and update(init(0), 1, "ArrowRight") == update(init(0), 1, "d") and update(init(0), 1, "D") == update(init(0), 1, "d") and update(init(0), 1, "→").path == "d" and update(init(0), 1, "←").path == "a"
expect update(init(0), 1, "Level") == play(init(0), "v") and update(init(0), 1, "Hint").hint
## Play to completion, then Next: earned by the win, seed + 1 and one
## level harder, fresh race with debt and attempts cleared.
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "Next")
    won.phase == "won" and grade(won) == "S" and Str.contains(view(won), "YOU WIN — Grade S")
    and nxt == start(1, 3) and nxt.phase == "in_progress"
    and Str.contains(view(won), "Buttons: [next] [restart] [help]") and !(Str.contains(view(won), "[up]"))
}
## Restart keeps the seed (mid-race on Hard too) as a counted attempt;
## Next before a win is locked, so seeds cannot be shopped.
expect {
    again = update(play(start(5, 3), "d"), 1, "Restart")
    again.seed == 5 and again.difficulty == 3 and again.resets == 1 and again.path == "r" and restore(snapshot(again)) == again
    and Str.contains(update(start(5, 3), 1, "next").note, "earned by winning")
    and update(start(89, 1), 1, "n").seed == 89
}
## A hint is one bought step on the tape: it restores, does not start
## the clock, locks the level picker, and clears on the next move.
expect {
    hinted = play(init(0), "h")
    hinted.hint and hinted.hints == 1 and hint_debt(hinted) == 50 and hinted.beat == 0
    and play(hinted, "....").beat == 0 and play(hinted, "v").difficulty == 2
    and Str.contains(view(hinted), "Hint: head East (D)") and !(play(init(0), "hd").hint)
    and restore(snapshot(play(init(0), "hd."))) == play(init(0), "hd.")
}
## Live race maths: optimal steps never beat the ghost's own route length,
## and the winning tape finishes with one beat to spare.
expect your_steps(init(0)) <= 88 and ghost_beats(init(0)) == 176 and your_steps(play(init(0), route_zero)) == 0 and ghost_beats(play(init(0), route_zero)) == 1
## Verbatim state-aware buttons, GOAL/DANGER lines, and no oracle leak:
## no optimal steps or slack in the live view, level only before play,
## tick only once racing, next only after a win.
expect Str.contains(view(init(0)), "Buttons: [up] [down] [left] [right] [hint] [level] [restart] [quit] [help]")
    and Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:")
    and !(Str.contains(view(init(0)), "Slack")) and !(Str.contains(view(init(0)), "optimal"))
    and Str.contains(view(play(init(0), "d")), "Buttons: [up] [down] [left] [right] [tick] [hint] [restart] [quit] [help]")
    and !(Str.contains(view(play(init(0), "d")), "[level]")) and !(Str.contains(view(init(0)), "[next]"))
expect Str.contains(notice(play(init(0), "d${dots(170)}")), "Close race")
expect {
    m0 = init(0)
    locked = { ..m0, pos: door(2), beat: 10 }
    found = { ..m0, left: [29], beat: 10 }
    Str.contains(notice(locked), "door is locked") and Str.contains(notice(found), "Key found")
}

## Lose to completion by waiting: GAME OVER banner, grade F, no Next
## button, Next refused, and Restart eases one level as attempt two.
expect {
    lost = play(init(0), "d${dots(175)}")
    again = update(lost, 1, "restart")
    lost.phase == "lost" and grade(lost) == "F" and Str.contains(view(lost), "GAME OVER — Grade F")
    and Str.contains(view(lost), "Buttons: [restart] [help]") and !(Str.contains(view(lost), "[next]"))
    and Str.contains(update(lost, 1, "next").note, "earned by winning")
    and again.difficulty == 1 and again.seed == 0 and again.resets == 1 and restore(snapshot(again)) == again
}
## Quit forfeits with grade F and cannot shed debt or attempts: hint,
## quit, restart keeps both, eases the level, and replays from snapshot.
expect {
    quit = update(play(init(0), "hd"), 1, "quit")
    again = update(quit, 1, "restart")
    quit.phase == "lost" and grade(quit) == "F" and Str.contains(quit.note, "QUIT")
    and again.difficulty == 1 and again.hints == 1 and again.resets == 1 and again.path == "r!"
    and hint_debt(again) == 50 and restore(snapshot(quit)) == quit and restore(snapshot(again)) == again
}
## Hint debt escalates 50/100/150, caps at three per seed, and survives
## restart and snapshot: a hinted, restarted win pays both charges.
expect {
    one = play(init(0), "h")
    two = play(one, "dh")
    three = play(two, ".h")
    refused = play(three, ".h")
    Str.contains(one.note, "-50 pts") and Str.contains(two.note, "-100 pts") and Str.contains(three.note, "-150 pts")
    and three.hints == 3 and hint_debt(three) == 300 and refused.hints == 3 and Str.contains(refused.note, "No hints left")
    and !(Str.contains(view(refused), "[hint]"))
}
expect {
    again = update(play(init(0), "hd"), 1, "restart")
    won = play(again, route_zero)
    again.path == "r!" and won.phase == "won" and points(won) == 910 and grade(won) == "A"
    and restore(snapshot(won)) == won
}
## Junk and extra-argument input are loud and change no race state.
expect {
    m = play(init(0), "d.")
    junk = update(m, 1, "up extra")
    junk2 = update(m, 1, "hint now")
    Str.contains(junk.note, "ERROR") and Str.contains(junk2.note, "ERROR")
    and junk.pos == m.pos and junk.beat == m.beat and junk.bumps == m.bumps and points(junk) == points(m)
    and junk.path == "${m.path}q" and restore(snapshot(junk)) == junk
    and Str.contains(update(m, 1, "").note, "ERROR") and Str.contains(update(init(0), 1, "tick").note, "clock has not started")
}
## Help is a live verbatim command in every phase and replays.
expect {
    helped = update(init(0), 1, "help")
    Str.contains(helped.note, "GOAL:") and helped.path == "g" and restore(snapshot(helped)) == helped
    and Str.contains(view(play(init(0), route_zero)), "[help]")
}
## Legacy tapes still restore: MR1 + seed 0 + Normal, with h read as one
## bought hint and a second h as the free re-ask; forged debt codes and
## a 91st restart are unreachable and fall back to seed 0.
expect {
    legacy = restore("MR1102hh")
    many_resets = Str.join_with(List.repeat("r", 91), "")
    legacy.hint and legacy.hints == 1 and hint_debt(legacy) == 50 and legacy.pos == 0
    and restore("MR1102hd.").beat == 2 and !(restore("MR1102hd.").hint)
    and restore("MR1102!!!!") == init(0) and restore("MR1102r!!!!") == init(0)
    and restore("MR1102${many_resets}") == init(0)
}
## Grades S-F are all reachable, on wins and on losses.
expect {
    won = play(init(0), route_zero)
    m0 = init(0)
    grade(won) == "S" and grade({ ..won, resets: 1 }) == "A" and grade({ ..won, resets: 4 }) == "B"
    and grade({ ..won, resets: 7 }) == "C" and grade({ ..won, resets: 10 }) == "D"
    and grade({ ..won, resets: 13 }) == "E" and grade({ ..won, resets: 20 }) == "F"
    and grade({ ..m0, phase: "lost", left: [] }) == "D"
    and grade({ ..m0, phase: "lost", left: [29] }) == "E"
    and grade({ ..m0, phase: "lost" }) == "F"
}
## Level carries the attempt count, and a win at Hard holds Hard on Next
## (seed wraps) instead of escalating past the top.
expect {
    again = update(play(init(0), "d"), 1, "restart")
    levelled = update(again, 1, "level")
    levelled.difficulty == 3 and levelled.resets == 1 and levelled.path == "r" and restore(snapshot(levelled)) == levelled
    and update({ ..play(start(89, 3), "d"), phase: "won" }, 1, "next") == start(0, 3)
}

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    started = update(init(0), 1, "d")
    paused = update(started, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":300,\"now\":300}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":300,\"now\":600}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.beat == paused.beat
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and restore(snapshot(paused)).beat == paused.beat
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.beat == resumed.beat + 1
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:300 in wants without crashing,
# and records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:300\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = { ..init(1), difficulty: 1 }
    m_norm = { ..init(1), difficulty: 2 }
    m_hard = { ..init(1), difficulty: 3 }
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records(play(init(0), "h"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"maze-race\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
