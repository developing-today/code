import lib.RocJson
import rng.Rng
import lib.RocText

# One player clears a wall of bricks with a ball and a paddle, on a 40 by
# 20 court. Four rows of ten bricks, each four columns wide, fill rows 2-5;
# the six-column paddle runs along row 19. On every host tick the ball
# moves one column and one row on the diagonal, bouncing off the side walls
# and the top. A brick the ball runs into breaks and turns the ball back;
# bricks broken without the paddle touching the ball build a combo, each
# worth 10 plus 5 per combo step (capped), so long rallies in the wall pay.
# The paddle sends the ball back up: off its two left columns to the left,
# off its two right columns to the right, and off its middle straight on,
# and resets the combo. A ball that gets past the paddle costs a life and
# is served again from the paddle's centre in a direction drawn from the
# seeded generator. Clearing the wall does not end the game: it banks a
# level bonus, deals a fresh wall and raises the level, and every level
# past the first the ball takes an extra step more and more often, so the
# game keeps getting faster until the lives run out. Every third level
# grants an extra life (five at most).
#
# Inputs: "a" and "d" move the paddle two columns, a pointer move (or a
# click) centres the paddle on the pointer's column, and "time.tick"
# events (or "tick") advance the ball. "p"/"pause"/"resume" toggles pause,
# "help"/"?" toggles controls help, and "reset" starts again.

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
    level : U64,
    combo : U64,
    best_combo : U64,
    paused : Bool,
    show_help : Bool,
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
    serve({ seed: seed, rng: start, paddle: 17, x: 0, y: 0, rightward: Bool.True, downward: Bool.False, lives: 3, score: 0, ticks: 0, bricks: full_wall, level: 1, combo: 0, best_combo: 0, paused: Bool.False, show_help: Bool.False })
}

## Put the ball just above the paddle's centre, heading up, left or right
## as the generator says.
serve : Model -> Model
serve = |model| {
    next = Rng.step(model.rng)
    { ..model, rng: next, x: model.paddle + 3, y: paddle_row - 1, downward: Bool.False, rightward: next % 2 == 1 }
}

bricks_left : Model -> U64
bricks_left = |model| List.len(List.keep_if(model.bricks, |b| b))

cleared : Model -> Bool
cleared = |model| bricks_left(model) == 0

over : Model -> Bool
over = |model| model.lives == 0

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "RESET" {
        init(model.seed)
    } else if trimmed == "help" or trimmed == "Help" or trimmed == "HELP" or trimmed == "?" {
        { ..model, show_help: !model.show_help }
    } else if over(model) {
        model
    } else if trimmed == "p" or trimmed == "P" {
        { ..model, paused: !model.paused }
    } else if trimmed == "pause" or trimmed == "Pause" or trimmed == "PAUSE" {
        { ..model, paused: Bool.True }
    } else if trimmed == "resume" or trimmed == "Resume" or trimmed == "RESUME" {
        { ..model, paused: Bool.False }
    } else if model.paused {
        model
    } else {
        match RocJson.decode(trimmed) {
            Ok(doc) =>
                if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
                    tick(model)
                } else {
                    pointer(model, doc)
                }

            Err(_) =>
                if trimmed == "tick" {
                    tick(model)
                } else if trimmed == "a" {
                    left = if model.paddle < 2 { 0 } else { model.paddle - 2 }
                    { ..model, paddle: left, show_help: Bool.False }
                } else if trimmed == "d" {
                    right = if model.paddle + 2 > paddle_max { paddle_max } else { model.paddle + 2 }
                    { ..model, paddle: right, show_help: Bool.False }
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
    is_pointer = RocJson.get_string_or(doc, "type", "") == "pointer"
    event = RocJson.get_string_or(doc, "event", "")
    is_click = event == "release" and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
    if is_pointer and (event == "move" or is_click) {
        column = RocJson.get_number_u64_or(doc, "x", 255)
        left = if column < 3 { 0 } else { column - 3 }
        clamped = if left > paddle_max { paddle_max } else { left }
        { ..model, paddle: clamped, show_help: Bool.False }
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

## How often the ball takes an extra step at a level: never on level 1,
## every fourth tick on level 2, then every third, every second, and
## every tick from level 5 on. The quarter keeps getting harder.
extra_period : U64 -> U64
extra_period = |level|
    if level <= 1 { 0 }
    else if level == 2 { 4 }
    else if level == 3 { 3 }
    else if level == 4 { 2 }
    else { 1 }

tick : Model -> Model
tick = |model| {
    ticks = if model.ticks >= tick_cap { tick_cap } else { model.ticks + 1 }
    stepped = step_ball({ ..model, ticks: ticks })
    period = extra_period(stepped.level)
    if period > 0 and ticks % period == 0 and stepped.lives > 0 {
        step_ball(stepped)
    } else {
        stepped
    }
}

## Move the ball one step: off the walls, through a brick, off the paddle,
## or past it.
step_ball : Model -> Model
step_ball = |model| {
    right = if model.rightward { model.x != width - 1 } else { model.x == 0 }
    nx = if right { model.x + 1 } else { model.x - 1 }
    down = if model.downward { Bool.True } else { model.y == 0 }
    ny = if down { model.y + 1 } else { model.y - 1 }
    moved = { ..model, rightward: right, downward: down }
    if standing(model, nx, ny) {
        broken = match brick_at(nx, ny) {
            Ok(i) => List.map_with_index(model.bricks, |b, j| if j == i { Bool.False } else { b })
            Err(_) => model.bricks
        }
        combo = model.combo + 1
        gained = 10 + 5 * (if model.combo > 8 { 8 } else { model.combo })
        hit = { ..moved, x: nx, bricks: broken, score: model.score + gained, downward: !down, combo: combo, best_combo: if combo > model.best_combo { combo } else { model.best_combo } }
        if bricks_left(hit) == 0 {
            next_level = model.level + 1
            bonus = 50 * model.level
            lives = if next_level % 3 == 0 and model.lives < 5 { model.lives + 1 } else { model.lives }
            serve({ ..hit, level: next_level, bricks: full_wall, combo: 0, score: hit.score + bonus, lives: lives })
        } else {
            hit
        }
    } else if ny == paddle_row and nx >= model.paddle and nx < model.paddle + paddle_width {
        offset = nx - model.paddle
        heading = if offset <= 1 { Bool.False } else if offset >= 4 { Bool.True } else { right }
        { ..moved, x: nx, downward: Bool.False, rightward: heading, combo: 0 }
    } else if ny > paddle_row {
        lost = { ..moved, lives: model.lives - 1, combo: 0 }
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
    result = if model.lives == 0 {
        " result=lost"
    } else {
        ""
    }
    combo_note = if model.combo >= 3 { " COMBO x${model.combo.to_str()}!" } else { "" }
    paused_note = if model.paused { " PAUSED" } else { "" }
    head = "score ${model.score.to_str()} lives ${model.lives.to_str()} level ${model.level.to_str()}${result}${paused_note}${combo_note}"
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
    pause_line = if model.paused { "\nPAUSED  [Resume] P/resume  [Reset] reset  [Help] ?" } else { "" }
    help_line = if model.show_help { "\nHelp: A/D or point moves paddle; break bricks [==] for combos; P pause; ? help; reset restarts." } else { "" }
    "${head}${court}${pause_line}${help_line}\nControls: A/D/point move  P pause  ? help  reset, T=${model.ticks.to_str()}"
}

columns : List(U64)
columns = List.map_with_index(List.repeat("", 40), |_z, i| i)

rows : List(U64)
rows = List.map_with_index(List.repeat("", 20), |_z, i| i)

## The ball moves on the host's tick clock while active and unpaused.
wants : Model -> Str
wants = |model|
    if model.paused or over(model) {
        "{}"
    } else {
        "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"
    }

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    outcome = if over(model) { "finished" } else { "in_progress" }
    summary = if model.lives == 0 {
        "Out of lives on level ${model.level.to_str()} with ${model.score.to_str()} points (best combo x${model.best_combo.to_str()})"
    } else {
        "In progress on level ${model.level.to_str()} (${model.score.to_str()} points, ${model.lives.to_str()} lives, best combo x${model.best_combo.to_str()})"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "lives", value: RocJson.Number(model.lives.to_str()) },
            { key: "bricks_left", value: RocJson.Number(bricks_left(model).to_str()) },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "best_combo", value: RocJson.Number(model.best_combo.to_str()) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "paused", value: RocJson.Bool(model.paused) },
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

## A snapshot (B2) is fixed width: the paddle's left column, the ball's
## column and row as two digits each, its directions (1 for right and
## down), the lives, the level, combo and best combo as two digits each,
## the score as five digits, the ticks as ten, the forty bricks (1
## standing, 0 broken), then the generator state and the seed as twenty
## digits each. When paused, B3 appends one pause flag digit (1 paused).
## Snapshots from before levels and combos (102 digits, no prefix) still
## restore, as level 1 with no combo.
snapshot : Model -> Str
snapshot = |model| {
    right = if model.rightward { "1" } else { "0" }
    down = if model.downward { "1" } else { "0" }
    wall = List.fold(model.bricks, "", |acc, b| if b { "${acc}1" } else { "${acc}0" })
    tag = if model.paused { "B3" } else { "B2" }
    tail = if model.paused { "1" } else { "" }
    "${tag}${RocText.zero_pad(model.paddle, 2)}${RocText.zero_pad(model.x, 2)}${RocText.zero_pad(model.y, 2)}${right}${down}${model.lives.to_str()}${RocText.zero_pad(model.level, 2)}${RocText.zero_pad(model.combo, 2)}${RocText.zero_pad(model.best_combo, 2)}${RocText.zero_pad(model.score, 5)}${RocText.zero_pad(model.ticks, 10)}${wall}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}${tail}"
}

## A snapshot is only taken back if play could leave it: the paddle and
## ball on the court (the ball only past the paddle once the last life is
## gone), lives and level in range, and a wall that is not already clear
## while lives remain (clearing deals the next wall at once). Anything
## else restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    is_b3 = List.len(bytes) == 113 and (List.get(bytes, 0) ?? 0) == 66 and (List.get(bytes, 1) ?? 0) == 51
    is_b2 = List.len(bytes) == 112 and (List.get(bytes, 0) ?? 0) == 66 and (List.get(bytes, 1) ?? 0) == 50
    if is_b3 or is_b2 {
        paddle = number_at(bytes, 2, 2)
        x = number_at(bytes, 4, 2)
        y = number_at(bytes, 6, 2)
        right = digit_at(bytes, 8)
        down = digit_at(bytes, 9)
        lives = digit_at(bytes, 10)
        level = number_at(bytes, 11, 2)
        combo = number_at(bytes, 13, 2)
        best_combo = number_at(bytes, 15, 2)
        score = number_at(bytes, 17, 5)
        ticks = number_at(bytes, 22, 10)
        wall_digits = List.map(brick_offsets, |i| digit_at(bytes, 32 + i))
        rng = number_at(bytes, 72, 20)
        seed = number_at(bytes, 92, 20)
        pause_digit = if is_b3 { digit_at(bytes, 112) } else { 0 }
        pause_ok = pause_digit <= 1 and (pause_digit == 0 or lives >= 1)
        standing_count = List.len(List.keep_if(wall_digits, |d| d == 1))
        wall_ok = List.all(wall_digits, |d| d <= 1) and (lives == 0 or standing_count >= 1)
        ball_ok = x < width and y <= (if lives >= 1 { paddle_row } else { height })
        shape_ok = paddle <= paddle_max and right <= 1 and down <= 1 and lives <= 5 and level >= 1 and combo <= 40 and best_combo <= 40 and best_combo >= combo and rng != 0 and pause_ok
        if !shape_ok or !wall_ok or !ball_ok {
            init(0)
        } else {
            { seed: seed, rng: rng, paddle: paddle, x: x, y: y, rightward: right == 1, downward: down == 1, lives: lives, score: score, ticks: ticks, bricks: List.map(wall_digits, |d| d == 1), level: level, combo: combo, best_combo: best_combo, paused: pause_digit == 1, show_help: Bool.False }
        }
    } else if List.len(bytes) == 102 {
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
        ball_ok = x < width and y <= (if playing { paddle_row } else { height })
        shape_ok = paddle <= paddle_max and right <= 1 and down <= 1 and lives <= 3 and rng != 0
        if !shape_ok or !wall_ok or !score_ok or !ball_ok {
            init(0)
        } else {
            { seed: seed, rng: rng, paddle: paddle, x: x, y: y, rightward: right == 1, downward: down == 1, lives: lives, score: score, ticks: ticks, bricks: List.map(wall_digits, |d| d == 1), level: 1, combo: 0, best_combo: 0, paused: Bool.False, show_help: Bool.False }
        }
    } else {
        init(0)
    }
}

brick_offsets : List(U64)
brick_offsets = List.map_with_index(List.repeat("", 40), |_z, i| i)

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "bricks attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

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

# --- expects ---------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

tick_ev = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"

move_to : U64 -> Str
move_to = |column| "{\"environment\":\"android\",\"event\":\"move\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":${column.to_str()},\"y\":19}"

expect snapshot(init(2)) == "B217201800301000000000000000000011111111111111111111111111111111111111110000000000216453952200000000000000000002"
expect view(init(2)) == "score 0 lives 3 level 1\n                                        \n                                        \n[==][==][==][==][==][==][==][==][==][==]\n[==][==][==][==][==][==][==][==][==][==]\n[==][==][==][==][==][==][==][==][==][==]\n[==][==][==][==][==][==][==][==][==][==]\n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                                        \n                    o                   \n                 ------                 \nControls: A/D/point move  P pause  ? help  reset, T=0"

# The paddle moves two columns per key and stops at the walls; a pointer
# centres it on the pointer's column.
expect run(2, ["a"]).paddle == 15 and run(2, ["d"]).paddle == 19
expect run(2, List.repeat("a", 10)).paddle == 0 and run(2, List.repeat("d", 10)).paddle == 34
expect update(init(2), 1, move_to(5)).paddle == 2 and update(init(2), 1, move_to(1)).paddle == 0 and update(init(2), 1, move_to(39)).paddle == 34
expect run(2, ["x"]) == init(2)

# A host tick and the manual fallback advance the same step.
expect run(2, ["tick"]) == run(2, [tick_ev])
expect snapshot(run(2, List.repeat("tick", 10))) == "B217100800301000000000000000001011111111111111111111111111111111111111110000000000216453952200000000000000000002"
expect {
    fifty = run(2, List.repeat("tick", 50))
    bricks_left(fifty) == 38 and fifty.score >= 20 and restore(snapshot(fifty)) == fifty
}

# Leaving the paddle where it is loses all three balls.
lost : Model
lost = run(3, List.repeat("tick", 83))

expect lost.lives == 0 and lost.score >= 30 and restore(snapshot(lost)) == lost
expect Str.contains(records(lost), "Out of lives on level 1")
expect update(lost, 0, tick_ev) == lost and update(lost, 1, "reset") == init(3)

# Keeping the paddle under the ball clears the wall.
track : Model -> Model
track = |model| update(update(model, 1, move_to(model.x)), 0, tick_ev)

autoplay : U64, U64 -> Model
autoplay = |seed, steps| List.fold(List.repeat("", steps), init(seed), |m, _z| track(m))

won : Model
won = autoplay(2, 823)

expect won.level == 2 and won.score > 450 and won.lives == 3 and bricks_left(won) == 40 and restore(snapshot(won)) == won
expect Str.contains(view(won), "level 2") and Str.contains(view(won), "[==]")
expect Str.contains(records(won), "In progress on level 2") and Str.contains(records(won), "\"level\":2")
expect Str.contains(records(init(2)), "\"outcome\":\"in_progress\"")
expect update(won, 1, move_to(3)).paddle == 0

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(2))) == init(2)
expect restore(snapshot(autoplay(2, 300))) == autoplay(2, 300)
expect restore(snapshot(won)) == won
expect restore(snapshot(lost)) == lost
expect restore("172018003000000000000011111111111111111111111111111111111111110000000000216453952200000000000000000002") == init(2)
expect restore("<<<malformed-not-json-snapshot>>>") == init(0) and restore("B2junk") == init(0)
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

# Combo scoring, level-up with a fresh wall, and escalating ball speed.
expect {
    hit = tick({ ..init(2), x: 19, y: 6, rightward: Bool.True, downward: Bool.False, combo: 2, best_combo: 2 })
    hit.score == 20 and hit.combo == 3 and hit.best_combo == 3
}
expect {
    last_brick = { ..init(2), x: 19, y: 6, rightward: Bool.True, downward: Bool.False, bricks: List.map_with_index(full_wall, |_b, i| i == 35) }
    next = tick(last_brick)
    next.level == 2 and bricks_left(next) == 40 and next.score == 60 and next.lives == 3
}
expect {
    fast = tick({ ..init(2), level: 2, ticks: 3, x: 20, y: 10, rightward: Bool.True, downward: Bool.True })
    slow = tick({ ..init(2), ticks: 3, x: 20, y: 10, rightward: Bool.True, downward: Bool.True })
    fast.x == 22 and fast.y == 12 and slow.x == 21 and slow.y == 11 and extra_period(1) == 0 and extra_period(5) == 1
}
expect {
    third = tick({ ..init(2), level: 2, lives: 2, x: 19, y: 6, rightward: Bool.True, downward: Bool.False, bricks: List.map_with_index(full_wall, |_b, i| i == 35) })
    third.level == 3 and third.lives == 3
}

# Oracle: pause freezes ticks/keys/pointer, drops time.tick subscription,
# round-trips via B3 snapshot, rejects invalid/forged B3, and help toggles cleanly.
expect {
    running = run(2, ["tick", "tick"])
    paused = update(running, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    helped = update(paused, 1, "help")
    closed = update(helped, 1, "?")
    p_snap = snapshot(paused)
    forged_lost = snapshot({ ..lost, paused: Bool.True })
    bad_digit = "B3172018003010000000000000000000111111111111111111111111111111111111111100000000002164539522000000000000000000022"
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 1, tick_ev) == paused
        and update(paused, 1, "a") == paused
        and update(paused, 1, move_to(5)) == paused
        and wants(paused) == "{}"
        and Str.contains(wants(running), "time.tick:100")
        and wants(lost) == "{}"
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[Resume]")
        and Str.contains(view(paused), "Controls:")
        and Str.contains(records(paused), "\"paused\":true")
        and helped.paused and helped.show_help
        and Str.contains(view(helped), "Help:")
        and Str.contains(view(helped), "PAUSED")
        and closed == paused
        and restore(p_snap) == paused
        and restore(bad_digit) == init(0)
        and restore(forged_lost) == init(0)
        and update(paused, 1, "reset") == init(2)
        and update(lost, 1, "pause") == lost
}
