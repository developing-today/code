import lib.RocCap
import lib.RocText
import kit.Record
import kit.Tape

# The shade can fly through bedrock. Walking into its cell, frozen
# or moving, is fatal. Chimes extend the player's supply of rings.
# `msg` is the last-action feedback line: accepted turns rebuild it
# deterministically during snapshot replay, while rejected input,
# skill changes, help, reset and next only set it transiently (the
# snapshot stores seed, difficulty and accepted turns, never `msg`).
Model : {
    seed : U64, difficulty : U64, pos : U64, shade : U64,
    opened : List(Bool), chimes : U64, ore : U64, rings : U64,
    frozen : U64, turns : U64, phase : Str, path : Str, msg : Str,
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

help_text : Str
help_text = "Help: WASD dig, X ring freezes the shade 5 beats, . or tick waits, V skill before digging, R/reset restarts this burrow, N/next opens the next burrow after a win or loss. Collect 3 * chimes, then return to H. Avoid ! - contact is fatal, frozen or not."

skill_msg : U64 -> Str
skill_msg = |difficulty|
    if difficulty == 1 { "Skill Easy: the shade hunts 1 beat in 3, faster once chimes fall. Dig WASD to start." }
    else if difficulty == 3 { "Skill Hard: the shade hunts 2 beats in 3, faster once chimes fall. Dig WASD to start." }
    else { "Skill Normal: the shade hunts every other beat, faster once chimes fall. Dig WASD to start." }

end_msg : Model -> Str
end_msg = |m| {
    outcome = if m.phase == "won" { "won" } else { "lost" }
    "That burrow is finished (${outcome}, ${score(m).to_str()} pts). [N] next burrow or [R] retry this one."
}

## One canonical key per action, so the keyboard, the declared
## button row ([W] sends "W"; typed words like Reset work too), arrow
## keys and typed words all drive the same game. The replay path
## only ever stores canonical keys.
canonical : Str -> Str
canonical = |key|
    if key == "W" or key == "up" or key == "ArrowUp" { "w" }
    else if key == "S" or key == "down" or key == "ArrowDown" { "s" }
    else if key == "A" or key == "left" or key == "ArrowLeft" { "a" }
    else if key == "D" or key == "right" or key == "ArrowRight" { "d" }
    else if key == "X" or key == "ring" or key == "Ring" { "x" }
    else if key == "V" or key == "skill" or key == "Skill" { "v" }
    else if key == "r" or key == "R" or key == "reset" or key == "Reset" { "reset" }
    else if key == "n" or key == "N" or key == "next" or key == "Next" { "next" }
    else if key == "help" or key == "Help" { "?" }
    else if key == "wait" or key == "Wait" or key == "tick" { "." }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canonical(raw)
    if key == "reset" {
        # Restart keeps the burrow and the chosen skill; only the
        # run itself is wiped.
        { ..init(m.seed), difficulty: m.difficulty, msg: "Restarted burrow ${(m.seed + 1).to_str()} at ${level(m)}. Dig WASD to start; V changes skill first." }
    } else if key == "?" {
        { ..m, msg: help_text }
    } else if key == "next" {
        if m.phase == "in_progress" {
            { ..m, msg: "Finish this burrow first - N opens the next one after a win or loss. R restarts this burrow." }
        } else {
            seed = (m.seed + 1) % 6
            { ..init(seed), difficulty: m.difficulty, msg: "Next burrow ${(seed + 1).to_str()} of 6: new chime and ore layout, same ${level(m)} skill. Dig WASD to start." }
        }
    } else if m.phase != "in_progress" {
        # Stray clock beats after the end are ignored; a deliberate
        # keypress is told how to restart or move on.
        if RocCap.is_beat(raw) { m } else { { ..m, msg: end_msg(m) } }
    } else if m.turns > 0 and RocCap.is_beat(raw) {
        step(m, ".")
    } else if RocCap.is_beat(raw) {
        { ..m, msg: "The clock and shade wake on your first dig - WASD to move, V for skill." }
    } else if key == "v" {
        if m.path == "" {
            difficulty = 1 + m.difficulty % 3
            { ..m, difficulty: difficulty, msg: skill_msg(difficulty) }
        } else {
            { ..m, msg: "Skill is locked once digging starts - R resets this burrow, then V changes skill." }
        }
    } else {
        step(m, key)
    }
}

records : Model -> Str
records = |m| Record.completion({
    app_id: "burrow-bell", title: "Burrow Bell", phase: m.phase, level: level(m), difficulty: m.difficulty, score: score(m),
    fields: [{ name: "turns", value: m.turns }],
})

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# Only accepted turns enter the replay. A fixed header stores the seed
# and initial difficulty independently of how often V was pressed.
# Restore replays the path and accepts only a canonical snapshot:
# crafted seeds, difficulties, uppercase or control keys (r/n/?/v)
# in the path, and trailing junk all fail the equality check and
# fall back to a fresh game instead of a half-valid state.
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
    rings: 2, frozen: 0, turns: 0, phase: "in_progress", path: "", msg: "",
}

stone : U64 -> Bool
stone = |p| p == 14 or p == 25 or p == 29 or p == 30 or p == 45 or p == 46 or p == 63 or p == 73 or p == 70 or p == 81

## Each seed deals its chimes to different perimeter cells, so the
## winning route changes with the seed instead of being memorised once.
chime_cells : Model -> List(U64)
chime_cells = |m|
    if m.seed == 1 { [10, 90, 96] }
    else if m.seed == 2 { [6, 88, 94] }
    else if m.seed == 3 { [10, 92, 98] }
    else if m.seed == 4 { [4, 88, 98] }
    else if m.seed == 5 { [10, 91, 98] }
    else { [10, 88, 98] }

chime : Model, U64 -> Bool
chime = |m, p| List.fold(chime_cells(m), Bool.False, |found, cell| found or cell == p)

crystal : Model, U64 -> Bool
crystal = |m, p| p == 16 + m.seed % 3 or p == 75 or p == 34 + m.seed % 2 or p == 82 + m.seed % 3

dug : Model, U64 -> Bool
dug = |m, p| match List.get(m.opened, p) {
    Ok(v) => v
    Err(_) => Bool.False
}

abs_diff : U64, U64 -> U64
abs_diff = |a, b| if a > b { a - b } else { b - a }

distance : U64, U64 -> U64
distance = |a, b| abs_diff(a % 11, b % 11) + abs_diff(a // 11, b // 11)

## Straight-line directions to a target cell, e.g. "8 east and
## 3 south" - bedrock may force a detour, the hint says so.
place_phrase : U64, U64 -> Str
place_phrase = |from, to| {
    across =
        if to % 11 > from % 11 { "${(to % 11 - from % 11).to_str()} east" }
        else if to % 11 < from % 11 { "${(from % 11 - to % 11).to_str()} west" }
        else { "" }
    down =
        if to // 11 > from // 11 { "${(to // 11 - from // 11).to_str()} south" }
        else if to // 11 < from // 11 { "${(from // 11 - to // 11).to_str()} north" }
        else { "" }
    if across == "" and down == "" { "here" }
    else if across == "" { down }
    else if down == "" { across }
    else { "${across} and ${down}" }
}

nearest_chime : Model -> U64
nearest_chime = |m|
    List.fold(chime_cells(m), 99, |best, cell|
        if dug(m, cell) { best }
        else if best == 99 or distance(m.pos, cell) < distance(m.pos, best) { cell }
        else { best })

destination : U64, Str -> U64
destination = |p, key|
    if key == "w" and p >= 11 { p - 11 }
    else if key == "s" and p < 88 { p + 11 }
    else if key == "a" and p % 11 != 0 { p - 1 }
    else if key == "d" and p % 11 != 10 { p + 1 }
    else { p }

dir_word : Str -> Str
dir_word = |key|
    if key == "w" { "north" }
    else if key == "s" { "south" }
    else if key == "a" { "west" }
    else { "east" }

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

## Feedback for one accepted turn, derived only from the before and
## after states so snapshot replay reproduces it exactly.
describe : Model, Model, Str, Bool -> Str
describe = |before, after, key, ring| {
    left = if after.turns >= 52 { 0 } else { 52 - after.turns }
    total = score(after)
    chime_pts = 100 * after.chimes
    ore_pts = 40 * after.ore
    bonus = total - chime_pts - ore_pts
    wake = if after.difficulty >= 2 { " The shade wakes: it now hunts on resting beats too." } else { " One more chime and the shade hunts every beat." }
    base =
        if after.phase == "won" { "WIN! All 3 chimes home with ${left.to_str()} turns to spare. Score ${total.to_str()} = chimes ${chime_pts.to_str()} + ore ${ore_pts.to_str()} + bonus ${bonus.to_str()}. [N] next burrow, [R] replay." }
        else if after.phase == "lost" and after.pos == after.shade { "Caught by the shade on turn ${after.turns.to_str()}. Score ${total.to_str()} pts. [N] next burrow, [R] retry." }
        else if after.phase == "lost" { "Night fell on turn 52 with ${after.chimes.to_str()}/3 chimes. Score ${total.to_str()} pts. [N] next burrow, [R] retry." }
        else if after.chimes > before.chimes and after.chimes == 3 { "Chime 3/3 (+1 ring)! The shade now hunts EVERY beat - run home to H!" }
        else if after.chimes > before.chimes and after.chimes == 2 { "Chime 2/3 (+1 ring)!${wake}" }
        else if after.chimes > before.chimes { "Chime 1/3 (+1 ring)! Two to go - the shade wakes as chimes fall." }
        else if after.ore > before.ore and after.rings > before.rings { "Ore ${after.ore.to_str()}/4 (+40) - pair complete, +1 ring (${after.rings.to_str()} rings)." }
        else if after.ore > before.ore { "Ore ${after.ore.to_str()}/4 (+40). One more ore earns a ring." }
        else if ring { "Ring rung! Shade frozen for 5 beats (this one + 4 moves). Rings left ${after.rings.to_str()}." }
        else if key == "." { "You hold still and listen for the shade." }
        else if dug(before, after.pos) { "Back through your tunnel ${dir_word(key)}." }
        else { "Dug ${dir_word(key)} into fresh earth." }
    warn =
        if after.phase != "in_progress" { "" }
        else if distance(after.pos, after.shade) <= 1 and after.frozen > 0 { " The shade is beside you but frozen - move away before it thaws." }
        else if distance(after.pos, after.shade) <= 1 { " The shade is right beside you - ring it (X) or run!" }
        else if after.pos == 0 and after.chimes < 3 { " Home, but ${(3 - after.chimes).to_str()} chime(s) still missing." }
        else if left <= 10 and after.chimes < 3 { " Night in ${left.to_str()} turns - plan the run home." }
        else if left <= 10 { " Night in ${left.to_str()} turns!" }
        else { "" }
    "${base}${warn}"
}

step : Model, Str -> Model
step = |m, key| {
    p = destination(m.pos, key)
    ring = key == "x" and m.rings > 0 and m.frozen == 0
    if key == "x" and m.frozen > 0 {
        { ..m, msg: "Shade already frozen ${m.frozen.to_str()} more beat(s) - save the ring." }
    } else if key == "x" and m.rings == 0 {
        { ..m, msg: "No rings left - earn one per chime, or every 2 ore." }
    } else if stone(p) {
        { ..m, msg: "Bedrock # blocks that way - dig around it. The shade flies through it." }
    } else if p == m.pos and !ring and !(key == "." and m.turns > 0) {
        msg =
            if key == "." { "The clock and shade wake on your first dig - WASD to move, V for skill." }
            else if key == "w" or key == "a" or key == "s" or key == "d" { "Burrow wall that way - no tunnel there. Dig another direction." }
            else { "Unknown command - WASD dig, X ring, . wait, V skill, R reset, N next, ? help." }
        { ..m, msg: msg }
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
        moved = {
            ..m, pos: p, shade: shade, opened: opened, chimes: chimes, ore: ore, rings: rings,
            frozen: if ice > 0 { ice - 1 } else { 0 }, turns: turns, phase: phase, path: "${m.path}${key}",
        }
        { ..moved, msg: describe(m, moved, key, ring) }
    }
}

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 100 + 52 - m.turns + m.rings * 5 } else { 0 }
    100 * m.chimes + 40 * m.ore + bonus
}

tile : Model, U64 -> Str
tile = |m, p|
    if p == m.pos and p == m.shade { "X" }
    else if p == m.pos { "@" }
    else if p == m.shade { if m.frozen > 0 { "o" } else { "!" } }
    else if p == 0 { "H" }
    else if stone(p) { "#" }
    else if dug(m, p) { "." }
    else if chime(m, p) { "*" }
    else if crystal(m, p) { "+" }
    else { ":" }

shade_line : Model -> Str
shade_line = |m| {
    state =
        if m.phase == "won" { "left behind in the dark" }
        else if m.pos == m.shade { "caught you" }
        else if m.phase == "lost" { "still hunting as night fell" }
        else if m.turns == 0 { "sleeping until your first dig" }
        else if m.frozen > 0 { "frozen ${m.frozen.to_str()} more beat(s)" }
        else if hunts_now(m, m.turns + 1) { "hunting next beat" }
        else { "resting next beat" }
    "! Shade: ${state}, ${distance(m.pos, m.shade).to_str()} step(s) away"
}

next_line : Model -> Str
next_line = |m|
    if m.phase != "in_progress" {
        "Next: [N] next burrow (new layout, same skill) or [R] retry this burrow."
    } else if m.chimes >= 3 {
        "Next: H home is ${place_phrase(m.pos, 0)} - shade hunts every beat, run!"
    } else if nearest_chime(m) == 99 {
        "Next: return to H, ${place_phrase(m.pos, 0)}."
    } else {
        "Next: nearest * chime is ${place_phrase(m.pos, nearest_chime(m))} (around #). Collect ${(3 - m.chimes).to_str()} more, then H."
    }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 9), |_empty, y| {
        cells = List.map_with_index(List.repeat("", 11), |_zero, x| tile(m, y * 11 + x))
        Str.join_with(cells, " ")
    })
    board = Str.join_with(rows, "\n")
    time_left = if m.turns >= 52 { 0 } else { 52 - m.turns }
    feedback = if m.msg == "" { "Dig with WASD to start - clock and shade wake on your first move. V changes skill first." } else { m.msg }
    "BURROW BELL  Burrow ${(m.seed + 1).to_str()}/6  ${level(m)}  ${score(m).to_str()} pts\nGoal: collect 3 * chimes, return to H (top left) before Time 0.\nAvoid ! shade; # bedrock blocks you, not it.\n${board}\nChimes ${m.chimes.to_str()}/3  Rings ${m.rings.to_str()}  Ore ${m.ore.to_str()}/4 (+ring every 2)  Time ${time_left.to_str()}\n${shade_line(m)}\n${next_line(m)}\n${feedback}\n[W] [A] [S] [D] dig  [X] ring  [.] wait\n[V] skill  [R] reset  [N] next  [?] help\nKeys/type: WASD, X, ., V, R/reset, N/next, ?/help, tick=wait"
}

# Oracles: the outside loop, rung once to slip the escalated shade on
# the way home, takes 37 turns and visits all chimes.
finish : Model
finish = play(init(0), "ssssssssddddddddddwwwxwwwwwaaaaaaaaaa")
expect finish.phase == "won" and finish.turns == 37 and finish.rings == 4 and score(finish) == 435
expect Str.contains(finish.msg, "WIN!") and Str.contains(finish.msg, "Score 435 = chimes 300 + ore 0 + bonus 135")
expect Str.contains(view(finish), "Goal: collect 3") and Str.contains(view(finish), "[N] next") and Str.contains(view(finish), "Next: [N] next burrow")
# The same burrow is winnable on Hard (ring earlier) and Easy.
expect play(init(0), "vssssssssddddddddxddwwwwwwwwaaaaaaaaaa").phase == "won"
expect play(init(0), "vssssssssddddddddxddwwwwwwwwaaaaaaaaaa").turns == 37
expect play(init(0), "vvssssssssddddddddddwwwwwwwwaaaaaaaaaa").phase == "won"
expect play(init(0), "vvssssssssddddddddddwwwwwwwwaaaaaaaaaa").turns == 36

# Rejected input explains itself and costs no turn; the core state
# (and therefore the snapshot) is untouched.
expect play(init(0), "aw").turns == 0 and play(init(0), "aw").pos == 0 and Str.contains(play(init(0), "aw").msg, "Burrow wall")
expect snapshot(play(init(0), "aw")) == snapshot(init(0))
expect play(init(0), "ddds").turns == 3 and play(init(0), "ddds").pos == 3 and Str.contains(play(init(0), "ddds").msg, "Bedrock")
expect play(init(0), "ddv").difficulty == 2 and play(init(0), "ddv").turns == 2 and Str.contains(play(init(0), "ddv").msg, "Skill is locked")
expect play(init(0), "xx").rings == 1 and play(init(0), "xx").turns == 1 and Str.contains(play(init(0), "xx").msg, "already frozen")
expect step({ ..init(0), rings: 0 }, "x").msg != "" and Str.contains(step({ ..init(0), rings: 0 }, "x").msg, "No rings left")
expect play(init(0), "q").turns == 0 and Str.contains(play(init(0), "q").msg, "Unknown command")
expect play(init(0), "n").seed == 0 and Str.contains(play(init(0), "n").msg, "Finish this burrow first")
expect play(init(0), "xdddd").shade == 49 and play(init(0), "xdddd").frozen == 0
expect play(init(0), "dd").shade == 48 and play(init(0), "vvdd").shade == 49
expect play(init(0), "vddd").shade == 47 and play(init(0), "ddd").shade == 48
expect pursue(12, 1) == 1 and pursue(1, 12) == 12 and pursue(44, 44) == 44
expect play(init(0), "ddddds").ore == 1 and Str.contains(play(init(0), "ddddds").msg, "Ore 1/4")

# Lose to completion two ways: caught by the shade, and nightfall
# after dawdling in a 2x2 loop for all 52 turns. Capture lands on
# turn 8 (the second s); the two trailing s keys are terminal input,
# answered with end_msg, so they must not be part of the capture-msg
# oracle - they only prove the result stands.
expect play(init(0), "xdddddssss").phase == "lost" and play(init(0), "xdddddssss").turns == 8
expect play(init(0), "xdddddssss").pos == play(init(0), "xdddddssss").shade
expect Str.contains(play(init(0), "xdddddss").msg, "Caught by the shade") and Str.contains(play(init(0), "xdddddssss").msg, "That burrow is finished")
expect tile(play(init(0), "xdddddssss"), 27) == "X"
expect {
    night = List.fold(List.repeat("dsaw", 13), init(0), |m, keys| play(m, keys))
    night.phase == "lost" and night.turns == 52 and night.pos == 0 and night.shade == 33 and Str.contains(night.msg, "Night fell")
}
expect {
    edge = play(init(0), "dddddddddda")
    edge.chimes == 1 and play(edge, "d").chimes == 1 and restore(snapshot(edge)) == edge
}
expect {
    patrol = List.fold(List.repeat("da", 26), init(0), |m, keys| play(m, keys))
    patrol.phase == "lost" and patrol.turns == 18 and patrol.pos == patrol.shade
}
expect tile(init(0), 49) == "!" and tile(play(init(0), "x"), 49) == "o"
expect Str.contains(view(init(0)), "@ : : : : : : : : : *")
expect Str.contains(view(init(0)), "[W] [A] [S] [D] dig") and Str.contains(view(init(0)), "[?] help")
expect Str.contains(view(init(0)), "Shade: sleeping") and Str.contains(view(init(0)), "nearest * chime is 8 south")
expect Str.contains(view(play(init(0), "d")), "Shade: hunting next beat")
expect play(init(0), "d.").turns == 2 and restore(snapshot(play(init(0), "d."))) == play(init(0), "d.")

# Oracles: UI and records reflect the same state, the difficulty ring
# has three entries, and the snapshot is a canonical replay.
expect level(init(0)) == "Normal" and level(play(init(0), "v")) == "Hard" and level(play(init(0), "vv")) == "Easy"
expect Str.contains(play(init(0), "v").msg, "Skill Hard") and Str.contains(play(init(0), "vv").msg, "Skill Easy")
expect play(init(0), "vvv").difficulty == 2 and play(init(0), "vvv?").turns == 0 and Str.contains(play(init(0), "vvv?").msg, "Help:")
expect update(init(0), 0, "tick").turns == 0 and Str.contains(update(init(0), 0, "tick").msg, "first dig")
expect update(init(0), 0, ".").turns == 0 and Str.contains(update(init(0), 0, ".").msg, "first dig")
# Reset keeps burrow and skill; next rotates the burrow, keeps skill,
# and the next burrow plays through to a win of its own.
expect update(finish, 1, "reset").seed == 0 and update(finish, 1, "reset").difficulty == 2 and update(finish, 1, "reset").turns == 0
expect snapshot(update(finish, 1, "reset")) == snapshot(init(0))
expect update(play(init(0), "v"), 1, "reset").difficulty == 3 and update(play(init(0), "v"), 1, "r").difficulty == 3 and update(play(init(0), "dd"), 1, "r").turns == 0
expect update(finish, 1, "next").seed == 1 and update(finish, 1, "n").seed == 1 and update(finish, 1, "n").difficulty == 2 and update(finish, 1, "Next").turns == 0
expect play(update(finish, 1, "next"), "ssssssddssddddddddwxwwwwwwwaaaaaaaaaa").phase == "won"
expect play(update(finish, 1, "next"), "ssssssddssddddddddwxwwwwwwwaaaaaaaaaa").turns == 37
expect update(play(init(5), "v"), 1, "reset").seed == 5
# Terminal input is answered, not swallowed; the result stands.
expect play(finish, "vwasdx").phase == "won" and play(finish, "vwasdx").turns == 37 and play(finish, "vwasdx").rings == 4
expect Str.contains(play(finish, "d").msg, "That burrow is finished")
# Buttons and typed words canonicalise to the keyboard game.
expect play(init(0), "D") == play(init(0), "d") and update(init(0), 1, "ArrowRight") == play(init(0), "d")
expect update(init(0), 1, "Help").msg == help_text and update(finish, 1, "Reset").turns == 0
expect restore(snapshot(finish)) == finish
expect restore(snapshot(play(init(5), "vv"))) == { ..play(init(5), "vv"), msg: "" }
expect restore("${snapshot(finish)}x") == init(0)
expect restore("BB104") == init(0) and restore("BB152?") == init(0)
expect restore("BB102vv") == init(0) and restore("bad") == init(0)
expect restore("BB102r") == init(0) and restore("BB102n") == init(0) and restore("BB102?") == init(0)
expect restore("BB102W") == init(0) and restore("BB162w") == init(0)
expect restore("BB103") == { ..init(0), difficulty: 3 }
expect layout(finish, 40, 20) == view(finish) and Str.contains(view(finish), "WIN")
expect Str.contains(wants(init(0)), "\"subscribe\":[]")
expect Str.contains(records(finish), "\"outcome\":\"won\"") and Str.contains(records(finish), "\"p1\":${score(finish).to_str()}")
expect Str.contains(records(play(init(0), "v")), "\"difficulty\":3")
# Seed-dealt chimes, escalating shade, ore paying rings.
expect tile(init(1), 90) == "*" and tile(init(1), 88) == ":" and tile(init(4), 4) == "*"
expect !hunts_now(init(0), 3) and hunts_now({ ..init(0), chimes: 2 }, 3) and hunts_now({ ..init(0), chimes: 3, difficulty: 1 }, 4)
expect step({ ..init(0), pos: 15, ore: 1 }, "d").rings == 3 and step({ ..init(0), pos: 15, ore: 1 }, "d").ore == 2
expect Str.contains(step({ ..init(0), pos: 15, ore: 1 }, "d").msg, "pair complete")
expect Str.contains(step({ ..init(0), pos: 9, chimes: 1 }, "d").msg, "hunts on resting beats")
expect Str.contains(step({ ..init(0), pos: 9, chimes: 2 }, "d").msg, "EVERY beat")
expect Str.contains(view({ ..init(0), chimes: 3, pos: 98 }), "H home is 10 west and 8 north")
