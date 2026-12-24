import lib.RocCap
import lib.RocText
import kit.Record
import kit.Tape

# Three towers with distinct spans. Decisions advance time one frame.
# The sentry occupies column nine and moves vertically through the sky.
Model : {
    seed : U64, difficulty : U64, stage : U64, x : U64, left : Bool,
    frame : U64, lives : U64, prism : Bool, spark : Bool, bank : U64,
    pulse : Bool, stun : U64, turns : U64, phase : Str, path : Str,
    notice : Str, combo : U64,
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
    ms = if m.difficulty == 1 { 600 } else if m.difficulty == 3 { 300 } else { 420 }
    RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)
}

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { { ..init(m.seed), difficulty: m.difficulty } }
    else if m.phase != "in_progress" { m }
    else if m.turns > 0 and RocCap.is_beat(key) { step(m, if m.frame == 0 { "s" } else if m.left { "a" } else { "d" }) }
    else if key == "v" and m.path == "" {
        { ..m, difficulty: 1 + m.difficulty % 3 }
    }
    else { step(m, key) }

records : Model -> Str
records = |m| Record.completion({
    app_id: "volt-vault", title: "Volt Vault", phase: m.phase, level: level(m), difficulty: m.difficulty, score: score(m),
    fields: [{ name: "turns", value: m.turns }],
})

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Only accepted turns enter the replay. A fixed header stores the seed
# and initial difficulty independently of how often V was pressed.
snapshot : Model -> Str
snapshot = |m| "VV1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}"

digit : List(U8), U64 -> U64
digit = |bytes, offset| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: offset, len: 1 }))) {
    Ok(n) => n
    Err(_) => 0
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 5 or List.len(bytes) > 105 {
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
    seed: seed % 8, difficulty: 2, stage: 1, x: 0, left: Bool.False,
    frame: 0, lives: 3, prism: Bool.False, spark: Bool.False, bank: 0,
    pulse: Bool.True, stun: 0, turns: 0, phase: "in_progress", path: "",
    notice: "", combo: 0,
}

first_gap : U64 -> U64
first_gap = |stage| if stage == 1 { 3 } else if stage == 2 { 4 } else { 2 }

last_gap : U64 -> U64
last_gap = |stage| if stage == 2 { 11 } else { 12 }

pit : U64, U64 -> Bool
pit = |stage, x| {
    a = first_gap(stage)
    b = last_gap(stage)
    width = if stage == 1 { 2 } else { 3 }
    (x >= a and x < a + width) or (x >= b and x < b + width)
}

height : U64 -> U64
height = |frame| if frame == 0 { 1 } else if frame == 2 { 4 } else { 3 }

# Easy spends six beats above the floor. Hard repeatedly sweeps
# the lower two levels, so a ground crossing always needs the pulse.
sentry : Model, U64 -> U64
sentry = |m, t| {
    now = t + m.seed + m.stage
    p = now % 8
    if m.difficulty == 1 {
        if p < 4 { p + 1 } else { 8 - p }
    } else if m.difficulty == 2 {
        if now % 4 == 3 { 2 } else { 1 + now % 4 }
    } else {
        1 + now % 2
    }
}

reenter : Model -> Model
reenter = |m| {
    ..m, x: 0, frame: 0, left: Bool.False, prism: Bool.False, spark: Bool.False,
    pulse: Bool.True, stun: 0,
}

advance : Model, Str -> Model
advance = |m, key| {
    walk = key == "a" or key == "d" or key == "w"
    left = if key == "a" { Bool.True } else if key == "d" { Bool.False } else { m.left }
    x =
        if !walk { m.x }
        else if left and m.x > 0 { m.x - 1 }
        else if !left and m.x < 17 { m.x + 1 }
        else { m.x }
    frame = if key == "w" { 1 } else if m.frame == 0 { 0 } else { (m.frame + 1) % 4 }
    y = height(frame)
    turns = m.turns + 1
    stun = if key == "x" { 3 } else { m.stun }
    hit = x == 9 and stun == 0 and (y == sentry(m, m.turns) or y == sentry(m, turns))
    fell = frame == 0 and pit(m.stage, x)
    got_prism = !m.prism and x == first_gap(m.stage) + 1 and y == 4
    got_spark = !m.spark and x == last_gap(m.stage) + 1 and y == 4
    prism = m.prism or got_prism
    spark = m.spark or got_spark
    # Combo: consecutive pickups without dying pay 25, 50, 75, ... so a
    # clean run through all three towers is worth far more than a scrappy
    # one. Death resets the combo (see below).
    picked = (if got_prism { 1 } else { 0 }) + (if got_spark { 1 } else { 0 })
    combo = m.combo + picked
    bonus = if picked == 0 { 0 } else { 25 * combo }
    notice =
        if got_prism { "Prism! Combo x${combo.to_str()} +${bonus.to_str()}" }
        else if got_spark { "Spark! Combo x${combo.to_str()} +${bonus.to_str()}" }
        else if key == "x" { "Pulse fired: sentry stunned!" }
        else { "" }
    moved = {
        ..m, x: x, left: left, frame: frame, prism: prism, spark: spark,
        turns: turns, path: "${m.path}${key}", pulse: m.pulse and key != "x",
        stun: if stun > 0 { stun - 1 } else { 0 },
        bank: m.bank + bonus, combo: combo, notice: notice,
    }
    if hit or fell {
        lives = m.lives - 1
        why = if hit { "Sentry zapped you!" } else { "You fell in the pit!" }
        retry = { ..moved, lives: lives, combo: 0, notice: "${why} Combo lost." }
        if lives == 0 { { ..retry, phase: "lost" } } else { reenter(retry) }
    } else if x == 17 and frame == 0 and prism {
        bank = moved.bank + 150 + (if spark { 50 } else { 0 })
        charged = { ..moved, bank: bank, notice: "Tower ${m.stage.to_str()} charged! +150" }
        if m.stage == 3 { { ..charged, phase: "won" } }
        else { reenter({ ..charged, stage: m.stage + 1 }) }
    } else { moved }
}

step : Model, Str -> Model
step = |m, key|
    if key == "a" or key == "d" or key == "s" or (key == "w" and m.frame == 0) or (key == "x" and m.pulse) {
        next = advance(m, key)
        if next.turns >= 100 and next.phase == "in_progress" { { ..next, phase: "lost" } }
        else { next }
    } else { m }

score : Model -> U64
score = |m| if m.phase == "won" { m.bank + 100 + m.lives * 10 + 100 - m.turns } else { m.bank }

tile : Model, U64, U64 -> Str
tile = |m, x, y|
    if x == m.x and y == height(m.frame) { "@" }
    else if y == 0 { if pit(m.stage, x) { "~" } else { "#" } }
    else if x == 9 and y == sentry(m, m.turns) { if m.stun > 0 { "o" } else { "!" } }
    else if x == 17 and y == 1 { "H" }
    else if !m.prism and x == first_gap(m.stage) + 1 and y == 4 { "*" }
    else if !m.spark and x == last_gap(m.stage) + 1 and y == 4 { "+" }
    else { " " }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 7), |_z, row| {
        cells = List.map_with_index(List.repeat("", 18), |_v, x| tile(m, x, 6 - row))
        Str.join_with(cells, "")
    })
    board = Str.join_with(rows, "\n")
    aim = if m.left { "Left" } else { "Right" }
    pulse = if m.pulse { "ready" } else if m.stun > 0 { "${m.stun.to_str()} left" } else { "spent" }
    hint =
        if m.notice != "" and m.phase == "in_progress" { m.notice }
        else if m.phase == "won" { "WIN! Three towers charged. Combo x${m.combo.to_str()}" }
        else if m.phase == "lost" { "Blackout. Reset to retry." }
        else if m.prism { "Reach H. Catch + for 50 extra." }
        else { "Jump one step before ~ for *." }
    "VOLT VAULT  ${m.stage.to_str()}/3  ${level(m)}  ${score(m).to_str()} pts\n${board}\nLives ${m.lives.to_str()}  Time ${(100 - m.turns).to_str()}  Aim ${aim}\nPulse ${pulse}  ! next height ${sentry(m, m.turns + 1).to_str()}\n${hint}\nA/D walk  W jump  S wait  X pulse\nV skill before play"
}

# Oracles: a jump advances four columns, with the apex on column
# two. Launching one cell before each gap collects all six pickups.
tower_one : Model
tower_one = play(init(0), "ddwdddddxdddwddddd")
tower_two : Model
tower_two = play(tower_one, "dddwddddxddwdddddd")
finish : Model
finish = play(tower_two, "dwddddddxdddwddddd")
expect tower_one.stage == 2 and tower_one.bank == 275 and tower_one.turns == 18 and tower_one.pulse and tower_one.combo == 2
expect tower_two.stage == 3 and tower_two.bank == 650 and tower_two.turns == 36 and tower_two.combo == 4
expect finish.turns == 54 and finish.lives == 3 and finish.phase == "won" and finish.combo == 6 and score(finish) == 1301
expect play(init(0), "ddw").frame == 1 and play(init(0), "ddww") == play(init(0), "ddw")
expect play(init(0), "ddwd").prism and play(init(0), "ddwddd").x == 6
expect play(init(0), "ddwdddaw").left and play(init(0), "ddwdddaw").x == 4
expect play(init(0), "ddd").lives == 2 and play(init(0), "ddd").x == 0
expect play(init(0), "ddddddddd").phase == "lost"
expect play(init(0), "xx") == play(init(0), "x")
expect play(init(0), "xss").stun == 0 and !play(init(0), "xss").pulse
expect play(init(0), "vddwdddddd").lives == 2
expect play(init(0), "vddwdddddd").prism == Bool.False
expect play(init(0), "vddwdddddxdd").lives == 3
expect sentry(play(init(0), "vv"), 2) == 4 and sentry(play(init(0), "v"), 2) == 2
expect play(init(0), "dv") == play(init(0), "d")
expect restore(snapshot(tower_two)) == tower_two
expect {
    out = List.fold(List.repeat("s", 100), init(1), |m, key| update(m, 1, key))
    out.phase == "lost" and out.lives == 3 and restore(snapshot(out)) == out
}
expect tile(init(0), 3, 0) == "~" and tile(init(0), 4, 4) == "*" and tile(init(0), 13, 4) == "+"

# Oracles: UI and records reflect the same state, the difficulty ring
# has three entries, and the snapshot is a canonical replay.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvv?") == init(0)
expect update(init(0), 0, "tick") == init(0)
expect update(finish, 1, "reset") == init(0)
expect play(finish, "vwasdx") == finish
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("VV104") == init(0) and restore("VV152?") == init(0)
expect restore("VV102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")

# Feedback oracles: deaths name their cause and kill the combo, pickups
# announce the combo, and reset keeps the chosen difficulty.
expect Str.contains(play(init(0), "ddd").notice, "pit")
expect Str.contains(play(init(0), "vddwdddddd").notice, "zapped")
expect Str.contains(play(init(0), "ddwd").notice, "Prism! Combo x1 +25")
expect play(init(0), "vddwdddddd").combo == 0
expect update(play(init(0), "v"), 1, "reset").difficulty == 3
