import lib.RocCap
import lib.RocJson
import lib.RocText
import kit.Record
import kit.Tape

# Eight future beats stay visible. A flight command changes lane
# before the bottom objects arrive. A pulse protects two beats.
# `notice` and `help` are UI-only feedback: the snapshot stores the
# run (seed, difficulty, resolved moves), so restoring clears them.
Model : {
    seed : U64, difficulty : U64, lane : U64, hull : U64, energy : U64,
    field : U64, stars : U64, streak : U64, points : U64,
    turns : U64, phase : Str, path : Str, notice : Str, help : Bool,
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
    RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)
}

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

# Text commands and aliases (text box / Quake terminal) map onto the
# same actions as the keys and the declared button row, so every
# surface plays identically: left/right/hold/pulse/pilot/level and
# hint/next/reset/help.
is_reset : Str -> Bool
is_reset = |key| key == "reset" or key == "Reset" or key == "RESET" or key == "restart" or key == "r" or key == "R"

is_next : Str -> Bool
is_next = |key| key == "next" or key == "Next" or key == "NEXT" or key == "continue" or key == "n" or key == "N"

is_hint : Str -> Bool
is_hint = |key| key == "hint" or key == "Hint" or key == "HINT" or key == "h" or key == "H"

is_help : Str -> Bool
is_help = |key| key == "help" or key == "Help" or key == "HELP" or key == "?"

is_level : Str -> Bool
is_level = |key| key == "v" or key == "V" or key == "level" or key == "Level" or key == "skill"

move_key : Str -> Str
move_key = |key|
    if key == "a" or key == "A" or key == "left" or key == "Left" or key == "ArrowLeft" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "ArrowRight" { "d" }
    else if key == "w" or key == "W" or key == "hold" or key == "Hold" or key == "wait" or key == "tick" or key == "space" or key == "ArrowUp" { "w" }
    else if key == "x" or key == "X" or key == "pulse" or key == "Pulse" { "x" }
    else if key == "b" or key == "B" or key == "pilot" or key == "Pilot" or key == "auto" { "b" }
    else { "" }

# Reset replays the same seed at the same level (it used to drop the
# chosen difficulty back to Normal).
reset_model : Model -> Model
reset_model = |m| {
    ..init(m.seed), difficulty: m.difficulty,
    notice: "Reset - same seed, ${level(m)} level. Catch 8 stars by beat 36.",
}

# Next always continues: after a win it escalates the level (capped
# at Hard), after a loss or a mid-sweep skip it keeps the level; the
# seed advances either way so the field changes.
next_model : Model -> Model
next_model = |m| {
    seed = (m.seed + 1) % 4
    difficulty = if m.phase == "won" and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }
    verb = if m.phase == "won" and m.difficulty < 3 { "Escalated to" }
        else if m.phase == "won" { "Next sweep at" }
        else if m.phase == "lost" { "New sweep at" }
        else { "Skipped to a new sweep at" }
    {
        ..init(seed), difficulty: difficulty,
        notice: "${verb} ${Record.level_name(difficulty)} (seed ${seed.to_str()}). Catch 8 stars by beat 36.",
    }
}

# Hint names the pilot's move without spending a beat.
hint_model : Model -> Model
hint_model = |m|
    if m.phase == "won" {
        { ..m, notice: "Hint: [Next] starts a harder sweep; [Reset] replays this seed and level." }
    } else if m.phase == "lost" {
        { ..m, notice: "Hint: [Next] tries a new seed at this level; [Reset] retries this one." }
    } else {
        due = (m.turns / 3 + 1) * 3
        beats = due - m.turns
        action = if pilot(m) == "a" { "steer left (A)" }
            else if pilot(m) == "d" { "steer right (D)" }
            else if pilot(m) == "x" { "fire a pulse (X)" }
            else { "hold position (W)" }
        { ..m, notice: "Hint: ${action} - next star is column ${(target(m, due) + 1).to_str()} of 7 in ${beats.to_str()} beat(s). B (pilot) makes this move." }
    }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if Str.starts_with(key, "{") { button(m, key) }
    else if RocCap.is_beat(key) and key != "tick" {
        # Host clock: idle beats only once the sweep is under way.
        if m.turns > 0 and m.phase == "in_progress" { step(m, "w") } else { m }
    }
    else if is_reset(key) { reset_model(m) }
    else if is_next(key) { next_model(m) }
    else if is_help(key) {
        { ..m, help: !m.help, notice: if m.help { "Help hidden." } else { "Help shown below the buttons." } }
    }
    else if is_hint(key) { hint_model(m) }
    else if is_level(key) {
        if m.phase != "in_progress" {
            { ..m, notice: "Sweep over - [Next] for another sweep, [Reset] to replay." }
        } else if m.path == "" {
            # No transient notice here: difficulty is recorded in the
            # snapshot header, so its feedback is derived in the view
            # (status line at turn 0) and restore equality holds.
            { ..m, difficulty: 1 + m.difficulty % 3, notice: "" }
        } else {
            { ..m, notice: "Level is locked once the sweep starts - [Reset], then V, to change it." }
        }
    }
    else {
        move = move_key(key)
        if move == "" {
            { ..m, notice: "Unknown command - try left/right/hold/pulse/pilot/level or hint/next/reset/help." }
        } else if m.phase != "in_progress" {
            { ..m, notice: "Sweep over - [Next] for another sweep, [Reset] to replay." }
        } else { step(m, move) }
    }

# On-screen buttons: the declared row
#   [<] [hold] [>] [pulse] [pilot] [level] [Hint] [Next] [Reset] [Help]
# sits at view line 15 (goal/board/status lines above it are fixed
# height; help text expands below it). A click/tap on a button cell
# sends the same command the keyboard or terminal would, so button
# play replays through the identical tape.
button : Model, Str -> Model
button = |m, raw| {
    match RocJson.decode(raw) {
        Ok(doc) => {
            is_click = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
            x = RocJson.get_number_u64_or(doc, "x", 255)
            y = RocJson.get_number_u64_or(doc, "y", 255)
            key = if !is_click or y != 15 { "" }
                else if x < 4 { "a" }
                else if x < 11 { "w" }
                else if x < 15 { "d" }
                else if x < 23 { "x" }
                else if x < 31 { "b" }
                else if x < 39 { "v" }
                else if x < 46 { "hint" }
                else if x < 53 { "next" }
                else if x < 61 { "reset" }
                else if x < 67 { "help" }
                else { "" }
            if key == "" { m } else { update(m, 1, key) }
        }
        Err(_) => m
    }
}

records : Model -> Str
records = |m| Record.completion({
    app_id: "orbit-sweep", title: "Orbit Sweep", phase: m.phase, level: level(m), difficulty: m.difficulty, score: score(m),
    fields: [{ name: "turns", value: m.turns }],
})

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Only accepted turns enter the replay. A fixed header stores the seed
# and initial difficulty independently of how often V was pressed.
snapshot : Model -> Str
snapshot = |m| "OS1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}"

digit : List(U8), U64 -> U64
digit = |bytes, offset| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: offset, len: 1 }))) {
    Ok(n) => n
    Err(_) => 0
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 5 or List.len(bytes) > 41 {
        init(0)
    } else {
        start = init(digit(bytes, 3))
        difficulty = digit(bytes, 4)
        if difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play({ ..start, difficulty: difficulty }, RocText.text_of(List.drop_first(bytes, 5)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}


init : U64 -> Model
init = |seed| {
    seed: seed % 4, difficulty: 2, lane: 3, hull: 3, energy: 2,
    field: 0, stars: 0, streak: 0, points: 0, turns: 0, phase: "in_progress", path: "",
    notice: "", help: Bool.False,
}

# The beacon swings from port to starboard. Other seeds reverse
# the first swing or move the beacons one lane toward the rails.
target : Model, U64 -> U64
target = |m, t| {
    swing = ((t + 2) / 3 + (m.seed % 2) * 2) % 4
    radius = 2 + m.seed / 2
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
        { ..m, notice: "No pulses left - every 4th star refills one. Steer or hold instead." }
    } else if key == "x" and m.field > 0 {
        { ..m, notice: "Shield is already up for the next row - steer or hold instead." }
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
            if phase == "won" { "Star 8/8 caught (+${gained.to_str()} pts). [Next] escalates, [Reset] replays." }
            else if hull == 0 { "Debris breached the hull. [Next] for a new seed, [Reset] to retry." }
            else if phase == "lost" { "Beat 36 ended with ${stars.to_str()}/8 stars. [Next] for a new seed, [Reset] to retry." }
            else if hit and due and !caught { "Debris hit in column ${(lane + 1).to_str()} and the star was missed - hull ${hull.to_str()}/3, streak broken." }
            else if hit { "Debris hit in column ${(lane + 1).to_str()} - hull ${hull.to_str()}/3, streak broken." }
            else if caught and pulse { "Star ${stars.to_str()}/8 caught (+${gained.to_str()} pts, streak ${streak.to_str()}); pulse shield is up." }
            else if caught { "Star ${stars.to_str()}/8 caught (+${gained.to_str()} pts, streak ${streak.to_str()})." }
            else if due { "Missed the star in column ${(target(m, turns) + 1).to_str()} - streak broken, ${(8 - stars).to_str()} still needed." }
            else if pulse { "Pulse fired - shield covers this row and the next. Pulses left ${energy.to_str()}." }
            else if (key == "a" or key == "d") and lane == m.lane { "Rail - already in column ${(lane + 1).to_str()}; held position for a beat." }
            else { "" }
        {
            ..m, lane: lane, hull: hull, stars: stars, streak: streak, points: points,
            turns: turns, energy: energy, field: if pulse { 1 } else { 0 },
            phase: phase, path: "${m.path}${key}", notice: notice,
        }
    } else {
        { ..m, notice: "Unknown command - try left/right/hold/pulse/pilot/level or hint/next/reset/help." }
    }
}

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 136 - m.turns + 20 * m.hull + 10 * m.energy } else { 0 }
    m.points + bonus
}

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
    else if needed > chances { "8 stars are unreachable now (${needed.to_str()} needed, ${chances.to_str()} star beat(s) left) - [Next] to skip or [Reset]." }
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
    status = if m.phase == "won" { "WIN! Eight stars rescued - final score ${score(m).to_str()} pts. [Next] escalates, [Reset] replays." }
        else if m.phase == "lost" and m.hull == 0 { "LOSE: hull breached at ${m.stars.to_str()}/8 stars, score ${score(m).to_str()} pts. [Next] new seed, [Reset] retry." }
        else if m.phase == "lost" { "LOSE: storm ended at ${m.stars.to_str()}/8 stars, score ${score(m).to_str()} pts. [Next] new seed, [Reset] retry." }
        else if danger != "" and m.notice != "" { "DANGER: ${danger} ${m.notice}" }
        else if danger != "" { "DANGER: ${danger}" }
        else if m.notice != "" { m.notice }
        else if m.streak >= 3 { "Streak x${m.streak.to_str()}! Keep catching." }
        else if m.field > 0 { "Shield covers the next row." }
        else if m.turns == 0 { "Level: ${level(m)} (seed ${m.seed.to_str()}). V cycles Easy/Normal/Hard before launch; your first move starts the clock." }
        else { "Catch * and avoid ! on impact." }
    shield = if m.field > 0 { "up" } else { "down" }
    help_text = if m.help {
        "\nHow to play:\n- Steer A/D (left/right) one column, W (hold/tick) stays, X (pulse) shields two rows.\n- B (pilot) makes one debris-safe move toward the next star; [Hint] only suggests it.\n- Stars land every 3rd beat; debris (!) costs 1 hull and breaks your streak.\n- V (level) cycles Easy/Normal/Hard before your first move.\n- [Next] starts a new seed (harder after a win); [Reset] replays this seed and level.\n- Type hint/next/reset/help or tap the buttons. Score: 100/star plus streak bonus."
    } else { "" }
    "ORBIT SWEEP  ${level(m)}  Seed ${m.seed.to_str()}  ${score(m).to_str()} pts\nGoal: catch 8 stars (*) by beat 36 - avoid debris (!), protect the hull.\n${board}\nStars ${m.stars.to_str()}/8  Streak ${m.streak.to_str()}  Beat ${m.turns.to_str()}/36  Time left ${(36 - m.turns).to_str()}\nHull ${m.hull.to_str()}/3  Pulses ${m.energy.to_str()}  Shield ${shield}\n${status}\nA/D steer  W hold  X pulse  B pilot  V level before play - or type left/right/hold/pulse/pilot/level/hint/next/reset/help\n[<] [hold] [>] [pulse] [pilot] [level] [Hint] [Next] [Reset] [Help]${help_text}"
}

# Oracle: the eight catches are worth 800 plus 5 * (0 + ... + 7).
# The remaining twelve beats, three hull and two pulses add 192.
finish : Model
finish = play(init(0), "aawddwddwaawaawddwddwaaw")
expect finish.phase == "won" and finish.stars == 8 and finish.points == 940 and score(finish) == 1142
expect finish == List.fold(List.repeat("b", 24), init(0), |m, k| update(m, 1, k))
expect play(init(0), "aaw").stars == 1 and play(init(0), "aawwww").streak == 0
expect play(init(0), "d").hull == 2 and play(init(0), "dww").phase == "lost"
expect play(init(0), "xd").hull == 3 and play(init(0), "xdw").hull == 2
# A refused pulse spends no beat but explains itself in the notice.
expect play(init(0), "xx").turns == 1 and Str.contains(play(init(0), "xx").notice, "Shield is already up")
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
expect update(finish, 1, "reset").turns == 0 and update(finish, 1, "reset").seed == 0 and update(finish, 1, "reset").path == ""
# Moves after the sweep ends change nothing but say what to do next.
expect play(finish, "vwasdx").phase == "won" and play(finish, "vwasdx").path == finish.path and Str.contains(play(finish, "vwasdx").notice, "[Next]")
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("OS104") == init(0) and restore("OS152?") == init(0)
expect restore("OS102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")

# Buttons: clicking the declared row (line 15) steers/pulses and
# runs Hint/Next/Reset/Help exactly like the keys and text commands;
# clicks elsewhere and non-click releases do nothing.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
expect update(init(0), 1, click_at("1", "15")) == play(init(0), "a")
expect update(init(0), 1, click_at("6", "15")) == play(init(0), "w")
expect update(init(0), 1, click_at("12", "15")) == play(init(0), "d")
expect update(init(0), 1, click_at("18", "15")) == play(init(0), "x")
expect update(init(0), 1, click_at("26", "15")) == play(init(0), "b")
expect update(init(0), 1, click_at("34", "15")) == play(init(0), "v")
expect update(init(0), 1, click_at("41", "15")) == update(init(0), 1, "hint")
expect update(finish, 1, click_at("48", "15")) == update(finish, 1, "next")
expect update(play(init(0), "vd"), 1, click_at("56", "15")).difficulty == 3
expect update(init(0), 1, click_at("63", "15")).help == Bool.True
expect update(init(0), 1, click_at("1", "3")) == init(0)
expect update(init(0), 1, "{\"type\":\"pointer\"}") == init(0)
expect Str.contains(view(init(0)), "[<] [hold] [>] [pulse] [pilot] [level] [Hint] [Next] [Reset] [Help]")
expect Str.contains(view(init(0)), "Goal: catch 8 stars")
# Pulse refill: spending a pulse then catching the 4th star restores it.
expect {
    spent = play(init(0), "xaawddwddwaaw")
    spent.stars == 4 and spent.energy == 2
}

# Text commands play a whole sweep to a win and to a loss, exactly
# like the keys; both endings offer Next/Reset instead of dead-ending.
expect List.fold(List.repeat("pilot", 24), init(0), |m, k| update(m, 1, k)) == finish
expect Str.contains(view(finish), "[Next] escalates")
expect {
    wreck = List.fold(["right", "hold", "hold"], init(0), |m, k| update(m, 1, k))
    wreck.phase == "lost" and wreck.hull == 0 and Str.contains(view(wreck), "LOSE")
}
expect {
    aliases = List.fold(["left", "left", "hold"], init(0), |m, k| update(m, 1, k))
    aliases.stars == 1 and Str.contains(aliases.notice, "+100 pts")
}
expect update(init(0), 1, "pulse") == play(init(0), "x") and update(init(0), 1, "level") == play(init(0), "v")
expect update(init(0), 1, "wait") == play(init(0), "w") and update(init(0), 1, "auto") == play(init(0), "b")

# Next escalates after a win, keeps the level after a loss or a
# mid-sweep skip, and always advances the seed. Reset keeps both.
expect update(finish, 1, "next").difficulty == 3 and update(finish, 1, "next").seed == 1 and update(finish, 1, "next").turns == 0
expect update(play(init(0), "vdww"), 1, "next").difficulty == 3 and update(play(init(0), "vdww"), 1, "next").seed == 1
expect update(play(init(0), "d"), 1, "next").difficulty == 2 and update(play(init(0), "d"), 1, "next").seed == 1
expect update({ ..finish, difficulty: 3 }, 1, "next").difficulty == 3
expect update(play(init(0), "vd"), 1, "reset").difficulty == 3 and update(play(init(0), "vd"), 1, "restart").turns == 0
expect restore(snapshot(update(finish, 1, "next"))).difficulty == 3 and restore(snapshot(update(finish, 1, "next"))).seed == 1

# Hint suggests without spending a beat; Help toggles below the
# button row, which stays clickable at line 15 while help is shown.
expect update(init(0), 1, "hint").turns == 0 and Str.contains(update(init(0), 1, "hint").notice, "steer left")
expect Str.contains(update(finish, 1, "h").notice, "[Next]")
expect Str.contains(view(update(init(0), 1, "help")), "How to play:")
expect update(update(init(0), 1, "help"), 1, "help").help == Bool.False
expect update(play(update(init(0), 1, "help"), "d"), 1, click_at("56", "15")).turns == 0

# Invalid input and refused actions explain themselves, spending
# no beat; scoring feedback names the points just earned.
expect update(init(0), 1, "frobnicate").turns == 0 and Str.contains(update(init(0), 1, "frobnicate").notice, "Unknown command")
expect Str.contains(update({ ..init(0), energy: 0 }, 1, "x").notice, "No pulses left")
expect Str.contains(play(init(0), "aaw").notice, "Star 1/8 caught (+100 pts")
expect Str.contains(play(init(0), "www").notice, "Missed the star")
expect Str.contains(play(init(0), "d").notice, "Debris hit")

# DANGER shows when the hull is one hit from gone and when eight
# stars can no longer be reached; a fresh sweep shows none.
expect Str.contains(view(play(init(0), "dd")), "DANGER: hull at 1/3")
expect Str.contains(view({ ..init(0), stars: 5, turns: 30 }), "DANGER: 8 stars are unreachable")
expect Str.contains(view(init(0)), "DANGER") == Bool.False

# Legacy snapshots (seed, difficulty, resolved moves) still restore.
expect restore("OS102aaw").stars == 1 and restore("OS102aaw").difficulty == 2
