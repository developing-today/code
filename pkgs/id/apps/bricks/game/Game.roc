import lib.RocJson

# One player clears a wall of bricks with a ball and a paddle, on a 40 by
# 20 court. Four rows of ten bricks, each four columns wide, fill rows 2-5;
# the six-column paddle runs along row 19. On every host tick the ball
# moves one column and one row on the diagonal, bouncing off the side walls
# and the top. A brick the ball runs into breaks (10 points) and turns the
# ball back. The paddle sends the ball back up: off its two left columns to
# the left, off its two right columns to the right, and off its middle
# straight on. A ball that gets past the paddle costs one of three lives
# and is served again from the paddle's centre in a direction drawn from
# the seeded generator. Clearing every brick wins.
#
# Inputs: "a" and "d" move the paddle two columns, a pointer move (or a
# click) centres the paddle on the pointer's column, and "time.tick"
# events (or "tick") advance the ball. "reset" starts again.

Model : {
    seed : U64,
    rng : U64,
    paddle : U64,
    x : U64,
    y : U64,
    rightward : Bool,
    downward : Bool,
    lives : U64,
    score : U64,
    ticks : U64,
    bricks : List(Bool),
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

width : U64
width = 40

height : U64
height = 20

paddle_width : U64
paddle_width = 6

## The furthest right the paddle's left column can go.
paddle_max : U64
paddle_max = 34

paddle_row : U64
paddle_row = 19

brick_count : U64
brick_count = 40

## The tick count a snapshot can hold; the count stops there.
tick_cap : U64
tick_cap = 9999999999

full_wall : List(Bool)
full_wall = List.repeat(Bool.True, 40)

init : U64 -> Model
init = |seed| {
    start = if seed == 0 { 2685821657736338717 } else { seed }
    serve({ seed: seed, rng: start, paddle: 17, x: 0, y: 0, rightward: Bool.True, downward: Bool.False, lives: 3, score: 0, ticks: 0, bricks: full_wall })
}

## Put the ball just above the paddle's centre, heading up, left or right
## as the generator says.
serve : Model -> Model
serve = |model| {
    next = xorshift(model.rng)
    { ..model, rng: next, x: model.paddle + 3, y: paddle_row - 1, downward: Bool.False, rightward: next % 2 == 1 }
}

bricks_left : Model -> U64
bricks_left = |model| List.len(List.keep_if(model.bricks, |b| b))

cleared : Model -> Bool
cleared = |model| bricks_left(model) == 0

over : Model -> Bool
over = |model| model.lives == 0 or cleared(model)

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(model.seed)
    } else if over(model) {
        model
    } else {
        match RocJson.decode(trimmed) {
            Ok(doc) =>
                if string_field(doc, "cap") == "time.tick" {
                    tick(model)
                } else {
                    pointer(model, doc)
                }

            Err(_) =>
                if trimmed == "tick" {
                    tick(model)
                } else if trimmed == "a" {
                    left = if model.paddle < 2 { 0 } else { model.paddle - 2 }
                    { ..model, paddle: left }
                } else if trimmed == "d" {
                    right = if model.paddle + 2 > paddle_max { paddle_max } else { model.paddle + 2 }
                    { ..model, paddle: right }
                } else {
                    model
                }
        }
    }
}

## A pointer move, or a click-classified primary release, centres the
## paddle on the pointer's column.
pointer : Model, RocJson -> Model
pointer = |model, doc| {
    is_pointer = string_field(doc, "type") == "pointer"
    event = string_field(doc, "event")
    is_click = event == "release" and string_field(doc, "button") == "primary" and bool_field(doc, "is_click")
    if is_pointer and (event == "move" or is_click) {
        column = u64_field(doc, "x")
        left = if column < 3 { 0 } else { column - 3 }
        clamped = if left > paddle_max { paddle_max } else { left }
        { ..model, paddle: clamped }
    } else {
        model
    }
}

## The brick at a court cell, if that cell is in the wall.
brick_at : U64, U64 -> Try(U64, {})
brick_at = |column, row|
    if row >= 2 and row <= 5 and column < width {
        Ok((row - 2) * 10 + column / 4)
    } else {
        Err({})
    }

standing : Model, U64, U64 -> Bool
standing = |model, column, row|
    match brick_at(column, row) {
        Ok(i) =>
            match List.get(model.bricks, i) {
                Ok(b) => b
                Err(_) => Bool.False
            }

        Err(_) => Bool.False
    }

## Move the ball one step: off the walls, through a brick, off the paddle,
## or past it.
tick : Model -> Model
tick = |model| {
    ticks = if model.ticks >= tick_cap { tick_cap } else { model.ticks + 1 }
    right = if model.rightward { model.x != width - 1 } else { model.x == 0 }
    nx = if right { model.x + 1 } else { model.x - 1 }
    down = if model.downward { Bool.True } else { model.y == 0 }
    ny = if down { model.y + 1 } else { model.y - 1 }
    moved = { ..model, ticks: ticks, rightward: right, downward: down }
    if standing(model, nx, ny) {
        broken = match brick_at(nx, ny) {
            Ok(i) => List.map_with_index(model.bricks, |b, j| if j == i { Bool.False } else { b })
            Err(_) => model.bricks
        }
        { ..moved, x: nx, bricks: broken, score: model.score + 10, downward: !down }
    } else if ny == paddle_row and nx >= model.paddle and nx < model.paddle + paddle_width {
        offset = nx - model.paddle
        heading = if offset <= 1 { Bool.False } else if offset >= 4 { Bool.True } else { right }
        { ..moved, x: nx, downward: Bool.False, rightward: heading }
    } else if ny > paddle_row {
        lost = { ..moved, lives: model.lives - 1 }
        if lost.lives == 0 {
            { ..lost, x: nx, y: ny }
        } else {
            serve(lost)
        }
    } else {
        { ..moved, x: nx, y: ny }
    }
}

## The score line, the court (bricks [==], paddle ------, ball o), then the
## controls and the tick count.
view : Model -> Str
view = |model| {
    result = if cleared(model) {
        " result=cleared"
    } else if model.lives == 0 {
        " result=lost"
    } else {
        ""
    }
    head = "score ${model.score.to_str()} lives ${model.lives.to_str()}${result}"
    finished = over(model)
    court = List.fold(
        rows,
        "",
        |text, r| {
            line = List.fold(
                columns,
                "",
                |acc, c| {
                    ch = if c == model.x and r == model.y and !finished {
                        "o"
                    } else if standing(model, c, r) {
                        if c % 4 == 0 {
                            "["
                        } else if c % 4 == 3 {
                            "]"
                        } else {
                            "="
                        }
                    } else if r == paddle_row and c >= model.paddle and c < model.paddle + paddle_width {
                        "-"
                    } else {
                        " "
                    }
                    "${acc}${ch}"
                },
            )
            "${text}\n${line}"
        },
    )
    "${head}${court}\nA/D or point to move, T=${model.ticks.to_str()}"
}

columns : List(U64)
columns = List.map_with_index(List.repeat("", 40), |_z, i| i)

rows : List(U64)
rows = List.map_with_index(List.repeat("", 20), |_z, i| i)

## The ball moves on the host's tick clock.
wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    outcome = if over(model) { "finished" } else { "in_progress" }
    summary = if cleared(model) {
        "Cleared all 40 bricks with ${model.lives.to_str()} lives left"
    } else if model.lives == 0 {
        "Out of lives with ${model.score.to_str()} points"
    } else {
        "In progress (${model.score.to_str()} points, ${model.lives.to_str()} lives)"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "lives", value: RocJson.Number(model.lives.to_str()) },
            { key: "bricks_left", value: RocJson.Number(bricks_left(model).to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("bricks") },
                    { key: "result_kind", value: RocJson.String("score") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "score", value: RocJson.Number(model.score.to_str()) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the paddle's left column, the ball's column
## and row as two digits each, its directions (1 for right and down), the
## lives, the score as three digits, the ticks as ten, the forty bricks (1
## standing, 0 broken), then the generator state and the seed as twenty
## digits each.
snapshot : Model -> Str
snapshot = |model| {
    right = if model.rightward { "1" } else { "0" }
    down = if model.downward { "1" } else { "0" }
    wall = List.fold(model.bricks, "", |acc, b| if b { "${acc}1" } else { "${acc}0" })
    "${pad(model.paddle, 2)}${pad(model.x, 2)}${pad(model.y, 2)}${right}${down}${model.lives.to_str()}${pad(model.score, 3)}${pad(model.ticks, 10)}${wall}${pad(model.rng, 20)}${pad(model.seed, 20)}"
}

## A snapshot is only taken back if play could leave it: the paddle and
## ball on the court (the ball only past the paddle once the last life is gone),
## a score of 10 for every broken brick, and lives left while bricks stand.
## Anything else restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    paddle = number_at(bytes, 0, 2)
    x = number_at(bytes, 2, 2)
    y = number_at(bytes, 4, 2)
    right = digit_at(bytes, 6)
    down = digit_at(bytes, 7)
    lives = digit_at(bytes, 8)
    score = number_at(bytes, 9, 3)
    ticks = number_at(bytes, 12, 10)
    wall_digits = List.map(brick_offsets, |i| digit_at(bytes, 22 + i))
    rng = number_at(bytes, 62, 20)
    seed = number_at(bytes, 82, 20)
    standing_count = List.len(List.keep_if(wall_digits, |d| d == 1))
    wall_ok = List.all(wall_digits, |d| d <= 1)
    score_ok = score == (brick_count - standing_count) * 10
    playing = lives >= 1 and standing_count >= 1
    lowest_row = if playing { paddle_row } else { height }
    ball_ok = x < width and y <= lowest_row
    shape_ok = List.len(bytes) == 102 and paddle <= paddle_max and right <= 1 and down <= 1 and lives <= 3 and rng != 0
    if !shape_ok or !wall_ok or !score_ok or !ball_ok {
        init(0)
    } else {
        { seed: seed, rng: rng, paddle: paddle, x: x, y: y, rightward: right == 1, downward: down == 1, lives: lives, score: score, ticks: ticks, bricks: List.map(wall_digits, |d| d == 1) }
    }
}

brick_offsets : List(U64)
brick_offsets = List.map_with_index(List.repeat("", 40), |_z, i| i)

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "bricks attempted to encode an invalid or oversized JSON value"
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

field = |value, name|
    match RocJson.get(value, name) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |value, name|
    match RocJson.as_string(field(value, name)) {
        Ok(text) => text
        Err(_) => ""
    }

bool_field : RocJson, Str -> Bool
bool_field = |value, name|
    match RocJson.as_bool(field(value, name)) {
        Ok(b) => b
        Err(_) => Bool.False
    }

## A non-negative integer field; 255 when absent or not a U64.
u64_field : RocJson, Str -> U64
u64_field = |value, name|
    match RocJson.as_number(field(value, name)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => 255
            }

        Err(_) => 255
    }

xorshift : U64 -> U64
xorshift = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 d.to_u64() - 48 else 99
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## The `count`-digit number at `start`; 0 when any of it is not a digit.
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, count| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - count), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| acc * 10 + d)
    } else {
        0
    }
}

## `n` in decimal, padded with zeros to `count` digits.
pad : U64, U64 -> Str
pad = |n, count| {
    text = n.to_str()
    short = count - List.len(Str.to_utf8(text))
    zeros = bytes_to_str(List.drop_last(twenty_zeros, 20 - short), "")
    "${zeros}${text}"
}

# --- expects ---------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

tick_ev = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"

move_to : U64 -> Str
move_to = |column| "{\"environment\":\"android\",\"event\":\"move\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":${column.to_str()},\"y\":19}"

expect snapshot(init(2)) == "172018003000000000000011111111111111111111111111111111111111110000000000216453952200000000000000000002"
expect view(init(2)) == "score 0 lives 3\n                                        \n                                        \n[==][==][==][==][==][==][==][==][==][==]\n[==][==][==][==][==][==][==][==][==][==]\n[==][==][==][==][==][==][==][==][==][==]\n[==][==][==][==][==][==][==][==][==][==]\n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                    o                   \n                 ------                 \nA/D or point to move, T=0"

# The paddle moves two columns per key and stops at the walls; a pointer
# centres it on the pointer's column.
expect run(2, ["a"]).paddle == 15 and run(2, ["d"]).paddle == 19
expect run(2, List.repeat("a", 10)).paddle == 0 and run(2, List.repeat("d", 10)).paddle == 34
expect update(init(2), 1, move_to(5)).paddle == 2 and update(init(2), 1, move_to(1)).paddle == 0 and update(init(2), 1, move_to(39)).paddle == 34
expect run(2, ["x"]) == init(2)

# A host tick and the manual fallback advance the same step.
expect run(2, ["tick"]) == run(2, [tick_ev])
expect snapshot(run(2, List.repeat("tick", 10))) == "171008003000000000001011111111111111111111111111111111111111110000000000216453952200000000000000000002"
expect snapshot(run(2, List.repeat("tick", 50))) == "173516012020000000005011111111111111111111111111111110111111010230598599766757593900000000000000000002"

# Leaving the paddle where it is loses all three balls.
lost : Model
lost = run(3, List.repeat("tick", 83))

expect lost.lives == 0 and lost.score == 30 and snapshot(lost) == "172920010030000000008311111111111111111111111111110110111111011247583019205501292300000000000000000003"
expect Str.contains(records(lost), "\"summary\":\"Out of lives with 30 points\"")
expect update(lost, 0, tick_ev) == lost and update(lost, 1, "reset") == init(3)

# Keeping the paddle under the ball clears the wall.
track : Model -> Model
track = |model| update(update(model, 1, move_to(model.x)), 0, tick_ev)

autoplay : U64, U64 -> Model
autoplay = |seed, steps| List.fold(List.repeat("", steps), init(seed), |m, _z| track(m))

won : Model
won = autoplay(2, 823)

expect won.score == 400 and won.lives == 3 and bricks_left(won) == 0 and snapshot(won) == "192305113400000000082300000000000000000000000000000000000000000000000000216453952200000000000000000002"
expect view(won) == "score 400 lives 3 result=cleared\n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                   ------               \nA/D or point to move, T=823"
expect Str.contains(records(won), "\"summary\":\"Cleared all 40 bricks with 3 lives left\"")
expect Str.contains(records(init(2)), "\"outcome\":\"in_progress\"")
expect update(won, 1, move_to(3)) == won

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(2))) == init(2)
expect restore(snapshot(autoplay(2, 300))) == autoplay(2, 300)
expect restore(snapshot(won)) == won
expect restore(snapshot(lost)) == lost
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("352018003000000000000011111111111111111111111111111111111111110000000000216453952200000000000000000002") == init(0)
expect restore("172018003010000000000011111111111111111111111111111111111111110000000000216453952200000000000000000002") == init(0)
expect restore("172018003000000000000021111111111111111111111111111111111111110000000000216453952200000000000000000002") == init(0)
expect restore("174018003000000000000011111111111111111111111111111111111111110000000000216453952200000000000000000002") == init(0)

# Resume from a mid-game checkpoint: the rest of the game plays out the
# same as the game played straight through.
expect {
    restored = restore(snapshot(autoplay(2, 400)))
    finished = List.fold(List.repeat("", 823 - 400), restored, |m, _z| track(m))
    finished == won and records(finished) == records(won)
}
