import lib.RocCap
import lib.RocJson
import lib.RocText
import kit.Record
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Eight future beats stay visible. A flight command changes lane
# before the bottom objects arrive. A pulse protects two beats.
# Assists are capped and cost score (hint: 3 at -15, pilot: 6 at
# -20) so neither is a free oracle or a one-button autopilot win.
# `debt` is the anti-farm tax: resetting a sweep adds 25 and
# skipping one with next adds 50 (cap 500); hints/pilots/debt carry
# across reset/skip and only refresh when a finished sweep's next
# starts a new one. `notice` and `help` are UI-only feedback: the
# snapshot stores the run, so restoring clears them.
Model : {
    refused_caps : List(Str),
    seed : U64, difficulty : U64, lane : U64, hull : U64, energy : U64,
    field : U64, stars : U64, streak : U64, points : U64,
    turns : U64, phase : Str, path : Str, notice : Str, help : Bool,
    hints : U64, pilots : U64, debt : U64, paused : Bool,
    wave : U64, banked : U64, endless : Bool,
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

wave_beat_ms : Model -> U64
wave_beat_ms = |m| {
    base = if m.difficulty == 1 { 720 } else if m.difficulty == 3 { 420 } else { 540 }
    drop = if m.wave <= 1 { 0 } else { (m.wave - 1) * 40 }
    if base > 200 + drop { base - drop } else { 200 }
}

id_raw_wants : Model -> Str
id_raw_wants = |m| {
    RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress" and !m.paused, wave_beat_ms(m))
}

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

# Text commands and aliases (text box / Quake terminal) map onto the
# same actions as the keys and the Buttons row, so every surface
# plays identically. Input is ASCII-lowercased and space-trimmed
# first, so the button words work verbatim in any case:
# left/right/hold/pulse/pilot/level and hint/next/reset/help.
normalize : Str -> Str
normalize = |key| {
    lowered = List.map(Str.to_utf8(key), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    trimmed = List.fold(lowered, { out: [], pending: Bool.False }, |acc, b|
        if b == 32 or b == 9 {
            if List.is_empty(acc.out) { acc } else { { ..acc, pending: Bool.True } }
        } else if acc.pending {
            { out: List.concat(acc.out, [32, b]), pending: Bool.False }
        } else {
            { ..acc, out: List.append(acc.out, b) }
        })
    RocText.text_of(trimmed.out)
}

is_reset : Str -> Bool
is_reset = |key| key == "reset" or key == "restart" or key == "r"

is_next : Str -> Bool
is_next = |key| key == "next" or key == "continue" or key == "n"

is_hint : Str -> Bool
is_hint = |key| key == "hint" or key == "h"

is_help : Str -> Bool
is_help = |key| key == "help" or key == "?"

is_level : Str -> Bool
is_level = |key| key == "v" or key == "level" or key == "skill"

move_key : Str -> Str
move_key = |key|
    if key == "a" or key == "left" or key == "arrowleft" { "a" }
    else if key == "d" or key == "right" or key == "arrowright" { "d" }
    else if key == "w" or key == "hold" or key == "wait" or key == "tick" or key == "space" or key == "arrowup" { "w" }
    else if key == "x" or key == "pulse" { "x" }
    else if key == "b" or key == "pilot" or key == "auto" { "b" }
    else { "" }

add_debt : U64, U64 -> U64
add_debt = |debt, amount| if debt + amount > 500 { 500 } else { debt + amount }

# Reset retries the same seed at the same level, but it is not a
# free replay: it adds 25 debt and the hint/pilot assists already
# spent stay spent. A won seed cannot be replayed for score at all
# (next escalates instead) and resetting a fresh sweep is refused;
# both refusals are loud ERRORs with zero gameplay change.
reset_model : Model -> Model
reset_model = |m|
    if m.phase == "won" {
        { ..m, notice: "ERROR: sweep won - [next] escalates to a new seed; a won seed cannot be replayed." }
    } else if m.path == "" {
        { ..m, notice: "ERROR: already a fresh sweep - nothing to reset." }
    } else {
        debt = add_debt(m.debt, 25)
        {
            ..init(m.seed), difficulty: m.difficulty,
            hints: m.hints, pilots: m.pilots, debt: debt,
            notice: "NOTICE: reset - same seed, ${level(m)} level, debt now ${debt.to_str()} (-25). Catch 8 stars by beat 36.",
        }
    }

# Next always continues and advances the seed (16 seeds): after a
# win it escalates the level (capped at Hard), after a loss it eases
# one level (floored at Easy), and either finished sweep refreshes
# assists and clears debt. Skipping an unfinished sweep keeps the
# level but adds 50 debt and carries spent assists, so seed-shopping
# and assist-farming both cost score.
next_model : Model -> Model
next_model = |m| {
    seed = (m.seed + 1) % 16
    difficulty = if m.phase == "won" and m.difficulty < 3 { m.difficulty + 1 }
        else if m.phase == "lost" and m.difficulty > 1 { m.difficulty - 1 }
        else { m.difficulty }
    verb = if m.phase == "won" and m.difficulty < 3 { "Escalated to" }
        else if m.phase == "won" { "Next sweep at" }
        else if m.phase == "lost" and m.difficulty > 1 { "Eased to" }
        else if m.phase == "lost" { "New sweep at" }
        else { "Skipped (-50 debt) to a new sweep at" }
    fresh = m.phase != "in_progress"
    {
        ..init(seed), difficulty: difficulty,
        hints: if fresh { 0 } else { m.hints },
        pilots: if fresh { 0 } else { m.pilots },
        debt: if fresh { 0 } else { add_debt(m.debt, 50) },
        notice: "NOTICE: ${verb} ${Record.level_name(difficulty)} (seed ${seed.to_str()}). Catch 8 stars by beat 36.",
    }
}

# Hint names the pilot's move without spending a beat, but only
# three times per sweep chain and at -15 score each.
hint_model : Model -> Model
hint_model = |m|
    if m.phase != "in_progress" {
        { ..m, notice: "ERROR: sweep over - [next] for another sweep, [reset] to retry a loss." }
    } else if m.hints >= 3 {
        { ..m, notice: "ERROR: hints exhausted (3/3 used, -15 each) - steer by the board." }
    } else {
        due = (m.turns / 3 + 1) * 3
        beats = due - m.turns
        action = if pilot(m) == "a" { "steer left (A)" }
            else if pilot(m) == "d" { "steer right (D)" }
            else if pilot(m) == "x" { "fire a pulse (X)" }
            else { "hold position (W)" }
        hints = m.hints + 1
        { ..m, hints: hints, notice: "Hint ${hints.to_str()}/3 (-15): ${action} - next star is column ${(target(m, due) + 1).to_str()} of 7 in ${beats.to_str()} beat(s)." }
    }

# Junk and refused commands are loud ERRORs that change no gameplay
# state (only the transient notice, which snapshots never store).
update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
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
id_raw_update = |m, _pid, raw|
    if Str.starts_with(raw, "{") { button(m, raw) }
    else if RocCap.is_beat(raw) and raw != "tick" {
        # Host clock: idle beats only once the sweep is under way.
        if m.turns > 0 and m.phase == "in_progress" and !m.paused { step(m, "w") } else { m }
    }
    else {
        key = if raw == " " { "hold" } else { normalize(raw) }
        if key == "" {
            { ..m, notice: "ERROR: empty command - try a word from the Buttons row." }
        } else if is_reset(key) { reset_model(m) }
        else if key == "endless" or key == "e" {
            if m.phase == "won" {
                earned = score(m)
                next_seed = (m.seed + 1) % 16
                next_diff = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
                {
                    ..init(next_seed),
                    difficulty: next_diff,
                    hull: m.hull,
                    energy: m.energy,
                    streak: m.streak,
                    wave: m.wave + 1,
                    banked: earned,
                    endless: Bool.True,
                    notice: "Endless wave ${(m.wave + 1).to_str()}! Score ${earned.to_str()} banked, faster sweep.",
                }
            } else {
                { ..m, endless: !m.endless, notice: if !m.endless { "NOTICE: endless mode ON - clearing 8 stars launches the next faster wave." } else { "NOTICE: endless mode OFF." } }
            }
        }
        else if is_next(key) { next_model(m) }
        else if key == "pause" {
            if m.phase != "in_progress" {
                { ..m, notice: "ERROR: sweep over - nothing to pause." }
            } else {
                next_p = !m.paused
                { ..m, paused: next_p, notice: if next_p { "NOTICE: paused - send resume or pause to continue." } else { "NOTICE: resumed." } }
            }
        } else if key == "resume" {
            if m.phase != "in_progress" {
                { ..m, notice: "ERROR: sweep over - nothing to resume." }
            } else {
                { ..m, paused: Bool.False, notice: "NOTICE: resumed." }
            }
        }
        else if is_help(key) {
            { ..m, help: !m.help, notice: if m.help { "NOTICE: help hidden." } else { "NOTICE: help shown below the Buttons row." } }
        }
        else if is_hint(key) { hint_model(m) }
        else if is_level(key) {
            if m.phase != "in_progress" {
                { ..m, notice: "ERROR: sweep over - [next] for another sweep, [reset] to retry a loss." }
            } else if m.path == "" {
                # No transient notice here: difficulty is recorded in
                # the snapshot header, so its feedback is derived in
                # the view (status line at turn 0) and restore
                # equality holds.
                { ..m, difficulty: 1 + m.difficulty % 3, notice: "" }
            } else {
                { ..m, notice: "ERROR: level is locked once the sweep starts - [reset], then level, to change it." }
            }
        }
        else {
            move = move_key(key)
            if move == "" {
                { ..m, notice: "ERROR: unknown command - try left/right/hold/pulse/pilot/level or hint/next/reset/pause/help." }
            } else if m.phase != "in_progress" {
                { ..m, notice: "ERROR: sweep over - [next] for another sweep, [reset] to retry a loss." }
            } else if m.paused {
                { ..m, notice: "ERROR: game is paused - send resume or pause first." }
            } else if move == "b" and m.pilots >= 6 {
                { ..m, notice: "ERROR: pilot exhausted (6/6 used, -20 each) - fly it yourself." }
            } else {
                flown = step(m, move)
                if move == "b" and flown.turns > m.turns {
                    { ..flown, pilots: m.pilots + 1 }
                } else { flown }
            }
        }
    }

# On-screen buttons: a state-aware `Buttons:` row at view line 15
# (goal/board/status lines above it are fixed height; help text
# expands below it). Every label is a verbatim text command, and a
# label is only offered while it would actually do something: no
# [level] once flying, no [pulse] with the shield up or pulses
# spent, no [pilot]/[hint] once assists are exhausted, no [left]/
# [right] into a rail, no [reset] on a fresh or won sweep, and only
# [next]/[help] after a win. A click/tap on a button cell sends the
# same command the keyboard or terminal would, so button play
# replays through the identical tape.
button_live : Model, Str -> Bool
button_live = |m, name|
    if m.phase == "won" { name == "next" or name == "help" }
    else if m.phase == "lost" { name == "next" or name == "reset" or name == "help" }
    else if name == "left" { m.lane > 0 }
    else if name == "right" { m.lane < 6 }
    else if name == "pulse" { m.energy > 0 and m.field == 0 }
    else if name == "pilot" { m.pilots < 6 }
    else if name == "level" { m.path == "" }
    else if name == "hint" { m.hints < 3 }
    else if name == "reset" { m.path != "" }
    else { name == "hold" or name == "next" or name == "help" }

buttons : Model -> List(Str)
buttons = |m| List.keep_if(
    ["left", "hold", "right", "pulse", "pilot", "level", "hint", "next", "reset", "help"],
    |name| button_live(m, name),
)

buttons_row : Model -> Str
buttons_row = |m| "Buttons: ${Str.join_with(List.map(buttons(m), |name| "[${name}]"), " ")}"

# Cell x of a click on the Buttons row (which starts at column 9,
# after "Buttons: ") to the label under it, or "" for a miss.
button_at : Model, U64 -> Str
button_at = |m, x| {
    found = List.fold(buttons(m), { pos: 9, key: "" }, |acc, name| {
        width = List.len(Str.to_utf8(name)) + 2
        hit = x >= acc.pos and x < acc.pos + width
        { pos: acc.pos + width + 1, key: if hit { name } else { acc.key } }
    })
    found.key
}

button : Model, Str -> Model
button = |m, raw| {
    match RocJson.decode(raw) {
        Ok(doc) => {
            is_click = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
            x = RocJson.get_number_u64_or(doc, "x", 255)
            y = RocJson.get_number_u64_or(doc, "y", 255)
            key = if !is_click or y != 15 { "" } else { button_at(m, x) }
            if key != "" { update(m, 1, key) }
            else if is_click and y == 15 { { ..m, notice: "ERROR: no button there - tap a word in the Buttons row." } }
            else { m }
        }
        Err(_) => { ..m, notice: "ERROR: malformed pointer event - no state changed." }
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = score(m).to_str()
    ar_elig_json = if m.hints == 0 and m.pilots == 0 and m.debt == 0 { "true" } else { "false" }
    ar_summary = "Orbit Sweep ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"orbit-sweep\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"turns\":${m.turns.to_str()},\"stars\":${m.stars.to_str()},\"hints\":${m.hints.to_str()},\"debt\":${m.debt.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"turns\":${m.turns.to_str()},\"app_result\":${ar_result}}"
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Only accepted turns enter the replay. The OS2 header stores seed
# (00-15), difficulty, hints, pilots, debt in 25s (00-20) and a
# two-digit checksum over the header and path. The modulus is the
# prime 97 and every coefficient is nonzero mod 97, so editing any
# single header field (assists/debt included) without recomputing
# the checksum always changes it: no field delta in bounds times
# its coefficient is a multiple of 97. (A single mod-10 digit
# aliased, e.g. debt 0 -> 250 added 10 * 13 = 130, invisible mod
# 10.) Restore also replays the path and demands the snapshot
# reproduce itself exactly (canonical form). Legacy OS1 snapshots
# (seed 0-3, difficulty, moves, no assists) still restore, with
# zero hints/pilots/debt. Anything out of bounds or non-canonical
# restores to a fresh sweep.
checksum : Model -> U64
checksum = |m| {
    path_sum = List.fold(Str.to_utf8(m.path), 0, |acc, b| acc + b.to_u64())
    (m.seed * 3 + m.difficulty * 5 + m.hints * 7 + m.pilots * 11 + (m.debt / 25) * 13 + path_sum) % 97
}

snapshot : Model -> Str
snapshot = |m| {
    base = "OS2${RocText.zero_pad(m.seed, 2)}${m.difficulty.to_str()}${m.hints.to_str()}${m.pilots.to_str()}${RocText.zero_pad(m.debt / 25, 2)}${RocText.zero_pad(checksum(m), 2)}${m.path}"
    if m.endless or m.wave > 1 or m.banked > 0 {
        e_flag = if m.endless { "1" } else { "0" }
        "${base}|E${e_flag}:${m.wave.to_str()}:${m.banked.to_str()}:${m.hull.to_str()}:${m.energy.to_str()}"
    } else {
        base
    }
}

digit : List(U8), U64 -> U64
digit = |bytes, offset| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: offset, len: 1 }))) {
    Ok(n) => n
    Err(_) => 0
}

restore : Str -> Model
restore = |raw_text| {
    split = Str.split_on(raw_text, "|E")
    text = List.get(split, 0) ?? raw_text
    has_e = List.len(split) == 2
    e_parts = Str.split_on(List.get(split, 1) ?? "", ":")
    e_flag = has_e and (List.get(e_parts, 0) ?? "0") == "1"
    e_wave = match U64.from_str(List.get(e_parts, 1) ?? "1") {
        Ok(v) => if v == 0 { 1 } else { v }
        Err(_) => 1
    }
    e_banked = match U64.from_str(List.get(e_parts, 2) ?? "0") {
        Ok(v) => v
        Err(_) => 0
    }
    e_hull = match U64.from_str(List.get(e_parts, 3) ?? "3") {
        Ok(v) => if v > 3 { 3 } else { v }
        Err(_) => 3
    }
    e_energy = match U64.from_str(List.get(e_parts, 4) ?? "2") {
        Ok(v) => if v > 3 { 3 } else { v }
        Err(_) => 2
    }
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    if Str.starts_with(text, "OS1") and !has_e {
        seed = digit(bytes, 3)
        difficulty = digit(bytes, 4)
        path = RocText.text_of(List.drop_first(bytes, 5))
        replay = play({ ..init(seed), difficulty: difficulty }, path)
        if size < 5 or size > 41 or seed > 3 or difficulty < 1 or difficulty > 3 or replay.path != path or replay.seed != seed or replay.difficulty != difficulty {
            init(0)
        } else { replay }
    } else if Str.starts_with(text, "OS2") and size >= 12 and size <= 48 {
        seed = digit(bytes, 3) * 10 + digit(bytes, 4)
        difficulty = digit(bytes, 5)
        hints = digit(bytes, 6)
        pilots = digit(bytes, 7)
        debt = (digit(bytes, 8) * 10 + digit(bytes, 9)) * 25
        start = {
            ..init(seed),
            difficulty: difficulty,
            hints: hints,
            pilots: pilots,
            debt: debt,
            wave: if has_e { e_wave } else { 1 },
            banked: if has_e { e_banked } else { 0 },
            endless: e_flag,
            hull: if has_e { e_hull } else { 3 },
            energy: if has_e { e_energy } else { 2 },
        }
        replay = play(start, RocText.text_of(List.drop_first(bytes, 12)))
        if seed > 15 or difficulty < 1 or difficulty > 3 or hints > 3 or pilots > 6 or debt > 500 or snapshot(replay) != raw_text {
            init(0)
        } else { replay }
    } else {
        init(0)
    }
}


init : U64 -> Model
init = |seed| {
    refused_caps: [],
    seed: seed % 16, difficulty: 2, lane: 3, hull: 3, energy: 2,
    field: 0, stars: 0, streak: 0, points: 0, turns: 0, phase: "in_progress", path: "",
    notice: "", help: Bool.False, hints: 0, pilots: 0, debt: 0, paused: Bool.False,
    wave: 1, banked: 0, endless: Bool.False,
}

# The beacon swings from port to starboard. Seed bits reverse the
# first swing, move the beacons one lane toward the rails, and (for
# seeds 4-15) shift the swing phase, so memorising four fields no
# longer covers the game. Seeds 0-3 keep their legacy fields.
target : Model, U64 -> U64
target = |m, t| {
    swing = ((t + 2) / 3 + (m.seed % 2) * 2 + m.seed / 4) % 4
    radius = 2 + (m.seed / 2) % 2
    if swing == 1 { 3 - radius } else if swing == 3 { 3 + radius } else { 3 }
}

# On Hard, the drone also drops debris on the pilot's present
# column before each star. Moving away or pulsing avoids it.
hazard : Model, U64, U64 -> Bool
hazard = |m, t, lane| {
    star = target(m, t)
    left = lane == (star + 3) % 7
    right = lane == (star + 4) % 7
    drone = m.difficulty == 3 and t == m.turns + 1 and t % 3 == 2 and lane == m.lane
    t > m.turns + m.field and (left or (m.difficulty > 1 and right) or drone)
}

lane_after : Model, Str -> U64
lane_after = |m, key|
    if key == "a" and m.lane > 0 { m.lane - 1 }
    else if key == "d" and m.lane < 6 { m.lane + 1 }
    else { m.lane }

move_safe : Model, Str -> Bool
move_safe = |m, key| key == "x" or !hazard(m, m.turns + 1, lane_after(m, key))

# The pilot heads for the beacon, but never knowingly into debris:
# if its first choice lands on a hazard it takes the closest safe
# lane instead, and only spends a pulse when no lane is safe.
pilot : Model -> Str
pilot = |m| {
    goal = target(m, m.turns + 1)
    first = if goal > m.lane { "d" }
        else if goal < m.lane { "a" }
        else if hazard(m, m.turns + 1, m.lane) and m.energy > 0 { "x" }
        else { "w" }
    second = if goal == m.lane { "a" } else { "w" }
    third = if goal > m.lane { "a" } else { "d" }
    if move_safe(m, first) { first }
    else if move_safe(m, second) { second }
    else if move_safe(m, third) { third }
    else if m.energy > 0 and m.field == 0 { "x" }
    else { first }
}

step : Model, Str -> Model
step = |m, input| {
    key = if input == "b" { pilot(m) } else { input }
    pulse = key == "x" and m.energy > 0 and m.field == 0
    if key == "x" and m.energy == 0 {
        { ..m, notice: "ERROR: no pulses left - every 4th star refills one. Steer or hold instead." }
    } else if key == "x" and m.field > 0 {
        { ..m, notice: "ERROR: shield is already up for the next row - steer or hold instead." }
    } else if key == "a" or key == "d" or key == "w" or pulse {
        lane = lane_after(m, key)
        turns = m.turns + 1
        hit = !pulse and hazard(m, turns, lane)
        hull = if hit { m.hull - 1 } else { m.hull }
        due = turns % 3 == 0
        caught = due and lane == target(m, turns)
        stars = if caught { m.stars + 1 } else { m.stars }
        streak = if caught { m.streak + 1 } else if due or hit { 0 } else { m.streak }
        gained = if caught { 100 + m.streak * 5 } else { 0 }
        points = m.points + gained
        energy = if pulse { m.energy - 1 } else if caught and stars % 4 == 0 and m.energy < 3 { m.energy + 1 } else { m.energy }
        phase =
            if stars == 8 { "won" }
            else if hull == 0 or turns == 36 { "lost" }
            else { "in_progress" }
        notice =
            if phase == "won" { "Star 8/8 caught (+${gained.to_str()} pts). [next] escalates to a new seed." }
            else if hull == 0 { "Debris breached the hull. [next] eases to a new seed, [reset] retries (-25 debt)." }
            else if phase == "lost" { "Beat 36 ended with ${stars.to_str()}/8 stars. [next] eases to a new seed, [reset] retries (-25 debt)." }
            else if hit and due and !caught { "Debris hit in column ${(lane + 1).to_str()} and the star was missed - hull ${hull.to_str()}/3, streak broken." }
            else if hit { "Debris hit in column ${(lane + 1).to_str()} - hull ${hull.to_str()}/3, streak broken." }
            else if caught and pulse { "Star ${stars.to_str()}/8 caught (+${gained.to_str()} pts, streak ${streak.to_str()}); pulse shield is up." }
            else if caught { "Star ${stars.to_str()}/8 caught (+${gained.to_str()} pts, streak ${streak.to_str()})." }
            else if due { "Missed the star in column ${(target(m, turns) + 1).to_str()} - streak broken, ${(8 - stars).to_str()} still needed." }
            else if pulse { "Pulse fired - shield covers this row and the next. Pulses left ${energy.to_str()}." }
            else if (key == "a" or key == "d") and lane == m.lane { "Rail - already in column ${(lane + 1).to_str()}; held position for a beat." }
            else { "" }
        if phase == "won" and m.endless {
            win_bonus = 136 - turns + 20 * hull + 10 * energy
            earned = m.banked + points + win_bonus
            next_seed = (m.seed + 1) % 16
            next_diff = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
            {
                ..init(next_seed),
                difficulty: next_diff,
                hull: hull,
                energy: energy,
                streak: streak,
                wave: m.wave + 1,
                banked: earned,
                endless: Bool.True,
                notice: "Star 8/8 caught! Endless wave ${(m.wave + 1).to_str()} - score ${earned.to_str()} banked, faster sweep.",
            }
        } else {
            {
                ..m, lane: lane, hull: hull, stars: stars, streak: streak, points: points,
                turns: turns, energy: energy, field: if pulse { 1 } else { 0 },
                phase: phase, path: "${m.path}${key}", notice: notice,
            }
        }
    } else {
        { ..m, notice: "ERROR: unknown command - try left/right/hold/pulse/pilot/level or hint/next/reset/help." }
    }
}

# Score is star points plus the win bonus, less assist costs and
# anti-farm debt, floored at zero.
score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 136 - m.turns + 20 * m.hull + 10 * m.energy } else { 0 }
    gross = m.banked + m.points + bonus
    penalty = m.hints * 15 + m.pilots * 20 + m.debt
    if gross > penalty { gross - penalty } else { 0 }
}

# Grade S-F: S is a near-perfect unassisted win; a loss with seven
# stars still earns D, anything less is F. "-" while flying.
grade : Model -> Str
grade = |m|
    if m.phase == "won" {
        if score(m) >= 1075 { "S" }
        else if score(m) >= 975 { "A" }
        else if score(m) >= 875 { "B" }
        else if score(m) >= 725 { "C" }
        else { "D" }
    } else if m.phase == "lost" {
        if m.stars >= 7 { "D" } else { "F" }
    } else { "-" }

tile : Model, U64, U64 -> Str
tile = |m, t, lane|
    if t == m.turns { if lane == m.lane { "@" } else { "." } }
    else if t > 36 { "." }
    else if t % 3 == 0 and lane == target(m, t) { "*" }
    else if hazard(m, t, lane) { "!" }
    else { "." }

# Why the sweep is close to lost, or "" when it is not. Star beats
# left counts the multiples of 3 still ahead (12 in a full sweep).
danger_text : Model -> Str
danger_text = |m| {
    needed = if m.stars >= 8 { 0 } else { 8 - m.stars }
    chances = 12 - m.turns / 3
    if m.phase != "in_progress" { "" }
    else if needed > chances { "8 stars are unreachable now (${needed.to_str()} needed, ${chances.to_str()} star beat(s) left) - [next] to skip (-50 debt) or [reset] to retry (-25 debt)." }
    else if m.hull == 1 { "hull at 1/3 - one more debris hit ends the sweep." }
    else if hazard(m, m.turns + 1, m.lane) { "debris lands in your column on the next beat - steer or pulse." }
    else if needed == chances and needed > 0 { "you must catch every remaining star (${needed.to_str()} needed, ${chances.to_str()} star beat(s) left)." }
    else { "" }
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_z, row| {
        cells = List.map_with_index(List.repeat("", 7), |_v, x| tile(m, m.turns + 8 - row, x))
        Str.join_with(cells, " ")
    })
    board = Str.join_with(rows, "\n")
    danger = danger_text(m)
    status = if m.phase == "won" { "WIN! Eight stars rescued - final score ${score(m).to_str()} pts, grade ${grade(m)}. [next] escalates to a new seed." }
        else if m.phase == "lost" and m.hull == 0 { "LOSE: hull breached at ${m.stars.to_str()}/8 stars, score ${score(m).to_str()} pts, grade ${grade(m)}. [next] eases to a new seed, [reset] retries (-25 debt)." }
        else if m.phase == "lost" { "LOSE: storm ended at ${m.stars.to_str()}/8 stars, score ${score(m).to_str()} pts, grade ${grade(m)}. [next] eases to a new seed, [reset] retries (-25 debt)." }
        else if danger != "" and m.notice != "" { "DANGER: ${danger} ${m.notice}" }
        else if danger != "" { "DANGER: ${danger}" }
        else if m.notice != "" { m.notice }
        else if m.streak >= 3 { "Streak x${m.streak.to_str()}! Keep catching." }
        else if m.field > 0 { "Shield covers the next row." }
        else if m.turns == 0 { "Level: ${level(m)} (seed ${m.seed.to_str()}). V cycles Easy/Normal/Hard before launch; your first move starts the clock." }
        else { "Catch * and avoid ! on impact." }
    shield = if m.field > 0 { "up" } else { "down" }
    help_text = if m.help {
        "\nHow to play:\n- Steer A/D (left/right) one column, W (hold/tick) stays, X (pulse) shields two rows.\n- B (pilot, max 6, -20 each) makes one debris-safe move toward the next star; hint (max 3, -15) only suggests it.\n- Stars land every 3rd beat; debris (!) costs 1 hull and breaks your streak.\n- level (V) cycles Easy/Normal/Hard before your first move.\n- next: harder after a win, easier after a loss, -50 debt to skip mid-sweep. reset retries this seed/level at -25 debt; assists stay spent until a finished sweep.\n- Type the Buttons words verbatim (any case) or tap them. Score: 100/star plus streak and win bonuses, less assists/debt. Grade S-F at the end."
    } else { "" }
    legend = "Controls: A/D steer, W hold, X pulse, B pilot, V level, H hint, N next, R reset, pause/resume, ? help - or type the Buttons words"
    "ORBIT SWEEP  ${level(m)}  Seed ${m.seed.to_str()}  Score ${score(m).to_str()} pts  Grade ${grade(m)}\nGOAL: catch 8 stars (*) by beat 36. DANGER: debris (!) costs 1 hull - 3 hits, or beat 36 with under 8 stars, loses.\n${board}\nStars ${m.stars.to_str()}/8  Streak ${m.streak.to_str()}  Beat ${m.turns.to_str()}/36  Time left ${(36 - m.turns).to_str()}\nHull ${m.hull.to_str()}/3  Pulses ${m.energy.to_str()}  Shield ${shield}  Hints ${m.hints.to_str()}/3 (-15)  Pilot ${m.pilots.to_str()}/6 (-20)  Debt ${m.debt.to_str()}\n${status}\n${legend}\n${buttons_row(m)}${help_text}"
}

# Oracle: the eight catches are worth 800 plus 5 * (0 + ... + 7).
# The remaining twelve beats, three hull and two pulses add 192.
finish : Model
finish = play(init(0), "aawddwddwaawaawddwddwaaw")
expect finish.phase == "won" and finish.stars == 8 and finish.points == 940 and score(finish) == 1142
expect {
    assisted = play(List.fold(List.repeat("b", 6), init(0), |m, k| update(m, 1, k)), "ddwaawaawddwddwaaw")
    assisted.phase == "won" and assisted.pilots == 6 and score(assisted) == 1022 and grade(assisted) == "A"
}
expect {
    capped = List.fold(List.repeat("b", 24), init(0), |m, k| update(m, 1, k))
    capped.turns == 6 and capped.pilots == 6 and capped.phase == "in_progress" and Str.contains(capped.notice, "ERROR: pilot exhausted")
}
expect play(init(0), "aaw").stars == 1 and play(init(0), "aawwww").streak == 0
expect play(init(0), "d").hull == 2 and play(init(0), "dww").phase == "lost"
expect play(init(0), "xd").hull == 3 and play(init(0), "xdw").hull == 2
# A refused pulse spends no beat but explains itself in the notice.
expect play(init(0), "xx").turns == 1 and Str.contains(play(init(0), "xx").notice, "ERROR: shield is already up")
expect play(init(0), "xwxwx").turns == 4 and play(init(0), "xwxwx").path == "xwxw"
expect play(init(0), "vww").hull == 2 and play(init(0), "ww").hull == 3
expect play(init(0), "vvdd").hull == 2 and play(init(0), "dd").hull == 1
expect play(init(0), "dv").difficulty == 2 and Str.contains(play(init(0), "dv").notice, "locked")
expect play(init(0), "aaaa").lane == 0
expect Str.contains(update({ ..init(0), lane: 0 }, 1, "a").notice, "Rail")
expect target(init(0), 3) == 1 and target(init(1), 3) == 5 and target(init(2), 3) == 0
expect tile(init(0), 3, 1) == "*" and tile(init(0), 1, 4) == "!" and tile(init(0), 0, 3) == "@"
expect {
    out = List.fold(List.repeat("w", 36), init(0), |m, k| update(m, 1, k))
    out.phase == "lost" and out.stars == 6 and out.hull == 3 and out.turns == 36
}
expect {
    live = play(init(3), "vddx")
    restore(snapshot(live)) == live and live.field == 1
}

# Oracles: UI and records reflect the same state, the difficulty ring
# has three entries, and the snapshot is a canonical replay.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy" and Str.contains(view(play(init(0), "v")), "Level: Hard")
expect play(init(0), "vvv").difficulty == 2 and play(init(0), "?").help == Bool.True
# `tick` is the terminal's idle beat, including the first one.
expect update(init(0), 0, "tick").turns == 1 and update(init(0), 0, "tick").lane == 3
expect update(finish, 1, "reset").phase == "won" and update(finish, 1, "reset").path == finish.path and Str.contains(update(finish, 1, "reset").notice, "ERROR: sweep won")
# Moves after the sweep ends change nothing but say what to do next.
expect play(finish, "vwasdx").phase == "won" and play(finish, "vwasdx").path == finish.path and Str.contains(play(finish, "vwasdx").notice, "[next]")
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("OS104") == init(0) and restore("OS152?") == init(0)
expect restore("OS102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect (wants(init(0)) == "{}")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")

# Buttons: clicking the state-aware Buttons row (line 15) sends the
# label verbatim, exactly like typing it; clicks elsewhere and
# non-click releases do nothing, a miss on the row is an ERROR.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
expect update(init(0), 1, click_at("11", "15")) == play(init(0), "a")
expect update(init(0), 1, click_at("18", "15")) == play(init(0), "w")
expect update(init(0), 1, click_at("26", "15")) == play(init(0), "d")
expect update(init(0), 1, click_at("34", "15")) == play(init(0), "x")
expect update(init(0), 1, click_at("42", "15")) == update(init(0), 1, "pilot")
expect update(init(0), 1, click_at("50", "15")) == play(init(0), "v")
expect update(init(0), 1, click_at("57", "15")) == update(init(0), 1, "hint")
expect update(finish, 1, click_at("11", "15")) == update(finish, 1, "next")
expect update(play(init(0), "vd"), 1, click_at("63", "15")).difficulty == 3 and update(play(init(0), "vd"), 1, click_at("63", "15")).debt == 25
expect update(init(0), 1, click_at("71", "15")).help == Bool.True
expect update(init(0), 1, click_at("1", "3")) == init(0)
expect update(init(0), 1, "{\"type\":\"pointer\"}") == init(0)
expect Str.contains(view(init(0)), "Buttons: [left] [hold] [right] [pulse] [pilot] [level] [hint] [next] [help]")
expect Str.contains(view(finish), "Buttons: [next] [help]")
expect Str.contains(view(play(init(0), "dww")), "Buttons: [next] [reset] [help]")
expect Str.contains(view(play(init(0), "x")), "[pulse]") == Bool.False and Str.contains(view(play(init(0), "aaaa")), "[left]") == Bool.False
expect Str.contains(view(init(0)), "GOAL: catch 8 stars") and Str.contains(view(init(0)), "DANGER: debris")
# Pulse refill: spending a pulse then catching the 4th star restores it.
expect {
    spent = play(init(0), "xaawddwddwaaw")
    spent.stars == 4 and spent.energy == 2
}

# Text commands play a whole sweep to a win and to a loss, exactly
# like the keys; both endings offer next/reset instead of dead-ending.
expect List.fold(["left", "left", "hold", "right", "right", "hold", "right", "right", "hold", "left", "left", "hold", "left", "left", "hold", "right", "right", "hold", "right", "right", "hold", "left", "left", "hold"], init(0), |m, k| update(m, 1, k)) == finish
expect grade(finish) == "S" and Str.contains(view(finish), "grade S") and Str.contains(view(finish), "[next] escalates")
expect {
    wreck = List.fold(["right", "hold", "hold"], init(0), |m, k| update(m, 1, k))
    wreck.phase == "lost" and wreck.hull == 0 and grade(wreck) == "F" and Str.contains(view(wreck), "LOSE")
}
expect {
    aliases = List.fold(["left", "left", "hold"], init(0), |m, k| update(m, 1, k))
    aliases.stars == 1 and Str.contains(aliases.notice, "+100 pts")
}
expect update(init(0), 1, "pulse") == play(init(0), "x") and update(init(0), 1, "level") == play(init(0), "v")
expect update(init(0), 1, "wait") == play(init(0), "w") and update(init(0), 1, "auto") == play(init(0), "b")

# Next escalates after a win, eases after a loss, and taxes a
# mid-sweep skip; reset retries at a debt. Seeds always advance.
expect update(finish, 1, "next").difficulty == 3 and update(finish, 1, "next").seed == 1 and update(finish, 1, "next").turns == 0
expect update(play(init(0), "vdww"), 1, "next").difficulty == 2 and update(play(init(0), "vdww"), 1, "next").seed == 1 and Str.contains(update(play(init(0), "vdww"), 1, "next").notice, "Eased to Normal")
expect update(play(init(0), "d"), 1, "next").difficulty == 2 and update(play(init(0), "d"), 1, "next").seed == 1 and update(play(init(0), "d"), 1, "next").debt == 50
expect update({ ..finish, difficulty: 3 }, 1, "next").difficulty == 3
expect update(play(init(0), "vd"), 1, "reset").difficulty == 3 and update(play(init(0), "vd"), 1, "reset").debt == 25 and update(play(init(0), "vd"), 1, "restart").turns == 0
expect update(init(0), 1, "reset").debt == 0 and Str.contains(update(init(0), 1, "reset").notice, "ERROR: already a fresh sweep")
expect restore(snapshot(update(finish, 1, "next"))).difficulty == 3 and restore(snapshot(update(finish, 1, "next"))).seed == 1

# Hint suggests without spending a beat; Help toggles below the
# button row, which stays clickable at line 15 while help is shown.
expect update(init(0), 1, "hint").turns == 0 and Str.contains(update(init(0), 1, "hint").notice, "steer left")
expect Str.contains(update(finish, 1, "h").notice, "ERROR: sweep over")
expect Str.contains(view(update(init(0), 1, "help")), "How to play:")
expect update(update(init(0), 1, "help"), 1, "help").help == Bool.False
expect update(play(update(init(0), 1, "help"), "d"), 1, click_at("63", "15")).turns == 0

# Invalid input and refused actions explain themselves, spending
# no beat; scoring feedback names the points just earned.
expect update(init(0), 1, "frobnicate").turns == 0 and Str.contains(update(init(0), 1, "frobnicate").notice, "ERROR: unknown command")
expect Str.contains(update({ ..init(0), energy: 0 }, 1, "x").notice, "ERROR: no pulses left")
expect Str.contains(play(init(0), "aaw").notice, "Star 1/8 caught (+100 pts")
expect Str.contains(play(init(0), "www").notice, "Missed the star")
expect Str.contains(play(init(0), "d").notice, "Debris hit")

# DANGER shows when the hull is one hit from gone and when eight
# stars can no longer be reached; a fresh sweep shows only the
# standing GOAL/DANGER line, no live warning.
expect Str.contains(view(play(init(0), "dd")), "DANGER: hull at 1/3")
expect Str.contains(view({ ..init(0), stars: 5, turns: 30 }), "DANGER: 8 stars are unreachable")
expect Str.contains(view(init(0)), "DANGER: hull") == Bool.False

# Legacy snapshots (seed, difficulty, resolved moves) still restore.
expect restore("OS102aaw").stars == 1 and restore("OS102aaw").difficulty == 2

# Assists are capped and cost score; spent assists and debt carry
# across reset/skip and refresh only after a finished sweep.
expect {
    hinted = List.fold(List.repeat("hint", 4), play(init(0), "aaw"), |m, k| update(m, 1, k))
    hinted.hints == 3 and hinted.turns == 3 and score(hinted) == 55 and Str.contains(hinted.notice, "ERROR: hints exhausted")
}
expect {
    carried = update(update(play(init(0), "b"), 1, "hint"), 1, "reset")
    carried.pilots == 1 and carried.hints == 1 and carried.debt == 25 and carried.turns == 0
}
expect {
    refreshed = update({ ..play(init(0), "dww"), pilots: 2, hints: 1, debt: 100 }, 1, "next")
    refreshed.pilots == 0 and refreshed.hints == 0 and refreshed.debt == 0 and refreshed.difficulty == 1
}
expect grade({ ..init(0), phase: "lost", stars: 7 }) == "D" and grade(init(0)) == "-"
expect update({ ..init(15), phase: "won" }, 1, "next").seed == 0

# Junk is a loud ERROR with zero gameplay change (snapshot equal);
# case and surrounding spaces are forgiven on real commands.
expect snapshot(update(play(init(0), "aaw"), 1, "frobnicate")) == snapshot(play(init(0), "aaw"))
expect snapshot(update(init(0), 1, "")) == snapshot(init(0)) and Str.contains(update(init(0), 1, "").notice, "ERROR: empty command")
expect update(init(0), 1, "  LEFT  ") == play(init(0), "a") and update(init(0), 1, "PuLsE") == play(init(0), "x")
expect Str.contains(update(init(0), 1, click_at("2", "15")).notice, "ERROR: no button there")
expect Str.contains(update(init(0), 1, "{not json").notice, "ERROR: malformed pointer")

# OS2 snapshots round-trip assists/debt, reject tampering and
# out-of-bounds headers, and stay bounded; OS1 still restores above.
expect snapshot(init(0)) == "OS2002000010" and snapshot(init(1)) == "OS2012000013"
expect {
    taxed = update(play(init(0), "bd"), 1, "reset")
    restored = restore(snapshot(taxed))
    restored.debt == 25 and restored.pilots == 1 and restored.seed == 0 and restored.turns == 0
}
# Debt edited 0 -> 250 under init(1)'s checksum (13; the true
# checksum is 46) is refused, as are seed 16, hints 9, an overlong
# path, and the old 11-char single-digit-checksum form.
expect restore("OS2012001013") == init(0) and restore("OS2162000000") == init(0)
expect restore("OS2002940000") == init(0) and restore("OS2002000010aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa") == init(0)
expect restore("OS201200103") == init(0)

expect update(init(0), 1, " ") == play(init(0), "w")

# Pause freezes host beat and unsubscribes wants; resume continues.
expect {
    live = play(init(0), "a")
    paused = update(live, 1, "pause")
    blocked = update(paused, 1, "d")
    resumed = update(paused, 1, "resume")
    paused.paused
        and blocked.turns == live.turns
        and update(paused, 0, "time.tick") == paused
        and update(paused, 0, "tick").turns == live.turns
        and wants(paused) == "{}"
        and !resumed.paused
        and update(resumed, 0, "time.tick").turns == live.turns + 1
        and Str.contains(view(live), "Controls:")
}

# Endless mode auto-advances past 8 stars without stopping on "won", preserving hull & score and escalating speed.
expect {
    e0 = update(init(0), 1, "endless")
    near_win = { ..e0, stars: 7, turns: 23, lane: target(e0, 24), points: 750, hull: 2, energy: 2 }
    w2 = step(near_win, "w")
    restored = restore(snapshot(w2))
    e0.endless
        and w2.phase == "in_progress"
        and w2.wave == 2
        and w2.hull == 2
        and score(w2) > 750
        and wave_beat_ms(w2) < wave_beat_ms(init(0))
        and restored.wave == 2
        and restored.banked == w2.banked
        and restored.endless
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:250 in wants without crashing,
# and records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:250\",\"ok\":false,\"error\":\"cap_denied\"}")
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
    ar_won_rec = records(finish)
    ar_pilot_rec = records(update(init(0), 1, "pilot"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"orbit-sweep\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_pilot_rec, "\"leaderboard_eligible\":false")
}
