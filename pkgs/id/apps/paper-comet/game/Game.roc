import lib.RocCap

# A folded paper swallow crosses three passes at dusk.
Model : {
    pass_no : U64,
    x : U64,
    y : U64,
    folds : U64,
    stars : U64,
    perches : U64,
    crashed : Bool,
    tape : Str,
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

init : U64 -> Model
init = |_seed| {
    pass_no: 1, x: 0, y: 3, folds: 2, stars: 0,
    perches: 0, crashed: Bool.False, tape: "",
}

won : Model -> Bool
won = |m| !m.crashed and m.pass_no == 3 and m.x == 12

over : Model -> Bool
over = |m| m.crashed or won(m)

passes : Model -> U64
passes = |m| if won(m) { 3 } else { m.pass_no - 1 }

score : Model -> U64
score = |m| passes(m) * 100 + m.stars * 10 + m.folds

# Each pass has a different set of shafts, slopes and hanging cliffs.
tile : U64, U64, U64 -> Str
tile = |p, x, y| {
    goal = if p == 1 { 5 } else { 6 }
    if y == 0 or y >= 8 { "#" }
    else if x == 12 { if y == goal { ">" } else { "#" } }
    else if x == 1 and y == 2 { "*" }
    else if p == 1 {
        if (x == 2 and y == 5) or ((x == 5 or x == 9) and y == 6) { "^" }
        else if x == 4 and y == 5 { "=" }
        else if x == 7 and y == 4 { "*" }
        else if (x == 3 and y >= 6) or (x == 6 and y <= 2) or (x == 8 and y >= 6) or (x == 10 and y <= 3) { "#" }
        else { "." }
    } else if p == 2 {
        if ((x == 2 or x == 8) and y == 6) or (x == 5 and y == 7) { "^" }
        else if x == 4 and y == 6 { "=" }
        else if x == 3 and y == 5 { "*" }
        else if (x == 2 and y <= 3) or (x == 4 and y <= 4) or (x == 6 and y >= 6) or (x == 9 and y <= 3) or (x == 11 and y >= 7) { "#" }
        else { "." }
    } else {
        if ((x == 2 or x == 6) and y == 5) or (x == 10 and y == 6) { "^" }
        else if (x == 3 and y == 4) or (x == 8 and y == 6) { "=" }
        else if x == 7 and y == 5 { "*" }
        else if (x == 3 and y >= 6) or (x == 4 and y >= 5) or (x == 7 and y <= 4) or (x == 9 and y >= 6) or (x == 11 and y <= 4) { "#" }
        else { "." }
    }
}

# Resolve the entry tile first, then lift exactly two cells in a shaft.
# Perches are a one-fold pickup, even when the swallow arrives empty.
fly : Model, Str -> Model
fly = |m, key| {
    x = m.x + 1
    entry = if key == "w" { m.y - 1 } else if key == "s" { m.y + 2 } else { m.y + 1 }
    target = tile(m.pass_no, x, entry)
    height = if target == "^" { entry - 2 } else { entry }
    y = if height > 8 { 8 } else { height }
    landing = tile(m.pass_no, x, y)
    remaining = if key == "w" { m.folds - 1 } else { m.folds }
    next = {
        ..m, x: x, y: y, tape: "${m.tape}${key}",
        crashed: landing == "#",
        folds: if landing == "=" { remaining + 1 } else { remaining },
        perches: if landing == "=" { m.perches + 1 } else { m.perches },
        stars: if landing == "*" { m.stars + 1 } else { m.stars },
    }
    if landing == ">" and m.pass_no < 3 {
        { ..next, pass_no: m.pass_no + 1, x: 0, y: 3 }
    } else { next }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(0) }
    else if over(m) { m }
    else if m.x > 0 and RocCap.is_beat(key) { fly(m, "d") }
    else if key == "s" or key == "d" or (key == "w" and m.folds > 0) { fly(m, key) }
    else { m }

view : Model -> Str
view = |m| {
    grid = List.map_with_index(List.repeat("", 9), |_row, y| {
        cells = List.map_with_index(List.repeat("", 13), |_col, x|
            if m.x == x and m.y == y { if m.crashed { "X" } else { "@" } }
            else if x <= m.x and tile(m.pass_no, x, y) == "*" { "." }
            else { tile(m.pass_no, x, y) })
        Str.join_with(cells, " ")
    })
    board = Str.join_with(grid, "\n")
    hint = if won(m) { "Home by dusk!  reset to fly again" }
        else if m.crashed { "Torn wing!  reset to try again" }
        else if tile(m.pass_no, m.x, m.y) == "=" { "Perch! One fold restored" }
        else if m.folds == 0 { "No folds left. Seek a perch =" }
        else { "Fly to >   ^ lifts 2   = +1 fold" }
    "PAPER COMET   Pass ${m.pass_no.to_str()}/3   ${score(m).to_str()} pts\nFolds ${m.folds.to_str()}   Stars ${m.stars.to_str()}   Perches ${m.perches.to_str()}\n${board}\n${hint}\nW fold up 1  D down 1  S down 2"
}

records : Model -> Str
records = |m| {
    outcome = if won(m) { "won" } else if m.crashed { "lost" } else { "in_progress" }
    count = passes(m).to_str()
    "{\"passes\":${count},\"folds\":${m.folds.to_str()},\"stars\":${m.stars.to_str()},\"perches\":${m.perches.to_str()},\"app_result\":{\"app_id\":\"paper-comet\",\"result_kind\":\"completion\",\"players\":[\"pilot\"],\"outcome\":\"${outcome}\",\"score\":${score(m).to_str()},\"summary\":\"${count} of 3 passes crossed\"}}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.x > 0 and !over(m), 650)

letter : U8 -> Str
letter = |b| match Str.from_utf8([b]) {
    Ok(s) => s
    Err(_) => ""
}

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |prior, b| update(prior, 1, letter(b)))

snapshot : Model -> Str
snapshot = |m| "PC1${m.tape}"

# Only canonical tapes are valid. This catches a blocked move, unknown
# byte, unsupported version or any input beyond a terminal position.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 3 or n > 39 {
        init(0)
    } else {
        replayed = List.fold(List.drop_first(bytes, 3), init(0), |prior, b| update(prior, 1, letter(b)))
        if snapshot(replayed) == text { replayed } else { init(0) }
    }
}

first_perch : Model
first_perch = play(init(0), "dddd")

last_pass : Model
last_pass = play(init(0), "dddddwddddwddsdddwddddwd")

home : Model
home = play(last_pass, "dddwddsdwddd")

expect play(init(0), "dd").y == 3
expect first_perch.folds == 3 and first_perch.perches == 1
expect last_pass.folds == 0 and last_pass.pass_no == 3
expect play(last_pass, "w") == last_pass and play(last_pass, "ddd").folds == 1
expect won(home) and score(home) == 330 and home.perches == 4
expect play(init(0), "sss").crashed and play(home, "s") == home
expect restore(snapshot(first_perch)) == first_perch
expect play(restore(snapshot(last_pass)), "dddwddsdwddd") == home
expect restore(snapshot(home)) == home and update(home, 1, "reset") == init(0)
expect restore("PC2d") == init(0) and restore("PC1dx") == init(0)
