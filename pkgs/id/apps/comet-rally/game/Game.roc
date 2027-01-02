import lib.RocCap
import replay.Overlay
import graph.Graph
import lib.RocText
import json.JsonText
import midway.Record
import midway.Tape
import primitives.OptionalCap
import primitives.Cohort

# Three ghost racers run the same six sectors. Every intermediate
# cell counts even at boost speed. Cars can pass through each other.
Pilot : { lane : U64, row : U64, gates : U64, gate_points : U64, hits : U64, power : U64 }

Model : {
    seed : U64, difficulty : U64, driver : Pilot, amber : Pilot, blue : Pilot,
    turns : U64, phase : Str, path : Str,
    attempts : List(Overlay.Attempt), inspect : Str, paused : Bool, notice : Str,
    hints : U64, debt : U64, quit : Bool,
    endless_mode : Bool, wave : U64, carried_score : U64,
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

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

beat_ms : Model -> U64
beat_ms = |m| {
    base = if m.difficulty == 1 { 720 } else if m.difficulty == 3 { 420 } else { 540 }
    drop = if m.endless_mode and m.wave > 1 { (m.wave - 1) * 35 } else { 0 }
    if drop + 240 >= base { 240 } else { base - drop }
}

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress" and !m.paused, beat_ms(m))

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
    else if key == "nextrace" or key == "mirror" or key == "n" { "next" }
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
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    key = alias(normalize(raw))
    # The host beat payload is matched raw first, so normalising text
    # commands can never mangle its exact JSON spelling. A stray beat
    # outside a running race is host noise, not player junk: ignore it.
    if RocCap.is_beat(raw) and Str.contains(raw, "{") {
        if m.phase == "in_progress" and !m.paused and m.turns > 0 {
            { ..step(m, "w"), inspect: "" }
        } else {
            m
        }
    }
    else if key == "reset" { { ..init(m.seed), difficulty: m.difficulty, debt: m.debt } }
    else if Cohort.is_endless_cmd(raw) {
        { ..m, endless_mode: Bool.True, notice: "Endless rally active: clearing a track launches the next faster stage preserving score!" }
    }
    else if key == "next" {
        if m.phase != "in_progress" {
            # Win escalates, loss (incl. quit) eases: Next is never a
            # free escape to an easier track after a win, nor a wall
            # after a loss. Hint debt carries across either way.
            difficulty =
                if m.phase == "won" { if m.difficulty < 3 { m.difficulty + 1 } else { 3 } }
                else if m.difficulty > 1 { m.difficulty - 1 } else { 1 }
            { ..init(m.seed + 1), difficulty: difficulty, attempts: m.attempts, debt: m.debt, notice: "Next track at ${Record.level_name(difficulty)} skill: ${if m.phase == "won" { "win escalates" } else { "loss eases" }}, fresh hull, hint debt kept." }
        } else {
            { ..m, notice: "ERROR: Next unlocks after the finish: win, wreck, quit or get outpaced first. Nothing changed." }
        }
    }
    else if key == "retry" { retry_run(m) }
    else if key == "quit" {
        if m.phase == "in_progress" {
            { ..m, phase: "lost", quit: Bool.True, paused: Bool.False, inspect: "", notice: "Quit: counted as a loss at row ${m.driver.row.to_str()}/48, grade ${grade({ ..m, phase: "lost" })}. Hint debt ${m.debt.to_str()} pts kept. [Next] eases, [Retry] same track." }
        } else {
            { ..m, notice: "ERROR: race already finished; [Next], [Retry] or [Reset]. Nothing changed." }
        }
    }
    else if key == "hint" {
        # Exact-move advice is capped at 3 per race and each hint adds
        # 25 pts of debt that survives reset/retry/next/quit/restore,
        # so farming hints across restarts only deepens the hole.
        if m.hints >= 3 {
            { ..m, notice: "ERROR: hint cap reached (3/3 this race, debt ${m.debt.to_str()} pts). Read the board: * gate, + charge, # debris. Nothing changed." }
        } else {
            { ..m, inspect: "", hints: m.hints + 1, debt: m.debt + 25, notice: "${hint_text(m)} (Hint ${(m.hints + 1).to_str()}/3, +25 debt = ${(m.debt + 25).to_str()} pts; debt survives restart and caps grade at B.)" }
        }
    }
    else if key == "trace" { { ..m, inspect: if m.inspect == "trace" { "" } else { "trace" } } }
    else if key == "graph" { { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } } }
    else if key == "help" or key == "?" { { ..m, inspect: if m.inspect == "help" { "" } else { "help" } } }
    else if m.phase != "in_progress" {
        { ..m, notice: "ERROR: race is ${m.phase}; \"${raw}\" does nothing here. Try [Next] [Retry] [Reset] [Hint] [Help]. Nothing changed." }
    }
    else if key == "pause" {
        if m.paused { { ..m, notice: "ERROR: already paused; [Resume] restarts the clock. Nothing changed." } }
        else { { ..m, paused: Bool.True, inspect: "" } }
    }
    else if key == "resume" {
        if m.paused { { ..m, paused: Bool.False, inspect: "" } }
        else { { ..m, notice: "ERROR: not paused. Nothing changed." } }
    }
    else if key == "p" { { ..m, paused: !m.paused, inspect: "" } }
    else if m.paused {
        { ..m, notice: "ERROR: paused; \"${raw}\" does nothing until [Resume]. Nothing changed." }
    }
    else if key == "tick" {
        if m.turns > 0 { { ..step(m, "w"), inspect: "" } }
        else { { ..m, notice: "ERROR: tick needs a running race; take a first move ([Go] [Boost] [Steer L]). Nothing changed." } }
    }
    else if key == "v" {
        if m.turns == 0 {
            # No stored notice here: difficulty is in the snapshot header,
            # so the view derives the skill line and restore stays exact.
            { ..m, difficulty: 1 + m.difficulty % 3, inspect: "" }
        } else {
            { ..m, notice: "ERROR: Skill is locked once the race starts: [Retry] or [Reset], then [Skill] before moving. Nothing changed." }
        }
    }
    else if key == "draft" {
        if draft_bonus_power(m) > 0 {
            boosted_power = if m.driver.power < 3 { m.driver.power + 1 } else { 3 }
            step({ ..m, driver: { ..m.driver, power: boosted_power }, notice: "Slipstream draft! +1 turbo charge." }, "w")
        } else {
            { ..m, notice: "No rival directly ahead (1-3 rows in your lane) to draft." }
        }
    }
    else if key == "drift" or key == "oversteer" {
        if off_track_drag(m.driver.lane, if m.driver.lane == 0 { "a" } else { "d" }) {
            { ..step(m, "s"), notice: "Off-track gravel oversteer! Speed scrubbed on outer shoulder." }
        } else {
            step(m, if m.driver.lane < 2 { "d" } else { "a" })
        }
    }
    else if key == "a" or key == "d" or key == "w" or key == "s" or key == "x" or key == "q" or key == "e" {
        { ..step(m, key), inspect: "" }
    }
    else {
        { ..m, notice: "ERROR: Unknown command \"${raw}\": try [Go] [Boost] [Shift L] [Hint] [Help]. Nothing changed." }
    }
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
            attempt_id: "comet-rally-s${seed.to_str()}-p1-a${attempt_num.to_str()}",
            player_id: "p1",
            label: "Driver #${attempt_num.to_str()}",
            seed: seed,
            frames: done.d_frames,
            outcome: d_outcome,
        },
        amber: {
            attempt_id: "comet-rally-s${seed.to_str()}-amber-a${attempt_num.to_str()}",
            player_id: "amber",
            label: "Amber",
            seed: seed,
            frames: done.a_frames,
            outcome: rival_outcome(end.amber),
        },
        blue: {
            attempt_id: "comet-rally-s${seed.to_str()}-blue-a${attempt_num.to_str()}",
            player_id: "blue",
            label: "Blue",
            seed: seed,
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
    { ..fresh, difficulty: m.difficulty, attempts: next_attempts, debt: m.debt, inspect: "", notice: "Retry: same track and skill, ghost of the last attempt archived, hint debt ${m.debt.to_str()} pts kept." }
}

records : Model -> Str
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m)), m.endless_mode, m.wave)

id_raw_records : Model -> Str
id_raw_records = |m| {
    points = score(m).to_str()
    paused_json = if m.paused { "true" } else { "false" }
    summary = "Comet Rally ${m.phase} on ${level(m)}, ${points} points, grade ${grade(m)}"
    result = "{\"app_id\":\"comet-rally\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${points},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"paused\":${paused_json},\"grade\":${JsonText.quote(grade(m))},\"score\":${points},\"p1\":${points},\"turns\":${m.turns.to_str()},\"debt\":${m.debt.to_str()},\"hints\":${m.hints.to_str()},\"quit\":${if m.quit { "true" } else { "false" }},\"replay_trace\":${replay_trace_json(m)},\"graph_records\":${graph_records_json(m)},\"app_result\":${result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Only accepted turns enter the replay. A fixed header stores the seed
# and initial difficulty independently of how often V was pressed.
# A trailing 'P' marks an in-progress paused race. Hint debt / hints
# used / quit ride in an additive "~debt.hints[.q]" suffix that only
# appears when nonzero, so a debt-free snapshot is byte-identical to
# the legacy CR1 form and legacy snapshots restore with zero debt.
snapshot : Model -> Str
snapshot = |m| {
    suffix = if m.paused { "P" } else { "" }
    debt_suffix =
        if m.debt == 0 and m.hints == 0 and !m.quit { "" }
        else { "~${m.debt.to_str()}.${m.hints.to_str()}${if m.quit { ".q" } else { "" }}" }
    "CR1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}${debt_suffix}${suffix}"
}

digit : List(U8), U64 -> U64
digit = |bytes, offset| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: offset, len: 1 }))) {
    Ok(n) => n
    Err(_) => 0
}

parse_u64 : Str -> U64
parse_u64 = |text| match U64.from_str(text) {
    Ok(n) => n
    Err(_) => 999999
}

restore : Str -> Model
restore = |text| {
    raw_bytes = Str.to_utf8(text)
    raw_len = List.len(raw_bytes)
    is_paused = raw_len >= 6 and (List.get(raw_bytes, raw_len - 1) ?? 0) == 80
    unpaused = if is_paused { List.drop_last(raw_bytes, 1) } else { raw_bytes }
    # Split off the additive debt suffix at '~' (never a tape key).
    split = List.fold_with_index(unpaused, { at: 0, found: Bool.False }, |acc, b, i|
        if b == 126 and !acc.found { { at: i, found: Bool.True } } else { acc }
    )
    bytes = if split.found { List.take_first(unpaused, split.at) } else { unpaused }
    tail = if split.found { RocText.text_of(List.drop_first(unpaused, split.at + 1)) } else { "" }
    parts = if tail == "" { [] } else { Str.split_on(tail, ".") }
    folded = List.fold_with_index(parts, { debt: 0, hints: 0, quit: Bool.False, bad: Bool.False }, |acc, part, i|
        if i == 0 { { ..acc, debt: parse_u64(part) } }
        else if i == 1 { { ..acc, hints: parse_u64(part) } }
        else if i == 2 and part == "q" { { ..acc, quit: Bool.True } }
        else { { ..acc, bad: Bool.True } }
    )
    if List.len(bytes) < 5 or List.len(bytes) > 53 or folded.bad or folded.hints > 3 or folded.debt > 10000 {
        init(0)
    } else {
        start = init(digit(bytes, 3))
        difficulty = digit(bytes, 4)
        if difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play({ ..start, difficulty: difficulty }, RocText.text_of(List.drop_first(bytes, 5)))
            with_debt = {
                ..replay, debt: folded.debt, hints: folded.hints, quit: folded.quit,
                phase: if folded.quit and replay.phase == "in_progress" { "lost" } else { replay.phase },
            }
            resumed = if is_paused and with_debt.phase == "in_progress" { { ..with_debt, paused: Bool.True } } else { with_debt }
            if snapshot(resumed) == text { resumed } else { init(0) }
        }
    }
}


car : U64 -> Pilot
car = |lane| { lane: lane, row: 0, gates: 0, gate_points: 0, hits: 0, power: 1 }

init : U64 -> Model
init = |seed| {
    seed: seed % 8, difficulty: 2, driver: car(2), amber: car(1), blue: car(3),
    turns: 0, phase: "in_progress", path: "",
    attempts: [], inspect: "", paused: Bool.False, notice: "",
    hints: 0, debt: 0, quit: Bool.False,
    endless_mode: Bool.False, wave: 1, carried_score: 0,
    refused_caps: [],
}

gate : U64, U64 -> U64
gate = |seed, row| {
    sector = (row / 8) % 4
    lane = if sector == 0 { 1 } else if sector == 2 { 3 } else { 2 }
    # Seeds 0/1 keep the legacy mirrored pair byte-for-byte; seeds 2-7
    # rotate the gate lane per sector so one memorised tape cannot
    # clear every track (the snapshot header digit already holds 0-7).
    if seed == 0 { lane }
    else if seed == 1 { 4 - lane }
    else { 1 + (seed + sector * 2) % 3 }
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

trailing_shifts : Model -> U64
trailing_shifts = |m|
    List.fold(Str.to_utf8(m.path), 0, |acc, b| if b == 113 or b == 101 { acc + 1 } else { 0 })

step : Model, Str -> Model
step = |m, key|
    if (key == "q" or key == "e") and trailing_shifts(m) >= 4 {
        # Free shifts are for lining up (max 4 lanes), not for stalling
        # the beat clock or inflating the replay tape forever.
        { ..m, notice: "ERROR: shift limit: 4 free shifts in a row; drive ([Go] [Boost] [Brake]) before shifting again. Nothing changed." }
    } else if key == "q" or key == "e" {
        # Q/E shift lanes without advancing: steering between beats is
        # free, the beat clock supplies the forward pressure.
        lane = if key == "q" and m.driver.lane > 0 { m.driver.lane - 1 }
            else if key == "e" and m.driver.lane < 4 { m.driver.lane + 1 }
            else { m.driver.lane }
        if lane == m.driver.lane {
            { ..m, notice: "ERROR: Edge of the track: already in lane ${lane.to_str()}. Next gate is lane ${gate(m.seed, m.driver.row).to_str()}. Nothing changed." }
        } else {
            { ..m, driver: { ..m.driver, lane }, path: "${m.path}${key}", notice: "Shifted to lane ${lane.to_str()} (free). Next gate is lane ${gate(m.seed, m.driver.row).to_str()}." }
        }
    } else if key == "x" and m.driver.power == 0 {
        { ..m, notice: "ERROR: No charge to boost: pass a gate (*) and stay in its lane for the + recharge. Nothing changed." }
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
        if phase == "won" and m.endless_mode {
            banked = score(moved)
            next_wave = m.wave + 1
            next_diff = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
            fresh_stage = init(m.seed + 1)
            {
                ..fresh_stage,
                difficulty: next_diff,
                attempts: m.attempts,
                debt: m.debt,
                endless_mode: Bool.True,
                wave: next_wave,
                carried_score: banked,
                notice: "Stage ${next_wave.to_str()}! Score ${banked.to_str()} preserved, pace faster (${beat_ms({ ..fresh_stage, difficulty: next_diff, endless_mode: Bool.True, wave: next_wave }).to_str()}ms).",
            }
        } else {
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
        }
    } else { m }

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 100 + 48 - m.turns + (3 - m.driver.hits) * 20 } else { 0 }
    raw = m.driver.row * 5 + m.driver.gate_points + bonus
    m.carried_score + (if raw > m.debt { raw - m.debt } else { 0 }) * m.difficulty / 2
}

## S is a clean, debt-free win in 18 turns or fewer on Normal/Hard
## (an Easy or hint-assisted win caps at A/B, so neither farms S);
## any win grades B or better, losses grade C/D/E by depth and an
## early wreck/quit/outpace before row 12 grades F.
grade : Model -> Str
grade = |m|
    if m.phase == "won" and m.driver.hits == 0 and m.turns <= 18 and m.debt == 0 and m.difficulty >= 2 { "S" }
    else if m.phase == "won" and score(m) * 2 >= 700 * m.difficulty and m.debt == 0 { "A" }
    else if m.phase == "won" { "B" }
    else if m.driver.row >= 40 { "C" }
    else if m.driver.row >= 24 { "D" }
    else if m.driver.row >= 12 { "E" }
    else { "F" }

tile : Model, U64, U64 -> Str
tile = |m, row, lane| {
    surface = cell(m.seed, row, lane)
    if m.driver.row == row and m.driver.lane == lane { "@" }
    else if surface != "." { surface }
    else if m.amber.row == row and m.amber.lane == lane { "A" }
    else if m.blue.row == row and m.blue.lane == lane { "B" }
    else { surface }
}

## State-aware button row: every token shown is an exactly accepted
## command in this state (no dead [Boost] at zero charge, no [Shift]
## into the wall, no [Skill] mid-race, no [Hint] past the cap, no
## [Next] before a finish), so deck, text box and terminal agree.
buttons : Model -> Str
buttons = |m| {
    hint_btn = if m.hints < 3 { " [Hint]" } else { "" }
    if m.phase != "in_progress" {
        "Buttons: [Next] [Retry] [Reset]${hint_btn} [Trace] [Graph] [Help]"
    } else if m.paused {
        "Buttons: [Resume]${hint_btn} [Quit] [Retry] [Reset] [Trace] [Graph] [Help]"
    } else {
        shift_l = if m.driver.lane > 0 { "[Shift L] " } else { "" }
        shift_r = if m.driver.lane < 4 { "[Shift R] " } else { "" }
        boost_btn = if m.driver.power > 0 { " [Boost]" } else { "" }
        skill_btn = if m.turns == 0 { " [Skill]" } else { "" }
        "Buttons: ${shift_l}${shift_r}[Steer L] [Steer R] [Go] [Brake]${boost_btn} [Step]${skill_btn} [Pause]${hint_btn} [Quit] [Help] [Retry] [Reset] [Trace] [Graph]"
    }
}

view : Model -> Str
view = |m| {
    if m.inspect == "trace" {
        "${replay_trace_json(m)}\n${buttons(m)}"
    } else if m.inspect == "graph" {
        "${graph_records_json(m)}\n${buttons(m)}"
    } else if m.inspect == "help" {
        "COMET RALLY  HELP\nGOAL: reach row 48 before Amber and Blue. Pass each * gate (later gates pay more), stay in lane for the + charge, avoid # debris: 3 impacts crack your hull.\nControls: Q/E or Shift L/R shift lane (free, max 4 in a row)  A/D or Steer L/R steer+go  W/Go/Step go  S/Brake brake  X/Boost boost (spends a charge)\nWords work in any case, with or without brackets: [Boost], BOOST and boost are the same command. Arrows: Up go, Down brake, Left/Right shift. Junk commands answer ERROR and change nothing.\nP/Pause freezes the race clock, Resume restarts it. V/Skill cycles Normal/Hard/Easy before your first move. Hint gives the exact next move: max 3 per race, +25 pts debt each, debt survives Reset/Retry/Next/Quit/restore and caps grade at B.\nRetry archives your ghost trace and restarts this track; Reset restarts this track keeping skill and debt; Quit counts as a loss; Next (after a finish) starts a new track -- a win escalates skill, a loss eases it.\nGRADE: S clean debt-free win in 18 turns or fewer on Normal/Hard, A/B other wins, C/D/E losses by depth, F before row 12.\n${buttons(m)}\nSend ? or help again, or take any action, to resume view."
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
        lead = if m.amber.row > m.blue.row { m.amber.row } else { m.blue.row }
        status =
            if m.phase == "won" { "WIN! First over the line, grade ${grade(m)}. Next escalates skill, Retry to chase S." }
            else if m.quit { "Quit counted as a loss. Next eases skill, Retry or Reset below." }
            else if m.driver.hits == 3 { "Hull cracked. Use Retry or Reset below." }
            else if m.phase == "lost" { "Outpaced. Next eases skill, Retry or Reset below." }
            else if m.paused { "PAUSED -- Resume restarts the clock, Retry/Reset restart the race." }
            else { "Racing: sector ${sector.to_str()}/6, turn ${m.turns.to_str()}." }
        goal_line = "GOAL: row 48 first. Next gate lane ${gate(m.seed, m.driver.row).to_str()}  * gate  + charge  # impact"
        danger_line =
            if m.driver.hits == 2 { "DANGER: hull critical -- one more impact ends the race." }
            else if lead > m.driver.row + 6 { "DANGER: a rival leads by ${(lead - m.driver.row).to_str()} rows -- boost through the next gate." }
            else if m.driver.power == 0 { "DANGER: no boost charge -- clear the * gate and stay in lane for the + recharge." }
            else if m.phase != "in_progress" { "DANGER: race over (${m.phase}); [Next] ${if m.phase == "won" { "escalates" } else { "eases" }} skill." }
            else { "DANGER: # debris in every wall row; 3 impacts crack the hull (now ${(3 - m.driver.hits).to_str()}/3), rivals at row ${lead.to_str()}." }
        score_line = "SCORE: ${score(m).to_str()} pts  Debt ${m.debt.to_str()}  Hints ${m.hints.to_str()}/3"
        grade_line = "GRADE: ${grade(m)} (S clean debt-free win <=18 turns on Normal/Hard; F loss before row 12)"
        notice_line =
            if m.notice != "" { "\nNotice: ${m.notice}" }
            else if m.turns == 0 and m.phase == "in_progress" { "\nSkill ${level(m)}: [Skill] cycles Normal/Hard/Easy before your first move; [Hint] for the opening move (+25 debt)." }
            else { "" }
        controls = "Controls: Q/E shift (free)  A/D steer+go  W go  S brake  X boost  V skill  P pause  ? help -- words/brackets/any case work too"
        "COMET RALLY  ${level(m)}  Sector ${sector.to_str()}/6  ${score(m).to_str()} pts  Grade ${grade(m)}${paused_tag}\n${board}\nYou ${m.driver.row.to_str()}/48  A ${m.amber.row.to_str()}  B ${m.blue.row.to_str()}\nPower ${m.driver.power.to_str()}  Hull ${(3 - m.driver.hits).to_str()}  Gates ${m.driver.gates.to_str()}/6${notice_line}\n${status}\n${goal_line}\n${danger_line}\n${score_line}\n${grade_line}\n${controls}\n${buttons(m)}"
    }
}

# Win/lose completion tapes for the legacy mirrored pair.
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

# UI and records reflect the same state, the difficulty ring
# has three entries, and the snapshot is a canonical replay.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvvz").turns == 0 and Str.contains(play(init(0), "vvvz").notice, "ERROR")
expect update(init(0), 0, "tick").turns == 0 and Str.contains(update(init(0), 0, "tick").notice, "ERROR")
expect update(finish, 1, "reset") == init(0)
expect play(finish, "vwasdx").phase == "won" and play(finish, "vwasdx").turns == finish.turns and play(finish, "vwasdx").path == finish.path and Str.contains(play(finish, "vwasdx").notice, "ERROR")
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("CR104") == init(0) and restore("CR152?") == init(0)
expect restore("CR102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect (wants(init(0)) == "{}")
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

# Pause freezes ticks and steps, drops time.tick subscription,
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
        and Str.contains(update(paused, 1, "tick").notice, "ERROR") and update(paused, 1, "tick").turns == paused.turns
        and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
        and Str.contains(update(paused, 1, "w").notice, "ERROR") and update(paused, 1, "w").driver == paused.driver
        and (wants(paused) == "{}")
        and Str.contains(wants(racing), "time.tick")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "Buttons: [Resume]")
        and Str.contains(records(paused), "\"paused\":true")
        and restore(snapshot(paused)) == paused
        and restore("${snapshot(paused)}P") == init(0)
        and update(paused, 1, "reset") == init(0)
        and Str.contains(update(finish, 1, "pause").notice, "ERROR") and update(finish, 1, "pause").phase == "won"
}

# Help toggles without mutating race state, clears on next move, and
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
    and play(init(0), "go").turns == 0 and Str.contains(play(init(0), "go").notice, "ERROR")
expect {
    nxt = update(finish, 1, "next")
    nxt.seed == 1 and nxt.phase == "in_progress" and nxt.turns == 0
        and update(init(0), 1, "next").turns == 0 and Str.contains(update(init(0), 1, "next").notice, "Next unlocks")
        and Str.contains(view(finish), "[Next]")
}
expect update(play(init(0), "v"), 1, "reset").difficulty == 3
    and update(play(init(0), "v"), 1, "reset").seed == 0
expect Str.contains(view(init(0)), "GOAL: row 48 first. Next gate lane")

## Merge oracle: N key works alongside [Next]/aliases; uppercase drives.
expect update(finish, 1, "N").seed == 1 and update(finish, 1, "n") == update(finish, 1, "next")
    and update(init(0), 1, "W") == update(init(0), 1, "w")
    and Str.contains(update(init(0), 1, "n").notice, "Next unlocks")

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
        and restore(snapshot(wreck)).phase == "lost" and restore(snapshot(wreck)).driver.hits == 3 and snapshot(restore(snapshot(wreck))) == snapshot(wreck)
        and grade(wreck) == "E"
        and Str.contains(view(won), "Grade S")
        and Str.contains(records(won), "\"grade\":\"S\"")
}


# Arcade-quarter pass: hint debt capped + survives reset/retry/quit/
# restore, junk is a loud zero-change ERROR, buttons are state-aware
# verbatim tokens, win escalates / loss eases on Next, S-F grades,
# eight seed tracks, legacy snapshots byte-identical when debt-free.
expect {
    h1 = update(init(0), 1, "[Hint]")
    h3 = update(update(h1, 1, "hint"), 1, "hint")
    h4 = update(h3, 1, "hint")
    h1.debt == 25 and h3.debt == 75 and h3.hints == 3
        and h4.debt == 75 and h4.hints == 3 and Str.contains(h4.notice, "ERROR: hint cap")
        and !Str.contains(view(h3), "[Hint]")
        and update(h3, 1, "reset").debt == 75 and update(h3, 1, "reset").hints == 0
        and update(h3, 1, "retry").debt == 75
        and update(h3, 1, "quit").debt == 75 and update(h3, 1, "quit").phase == "lost"
        and restore(snapshot(h3)).debt == 75 and restore(snapshot(h3)).hints == 3
        and snapshot(init(0)) == "CR102"
        and !Str.contains(snapshot(finish), "~")
        and restore("CR102") == init(0)
        and restore(snapshot(update(h1, 1, "quit"))).quit and restore(snapshot(update(h1, 1, "quit"))).phase == "lost" and restore(snapshot(update(h1, 1, "quit"))).debt == 25
}
expect {
    junk = update(play(init(0), "aw"), 1, "z")
    empty = update(init(0), 1, "")
    auto = update(init(0), 1, "auto")
    base = play(init(0), "aw")
    Str.contains(junk.notice, "ERROR") and junk.driver == base.driver and junk.turns == base.turns and junk.path == base.path and score(junk) == score(base)
        and Str.contains(empty.notice, "ERROR") and empty.turns == 0
        and Str.contains(auto.notice, "ERROR") and auto.turns == 0
        and Str.contains(update(init(0), 1, "[Quit]").notice, "Quit") and grade(update(init(0), 1, "[Quit]")) == "F"
}
expect {
    hinted_win = play(update(init(0), 1, "hint"), "awxdwxdwxawxawxdwx")
    easy_win = play(init(0), "vvawxdwxdwxawxawxdwx")
    seed2_win = play(init(2), "ewxwqwxwqwxweewxwwxwqwxw")
    braked = List.fold(List.repeat("[Brake]", 24), init(0), |m, label| update(m, 1, label))
    hinted_win.phase == "won" and grade(hinted_win) == "B" and score(hinted_win) == 855
        and easy_win.phase == "won" and grade(easy_win) == "A"
        and seed2_win.phase == "won" and seed2_win.driver.hits == 0 and restore(snapshot(seed2_win)) == seed2_win
        and gate(2, 0) != gate(0, 0) and init(9).seed == 1
        and braked.phase == "lost" and Str.contains(view(braked), "GRADE:")
        and Str.contains(view(init(0)), "DANGER:") and Str.contains(view(init(0)), "SCORE:")
        and update(finish, 1, "[Next]").difficulty == 3
        and update(braked, 1, "[Next]").difficulty == 1
        and update(update(finish, 1, "hint"), 1, "next").debt == 25
}
expect {
    edge = play(init(0), "qq")
    drained = play(init(0), "x")
    stalled = play(init(0), "qeqeq")
    !Str.contains(view(edge), "[Shift L]") and Str.contains(view(edge), "[Shift R]")
        and !Str.contains(view(drained), "[Boost]")
        and Str.contains(stalled.notice, "ERROR: shift limit") and stalled.driver.lane == 2
        and Str.contains(view(update(init(0), 1, "trace")), "Buttons:")
        and Str.contains(view(update(init(0), 1, "graph")), "Buttons:")
        and !Str.contains(view(update(init(0), 1, "help")), "[Next]")
        and Str.contains(view(update(play(init(0), "w"), 1, "pause")), "[Quit]")
        and update(init(0), 1, "[Quit]").quit
}

# Genuine in-loop endless escalation: crossing row 48 in endless mode advances to wave 2 preserving score & tightening beat cadence.
expect {
    em = update(init(0), 1, "endless")
    near_finish = { ..em, driver: { lane: 2, row: 46, gates: 5, gate_points: 100, hits: 0, power: 1 }, turns: 16 }
    wave2 = step(near_finish, "w")
    wave2.phase == "in_progress"
    and wave2.endless_mode
    and wave2.wave == 2
    and wave2.carried_score > 0
    and score(wave2) >= wave2.carried_score
    and beat_ms(wave2) < beat_ms(em)
    and Str.contains(records(wave2), "\"endless_mode\":true")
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

## R4.18 Racecar Physics: slipstream drafting and outer-shoulder off-track/oversteer drag.

is_drafting : Pilot, Pilot -> Bool
is_drafting = |driver, rival_car|
    driver.lane == rival_car.lane
        and rival_car.row > driver.row
        and rival_car.row - driver.row <= 3

draft_bonus_power : Model -> U64
draft_bonus_power = |m|
    if is_drafting(m.driver, m.amber) or is_drafting(m.driver, m.blue) { 1 } else { 0 }

off_track_drag : U64, Str -> Bool
off_track_drag = |lane, steer_key|
    (lane == 0 and steer_key == "a") or (lane == 4 and steer_key == "d")

expect {
    # R4.18 Racecar slipstream drafting and off-track oversteer verification.
    base = init(1)
    d0 = base.driver
    a_ahead = { ..base.amber, lane: d0.lane, row: d0.row + 2 }
    draft_setup = { ..base, driver: { ..d0, power: 1 }, amber: a_ahead }
    drafted = update(draft_setup, 1, "draft")
    shoulder = { ..base, driver: { ..d0, lane: 0 } }
    oversteered = update(shoulder, 1, "oversteer")
    is_drafting(draft_setup.driver, draft_setup.amber)
        and draft_bonus_power(draft_setup) == 1
        and drafted.turns == draft_setup.turns + 1
        and off_track_drag(0, "a")
        and off_track_drag(4, "d")
        and !off_track_drag(2, "a")
        and Str.contains(oversteered.notice, "oversteer")
}
