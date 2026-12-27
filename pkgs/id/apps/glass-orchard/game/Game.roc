import lib.RocJson

# Two public racks each show one pane. Drawing from a rack flips ONLY
# that rack's next shape. The fruit is visible through every layer.
Totals : { amber : U64, blue : U64 }
Model : {
    board : List(Str),
    moves : List(U64),
    cursor : U64,
    x_slant : Bool,
    z_slant : Bool,
    score : Totals,
    first : U64,
    second : U64,
    notice : Str,
    round : U64,
    hints : U64,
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

fruit : List(U64)
fruit = [
    1, 2, 3, 2, 1,
    2, 4, 1, 4, 2,
    3, 1, 5, 1, 3,
    2, 4, 1, 4, 2,
    1, 2, 3, 2, 1,
]

zero : Totals
zero = { amber: 0, blue: 0 }

hint_notice : Str
hint_notice = "Hint used: cursor is on the best pane start"

init : U64 -> Model
init = |_seed| {
    board: List.repeat(".", 25),
    moves: [],
    cursor: 0,
    x_slant: Bool.False,
    z_slant: Bool.False,
    score: zero,
    first: 0,
    second: 0,
    notice: "",
    round: 1,
    hints: 0,
}

# A fresh board for a round, keeping the seats in `m`. Even rounds
# start both racks slanted, so a rematch is not the same puzzle.
fresh : Model, U64 -> Model
fresh = |m, round| {
    board: List.repeat(".", 25),
    moves: [],
    cursor: 0,
    x_slant: round % 2 == 0,
    z_slant: round % 2 == 0,
    score: zero,
    first: m.first,
    second: m.second,
    notice: "",
    round: round,
    hints: 0,
}

# Match grade from the winning margin. Each hint and each round past
# the first raises the bar by one and two points of margin.
grade : Model -> Str
grade = |m|
    if List.len(m.moves) < 12 { "-" }
    else {
        margin = if m.score.amber > m.score.blue { m.score.amber - m.score.blue } else { m.score.blue - m.score.amber }
        bar = m.hints + (if m.round > 1 { m.round - 1 } else { 0 }) * 2
        kept = if margin > bar { margin - bar } else { 0 }
        if margin == 0 { "D" }
        else if kept >= 10 { "S" }
        else if kept >= 6 { "A" }
        else if kept >= 3 { "B" }
        else if kept >= 1 { "C" }
        else { "D" }
    }

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "A" } else { "B" }

result : Model -> Str
result = |m|
    if List.len(m.moves) < 12 { "in_progress" }
    else if m.score.amber > m.score.blue { "A" }
    else if m.score.blue > m.score.amber { "B" }
    else { "draw" }

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(side) => side
    Err(_) => "."
}

value : U64 -> U64
value = |i| match List.get(fruit, i) {
    Ok(n) => n
    Err(_) => 0
}

# Recount from visible colors so a covered layer cannot keep scoring.
tally : List(Str) -> Totals
tally = |board| {
    cells = List.map_with_index(board, |side, i| { side: side, points: value(i) })
    List.fold(cells, zero, |t, cell|
        if cell.side == "A" { { ..t, amber: t.amber + cell.points } }
        else if cell.side == "B" { { ..t, blue: t.blue + cell.points } }
        else { t })
}

# 25 means the second half would fall outside the orchard.
other : Model, U64, Bool -> U64
other = |m, i, z|
    if z {
        if i >= 20 or (m.z_slant and i % 5 == 0) { 25 }
        else if m.z_slant { i + 4 }
        else { i + 5 }
    } else {
        if i % 5 == 4 or (m.x_slant and i >= 20) { 25 }
        else if m.x_slant { i + 6 }
        else { i + 1 }
    }

# 0..24 draw from x and 25..49 from z. Re-covering your own
# fruit is legal and changes the choices left to your opponent.
place : Model, U64 -> Model
place = |m, code| {
    i = code % 25
    z = code >= 25
    j = other(m, i, z)
    if code >= 50 or j >= 25 or List.len(m.moves) >= 12 {
        m
    } else {
        side = turn(m)
        board = List.map_with_index(m.board, |top, k| if k == i or k == j { side } else { top })
        {
            ..m,
            board: board,
            cursor: i,
            moves: List.append(m.moves, code),
            x_slant: if z { m.x_slant } else { !m.x_slant },
            z_slant: if z { !m.z_slant } else { m.z_slant },
            score: tally(board),
            notice: "",
        }
    }
}

# A queued move contains its own absolute target, independent of cursor
# traffic. Require the canonical decimal turn and cell, e.g. 3z12
# (the rack letter may be upper case). Rejections say why.
numbered : Model, Str -> Model
numbered = |m, ev| {
    n = List.len(m.moves) + 1
    offset = if n < 10 { 2 } else { 3 }
    bytes = Str.to_utf8(ev)
    stale = { ..m, notice: "Rejected: numbered move must name this turn, like 3x12" }
    if List.len(bytes) <= offset or List.len(bytes) > offset + 2 {
        stale
    } else {
        match Str.from_utf8(List.drop_first(bytes, offset)) {
            Err(_) => stale
            Ok(s) => match U64.from_str(s) {
                Err(_) => stale
                Ok(i) =>
                    if i >= 25 { { ..m, notice: "Rejected: cell must be 0 to 24" } }
                    else if ev == "${n.to_str()}x${i.to_str()}" or ev == "${n.to_str()}X${i.to_str()}" {
                        if other(m, i, Bool.False) >= 25 { { ..m, notice: "Rejected: pane would cross the edge, rack unchanged" } } else { place(m, i) }
                    }
                    else if ev == "${n.to_str()}z${i.to_str()}" or ev == "${n.to_str()}Z${i.to_str()}" {
                        if other(m, i, Bool.True) >= 25 { { ..m, notice: "Rejected: pane would cross the edge, rack unchanged" } } else { place(m, i + 25) }
                    }
                    else { stale }
            }
        }
    }
}

cpu_seat : U64
cpu_seat = 424242

# Greedy pane: the legal placement leaving the mover furthest ahead.
best_code : Model -> U64
best_code = |m| {
    codes = List.map_with_index(List.repeat("", 50), |_v, i| i)
    scored = List.map(codes, |code| {
        next = place(m, code)
        gain = if List.len(next.moves) == List.len(m.moves) { 0 }
            else if turn(m) == "A" { next.score.amber + 100 - next.score.blue }
            else { next.score.blue + 100 - next.score.amber }
        { code: code, gain: gain }
    })
    List.fold(scored, { code: 0, gain: 0 }, |best, e| if e.gain > best.gain { e } else { best }).code
}

cpu_reply : Model -> Model
cpu_reply = |m|
    if m.second == cpu_seat and List.len(m.moves) < 12 and turn(m) == "B" {
        place(m, best_code(m))
    } else { m }

# Button labels in the view are the exact lower-case commands below.
# Capitalised and upper-case spellings and the short aliases are also
# accepted. Every rejection sets a notice instead of failing silently.
update : Model, U64, Str -> Model
update = |m, pid, raw| {
    ev = match raw {
        "left" | "Left" | "LEFT" | "a" | "A" => "a"
        "right" | "Right" | "RIGHT" | "d" | "D" => "d"
        "up" | "Up" | "UP" | "w" | "W" => "w"
        "down" | "Down" | "DOWN" | "s" | "S" => "s"
        "pane-x" | "Pane-X" | "PANE-X" | "x" | "X" | "enter" | "Enter" | "ENTER" => "x"
        "pane-z" | "Pane-Z" | "PANE-Z" | "z" | "Z" | "space" | "Space" | "SPACE" => "z"
        "pair" | "Pair" | "PAIR" | "p" | "P" | "join" | "Join" | "JOIN" => "p"
        "cpu" | "Cpu" | "CPU" | "solo" | "Solo" | "SOLO" => "cpu"
        "hint" | "Hint" | "HINT" | "h" | "H" | "help" | "Help" | "HELP" | "?" => "hint"
        "next" | "Next" | "NEXT" | "n" | "N" | "rematch" | "Rematch" | "REMATCH" => "next"
        "reset" | "Reset" | "RESET" | "r" | "R" | "restart" | "Restart" | "RESTART" => "reset"
        _ => raw
    }
    empty = List.len(m.moves) == 0
    done = List.len(m.moves) == 12
    paired = m.first != 0
    waiting = paired and m.second == 0
    cpu_game = m.second == cpu_seat
    owner = if turn(m) == "A" { m.first } else { m.second }
    seat = if cpu_game { pid == m.first } else { pid == m.first or pid == m.second }
    digit = match List.get(Str.to_utf8(ev), 0) {
        Ok(b) => b >= 48 and b <= 57
        Err(_) => Bool.False
    }
    if pid == 0 {
        { ..m, notice: "Rejected: no player id" }
    } else if ev == "p" {
        if !empty { { ..m, notice: "Rejected: pairing is before play; finish or reset first" } }
        else if m.second != 0 { { ..m, notice: "Rejected: both seats are taken" } }
        else if waiting and pid == m.first { { ..m, notice: "Waiting for B: another player presses [pair], or [cpu]" } }
        else if waiting { { ..m, second: pid, notice: "B paired: A moves first" } }
        else { { ..m, first: pid, notice: "A seat claimed: waiting for B to press [pair]" } }
    } else if ev == "cpu" {
        if !empty { { ..m, notice: "Rejected: cpu is chosen before play; reset first" } }
        else if m.second != 0 { { ..m, notice: "Rejected: both seats are taken" } }
        else if waiting and pid != m.first { { ..m, notice: "Rejected: only A can summon the cpu" } }
        else { { ..m, first: if waiting { m.first } else { pid }, second: cpu_seat, notice: "CPU is B: you move first" } }
    } else if ev == "next" {
        if !done { { ..m, notice: "Rejected: [next] unlocks after the harvest" } }
        else if paired and !seat { { ..m, notice: "Rejected: only a seat can start the rematch" } }
        else { { ..fresh(m, if m.round >= 99 { 99 } else { m.round + 1 }), notice: "Rematch: seats kept, racks and grade bar escalate" } }
    } else if ev == "reset" {
        if paired and !seat { { ..m, notice: "Rejected: only a seat can reset" } }
        else if paired and !cpu_game and !empty and !done { { ..m, notice: "Rejected: paired reset is locked mid-match" } }
        else if empty { { ..fresh({ ..m, first: 0, second: 0 }, m.round), notice: "Setup cleared: hotseat, or [pair]/[cpu] before play" } }
        else { { ..fresh(m, m.round), notice: "Board reset: seats and round kept" } }
    } else if done {
        { ..m, notice: "Harvest done: [next] rematch or [reset] replay" }
    } else if cpu_game and turn(m) == "B" {
        # Only a restored snapshot can land here; let the cpu move
        # instead of dead-ending or letting a human play B's turn.
        { ..cpu_reply(m), notice: "CPU took its turn" }
    } else if waiting and pid != m.first {
        { ..m, notice: "Waiting for B: only A can steer until B pairs" }
    } else if waiting and (ev == "x" or ev == "z" or digit) {
        { ..m, notice: "Rejected: B has not paired yet" }
    } else if cpu_game and pid != m.first {
        { ..m, notice: "Rejected: this cpu match belongs to A" }
    } else if paired and m.second != 0 and !cpu_game and pid != owner {
        { ..m, notice: "Rejected: not your turn" }
    } else if ev == "hint" {
        if m.notice == hint_notice { m }
        else { { ..m, cursor: best_code(m) % 25, hints: if m.hints >= 99 { 99 } else { m.hints + 1 }, notice: hint_notice } }
    } else if ev == "x" {
        if other(m, m.cursor, Bool.False) >= 25 { { ..m, notice: "Rejected: pane would cross the edge, rack unchanged" } }
        else { cpu_reply(place(m, m.cursor)) }
    } else if ev == "z" {
        if other(m, m.cursor, Bool.True) >= 25 { { ..m, notice: "Rejected: pane would cross the edge, rack unchanged" } }
        else { cpu_reply(place(m, m.cursor + 25)) }
    } else if ev == "a" {
        if m.cursor % 5 > 0 { { ..m, cursor: m.cursor - 1, notice: "" } }
        else { { ..m, notice: "Rejected: cursor is at the orchard edge" } }
    } else if ev == "d" {
        if m.cursor % 5 < 4 { { ..m, cursor: m.cursor + 1, notice: "" } }
        else { { ..m, notice: "Rejected: cursor is at the orchard edge" } }
    } else if ev == "w" {
        if m.cursor >= 5 { { ..m, cursor: m.cursor - 5, notice: "" } }
        else { { ..m, notice: "Rejected: cursor is at the orchard edge" } }
    } else if ev == "s" {
        if m.cursor < 20 { { ..m, cursor: m.cursor + 5, notice: "" } }
        else { { ..m, notice: "Rejected: cursor is at the orchard edge" } }
    } else if digit {
        cpu_reply(numbered(m, ev))
    } else {
        { ..m, notice: "Unknown command: use the bracketed buttons or WASD/x/z" }
    }
}

summary : Model -> Str
summary = |m| {
    winner = result(m)
    n = List.len(m.moves) + 1
    if winner == "draw" { "Draw" }
    else if winner != "in_progress" { "${winner} wins" }
    else { "${turn(m)} turn ${n.to_str()}/12" }
}

offer : Model, Bool -> Str
offer = |m, z| {
    shape = if z {
        if m.z_slant { "z down-left" } else { "z down" }
    } else {
        if m.x_slant { "x down-right" } else { "x right" }
    }
    j = other(m, m.cursor, z)
    if j == 25 { "${shape} -" } else { "${shape} ${j.to_str()}" }
}

axis : List(U64)
axis = [0, 1, 2, 3, 4]

view : Model -> Str
view = |m| {
    grid = List.fold(axis, "", |acc, row| {
        line = List.fold(axis, "", |s, col| {
            i = row * 5 + col
            label = "${at(m.board, i)}${value(i).to_str()}"
            if m.cursor == i { "${s}[${label}]" } else { "${s} ${label} " }
        })
        "${acc}\n  ${line}"
    })
    mode = if m.second == cpu_seat {
        "You are A vs CPU B"
    } else if m.first == 0 {
        if List.len(m.moves) == 0 { "Hotseat (anyone can move): [pair] or [cpu] before play to claim seats" } else { "Hotseat (anyone can move or [reset])" }
    } else if m.second == 0 {
        "Waiting for B: another player [pair], A may [cpu] or [reset] to cancel"
    } else {
        "Paired: only the seat to move can steer or place"
    }
    best = best_code(m)
    # The best pane is only revealed after [hint] is pressed, and each
    # hint raises the grade bar. Buttons shown are exact commands and
    # only the ones that can act in this state.
    controls = if List.len(m.moves) == 12 {
        "Harvest complete, grade ${grade(m)}: [next] rematch (round ${(if m.round >= 99 { 99 } else { m.round + 1 }).to_str()}, racks flip)  [reset] replay this round"
    } else if m.first == 0 and List.len(m.moves) == 0 {
        "[left] [right] [up] [down] [pane-x] [pane-z] [hint] [pair] [cpu]"
    } else if m.second == 0 and m.first != 0 {
        "[left] [right] [up] [down] [hint] [pair] [cpu] [reset]"
    } else if m.first != 0 and m.second != cpu_seat and List.len(m.moves) > 0 {
        "[left] [right] [up] [down] [pane-x] [pane-z] [hint]"
    } else {
        "[left] [right] [up] [down] [pane-x] [pane-z] [hint] [reset]"
    }
    reveal = if m.notice == hint_notice and List.len(m.moves) < 12 {
        "  best pane ${if best >= 25 { "z" } else { "x" }} at ${(best % 25).to_str()}"
    } else { "" }
    notice_line = if m.notice == "" { "" } else { "\n${m.notice}" }
    "GLASS ORCHARD  round ${m.round.to_str()}  ${summary(m)}\nGoal: most fruit after 12 panes (6 each); top color scores, hints used ${m.hints.to_str()}\nDANGER: a cover steals both fruits; a rack flips only when used; edge panes are rejected\n${mode}\nA Amber ${m.score.amber.to_str()}   B Blue ${m.score.blue.to_str()}${grid}\ncell ${m.cursor.to_str()}${reveal}  ${offer(m, Bool.False)}   ${offer(m, Bool.True)}\n${controls}\nkeys: WASD move, x/z place, p pair (case-insensitive)${notice_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"

encode : RocJson -> Str
encode = |doc| match RocJson.encode(doc) {
    Ok(s) => s
    Err(_) => ""
}

records : Model -> Str
records = |m| encode(RocJson.Object([
    { key: "board", value: RocJson.String(List.fold(m.board, "", |s, mark| Str.concat(s, mark))) },
    { key: "plays", value: RocJson.Number(List.len(m.moves).to_str()) },
    { key: "amber_score", value: RocJson.Number(m.score.amber.to_str()) },
    { key: "blue_score", value: RocJson.Number(m.score.blue.to_str()) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("glass-orchard") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("A"), RocJson.String("B")]) },
        { key: "outcome", value: RocJson.String(result(m)) },
        { key: "summary", value: RocJson.String("${summary(m)}  A ${m.score.amber.to_str()}  B ${m.score.blue.to_str()}") },
    ]) },
]))

# Replay at most twelve legal placements. Encode participant IDs as
# strings so a browser round trip preserves all 64 bits. Version 2
# adds round, hints and the notice; version 1 saves still restore
# with round 1, no hints and no notice.
snapshot : Model -> Str
snapshot = |m| encode(RocJson.Object([
    { key: "v", value: RocJson.Number("2") },
    { key: "first", value: RocJson.String(m.first.to_str()) },
    { key: "second", value: RocJson.String(m.second.to_str()) },
    { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
    { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
    { key: "round", value: RocJson.String(m.round.to_str()) },
    { key: "hints", value: RocJson.String(m.hints.to_str()) },
    { key: "notice", value: RocJson.String(m.notice) },
]))

snapshot_v1 : Model -> Str
snapshot_v1 = |m| encode(RocJson.Object([
    { key: "v", value: RocJson.Number("1") },
    { key: "first", value: RocJson.String(m.first.to_str()) },
    { key: "second", value: RocJson.String(m.second.to_str()) },
    { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
    { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
]))

# Only notices the game itself can set may come back from a save.
notice_ok : Str -> Bool
notice_ok = |s| match s {
    "" | "Hint used: cursor is on the best pane start"
    | "Rejected: no player id"
    | "Rejected: pairing is before play; finish or reset first"
    | "Rejected: both seats are taken"
    | "Waiting for B: another player presses [pair], or [cpu]"
    | "B paired: A moves first"
    | "A seat claimed: waiting for B to press [pair]"
    | "Rejected: cpu is chosen before play; reset first"
    | "Rejected: only A can summon the cpu"
    | "CPU is B: you move first"
    | "Rejected: [next] unlocks after the harvest"
    | "Rejected: only a seat can start the rematch"
    | "Rematch: seats kept, racks and grade bar escalate"
    | "Rejected: only a seat can reset"
    | "Rejected: paired reset is locked mid-match"
    | "Setup cleared: hotseat, or [pair]/[cpu] before play"
    | "Board reset: seats and round kept"
    | "Harvest done: [next] rematch or [reset] replay"
    | "CPU took its turn"
    | "Waiting for B: only A can steer until B pairs"
    | "Rejected: B has not paired yet"
    | "Rejected: this cpu match belongs to A"
    | "Rejected: not your turn"
    | "Rejected: pane would cross the edge, rack unchanged"
    | "Rejected: cursor is at the orchard edge"
    | "Rejected: numbered move must name this turn, like 3x12"
    | "Rejected: cell must be 0 to 24"
    | "Unknown command: use the bracketed buttons or WASD/x/z" => Bool.True
    _ => Bool.False
}

number : RocJson -> U64
number = |v| match RocJson.as_string(v) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

restore : Str -> Model
restore = |s|
    if List.len(Str.to_utf8(s)) > 384 {
        init(0)
    } else {
        match RocJson.decode(s) {
            Err(_) => init(0)
            Ok(doc) => match RocJson.as_array(RocJson.get_or_null(doc, "moves")) {
                Err(_) => init(0)
                Ok(items) => {
                    a = number(RocJson.get_or_null(doc, "first"))
                    b = number(RocJson.get_or_null(doc, "second"))
                    c = number(RocJson.get_or_null(doc, "cursor"))
                    r = number(RocJson.get_or_null(doc, "round"))
                    h = number(RocJson.get_or_null(doc, "hints"))
                    note = match RocJson.as_string(RocJson.get_or_null(doc, "notice")) {
                        Ok(text) => text
                        Err(_) => ""
                    }
                    seats_ok = if a == 0 { b == 0 } else { a != b and (b != 0 or List.len(items) == 0) }
                    if c >= 25 or !seats_ok or List.len(items) > 12 {
                        init(0)
                    } else {
                        # A v1 save has no round field (r == 0) and
                        # replays as round 1 with straight racks.
                        replay = List.fold(List.map(items, number), fresh({ ..init(0), first: a, second: b }, if r == 0 { 1 } else { r }), place)
                        candidate = { ..replay, cursor: c, first: a, second: b, round: r, hints: h, notice: note }
                        legacy = { ..candidate, round: 1, hints: 0, notice: "" }
                        fixed = List.len(items) == 12
                        if fixed and replay.cursor != c { init(0) }
                        else if r >= 1 and r <= 99 and h <= 99 and notice_ok(note) and snapshot(candidate) == s { candidate }
                        else if snapshot_v1(legacy) == s { legacy }
                        else { init(0) }
                    }
                }
            }
        }
    }

play : List(Str) -> Model
play = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

# At harvest Blue holds cells 0,1,5,6,7,11,12,13,17. Only 19 is amber.
finish = play([
    "x", "z", "d", "x", "z", "s", "x", "z",
    "d", "x", "z", "s", "x", "z", "d", "x", "z",
])

# LOSE to completion for Amber: Blue wins 18-2, grade S on margin.
expect finish.score == { amber: 2, blue: 18 } and result(finish) == "B" and grade(finish) == "S"
expect Str.contains(records(finish), "\"outcome\":\"B\"")
expect restore(snapshot(finish)) == finish
expect {
    Str.contains(update(finish, 1, "x").notice, "Harvest done")
    and List.len(update(finish, 1, "reset").moves) == 0
    and Str.contains(update(finish, 1, "reset").notice, "Board reset")
}

# WIN to completion for Amber: z-rack takes the centre and right-hand
# fruit while Blue re-covers the left, stealing only cell 16 last.
expect {
    won = play(["1z7", "2x0", "3z8", "4x0", "5z3", "6x5", "7z18", "8x5", "9z16", "10x10", "11z13", "12x10"])
    won.score == { amber: 23, blue: 17 } and result(won) == "A" and grade(won) == "A"
    and restore(snapshot(won)) == won
}

# A hint before the same win raises the grade bar: A drops to B.
expect {
    hinted = play(["hint", "1z7", "2x0", "3z8", "4x0", "5z3", "6x5", "7z18", "8x5", "9z16", "10x10", "11z13", "12x10"])
    hinted.hints == 1 and grade(hinted) == "B"
}

# Repeated layers on the same fruit have no extra value.
expect {
    tied = play(["1x0", "2x5", "3x0", "4x5", "5x0", "6x5", "7x0", "8x5", "9x0", "10x5", "11x0", "12x5"])
    result(tied) == "draw" and tied.score == { amber: 3, blue: 3 } and grade(tied) == "D"
}

# Blue covers the corner but not the adjacent two-point fruit.
expect play(["x"]).score == { amber: 3, blue: 0 }
expect play(["x", "z"]).score == { amber: 2, blue: 3 }
expect {
    first = play(["x"])
    first.x_slant and !first.z_slant and play(["x", "x"]).score == { amber: 2, blue: 5 }
}
# Invalid input is rejected with a notice, never silently, and the
# board, racks and cursor do not move.
expect {
    rejected = play(["1x4", "1z20", "1x25", "1x00", "2x0", "w", "a"])
    List.len(rejected.moves) == 0 and rejected.score == zero and rejected.cursor == 0
    and Str.contains(rejected.notice, "cursor is at the orchard edge")
    and Str.contains(play(["1x4"]).notice, "cross the edge")
    and Str.contains(play(["2x0"]).notice, "must name this turn")
    and Str.contains(update(init(0), 1, "bogus").notice, "Unknown command")
    and Str.contains(update(init(0), 1, "next").notice, "unlocks after the harvest")
}
expect {
    List.len(play(["z", "z"]).moves) == 1 and play(["z", "z"]).z_slant
    and Str.contains(play(["z", "z"]).notice, "cross the edge")
    and List.len(play(["x", "2x20"]).moves) == 1
}
expect play(["d", "1x0", "2z0", "3x1"]) == play(["x", "z", "d", "x"])
expect play(["1x0", "2z0", "3x1", "4z1", "5x6", "6z6", "7x7", "8z7", "9x12", "10z12", "11x13", "12z13"]) == finish

# The same owner tries the very first turn again after both have moved.
expect {
    lobby = update(init(0), 17, "p")
    pair = update(lobby, 19, "p")
    first = update(pair, 17, "1x0")
    second = update(first, 19, "2z0")
    Str.contains(update(lobby, 17, "x").notice, "B has not paired yet")
    and Str.contains(update(lobby, 17, "p").notice, "Waiting for B")
    and Str.contains(update(pair, 19, "d").notice, "not your turn")
    and Str.contains(update(first, 17, "2z0").notice, "not your turn")
    and Str.contains(update(second, 17, "1x0").notice, "must name this turn")
    and Str.contains(update(second, 17, "reset").notice, "locked mid-match")
    and Str.contains(update(second, 23, "x").notice, "not your turn")
    and Str.contains(update(second, 0, "x").notice, "no player id")
    and List.len(update(second, 23, "x").moves) == 2
    and restore(snapshot(second)) == second
    and List.len(update(second, 17, "3x1").moves) == 3
}

expect restore("bad save") == init(0)
expect restore(snapshot({ ..finish, moves: [0, 20] })) == init(0)
expect restore(snapshot({ ..finish, first: 7, second: 7 })) == init(0)
expect restore(snapshot({ ..finish, cursor: 25 })) == init(0)
expect restore(snapshot({ ..finish, moves: List.append(finish.moves, 0) })) == init(0)
expect restore(snapshot({ ..finish, round: 0 })) == init(0)
expect restore(snapshot({ ..finish, hints: 100 })) == init(0)
expect restore(snapshot({ ..finish, notice: "injected text" })) == init(0)

# A version 1 save still restores, as round 1 with no hints/notice.
expect {
    legacy = restore("{\"v\":1,\"first\":\"17\",\"second\":\"19\",\"cursor\":\"0\",\"moves\":[\"0\",\"25\"]}")
    legacy.score == { amber: 2, blue: 3 } and legacy.round == 1 and legacy.hints == 0 and legacy.notice == ""
    and restore("{\"v\":1,\"first\":\"0\",\"second\":\"0\",\"cursor\":\"0\",\"moves\":[]}") == init(0)
}

expect {
    solo = update(init(0), 7, "cpu")
    after = update(solo, 7, "x")
    List.len(after.moves) == 2 and restore(snapshot(after)) == after
    # A stranger cannot play A's turn or reset a cpu match; A can
    # reset mid-match and the cpu seat is kept.
    and Str.contains(update(solo, 9, "x").notice, "belongs to A")
    and List.len(update(solo, 9, "x").moves) == 0
    and Str.contains(update(after, 9, "reset").notice, "only a seat can reset")
    and update(after, 7, "reset").second == cpu_seat
    and List.len(update(after, 7, "reset").moves) == 0
}

# A waiting lobby is not a dead end: A can summon the cpu or cancel,
# but a stranger cannot summon it for them.
expect {
    lobby = update(init(0), 17, "pair")
    update(lobby, 17, "cpu").second == cpu_seat
    and Str.contains(update(lobby, 19, "cpu").notice, "only A can summon")
    and update(lobby, 17, "reset").first == 0
    and Str.contains(update(lobby, 17, "reset").notice, "Setup cleared")
}

# Button labels are exact commands; capitalised/upper-case spellings
# and short aliases work too, including the numbered rack letter.
expect update(init(0), 1, "right") == update(init(0), 1, "d")
expect {
    update(init(0), 1, "LEFT").notice == update(init(0), 1, "left").notice
    and update(init(0), 1, "CPU").second == cpu_seat
    and update(init(0), 1, "Hint").hints == 1
    and play(["1X0"]) == play(["1x0"])
}
expect {
    update(init(0), 1, "hint").cursor == best_code(init(0)) % 25
    and update(init(0), 1, "hint").hints == 1
    and Str.contains(view(update(init(0), 1, "hint")), "best pane")
}
expect {
    Str.contains(view(init(0)), "[pane-x]") and Str.contains(view(init(0)), "[pair]")
    and Str.contains(view(init(0)), "Goal:") and Str.contains(view(init(0)), "DANGER:")
    and !Str.contains(view(init(0)), "best pane")
}

# Rematch keeps the seats, advances the round and starts both racks
# slanted; a stranger cannot start it, and replaying that round from
# a snapshot rebuilds the slanted racks.
expect {
    pair = update(update(init(0), 17, "p"), 19, "p")
    codes = ["1x0", "2z0", "3x1", "4z1", "5x6", "6z6", "7x7", "8z7", "9x12", "10z12", "11x13", "12z13"]
    done_pair = List.fold(codes, pair, |m, k| update(m, if List.len(m.moves) % 2 == 0 { 17 } else { 19 }, k))
    rematch = update(done_pair, 19, "next")
    result(done_pair) == "B"
    and Str.contains(update(done_pair, 23, "next").notice, "only a seat")
    and rematch.round == 2 and rematch.first == 17 and rematch.second == 19
    and rematch.x_slant and rematch.z_slant and List.len(rematch.moves) == 0
    and restore(snapshot(update(rematch, 17, "x"))) == update(rematch, 17, "x")
    and update(done_pair, 17, "reset").round == 1
    and update(done_pair, 17, "reset").second == 19
}
expect update(finish, 1, "next").round == 2 and update(finish, 1, "next").x_slant
