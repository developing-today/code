import lib.RocCap
import replay.Overlay
import graph.Graph
import lib.RocText
import json.JsonText
import midway.Record
import midway.Tape

# Three ghost racers run the same six sectors. Every intermediate
# cell counts even at boost speed. Cars can pass through each other.
Pilot : { lane : U64, row : U64, gates : U64, hits : U64, power : U64 }

Model : {
    seed : U64, difficulty : U64, driver : Pilot, amber : Pilot, blue : Pilot,
    turns : U64, phase : Str, path : Str,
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

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| {
    ms = if m.difficulty == 1 { 720 } else if m.difficulty == 3 { 420 } else { 540 }
    RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress" and !m.paused, ms)
}

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## Word/button aliases canonicalise to the tape keys, so the declared
## [Go] [Brake] [Boost] [Shift L/R] buttons and arrow keys actually drive.
alias : Str -> Str
alias = |key|
    if key == "go" or key == "up" { "w" }
    else if key == "brake" or key == "down" { "s" }
    else if key == "boost" { "x" }
    else if key == "shift l" or key == "left" { "q" }
    else if key == "shift r" or key == "right" { "e" }
    else if key == "steer l" { "a" }
    else if key == "steer r" { "d" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = alias(raw)
    if key == "reset" { { ..init(m.seed), difficulty: m.difficulty } }
    else if key == "next" and m.phase != "in_progress" {
        { ..init(m.seed + 1), difficulty: m.difficulty, attempts: m.attempts }
    }
    else if key == "retry" { retry_run(m) }
    else if key == "trace" { { ..m, inspect: if m.inspect == "trace" { "" } else { "trace" } } }
    else if key == "graph" { { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } } }
    else if key == "help" or key == "?" { { ..m, inspect: if m.inspect == "help" { "" } else { "help" } } }
    else if m.phase != "in_progress" { m }
    else if key == "pause" { { ..m, paused: Bool.True, inspect: "" } }
    else if key == "resume" { { ..m, paused: Bool.False, inspect: "" } }
    else if key == "p" or key == "P" { { ..m, paused: !m.paused, inspect: "" } }
    else if m.paused { m }
    else if m.turns > 0 and RocCap.is_beat(key) { { ..step(m, "w"), inspect: "" } }
    else if key == "v" and m.path == "" {
        { ..m, difficulty: 1 + m.difficulty % 3, inspect: "" }
    }
    else { { ..step(m, key), inspect: "" } }
}

pilot_frame : U64, Pilot, Str -> Overlay.Frame
pilot_frame = |turn, p, state| {
    tick: turn,
    x: U64.to_i64_wrap(p.lane),
    y: U64.to_i64_wrap(p.row),
    state: state,
}

trace_race : U64, U64, Str, U64 -> { driver : Overlay.Attempt, amber : Overlay.Attempt, blue : Overlay.Attempt }
trace_race = |seed, difficulty, path, attempt_num| {
    s0 = { ..init(seed), difficulty: difficulty }
    acc0 = {
        sim: s0,
        d_frames: [pilot_frame(0, s0.driver, "launch")],
        a_frames: [pilot_frame(0, s0.amber, "launch")],
        b_frames: [pilot_frame(0, s0.blue, "launch")],
    }
    done = List.fold(Str.to_utf8(path), acc0, |acc, b| {
        if acc.sim.phase != "in_progress" {
            acc
        } else {
            key = RocText.text_of([b])
            next = step(acc.sim, key)
            if next.turns == acc.sim.turns {
                acc
            } else {
                d_state = if next.driver.hits > acc.sim.driver.hits { "hit" }
                    else if next.phase == "won" { "cleared" }
                    else if key == "x" { "boost" }
                    else if key == "s" { "brake" }
                    else { "cruise" }
                a_state = if next.amber.row >= 48 { "cleared" } else { "rival" }
                b_state = if next.blue.row >= 48 { "cleared" } else { "rival" }
                {
                    sim: next,
                    d_frames: List.append(acc.d_frames, pilot_frame(next.turns, next.driver, d_state)),
                    a_frames: List.append(acc.a_frames, pilot_frame(next.turns, next.amber, a_state)),
                    b_frames: List.append(acc.b_frames, pilot_frame(next.turns, next.blue, b_state)),
                }
            }
        }
    })
    end = done.sim
    d_outcome : Overlay.Outcome
    d_outcome =
        if end.phase == "won" {
            Cleared
        } else {
            cause = if end.driver.hits == 3 { "hull_cracked" }
                else if end.phase == "lost" { "outpaced" }
                else { "in_progress" }
            Failed({
                tick: end.turns,
                x: U64.to_i64_wrap(end.driver.lane),
                y: U64.to_i64_wrap(end.driver.row),
                cause: cause,
            })
        }
    rival_outcome : Pilot -> Overlay.Outcome
    rival_outcome = |p|
        if p.row >= 48 {
            Cleared
        } else {
            Failed({
                tick: end.turns,
                x: U64.to_i64_wrap(p.lane),
                y: U64.to_i64_wrap(p.row),
                cause: if end.phase == "in_progress" { "in_progress" } else { "outpaced" },
            })
        }
    {
        driver: {
            attempt_id: "comet-rally-s${(seed % 2).to_str()}-p1-a${attempt_num.to_str()}",
            player_id: "p1",
            label: "Driver #${attempt_num.to_str()}",
            seed: seed % 2,
            frames: done.d_frames,
            outcome: d_outcome,
        },
        amber: {
            attempt_id: "comet-rally-s${(seed % 2).to_str()}-amber-a${attempt_num.to_str()}",
            player_id: "amber",
            label: "Amber",
            seed: seed % 2,
            frames: done.a_frames,
            outcome: rival_outcome(end.amber),
        },
        blue: {
            attempt_id: "comet-rally-s${(seed % 2).to_str()}-blue-a${attempt_num.to_str()}",
            player_id: "blue",
            label: "Blue",
            seed: seed % 2,
            frames: done.b_frames,
            outcome: rival_outcome(end.blue),
        },
    }
}

build_timeline : Model -> Overlay.Timeline
build_timeline = |m| {
    base = List.fold(m.attempts, Overlay.empty, |tl, att| Overlay.add_attempt(tl, att))
    race = trace_race(m.seed, m.difficulty, m.path, List.len(m.attempts) + 1)
    Overlay.add_attempt(Overlay.add_attempt(Overlay.add_attempt(base, race.amber), race.blue), race.driver)
}

replay_trace_json : Model -> Str
replay_trace_json = |m| Overlay.encode_json(build_timeline(m))

graph_records_json : Model -> Str
graph_records_json = |m| {
    trace = replay_trace_json(m)
    ops : List(Graph.Operation)
    ops = [
        Document("comet-rally:replay:seed${m.seed.to_str()}", trace),
        TextProperty("$0", "schema", "id.replay-overlay/v1"),
        TextProperty("$0", "app_id", "comet-rally"),
        TextProperty("$0", "phase", m.phase),
        IntProperty("$0", "seed", U64.to_i64_wrap(m.seed)),
        IntProperty("$0", "difficulty", U64.to_i64_wrap(m.difficulty)),
        IntProperty("$0", "turns", U64.to_i64_wrap(m.turns)),
        Link("$0", "produced_by", "comet-rally", "race-trace", Bool.False),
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
            race = trace_race(m.seed, m.difficulty, m.path, List.len(m.attempts) + 1)
            Overlay.add_attempt(tl, race.driver).attempts
        }
    fresh = init(m.seed)
    { ..fresh, difficulty: m.difficulty, attempts: next_attempts, inspect: "" }
}

records : Model -> Str
records = |m| {
    points = score(m).to_str()
    paused_json = if m.paused { "true" } else { "false" }
    summary = "Comet Rally ${m.phase} on ${level(m)}, ${points} points"
    result = "{\"app_id\":\"comet-rally\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${points},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"paused\":${paused_json},\"score\":${points},\"p1\":${points},\"turns\":${m.turns.to_str()},\"replay_trace\":${replay_trace_json(m)},\"graph_records\":${graph_records_json(m)},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Only accepted turns enter the replay. A fixed header stores the seed
# and initial difficulty independently of how often V was pressed.
# A trailing 'P' marks an in-progress paused race.
snapshot : Model -> Str
snapshot = |m| {
    suffix = if m.paused { "P" } else { "" }
    "CR1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}${suffix}"
}

digit : List(U8), U64 -> U64
digit = |bytes, offset| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: offset, len: 1 }))) {
    Ok(n) => n
    Err(_) => 0
}

restore : Str -> Model
restore = |text| {
    raw_bytes = Str.to_utf8(text)
    raw_len = List.len(raw_bytes)
    is_paused = raw_len >= 6 and (List.get(raw_bytes, raw_len - 1) ?? 0) == 80
    bytes = if is_paused { List.drop_last(raw_bytes, 1) } else { raw_bytes }
    if List.len(bytes) < 5 or List.len(bytes) > 53 {
        init(0)
    } else {
        start = init(digit(bytes, 3))
        difficulty = digit(bytes, 4)
        if difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play({ ..start, difficulty: difficulty }, RocText.text_of(List.drop_first(bytes, 5)))
            resumed = if is_paused and replay.phase == "in_progress" { { ..replay, paused: Bool.True } } else { replay }
            if snapshot(resumed) == text { resumed } else { init(0) }
        }
    }
}


car : U64 -> Pilot
car = |lane| { lane: lane, row: 0, gates: 0, hits: 0, power: 1 }

init : U64 -> Model
init = |seed| {
    seed: seed % 2, difficulty: 2, driver: car(2), amber: car(1), blue: car(3),
    turns: 0, phase: "in_progress", path: "",
    attempts: [], inspect: "", paused: Bool.False,
}

gate : U64, U64 -> U64
gate = |seed, row| {
    sector = (row / 8) % 4
    lane = if sector == 0 { 1 } else if sector == 2 { 3 } else { 2 }
    if seed == 0 { lane } else { 4 - lane }
}

cell : U64, U64, U64 -> Str
cell = |seed, row, lane|
    if row > 48 { " " }
    else if row == 48 { "=" }
    else if row % 8 == 4 { if gate(seed, row) == lane { "*" } else { "#" } }
    else if row % 8 == 6 and gate(seed, row) == lane { "+" }
    else { "." }

cross : U64, Pilot -> Pilot
cross = |seed, p|
    if p.row == 48 or p.hits == 3 { p }
    else {
        row = p.row + 1
        glyph = cell(seed, row, p.lane)
        power =
            if glyph == "#" { 0 }
            else if glyph == "+" and p.power < 2 { p.power + 1 }
            else { p.power }
        gates = if glyph == "*" { p.gates + 1 } else { p.gates }
        hits = if glyph == "#" { p.hits + 1 } else { p.hits }
        { ..p, row: row, gates: gates, hits: hits, power: power }
    }

drive : U64, Pilot, Str -> Pilot
drive = |seed, p, key| {
    lane =
        if key == "a" and p.lane > 0 { p.lane - 1 }
        else if key == "d" and p.lane < 4 { p.lane + 1 }
        else { p.lane }
    boost = key == "x" and p.power > 0
    speed = if boost { 4 } else if key == "s" { 1 } else { 2 }
    start = { ..p, lane: lane, power: if boost { p.power - 1 } else { p.power } }
    List.fold(List.repeat("", speed), start, |acc, _z| cross(seed, acc))
}

# Both pilots steer toward the next gate. Amber and Blue differ in the
# sectors where they save power. Hard leaves only one unboosted sector.
rival : Model, Pilot, U64 -> Pilot
rival = |m, p, team| {
    lane = gate(m.seed, p.row)
    sector = p.row / 8
    sprint =
        if m.difficulty == 1 { Bool.False }
        else if m.difficulty == 2 { sector % 2 == team }
        else { sector != 1 + team * 2 }
    key =
        if p.lane < lane { "d" }
        else if p.lane > lane { "a" }
        else if sprint and p.row % 8 == 4 and p.power > 0 { "x" }
        else if m.difficulty == 1 and (m.turns + team) % 3 == 1 { "s" }
        else { "w" }
    drive(m.seed, p, key)
}

step : Model, Str -> Model
step = |m, key|
    if key == "q" or key == "e" {
        # Q/E shift lanes without advancing: steering between beats is
        # free, the beat clock supplies the forward pressure.
        lane = if key == "q" and m.driver.lane > 0 { m.driver.lane - 1 }
            else if key == "e" and m.driver.lane < 4 { m.driver.lane + 1 }
            else { m.driver.lane }
        if lane == m.driver.lane { m } else { { ..m, driver: { ..m.driver, lane }, path: "${m.path}${key}" } }
    } else if key == "a" or key == "d" or key == "w" or key == "s" or (key == "x" and m.driver.power > 0) {
        driver = drive(m.seed, m.driver, key)
        amber = rival(m, m.amber, 0)
        blue = rival(m, m.blue, 1)
        phase =
            if driver.hits == 3 { "lost" }
            else if driver.row == 48 { "won" }
            else if amber.row == 48 or blue.row == 48 { "lost" }
            else { "in_progress" }
        {
            ..m, driver: driver, amber: amber, blue: blue,
            phase: phase, turns: m.turns + 1, path: "${m.path}${key}",
        }
    } else { m }

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 100 + 48 - m.turns + (3 - m.driver.hits) * 20 } else { 0 }
    m.driver.row * 5 + m.driver.gates * 50 + bonus
}

tile : Model, U64, U64 -> Str
tile = |m, row, lane| {
    surface = cell(m.seed, row, lane)
    if m.driver.row == row and m.driver.lane == lane { "@" }
    else if surface != "." { surface }
    else if m.amber.row == row and m.amber.lane == lane { "A" }
    else if m.blue.row == row and m.blue.lane == lane { "B" }
    else { surface }
}

view : Model -> Str
view = |m| {
    if m.inspect == "trace" {
        replay_trace_json(m)
    } else if m.inspect == "graph" {
        graph_records_json(m)
    } else if m.inspect == "help" {
        "COMET RALLY  HELP\nControls: Q/E shift lane (free)  A/D steer+go  W go  S brake  X boost\nP/pause freezes race clock. V cycles skill before play.\nRetry records your ghost trace; Reset restarts this seed.\nSend ? or help again, or take any action, to resume view."
    } else {
        # Camera clamps at the finish: near row 48 the view stops scrolling
        # past the line instead of filling with blank rows beyond it.
        top = if m.driver.row + 8 > 48 { 48 } else { m.driver.row + 8 }
        rows = List.map_with_index(List.repeat("", 9), |_v, i| {
            row = top - i
            cells = List.map_with_index(List.repeat("", 5), |_z, lane| tile(m, row, lane))
            road = Str.join_with(cells, " ")
            "|${road}|"
        })
        board = Str.join_with(rows, "\n")
        paused_tag = if m.paused { "  PAUSED" } else { "" }
        hint =
            if m.phase == "won" { "WIN! First over the line. Next for the mirror track." }
            else if m.driver.hits == 3 { "Hull cracked. Use Retry or Reset below." }
            else if m.phase == "lost" { "Outpaced. Next for the mirror track, Retry or Reset below." }
            else if m.paused { "PAUSED — P/pause resume, Retry/Reset restart." }
            else if m.driver.hits == 2 { "DANGER: hull critical — one more impact ends the race. Next gate lane ${gate(m.seed, m.driver.row).to_str()}." }
            else if m.amber.row > m.driver.row + 6 or m.blue.row > m.driver.row + 6 { "DANGER: a rival is pulling away — boost through the next gate (lane ${gate(m.seed, m.driver.row).to_str()})." }
            else { "Goal: row 48 first. Next gate lane ${gate(m.seed, m.driver.row).to_str()}  * gate  + charge  # impact" }
        controls = "Controls: Q/E shift  A/D steer+go  W go  S brake  X boost  V skill  P pause  ? help"
        buttons =
            if m.phase != "in_progress" { "[Next] [Retry] [Reset] [Trace] [Graph] [Help]" }
            else if m.paused { "[P resume] [Retry] [Reset] [Help]" }
            else { "[Shift L] [Shift R] [Go] [Brake] [Boost] [P pause] [Help] [Retry] [Reset] [Trace] [Graph]" }
        "COMET RALLY  ${level(m)}  ${score(m).to_str()} pts${paused_tag}\n${board}\nYou ${m.driver.row.to_str()}/48  A ${m.amber.row.to_str()}  B ${m.blue.row.to_str()}\nPower ${m.driver.power.to_str()}  Hull ${(3 - m.driver.hits).to_str()}  Gates ${m.driver.gates.to_str()}/6\n${hint}\n${controls}\n${buttons}"
    }
}

# Oracle: one steering change per eight-row sector, then throttle
# to the gate and boost through the charger. Both mirrors finish.
finish : Model
finish = play(init(0), "awxdwxdwxawxawxdwx")
expect finish.phase == "won" and finish.driver.row == 48 and finish.turns == 18 and score(finish) == 730
expect finish.driver.hits == 0 and finish.driver.gates == 6 and finish.driver.power == 1
expect play(init(1), "dwxawxawxdwxdwxawx").phase == "won"
## Q/E shift lanes for free between beats; the finish camera never shows
## rows past the line, so the end is always in frame as you reach it.
expect play(init(0), "qe").driver.lane == 2 and play(init(0), "qe").turns == 0
expect play(init(0), "qqq").driver.lane == 0 and play(init(0), "qqq").turns == 0
expect restore(snapshot(play(init(0), "qaw"))) == play(init(0), "qaw")
expect Str.contains(view(finish), " = ") and !Str.contains(view(finish), "|         |")
expect play(init(0), "vawxdwxdwxawxawxdwx").amber.row == 44
expect play(init(0), "awxdwxdwxawxawxdwx").amber.row == 42
expect play(init(0), "vvawxdwxdwxawxawxdwx").amber.row < 36
expect play(init(0), "aw").driver.gates == 1 and play(init(0), "awx").driver.power == 1
expect play(init(0), "x").driver.hits == 1 and play(init(0), "xx") == play(init(0), "x")
expect play(init(0), "aaaaaaaaaaaaaaaa").phase == "lost"
expect play(init(0), "aaaaaaaaaaaaaaaa").driver.hits == 3
expect play(init(0), "ssssssssssssssssssssssss").phase == "lost"
expect play(init(0), "ssssssssssssssssssssssss").driver.hits < 3
expect play(init(0), "sv") == play(init(0), "s")
expect play(init(0), "s").driver.row == 1 and play(init(0), "w").driver.row == 2
expect drive(0, car(4), "d").lane == 4 and drive(0, car(0), "a").lane == 0
expect cell(1, 4, 3) == "*" and cell(0, 4, 3) == "#" and cell(0, 6, 1) == "+"
expect tile(init(0), 0, 1) == "A" and tile(init(0), 0, 3) == "B" and tile(init(0), 0, 2) == "@"
expect {
    midway = play(init(1), "vdwxawx")
    restore(snapshot(midway)) == midway and midway.driver.power == 1
}

# Oracles: UI and records reflect the same state, the difficulty ring
# has three entries, and the snapshot is a canonical replay.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvvz") == init(0)
expect update(init(0), 0, "tick") == init(0)
expect update(finish, 1, "reset") == init(0)
expect play(finish, "vwasdx") == finish
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("CR104") == init(0) and restore("CR152?") == init(0)
expect restore("CR102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")

## Replay overlay trace schema, rival ghosts, failure markers, and ID-graph export.
expect {
    wreck = play(init(0), "aaaaaaaaaaaaaaaa")
    after_retry = update(wreck, 1, "retry")
    won = play(after_retry, "awxdwxdwxawxawxdwx")
    trace = replay_trace_json(won)
    gview = view(update(won, 1, "graph"))
    rec = records(won)
    List.len(won.attempts) == 1 and
        Str.contains(trace, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(trace, "\"playerId\":\"amber\"") and
        Str.contains(trace, "\"playerId\":\"blue\"") and
        Str.contains(trace, "\"cause\":\"hull_cracked\"") and
        Str.contains(trace, "\"outcome\":{\"kind\":\"cleared\"}") and
        Str.contains(view(update(won, 1, "trace")), "\"attempts\":[") and
        Str.contains(gview, "comet-rally:replay:seed0") and
        Str.contains(rec, "\"replay_trace\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "\"graph_records\":{\"operations\":[")
}
expect JsonText.quote("a\"b\\c\nd") == "\"a\\\"b\\\\c\\nd\""

# Oracle: pause freezes ticks and steps, drops time.tick subscription,
# resumes cleanly, round-trips paused snapshots, and rejects double-P.
expect {
    racing = play(init(0), "aw")
    paused = update(racing, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
        and update(paused, 1, "w") == paused
        and Str.contains(wants(paused), "\"subscribe\":[]")
        and Str.contains(wants(racing), "time.tick")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[P resume]")
        and Str.contains(records(paused), "\"paused\":true")
        and restore(snapshot(paused)) == paused
        and restore("${snapshot(paused)}P") == init(0)
        and update(paused, 1, "reset") == init(0)
        and update(finish, 1, "pause") == finish
}

# Oracle: help toggles without mutating race state, clears on next move, and
# crashed view exposes visible [Retry] and [Reset] buttons (Doc #3 #41).
expect {
    racing = play(init(0), "aw")
    helped = update(racing, 1, "help")
    closed = update(helped, 1, "?")
    acted = update(helped, 1, "w")
    wreck = play(init(0), "aaaaaaaaaaaaaaaa")
    helped.inspect == "help"
        and helped.turns == racing.turns
        and closed == racing
        and acted.inspect == ""
        and acted.turns == racing.turns + 1
        and Str.contains(view(helped), "COMET RALLY  HELP")
        and Str.contains(view(init(0)), "Controls: Q/E shift")
        and Str.contains(view(wreck), "[Retry] [Reset]")
        and Str.contains(view(wreck), "Hull cracked. Use Retry or Reset below.")
}


# Lane UB: button/word aliases drive, next mirror track, reset keeps skill.
expect update(init(0), 1, "go") == update(init(0), 1, "w")
    and update(init(0), 1, "brake") == update(init(0), 1, "s")
    and update(init(0), 1, "boost") == update(init(0), 1, "x")
    and update(init(0), 1, "shift l") == update(init(0), 1, "q")
    and update(init(0), 1, "right") == update(init(0), 1, "e")
    and play(init(0), "go") == init(0)
expect {
    nxt = update(finish, 1, "next")
    nxt.seed == 1 and nxt.phase == "in_progress" and nxt.turns == 0
        and update(init(0), 1, "next") == init(0)
        and Str.contains(view(finish), "[Next]")
}
expect update(play(init(0), "v"), 1, "reset").difficulty == 3
    and update(play(init(0), "v"), 1, "reset").seed == 0
expect Str.contains(view(init(0)), "Goal: row 48 first. Next gate lane")
