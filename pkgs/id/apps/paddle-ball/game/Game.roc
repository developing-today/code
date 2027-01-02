import lib.RocJson
import rng.Rng
import lib.RocText
import primitives.OptionalCap
import primitives.Cohort

# Paddle Ball: first to five points on a 40 by 20 court. The left paddle
# stands in column 1 and the right one in column 38, each four rows tall.
# On every host tick the ball moves one column and one row on the diagonal,
# bouncing off the top and bottom walls. A paddle that meets the ball aims
# the return: its top half sends the ball up, its bottom half down, so
# where you meet the ball is the skill. A ball that gets past a paddle
# scores for the other side and is served again from the centre toward the
# side that lost the point. Every point raises the level and quickens the
# tick clock (100ms down to 60ms), and the view calls out match point and
# an exposed paddle in danger.
#
# The declared button row is the command set: [Up] [Down] [Right-Up]
# [Right-Down] [CPU] [Pause] [Help] [Reset] while playing, [Resume] while
# paused, [Rematch] when the match is over. The same words typed in the
# text box or Quake terminal do the same thing (case-insensitively for the
# common forms), as do the legacy keys "w"/"s" (left), "i"/"k" (right),
# "^"/"v", arrow keys, "c" (CPU toggle), "p"/"pause"/"resume", "help"/"?",
# and "reset"/"rematch"/"next". "cpu on"/"solo" and "cpu off"/"versus"/"2p"
# pick the mode outright; "easy"/"normal"/"hard" set how often the CPU
# paddle steps (every 3rd / 2nd / every tick). Setup commands work while
# paused and after the match, and a rematch keeps the CPU mode and
# difficulty instead of silently dropping them. Unknown or blocked
# commands are answered with a note line, never silence. A click on a
# court row moves the paddle on that half to centre on it, and
# "time.tick" events (or "tick") advance the ball.
#
# ABI drift audit (2026-12-26): pure Roc game module exposing `Game.program`
# with the 8-callback `init`/`update`/`view`/`layout`/`records`/`wants`/
# `snapshot`/`restore` contract matching `pkgs/id/examples/roc-world/ABI.md`
# and `pkgs/id/examples/roc-web-wasm/ABI.md` (distinct from the 3-callback
# stdio ABI in `pkgs/id/examples/roc-stdio/platform.roc`); no direct host
# FFI exports and zero drift.

Model : {
    refused_caps : List(Str),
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
    ## CPU cadence: 0 easy (every 3rd tick), 1 normal (alternate), 2 hard.
    difficulty : U64,
    ## Feedback note code (see note_text); 0 means no note. Set by unknown
    ## or blocked commands and by setup changes, cleared by the next valid
    ## command, and left alone by host ticks so it stays readable.
    note : U64,
    wave : U64,
    total_left : U64,
    endless : Bool,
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
    { refused_caps: [], seed: seed, rng: rng, left_top: 8, right_top: 8, x: centre_x, y: centre_y, rightward: Bool.True, downward: rng % 2 == 1, left_score: 0, right_score: 0, ticks: 0, cpu: Bool.True, paused: Bool.False, show_help: Bool.False, difficulty: 1, note: 0, wave: 1, total_left: 0, endless: Bool.False }
}

over : Model -> Bool
over = |model| model.left_score >= winning_score or model.right_score >= winning_score

## A rematch is a fresh match with the same seed, but the player's setup
## survives it: CPU mode and difficulty are kept, not reset to defaults.
rematch : Model -> Model
rematch = |model| { ..init(model.seed), cpu: model.cpu, difficulty: model.difficulty }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps }
        }
    } else {
        { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "" {
        model
    } else if trimmed == "reset" or trimmed == "Reset" or trimmed == "RESET" or trimmed == "rematch" or trimmed == "Rematch" or trimmed == "next" or trimmed == "Next" or trimmed == "again" {
        rematch(model)
    } else if trimmed == "endless" or trimmed == "Endless" or trimmed == "ENDLESS" {
        if model.left_score >= winning_score {
            next = Rng.step(model.rng)
            next_diff = if model.difficulty < 2 { model.difficulty + 1 } else { 2 }
            {
                ..model,
                rng: next,
                x: centre_x,
                y: centre_y,
                rightward: Bool.True,
                downward: next % 2 == 1,
                left_score: 0,
                right_score: 0,
                difficulty: next_diff,
                wave: model.wave + 1,
                total_left: model.total_left + model.left_score,
                endless: Bool.True,
                note: 0,
            }
        } else {
            { ..model, endless: !model.endless, note: 0 }
        }
    } else if trimmed == "help" or trimmed == "Help" or trimmed == "HELP" or trimmed == "?" {
        { ..model, show_help: !model.show_help, note: 0 }
    } else if trimmed == "c" or trimmed == "C" or trimmed == "cpu" or trimmed == "CPU" {
        if model.cpu {
            { ..model, cpu: Bool.False, show_help: Bool.False, note: 5 }
        } else {
            { ..model, cpu: Bool.True, show_help: Bool.False, note: 4 }
        }
    } else if trimmed == "cpu on" or trimmed == "solo" or trimmed == "Solo" {
        { ..model, cpu: Bool.True, show_help: Bool.False, note: 4 }
    } else if trimmed == "cpu off" or trimmed == "versus" or trimmed == "Versus" or trimmed == "2p" {
        { ..model, cpu: Bool.False, show_help: Bool.False, note: 5 }
    } else if trimmed == "easy" or trimmed == "Easy" {
        { ..model, difficulty: 0, show_help: Bool.False, note: 6 }
    } else if trimmed == "normal" or trimmed == "Normal" {
        { ..model, difficulty: 1, show_help: Bool.False, note: 7 }
    } else if trimmed == "hard" or trimmed == "Hard" {
        { ..model, difficulty: 2, show_help: Bool.False, note: 8 }
    } else if trimmed == "p" or trimmed == "P" {
        if over(model) { { ..model, note: 3 } } else { { ..model, paused: !model.paused, note: 0 } }
    } else if trimmed == "pause" or trimmed == "Pause" or trimmed == "PAUSE" {
        if over(model) { { ..model, note: 3 } } else { { ..model, paused: Bool.True, note: 0 } }
    } else if trimmed == "resume" or trimmed == "Resume" or trimmed == "RESUME" {
        if over(model) { { ..model, note: 3 } } else { { ..model, paused: Bool.False, note: 0 } }
    } else if over(model) {
        blocked(model, trimmed, 3)
    } else if model.paused {
        blocked(model, trimmed, 2)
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

## A play command that arrives while paused or after the match is answered
## with a note saying why nothing moved. Host events stay silent: the tick
## clock and pointer presses are not the player asking for anything.
blocked : Model, Str, U64 -> Model
blocked = |model, trimmed, note|
    match RocJson.decode(trimmed) {
        Ok(doc) =>
            if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
                model
            } else if is_click_release(doc) {
                { ..model, note: note }
            } else {
                model
            }

        Err(_) => { ..model, note: note }
    }

key : Model, Str -> Model
key = |model, k|
    if k == "tick" or k == "Tick" {
        tick({ ..model, note: 0 })
    } else if k == "w" or k == "W" or k == "up" or k == "Up" or k == "UP" or k == "left-up" or k == "^" or k == "\u(1b)[A" {
        { ..model, left_top: raise(model.left_top), show_help: Bool.False, note: 0 }
    } else if k == "s" or k == "S" or k == "down" or k == "Down" or k == "DOWN" or k == "left-down" or k == "v" or k == "\u(1b)[B" {
        { ..model, left_top: lower(model.left_top), show_help: Bool.False, note: 0 }
    } else if k == "i" or k == "I" or k == "right-up" or k == "Right-Up" or k == "RIGHT-UP" {
        { ..model, right_top: raise(model.right_top), show_help: Bool.False, note: 0 }
    } else if k == "k" or k == "K" or k == "right-down" or k == "Right-Down" or k == "RIGHT-DOWN" {
        { ..model, right_top: lower(model.right_top), show_help: Bool.False, note: 0 }
    } else {
        { ..model, note: 1 }
    }

## Solo CPU: while the ball travels right, step the right paddle toward
## the ball's row at the difficulty cadence — easy every 3rd tick, normal
## alternate ticks, hard every tick. Beatable on easy/normal, relentless
## on hard; manual i/k still overrides between steps.
cpu_step : Model -> Model
cpu_step = |model| {
    interval = if model.difficulty == 0 { 3 } else if model.difficulty == 2 { 1 } else { 2 }
    if model.cpu and model.rightward and model.ticks % interval == 0 {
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
}

raise : U64 -> U64
raise = |top| if top == 0 { 0 } else { top - 1 }

lower : U64 -> U64
lower = |top| if top >= lowest_top { lowest_top } else { top + 1 }

is_click_release : RocJson -> Bool
is_click_release = |doc|
    RocJson.get_string_or(doc, "type", "") == "pointer"
        and RocJson.get_string_or(doc, "event", "") == "release"
        and RocJson.get_string_or(doc, "button", "") == "primary"
        and RocJson.get_bool_or(doc, "is_click", Bool.False)

## A click-classified primary release on a court row (screen rows 1-20)
## centres the paddle on that half of the court on the row. A click off
## the court rows is answered with a note; presses and drags stay silent.
click : Model, RocJson -> Model
click = |model, doc| {
    cx = RocJson.get_number_u64_or(doc, "x", 255)
    cy = RocJson.get_number_u64_or(doc, "y", 255)
    if !is_click_release(doc) {
        model
    } else if cy < 1 or cy > height {
        { ..model, note: 9 }
    } else {
        row = cy - 1
        raised = if row < 2 { 0 } else { row - 2 }
        top = if raised > lowest_top { lowest_top } else { raised }
        if cx < centre_x {
            { ..model, left_top: top, show_help: Bool.False, note: 0 }
        } else {
            { ..model, right_top: top, show_help: Bool.False, note: 0 }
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
        if scored.left_score >= winning_score and model.endless {
            next = Rng.step(model.rng)
            next_diff = if model.difficulty < 2 { model.difficulty + 1 } else { 2 }
            {
                ..scored,
                rng: next,
                x: centre_x,
                y: centre_y,
                rightward: Bool.True,
                downward: next % 2 == 1,
                left_score: 0,
                right_score: 0,
                difficulty: next_diff,
                wave: model.wave + 1,
                total_left: model.total_left + scored.left_score,
                endless: Bool.True,
            }
        } else {
            scored
        }
    } else {
        next = Rng.step(model.rng)
        { ..scored, rng: next, x: centre_x, y: centre_y, rightward: side == "right", downward: next % 2 == 1 }
    }
}

difficulty_text : U64 -> Str
difficulty_text = |difficulty|
    if difficulty == 0 { "easy" } else if difficulty == 2 { "hard" } else { "normal" }

note_text : U64 -> Str
note_text = |note|
    if note == 1 {
        "Unknown command. Buttons/keys: Up Down Right-Up Right-Down CPU Pause Help Reset; or type help."
    } else if note == 2 {
        "Paused - Resume to play. Setup (CPU, easy/normal/hard) and Reset still work."
    } else if note == 3 {
        "Match over - Rematch (or reset/next) starts a new match with the same CPU/difficulty setup."
    } else if note == 4 {
        "CPU on: right paddle is computer-controlled (I/K still overrides). cpu off for two players."
    } else if note == 5 {
        "CPU off: two players, I/K move the right paddle. cpu on for solo play."
    } else if note == 6 {
        "Difficulty easy: CPU steps every 3rd tick."
    } else if note == 7 {
        "Difficulty normal: CPU steps on alternate ticks."
    } else if note == 8 {
        "Difficulty hard: CPU steps every tick. Good luck."
    } else if note == 9 {
        "Click a court row (1-20) to centre that half's paddle on it."
    } else {
        ""
    }

## Escalation: every point scored raises the level and quickens the tick
## clock from 100ms toward a 60ms floor.
level : Model -> U64
level = |model| model.left_score + model.right_score + 1

pace_ms : Model -> U64
pace_ms = |model| {
    pace = (model.left_score + model.right_score) * 6
    base = 100 - (if pace > 40 { 40 } else { pace })
    wave_drop = if model.wave <= 1 { 0 } else { (model.wave - 1) * 8 }
    if base > 30 + wave_drop { base - wave_drop } else { 30 }
}

## The score line, goal/status/hint lines, the court (paddles #, ball O,
## the net : on even rows), any feedback note, then the declared button
## row - whose labels are exactly the commands the text box accepts.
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
    high = if model.left_score > model.right_score { model.left_score } else { model.right_score }
    low = if model.left_score > model.right_score { model.right_score } else { model.left_score }
    danger_left = !finished and !model.rightward and model.x <= 6 and !covers(model.left_top, model.y)
    danger_right = !finished and model.rightward and model.x >= 33 and !covers(model.right_top, model.y)
    banner = if model.left_score >= winning_score {
        "*** LEFT WINS ${high.to_str()}-${low.to_str()} *** "
    } else if model.right_score >= winning_score {
        "*** RIGHT WINS ${high.to_str()}-${low.to_str()} *** "
    } else if model.left_score == winning_score - 1 and model.right_score == winning_score - 1 {
        "MATCH POINT both - next point wins! "
    } else if model.left_score == winning_score - 1 {
        "MATCH POINT left! "
    } else if model.right_score == winning_score - 1 {
        "MATCH POINT right! "
    } else if danger_left {
        "DANGER: left paddle exposed! "
    } else if danger_right {
        "DANGER: right paddle exposed! "
    } else {
        ""
    }
    direction = if model.rightward { "ball -> right" } else { "ball <- left" }
    cpu_label = if model.cpu { "CPU on (${difficulty_text(model.difficulty)})" } else { "CPU off (2P)" }
    status = "\n${banner}Goal: first to 5 | Level ${level(model).to_str()} | pace ${pace_ms(model).to_str()}ms | ${direction} | ${cpu_label}"
    hint = if finished {
        "\nNext: [Rematch] keeps CPU/difficulty setup; change it first with [CPU] or easy/normal/hard."
    } else if model.paused {
        "\nHint: paused - [Resume] to play; setup commands and [Reset] still work."
    } else {
        "\nHint: top half of the paddle aims up, bottom half down; click your half to align."
    }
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
    note_line = if model.note == 0 { "" } else { "\n! ${note_text(model.note)}" }
    help_line = if model.show_help { "\nHelp: first to 5; each point quickens the pace. W/S/arrows/^/v or [Up]/[Down] left paddle; I/K or [Right-Up]/[Right-Down] right; click a half to align. C/[CPU] toggles CPU, cpu on/off and easy/normal/hard set the opponent, P/[Pause]/[Resume] pause, ?/[Help] help, reset/[Reset]/rematch starts again keeping CPU/difficulty. Same words work in the text box/terminal." } else { "" }
    buttons = if finished {
        "[Rematch] [CPU] [Help]"
    } else if model.paused {
        "[Resume] [CPU] [Help] [Reset]"
    } else {
        "[Up] [Down] [Right-Up] [Right-Down] [CPU] [Pause] [Help] [Reset]"
    }
    "${head}${status}${hint}${court}${note_line}${help_line}\nControls: ${buttons}  W/S left, I/K right, C CPU, P pause, ? help, T=${model.ticks.to_str()}"
}

columns : List(U64)
columns = List.map_with_index(List.repeat("", 40), |_z, i| i)

rows : List(U64)
rows = List.map_with_index(List.repeat("", 20), |_z, i| i)

## The ball moves on the host's tick clock while active and unpaused.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.paused or over(model) {
        "{}"
    } else {
        "{\"v\":1,\"subscribe\":[\"time.tick:${pace_ms(model).to_str()}\"],\"requests\":[]}"
    }

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 0 { "easy" } else if m.difficulty == 1 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |model| {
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
            { key: "cpu", value: RocJson.Bool(model.cpu) },
            { key: "difficulty", value: RocJson.String(difficulty_text(model.difficulty)) },
            { key: "level", value: RocJson.Number(level(model).to_str()) },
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
## as twenty digits each, CPU flag (byte 62), and optional pause flag
## (byte 63). Legacy snapshots (62-64 bytes) restore exactly as before,
## with normal difficulty, no note, and help closed. Only when difficulty,
## help, or the feedback note differ from those defaults does the snapshot
## grow: an explicit pause digit (byte 63) plus a two-digit tail packing
## difficulty * 30 + (help ? 15 : 0) + note, for 66 bytes total. A default
## state therefore snapshots byte-identically to the legacy form.
snapshot : Model -> Str
snapshot = |model| {
    right = if model.rightward "1" else "0"
    down = if model.downward "1" else "0"
    cpu_digit = if model.cpu "1" else "0"
    tail = model.difficulty * 30 + (if model.show_help { 15 } else { 0 }) + model.note
    pause_digit = if model.paused "1" else "0"
    pause_tail = if tail != 30 {
        "${pause_digit}${RocText.zero_pad(tail, 2)}"
    } else if model.paused {
        "1"
    } else {
        ""
    }
    core = "${RocText.zero_pad(model.left_top, 2)}${RocText.zero_pad(model.right_top, 2)}${RocText.zero_pad(model.x, 2)}${RocText.zero_pad(model.y, 2)}${right}${down}${model.left_score.to_str()}${model.right_score.to_str()}${RocText.zero_pad(model.ticks, 10)}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}${cpu_digit}${pause_tail}"
    if model.endless or model.wave > 1 or model.total_left > 0 {
        e_flag = if model.endless { "1" } else { "0" }
        "${core}|E${e_flag}:${model.wave.to_str()}:${model.total_left.to_str()}"
    } else {
        core
    }
}

## A snapshot is only taken back if play could leave it: paddles and ball
## on the court, the ball off the edge columns while play goes on, and at
## most one side at five points. Anything else restores a new game.
restore : Str -> Model
restore = |raw_text| {
    split = Str.split_on(raw_text, "|E")
    text = List.get(split, 0) ?? raw_text
    has_e = List.len(split) == 2
    e_parts = Str.split_on(List.get(split, 1) ?? "", ":")
    e_flag_str = List.get(e_parts, 0) ?? ""
    e_flag_ok = e_flag_str == "0" or e_flag_str == "1"
    e_flag = has_e and e_flag_str == "1"
    e_wave_res = U64.from_str(List.get(e_parts, 1) ?? "")
    e_total_res = U64.from_str(List.get(e_parts, 2) ?? "")
    e_wave = match e_wave_res { Ok(v) => v, Err(_) => 0 }
    e_total = match e_total_res { Ok(v) => v, Err(_) => 0 }
    e_ok = if !has_e {
        List.len(split) == 1
    } else {
        List.len(e_parts) == 3
            and e_flag_ok
            and (match e_wave_res { Ok(v) => v >= 1 and v <= 999, Err(_) => Bool.False })
            and (match e_total_res { Ok(v) => v <= 999999, Err(_) => Bool.False })
            and (e_flag or e_wave > 1 or e_total > 0)
    }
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
    pause_digit = if List.len(bytes) == 64 or List.len(bytes) == 66 { digit_at(bytes, 63) } else { 0 }
    pause_ok = pause_digit <= 1 and (pause_digit == 0 or playing)
    tail = if List.len(bytes) == 66 { number_at(bytes, 64, 2) } else { 30 }
    difficulty = if tail >= 60 { 2 } else if tail >= 30 { 1 } else { 0 }
    tail_rest = tail - difficulty * 30
    show_help = tail_rest >= 15
    note = if show_help { tail_rest - 15 } else { tail_rest }
    tail_ok = tail <= 89 and note <= 9 and (List.len(bytes) != 66 or (tail != 30 and digit_at(bytes, 64) <= 9 and digit_at(bytes, 65) <= 9))
    shape_ok = (List.len(bytes) == 62 or List.len(bytes) == 63 or List.len(bytes) == 64 or List.len(bytes) == 66) and left_top <= lowest_top and right_top <= lowest_top and right <= 1 and down <= 1 and rng != 0 and cpu_digit <= 1 and pause_ok and tail_ok
    if !e_ok or !shape_ok or !scores_ok or !ball_ok {
        init(0)
    } else {
        { refused_caps: [], seed: seed, rng: rng, left_top: left_top, right_top: right_top, x: x, y: y, rightward: right == 1, downward: down == 1, left_score: left_score, right_score: right_score, ticks: ticks, cpu: cpu_digit == 1, paused: pause_digit == 1, show_help: show_help, difficulty: difficulty, note: note, wave: if has_e { e_wave } else { 1 }, total_left: if has_e { e_total } else { 0 }, endless: e_flag }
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
expect view(init(3)) == "left 0 right 0\nGoal: first to 5 | Level 1 | pace 100ms | ball -> right | CPU on (normal)\nHint: top half of the paddle aims up, bottom half down; click your half to align.\n                    :                   \n                                        \n                    :                   \n                                        \n                    :                   \n                                        \n                    :                   \n                                        \n #                  :                 # \n #                                    # \n #                  O                 # \n #                                    # \n                    :                   \n                                        \n                    :                   \n                                        \n                    :                   \n                                        \n                    :                   \n                                        \nControls: [Up] [Down] [Right-Up] [Right-Down] [CPU] [Pause] [Help] [Reset]  W/S left, I/K right, C CPU, P pause, ? help, T=0"

# Paddles move one row per key and stop at the walls.
expect run(3, ["w"]).left_top == 7 and run(3, ["s"]).left_top == 9
expect run(3, ["i", "i"]).right_top == 6 and run(3, ["k"]).right_top == 9
expect run(3, List.repeat("w", 12)).left_top == 0 and run(3, List.repeat("k", 12)).right_top == 16
# Unknown commands are answered, not swallowed; the next valid command
# clears the note, and host ticks leave it readable. (Was: silent no-op.)
expect run(3, ["x"]).note == 1 and Str.contains(view(run(3, ["x"])), "Unknown command") and run(3, ["x", "w"]).note == 0 and run(3, ["x", tick_ev, tick_ev]).note == 1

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
expect update(left_win, 0, tick_ev) == left_win and update(left_win, 1, "w").note == 3 and update(left_win, 1, "w").left_score == 5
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
expect update(init(3), 1, click_release("2", "0")).note == 9 and update(init(3), 1, click_release("2", "0")).left_top == 8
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
        and update(paused, 1, "tick").note == 2
        and update(paused, 1, tick_ev) == paused
        and update(paused, 1, "w").note == 2 and update(paused, 1, "w").left_top == paused.left_top
        and update(paused, 1, click_release("2", "5")).note == 2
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
        and update(left_win, 1, "pause").note == 3
}

# Lane EP: every declared button label is a working command, typed words
# match the deck, and the legacy [^]/[v] and uppercase keys are no longer
# dead. Setup (CPU mode + difficulty) survives pause, match end, and
# rematch instead of being silently dropped by reset.
expect run(3, ["Up"]).left_top == 7 and run(3, ["Down"]).left_top == 9
expect run(3, ["Right-Up"]).right_top == 7 and run(3, ["Right-Down"]).right_top == 9
expect run(3, ["^"]).left_top == 7 and run(3, ["v"]).left_top == 9
expect run(3, ["W"]).left_top == 7 and run(3, ["S"]).left_top == 9 and run(3, ["I"]).right_top == 7 and run(3, ["K"]).right_top == 9
expect !run(3, ["CPU"]).cpu and run(3, ["Pause"]).paused and !run(3, ["Pause", "Resume"]).paused
expect run(3, ["Help"]).show_help and run(3, ["tick", "Reset"]) == init(3)
expect Str.contains(view(init(3)), "[Up] [Down] [Right-Up] [Right-Down] [CPU] [Pause] [Help] [Reset]")
expect Str.contains(view(left_win), "*** LEFT WINS 5-4 ***") and Str.contains(view(left_win), "[Rematch] [CPU] [Help]")
expect {
    setup = run(3, ["cpu off", "hard", "tick", "tick"])
    again = update(setup, 1, "rematch")
    paused_setup = run(3, ["pause", "cpu off", "easy"])
    !setup.cpu and setup.difficulty == 2 and run(3, ["hard"]).note == 8
    and !again.cpu and again.difficulty == 2 and again.left_score == 0 and again.ticks == 0
    and paused_setup.paused and !paused_setup.cpu and paused_setup.difficulty == 0
    and Str.contains(view(setup), "CPU off (2P)")
}

# Difficulty is a real CPU cadence: at tick 1 only hard steps toward a
# ball above the paddle; normal steps on alternate ticks, easy every 3rd.
expect {
    base = { ..init(3), x: 20, y: 0, right_top: 8, ticks: 1 }
    hard = update({ ..base, difficulty: 2 }, 0, "tick")
    normal_odd = update(base, 0, "tick")
    normal_even = update({ ..base, ticks: 2 }, 0, "tick")
    easy_odd = update({ ..base, difficulty: 0 }, 0, "tick")
    hard.right_top == 7 and normal_odd.right_top == 8
    and normal_even.right_top == 7 and easy_odd.right_top == 8
}

# Win AND lose played to completion, then the next match: left wins the
# autoplay match 5-4, the solo left player loses 4-5 to the CPU, both
# endings offer a rematch that keeps the setup chosen at the end screen.
expect {
    won = left_win
    lost = List.fold(List.repeat("", 283), init(3), |m, _z| solo_step(m))
    won_next = update(update(update(won, 1, "cpu off"), 1, "hard"), 1, "Rematch")
    lost_next = update(lost, 1, "next")
    over(won) and won.left_score == 5 and Str.contains(records(won), "\"outcome\":\"left\"")
    and over(lost) and lost.right_score == 5 and Str.contains(records(lost), "\"summary\":\"right wins 5-4\"")
    and Str.contains(view(lost), "*** RIGHT WINS 5-4 ***")
    and !won_next.cpu and won_next.difficulty == 2 and won_next.left_score == 0 and !over(won_next)
    and lost_next.cpu and lost_next.left_score == 0 and lost_next.right_score == 0 and !over(lost_next)
    and update(lost, 1, "Down").note == 3
}

# Snapshot tail: difficulty/help/note round-trip in the 66-byte form,
# legacy 62-byte snapshots still restore (CPU off, normal, no note), and
# a forged non-canonical tail is rejected.
expect {
    fancy = { ..init(3), difficulty: 2, note: 1, show_help: Bool.True, paused: Bool.True }
    legacy62 = restore("08082010110000000000000000000000324680928300000000000000000003")
    restore(snapshot(fancy)) == fancy
    and List.len(Str.to_utf8(snapshot(fancy))) == 66
    and !legacy62.cpu and legacy62.difficulty == 1 and legacy62.note == 0 and legacy62.x == 20
    and restore("${snapshot(init(3))}030") == init(0)
    and restore(snapshot(run(3, ["hard"]))) == run(3, ["hard"])
}

# Endless mode auto-advances past a 5-point set win without stopping, banking points, escalating CPU difficulty & ball pace.
expect {
    e0 = update(init(3), 1, "endless")
    near_win = { ..e0, left_score: 4, right_score: 2 }
    w2 = score(near_win, "left")
    restored = restore(snapshot(w2))
    e0.endless
        and !over(w2)
        and w2.wave == 2
        and w2.total_left == 5
        and w2.difficulty == 2
        and pace_ms(w2) < pace_ms(init(3))
        and restored == w2
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:100 in wants without crashing,
# and records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_active = init(1)
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = { ..init(1), difficulty: 0 }
    m_norm = { ..init(1), difficulty: 1 }
    m_hard = { ..init(1), difficulty: 2 }
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Regression (P4-I2): malformed or out-of-bounds |E snapshot suffixes fail closed to init(0).
expect {
    base = snapshot(init(3))
    restore("${base}|Egarbage") == init(0)
        and restore("${base}|E1:999999:999999999") == init(0)
        and restore("${base}|E2:1:0") == init(0)
        and restore("${base}|E0:1:0") == init(0)
}
