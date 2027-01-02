import lib.RocNum
import lib.RocText
import lib.RocJson
import replay.Overlay
import primitives.Cohort

## Deterministic logic-gate circuit-routing puzzle simulator.
## Across 8 progressive digital logic levels (Inverter, Half-Adder, 2-to-1 Mux,
## Parity Checker, Comparator, Majority Voter, Decoder, Priority Encoder), the
## player places, rotates, and wires logic gates on a grid between fixed input
## and output pins, runs a 3-valued synchronous signal-propagation simulator
## over every truth-table row, and scores against gate-count & cycle-count par.

GateKind : [Empty, Wire, Split, Cross, Not, And, Or, Xor, Nand, Delay]

Cell : {
    kind : GateKind,
    dir : U64,
}

SimCell : {
    out : U64,
    out_alt : U64,
    buf : U64,
}

PinSpec : {
    y : U64,
    label : Str,
}

TruthRow : {
    inputs : List(U64),
    expected : List(U64),
}

LevelSpec : {
    num : U64,
    name : Str,
    desc : Str,
    inputs : List(PinSpec),
    outputs : List(PinSpec),
    rows : List(TruthRow),
    gate_par : U64,
    cycle_par : U64,
}

RowResult : {
    row_idx : U64,
    inputs : List(U64),
    expected : List(U64),
    actual : List(U64),
    cycles : U64,
    passed : Bool,
    oscillated : Bool,
}

SimReport : {
    ran : Bool,
    rows : List(RowResult),
    rows_passed : U64,
    rows_total : U64,
    max_cycles : U64,
    oscillated : Bool,
    all_passed : Bool,
    gate_count : U64,
    part_count : U64,
    first_fail_msg : Str,
}

Model : {
    seed : U64,
    base_seed : U64,
    level : U64,
    board : List(Cell),
    cursor_x : U64,
    cursor_y : U64,
    turns : U64,
    attempt : U64,
    score : U64,
    best_score : U64,
    cleared_levels : List(Bool),
    level_scores : List(U64),
    best_levels_cleared : U64,
    last_sim : SimReport,
    phase : Str,
    current_frames : List(Overlay.Frame),
    timeline : Overlay.Timeline,
    command_log : List(Str),
    inspect : Str,
    notice : Str,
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants & Direction / Signal Helpers
# ---------------------------------------------------------------------------

grid_w : U64
grid_w = 10

grid_h : U64
grid_h = 5

grid_size : U64
grid_size = 50

total_levels : U64
total_levels = 8

seed_mod : U64
seed_mod = 1000000

max_sim_ticks : U64
max_sim_ticks = 28

max_command_log : U64
max_command_log = 4096

dir_east : U64
dir_east = 0

dir_south : U64
dir_south = 1

dir_west : U64
dir_west = 2

dir_north : U64
dir_north = 3

sig_none : U64
sig_none = 0

sig_low : U64
sig_low = 1

sig_high : U64
sig_high = 2

opp_dir : U64 -> U64
opp_dir = |d| (d + 2) % 4

cw_dir : U64 -> U64
cw_dir = |d| (d + 1) % 4

ccw_dir : U64 -> U64
ccw_dir = |d| (d + 3) % 4

dir_char : U64 -> Str
dir_char = |d| match d % 4 {
    0 => ">"
    1 => "v"
    2 => "<"
    _ => "^"
}

dir_name : U64 -> Str
dir_name = |d| match d % 4 {
    0 => "e"
    1 => "s"
    2 => "w"
    _ => "n"
}

parse_dir : Str -> Try(U64, Str)
parse_dir = |s| match RocText.lowercase(RocText.trim(s)) {
    "e" | "east" | "r" | "right" | ">" => Ok(dir_east)
    "s" | "south" | "d" | "down" | "v" => Ok(dir_south)
    "w" | "west" | "l" | "left" | "<" => Ok(dir_west)
    "n" | "north" | "u" | "up" | "^" => Ok(dir_north)
    _ => Err("unknown direction '${s}' (use e/s/w/n).")
}

parse_gate : Str -> Try(GateKind, Str)
parse_gate = |s| match RocText.lowercase(RocText.trim(s)) {
    "wire" | "w" => Ok(Wire)
    "split" | "sp" | "t" => Ok(Split)
    "cross" | "cr" | "+" => Ok(Cross)
    "not" | "inv" | "!" => Ok(Not)
    "and" | "&" => Ok(And)
    "or" | "|" => Ok(Or)
    "xor" | "^" => Ok(Xor)
    "nand" | "!&" => Ok(Nand)
    "delay" | "del" | "dly" => Ok(Delay)
    _ => Err("unknown gate '${s}' (and/or/xor/nand/not/wire/split/delay/cross).")
}

gate_name : GateKind -> Str
gate_name = |k| match k {
    Empty => "empty"
    Wire => "wire"
    Split => "split"
    Cross => "cross"
    Not => "not"
    And => "and"
    Or => "or"
    Xor => "xor"
    Nand => "nand"
    Delay => "delay"
}

gate_code : GateKind -> Str
gate_code = |k| match k {
    Empty => ".."
    Wire => "W"
    Split => "S"
    Cross => "+"
    Not => "!"
    And => "&"
    Or => "|"
    Xor => "X"
    Nand => "N"
    Delay => "D"
}

is_logic_gate : GateKind -> Bool
is_logic_gate = |k| match k {
    Not | And | Or | Xor | Nand | Delay => Bool.True
    _ => Bool.False
}

is_placed_part : GateKind -> Bool
is_placed_part = |k| match k {
    Empty => Bool.False
    _ => Bool.True
}

cell_idx : U64, U64 -> U64
cell_idx = |x, y| y * grid_w + x

empty_cell : Cell
empty_cell = { kind: Empty, dir: dir_east }

empty_board : List(Cell)
empty_board = List.repeat(empty_cell, grid_size)

get_cell : List(Cell), U64, U64 -> Cell
get_cell = |board, x, y| {
    if x >= grid_w or y >= grid_h {
        empty_cell
    } else {
        match List.get(board, cell_idx(x, y)) {
            Ok(c) => c
            Err(_) => empty_cell
        }
    }
}

set_cell : List(Cell), U64, U64, Cell -> List(Cell)
set_cell = |board, x, y, cell| {
    if x >= grid_w or y >= grid_h {
        board
    } else {
        match List.set(board, cell_idx(x, y), cell) {
            Ok(updated) => updated
            Err(_) => board
        }
    }
}

empty_sim_report : U64 -> SimReport
empty_sim_report = |rows_total| {
    ran: Bool.False,
    rows: [],
    rows_passed: 0,
    rows_total,
    max_cycles: 0,
    oscillated: Bool.False,
    all_passed: Bool.False,
    gate_count: 0,
    part_count: 0,
    first_fail_msg: "",
}

# ---------------------------------------------------------------------------
# 8 Progressive Circuit Levels
# ---------------------------------------------------------------------------

level_spec : U64 -> LevelSpec
level_spec = |num| match num {
    1 => {
        num: 1,
        name: "Inverter",
        desc: "Invert input A so Q = NOT A.",
        inputs: [{ y: 2, label: "A" }],
        outputs: [{ y: 2, label: "Q" }],
        rows: [
            { inputs: [0], expected: [1] },
            { inputs: [1], expected: [0] },
        ],
        gate_par: 1,
        cycle_par: 10,
    }
    2 => {
        num: 2,
        name: "Half-Adder",
        desc: "Compute sum S = A XOR B and carry C = A AND B.",
        inputs: [{ y: 1, label: "A" }, { y: 3, label: "B" }],
        outputs: [{ y: 1, label: "S" }, { y: 3, label: "C" }],
        rows: [
            { inputs: [0, 0], expected: [0, 0] },
            { inputs: [0, 1], expected: [1, 0] },
            { inputs: [1, 0], expected: [1, 0] },
            { inputs: [1, 1], expected: [0, 1] },
        ],
        gate_par: 2,
        cycle_par: 14,
    }
    3 => {
        num: 3,
        name: "2-to-1 Mux",
        desc: "Select Q = A when S=0, else Q = B when S=1.",
        inputs: [{ y: 0, label: "A" }, { y: 2, label: "S" }, { y: 4, label: "B" }],
        outputs: [{ y: 2, label: "Q" }],
        rows: [
            { inputs: [0, 0, 0], expected: [0] },
            { inputs: [0, 0, 1], expected: [0] },
            { inputs: [1, 0, 0], expected: [1] },
            { inputs: [1, 0, 1], expected: [1] },
            { inputs: [0, 1, 0], expected: [0] },
            { inputs: [0, 1, 1], expected: [1] },
            { inputs: [1, 1, 0], expected: [0] },
            { inputs: [1, 1, 1], expected: [1] },
        ],
        gate_par: 4,
        cycle_par: 16,
    }
    4 => {
        num: 4,
        name: "Parity Checker",
        desc: "Output P = 1 when an odd number of {A,B,C} are 1.",
        inputs: [{ y: 0, label: "A" }, { y: 2, label: "B" }, { y: 4, label: "C" }],
        outputs: [{ y: 2, label: "P" }],
        rows: [
            { inputs: [0, 0, 0], expected: [0] },
            { inputs: [0, 0, 1], expected: [1] },
            { inputs: [0, 1, 0], expected: [1] },
            { inputs: [0, 1, 1], expected: [0] },
            { inputs: [1, 0, 0], expected: [1] },
            { inputs: [1, 0, 1], expected: [0] },
            { inputs: [1, 1, 0], expected: [0] },
            { inputs: [1, 1, 1], expected: [1] },
        ],
        gate_par: 2,
        cycle_par: 14,
    }
    5 => {
        num: 5,
        name: "Comparator",
        desc: "Output EQ = 1 when inputs A and B are equal.",
        inputs: [{ y: 1, label: "A" }, { y: 3, label: "B" }],
        outputs: [{ y: 2, label: "EQ" }],
        rows: [
            { inputs: [0, 0], expected: [1] },
            { inputs: [0, 1], expected: [0] },
            { inputs: [1, 0], expected: [0] },
            { inputs: [1, 1], expected: [1] },
        ],
        gate_par: 2,
        cycle_par: 12,
    }
    6 => {
        num: 6,
        name: "Majority Voter",
        desc: "Output M = 1 when at least two of {A,B,C} are 1.",
        inputs: [{ y: 0, label: "A" }, { y: 2, label: "B" }, { y: 4, label: "C" }],
        outputs: [{ y: 2, label: "M" }],
        rows: [
            { inputs: [0, 0, 0], expected: [0] },
            { inputs: [0, 0, 1], expected: [0] },
            { inputs: [0, 1, 0], expected: [0] },
            { inputs: [0, 1, 1], expected: [1] },
            { inputs: [1, 0, 0], expected: [0] },
            { inputs: [1, 0, 1], expected: [1] },
            { inputs: [1, 1, 0], expected: [1] },
            { inputs: [1, 1, 1], expected: [1] },
        ],
        gate_par: 5,
        cycle_par: 18,
    }
    7 => {
        num: 7,
        name: "Decoder",
        desc: "Enabled 1-to-2 decoder: Y0 = EN & !S, Y1 = EN & S.",
        inputs: [{ y: 1, label: "EN" }, { y: 3, label: "S" }],
        outputs: [{ y: 1, label: "Y0" }, { y: 3, label: "Y1" }],
        rows: [
            { inputs: [0, 0], expected: [0, 0] },
            { inputs: [0, 1], expected: [0, 0] },
            { inputs: [1, 0], expected: [1, 0] },
            { inputs: [1, 1], expected: [0, 1] },
        ],
        gate_par: 3,
        cycle_par: 16,
    }
    _ => {
        num: 8,
        name: "Priority Encoder",
        desc: "Encode highest active bit D2>D1>D0 into binary Y1,Y0 (0..3).",
        inputs: [{ y: 0, label: "D2" }, { y: 2, label: "D1" }, { y: 4, label: "D0" }],
        outputs: [{ y: 1, label: "Y1" }, { y: 3, label: "Y0" }],
        rows: [
            { inputs: [0, 0, 0], expected: [0, 0] },
            { inputs: [0, 0, 1], expected: [0, 1] },
            { inputs: [0, 1, 0], expected: [1, 0] },
            { inputs: [0, 1, 1], expected: [1, 0] },
            { inputs: [1, 0, 0], expected: [1, 1] },
            { inputs: [1, 0, 1], expected: [1, 1] },
            { inputs: [1, 1, 0], expected: [1, 1] },
            { inputs: [1, 1, 1], expected: [1, 1] },
        ],
        gate_par: 4,
        cycle_par: 18,
    }
}

find_pin_index : List(PinSpec), U64 -> Try(U64, Str)
find_pin_index = |pins, y| {
    found = List.fold_with_index(pins, 999.U64, |acc, pin, idx| {
        if acc == 999 and pin.y == y { idx } else { acc }
    })
    if found == 999 { Err("none") } else { Ok(found) }
}

find_pin_label : List(PinSpec), U64 -> Str
find_pin_label = |pins, y| {
    List.fold(pins, "", |acc, pin| {
        if acc == "" and pin.y == y { pin.label } else { acc }
    })
}

# ---------------------------------------------------------------------------
# Synchronous 3-Valued Signal-Propagation Simulator
# ---------------------------------------------------------------------------

bit_to_sig : U64 -> U64
bit_to_sig = |b| if b == 0 { sig_low } else { sig_high }

sig_to_bit_code : U64 -> U64
sig_to_bit_code = |s| {
    if s == sig_low {
        0
    } else if s == sig_high {
        1
    } else {
        2
    }
}

bit_code_str : U64 -> Str
bit_code_str = |b| match b {
    0 => "0"
    1 => "1"
    _ => "?"
}

empty_sim_cell : SimCell
empty_sim_cell = { out: sig_none, out_alt: sig_none, buf: sig_none }

get_sim : List(SimCell), U64, U64 -> SimCell
get_sim = |sim, x, y| {
    if x >= grid_w or y >= grid_h {
        empty_sim_cell
    } else {
        match List.get(sim, cell_idx(x, y)) {
            Ok(sc) => sc
            Err(_) => empty_sim_cell
        }
    }
}

neighbor_coords : U64, U64, U64 -> Try({ x : U64, y : U64 }, Str)
neighbor_coords = |x, y, side| match side % 4 {
    0 => if x + 1 < grid_w { Ok({ x: x + 1, y }) } else { Err("oob") }
    1 => if y + 1 < grid_h { Ok({ x, y: y + 1 }) } else { Err("oob") }
    2 => if x > 0 { Ok({ x: x - 1, y }) } else { Err("oob") }
    _ => if y > 0 { Ok({ x, y: y - 1 }) } else { Err("oob") }
}

signal_from_side : List(Cell), List(SimCell), LevelSpec, U64, U64, U64 -> U64
signal_from_side = |board, sim, spec, x, y, side| {
    match neighbor_coords(x, y, side) {
        Err(_) => sig_none
        Ok(nb) => {
            toward_me = opp_dir(side)
            if nb.x == 0 {
                if toward_me == dir_east {
                    match find_pin_index(spec.inputs, nb.y) {
                        Ok(_) => get_sim(sim, nb.x, nb.y).out
                        Err(_) => sig_none
                    }
                } else {
                    sig_none
                }
            } else if nb.x == grid_w - 1 {
                sig_none
            } else {
                cell = get_cell(board, nb.x, nb.y)
                sc = get_sim(sim, nb.x, nb.y)
                match cell.kind {
                    Empty => sig_none
                    Wire | Not | And | Or | Xor | Nand | Delay =>
                        if cell.dir == toward_me { sc.out } else { sig_none }
                    Split =>
                        if toward_me != opp_dir(cell.dir) { sc.out } else { sig_none }
                    Cross =>
                        if toward_me == cell.dir {
                            sc.out
                        } else if toward_me == cw_dir(cell.dir) {
                            sc.out_alt
                        } else {
                            sig_none
                        }
                }
            }
        }
    }
}

merge_single_input : List(U64) -> U64
merge_single_input = |sigs| {
    List.fold(sigs, sig_none, |acc, s| {
        if s == sig_none {
            acc
        } else if acc == sig_none {
            s
        } else if acc == sig_high or s == sig_high {
            sig_high
        } else {
            sig_low
        }
    })
}

collect_driven_inputs : List(Cell), List(SimCell), LevelSpec, U64, U64, U64 -> List(U64)
collect_driven_inputs = |board, sim, spec, x, y, out_dir| {
    sides = [opp_dir(out_dir), ccw_dir(out_dir), cw_dir(out_dir)]
    List.fold(sides, [], |acc, side| {
        s = signal_from_side(board, sim, spec, x, y, side)
        if s != sig_none { List.append(acc, s) } else { acc }
    })
}

eval_binary_gate : GateKind, U64, U64 -> U64
eval_binary_gate = |kind, a, b| match kind {
    And => if a == sig_high and b == sig_high { sig_high } else { sig_low }
    Or => if a == sig_high or b == sig_high { sig_high } else { sig_low }
    Xor => if a != b { sig_high } else { sig_low }
    Nand => if a == sig_high and b == sig_high { sig_low } else { sig_high }
    _ => sig_none
}

step_cell : List(Cell), List(SimCell), LevelSpec, TruthRow, U64 -> SimCell
step_cell = |board, sim, spec, row, idx| {
    x = idx % grid_w
    y = idx / grid_w
    if x == 0 {
        match find_pin_index(spec.inputs, y) {
            Ok(pin_i) => {
                bit = match List.get(row.inputs, pin_i) {
                    Ok(v) => v
                    Err(_) => 0
                }
                { out: bit_to_sig(bit), out_alt: sig_none, buf: sig_none }
            }
            Err(_) => empty_sim_cell
        }
    } else if x == grid_w - 1 {
        match find_pin_index(spec.outputs, y) {
            Ok(_) => {
                s = signal_from_side(board, sim, spec, x, y, dir_west)
                { out: s, out_alt: sig_none, buf: sig_none }
            }
            Err(_) => empty_sim_cell
        }
    } else {
        cell = get_cell(board, x, y)
        prev = get_sim(sim, x, y)
        match cell.kind {
            Empty => empty_sim_cell
            Split => {
                s = signal_from_side(board, sim, spec, x, y, opp_dir(cell.dir))
                { out: s, out_alt: sig_none, buf: sig_none }
            }
            Cross => {
                p1 = signal_from_side(board, sim, spec, x, y, opp_dir(cell.dir))
                p2 = signal_from_side(board, sim, spec, x, y, ccw_dir(cell.dir))
                { out: p1, out_alt: p2, buf: sig_none }
            }
            Wire => {
                ins = collect_driven_inputs(board, sim, spec, x, y, cell.dir)
                { out: merge_single_input(ins), out_alt: sig_none, buf: sig_none }
            }
            Not => {
                ins = collect_driven_inputs(board, sim, spec, x, y, cell.dir)
                s = merge_single_input(ins)
                inv = if s == sig_low {
                    sig_high
                } else if s == sig_high {
                    sig_low
                } else {
                    sig_none
                }
                { out: inv, out_alt: sig_none, buf: sig_none }
            }
            Delay => {
                ins = collect_driven_inputs(board, sim, spec, x, y, cell.dir)
                s = merge_single_input(ins)
                { out: prev.buf, out_alt: sig_none, buf: s }
            }
            And | Or | Xor | Nand => {
                ins = collect_driven_inputs(board, sim, spec, x, y, cell.dir)
                out = if List.len(ins) >= 2 {
                    a = match List.get(ins, 0) {
                        Ok(v) => v
                        Err(_) => sig_none
                    }
                    b = match List.get(ins, 1) {
                        Ok(v) => v
                        Err(_) => sig_none
                    }
                    eval_binary_gate(cell.kind, a, b)
                } else {
                    sig_none
                }
                { out, out_alt: sig_none, buf: sig_none }
            }
        }
    }
}

sim_equal : List(SimCell), List(SimCell) -> Bool
sim_equal = |a, b| {
    List.fold_with_index(a, Bool.True, |eq, sa, i| {
        if !eq {
            Bool.False
        } else {
            match List.get(b, i) {
                Ok(sb) => sa.out == sb.out and sa.out_alt == sb.out_alt and sa.buf == sb.buf
                Err(_) => Bool.False
            }
        }
    })
}

init_sim_for_row : LevelSpec, TruthRow -> List(SimCell)
init_sim_for_row = |spec, row| {
    List.map_with_index(List.repeat(empty_sim_cell, grid_size), |_, idx| {
        x = idx % grid_w
        y = idx / grid_w
        if x == 0 {
            match find_pin_index(spec.inputs, y) {
                Ok(pin_i) => {
                    bit = match List.get(row.inputs, pin_i) {
                        Ok(v) => v
                        Err(_) => 0
                    }
                    { out: bit_to_sig(bit), out_alt: sig_none, buf: sig_none }
                }
                Err(_) => empty_sim_cell
            }
        } else {
            empty_sim_cell
        }
    })
}

run_sim_ticks : List(Cell), List(SimCell), LevelSpec, TruthRow, U64 -> { sim : List(SimCell), cycles : U64, oscillated : Bool }
run_sim_ticks = |board, sim, spec, row, tick| {
    if tick >= max_sim_ticks {
        { sim, cycles: max_sim_ticks, oscillated: Bool.True }
    } else {
        next_sim = List.map_with_index(sim, |_, idx| step_cell(board, sim, spec, row, idx))
        if sim_equal(sim, next_sim) {
            { sim: next_sim, cycles: tick, oscillated: Bool.False }
        } else {
            run_sim_ticks(board, next_sim, spec, row, tick + 1)
        }
    }
}

bits_str : List(U64) -> Str
bits_str = |bits| Str.join_with(List.map(bits, bit_code_str), "")

simulate_row : List(Cell), LevelSpec, TruthRow, U64 -> RowResult
simulate_row = |board, spec, row, row_idx| {
    start_sim = init_sim_for_row(spec, row)
    res = run_sim_ticks(board, start_sim, spec, row, 0)
    actual = List.map(spec.outputs, |pin| {
        sc = get_sim(res.sim, grid_w - 1, pin.y)
        sig_to_bit_code(sc.out)
    })
    matched = List.fold_with_index(row.expected, Bool.True, |ok, exp_b, i| {
        if !ok {
            Bool.False
        } else {
            match List.get(actual, i) {
                Ok(act_b) => act_b == exp_b
                Err(_) => Bool.False
            }
        }
    })
    {
        row_idx,
        inputs: row.inputs,
        expected: row.expected,
        actual,
        cycles: res.cycles,
        passed: !res.oscillated and matched,
        oscillated: res.oscillated,
    }
}

count_gates : List(Cell) -> U64
count_gates = |board| {
    List.fold(board, 0.U64, |acc, c| if is_logic_gate(c.kind) { acc + 1 } else { acc })
}

count_parts : List(Cell) -> U64
count_parts = |board| {
    List.fold(board, 0.U64, |acc, c| if is_placed_part(c.kind) { acc + 1 } else { acc })
}

simulate_level : List(Cell), LevelSpec -> SimReport
simulate_level = |board, spec| {
    row_results = List.map_with_index(spec.rows, |row, i| simulate_row(board, spec, row, i))
    rows_total = List.len(spec.rows)
    gate_count = count_gates(board)
    part_count = count_parts(board)
    summary = List.fold(
        row_results,
        { passed: 0.U64, max_cycles: 0.U64, osc: Bool.False, fail_msg: "" },
        |acc, r| {
            next_passed = if r.passed { acc.passed + 1 } else { acc.passed }
            next_cycles = RocNum.max_u64(acc.max_cycles, r.cycles)
            next_osc = acc.osc or r.oscillated
            next_msg = if acc.fail_msg != "" or r.passed {
                acc.fail_msg
            } else if r.oscillated {
                "Row ${(r.row_idx + 1).to_str()} (${bits_str(r.inputs)}): oscillated/loop (>28t)"
            } else {
                "Row ${(r.row_idx + 1).to_str()} in=${bits_str(r.inputs)} exp=${bits_str(r.expected)} got=${bits_str(r.actual)}"
            }
            { passed: next_passed, max_cycles: next_cycles, osc: next_osc, fail_msg: next_msg }
        },
    )
    {
        ran: Bool.True,
        rows: row_results,
        rows_passed: summary.passed,
        rows_total,
        max_cycles: summary.max_cycles,
        oscillated: summary.osc,
        all_passed: summary.passed == rows_total and !summary.osc,
        gate_count,
        part_count,
        first_fail_msg: summary.fail_msg,
    }
}

# ---------------------------------------------------------------------------
# Scoring, Par Budgets, & Replay Timeline Helpers
# ---------------------------------------------------------------------------

score_circuit : LevelSpec, U64, U64 -> { points : U64, stars : U64 }
score_circuit = |spec, gates, cycles| {
    base = spec.num * 100
    gate_bonus = if gates <= spec.gate_par {
        100
    } else {
        RocNum.sub_floor(100, (gates - spec.gate_par) * 20)
    }
    cycle_bonus = if cycles <= spec.cycle_par {
        100
    } else {
        RocNum.sub_floor(100, (cycles - spec.cycle_par) * 10)
    }
    stars = if gates <= spec.gate_par and cycles <= spec.cycle_par {
        3
    } else if gates <= spec.gate_par or cycles <= spec.cycle_par {
        2
    } else {
        1
    }
    { points: base + gate_bonus + cycle_bonus, stars }
}

total_campaign_score : List(U64) -> U64
total_campaign_score = |scores| List.fold(scores, 0.U64, |acc, s| acc + s)

count_cleared : List(Bool) -> U64
count_cleared = |flags| List.fold(flags, 0.U64, |acc, b| if b { acc + 1 } else { acc })

append_frame : Model, Str -> List(Overlay.Frame)
append_frame = |m, state_tag| {
    frame = {
        tick: m.turns,
        x: U64.to_i64_wrap(m.cursor_x),
        y: U64.to_i64_wrap(m.cursor_y),
        state: state_tag,
    }
    List.append(m.current_frames, frame)
}

archive_attempt : Model, Overlay.Outcome -> Overlay.Timeline
archive_attempt = |m, outcome| {
    spec = level_spec(m.level)
    attempt_rec = {
        attempt_id: "att-${m.attempt.to_str()}-lv${m.level.to_str()}-t${m.turns.to_str()}",
        player_id: "p1",
        label: "Lv${m.level.to_str()} ${spec.name} (#${m.attempt.to_str()})",
        seed: m.seed,
        frames: m.current_frames,
        outcome,
    }
    Overlay.add_attempt(m.timeline, attempt_rec)
}

# ---------------------------------------------------------------------------
# Initialization & Command Execution
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |raw_seed| {
    seed = raw_seed % seed_mod
    spec = level_spec(1)
    init_frame = { tick: 0, x: 1, y: 2, state: "init:lv1" }
    { difficulty: "normal",
        seed,
        base_seed: seed,
        level: 1,
        board: empty_board,
        cursor_x: 1,
        cursor_y: 2,
        turns: 0,
        attempt: 1,
        score: 0,
        best_score: 0,
        cleared_levels: List.repeat(Bool.False, total_levels),
        level_scores: List.repeat(0.U64, total_levels),
        best_levels_cleared: 0,
        last_sim: empty_sim_report(List.len(spec.rows)),
        phase: "building",
        current_frames: [init_frame],
        timeline: Overlay.empty,
        command_log: [],
        inspect: "",
        notice: "Lv1 Inverter: place gates & wires, then 'run' to test truth table.",
    }
}

stdio_init : U64 -> Model
stdio_init = |raw_seed| init(raw_seed)

log_cmd : Model, Str -> Model
log_cmd = |m, cmd| {
    if List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, cmd) }
    }
}

parse_u64_strict : Str -> Try(U64, Str)
parse_u64_strict = |raw| {
    bytes = Str.to_utf8(raw)
    if List.is_empty(bytes) {
        Err("empty number")
    } else if List.len(bytes) > 12 {
        Err("number too large")
    } else {
        first_b = match List.get(bytes, 0) {
            Ok(b) => b
            Err(_) => 0
        }
        if List.len(bytes) > 1 and first_b == 48 {
            Err("non-canonical leading zero")
        } else {
            List.fold(bytes, Ok(0.U64), |acc, b| match acc {
                Err(e) => Err(e)
                Ok(val) =>
                    if b >= 48 and b <= 57 {
                        digit = U8.to_u64(b - 48)
                        Ok(val * 10 + digit)
                    } else {
                        Err("invalid digit")
                    }
            })
        }
    }
}

split_tokens : Str -> List(Str)
split_tokens = |text| {
    raw_parts = Str.split_on(RocText.trim(text), " ")
    List.keep_if(raw_parts, |p| !RocText.is_blank(p))
}

move_cursor : Model, U64, U64 -> Model
move_cursor = |m, nx, ny| {
    if nx < 1 or nx >= grid_w - 1 or ny >= grid_h {
        { ..m, notice: "ERROR: buildable grid is x=1..8, y=0..4." }
    } else {
        next_m = {
            ..m,
            cursor_x: nx,
            cursor_y: ny,
            turns: m.turns + 1,
            inspect: "",
            notice: "Cursor at (${nx.to_str()},${ny.to_str()}).",
        }
        with_frame = { ..next_m, current_frames: append_frame(next_m, "move:${nx.to_str()},${ny.to_str()}") }
        log_cmd(with_frame, "at ${nx.to_str()} ${ny.to_str()}")
    }
}

place_at : Model, U64, U64, GateKind, U64 -> Model
place_at = |m, x, y, kind, dir| {
    if x < 1 or x >= grid_w - 1 or y >= grid_h {
        { ..m, notice: "ERROR: cannot place at (${x.to_str()},${y.to_str()}); use x=1..8, y=0..4." }
    } else {
        next_board = set_cell(m.board, x, y, { kind, dir: dir % 4 })
        spec = level_spec(m.level)
        next_m = {
            ..m,
            board: next_board,
            cursor_x: x,
            cursor_y: y,
            turns: m.turns + 1,
            last_sim: empty_sim_report(List.len(spec.rows)),
            phase: "building",
            inspect: "",
            notice: "Placed ${gate_name(kind)} (${dir_name(dir)}) at (${x.to_str()},${y.to_str()}).",
        }
        with_frame = { ..next_m, current_frames: append_frame(next_m, "put:${gate_name(kind)}:${dir_name(dir)}") }
        log_cmd(with_frame, "put ${x.to_str()} ${y.to_str()} ${gate_name(kind)} ${dir_name(dir)}")
    }
}

rotate_at : Model, U64, U64 -> Model
rotate_at = |m, x, y| {
    if x < 1 or x >= grid_w - 1 or y >= grid_h {
        { ..m, notice: "ERROR: cannot rotate at (${x.to_str()},${y.to_str()}); use x=1..8, y=0..4." }
    } else {
        c = get_cell(m.board, x, y)
        match c.kind {
            Empty => { ..m, notice: "ERROR: no component at (${x.to_str()},${y.to_str()}) to rotate." }
            _ => {
                nd = cw_dir(c.dir)
                next_board = set_cell(m.board, x, y, { ..c, dir: nd })
                spec = level_spec(m.level)
                next_m = {
                    ..m,
                    board: next_board,
                    cursor_x: x,
                    cursor_y: y,
                    turns: m.turns + 1,
                    last_sim: empty_sim_report(List.len(spec.rows)),
                    phase: "building",
                    inspect: "",
                    notice: "Rotated ${gate_name(c.kind)} at (${x.to_str()},${y.to_str()}) -> ${dir_name(nd)}.",
                }
                with_frame = { ..next_m, current_frames: append_frame(next_m, "rot:${dir_name(nd)}") }
                log_cmd(with_frame, "rot ${x.to_str()} ${y.to_str()}")
            }
        }
    }
}

erase_at : Model, U64, U64 -> Model
erase_at = |m, x, y| {
    if x < 1 or x >= grid_w - 1 or y >= grid_h {
        { ..m, notice: "ERROR: cannot erase at (${x.to_str()},${y.to_str()}); use x=1..8, y=0..4." }
    } else {
        next_board = set_cell(m.board, x, y, empty_cell)
        spec = level_spec(m.level)
        next_m = {
            ..m,
            board: next_board,
            cursor_x: x,
            cursor_y: y,
            turns: m.turns + 1,
            last_sim: empty_sim_report(List.len(spec.rows)),
            phase: "building",
            inspect: "",
            notice: "Cleared cell (${x.to_str()},${y.to_str()}).",
        }
        with_frame = { ..next_m, current_frames: append_frame(next_m, "del:${x.to_str()},${y.to_str()}") }
        log_cmd(with_frame, "del ${x.to_str()} ${y.to_str()}")
    }
}

clear_board : Model -> Model
clear_board = |m| {
    spec = level_spec(m.level)
    next_m = {
        ..m,
        board: empty_board,
        turns: m.turns + 1,
        last_sim: empty_sim_report(List.len(spec.rows)),
        phase: "building",
        inspect: "",
        notice: "Cleared all components on Lv${m.level.to_str()} ${spec.name}.",
    }
    with_frame = { ..next_m, current_frames: append_frame(next_m, "clear") }
    log_cmd(with_frame, "clear")
}

switch_level : Model, U64 -> Model
switch_level = |m, target_lv| {
    if target_lv < 1 or target_lv > total_levels {
        { ..m, notice: "ERROR: level must be 1..${total_levels.to_str()}." }
    } else {
        spec = level_spec(target_lv)
        next_m = {
            ..m,
            level: target_lv,
            board: empty_board,
            cursor_x: 1,
            cursor_y: 2,
            turns: m.turns + 1,
            last_sim: empty_sim_report(List.len(spec.rows)),
            phase: "building",
            inspect: "",
            notice: "Loaded Lv${target_lv.to_str()} ${spec.name}: ${spec.desc}",
        }
        with_frame = { ..next_m, current_frames: append_frame(next_m, "level:${target_lv.to_str()}") }
        log_cmd(with_frame, "level ${target_lv.to_str()}")
    }
}

run_simulation : Model -> Model
run_simulation = |m| {
    spec = level_spec(m.level)
    report = simulate_level(m.board, spec)
    next_turns = m.turns + 1
    if report.all_passed {
        scored = score_circuit(spec, report.gate_count, report.max_cycles)
        lv_idx = m.level - 1
        prev_lv_score = match List.get(m.level_scores, lv_idx) {
            Ok(v) => v
            Err(_) => 0
        }
        best_lv_score = RocNum.max_u64(prev_lv_score, scored.points)
        next_level_scores = match List.set(m.level_scores, lv_idx, best_lv_score) {
            Ok(updated) => updated
            Err(_) => m.level_scores
        }
        next_cleared = match List.set(m.cleared_levels, lv_idx, Bool.True) {
            Ok(updated) => updated
            Err(_) => m.cleared_levels
        }
        next_total_score = total_campaign_score(next_level_scores)
        next_best_score = RocNum.max_u64(m.best_score, next_total_score)
        cleared_n = count_cleared(next_cleared)
        next_best_cleared = RocNum.max_u64(m.best_levels_cleared, cleared_n)
        next_phase = if cleared_n == total_levels { "won" } else { "cleared" }
        pass_m = {
            ..m,
            turns: next_turns,
            score: next_total_score,
            best_score: next_best_score,
            cleared_levels: next_cleared,
            level_scores: next_level_scores,
            best_levels_cleared: next_best_cleared,
            last_sim: report,
            phase: next_phase,
            inspect: "",
            notice: "PASS Lv${m.level.to_str()}! ${report.rows_passed.to_str()}/${report.rows_total.to_str()} rows | G:${report.gate_count.to_str()}/${spec.gate_par.to_str()} C:${report.max_cycles.to_str()}/${spec.cycle_par.to_str()} | +${scored.points.to_str()}pts (${scored.stars.to_str()}*)",
        }
        with_frame = { ..pass_m, current_frames: append_frame(pass_m, "pass:lv${m.level.to_str()}") }
        next_tl = archive_attempt(with_frame, Cleared)
        log_cmd({ ..with_frame, timeline: next_tl }, "run")
    } else {
        fail_m = {
            ..m,
            turns: next_turns,
            last_sim: report,
            phase: "failed",
            inspect: "",
            notice: "FAIL ${report.rows_passed.to_str()}/${report.rows_total.to_str()} rows: ${report.first_fail_msg}",
        }
        with_frame = { ..fail_m, current_frames: append_frame(fail_m, "fail:lv${m.level.to_str()}") }
        fail_info = {
            tick: next_turns,
            x: U64.to_i64_wrap(m.cursor_x),
            y: U64.to_i64_wrap(m.cursor_y),
            cause: report.first_fail_msg,
        }
        next_tl = archive_attempt(with_frame, Failed(fail_info))
        log_cmd({ ..with_frame, timeline: next_tl }, "run")
    }
}

reset_campaign : Model -> Model
reset_campaign = |m| {
    spec = level_spec(1)
    archived = if m.phase == "building" and m.turns > 0 {
        archive_attempt(m, Failed({
            tick: m.turns,
            x: U64.to_i64_wrap(m.cursor_x),
            y: U64.to_i64_wrap(m.cursor_y),
            cause: "reset",
        }))
    } else {
        m.timeline
    }
    next_attempt = m.attempt + 1
    next_m = {
        ..m,
        level: 1,
        board: empty_board,
        cursor_x: 1,
        cursor_y: 2,
        turns: 0,
        attempt: next_attempt,
        score: 0,
        cleared_levels: List.repeat(Bool.False, total_levels),
        level_scores: List.repeat(0.U64, total_levels),
        last_sim: empty_sim_report(List.len(spec.rows)),
        phase: "building",
        current_frames: [{ tick: 0, x: 1, y: 2, state: "reset:att${next_attempt.to_str()}" }],
        timeline: archived,
        inspect: "",
        notice: "Retry #${next_attempt.to_str()} started (Best ${m.best_score.to_str()}pts, ${m.best_levels_cleared.to_str()}/${total_levels.to_str()} lvls).",
    }
    log_cmd(next_m, "reset")
}

reseed_campaign : Model, U64 -> Model
reseed_campaign = |m, raw_seed| {
    new_seed = raw_seed % seed_mod
    spec = level_spec(1)
    archived = if m.phase == "building" and m.turns > 0 {
        archive_attempt(m, Failed({
            tick: m.turns,
            x: U64.to_i64_wrap(m.cursor_x),
            y: U64.to_i64_wrap(m.cursor_y),
            cause: "reseed",
        }))
    } else {
        m.timeline
    }
    next_attempt = m.attempt + 1
    next_m = {
        ..m,
        seed: new_seed,
        level: 1,
        board: empty_board,
        cursor_x: 1,
        cursor_y: 2,
        turns: 0,
        attempt: next_attempt,
        score: 0,
        cleared_levels: List.repeat(Bool.False, total_levels),
        level_scores: List.repeat(0.U64, total_levels),
        last_sim: empty_sim_report(List.len(spec.rows)),
        phase: "building",
        current_frames: [{ tick: 0, x: 1, y: 2, state: "seed:${new_seed.to_str()}" }],
        timeline: archived,
        inspect: "",
        notice: "Seed switched to ${new_seed.to_str()} (Best ${m.best_score.to_str()}pts preserved).",
    }
    log_cmd(next_m, "seed ${new_seed.to_str()}")
}

toggle_inspect : Model, Str, Str -> Model
toggle_inspect = |m, target_mode, label| {
    if m.inspect == target_mode {
        { ..m, inspect: "", notice: "Returned to circuit board." }
    } else {
        { ..m, inspect: target_mode, notice: "Inspecting ${label}." }
    }
}

apply_command : Model, Str -> Model
apply_command = |m, raw_input| {
    tokens = split_tokens(raw_input)
    if List.is_empty(tokens) {
        { ..m, notice: "ERROR: empty command. Type 'help' for commands." }
    } else {
        cmd = RocText.lowercase(match List.get(tokens, 0) {
            Ok(t) => t
            Err(_) => ""
        })
        n_tok = List.len(tokens)
        arg1 = match List.get(tokens, 1) {
            Ok(t) => t
            Err(_) => ""
        }
        arg2 = match List.get(tokens, 2) {
            Ok(t) => t
            Err(_) => ""
        }
        arg3 = match List.get(tokens, 3) {
            Ok(t) => t
            Err(_) => ""
        }
        arg4 = match List.get(tokens, 4) {
            Ok(t) => t
            Err(_) => ""
        }
        match cmd {
            "left" | "a" | "h" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: '${cmd}' takes no arguments." }
                } else if m.cursor_x <= 1 {
                    move_cursor(m, 1, m.cursor_y)
                } else {
                    move_cursor(m, m.cursor_x - 1, m.cursor_y)
                }
            "right" | "d" | "l" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: '${cmd}' takes no arguments." }
                } else {
                    move_cursor(m, RocNum.min_u64(m.cursor_x + 1, grid_w - 2), m.cursor_y)
                }
            "up" | "w" | "k" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: '${cmd}' takes no arguments." }
                } else if m.cursor_y == 0 {
                    move_cursor(m, m.cursor_x, 0)
                } else {
                    move_cursor(m, m.cursor_x, m.cursor_y - 1)
                }
            "down" | "s" | "j" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: '${cmd}' takes no arguments." }
                } else {
                    move_cursor(m, m.cursor_x, RocNum.min_u64(m.cursor_y + 1, grid_h - 1))
                }
            "at" =>
                if n_tok != 3 {
                    { ..m, notice: "ERROR: usage 'at <x> <y>'." }
                } else {
                    match parse_u64_strict(arg1) {
                        Err(_) => { ..m, notice: "ERROR: invalid x coordinate '${arg1}'." }
                        Ok(x) => match parse_u64_strict(arg2) {
                            Err(_) => { ..m, notice: "ERROR: invalid y coordinate '${arg2}'." }
                            Ok(y) => move_cursor(m, x, y)
                        }
                    }
                }
            "place" =>
                if n_tok == 2 {
                    match parse_gate(arg1) {
                        Err(e) => { ..m, notice: "ERROR: ${e}" }
                        Ok(g) => place_at(m, m.cursor_x, m.cursor_y, g, dir_east)
                    }
                } else if n_tok == 3 {
                    match parse_gate(arg1) {
                        Err(e) => { ..m, notice: "ERROR: ${e}" }
                        Ok(g) => match parse_dir(arg2) {
                            Err(e) => { ..m, notice: "ERROR: ${e}" }
                            Ok(d) => place_at(m, m.cursor_x, m.cursor_y, g, d)
                        }
                    }
                } else {
                    { ..m, notice: "ERROR: usage 'place <gate> [e|s|w|n]'." }
                }
            "put" =>
                if n_tok == 4 or n_tok == 5 {
                    match parse_u64_strict(arg1) {
                        Err(_) => { ..m, notice: "ERROR: invalid x '${arg1}'." }
                        Ok(x) => match parse_u64_strict(arg2) {
                            Err(_) => { ..m, notice: "ERROR: invalid y '${arg2}'." }
                            Ok(y) => match parse_gate(arg3) {
                                Err(e) => { ..m, notice: "ERROR: ${e}" }
                                Ok(g) =>
                                    if n_tok == 4 {
                                        place_at(m, x, y, g, dir_east)
                                    } else {
                                        match parse_dir(arg4) {
                                            Err(e) => { ..m, notice: "ERROR: ${e}" }
                                            Ok(d) => place_at(m, x, y, g, d)
                                        }
                                    }
                            }
                        }
                    }
                } else {
                    { ..m, notice: "ERROR: usage 'put <x> <y> <gate> [e|s|w|n]'." }
                }
            "and" | "or" | "xor" | "nand" | "not" | "wire" | "split" | "delay" | "cross" =>
                if n_tok == 1 {
                    match parse_gate(cmd) {
                        Ok(g) => place_at(m, m.cursor_x, m.cursor_y, g, dir_east)
                        Err(e) => { ..m, notice: "ERROR: ${e}" }
                    }
                } else if n_tok == 2 {
                    match parse_gate(cmd) {
                        Err(e) => { ..m, notice: "ERROR: ${e}" }
                        Ok(g) => match parse_dir(arg1) {
                            Err(e) => { ..m, notice: "ERROR: ${e}" }
                            Ok(d) => place_at(m, m.cursor_x, m.cursor_y, g, d)
                        }
                    }
                } else {
                    { ..m, notice: "ERROR: usage '${cmd} [e|s|w|n]'." }
                }
            "rot" | "rotate" =>
                if n_tok == 1 {
                    rotate_at(m, m.cursor_x, m.cursor_y)
                } else if n_tok == 3 {
                    match parse_u64_strict(arg1) {
                        Err(_) => { ..m, notice: "ERROR: invalid x '${arg1}'." }
                        Ok(x) => match parse_u64_strict(arg2) {
                            Err(_) => { ..m, notice: "ERROR: invalid y '${arg2}'." }
                            Ok(y) => rotate_at(m, x, y)
                        }
                    }
                } else {
                    { ..m, notice: "ERROR: usage 'rot' or 'rot <x> <y>'." }
                }
            "del" | "erase" | "remove" | "x" =>
                if n_tok == 1 {
                    erase_at(m, m.cursor_x, m.cursor_y)
                } else if n_tok == 3 {
                    match parse_u64_strict(arg1) {
                        Err(_) => { ..m, notice: "ERROR: invalid x '${arg1}'." }
                        Ok(x) => match parse_u64_strict(arg2) {
                            Err(_) => { ..m, notice: "ERROR: invalid y '${arg2}'." }
                            Ok(y) => erase_at(m, x, y)
                        }
                    }
                } else {
                    { ..m, notice: "ERROR: usage 'del' or 'del <x> <y>'." }
                }
            "clear" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: 'clear' takes no arguments." }
                } else {
                    clear_board(m)
                }
            "run" | "sim" | "test" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: '${cmd}' takes no arguments." }
                } else {
                    run_simulation(m)
                }
            "next" | "n" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: 'next' takes no arguments." }
                } else {
                    next_lv = if m.level >= total_levels { 1 } else { m.level + 1 }
                    switch_level(m, next_lv)
                }
            "prev" | "p" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: 'prev' takes no arguments." }
                } else {
                    prev_lv = if m.level <= 1 { total_levels } else { m.level - 1 }
                    switch_level(m, prev_lv)
                }
            "level" | "lv" =>
                if n_tok != 2 {
                    { ..m, notice: "ERROR: usage 'level <1-8>'." }
                } else {
                    match parse_u64_strict(arg1) {
                        Err(_) => { ..m, notice: "ERROR: invalid level '${arg1}'." }
                        Ok(lv) => switch_level(m, lv)
                    }
                }
            "reset" | "retry" | "restart" | "r" =>
                if n_tok != 1 {
                    { ..m, notice: "ERROR: '${cmd}' takes no arguments." }
                } else {
                    reset_campaign(m)
                }
            "seed" =>
                if n_tok != 2 {
                    { ..m, notice: "ERROR: usage 'seed <n>'." }
                } else {
                    match parse_u64_strict(arg1) {
                        Err(_) => { ..m, notice: "ERROR: invalid seed '${arg1}'." }
                        Ok(s) => reseed_campaign(m, s)
                    }
                }
            "truth" | "table" => toggle_inspect(m, "truth", "truth table")
            "trace" | "replay" => toggle_inspect(m, "trace", "replay timeline")
            "records" => toggle_inspect(m, "records", "records JSON")
            "help" | "?" => toggle_inspect(m, "help", "command help")
            "look" | "back" | "board" | "close" => { ..m, inspect: "", notice: "Circuit board view." }
            _ => { ..m, notice: "ERROR: unknown command '${cmd}'. Type 'help'." }
        }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
        if next.score > m.score and m.difficulty != "normal" {
            delta = next.score - m.score
            { ..next, score: m.score + Cohort.difficulty_score_bonus(delta, m.difficulty) }
        } else {
            next
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _dt, input| apply_command(m, input)

stdio_update : Model, Str -> Model
stdio_update = |m, input| apply_command(m, input)

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (with Tamper Rejection)
# ---------------------------------------------------------------------------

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
id_raw_snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "SC1:${m.base_seed.to_str()}:${count.to_str()}:${tape}"
}

split_first_colon : Str -> Try({ head : Str, rest : Str }, Str)
split_first_colon = |text| {
    bytes = Str.to_utf8(text)
    pos = List.fold_with_index(bytes, 999999.U64, |acc, b, i| {
        if acc == 999999 and b == 58 { i } else { acc }
    })
    if pos == 999999 {
        Err("missing colon")
    } else {
        head = match Str.from_utf8(List.sublist(bytes, { start: 0, len: pos })) {
            Ok(s) => s
            Err(_) => ""
        }
        rest_len = List.len(bytes) - (pos + 1)
        rest = match Str.from_utf8(List.sublist(bytes, { start: pos + 1, len: rest_len })) {
            Ok(s) => s
            Err(_) => ""
        }
        Ok({ head, rest })
    }
}

replay_tape : Model, List(Str) -> Try(Model, Str)
replay_tape = |start_m, cmds| {
    List.fold(cmds, Ok(start_m), |acc, cmd| match acc {
        Err(e) => Err(e)
        Ok(cur) => {
            prev_len = List.len(cur.command_log)
            next = apply_command(cur, cmd)
            if List.len(next.command_log) != prev_len + 1 or RocText.starts_with(next.notice, "ERROR:") {
                Err("invalid tape command")
            } else {
                Ok(next)
            }
        }
    })
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    match split_first_colon(raw) {
        Err(_) => init(0)
        Ok(p1) =>
            if p1.head != "SC1" {
                init(0)
            } else {
                match split_first_colon(p1.rest) {
                    Err(_) => init(0)
                    Ok(p2) => match parse_u64_strict(p2.head) {
                        Err(_) => init(0)
                        Ok(seed) =>
                            if seed >= seed_mod {
                                init(0)
                            } else {
                                match split_first_colon(p2.rest) {
                                    Err(_) => init(0)
                                    Ok(p3) => match parse_u64_strict(p3.head) {
                                        Err(_) => init(0)
                                        Ok(count) =>
                                            if count > max_command_log {
                                                init(0)
                                            } else if count == 0 {
                                                if p3.rest == "" { init(seed) } else { init(0) }
                                            } else if p3.rest == "" {
                                                init(0)
                                            } else {
                                                cmds = Str.split_on(p3.rest, ";")
                                                if List.len(cmds) != count {
                                                    init(0)
                                                } else {
                                                    match replay_tape(init(seed), cmds) {
                                                        Ok(restored) => restored
                                                        Err(_) => init(0)
                                                    }
                                                }
                                            }
                                    }
                                }
                            }
                    }
                }
            }
    }
}

# ---------------------------------------------------------------------------
# Records JSON (with app_result & id.replay-overlay/v1)
# ---------------------------------------------------------------------------

json_escape : Str -> Str
json_escape = |s| {
    match RocJson.encode(RocJson.String(s)) {
        Ok(encoded) => encoded
        Err(_) => "\"\""
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |m| {
    spec = level_spec(m.level)
    gates = count_gates(m.board)
    parts = count_parts(m.board)
    cleared_n = count_cleared(m.cleared_levels)
    outcome = if cleared_n == total_levels {
        "win"
    } else if m.phase == "cleared" {
        "cleared"
    } else if m.phase == "failed" {
        "loss"
    } else {
        "in_progress"
    }
    summary = "Lv${m.level.to_str()}/${total_levels.to_str()} ${spec.name}; cleared=${cleared_n.to_str()}/${total_levels.to_str()}; score=${m.score.to_str()}; best=${m.best_score.to_str()}"
    app_result_json = Str.join_with([
        "{\"app_id\":\"signal-circuit\"",
        "\"result_kind\":\"score\"",
        "\"players\":[\"p1\"]",
        "\"score\":${m.score.to_str()}",
        "\"outcome\":${json_escape(outcome)}",
        "\"summary\":${json_escape(summary)}}",
    ], ",")
    overlay_json = Overlay.encode_json(m.timeline)
    Str.join_with([
        "{\"app_id\":\"signal-circuit\"",
        "\"seed\":${m.seed.to_str()}",
        "\"level\":${m.level.to_str()}",
        "\"level_name\":${json_escape(spec.name)}",
        "\"attempt\":${m.attempt.to_str()}",
        "\"turns\":${m.turns.to_str()}",
        "\"score\":${m.score.to_str()}",
        "\"best_score\":${m.best_score.to_str()}",
        "\"levels_cleared\":${cleared_n.to_str()}",
        "\"best_levels_cleared\":${m.best_levels_cleared.to_str()}",
        "\"gate_count\":${gates.to_str()}",
        "\"part_count\":${parts.to_str()}",
        "\"gate_par\":${spec.gate_par.to_str()}",
        "\"cycle_par\":${spec.cycle_par.to_str()}",
        "\"last_cycles\":${m.last_sim.max_cycles.to_str()}",
        "\"rows_passed\":${m.last_sim.rows_passed.to_str()}",
        "\"rows_total\":${m.last_sim.rows_total.to_str()}",
        "\"phase\":${json_escape(m.phase)}",
        "\"replay_overlay\":${overlay_json}",
        "\"app_result\":${app_result_json}}",
    ], ",")
}

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# Escape-Free ASCII View & Layout (<= 78 columns)
# ---------------------------------------------------------------------------

clip_78 : Str -> Str
clip_78 = |line| {
    bytes = Str.to_utf8(line)
    if List.len(bytes) <= 78 {
        line
    } else {
        match Str.from_utf8(List.take_first(bytes, 78)) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

pad_2 : Str -> Str
pad_2 = |s| {
    n = List.len(Str.to_utf8(s))
    if n == 0 {
        "  "
    } else if n == 1 {
        "${s} "
    } else {
        match Str.from_utf8(List.take_first(Str.to_utf8(s), 2)) {
            Ok(v) => v
            Err(_) => "  "
        }
    }
}

render_cell : Model, LevelSpec, U64, U64 -> Str
render_cell = |m, spec, x, y| {
    if x == 0 {
        lbl = find_pin_label(spec.inputs, y)
        if lbl == "" { " | " } else { "${pad_2(lbl)}>" }
    } else if x == grid_w - 1 {
        lbl = find_pin_label(spec.outputs, y)
        if lbl == "" { " | " } else { ">${pad_2(lbl)}" }
    } else {
        c = get_cell(m.board, x, y)
        body = match c.kind {
            Empty => ".."
            _ => "${gate_code(c.kind)}${dir_char(c.dir)}"
        }
        if x == m.cursor_x and y == m.cursor_y {
            "[${body}]"
        } else {
            " ${body} "
        }
    }
}

render_board_row : Model, LevelSpec, U64 -> Str
render_board_row = |m, spec, y| {
    xs = [0.U64, 1, 2, 3, 4, 5, 6, 7, 8, 9]
    cells = List.map(xs, |x| render_cell(m, spec, x, y))
    "y${y.to_str()} ${Str.join_with(cells, "")}"
}

header_line : Model -> Str
header_line = |m| {
    spec = level_spec(m.level)
    clip_78("=== SIGNAL CIRCUIT === Lv${m.level.to_str()}/${total_levels.to_str()} ${spec.name} | Seed ${m.seed.to_str()} | Pts ${m.score.to_str()} (Best ${m.best_score.to_str()})")
}

status_line : Model -> Str
status_line = |m| {
    spec = level_spec(m.level)
    gates = count_gates(m.board)
    parts = count_parts(m.board)
    cleared_n = count_cleared(m.cleared_levels)
    sim_str = if m.last_sim.ran {
        "Sim ${m.last_sim.rows_passed.to_str()}/${m.last_sim.rows_total.to_str()} (${m.last_sim.max_cycles.to_str()}t)"
    } else {
        "Sim pending (${spec.rows |> List.len |> U64.to_str} rows)"
    }
    clip_78("Gates ${gates.to_str()}/${spec.gate_par.to_str()} | Parts ${parts.to_str()} | ParC ${spec.cycle_par.to_str()} | Cleared ${cleared_n.to_str()}/${total_levels.to_str()} | ${sim_str}")
}

buttons_line : Model -> Str
buttons_line = |m| {
    if m.inspect != "" {
        "Buttons: [back] [run] [truth] [trace] [records] [help]"
    } else {
        "Buttons: [left] [right] [up] [down] [wire] [not] [and] [or] [xor] [rot] [del] [run] [next] [truth] [help]"
    }
}

view_main : Model -> Str
view_main = |m| {
    spec = level_spec(m.level)
    col_hdr = "   IN   x1  x2  x3  x4  x5  x6  x7  x8  OUT"
    rows = List.map([0.U64, 1, 2, 3, 4], |y| render_board_row(m, spec, y))
    goal_ln = clip_78("GOAL: ${spec.desc}")
    notice_ln = clip_78("> ${m.notice}")
    Str.join_with(
        List.concat(
            [header_line(m), goal_ln, status_line(m), col_hdr],
            List.concat(rows, [notice_ln, clip_78(buttons_line(m))]),
        ),
        "\n",
    )
}

view_truth : Model -> Str
view_truth = |m| {
    spec = level_spec(m.level)
    in_hdr = Str.join_with(List.map(spec.inputs, |p| p.label), ",")
    out_hdr = Str.join_with(List.map(spec.outputs, |p| p.label), ",")
    row_lines = List.map_with_index(spec.rows, |row, idx| {
        base = "  R${(idx + 1).to_str()}: in=[${bits_str(row.inputs)}] exp=[${bits_str(row.expected)}]"
        if m.last_sim.ran {
            match List.get(m.last_sim.rows, idx) {
                Ok(r) => {
                    tag = if r.passed { "PASS" } else if r.oscillated { "OSC" } else { "FAIL" }
                    clip_78("${base} got=[${bits_str(r.actual)}] ${r.cycles.to_str()}t ${tag}")
                }
                Err(_) => clip_78(base)
            }
        } else {
            clip_78(base)
        }
    })
    Str.join_with(
        List.concat(
            [header_line(m), clip_78("TRUTH TABLE (${in_hdr} -> ${out_hdr}):")],
            List.concat(row_lines, [clip_78("> ${m.notice}"), clip_78(buttons_line(m))]),
        ),
        "\n",
    )
}

view_trace : Model -> Str
view_trace = |m| {
    att_n = Overlay.attempt_count(m.timeline)
    clr_n = Overlay.cleared_count(m.timeline)
    fail_n = Overlay.failed_count(m.timeline)
    dur = Overlay.duration_ticks(m.timeline)
    att_lines = List.map(m.timeline.attempts, |a| {
        out_s = match a.outcome {
            Cleared => "CLEARED"
            Failed(info) => "FAILED(${info.cause})"
        }
        clip_78("  ${a.attempt_id}: ${a.label} frames=${List.len(a.frames).to_str()} ${out_s}")
    })
    summary = clip_78("REPLAY OVERLAY (id.replay-overlay/v1): attempts=${att_n.to_str()} cleared=${clr_n.to_str()} failed=${fail_n.to_str()} dur=${dur.to_str()}t")
    Str.join_with(
        List.concat(
            [header_line(m), summary],
            List.concat(att_lines, [clip_78("> ${m.notice}"), clip_78(buttons_line(m))]),
        ),
        "\n",
    )
}

view_help : Model -> Str
view_help = |m| {
    lines = [
        header_line(m),
        "MOVE: left/right/up/down (a/d/w/s) | at <x> <y> (x=1..8, y=0..4)",
        "PLACE: put <x> <y> <gate> [e|s|w|n] | place <gate> [dir] | <gate> [dir]",
        "GATES: wire(W) split(S) cross(+) not(!) and(&) or(|) xor(X) nand(N) delay(D)",
        "EDIT: rot [x y] (rotate CW) | del [x y] (erase) | clear (wipe board)",
        "SIM: run/sim/test (evaluate truth table) | next/prev | level <1-8>",
        "META: truth | trace | records | reset | seed <n> | back | help",
        clip_78("> ${m.notice}"),
        clip_78(buttons_line(m)),
    ]
    Str.join_with(lines, "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        "${clip_78("> ${m.notice}")}\n${records(m)}\n${clip_78(buttons_line(m))}"
    } else if m.inspect == "truth" {
        view_truth(m)
    } else if m.inspect == "trace" {
        view_trace(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| view(m)

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

# ---------------------------------------------------------------------------
# Helpers for Inline Expect Tests
# ---------------------------------------------------------------------------

run_cmds : Model, List(Str) -> Model
run_cmds = |m, cmds| List.fold(cmds, m, |cur, c| apply_command(cur, c))

# ---------------------------------------------------------------------------
# Inline Expect Tests (>= 25 genuine tests)
# ---------------------------------------------------------------------------

# 1. Init defaults and seed normalization
expect {
    m = init(1000042)
    m.seed == 42 and m.level == 1 and m.score == 0 and m.best_score == 0 and m.attempt == 1
}

# 2. Gate placement and coordinate validation
expect {
    m0 = init(7)
    m1 = apply_command(m0, "put 1 2 not e")
    c = get_cell(m1.board, 1, 2)
    m2 = apply_command(m1, "put 0 2 not e")
    c.kind == Not and c.dir == dir_east and RocText.starts_with(m2.notice, "ERROR:")
}

# 3. Rotation cycles E -> S -> W -> N -> E
expect {
    m0 = run_cmds(init(1), ["put 2 2 wire e", "rot 2 2", "rot 2 2", "rot 2 2", "rot 2 2"])
    m1 = run_cmds(init(1), ["put 2 2 wire e", "rot 2 2"])
    get_cell(m0.board, 2, 2).dir == dir_east and get_cell(m1.board, 2, 2).dir == dir_south
}

# 4. Deletion and clear board
expect {
    m1 = run_cmds(init(1), ["put 1 2 not e", "put 2 2 wire e", "del 1 2"])
    m2 = apply_command(m1, "clear")
    get_cell(m1.board, 1, 2).kind == Empty and count_parts(m1.board) == 1 and count_parts(m2.board) == 0
}

# 5. Cursor movement and shorthand placement
expect {
    m = run_cmds(init(1), ["at 3 1", "right", "down", "and s"])
    c = get_cell(m.board, 4, 2)
    m.cursor_x == 4 and m.cursor_y == 2 and c.kind == And and c.dir == dir_south
}

# 6. Level 1 (Inverter): genuine passing circuit + par scoring (3 stars)
expect {
    m = run_cmds(init(10), [
        "put 1 2 not e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m.last_sim.all_passed and m.last_sim.rows_passed == 2 and m.last_sim.gate_count == 1 and m.score == 300 and m.best_score == 300
}

# 7. Level 1 failing circuit: wire without NOT fails both rows
expect {
    m = run_cmds(init(10), [
        "put 1 2 wire e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    !m.last_sim.all_passed and m.last_sim.rows_passed == 0 and m.phase == "failed"
}

# 8. Unconnected output stays Undriven (does not falsely match expected 0)
expect {
    m = apply_command(init(5), "run")
    !m.last_sim.all_passed and m.last_sim.rows_passed == 0
}

# 9. DELAY gate adds +1 cycle compared to WIRE while preserving logic
expect {
    m_wire = run_cmds(init(1), [
        "put 1 2 not e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m_delay = run_cmds(init(1), [
        "put 1 2 not e",
        "put 2 2 delay e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m_wire.last_sim.all_passed and m_delay.last_sim.all_passed and m_delay.last_sim.max_cycles == m_wire.last_sim.max_cycles + 1
}

# 10. Oscillation / feedback loop detection (NOT + SPLIT ring oscillator on A=0)
expect {
    m = run_cmds(init(1), [
        "put 1 2 not e",
        "put 2 2 split e",
        "put 2 1 wire w",
        "put 1 1 wire s",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m.last_sim.oscillated and !m.last_sim.all_passed
}

# 11. AND gate truth table (isolated via Level 5 pins A@y1, B@y3 -> EQ@y2)
expect {
    m = run_cmds(init(1), [
        "level 5",
        "put 1 1 wire s",
        "put 1 3 wire n",
        "put 1 2 and e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    # Rows: 00->0, 01->0, 10->0, 11->1; Level 5 expects 1,0,0,1 so 3 of 4 rows match
    m.last_sim.rows_passed == 3 and !m.last_sim.all_passed
}

# 12. OR gate truth table (00->0, 01->1, 10->1, 11->1; Level 5 expects 1,0,0,1 -> 1 match)
expect {
    m = run_cmds(init(1), [
        "level 5",
        "put 1 1 wire s",
        "put 1 3 wire n",
        "put 1 2 or e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m.last_sim.rows_passed == 1 and !m.last_sim.all_passed
}

# 13. NAND gate truth table (00->1, 01->1, 10->1, 11->0; Level 5 expects 1,0,0,1 -> 1 match)
expect {
    m = run_cmds(init(1), [
        "level 5",
        "put 1 1 wire s",
        "put 1 3 wire n",
        "put 1 2 nand e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m.last_sim.rows_passed == 1 and !m.last_sim.all_passed
}

# 14. Level 5 (Comparator) genuine passing solution using XOR + NOT
expect {
    m = run_cmds(init(1), [
        "level 5",
        "put 1 1 wire s",
        "put 1 3 wire n",
        "put 1 2 xor e",
        "put 2 2 not e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m.last_sim.all_passed and m.last_sim.rows_passed == 4 and m.last_sim.gate_count == 2 and m.score == 700
}

# 15. Level 4 (Parity Checker: A XOR B XOR C) genuine passing solution across all 8 rows
expect {
    m = run_cmds(init(1), [
        "level 4",
        "put 1 0 wire s",
        "put 1 1 wire s",
        "put 1 2 xor e",
        "put 1 4 wire e",
        "put 2 4 wire n",
        "put 2 3 wire n",
        "put 2 2 xor e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m.last_sim.all_passed and m.last_sim.rows_passed == 8 and m.last_sim.gate_count == 2
}

# 16. Level 2 (Half-Adder) genuine passing solution exercising SPLIT + CROSS + XOR + AND
expect {
    m = run_cmds(init(1), [
        "level 2",
        "put 1 1 split e",
        "put 1 2 wire s",
        "put 1 3 cross e",
        "put 2 3 split e",
        "put 2 2 wire n",
        "put 2 1 xor e",
        "put 3 1 wire e",
        "put 4 1 wire e",
        "put 5 1 wire e",
        "put 6 1 wire e",
        "put 7 1 wire e",
        "put 8 1 wire e",
        "put 1 4 wire e",
        "put 2 4 cross e",
        "put 3 4 wire n",
        "put 3 3 and e",
        "put 4 3 wire e",
        "put 5 3 wire e",
        "put 6 3 wire e",
        "put 7 3 wire e",
        "put 8 3 wire e",
        "run",
    ])
    m.last_sim.all_passed and m.last_sim.rows_passed == 4 and m.last_sim.gate_count == 2
}

# 17. Level 7 (Decoder: Y0 = EN & !S, Y1 = EN & S) genuine passing solution
expect {
    m = run_cmds(init(1), [
        "level 7",
        "put 1 1 split e",
        "put 1 2 wire s",
        "put 1 3 cross e",
        "put 2 3 split e",
        "put 2 2 not n",
        "put 2 1 and e",
        "put 3 1 wire e",
        "put 4 1 wire e",
        "put 5 1 wire e",
        "put 6 1 wire e",
        "put 7 1 wire e",
        "put 8 1 wire e",
        "put 1 4 wire e",
        "put 2 4 cross e",
        "put 3 4 wire n",
        "put 3 3 and e",
        "put 4 3 wire e",
        "put 5 3 wire e",
        "put 6 3 wire e",
        "put 7 3 wire e",
        "put 8 3 wire e",
        "run",
    ])
    m.last_sim.all_passed and m.last_sim.rows_passed == 4 and m.last_sim.gate_count == 3
}

# 18. Over-par gate count lowers score vs par solution
expect {
    s_par = score_circuit(level_spec(1), 1, 9)
    s_over = score_circuit(level_spec(1), 4, 9)
    s_par.stars == 3 and s_over.stars == 2 and s_par.points > s_over.points
}

# 19. Over-par cycle count lowers score vs par solution
expect {
    s_par = score_circuit(level_spec(1), 1, 9)
    s_slow = score_circuit(level_spec(1), 1, 16)
    s_par.stars == 3 and s_slow.stars == 2 and s_par.points > s_slow.points
}

# 20. Multi-level progression with next/prev and cumulative campaign score
expect {
    m = run_cmds(init(1), [
        "put 1 2 not e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
        "next",
        "level 5",
        "put 1 1 wire s",
        "put 1 3 wire n",
        "put 1 2 xor e",
        "put 2 2 not e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    count_cleared(m.cleared_levels) == 2 and m.score == 1000 and m.best_score == 1000
}

# 21. Persistent best_score, best_levels_cleared, attempt, and timeline across reset
expect {
    m1 = run_cmds(init(1), [
        "put 1 2 not e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    m2 = apply_command(m1, "reset")
    m2.score == 0 and m2.best_score == 300 and m2.best_levels_cleared == 1 and m2.attempt == 2 and Overlay.attempt_count(m2.timeline) == 1
}

# 22. Seeded determinism: identical seed + commands yield identical snapshot and records
expect {
    cmds = ["put 1 2 not e", "put 2 2 wire e", "run", "reset", "seed 99"]
    a = run_cmds(init(42), cmds)
    b = run_cmds(init(42), cmds)
    snapshot(a) == snapshot(b) and records(a) == records(b) and view(a) == view(b)
}

# 23. Canonical snapshot / restore round-trip preserves full state
expect {
    m = run_cmds(init(77), [
        "put 1 2 not e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
        "reset",
    ])
    snap = snapshot(m)
    restored = restore(snap)
    RocText.starts_with(snap, "SC1:77:") and restored.best_score == 300 and restored.attempt == 2 and snapshot(restored) == snap
}

# 24. Snapshot restore rejects malformed / tampered inputs cleanly to init(0)
expect {
    r1 = restore("")
    r2 = restore("BAD:1:0:")
    r3 = restore("SC1:9999999:0:")
    r4 = restore("SC1:5:2:put 1 2 not e")
    r5 = restore("SC1:5:1:forged_cmd")
    r6 = restore("SC1:5:1:put 0 2 not e")
    r1.seed == 0 and r2.seed == 0 and r3.seed == 0 and r4.seed == 0 and r5.seed == 0 and r6.seed == 0
}

# 25. Records JSON preserves app_result and id.replay-overlay/v1 schema
expect {
    m = run_cmds(init(12), ["put 1 2 not e", "run"])
    rec = records(m)
    decoded = RocJson.decode(rec)
    decoded.is_ok()
        and Str.contains(rec, "\"app_id\":\"signal-circuit\"")
        and Str.contains(rec, "\"app_result\":{")
        and Str.contains(rec, "\"result_kind\":\"score\"")
        and Str.contains(rec, "\"id.replay-overlay/v1\"")
        and Str.contains(rec, "\"attemptId\":")
        and Str.contains(rec, "\"frames\":[")
}

# 26. Replay overlay records both Failed and Cleared attempts with frame timelines
expect {
    m = run_cmds(init(3), [
        "run",
        "put 1 2 not e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ])
    Overlay.attempt_count(m.timeline) == 2
        and Overlay.failed_count(m.timeline) == 1
        and Overlay.cleared_count(m.timeline) == 1
}

# 27. All 8 levels exist with valid truth tables and positive par budgets
expect {
    levels = [1.U64, 2, 3, 4, 5, 6, 7, 8]
    List.fold(levels, Bool.True, |ok, lv| {
        s = level_spec(lv)
        ok and s.num == lv and List.len(s.rows) >= 2 and s.gate_par >= 1 and s.cycle_par >= 8
    })
}

# 28. View is escape-free (no 0x1B) and <= 78 columns across all inspect modes, wants is "{}"
expect {
    m0 = init(1)
    views = [
        view(m0),
        view(apply_command(m0, "truth")),
        view(apply_command(m0, "trace")),
        view(apply_command(m0, "help")),
        layout(m0, 80, 24),
        stdio_view(stdio_init(1)),
    ]
    no_esc = List.fold(views, Bool.True, |ok, v| {
        has_esc = List.any(Str.to_utf8(v), |b| b == 27)
        within_78 = List.fold(Str.split_on(v, "\n"), Bool.True, |w_ok, ln| w_ok and List.len(Str.to_utf8(ln)) <= 78)
        ok and !has_esc and within_78
    })
    no_esc and wants(m0) == "{}"
}

# 29. run -> reset and run -> seed do not duplicate attemptId; active building attempts archive cleanly
expect {
    lv1_cmds = [
        "put 1 2 not e",
        "put 2 2 wire e",
        "put 3 2 wire e",
        "put 4 2 wire e",
        "put 5 2 wire e",
        "put 6 2 wire e",
        "put 7 2 wire e",
        "put 8 2 wire e",
        "run",
    ]
    m_after_run = run_cmds(init(7), lv1_cmds)
    m_reset = apply_command(m_after_run, "reset")
    m_seed = apply_command(m_after_run, "seed 42")
    rec_reset = records(m_reset)
    rec_seed = records(m_seed)
    reset_id_occurrences = List.len(Str.split_on(rec_reset, "\"attemptId\":\"att-1-lv1-t9\"")) - 1
    seed_id_occurrences = List.len(Str.split_on(rec_seed, "\"attemptId\":\"att-1-lv1-t9\"")) - 1
    # In-progress building attempt with edits archives once on reset and once on reseed with distinct IDs
    m_aborted = run_cmds(init(7), ["put 1 2 not e", "reset", "put 1 2 not e", "seed 42"])
    rec_aborted = records(m_aborted)
    Overlay.attempt_count(m_reset.timeline) == 1
        and Overlay.cleared_count(m_reset.timeline) == 1
        and Overlay.failed_count(m_reset.timeline) == 0
        and reset_id_occurrences == 1
        and !Str.contains(rec_reset, "\"cause\":\"reset\"")
        and Overlay.attempt_count(m_seed.timeline) == 1
        and Overlay.cleared_count(m_seed.timeline) == 1
        and Overlay.failed_count(m_seed.timeline) == 0
        and seed_id_occurrences == 1
        and !Str.contains(rec_seed, "\"cause\":\"reseed\"")
        and Overlay.attempt_count(m_aborted.timeline) == 2
        and Overlay.failed_count(m_aborted.timeline) == 2
        and Str.contains(rec_aborted, "\"attemptId\":\"att-1-lv1-t1\"")
        and Str.contains(rec_aborted, "\"attemptId\":\"att-2-lv1-t1\"")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = stdio_init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
