import lib.RocJson
import kit.RunEnvelope
import rng.Rng
import lib.RocText

# Trio Drop: a one-player falling-block puzzle with pieces of three squares.
#
# Pieces fall into a well six columns wide and fourteen rows deep. There are
# two shapes, a straight bar of three and a corner of three, and the next
# one is drawn from a xorshift generator seeded by the host, so every peer
# drops the same pieces. A piece falls one row every few host ticks (ten at
# first, one fewer for each level, never fewer than two); a level is five
# cleared rows. When it cannot fall any further it locks in place, every
# full row clears, and the next piece appears at the top. The game ends
# when a new piece has no room. Clearing one, two or three rows at once
# scores 100, 300 or 500 times the level plus one; each soft-dropped row
# scores 1 and each hard-dropped row 2.
#
# Movement is the witness for held-key timing: a tap moves the piece one
# column, while a held key moves it once at once, waits three ticks (the
# delayed auto shift) and then moves it one column every tick (the auto
# repeat rate) until it is released. Only the key pressed last is held.
#
# GOAL: clear fifteen lines to win before the well tops out. Topping out
# loses. Either ending is graded (S/A/B/C for a win by score, B/C/D/F for a
# loss by lines cleared), and the view always shows the goal, the stack
# danger, and a state-aware `Buttons: [...]` row. "next" after an ending
# deals a fresh well from the next seed; "reset" retries the same seed.
#
# Inputs: "a"/"left"/"<" and "d"/"right"/">" taps, "left+"/"right+" and
# "left-"/"right-" for a key going down and up, "w"/"rotate"/"turn" to turn
# clockwise (nudging off a wall or a block when it has to), "s"/"down" for a
# soft drop, "x"/"drop" for a hard drop, "p"/"pause"/"resume", "hint",
# "time.tick" events (or "tick"), "reset" and "next". Every button label
# works exactly as typed, bracketed ("[Drop]") or not, in any case, and so
# do the word aliases, so buttons, a text box and a terminal all drive the
# same commands. Every rejected command (unknown, blocked, paused, or after
# the ending) sets a notice in the view instead of failing silently.

Model : {
    seed : U64,
    rng : U64,
    board : List(U64),
    kind : Str,
    upcoming : Str,
    rot : U64,
    px : U64,
    py : U64,
    held : Str,
    hold : U64,
    fall : U64,
    lines : U64,
    score : U64,
    ticks : U64,
    phase : Str,
    notice : Str,
}

Cell : { cx : U64, cy : U64 }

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

well_width : U64
well_width = 6

well_depth : U64
well_depth = 14

## Ticks a key is held before it repeats, and ticks between repeats.
delayed_shift : U64
delayed_shift = 3

repeat_rate : U64
repeat_rate = 1

spawn_x : U64
spawn_x = 2

## Lines to clear to win; a level (and faster gravity) every five.
goal_lines : U64
goal_lines = 15

rows : List(U64)
rows = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]

columns : List(U64)
columns = [0, 1, 2, 3, 4, 5]

empty_board : List(U64)
empty_board = List.repeat(0, 84)

## The squares of a piece in a three-by-three box, by turn. The bar lies
## flat or stands up; the corner turns through all four.
shape : Str, U64 -> List(Cell)
shape = |kind, rot|
    if kind == "I" {
        if rot % 2 == 0 {
            [{ cx: 0, cy: 0 }, { cx: 1, cy: 0 }, { cx: 2, cy: 0 }]
        } else {
            [{ cx: 0, cy: 0 }, { cx: 0, cy: 1 }, { cx: 0, cy: 2 }]
        }
    } else if rot == 0 {
        [{ cx: 0, cy: 0 }, { cx: 0, cy: 1 }, { cx: 1, cy: 1 }]
    } else if rot == 1 {
        [{ cx: 0, cy: 0 }, { cx: 1, cy: 0 }, { cx: 0, cy: 1 }]
    } else if rot == 2 {
        [{ cx: 0, cy: 0 }, { cx: 1, cy: 0 }, { cx: 1, cy: 1 }]
    } else {
        [{ cx: 1, cy: 0 }, { cx: 0, cy: 1 }, { cx: 1, cy: 1 }]
    }

init : U64 -> Model
init = |seed| {
    start = if seed == 0 { 2685821657736338717 } else { seed }
    first = Rng.step(start)
    second = Rng.step(first)
    { seed: seed, rng: second, board: empty_board, kind: kind_of(first), upcoming: kind_of(second), rot: 0, px: spawn_x, py: 0, held: "", hold: 0, fall: 0, lines: 0, score: 0, ticks: 0, phase: "play", notice: "" }
}

kind_of : U64 -> Str
kind_of = |n| if n % 2 == 0 { "I" } else { "L" }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    host = match RocJson.decode(trimmed) {
        Ok(doc) => if RocJson.get_string_or(doc, "cap", "") == "time.tick" { "tick" } else { "host" }
        Err(_) => ""
    }
    if host == "tick" {
        command(model, "tick")
    } else if host == "host" {
        reject(model, "Ignored host event — not a move. Use the Buttons below.")
    } else {
        command(model, normalize(trimmed))
    }
}

## A command as typed: surrounding brackets come off ("[Drop]" is "Drop")
## and case folds, so button labels and word aliases all match.
normalize : Str -> Str
normalize = |ev| {
    bytes = Str.to_utf8(ev)
    inner = if List.len(bytes) >= 2 and byte_str(bytes, 0) == "[" and byte_str(bytes, List.len(bytes) - 1) == "]" {
        RocText.trim(RocText.text_of(List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 })))
    } else {
        ev
    }
    RocText.text_of(List.map(Str.to_utf8(inner), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
}

## A rejected command changes nothing but the notice, so it is never silent.
reject : Model, Str -> Model
reject = |model, message| { ..model, notice: message }

end_notice : Model -> Str
end_notice = |model|
    if model.phase == "won" {
        "You already won — Next for a new seed, Reset to replay this seed."
    } else {
        "Game over — Next for a new seed, Reset to retry this seed."
    }

command : Model, Str -> Model
command = |model, action|
    if action == "reset" or action == "restart" or action == "retry" {
        { ..init(model.seed), notice: "Reset — same seed, fresh well. Clear 15 lines to win." }
    } else if action == "next" or action == "new" {
        if model.phase == "over" or model.phase == "won" {
            { ..init(model.seed + 1), notice: "Next well — new seed. Clear 15 lines to win." }
        } else {
            reject(model, "Next unlocks after a win or game over — Reset retries this seed, or keep playing.")
        }
    } else if action == "hint" or action == "help" or action == "?" {
        { ..model, notice: hint_text(model) }
    } else if action == "pause" or action == "p" {
        if model.phase != "play" {
            reject(model, end_notice(model))
        } else if model.held == "pause" {
            { ..model, held: "", hold: 0, notice: "Resumed — gravity is running again." }
        } else {
            { ..model, held: "pause", hold: 0, notice: "PAUSED — Resume to continue, Reset to retry this seed." }
        }
    } else if action == "resume" {
        if model.phase != "play" {
            reject(model, end_notice(model))
        } else if model.held == "pause" {
            { ..model, held: "", hold: 0, notice: "Resumed — gravity is running again." }
        } else {
            reject(model, "Not paused — Pause freezes gravity, Hint suggests a column.")
        }
    } else if model.phase != "play" {
        reject(model, end_notice(model))
    } else if model.held == "pause" {
        reject(model, "PAUSED — Resume or Reset; moves and ticks are frozen.")
    } else {
        act(model, action)
    }

act : Model, Str -> Model
act = |model, action|
    if action == "tick" {
        tick(model)
    } else if action == "a" or action == "left" or action == "<" {
        shift(model, Bool.True)
    } else if action == "d" or action == "right" or action == ">" {
        shift(model, Bool.False)
    } else if action == "w" or action == "rotate" or action == "turn" or action == "up" {
        rotate(model)
    } else if action == "s" or action == "down" or action == "soft" {
        soft_drop(model)
    } else if action == "x" or action == "drop" or action == "hard" or action == "space" {
        hard_drop(model)
    } else if action == "left+" {
        shift({ ..model, held: "left", hold: 0 }, Bool.True)
    } else if action == "right+" {
        shift({ ..model, held: "right", hold: 0 }, Bool.False)
    } else if action == "left-" or action == "right-" {
        if (action == "left-" and model.held == "left") or (action == "right-" and model.held == "right") {
            { ..model, held: "", hold: 0, notice: "" }
        } else {
            reject(model, "That key was not held — only the last key pressed repeats.")
        }
    } else if action == "" {
        reject(model, "Empty command — try < > Turn Down Drop Pause Hint Reset.")
    } else {
        reject(model, "Unknown command — try < > Turn Down Drop Pause Hint Reset (words work too, any case).")
    }

## The lowest column and the next piece, as a hint that moves nothing.
hint_text : Model -> Str
hint_text = |model|
    if model.phase == "won" {
        "Hint: you cleared 15 lines and won — Next deals a new seed, Reset replays this one for a better grade."
    } else if model.phase == "over" {
        "Hint: the well topped out at ${model.lines.to_str()}/15 lines — Next deals a new seed, Reset retries this one. Keep the stack flat and low."
    } else {
        lowest = List.fold(columns, 0, |best, x| if column_height(model.board, x) < column_height(model.board, best) { x } else { best })
        height = column_height(model.board, lowest)
        column_number = lowest + 1
        direction = if lowest < model.px {
            "move left (<) toward it"
        } else if lowest > model.px {
            "move right (>) toward it"
        } else {
            "you are over it"
        }
        "Hint: column ${column_number.to_str()} is lowest (height ${height.to_str()}/14) — ${direction}; the ghost (:) shows where this piece lands, and next is ${model.upcoming}. Clear 15 lines to win."
    }

## How tall the locked stack is in one column (0 when empty).
column_height : List(U64), U64 -> U64
column_height = |b, x|
    List.fold(rows, 0, |found, y| if found == 0 and at(b, y * well_width + x) == 1 { well_depth - y } else { found })

## How tall the tallest locked stack is (0 when the well is empty).
stack_height : List(U64) -> U64
stack_height = |b|
    List.fold(columns, 0, |tallest, x| if column_height(b, x) > tallest { column_height(b, x) } else { tallest })

danger_text : Model -> Str
danger_text = |model| {
    height = stack_height(model.board)
    rows_clear = well_depth - height
    if height >= 11 {
        "DANGER: HIGH — stack height ${height.to_str()}/14, only ${rows_clear.to_str()} rows clear; clear lines now!"
    } else if height >= 8 {
        "DANGER: rising — stack height ${height.to_str()}/14; keep the top flat."
    } else {
        "DANGER: low — stack height ${height.to_str()}/14."
    }
}

## Ending grade: a win grades by score, a loss by lines cleared.
grade_of : Model -> Str
grade_of = |model|
    if model.phase == "won" {
        if model.score >= 4000 {
            "S"
        } else if model.score >= 3200 {
            "A"
        } else if model.score >= 2400 {
            "B"
        } else {
            "C"
        }
    } else if model.phase == "over" {
        if model.lines >= 12 {
            "B"
        } else if model.lines >= 9 {
            "C"
        } else if model.lines >= 5 {
            "D"
        } else {
            "F"
        }
    } else {
        "-"
    }

## Whether `kind` turned `rot` fits with its box at column `x`, row `y`.
fits : Model, Str, U64, U64, U64 -> Bool
fits = |model, kind, rot, x, y|
    List.all(
        shape(kind, rot),
        |c| {
            cx = x + c.cx
            cy = y + c.cy
            cx < well_width and cy < well_depth and at(model.board, cy * well_width + cx) == 0
        },
    )

## Move the piece one column left or right if there is room.
shift : Model, Bool -> Model
shift = |model, leftward|
    if leftward {
        if model.px > 0 and fits(model, model.kind, model.rot, model.px - 1, model.py) {
            { ..model, px: model.px - 1, notice: "" }
        } else {
            reject(model, "Blocked on the left — wall or stack. Turn, go right, or Drop.")
        }
    } else if fits(model, model.kind, model.rot, model.px + 1, model.py) {
        { ..model, px: model.px + 1, notice: "" }
    } else {
        reject(model, "Blocked on the right — wall or stack. Turn, go left, or Drop.")
    }

## Turn clockwise in place, else one column left, else one column right.
rotate : Model -> Model
rotate = |model| {
    turned = (model.rot + 1) % 4
    if fits(model, model.kind, turned, model.px, model.py) {
        { ..model, rot: turned, notice: "" }
    } else if model.px > 0 and fits(model, model.kind, turned, model.px - 1, model.py) {
        { ..model, rot: turned, px: model.px - 1, notice: "" }
    } else if fits(model, model.kind, turned, model.px + 1, model.py) {
        { ..model, rot: turned, px: model.px + 1, notice: "" }
    } else {
        reject(model, "Blocked: no room to turn here — move sideways or Drop.")
    }
}

soft_drop : Model -> Model
soft_drop = |model|
    if fits(model, model.kind, model.rot, model.px, model.py + 1) {
        { ..model, py: model.py + 1, score: model.score + 1, fall: 0, notice: "" }
    } else {
        reject(model, "Already landed — Drop locks it here, or move sideways before gravity locks it.")
    }

hard_drop : Model -> Model
hard_drop = |model| {
    landed = drop_row(model, model.py)
    dropped = landed - model.py
    lock({ ..model, py: landed, score: model.score + 2 * dropped })
}

## The lowest row the piece can fall to from row `y`.
drop_row : Model, U64 -> U64
drop_row = |model, y|
    if fits(model, model.kind, model.rot, model.px, y + 1) {
        drop_row(model, y + 1)
    } else {
        y
    }

## One host tick: a held key repeats once the delay has passed, then the
## piece falls a row when its gravity count comes up, locking if it cannot.
tick : Model -> Model
tick = |model| {
    counted = { ..model, ticks: model.ticks + 1 }
    repeated = if model.held == "" {
        counted
    } else {
        hold = model.hold + 1
        waited = { ..counted, hold: hold }
        due = hold >= delayed_shift and (hold - delayed_shift) % repeat_rate == 0
        if due { shift(waited, model.held == "left") } else { waited }
    }
    fall = repeated.fall + 1
    if fall < gravity(repeated) {
        { ..repeated, fall: fall }
    } else if fits(repeated, repeated.kind, repeated.rot, repeated.px, repeated.py + 1) {
        { ..repeated, fall: 0, py: repeated.py + 1 }
    } else {
        lock({ ..repeated, fall: 0 })
    }
}

level : Model -> U64
level = |model| model.lines / 5

## Ticks per row of fall: ten, one fewer a level, never fewer than two.
gravity : Model -> U64
gravity = |model| {
    lv = level(model)
    if lv >= 8 { 2 } else { 10 - lv }
}

## Write the piece into the well, clear full rows, score them, and bring in
## the next piece; the game ends when it has no room.
lock : Model -> Model
lock = |model| {
    placed = List.fold(
        shape(model.kind, model.rot),
        model.board,
        |b, c| set_at(b, (model.py + c.cy) * well_width + model.px + c.cx, 1),
    )
    kept = List.keep_if(rows, |y| !row_full(placed, y))
    cleared = well_depth - List.len(kept)
    rebuilt = List.fold(kept, List.repeat(0, cleared * well_width), |acc, y| List.concat(acc, List.sublist(placed, { start: y * well_width, len: well_width })))
    points = clear_points(cleared) * (level(model) + 1)
    next_rng = Rng.step(model.rng)
    spawned = { ..model, board: rebuilt, lines: model.lines + cleared, score: model.score + points, kind: model.upcoming, upcoming: kind_of(next_rng), rng: next_rng, rot: 0, px: spawn_x, py: 0, fall: 0 }
    if spawned.lines >= goal_lines {
        won = { ..spawned, phase: "won", held: "", hold: 0 }
        { ..won, notice: "YOU WIN — ${won.lines.to_str()} lines cleared, score ${won.score.to_str()}, grade ${grade_of(won)}. Next for a new seed, Reset to replay this seed." }
    } else if fits(spawned, spawned.kind, 0, spawn_x, 0) {
        if cleared > 0 {
            { ..spawned, notice: "Cleared ${cleared.to_str()} line(s) for ${points.to_str()} points — ${spawned.lines.to_str()}/15 lines to win." }
        } else {
            { ..spawned, notice: "" }
        }
    } else {
        over = { ..spawned, phase: "over", held: "", hold: 0 }
        { ..over, notice: "Game over — the well topped out at ${over.lines.to_str()}/15 lines, grade ${grade_of(over)}. Next for a new seed, Reset to retry this seed." }
    }
}

clear_points : U64 -> U64
clear_points = |n|
    if n == 1 {
        100
    } else if n == 2 {
        300
    } else if n == 3 {
        500
    } else {
        0
    }

row_full : List(U64), U64 -> Bool
row_full = |b, y| List.all(columns, |x| at(b, y * well_width + x) == 1)

## Whether the ghost (where the piece would land) covers column `x`, row `y`.
ghost_covers : Model, U64, U64 -> Bool
ghost_covers = |model, x, y| {
    landed = drop_row(model, model.py)
    List.any(shape(model.kind, model.rot), |c| model.px + c.cx == x and landed + c.cy == y)
}

## Whether the falling piece covers column `x`, row `y`.
covers : Model, U64, U64 -> Bool
covers = |model, x, y| List.any(shape(model.kind, model.rot), |c| model.px + c.cx == x and model.py + c.cy == y)

## The well, "@" for the falling piece and "#" for locked squares, then the
## next piece, cleared lines, level and score, then the keys or the end.
view : Model -> Str
view = |model| {
    lines_text = List.fold(
        rows,
        "",
        |acc, y| {
            squares = List.fold(
                columns,
                "",
                |row_text, x| {
                    mark = if model.phase == "play" and covers(model, x, y) {
                        "@"
                    } else if at(model.board, y * well_width + x) == 1 {
                        "#"
                    } else if model.phase == "play" and ghost_covers(model, x, y) {
                        ":"
                    } else {
                        "."
                    }
                    "${row_text}${mark}"
                },
            )
            "${acc}|${squares}|\n"
        },
    )
    phase_text = if model.phase == "won" {
        " YOU WIN"
    } else if model.phase == "over" {
        " GAME OVER"
    } else if model.held == "pause" {
        " PAUSED"
    } else {
        ""
    }
    status = "next ${model.upcoming} lines ${model.lines.to_str()}/15 level ${level(model).to_str()} score ${model.score.to_str()} grade ${grade_of(model)}${phase_text}"
    notice_line = if model.notice == "" { "" } else { "Notice: ${model.notice}\n" }
    buttons = if model.phase != "play" {
        "Buttons: [Next] [Reset] [Hint]"
    } else if model.held == "pause" {
        "Buttons: [Resume] [Hint] [Reset]"
    } else {
        "Buttons: [<] [>] [Turn] [Down] [Drop] [Pause] [Hint] [Reset]"
    }
    "${lines_text}+------+\nGOAL: clear 15 lines to win before the well tops out (a level every 5 lines, gravity speeds up)\n${status}\n${danger_text(model)}\n${notice_line}${buttons}"
}

## Subscribes to the host tick clock while the game is on.
wants : Model -> Str
wants = |model| if model.phase != "play" or model.held == "pause" { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}" }

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    summary = if model.phase == "won" {
        "Won: ${model.score.to_str()} points, ${model.lines.to_str()} lines"
    } else if model.phase == "over" {
        "Game over: ${model.score.to_str()} points, ${model.lines.to_str()} lines"
    } else {
        "In progress (${model.score.to_str()} points, ${model.lines.to_str()} lines)"
    }
    run_meta = RunEnvelope.solo_run("trio-drop", model.seed, model.ticks)
    result = RunEnvelope.solo_points(run_meta, model.score, model.phase != "play", summary)
    RunEnvelope.encode_run_records(run_meta, result, [
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "lines", value: RocJson.Number(model.lines.to_str()) },
        { key: "level", value: RocJson.Number(level(model).to_str()) },
        { key: "next", value: RocJson.String(model.upcoming) },
        { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "grade", value: RocJson.String(grade_of(model)) },
        { key: "goal_lines", value: RocJson.Number(goal_lines.to_str()) },
    ])
}

## A snapshot is fixed width: the phase (p, o, or w for a win), the piece, its turn, its
## column, its row as two digits, the next piece, the held key (-, l or r),
## the held ticks and the gravity count as two digits each, the lines as
## four digits, the score as six, the ticks as eight, the well as 84 digits
## of 0 and 1 row by row, then the generator state and the seed as twenty
## digits each. A non-empty notice is appended after a "|" (additive only:
## a legacy 154-character snapshot with no suffix still restores, with an
## empty notice).
snapshot : Model -> Str
snapshot = |model| {
    phase = if model.phase == "over" {
        "o"
    } else if model.phase == "won" {
        "w"
    } else {
        "p"
    }
    held = if model.held == "left" {
        "l"
    } else if model.held == "right" {
        "r"
    } else if model.held == "pause" {
        "p"
    } else {
        "-"
    }
    well = List.fold(model.board, "", |acc, n| "${acc}${n.to_str()}")
    base = "${phase}${model.kind}${model.rot.to_str()}${model.px.to_str()}${RocText.zero_pad(model.py, 2)}${model.upcoming}${held}${RocText.zero_pad(model.hold, 2)}${RocText.zero_pad(model.fall, 2)}${RocText.zero_pad(model.lines, 4)}${RocText.zero_pad(model.score, 6)}${RocText.zero_pad(model.ticks, 8)}${well}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}"
    if model.notice == "" { base } else { "${base}|${model.notice}" }
}

## A snapshot is only taken back if play could leave it: known pieces and
## keys, a turn the piece has, a falling piece that fits the well while the
## game is on, no full row, the gravity count under the level's gravity,
## and the next piece the one the generator state last drew. Anything else
## restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    phase_code = byte_str(bytes, 0)
    kind = byte_str(bytes, 1)
    rot = digit_at(bytes, 2)
    px = digit_at(bytes, 3)
    py = number_at(bytes, 4, 2)
    upcoming = byte_str(bytes, 6)
    held_code = byte_str(bytes, 7)
    hold = number_at(bytes, 8, 2)
    fall = number_at(bytes, 10, 2)
    lines = number_at(bytes, 12, 4)
    score = number_at(bytes, 16, 6)
    ticks = number_at(bytes, 22, 8)
    board = List.map(List.sublist(bytes, { start: 30, len: 84 }), |b| if b == 49 { 1 } else { 0 })
    rng = number_at(bytes, 114, 20)
    seed = number_at(bytes, 134, 20)
    phase = if phase_code == "o" {
        "over"
    } else if phase_code == "w" {
        "won"
    } else if phase_code == "p" {
        "play"
    } else {
        ""
    }
    total = List.len(bytes)
    notice = if total > 155 and byte_str(bytes, 154) == "|" {
        RocText.text_of(List.drop_first(bytes, 155))
    } else {
        ""
    }
    length_ok = total == 154 or (total > 155 and total <= 400 and byte_str(bytes, 154) == "|")
    held = if held_code == "l" {
        "left"
    } else if held_code == "r" {
        "right"
    } else if held_code == "p" {
        "pause"
    } else {
        ""
    }
    candidate = { seed: seed, rng: rng, board: board, kind: kind, upcoming: upcoming, rot: rot, px: px, py: py, held: held, hold: hold, fall: fall, lines: lines, score: score, ticks: ticks, phase: phase, notice: notice }
    digits_ok = List.all(List.sublist(bytes, { start: 8, len: 22 }), |b| b >= 48 and b <= 57) and List.all(List.sublist(bytes, { start: 114, len: 40 }), |b| b >= 48 and b <= 57)
    well_ok = List.all(List.sublist(bytes, { start: 30, len: 84 }), |b| b == 48 or b == 49) and !List.any(rows, |y| row_full(board, y))
    kinds_ok = (kind == "I" or kind == "L") and upcoming == kind_of(rng) and rot <= 3 and px <= 9
    held_ok = (held_code == "-" or held_code == "l" or held_code == "r" or held_code == "p") and (held != "" or hold == 0)
    shape_ok = length_ok and phase != "" and digits_ok and well_ok and kinds_ok and held_ok and rng != 0
    play_ok = if phase == "play" {
        fits(candidate, kind, rot, px, py) and fall < gravity(candidate)
    } else if phase == "won" {
        held == "" and fall == 0 and lines >= goal_lines
    } else {
        held == "" and fall == 0 and !fits(candidate, kind, 0, spawn_x, 0)
    }
    if shape_ok and play_ok { candidate } else { init(0) }
}

# --- helpers ---------------------------------------------------------------

at : List(U64), U64 -> U64
at = |items, index|
    match List.get(items, index) {
        Ok(n) => n
        Err(_) => 0
    }

set_at : List(U64), U64, U64 -> List(U64)
set_at = |items, index, value|
    match List.set(items, index, value) {
        Ok(updated) => updated
        Err(_) => items
    }

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 { d.to_u64() - 48 } else { 99 }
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

tick_list : U64 -> List(Str)
tick_list = |n| List.repeat("tick", n)

expect init(1).kind == "L" and init(2).kind == "I" and init(1).px == 2 and init(1).phase == "play"
expect view(init(1)) == "|..@...|\n|..@@..|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|..:...|\n|..::..|\n+------+\nGOAL: clear 15 lines to win before the well tops out (a level every 5 lines, gravity speeds up)\nnext L lines 0/15 level 0 score 0 grade -\nDANGER: low — stack height 0/14.\nButtons: [<] [>] [Turn] [Down] [Drop] [Pause] [Hint] [Reset]"
expect update(init(1), 1, tick_ev) == run(1, ["tick"]) and wants(init(1)) == "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"

# Taps move one column and stop at the walls.
expect List.map([1, 2, 3, 4], |k| run(1, List.repeat("a", k)).px) == [1, 0, 0, 0]
expect List.map([1, 2, 3, 4], |k| run(1, List.repeat("d", k)).px) == [3, 4, 4, 4]

# A held key moves once at once, waits three ticks, then repeats every tick.
expect List.map([0, 1, 2, 3, 4], |k| run(1, List.concat(["right+"], tick_list(k))).px) == [3, 3, 3, 4, 4]
expect List.map([0, 1, 2, 3, 4, 5, 6], |k| run(1, List.concat(["d", "d", "left+"], tick_list(k))).px) == [3, 3, 3, 2, 1, 0, 0]
expect run(1, List.concat(["right+", "tick", "right-"], tick_list(5))).px == 3
expect run(1, List.concat(["right+", "left+"], tick_list(4))).px == 0 and run(1, List.concat(["right+", "left+", "right-"], tick_list(4))).px == 0

# Gravity: a row every ten ticks at level 0; soft and hard drops score.
expect run(1, tick_list(9)).py == 0 and run(1, tick_list(10)).py == 1 and run(1, tick_list(10)).fall == 0
expect run(1, ["s", "s"]).py == 2 and run(1, ["s", "s"]).score == 2
expect view(run(1, ["x"])) == "|..@...|\n|..@@..|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|......|\n|..:...|\n|..::..|\n|..#...|\n|..##..|\n+------+\nGOAL: clear 15 lines to win before the well tops out (a level every 5 lines, gravity speeds up)\nnext L lines 0/15 level 0 score 24 grade -\nDANGER: low — stack height 2/14.\nButtons: [<] [>] [Turn] [Down] [Drop] [Pause] [Hint] [Reset]"
expect run(1, ["x"]).score == 24 and run(1, ["x"]).kind == "L"

# Turning nudges off the wall when it has to; a bar at the wall stands up.
expect run(2, ["w"]).rot == 1 and run(2, ["w"]).px == 2
expect run(2, ["w", "d", "d", "d", "d", "d", "w"]).rot == 1 and run(2, ["w", "d", "d", "d", "d", "d", "w"]).px == 5
expect List.map([1, 2, 3, 4], |k| run(1, List.repeat("w", k)).rot) == [1, 2, 3, 0]

# Twenty-five pieces placed by a simple player, checked against a Python
# model of the same rules: rows clear, the level rises and scores grow.
game : List(Str)
game = ["a", "a", "x", "tick", "tick", "tick", "w", "w", "a", "x", "tick", "tick", "tick", "d", "x", "tick", "tick", "tick", "w", "w", "d", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "x", "tick", "tick", "tick", "w", "d", "d", "d", "x", "tick", "tick", "tick", "a", "x", "tick", "tick", "tick", "w", "d", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "w", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "w", "x", "tick", "tick", "tick", "w", "w", "d", "d", "x", "tick", "tick", "tick", "w", "w", "a", "a", "x", "tick", "tick", "tick", "w", "w", "x", "tick", "tick", "tick", "d", "d", "x", "tick", "tick", "tick", "a", "a", "x", "tick", "tick", "tick", "w", "d", "d", "d", "x", "tick", "tick", "tick", "a", "x", "tick", "tick", "tick", "w", "w", "d", "x", "tick", "tick", "tick"]

played : Model
played = run(5, game)

expect played.lines == 12 and played.score == 2806 and played.phase == "play" and level(played) == 2
expect Str.contains(view(played), "|..@@@.|\n") and Str.contains(view(played), "|...###|\n+------+\nGOAL: clear 15 lines to win before the well tops out (a level every 5 lines, gravity speeds up)\nnext I lines 12/15 level 2 score 2806 grade -\nDANGER: low — stack height 1/14.\n") and Str.contains(view(played), "Buttons: [<] [>] [Turn] [Down] [Drop] [Pause] [Hint] [Reset]")
expect Str.contains(snapshot(played), "pI0200I-00030012002806000000750000000000000000000000000000000000000000000000000000000000000000000000000000000001110545252388378670462200000000000000000005")
expect Str.contains(records(played), "\"summary\":\"In progress (2806 points, 12 lines)\"")

# Hard drops at the spawn column stack up until a new piece has no room.
over_game : Model
over_game = run(1, List.repeat("x", 7))

expect over_game.phase == "over" and run(1, List.repeat("x", 6)).phase == "play"
expect view(over_game) == "|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n|..#...|\n|..##..|\n+------+\nGOAL: clear 15 lines to win before the well tops out (a level every 5 lines, gravity speeds up)\nnext L lines 0/15 level 0 score 84 grade F GAME OVER\nDANGER: HIGH — stack height 14/14, only 0 rows clear; clear lines now!\nNotice: Game over — the well topped out at 0/15 lines, grade F. Next for a new seed, Reset to retry this seed.\nButtons: [Next] [Reset] [Hint]"
expect update(over_game, 1, "x").score == over_game.score and update(over_game, 1, "x").phase == "over" and Str.contains(update(over_game, 1, "x").notice, "Game over — Next") and Str.contains(update(over_game, 1, tick_ev).notice, "Game over — Next")
expect Str.contains(records(over_game), "\"summary\":\"Game over: 84 points, 0 lines\"") and Str.contains(records(over_game), "\"outcome\":\"finished\"")
expect update(over_game, 1, "reset") == { ..init(1), notice: "Reset — same seed, fresh well. Clear 15 lines to win." }

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(1))) == init(1) and restore(snapshot(played)) == played and restore(snapshot(over_game)) == over_game
expect restore(snapshot(run(1, ["right+", "tick"]))) == run(1, ["right+", "tick"])
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect List.all(["zL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pJ0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL5200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200I-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200Lq00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200L-01000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200L-00100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200L-00000000000000000000000010000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001111110115299299883385350500000000000000000001", "oL0200L-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000115299299883385350500000000000000000001", "pI0200I-00030012002806000000750000000000200000000000000000000000000000000000000000000000000000000000000000000001110545252388378670462200000000000000000005"], |text| restore(text) == init(0))

# Resume from a mid-game checkpoint: the rest of the game drops the same
# pieces as the game played straight through.
expect {
    checkpoint = run(5, List.take_first(game, 80))
    restored = restore(snapshot(checkpoint))
    finished = List.fold(List.drop_first(game, 80), restored, |m, ev| update(m, 1, ev))
    restored == checkpoint and finished == played and records(finished) == records(played)
}

## Oracle: seven hard drops from seed 1 produce 84 points before the first clock tick.
## Rendering, restoring or inspecting the result must not perform any host effects.
expect {
    completed = records(over_game)
    Str.contains(completed, "\"run_schema\":\"id.run/v1\"") and
        Str.contains(completed, "\"ranked\":true") and
        Str.contains(completed, "\"score\":84") and
        Str.contains(completed, "\"leaderboard_eligible\":true") and
        Str.contains(completed, "\"cohort\":\"default\"") and
        Str.contains(completed, "\"provenance\":\"self_reported\"") and
        Str.contains(completed, "\"ticks\":0") and
        Str.contains(records(played), "\"ranked\":false") and
        records(restore(snapshot(over_game))) == completed
}

# Quarter fixes: pause freezes ticks/actions and round-trips; clock stops
# when over/paused; next deals a fresh well only after game over.
expect run(1, ["p", "tick", "tick", "x", "a"]).px == run(1, ["p"]).px and run(1, ["p", "tick", "tick", "x", "a"]).ticks == 0 and run(1, ["p", "tick", "tick", "x", "a"]).score == 0 and Str.contains(run(1, ["p", "x"]).notice, "PAUSED") and run(1, ["p", "p", "tick"]).ticks == 1
expect restore(snapshot(run(1, ["p"]))) == run(1, ["p"]) and Str.contains(wants(run(1, ["p"])), "\"subscribe\":[]") and Str.contains(wants(over_game), "\"subscribe\":[]")
expect update(over_game, 1, "next") == { ..init(2), notice: "Next well — new seed. Clear 15 lines to win." } and run(1, ["next"]).phase == "play" and run(1, ["next"]).score == 0 and Str.contains(run(1, ["next"]).notice, "Next unlocks") and Str.contains(view(run(1, ["p"])), "PAUSED") and Str.contains(view(run(1, ["p"])), "Buttons: [Resume] [Hint] [Reset]")

# Arcade pass: every button label works exactly as typed, bracketed or
# capitalised, and word aliases drive the same commands.
expect update(init(1), 1, "<") == run(1, ["a"]) and update(init(1), 1, ">") == run(1, ["d"]) and update(init(1), 1, "Turn") == run(1, ["w"]) and update(init(1), 1, "Down").py == 1 and update(init(1), 1, "Drop") == run(1, ["x"])
expect update(init(1), 1, "[DROP]") == run(1, ["x"]) and update(init(1), 1, "[Left]") == run(1, ["a"]) and update(init(1), 1, "[Turn]").rot == 1 and run(1, ["RIGHT+"]).held == "right" and run(1, ["RIGHT+"]).px == 3
expect run(1, ["Pause"]).held == "pause" and run(1, ["Pause", "Resume"]).held == "" and Str.contains(run(1, ["Pause", "[resume]"]).notice, "Resumed") and Str.contains(run(1, ["Resume"]).notice, "Not paused")
expect run(1, ["Hint"]).px == 2 and run(1, ["Hint"]).score == 0 and Str.contains(run(1, ["Hint"]).notice, "column 1 is lowest") and Str.contains(run(1, ["hint"]).notice, "15 lines to win")
expect run(5, ["x", "x", "Reset"]).seed == 5 and run(5, ["x", "x", "Reset"]).score == 0 and run(5, ["x", "x", "Reset"]).phase == "play"

# No silent rejections: unknown, empty, host events and blocked moves all
# leave the game untouched but say why.
expect Str.contains(run(1, ["bogus"]).notice, "Unknown command") and run(1, ["bogus"]).px == 2 and run(1, ["bogus"]).score == 0 and Str.contains(run(1, [""]).notice, "Empty command") and Str.contains(run(1, ["[bogus]"]).notice, "Unknown command")
expect Str.contains(update(init(1), 1, "{\"cap\":\"presence\"}").notice, "Ignored host event") and update(init(1), 1, "{\"cap\":\"presence\"}").px == 2
expect run(1, ["a", "a", "a"]).px == 0 and Str.contains(run(1, ["a", "a", "a"]).notice, "Blocked on the left") and Str.contains(run(1, ["d", "d", "d"]).notice, "Blocked on the right")
expect run(2, ["w", "d", "d", "d", "d", "d", "Turn"]).rot == 1 and Str.contains(run(2, ["w", "d", "d", "d", "d", "d", "Turn"]).notice, "no room to turn")
expect run(1, List.repeat("s", 13)).py == 12 and Str.contains(run(1, List.repeat("s", 13)).notice, "Already landed")
expect Str.contains(view(run(1, List.repeat("x", 6))), "DANGER: HIGH") and grade_of(over_game) == "F"

# Clearing a line reports the points and progress toward the goal.
clear_start : Model
clear_start = restore("pI0300I-00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001110000000000000000000000200000000000000000007")

expect clear_start.lines == 0 and clear_start.phase == "play" and update(clear_start, 1, "[Drop]").lines == 1 and update(clear_start, 1, "[Drop]").score == 126 and Str.contains(update(clear_start, 1, "[Drop]").notice, "Cleared 1 line(s) for 100 points — 1/15")

# Win to completion: at 14 lines one more clear reaches the 15-line goal,
# grades the run, stops the clock, and Next/Reset preserve the setup rule.
win_start : Model
win_start = restore("pI0300I-00000014003000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001110000000000000000000000200000000000000000007")

won_game : Model
won_game = update(win_start, 1, "[Drop]")

expect win_start.lines == 14 and win_start.phase == "play" and won_game.phase == "won" and won_game.lines == 15 and won_game.score == 3326 and grade_of(won_game) == "A"
expect Str.contains(view(won_game), "YOU WIN") and Str.contains(view(won_game), "lines 15/15") and Str.contains(view(won_game), "Buttons: [Next] [Reset] [Hint]") and Str.contains(wants(won_game), "\"subscribe\":[]")
expect Str.contains(records(won_game), "\"summary\":\"Won: 3326 points, 15 lines\"") and Str.contains(records(won_game), "\"outcome\":\"finished\"")
expect Str.contains(update(won_game, 1, "Drop").notice, "already won") and update(won_game, 1, "[Next]").seed == 8 and update(won_game, 1, "[Next]").phase == "play" and update(won_game, 1, "Reset").seed == 7 and update(won_game, 1, "Reset").score == 0
expect restore(snapshot(won_game)) == won_game

# Legacy snapshots (154 chars, no notice suffix) still restore exactly,
# and a notice round-trips through the additive suffix.
expect {
    legacy_played = restore("pI0200I-00030012002806000000750000000000000000000000000000000000000000000000000000000000000000000000000000000001110545252388378670462200000000000000000005")
    legacy_played.score == 2806 and legacy_played.lines == 12 and legacy_played.notice == "" and snapshot(legacy_played) == "pI0200I-00030012002806000000750000000000000000000000000000000000000000000000000000000000000000000000000000000001110545252388378670462200000000000000000005"
}
expect restore(snapshot(run(1, ["bogus"]))) == run(1, ["bogus"])
