import lib.RocCap
import lib.RocText
import kit.Record
import kit.Tape

# A ribbon has an oldest tip, a growing body and a head. Only
# the oldest tip vacates on an ordinary move. Fruit keeps it in play.
Model : {
    seed : U64, difficulty : U64, pos : U64, tail : List(U64),
    fruit : U64, shed : Bool, turns : U64, phase : Str, path : Str,
    combo : U64, bonus : U64, last_fruit : U64,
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
    else if m.turns > 0 and RocCap.is_beat(key) { coast(m) }
    else if key == "v" and m.path == "" {
        { ..m, difficulty: 1 + m.difficulty % 3 }
    }
    else { step(m, key) }

records : Model -> Str
records = |m| Record.completion({
    app_id: "ribbon-rush", title: "Ribbon Rush", phase: m.phase, level: level(m), difficulty: m.difficulty, score: score(m),
    fields: [{ name: "turns", value: m.turns }],
})

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Only accepted turns enter the replay. A fixed header stores the seed
# and initial difficulty independently of how often V was pressed.
snapshot : Model -> Str
snapshot = |m| "RR1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}"

digit : List(U8), U64 -> U64
digit = |bytes, offset| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: offset, len: 1 }))) {
    Ok(n) => n
    Err(_) => 0
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 5 or List.len(bytes) > 65 {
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
    seed: seed % 9, difficulty: 2, pos: 12, tail: [0, 11],
    fruit: 0, shed: Bool.False, turns: 0, phase: "in_progress", path: "",
    combo: 0, bonus: 0, last_fruit: 0,
}

goal : Model -> U64
goal = |m| {
    order = if m.seed % 2 == 0 { [16, 31, 75, 83, 67, 49] } else { [16, 67, 83, 75, 31, 49] }
    match List.get(order, m.fruit) {
        Ok(p) => p
        Err(_) => 99
    }
}

rock : U64 -> Bool
rock = |p| p == 36 or p == 28 or p == 62 or p == 70

# Beetles bounce on the central rail. Crossing the same square
# while a beetle leaves it still counts as contact.
beetle : Model, U64, U64 -> Bool
beetle = |m, p, turn| {
    beats = if m.difficulty == 1 { turn / 2 } else { turn }
    t = (2 + m.seed + beats) % 20
    x = if t <= 10 { t } else { 20 - t }
    p == 44 + x or (m.difficulty == 3 and p == 54 - x)
}

move_to : U64, Str -> U64
move_to = |p, key|
    if key == "w" and p >= 11 { p - 11 }
    else if key == "s" and p < 88 { p + 11 }
    else if key == "a" and p % 11 != 0 { p - 1 }
    else if key == "d" and p % 11 != 10 { p + 1 }
    else { p }

tangled : List(U64), U64 -> Bool
tangled = |tail, p| List.any(tail, |v| v == p)

# The last steering input survives a one-shot shed. An impact is
# recorded only when replay can reproduce the same boundary collision.
heading : Model -> Str
heading = |m| List.fold(Str.to_utf8(m.path), "d", |prior, byte|
    if byte == 120 { prior } else { RocText.text_of([byte]) })

coast : Model -> Model
coast = |m| {
    direction = heading(m)
    if move_to(m.pos, direction) == m.pos { step(m, ".") } else { step(m, direction) }
}

step : Model, Str -> Model
step = |m, key| {
    p = move_to(m.pos, key)
    cut = key == "x" and !m.shed
    if key == "." and m.turns > 0 and move_to(m.pos, heading(m)) == m.pos {
        { ..m, turns: m.turns + 1, path: "${m.path}.", phase: "lost" }
    } else if p == m.pos and !cut { m }
    else {
        turns = m.turns + 1
        grow = !cut and p == goal(m)
        kept = if grow { m.tail } else { List.drop_first(m.tail, 1) }
        tail = if cut { [] } else { List.append(kept, m.pos) }
        hit = rock(p) or tangled(tail, p) or beetle(m, p, m.turns) or beetle(m, p, turns)
        fruit = if grow and !hit { m.fruit + 1 } else { m.fruit }
        # Fruit chained within 8 turns builds a combo: +25, +50, ...
        combo =
            if grow and !hit and m.last_fruit > 0 and turns - m.last_fruit <= 8 { m.combo + 1 }
            else if grow and !hit { 1 }
            else { m.combo }
        bonus = m.bonus + (if grow and !hit and combo > 1 { 25 * (combo - 1) } else { 0 })
        phase =
            if hit { "lost" }
            else if fruit == 6 { "won" }
            else if turns == 60 { "lost" }
            else { "in_progress" }
        {
            ..m, pos: p, tail: tail, turns: turns, fruit: fruit, shed: m.shed or cut,
            phase: phase, path: "${m.path}${key}", combo: combo, bonus: bonus,
            last_fruit: if grow and !hit { turns } else { m.last_fruit },
        }
    }
}

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 180 - m.turns + (if m.shed { 0 } else { 30 }) } else { 0 }
    100 * m.fruit + bonus + m.bonus
}

tile : Model, U64 -> Str
tile = |m, p|
    if p == m.pos { "@" }
    else if rock(p) { "#" }
    else if beetle(m, p, m.turns) { "!" }
    else if p == goal(m) { "*" }
    else if tangled(m.tail, p) { "o" }
    else if beetle(m, p, m.turns + 1) { "+" }
    else { "." }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_z, y| {
        cells = List.map_with_index(List.repeat("", 11), |_v, x| tile(m, y * 11 + x))
        Str.join_with(cells, " ")
    })
    board = Str.join_with(rows, "\n")
    cut = if m.shed { "spent" } else { "ready" }
    hint =
        if m.phase == "won" { "WIN! All six fruits gathered." }
        else if m.phase == "lost" and rock(m.pos) { "Hit a rock. Reset to retry." }
        else if m.phase == "lost" and tangled(m.tail, m.pos) { "Tangled! Reset to retry." }
        else if m.phase == "lost" and beetle(m, m.pos, m.turns) { "Beetle got you! Reset to retry." }
        else if m.phase == "lost" and m.turns >= 60 { "Out of time - ${(6 - m.fruit).to_str()} fruit short. Reset to retry." }
        else if m.phase == "lost" { "Run ended. Reset to retry." }
        else if m.turns >= 50 { "Hurry! Eat * at ${(1 + goal(m) % 11).to_str()},${(1 + goal(m) / 11).to_str()}" }
        else { "Eat * at ${(1 + goal(m) % 11).to_str()},${(1 + goal(m) / 11).to_str()}   Avoid ! and +" }
    "RIBBON RUSH  ${level(m)}  ${score(m).to_str()} pts\n${board}\nFruit ${m.fruit.to_str()}/6  Time ${(60 - m.turns).to_str()}  Shed ${cut}${if m.combo > 1 { "  Combo x${m.combo.to_str()}" } else { "" }}\n${hint}\nWASD steer  X shed  V skill before play"
}

# Route oracle: cross on the right at turn 11 and reenter on
# the left at turn 25, then sprint toward the center star.
finish : Model
finish = play(init(0), "ddddddddssssssaaaaaaaawwwdddd")
expect finish.phase == "won" and finish.turns == 29 and score(finish) == 1156 and finish.combo == 6 and finish.bonus == 375
expect List.len(finish.tail) == 8 and finish.pos == 49
expect play(init(0), "dddd").fruit == 1 and List.len(play(init(0), "dddd").tail) == 3
expect play(init(0), "da").phase == "lost" and play(init(0), "dxa").phase == "in_progress"
expect play(init(0), "xx") == play(init(0), "x")
expect play(init(0), "ddss").phase == "lost"
expect play(init(0), "sssddddddd").phase == "lost" and play(init(0), "sssddddddd").turns == 10
expect {
    out = List.fold(List.repeat("da", 30), play(init(0), "x"), |m, keys| play(m, keys))
    out.phase == "lost" and out.turns == 60 and restore(snapshot(out)) == out
}
expect move_to(0, "a") == 0 and move_to(98, "s") == 98 and move_to(10, "d") == 10
expect tile(init(0), 46) == "!" and tile(init(0), 47) == "+" and tile(init(0), 11) == "o"
expect beetle(play(init(0), "v"), 52, 0) and !beetle(init(0), 52, 0)
expect beetle(play(init(0), "vv"), 46, 1) and beetle(init(0), 47, 1)
expect goal(play(init(1), "dddd")) == 67 and goal(play(init(0), "dddd")) == 31
expect play(init(2), "dv") == play(init(2), "d")
expect {
    halfway = play(init(3), "vdddxds")
    restore(snapshot(halfway)) == halfway and halfway.shed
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
expect restore("RR104") == init(0) and restore("RR152?") == init(0)
expect restore("RR102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"")
expect update(play(init(0), "v"), 1, "reset").difficulty == 3
expect Str.contains(view(play(init(0), "sssddddddd")), "Beetle got you") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")
