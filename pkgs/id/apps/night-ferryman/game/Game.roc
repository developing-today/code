import lib.Pointer
import lib.RocJson
import lib.RocText
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Shore markers occupy rows 0 and 8. A ferry in the adjacent water
# cell rides with the dock until the pilot rows away or drops anchor.
Model : {
    difficulty : Str,
    refused_caps : List(Str),
    shift : U64,
    x : U64,
    y : U64,
    rescued : U64,
    aboard : U64,
    trips : U64,
    ticks : U64,
    pending : Str,
    tape : Str,
    phase : Str,
    overload : Bool,
    streak : U64,
    level : U64,
    started : Bool,
    notice : Str,
    paused : Bool,
    endless_mode : Bool,
    wave : U64,
    carried_score : U64,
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

# Both pontoons reverse after four two-beat steps.
dock : U64, U64 -> U64
dock = |t, y| {
    p = (t / 2) % 8
    offset = if p <= 4 { p } else { 8 - p }
    if y == 1 { 11 - offset } else { 3 + offset }
}

## Escalation for Next: level 1 is the original game (flood at beat
## 120, four trips, currents at 32/64/96). Higher levels lose the
## spare trip, flood sooner and gain each current earlier; the
## difficulty plateaus at level 4 and the level caps at 9.
deadline : U64 -> U64
deadline = |level|
    if level <= 1 { 120 }
    else if level == 2 { 110 }
    else if level == 3 { 100 }
    else { 90 }

init_level : U64, U64 -> Model
init_level = |seed, level| {
    difficulty: "normal",
    refused_caps: [],
    shift: seed % 16,
    x: dock(seed % 16, 7),
    y: 7,
    rescued: 0,
    aboard: 0,
    trips: if level <= 1 { 4 } else { 3 },
    ticks: 0,
    pending: ".",
    tape: "",
    phase: "in_progress",
    overload: Bool.False,
    streak: 0,
    level: level,
    started: Bool.False,
    notice: "",
    paused: Bool.False,
    endless_mode: Bool.False,
    wave: 1,
    carried_score: 0,
}

init : U64 -> Model
init = |seed| init_level(seed, 1)

island : U64, U64 -> Bool
island = |x, y| y == 4 and x >= 5 and x <= 9

# The arrows in the current frame are the drift for the next stroke.
rise_of : U64 -> U64
rise_of = |level|
    if level >= 4 { 24 } else if level <= 1 { 0 } else { 8 * (level - 1) }

flow : U64, U64, U64 -> Str
flow = |y, ticks, level| {
    rise = rise_of(level)
    if y == 2 or (y == 3 and ticks >= 32 - rise) or (y == 4 and ticks >= 96 - rise) { ">" }
    else if y == 6 or (y == 5 and ticks >= 64 - rise) { "<" }
    else { "" }
}

tied : Model -> Bool
tied = |m| (m.y == 1 or m.y == 7) and m.x == dock(m.shift + m.ticks, m.y)

slide : U64, U64, Str -> U64
slide = |x, y, direction|
    if direction == "<" and x > 0 and !island(x - 1, y) { x - 1 }
    else if direction == ">" and x < 14 and !island(x + 1, y) { x + 1 }
    else { x }

# Resolve the stroke before applying drift. Check rocks twice, so a
# stroke assisted by the tide cannot jump over the end of the island.
row : Model -> { x : U64, y : U64 }
row = |m| {
    key = m.pending
    if key == "z" {
        { x: m.x, y: m.y }
    } else if tied(m) and (key == "." or key == "x") {
        { x: dock(m.shift + m.ticks + 1, m.y), y: m.y }
    } else {
        y =
            if key == "w" and m.y > 1 and !island(m.x, m.y - 1) { m.y - 1 }
            else if key == "s" and m.y < 7 and !island(m.x, m.y + 1) { m.y + 1 }
            else { m.y }
        direction = if key == "a" { "<" } else if key == "d" { ">" } else { "" }
        x = slide(m.x, y, direction)
        { x: slide(x, y, flow(y, m.ticks, m.level)), y: y }
    }
}

tick : Model -> Model
tick = |m|
    if m.phase != "in_progress" or m.paused or (m.ticks == 0 and m.pending == "." and !m.started) {
        m
    } else {
        pos = row(m)
        serve = m.pending == "x" and tied(m)
        load = serve and m.y == 7 and m.rescued + m.aboard < 5
        overload = load and m.aboard == 2
        unload = serve and m.y == 1 and m.aboard > 0
        aboard = if unload or overload { 0 } else if load { m.aboard + 1 } else { m.aboard }
        rescued = if unload { m.rescued + m.aboard } else { m.rescued }
        trips = if unload or overload { m.trips - 1 } else { m.trips }
        ticks = m.ticks + 1
        endless_clear = rescued == 5 and m.endless_mode
        phase =
            if rescued == 5 and !m.endless_mode { "rescued" }
            else if !endless_clear and rescued + 2 * trips < 5 { "stranded" }
            else if !endless_clear and ticks == deadline(m.level) { "flooded" }
            else { "in_progress" }
        blocked =
            if m.pending == "w" { m.y <= 1 or island(m.x, m.y - 1) }
            else if m.pending == "s" { m.y >= 7 or island(m.x, m.y + 1) }
            else if m.pending == "a" { if m.x == 0 { Bool.True } else { island(m.x - 1, m.y) } }
            else if m.pending == "d" { m.x >= 14 or island(m.x + 1, m.y) }
            else { Bool.False }
        next_streak = if overload { 0 } else if unload { m.streak + 1 } else { m.streak }
        if endless_clear {
            wave_bonus = (if deadline(m.level) > ticks { deadline(m.level) - ticks } else { 0 }) + 25 * trips
            streak_b = if next_streak >= 3 { 75 } else if next_streak == 2 { 25 } else { 0 }
            banked = m.carried_score + 500 + streak_b + wave_bonus
            next_wave = m.wave + 1
            next_lvl = if m.level < 9 { m.level + 1 } else { 9 }
            next_shift = (m.shift + 1) % 16
            {
                ..m,
                shift: next_shift,
                x: dock(next_shift, 7),
                y: 7,
                rescued: 0,
                aboard: 0,
                trips: 3,
                ticks: 0,
                pending: ".",
                tape: "${m.tape}${m.pending}",
                phase: "in_progress",
                overload: Bool.False,
                streak: next_streak,
                level: next_lvl,
                started: Bool.True,
                wave: next_wave,
                carried_score: banked,
                notice: "Wave ${next_wave.to_str()}! Currents strengthen (level ${next_lvl.to_str()}). Score ${banked.to_str()} preserved.",
            }
        } else {
            notice =
                if phase == "rescued" { "All five safe at H. Next for a harder level, Reset to replay." }
                else if phase == "stranded" { "Stranded: remaining trips cannot carry everyone left. Next or Reset." }
                else if phase == "flooded" { "Flooded at beat ${ticks.to_str()}. Next or Reset to retry." }
                else if overload { "Overload: a third passenger turned everyone back and cost a trip." }
                else if unload { "Landed ${m.aboard.to_str()} passenger(s) at H; ${rescued.to_str()}/5 safe." }
                else if load { "Boarded one at P; ${aboard.to_str()}/2 aboard." }
                else if serve and m.y == 1 { "Docked at H with nobody aboard: beat spent, no trip used." }
                else if serve { "Nobody left to board at P: beat spent, no trip used." }
                else if m.pending == "x" { "Dock failed: not tied to a pontoon. Line up with P or H, then Dock. Beat spent." }
                else if blocked { "Blocked: bank, island or river edge stopped that stroke; drift still applied." }
                else if m.pending == "z" { "Anchored: held position while the pontoons moved on." }
                else if m.pending == "." and tied(m) { "Waited tied to the pontoon and rode with it." }
                else if m.pending == "." { "Waited and drifted with the current." }
                else if m.pending == "w" { "Rowed north." }
                else if m.pending == "s" { "Rowed south." }
                else if m.pending == "a" { "Rowed west." }
                else { "Rowed east." }
            {
                ..m,
                x: pos.x,
                y: pos.y,
                rescued: rescued,
                aboard: aboard,
                trips: trips,
                ticks: ticks,
                pending: ".",
                tape: "${m.tape}${m.pending}",
                phase: phase,
                overload: overload or (m.overload and m.pending == "."),
                streak: next_streak,
                started: Bool.True,
                notice: notice,
            }
        }
    }

command : Str -> Bool
command = |key| key == "w" or key == "a" or key == "s" or key == "d" or key == "x" or key == "z"

queue : Model, Str -> Model
queue = |m, key|
    if m.phase == "in_progress" and (command(key) or key == ".") {
        { ..m, pending: key, notice: "", started: m.started or key == "." }
    } else {
        m
    }

## Word, arrow, symbol and capital aliases all canonicalise to the
## existing tape tokens (w/a/s/d/x/z/.), so snapshots and replay are
## unchanged whichever spelling the player or button deck sends.
canonical : Str -> Str
canonical = |key|
    if key == "w" or key == "W" or key == "up" or key == "Up" or key == "UP" or key == "ArrowUp" or key == "arrowup" or key == "north" or key == "North" or key == "^" { "w" }
    else if key == "s" or key == "S" or key == "down" or key == "Down" or key == "DOWN" or key == "ArrowDown" or key == "arrowdown" or key == "south" or key == "South" or key == "v" or key == "V" { "s" }
    else if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "ArrowLeft" or key == "arrowleft" or key == "west" or key == "West" or key == "<" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == "ArrowRight" or key == "arrowright" or key == "east" or key == "East" or key == ">" { "d" }
    else if key == "x" or key == "X" or key == "dock" or key == "Dock" or key == "DOCK" or key == "Dock X" or key == "board" or key == "Board" or key == "land" or key == "Land" or key == "enter" or key == "Enter" or key == "space" or key == "Space" { "x" }
    else if key == "z" or key == "Z" or key == "anchor" or key == "Anchor" or key == "ANCHOR" or key == "Anchor Z" { "z" }
    else if key == "." or key == "wait" or key == "Wait" or key == "WAIT" { "." }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "restart" or key == "Restart" or key == "RESTART" or key == "r" or key == "R" { "reset" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "n" or key == "N" or key == "continue" or key == "Continue" { "next" }
    else if key == "tick" or key == "Tick" or key == "TICK" { "tick" }
    else if key == "p" or key == "P" or key == "pause" or key == "Pause" or key == "PAUSE" { "pause" }
    else if key == "resume" or key == "Resume" or key == "RESUME" { "resume" }
    else { "" }

clock : Str -> Bool
clock = |ev|
    match RocJson.decode(ev) {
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

## 100 a rescue, 10 per passenger aboard (live feedback; lost on
## overload, banked into the 100 on landing), a streak bonus for
## clean consecutive landings (25 for the second in a row, 50 more
## for the third, then capped at 75 so splitting five people into
## single-passenger trips cannot farm extra streak points), plus
## the flood/trip bonus for saving everyone.
score : Model -> U64
score = |m| {
    bonus = if m.phase == "rescued" { deadline(m.level) - m.ticks + 25 * m.trips } else { 0 }
    streak_bonus = if m.streak >= 3 { 75 } else if m.streak == 2 { 25 } else { 0 }
    m.carried_score + 100 * m.rescued + 10 * m.aboard + streak_bonus + bonus
}

grade : Model -> Str
grade = |m|
    if m.phase == "rescued" {
        if score(m) >= 650 { "S" }
        else if score(m) >= 600 { "A" }
        else if score(m) >= 550 { "B" }
        else { "C" }
    } else if m.phase == "in_progress" {
        "pending (S/A/B/C for all five safe, D/F otherwise)"
    } else if m.rescued >= 3 {
        "D"
    } else {
        "F"
    }

## Declared buttons (last view line, row 17). The labels work typed
## exactly in the text box / terminal as well as tapped/clicked:
## in progress "Buttons: [Left] [Up] [Down] [Right] [Dock] [Anchor]
## [Wait] [Reset] [Next]"; once the run ends only [Reset] [Next]
## remain. Ranges include each trailing space. Reset replays this
## seed at this level; Next advances the seed (wrapping 15 to 0)
## and raises the level (capped at 9) with its harder setup.
button_key : Model, U64 -> Str
button_key = |m, x|
    if m.phase != "in_progress" {
        if x >= 9 and x < 17 { "reset" }
        else if x >= 17 and x < 23 { "next" }
        else { "" }
    } else if x >= 9 and x < 16 { "a" }
    else if x >= 16 and x < 21 { "w" }
    else if x >= 21 and x < 28 { "s" }
    else if x >= 28 and x < 36 { "d" }
    else if x >= 36 and x < 43 { "x" }
    else if x >= 43 and x < 52 { "z" }
    else if x >= 52 and x < 59 { "." }
    else if x >= 59 and x < 67 { "reset" }
    else if x >= 67 and x < 73 { "next" }
    else { "" }

pointer : Model, Str -> Model
pointer = |m, key| match RocJson.decode(key) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        if tap.release and tap.is_click and tap.button == "primary" {
            if tap.y == 17 and button_key(m, tap.x) != "" {
                update(m, 0, button_key(m, tap.x))
            } else {
                { ..m, notice: "No button there: tap a label on the Buttons row." }
            }
        } else {
            m
        }
    }
    Err(_) => { ..m, notice: "Unreadable pointer event ignored: tap a label on the Buttons row." }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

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
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
        }
    } else {
        match id_parse_diff_cmd(ev) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps, difficulty: m.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key| {
    action = canonical(key)
    if action == "reset" { init_level(m.shift, m.level) }
    else if Cohort.is_endless_cmd(key) {
        { ..m, endless_mode: Bool.True, notice: "Endless mode active: river waves escalate forever!" }
    }
    else if action == "pause" or action == "resume" {
        if m.phase != "in_progress" {
            { ..m, notice: "Run over (${m.phase}): use Reset or Next." }
        } else if action == "resume" or m.paused {
            { ..m, paused: Bool.False, notice: "Resumed." }
        } else {
            { ..m, paused: Bool.True, notice: "PAUSED - press [p] or resume to continue." }
        }
    }
    else if action == "next" { init_level(m.shift + 1, if m.level >= 9 { 9 } else { m.level + 1 }) }
    else if action == "tick" or clock(key) { if m.paused { m } else { tick(m) } }
    else if m.paused { { ..m, notice: "PAUSED - press [p] or resume to continue." } }
    else if command(action) or action == "." {
        if m.phase == "in_progress" {
            queue(m, action)
        } else {
            { ..m, notice: "Run over (${m.phase}): that order was ignored. Use Reset or Next." }
        }
    }
    else if Str.contains(key, "{") { pointer(m, key) }
    else { { ..m, notice: "Unknown order: type a Buttons label exactly (Left, Up, Down, Right, Dock, Anchor, Wait, Pause, Reset, Next), WASD, X, Z, P or ." } }
}

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    t = m.shift + m.ticks
    drift = flow(y, m.ticks, m.level)
    if m.x == x and m.y == y { "@" }
    else if y == 0 { if x == dock(t, 1) { "H" } else { "=" } }
    else if y == 8 { if x == dock(t, 7) { "P" } else { "=" } }
    else if island(x, y) { "#" }
    else if drift != "" { drift }
    else if (x + 2 * y + t / 2) % 5 == 0 { "~" }
    else { " " }
}

hint : Model -> Str
hint = |m| {
    left = deadline(m.level) - m.ticks
    rise = rise_of(m.level)
    if m.phase == "rescued" { "All five safe! Next for a harder level, Reset to replay." }
    else if m.phase == "flooded" { "Flood! Next for a harder level, Reset to retry." }
    else if m.phase == "stranded" { "Too few trips left. Next or Reset." }
    else if m.overload { "Overload! Lost a trip. X to reload." }
    else if tied(m) and m.y == 1 and m.aboard > 0 { "X to land all passengers at H" }
    else if left <= 20 { "Flood soon: ${left.to_str()} beats left!" }
    else if tied(m) and m.y == 7 and m.aboard == 2 and m.rescued < 3 { "Full! Row to H. X risks overload." }
    else if tied(m) and m.y == 7 and m.aboard + m.rescued < 5 { "X boards one at P. Two seats." }
    else if m.rescued + 2 * m.trips == 5 { "No spare seats! Every trip must land full." }
    else if (m.ticks >= 28 - rise and m.ticks < 32 - rise) or (m.ticks >= 60 - rise and m.ticks < 64 - rise) or (m.ticks >= 92 - rise and m.ticks < 96 - rise) { "Tide rising: a new current is coming!" }
    else if m.y == 1 and m.aboard > 0 { "Not tied to H: line up below H, then X" }
    else if m.y == 7 and m.aboard < 2 and m.rescued + m.aboard < 5 { "Not tied to P: line up above P, then X" }
    else if m.aboard > 0 { "Line up below H then X to land" }
    else { "Return above P then X to board" }
}

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_v, y| {
        cells = List.map_with_index(List.repeat("", 15), |_u, x| tile(m, x, y))
        line = Str.join_with(cells, " ")
        "|${line}|"
    })
    grid = Str.join_with(rows, "\n")
    left = deadline(m.level) - m.ticks
    tide = m.ticks / 32 + 1
    notice = if m.notice == "" { "none" } else { m.notice }
    buttons =
        if m.paused {
            "Buttons: [Resume] [Reset] [Next]"
        } else if m.phase == "in_progress" {
            "Buttons: [Left] [Up] [Down] [Right] [Dock] [Anchor] [Wait] [Reset] [Next]"
        } else {
            "Buttons: [Reset] [Next]"
        }
    pause_tag = if m.paused { "  [PAUSED]" } else { "" }
    wave_tag = if m.endless_mode { "  Wave ${m.wave.to_str()}" } else { "" }
    "NIGHT FERRYMAN  Level ${m.level.to_str()}${wave_tag}  Seed ${m.shift.to_str()}   Safe ${m.rescued.to_str()}/5   Score ${score(m).to_str()}${pause_tag}\nGOAL: land all 5 people at H before the flood at beat ${deadline(m.level).to_str()} (2 seats per trip).\nDANGER: flood in ${left.to_str()} beats; boarding a 3rd person overloads and loses a trip; currents push sideways.\n${grid}\nAboard ${m.aboard.to_str()}/2   Trips ${m.trips.to_str()}   Tide ${tide.to_str()}   Streak ${m.streak.to_str()}   Grade ${grade(m)}\nFlood in ${left.to_str()}   Queued ${m.pending}   Phase ${m.phase}\nHINT: ${hint(m)}\nNOTICE: ${notice}\nType a Buttons label exactly, or WASD/arrows row, X dock, Z anchor, . wait, P pause, reset/next.\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

beat_ms : Model -> U64
beat_ms = |m| {
    drop = if m.wave > 1 { (m.wave - 1) * 35 } else { 0 }
    if drop >= 220 { 280 } else { 500 - drop }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m|
    if m.phase == "in_progress" and !m.paused {
        base_ms = beat_ms(m)
        ms = if m.difficulty == "easy" { base_ms + 60 }
            else if m.difficulty == "hard" { if base_ms > 160 { base_ms - 40 } else { 120 } }
            else if m.difficulty == "insane" { if base_ms > 200 { base_ms - 80 } else { 120 } }
            else { base_ms }
        "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
    } else {
        "{}"
    }

records : Model -> Str
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty)), m.endless_mode, m.wave)

id_raw_records : Model -> Str
id_raw_records = |m| {
    "{\"rescued\":${m.rescued.to_str()},\"aboard\":${m.aboard.to_str()},\"trips\":${m.trips.to_str()},\"ticks\":${m.ticks.to_str()},\"level\":${m.level.to_str()},\"grade\":\"${grade(m)}\",\"app_result\":{\"app_id\":\"night-ferryman\",\"result_kind\":\"completion\",\"players\":[\"pilot\"],\"outcome\":\"${m.phase}\",\"score\":${score(m).to_str()},\"summary\":\"${m.rescued.to_str()}/5 safe, ${m.phase}, grade ${grade(m)}\"}}"
}

# A canonical replay is at most 125 bytes. No score or position
# fields: restore replays the tape and accepts only if re-snapshotting
# reproduces the input byte for byte, so forged score/position/extra
# beats cannot be smuggled in. Level-1 states keep the legacy N1
# format byte-identically, except a queued opening Wait (started with
# an empty tape, a state legacy play could not reach) which uses N2.
# N2 adds the level digit and started flag: "N2" + 2-digit seed +
# level + started + queued command + tape. The transient NOTICE is
# not stored; tick notices regenerate from the replay, rejection
# notices are dropped on restore.
base_snapshot : Model -> Str
base_snapshot = |m| {
    pad = if m.shift < 10 { "0" } else { "" }
    if m.level == 1 and !(m.started and m.tape == "") {
        "N1${pad}${m.shift.to_str()}${m.pending}${m.tape}"
    } else {
        started = if m.started { "1" } else { "0" }
        "N2${pad}${m.shift.to_str()}${m.level.to_str()}${started}${m.pending}${m.tape}"
    }
}

snapshot : Model -> Str
snapshot = |m| {
    s0 = base_snapshot(m)
    s1 = if m.difficulty != "normal" { "${s0}|diff:${m.difficulty}" } else { s0 }
    if m.paused { "${s1}|paused" } else { s1 }
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |acc, key| tick(queue(acc, key)))

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    no_pause = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    diff_split = Str.split_on(no_pause, "|diff:")
    has_diff = List.len(diff_split) == 2
    diff_parsed = if has_diff { Cohort.parse_difficulty(List.get(diff_split, 1) ?? "") } else { Ok("normal") }
    diff_ok = List.len(diff_split) <= 2 and (match diff_parsed { Ok(d) => !has_diff or d != "normal", Err(_) => Bool.False })
    difficulty = match diff_parsed { Ok(d) => d, Err(_) => "normal" }
    core = List.get(diff_split, 0) ?? no_pause
    bytes = Str.to_utf8(core)
    tag = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
    if !diff_ok or List.len(bytes) < 5 or List.len(bytes) > 125 or (tag != "N1" and tag != "N2") {
        init(0)
    } else {
        shift = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 2, len: 2 }))) {
            Ok(n) => n
            Err(_) => 99
        }
        if tag == "N1" {
            tape = RocText.text_of(List.drop_first(bytes, 5))
            pending = RocText.text_of(List.sublist(bytes, { start: 4, len: 1 }))
            played = play(init(shift), tape)
            m0 = if pending == "." { played } else { queue(played, pending) }
            m = { ..m0, paused: was_paused and m0.phase == "in_progress", difficulty: difficulty }
            if base_snapshot(m) == core { m } else { init(0) }
        } else if List.len(bytes) < 7 {
            init(0)
        } else {
            level = match U64.from_str(RocText.text_of(List.sublist(bytes, { start: 4, len: 1 }))) {
                Ok(n) => n
                Err(_) => 0
            }
            started_flag = RocText.text_of(List.sublist(bytes, { start: 5, len: 1 }))
            tape = RocText.text_of(List.drop_first(bytes, 7))
            pending = RocText.text_of(List.sublist(bytes, { start: 6, len: 1 }))
            played = play(init_level(shift, level), tape)
            based = { ..played, started: started_flag == "1" }
            m0 = if pending == "." { based } else { queue(based, pending) }
            m = { ..m0, paused: was_paused and m0.phase == "in_progress", difficulty: difficulty }
            consistent =
                level >= 1 and level <= 9
                and (started_flag == "0" or started_flag == "1")
                and (tape == "" or started_flag == "1")
            if consistent and base_snapshot(m) == core { m } else { init(0) }
        }
    }
}

loaded = play(init(0), "xx")
spilled = play(loaded, "x")
first_trip = play(loaded, "wwwwwwdddddx")
second_trip = play(first_trip, "ssssssaaa.xxwwawwwwddddx")
last_trip = play(second_trip, "ss.ssssaaaaaaxwwwwwwdddx")

expect tick(init(0)) == init(0) and Str.contains(update(init(1), 1, "?").notice, "Unknown order") and update(init(1), 1, "?").ticks == 0
expect update(queue(init(0), "x"), 0, "{\"cap\":\"time.tick\"}") == play(init(0), "x")
expect update(queue(init(0), "a"), 1, "x") == queue(init(0), "x")
expect loaded.aboard == 2 and loaded.x == 4 and tied(loaded)
expect spilled.aboard == 0 and spilled.trips == 3 and spilled.overload
expect play(spilled, "xxx").phase == "stranded"
expect play(loaded, "w.").x == 2 and play(loaded, "wz").x == 3
expect play(loaded, "wwddw").y == 5 and play(loaded, "wwdwd").x == 4
expect first_trip.rescued == 2 and first_trip.ticks == 14
expect second_trip.rescued == 4 and second_trip.ticks == 38
expect last_trip.phase == "rescued" and last_trip.ticks == 62 and last_trip.trips == 1
expect Str.contains(records(last_trip), "\"score\":658") and last_trip.streak == 3 and score(first_trip) == 200
expect tick(last_trip) == last_trip and update(last_trip, 1, "reset") == init(0)
expect List.fold(List.repeat(".", 119), play(init(0), "x"), |m, _v| tick(m)).phase == "flooded"
expect restore(snapshot(queue(play(init(13), "x.w"), "z"))) == queue(play(init(13), "x.w"), "z")
expect restore(snapshot(last_trip)) == last_trip and restore("${snapshot(last_trip)}.") == init(0)
expect queue(init(0), "x") == update(init(0), 0, Pointer.click("primary", 38, 17)) and update(init(0), 0, Pointer.click("primary", 10, 17)).pending == "a" and update(play(init(0), "x"), 0, Pointer.click("primary", 62, 17)) == init(0) and update(play(init(0), "x"), 0, Pointer.click("primary", 70, 17)) == init_level(1, 2)
expect Str.contains(update(init(0), 0, Pointer.click("primary", 30, 13)).notice, "No button there") and update(init(0), 0, Pointer.click("primary", 30, 13)).pending == "."
expect Str.contains(view(init(0)), "Buttons: [Left] [Up] [Down] [Right] [Dock] [Anchor] [Wait] [Reset] [Next]") and Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:") and Str.contains(view(init(0)), "Grade pending") and Str.contains(view(init(0)), "NOTICE: none") and Str.contains(view(init(0)), "Score 0")
expect update(init(0), 0, "Up") == queue(init(0), "w") and update(init(0), 0, "ArrowLeft") == queue(init(0), "a") and update(init(0), 0, "DOWN") == queue(init(0), "s") and update(init(0), 0, ">") == queue(init(0), "d") and update(init(0), 0, "Dock") == queue(init(0), "x") and update(init(0), 0, "Anchor") == queue(init(0), "z")
expect update(queue(init(0), "w"), 0, "wait").pending == "." and tick(update(init(0), 0, "Up")).tape == "w" and snapshot(tick(update(init(0), 0, "Up"))) == "N100.w"
expect score(loaded) == 20 and score(spilled) == 0
expect update(last_trip, 0, "Next") == init_level(1, 2) and update(last_trip, 0, "n") == init_level(1, 2) and update(init(15), 0, "next") == init_level(0, 2) and update(init_level(15, 9), 0, "Next") == init_level(0, 9) and update(init_level(5, 3), 0, "Reset") == init_level(5, 3)
expect Str.contains(view(List.fold(List.repeat(".", 99), play(init(0), "x"), |m, _v| tick(m))), "Flood soon")
expect restore("N100.x?") == init(0) and restore("N116.x") == init(0) and restore("N200.x") == init(0)

flooded = List.fold(List.repeat(".", 119), play(init(0), "x"), |m, _v| tick(m))
d_grade = List.fold(List.repeat(".", 82), second_trip, |m, _v| tick(m))

expect last_trip.phase == "rescued" and grade(last_trip) == "S" and Str.contains(last_trip.notice, "All five safe")
expect flooded.phase == "flooded" and flooded.ticks == 120 and grade(flooded) == "F" and Str.contains(flooded.notice, "Flooded")
expect d_grade.phase == "flooded" and d_grade.rescued == 4 and grade(d_grade) == "D"
expect play(spilled, "xxx").phase == "stranded" and grade(play(spilled, "xxx")) == "F"
expect update(init(0), 0, "Left").pending == "a" and update(init(0), 0, "Up").pending == "w" and update(init(0), 0, "Down").pending == "s" and update(init(0), 0, "Right").pending == "d" and update(init(0), 0, "Dock").pending == "x" and update(init(0), 0, "Anchor").pending == "z" and update(init(0), 0, "Wait").pending == "." and update(init(0), 0, "Reset") == init(0) and update(init(0), 0, "Next") == init_level(1, 2)
expect Str.contains(view(last_trip), "Buttons: [Reset] [Next]") and !Str.contains(view(last_trip), "[Left]")
expect update(last_trip, 0, Pointer.click("primary", 10, 17)) == init(0) and update(last_trip, 0, Pointer.click("primary", 20, 17)) == init_level(1, 2) and Str.contains(update(last_trip, 0, Pointer.click("primary", 40, 17)).notice, "No button there")
expect Str.contains(update(last_trip, 0, "Left").notice, "Run over") and update(last_trip, 0, "Left").phase == "rescued"
expect Str.contains(update(init(0), 0, "{").notice, "Unreadable pointer")
expect Str.contains(play(init(0), "wx").notice, "Dock failed") and play(init(0), "wx").ticks == 2
expect Str.contains(play(init(0), "aaaa").notice, "Blocked") and play(init(0), "aaaa").x == 0
expect Str.contains(play(first_trip, "x").notice, "nobody aboard") and play(first_trip, "x").trips == 3
expect Str.contains(loaded.notice, "Boarded") and Str.contains(spilled.notice, "Overload") and Str.contains(first_trip.notice, "Landed")
expect tick(update(init(0), 0, "Wait")).ticks == 1 and tick(update(init(0), 0, "Wait")).tape == "."
expect snapshot(init(0)) == "N100." and snapshot(update(init(0), 0, "Wait")) == "N20011." and restore("N20011.") == update(init(0), 0, "Wait")
expect restore(snapshot(play(init_level(3, 2), "xx"))) == play(init_level(3, 2), "xx") and init_level(0, 2).trips == 3 and Str.contains(view(init_level(0, 2)), "beat 110")
expect restore("N20000.") == init(0) and restore("N20021x") == queue(queue(init_level(0, 2), "."), "x") and restore("N20090.") == init_level(0, 9) and restore("N20020x") == queue(init_level(0, 2), "x")
expect score({ ..last_trip, streak: 4 }) == 658
expect update(queue(init(0), "x"), 0, "Tick") == play(init(0), "x")

expect {
    queued = queue(queue(init(14), "."), "w")
    snapshot(queued) == "N21411w" and restore(snapshot(queued)) == queued
    and restore("N20021?") == init(0) and restore("N20020xw") == init(0)
}

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    started_m = play(init(0), "x")
    paused = update(started_m, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":500,\"now\":500}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":500,\"now\":1000}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.ticks == paused.ticks
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and restore(snapshot(paused)).ticks == paused.ticks
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.ticks == resumed.ticks + 1
}

# Endless mode escalates wave 1 -> wave 2 preserving score and increasing level/tempo difficulty.
expect {
    em = update(init(0), 1, "endless")
    almost = { ..em, rescued: 4, aboard: 1, trips: 2, y: 1, x: dock(em.shift + 10, 1), ticks: 10, started: Bool.True, pending: "x" }
    wave2 = tick(almost)
    wave2.phase == "in_progress"
    and wave2.wave == 2
    and wave2.level == 2
    and score(wave2) >= 500
    and deadline(wave2.level) < deadline(1)
    and beat_ms(wave2) < beat_ms(em)
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:300 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = init(1)
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:300\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}
