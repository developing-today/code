import lib.RocJson

# Delta Works. Only the newest wet tiles and wet neighbours of an
# excavation need to spread. A pulse never reuses water from that pulse.
# Winning unlocks the next valley at a harder level (fewer jobs and
# turns); reset retries the same valley at the same level.
Model : {
    valley : U64,
    level : U64,
    cells : List(Str),
    front : List(U64),
    pos : U64,
    turn : U64,
    works : U64,
    ponds : U64,
    phase : Str,
    journal : Str,
    notice : Str,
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

rows : List(U64)
rows = [0, 1, 2, 3, 4, 5, 6, 7, 8]

cols : List(U64)
cols = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]

survey : List(Str)
survey = [
    "#############",
    "#::...:...O:#",
    "##:.##:#:##:#",
    "#::.##.#..V##",
    "S........#::#",
    "##.##.##:#.:#",
    "#:..#:#..##:#",
    "#::.:....:O:#",
    "#############",
]

at : List(Str), U64 -> Str
at = |cells, i| match List.get(cells, i) {
    Ok(v) => v
    Err(_) => "#"
}

letter : List(U8), U64 -> Str
letter = |bytes, i| match List.get(bytes, i) {
    Ok(b) => match Str.from_utf8([b]) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

# Level 1 is the original game: six jobs in eighteen turns. Each
# rematch level removes a job, then a turn, down to four jobs in
# fifteen turns at level 4 - exactly what the mirrored winning
# route needs. Levels 5 and 6 cannot spare another job or turn,
# so instead the dam breaks a turn earlier each time (turn 2,
# then turn 1) and the limit follows the water in: the planning
# window before the flood shrinks to nothing, yet the same route
# still wins exactly inside the limit in every valley.
job_limit : Model -> U64
job_limit = |m| if m.level >= 3 { 4 } else { 7 - m.level }

turn_limit : Model -> U64
turn_limit = |m| if m.level >= 6 { 13 } else { 19 - m.level }

break_turn : Model -> U64
break_turn = |m| if m.level >= 6 { 1 } else if m.level == 5 { 2 } else { 3 }

start : U64, U64 -> Model
start = |seed, level| {
    valley = seed % 4
    east = valley % 2 == 1
    south = valley >= 2
    cells = List.fold(rows, [], |acc, y| {
        line = Str.to_utf8(at(survey, if south { 8 - y } else { y }))
        List.concat(acc, List.map(cols, |x| letter(line, if east { 12 - x } else { x })))
    })
    source = if east { 64 } else { 52 }
    {
        valley: valley, level: level, cells: cells, front: [source],
        pos: if south { 97 } else { 19 },
        turn: 0, works: 0, ponds: 0, phase: "in_progress", journal: "",
        notice: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 1)

step : U64, Str -> U64
step = |i, key|
    if key == "w" and i >= 13 { i - 13 }
    else if key == "s" and i < 104 { i + 13 }
    else if key == "a" and i % 13 != 0 { i - 1 }
    else if key == "d" and i % 13 != 12 { i + 1 }
    else { i }

neighbours : U64 -> List(U64)
neighbours = |i| [step(i, "w"), step(i, "a"), step(i, "s"), step(i, "d")]

wet : Str -> Bool
wet = |tile| tile == "~" or tile == "*" or tile == "S" or tile == "!"

place : List(Str), U64, Str -> List(Str)
place = |cells, i, tile| match List.set(cells, i, tile) {
    Ok(changed) => changed
    Err(_) => cells
}

# Cursor motion is free. Reopening a bank costs another earthwork.
# A cut next to old, still water wakes those tiles for this pulse.
edit : Model -> Model
edit = |m| {
    tile = at(m.cells, m.pos)
    if m.works >= job_limit(m) or (tile != "." and tile != ":" and tile != "=") {
        m
    } else {
        cut = tile != "."
        wake = if cut {
            List.keep_if(neighbours(m.pos), |i| wet(at(m.cells, i)) and !List.any(m.front, |p| p == i))
        } else {
            []
        }
        {
            ..m, cells: place(m.cells, m.pos, if cut { "." } else { "=" }),
            front: List.concat(m.front, wake), works: m.works + 1,
        }
    }
}

# Why a work order was refused, so no order ever fails silently.
work_refusal : Model -> Str
work_refusal = |m| {
    tile = at(m.cells, m.pos)
    if m.works >= job_limit(m) { "No jobs left: wait for the water, or reset to retry this level." }
    else if tile == "#" { "Rock cannot be dug: move to soil, a bank or a dry channel." }
    else if wet(tile) { "Standing water cannot be worked: bank or dig dry ground instead." }
    else if tile == "O" { "Leave the pond open: guide water into it." }
    else if tile == "V" { "The village cannot be dug up: bank the channel before it." }
    else { "No work possible here: move to soil, a bank or a dry channel." }
}

# Paint on first arrival. Two inflows cannot count one pond twice.
soak : Model, U64 -> Model
soak = |m, i| {
    tile = at(m.cells, i)
    if tile == "." or tile == "O" or tile == "V" {
        mark = if tile == "." { "~" } else if tile == "O" { "*" } else { "!" }
        {
            ..m, cells: place(m.cells, i, mark), front: List.append(m.front, i),
            ponds: if tile == "O" { m.ponds + 1 } else { m.ponds },
            phase: if tile == "V" { "flooded" } else { m.phase },
        }
    } else {
        m
    }
}

pulse : Model -> Model
pulse = |m|
    if m.turn < break_turn(m) {
        m
    } else {
        List.fold(m.front, { ..m, front: [] }, |acc, i| List.fold(neighbours(i), acc, soak))
    }

coords : U64 -> Str
coords = |pos| {
    x = letter(Str.to_utf8("0123456789abc"), pos % 13)
    y = pos / 13
    "${x}${y.to_str()}"
}

advance : Model, Str -> Model
advance = |m, key| {
    next = pulse({ ..m, turn: m.turn + 1 })
    # With no jobs left and no water moving, nothing can ever fill
    # the ponds again: call the drought now instead of making the
    # engineer wait out the remaining turns in a dead position.
    stranded = next.turn >= break_turn(next) and next.front == [] and next.works >= job_limit(next)
    phase =
        if next.phase == "flooded" { "flooded" }
        else if next.ponds == 2 { "irrigated" }
        else if next.turn >= turn_limit(next) or stranded { "drought" }
        else { "in_progress" }
    { ..next, phase: phase, journal: "${m.journal}${key}${coords(m.pos)}", notice: "" }
}

help_text : Str
help_text = "Commands: w/a/s/d or north/west/south/east move free; work (x) digs or banks for one job and turn; wait (z) passes a turn; reset retries this level; next, after a win, starts a harder valley."

# Arrow glyphs / words from on-screen buttons, the text box and the
# terminal all normalize to the same tape keys. Case and the common
# word aliases are accepted so no typed command is a dead control.
normalize : Str -> Str
normalize = |key|
    if key == "^" or key == "[^]" or key == "[w]" or key == "up" or key == "Up" or key == "UP" or key == "north" or key == "North" or key == "NORTH" or key == "n" or key == "W" { "w" }
    else if key == "<" or key == "[<]" or key == "[a]" or key == "left" or key == "Left" or key == "LEFT" or key == "west" or key == "West" or key == "WEST" or key == "A" { "a" }
    else if key == "v" or key == "[v]" or key == "[s]" or key == "down" or key == "Down" or key == "DOWN" or key == "south" or key == "South" or key == "SOUTH" or key == "S" { "s" }
    else if key == ">" or key == "[>]" or key == "[d]" or key == "right" or key == "Right" or key == "RIGHT" or key == "east" or key == "East" or key == "EAST" or key == "e" or key == "D" { "d" }
    else if key == "work" or key == "Work" or key == "WORK" or key == "[work]" or key == "[Work]" or key == "[x]" or key == "dig" or key == "bank" or key == "build" or key == "enter" or key == " " or key == "X" { "x" }
    else if key == "wait" or key == "Wait" or key == "WAIT" or key == "[wait]" or key == "[Wait]" or key == "[z]" or key == "pass" or key == "hold" or key == "Z" { "z" }
    else if key == "restart" or key == "retry" or key == "again" or key == "Reset" or key == "RESET" or key == "[reset]" or key == "[Reset]" { "reset" }
    else if key == "continue" or key == "rematch" or key == "Next" or key == "NEXT" or key == "[next]" or key == "[Next]" { "next" }
    else if key == "?" or key == "Help" or key == "HELP" or key == "[help]" or key == "[Help]" { "help" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize(if raw_key == " " { "x" } else { Str.trim(raw_key) })
    if key == "help" {
        { ..m, notice: help_text }
    } else if key == "reset" {
        # Retry keeps the valley and the level: reset never drops
        # the difficulty the engineer has reached.
        start(m.valley, m.level)
    } else if key == "next" {
        if m.phase == "irrigated" {
            start(m.valley + 1, if m.level >= 6 { 6 } else { m.level + 1 })
        } else {
            { ..m, notice: "Next valley is locked: fill both ponds first, or reset to retry this level." }
        }
    } else if m.phase != "in_progress" {
        {
            ..m,
            notice: if m.phase == "irrigated" {
                "Run over: next starts a harder valley, reset replays this level."
            } else {
                "Run over: reset retries this level."
            },
        }
    } else if key == "x" {
        worked = edit(m)
        if worked.works == m.works { { ..m, notice: work_refusal(m) } } else { advance(worked, key) }
    } else if key == "z" {
        advance(m, key)
    } else if key == "w" or key == "a" or key == "s" or key == "d" {
        moved = step(m.pos, key)
        if moved == m.pos {
            { ..m, notice: "Edge of the survey: no tile that way." }
        } else {
            { ..m, pos: moved, notice: "" }
        }
    } else {
        { ..m, notice: "Unknown command: try w/a/s/d, work, wait, help or reset." }
    }
}

score : Model -> U64
score = |m| {
    bonus =
        if m.phase == "irrigated" {
            500 + 250 * (m.level - 1) + 25 * (job_limit(m) - m.works) + 10 * (turn_limit(m) - m.turn)
        } else {
            0
        }
    100 * m.ponds + bonus
}

# Grade rewards slack kept and level reached, so an exact peak
# win still out-grades a sloppy level-1 win. Losses grade on
# ponds filled. Only shown once the run is over.
grade : Model -> Str
grade = |m|
    if m.phase == "irrigated" {
        merit = (job_limit(m) - m.works) + (turn_limit(m) - m.turn) + (m.level - 1)
        if merit >= 5 { "S" } else if merit >= 3 { "A" } else if merit >= 1 { "B" } else { "C" }
    } else if m.ponds >= 1 {
        "D"
    } else {
        "F"
    }

view : Model -> Str
view = |m| {
    title = "DELTA WORKS  Level ${m.level.to_str()}  Turn ${m.turn.to_str()}/${turn_limit(m).to_str()}  Jobs ${m.works.to_str()}/${job_limit(m).to_str()}  Score ${score(m).to_str()}"
    turns_left = turn_limit(m) - m.turn
    danger = m.phase == "in_progress"
        and List.any(m.front, |i| List.any(neighbours(i), |n| at(m.cells, n) == "V"))
    at_pond = m.phase == "in_progress"
        and List.any(m.front, |i| List.any(neighbours(i), |n| at(m.cells, n) == "O"))
    status =
        if m.notice != "" and danger { "${m.notice}  DANGER: water at the village gate - bank it off!" }
        else if m.notice != "" { m.notice }
        else if m.phase == "irrigated" {
            if m.level >= 6 {
                "Valley saved at peak pressure!  Score ${score(m).to_str()}  Grade ${grade(m)}  Next surveys a new valley."
            } else {
                "Valley saved!  Score ${score(m).to_str()}  Grade ${grade(m)}  Next valley is harder."
            }
        }
        else if m.phase == "flooded" { "Village flooded!  Score ${score(m).to_str()}  Grade ${grade(m)}  Reset to retry this level." }
        else if m.phase == "drought" { "Drought!  Score ${score(m).to_str()}  Grade ${grade(m)}  Reset to retry this level." }
        else if danger { "DANGER: water at the village gate - bank it off!" }
        else if m.turn + 1 == break_turn(m) { "DANGER: the dam breaks next turn. Protect V!" }
        else if m.turn < break_turn(m) { "Goal: fill both ponds, keep V dry. Dam breaks on turn ${break_turn(m).to_str()}." }
        else if m.front == [] { "No water is moving: dig beside standing water to wake it." }
        else if turns_left <= 3 { "DANGER: only ${turns_left.to_str()} turns left to fill both ponds!" }
        else if m.works >= job_limit(m) { "No jobs left: the water must finish the job. Keep V dry." }
        else if at_pond { "Water is at a pond gate: it fills on the next pulse." }
        else { "Goal: fill both ponds (${m.ponds.to_str()}/2), keep V dry. Water moves one tile per turn." }
    labels = [
        "@ survey cursor",
        ": soil    # rock",
        ". channel = bank",
        "S dam     ~ water",
        "O pond    * full",
        "V village ! flood",
        "",
        "Fill both ponds",
        "Keep V dry",
    ]
    board = List.fold(rows, "", |acc, y| {
        line = List.fold(cols, "", |s, x| {
            i = 13 * y + x
            mark = if m.pos == i { "@" } else { at(m.cells, i) }
            "${s}${mark}"
        })
        "${acc}\n ${line}   ${at(labels, y)}"
    })
    tile = at(m.cells, m.pos)
    hint =
        if m.phase == "irrigated" {
            if m.level >= 6 { "next for a new valley, reset to replay level 6" }
            else { "next for a harder valley, reset to replay this level" }
        }
        else if m.phase != "in_progress" { "reset to retry this level" }
        else if m.works >= job_limit(m) { "No jobs left - wait or reset" }
        else if tile == "." { "work: raise bank (1 job + 1 turn)" }
        else if tile == ":" or tile == "=" { "work: dig channel (1 job + 1 turn)" }
        else { "No work here - move to soil, a bank or a dry channel" }
    info = "Ponds ${m.ponds.to_str()}/2   @ on ${tile}   ${hint}"
    # The bracketed row is the declared button deck: every token is
    # a command update accepts, and only live commands are offered.
    buttons =
        if m.phase == "irrigated" { "Buttons: [next] [reset] [help]" }
        else if m.phase != "in_progress" { "Buttons: [reset] [help]" }
        else { "Buttons: [^] [<] [v] [>] [work] [wait] [help] [reset]" }
    keys_line = "Type w/a/s/d, x or z, or the words north/west/south/east, work, wait, help, reset. Moving is free; work or wait costs one turn."
    "${title}\n${status}${board}\n${info}\n${buttons}\n${keys_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Hash the row-major simulation and cursor, independent of the route
# taken by the engineer or the order in which fronts were discovered.
# Level 1 keeps its legacy hash; harder levels tag theirs.
state_hash : Model -> U64
state_hash = |m| {
    board = List.fold(m.cells, "", |s, tile| "${s}${tile}")
    level_tag = if m.level > 1 { "/L${m.level.to_str()}" } else { "" }
    text = "${board}${m.valley.to_str()}${coords(m.pos)}/${m.turn.to_str()}/${m.works.to_str()}/${m.ponds.to_str()}/${m.phase}${level_tag}"
    List.fold(Str.to_utf8(text), 17, |n, b| (n * 257 + b.to_u64()) % 1000000007)
}

records : Model -> Str
records = |m| {
    summary = "Delta Works level ${m.level.to_str()} ${m.phase}, ${m.ponds.to_str()}/2 ponds in ${m.turn.to_str()} turns"
    result = RocJson.Object([
        { key: "app_id", value: RocJson.String("delta-works") },
        { key: "result_kind", value: RocJson.String("completion") },
        { key: "players", value: RocJson.Array([RocJson.String("engineer")]) },
        { key: "score", value: RocJson.Number(score(m).to_str()) },
        { key: "outcome", value: RocJson.String(m.phase) },
        { key: "summary", value: RocJson.String(summary) },
    ])
    doc = RocJson.Object([
        { key: "turn", value: RocJson.Number(m.turn.to_str()) },
        { key: "works", value: RocJson.Number(m.works.to_str()) },
        { key: "ponds", value: RocJson.Number(m.ponds.to_str()) },
        { key: "level", value: RocJson.Number(m.level.to_str()) },
        { key: "job_limit", value: RocJson.Number(job_limit(m).to_str()) },
        { key: "turn_limit", value: RocJson.Number(turn_limit(m).to_str()) },
        { key: "state_hash", value: RocJson.Number(state_hash(m).to_str()) },
        { key: "app_result", value: result },
    ])
    match RocJson.encode(doc) {
        Ok(s) => s
        Err(_) => crash "delta-works uses only fixed labels and bounded numbers"
    }
}

# D1 + valley + cursor + (order, x, y) per paid turn. Invalid actions
# and unlimited free movement never grow the save beyond 59 bytes.
# Levels above 1 append an additive L<level> suffix (the second-to-
# last byte of a legacy save is a cursor coordinate, never "L"), so
# every legacy snapshot still restores exactly as before. The notice
# is transient feedback and is not saved; restoring clears it.
snapshot : Model -> Str
snapshot = |m| {
    suffix = if m.level > 1 { "L${m.level.to_str()}" } else { "" }
    "D1${m.valley.to_str()}${coords(m.pos)}${m.journal}${suffix}"
}

digit : List(U8), U64 -> U64
digit = |bytes, i| match List.get(bytes, i) {
    Ok(b) =>
        if b >= 48 and b <= 57 { b.to_u64() - 48 }
        else if b >= 97 and b <= 99 { b.to_u64() - 87 }
        else { 13 }
    Err(_) => 13
}

position : Model, List(U8), U64 -> Model
position = |m, bytes, i| {
    x = digit(bytes, i)
    y = digit(bytes, i + 1)
    if x < 13 and y < 9 and m.phase == "in_progress" { { ..m, pos: y * 13 + x } } else { m }
}

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    suffixed = if n >= 7 { letter(bytes, n - 2) == "L" } else { Bool.False }
    level = if suffixed { digit(bytes, n - 1) } else { 1 }
    base_n = if suffixed { n - 2 } else { n }
    if base_n < 5 or base_n > 59 or base_n % 3 != 2 or level < 1 or level > 6 {
        init(0)
    } else {
        indices = List.map_with_index(bytes, |_b, i| i)
        replay = List.fold(indices, start(digit(bytes, 2), level), |m, i|
            if i >= 5 and i < base_n and i % 3 == 2 {
                update(position(m, bytes, i + 1), 1, letter(bytes, i))
            } else {
                m
            }
        )
        candidate = position(replay, bytes, 3)
        if snapshot(candidate) == text { candidate } else { init(0) }
    }
}

# Independent synchronous full-grid pass for tests. Read only the old
# map, including on the pulse that releases the dam. Never consult front.
reference : List(Str) -> List(Str)
reference = |cells|
    List.map_with_index(cells, |tile, i| {
        reaches = (i >= 13 and wet(at(cells, i - 13)))
            or (i < 104 and wet(at(cells, i + 13)))
            or (i % 13 > 0 and wet(at(cells, i - 1)))
            or (i % 13 < 12 and wet(at(cells, i + 1)))
        if !reaches { tile }
        else if tile == "." { "~" }
        else if tile == "O" { "*" }
        else if tile == "V" { "!" }
        else { tile }
    })

keys : Str -> List(Str)
keys = |tape| {
    bytes = Str.to_utf8(tape)
    List.map_with_index(bytes, |_b, i| letter(bytes, i))
}

play : Model, Str -> Model
play = |start_model, tape| List.fold(keys(tape), start_model, |m, k| update(m, 1, k))

agrees : U64, Str -> Bool
agrees = |seed, tape| {
    report = List.fold(keys(tape), { game: init(seed), ok: Bool.True }, |prev, k| {
        m = prev.game
        next = update(m, 1, k)
        valid = if m.turn == next.turn {
            next.cells == m.cells
        } else {
            changed = if k == "x" { edit(m) } else { m }
            expected = if next.turn >= break_turn(next) { reference(changed.cells) } else { changed.cells }
            filled = List.len(List.keep_if(expected, |p| p == "*"))
            expected == next.cells and next.ponds == filled
        }
        { game: next, ok: prev.ok and valid }
    })
    report.ok
}

route = "xsssdxaassxddddsxzzzzzzzzzzz"
won = play(init(0), route)
flooded = play(init(0), "zzzzzzzzzzzzz")

expect {
    start_game = init(0)
    refused = update(start_game, 0, "tick")
    play(start_game, "da") == start_game
        and refused.notice != ""
        and refused.turn == 0
        and refused.cells == start_game.cells
        and play(start_game, "wx").turn == 0
        and Str.contains(play(start_game, "wx").notice, "Rock")
}
expect step(13, "a") == 13 and step(12, "d") == 12 and step(117 - 1, "s") == 116
expect {
    calm = play(init(0), "zz")
    burst = update(calm, 1, "z")
    at(calm.cells, 53) == "." and at(burst.cells, 53) == "~" and at(burst.cells, 54) == "."
}
expect {
    held = play(init(0), "aaaaasssxzzz")
    reopened = update(held, 1, "x")
    held.front == [] and reopened.front == [53] and at(reopened.cells, 53) == "~"
}
expect {
    spent = play(init(0), "xxxxxx")
    refused = update(spent, 1, "x")
    spent.works == 6 and refused.works == 6 and refused.turn == spent.turn and refused.notice != ""
}
expect {
    loss = flooded
    after = play(loss, "dxz")
    loss.turn == 13 and loss.phase == "flooded" and after.phase == "flooded"
        and after.turn == loss.turn and after.cells == loss.cells and after.notice != ""
}
expect {
    dry = play(init(0), "aaaaasssxzzzzzzzzzzzzzzzzz")
    dry.phase == "drought" and List.len(Str.to_utf8(snapshot(dry))) == 59 and restore(snapshot(dry)) == dry
}
expect {
    # No jobs and no moving water is a dead position: drought is
    # called on turn 6 instead of waiting out the clock.
    stranded = play(init(0), "aaaaasssxwwwxxxxx")
    stranded.phase == "drought" and stranded.turn == 6 and stranded.works == 6
        and restore(snapshot(stranded)) == stranded
}
expect won.phase == "irrigated" and won.turn == 15 and won.works == 4 and won.ponds == 2 and score(won) == 780
expect Str.contains(records(won), "\"score\":780") and update(won, 1, "reset") == init(0)
expect agrees(0, route) and agrees(0, "aaaaasssxzzzxzzzzzzzzzzzzz")
expect List.all([0, 1, 2, 3], |seed| agrees(seed, "zzzzzzzzzzzzzz"))
expect {
    early = play(init(0), "xz")
    late = play(init(0), "zx")
    snapshot(early) != snapshot(late) and state_hash(early) == state_hash(late) and state_hash(early) != state_hash(init(0))
}
expect {
    partial = play(init(0), "xsssdxaassxddddsxzzzda")
    play(restore(snapshot(partial)), "zzzzzzzz") == won and restore(snapshot(won)) == won
}
expect List.all([0, 1, 2, 3], |seed| {
    mid = play(init(seed), "xzzzzdaaw")
    restore(snapshot(mid)) == mid
})
expect play(init(0), ">v") == play(init(0), "ds") and update(init(0), 1, "work") == play(init(0), "x")
expect {
    # Word aliases, capitals and padded terminal input all drive
    # the same commands as the single keys and the button deck.
    update(init(0), 1, "north") == play(init(0), "w")
        and update(init(0), 1, "East") == play(init(0), "d")
        and update(init(0), 1, " wait ") == play(init(0), "z")
        and update(init(0), 1, "X") == play(init(0), "x")
        and update(init(0), 1, "Z") == play(init(0), "z")
        and update(init(0), 1, "help").notice != ""
        and update(init(0), 1, "help").turn == 0
}
expect {
    edge = play(init(0), "aaaaaaa")
    edge.pos == 13 and edge.notice != "" and edge.turn == 0
}
expect {
    # The declared button row is state-aware: only live commands
    # are offered, in play, after a win and after a loss.
    Str.contains(view(init(0)), "Buttons: [^] [<] [v] [>] [work] [wait] [help] [reset]")
        and !Str.contains(view(init(0)), "[next]")
        and Str.contains(view(won), "Buttons: [next] [reset] [help]")
        and !Str.contains(view(won), "[work]")
        and Str.contains(view(flooded), "Buttons: [reset] [help]")
        and !Str.contains(view(flooded), "[work]")
        and !Str.contains(view(flooded), "[next]")
}
expect {
    # Next is an escalating rematch, and reset keeps the level.
    harder = update(won, 1, "next")
    harder.valley == 1 and harder.level == 2 and job_limit(harder) == 5 and turn_limit(harder) == 17
        and update(play(harder, "z"), 1, "reset") == harder
        and update(init(0), 1, "next").notice != ""
        and update(init(0), 1, "next").phase == "in_progress"
        and update(flooded, 1, "next").notice != ""
}
expect {
    # Level 4 is still winnable by the same route, exactly inside
    # its four jobs and fifteen turns, and still losable.
    peak_won = play(start(0, 4), route)
    peak_lost = play(start(0, 4), "zzzzzzzzzzzzz")
    peak_won.phase == "irrigated" and peak_won.turn == 15 and peak_won.works == 4
        and score(peak_won) == 1450
        and peak_lost.phase == "flooded"
        and update(peak_won, 1, "next").level == 5
}
expect {
    # Harder levels snapshot with the additive suffix and restore
    # exactly; a legacy level-1 save restores as level 1.
    harder = play(update(won, 1, "next"), "z")
    Str.contains(snapshot(harder), "L2") and restore(snapshot(harder)) == harder
        and restore("D1161") == init(1)
        and restore("${snapshot(won)}L1") == init(0)
        and restore("${snapshot(won)}L9") == init(0)
}
expect Str.contains(view(play(init(0), "zzzzzzzzzzzz")), "DANGER")
expect restore("D1100x00") == init(0) and restore("D2100") == init(0) and restore("D11c9") == init(0)
expect restore("${snapshot(won)}z97") == init(0) and restore("D11") == init(0)

expect {
    # Levels 5 and 6 break the dam earlier instead of going flat:
    # the same route still wins exactly at the limit, waiting
    # still floods (sooner), and next caps at level 6.
    l5_won = play(start(0, 5), route)
    break_turn(start(0, 5)) == 2 and break_turn(start(0, 6)) == 1
        and l5_won.phase == "irrigated" and l5_won.turn == 14 and score(l5_won) == 1700
}
expect {
    l6_won = play(start(0, 6), route)
    l6_won.phase == "irrigated" and l6_won.turn == 13 and score(l6_won) == 1950
        and grade(l6_won) == "S" and grade(won) == "S" and grade(flooded) == "F"
}
expect {
    l6_won = play(start(0, 6), route)
    l6_lost = play(start(0, 6), "zzzzzzzzzzz")
    l6_lost.phase == "flooded" and l6_lost.turn == 11
        and update(l6_won, 1, "next").level == 6
        and Str.contains(view(start(0, 6)), "DANGER: the dam breaks next turn")
}
expect {
    l6_won = play(start(0, 6), route)
    # Trailing waits after the win set a run-over notice; the
    # transient notice is not saved, everything else restores.
    restore(snapshot(l6_won)) == { ..l6_won, notice: "" }
        and restore("${snapshot(won)}L7") == init(0)
}
expect {
    # Button-only path: the declared deck tokens verbatim, brackets
    # and all, play the whole game to a win; all-caps words and
    # bracketed words drive the same commands in the text box.
    deck = ["[work]", "[v]", "[v]", "[v]", "[>]", "[work]", "[<]", "[<]", "[v]", "[v]", "[work]", "[>]", "[>]", "[>]", "[>]", "[v]", "[work]"]
    dug = List.fold(deck, init(0), |m, k| update(m, 1, k))
    button_won = List.fold(["[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]", "[wait]"], dug, |m, k| update(m, 1, k))
    button_won == won
        and update(init(0), 1, "WORK") == play(init(0), "x")
        and update(init(0), 1, "[Wait]") == play(init(0), "z")
        and update(init(0), 1, "NORTH") == play(init(0), "w")
        and update(won, 1, "[next]").level == 2
        and update(won, 1, "RESET") == init(0)
        and Str.contains(view(won), "Grade S")
        and Str.contains(view(flooded), "Grade F")
}
