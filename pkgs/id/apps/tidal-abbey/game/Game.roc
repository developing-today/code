import primitives.Cohort
# Three drowned chambers share one receding tide. The keeper must
# carry each chamber's pearl out through its eastern arch.
# Arcade loop: WIN a level to unlock `n` (next, tighter tide);
# `reset` replays the same level with banked score kept.
Model : {
    room : U64,
    x : U64,
    y : U64,
    raised : Bool,
    pearl : Bool,
    switched : Bool,
    tape : Str,
    history : Str,
    level : U64,
    bank : U64,
    score : U64,
    notice : Str,
    difficulty : Str,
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

court : List(Str)
court = [
    "###########",
    "#..B#..*..#",
    "#.#.#.###.#",
    "#...~~..#>#",
    "###.#.#.###",
    "#...#...###",
    "###########",
]

cloister : List(Str)
cloister = [
    "###########",
    "#o..#.*...#",
    "#.#.#+###.#",
    "#.#..~~.#>#",
    "#.###.#.###",
    "#....B#.###",
    "###########",
]

spire : List(Str)
spire = [
    "###########",
    "#...+..B###",
    "#o###.#####",
    "#...#~~~->#",
    "###.#.#.###",
    "#...#*+o###",
    "###########",
]

# Tide limit shrinks per level: 96, 88, 80, 72, then a 64 floor
# (the known clean route takes 59 turns, so 64 stays winnable).
limit : Model -> U64
limit = |m| if m.level >= 5 { 64 } else { 104 - 8 * m.level }

enter : U64, Str, U64, Str -> Model
enter = |room, tape, score, notice| { difficulty: "normal",
    room: room, x: 1, y: 3,
    raised: Bool.False, pearl: Bool.False, switched: Bool.False,
    tape: tape, history: "", level: 1, bank: 0, score: score, notice: notice,
}

fresh : U64, U64, Str, Str -> Model
fresh = |level, bank, history, notice|
    { ..enter(1, "", 0, notice), level: level, bank: bank, history: history }

init : U64 -> Model
init = |_seed| enter(1, "", 0, "Reach B to lift the paths under ~")

turns : Model -> U64
turns = |m| List.len(Str.to_utf8(m.tape))

won : Model -> Bool
won = |m| m.room == 3 and m.x == 9 and m.y == 3

over : Model -> Bool
over = |m| won(m) or turns(m) >= limit(m)

bells : Model -> U64
bells = |m| if m.raised { m.room } else { m.room - 1 }

pearls : Model -> U64
pearls = |m| if m.pearl { m.room } else { m.room - 1 }

letter : U8 -> Str
letter = |byte| match Str.from_utf8([byte]) {
    Ok(s) => s
    Err(_) => ""
}

tile : Model, U64, U64 -> Str
tile = |m, x, y| {
    lines = if m.room == 1 { court } else if m.room == 2 { cloister } else { spire }
    raw = match List.get(lines, y) {
        Err(_) => "#"
        Ok(line) => match List.get(Str.to_utf8(line), x) {
            Err(_) => "#"
            Ok(byte) => letter(byte)
        }
    }
    if raw == "~" and m.raised { "=" }
    else if raw == "B" and m.raised { "b" }
    else if raw == "*" and m.pearl { "." }
    else if raw == "+" and m.switched { "-" }
    else if raw == "-" and m.switched { "+" }
    else { raw }
}

points : Model -> U64
points = |m| m.bank + m.score + (if won(m) { (limit(m) - turns(m)) * 2 * m.level } else { 0 })

grade : Model -> Str
grade = |m|
    if won(m) and points(m) >= 500 { "S" }
    else if won(m) and points(m) >= 450 { "A" }
    else if won(m) { "B" }
    else if pearls(m) >= 2 { "C" }
    else if pearls(m) == 1 { "D" }
    else { "F" }

hint : Model -> Str
hint = |m|
    if tile(m, m.x, m.y) == "B" { "Hint: press x to raise the sunken path" }
    else if m.room == 3 and m.pearl and m.switched { "Hint: step on o to open the last gate" }
    else if m.pearl { "Hint: carry the pearl to >" }
    else if m.room == 2 and !m.switched { "Hint: visit o in the northwest to open +" }
    else if !m.raised { "Hint: reach B to lift the paths under ~" }
    else { "Hint: cross the raised path = to find *" }

# On recall, restore the gate alignment for that bell. In the
# spire the keeper must pass the first switch to reach the bell.
# Recall is the anti-softlock: it always reaches a known-safe spot.
recall : Model -> Model
recall = |m|
    if !m.raised and m.x == 1 and m.y == 3 {
        { ..m, notice: "Already at the western arch - z costs nothing here" }
    } else if !m.raised {
        { ..enter(m.room, m.tape, m.score, "Back at the western arch"), level: m.level, bank: m.bank, history: m.history }
    } else if m.room == 1 and m.x == 3 and m.y == 1 {
        { ..m, notice: "Already at the bell checkpoint" }
    } else if m.room == 1 { { ..m, x: 3, y: 1, notice: "Back at the bell" } }
    else if m.room == 2 and m.x == 5 and m.y == 5 and !m.switched {
        { ..m, notice: "Already at the bell checkpoint" }
    } else if m.room == 2 { { ..m, x: 5, y: 5, switched: Bool.False, notice: "Back at the bell - gates reset" } }
    else if m.x == 7 and m.y == 1 and m.switched {
        { ..m, notice: "Already at the bell checkpoint" }
    } else { { ..m, x: 7, y: 1, switched: Bool.True, notice: "Back at the bell - pearl gate open" } }

step : Model, U64, U64 -> Model
step = |m, x, y| {
    ground = tile(m, x, y)
    if ground == "#" {
        { ..m, notice: "Blocked: stone wall - no turn spent" }
    } else if ground == "~" {
        { ..m, notice: "Blocked: deep water ~ - ring B first, no turn spent" }
    } else if ground == "+" {
        { ..m, notice: "Blocked: shut gate + - step on o to swap, no turn spent" }
    } else if ground == ">" {
        if !m.pearl {
            { ..m, notice: "The arch refuses you: carry this chamber's * first" }
        } else if !m.raised {
            { ..m, notice: "The arch refuses you: ring B first" }
        } else if m.room < 3 {
            { ..enter(m.room + 1, m.tape, m.score, "Through the arch - a new chamber"), level: m.level, bank: m.bank, history: m.history }
        } else { { ..m, x: x, y: y, notice: "WIN - three pearls home!" } }
    } else {
        found = ground == "*" and !m.pearl
        {
            ..m, x: x, y: y,
            pearl: m.pearl or ground == "*",
            switched: if ground == "o" { !m.switched } else { m.switched },
            score: if found { m.score + 100 } else { m.score },
            notice: if found { "Pearl secured! +100 - carry it to >" }
                else if ground == "o" { "Gates swap: + shut, - open" }
                else { "" },
        }
    }
}

# Every room has a solid outer ring. The keeper is always inside it.
act : Model, Str -> Model
act = |m, key|
    if key == "w" { step(m, m.x, m.y - 1) }
    else if key == "s" { step(m, m.x, m.y + 1) }
    else if key == "a" { step(m, m.x - 1, m.y) }
    else if key == "d" { step(m, m.x + 1, m.y) }
    else if key == "x" and tile(m, m.x, m.y) == "B" {
        { ..m, raised: Bool.True, score: m.score + 50, notice: "Bell rung! +50 - sunken paths rise" }
    } else if key == "x" {
        { ..m, notice: "Nothing to ring here - stand on B, then x" }
    } else if key == "z" { recall(m) }
    else if key == "h" {
        { ..m, score: if m.score >= 5 { m.score - 5 } else { m.score }, notice: hint(m) }
    } else { m }

# Aliases canonicalise to one tape character, so buttons, words,
# capitals and terminal input all replay identically.
canon : Str -> Str
canon = |key|
    if key == "w" or key == "W" or key == "up" or key == "north" { "w" }
    else if key == "s" or key == "S" or key == "down" or key == "south" { "s" }
    else if key == "a" or key == "A" or key == "left" or key == "west" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "east" { "d" }
    else if key == "x" or key == "X" or key == "ring" or key == "bell" { "x" }
    else if key == "z" or key == "Z" or key == "recall" or key == "checkpoint" { "z" }
    else if key == "h" or key == "H" or key == "hint" { "h" }
    else if key == "n" or key == "N" or key == "next" { "n" }
    else if key == "reset" or key == "r" or key == "R" { "r" }
    else { "" }

changed : Model, Model -> Bool
changed = |m, next|
    next.room != m.room or next.x != m.x or next.y != m.y
        or next.raised != m.raised or next.pearl != m.pearl
        or next.switched != m.switched or next.score != m.score

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
        if next.score > m.score and m.difficulty != "normal" {
            delta = next.score - m.score
            { ..next, score: m.score + Cohort.difficulty_score_bonus(delta, m.difficulty) }
        } else {
            next
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key| {
    c = canon(key)
    if c == "" {
        { ..m, notice: "Unknown command '${key}' - use Buttons below, no turn spent" }
    } else if c == "r" {
        fresh(m.level, m.bank, "${m.history}r", "Reset - same level, banked score kept")
    } else if c == "n" {
        if won(m) {
            fresh(m.level + 1, points(m), "${m.history}n", "Next level - the tide is tighter now")
        } else {
            { ..m, notice: "Next is locked: WIN this level first (n)" }
        }
    } else if over(m) {
        { ..m, notice: if won(m) { "Already WIN - n for next harder, reset to replay" } else { "LOSE - high tide. reset to retry this level" } }
    } else {
        next = act(m, c)
        if c != "h" and !changed(m, next) {
            next
        } else {
            moved = { ..next, tape: "${m.tape}${c}", history: "${m.history}${c}" }
            if !won(moved) and turns(moved) >= limit(moved) {
                { ..moved, notice: "LOSE - high tide floods the abbey" }
            } else { moved }
        }
    }
}

rows : List(U64)
rows = [0, 1, 2, 3, 4, 5, 6]

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]

view : Model -> Str
view = |m| {
    grid = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| {
            glyph = if m.x == x and m.y == y { "@" } else { tile(m, x, y) }
            if x == 0 { glyph } else { "${s} ${glyph}" }
        })
        "${acc}\n${line}"
    })
    name = if m.room == 1 { "Salt Court" } else if m.room == 2 { "Cloister" } else { "Sea Spire" }
    water = 3 - bells(m)
    left = if turns(m) >= limit(m) { 0 } else { limit(m) - turns(m) }
    banner = if won(m) { "\nWIN - grade ${grade(m)} - n: next harder, reset: replay" }
        else if over(m) { "\nLOSE - grade ${grade(m)} - reset: retry this level" }
        else if left <= 12 { "\nDANGER - high tide in ${left.to_str()} turns!" }
        else { "" }
    notice = if m.notice == "" { "Ring B, take *, leave by >" } else { m.notice }
    "TIDAL ABBEY  Lv${m.level.to_str()}  ${m.room.to_str()}/3  ${name}   ${points(m).to_str()} pts\nGOAL: ring B, carry * to > in all 3 chambers before the tide (${limit(m).to_str()} turns)\nWater ${water.to_str()}  Pearls ${pearls(m).to_str()}/3  Tide turns ${left.to_str()}/${limit(m).to_str()}  Bank ${m.bank.to_str()}${grid}\n${notice}${banner}\no swaps + shut and - open gates\nButtons: [w, a, s, d, x, z, h, n, reset]\nw/a/s/d move  x ring  z checkpoint  h hint (1 turn, -5)  n next harder (after WIN)  reset replay level\naliases: WASD, up/down/left/right, ring, recall, hint, next"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    outcome = if won(m) { "won" } else if over(m) { "lost" } else { "in_progress" }
    water = 3 - bells(m)
    count = pearls(m).to_str()
    "{\"room\":${m.room.to_str()},\"level\":${m.level.to_str()},\"limit\":${limit(m).to_str()},\"grade\":\"${grade(m)}\",\"water\":${water.to_str()},\"bells\":${bells(m).to_str()},\"pearls\":${count},\"turns\":${turns(m).to_str()},\"app_result\":{\"app_id\":\"tidal-abbey\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${points(m).to_str()},\"outcome\":\"${outcome}\",\"summary\":\"${count} of 3 pearls, water level ${water.to_str()}, level ${m.level.to_str()}\"}}"
}

# Snapshot TA2 is the full canonical history (moves, h, n, r), so
# level, bank and resets replay exactly. Legacy TA1 tapes (one
# level, no h/n/r) still restore; canonical comparison rejects
# blocked inputs, unknown versions, and tails after win/tide.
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
id_raw_snapshot = |m| "TA2${m.history}"

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |prior, byte| update(prior, 1, letter(byte)))

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    head = match List.get(bytes, 2) {
        Ok(b) => b
        Err(_) => 0
    }
    if n < 3 or n > 603 or !(head == 49 or head == 50) {
        init(0)
    } else {
        candidate = List.fold(List.drop_first(bytes, 3), init(0), |prior, byte| update(prior, 1, letter(byte)))
        if head == 49 and candidate.history == candidate.tape and snapshot(candidate) == "TA2${candidate.tape}" and text == "TA1${candidate.tape}" {
            candidate
        } else if head == 50 and snapshot(candidate) == text {
            candidate
        } else { init(0) }
    }
}

# Trace each route from the western entry to the eastern arch.
at_bell : Model
at_bell = play(init(0), "ddww")

second : Model
second = play(at_bell, "xssddwwddddss")

third : Model
third = play(second, "wwssssddddxwwwwddddss")

last_pearl : Model
last_pearl = play(third, "wwddddddxaassss")

finished : Model
finished = play(last_pearl, "ddwwdd")

recalled : Model
recalled = play(last_pearl, "ddz")

flooded : Model
flooded = List.fold(List.repeat("da", 48), init(0), |m, pair| play(m, pair))

danger : Model
danger = List.fold(List.repeat("da", 42), init(0), |m, pair| play(m, pair))

level2 : Model
level2 = update(finished, 1, "next")

level2_won : Model
level2_won = play(level2, "ddwwxssddwwddddsswwssssddddxwwwwddddsswwddddddxaassssddwwdd")

expect turns(update(init(0), 1, "a")) == 0 and Str.contains(update(init(0), 1, "a").notice, "Blocked")
expect update(init(0), 1, "D") == update(init(0), 1, "d")
expect update(init(0), 1, "right") == update(init(0), 1, "d")
expect turns(update(init(0), 1, "q")) == 0 and Str.contains(update(init(0), 1, "q").notice, "Unknown command")
expect turns(update(init(0), 1, "x")) == 0 and Str.contains(update(init(0), 1, "x").notice, "stand on B")
expect {
    dd = play(init(0), "dd")
    { ..play(init(0), "ddd"), notice: dd.notice } == dd
}
expect play(at_bell, "xssz") == { ..at_bell, raised: Bool.True, tape: "ddwwxssz", history: "ddwwxssz", score: 50, notice: "Back at the bell" }
expect tile(play(at_bell, "x"), 4, 3) == "="
expect second.room == 2 and bells(second) == 1 and pearls(second) == 1
expect tile(second, 5, 2) == "+" and tile(play(second, "ww"), 5, 2) == "-"
expect third.room == 3 and bells(third) == 2 and pearls(third) == 2
expect last_pearl.pearl and last_pearl.switched and tile(last_pearl, 8, 3) == "+"
expect recalled.pearl and recalled.switched and recalled.x == 7 and recalled.y == 1
expect !play(last_pearl, "dd").switched and tile(play(last_pearl, "dd"), 8, 3) == "-"
expect over(flooded) and !won(flooded) and turns(play(flooded, "d")) == turns(flooded)
expect Str.contains(view(flooded), "LOSE") and Str.contains(view(danger), "DANGER")
expect restore(snapshot(flooded)) == flooded
expect won(finished) and turns(finished) == 59
expect points(finished) == 524 and second.score == 150 and grade(finished) == "S"
expect Str.contains(view(finished), "524 pts") and Str.contains(view(finished), "WIN")
expect Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "Buttons: [w, a, s, d, x, z, h, n, reset]")
expect Str.contains(records(finished), "\"outcome\":\"won\"")
expect turns(play(finished, "az")) == 59 and Str.contains(play(finished, "a").notice, "Already WIN")
expect update(finished, 1, "reset").level == 1 and turns(update(finished, 1, "reset")) == 0
expect restore(snapshot(last_pearl)) == last_pearl
expect play(restore(snapshot(last_pearl)), "ddwwdd") == finished
expect restore(snapshot(finished)) == finished
expect restore("TA1ddwwx") == play(init(0), "ddwwx")
expect restore("TA3dd") == init(0) and restore("TA1ddd") == init(0)
expect restore("${snapshot(finished)}s") == init(0)
expect turns(update(init(0), 1, "hint")) == 1 and Str.contains(update(init(0), 1, "hint").notice, "Hint:")
expect restore(snapshot(update(init(0), 1, "hint"))) == update(init(0), 1, "hint")
expect Str.contains(update(init(0), 1, "n").notice, "locked")
expect level2.level == 2 and limit(level2) == 88 and level2.bank == 524 and turns(level2) == 0
expect won(level2_won) and points(level2_won) == 1090
expect update(level2_won, 1, "reset").level == 2 and update(level2_won, 1, "reset").bank == 524
expect restore(snapshot(level2_won)) == level2_won
expect turns(update(init(0), 1, "z")) == 0 and Str.contains(update(init(0), 1, "z").notice, "Already")

# Additional edge-case, alias, hint, recall, limit, grade, and snapshot/restore tests.
expect update(init(0), 1, "up") == update(init(0), 1, "w")
    and update(init(0), 1, "north") == update(init(0), 1, "W")
    and update(init(0), 1, "down") == update(init(0), 1, "s")
    and update(init(0), 1, "south") == update(init(0), 1, "S")
    and update(init(0), 1, "left") == update(init(0), 1, "a")
    and update(init(0), 1, "west") == update(init(0), 1, "A")
    and update(init(0), 1, "east") == update(init(0), 1, "D")
expect update(at_bell, 1, "ring") == update(at_bell, 1, "x")
    and update(at_bell, 1, "bell") == update(at_bell, 1, "X")
    and update(play(at_bell, "xss"), 1, "recall") == update(play(at_bell, "xss"), 1, "z")
    and update(play(at_bell, "xss"), 1, "checkpoint") == update(play(at_bell, "xss"), 1, "Z")
    and update(init(0), 1, "H") == update(init(0), 1, "h")
    and update(finished, 1, "N") == update(finished, 1, "n")
    and update(finished, 1, "r") == update(finished, 1, "R")
expect {
    blocked = play(init(0), "ddd")
    turns(blocked) == 2 and blocked.x == 3 and blocked.y == 3 and Str.contains(blocked.notice, "deep water")
}
expect {
    gate = play(second, "ssddddxwww")
    turns(gate) == turns(second) + 9 and Str.contains(gate.notice, "shut gate")
}
expect {
    no_pearl = play(play(at_bell, "xssddwwddddss"), "s")
    # Also check arch refusal in room 1 via direct step model:
    refused = step({ ..at_bell, x: 8, y: 3, raised: Bool.True, pearl: Bool.False }, 9, 3)
    Str.contains(refused.notice, "carry this chamber's * first") and no_pearl.room == 2
}
expect Str.contains(hint(at_bell), "press x")
    and Str.contains(hint(play(at_bell, "x")), "cross the raised path")
    and Str.contains(hint(second), "visit o in the northwest")
    and Str.contains(hint(last_pearl), "step on o to open the last gate")
    and Str.contains(hint(play(at_bell, "xssddwwdd")), "carry the pearl to >")
expect update(init(0), 1, "h").score == 0
    and update(play(at_bell, "x"), 1, "h").score == 45
expect {
    cl_rec = play(second, "wwssssddddxz")
    cl_rec.x == 5 and cl_rec.y == 5 and !cl_rec.switched
    and Str.contains(update(cl_rec, 1, "z").notice, "Already at the bell checkpoint")
}
expect Str.contains(update(recalled, 1, "z").notice, "Already at the bell checkpoint")
expect {
    w_rec = play(init(0), "dz")
    w_rec.x == 1 and w_rec.y == 3 and turns(w_rec) == 2 and Str.contains(w_rec.notice, "western arch")
}
expect limit({ ..init(0), level: 1 }) == 96
    and limit({ ..init(0), level: 2 }) == 88
    and limit({ ..init(0), level: 3 }) == 80
    and limit({ ..init(0), level: 4 }) == 72
    and limit({ ..init(0), level: 5 }) == 64
    and limit({ ..init(0), level: 6 }) == 64
expect grade(init(0)) == "F"
    and grade(second) == "D"
    and grade(third) == "C"
    and grade({ ..finished, score: 400 }) == "A"
    and grade({ ..finished, score: 300 }) == "B"
expect turns(play(flooded, "z")) == turns(flooded)
    and Str.contains(play(flooded, "z").notice, "LOSE - high tide")
    and turns(play(flooded, "h")) == turns(flooded)
expect layout(init(0), 80, 24) == view(init(0))
    and wants(init(0)) == "{}"
    and Str.contains(records(flooded), "\"outcome\":\"lost\"")
    and Str.contains(records(flooded), "\"grade\":\"F\"")
expect restore("TA") == init(0)
    and restore("") == init(0)
    and restore("TA0dd") == init(0)
    and restore("TA2dqq") == init(0)
    and restore("TA2${Str.repeat("d", 605)}") == init(0)
    and restore(snapshot(second)) == second
    and restore(snapshot(level2)) == level2

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
