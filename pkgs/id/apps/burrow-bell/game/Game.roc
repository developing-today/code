import lib.RocCap
import lib.RocText
import kit.Record
import kit.Tape

# The shade can fly through bedrock. Walking into its cell, frozen
# or moving, is fatal. Chimes extend the player's supply of rings.
Model : {
    seed : U64, difficulty : U64, pos : U64, shade : U64,
    opened : List(Bool), chimes : U64, ore : U64, rings : U64,
    frozen : U64, turns : U64, phase : Str, path : Str,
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
    ms = if m.difficulty == 1 { 780 } else if m.difficulty == 3 { 480 } else { 600 }
    RocCap.beat_subscription(m.turns > 0 and m.phase == "in_progress", ms)
}

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if m.turns > 0 and RocCap.is_beat(key) { step(m, ".") }
    else if key == "v" and m.path == "" {
        { ..m, difficulty: 1 + m.difficulty % 3 }
    }
    else { step(m, key) }

records : Model -> Str
records = |m| Record.completion({
    app_id: "burrow-bell", title: "Burrow Bell", phase: m.phase, level: level(m), difficulty: m.difficulty, score: score(m),
    fields: [{ name: "turns", value: m.turns }],
})

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Only accepted turns enter the replay. A fixed header stores the seed
# and initial difficulty independently of how often V was pressed.
snapshot : Model -> Str
snapshot = |m| "BB1${m.seed.to_str()}${m.difficulty.to_str()}${m.path}"

digit : List(U8), U64 -> U64
digit = |bytes, offset| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: offset, len: 1 }))) {
    Ok(n) => n
    Err(_) => 0
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 5 or List.len(bytes) > 57 {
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
    seed: seed % 6, difficulty: 2, pos: 0, shade: 49,
    opened: List.repeat(Bool.False, 99), chimes: 0, ore: 0,
    rings: 2, frozen: 0, turns: 0, phase: "in_progress", path: "",
}

stone : U64 -> Bool
stone = |p| p == 14 or p == 25 or p == 29 or p == 30 or p == 45 or p == 46 or p == 63 or p == 73 or p == 70 or p == 81

## Each seed deals its chimes to different perimeter cells, so the
## winning route changes with the seed instead of being memorised once.
chime : Model, U64 -> Bool
chime = |m, p|
    if m.seed == 1 { p == 10 or p == 90 or p == 96 }
    else if m.seed == 2 { p == 6 or p == 88 or p == 94 }
    else if m.seed == 3 { p == 10 or p == 92 or p == 98 }
    else if m.seed == 4 { p == 4 or p == 88 or p == 98 }
    else if m.seed == 5 { p == 10 or p == 91 or p == 98 }
    else { p == 10 or p == 88 or p == 98 }

crystal : Model, U64 -> Bool
crystal = |m, p| p == 16 + m.seed % 3 or p == 75 or p == 34 + m.seed % 2 or p == 82 + m.seed % 3

dug : Model, U64 -> Bool
dug = |m, p| match List.get(m.opened, p) {
    Ok(v) => v
    Err(_) => Bool.False
}

destination : U64, Str -> U64
destination = |p, key|
    if key == "w" and p >= 11 { p - 11 }
    else if key == "s" and p < 88 { p + 11 }
    else if key == "a" and p % 11 != 0 { p - 1 }
    else if key == "d" and p % 11 != 10 { p + 1 }
    else { p }

# The shade fixes its horizontal bearing first, then climbs or dives.
pursue : U64, U64 -> U64
pursue = |from, to|
    if from % 11 < to % 11 { from + 1 }
    else if from % 11 > to % 11 { from - 1 }
    else if from < to { from + 11 }
    else if from > to { from - 11 }
    else { from }

hunts : U64, U64 -> Bool
hunts = |difficulty, turn|
    if difficulty == 1 { turn % 3 == 0 }
    else if difficulty == 2 { turn % 2 == 0 }
    else { turn % 3 != 1 }

## The shade wakes up as chimes are taken: from the second chime it
## hunts on its resting beats too (Normal and Hard), and with all
## three taken it hunts every beat, so the run home is a chase.
hunts_now : Model, U64 -> Bool
hunts_now = |m, turn|
    hunts(m.difficulty, turn) or m.chimes >= 3 or (m.chimes == 2 and m.difficulty >= 2 and turn % 2 == 1)

step : Model, Str -> Model
step = |m, key| {
    p = destination(m.pos, key)
    ring = key == "x" and m.rings > 0 and m.frozen == 0
    if stone(p) or (p == m.pos and !ring and !(key == "." and m.turns > 0)) {
        m
    } else {
        turns = m.turns + 1
        ice = if ring { 5 } else { m.frozen }
        shade = if ice == 0 and hunts_now(m, turns) { pursue(m.shade, p) } else { m.shade }
        fresh = !dug(m, p) and p != shade
        chimes = if fresh and chime(m, p) { m.chimes + 1 } else { m.chimes }
        ore = if fresh and crystal(m, p) { m.ore + 1 } else { m.ore }
        rings = if ring { m.rings - 1 } else if chimes > m.chimes { m.rings + 1 } else if ore > m.ore and ore % 2 == 0 { m.rings + 1 } else { m.rings }
        phase =
            if p == shade { "lost" }
            else if p == 0 and chimes == 3 { "won" }
            else if turns >= 52 { "lost" }
            else { "in_progress" }
        opened = match List.set(m.opened, p, Bool.True) {
            Ok(cells) => cells
            Err(_) => m.opened
        }
        {
            ..m, pos: p, shade: shade, opened: opened, chimes: chimes, ore: ore, rings: rings,
            frozen: if ice > 0 { ice - 1 } else { 0 }, turns: turns, phase: phase, path: "${m.path}${key}",
        }
    }
}

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 100 + 52 - m.turns + m.rings * 5 } else { 0 }
    100 * m.chimes + 40 * m.ore + bonus
}

tile : Model, U64 -> Str
tile = |m, p|
    if p == m.pos { "@" }
    else if p == m.shade { if m.frozen > 0 { "o" } else { "!" } }
    else if p == 0 { "H" }
    else if stone(p) { "#" }
    else if dug(m, p) { "." }
    else if chime(m, p) { "*" }
    else if crystal(m, p) { "+" }
    else { ":" }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_empty, y| {
        cells = List.map_with_index(List.repeat("", 11), |_zero, x| tile(m, y * 11 + x))
        Str.join_with(cells, " ")
    })
    board = Str.join_with(rows, "\n")
    hint =
        if m.phase == "won" { "WIN! All three chimes restored." }
        else if m.pos == m.shade { "Caught by the shade. Reset to retry." }
        else if m.phase == "lost" { "Night fell. Reset to retry." }
        else if m.chimes == 3 { "Return to H in the top left!" }
        else { "Collect 3 * then return to H." }
    danger =
        if m.frozen > 0 { "Frozen ${m.frozen.to_str()}" }
        else if hunts_now(m, m.turns + 1) { "Hunting" }
        else { "Resting" }
    "BURROW BELL  ${level(m)}  ${score(m).to_str()} pts\n${board}\nChimes ${m.chimes.to_str()}/3  Rings ${m.rings.to_str()}  Time ${(52 - m.turns).to_str()}\n! ${danger}  + ore ${m.ore.to_str()}/4 (every 2 = +ring)\n${hint}\nWASD dig  X ring  V skill before play"
}

# Oracles: the outside loop, rung once to slip the escalated shade on
# the way home, takes 37 turns and visits all chimes.
finish : Model
finish = play(init(0), "ssssssssddddddddddwwwxwwwwwaaaaaaaaaa")
expect finish.phase == "won" and finish.turns == 37 and finish.rings == 4 and score(finish) == 435
expect play(init(0), "aw") == init(0)
expect play(init(0), "ddds") == play(init(0), "ddd")
expect play(init(0), "ddv") == play(init(0), "dd")
expect play(init(0), "xx") == play(init(0), "x")
expect play(init(0), "xdddd").shade == 49 and play(init(0), "xdddd").frozen == 0
expect play(init(0), "dd").shade == 48 and play(init(0), "vvdd").shade == 49
expect play(init(0), "vddd").shade == 47 and play(init(0), "ddd").shade == 48
expect pursue(12, 1) == 1 and pursue(1, 12) == 12 and pursue(44, 44) == 44
expect play(init(0), "dddddsws").ore == 1
expect play(init(0), "xdddddssss").phase == "lost"
expect {
    edge = play(init(0), "dddddddddda")
    edge.chimes == 1 and play(edge, "d").chimes == 1 and restore(snapshot(edge)) == edge
}
expect {
    patrol = List.fold(List.repeat("da", 26), init(0), |m, keys| play(m, keys))
    patrol.phase == "lost" and patrol.turns <= 52
}
expect tile(init(0), 49) == "!" and tile(play(init(0), "x"), 49) == "o"
expect Str.contains(view(init(0)), "@ : : : : : : : : : *")

# Oracles: UI and records reflect the same state, the difficulty ring
# has three entries, and the snapshot is a canonical replay.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect play(init(0), "vvv?") == init(0)
expect update(init(0), 0, "tick") == init(0)
expect update(finish, 1, "reset") == init(0)
expect play(finish, "vwasdx") == finish
expect restore(snapshot(finish)) == finish and restore(snapshot(play(init(5), "vv"))) == play(init(5), "vv")
expect restore("${snapshot(finish)}x") == init(0)
expect restore("BB104") == init(0) and restore("BB152?") == init(0)
expect restore("BB102vv") == init(0) and restore("bad") == init(0)
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")
# Seed-dealt chimes, escalating shade, ore paying rings.
expect tile(init(1), 90) == "*" and tile(init(1), 88) == ":" and tile(init(4), 4) == "*"
expect !hunts_now(init(0), 3) and hunts_now({ ..init(0), chimes: 2 }, 3) and hunts_now({ ..init(0), chimes: 3, difficulty: 1 }, 4)
expect step({ ..init(0), pos: 15, ore: 1 }, "d").rings == 3 and step({ ..init(0), pos: 15, ore: 1 }, "d").ore == 2
