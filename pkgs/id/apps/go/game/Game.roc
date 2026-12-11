import lib.RocJson

# A two-player game of Go on a 9x9 board, scored by area with a komi of 7.
#
# State is an 81-character board string (nine rows of nine, top row
# first), the board before the last move (for the ko rule), whose turn it
# is, how many passes in a row have just been played, the move count and
# the winner. X (black) moves first. Players send a point as two digits,
# row then column ("44" is the centre), click it on the rendered board,
# send "pass", or send "reset". A stone that leaves an opponent group
# without liberties captures it; a move that leaves its own group without
# liberties, or that recreates the board from before the opponent's last
# move (ko), is ignored. Two passes in a row end the game: each side scores
# its stones plus the empty regions only it surrounds, and O adds 7.

Model : {
    board : Str,
    previous : Str,
    turn : Str,
    passes : U64,
    plays : U64,
    winner : Str,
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

empty_board : Str
empty_board = "---------------------------------------------------------------------------------"

komi : U64
komi = 7

init : U64 -> Model
init = |_seed| { board: empty_board, previous: empty_board, turn: "X", passes: 0, plays: 0, winner: "" }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(0)
    } else if model.winner != "" {
        model
    } else if trimmed == "pass" or trimmed == "PASS" {
        passes = model.passes + 1
        plays = model.plays + 1
        if passes >= 2 {
            { board: model.board, previous: model.board, turn: "-", passes: passes, plays: plays, winner: final_winner(Str.to_utf8(model.board)) }
        } else {
            { board: model.board, previous: model.board, turn: other(model.turn), passes: passes, plays: plays, winner: "" }
        }
    } else {
        index = move_of(trimmed)
        placed = place(Str.to_utf8(model.board), Str.to_utf8(model.previous), index, mark_of(model.turn))
        if List.len(placed) == 0 {
            model
        } else {
            next_board = bytes_to_str(placed, empty_board)
            { board: next_board, previous: model.board, turn: other(model.turn), passes: 0, plays: model.plays + 1, winner: "" }
        }
    }
}

## The board as nine rows of nine points, top row first, then the status
## line. Row r of the view is board row r and column c is board column c,
## so a pointer click at surface cell (c, r) names that point.
view : Model -> Str
view = |model| {
    cells = Str.to_utf8(model.board)
    state = if model.winner != "" {
        totals = score(cells)
        result = if model.winner == "draw" "draw" else "winner=${model.winner}"
        "score X=${totals.x.to_str()} O=${totals.o.to_str()} ${result}"
    } else {
        "passes=${model.passes.to_str()} next=${model.turn}"
    }
    "${rows_text(cells)}plays=${model.plays.to_str()} ${state}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

result_outcome : Model -> Str
result_outcome = |model| if model.winner != "" model.winner else "in_progress"

result_summary : Model -> Str
result_summary = |model| {
    totals = score(Str.to_utf8(model.board))
    points = "${totals.x.to_str()}-${totals.o.to_str()}"
    if model.winner == "draw" {
        "Draw at ${points} after ${model.plays.to_str()} moves"
    } else if model.winner != "" {
        "${model.winner} wins ${points} after ${model.plays.to_str()} moves"
    } else {
        "In progress (${model.plays.to_str()} moves)"
    }
}

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "board", value: RocJson.String(model.board) },
        { key: "turn", value: RocJson.String(model.turn) },
        { key: "passes", value: RocJson.Number(model.passes.to_str()) },
        { key: "plays", value: RocJson.Number(model.plays.to_str()) },
        { key: "winner", value: RocJson.String(model.winner) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("go") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## A snapshot is the side to move ("X", "O", or "-" once the game is
## over), the passes in a row as one digit, the board, the board before the
## last move, then the move count. The winner follows from the board.
snapshot : Model -> Str
snapshot = |model| "${model.turn}${model.passes.to_str()}${model.board}${model.previous}${model.plays.to_str()}"

## A snapshot is only taken back if play could leave it: two boards of 81
## known points, every stone's group with a liberty, and a side to move
## with no more than one pass behind it, or "-" after two passes. Anything
## else restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    turn = byte_str(bytes, 0)
    passes = byte_str(bytes, 1)
    points = indices(Str.to_utf8(empty_board))
    cells = List.map(points, |i| cell_at(bytes, 2 + i))
    before = List.map(points, |i| cell_at(bytes, 83 + i))
    plays_text = bytes_to_str(List.drop_first(bytes, 164), "")
    plays_ok = match U64.from_str(plays_text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    known = List.len(bytes) > 164 and List.all(List.concat(cells, before), |c| c == empty_cell or c == x_mark or c == o_mark)
    breathing = List.all(indices(cells), |i| cell_at(cells, i) == empty_cell or has_liberty(cells, group_of(cells, i)))
    turn_ok = if turn == "X" or turn == "O" {
        passes == "0" or passes == "1"
    } else {
        turn == "-" and passes == "2"
    }
    if !known or !breathing or !turn_ok or !plays_ok {
        init(0)
    } else {
        board = bytes_to_str(cells, empty_board)
        previous = bytes_to_str(before, empty_board)
        plays = match U64.from_str(plays_text) {
            Ok(n) => n
            Err(_) => 0
        }
        pass_count = if passes == "2" {
            2
        } else if passes == "1" {
            1
        } else {
            0
        }
        winner = if turn == "-" final_winner(cells) else ""
        { board: board, previous: previous, turn: turn, passes: pass_count, plays: plays, winner: winner }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "go attempted to encode an invalid or oversized JSON value"
}

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    bytes_to_str(trimmed, "")
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

bool_field : RocJson, Str -> Bool
bool_field = |value, key|
    match RocJson.as_bool(field(value, key)) {
        Ok(b) => b
        Err(_) => Bool.False
    }

## A non-negative integer field; 255 when absent or not a U64.
u64_field : RocJson, Str -> U64
u64_field = |value, key|
    match RocJson.as_number(field(value, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => 255
            }

        Err(_) => 255
    }

empty_cell : U8
empty_cell = 45 # '-'

x_mark : U8
x_mark = 88 # 'X'

o_mark : U8
o_mark = 79 # 'O'

mark_of : Str -> U8
mark_of = |turn| if turn == "O" o_mark else x_mark

other : Str -> Str
other = |turn| if turn == "X" "O" else "X"

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => bytes_to_str([b], "")
        Err(_) => ""
    }

cell_at : List(U8), U64 -> U8
cell_at = |cells, index|
    match List.get(cells, index) {
        Ok(byte) => byte
        Err(_) => empty_cell
    }

count : List(U8), U8 -> U64
count = |cells, mark| List.len(List.keep_if(cells, |c| c == mark))

indices : List(U8) -> List(U64)
indices = |cells| List.map_with_index(cells, |_cell, index| index)

member : List(U64), U64 -> Bool
member = |list, x| !List.all(list, |y| y != x)

## The points next to `index`: up, down, left and right, inside the board.
neighbours : U64 -> List(U64)
neighbours = |index| {
    row = index / 9
    col = index % 9
    up = if row > 0 [index - 9] else []
    down = if row < 8 [index + 9] else []
    left = if col > 0 [index - 1] else []
    right = if col < 8 [index + 1] else []
    List.concat(List.concat(up, down), List.concat(left, right))
}

## Every point connected to `start` through points of the same colour,
## `start` included. Works for empty regions as well as stones.
group_of : List(U8), U64 -> List(U64)
group_of = |cells, start| explore(cells, cell_at(cells, start), [start], [start])

explore : List(U8), U8, List(U64), List(U64) -> List(U64)
explore = |cells, colour, stack, seen|
    match List.last(stack) {
        Err(_) => seen
        Ok(point) => {
            fresh = List.keep_if(neighbours(point), |n| cell_at(cells, n) == colour and !member(seen, n))
            explore(cells, colour, List.concat(List.drop_last(stack, 1), fresh), List.concat(seen, fresh))
        }
    }

touches : List(U8), List(U64), U8 -> Bool
touches = |cells, points, colour| !List.all(points, |p| List.all(neighbours(p), |n| cell_at(cells, n) != colour))

has_liberty : List(U8), List(U64) -> Bool
has_liberty = |cells, points| touches(cells, points, empty_cell)

set_points : List(U8), List(U64), U8 -> List(U8)
set_points = |cells, points, mark|
    List.fold(
        points,
        cells,
        |acc, index| match List.set(acc, index, mark) {
            Ok(updated) => updated
            Err(_) => acc
        },
    )

## The board after `mark` plays `index`, with any opponent groups it leaves
## without liberties taken off; empty when the move is illegal (an occupied
## or off-board point, suicide, or a ko recapture that recreates `before`).
place : List(U8), List(U8), U64, U8 -> List(U8)
place = |cells, before, index, mark|
    if index > 80 or cell_at(cells, index) != empty_cell {
        []
    } else {
        opponent = if mark == x_mark o_mark else x_mark
        stone = set_points(cells, [index], mark)
        captured = List.fold(
            neighbours(index),
            stone,
            |acc, n| {
                if cell_at(acc, n) == opponent {
                    chain = group_of(acc, n)
                    if has_liberty(acc, chain) acc else set_points(acc, chain, empty_cell)
                } else {
                    acc
                }
            },
        )
        if !has_liberty(captured, group_of(captured, index)) or captured == before {
            []
        } else {
            captured
        }
    }

## Area score: each side's stones plus the empty regions only its stones
## border; O adds the komi.
score : List(U8) -> { x : U64, o : U64 }
score = |cells| {
    regions = List.fold(
        indices(cells),
        { seen: [], x: 0, o: 0 },
        |acc, i| {
            if cell_at(cells, i) != empty_cell or member(acc.seen, i) {
                acc
            } else {
                region = group_of(cells, i)
                size = List.len(region)
                by_x = touches(cells, region, x_mark)
                by_o = touches(cells, region, o_mark)
                seen = List.concat(acc.seen, region)
                if by_x and !by_o {
                    { seen: seen, x: acc.x + size, o: acc.o }
                } else if by_o and !by_x {
                    { seen: seen, x: acc.x, o: acc.o + size }
                } else {
                    { seen: seen, x: acc.x, o: acc.o }
                }
            }
        },
    )
    { x: count(cells, x_mark) + regions.x, o: count(cells, o_mark) + regions.o + komi }
}

final_winner : List(U8) -> Str
final_winner = |cells| {
    totals = score(cells)
    if totals.x > totals.o {
        "X"
    } else if totals.o > totals.x {
        "O"
    } else {
        "draw"
    }
}

## A point as two digits "rc" (row then column, each 0-8) as a board
## index; 255 means "not a move".
parse_point : Str -> U64
parse_point = |ev| {
    bytes = Str.to_utf8(ev)
    if List.len(bytes) == 2 {
        row = digit_at(bytes, 0)
        col = digit_at(bytes, 1)
        if row <= 8 and col <= 8 row * 9 + col else 255
    } else {
        255
    }
}

digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(digit) => if digit >= 48 and digit <= 56 digit.to_u64() - 48 else 255
        Err(_) => 255
    }

## The point an input names: two digits "rc", or a pointer click on the
## board. 255 means "not a move".
move_of : Str -> U64
move_of = |ev| {
    point = parse_point(ev)
    if point <= 80 point else click_point(ev)
}

## A primary click on a board point plays it. `view` draws board row r as
## surface row r and column c as surface column c, so a click at (c, r)
## with c <= 8 and r <= 8 names point r * 9 + c. Only the click-classified
## primary `release` counts: the press before it, drags, long presses,
## other buttons, and clicks off the board are not moves.
click_point : Str -> U64
click_point = |ev| match RocJson.decode(ev) {
    Ok(doc) => {
        is_release = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release"
        is_click = is_release and string_field(doc, "button") == "primary" and bool_field(doc, "is_click")
        x = u64_field(doc, "x")
        y = u64_field(doc, "y")
        if is_click and y <= 8 and x <= 8 y * 9 + x else 255
    }
    Err(_) => 255
}

## Nine rows of nine points, each ending in a newline.
rows_text : List(U8) -> Str
rows_text = |cells| {
    bytes = List.fold(
        List.map_with_index(cells, |cell, index| { cell: cell, index: index }),
        [],
        |acc, entry| {
            with_cell = List.append(acc, entry.cell)
            if entry.index % 9 == 8 List.append(with_cell, 10) else with_cell
        },
    )
    bytes_to_str(bytes, "")
}

# --- expects ---------------------------------------------------------------

play : List(Str) -> Model
play = |moves| List.fold(moves, init(0), |m, mv| update(m, 1, mv))

expect List.len(Str.to_utf8(empty_board)) == 81
expect Str.contains(view(init(0)), "---------\n---------\nplays=0 passes=0 next=X")

# A stone that takes an opponent group's last liberty captures it.
expect {
    taken = play(["01", "00", "10"])
    taken.board == "-X-------X-----------------------------------------------------------------------" and taken.turn == "O" and taken.plays == 3
}

# Suicide is ignored: O cannot fill its own last liberty in the corner.
expect {
    boxed = play(["01", "88", "10"])
    update(boxed, 1, "00") == boxed
}

# Ko: X takes at 12; O may not retake at once, but may after playing
# elsewhere.
ko_fight : List(Str)
ko_fight = ["10", "02", "01", "22", "21", "13", "88", "11", "12"]

expect {
    taken = play(ko_fight)
    taken.board == "-XO------X-XO------XO-----------------------------------------------------------X" and update(taken, 1, "11") == taken
}
expect play(List.concat(ko_fight, ["77", "86", "11"])).board == "-XO------XO-O------XO-------------------------------------------------O-------X-X"

# Occupied points, off-board points and anything that is not a point are
# ignored.
expect update(play(["44"]), 1, "44") == play(["44"])
expect update(init(0), 1, "49") == init(0)
expect update(init(0), 1, "4") == init(0)
expect update(init(0), 1, "x") == init(0)
expect update(init(0), 1, "{not json") == init(0)

# Two passes in a row end the game, scored by area with komi.
expect {
    passed = play(["pass", "pass"])
    passed.winner == "O" and passed.turn == "-" and Str.contains(view(passed), "plays=2 score X=0 O=7 winner=O")
}
expect play(["pass", "44", "pass"]).winner == "" and play(["pass", "44", "pass"]).passes == 1

walls : Model
walls = play(List.concat(["04", "05", "14", "15", "24", "25", "34", "35", "44", "45", "54", "55", "64", "65", "74", "75", "84", "85"], ["pass", "pass"]))

expect walls.winner == "X" and walls.plays == 20 and walls.board == "----XO-------XO-------XO-------XO-------XO-------XO-------XO-------XO-------XO---"
expect Str.contains(view(walls), "\nplays=20 score X=45 O=43 winner=X")
expect update(walls, 1, "00") == walls
expect update(walls, 1, "reset") == init(0)
expect update(walls, 1, "  reset\n") == init(0)

opening : List(Str)
opening = ["45", "21", "57", "06", "11", "81", "15", "56", "08", "80", "35", "04", "17", "73", "71", "13", "43", "20", "52", "41", "03", "78", "58", "14", "27", "66", "67", "63", "05", "64"]

ending : List(Str)
ending = ["68", "46", "07", "31", "02", "74", "24", "40", "60", "26", "83", "23", "87", "48", "88", "33", "22", "37", "70", "25", "54", "72", "10", "61", "01", "76", "34", "65", "86", "82"]

long_game : Model
long_game = play(List.concat(opening, ending))

expect long_game.board == "-XXXOXOXXXX-OOX-X-OOXOXOOX--O-OXX-O-OO-X-XO-O--X-X-OXXXO-OOOOXXXXOOO-O-OOOOX--XXX" and long_game.turn == "X" and long_game.plays == 60

# Snapshots round-trip, and positions play could not leave restore a new
# game.
expect restore(snapshot(init(0))) == init(0)
expect restore(snapshot(play(ko_fight))) == play(ko_fight)
expect restore(snapshot(walls)) == walls
expect restore(snapshot(long_game)) == long_game
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("X0${empty_board}${empty_board}") == init(0)
expect restore("-0${empty_board}${empty_board}0") == init(0)
expect restore("X2${empty_board}${empty_board}0") == init(0)
expect restore("X0XO-------O-----------------------------------------------------------------------${empty_board}2") == init(0)

expect Str.contains(records(walls), "\"result_kind\":\"match\"")
expect Str.contains(records(walls), "\"summary\":\"X wins 45-43 after 20 moves\"")
expect Str.contains(records(play(["44"])), "\"outcome\":\"in_progress\"")

## Pointer clicks: a click release on a point plays it; the press before
## it, slow releases and clicks off the board leave the game alone.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":4}"
slow_release = "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":300,\"is_click\":false,\"pointer_id\":0,\"type\":\"pointer\",\"x\":4,\"y\":4}"

expect update(init(0), 1, click_release("5", "2")) == play(["25"])
expect update(init(0), 1, press_at) == init(0)
expect update(init(0), 1, slow_release) == init(0)
expect update(init(0), 1, click_release("4", "9")) == init(0)
expect update(init(0), 1, click_release("9", "4")) == init(0)

# Resume from a mid-game checkpoint and finish with a mix of keyboard and
# pointer moves: the result matches the game played straight through.
expect {
    checkpoint = play(opening)
    restored = restore(snapshot(checkpoint))
    finished = List.fold(
        List.append(List.drop_last(ending, 1), click_release("2", "8")),
        restored,
        |m, mv| update(m, 1, mv),
    )
    restored == checkpoint and finished == long_game and records(finished) == records(long_game)
}
