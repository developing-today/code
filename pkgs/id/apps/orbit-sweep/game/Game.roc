import lib.RocCap
import lib.RocJson
import lib.RocText
import kit.Record
import kit.Tape

# Eight future beats stay visible. A flight command changes lane
# before the bottom objects arrive. A pulse protects two beats.
Model : {
    seed : U64, difficulty : U64, lane : U64, hull : U64, energy : U64,
    field : U64, stars : U64, streak : U64, points : U64,
    turns : U64, phase : Str, path : Str,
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

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if Str.starts_with(key, "{") { button(m, key) }
    else if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if m.turns > 0 and RocCap.is_beat(key) { step(m, "w") }
    else if key == "v" and m.path == "" {
        { ..m, difficulty: 1 + m.difficulty % 3 }
    }
    else { step(m, key) }

# On-screen buttons (bottom row of the view): a click/tap on a button
# cell sends the same key the keyboard would, so button play replays
# through the identical tape. Keyboard play is unchanged.
button : Model, Str -> Model
button = |m, raw| {
    match RocJson.decode(raw) {
        Ok(doc) => {
            is_click = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
            x = RocJson.get_number_u64_or(doc, "x", 255)
            y = RocJson.get_number_u64_or(doc, "y", 255)
            key = if !is_click or y != 15 { "" }
                else if x < 5 { "a" }
                else if x < 13 { "w" }
                else if x < 18 { "d" }
                else if x < 27 { "x" }
                else if x < 36 { "b" }
                else if x < 44 { "v" }
                else if x < 53 { "reset" }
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

pilot : Model -> Str
pilot = |m| {
    goal = target(m, m.turns + 1)
    if goal > m.lane { "d" }
    else if goal < m.lane { "a" }
    else if hazard(m, m.turns + 1, m.lane) and m.energy > 0 { "x" }
    else { "w" }
}

step : Model, Str -> Model
step = |m, input| {
    key = if input == "b" { pilot(m) } else { input }
    pulse = key == "x" and m.energy > 0 and m.field == 0
    if key == "a" or key == "d" or key == "w" or pulse {
        lane = if key == "a" and m.lane > 0 { m.lane - 1 }
            else if key == "d" and m.lane < 6 { m.lane + 1 }
            else { m.lane }
        turns = m.turns + 1
        hit = !pulse and hazard(m, turns, lane)
        hull = if hit { m.hull - 1 } else { m.hull }
        due = turns % 3 == 0
        caught = due and lane == target(m, turns)
        stars = if caught { m.stars + 1 } else { m.stars }
        streak = if caught { m.streak + 1 } else if due or hit { 0 } else { m.streak }
        points = if caught { m.points + 100 + m.streak * 5 } else { m.points }
        energy = if pulse { m.energy - 1 } else if caught and stars % 4 == 0 and m.energy < 3 { m.energy + 1 } else { m.energy }
        phase =
            if stars == 8 { "won" }
            else if hull == 0 or turns == 36 { "lost" }
            else { "in_progress" }
        {
            ..m, lane: lane, hull: hull, stars: stars, streak: streak, points: points,
            turns: turns, energy: energy, field: if pulse { 1 } else { 0 },
            phase: phase, path: "${m.path}${key}",
        }
    } else { m }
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

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_z, row| {
        cells = List.map_with_index(List.repeat("", 7), |_v, x| tile(m, m.turns + 8 - row, x))
        Str.join_with(cells, " ")
    })
    board = Str.join_with(rows, "\n")
    hint = if m.phase == "won" { "WIN! Eight stars rescued." }
        else if m.hull == 0 { "Hull breached. Reset to retry." }
        else if m.phase == "lost" { "Storm ended. Reset to retry." }
        else if m.streak >= 3 { "Streak x${m.streak.to_str()}! Keep catching." }
        else if m.field > 0 { "Shield covers the next row." }
        else { "Catch * and avoid ! on impact." }
    "ORBIT SWEEP  ${level(m)}  ${score(m).to_str()} pts\n${board}\nStars ${m.stars.to_str()}/8  Streak ${m.streak.to_str()}  Time ${(36 - m.turns).to_str()}\nHull ${m.hull.to_str()}  Pulses ${m.energy.to_str()}\n${hint}\nA/D steer  W hold  X pulse (refills every 4 stars)\nB pilot  V skill before play\n[<]  [hold]  [>]  [pulse]  [pilot]  [level]  [reset]"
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
expect play(init(0), "xx") == play(init(0), "x") and play(init(0), "xwxwx") == play(init(0), "xwxw")
expect play(init(0), "vww").hull == 2 and play(init(0), "ww").hull == 3
expect play(init(0), "vvdd").hull == 2 and play(init(0), "dd").hull == 1
expect play(init(0), "dv") == play(init(0), "d") and play(init(0), "aaaa").lane == 0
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
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvv?") == init(0)
expect update(init(0), 0, "tick") == init(0)
expect update(finish, 1, "reset") == init(0)
expect play(finish, "vwasdx") == finish
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("OS104") == init(0) and restore("OS152?") == init(0)
expect restore("OS102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")

# Buttons: clicking the bottom row steers/pulses/resets exactly like
# the keys; clicks elsewhere and non-click releases do nothing.
click_at : Str, Str -> Str
click_at = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
expect update(init(0), 1, click_at("1", "15")) == play(init(0), "a")
expect update(init(0), 1, click_at("15", "15")) == play(init(0), "d")
expect update(init(0), 1, click_at("22", "15")) == play(init(0), "x")
expect update(play(init(0), "d"), 1, click_at("48", "15")) == init(0)
expect update(init(0), 1, click_at("1", "3")) == init(0)
expect Str.contains(view(init(0)), "[pulse]")
# Pulse refill: spending a pulse then catching the 4th star restores it.
expect {
    spent = play(init(0), "xaawddwddwaaw")
    spent.stars == 4 and spent.energy == 2
}
