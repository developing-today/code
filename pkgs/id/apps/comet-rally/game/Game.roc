import lib.RocCap
import replay.Overlay
import graph.Graph
import lib.RocText
import json.JsonText
import midway.Record
import midway.Tape

# Three ghost racers run the same six sectors. Every intermediate
# cell counts even at boost speed. Cars can pass through each other.
Pilot : { lane : U64, row : U64, gates : U64, gate_points : U64, hits : U64, power : U64 }

Model : {
    seed : U64, difficulty : U64, driver : Pilot, amber : Pilot, blue : Pilot,
    turns : U64, phase : Str, path : Str,
    attempts : List(Overlay.Attempt), inspect : Str, paused : Bool, notice : Str,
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

## Every declared button label parses verbatim: brackets, spaces and
## case are stripped ("[Shift L]", "SHIFT LEFT", "shiftl" all drive),
## so the button row, the text box and the Quake terminal share one path.
normalize : Str -> Str
normalize = |raw|
    List.fold(Str.to_utf8(raw), "", |acc, b|
        if b == 91 or b == 93 or b == 32 or b == 9 {
            acc
        } else if b >= 65 and b <= 90 {
            "${acc}${RocText.text_of([b + 32])}"
        } else {
            "${acc}${RocText.text_of([b])}"
        }
    )

alias : Str -> Str
alias = |key|
    if key == "go" or key == "up" or key == "forward" or key == "cruise" or key == "step" { "w" }
    else if key == "brake" or key == "down" or key == "slow" { "s" }
    else if key == "boost" or key == "turbo" { "x" }
    else if key == "shiftl" or key == "shiftleft" or key == "left" { "q" }
    else if key == "shiftr" or key == "shiftright" or key == "right" { "e" }
    else if key == "steerl" or key == "steerleft" { "a" }
    else if key == "steerr" or key == "steerright" { "d" }
    else if key == "skill" or key == "difficulty" { "v" }
    else if key == "ppause" { "pause" }
    else if key == "presume" { "resume" }
    else if key == "restart" { "retry" }
    else if key == "newgame" { "reset" }
    else if key == "nextrace" or key == "mirror" { "next" }
    else if key == "tip" { "hint" }
    else if key == "commands" { "help" }
    else if key == "replay" { "trace" }
    else { key }

## Contextual advice for [Hint]: names the exact lane, wall row and move.
hint_text : Model -> Str
hint_text = |m| {
    lane = gate(m.seed, m.driver.row)
    sector = m.driver.row / 8
    wall = if m.driver.row % 8 < 4 { sector * 8 + 4 } else { (sector + 1) * 8 + 4 }
    danger = if m.driver.hits == 2 { "Hull critical: one more impact ends it. " } else { "" }
    if m.phase == "won" {
        "Hint: [Next] for the mirror track, [Retry] to chase an S grade (clean win in 18 turns or fewer), [Reset] for this track again."
    } else if m.phase == "lost" {
        "Hint: [Retry] and shift (free, Q/E) into the gate lane before each wall at rows 4/12/20/28/36/44; [Brake] if unsure, [Boost] only while lined up with the gate."
    } else if m.paused {
        "Hint: [Resume] to restart the clock; the next gate is lane ${lane.to_str()} at row ${wall.to_str()}."
    } else if m.driver.row > 44 {
        "Hint: ${danger}final stretch, no more gates: [Boost] if charged, otherwise [Go] straight for row 48."
    } else if m.driver.lane != lane {
        shift = if m.driver.lane < lane { "[Shift R]" } else { "[Shift L]" }
        "Hint: ${danger}${shift} into gate lane ${lane.to_str()} before the wall at row ${wall.to_str()} (shifting is free), then [Go] and stay in lane for the + charge two rows later."
    } else if m.driver.power > 0 and wall <= m.driver.row + 4 {
        "Hint: ${danger}lined up with gate lane ${lane.to_str()} and charged: [Boost] through the wall at row ${wall.to_str()}, staying in lane to collect the + charge."
    } else {
        "Hint: ${danger}hold lane ${lane.to_str()} through the gate at row ${wall.to_str()} and the + charge at row ${(wall + 2).to_str()}; save [Boost] until you are lined up."
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = alias(normalize(raw))
    # The host beat payload is matched raw first, so normalising text
    # commands can never mangle its exact JSON spelling.
    if m.phase == "in_progress" and !m.paused and m.turns > 0 and RocCap.is_beat(raw) {
        { ..step(m, "w"), inspect: "" }
    }
    else if key == "reset" { { ..init(m.seed), difficulty: m.difficulty } }
    else if key == "next" {
        if m.phase != "in_progress" {
            { ..init(m.seed + 1), difficulty: m.difficulty, attempts: m.attempts, notice: "Mirror track: gates flip sides. Same skill, fresh hull." }
        } else {
            { ..m, notice: "Next unlocks after the finish: win, wreck or get outpaced first." }
        }
    }
    else if key == "retry" { retry_run(m) }
    else if key == "hint" { { ..m, inspect: "", notice: hint_text(m) } }
    else if key == "trace" { { ..m, inspect: if m.inspect == "trace" { "" } else { "trace" } } }
    else if key == "graph" { { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } } }
    else if key == "help" or key == "?" { { ..m, inspect: if m.inspect == "help" { "" } else { "help" } } }
    else if m.phase != "in_progress" { m }
    else if key == "pause" { { ..m, paused: Bool.True, inspect: "" } }
    else if key == "resume" { { ..m, paused: Bool.False, inspect: "" } }
    else if key == "p" { { ..m, paused: !m.paused, inspect: "" } }
    else if m.paused { m }
    else if m.turns > 0 and RocCap.is_beat(key) { { ..step(m, "w"), inspect: "" } }
    else if key == "v" {
        if m.turns == 0 {
            # No stored notice here: difficulty is in the snapshot header,
            # so the view derives the skill line and restore stays exact.
            { ..m, difficulty: 1 + m.difficulty % 3, inspect: "" }
        } else {
            { ..m, notice: "Skill is locked once the race starts: [Retry] or [Reset], then [Skill] before moving." }
        }
    }
    else if key == "a" or key == "d" or key == "w" or key == "s" or key == "x" or key == "q" or key == "e" {
        { ..step(m, key), inspect: "" }
    }
    else if List.len(Str.to_utf8(key)) > 1 and key != "tick" and !RocCap.is_beat(key) {
        { ..m, notice: "Unknown command \"${raw}\": try [Go] [Boost] [Shift L] [Hint] [Help]." }
    }
    else { m }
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
    { ..fresh, difficulty: m.difficulty, attempts: next_attempts, inspect: "", notice: "Retry: same track and skill, ghost of the last attempt archived." }
}

records : Model -> Str
records = |m| {
    points = score(m).to_str()
    paused_json = if m.paused { "true" } else { "false" }
    summary = "Comet Rally ${m.phase} on ${level(m)}, ${points} points, grade ${grade(m)}"
    result = "{\"app_id\":\"comet-rally\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${points},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"paused\":${paused_json},\"grade\":${JsonText.quote(grade(m))},\"score\":${points},\"p1\":${points},\"turns\":${m.turns.to_str()},\"replay_trace\":${replay_trace_json(m)},\"graph_records\":${graph_records_json(m)},\"app_result\":${result}}"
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
car = |lane| { lane: lane, row: 0, gates: 0, gate_points: 0, hits: 0, power: 1 }

init : U64 -> Model
init = |seed| {
    seed: seed % 2, difficulty: 2, driver: car(2), amber: car(1), blue: car(3),
    turns: 0, phase: "in_progress", path: "",
    attempts: [], inspect: "", paused: Bool.False, notice: "",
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
        # Later gates pay more (50, 60, ... 100): the back half of the
        # course is where the score -- and the rival pace -- escalates.
        gate_points = if glyph == "*" { p.gate_points + 50 + (row / 8) * 10 } else { p.gate_points }
        hits = if glyph == "#" { p.hits + 1 } else { p.hits }
        { ..p, row: row, gates: gates, gate_points: gate_points, hits: hits, power: power }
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
        if lane == m.driver.lane {
            { ..m, notice: "Edge of the track: already in lane ${lane.to_str()}. Next gate is lane ${gate(m.seed, m.driver.row).to_str()}." }
        } else {
            { ..m, driver: { ..m.driver, lane }, path: "${m.path}${key}", notice: "Shifted to lane ${lane.to_str()} (free). Next gate is lane ${gate(m.seed, m.driver.row).to_str()}." }
        }
    } else if key == "x" and m.driver.power == 0 {
        { ..m, notice: "No charge to boost: pass a gate (*) and stay in its lane for the + recharge." }
    } else if key == "a" or key == "d" or key == "w" or key == "s" or key == "x" {
        driver = drive(m.seed, m.driver, key)
        amber = rival(m, m.amber, 0)
        blue = rival(m, m.blue, 1)
        phase =
            if driver.hits == 3 { "lost" }
            else if driver.row == 48 { "won" }
            else if amber.row == 48 or blue.row == 48 { "lost" }
            else { "in_progress" }
        moved = {
            ..m, driver: driver, amber: amber, blue: blue,
            phase: phase, turns: m.turns + 1, path: "${m.path}${key}",
        }
        lead = if amber.row > blue.row { amber.row } else { blue.row }
        notice =
            if phase == "won" { "Finish! Grade ${grade(moved)}, ${score(moved).to_str()} pts in ${moved.turns.to_str()} turns. [Next] mirror track, [Retry] chase a better grade." }
            else if driver.hits == 3 { "Impact! Hull cracked at row ${driver.row.to_str()}/48. [Retry] or [Reset]." }
            else if phase == "lost" { "A rival reached row 48 first. [Retry], [Reset] or [Next]." }
            else if driver.hits > m.driver.hits { "Impact! Hull ${(3 - driver.hits).to_str()}/3, power drained. Next gate is lane ${gate(m.seed, driver.row).to_str()}." }
            else if driver.gates > m.driver.gates { "Gate cleared (+${(driver.gate_points - m.driver.gate_points).to_str()} pts): stay in lane for the + charge." }
            else if driver.power > m.driver.power { "Charge collected: power ${driver.power.to_str()}/2. [Boost] is ready." }
            else if key == "x" { "Boost! Row ${driver.row.to_str()}/48, power ${driver.power.to_str()}/2." }
            else if lead > driver.row + 6 { "DANGER: a rival leads by ${(lead - driver.row).to_str()} rows. [Boost] through the next gate (lane ${gate(m.seed, driver.row).to_str()})." }
            else { "Row ${driver.row.to_str()}/48, sector ${(driver.row / 8 + 1).to_str()}/6. Next gate is lane ${gate(m.seed, driver.row).to_str()}." }
        { ..moved, notice: notice }
    } else { m }

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 100 + 48 - m.turns + (3 - m.driver.hits) * 20 } else { 0 }
    m.driver.row * 5 + m.driver.gate_points + bonus
}

## S is a clean win in 18 turns or fewer; a win always grades B or
## better, and a loss still grades by how deep into the course you got.
grade : Model -> Str
grade = |m|
    if m.phase == "won" and m.driver.hits == 0 and m.turns <= 18 { "S" }
    else if m.phase == "won" and score(m) >= 700 { "A" }
    else if m.phase == "won" { "B" }
    else if m.driver.row >= 40 { "C" }
    else if m.driver.row >= 24 { "D" }
    else { "E" }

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
        "COMET RALLY  HELP\nGoal: reach row 48 before Amber and Blue. Pass each * gate (later gates pay more), stay in lane for the + charge, avoid # debris: 3 impacts crack your hull.\nControls: Q/E or Shift L/R shift lane (free)  A/D or Steer L/R steer+go  W/Go/Step go  S/Brake brake  X/Boost boost (spends a charge)\nWords work in any case, with or without brackets: [Boost], BOOST and boost are the same command. Arrows: Up go, Down brake, Left/Right shift.\nP/Pause freezes the race clock, Resume restarts it. V/Skill cycles Normal/Hard/Easy before your first move. Hint gives the exact next move.\nRetry archives your ghost trace and restarts this track; Reset restarts this track keeping skill; Next (after a finish) starts the mirror track.\nGrade: S clean win in 18 turns or fewer, A/B other wins, C/D/E by distance.\nButtons: [Shift L] [Shift R] [Steer L] [Steer R] [Go] [Brake] [Boost] [Step] [Skill] [Pause] [Hint] [Retry] [Reset] [Next] [Trace] [Graph] [Help]\nSend ? or help again, or take any action, to resume view."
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
        sector = if m.driver.row >= 48 { 6 } else { m.driver.row / 8 + 1 }
        hint =
            if m.phase == "won" { "WIN! First over the line, grade ${grade(m)}. Next for the mirror track, Retry to chase S." }
            else if m.driver.hits == 3 { "Hull cracked. Use Retry or Reset below." }
            else if m.phase == "lost" { "Outpaced. Next for the mirror track, Retry or Reset below." }
            else if m.paused { "PAUSED -- Resume restarts the clock, Retry/Reset restart the race." }
            else if m.driver.hits == 2 { "DANGER: hull critical -- one more impact ends the race. Next gate lane ${gate(m.seed, m.driver.row).to_str()}." }
            else if m.amber.row > m.driver.row + 6 or m.blue.row > m.driver.row + 6 { "DANGER: a rival is pulling away -- boost through the next gate (lane ${gate(m.seed, m.driver.row).to_str()})." }
            else if m.driver.row >= 40 { "Final sector: rivals boost almost every sector now. Next gate lane ${gate(m.seed, m.driver.row).to_str()} pays 100 pts." }
            else { "Goal: row 48 first. Next gate lane ${gate(m.seed, m.driver.row).to_str()}  * gate  + charge  # impact" }
        notice_line =
            if m.notice != "" { "\nNotice: ${m.notice}" }
            else if m.turns == 0 and m.phase == "in_progress" { "\nSkill ${level(m)}: [Skill] cycles Normal/Hard/Easy before your first move; [Hint] for the opening move." }
            else { "" }
        controls = "Controls: Q/E shift (free)  A/D steer+go  W go  S brake  X boost  V skill  P pause  ? help -- words/brackets/any case work too"
        buttons =
            if m.phase != "in_progress" { "Buttons: [Next] [Retry] [Reset] [Hint] [Trace] [Graph] [Help]" }
            else if m.paused { "Buttons: [Resume] [Hint] [Retry] [Reset] [Help]" }
            else if m.turns == 0 { "Buttons: [Shift L] [Shift R] [Steer L] [Steer R] [Go] [Brake] [Boost] [Step] [Skill] [Pause] [Hint] [Help] [Retry] [Reset] [Trace] [Graph]" }
            else { "Buttons: [Shift L] [Shift R] [Steer L] [Steer R] [Go] [Brake] [Boost] [Step] [Pause] [Hint] [Help] [Retry] [Reset] [Trace] [Graph]" }
        "COMET RALLY  ${level(m)}  Sector ${sector.to_str()}/6  ${score(m).to_str()} pts  Grade ${grade(m)}${paused_tag}\n${board}\nYou ${m.driver.row.to_str()}/48  A ${m.amber.row.to_str()}  B ${m.blue.row.to_str()}\nPower ${m.driver.power.to_str()}  Hull ${(3 - m.driver.hits).to_str()}  Gates ${m.driver.gates.to_str()}/6${notice_line}\n${hint}\n${controls}\n${buttons}"
    }
}

# Oracle: one steering change per eight-row sector, then throttle
# to the gate and boost through the charger. Both mirrors finish.
finish : Model
finish = play(init(0), "awxdwxdwxawxawxdwx")
expect finish.phase == "won" and finish.driver.row == 48 and finish.turns == 18 and score(finish) == 880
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
expect play(init(0), "x").driver.hits == 1 and play(init(0), "xx").turns == play(init(0), "x").turns and Str.contains(play(init(0), "xx").notice, "No charge")
expect play(init(0), "aaaaaaaaaaaaaaaa").phase == "lost"
expect play(init(0), "aaaaaaaaaaaaaaaa").driver.hits == 3
expect play(init(0), "ssssssssssssssssssssssss").phase == "lost"
expect play(init(0), "ssssssssssssssssssssssss").driver.hits < 3
expect play(init(0), "sv").driver == play(init(0), "s").driver and play(init(0), "sv").turns == play(init(0), "s").turns and Str.contains(play(init(0), "sv").notice, "Skill is locked")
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
        and Str.contains(view(paused), "Buttons: [Resume]")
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
        and update(init(0), 1, "next").turns == 0 and Str.contains(update(init(0), 1, "next").notice, "Next unlocks")
        and Str.contains(view(finish), "[Next]")
}
expect update(play(init(0), "v"), 1, "reset").difficulty == 3
    and update(play(init(0), "v"), 1, "reset").seed == 0
expect Str.contains(view(init(0)), "Goal: row 48 first. Next gate lane")

# Lane VN: every declared button label parses verbatim (brackets/case/
# spaces), uppercase and word aliases drive, and dead presses explain
# themselves instead of silently doing nothing.
expect update(init(0), 1, "[GO]") == update(init(0), 1, "w")
    and update(init(0), 1, "W") == update(init(0), 1, "w")
    and update(init(0), 1, "[Shift L]") == update(init(0), 1, "q")
    and update(init(0), 1, "SHIFT RIGHT") == update(init(0), 1, "e")
    and update(init(0), 1, "[Steer R]") == update(init(0), 1, "d")
    and update(init(0), 1, "BRAKE") == update(init(0), 1, "s")
    and update(init(0), 1, "[Boost]") == update(init(0), 1, "x")
    and update(init(0), 1, "[Step]") == update(init(0), 1, "w")
    and update(init(0), 1, "Up") == update(init(0), 1, "w")
    and update(init(0), 1, "Down") == update(init(0), 1, "s")
    and update(init(0), 1, "[Skill]").difficulty == 3
    and update(update(init(0), 1, "[Pause]"), 1, "[Resume]").paused == Bool.False
    and update(init(0), 1, "P PAUSE").paused
    and Str.contains(view(init(0)), "Buttons: [Shift L] [Shift R] [Steer L] [Steer R] [Go] [Brake] [Boost] [Step] [Skill] [Pause] [Hint]")
    and Str.contains(view(finish), "Buttons: [Next] [Retry] [Reset] [Hint] [Trace] [Graph] [Help]")
expect {
    hinted = update(init(0), 1, "[Hint]")
    unknown = update(init(0), 1, "fly")
    locked = update(play(init(0), "w"), 1, "SKILL")
    shifted = update(play(init(0), "q"), 1, "skill")
    early_next = update(init(0), 1, "[Next]")
    hinted.turns == 0
        and Str.contains(hinted.notice, "Hint:")
        and Str.contains(hinted.notice, "gate lane 1")
        and unknown.turns == 0
        and Str.contains(unknown.notice, "Unknown command")
        and Str.contains(locked.notice, "Skill is locked")
        and shifted.difficulty == 3
        and shifted.turns == 0
        and Str.contains(early_next.notice, "Next unlocks")
        and Str.contains(play(init(0), "qqq").notice, "Edge of the track")
}

# Lane VN: a full win driven only by verbatim button labels, a full
# loss by braking, escalating gate pay, grades, and snapshot
# round-trips of the finished and wrecked states.
expect {
    labels = ["[Steer L]", "[Go]", "[Boost]", "[Steer R]", "[Go]", "[Boost]", "[Steer R]", "[Go]", "[Boost]", "[Steer L]", "[Go]", "[Boost]", "[Steer L]", "[Go]", "[Boost]", "[Steer R]", "[Go]", "[Boost]"]
    won = List.fold(labels, init(0), |m, label| update(m, 1, label))
    braked = List.fold(List.repeat("[Brake]", 24), init(0), |m, label| update(m, 1, label))
    wreck = play(init(0), "aaaaaaaaaaaaaaaa")
    won == finish
        and grade(won) == "S"
        and won.driver.gate_points == 450
        and Str.contains(won.notice, "Grade S")
        and restore(snapshot(won)) == won
        and braked.phase == "lost"
        and braked.driver.hits < 3
        and restore(snapshot(wreck)) == wreck
        and grade(wreck) == "E"
        and Str.contains(view(won), "Grade S")
        and Str.contains(records(won), "\"grade\":\"S\"")
}
