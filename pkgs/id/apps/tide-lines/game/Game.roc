import lib.RocJson

# Tide Lines. Resolve the shift before checking BOTH colours. The last
# player to act can lose on their own move, or complete two lines at once.
Model : {
    board : List(Str),
    moves : List(U64),
    cursor : U64,
    anchor_x : Bool,
    anchor_o : Bool,
    outcome : Str,
    first : U64,
    second : U64,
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
    board: List.repeat(".", 25),
    moves: [],
    cursor: 0,
    anchor_x: Bool.True,
    anchor_o: Bool.True,
    outcome: "in_progress",
    first: 0,
    second: 0,
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "X" } else { "O" }

east : Model, U64 -> Bool
east = |m, row| (row + List.len(m.moves) / 2) % 2 == 0

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(mark) => mark
    Err(_) => "."
}

## Rotate only the selected row. Each destination reads from an immutable
## copy, so the piece wrapping round the edge never erases another.
drift : List(Str), U64, Bool -> List(Str)
drift = |board, row, right|
    List.map_with_index(board, |mark, i|
        if i / 5 == row {
            back = if right { 4 } else { 1 }
            at(board, 5 * row + (i + back) % 5)
        } else {
            mark
        })

four : List(Str), U64, U64, Str -> Bool
four = |board, i, step, mark|
    at(board, i + step) == mark and at(board, i + 2 * step) == mark and at(board, i + 3 * step) == mark

aligned : List(Str), U64, Str -> Bool
aligned = |board, i, mark|
    (i % 5 < 2 and four(board, i, 1, mark))
    or (i / 5 < 2 and four(board, i, 5, mark))
    or (i / 5 < 2 and i % 5 < 2 and four(board, i, 6, mark))
    or (i / 5 < 2 and i % 5 > 2 and four(board, i, 4, mark))

result : List(Str), U64 -> Str
result = |board, count| {
    lines = List.map_with_index(board, |mark, i|
        if mark != "." and aligned(board, i, mark) { mark } else { "." })
    xs = List.any(lines, |v| v == "X")
    os = List.any(lines, |v| v == "O")
    if xs and os {
        "draw"
    } else if xs {
        "X"
    } else if os {
        "O"
    } else if count == 25 {
        "draw"
    } else {
        "in_progress"
    }
}

## 0..24 drift. 25..49 use that side's single anchor. Both the UI and
## the checkpoint validator pass through exactly this transition.
place : Model, U64 -> Model
place = |m, code| {
    i = code % 25
    anchor = code >= 25
    mark = turn(m)
    allowed = if mark == "X" { m.anchor_x } else { m.anchor_o }
    if m.outcome != "in_progress" or code >= 50 or at(m.board, i) != "." or (anchor and !allowed) {
        m
    } else {
        match List.set(m.board, i, mark) {
            Err(_) => m
            Ok(filled) => {
                board = if anchor { filled } else { drift(filled, i / 5, east(m, i / 5)) }
                moves = List.append(m.moves, code)
                {
                    ..m,
                    cursor: i,
                    moves: moves,
                    board: board,
                    anchor_x: m.anchor_x and !(anchor and mark == "X"),
                    anchor_o: m.anchor_o and !(anchor and mark == "O"),
                    outcome: result(board, List.len(moves)),
                }
            }
        }
    }
}

## Open-window scoring, shared by the scoreboard, the threat warning and
## the CPU. Every legal four-cell window (28 of them) that the opponent
## has not spoiled scores for the buoys already in it: 1=1, 2=8, 3=30,
## 4=100. Derived from the board alone, so snapshots need no new fields.
other : Str -> Str
other = |mark| if mark == "X" { "O" } else { "X" }

window_ok : U64, U64 -> Bool
window_ok = |i, step|
    if step == 1 {
        i % 5 < 2
    } else if step == 5 {
        i / 5 < 2
    } else if step == 6 {
        i / 5 < 2 and i % 5 < 2
    } else {
        i / 5 < 2 and i % 5 > 2
    }

window_count : List(Str), U64, U64, Str -> U64
window_count = |board, i, step, mark|
    List.fold([0, 1, 2, 3], 0, |acc, k|
        if at(board, i + k * step) == mark { acc + 1 } else { acc })

window_points : U64 -> U64
window_points = |count|
    if count == 4 {
        100
    } else if count == 3 {
        30
    } else if count == 2 {
        8
    } else if count == 1 {
        1
    } else {
        0
    }

score_side : List(Str), Str -> U64
score_side = |board, mark|
    List.fold(List.map_with_index(board, |_v, i| i), 0, |acc, i|
        acc + List.fold([1, 5, 6, 4], 0, |a, step|
            if window_ok(i, step) and window_count(board, i, step, other(mark)) == 0 {
                a + window_points(window_count(board, i, step, mark))
            } else {
                a
            }))

## Three buoys in an unspoiled window: one good tide from four.
threat : List(Str), Str -> Bool
threat = |board, mark|
    List.any(List.map_with_index(board, |_v, i| i), |i|
        List.any([1, 5, 6, 4], |step|
            window_ok(i, step)
            and window_count(board, i, step, mark) == 3
            and window_count(board, i, step, other(mark)) == 0))

## Solo arcade mode: f (drift) / g (anchor) place for X and the CPU
## answers for O at once. Only legal on X's turn in an unpaired game, so
## mixing hotseat x/z moves can never make the CPU play the wrong colour.
## The CPU takes an immediate win, refuses moves that hand X a line or a
## winning reply, settles for a draw only over losing, and otherwise
## maximises its window score while suppressing X's (twice as hard from
## move 10, so the endgame sharpens). It hoards its anchor unless the
## anchor clearly pays. Its move enters `moves` like any human move, so
## snapshots and replays are unchanged.
cpu_score : Model, U64 -> U64
cpu_score = |m, code| {
    next = place(m, code)
    if List.len(next.moves) == List.len(m.moves) {
        0
    } else if next.outcome == "O" {
        100000
    } else if next.outcome == "draw" {
        5000
    } else if next.outcome == "X" {
        1
    } else {
        replies = List.map_with_index(List.repeat(0, 50), |_v, c| c)
        x_wins = List.any(replies, |c| place(next, c).outcome == "X")
        own = score_side(next.board, "O")
        if x_wins {
            100 + own
        } else {
            # own/opp are at most 28 windows * 30 here (a four would have
            # ended the game above), so this never underflows U64.
            weight = if List.len(next.moves) >= 10 { 20 } else { 10 }
            anchor_cost = if code >= 25 { 200 } else { 0 }
            centre = if code % 25 == 12 { 25 } else { 0 }
            30000 + own * 20 - score_side(next.board, "X") * weight - anchor_cost + centre
        }
    }
}

cpu_code : Model -> U64
cpu_code = |m|
    List.fold(
        List.map_with_index(List.repeat(0, 50), |_v, c| c),
        { code: 0.U64, score: 0.U64 },
        |best, code| {
            score = cpu_score(m, code)
            if score > best.score { { code: code, score: score } } else { best }
        },
    ).code

## After a solo round the cursor jumps to the next empty water past the
## player's buoy, so repeated f presses keep playing instead of silently
## re-placing on an occupied cell.
first_empty_from : List(Str), U64 -> U64
first_empty_from = |board, start|
    List.fold(
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25],
        start,
        |acc, k|
            if acc != start or at(board, (start + k) % 25) != "." {
                acc
            } else {
                (start + k) % 25
            },
    )

solo_place : Model, U64 -> Model
solo_place = |m, code|
    if turn(m) != "X" {
        m
    } else {
        next = place(m, code)
        if List.len(next.moves) == List.len(m.moves) or next.outcome != "in_progress" {
            next
        } else {
            replied = place(next, cpu_code(next))
            if replied.outcome != "in_progress" {
                replied
            } else {
                { ..replied, cursor: first_empty_from(replied.board, code % 25) }
            }
        }
    }

## One command path for buttons, the auto text box and the terminal:
## case and spacing are ignored ("PLACE", " solo drift ", "Down" all
## work), words alias the keys, and a cell can be named directly --
## c3 drifts there, c3! anchors, fc3 / gc3 are the solo forms. A bare
## space places, like Enter. Unknown text is a harmless no-op.
canonical : Str -> Str
canonical = |ev|
    if ev == " " {
        "x"
    } else {
        bytes = List.map(
            List.keep_if(Str.to_utf8(ev), |b| b != 32 and b != 9 and b != 10 and b != 13),
            |b| if b >= 65 and b <= 90 { b + 32 } else { b },
        )
        match Str.from_utf8(bytes) {
            Ok(text) => text
            Err(_) => ev
        }
    }

alias : Str -> Str
alias = |cmd|
    if cmd == "up" or cmd == "north" or cmd == "arrowup" {
        "w"
    } else if cmd == "down" or cmd == "south" or cmd == "arrowdown" {
        "s"
    } else if cmd == "left" or cmd == "west" or cmd == "arrowleft" {
        "a"
    } else if cmd == "right" or cmd == "east" or cmd == "arrowright" {
        "d"
    } else if cmd == "place" or cmd == "drift" or cmd == "drop" or cmd == "enter" or cmd == "return" or cmd == "confirm" {
        "x"
    } else if cmd == "anchor" or cmd == "hold" {
        "z"
    } else if cmd == "solo" or cmd == "cpu" or cmd == "solodrift" or cmd == "solo-drift" {
        "f"
    } else if cmd == "soloanchor" or cmd == "solo-anchor" {
        "g"
    } else if cmd == "pair" or cmd == "join" or cmd == "seat" {
        "p"
    } else if cmd == "restart" or cmd == "rematch" or cmd == "newgame" or cmd == "new-game" or cmd == "again" {
        "reset"
    } else {
        cmd
    }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, i| match List.get(bytes, i) {
    Ok(b) => b
    Err(_) => 0
}

col_value : U8 -> U64
col_value = |b|
    if b == 97 {
        0
    } else if b == 98 {
        1
    } else if b == 99 {
        2
    } else if b == 100 {
        3
    } else if b == 101 {
        4
    } else {
        99
    }

row_value : U8 -> U64
row_value = |b|
    if b == 49 {
        0
    } else if b == 50 {
        1
    } else if b == 51 {
        2
    } else if b == 52 {
        3
    } else if b == 53 {
        4
    } else {
        99
    }

## Cell named at a byte offset (a1 top-left .. e5), or 99 for "cursor".
cell_at : List(U8), U64 -> U64
cell_at = |bytes, offset| {
    col = col_value(byte_at(bytes, offset))
    row = row_value(byte_at(bytes, offset + 1))
    if col == 99 or row == 99 { 99 } else { row * 5 + col }
}

command : Str -> { key: Str, cell: U64 }
command = |ev| {
    cmd = canonical(ev)
    bytes = Str.to_utf8(cmd)
    first = byte_at(bytes, 0)
    if List.len(bytes) == 2 and cell_at(bytes, 0) != 99 {
        { key: "x", cell: cell_at(bytes, 0) }
    } else if List.len(bytes) == 3 and byte_at(bytes, 2) == 33 and cell_at(bytes, 0) != 99 {
        { key: "z", cell: cell_at(bytes, 0) }
    } else if List.len(bytes) == 3 and (first == 102 or first == 103) and cell_at(bytes, 1) != 99 {
        { key: if first == 102 { "f" } else { "g" }, cell: cell_at(bytes, 1) }
    } else {
        { key: alias(cmd), cell: 99 }
    }
}

## Local hotseat is the default. A pair is an explicit agreement before
## the first move. The world supplies the participant ID, never the key.
## Resetting a finished paired game is a rematch: the seats swap, so the
## player who had O opens as X next time. Resetting an empty paired
## lobby cancels the pairing; a live paired game still cannot be reset.
update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cmd = command(ev)
    key = cmd.key
    target = if cmd.cell == 99 { m.cursor } else { cmd.cell }
    empty = List.len(m.moves) == 0
    finished = m.outcome != "in_progress"
    owner = if turn(m) == "X" { m.first } else { m.second }
    paired = m.first != 0
    if pid == 0 {
        m
    } else if key == "p" and empty {
        if !paired {
            { ..m, first: pid }
        } else if m.first != pid and m.second == 0 {
            { ..m, second: pid }
        } else {
            m
        }
    } else if key == "reset" {
        if !paired {
            init(0)
        } else if finished and (pid == m.first or pid == m.second) {
            { ..init(0), first: m.second, second: m.first }
        } else if empty and (pid == m.first or pid == m.second) {
            init(0)
        } else {
            m
        }
    } else if finished or (paired and (m.second == 0 or pid != owner)) {
        m
    } else if key == "x" {
        place(m, target)
    } else if key == "z" {
        place(m, target + 25)
    } else if key == "f" and !paired {
        solo_place(m, target)
    } else if key == "g" and !paired {
        solo_place(m, target + 25)
    } else if key == "a" and m.cursor % 5 > 0 {
        { ..m, cursor: m.cursor - 1 }
    } else if key == "d" and m.cursor % 5 < 4 {
        { ..m, cursor: m.cursor + 1 }
    } else if key == "w" and m.cursor >= 5 {
        { ..m, cursor: m.cursor - 5 }
    } else if key == "s" and m.cursor < 20 {
        { ..m, cursor: m.cursor + 5 }
    } else {
        m
    }
}

summary : Model -> Str
summary = |m| {
    sx = score_side(m.board, "X").to_str()
    so = score_side(m.board, "O").to_str()
    if m.outcome == "in_progress" {
        "${turn(m)} to move"
    } else if m.outcome == "draw" {
        "Draw, ${sx}-${so} on points"
    } else {
        "${m.outcome} wins, ${sx}-${so} on points"
    }
}

cell_name : U64 -> Str
cell_name = |i| {
    col = match List.get(["a", "b", "c", "d", "e"], i % 5) {
        Ok(text) => text
        Err(_) => "?"
    }
    row = (i / 5 + 1).to_str()
    "${col}${row}"
}

## What just happened, derived from the move list (no stored notice, so
## old snapshots render the same feedback).
last_text : Model -> Str
last_text = |m| {
    count = List.len(m.moves)
    if count == 0 {
        "Last: none yet - X opens."
    } else {
        match List.get(m.moves, count - 1) {
            Err(_) => "Last: none yet."
            Ok(code) => {
                mark = if (count - 1) % 2 == 0 { "X" } else { "O" }
                kind = if code >= 25 { "anchored" } else { "drifted" }
                cell = cell_name(code % 25)
                "Last: ${mark} ${kind} at ${cell}."
            }
        }
    }
}

## Why the obvious press would do nothing, or what to watch for. Every
## silent no-op in update has a visible reason here before it is pressed.
hint_text : Model -> Str
hint_text = |m| {
    side = turn(m)
    rival = other(side)
    cursor_mark = at(m.board, m.cursor)
    cursor_cell = cell_name(m.cursor)
    anchor_ready = if side == "X" { m.anchor_x } else { m.anchor_o }
    if m.outcome != "in_progress" {
        "Game over - send reset or rematch to play again."
    } else if m.first != 0 and m.second == 0 {
        "Waiting for O: a second player sends p (pair) to take the seat."
    } else if threat(m.board, side) {
        "${side} threatens four - finish it, but mind the drift!"
    } else if threat(m.board, rival) {
        "${rival} threatens four - block it or break the line!"
    } else if cursor_mark != "." {
        "Cursor is on ${cursor_mark} at ${cursor_cell} - move to empty water first."
    } else if !anchor_ready {
        "${side} anchor is spent: x drifts, z will not place."
    } else if m.first == 0 and side == "X" {
        "x/z for hotseat, or f/g to place and let the CPU answer as O."
    } else if m.first == 0 {
        "O to move hotseat with x/z; f/g work again on X's turn."
    } else {
        "${side} to place: x drifts the row, z spends the anchor."
    }
}

view : Model -> Str
view = |m| {
    grid = List.fold([0, 1, 2, 3, 4], "", |acc, row| {
        arrow = if east(m, row) { ">>" } else { "<<" }
        line = List.fold([0, 1, 2, 3, 4], "", |text, col| {
            i = 5 * row + col
            mark = at(m.board, i)
            if m.cursor == i { "${text}[${mark}]" } else { "${text} ${mark} " }
        })
        "${acc}\n  ${arrow} ${line} ${arrow}"
    })
    ax = if m.anchor_x { "1" } else { "0" }
    ao = if m.anchor_o { "1" } else { "0" }
    mode = if m.first == 0 {
        if List.len(m.moves) == 0 { "Hotseat / p pair before play" } else { "Hotseat" }
    } else if m.second == 0 {
        "Waiting for O to press p"
    } else {
        "Paired"
    }
    played = List.len(m.moves).to_str()
    empties = (25 - List.len(m.moves)).to_str()
    tide_in = (2 - List.len(m.moves) % 2).to_str()
    sx = score_side(m.board, "X").to_str()
    so = score_side(m.board, "O").to_str()
    last = last_text(m)
    hint = hint_text(m)
    "TIDE LINES   ${summary(m)}\n${mode} - move ${played}/25, ${empties} empty, tide reverses in ${tide_in}\nFour in a line AFTER the drift wins; both colours at once is a draw${grid}\nAnchors  X:${ax}  O:${ao}   Score  X:${sx}  O:${so} (open windows: two=8, three=30, four=100)\n${last} ${hint}\nButtons: [w] [a] [s] [d] [x] [z] [f] [g] [p] [reset]\nWASD/arrows move - x place/drift - z anchor - f/g solo vs CPU - p pair - reset/rematch\nText: up/down/left/right, place, anchor, solo, pair, restart - or name a cell: c3 drift, c3! anchor, fc3 solo, gc3 solo-anchor"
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
    { key: "score_x", value: RocJson.Number(score_side(m.board, "X").to_str()) },
    { key: "score_o", value: RocJson.Number(score_side(m.board, "O").to_str()) },
    { key: "anchor_x", value: RocJson.Number(if m.anchor_x { "1" } else { "0" }) },
    { key: "anchor_o", value: RocJson.Number(if m.anchor_o { "1" } else { "0" }) },
    { key: "cursor", value: RocJson.String(cell_name(m.cursor)) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("tide-lines") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
        { key: "outcome", value: RocJson.String(m.outcome) },
        { key: "summary", value: RocJson.String(summary(m)) },
    ]) },
]))

## Save the legal moves, not the derived board, anchors or outcome. Store
## seat IDs as strings to preserve all 64 bits in JavaScript hosts.
snapshot : Model -> Str
snapshot = |m| encode(RocJson.Object([
    { key: "v", value: RocJson.Number("1") },
    { key: "first", value: RocJson.String(m.first.to_str()) },
    { key: "second", value: RocJson.String(m.second.to_str()) },
    { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
    { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
]))

number : RocJson -> U64
number = |value| match RocJson.as_string(value) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

restore : Str -> Model
restore = |s|
    if List.len(Str.to_utf8(s)) > 320 {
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
                    seats_ok = if a == 0 { b == 0 } else { a != b and (b != 0 or List.len(items) == 0) }
                    if c >= 25 or !seats_ok or List.len(items) > 25 {
                        init(0)
                    } else {
                        replay = List.fold(List.map(items, number), init(0), place)
                        candidate = { ..replay, cursor: c, first: a, second: b }
                        if snapshot(candidate) == s { candidate } else { init(0) }
                    }
                }
            }
        }
    }

# Oracles: a hand-played horizontal finish, direction reversal every two
# turns, and the invariant that drift permutes a row without losing buoys.
run_keys : List(Str) -> Model
run_keys = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

victory = run_keys(["x", "s", "x", "w", "d", "d", "x", "s", "x", "w", "x", "s", "x", "w", "d", "d", "x"])

expect victory.outcome == "X" and List.len(victory.moves) == 7
expect Str.contains(records(victory), "\"board\":\"XXXX.")
expect update(victory, 1, "x") == victory and update(victory, 1, "reset") == init(0)
expect restore(snapshot(victory)) == victory
expect {
    pair = run_keys(["x", "s", "x"])
    at(pair.board, 1) == "X" and at(pair.board, 9) == "O" and !east(pair, 0)
}
expect List.all([0, 1, 2, 3, 4], |row| drift(drift(victory.board, row, Bool.True), row, Bool.False) == victory.board)
expect {
    used = run_keys(["z", "s", "x", "d"])
    !used.anchor_x and used.anchor_o and update(used, 1, "z") == used and restore(snapshot(used)) == used
}

# Oracle: only the current seat can place, steer or complete a live match.
expect {
    lobby = update(init(0), 17, "p")
    paired = update(lobby, 19, "p")
    moved = update(paired, 17, "x")
    update(lobby, 17, "x") == lobby
    and update(lobby, 17, "p") == lobby
    and update(paired, 19, "d") == paired
    and update(moved, 17, "x") == moved
    and update(moved, 17, "reset") == moved
    and update(moved, 23, "x") == moved
    and update(moved, 0, "x") == moved
    and restore(snapshot(moved)) == moved
    and List.len(update(moved, 19, "x").moves) == 2
}

# Oracle: only canonical legal transcripts are checkpoints.
expect restore("garbage") == init(0)
expect restore(snapshot({ ..victory, cursor: 25 })) == init(0)
expect restore(snapshot({ ..victory, moves: [25, 0] })) == init(0)
expect restore(snapshot({ ..victory, moves: [0, 1, 2, 3, 4, 5, 6], first: 3, second: 3 })) == init(0)

# Solo CPU oracles: f answers with an O move, the CPU takes an immediate
# win, and a solo game replays canonically.
solo_tide : Model
solo_tide = run_keys(["f", "s", "f"])
expect List.len(solo_tide.moves) == 4 and restore(snapshot(solo_tide)) == solo_tide
expect {
    o_threat = { ..init(0), board: List.concat(["O", "O", "O", ".", "."], List.repeat(".", 20)), moves: [0] }
    place(o_threat, cpu_code(o_threat)).outcome == "O"
}
expect Str.contains(view(init(0)), "solo vs CPU")

# Solo games played to completion through the text path: the gc3 line
# beats the CPU, the fc4 line loses to it, and mashing f alone (cursor
# auto-advances to empty water) also reaches a result instead of
# stalling on an occupied cell.
solo_win = run_keys(["gc3", "fc2", "fe2", "fb4", "fa5", "fc4", "fe5"])
expect solo_win.outcome == "X" and List.len(solo_win.moves) == 13 and restore(snapshot(solo_win)) == solo_win
expect update(solo_win, 1, "f") == solo_win and update(solo_win, 1, "rematch") == init(0)
solo_lose = run_keys(["fc4", "fe5", "gc4", "fe1"])
expect solo_lose.outcome == "O" and List.len(solo_lose.moves) == 8 and restore(snapshot(solo_lose)) == solo_lose
expect {
    mashed = run_keys(["f", "f", "f", "f", "f"])
    mashed.outcome == "O" and List.len(mashed.moves) == 10 and update(mashed, 1, "reset") == init(0)
}

# The CPU blocks an immediate X four instead of chasing its own score,
# and f/g on O's turn are no-ops rather than the CPU playing X.
expect {
    threat_board = { ..init(0), board: List.concat(["X", "X", "X", ".", "."], List.repeat(".", 20)), moves: [0] }
    blocked = place(threat_board, cpu_code(threat_board))
    cpu_code(threat_board) == 28
    and !List.any(List.map_with_index(List.repeat(0, 50), |_v, c| c), |c| place(blocked, c).outcome == "X")
    and Str.contains(view(threat_board), "X threatens four")
}
expect {
    o_turn = run_keys(["x"])
    update(o_turn, 1, "f") == o_turn and update(o_turn, 1, "g") == o_turn
}

# Text commands share the button path: case, spacing, words, arrows and
# named cells all land on the same transitions as the single keys.
expect run_keys(["Down", "Right", " PLACE "]) == run_keys(["s", "d", "x"])
expect run_keys(["S", "arrowright", "enter"]) == run_keys(["s", "d", "x"])
expect run_keys(["c3"]).moves == [12] and run_keys(["C3!"]).moves == [37]
expect {
    anchored = run_keys(["c3!", "c3"])
    List.len(anchored.moves) == 1 and !anchored.anchor_x and anchored.anchor_o
}
expect run_keys(["solo"]) == run_keys(["f"]) and run_keys(["pair"]) == run_keys(["p"])

# Scoreboard, tide countdown, button row and no-op feedback are visible.
expect score_side(run_keys(["x"]).board, "X") == 4 and score_side(init(0).board, "O") == 0
expect Str.contains(view(init(0)), "Buttons: [w] [a] [s] [d] [x] [z] [f] [g] [p] [reset]")
expect Str.contains(view(init(0)), "Score  X:0  O:0") and Str.contains(view(init(0)), "tide reverses in 2")
expect Str.contains(view(run_keys(["z"])), "Cursor is on X at a1")
expect Str.contains(view({ ..init(0), anchor_x: Bool.False }), "X anchor is spent")
expect Str.contains(view(solo_lose), "O wins") and Str.contains(view(solo_lose), "reset or rematch")
expect Str.contains(records(solo_win), "\"score_x\":") and Str.contains(records(solo_win), "\"cursor\":")

# A finished paired game rematches with seats swapped; a stranger cannot
# reset it, and an empty paired lobby can still be cancelled by a seat.
expect {
    finished_pair = { ..victory, first: 17, second: 19 }
    lobby = update(update(init(0), 17, "p"), 19, "p")
    update(finished_pair, 19, "reset") == { ..init(0), first: 19, second: 17 }
    and update(finished_pair, 23, "reset") == finished_pair
    and update(lobby, 17, "reset") == init(0)
}

# A full board with no four either way is a draw.
expect {
    full = List.map(Str.to_utf8("XOOXXOXXOOOOOXOOOXXXXXOXX"), |b| if b == 88 { "X" } else { "O" })
    List.len(full) == 25 and result(full, 25) == "draw"
}
