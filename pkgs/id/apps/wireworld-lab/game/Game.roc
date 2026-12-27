import lib.RocJson
import lib.Pointer
import rng.Rng

# Wireworld Lab: a 24 by 12 circuit board on the Wireworld rules. Each cell is
# empty, a conductor, an electron head or an electron tail. On every tick a
# head becomes a tail, a tail becomes a conductor, and a conductor becomes a
# head when one or two of its eight neighbours are heads. Cells are row-major
# indices; the board is a byte list (0 empty, 1 conductor, 2 head, 3 tail).

Command : [Reset, Restart, Hint, Step(U64), Paint(U64, U8), Line(U64, U64), Cycle(U64), Probe(U64), Load(U64), Next, Invalid]

Model : {
    seed : U64,
    preset : U64,
    cells : List(U8),
    tick : U64,
    probe : U64,
    trace : List(U8),
    history : List(Str),
    level : U64,
    banked : U64,
    outcome : U64,
    pulses_seen : U64,
    hint : Bool,
    legacy : Bool,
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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

width : U64
width = 24

height : U64
height = 12

size : U64
size = 288

no_probe : U64
no_probe = 288

trace_limit : U64
trace_limit = 48

help_line : Str
help_line = "Controls: step N, wire|head|tail|erase X Y, line X1 Y1 X2 Y2, cycle X Y, probe X Y, load blank|wire|clock|diode, clear, hint, next, restart, reset"

## Declared button row for the default-controls deck: every label is itself a
## text command, so buttons and terminal accept exactly the same commands.
button_row : Str
button_row = "[step] [step 10] [hint] [next] [restart]"

## Presets: a name, its rows ('.' empty, '#' conductor, 'H' head, 't' tail)
## and the cell the probe starts on.
Preset : { name : Str, rows : List(Str), probe : U64 }

presets : List(Preset)
presets = [
    { name: "blank", rows: [], probe: no_probe },
    { name: "wire", rows: [
        "........................",
        ".tH####################.",
    ], probe: 1 * 24 + 21 },
    { name: "clock", rows: [
        "........................",
        ".##tH####...............",
        ".#......##############..",
        ".########...............",
    ], probe: 2 * 24 + 20 },
    { name: "diode", rows: [
        "........................",
        ".........##.............",
        ".tH#######.###########..",
        ".........##.............",
        "........................",
        ".........##.............",
        ".##########.#########Ht.",
        ".........##.............",
    ], probe: 2 * 24 + 19 },
]

init : U64 -> Model
init = |seed| {
    base = load_preset({ seed: seed, preset: 0, cells: List.repeat(0, size), tick: 0, probe: no_probe, trace: [], history: [], level: 1, banked: 0, outcome: 0, pulses_seen: 0, hint: Bool.False, legacy: Bool.False }, seed % List.len(presets))
    { ..base, history: [] }
}

## Loading a preset replaces the board, restarts the clock and the probe.
load_preset : Model, U64 -> Model
load_preset = |model, index| {
    preset = List.get(presets, index) ?? { name: "blank", rows: [], probe: no_probe }
    cells = List.map_with_index(List.repeat(0, size), |_zero, i| {
        row = Str.to_utf8(List.get(preset.rows, i / width) ?? "")
        cell_of_char(List.get(row, i % width) ?? 46)
    })
    { ..model, preset: index, cells: cells, tick: 0, probe: preset.probe, trace: [], outcome: 0, pulses_seen: 0 }
}

cell_of_char : U8 -> U8
cell_of_char = |ch| if ch == 35 { 1 } else if ch == 72 { 2 } else if ch == 116 { 3 } else { 0 }

char_of_cell : U8 -> U8
char_of_cell = |cell| if cell == 1 { 35 } else if cell == 2 { 72 } else if cell == 3 { 116 } else { 46 }

## Outcome codes: 0 playing, 1 won, 2 lost. A won/lost arcade challenge is
## terminal: board commands are refused (no state change) until hint, load,
## next, restart or reset. Legacy (version-1 restored) labs never block, so
## their recorded histories replay exactly as they did before the arcade pass.
blocked : Model -> Bool
blocked = |model| model.outcome != 0 and !model.legacy

## Latch a win the moment an edit meets the goal (the blank build goal).
settle : Model -> Model
settle = |model| if model.outcome == 0 and goal_met(model) { { ..model, outcome: 1 } } else { model }

## Next challenge: after a win the score is banked and the level (and with it
## the goal target) escalates; otherwise it is a plain skip at the same level.
advance : Model -> Model
advance = |model|
    if model.outcome == 1 {
        load_preset({ ..model, banked: score(model), level: model.level + 1 }, (model.preset + 1) % List.len(presets))
    } else {
        load_preset(model, (model.preset + 1) % List.len(presets))
    }

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    next = match parse_command(raw) {
        Reset => init(model.seed)
        Restart => load_preset(model, model.preset)
        Hint => { ..model, hint: !model.hint }
        Step(n) => if blocked(model) { model } else { step_many(model, n) }
        Paint(index, cell) => if blocked(model) { model } else { settle(paint(model, index, cell)) }
        Line(from, to) => if blocked(model) { model } else { settle(line(model, from, to)) }
        Cycle(index) => if blocked(model) { model } else { settle(paint(model, index, (cell_at(model.cells, index) + 1) % 4)) }
        Probe(index) => if blocked(model) or index == model.probe { model } else { { ..model, probe: index, trace: [], pulses_seen: 0 } }
        Load(index) => load_preset(model, index)
        Next => advance(model)
        Invalid => model
    }
    command = canonical(raw)
    if command == "reset" {
        next
    } else if next != model or command == "restart" {
        { ..next, history: List.append(model.history, command) }
    } else {
        next
    }
}

## The canonical text of an accepted command, as kept in the history.
canonical : Str -> Str
canonical = |raw| match parse_command(raw) {
    Reset => "reset"
    Restart => "restart"
    Hint => "hint"
    Step(n) => "step ${n.to_str()}"
    Paint(index, cell) => "${paint_word(cell)} ${xy(index)}"
    Line(from, to) => "line ${xy(from)} ${xy(to)}"
    Cycle(index) => "cycle ${xy(index)}"
    Probe(index) => "probe ${xy(index)}"
    Load(index) => "load ${(List.get(presets, index) ?? { name: "blank", rows: [], probe: no_probe }).name}"
    Next => "next"
    Invalid => ""
}

paint_word : U8 -> Str
paint_word = |cell| if cell == 1 { "wire" } else if cell == 2 { "head" } else if cell == 3 { "tail" } else { "erase" }

xy : U64 -> Str
xy = |index| "${(index % width).to_str()} ${(index / width).to_str()}"

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 400 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        head = List.get(args, 0) ?? ""
        count = List.len(args)
        if Str.starts_with(text, "{") {
            pointer(raw)
        } else if text == "reset" {
            Reset
        } else if text == "restart" {
            Restart
        } else if text == "hint" or text == "help" {
            Hint
        } else if head == "step" and count == 1 {
            Step(1)
        } else if head == "step" and count == 2 {
            n = parse_u64(List.get(args, 1) ?? "")
            if n >= 1 and n <= 100 { Step(n) } else { Invalid }
        } else if count == 3 and (head == "wire" or head == "head" or head == "tail" or head == "erase") {
            cell = if head == "wire" { 1 } else if head == "head" { 2 } else if head == "tail" { 3 } else { 0 }
            at(args, 1, |index| Paint(index, cell))
        } else if head == "cycle" and count == 3 {
            at(args, 1, |index| Cycle(index))
        } else if head == "probe" and count == 3 {
            at(args, 1, |index| Probe(index))
        } else if head == "line" and count == 5 {
            from = index_of(args, 1)
            to = index_of(args, 3)
            if from < size and to < size { Line(from, to) } else { Invalid }
        } else if head == "load" and count == 2 {
            name = List.get(args, 1) ?? ""
            match List.find_first(List.map_with_index(presets, |p, i| { name: p.name, i: i }), |p| p.name == name) {
                Ok(found) => Load(found.i)
                Err(_) => Invalid
            }
        } else if text == "next" {
            Next
        } else if text == "clear" {
            Load(0)
        } else {
            Invalid
        }
    }
}

at : List(Str), U64, (U64 -> Command) -> Command
at = |args, offset, make| {
    index = index_of(args, offset)
    if index < size { make(index) } else { Invalid }
}

index_of : List(Str), U64 -> U64
index_of = |args, offset| {
    x = parse_u64(List.get(args, offset) ?? "")
    y = parse_u64(List.get(args, offset + 1) ?? "")
    if x < width and y < height { y * width + x } else { size }
}

## A click-classified primary pointer release cycles the cell under it.
pointer : Str -> Command
pointer = |raw| match RocJson.decode(raw) {
    Ok(event) => {
        press = Pointer.read(event)
        valid = press.release and press.button == "primary" and press.is_click
        x = press.x
        y = press.y
        if valid and x < width and y < height { Cycle(y * width + x) } else { Invalid }
    }
    Err(_) => Invalid
}

paint : Model, U64, U8 -> Model
paint = |model, index, cell| {
    if index >= size or cell_at(model.cells, index) == cell {
        model
    } else {
        { ..model, cells: set_cell(model.cells, index, cell) }
    }
}

## A horizontal, vertical or 45-degree line of conductor, both ends included.
line : Model, U64, U64 -> Model
line = |model, from, to| {
    cells = line_cells(from, to)
    if List.len(cells) == 0 {
        model
    } else {
        { ..model, cells: List.fold(cells, model.cells, |acc, index| set_cell(acc, index, 1)) }
    }
}

line_cells : U64, U64 -> List(U64)
line_cells = |from, to| {
    fx = from % width
    fy = from / width
    tx = to % width
    ty = to / width
    dx = abs_diff(fx, tx)
    dy = abs_diff(fy, ty)
    if from >= size or to >= size or !(dx == 0 or dy == 0 or dx == dy) {
        []
    } else {
        count = max_u64(dx, dy) + 1
        List.map_with_index(List.repeat(0, count), |_zero, k| {
            x = if tx > fx { fx + k } else if tx < fx { fx - k } else { fx }
            y = if ty > fy { fy + k } else if ty < fy { fy - k } else { fy }
            y * width + x
        })
    }
}

## Advance up to n ticks, recording the probed cell after each one. Stops
## early at the winning or losing tick so a big step cannot overshoot the
## verdict (legacy labs keep stepping, as they always did).
step_many : Model, U64 -> Model
step_many = |model, n| List.fold(List.repeat(0, n), model, |m, _zero| if blocked(m) { m } else { step_once(m) })

step_once : Model -> Model
step_once = |model| {
    cells = tick_cells(model.cells)
    trace = if model.probe >= size { model.trace } else { keep_last(List.append(model.trace, cell_at(cells, model.probe)), trace_limit) }
    pulses_seen = if model.probe < size and cell_at(cells, model.probe) == 2 { model.pulses_seen + 1 } else { model.pulses_seen }
    ticked = { ..model, cells: cells, tick: model.tick + 1, trace: trace, pulses_seen: pulses_seen }
    if model.outcome == 0 and goal_met(ticked) {
        { ..ticked, outcome: 1 }
    } else if model.outcome == 0 and !model.legacy and ticked.tick >= budget(model) {
        { ..ticked, outcome: 2 }
    } else {
        ticked
    }
}

tick_cells : List(U8) -> List(U8)
tick_cells = |cells| List.map_with_index(cells, |cell, i|
    if cell == 2 {
        3
    } else if cell == 3 {
        1
    } else if cell == 1 {
        heads = head_neighbours(cells, i)
        if heads == 1 or heads == 2 { 2 } else { 1 }
    } else {
        0
    })

offsets : List({ dx : U64, dy : U64 })
offsets = [
    { dx: 0, dy: 0 }, { dx: 1, dy: 0 }, { dx: 2, dy: 0 },
    { dx: 0, dy: 1 }, { dx: 2, dy: 1 },
    { dx: 0, dy: 2 }, { dx: 1, dy: 2 }, { dx: 2, dy: 2 },
]

## Offsets are stored plus one so that unsigned arithmetic never wraps.
head_neighbours : List(U8), U64 -> U64
head_neighbours = |cells, i| {
    x = i % width
    y = i / width
    List.count_if(offsets, |o| {
        inside = x + o.dx >= 1 and x + o.dx <= width and y + o.dy >= 1 and y + o.dy <= height
        inside and cell_at(cells, (y + o.dy - 1) * width + (x + o.dx - 1)) == 2
    })
}

# --- views and records --------------------------------------------------------

preset_name : Model -> Str
preset_name = |model| (List.get(presets, model.preset) ?? { name: "blank", rows: [], probe: no_probe }).name

count_cells : Model, U8 -> U64
count_cells = |model, cell| List.count_if(model.cells, |c| c == cell)

board_rows : Model -> List(Str)
board_rows = |model| List.map_with_index(List.repeat(0, height), |_zero, row|
    bytes_to_str(List.map(List.sublist(model.cells, { start: row * width, len: width }), char_of_cell), ""))

trace_text : Model -> Str
trace_text = |model| bytes_to_str(List.map(model.trace, char_of_cell), "")

probe_text : Model -> Str
probe_text = |model|
    if model.probe >= size {
        "Probe off"
    } else {
        word = paint_word(cell_at(model.cells, model.probe))
        state = if word == "erase" { "empty" } else { word }
        "Probe ${xy(model.probe)}: ${state} · trace ${trace_text(model)}"
    }

## A deterministic digest of the board and the tick.
hash : Model -> U64
hash = |model| {
    pairs = List.map_with_index(model.cells, |cell, i| U64.bitwise_or(cell.to_u64(), U64.shl_wrap(i + 1, 8)))
    List.fold(pairs, Rng.step(U64.bitwise_xor(model.tick, 6364136223846793005)), |h, word| Rng.step(U64.bitwise_xor(h, word)))
}

## Pulses past the probe this challenge. Counted cumulatively, not from the
## 48-tick trace window, so an early pulse never ages out of the goal/score.
pulses : Model -> U64
pulses = |model| model.pulses_seen

## Escalation: each level asks for one more pulse (five more wire on blank).
goal_target : Model -> U64
goal_target = |model|
    if model.preset == 0 { 15 + 5 * model.level }
    else if model.preset == 2 { 2 + model.level }
    else { model.level }

## Tick budget for the challenge; the extra pulses of higher levels are
## funded at 20 ticks each, so the margin over a clean run keeps shrinking.
budget : Model -> U64
budget = |model|
    if model.preset == 0 { 30 }
    else if model.preset == 2 { 30 + 20 * model.level }
    else { 10 + 20 * model.level }

ticks_left : Model -> U64
ticks_left = |model| if model.tick < budget(model) { budget(model) - model.tick } else { 0 }

## Every preset is a challenge with a clear goal.
goal_text : Model -> Str
goal_text = |model|
    if model.preset == 0 { "Goal: build ${goal_target(model).to_str()}+ wire with an electron running (${count_cells(model, 1).to_str()}/${goal_target(model).to_str()} wire)" }
    else if model.preset == 2 { "Goal: clock ${goal_target(model).to_str()} pulses past the probe (${pulses(model).to_str()}/${goal_target(model).to_str()})" }
    else { "Goal: deliver ${goal_target(model).to_str()} electron(s) to the probe (${pulses(model).to_str()}/${goal_target(model).to_str()})" }

goal_met : Model -> Bool
goal_met = |model|
    if model.preset == 0 { count_cells(model, 1) >= goal_target(model) and count_cells(model, 2) >= 1 }
    else { pulses(model) >= goal_target(model) }

## 150 a pulse, 2 a wire cell, 500 for the win plus 10 a tick to spare,
## on top of whatever earlier levels banked.
score : Model -> U64
score = |model| model.banked + 150 * pulses(model) + 2 * count_cells(model, 1) + (if model.outcome == 1 { 500 + 10 * ticks_left(model) } else { 0 })

danger : Model -> Bool
danger = |model| model.outcome == 0 and (ticks_left(model) <= 10 or count_cells(model, 2) == 0)

hint_text : Model -> Str
hint_text = |model|
    if model.outcome != 0 { "Hint: next for the following challenge, restart to retry this one." }
    else if model.preset == 0 { "Hint: line 1 1 22 1 and line 1 3 22 3, then tail 1 1 and head 2 1 - the goal latches as soon as enough wire carries a head." }
    else if model.preset == 1 { "Hint: just step, the electron reaches the probe; for another pulse repaint tail 1 1 and head 2 1." }
    else if model.preset == 2 { "Hint: just step, the loop pulses past the probe every 14 ticks; do not erase the loop." }
    else { "Hint: the upper diode passes its electron, the lower one blocks; step, and repaint tail 1 2 / head 2 2 for another pulse." }

## Win/lose/danger feedback, always naming the way out.
status_text : Model -> Str
status_text = |model|
    if model.outcome == 1 { "WIN! ${goal_text(model)} done with ${ticks_left(model).to_str()} ticks to spare. next banks ${score(model).to_str()} pts and raises the level; restart retries." }
    else if model.outcome == 2 { "LOSE: out of ticks (${budget(model).to_str()}) before the goal. restart retries level ${model.level.to_str()}, next skips ahead." }
    else if count_cells(model, 2) == 0 { "DANGER: no electron running - paint a head next to a tail or wire, ${ticks_left(model).to_str()} ticks left." }
    else if ticks_left(model) <= 10 { "DANGER: only ${ticks_left(model).to_str()} ticks left - ${goal_text(model)}" }
    else { "${goal_text(model)} - ${ticks_left(model).to_str()} ticks left" }

view : Model -> Str
view = |model| {
    header = "WIREWORLD LAB  seed=${model.seed.to_str()}  ${preset_name(model)}  level ${model.level.to_str()}  tick ${model.tick.to_str()}/${budget(model).to_str()}  ${score(model).to_str()} pts"
    counts = "Heads ${count_cells(model, 2).to_str()} · Tails ${count_cells(model, 3).to_str()} · Wire ${count_cells(model, 1).to_str()}"
    hint = if model.hint { "${hint_text(model)}\n" } else { "" }
    "${header}\n${Str.join_with(board_rows(model), "\n")}\n${counts}\n${probe_text(model)}\n${status_text(model)}\n${hint}${help_line}\n${button_row}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |model| {
    probe = if model.probe >= size {
        RocJson.Null
    } else {
        RocJson.Object([
            { key: "x", value: RocJson.Number((model.probe % width).to_str()) },
            { key: "y", value: RocJson.Number((model.probe / width).to_str()) },
            { key: "state", value: RocJson.String(bytes_to_str([char_of_cell(cell_at(model.cells, model.probe))], ".")) },
        ])
    }
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("wireworld-lab") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "preset", value: RocJson.String(preset_name(model)) },
        { key: "width", value: RocJson.Number(width.to_str()) },
        { key: "height", value: RocJson.Number(height.to_str()) },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "board", value: RocJson.String(Str.join_with(board_rows(model), "")) },
        { key: "heads", value: RocJson.Number(count_cells(model, 2).to_str()) },
        { key: "tails", value: RocJson.Number(count_cells(model, 3).to_str()) },
        { key: "conductors", value: RocJson.Number(count_cells(model, 1).to_str()) },
        { key: "probe", value: probe },
        { key: "trace", value: RocJson.String(trace_text(model)) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "pulses", value: RocJson.Number(pulses(model).to_str()) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "banked", value: RocJson.Number(model.banked.to_str()) },
        { key: "budget", value: RocJson.Number(budget(model).to_str()) },
        { key: "ticks_left", value: RocJson.Number(ticks_left(model).to_str()) },
        { key: "goal_target", value: RocJson.Number(goal_target(model).to_str()) },
        { key: "danger", value: RocJson.Number(if danger(model) { "1" } else { "0" }) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("wireworld-lab") },
            { key: "result_kind", value: RocJson.String("sandbox") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(if model.outcome == 1 { "won" } else if model.outcome == 2 { "lost" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("level ${model.level.to_str()} tick ${model.tick.to_str()}/${budget(model).to_str()}, ${count_cells(model, 2).to_str()} electrons, ${score(model).to_str()} pts") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command. The board,
## tick and hash are stored too and must agree with a replay of the commands.
## Version 2 adds the legacy flag; version-1 snapshots (pre-arcade) restore
## as legacy labs whose histories replay unblocked, exactly as recorded.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("2") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "tick", value: RocJson.Number(model.tick.to_str()) },
    { key: "board", value: RocJson.String(Str.join_with(board_rows(model), "")) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
    { key: "legacy", value: RocJson.Number(if model.legacy { "1" } else { "0" }) },
]), "{}")

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        version = RocJson.get_number_u64_or(doc, "version", 0)
        legacy = version == 1 or RocJson.get_number_u64_or(doc, "legacy", 0) == 1
        fields_valid = List.all(["version", "seed", "history", "tick", "board", "hash"], |key| has_field(doc, key)) and (version == 1 or has_field(doc, "legacy"))
        numbers_valid = RocJson.has_number_u64(doc, "version") and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "tick") and (version == 1 or (RocJson.has_number_u64(doc, "legacy") and RocJson.get_number_u64_or(doc, "legacy", 2) <= 1))
        history = RocJson.get_strings_or(doc, "history", [])
        replay = List.fold(history, { model: { ..init(RocJson.get_number_u64_or(doc, "seed", 0)), legacy: legacy }, ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and (version == 1 or version == 2) and replay.ok and rebuilt.history == history and rebuilt.legacy == legacy and rebuilt.tick == RocJson.get_number_u64_or(doc, "tick", 0) and Str.join_with(board_rows(rebuilt), "") == RocJson.get_string_or(doc, "board", "") and hash(rebuilt).to_str() == RocJson.get_string_or(doc, "hash", "")
        if valid { rebuilt } else { init(0) }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------

cell_at : List(U8), U64 -> U8
cell_at = |cells, index| List.get(cells, index) ?? 0

set_cell : List(U8), U64, U8 -> List(U8)
set_cell = |cells, index, value| match List.set(cells, index, value) {
    Ok(next) => next
    Err(_) => cells
}

keep_last : List(U8), U64 -> List(U8)
keep_last = |items, limit| if List.len(items) > limit { List.drop_first(items, List.len(items) - limit) } else { items }

parse_u64 : Str -> U64
parse_u64 = |text| match U64.from_str(text) { Ok(n) => n Err(_) => 1000 }

abs_diff = |a, b| if a > b { a - b } else { b - a }
max_u64 = |a, b| if a > b { a } else { b }
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
has_array_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }

# --- deterministic test oracle ---------------------------------------------------

load : Str -> Model
load = |name| update(init(0), 0, "load ${name}")

run : Model, U64 -> Model
run = |model, n| step_many(model, n)

## Ticks after which the probe showed a head, within the stored trace.
head_ticks : Model -> List(U64)
head_ticks = |model| {
    first = model.tick - List.len(model.trace) + 1
    List.keep_if(List.map_with_index(model.trace, |cell, i| if cell == 2 { first + i } else { 0 }), |t| t != 0)
}

expect init(7) == init(7)
expect List.all(List.map_with_index(presets, |_p, i| i), |i| init(i).preset == i and init(i + 4).preset == i)
expect List.all(presets, |p| List.all(p.rows, |row| Str.count_utf8_bytes(row) == width) and List.len(p.rows) <= height)
expect count_cells(init(0), 0) == size and init(0).probe == no_probe

# The rules: heads age to tails, tails to wire, wire fires on one or two heads.
expect {
    one = paint(paint(paint(load("blank"), 25, 1), 26, 2), 49, 3)
    next = step_once(one)
    cell_at(next.cells, 25) == 2 and cell_at(next.cells, 26) == 3 and cell_at(next.cells, 49) == 1
}
expect {
    three = List.fold([0, 2, 48], paint(load("blank"), 25, 1), |m, i| paint(m, i, 2))
    two = List.fold([0, 2], paint(load("blank"), 25, 1), |m, i| paint(m, i, 2))
    cell_at(step_once(three).cells, 25) == 1 and cell_at(step_once(two).cells, 25) == 2
}
expect {
    corner = paint(paint(load("blank"), 0, 1), size - 1, 2)
    cell_at(step_once(corner).cells, 0) == 1 and cell_at(step_once(corner).cells, size - 2) == 0
}

# Presets behave as the README says.
expect {
    wire = run(load("wire"), 19)
    head_ticks(wire) == [19] and wire.tick == 19 and wire.outcome == 1 and run(wire, 5) == wire
}
expect head_ticks(run(load("clock"), 47)) == [16, 30, 44]
expect count_cells(run(load("clock"), 200), 2) == count_cells(run(load("clock"), 214), 2)
expect head_ticks(run(load("diode"), 40)) == [17]
expect {
    reverse = run(update(load("diode"), 0, "probe 3 6"), 40)
    head_ticks(reverse) == [] and List.len(reverse.trace) == 30 and reverse.outcome == 2 and reverse.tick == 30
}

# Drawing commands and the pointer.
expect {
    drawn = update(load("blank"), 0, "line 1 1 6 1")
    count_cells(drawn, 1) == 6 and drawn.history == ["line 1 1 6 1"]
}
expect count_cells(update(load("blank"), 0, "line 0 0 3 3"), 1) == 4
expect {
    lit = update(update(update(load("blank"), 0, "line 1 1 10 1"), 0, "tail 1 1"), 0, "head 2 1")
    probed = update(lit, 0, "probe 10 1")
    head_ticks(run(probed, 8)) == [8]
}
expect {
    tap = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":2}"
    once = update(load("blank"), 0, tap)
    cell_at(once.cells, 51) == 1 and cell_at(update(once, 0, tap).cells, 51) == 2 and (List.last(once.history) ?? "") == "cycle 3 2"
}

# Illegal input never changes state.
expect {
    base = load("clock")
    List.all([
        "", "nonsense", "step 0", "step 101", "step two", "wire 24 0", "wire 0 12", "wire 1 1",
        "erase 0 0", "line 0 0 5 2", "line 0 0 30 0", "probe 20 2", "load nowhere", "head 1",
        "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":false,\"x\":3,\"y\":2}",
    ], |cmd| update(base, 0, cmd) == base)
}

# Replay and snapshots: the same script gives the same hash, and a restored
# game continues exactly like the uninterrupted one.
script : List(Str)
script = ["load clock", "step 10", "line 20 2 20 8", "probe 20 8", "step 25", "erase 5 3", "STEP 7", "head 22 2"]

expect {
    a = List.fold(script, init(3), |m, cmd| update(m, 0, cmd))
    b = List.fold(script, init(3), |m, cmd| update(m, 0, cmd))
    hash(a) == hash(b) and a == b and (List.last(a.history) ?? "") == "head 22 2" and List.contains(a.history, "step 7")
}
expect {
    walk = List.fold(script, { model: init(3), ok: restore(snapshot(init(3))) == init(3) }, |acc, cmd| {
        next = update(acc.model, 0, cmd)
        { model: next, ok: acc.ok and restore(snapshot(next)) == next }
    })
    resumed = restore(snapshot(walk.model))
    walk.ok and hash(run(resumed, 30)) == hash(run(walk.model, 30))
}
expect update(List.fold(script, init(3), |m, cmd| update(m, 0, cmd)), 0, "reset") == init(3)
expect restore("not json") == init(0)
expect restore("{\"version\":1,\"seed\":2,\"history\":[],\"tick\":0,\"board\":\"\",\"hash\":\"0\"}") == init(0)
expect restore(snapshot(init(2))) == init(2) and init(2) != init(0)
# Challenges: goals, score, next preset.
expect goal_met(run(load("wire"), 19)) and score(run(load("wire"), 19)) >= 650
expect goal_met(run(load("clock"), 47)) and !goal_met(run(load("clock"), 20))
expect update(load("wire"), 0, "next").preset == 2 and restore(snapshot(update(load("wire"), 0, "next"))) == update(load("wire"), 0, "next")
expect Str.contains(view(run(load("wire"), 19)), "WIN!")

# Arcade pass: declared buttons are text commands, hint toggles, and a fresh
# restart is recorded rather than dead.
expect Str.contains(view(init(1)), "[step] [step 10] [hint] [next] [restart]")
expect List.all(["step", "step 10", "hint", "next", "restart"], |cmd| update(load("wire"), 0, cmd) != load("wire"))
expect {
    hinted = update(load("clock"), 0, "help")
    Str.contains(view(hinted), "Hint: just step") and (List.last(hinted.history) ?? "") == "hint" and update(hinted, 0, "hint").hint == Bool.False
}
expect {
    fresh = update(load("wire"), 0, "restart")
    fresh.tick == 0 and fresh.outcome == 0 and (List.last(fresh.history) ?? "") == "restart" and restore(snapshot(fresh)) == fresh
}

# Playing a win to completion: one big step stops at the winning tick, the
# verdict is terminal, next banks the score and escalates the target, and
# the harder clock challenge is then also played to its win.
expect {
    won = update(load("wire"), 0, "step 100")
    level2 = update(won, 0, "next")
    won2 = update(level2, 0, "step 100")
    won.outcome == 1 and won.tick == 19 and Str.contains(view(won), "WIN!")
        and update(won, 0, "step") == won and update(won, 0, "wire 0 0") == won
        and level2.preset == 2 and level2.level == 2 and level2.banked == score(won)
        and goal_target(level2) == 4 and budget(level2) == 70
        and won2.outcome == 1 and won2.tick == 58 and score(won2) > score(won)
        and restore(snapshot(won2)) == won2
}
# The blank build goal latches on the painting edit itself.
expect {
    built = List.fold(["line 1 1 22 1", "tail 1 1", "head 2 1"], load("blank"), |m, cmd| update(m, 0, cmd))
    built.outcome == 1 and built.tick == 0 and Str.contains(view(built), "WIN!")
}

# Playing a loss to completion: a dead circuit warns, the budget runs out,
# the verdict is terminal, and restart retries the same level.
expect {
    dead = update(load("wire"), 0, "erase 2 1")
    lost = update(dead, 0, "step 100")
    retried = update(lost, 0, "restart")
    Str.contains(view(dead), "DANGER: no electron")
        and lost.outcome == 2 and lost.tick == 30 and Str.contains(view(lost), "LOSE:")
        and update(lost, 0, "step") == lost and update(lost, 0, "head 2 1") == lost
        and retried.outcome == 0 and retried.tick == 0 and retried.level == 1 and retried.preset == 1
        and restore(snapshot(lost)) == lost
}
expect {
    nearly = run(load("blank"), 25)
    Str.contains(view(nearly), "DANGER:") and ticks_left(nearly) == 5 and danger(nearly)
}

# Legacy version-1 snapshots restore unblocked: a recorded step 100 on the
# wire replays past the win and the budget, pulses stay counted after the
# trace window slides past them, and the restored lab keeps stepping.
expect {
    legacy = update({ ..init(1), legacy: Bool.True }, 0, "step 100")
    doc = "{\"version\":1,\"seed\":1,\"history\":[\"step 100\"],\"tick\":100,\"board\":\"${Str.join_with(board_rows(legacy), "")}\",\"hash\":\"${hash(legacy).to_str()}\"}"
    legacy.tick == 100 and legacy.outcome == 1 and pulses(legacy) == 1 and goal_met(legacy)
        and restore(doc) == legacy and restore(snapshot(legacy)) == legacy
        and update(legacy, 0, "step").tick == 101
}
