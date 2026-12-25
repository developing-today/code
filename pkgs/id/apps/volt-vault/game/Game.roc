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
    # Escalation: each tower beats 60 ms faster than the one before.
    base = if m.difficulty == 1 { 600 } else if m.difficulty == 3 { 300 } else { 420 }
    ms = base - (m.stage - 1) * 60
    RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)
}

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

# Text commands and shifted keys land on the same canonical keys the
# button deck sends, so the text box, the terminal, and the buttons all
# drive one path and snapshots only ever store a/d/w/s/x.
norm : Str -> Str
norm = |key|
    if key == "left" or key == "A" { "a" }
    else if key == "right" or key == "D" { "d" }
    else if key == "jump" or key == "up" or key == "W" or key == "space" { "w" }
    else if key == "wait" or key == "down" or key == "S" { "s" }
    else if key == "pulse" or key == "fire" or key == "X" { "x" }
    else if key == "skill" or key == "difficulty" or key == "V" { "v" }
    else if key == "restart" or key == "R" { "reset" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    k = norm(key)
    if k == "reset" { { ..init(m.seed), difficulty: m.difficulty } }
    else if m.phase != "in_progress" { m }
    else if m.turns > 0 and RocCap.is_beat(key) { step(m, if m.frame == 0 { "s" } else if m.left { "a" } else { "d" }) }
    else if k == "v" and m.path == "" {
        { ..m, difficulty: 1 + m.difficulty % 3 }
    }
    else { step(m, k) }
}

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
    # X in mid-air is a pulse jump: it restarts the arc (and still stuns
    # the sentry), so the one charge can rescue a bad jump, skip a gap,
    # or buy a safe sentry crossing -- but not all three.
    frame = if key == "w" or (key == "x" and m.frame != 0) { 1 } else if m.frame == 0 { 0 } else { (m.frame + 1) % 4 }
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
    # Waiting (including idle beats) keeps the last notice on screen so a
    # death cause or pickup is not erased 420 ms after it happens; the
    # next real move replaces it.
    notice =
        if got_prism { "Prism! Combo x${combo.to_str()} +${bonus.to_str()}" }
        else if got_spark { "Spark! Combo x${combo.to_str()} +${bonus.to_str()}" }
        else if key == "x" and m.frame != 0 { "Pulse jump! Sentry stunned!" }
        else if key == "x" { "Pulse fired: sentry stunned!" }
        else if x == 17 and frame == 0 and !prism { "Exit locked: fetch the prism * first!" }
        else if key == "s" { m.notice }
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
        # Later towers pay more, the spark adds 50, and finishing with the
        # pulse unspent adds 25: safety now or points later.
        award = 100 + 50 * m.stage + (if spark { 50 } else { 0 }) + (if moved.pulse { 25 } else { 0 })
        saved = if moved.pulse { " pulse saved!" } else { "" }
        charged = { ..moved, bank: moved.bank + award, notice: "Tower ${m.stage.to_str()} charged! +${award.to_str()}${saved}" }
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
    else if x == 17 and y == 1 { if m.prism { "H" } else { "h" } }
    else if !m.prism and x == first_gap(m.stage) + 1 and y == 4 { "*" }
    else if !m.spark and x == last_gap(m.stage) + 1 and y == 4 { "+" }
    else { " " }

view : Model -> Str
view = |m| {
    # Five rows cover every height in play (apex and sentry peak at 4);
    # the old seven-row board always showed two blank rows.
    rows = List.map_with_index(List.repeat("", 5), |_z, row| {
        cells = List.map_with_index(List.repeat("", 18), |_v, x| tile(m, x, 4 - row))
        Str.join_with(cells, "")
    })
    board = Str.join_with(rows, "\n")
    aim = if m.left { "Left" } else { "Right" }
    pulse = if m.pulse { "ready" } else if m.stun > 0 { "stun ${m.stun.to_str()} left" } else { "spent" }
    prism = if m.prism { "yes" } else { "no" }
    spark = if m.spark { "yes" } else { "no" }
    hint =
        if m.notice != "" and m.phase == "in_progress" { m.notice }
        else if m.phase == "won" { "WIN! Three towers charged. Score ${score(m).to_str()}  Combo x${m.combo.to_str()}" }
        else if m.phase == "lost" and m.turns >= 100 { "Out of time on tower ${m.stage.to_str()}. Bank ${m.bank.to_str()} pts." }
        else if m.phase == "lost" { "Blackout on tower ${m.stage.to_str()}. Bank ${m.bank.to_str()} pts." }
        else if m.turns == 0 { "Goal: grab * to open H, charge all 3 towers in 100 turns." }
        else if m.prism { "Reach H. Catch + for 50 extra." }
        else if m.x > first_gap(m.stage) + 1 { "Prism missed: head back and jump the first gap." }
        else { "Jump one step before ~ for *." }
    # Declared button row for the default-controls deck. V only exists
    # before the first move (skill locks once play starts), and a finished
    # game only offers restart, so the deck never shows a dead control.
    buttons =
        if m.phase != "in_progress" { "Buttons: [R Restart]" }
        else if m.path == "" { "Buttons: [A Left] [D Right] [W Jump] [S Wait] [X Pulse] [V Skill] [R Restart]" }
        else { "Buttons: [A Left] [D Right] [W Jump] [S Wait] [X Pulse] [R Restart]" }
    "VOLT VAULT  Tower ${m.stage.to_str()}/3  ${level(m)}  ${score(m).to_str()} pts\n${board}\nLives ${m.lives.to_str()}  Time ${(100 - m.turns).to_str()}  Aim ${aim}  Combo x${m.combo.to_str()}\nPrism ${prism}  Spark ${spark}  Pulse ${pulse}  Sentry ${sentry(m, m.turns).to_str()}->${sentry(m, m.turns + 1).to_str()}\n${hint}\n${buttons}\nText: left right jump wait pulse skill restart"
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
expect tower_two.stage == 3 and tower_two.bank == 700 and tower_two.turns == 36 and tower_two.combo == 4
expect finish.turns == 54 and finish.lives == 3 and finish.phase == "won" and finish.combo == 6 and score(finish) == 1451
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

# Second-pass oracles: pulse jump, saved-pulse bonus, locked exit,
# aliases, button row, escalation, and end screens played to completion.
# A jump launched two steps early falls in the pit; the same jump with a
# mid-air pulse restarts the arc, collects the prism, and lands safe.
expect play(init(0), "wdddd").lives == 2
expect play(init(0), "wddx").frame == 1 and play(init(0), "wddx").stun == 2
expect Str.contains(play(init(0), "wddx").notice, "Pulse jump")
expect play(init(0), "wddxddd").lives == 3 and play(init(0), "wddxddd").prism and play(init(0), "wddxddd").x == 6
# Clearing tower one without spending the pulse pays the 25 saved bonus
# on top of pickups (25 + 50), the 150 tower award, and the 50 spark.
expect play(init(0), "ddwddddddddwddddd").stage == 2 and play(init(0), "ddwddddddddwddddd").bank == 300
expect Str.contains(play(init(0), "ddwddddddddwddddd").notice, "pulse saved")
expect Str.contains(tower_one.notice, "Tower 1 charged! +200")
# A pulse jump can skip the prism entirely; the exit then stays locked
# (lowercase h) and says why instead of silently doing nothing.
expect play(init(0), "wdxdddddddddwddddd").x == 17 and play(init(0), "wdxdddddddddwddddd").phase == "in_progress"
expect Str.contains(play(init(0), "wdxdddddddddwddddd").notice, "Exit locked")
expect tile(init(0), 17, 1) == "h" and tile(play(init(0), "ddwd"), 17, 1) == "H"
# Waiting keeps the last notice up; the next real move clears it.
expect Str.contains(play(init(0), "ddwds").notice, "Prism! Combo x1")
expect play(init(0), "ddwdsd").notice == ""
# Text commands, shifted keys, and buttons are one path; aliases never
# reach the snapshot, and restart works from a finished game.
expect update(init(0), 1, "right") == play(init(0), "d") and update(init(0), 1, "D") == play(init(0), "d")
expect update(play(init(0), "dd"), 1, "jump") == play(init(0), "ddw")
expect update(init(0), 1, "skill").difficulty == 3 and update(init(0), 1, "V").difficulty == 3
expect update(finish, 1, "restart") == init(0) and update(finish, 1, "R") == init(0)
expect snapshot(update(init(0), 1, "right")) == snapshot(play(init(0), "d"))
# Declared button row: V is offered only before play, restart always,
# and a finished game offers nothing but restart.
expect Str.contains(view(init(0)), "[V Skill]") and Str.contains(view(init(0)), "[X Pulse]")
expect !Str.contains(view(play(init(0), "d")), "[V Skill]") and Str.contains(view(play(init(0), "d")), "[R Restart]")
expect Str.contains(view(finish), "Buttons: [R Restart]") and Str.contains(view(finish), "Score 1451")
# Status line names goal progress and both sentry sweep heights.
expect Str.contains(view(init(0)), "Prism no") and Str.contains(view(init(0)), "Sentry 2->3")
expect Str.contains(view(play(init(0), "ddwd")), "Prism yes")
expect Str.contains(view(init(0)), "Goal: grab * to open H")
# The beat clock speeds up every tower.
expect wants({ ..play(init(0), "d"), stage: 2 }) != wants(play(init(0), "d"))
expect wants({ ..play(init(0), "d"), stage: 3 }) != wants({ ..play(init(0), "d"), stage: 2 })
# Lose to completion both ways, with the cause on the end screen.
expect play(init(0), "ddddddddd").lives == 0 and Str.contains(view(play(init(0), "ddddddddd")), "Blackout on tower 1")
expect {
    out = List.fold(List.repeat("wait", 100), play(init(0), "d"), |m, key| update(m, 1, key))
    out.phase == "lost" and Str.contains(view(out), "Out of time")
}
