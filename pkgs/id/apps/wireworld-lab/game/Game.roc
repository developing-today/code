import lib.RocJson
import lib.Pointer
import rng.Rng
import primitives.Cohort

# Wireworld Lab: a 24 by 12 circuit board on the Wireworld rules. Each cell is
# empty, a conductor, an electron head or an electron tail. On every tick a
# head becomes a tail, a tail becomes a conductor, and a conductor becomes a
# head when one or two of its eight neighbours are heads. Cells are row-major
# indices; the board is a byte list (0 empty, 1 conductor, 2 head, 3 tail).

## Invalid carries a notice code (see notice_text); code 0 is the silent
## pointer rejection (a non-click release is not a command attempt).
Command : [Reset, Restart, Hint, Step(U64), Paint(U64, U8), Line(U64, U64), Cycle(U64), Probe(U64), Load(U64), Next, Invalid(U64)]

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
    notice : U64,
    edits : U64,
    hint_used : Bool,
    run_ticks : U64,
    difficulty : Str,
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
    stdio_program = { init: init, update: |m, command| update(m, 0, command), view: view }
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
help_line = "Controls: step N, wire|erase X Y, head|tail X Y (source X 0-4 except blank), line X1 Y1 X2 Y2, cycle X Y, probe X Y, load blank|wire|clock|diode (fresh run), clear, hint (-100 pts once, caps grade), next (after WIN), restart (keeps level/banked, hint cost kept), reset"

## Declared button row for the default-controls deck: every label is itself a
## text command, so buttons and terminal accept exactly the same commands.
## State-aware: no dead buttons - step disappears after a verdict, and next
## only appears when it is unlocked (a win, or a legacy lab).
button_row : Model -> Str
button_row = |model|
    if model.legacy {
        "Buttons: [step] [step 10] [hint] [next] [restart] [load blank] [load wire] [load clock] [load diode]"
    } else if model.outcome == 1 {
        "Buttons: [next] [restart] [hint] [load blank] [load wire] [load clock] [load diode]"
    } else if model.outcome == 2 {
        "Buttons: [restart] [hint] [load blank] [load wire] [load clock] [load diode]"
    } else {
        "Buttons: [step] [step 10] [hint] [restart] [load blank] [load wire] [load clock] [load diode]"
    }

## Feedback notices: fixed texts by code, so a snapshot can only ever carry
## a code from this list, never forged display text. Rejections set a notice
## for free: no tick, no history entry, no score change.
notice_text : U64 -> Str
notice_text = |code|
    if code == 1 { "Unknown command - try hint." }
    else if code == 2 { "Wrong number of words for that command - try hint." }
    else if code == 3 { "step needs a whole number from 1 to 100." }
    else if code == 4 { "Coordinates off the board - X is 0 to 23, Y is 0 to 11." }
    else if code == 5 { "Unknown preset - load blank, wire, clock or diode." }
    else if code == 6 { "Command too long (400 bytes max) - nothing changed." }
    else if code == 7 { "Challenge over - board commands are refused; use next, restart or load." }
    else if code == 8 { "That cell already holds that - nothing changed." }
    else if code == 9 { "The probe is already on that cell - nothing changed." }
    else if code == 10 { "That line changes nothing - every cell is already wire." }
    else if code == 11 { "next is locked until a WIN - restart to retry, or load a fresh run." }
    else if code == 12 { "Electron injection is source-only - paint heads/tails at X 0 to 4 so they must travel to the target probe (blank is unrestricted)." }
    else if code == 13 { "Hint shown (-100 pts, grade capped at B this challenge)." }
    else if code == 14 { "Hint hidden (the cost is not refunded)." }
    else if code == 15 { "Loaded preset - fresh run at level 1, banked score cleared." }
    else if code == 16 { "Restarted - same preset, level and banked score kept." }
    else if code == 17 { "Banked - level up, next challenge." }
    else if code == 18 { "Probe moved - pulse count reset; goal pulses count only at the target probe." }
    else if code == 19 { "Probe set - on blank the goal is wire, pulses do not score." }
    else if code == 20 { "Advanced to the next preset (legacy lab)." }
    else if code == 21 { "Loaded preset (legacy lab keeps level and banked score)." }
    else if code == 22 { "Empty command - try hint." }
    else if code == 23 { "A line must be horizontal, vertical or 45 degrees." }
    else if code == 24 { "Hint shown (already paid for this challenge)." }
    else if code == 25 { "Hint shown." }
    else { "" }

max_notice : U64
max_notice = 25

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
    base = load_preset({ difficulty: "normal", seed: seed, preset: 0, cells: List.repeat(0, size), tick: 0, probe: no_probe, trace: [], history: [], level: 1, banked: 0, outcome: 0, pulses_seen: 0, hint: Bool.False, legacy: Bool.False, notice: 0, edits: 0, hint_used: Bool.False, run_ticks: 0 }, seed % List.len(presets))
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
    { ..model, preset: index, cells: cells, tick: 0, probe: preset.probe, trace: [], outcome: 0, pulses_seen: 0, hint: Bool.False, hint_used: Bool.False, edits: 0, run_ticks: 0, notice: 0 }
}

cell_of_char : U8 -> U8
cell_of_char = |ch| if ch == 35 { 1 } else if ch == 72 { 2 } else if ch == 116 { 3 } else { 0 }

char_of_cell : U8 -> U8
char_of_cell = |cell| if cell == 1 { 35 } else if cell == 2 { 72 } else if cell == 3 { 116 } else { 46 }

## The preset's own probe cell: the only cell where a pulse counts toward
## the goal or the score. Moving the probe is for watching timing; chasing
## an electron with it (or parking it beside a painted head) earns nothing.
target_probe : Model -> U64
target_probe = |model| (List.get(presets, model.preset) ?? { name: "blank", rows: [], probe: no_probe }).probe

## Painting a head/tail anywhere down the wire would let a player mint
## pulses a few ticks from the target probe (three cells away was enough)
## instead of delivering electrons from the source. On the delivery
## presets injection is source-only (the left edge, where every preset's
## electron starts and where a repeat pulse is repainted); blank is a
## build-it-yourself board and stays unrestricted, as do legacy labs.
injection_blocked : Model, U64 -> Bool
injection_blocked = |model, index| !model.legacy and model.preset != 0 and index % width > 4

## Outcome codes: 0 playing, 1 won, 2 lost. A won/lost arcade challenge is
## terminal: board commands are refused with a notice until hint, load,
## next, restart or reset. Legacy (version-1 restored) labs never block, so
## their recorded histories replay exactly as they did before the arcade pass.
blocked : Model -> Bool
blocked = |model| model.outcome != 0 and !model.legacy

## Latch a win the moment an edit meets the goal (blank, once it has run).
settle : Model -> Model
settle = |model| if model.outcome == 0 and goal_met(model) { { ..model, outcome: 1 } } else { model }

## Next challenge: after a win the score is banked and the level (and with it
## the goal target) escalates. Legacy labs advance to the next preset as
## they always did, but never bank score or raise the level - the
## pre-arcade lab had neither, and a fabricated or flag-flipped legacy
## snapshot must not become a progression farm.
advance : Model -> Model
advance = |model|
    if model.outcome == 1 and !model.legacy {
        load_preset({ ..model, banked: score(model), level: model.level + 1 }, (model.preset + 1) % List.len(presets))
    } else {
        load_preset(model, (model.preset + 1) % List.len(presets))
    }

## One command attempt: the resulting model, whether it was accepted (only
## accepted commands enter the history), and the feedback notice to show.
## Every rejection is free - no tick, no history, no score change - but it
## always says why. Anti-farming: load starts a fresh run (level 1, banked
## cleared) so the easiest preset cannot be replayed at a high level for
## banked points, next is locked until a win so presets cannot be
## skipped around to the easiest one, and restart keeps a paid hint paid
## (the knowledge survives the retry, so the cost and grade cap do too;
## only abandoning the run via load/reset clears it, with the banked
## score). Legacy labs keep the old freedoms so their recorded histories
## replay exactly, but they never bank or level (see advance).
attempt : Model, Str -> { model : Model, accepted : Bool, notice : U64 }
attempt = |model, raw| match parse_command(raw) {
    Reset => { model: init(model.seed), accepted: Bool.False, notice: 0 }
    Restart => { model: { ..load_preset(model, model.preset), hint_used: if model.legacy { Bool.False } else { model.hint_used } }, accepted: Bool.True, notice: 16 }
    Hint => {
        showing = !model.hint
        first = showing and !model.hint_used and model.outcome == 0
        notice = if !showing { 14 } else if first { 13 } else if model.outcome != 0 { 25 } else { 24 }
        { model: { ..model, hint: showing, hint_used: model.hint_used or first }, accepted: Bool.True, notice: notice }
    }
    Step(n) => if blocked(model) { reject(model, 7) } else { accept(step_many(model, n)) }
    Paint(index, cell) =>
        if blocked(model) { reject(model, 7) }
        else if cell_at(model.cells, index) == cell { reject(model, 8) }
        else if (cell == 2 or cell == 3) and injection_blocked(model, index) { reject(model, 12) }
        else { accept(settle({ ..paint(model, index, cell), edits: model.edits + 1 })) }
    Line(from, to) => {
        cells = line_cells(from, to)
        if blocked(model) { reject(model, 7) }
        else if List.len(cells) == 0 { reject(model, 23) }
        else if List.all(cells, |index| cell_at(model.cells, index) == 1) { reject(model, 10) }
        else { accept(settle({ ..line(model, from, to), edits: model.edits + 1 })) }
    }
    Cycle(index) => {
        cell = (cell_at(model.cells, index) + 1) % 4
        if blocked(model) { reject(model, 7) }
        else if (cell == 2 or cell == 3) and injection_blocked(model, index) { reject(model, 12) }
        else { accept(settle({ ..paint(model, index, cell), edits: model.edits + 1 })) }
    }
    Probe(index) =>
        if blocked(model) { reject(model, 7) }
        else if index == model.probe { reject(model, 9) }
        else { { model: { ..model, probe: index, trace: [], pulses_seen: 0 }, accepted: Bool.True, notice: if model.preset == 0 { 19 } else { 18 } } }
    Load(index) =>
        if model.legacy {
            { model: load_preset(model, index), accepted: Bool.True, notice: 21 }
        } else {
            { model: load_preset({ ..model, level: 1, banked: 0 }, index), accepted: Bool.True, notice: 15 }
        }
    Next =>
        if model.outcome == 1 { { model: advance(model), accepted: Bool.True, notice: 17 } }
        else if model.legacy { { model: advance(model), accepted: Bool.True, notice: 20 } }
        else { reject(model, 11) }
    Invalid(code) => if code == 0 { { model: model, accepted: Bool.False, notice: model.notice } } else { reject(model, code) }
}

accept : Model -> { model : Model, accepted : Bool, notice : U64 }
accept = |model| { model: model, accepted: Bool.True, notice: 0 }

reject : Model, U64 -> { model : Model, accepted : Bool, notice : U64 }
reject = |model, code| { model: model, accepted: Bool.False, notice: code }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    result = attempt(model, raw)
    history = if result.accepted { List.append(model.history, canonical(raw)) } else { result.model.history }
    { ..result.model, history: history, notice: result.notice }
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
    Invalid(_) => ""
}

paint_word : U8 -> Str
paint_word = |cell| if cell == 1 { "wire" } else if cell == 2 { "head" } else if cell == 3 { "tail" } else { "erase" }

xy : U64 -> Str
xy = |index| "${(index % width).to_str()} ${(index / width).to_str()}"

## Case-insensitive, tabs count as spaces, extra/missing words and every
## other malformed command get their own notice code instead of silence.
parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 400 {
        Invalid(6)
    } else {
        text = normalize_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        head = List.get(args, 0) ?? ""
        count = List.len(args)
        if Str.starts_with(text, "{") {
            pointer(raw)
        } else if text == "" {
            Invalid(22)
        } else if head == "reset" {
            if count == 1 { Reset } else { Invalid(2) }
        } else if head == "restart" {
            if count == 1 { Restart } else { Invalid(2) }
        } else if head == "hint" or head == "help" {
            if count == 1 { Hint } else { Invalid(2) }
        } else if head == "next" {
            if count == 1 { Next } else { Invalid(2) }
        } else if head == "clear" {
            if count == 1 { Load(0) } else { Invalid(2) }
        } else if head == "step" {
            if count == 1 {
                Step(1)
            } else if count == 2 {
                n = parse_u64(List.get(args, 1) ?? "")
                if n >= 1 and n <= 100 { Step(n) } else { Invalid(3) }
            } else {
                Invalid(2)
            }
        } else if head == "wire" or head == "head" or head == "tail" or head == "erase" {
            if count == 3 {
                cell = if head == "wire" { 1 } else if head == "head" { 2 } else if head == "tail" { 3 } else { 0 }
                at(args, 1, |index| Paint(index, cell))
            } else {
                Invalid(2)
            }
        } else if head == "cycle" {
            if count == 3 { at(args, 1, |index| Cycle(index)) } else { Invalid(2) }
        } else if head == "probe" {
            if count == 3 { at(args, 1, |index| Probe(index)) } else { Invalid(2) }
        } else if head == "line" {
            if count == 5 {
                from = index_of(args, 1)
                to = index_of(args, 3)
                if from < size and to < size { Line(from, to) } else { Invalid(4) }
            } else {
                Invalid(2)
            }
        } else if head == "load" {
            if count == 2 {
                name = List.get(args, 1) ?? ""
                match List.find_first(List.map_with_index(presets, |preset, i| { name: preset.name, i: i }), |preset| preset.name == name) {
                    Ok(found) => Load(found.i)
                    Err(_) => Invalid(5)
                }
            } else {
                Invalid(2)
            }
        } else {
            Invalid(1)
        }
    }
}

at : List(Str), U64, (U64 -> Command) -> Command
at = |args, offset, make| {
    index = index_of(args, offset)
    if index < size { make(index) } else { Invalid(4) }
}

index_of : List(Str), U64 -> U64
index_of = |args, offset| {
    x = parse_u64(List.get(args, offset) ?? "")
    y = parse_u64(List.get(args, offset + 1) ?? "")
    if x < width and y < height { y * width + x } else { size }
}

## A click-classified primary pointer release cycles the cell under it.
## A valid JSON event that is not a click stays silent (it is not a
## command attempt), but brace-led text that is not even JSON is junk
## typed at the terminal and gets the usual unknown-command notice.
pointer : Str -> Command
pointer = |raw| match RocJson.decode(raw) {
    Ok(event) => {
        press = Pointer.read(event)
        valid = press.release and press.button == "primary" and press.is_click
        x = press.x
        y = press.y
        if valid and x < width and y < height { Cycle(y * width + x) } else { Invalid(0) }
    }
    Err(_) => Invalid(1)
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
    pulses_seen = if model.probe == target_probe(model) and model.probe < size and cell_at(cells, model.probe) == 2 { model.pulses_seen + 1 } else { model.pulses_seen }
    run_ticks = if List.count_if(cells, |cell| cell == 2) >= 1 { model.run_ticks + 1 } else { 0 }
    ticked = { ..model, cells: cells, tick: model.tick + 1, trace: trace, pulses_seen: pulses_seen, run_ticks: run_ticks }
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

## Pulses past the target probe this challenge. Counted cumulatively, not from the
## 48-tick trace window, so an early pulse never ages out of the goal/score.
pulses : Model -> U64
pulses = |model| model.pulses_seen

## Escalation: each level asks for one more pulse (five more wire on blank,
## capped at 100 so the goal always fits the 288-cell board).
goal_target : Model -> U64
goal_target = |model|
    if model.preset == 0 { min_u64(15 + 5 * model.level, 100) }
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
    if model.preset == 0 { "GOAL: build ${goal_target(model).to_str()}+ wire and keep an electron running 5 ticks (${count_cells(model, 1).to_str()}/${goal_target(model).to_str()} wire, run ${min_u64(model.run_ticks, 5).to_str()}/5)" }
    else if model.preset == 2 { "GOAL: clock ${goal_target(model).to_str()} pulses past the target probe ${xy(target_probe(model))} (${pulses(model).to_str()}/${goal_target(model).to_str()})" }
    else { "GOAL: deliver ${goal_target(model).to_str()} electron(s) to the target probe ${xy(target_probe(model))} (${pulses(model).to_str()}/${goal_target(model).to_str()})" }

## Blank must actually run: painting the wire and a head is not enough, the
## electron has to survive five ticks on the built circuit.
goal_met : Model -> Bool
goal_met = |model|
    if model.preset == 0 { count_cells(model, 1) >= goal_target(model) and count_cells(model, 2) >= 1 and model.run_ticks >= 5 }
    else { pulses(model) >= goal_target(model) }

## 150 a goal pulse (capped at the target; blank pulses never score, so a
## probe parked beside a painted head mints nothing), 2 a wire cell capped
## at the goal (blank) or 32 (filling the board farms nothing), 500 for the
## win plus 10 a tick to spare, minus 100 once for the hint, on top of
## whatever earlier levels banked. Saturates at zero.
score : Model -> U64
score = |model| {
    pulse_pts = if model.preset == 0 { 0 } else { 150 * min_u64(pulses(model), goal_target(model)) }
    wire_pts = 2 * min_u64(count_cells(model, 1), if model.preset == 0 { goal_target(model) } else { 32 })
    raw = model.banked + pulse_pts + wire_pts + (if model.outcome == 1 { 500 + 10 * ticks_left(model) } else { 0 })
    raw - min_u64(raw, if model.hint_used { 100 } else { 0 })
}

## Grade, visible all game as the grade a win right now would earn: ticks to
## spare set the band, a paid hint caps it at B, heavy repainting caps it
## lower, and a loss is an F.
grade : Model -> Str
grade = |model| {
    efficiency = ticks_left(model) * 100 / budget(model)
    band = if efficiency >= 35 { 0 } else if efficiency >= 15 { 1 } else if efficiency >= 5 { 2 } else { 3 }
    capped = if model.edits > 24 { max_u64(band, 3) } else if model.edits > 12 or model.hint_used { max_u64(band, 2) } else { band }
    if model.outcome == 2 { "F" } else if capped == 0 { "S" } else if capped == 1 { "A" } else if capped == 2 { "B" } else { "C" }
}

danger : Model -> Bool
danger = |model| model.outcome == 0 and (ticks_left(model) <= 10 or count_cells(model, 2) == 0)

hint_text : Model -> Str
hint_text = |model|
    if model.outcome != 0 { "Hint: next for the following challenge, restart to retry this one." }
    else if model.preset == 0 { "Hint: line 1 1 22 1, then tail 1 1 and head 2 1, then step 5 - the electron must run five ticks on enough wire." }
    else if model.preset == 1 { "Hint: just step, the electron reaches the target probe; for another pulse repaint tail 1 1 and head 2 1 at the source." }
    else if model.preset == 2 { "Hint: just step, the loop pulses past the probe every 14 ticks; do not erase the loop." }
    else { "Hint: the upper diode passes its electron, the lower one blocks; step, and repaint tail 1 2 / head 2 2 at the source for another pulse." }

## Win/lose/danger feedback, always naming the way out.
status_text : Model -> Str
status_text = |model|
    if model.outcome == 1 and model.legacy { "WIN! grade ${grade(model)} - ${goal_text(model)} done with ${ticks_left(model).to_str()} ticks to spare. next advances to the next preset (legacy lab: no score is banked, no level raised); restart retries." }
    else if model.outcome == 1 { "WIN! grade ${grade(model)} - ${goal_text(model)} done with ${ticks_left(model).to_str()} ticks to spare. next banks ${score(model).to_str()} pts and raises the level; restart retries." }
    else if model.outcome == 2 { "LOSE: grade F - out of ticks (${budget(model).to_str()}) before the goal. restart retries level ${model.level.to_str()} with banked score kept, or load a fresh run." }
    else if count_cells(model, 2) == 0 { "DANGER: no electron running - paint a head next to a tail or wire. ${goal_text(model)} - ${ticks_left(model).to_str()} ticks left." }
    else if ticks_left(model) <= 10 { "DANGER: only ${ticks_left(model).to_str()} ticks left - ${goal_text(model)}" }
    else { "${goal_text(model)} - ${ticks_left(model).to_str()} ticks left" }

view : Model -> Str
view = |model| {
    header = "WIREWORLD LAB  seed=${model.seed.to_str()}  ${preset_name(model)}  level ${model.level.to_str()}  tick ${model.tick.to_str()}/${budget(model).to_str()}  ${score(model).to_str()} pts (banked ${model.banked.to_str()})  grade ${grade(model)}"
    counts = "Heads ${count_cells(model, 2).to_str()} · Tails ${count_cells(model, 3).to_str()} · Wire ${count_cells(model, 1).to_str()} · Edits ${model.edits.to_str()}"
    hint = if model.hint { "${hint_text(model)}\n" } else { "" }
    notice = if model.notice == 0 { "" } else { "Notice: ${notice_text(model.notice)}\n" }
    "${header}\n${Str.join_with(board_rows(model), "\n")}\n${counts}\n${probe_text(model)}\n${status_text(model)}\n${notice}${hint}${help_line}\n${button_row(model)}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| {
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
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "edits", value: RocJson.Number(model.edits.to_str()) },
        { key: "hint_used", value: RocJson.Number(if model.hint_used { "1" } else { "0" }) },
        { key: "notice", value: RocJson.String(notice_text(model.notice)) },
        { key: "notice_code", value: RocJson.Number(model.notice.to_str()) },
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
## tick and hash are stored too and must agree with a replay of the commands,
## so score, level and banked points cannot be forged - they are re-derived.
## Version 3 adds the notice code (a rejected command leaves no history, so
## its feedback is carried as a code from the fixed notice list, never as
## free text). Version-2 snapshots restore with no notice; legacy version-1
## snapshots (pre-arcade) restore as legacy labs whose histories replay
## unblocked, exactly as recorded.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("3") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "tick", value: RocJson.Number(model.tick.to_str()) },
    { key: "board", value: RocJson.String(Str.join_with(board_rows(model), "")) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
    { key: "legacy", value: RocJson.Number(if model.legacy { "1" } else { "0" }) },
    { key: "notice", value: RocJson.Number(model.notice.to_str()) },
]), "{}")

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        version = RocJson.get_number_u64_or(doc, "version", 0)
        legacy = version == 1 or RocJson.get_number_u64_or(doc, "legacy", 0) == 1
        notice_code = if version == 3 { RocJson.get_number_u64_or(doc, "notice", 0) } else { 0 }
        fields_valid = List.all(["version", "seed", "history", "tick", "board", "hash"], |key| has_field(doc, key)) and (version == 1 or has_field(doc, "legacy")) and (version != 3 or has_field(doc, "notice"))
        numbers_valid = RocJson.has_number_u64(doc, "version") and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "tick") and (version == 1 or (RocJson.has_number_u64(doc, "legacy") and RocJson.get_number_u64_or(doc, "legacy", 2) <= 1)) and (version != 3 or (RocJson.has_number_u64(doc, "notice") and notice_code <= max_notice))
        history = RocJson.get_strings_or(doc, "history", [])
        replay = List.fold(history, { model: { ..init(RocJson.get_number_u64_or(doc, "seed", 0)), legacy: legacy }, ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
        })
        rebuilt = { ..replay.model, notice: notice_code }
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and List.len(history) <= 5000 and (version == 1 or version == 2 or version == 3) and replay.ok and rebuilt.history == history and rebuilt.legacy == legacy and rebuilt.tick == RocJson.get_number_u64_or(doc, "tick", 0) and Str.join_with(board_rows(rebuilt), "") == RocJson.get_string_or(doc, "board", "") and hash(rebuilt).to_str() == RocJson.get_string_or(doc, "hash", "")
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
min_u64 = |a, b| if a < b { a } else { b }
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
normalize_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else if b == 9 { 32 } else { b }), "")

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
    count_cells(drawn, 1) == 6 and drawn.history == ["load blank", "line 1 1 6 1"]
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

# Illegal input never changes the board, tick or history, and always
# explains itself with a free notice. A non-click pointer release is not a
# command attempt and stays silent.
expect {
    base = load("clock")
    List.all([
        "", "nonsense", "{nonsense", "step 0", "step 101", "step two", "step 5 please", "next please", "wire 24 0", "wire 0 12", "wire 1 1",
        "erase 0 0", "line 0 0 5 2", "line 0 0 30 0", "probe 20 2", "load nowhere", "head 1", "hint now", "head 10 2", "tail 10 2", "cycle 10 2",
    ], |cmd| {
        after = update(base, 0, cmd)
        after.cells == base.cells and after.tick == base.tick and after.history == base.history
            and after.notice != 0 and Str.contains(view(after), "Notice:")
    })
        and update(base, 0, "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":false,\"x\":3,\"y\":2}") == base
}
# Case and tabs are fine; the same command through the terminal is canonical.
expect update(load("wire"), 0, "  STEP\t5 ").tick == 5 and update(load("wire"), 0, "  STEP\t5 ").notice == 0

# Replay and snapshots: the same script gives the same hash, and a restored
# game continues exactly like the uninterrupted one.
script : List(Str)
script = ["load clock", "step 10", "line 20 2 20 8", "probe 20 8", "step 25", "erase 5 3", "STEP 7", "head 0 2"]

expect {
    a = List.fold(script, init(3), |m, cmd| update(m, 0, cmd))
    b = List.fold(script, init(3), |m, cmd| update(m, 0, cmd))
    hash(a) == hash(b) and a == b and (List.last(a.history) ?? "") == "head 0 2" and List.contains(a.history, "step 7")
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
expect update(load("wire"), 0, "next").preset == 1 and update(load("wire"), 0, "next").notice == 11
expect Str.contains(view(run(load("wire"), 19)), "WIN!")

# Arcade pass: declared buttons are text commands, hint toggles, and a fresh
# restart is recorded rather than dead.
expect Str.contains(view(init(1)), "Buttons: [step] [step 10] [hint] [restart] [load blank] [load wire] [load clock] [load diode]")
expect List.all(["step", "step 10", "hint", "restart", "load blank", "load wire", "load clock", "load diode"], |cmd| update(load("wire"), 0, cmd) != load("wire"))
# Button-only play to completion: the deck labels alone win the wire, bank
# and escalate on next, and lose the blank, then restart it. The row is
# state-aware, so no [step] button is offered after a verdict.
expect {
    won = List.fold(["step 10", "step 10"], init(1), |m, cmd| update(m, 0, cmd))
    level2 = update(won, 0, "next")
    lost = List.fold(["step 10", "step 10", "step 10"], init(0), |m, cmd| update(m, 0, cmd))
    won.outcome == 1 and won.tick == 19 and Str.contains(view(won), "Buttons: [next]")
        and !Str.contains(view(won), "[step]") and level2.level == 2 and level2.preset == 2
        and lost.outcome == 2 and lost.tick == 30 and !Str.contains(view(lost), "[step]")
        and update(lost, 0, "restart").outcome == 0 and update(lost, 0, "next").notice == 11
}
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
        and update(won, 0, "step").cells == won.cells and update(won, 0, "step").notice == 7
        and update(won, 0, "wire 0 0").history == won.history and update(won, 0, "wire 0 0").notice == 7
        and level2.preset == 2 and level2.level == 2 and level2.banked == score(won)
        and goal_target(level2) == 4 and budget(level2) == 70
        and won2.outcome == 1 and won2.tick == 58 and score(won2) > score(won)
        and restore(snapshot(won2)) == won2
}
# The blank build goal needs the electron to actually run five ticks;
# painting alone, even after idling, does not win.
expect {
    built = List.fold(["line 1 1 22 1", "tail 1 1", "head 2 1"], load("blank"), |m, cmd| update(m, 0, cmd))
    ran = update(built, 0, "step 5")
    idled = List.fold(["line 1 1 22 1", "tail 1 1", "head 2 1"], update(load("blank"), 0, "step 5"), |m, cmd| update(m, 0, cmd))
    built.outcome == 0 and idled.outcome == 0 and ran.outcome == 1 and ran.tick == 5 and Str.contains(view(ran), "WIN!")
        and restore(snapshot(ran)) == ran
}

# Playing a loss to completion: a dead circuit warns, the budget runs out,
# the verdict is terminal, and restart retries the same level.
expect {
    dead = update(load("wire"), 0, "erase 2 1")
    lost = update(dead, 0, "step 100")
    retried = update(lost, 0, "restart")
    Str.contains(view(dead), "DANGER: no electron")
        and lost.outcome == 2 and lost.tick == 30 and Str.contains(view(lost), "LOSE:")
        and update(lost, 0, "step").cells == lost.cells and update(lost, 0, "step").notice == 7
        and update(lost, 0, "head 2 1").history == lost.history
        and retried.outcome == 0 and retried.tick == 0 and retried.level == 1 and retried.preset == 1
        and restore(snapshot(lost)) == lost
}
expect {
    nearly = run(load("blank"), 25)
    Str.contains(view(nearly), "DANGER:") and ticks_left(nearly) == 5 and danger(nearly)
}

# Second pass anti-farming: load cannot replay the easiest preset at a
# high level for banked points, the hint costs points and caps the grade
# (restart hides it but does not refund it), the probe cannot be
# chased for goal pulses, heads cannot be painted beside the target probe,
# blank pulses and board-filling wire mint no score, and the blank goal
# stays reachable at any level.
expect {
    level2 = update(update(load("wire"), 0, "step 100"), 0, "next")
    reloaded = update(level2, 0, "load wire")
    level2.level == 2 and level2.banked > 0 and reloaded.level == 1 and reloaded.banked == 0 and reloaded.notice == 15
}
expect {
    clean = update(load("wire"), 0, "step 100")
    hinted = update(update(load("wire"), 0, "hint"), 0, "step 100")
    restarted = update(update(load("wire"), 0, "hint"), 0, "restart")
    restarted_won = update(restarted, 0, "step 100")
    score(hinted) == score(clean) - 100 and grade(clean) == "S" and grade(hinted) == "B"
        and restarted.hint == Bool.False and restarted.hint_used == Bool.True
        and update(restarted, 0, "hint").notice == 24
        and restarted_won.outcome == 1 and score(restarted_won) == score(hinted) and grade(restarted_won) == "B"
        and Str.contains(view(init(1)), "GOAL:") and Str.contains(view(init(1)), "grade S")
}
expect {
    chased = update(update(load("wire"), 0, "probe 3 1"), 0, "step")
    near = update(load("wire"), 0, "head 20 1")
    cycled = update(load("wire"), 0, "cycle 20 1")
    chased.pulses_seen == 0 and Str.contains(trace_text(chased), "H")
        and near.notice == 12 and near.cells == load("wire").cells
        and cycled.notice == 12 and cycled.history == load("wire").history
}
expect {
    parked = List.fold(["probe 5 1", "wire 5 1", "head 4 1", "step"], load("blank"), |m, cmd| update(m, 0, cmd))
    filled = List.fold(["line 0 0 23 0", "line 0 2 23 2"], load("wire"), |m, cmd| update(m, 0, cmd))
    parked.pulses_seen == 0 and score(parked) <= 2 and count_cells(filled, 1) > 32 and score(filled) == 64
        and goal_target({ ..load("blank"), level: 99 }) == 100
}
# Version-2 snapshots still restore (no notice), and a forged notice code
# outside the fixed list is refused rather than displayed.
expect {
    board = Str.join_with(board_rows(init(1)), "")
    v2 = "{\"version\":2,\"seed\":1,\"history\":[],\"tick\":0,\"board\":\"${board}\",\"hash\":\"${hash(init(1)).to_str()}\",\"legacy\":0}"
    forged = "{\"version\":3,\"seed\":1,\"history\":[],\"tick\":0,\"board\":\"${board}\",\"hash\":\"${hash(init(1)).to_str()}\",\"legacy\":0,\"notice\":999}"
    restore(v2) == init(1) and restore(forged) == init(0)
        and restore(snapshot(update(load("wire"), 0, "nonsense"))) == update(load("wire"), 0, "nonsense")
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

# Third pass: mid-board electron injection is refused on every delivery
# preset (a head three cells from the probe used to mint a pulse in three
# ticks, repeatably), blank stays unrestricted, and the honest route
# still plays to a win, a loss, and a winning retry.
expect {
    base = load("wire")
    won = update(base, 0, "step 100")
    lost = update(update(base, 0, "erase 2 1"), 0, "step 100")
    retried = update(update(lost, 0, "restart"), 0, "step 100")
    List.all(["head 10 1", "tail 10 1", "cycle 10 1", "head 18 0", "head 18 2"], |cmd| {
        after = update(base, 0, cmd)
        after.notice == 12 and after.cells == base.cells and after.history == base.history and after.tick == base.tick
    })
        and update(load("clock"), 0, "head 17 2").notice == 12
        and update(load("diode"), 0, "head 16 2").notice == 12
        and cell_at(update(load("blank"), 0, "head 10 1").cells, 34) == 2
        and won.outcome == 1 and won.tick == 19
        and lost.outcome == 2 and lost.tick == 30 and Str.contains(view(lost), "LOSE:")
        and retried.outcome == 1 and retried.tick == 19 and restore(snapshot(retried)) == retried
}
# A fabricated or flag-flipped legacy snapshot is a free sandbox, not a
# farm: it may skip presets and step past verdicts as the old lab did,
# but winning there banks nothing and raises no level, and the WIN line
# says so instead of promising a bank.
expect {
    board = Str.join_with(board_rows(init(1)), "")
    doc = "{\"version\":1,\"seed\":1,\"history\":[],\"tick\":0,\"board\":\"${board}\",\"hash\":\"${hash(init(1)).to_str()}\"}"
    legacy = restore(doc)
    skipped = update(legacy, 0, "next")
    won = update(legacy, 0, "step 100")
    advanced = update(won, 0, "next")
    legacy.legacy and skipped.preset == 2 and skipped.level == 1 and skipped.banked == 0
        and won.outcome == 1 and Str.contains(view(won), "legacy lab: no score is banked")
        and !Str.contains(view(won), "next banks")
        and advanced.preset == 2 and advanced.level == 1 and advanced.banked == 0
        and update(advanced, 0, "load wire").banked == 0
        and restore(snapshot(advanced)) == advanced
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
