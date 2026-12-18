import lib.RocCap

# Cave Copter: keep a one-button copter clear of a narrowing seeded cave.
#
# The cave is 12 rows tall. Each column of it has a ceiling (every row at or
# above `wall_top`) and a floor (every row at or below the ceiling plus the
# gap plus one). The ceiling drifts by at most one row every second column,
# from a Park-Miller stream seeded by the run, so the whole cave is a pure
# function of the seed, the level and the distance. The gap starts at 8 rows
# and closes by one every 50 columns, down to 5 on Easy, 4 on Normal and 3 on
# Hard.
#
# Height is kept in quarter rows. Every beat the copter moves one column and
# its climb speed changes by one quarter row: up while the engine runs, down
# while it is off, never faster than 3 either way. X toggles the engine, the
# terminal's stand-in for holding a button. Touching rock ends the flight.
# Fly 240 columns to win.
Model : {
    seed : U64, difficulty : U64, tops : List(U64), dist : U64,
    y : U64, vel : U64, engine : Bool, phase : Str, path : Str,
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

cave_rows : U64
cave_rows = 12

## Quarter rows per row.
sub : U64
sub = 4

cave_length : U64
cave_length = 240

screen : U64
screen = 24

copter_col : U64
copter_col = 3

## Climb speed is stored as `vel`, with 3 meaning level flight.
level_vel : U64
level_vel = 3

start_y : U64
start_y = 22

max_path : U64
max_path = 600

seed_count : U64
seed_count = 90

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

total : List(U64) -> U64
total = |xs| List.fold(xs, 0, |acc, x| acc + x)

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

narrowest : U64 -> U64
narrowest = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 4 } else { 3 }

## Open rows between ceiling and floor at a column.
gap : U64, U64 -> U64
gap = |difficulty, col| {
    steps = col / 50
    shrunk = if steps >= 5 { 3 } else { 8 - steps }
    least = narrowest(difficulty)
    if shrunk < least { least } else { shrunk }
}

cave : U64, U64 -> List(U64)
cave = |seed, difficulty| {
    built = List.fold(indices(cave_length + screen), { rng: seed + 1, top: 1, tops: [] }, |acc, col| {
        drift = if col % 2 == 0 and col >= 8 {
            pick = sample(acc.rng, 3)
            raised = if acc.top + pick.index == 0 { 0 } else { acc.top + pick.index - 1 }
            { rng: pick.rng, top: raised }
        } else { { rng: acc.rng, top: acc.top } }
        highest = 10 - gap(difficulty, col)
        top = if drift.top > highest { highest } else { drift.top }
        { rng: drift.rng, top, tops: List.append(acc.tops, top) }
    })
    built.tops
}

wall_top : Model, U64 -> U64
wall_top = |m, col| List.get(m.tops, col) ?? 0

wall_bottom : Model, U64 -> U64
wall_bottom = |m, col| wall_top(m, col) + gap(m.difficulty, col) + 1

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    {
        seed: s, difficulty, tops: cave(s, difficulty), dist: 0,
        y: start_y, vel: level_vel, engine: Bool.False, phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

tick : Model -> Model
tick = |m| {
    dist = m.dist + 1
    vel = if m.engine { if m.vel == 0 { 0 } else { m.vel - 1 } } else if m.vel >= 6 { 6 } else { m.vel + 1 }
    moved = { ..m, dist, vel, path: "${m.path}." }
    if m.y + vel < level_vel {
        { ..moved, y: 0, phase: "lost" }
    } else {
        y = m.y + vel - level_vel
        row = y / sub
        col = dist + copter_col
        if row <= wall_top(m, col) or row >= wall_bottom(m, col) {
            { ..moved, y, phase: "lost" }
        } else if dist >= cave_length {
            { ..moved, y, phase: "won" }
        } else {
            { ..moved, y }
        }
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
    # Momentary inputs record the same toggle byte as the keyboard whenever
    # they change state. Existing saves and older replay readers stay valid.
    else if key == "x" or (key == "thrust-on" and !m.engine) or (key == "thrust-off" and m.engine) {
        capped({ ..m, engine: !m.engine, path: "${m.path}x" })
    }
    else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 250)

points : Model -> U64
points = |m| if m.phase == "won" { m.dist * 10 + 500 } else { m.dist * 10 }

## ---- view ----------------------------------------------------------------------

copter_row : Model -> U64
copter_row = |m| {
    row = m.y / sub
    if row >= cave_rows { cave_rows - 1 } else { row }
}

square : Model, U64, U64 -> Str
square = |m, row, col| {
    at = m.dist + col
    if col == copter_col and row == copter_row(m) {
        if m.phase == "lost" { "*" } else { "H" }
    } else if row <= wall_top(m, at) or row >= wall_bottom(m, at) {
        "#"
    } else { "." }
}

board : Model -> Str
board = |m| Str.join_with(List.map(indices(cave_rows), |row| Str.join_with(List.map(indices(screen), |col| square(m, row, col)), "")), "\n")

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "Out of the cave! Reset to fly again." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Reset to retry." }
    else if m.phase == "lost" { "Crashed into the rock. Reset to retry." }
    else if m.path == "" { "X starts the engine and X again cuts it. Fly 240 columns." }
    else if m.engine { "Engine on: climbing." }
    else { "Engine off: falling." }

view : Model -> Str
view = |m| {
    engine = if m.engine { "on" } else { "off" }
    status = "Distance ${m.dist.to_str()} of ${cave_length.to_str()}  Gap ${gap(m.difficulty, m.dist + copter_col).to_str()}  Engine ${engine}"
    hint = if m.path == "" { "X engine  V level before play" } else { "X engine" }
    "CAVE COPTER  ${level(m)}  ${points(m).to_str()} pts\n${board(m)}\n${status}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"cave-copter\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Cave Copter ${m.phase} on ${level(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"distance\":${m.dist.to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| if b == 46 { update(state, 1, "tick") } else { update(state, 1, as_text([b])) })

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the cave and the flight.
snapshot : Model -> Str
snapshot = |m| "CC1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("CC1") {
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

## Seed 0 on Normal: a full flight.
route_zero : Str
route_zero = "xx....x.............x................x.............x.............x............x..........x..........x......x.........x............x.......x.......x.......x..........x.........x.........x.........x.........x................x.........x......x.......x.......x.........."

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.dist == 240 and points(out) == 2900 and restore(snapshot(out)) == out
}
expect List.len(init(0).tops) == 264 and total(init(0).tops) == 652 and total(init(5).tops) == 744
expect List.take_first(init(0).tops, 20) == [1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 1, 1, 2, 2, 1, 1, 0, 0, 0, 0]
expect gap(2, 0) == 8 and gap(2, 120) == 6 and gap(1, 230) == 5 and gap(2, 230) == 4 and gap(3, 263) == 3
expect Str.contains(view(init(0)), "########################\n########..######........\n............##..........\n........................\n........................\n...H....................")
expect play(init(0), "....").dist == 0 and play(init(0), "....").path == ""
expect {
    climb = play(init(0), "x${dots(5)}")
    climb.y == 10 and climb.vel == 0 and climb.dist == 5 and climb.phase == "in_progress"
}
expect {
    fall = play(init(0), "xx${dots(5)}")
    fall.y == 34 and fall.vel == 6 and fall.phase == "in_progress"
}
expect play(init(0), "x${dots(12)}").phase == "lost" and play(init(0), "x${dots(12)}").dist == 7
expect {
    wreck = play(init(0), "xx${dots(20)}")
    wreck.phase == "lost" and wreck.dist == 6 and wreck.y == 37 and Str.contains(view(wreck), "..#*......##############")
}
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "xv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "x."))}q") == init(0)
expect restore("CC1104") == init(0) and restore("CC1002") == init(0) and restore("CC1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")
expect Str.contains(wants(play(init(0), "x")), "time.tick:250") and !Str.contains(wants(init(0)), "time.tick")


expect {
    m = init(0)
    pressed = update(m, 1, "thrust-on")
    held = update(pressed, 1, "thrust-on")
    moved = update(held, 1, "tick")
    released = update(moved, 1, "thrust-off")
    update(m, 1, "thrust-off") == m and held == pressed and !released.engine and
        update(released, 1, "thrust-off") == released and
        snapshot(released) == snapshot(play(m, "x.x")) and restore(snapshot(released)) == released
}
