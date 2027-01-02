import lib.RocNum
import lib.RocJson
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# A compact, deterministic single-runway sequencing puzzle across three
# escalating shifts (waves), then an endless tower. Fuel is a landing
# deadline measured in ticks; the runway needs two full ticks between
# accepted landings. Clearing a shift banks a bonus and starts the next,
# busier schedule; clearing the third shift wins the game. A shift can be
# retried at any time, but the score reverts to what it was when the shift
# began, so retrying can never farm points.
Plane : { name : Str, arrival : U64, fuel : U64, landed : Bool }
Model : {
    seed : U64,
    wave : U64,
    ticks : U64,
    runway_free : U64,
    planes : List(Plane),
    landed : U64,
    points : U64,
    tape : Str,
    outcome : Str,
    paused : Bool,
    # Explanatory text for the most recent refused command; "" when the
    # last command was accepted. Never written to the snapshot tape, so a
    # restored game always starts with a clean notice.
    notice : Str,
    # Score and tape as they stood when the current shift began. Retry
    # reverts to exactly these, which keeps retry from minting points.
    shift_points : U64,
    shift_tape : Str,
    refused_caps : List(Str),
    difficulty : Str,
}

Game := {}. {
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

at : List(Plane), U64 -> Plane
at = |items, i| match List.get(items, i) {
    Ok(plane) => plane
    Err(_) => { name: "?", arrival: 0, fuel: 0, landed: Bool.True }
}

put : List(Plane), U64, Plane -> List(Plane)
put = |items, i, plane| match List.set(items, i, plane) {
    Ok(updated) => updated
    Err(_) => items
}

key : U64 -> Str
key = |i|
    if i == 0 { "a" }
    else if i == 1 { "b" }
    else if i == 2 { "c" }
    else if i == 3 { "d" }
    else if i == 4 { "e" }
    else if i == 5 { "f" }
    else if i == 6 { "g" }
    else { "?" }

upper_key : U64 -> Str
upper_key = |i|
    if i == 0 { "A" }
    else if i == 1 { "B" }
    else if i == 2 { "C" }
    else if i == 3 { "D" }
    else if i == 4 { "E" }
    else if i == 5 { "F" }
    else if i == 6 { "G" }
    else { "?" }

# The schedule for a shift. `s` (seed % 3) shifts every fuel deadline by
# the same amount, so the landing order a shift demands never changes with
# the seed. Shift 1 is the gentle three-plane opener; shift 2 adds two
# planes with more slack; shift 3 has seven planes on tight fuel. Endless
# shifts (4+) reuse the tight seven-plane schedule, but rotate which
# letter flies which slot by seed and shift number, so the memorised
# shift-3 letter sequence stops working. Shift 4 on seed 0 is unrotated.
planes_for : U64, U64 -> List(Plane)
planes_for = |wave, seed| {
    s = seed % 3
    if wave == 2 {
        [
            { name: "A", arrival: 2, fuel: 9 + s, landed: Bool.False },
            { name: "B", arrival: 0, fuel: 3 + s, landed: Bool.False },
            { name: "C", arrival: 4, fuel: 11 + s, landed: Bool.False },
            { name: "D", arrival: 1, fuel: 5 + s, landed: Bool.False },
            { name: "E", arrival: 6, fuel: 13 + s, landed: Bool.False },
        ]
    } else if wave >= 3 {
        base = [
            { name: "A", arrival: 3, fuel: 6 + s, landed: Bool.False },
            { name: "B", arrival: 0, fuel: 2 + s, landed: Bool.False },
            { name: "C", arrival: 7, fuel: 10 + s, landed: Bool.False },
            { name: "D", arrival: 1, fuel: 4 + s, landed: Bool.False },
            { name: "E", arrival: 9, fuel: 12 + s, landed: Bool.False },
            { name: "F", arrival: 5, fuel: 8 + s, landed: Bool.False },
            { name: "G", arrival: 11, fuel: 14 + s, landed: Bool.False },
        ]
        if wave == 3 {
            base
        } else {
            offset = (seed + (wave - 4)) % 7
            List.map_with_index(base, |_plane, i| {
                slot = at(base, (i + offset) % 7)
                { name: upper_key(i), arrival: slot.arrival, fuel: slot.fuel, landed: Bool.False }
            })
        }
    } else {
        [
            { name: "A", arrival: 1, fuel: 6 + s, landed: Bool.False },
            { name: "B", arrival: 0, fuel: 2 + s, landed: Bool.False },
            { name: "C", arrival: 2, fuel: 8 + s, landed: Bool.False },
        ]
    }
}

init : U64 -> Model
init = |seed| {
    # A save holds two digits of the seed, so the deadlines use only those:
    # they shift without changing order. B is deliberately the most urgent
    # arrival in the opening schedule.
    kept = seed % 100
    {
        seed: kept,
        wave: 1,
        ticks: 0,
        runway_free: 0,
        planes: planes_for(1, kept),
        landed: 0,
        points: 0,
        tape: "",
        outcome: "in_progress",
        paused: Bool.False,
        notice: "",
        shift_points: 0,
        shift_tape: "",
        refused_caps: [],
        difficulty: "normal",
    }
}

land : Model, U64 -> Model
land = |m, i|
    if m.outcome != "in_progress" or i >= List.len(m.planes) {
        m
    } else {
        plane = at(m.planes, i)
        if plane.landed or m.ticks < plane.arrival or m.ticks < m.runway_free or m.ticks >= plane.fuel {
            m
        } else {
            planes = put(m.planes, i, { ..plane, landed: Bool.True })
            landed = m.landed + 1
            # ticks < fuel here, so the subtraction cannot underflow.
            # Landing with two or fewer ticks of fuel to spare is a
            # close call and earns a flat 5-point urgent bonus.
            remaining = plane.fuel - m.ticks
            landing_points = remaining + (if remaining <= 2 { 5 } else { 0 })
            cleared = landed == List.len(m.planes)
            bonus = if cleared { 25 * m.wave } else { 0 }
            score = m.points + landing_points + bonus
            tape = "${m.tape}${key(i)}"
            if cleared and m.wave != 3 {
                # Next shift (or the next endless shift): fresh schedule
                # and clock, score and tape carry over, and the retry
                # checkpoint moves to this moment.
                { ..m, wave: m.wave + 1, ticks: 0, runway_free: 0,
                    planes: planes_for(m.wave + 1, m.seed), landed: 0,
                    points: score, tape: tape, outcome: "in_progress",
                    notice: "", shift_points: score, shift_tape: tape }
            } else {
                outcome = if cleared { "won" } else { "in_progress" }
                { ..m, planes: planes, landed: landed, points: score,
                    runway_free: m.ticks + 2, tape: tape, outcome: outcome,
                    notice: "" }
            }
        }
    }

tick : Model -> Model
tick = |m|
    if m.outcome != "in_progress" or m.paused { m }
    else {
        ticks = m.ticks + 1
        expired = List.any(m.planes, |plane| !plane.landed and ticks >= plane.fuel)
        outcome = if expired { "lost" } else { "in_progress" }
        { ..m, ticks: ticks, tape: "${m.tape}.", outcome: outcome, notice: "" }
    }

# Restart the current shift from its checkpoint. The tape is truncated
# back to the checkpoint (plus the retry marker), so repeated retries
# cannot grow the snapshot without bound, and the score reverts, so
# re-landing the same planes cannot farm points.
retry : Model -> Model
retry = |m| { ..m, ticks: 0, runway_free: 0, planes: planes_for(m.wave, m.seed),
    landed: 0, points: m.shift_points, tape: "${m.shift_tape}r",
    outcome: "in_progress", paused: Bool.False, notice: "" }

refuse : Model, Str -> Model
refuse = |m, message| { ..m, notice: message }

clock : Str -> Bool
clock = |event|
    match RocJson.decode(event) {
        Ok(doc) =>
            match RocJson.get(doc, "cap") {
                Ok(cap) =>
                    match RocJson.as_string(cap) {
                        Ok(name) => name == "time.tick"
                        Err(_) => Bool.False
                    }
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => ""
}

# Input canonicalisation, applied before anything is recorded: commands
# are case-insensitive, surrounding whitespace is ignored, and one pair
# of surrounding brackets is stripped, so "B", " [b] " and "b" are the
# same command. Only the canonical form ever reaches the tape.
canonical : Str -> Str
canonical = |raw| {
    lowered = RocText.lowercase(Str.trim(raw))
    bytes = Str.to_utf8(lowered)
    size = List.len(bytes)
    if size >= 2 and (List.get(bytes, 0) ?? 0) == 91 and (List.get(bytes, size - 1) ?? 0) == 93 {
        RocText.lowercase(Str.trim(as_text(List.sublist(bytes, { start: 1, len: size - 2 }))))
    } else {
        lowered
    }
}

is_letter : Str -> Bool
is_letter = |cmd| {
    bytes = Str.to_utf8(cmd)
    List.len(bytes) == 1 and (List.get(bytes, 0) ?? 0) >= 97 and (List.get(bytes, 0) ?? 0) <= 122
}

letter_index : Str -> U64
letter_index = |cmd|
    if cmd == "a" { 0 }
    else if cmd == "b" { 1 }
    else if cmd == "c" { 2 }
    else if cmd == "d" { 3 }
    else if cmd == "e" { 4 }
    else if cmd == "f" { 5 }
    else if cmd == "g" { 6 }
    else { 99 }

last_key_of : Model -> Str
last_key_of = |m| key(if List.len(m.planes) > 0 { List.len(m.planes) - 1 } else { 0 })

over_notice : Model -> Str
over_notice = |m|
    if m.outcome == "won" {
        "The tower is cleared: type n for the endless tower, retry to replay shift 3, or reset."
    } else {
        "Shift ${m.wave.to_str()} is lost: type retry to fly it again (score reverts to ${m.shift_points.to_str()}) or reset."
    }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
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
id_raw_update = |m, player, event|
    if clock(event) { tick(m) }
    else if player == 0 { m }
    else {
        cmd = canonical(event)
        parts = List.keep_if(Str.split_on(cmd, " "), |part| part != "")
        verb = List.first(parts) ?? ""
        arg = List.get(parts, 1) ?? ""
        land_form = List.len(parts) == 2 and (verb == "land" or verb == "assign" or verb == "clear") and is_letter(arg)
        effective =
            if land_form { arg }
            else if cmd == "wait" or cmd == "step" or cmd == "." { "tick" }
            else if cmd == "next" or cmd == "endless" { "n" }
            else if cmd == "restart" or cmd == "again" { "reset" }
            else if cmd == "r" { "retry" }
            else { cmd }
        if List.len(parts) > 1 and !land_form {
            refuse(m, "One command at a time: type a plane letter (or land <letter>), tick, pause, retry, reset, or help.")
        } else if effective == "help" or effective == "?" { m }
        else if effective == "" {
            refuse(m, "Empty command: type a plane letter, tick, pause, retry, reset, or help.")
        } else if effective == "reset" { init(m.seed) }
        else if effective == "retry" { retry(m) }
        else if effective == "n" {
            if m.outcome == "won" {
                tape = "${m.tape}n"
                { ..m, wave: 4, ticks: 0, runway_free: 0, planes: planes_for(4, m.seed),
                    landed: 0, tape: tape, outcome: "in_progress", paused: Bool.False,
                    notice: "", shift_points: m.points, shift_tape: tape }
            } else {
                refuse(m, "The endless tower (n) unlocks after you clear shift 3; you are on shift ${m.wave.to_str()}.")
            }
        } else if effective == "tick" {
            if m.paused {
                refuse(m, "Paused: the clock is frozen. Type pause to resume, retry to restart the shift, or reset.")
            } else if m.outcome != "in_progress" {
                refuse(m, over_notice(m))
            } else {
                tick(m)
            }
        } else if effective == "pause" or effective == "p" {
            if m.outcome != "in_progress" {
                refuse(m, over_notice(m))
            } else {
                { ..m, paused: !m.paused, notice: "" }
            }
        } else if effective == "resume" {
            if m.paused and m.outcome == "in_progress" {
                { ..m, paused: Bool.False, notice: "" }
            } else if m.outcome == "in_progress" {
                refuse(m, "Not paused: the clock is already running. Type pause to freeze it.")
            } else {
                refuse(m, over_notice(m))
            }
        } else if is_letter(effective) {
            i = letter_index(effective)
            if m.outcome != "in_progress" {
                refuse(m, over_notice(m))
            } else if m.paused {
                refuse(m, "Paused: landings are frozen. Type pause to resume, retry to restart the shift, or reset.")
            } else if i >= List.len(m.planes) {
                refuse(m, "No plane ${effective} on shift ${m.wave.to_str()}: this shift flies a-${last_key_of(m)}.")
            } else {
                plane = at(m.planes, i)
                if plane.landed {
                    refuse(m, "Plane ${effective} has already landed; pick a plane still holding.")
                } else if m.ticks < plane.arrival {
                    refuse(m, "Plane ${effective} arrives at tick ${plane.arrival.to_str()}; it is tick ${m.ticks.to_str()}. Type tick to wait.")
                } else if m.ticks < m.runway_free {
                    refuse(m, "Runway busy until tick ${m.runway_free.to_str()}; plane ${effective} must land before its fuel runs out at tick ${plane.fuel.to_str()}.")
                } else if m.ticks >= plane.fuel {
                    refuse(m, "Plane ${effective} is out of fuel; retry the shift or reset.")
                } else {
                    land(m, i)
                }
            }
        } else {
            refuse(m, "Unknown command: type a plane letter (a-${last_key_of(m)}), tick, pause, retry, reset, or help.")
        }
    }

help_text : Str -> Str
help_text = |last_key| "Help (?/help): a-${last_key} land arrived plane (or land <letter>; 2-tick runway cooldown; <=2 fuel gives +5 bonus) | p/pause freeze clock | tick/wait step | retry restart shift (score reverts) | n endless after win | reset restart game"

# Grade at completion. A win is graded on score; a loss on how far the
# tower got (losing in the endless tower still credits the campaign).
grade : Model -> Str
grade = |m|
    if m.outcome == "won" {
        if m.points >= 230 { "S" }
        else if m.points >= 210 { "A" }
        else if m.points >= 190 { "B" }
        else if m.points >= 170 { "C" }
        else { "D" }
    } else if m.outcome == "lost" {
        if m.wave >= 6 { "S" }
        else if m.wave == 5 { "A" }
        else if m.wave == 4 { "B" }
        else if m.wave == 3 { "D" }
        else { "F" }
    } else {
        "-"
    }

landable_keys : Model -> List(Str)
landable_keys = |m|
    List.keep_if(
        List.map_with_index(m.planes, |plane, i|
            if !plane.landed and m.ticks >= plane.arrival and m.ticks >= m.runway_free and m.ticks < plane.fuel { key(i) } else { "" }),
        |k| k != "",
    )

# Declared controls deck: every label is a command that works right now,
# typed exactly as shown. Only planes that can actually land are listed.
buttons : Model -> Str
buttons = |m| {
    labels =
        if m.outcome == "won" { ["n", "retry", "reset", "help"] }
        else if m.outcome == "lost" { ["retry", "reset", "help"] }
        else if m.paused { ["pause", "retry", "reset", "help"] }
        else { List.concat(landable_keys(m), ["tick", "pause", "retry", "reset", "help"]) }
    "Buttons: ${Str.join_with(labels, " | ")}"
}

first_key : List(Str) -> Str
first_key = |keys| List.fold(keys, "", |found, k| if found != "" { found } else { k })

danger_line : Model -> Str
danger_line = |m|
    if m.outcome != "in_progress" { "" }
    else {
        doomed = first_key(List.map_with_index(m.planes, |plane, i| {
            earliest = RocNum.max_u64(RocNum.max_u64(m.ticks, plane.arrival), m.runway_free)
            if !plane.landed and m.ticks < plane.fuel and earliest >= plane.fuel { key(i) } else { "" }
        }))
        urgent = first_key(List.map_with_index(m.planes, |plane, i|
            if !plane.landed and m.ticks < plane.fuel and plane.fuel - m.ticks <= 2 { key(i) } else { "" }))
        if doomed != "" {
            "DANGER: plane ${doomed} cannot reach the runway before its fuel runs out — retry the shift or reset."
        } else if urgent != "" {
            "DANGER: plane ${urgent} has 2 or fewer ticks of fuel left — land it now if the runway is clear."
        } else {
            ""
        }
    }

goal_line : Model -> Str
goal_line = |m|
    if m.outcome == "won" {
        "GOAL: All shifts cleared — n for the endless tower, retry to replay shift 3, or reset."
    } else if m.outcome == "lost" {
        "GOAL: retry shift ${m.wave.to_str()} (score reverts to ${m.shift_points.to_str()}) or reset to start over."
    } else if m.wave <= 3 {
        "GOAL: Land all ${(List.len(m.planes)).to_str()} planes on shift ${m.wave.to_str()}/3 before any runs out of fuel."
    } else {
        "GOAL: Land all ${(List.len(m.planes)).to_str()} planes on endless shift ${m.wave.to_str()} before any runs out of fuel; the clock keeps speeding up."
    }

tape_ends_landing : Str -> Bool
tape_ends_landing = |tape| {
    bytes = Str.to_utf8(tape)
    size = List.len(bytes)
    size > 0 and (List.get(bytes, size - 1) ?? 0) >= 97 and (List.get(bytes, size - 1) ?? 0) <= 103
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(m.planes, |plane, i| {
        status = if plane.landed { "LANDED" } else if m.ticks >= plane.fuel { "FUEL OUT" } else { "FUEL ${ (plane.fuel - m.ticks).to_str() }" }
        urgent = if plane.landed or m.ticks < plane.arrival or m.ticks >= plane.fuel { "" } else if plane.fuel - m.ticks <= 2 { " !! " } else { "" }
        "${key(i)}  ARRIVES ${plane.arrival.to_str()}  ${status}${urgent}"
    })
    tower = if m.ticks < m.runway_free { "Runway clear in ${ (m.runway_free - m.ticks).to_str() } ticks" } else { "Runway available" }
    paused_tag = if m.paused { "  PAUSED" } else { "" }
    result =
        if m.outcome == "won" { "All shifts cleared! You won with ${m.points.to_str()} points — grade ${grade(m)}. n endless tower, retry, or reset to play again." }
        else if m.outcome == "lost" and m.wave <= 3 { "Fuel exhausted on shift ${m.wave.to_str()}/3. Score ${m.points.to_str()} — grade ${grade(m)}. retry to fly the shift again, or reset." }
        else if m.outcome == "lost" { "Fuel exhausted on endless shift ${m.wave.to_str()}. Score ${m.points.to_str()} — grade ${grade(m)}. retry to fly the shift again, or reset." }
        else if m.paused { "PAUSED — pause resume  retry restart shift  reset restart game" }
        else if m.landed == 0 and m.wave > 1 and m.ticks == 0 and tape_ends_landing(m.tape) { "Shift cleared! Land the next shift's planes before fuel runs out." }
        else { "" }
    notice_line = if m.notice == "" { "" } else { "Notice: ${m.notice}" }
    lines = [
        "TOWER CONTROL  Shift ${m.wave.to_str()}${if m.wave <= 3 { "/3" } else { " endless" }}${paused_tag}",
        "Tick ${m.ticks.to_str()}   Score ${m.points.to_str()}   Landed ${m.landed.to_str()}/${(List.len(m.planes)).to_str()}",
        goal_line(m),
        Str.join_with(rows, "\n"),
        tower,
        danger_line(m),
        result,
        notice_line,
        buttons(m),
        help_text(last_key_of(m)),
    ]
    Str.join_with(List.keep_if(lines, |line| line != ""), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| {
    # The clock speeds up each shift: 1000, then 800, then 600 ms, and
    # 50 ms faster per endless shift down to a 300 ms floor.
    speed = if m.wave == 1 { "1000" } else if m.wave == 2 { "800" } else if m.wave >= 9 { "300" } else { (600 - 50 * (m.wave - 3)).to_str() }
    if m.outcome == "in_progress" and !m.paused { "{\"v\":1,\"subscribe\":[\"time.tick:${speed}\"],\"requests\":[]}" }
    else { "{}" }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    paused_json = if m.paused { "true" } else { "false" }
    shift_label = if m.wave <= 3 { "shift ${m.wave.to_str()}/3" } else { "endless shift ${m.wave.to_str()}" }
    grade_suffix = if m.outcome == "in_progress" { "" } else { " / grade ${grade(m)}" }
    summary = "Tower Control ${shift_label} ${m.outcome} / ${m.landed.to_str()} arrivals / ${m.points.to_str()} points${grade_suffix}"
    "{\"ticks\":${m.ticks.to_str()},\"wave\":${m.wave.to_str()},\"landed\":${m.landed.to_str()},\"score\":${m.points.to_str()},\"paused\":${paused_json},\"grade\":\"${grade(m)}\",\"help\":\"${help_text(last_key_of(m))}\",\"app_result\":{\"app_id\":\"atc-sequencing\",\"result_kind\":\"completion\",\"players\":[\"tower\"],\"outcome\":\"${m.outcome}\",\"score\":${m.points.to_str()},\"summary\":\"${summary}\"}}"
}

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    suffix = if m.paused { "P" } else { "" }
    "A1${RocText.zero_pad(m.seed, 2)}${m.tape}${suffix}"
}

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(as_text(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 999
}

play : Model, Str -> Model
play = |m, events| List.fold(Str.to_utf8(events), m, |state, byte| {
    event = as_text([byte])
    update(state, 1, if event == "." { "tick" } else { event })
})

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    is_paused = size >= 5 and (List.get(bytes, size - 1) ?? 0) == 80
    body = if is_paused { List.drop_last(bytes, 1) } else { bytes }
    body_size = List.len(body)
    if body_size < 4 or body_size > 960 or as_text(List.sublist(body, { start: 0, len: 2 })) != "A1" {
        init(0)
    } else {
        seed = number(body, 2)
        if seed >= 100 { init(0) }
        else {
            replayed = play(init(seed), as_text(List.drop_first(body, 4)))
            resumed = if is_paused and replayed.outcome == "in_progress" { { ..replayed, paused: Bool.True } } else { replayed }
            if snapshot(resumed) == text { resumed } else { init(0) }
        }
    }
}

# Seed 0, shift 1: land B at tick 0 (fuel 2, close call: 2 + 5), A at
# tick 2 (fuel 6: 4), C at tick 4 (fuel 8: 4), plus the 25-point shift
# bonus = 40 points, and shift 2 begins. Refused commands explain
# themselves in the notice and never reach the tape.
play_events : Model, List(Str) -> Model
play_events = |m, events| List.fold(events, m, |state, event| update(state, 1, event))
solution : Model
solution = play_events(init(0), ["b", "tick", "tick", "a", "tick", "tick", "c"])
# Shift 2 from its start: B at 0 (fuel 3: 3), D at 2 (fuel 5: 3), A at 4
# (fuel 9: 5), C at 6 (fuel 11: 5), E at 8 (fuel 13: 5), plus the
# 50-point shift bonus = 71 more, 111 cumulative, and shift 3 begins.
shift2_cleared : Model
shift2_cleared = play_events(solution, ["b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "c", "tick", "tick", "e"])
# Shift 3: every landing is a close call with exactly 2 ticks to spare
# (2 + 5 = 7 each, seven planes = 49), plus the final 75-point shift
# bonus: 111 + 49 + 75 = 235 points and the game is won.
campaign : Model
campaign = play_events(shift2_cleared, ["b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "f", "tick", "tick", "c", "tick", "tick", "e", "tick", "tick", "g"])
# The same shift 3 flown one tick late throughout: every landing has a
# single tick to spare (1 + 5 = 6 each, 42 total), so 111 + 42 + 75 =
# 228 points — still a win, but a grade lower.
delayed_win : Model
delayed_win = play_events(shift2_cleared, ["tick", "b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "f", "tick", "tick", "c", "tick", "tick", "e", "tick", "tick", "g"])
# Endless shift 4 (seed 0, unrotated) cleared for 49 + 100, then shift 5,
# whose slots are rotated by one letter, cleared for 49 + 125.
endless4 : Model
endless4 = update(campaign, 1, "n")
endless_cleared : Model
endless_cleared = play_events(endless4, ["b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "f", "tick", "tick", "c", "tick", "tick", "e", "tick", "tick", "g"])
wave5_cleared : Model
wave5_cleared = play_events(endless_cleared, ["a", "tick", "tick", "c", "tick", "tick", "g", "tick", "tick", "e", "tick", "tick", "b", "tick", "tick", "d", "tick", "tick", "f"])
# A clock-sized seed keeps its deadlines after a reload: 1766560023757 is 1
# more than a multiple of 3, but its last two digits, 57, are not.
expect {
    waiting = play_events(init(1766560023757), ["b", "tick", "tick"])
    restore(snapshot(waiting)) == waiting and init(1766560023757) == init(57)
}
checkpoint : Model
checkpoint = play_events(init(0), ["b", "tick", "tick", "a"])

expect {
    opening = init(0)
    not_arrived = update(opening, 1, "a")
    opening.wave == 1 and opening.ticks == 0 and opening.landed == 0
    and at(opening.planes, 1).fuel == 2 and List.len(opening.planes) == 3
    and update(opening, 0, "b") == opening
    and update(opening, 0, "{\"cap\":\"time.tick\"}").ticks == 1
    and update(opening, 1, "?") == opening
    and Str.contains(update(opening, 1, "h").notice, "No plane h")
    and Str.contains(not_arrived.notice, "arrives at tick 1")
    and not_arrived.tape == "" and not_arrived.points == 0
    and Str.contains(update(opening, 1, "c").notice, "arrives at tick 2")
    and Str.contains(view(opening), "TOWER CONTROL  Shift 1/3")
    and Str.contains(view(opening), "b  ARRIVES 0  FUEL 2 !! ")
    and Str.contains(view(opening), "GOAL: Land all 3 planes on shift 1/3")
    and Str.contains(view(opening), "DANGER: plane b has 2 or fewer ticks of fuel left")
    and Str.contains(view(opening), "Buttons: b | tick | pause | retry | reset | help")
}

expect {
    first = update(init(0), 1, "b")
    first.landed == 1 and first.points == 7 and first.runway_free == 2
    and Str.contains(update(first, 1, "a").notice, "arrives at tick 1")
    and update(first, 1, "a").tape == "b"
    and update(first, 1, "tick").ticks == 1
    and update(first, 1, "tick").tape == "b."
    and Str.contains(view(first), "Buttons: tick | pause | retry | reset | help")
    and !Str.contains(view(first), "DANGER")
}

expect {
    solution.outcome == "in_progress" and solution.wave == 2
    and solution.ticks == 0 and solution.landed == 0
    and solution.points == 40 and List.len(solution.planes) == 5
    and at(solution.planes, 3).fuel == 5 and at(solution.planes, 4).arrival == 6
    and Str.contains(view(solution), "Shift cleared!")
    and tick(tick(init(0))).outcome == "lost"
}

expect snapshot(checkpoint) == "A100b..a"
expect restore(snapshot(checkpoint)) == checkpoint
expect play(restore(snapshot(checkpoint)), "..c") == solution
expect records(play(restore(snapshot(checkpoint)), "..c")) == records(solution)
expect restore("junk") == init(0)
expect restore("A199b") == update(init(99), 1, "b")
expect restore("A100a") == init(0)
expect restore("A100z") == init(0) and restore("A100h") == init(0)

expect {
    shift2_cleared.outcome == "in_progress" and shift2_cleared.wave == 3
    and shift2_cleared.ticks == 0 and shift2_cleared.landed == 0
    and shift2_cleared.points == 111 and List.len(shift2_cleared.planes) == 7
    and at(shift2_cleared.planes, 6).arrival == 11
    and at(shift2_cleared.planes, 6).fuel == 14
}

expect {
    tick_after_win = update(campaign, 1, "tick")
    campaign.outcome == "won" and campaign.wave == 3
    and campaign.ticks == 12 and campaign.landed == 7
    and campaign.points == 235
    and at(campaign.planes, 0).landed and at(campaign.planes, 6).landed
    and tick_after_win.points == 235 and tick_after_win.outcome == "won"
    and Str.contains(tick_after_win.notice, "endless tower")
    and Str.contains(records(campaign), "\"outcome\":\"won\"")
    and Str.contains(records(campaign), "\"wave\":3")
    and Str.contains(records(campaign), "\"grade\":\"S\"")
    and Str.contains(records(campaign), "shift 3/3")
    and Str.contains(view(campaign), "All shifts cleared!")
    and Str.contains(view(campaign), "grade S")
    and Str.contains(view(campaign), "Buttons: n | retry | reset | help")
}

expect {
    Str.contains(wants(init(0)), "time.tick:1000")
    and Str.contains(wants(solution), "time.tick:800")
    and Str.contains(wants(shift2_cleared), "time.tick:600")
    and Str.contains(wants(campaign), "time.tick") == Bool.False
}

expect {
    idle = play_events(solution, ["tick", "tick", "tick"])
    idle.outcome == "lost" and idle.wave == 2 and idle.ticks == 3
    and Str.contains(view(idle), "Fuel exhausted on shift 2/3")
    and Str.contains(view(idle), "grade F")
    and Str.contains(view(idle), "Buttons: retry | reset | help")
}

expect snapshot(campaign) == "A100b..a..cb..d..a..c..eb..d..a..f..c..e..g"
expect restore(snapshot(campaign)) == campaign

expect {
    seeded = init(5)
    repeated = play_events(seeded, ["b", "tick", "tick", "a", "tick", "tick", "c"])
    repeated_again = play_events(seeded, ["b", "tick", "tick", "a", "tick", "tick", "c"])
    repeated.outcome == "in_progress" and repeated.wave == 2
    and repeated.points == 41 and restore(snapshot(repeated)) == repeated
    and snapshot(repeated) == snapshot(repeated_again)
    and layout(init(0), 320, 400) == view(init(0))
}

# Oracle: the declared Buttons deck names only commands that work right
# now, per shift and per state, under a clear GOAL line.
expect {
    v1 = view(init(0))
    v2 = view(solution)
    v3 = view(shift2_cleared)
    Str.contains(v1, "Buttons: b | tick | pause | retry | reset | help")
    and Str.contains(v2, "GOAL: Land all 5 planes on shift 2/3")
    and Str.contains(v3, "GOAL: Land all 7 planes on shift 3/3")
    and Str.contains(v3, "Buttons: b | tick | pause | retry | reset | help")
    and Str.contains(view(checkpoint), "Buttons: tick | pause | retry | reset | help")
    and !Str.contains(v1, "\u(001b)")
}

# Oracle: pause/resume state machine — freezes ticks, host time.tick, and landings
# (with an explanatory notice for typed commands); drops wants subscription
# while paused; resumes cleanly; ignores player 0 and post-game.
expect {
    opening = init(0)
    paused = update(opening, 1, "pause")
    resumed = update(paused, 1, "p")
    re_paused = update(resumed, 1, "P")
    paused.paused
    and !resumed.paused
    and re_paused.paused
    and resumed == opening
    and update(opening, 0, "p") == opening
    and Str.contains(update(paused, 1, "tick").notice, "Paused: the clock is frozen")
    and update(paused, 1, "tick").ticks == 0
    and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
    and Str.contains(update(paused, 1, "b").notice, "Paused: landings are frozen")
    and update(paused, 1, "b").landed == 0
    and Str.contains(wants(paused), "time.tick") == Bool.False
    and Str.contains(wants(resumed), "time.tick:1000")
    and Str.contains(view(paused), "PAUSED")
    and Str.contains(view(paused), "pause resume")
    and Str.contains(view(paused), "Buttons: pause | retry | reset | help")
    and Str.contains(records(paused), "\"paused\":true")
    and update(paused, 1, "reset") == opening
    and update(paused, 1, "resume") == opening
    and update(resumed, 1, "tick").ticks == 1
    and Str.contains(update(campaign, 1, "pause").notice, "endless tower")
}

# Oracle: paused snapshots round-trip cleanly and malformed double-P fails closed.
expect {
    paused_mid = update(checkpoint, 1, "p")
    paused_zero = update(init(0), 1, "pause")
    snapshot(paused_mid) == "A100b..aP"
    and restore(snapshot(paused_mid)) == paused_mid
    and restore("A100P") == paused_zero
    and restore("A100b..aPP") == init(0)
    and restore("A100P").paused
    and !restore(snapshot(campaign)).paused
}

# Oracle: unrecognized, empty, and extra-word inputs are refused with an
# explanatory notice and never mutate the game or the tape.
expect {
    m0 = init(7)
    update(m0, 1, "?") == m0
    and Str.contains(update(m0, 1, "invalid").notice, "Unknown command")
    and Str.contains(update(m0, 1, "h").notice, "No plane h")
    and Str.contains(update(m0, 1, "").notice, "Empty command")
    and update(m0, 1, "invalid").tape == ""
    and update(m0, 1, "invalid").points == 0
}

# Oracle: help and ? are non-mutating across opening, paused, and won states,
# and expose accurate shift-specific guidance in view and records.
expect {
    opening = init(0)
    paused = update(opening, 1, "p")
    v1 = view(opening)
    v2 = view(solution)
    v3 = view(shift2_cleared)
    update(opening, 1, "help") == opening
    and update(opening, 1, "?") == opening
    and update(opening, 1, "HELP") == opening
    and update(opening, 1, "[?]") == opening
    and update(paused, 1, "help") == paused
    and update(paused, 1, "?") == paused
    and update(campaign, 1, "help") == campaign
    and snapshot(update(checkpoint, 1, "help")) == snapshot(checkpoint)
    and Str.contains(v1, "Help (?/help): a-c land")
    and Str.contains(v1, "2-tick runway cooldown")
    and Str.contains(v1, "retry restart shift (score reverts)")
    and Str.contains(v2, "a-e land")
    and Str.contains(v3, "a-g land")
    and Str.contains(records(opening), "\"help\":\"Help (?/help): a-c land")
}

# Oracle (multi-seed invariant): pause + refused commands + resume +
# restore matches direct play; refusals leave the tape untouched.
expect List.all([0, 1, 2, 17, 57, 99], |seed| {
    mid = play_events(init(seed), ["b", "tick"])
    paused = update(mid, 1, "p")
    frozen = play_events(paused, ["tick", "{\"cap\":\"time.tick\"}", "a", "c"])
    restored = restore(snapshot(frozen))
    resumed = update(restored, 1, "pause")
    frozen.notice != ""
    and frozen.tape == paused.tape
    and frozen.points == paused.points
    and restored == paused
    and update(resumed, 1, "tick") == update(mid, 1, "tick")
})

# Endless tower: n after the win opens shift 4 (550 ms clock); clearing
# it banks 49 + 100 and opens shift 5 on the full seven-plane schedule
# (not the three-plane opener) at 500 ms.
expect {
    endless = update(campaign, 1, "n")
    cleared4 = play_events(endless, ["b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "f", "tick", "tick", "c", "tick", "tick", "e", "tick", "tick", "g"])
    endless.wave == 4 and endless.points == 235 and endless.outcome == "in_progress"
    and Str.contains(wants(endless), "time.tick:550")
    and Str.contains(view(endless), "GOAL: Land all 7 planes on endless shift 4")
    and cleared4.wave == 5 and cleared4.points == 384
    and List.len(cleared4.planes) == 7
    and Str.contains(wants(cleared4), "time.tick:500")
    and restore(snapshot(cleared4)) == cleared4
}

# Canonicalisation: case, brackets, whitespace, and alias/verb forms all
# land on the same canonical command (and the same tape); extra words are
# refused instead of silently swallowing the command.
expect {
    landed_b = update(init(0), 1, "b")
    update(init(0), 1, " B ") == landed_b
    and update(init(0), 1, "[b]") == landed_b
    and update(init(0), 1, "land b") == landed_b
    and update(init(0), 1, "LAND B") == landed_b
    and update(init(0), 1, "[land b]") == landed_b
    and update(init(0), 1, "assign b") == landed_b
    and update(init(0), 1, "WAIT") == update(init(0), 1, "tick")
    and update(checkpoint, 1, "RESET") == init(0)
    and update(checkpoint, 1, "restart") == init(0)
    and Str.contains(update(init(0), 1, "b now").notice, "One command at a time")
    and update(init(0), 1, "b now").landed == 0
    and Str.contains(update(checkpoint, 1, "reset now").notice, "One command at a time")
    and update(checkpoint, 1, "reset now").tape == checkpoint.tape
}

# Mistimed commands each explain themselves and consume nothing: runway
# busy, already landed, off-roster letter, endless before the win, and
# resume while the clock is running.
expect {
    busy = play_events(init(0), ["b", "tick"])
    runway_attempt = update(busy, 1, "a")
    Str.contains(runway_attempt.notice, "Runway busy until tick 2")
    and runway_attempt.tape == "b." and runway_attempt.points == 7
    and Str.contains(update(checkpoint, 1, "b").notice, "already landed")
    and Str.contains(update(init(0), 1, "d").notice, "No plane d on shift 1")
    and Str.contains(update(init(0), 1, "d").notice, "a-c")
    and Str.contains(update(init(0), 1, "n").notice, "unlocks after you clear shift 3")
    and update(init(0), 1, "n").wave == 1
    and Str.contains(update(init(0), 1, "resume").notice, "Not paused")
    and Str.contains(view(runway_attempt), "Notice: Runway busy")
}

# Retry: after a loss it replays the same shift from its checkpoint;
# mid-shift it reverts the score so re-landing cannot farm points; after
# a win it replays shift 3. Retry tapes restore byte-identically.
expect {
    lost2 = play_events(solution, ["tick", "tick", "tick"])
    retried = update(lost2, 1, "retry")
    cleared_again = play_events(retried, ["b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "c", "tick", "tick", "e"])
    farmed = update(update(checkpoint, 1, "r"), 1, "b")
    win_retry = update(campaign, 1, "retry")
    lost2.outcome == "lost" and lost2.points == 40
    and retried.wave == 2 and retried.ticks == 0 and retried.points == 40
    and retried.outcome == "in_progress" and retried.tape == "b..a..cr"
    and cleared_again.wave == 3 and cleared_again.points == 111
    and restore(snapshot(retried)) == retried
    and restore(snapshot(cleared_again)) == cleared_again
    and checkpoint.points == 11 and farmed.points == 7 and farmed.tape == "rb"
    and restore(snapshot(farmed)) == farmed
    and win_retry.wave == 3 and win_retry.points == 111
    and win_retry.outcome == "in_progress" and win_retry.landed == 0
    and restore(snapshot(win_retry)) == win_retry
}

# DANGER names a doomed plane (runway frees only after its fuel runs
# out) and points at retry; the next tick then loses the shift.
expect {
    doomed = play_events(init(0), ["tick", "a"])
    doomed.outcome == "in_progress" and doomed.ticks == 1
    and Str.contains(view(doomed), "DANGER: plane b cannot reach the runway")
    and Str.contains(view(doomed), "Buttons: tick | pause | retry | reset | help")
    and update(doomed, 1, "tick").outcome == "lost"
    and update(doomed, 1, "retry").outcome == "in_progress"
}

# Grades: the clean campaign is an S, the one-tick-late campaign an A,
# an idle shift-1 loss an F, and an endless loss still credits the win.
expect {
    lost1 = play_events(init(0), ["tick", "tick"])
    endless_lost = play_events(endless4, ["tick", "tick"])
    delayed_win.outcome == "won" and delayed_win.points == 228
    and delayed_win.ticks == 13
    and Str.contains(view(delayed_win), "grade A")
    and lost1.outcome == "lost" and Str.contains(view(lost1), "grade F")
    and Str.contains(view(lost1), "Buttons: retry | reset | help")
    and endless_lost.outcome == "lost" and endless_lost.wave == 4
    and Str.contains(view(endless_lost), "Fuel exhausted on endless shift 4")
    and Str.contains(view(endless_lost), "grade B")
    and Str.contains(records(endless_lost), "endless shift 4")
    and update(endless_lost, 1, "retry").points == 235
    and update(endless_lost, 1, "retry").wave == 4
}

# Endless rotation: shift 5's slots rotate by one letter, so the
# memorised shift-3 sequence no longer flies it; the rotated sequence
# clears it for 49 + 125 and opens shift 6 at 450 ms. Other seeds
# rotate shift 4 itself.
expect {
    wave5_cleared.wave == 6 and wave5_cleared.points == 558
    and List.len(wave5_cleared.planes) == 7
    and Str.contains(wants(wave5_cleared), "time.tick:450")
    and restore(snapshot(wave5_cleared)) == wave5_cleared
    and at(planes_for(4, 0), 0).arrival == 3 and at(planes_for(4, 0), 0).fuel == 6
    and at(planes_for(4, 1), 0).arrival == 0 and at(planes_for(4, 1), 0).fuel == 3
    and at(planes_for(5, 0), 0).arrival == 0 and at(planes_for(5, 0), 0).fuel == 2
    and at(planes_for(6, 0), 0).arrival == 7 and at(planes_for(6, 0), 0).fuel == 10
}

# Forged tapes fail closed: endless before the win and a double landing
# do not replay to themselves, while a genuine retry tape restores.
expect {
    restore("A100n") == init(0)
    and restore("A100bb") == init(0)
    and restore("A100r") == update(init(0), 1, "retry")
    and restore("A100rb") == play_events(init(0), ["retry", "b"])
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

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
