import lib.RocCap
import replay.Overlay
import graph.Graph
import kit.Tape
import rng.Rng
import lib.RocList
import json.JsonText
import kit.Record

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
    attempts : List(Overlay.Attempt), inspect : Str, paused : Bool,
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

total : List(U64) -> U64
total = |xs| List.fold(xs, 0, |acc, x| acc + x)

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
    built = List.fold(RocList.indices(cave_length + screen), { rng: seed + 1, top: 1, tops: [] }, |acc, col| {
        drift = if col % 2 == 0 and col >= 8 {
            pick = Rng.park_miller_sample(acc.rng, 3)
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
        attempts: [], inspect: "", paused: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- replay overlay & graph export ---------------------------------------------

trace_attempt : U64, U64, Str, U64 -> Overlay.Attempt
trace_attempt = |seed, difficulty, path, attempt_num| {
    s0 = start(seed, difficulty)
    f0 : Overlay.Frame
    f0 = { tick: 0, x: 0, y: U64.to_i64_wrap(s0.y), state: "launch" }
    done = List.fold(Str.to_utf8(path), { sim: s0, frames: [f0] }, |acc, b| {
        if acc.sim.phase != "in_progress" {
            acc
        } else if b == 46 {
            next = capped(tick(acc.sim))
            st = if next.phase == "won" { "cleared" }
                else if next.phase == "lost" { "crash" }
                else if next.engine { "climb" }
                else { "fall" }
            fr : Overlay.Frame
            fr = { tick: next.dist, x: U64.to_i64_wrap(next.dist), y: U64.to_i64_wrap(next.y), state: st }
            { sim: next, frames: List.append(acc.frames, fr) }
        } else if b == 120 {
            next = capped({ ..acc.sim, engine: !acc.sim.engine, path: "${acc.sim.path}x" })
            st = if next.engine { "engine_on" } else { "engine_off" }
            fr : Overlay.Frame
            fr = { tick: next.dist, x: U64.to_i64_wrap(next.dist), y: U64.to_i64_wrap(next.y), state: st }
            { sim: next, frames: List.append(acc.frames, fr) }
        } else {
            acc
        }
    })
    end = done.sim
    outcome : Overlay.Outcome
    outcome =
        if end.phase == "won" {
            Cleared
        } else {
            cause =
                if Str.count_utf8_bytes(path) >= max_path { "move_cap" }
                else if end.phase == "lost" { "rock_collision" }
                else { "in_progress" }
            Failed({
                tick: end.dist,
                x: U64.to_i64_wrap(end.dist),
                y: U64.to_i64_wrap(end.y),
                cause: cause,
            })
        }
    {
        attempt_id: "cave-copter-s${(seed % seed_count).to_str()}-a${attempt_num.to_str()}",
        player_id: "p1",
        label: "Flight #${attempt_num.to_str()}",
        seed: seed % seed_count,
        frames: done.frames,
        outcome: outcome,
    }
}

build_timeline : Model -> Overlay.Timeline
build_timeline = |m| {
    base = List.fold(m.attempts, Overlay.empty, |tl, att| Overlay.add_attempt(tl, att))
    if m.path != "" or List.is_empty(m.attempts) {
        Overlay.add_attempt(base, trace_attempt(m.seed, m.difficulty, m.path, List.len(m.attempts) + 1))
    } else {
        base
    }
}

replay_trace_json : Model -> Str
replay_trace_json = |m| Overlay.encode_json(build_timeline(m))

graph_records_json : Model -> Str
graph_records_json = |m| {
    trace = replay_trace_json(m)
    ops : List(Graph.Operation)
    ops = [
        Document("cave-copter:replay:seed${m.seed.to_str()}", trace),
        TextProperty("$0", "schema", "id.replay-overlay/v1"),
        TextProperty("$0", "app_id", "cave-copter"),
        TextProperty("$0", "phase", m.phase),
        IntProperty("$0", "seed", U64.to_i64_wrap(m.seed)),
        IntProperty("$0", "difficulty", U64.to_i64_wrap(m.difficulty)),
        IntProperty("$0", "distance", U64.to_i64_wrap(m.dist)),
        Link("$0", "produced_by", "cave-copter", "flight-trace", Bool.False),
    ]
    match Graph.plan(ops) {
        Ok(json) => json
        Err(_) => "{\"operations\":[]}"
    }
}

retry_run : Model -> Model
retry_run = |m| {
    next_attempts =
        if m.path == "" {
            m.attempts
        } else {
            tl = List.fold(m.attempts, Overlay.empty, |acc, att| Overlay.add_attempt(acc, att))
            updated = Overlay.add_attempt(tl, trace_attempt(m.seed, m.difficulty, m.path, List.len(m.attempts) + 1))
            updated.attempts
        }
    fresh = start(m.seed, m.difficulty)
    { ..fresh, attempts: next_attempts, inspect: "" }
}

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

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
capped = |m| Tape.capped(m, max_path)

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { { ..start(m.seed, m.difficulty), attempts: m.attempts } }
    else if key == "next" and m.phase == "won" { { ..start(m.seed + 1, m.difficulty), attempts: m.attempts } }
    else if key == "retry" { retry_run(m) }
    else if key == "trace" { { ..m, inspect: if m.inspect == "trace" { "" } else { "trace" } } }
    else if key == "graph" { { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } } }
    else if key == "help" or key == "?" { { ..m, inspect: if m.inspect == "help" { "" } else { "help" } } }
    else if m.phase != "in_progress" { m }
    else if key == "pause" { { ..m, paused: Bool.True, inspect: "" } }
    else if key == "resume" { { ..m, paused: Bool.False, inspect: "" } }
    else if key == "p" or key == "P" { { ..m, paused: !m.paused, inspect: "" } }
    else if m.paused { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { { ..capped(tick(m)), inspect: "" } } }
    else if key == "v" and m.path == "" { { ..start(m.seed, 1 + m.difficulty % 3), attempts: m.attempts, inspect: "" } }
    # Momentary inputs record the same toggle byte as the keyboard whenever
    # they change state. Existing saves and older replay readers stay valid.
    else if key == "x" or key == "w" or key == "up" or key == "space" or (key == "thrust-on" and !m.engine) or (key == "thrust-off" and m.engine) {
        { ..capped({ ..m, engine: !m.engine, path: "${m.path}x" }), inspect: "" }
    }
    else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 250)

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
board = |m| Str.join_with(List.map(RocList.indices(cave_rows), |row| Str.join_with(List.map(RocList.indices(screen), |col| square(m, row, col)), "")), "\n")

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "Out of the cave! Use Next cave or Reset." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "Out of moves. Use Retry or Reset." }
    else if m.phase == "lost" { "Crashed into the rock. Use Retry or Reset." }
    else if m.paused { "PAUSED — P/pause resume, Retry/Reset restart." }
    else if m.path == "" { "Toggle engine to climb or glide. Fly 240 columns." }
    else if copter_row(m) <= wall_top(m, m.dist + copter_col) + 1 { "ROCK ABOVE! Cut the engine." }
    else if copter_row(m) + 1 >= wall_bottom(m, m.dist + copter_col) { "ROCK BELOW! Start the engine." }
    else if m.engine { "Engine on: climbing." }
    else { "Engine off: falling." }

view : Model -> Str
view = |m| {
    if m.inspect == "trace" {
        replay_trace_json(m)
    } else if m.inspect == "graph" {
        graph_records_json(m)
    } else if m.inspect == "help" {
        "CAVE COPTER  HELP\nControls: Thrust (X/W/Up/Space) toggles engine climb.\nP/pause freezes flight. V cycles level before launch.\nRetry saves flight trace ghost; Reset restarts this cave.\nSend ? or help again, or take any action, to resume view."
    } else {
        engine = if m.engine { "on" } else { "off" }
        paused_tag = if m.paused { "  PAUSED" } else { "" }
        status = "Distance ${m.dist.to_str()} of ${cave_length.to_str()}  Gap ${gap(m.difficulty, m.dist + copter_col).to_str()}  Engine ${engine}"
        controls =
            if m.path == "" and m.phase == "in_progress" {
                "Controls: Thrust (X/Space) engine  V level  P pause  ? help"
            } else {
                "Controls: Thrust (X/Space) engine  P pause  ? help  retry/reset"
            }
        hint =
            if m.phase == "won" { "[Next cave] [Retry] [Reset] [Help]" }
            else if m.phase == "lost" { "[Retry] [Reset] [Help]" }
            else if m.paused { "[P resume] [Retry] [Reset] [Help]" }
            else if m.path == "" { "[X engine] [V level] [P pause] [Help] [Retry] [Reset]" }
            else { "[X engine] [P pause] [Help] [Retry] [Reset]" }
        "CAVE COPTER  ${level(m)}  ${points(m).to_str()} pts${paused_tag}\n${board(m)}\n${status}\n${notice(m)}\n${controls}\n${hint}"
    }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    paused_json = if m.paused { "true" } else { "false" }
    summary = "Cave Copter ${m.phase} on ${level(m)}, ${pts} points"
    result = "{\"app_id\":\"cave-copter\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"paused\":${paused_json},\"score\":${pts},\"p1\":${pts},\"distance\":${m.dist.to_str()},\"replay_trace\":${replay_trace_json(m)},\"graph_records\":${graph_records_json(m)},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the cave and the flight. A trailing 'P' marks
# an in-progress paused flight.
snapshot : Model -> Str
snapshot = |m| {
    base = Tape.write("CC1", m.seed, m.difficulty, m.path)
    if m.paused { "${base}P" } else { base }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    is_paused = size >= 7 and (List.get(bytes, size - 1) ?? 0) == 80
    body = if is_paused {
        match Str.from_utf8(List.drop_last(bytes, 1)) {
            Ok(s) => s
            Err(_) => ""
        }
    } else {
        text
    }
    base = Tape.replay(body, "CC1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, |m| Tape.write("CC1", m.seed, m.difficulty, m.path)) ?? init(0)
    resumed = if is_paused and base.phase == "in_progress" { { ..base, paused: Bool.True } } else { base }
    if snapshot(resumed) == text { resumed } else { init(0) }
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

## Replay overlay trace schema, death marker, retry ghosts, and ID-graph export.
expect {
    wreck = play(init(0), "xx${dots(20)}")
    after_retry = update(wreck, 1, "retry")
    won = play(after_retry, route_zero)
    trace = replay_trace_json(won)
    gview = view(update(won, 1, "graph"))
    rec = records(won)
    List.len(won.attempts) == 1 and
        Str.contains(trace, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(trace, "\"cause\":\"rock_collision\"") and
        Str.contains(trace, "\"x\":6,\"y\":37") and
        Str.contains(trace, "\"outcome\":{\"kind\":\"cleared\"}") and
        Str.contains(view(update(won, 1, "trace")), "\"attempts\":[") and
        Str.contains(gview, "cave-copter:replay:seed0") and
        Str.contains(rec, "\"replay_trace\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "\"graph_records\":{\"operations\":[")
}
expect JsonText.quote("a\"b\\c\nd") == "\"a\\\"b\\\\c\\nd\""

# Lane RL: reset keeps the chosen level, next deals a new cave after a win,
# rock warnings and button row are shown.
expect {
    hard = play(init(0), "v")
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    update(hard, 1, "reset").difficulty == 3 and
        nxt.seed == 1 and nxt.phase == "in_progress" and nxt.difficulty == won.difficulty and
        Str.contains(view(won), "[Next cave]") and Str.contains(view(init(0)), "[X engine]")
}

# Oracle: pause freezes ticks and engine toggles, drops time.tick subscription,
# resumes cleanly, round-trips paused snapshots, and rejects double-P.
expect {
    flying = play(init(0), "x.")
    paused = update(flying, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    won = play(init(0), route_zero)
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
        and update(paused, 1, "x") == paused
        and !Str.contains(wants(paused), "time.tick")
        and Str.contains(wants(flying), "time.tick:250")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[P resume]")
        and Str.contains(records(paused), "\"paused\":true")
        and restore(snapshot(paused)) == paused
        and restore("${snapshot(paused)}P") == init(0)
        and update(paused, 1, "reset") == init(0)
        and update(won, 1, "pause") == won
}

# Oracle: help toggles inspect panel without mutating flight state, clears on
# next action, and view uses clean Controls: legend without raw key tutorial prose.
expect {
    flying = play(init(0), "x.")
    helped = update(flying, 1, "help")
    closed = update(helped, 1, "?")
    acted = update(helped, 1, "tick")
    helped.inspect == "help"
        and helped.dist == flying.dist
        and helped.engine == flying.engine
        and closed == flying
        and acted.inspect == ""
        and acted.dist == flying.dist + 1
        and Str.contains(view(helped), "CAVE COPTER  HELP")
        and Str.contains(view(init(0)), "Controls: Thrust (X/Space) engine")
        and !Str.contains(view(init(0)), "X starts the engine")
}
