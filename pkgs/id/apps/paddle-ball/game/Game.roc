import lib.RocJson
import rng.Rng
import lib.RocText

# Two players, a ball and two paddles on a 40 by 20 court, first to five
# points. The left paddle stands in column 1 and the right one in column
# 38, each four rows tall. On every host tick the ball moves one column and
# one row on the diagonal, bouncing off the top and bottom walls. A paddle
# that meets the ball sends it back: off its top row the ball goes up, off
# its bottom row down, and off its middle rows in a direction drawn from the
# seeded generator. A ball that gets past a paddle scores for the other
# side and is served again from the centre toward the side that lost the
# point.
#
# Inputs: "w"/"s" (or up/down, buttons [^]/[v]) move the left paddle,
# "i"/"k" the right one, "c" toggles a CPU opponent on the right
# paddle for solo play (it tracks the ball on alternate ticks while
# the ball comes its way; manual i/k still overrides), a
# click on a court row moves the paddle on that half to centre on it, and
# "time.tick" events (or "tick") advance the ball. "p"/"pause"/"resume"
# toggles pause, "help"/"?" toggles controls help, and "reset" starts again.

Model : {
    seed : U64,
    rng : U64,
    left_top : U64,
    right_top : U64,
    x : U64,
    y : U64,
    rightward : Bool,
    downward : Bool,
    left_score : U64,
    right_score : U64,
    ticks : U64,
    cpu : Bool,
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

paddle_len : U64
paddle_len = 4

## The lowest a paddle's top row can go.
lowest_top : U64
lowest_top = 16

left_column : U64
left_column = 1

right_column : U64
right_column = 38

centre_x : U64
centre_x = 20

centre_y : U64
centre_y = 10

winning_score : U64
winning_score = 5

## The tick count a snapshot can hold; the count stops there.
tick_cap : U64
tick_cap = 9999999999

init : U64 -> Model
init = |seed| {
    start = if seed == 0 { 2685821657736338717 } else { seed }
    rng = Rng.step(start)
    { seed: seed, rng: rng, left_top: 8, right_top: 8, x: centre_x, y: centre_y, rightward: Bool.True, downward: rng % 2 == 1, left_score: 0, right_score: 0, ticks: 0, cpu: Bool.True, paused: Bool.False, show_help: Bool.False }
}

over : Model -> Bool
over = |model| model.left_score >= winning_score or model.right_score >= winning_score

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
                    click(model, doc)
                }

            Err(_) => key(model, trimmed)
        }
    }
}

key : Model, Str -> Model
key = |model, k|
    if k == "tick" {
        tick(model)
    } else if k == "c" or k == "cpu" {
        { ..model, cpu: !model.cpu, show_help: Bool.False }
    } else if k == "w" or k == "up" or k == "\u(1b)[A" {
        { ..model, left_top: raise(model.left_top), show_help: Bool.False }
    } else if k == "s" or k == "down" or k == "\u(1b)[B" {
        { ..model, left_top: lower(model.left_top), show_help: Bool.False }
    } else if k == "i" or k == "right-up" {
        { ..model, right_top: raise(model.right_top), show_help: Bool.False }
    } else if k == "k" or k == "right-down" {
        { ..model, right_top: lower(model.right_top), show_help: Bool.False }
    } else {
        model
    }

## Solo CPU: while the ball travels right, step the right paddle
## toward the ball's row on alternate ticks — beatable, not parked.
cpu_step : Model -> Model
cpu_step = |model|
    if model.cpu and model.rightward and model.ticks % 2 == 0 {
        if model.y < model.right_top + 1 {
            { ..model, right_top: raise(model.right_top) }
        } else if model.y > model.right_top + 2 {
            { ..model, right_top: lower(model.right_top) }
        } else {
            model
        }
    } else {
        model
    }

raise : U64 -> U64
raise = |top| if top == 0 { 0 } else { top - 1 }

lower : U64 -> U64
lower = |top| if top >= lowest_top { lowest_top } else { top + 1 }

## A click-classified primary release on a court row (screen rows 1-20)
## centres the paddle on that half of the court on the row.
click : Model, RocJson -> Model
click = |model, doc| {
    is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
    is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
    cx = RocJson.get_number_u64_or(doc, "x", 255)
    cy = RocJson.get_number_u64_or(doc, "y", 255)
    if !is_click or cy < 1 or cy > height {
        model
    } else {
        row = cy - 1
        raised = if row < 2 { 0 } else { row - 2 }
        top = if raised > lowest_top { lowest_top } else { raised }
        if cx < centre_x {
            { ..model, left_top: top, show_help: Bool.False }
        } else {
            { ..model, right_top: top, show_help: Bool.False }
        }
    }
}

covers : U64, U64 -> Bool
covers = |top, row| row >= top and row < top + paddle_len

## Move the ball one step, bouncing it off the walls and the paddles, and
## score a point when it gets past a paddle.
tick : Model -> Model
tick = |raw_model| {
    model = cpu_step(raw_model)
    ticks = if model.ticks >= tick_cap tick_cap else model.ticks + 1
    down = if model.downward { model.y != height - 1 } else { model.y == 0 }
    ny = if down { model.y + 1 } else { model.y - 1 }
    moved = { ..model, ticks: ticks, downward: down }
    if model.rightward {
        nx = model.x + 1
        if nx == right_column and covers(model.right_top, ny) {
            bounce({ ..moved, y: ny, rightward: Bool.False }, ny - model.right_top)
        } else if nx >= width - 1 {
            score({ ..moved, x: nx, y: ny }, "left")
        } else {
            { ..moved, x: nx, y: ny }
        }
    } else {
        nx = model.x - 1
        if nx == left_column and covers(model.left_top, ny) {
            bounce({ ..moved, y: ny, rightward: Bool.True }, ny - model.left_top)
        } else if nx == 0 {
            score({ ..moved, x: nx, y: ny }, "right")
        } else {
            { ..moved, x: nx, y: ny }
        }
    }
}

## Where the ball meets the paddle aims the return: upper two rows send
## it up, lower two send it down. Skill, not a coin flip.
bounce : Model, U64 -> Model
bounce = |model, offset| { ..model, downward: offset >= 2 }

## Score for `side`; unless that wins the game, serve again from the centre
## toward the side that lost the point.
score : Model, Str -> Model
score = |model, side| {
    scored = if side == "left" {
        { ..model, left_score: model.left_score + 1 }
    } else {
        { ..model, right_score: model.right_score + 1 }
    }
    if over(scored) {
        scored
    } else {
        next = Rng.step(model.rng)
        { ..scored, rng: next, x: centre_x, y: centre_y, rightward: side == "right", downward: next % 2 == 1 }
    }
}

## The score line, the court (paddles #, ball O, the net : on even rows),
## then the keys and the tick count.
view : Model -> Str
view = |model| {
    winner = if model.left_score >= winning_score {
        " winner=left"
    } else if model.right_score >= winning_score {
        " winner=right"
    } else {
        ""
    }
    paused_note = if model.paused { " PAUSED" } else { "" }
    head = "left ${model.left_score.to_str()} right ${model.right_score.to_str()}${winner}${paused_note}"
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
                        "O"
                    } else if c == left_column and covers(model.left_top, r) {
                        "#"
                    } else if c == right_column and covers(model.right_top, r) {
                        "#"
                    } else if c == centre_x and r % 2 == 0 {
                        ":"
                    } else {
                        " "
                    }
                    "${acc}${ch}"
                },
            )
            "${text}\n${line}"
        },
    )
    cpu_label = if model.cpu { "CPU on" } else { "CPU off" }
    pause_line = if model.paused { "\nPAUSED  [Resume] P/resume  [Reset] reset  [Help] ?" } else { "" }
    help_line = if model.show_help { "\nHelp: W/S or arrows move left paddle; I/K right; C toggles CPU; click half to align; first to 5; P pause; ? help; reset restarts." } else { "" }
    "${head}${court}${pause_line}${help_line}\nControls: [^][v] W/S left, I/K right, [C] ${cpu_label}, P pause, ? help, reset, first to 5, T=${model.ticks.to_str()}"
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
        pace = (model.left_score + model.right_score) * 6
        ms = 100 - (if pace > 40 { 40 } else { pace })
        "{\"v\":1,\"subscribe\":[\"time.tick:${ms.to_str()}\"],\"requests\":[]}"
    }

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |model| {
    winner = if model.left_score >= winning_score {
        "left"
    } else if model.right_score >= winning_score {
        "right"
    } else {
        ""
    }
    outcome = if winner == "" "in_progress" else winner
    high = if model.left_score > model.right_score model.left_score else model.right_score
    low = if model.left_score > model.right_score model.right_score else model.left_score
    summary = if winner == "" {
        "In progress (left ${model.left_score.to_str()}, right ${model.right_score.to_str()})"
    } else {
        "${winner} wins ${high.to_str()}-${low.to_str()}"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "scores", value: RocJson.Object([{ key: "left", value: RocJson.Number(model.left_score.to_str()) }, { key: "right", value: RocJson.Number(model.right_score.to_str()) }]) },
            { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
            { key: "paused", value: RocJson.Bool(model.paused) },
            { key: "winner", value: RocJson.String(winner) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("paddle-ball") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array([RocJson.String("left"), RocJson.String("right")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: both paddles' top rows, the ball's column and
## row as two digits each, its directions (1 for right and down), both
## scores, the ticks as ten digits, then the generator state and the seed
## as twenty digits each, CPU flag (byte 62), and optional pause flag (byte 63).
snapshot : Model -> Str
snapshot = |model| {
    right = if model.rightward "1" else "0"
    down = if model.downward "1" else "0"
    cpu_digit = if model.cpu "1" else "0"
    pause_tail = if model.paused "1" else ""
    "${RocText.zero_pad(model.left_top, 2)}${RocText.zero_pad(model.right_top, 2)}${RocText.zero_pad(model.x, 2)}${RocText.zero_pad(model.y, 2)}${right}${down}${model.left_score.to_str()}${model.right_score.to_str()}${RocText.zero_pad(model.ticks, 10)}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}${cpu_digit}${pause_tail}"
}

## A snapshot is only taken back if play could leave it: paddles and ball
## on the court, the ball off the edge columns while play goes on, and at
## most one side at five points. Anything else restores a new game.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    left_top = number_at(bytes, 0, 2)
    right_top = number_at(bytes, 2, 2)
    x = number_at(bytes, 4, 2)
    y = number_at(bytes, 6, 2)
    right = digit_at(bytes, 8)
    down = digit_at(bytes, 9)
    left_score = digit_at(bytes, 10)
    right_score = digit_at(bytes, 11)
    ticks = number_at(bytes, 12, 10)
    rng = number_at(bytes, 22, 20)
    seed = number_at(bytes, 42, 20)
    scores_ok = left_score <= winning_score and right_score <= winning_score and (left_score < winning_score or right_score < winning_score)
    playing = left_score < winning_score and right_score < winning_score
    ball_ok = x < width and y < height and (!playing or (x >= 1 and x <= right_column))
    cpu_digit = if List.len(bytes) >= 63 { digit_at(bytes, 62) } else { 0 }
    pause_digit = if List.len(bytes) == 64 { digit_at(bytes, 63) } else { 0 }
    pause_ok = pause_digit <= 1 and (pause_digit == 0 or playing)
    shape_ok = (List.len(bytes) == 62 or List.len(bytes) == 63 or List.len(bytes) == 64) and left_top <= lowest_top and right_top <= lowest_top and right <= 1 and down <= 1 and rng != 0 and cpu_digit <= 1 and pause_ok
    if !shape_ok or !scores_ok or !ball_ok {
        init(0)
    } else {
        { seed: seed, rng: rng, left_top: left_top, right_top: right_top, x: x, y: y, rightward: right == 1, downward: down == 1, left_score: left_score, right_score: right_score, ticks: ticks, cpu: cpu_digit == 1, paused: pause_digit == 1, show_help: Bool.False }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "paddle-ball attempted to encode an invalid or oversized JSON value"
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

expect snapshot(init(3)) == "080820101100000000000000000000003246809283000000000000000000031"
expect view(init(3)) == "left 0 right 0\n                    :                   \n                                        \n                    :                   \n                                        \n                    :                   \n                                        \n                    :                   \n                                        \n #                  :                 # \n #                                    # \n #                  O                 # \n #                                    # \n                    :                   \n                                        \n                    :                   \n                                        \n                    :                   \n                                        \n                    :                   \n                                        \nControls: [^][v] W/S left, I/K right, [C] CPU on, P pause, ? help, reset, first to 5, T=0"

# Paddles move one row per key and stop at the walls.
expect run(3, ["w"]).left_top == 7 and run(3, ["s"]).left_top == 9
expect run(3, ["i", "i"]).right_top == 6 and run(3, ["k"]).right_top == 9
expect run(3, List.repeat("w", 12)).left_top == 0 and run(3, List.repeat("k", 12)).right_top == 16
expect run(3, ["x"]) == init(3)

# A host tick and the manual fallback advance the same step, whatever the
# host's timestamps say.
expect run(3, ["tick"]) == run(3, [tick_ev])
expect run(3, ["tick", "tick"]) == run(3, [tick_ev, "{\"cap\":\"time.tick\",\"now\":99000,\"interval\":5000}"])
expect snapshot(run(3, List.repeat("tick", 18))) == "081238101000000000001800000000003246809283000000000000000000031"
expect snapshot(run(3, List.repeat("tick", 60))) == "080724131110000000006003458978961873255618000000000000000000031"

## A test player: the left paddle follows the ball on every other tick
## while the ball comes its way, the right one on every third.
toward : Model, Str -> Str
toward = |model, side| {
    top = if side == "left" { model.left_top } else { model.right_top }
    if model.y < top + 1 {
        if side == "left" { "w" } else { "i" }
    } else if model.y > top + 2 {
        if side == "left" { "s" } else { "k" }
    } else {
        ""
    }
}

auto_step : Model -> Model
auto_step = |model| {
    lefted = if !model.rightward and model.ticks % 2 == 0 { update(model, 1, toward(model, "left")) } else { model }
    righted = if lefted.rightward and lefted.ticks % 3 == 0 { update(lefted, 2, toward(lefted, "right")) } else { lefted }
    update(righted, 0, tick_ev)
}

autoplay : U64, U64 -> Model
autoplay = |seed, steps| List.fold(List.repeat("", steps), init(seed), |m, _z| auto_step(m))

left_win : Model
left_win = autoplay(3, 247)

right_win : Model
right_win = autoplay(4, 283)

expect left_win.left_score == 5 and left_win.right_score == 4 and snapshot(left_win) == "101039091054000000017506030330755079789651000000000000000000031"
expect right_win.left_score == 5 and right_win.right_score == 4 and snapshot(right_win) == "110639091154000000017509534092787191253880000000000000000000041"
expect Str.contains(view(left_win), "left 5 right 4 winner=left") and Str.contains(view(left_win), "CPU on") and Str.contains(view(left_win), "T=175")
expect Str.contains(records(left_win), "\"summary\":\"left wins 5-4\"")
expect Str.contains(records(right_win), "\"outcome\":\"left\"")
expect Str.contains(records(init(3)), "\"summary\":\"In progress (left 0, right 0)\"")
expect update(left_win, 0, tick_ev) == left_win and update(left_win, 1, "w") == left_win
expect update(left_win, 1, "reset") == init(3)

# Snapshots round-trip, and states play could not leave restore a new game.
expect restore(snapshot(init(3))) == init(3)
expect restore(snapshot(autoplay(3, 100))) == autoplay(3, 100)
expect restore(snapshot(left_win)) == left_win
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect restore("17082010110000000000000000000000324680928300000000000000000003") == init(0)
expect restore("08083910110000000000000000000000324680928300000000000000000003") == init(0)
expect restore("08082010115500000000000000000000324680928300000000000000000003") == init(0)

## Clicks on a court row move the paddle on that half of the court.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":2,\"y\":5}"

expect update(init(3), 1, click_release("2", "5")).left_top == 2
expect update(init(3), 1, click_release("30", "20")).right_top == 16
expect update(init(3), 1, click_release("30", "1")).right_top == 0
expect update(init(3), 1, click_release("2", "0")) == init(3)
expect update(init(3), 1, press_at) == init(3)

# Resume from a mid-game checkpoint: the rest of the game plays out the
# same as the game played straight through.
expect {
    restored = restore(snapshot(autoplay(3, 120)))
    finished = List.fold(List.repeat("", 247 - 120), restored, |m, _z| auto_step(m))
    finished == left_win and records(finished) == records(left_win)
}

# Lane QU: solo CPU opponent + button/arrow words. CPU tracks the ball
# on alternate ticks while it travels right; toggling off parks it again.
expect !run(3, ["c"]).cpu and run(3, ["c", "c"]).cpu and init(3).cpu
expect run(3, ["up"]).left_top == 7 and run(3, ["down"]).left_top == 9
expect {
    solo = List.fold(List.repeat("tick", 6), init(3), |m, _| update(m, 1, "tick"))
    solo.cpu and solo.right_top > 8
}
expect restore(snapshot(run(3, ["c"]))) == run(3, ["c"])

## Solo completion (lane QJ): CPU on by default, so with no human on the
## right keys a tracking left paddle still finishes a real match, and
## the tick clock has quickened to 60ms by the last point.
solo_step : Model -> Model
solo_step = |model| {
    lefted = if !model.rightward and model.ticks % 2 == 0 { update(model, 1, toward(model, "left")) } else { model }
    update(lefted, 0, tick_ev)
}

expect {
    solo = List.fold(List.repeat("", 283), init(3), |m, _z| solo_step(m))
    mid = List.fold(List.repeat("", 260), init(3), |m, _z| solo_step(m))
    solo.left_score == 4 and solo.right_score == 5 and over(solo)
    and wants(solo) == "{}"
    and Str.contains(wants(mid), "time.tick:60")
}

# Oracle: pause freezes ticks/keys/clicks, drops time.tick subscription,
# round-trips via 64-byte snapshot, rejects invalid/forged pause flag, and help toggles cleanly.
expect {
    running = run(3, ["tick", "tick"])
    paused = update(running, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    helped = update(paused, 1, "help")
    closed = update(helped, 1, "?")
    p_snap = snapshot(paused)
    bad_digit = "${snapshot(running)}2"
    forged_won = snapshot({ ..left_win, paused: Bool.True })
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 1, tick_ev) == paused
        and update(paused, 1, "w") == paused
        and update(paused, 1, click_release("2", "5")) == paused
        and wants(paused) == "{}"
        and Str.contains(wants(running), "time.tick:100")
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
        and restore(forged_won) == init(0)
        and update(paused, 1, "reset") == init(3)
        and update(left_win, 1, "pause") == left_win
}
