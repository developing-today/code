import sudoku.Grid
import lib.RocText
import midway.CommandLog
import primitives.Cohort

## Cage Sudoku: pure-Roc logic puzzle suite (4x4 KenKen/Calcudoku, 4x4 Killer,
## 9x9 Classic Sudoku, and 9x9 Cage Sudoku) wrapping id-cage-sudoku.
## Zero-I/O, escape-free ASCII (<= 78 cols), deterministic seeds, and CS1
## snapshot/restore replay across all 8 BBS/web/native platforms.

CageOp : [Add, Sub, Mul, Div, Fixed]

OpCage : {
    label : Str,
    op : CageOp,
    target : U64,
    sum_target : U64,
    cells : List(U64),
}

PuzzleDef : {
    id : U64,
    slug : Str,
    name : Str,
    side : U64,
    block : U64,
    cages : List(OpCage),
    givens : List(U8),
    solution : List(U8),
}

UndoEntry : {
    board : List(U8),
    notes : List(List(U8)),
}

Model : {
    seed : U64,
    puzzle_id : U64,
    board : List(U8),
    notes : List(List(U8)),
    undo_stack : List(UndoEntry),
    moves : U64,
    hints_used : U64,
    mistakes : U64,
    puzzle_mistakes : U64,
    puzzle_hints : U64,
    strikes_by : List(U64),
    hints_by : List(U64),
    solved_ids : List(U64),
    solved : Bool,
    phase : Str,
    inspect : Str,
    notice : Str,
    command_log : List(Str),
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
# Constants & Small Helpers
# ---------------------------------------------------------------------------

max_command_log : U64
max_command_log = 960

max_undo_depth : U64
max_undo_depth = 128

list_set : List(a), U64, a -> List(a)
list_set = |xs, idx, val| List.map_with_index(xs, |old, i| if i == idx { val } else { old })

drop_last : List(a) -> List(a)
drop_last = |xs| {
    n = List.len(xs)
    if n == 0 { [] } else { List.take_first(xs, n - 1) }
}

last_of : List(a) -> Try(a, [Empty])
last_of = |xs| {
    n = List.len(xs)
    if n == 0 { Err(Empty) } else {
        match List.get(xs, n - 1) {
            Ok(v) => Ok(v)
            Err(_) => Err(Empty)
        }
    }
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.keep_if(Str.to_utf8(RocText.lowercase(Str.trim(raw))), |b| b != 58 and b != 59 and b != 10 and b != 13)
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

parse_u64 : Str -> Try(U64, [Invalid])
parse_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        match U64.from_str(raw) {
            Ok(n) => Ok(n)
            Err(_) => Err(Invalid)
        }
    }
}

wrap_lines : List(Str), U64, Str -> List(Str)
wrap_lines = |tokens, width, prefix| {
    start_len = List.len(Str.to_utf8(prefix))
    folded = List.fold(tokens, { lines: [], cur: prefix, cur_len: start_len, first: Bool.True }, |acc, tok| {
        tlen = List.len(Str.to_utf8(tok))
        if acc.first {
            { ..acc, cur: "${acc.cur}${tok}", cur_len: acc.cur_len + tlen, first: Bool.False }
        } else if acc.cur_len + 1 + tlen <= width {
            { ..acc, cur: "${acc.cur} ${tok}", cur_len: acc.cur_len + 1 + tlen }
        } else {
            { lines: List.append(acc.lines, acc.cur), cur: "  ${tok}", cur_len: 2 + tlen, first: Bool.False }
        }
    })
    if folded.first { [] } else { List.append(folded.lines, folded.cur) }
}

op_char : CageOp -> Str
op_char = |op| match op {
    Add => "+"
    Sub => "-"
    Mul => "*"
    Div => "/"
    Fixed => "="
}

cage_tag : OpCage -> Str
cage_tag = |c| "${c.target.to_str()}${op_char(c.op)}"

# ---------------------------------------------------------------------------
# Curated Verified-Unique Puzzles (4 puzzles across 4x4 & 9x9)
# ---------------------------------------------------------------------------

oc : Str, CageOp, U64, U64, List(U64) -> OpCage
oc = |label, op, target, sum_target, cells| { label, op, target, sum_target, cells }

# Puzzle 1: 4x4 KenKen / Calcudoku (+, -, *, /, =), zero locked givens, unique solution.
puzzle_1_kenken : PuzzleDef
puzzle_1_kenken = {
    id: 1,
    slug: "kenken",
    name: "4x4 KenKen",
    side: 4,
    block: 2,
    cages: [
        oc("a", Add, 4, 4, [0, 4]),
        oc("b", Mul, 6, 5, [1, 2]),
        oc("c", Div, 2, 6, [3, 7]),
        oc("d", Mul, 8, 7, [5, 8, 9]),
        oc("e", Sub, 3, 5, [6, 10]),
        oc("f", Div, 3, 4, [11, 15]),
        oc("g", Add, 7, 7, [12, 13]),
        oc("h", Fixed, 2, 2, [14]),
    ],
    givens: List.repeat(0.U8, 16),
    solution: [1, 2, 3, 4, 3, 4, 1, 2, 2, 1, 4, 3, 4, 3, 2, 1],
}

# Puzzle 2: 4x4 Killer Sudoku (sum cages only, zero givens), unique solution.
puzzle_2_killer : PuzzleDef
puzzle_2_killer = {
    id: 2,
    slug: "killer",
    name: "4x4 Killer",
    side: 4,
    block: 2,
    cages: [
        oc("a", Add, 7, 7, [0, 1, 4]),
        oc("b", Add, 7, 7, [2, 3]),
        oc("c", Add, 7, 7, [5, 9]),
        oc("d", Add, 5, 5, [6, 10]),
        oc("e", Add, 3, 3, [7, 11]),
        oc("f", Add, 4, 4, [8, 12]),
        oc("g", Add, 7, 7, [13, 14, 15]),
    ],
    givens: List.repeat(0.U8, 16),
    solution: [2, 1, 4, 3, 4, 3, 2, 1, 1, 4, 3, 2, 3, 2, 1, 4],
}

# Puzzle 3: 9x9 Classic Sudoku (30 locked givens; 9 row-sum-45 Grid.Cages so
# Grid.check validates units and Grid.candidates computes peer-only candidates).
puzzle_3_classic : PuzzleDef
puzzle_3_classic = {
    id: 3,
    slug: "classic",
    name: "9x9 Classic",
    side: 9,
    block: 3,
    cages: [
        oc("r1", Add, 45, 45, [0, 1, 2, 3, 4, 5, 6, 7, 8]),
        oc("r2", Add, 45, 45, [9, 10, 11, 12, 13, 14, 15, 16, 17]),
        oc("r3", Add, 45, 45, [18, 19, 20, 21, 22, 23, 24, 25, 26]),
        oc("r4", Add, 45, 45, [27, 28, 29, 30, 31, 32, 33, 34, 35]),
        oc("r5", Add, 45, 45, [36, 37, 38, 39, 40, 41, 42, 43, 44]),
        oc("r6", Add, 45, 45, [45, 46, 47, 48, 49, 50, 51, 52, 53]),
        oc("r7", Add, 45, 45, [54, 55, 56, 57, 58, 59, 60, 61, 62]),
        oc("r8", Add, 45, 45, [63, 64, 65, 66, 67, 68, 69, 70, 71]),
        oc("r9", Add, 45, 45, [72, 73, 74, 75, 76, 77, 78, 79, 80]),
    ],
    givens: [
        5, 3, 0, 0, 7, 0, 0, 0, 0,
        6, 0, 0, 1, 9, 5, 0, 0, 0,
        0, 9, 8, 0, 0, 0, 0, 6, 0,
        8, 0, 0, 0, 6, 0, 0, 0, 3,
        4, 0, 0, 8, 0, 3, 0, 0, 1,
        7, 0, 0, 0, 2, 0, 0, 0, 6,
        0, 6, 0, 0, 0, 0, 2, 8, 0,
        0, 0, 0, 4, 1, 9, 0, 0, 5,
        0, 0, 0, 0, 8, 0, 0, 7, 9,
    ],
    solution: [
        5, 3, 4, 6, 7, 8, 9, 1, 2,
        6, 7, 2, 1, 9, 5, 3, 4, 8,
        1, 9, 8, 3, 4, 2, 5, 6, 7,
        8, 5, 9, 7, 6, 1, 4, 2, 3,
        4, 2, 6, 8, 5, 3, 7, 9, 1,
        7, 1, 3, 9, 2, 4, 8, 5, 6,
        9, 6, 1, 5, 3, 7, 2, 8, 4,
        2, 8, 7, 4, 1, 9, 6, 3, 5,
        3, 4, 5, 2, 8, 6, 1, 7, 9,
    ],
}

# Puzzle 4: 9x9 Cage Sudoku (47 sum cages partitioning all 81 cells), unique solution.
puzzle_4_cage : PuzzleDef
puzzle_4_cage = {
    id: 4,
    slug: "cage",
    name: "9x9 Cage",
    side: 9,
    block: 3,
    cages: [
        oc("a", Add, 5, 5, [0]),
        oc("b", Add, 9, 9, [1, 2]),
        oc("c", Add, 1, 1, [3]),
        oc("d", Add, 3, 3, [4]),
        oc("e", Add, 17, 17, [5, 6]),
        oc("f", Add, 10, 10, [7, 8]),
        oc("g", Add, 10, 10, [9, 10]),
        oc("h", Add, 14, 14, [11, 12]),
        oc("i", Add, 2, 2, [13]),
        oc("j", Add, 7, 7, [14, 15]),
        oc("k", Add, 5, 5, [16]),
        oc("l", Add, 7, 7, [17]),
        oc("m", Add, 11, 11, [18, 19]),
        oc("n", Add, 9, 9, [20, 21]),
        oc("o", Add, 6, 6, [22]),
        oc("p", Add, 7, 7, [23]),
        oc("q", Add, 11, 11, [24, 25]),
        oc("r", Add, 1, 1, [26]),
        oc("s", Add, 16, 16, [27, 28]),
        oc("t", Add, 8, 8, [29]),
        oc("u", Add, 4, 4, [30, 31]),
        oc("v", Add, 9, 9, [32, 33]),
        oc("w", Add, 8, 8, [34, 35]),
        oc("x", Add, 11, 11, [36, 37]),
        oc("y", Add, 6, 6, [38, 39]),
        oc("z", Add, 15, 15, [40, 41]),
        oc("A", Add, 9, 9, [42]),
        oc("B", Add, 4, 4, [43, 44]),
        oc("C", Add, 3, 3, [45]),
        oc("D", Add, 4, 4, [46]),
        oc("E", Add, 7, 7, [47, 48]),
        oc("F", Add, 11, 11, [49, 50]),
        oc("G", Add, 7, 7, [51]),
        oc("H", Add, 13, 13, [52, 53]),
        oc("I", Add, 10, 10, [54, 55]),
        oc("J", Add, 15, 15, [56, 57, 58]),
        oc("K", Add, 1, 1, [59]),
        oc("L", Add, 19, 19, [60, 61, 62]),
        oc("M", Add, 16, 16, [63, 64, 65]),
        oc("N", Add, 2, 2, [66]),
        oc("O", Add, 7, 7, [67, 68]),
        oc("P", Add, 20, 20, [69, 70, 71]),
        oc("Q", Add, 11, 11, [72, 73]),
        oc("R", Add, 14, 14, [74, 75]),
        oc("S", Add, 15, 15, [76, 77, 78]),
        oc("T", Add, 3, 3, [79]),
        oc("U", Add, 2, 2, [80]),
    ],
    givens: List.repeat(0.U8, 81),
    solution: [
        5, 2, 7, 1, 3, 9, 8, 6, 4,
        9, 1, 6, 8, 2, 4, 3, 5, 7,
        8, 3, 4, 5, 6, 7, 2, 9, 1,
        7, 9, 8, 3, 1, 5, 4, 2, 6,
        6, 5, 2, 4, 7, 8, 9, 1, 3,
        3, 4, 1, 6, 9, 2, 7, 8, 5,
        2, 8, 3, 7, 5, 1, 6, 4, 9,
        1, 6, 9, 2, 4, 3, 5, 7, 8,
        4, 7, 5, 9, 8, 6, 1, 3, 2,
    ],
}

puzzle_by_id : U64 -> PuzzleDef
puzzle_by_id = |id| match id {
    2 => puzzle_2_killer
    3 => puzzle_3_classic
    4 => puzzle_4_cage
    _ => puzzle_1_kenken
}

grid_cages_of : PuzzleDef -> List(Grid.Cage)
grid_cages_of = |p| List.map(p.cages, |c| { target: c.sum_target, cells: c.cells })

find_cage_for_cell : PuzzleDef, U64 -> Try(OpCage, [NotFound])
find_cage_for_cell = |p, cell| {
    List.fold_until(p.cages, Err(NotFound), |_acc, c| {
        if List.any(c.cells, |idx| idx == cell) { Break(Ok(c)) } else { Continue(Err(NotFound)) }
    })
}

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

seed_to_puzzle_id : U64 -> U64
seed_to_puzzle_id = |clean_seed| (clean_seed % 4) + 1

load_puzzle : PuzzleDef -> { board : List(U8), notes : List(List(U8)) }
load_puzzle = |p| {
    n = p.side * p.side
    { board: p.givens, notes: List.repeat([], n) }
}

init : U64 -> Model
init = |seed| {
    clean_seed = seed % 1000000
    pid = seed_to_puzzle_id(clean_seed)
    p = puzzle_by_id(pid)
    fresh = load_puzzle(p)
    {
        seed: clean_seed,
        puzzle_id: pid,
        board: fresh.board,
        notes: fresh.notes,
        undo_stack: [],
        moves: 0,
        hints_used: 0,
        mistakes: 0,
        puzzle_mistakes: 0,
        puzzle_hints: 0,
        strikes_by: [0, 0, 0, 0],
        hints_by: [0, 0, 0, 0],
        solved_ids: [],
        solved: Bool.False,
        phase: "in_progress",
        inspect: "",
        notice: "Loaded #${p.id.to_str()} ${p.name}. Solve all 4 puzzles; 'help' lists commands.",
        command_log: [],
        difficulty: "normal",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Validation: id-cage-sudoku Grid.check + KenKen Op Rules + Conflict Flags
# ---------------------------------------------------------------------------

has_dup_u64 : List(U64) -> Bool
has_dup_u64 = |xs| {
    indexed = List.map_with_index(xs, |v, i| { v, i })
    List.any(indexed, |a| {
        List.any(indexed, |b| a.i < b.i and a.v == b.v)
    })
}

digit_values : U64 -> List(U64)
digit_values = |side| List.map_with_index(List.repeat(0.U64, side), |_, i| i + 1)

sum_u64 : List(U64) -> U64
sum_u64 = |xs| List.fold(xs, 0.U64, |acc, v| acc + v)

prod_u64 : List(U64) -> U64
prod_u64 = |xs| List.fold(xs, 1.U64, |acc, v| acc * v)

## Validate one OpCage's arithmetic operator against current board values.
op_cage_ok : U64, OpCage, List(U8) -> Bool
op_cage_ok = |side, cage, board| {
    vals = List.map(cage.cells, |idx| U8.to_u64(List.get(board, idx) ?? 0))
    used = List.keep_if(vals, |v| v != 0)
    if has_dup_u64(used) {
        Bool.False
    } else {
        missing = List.len(vals) - List.len(used)
        match cage.op {
            Fixed => if missing == 0 { (List.first(used) ?? 0) == cage.target } else { Bool.True }
            Add => {
                digits = digit_values(side)
                avail = List.keep_if(digits, |d| !List.any(used, |u| u == d))
                s = sum_u64(used)
                low = s + sum_u64(List.take_first(avail, missing))
                high = s + sum_u64(List.take_last(avail, missing))
                cage.target >= low and cage.target <= high
            }
            Sub => {
                if missing == 0 {
                    a = List.get(used, 0) ?? 0
                    b = List.get(used, 1) ?? 0
                    diff = if a >= b { a - b } else { b - a }
                    diff == cage.target
                } else {
                    Bool.True
                }
            }
            Div => {
                if missing == 0 {
                    a = List.get(used, 0) ?? 0
                    b = List.get(used, 1) ?? 0
                    hi = if a >= b { a } else { b }
                    lo = if a >= b { b } else { a }
                    lo > 0 and hi % lo == 0 and hi / lo == cage.target
                } else {
                    Bool.True
                }
            }
            Mul => {
                p = prod_u64(used)
                if p == 0 or cage.target % p != 0 {
                    Bool.False
                } else if missing == 0 {
                    p == cage.target
                } else {
                    Bool.True
                }
            }
        }
    }
}

first_op_conflict : PuzzleDef, List(U8) -> Try(OpCage, [None])
first_op_conflict = |p, board| {
    List.fold_until(p.cages, Err(None), |_acc, c| {
        if op_cage_ok(p.side, c, board) { Continue(Err(None)) } else { Break(Ok(c)) }
    })
}

same_unit : U64, U64, U64, U64 -> Bool
same_unit = |side, block, a, b| {
    if a == b {
        Bool.False
    } else {
        ra = a / side
        rb = b / side
        ca = a - ra * side
        cb = b - rb * side
        ra == rb or ca == cb or (ra / block == rb / block and ca / block == cb / block)
    }
}

cell_has_conflict : PuzzleDef, List(U8), U64 -> Bool
cell_has_conflict = |p, board, idx| {
    d = List.get(board, idx) ?? 0
    if d == 0 {
        Bool.False
    } else {
        unit_dup = List.any(List.map_with_index(board, |other, j| { other, j }), |e| {
            e.other == d and same_unit(p.side, p.block, idx, e.j)
        })
        if unit_dup {
            Bool.True
        } else {
            match find_cage_for_cell(p, idx) {
                Ok(c) => !op_cage_ok(p.side, c, board)
                Err(_) => Bool.False
            }
        }
    }
}

conflict_count : PuzzleDef, List(U8) -> U64
conflict_count = |p, board| {
    List.len(List.keep_if(List.map_with_index(board, |_, i| i), |i| cell_has_conflict(p, board, i)))
}

is_board_complete : PuzzleDef, List(U8) -> Bool
is_board_complete = |p, board| {
    grid_ok = match Grid.check(p.side, grid_cages_of(p), board) {
        Ok(Grid.Progress.Complete) => Bool.True
        _ => Bool.False
    }
    if !grid_ok {
        Bool.False
    } else {
        match first_op_conflict(p, board) {
            Err(None) => Bool.True
            Ok(_) => Bool.False
        }
    }
}

check_report : PuzzleDef, List(U8) -> Str
check_report = |p, board| {
    match first_op_conflict(p, board) {
        Ok(cage) => "Conflict in cage ${cage.label} (${cage_tag(cage)})."
        Err(None) => match Grid.check(p.side, grid_cages_of(p), board) {
            Ok(Grid.Progress.Complete) => "Solved! All rows, cols, boxes, and cages are valid."
            Ok(Grid.Progress.Incomplete) => {
                filled = List.len(List.keep_if(board, |d| d != 0))
                total = p.side * p.side
                "Valid so far (${filled.to_str()}/${total.to_str()} filled)."
            }
            Err(Grid.Failure.Duplicate(idx)) => {
                r = (idx / p.side) + 1
                c = (idx % p.side) + 1
                "Conflict: duplicate digit at r${r.to_str()}c${c.to_str()}."
            }
            Err(Grid.Failure.CageConflict(ci)) => {
                lbl = match List.get(p.cages, ci) {
                    Ok(cg) => "${cg.label} (${cage_tag(cg)})"
                    Err(_) => "#${(ci + 1).to_str()}"
                }
                "Conflict: cage ${lbl} sum infeasible."
            }
            Err(Grid.Failure.BadCage(ci)) => "Bad cage definition #${(ci + 1).to_str()}."
            Err(Grid.Failure.BadPartition) => "Bad cage partition."
            Err(Grid.Failure.BadBoard) => "Board contains invalid digit."
            Err(Grid.Failure.UnsupportedSize) => "Unsupported grid size."
        }
    }
}

# ---------------------------------------------------------------------------
# Undo & Notes Helpers
# ---------------------------------------------------------------------------

push_undo : Model -> List(UndoEntry)
push_undo = |m| {
    next = List.append(m.undo_stack, { board: m.board, notes: m.notes })
    if List.len(next) > max_undo_depth {
        List.drop_first(next, List.len(next) - max_undo_depth)
    } else {
        next
    }
}

toggle_note_digit : List(U8), U8 -> List(U8)
toggle_note_digit = |existing, d| {
    if List.any(existing, |x| x == d) {
        List.keep_if(existing, |x| x != d)
    } else {
        inserted = List.append(existing, d)
        # Keep sorted 1..9 order
        List.keep_if([1.U8, 2, 3, 4, 5, 6, 7, 8, 9], |cand| List.any(inserted, |x| x == cand))
    }
}

record_solved : List(U64), U64 -> List(U64)
record_solved = |ids, pid| {
    if List.any(ids, |x| x == pid) { ids } else { List.append(ids, pid) }
}

is_given : PuzzleDef, U64 -> Bool
is_given = |p, idx| (List.get(p.givens, idx) ?? 0) != 0

## Arcade danger: wrong placements spend lives, hints are budgeted per
## puzzle. Undoing a cell never refunds a strike or a hint.
mistake_limit : PuzzleDef -> U64
mistake_limit = |p| if p.side == 4 { 5 } else { 8 }

hint_limit : PuzzleDef -> U64
hint_limit = |p| if p.side == 4 { 4 } else { 10 }

lives_left : PuzzleDef, Model -> U64
lives_left = |p, m| if m.puzzle_mistakes >= mistake_limit(p) { 0 } else { mistake_limit(p) - m.puzzle_mistakes }

## Cumulative per-puzzle spend: reset / puzzle-switch restores lives and
## the board, but never refunds hints or grade spend, so hint-then-reset
## farming cannot learn a board for free or launder a grade back to S.
bump_by : List(U64), U64 -> List(U64)
bump_by = |xs, pid| list_set(xs, pid - 1, (List.get(xs, pid - 1) ?? 0) + 1)

hints_used_on : Model -> U64
hints_used_on = |m| {
    cumulative = List.get(m.hints_by, m.puzzle_id - 1) ?? 0
    if cumulative > m.puzzle_hints { cumulative } else { m.puzzle_hints }
}

hints_left : PuzzleDef, Model -> U64
hints_left = |p, m| if hints_used_on(m) >= hint_limit(p) { 0 } else { hint_limit(p) - hints_used_on(m) }

grade_of : Model -> Str
grade_of = |m| {
    cumulative = (List.get(m.strikes_by, m.puzzle_id - 1) ?? 0) + (List.get(m.hints_by, m.puzzle_id - 1) ?? 0)
    attempt = m.puzzle_mistakes + m.puzzle_hints
    cost = if cumulative > attempt { cumulative } else { attempt }
    if cost == 0 { "S" } else if cost <= 2 { "A" } else if cost <= 5 { "B" } else { "C" }
}

board_locked : Model -> Bool
board_locked = |m| m.phase == "won" or m.phase == "lost"

locked_notice : Model -> Str
locked_notice = |m| if m.phase == "won" {
    "Puzzle won (grade ${grade_of(m)}). Use 'next' or 'reset' to play on."
} else {
    "Out of lives: puzzle lost. Use 'reset' to retry or 'next' to move on."
}

wrong_count : PuzzleDef, List(U8) -> U64
wrong_count = |p, board| {
    List.len(List.keep_if(List.map_with_index(board, |d, i| { d, i }), |e| e.d != 0 and e.d != (List.get(p.solution, e.i) ?? 0)))
}

parse_coord : PuzzleDef, Str, Str -> Try({ r : U64, c : U64, idx : U64 }, [Bad])
parse_coord = |p, rs, cs| {
    match (parse_u64(rs), parse_u64(cs)) {
        (Ok(r), Ok(c)) => {
            if r >= 1 and r <= p.side and c >= 1 and c <= p.side {
                Ok({ r, c, idx: (r - 1) * p.side + (c - 1) })
            } else {
                Err(Bad)
            }
        }
        _ => Err(Bad)
    }
}

# ---------------------------------------------------------------------------
# Command Execution
# ---------------------------------------------------------------------------

record_cmd : Model, Str -> Model
record_cmd = |m, raw_cmd| {
    clean = sanitize_cmd(raw_cmd)
    if clean == "" or List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, clean) }
    }
}

## Terminal/button normalization: the declared Buttons row sends its label
## verbatim ("Hint", "Reset", ...), the text box and Quake-style terminal
## may send "/hint" or "[hint]"; all routes canonicalise to one verb and
## one tape entry, so aliases never fork the snapshot.
clean_token : Str -> Str
clean_token = |tok| {
    bytes = List.keep_if(Str.to_utf8(tok), |b| b >= 33 and b <= 126 and b != 91 and b != 93 and b != 47 and b != 58 and b != 59)
    match Str.from_utf8(bytes) {
        Ok(v) => v
        Err(_) => tok
    }
}

canonical_verb : Str -> Str
canonical_verb = |verb| match verb {
    "put" => "set"
    "s" => "set"
    "place" => "set"
    "fill" => "set"
    "erase" => "clear"
    "del" => "clear"
    "remove" => "clear"
    "delete" => "clear"
    "mark" => "note"
    "pencil" => "note"
    "validate" => "check"
    "verify" => "check"
    "clue" => "hint"
    "back" => "undo"
    "go" => "next"
    "continue" => "next"
    "mode" => "puzzle"
    "level" => "puzzle"
    "stage" => "puzzle"
    "restart" => "reset"
    "retry" => "reset"
    "export" => "records"
    "json" => "records"
    "rules" => "help"
    "?" => "help"
    _ => verb
}

canonical_arg : Str, Str -> Str
canonical_arg = |verb, arg| {
    if verb == "puzzle" {
        match arg {
            "kenken" => "1"
            "calcudoku" => "1"
            "killer" => "2"
            "classic" => "3"
            "sudoku" => "3"
            "cage" => "4"
            "cage9" => "4"
            _ => match parse_u64(arg) {
                Ok(n) => n.to_str()
                Err(_) => arg
            }
        }
    } else if List.any(["set", "clear", "note", "seed"], |v| v == verb) {
        match parse_u64(arg) {
            Ok(n) => n.to_str()
            Err(_) => arg
        }
    } else {
        arg
    }
}

## One tokenizer for live input and legacy-tape canonicalisation.
cmd_tokens : Str -> List(Str)
cmd_tokens = |raw| {
    lowered = RocText.lowercase(Str.trim(raw))
    spaced = match Str.from_utf8(List.map(Str.to_utf8(lowered), |b| if b == 9 or b == 10 or b == 13 { 32.U8 } else { b })) {
        Ok(v) => v
        Err(_) => lowered
    }
    raw_parts = List.keep_if(List.map(Str.split_on(spaced, " "), clean_token), |tok| tok != "")
    verb = canonical_verb(List.first(raw_parts) ?? "")
    List.map_with_index(raw_parts, |tok, i| if i == 0 { verb } else { canonical_arg(verb, tok) })
}

canonical_cmd : Str -> Str
canonical_cmd = |raw| Str.join_with(cmd_tokens(raw), " ")

cmd_reset : Model -> Model
cmd_reset = |m| {
    p = puzzle_by_id(m.puzzle_id)
    fresh = load_puzzle(p)
    {
        ..m,
        board: fresh.board,
        notes: fresh.notes,
        undo_stack: [],
        puzzle_mistakes: 0,
        puzzle_hints: 0,
        solved: Bool.False,
        phase: "in_progress",
        inspect: "",
        notice: "Reset #${p.id.to_str()} ${p.name}; campaign kept (solved ${List.len(m.solved_ids).to_str()}/4). Spend kept.",
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _pid, raw| {
    parts = cmd_tokens(raw)
    verb = List.first(parts) ?? ""
    if List.len(parts) == 0 or verb == "tick" {
        m
    } else {
        clean = Str.join_with(parts, " ")
        seed_arg_ok = match parse_u64(List.get(parts, 1) ?? "") {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        if List.len(m.command_log) >= max_command_log and !(verb == "seed" and List.len(parts) == 2 and seed_arg_ok) {
            { ..m, inspect: "", notice: "Command tape full (${max_command_log.to_str()}). 'seed <n>' starts a fresh campaign." }
        } else if verb == "reset" {
            if List.len(parts) == 1 {
                record_cmd(cmd_reset(m), clean)
            } else {
                record_cmd({ ..m, inspect: "", notice: "Usage: reset (no arguments)" }, clean)
            }
        } else if verb == "seed" {
            arg1 = List.get(parts, 1) ?? ""
            match parse_u64(arg1) {
                Ok(new_seed) => if List.len(parts) == 2 {
                    fresh = init(new_seed)
                    { ..fresh, notice: "Seed ${fresh.seed.to_str()} loaded (#${fresh.puzzle_id.to_str()} ${puzzle_by_id(fresh.puzzle_id).name})." }
                } else {
                    record_cmd({ ..m, inspect: "", notice: "Usage: seed <number>" }, clean)
                }
                Err(_) => record_cmd({ ..m, inspect: "", notice: "Usage: seed <number>" }, clean)
            }
        } else {
            next = dispatch(m, parts, clean)
            record_cmd(next, clean)
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| update(m, 1, line)

short_verb : Str -> Str
short_verb = |verb| if List.len(Str.to_utf8(verb)) > 24 { "that" } else { verb }

dispatch : Model, List(Str), Str -> Model
dispatch = |m, parts, _raw_cmd| {
    verb = List.first(parts) ?? ""
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    arg3 = List.get(parts, 3) ?? ""
    nargs = List.len(parts) - 1
    no_arg = List.any(["help", "?", "rules", "cages", "notes", "records", "export", "json", "check", "validate", "verify", "hint", "clue", "undo", "back", "next", "go", "continue"], |v| v == verb)
    three_arg = List.any(["set", "put", "s", "place", "fill", "note", "mark", "pencil"], |v| v == verb)
    two_arg = List.any(["clear", "erase", "del", "remove", "delete"], |v| v == verb)
    one_arg = List.any(["puzzle", "mode", "level", "stage"], |v| v == verb)
    if (no_arg and nargs > 0) or (three_arg and nargs > 3) or (two_arg and nargs > 2) or (one_arg and nargs > 1) {
        { ..m, inspect: "", notice: "Too many arguments for '${short_verb(verb)}'. Type 'help' for usage." }
    } else if verb == "help" or verb == "?" or verb == "rules" {
        { ..m, inspect: if m.inspect == "help" { "" } else { "help" } }
    } else if verb == "cages" {
        { ..m, inspect: if m.inspect == "cages" { "" } else { "cages" } }
    } else if verb == "notes" {
        { ..m, inspect: if m.inspect == "notes" { "" } else { "notes" } }
    } else if verb == "records" or verb == "export" or verb == "json" {
        { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
    } else {
        base = { ..m, inspect: "" }
        match verb {
            "set" => cmd_set(base, arg1, arg2, arg3)
            "put" => cmd_set(base, arg1, arg2, arg3)
            "s" => cmd_set(base, arg1, arg2, arg3)
            "place" => cmd_set(base, arg1, arg2, arg3)
            "fill" => cmd_set(base, arg1, arg2, arg3)
            "clear" => cmd_clear(base, arg1, arg2)
            "erase" => cmd_clear(base, arg1, arg2)
            "del" => cmd_clear(base, arg1, arg2)
            "remove" => cmd_clear(base, arg1, arg2)
            "delete" => cmd_clear(base, arg1, arg2)
            "note" => cmd_note(base, arg1, arg2, arg3)
            "mark" => cmd_note(base, arg1, arg2, arg3)
            "pencil" => cmd_note(base, arg1, arg2, arg3)
            "check" => cmd_check(base)
            "validate" => cmd_check(base)
            "verify" => cmd_check(base)
            "hint" => cmd_hint(base)
            "clue" => cmd_hint(base)
            "undo" => cmd_undo(base)
            "back" => cmd_undo(base)
            "next" => cmd_next(base)
            "go" => cmd_next(base)
            "continue" => cmd_next(base)
            "puzzle" => cmd_puzzle(base, arg1)
            "mode" => cmd_puzzle(base, arg1)
            "level" => cmd_puzzle(base, arg1)
            "stage" => cmd_puzzle(base, arg1)
            _ => { ..base, notice: "Unknown '${short_verb(verb)}'. Type 'help' for commands." }
        }
    }
}

cmd_set : Model, Str, Str, Str -> Model
cmd_set = |m, rs, cs, vs| {
    p = puzzle_by_id(m.puzzle_id)
    if board_locked(m) {
        { ..m, notice: locked_notice(m) }
    } else match (parse_coord(p, rs, cs), parse_u64(vs)) {
        (Ok(pos), Ok(val)) => {
            if val < 1 or val > p.side {
                { ..m, notice: "Digit must be 1..${p.side.to_str()}." }
            } else if is_given(p, pos.idx) {
                { ..m, notice: "Cell r${pos.r.to_str()}c${pos.c.to_str()} is a fixed clue." }
            } else if (List.get(m.board, pos.idx) ?? 0) == U64.to_u8_wrap(val) {
                { ..m, notice: "r${pos.r.to_str()}c${pos.c.to_str()} is already ${val.to_str()}; no move spent." }
            } else {
                digit = U64.to_u8_wrap(val)
                next_board = list_set(m.board, pos.idx, digit)
                next_notes = list_set(m.notes, pos.idx, [])
                now_solved = is_board_complete(p, next_board)
                wrong = digit != (List.get(p.solution, pos.idx) ?? 0)
                next_pm = if wrong { m.puzzle_mistakes + 1 } else { m.puzzle_mistakes }
                lost = !now_solved and next_pm >= mistake_limit(p)
                next_solved_ids = if now_solved { record_solved(m.solved_ids, p.id) } else { m.solved_ids }
                next_strikes_by = if wrong { bump_by(m.strikes_by, p.id) } else { m.strikes_by }
                graded = { ..m, puzzle_mistakes: next_pm, strikes_by: next_strikes_by }
                status = if now_solved {
                    if List.len(next_solved_ids) >= 4 {
                        "Campaign complete! All 4 solved, grade ${grade_of(graded)} on ${p.name}."
                    } else {
                        "Solved ${p.name} in ${(m.moves + 1).to_str()} moves, grade ${grade_of(graded)}! 'next' for more."
                    }
                } else if lost {
                    "Wrong: r${pos.r.to_str()}c${pos.c.to_str()}=${val.to_str()} spends the last life. Puzzle lost."
                } else if wrong {
                    "Wrong: r${pos.r.to_str()}c${pos.c.to_str()}=${val.to_str()} [strike ${next_pm.to_str()}/${mistake_limit(p).to_str()}]."
                } else if cell_has_conflict(p, next_board, pos.idx) {
                    "Set r${pos.r.to_str()}c${pos.c.to_str()}=${val.to_str()} [CONFLICT]."
                } else {
                    "Set r${pos.r.to_str()}c${pos.c.to_str()}=${val.to_str()} (+10)."
                }
                {
                    ..m,
                    board: next_board,
                    notes: next_notes,
                    undo_stack: push_undo(m),
                    moves: m.moves + 1,
                    mistakes: if wrong { m.mistakes + 1 } else { m.mistakes },
                    puzzle_mistakes: next_pm,
                    strikes_by: next_strikes_by,
                    solved_ids: next_solved_ids,
                    solved: now_solved,
                    phase: if now_solved { "won" } else if lost { "lost" } else { "in_progress" },
                    notice: status,
                }
            }
        }
        _ => { ..m, notice: "Usage: set <row> <col> <val> (1..${p.side.to_str()})" }
    }
}

cmd_clear : Model, Str, Str -> Model
cmd_clear = |m, rs, cs| {
    p = puzzle_by_id(m.puzzle_id)
    if board_locked(m) {
        { ..m, notice: locked_notice(m) }
    } else match parse_coord(p, rs, cs) {
        Ok(pos) => {
            if is_given(p, pos.idx) {
                { ..m, notice: "Cell r${pos.r.to_str()}c${pos.c.to_str()} is a fixed clue." }
            } else if (List.get(m.board, pos.idx) ?? 0) == 0 {
                { ..m, notice: "Cell r${pos.r.to_str()}c${pos.c.to_str()} is already empty." }
            } else {
                {
                    ..m,
                    board: list_set(m.board, pos.idx, 0.U8),
                    undo_stack: push_undo(m),
                    moves: m.moves + 1,
                    solved: Bool.False,
                    phase: "in_progress",
                    notice: "Cleared r${pos.r.to_str()}c${pos.c.to_str()}.",
                }
            }
        }
        Err(_) => { ..m, notice: "Usage: clear <row> <col> (1..${p.side.to_str()})" }
    }
}

cmd_note : Model, Str, Str, Str -> Model
cmd_note = |m, rs, cs, vs| {
    p = puzzle_by_id(m.puzzle_id)
    if board_locked(m) {
        { ..m, notice: locked_notice(m) }
    } else match (parse_coord(p, rs, cs), parse_u64(vs)) {
        (Ok(pos), Ok(val)) => {
            if val < 1 or val > p.side {
                { ..m, notice: "Note digit must be 1..${p.side.to_str()}." }
            } else if is_given(p, pos.idx) {
                { ..m, notice: "Cell r${pos.r.to_str()}c${pos.c.to_str()} is a fixed clue." }
            } else if (List.get(m.board, pos.idx) ?? 0) != 0 {
                { ..m, notice: "Clear r${pos.r.to_str()}c${pos.c.to_str()} before adding notes." }
            } else {
                digit = U64.to_u8_wrap(val)
                cur = List.get(m.notes, pos.idx) ?? []
                updated = toggle_note_digit(cur, digit)
                action = if List.len(updated) > List.len(cur) { "Added" } else { "Removed" }
                {
                    ..m,
                    notes: list_set(m.notes, pos.idx, updated),
                    undo_stack: push_undo(m),
                    moves: m.moves + 1,
                    notice: "${action} note ${val.to_str()} at r${pos.r.to_str()}c${pos.c.to_str()}.",
                }
            }
        }
        _ => { ..m, notice: "Usage: note <row> <col> <val> (1..${p.side.to_str()})" }
    }
}

cmd_check : Model -> Model
cmd_check = |m| {
    p = puzzle_by_id(m.puzzle_id)
    now_solved = is_board_complete(p, m.board)
    next_solved_ids = if now_solved { record_solved(m.solved_ids, p.id) } else { m.solved_ids }
    wrong = wrong_count(p, m.board)
    base_msg = check_report(p, m.board)
    msg = if now_solved {
        "Solved ${p.name}, grade ${grade_of(m)}! Use 'next' to continue the campaign."
    } else if m.phase == "lost" {
        "Puzzle lost (0 lives). 'reset' to retry this puzzle, 'next' to move on."
    } else if wrong > 0 and Str.starts_with(base_msg, "Valid so far") {
        "No conflicts, but ${wrong.to_str()} cell(s) are wrong; lives ${lives_left(p, m).to_str()}/${mistake_limit(p).to_str()}."
    } else {
        "${base_msg} Lives ${lives_left(p, m).to_str()}/${mistake_limit(p).to_str()}, hints ${hints_left(p, m).to_str()} left."
    }
    {
        ..m,
        solved: now_solved or m.solved,
        solved_ids: next_solved_ids,
        phase: if now_solved { "won" } else if m.phase == "lost" { "lost" } else if m.phase == "won" { "won" } else { "in_progress" },
        notice: msg,
    }
}

cmd_hint : Model -> Model
cmd_hint = |m| {
    p = puzzle_by_id(m.puzzle_id)
    if board_locked(m) {
        { ..m, notice: locked_notice(m) }
    } else if hints_left(p, m) == 0 {
        { ..m, notice: "No hints left for ${p.name} (${hint_limit(p).to_str()}/campaign; reset keeps spend)." }
    } else {
    indices = List.map_with_index(m.board, |_, i| i)
    wrong = List.fold_until(indices, Err(None), |_acc, i| {
        cur = List.get(m.board, i) ?? 0
        sol = List.get(p.solution, i) ?? 0
        if cur != 0 and cur != sol { Break(Ok(i)) } else { Continue(Err(None)) }
    })
    match wrong {
        Ok(bad_i) => {
            r = (bad_i / p.side) + 1
            c = (bad_i % p.side) + 1
            sol = List.get(p.solution, bad_i) ?? 0
            next_board = list_set(m.board, bad_i, sol)
            next_notes = list_set(m.notes, bad_i, [])
            now_solved = is_board_complete(p, next_board)
            next_solved_ids = if now_solved { record_solved(m.solved_ids, p.id) } else { m.solved_ids }
            graded_hint = { ..m, hints_by: bump_by(m.hints_by, p.id) }
            msg = if now_solved and List.len(next_solved_ids) >= 4 {
                "Campaign complete! All 4 solved, grade ${grade_of(graded_hint)} on ${p.name}."
            } else if now_solved {
                "Hint: fixed r${r.to_str()}c${c.to_str()} to ${sol.to_str()} (solved ${p.name}, grade ${grade_of(graded_hint)}!)"
            } else {
                "Hint: fixed r${r.to_str()}c${c.to_str()} to ${sol.to_str()}."
            }
            {
                ..m,
                board: next_board,
                notes: next_notes,
                undo_stack: push_undo(m),
                hints_used: m.hints_used + 1,
                puzzle_hints: m.puzzle_hints + 1,
                hints_by: bump_by(m.hints_by, p.id),
                moves: m.moves + 1,
                solved: now_solved,
                solved_ids: next_solved_ids,
                phase: if now_solved { "won" } else { "in_progress" },
                notice: msg,
            }
        }
        Err(None) => {
            blank = List.fold_until(indices, Err(None), |_acc, i| {
                if (List.get(m.board, i) ?? 0) == 0 { Break(Ok(i)) } else { Continue(Err(None)) }
            })
            match blank {
                Err(None) => { ..m, notice: "Board is already complete!" }
                Ok(idx) => {
                    r = (idx / p.side) + 1
                    c = (idx % p.side) + 1
                    sol = List.get(p.solution, idx) ?? 0
                    cand_str = match Grid.candidates(p.side, grid_cages_of(p), m.board, idx) {
                        Ok(cs) => Str.join_with(List.map(cs, |d| d.to_str()), ",")
                        Err(_) => sol.to_str()
                    }
                    next_board = list_set(m.board, idx, sol)
                    next_notes = list_set(m.notes, idx, [])
                    now_solved = is_board_complete(p, next_board)
                    next_solved_ids = if now_solved { record_solved(m.solved_ids, p.id) } else { m.solved_ids }
                    graded_hint = { ..m, puzzle_hints: m.puzzle_hints + 1, hints_by: bump_by(m.hints_by, p.id) }
                    msg = if now_solved and List.len(next_solved_ids) >= 4 {
                        "Campaign complete! All 4 solved, grade ${grade_of(graded_hint)} on ${p.name}."
                    } else if now_solved {
                        "Hint: r${r.to_str()}c${c.to_str()}=${sol.to_str()} (solved ${p.name}, grade ${grade_of(graded_hint)}!)"
                    } else {
                        "Hint: r${r.to_str()}c${c.to_str()}=${sol.to_str()} (cands: ${cand_str})"
                    }
                    {
                        ..m,
                        board: next_board,
                        notes: next_notes,
                        undo_stack: push_undo(m),
                        hints_used: m.hints_used + 1,
                        puzzle_hints: m.puzzle_hints + 1,
                        hints_by: bump_by(m.hints_by, p.id),
                        moves: m.moves + 1,
                        solved: now_solved,
                        solved_ids: next_solved_ids,
                        phase: if now_solved { "won" } else { "in_progress" },
                        notice: msg,
                    }
                }
            }
        }
    }
    }
}

cmd_undo : Model -> Model
cmd_undo = |m| {
    if board_locked(m) {
        { ..m, notice: locked_notice(m) }
    } else match last_of(m.undo_stack) {
        Err(Empty) => { ..m, notice: "Nothing to undo." }
        Ok(entry) => {
            p = puzzle_by_id(m.puzzle_id)
            now_solved = is_board_complete(p, entry.board)
            {
                ..m,
                board: entry.board,
                notes: entry.notes,
                undo_stack: drop_last(m.undo_stack),
                solved: now_solved,
                phase: if now_solved { "won" } else { "in_progress" },
                notice: "Undid last change (strikes/hints are not refunded).",
            }
        }
    }
}

cmd_puzzle : Model, Str -> Model
cmd_puzzle = |m, arg| {
    resolved = match arg {
        "1" => Ok(1.U64)
        "kenken" => Ok(1.U64)
        "calcudoku" => Ok(1.U64)
        "2" => Ok(2.U64)
        "killer" => Ok(2.U64)
        "3" => Ok(3.U64)
        "classic" => Ok(3.U64)
        "sudoku" => Ok(3.U64)
        "4" => Ok(4.U64)
        "cage" => Ok(4.U64)
        "cage9" => Ok(4.U64)
        _ => Err(Invalid)
    }
    match resolved {
        Err(_) => { ..m, notice: "Usage: puzzle <1..4> (1=kenken 2=killer 3=classic 4=cage)" }
        Ok(pid) => {
            p = puzzle_by_id(pid)
            fresh = load_puzzle(p)
            {
                ..m,
                puzzle_id: pid,
                board: fresh.board,
                notes: fresh.notes,
                undo_stack: [],
                puzzle_mistakes: 0,
                puzzle_hints: 0,
                solved: Bool.False,
                phase: "in_progress",
                notice: "Loaded #${pid.to_str()} ${p.name} (${p.side.to_str()}x${p.side.to_str()}).",
            }
        }
    }
}

## Campaign progression: next unsolved puzzle after the current one
## (wrapping); once all four are solved it cycles for a replay lap.
cmd_next : Model -> Model
cmd_next = |m| {
    order = [(m.puzzle_id % 4) + 1, ((m.puzzle_id + 1) % 4) + 1, ((m.puzzle_id + 2) % 4) + 1, m.puzzle_id]
    target = List.fold_until(order, (m.puzzle_id % 4) + 1, |_acc, pid| {
        if List.any(m.solved_ids, |x| x == pid) { Continue((m.puzzle_id % 4) + 1) } else { Break(pid) }
    })
    cmd_puzzle(m, target.to_str())
}

# ---------------------------------------------------------------------------
# Escape-Free ASCII View (0x1B-free, strictly <= 78 cols per line)
# ---------------------------------------------------------------------------

render_4x4_board : PuzzleDef, Model -> List(Str)
render_4x4_board = |p, m| {
    border = "   +---------------+---------------+"
    inner  = "   |-------+-------|-------+-------|"
    rows = List.map([0.U64, 1, 2, 3], |r| {
        cells = List.map([0.U64, 1, 2, 3], |c| {
            idx = r * 4 + c
            d = List.get(m.board, idx) ?? 0
            lbl = match find_cage_for_cell(p, idx) {
                Ok(cg) => "${cg.label}${cage_tag(cg)}"
                Err(_) => "?"
            }
            val_s = if d == 0 {
                ns = List.get(m.notes, idx) ?? []
                if List.len(ns) == 0 { "." } else { "n" }
            } else if cell_has_conflict(p, m.board, idx) {
                "${d.to_str()}!"
            } else {
                d.to_str()
            }
            body = RocText.pad_right(val_s, 2)
            # Total 7 chars per cell: "a4+ 1  " or "d8* 4! "
            RocText.pad_right("${RocText.pad_right(lbl, 4)}${body}", 7)
        })
        c0 = List.get(cells, 0) ?? ""
        c1 = List.get(cells, 1) ?? ""
        c2 = List.get(cells, 2) ?? ""
        c3 = List.get(cells, 3) ?? ""
        "r${(r + 1).to_str()} |${c0}|${c1}|${c2}|${c3}|"
    })
    [
        "      c1      c2      c3      c4",
        border,
        List.get(rows, 0) ?? "",
        inner,
        List.get(rows, 1) ?? "",
        border,
        List.get(rows, 2) ?? "",
        inner,
        List.get(rows, 3) ?? "",
        border,
    ]
}

render_9x9_classic : PuzzleDef, Model -> List(Str)
render_9x9_classic = |p, m| {
    border = "   +---------+---------+---------+"
    rows = List.map([0.U64, 1, 2, 3, 4, 5, 6, 7, 8], |r| {
        cells = List.map([0.U64, 1, 2, 3, 4, 5, 6, 7, 8], |c| {
            idx = r * 9 + c
            d = List.get(m.board, idx) ?? 0
            if d == 0 {
                ns = List.get(m.notes, idx) ?? []
                if List.len(ns) == 0 { " . " } else { " ? " }
            } else if is_given(p, idx) {
                " ${d.to_str()}*"
            } else if cell_has_conflict(p, m.board, idx) {
                " ${d.to_str()}!"
            } else {
                " ${d.to_str()} "
            }
        })
        b0 = Str.join_with(List.take_first(cells, 3), "")
        b1 = Str.join_with(List.take_first(List.drop_first(cells, 3), 3), "")
        b2 = Str.join_with(List.drop_first(cells, 6), "")
        "r${(r + 1).to_str()} |${b0}|${b1}|${b2}|"
    })
    [
        "     1  2  3   4  5  6   7  8  9",
        border,
        List.get(rows, 0) ?? "",
        List.get(rows, 1) ?? "",
        List.get(rows, 2) ?? "",
        border,
        List.get(rows, 3) ?? "",
        List.get(rows, 4) ?? "",
        List.get(rows, 5) ?? "",
        border,
        List.get(rows, 6) ?? "",
        List.get(rows, 7) ?? "",
        List.get(rows, 8) ?? "",
        border,
    ]
}

render_9x9_cage : PuzzleDef, Model -> List(Str)
render_9x9_cage = |p, m| {
    border = "   +------------+------------+------------+"
    rows = List.map([0.U64, 1, 2, 3, 4, 5, 6, 7, 8], |r| {
        cells = List.map([0.U64, 1, 2, 3, 4, 5, 6, 7, 8], |c| {
            idx = r * 9 + c
            d = List.get(m.board, idx) ?? 0
            lbl = match find_cage_for_cell(p, idx) {
                Ok(cg) => cg.label
                Err(_) => "?"
            }
            if d == 0 {
                ns = List.get(m.notes, idx) ?? []
                if List.len(ns) == 0 { "${lbl}.  " } else { "${lbl}?  " }
            } else if cell_has_conflict(p, m.board, idx) {
                "${lbl}${d.to_str()}! "
            } else {
                "${lbl}${d.to_str()}  "
            }
        })
        b0 = Str.join_with(List.take_first(cells, 3), "")
        b1 = Str.join_with(List.take_first(List.drop_first(cells, 3), 3), "")
        b2 = Str.join_with(List.drop_first(cells, 6), "")
        "r${(r + 1).to_str()} |${b0}|${b1}|${b2}|"
    })
    [
        "     1   2   3    4   5   6    7   8   9",
        border,
        List.get(rows, 0) ?? "",
        List.get(rows, 1) ?? "",
        List.get(rows, 2) ?? "",
        border,
        List.get(rows, 3) ?? "",
        List.get(rows, 4) ?? "",
        List.get(rows, 5) ?? "",
        border,
        List.get(rows, 6) ?? "",
        List.get(rows, 7) ?? "",
        List.get(rows, 8) ?? "",
        border,
    ]
}

note_tokens : PuzzleDef, Model -> List(Str)
note_tokens = |p, m| {
    indexed = List.map_with_index(m.notes, |ns, idx| { ns, idx })
    active = List.keep_if(indexed, |e| List.len(e.ns) > 0)
    List.map(active, |e| {
        r = (e.idx / p.side) + 1
        c = (e.idx % p.side) + 1
        digits = Str.join_with(List.map(e.ns, |d| d.to_str()), "")
        "r${r.to_str()}c${c.to_str()}=[${digits}]"
    })
}

cage_legend_tokens : PuzzleDef -> List(Str)
cage_legend_tokens = |p| {
    List.map(p.cages, |cg| "${cg.label}:${cage_tag(cg)}")
}

## Declared controls: labels are exact commands the parser accepts, and
## the row is state-aware -- no dead [Hint]/[Undo] once the board locks
## or the campaign hint budget for this puzzle is spent.
buttons_row : Model -> Str
buttons_row = |m| {
    p = puzzle_by_id(m.puzzle_id)
    if board_locked(m) {
        "Buttons: [Check] [Next] [Reset] [Help]"
    } else if hints_left(p, m) == 0 {
        "Buttons: [Undo] [Check] [Next] [Reset] [Help]"
    } else {
        "Buttons: [Hint] [Undo] [Check] [Next] [Reset] [Help]"
    }
}

status_header : PuzzleDef, Model -> List(Str)
status_header = |p, m| {
    filled = List.len(List.keep_if(m.board, |d| d != 0))
    total = p.side * p.side
    confs = conflict_count(p, m.board)
    solved_n = List.len(m.solved_ids)
    tag = if m.phase == "won" { " [SOLVED] grade ${grade_of(m)}" } else if m.phase == "lost" { " [LOST]" } else { "" }
    danger = if m.phase == "in_progress" and lives_left(p, m) == 1 { "DANGER: last life!" } else { "Wrong digit = strike" }
    [
        "=== CAGE SUDOKU === #${p.id.to_str()} ${p.name}${tag} (seed ${m.seed.to_str()})",
        "Fill ${filled.to_str()}/${total.to_str()} | Conf ${confs.to_str()} | Moves ${m.moves.to_str()} | Hints ${m.hints_used.to_str()} | Solved ${solved_n.to_str()}/4 | Score ${score_of(m).to_str()}",
        "Goal: solve all 4 | Lives ${lives_left(p, m).to_str()}/${mistake_limit(p).to_str()} | Hints left ${hints_left(p, m).to_str()}/${hint_limit(p).to_str()} | ${danger}",
    ]
}

view_main : Model -> Str
view_main = |m| {
    p = puzzle_by_id(m.puzzle_id)
    header = status_header(p, m)
    grid_lines = if p.side == 4 {
        render_4x4_board(p, m)
    } else if p.id == 3 {
        render_9x9_classic(p, m)
    } else {
        render_9x9_cage(p, m)
    }
    cage_lines = if p.id == 3 {
        ["Legend: * = fixed clue, ! = conflict, ? = pencil notes"]
    } else {
        toks = cage_legend_tokens(p)
        preview = if List.len(toks) > 16 { List.append(List.take_first(toks, 16), "...('cages')") } else { toks }
        wrap_lines(preview, 76, "Cages: ")
    }
    ntoks = note_tokens(p, m)
    nlines = if List.len(ntoks) == 0 { [] } else { wrap_lines(ntoks, 76, "Notes: ") }
    footer = [
        "> ${m.notice}",
        buttons_row(m),
        "set r c v | clear r c | note r c v | puzzle 1-4 | seed n",
    ]
    all = List.concat(
        List.concat(header, grid_lines),
        List.concat(List.concat(cage_lines, nlines), footer),
    )
    Str.join_with(all, "\n")
}

view_help : Model -> Str
view_help = |m| {
    p = puzzle_by_id(m.puzzle_id)
    lines = List.concat(status_header(p, m), [
        "--- COMMANDS ---",
        "  set <r> <c> <v>   Place digit v at row r, col c (aliases: put, s)",
        "  clear <r> <c>     Clear cell (r, c) (aliases: erase, del)",
        "  note <r> <c> <v>  Toggle pencil mark v at blank cell (r, c)",
        "  notes             Toggle detailed pencil notes list",
        "  cages             Toggle full cage target/operator table",
        "  check | validate  Conflicts, wrong cells, lives and hints left",
        "  hint | clue       Fix/fill a cell (campaign budget/puzzle:",
        "                    4 on 4x4, 10 on 9x9; reset never refunds)",
        "  undo | back       Revert edit (strikes/hints are not refunded)",
        "  next | go         Next unsolved puzzle (keeps campaign/score)",
        "  puzzle <1..4>     1=4x4 KenKen 2=4x4 Killer 3=9x9 Classic 4=9x9 Cage",
        "  mode <name>       kenken | killer | classic | cage",
        "  reset | retry     Retry this puzzle; lives/board reset, but",
        "                    hints and grade spend are kept",
        "  seed <n>          Start a fresh campaign at deterministic seed n",
        "  records | export  Toggle raw JSON export",
        "  help | ? | rules  Toggle this help screen",
        "  Goal: solve all 4. Wrong digit = strike (5 lives 4x4, 8 on 9x9);",
        "  at 0 lives the puzzle is lost. Score: +10/correct cell on the",
        "  board, +1000/puzzle solved, -15/strike, -25/hint. Grade S/A/B/C",
        "  from cumulative strikes+hints per puzzle (reset-proof).",
        "  Buttons, text box and /terminal accept the same commands.",
        buttons_row(m),
    ])
    Str.join_with(lines, "\n")
}

view_cages : Model -> Str
view_cages = |m| {
    p = puzzle_by_id(m.puzzle_id)
    toks = cage_legend_tokens(p)
    wrapped = wrap_lines(toks, 76, "  ")
    lines = List.concat(
        List.concat(status_header(p, m), ["--- CAGE TARGETS (${p.name}) ---"]),
        List.concat(wrapped, ["Type 'cages' to return to the board.", buttons_row(m)]),
    )
    Str.join_with(lines, "\n")
}

view_notes : Model -> Str
view_notes = |m| {
    p = puzzle_by_id(m.puzzle_id)
    ntoks = note_tokens(p, m)
    body = if List.len(ntoks) == 0 {
        ["  (no pencil marks yet; use 'note <r> <c> <v>')"]
    } else {
        wrap_lines(ntoks, 76, "  ")
    }
    lines = List.concat(
        List.concat(status_header(p, m), ["--- PENCIL NOTES (${p.name}) ---"]),
        List.concat(body, ["Type 'notes' to return to the board.", buttons_row(m)]),
    )
    Str.join_with(lines, "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "cages" {
        view_cages(m)
    } else if m.inspect == "notes" {
        view_notes(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# Records JSON Export
# ---------------------------------------------------------------------------

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34.U8], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, if hi < 10 { 48 + hi } else { 87 + hi }, if lo < 10 { 48 + lo } else { 87 + lo }])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34.U8)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

## Live score: solved puzzles bank 1000 each, correct non-given cells on
## the current board pay 10 (derived from the board, so clear/re-set
## cannot farm it), strikes and hints tax the campaign total.
score_of : Model -> U64
score_of = |m| {
    p = puzzle_by_id(m.puzzle_id)
    correct = List.len(List.keep_if(List.map_with_index(m.board, |d, i| { d, i }), |e| e.d != 0 and e.d == (List.get(p.solution, e.i) ?? 0) and !is_given(p, e.i)))
    base = List.len(m.solved_ids) * 1000 + correct * 10
    penalty = m.hints_used * 25 + m.mistakes * 15
    if base >= penalty { base - penalty } else { 0 }
}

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
id_raw_records = |m| {
    p = puzzle_by_id(m.puzzle_id)
    solved_n = List.len(m.solved_ids)
    confs = conflict_count(p, m.board)
    pts = score_of(m)
    squares = List.map_with_index(m.board, |_, i| i)
    clashes = List.keep_if(squares, |i| cell_has_conflict(p, m.board, i))
    listed = |parts| "[${Str.join_with(parts, ",")}]"
    summary = "Cage Sudoku ${m.phase}, puzzle #${p.id.to_str()} ${p.name}, solved ${solved_n.to_str()}/4, hints ${m.hints_used.to_str()}, moves ${m.moves.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"cage-sudoku\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts.to_str()}",
        "\"outcome\":${json_quote(m.phase)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":\"cage-sudoku\"",
        "\"seed\":${m.seed.to_str()}",
        "\"puzzle\":${p.id.to_str()}",
        "\"puzzle_name\":${json_quote(p.name)}",
        "\"side\":${p.side.to_str()}",
        "\"phase\":${json_quote(m.phase)}",
        "\"puzzles_solved\":${solved_n.to_str()}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"mistakes\":${m.mistakes.to_str()}",
        "\"puzzle_mistakes\":${m.puzzle_mistakes.to_str()}",
        "\"strikes_by\":${listed(List.map(m.strikes_by, |n| n.to_str()))}",
        "\"hints_by\":${listed(List.map(m.hints_by, |n| n.to_str()))}",
        "\"lives_left\":${lives_left(p, m).to_str()}",
        "\"hints_left\":${hints_left(p, m).to_str()}",
        "\"grade\":${json_quote(if m.phase == "won" { grade_of(m) } else { "-" })}",
        "\"moves\":${m.moves.to_str()}",
        "\"conflicts\":${confs.to_str()}",
        "\"cells\":\"${Str.join_with(List.map(m.board, |d| d.to_str()), "")}\"",
        "\"notes\":${listed(List.map(m.notes, |marks| json_quote(Str.join_with(List.map(marks, |d| d.to_str()), ""))))}",
        "\"clashes\":${listed(List.map(clashes, |i| i.to_str()))}",
        "\"cages\":${listed(List.map(p.cages, |c| "{\"goal\":${json_quote(cage_tag(c))},\"cells\":${listed(List.map(c.cells, |i| i.to_str()))}}"))}",
        "\"score\":${pts.to_str()}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (CS1:<seed>:<count>:<tape>)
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
id_raw_snapshot = |m| CommandLog.write("CS1", m.seed, m.command_log)

## Legacy tapes recorded aliases as typed ("place 1 1 1;clue"); rewrite
## each command to canonical form before replay so they still restore,
## while seed/count stay verbatim so malformed snapshots still fall back.
canonical_tape : Str -> Str
canonical_tape = |raw| {
    parts = Str.split_on(raw, ":")
    if List.len(parts) != 4 or (List.get(parts, 0) ?? "") != "CS1" {
        raw
    } else {
        seed_s = List.get(parts, 1) ?? ""
        count_s = List.get(parts, 2) ?? ""
        tape = List.get(parts, 3) ?? ""
        match parse_u64(count_s) {
            Err(_) => raw
            Ok(count) => {
                cmds = if tape == "" { [] } else { Str.split_on(tape, ";") }
                if List.len(cmds) != count {
                    raw
                } else {
                    canon = List.map(cmds, canonical_cmd)
                    "CS1:${seed_s}:${count_s}:${Str.join_with(canon, ";")}"
                }
            }
        }
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| CommandLog.restore(canonical_tape(raw), "CS1", max_command_log, init, |acc, cmd| update(acc, 1, cmd), snapshot)

# ---------------------------------------------------------------------------
# Test Helpers & Authored Expect Tests
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.puzzle_id == b.puzzle_id and
        a.board == b.board and
        a.notes == b.notes and
        a.moves == b.moves and
        a.hints_used == b.hints_used and
        a.mistakes == b.mistakes and
        a.puzzle_mistakes == b.puzzle_mistakes and
        a.puzzle_hints == b.puzzle_hints and
        a.strikes_by == b.strikes_by and
        a.hints_by == b.hints_by and
        a.solved_ids == b.solved_ids and
        a.solved == b.solved and
        a.phase == b.phase
}

all_lines_fit : Str, U64 -> Bool
all_lines_fit = |s, limit| {
    !List.any(Str.to_utf8(s), |b| b == 27) and
        List.all(Str.split_on(s, "\n"), |line| List.len(Str.to_utf8(line)) <= limit)
}

solve_via_cmds : Model, PuzzleDef -> Model
solve_via_cmds = |start, p| {
    indices = List.map_with_index(p.solution, |_, i| i)
    List.fold(indices, start, |acc, i| {
        if is_given(p, i) {
            acc
        } else {
            r = (i / p.side) + 1
            c = (i % p.side) + 1
            v = List.get(p.solution, i) ?? 0
            update(acc, 1, "set ${r.to_str()} ${c.to_str()} ${v.to_str()}")
        }
    })
}

# 1. Puzzle 1 (4x4 KenKen) reference solution passes id-cage-sudoku Grid.check and op checks.
expect {
    p = puzzle_1_kenken
    match Grid.check(p.side, grid_cages_of(p), p.solution) {
        Ok(Grid.Progress.Complete) => is_board_complete(p, p.solution)
        _ => Bool.False
    }
}

# 2. Puzzle 2 (4x4 Killer) reference solution passes id-cage-sudoku Grid.check and op checks.
expect {
    p = puzzle_2_killer
    match Grid.check(p.side, grid_cages_of(p), p.solution) {
        Ok(Grid.Progress.Complete) => is_board_complete(p, p.solution)
        _ => Bool.False
    }
}

# 3. Puzzle 3 (9x9 Classic) reference solution passes id-cage-sudoku Grid.check and op checks.
expect {
    p = puzzle_3_classic
    match Grid.check(p.side, grid_cages_of(p), p.solution) {
        Ok(Grid.Progress.Complete) => is_board_complete(p, p.solution)
        _ => Bool.False
    }
}

# 4. Puzzle 4 (9x9 Cage Sudoku) reference solution passes id-cage-sudoku Grid.check and op checks.
expect {
    p = puzzle_4_cage
    match Grid.check(p.side, grid_cages_of(p), p.solution) {
        Ok(Grid.Progress.Complete) => is_board_complete(p, p.solution)
        _ => Bool.False
    }
}

# 5. Puzzle 1 uses all four KenKen arithmetic operators (+, -, *, /) plus =.
expect {
    ops = List.map(puzzle_1_kenken.cages, |c| c.op)
    List.any(ops, |o| o == Add) and
        List.any(ops, |o| o == Sub) and
        List.any(ops, |o| o == Mul) and
        List.any(ops, |o| o == Div) and
        List.any(ops, |o| o == Fixed)
}

# 6. Initial boards for all 4 puzzles pass Grid.check as Incomplete with zero conflicts.
expect List.all([1.U64, 2, 3, 4], |pid| {
    p = puzzle_by_id(pid)
    fresh = load_puzzle(p)
    match Grid.check(p.side, grid_cages_of(p), fresh.board) {
        Ok(Grid.Progress.Incomplete) => conflict_count(p, fresh.board) == 0
        _ => Bool.False
    }
})

# 7. Seed determinism: same seed yields identical state; different seeds map deterministically mod 4.
expect {
    same_model(init(42), init(42)) and
        init(1000005).seed == 5 and
        init(0).puzzle_id == 1 and
        init(1).puzzle_id == 2 and
        init(2).puzzle_id == 3 and
        init(3).puzzle_id == 4
}

# 8. `seed <n>` command switches seed cleanly and resets command tape.
expect {
    s0 = play(init(0), ["set 1 1 1", "seed 2"])
    s0.seed == 2 and s0.puzzle_id == 3 and s0.moves == 0 and snapshot(s0) == "CS1:2:0:"
}

# 9. Invalid `seed` argument leaves state intact with usage notice.
expect {
    s = update(init(0), 1, "seed abc")
    s.seed == 0 and Str.contains(s.notice, "Usage:")
}

# 10. Row duplicate conflict is detected by both cell_has_conflict and check (id-cage-sudoku).
expect {
    s = play(init(0), ["set 1 1 2", "set 1 2 2", "check"])
    cell_has_conflict(puzzle_1_kenken, s.board, 0) and
        cell_has_conflict(puzzle_1_kenken, s.board, 1) and
        Str.contains(s.notice, "Conflict")
}

# 11. Column duplicate conflict is detected.
expect {
    s = play(init(0), ["set 1 1 1", "set 3 1 1", "check"])
    conflict_count(puzzle_1_kenken, s.board) == 2 and Str.contains(s.notice, "Conflict")
}

# 12. 2x2 box duplicate conflict is detected on 4x4 board.
expect {
    s = play(init(0), ["set 1 1 2", "set 2 2 2", "check"])
    conflict_count(puzzle_1_kenken, s.board) == 2 and Str.contains(s.notice, "Conflict")
}

# 13. 3x3 box duplicate conflict is detected on 9x9 Classic Sudoku.
expect {
    # r1c1 is fixed 5; r2c2 is blank in box 0
    s = play(init(2), ["set 2 2 5", "check"])
    cell_has_conflict(puzzle_3_classic, s.board, 10) and Str.contains(s.notice, "Conflict")
}

# 14. KenKen subtraction cage op conflict (`3-` cage e at [6, 10]) is detected.
expect {
    s = play(init(0), ["set 2 3 1", "set 3 3 2", "check"])
    Str.contains(s.notice, "3-")
}

# 15. KenKen division cage op conflict (`2/` cage c at [3, 7]) is detected.
expect {
    s = play(init(0), ["set 1 4 3", "set 2 4 1", "check"])
    Str.contains(s.notice, "2/")
}

# 16. KenKen multiplication cage op conflict (`6*` cage b at [1, 2]) is detected.
expect {
    s = play(init(0), ["set 1 2 4", "check"])
    Str.contains(s.notice, "6*")
}

# 17. Killer sum cage conflict (`7+` cage a at [0, 1, 4]) is detected via id-cage-sudoku.
expect {
    s = play(init(1), ["set 1 1 4", "set 1 2 3", "check"])
    Str.contains(s.notice, "7+")
}

# 18. Fixed clue cage conflict (`2=` cage h at [14]) is detected.
expect {
    s = play(init(0), ["set 4 3 1", "check"])
    Str.contains(s.notice, "2=")
}

# 19. Pencil notes toggle on and off in sorted order and appear in view & notes overlay.
expect {
    s1 = play(init(0), ["note 1 1 3", "note 1 1 1"])
    s2 = update(s1, 1, "note 1 1 3")
    s3 = update(s1, 1, "notes")
    (List.get(s1.notes, 0) ?? []) == [1, 3] and
        (List.get(s2.notes, 0) ?? []) == [1] and
        Str.contains(view(s1), "r1c1=[13]") and
        Str.contains(view(s3), "PENCIL NOTES")
}

# 20. Setting a digit clears pencil notes in that cell; noting an occupied cell is rejected.
expect {
    s1 = play(init(0), ["note 1 1 1", "set 1 1 1"])
    s2 = update(s1, 1, "note 1 1 2")
    (List.get(s1.notes, 0) ?? []) == [] and Str.contains(s2.notice, "Clear")
}

# 21. Clearing a filled cell restores 0 and increments moves; clearing empty cell warns.
expect {
    s1 = play(init(0), ["set 1 1 1", "clear 1 1"])
    s2 = update(s1, 1, "clear 1 1")
    (List.get(s1.board, 0) ?? 9) == 0 and s1.moves == 2 and Str.contains(s2.notice, "already empty")
}

# 22. Classic Sudoku locks fixed given cells against set, clear, and note.
expect {
    s0 = init(2)
    s1 = update(s0, 1, "set 1 1 9")
    s2 = update(s0, 1, "clear 1 1")
    s3 = update(s0, 1, "note 1 1 2")
    (List.get(s1.board, 0) ?? 0) == 5 and
        Str.contains(s1.notice, "fixed clue") and
        Str.contains(s2.notice, "fixed clue") and
        Str.contains(s3.notice, "fixed clue")
}

# 23. Undo restores both board and pencil notes cleanly; empty undo warns.
expect {
    s0 = init(0)
    empty = update(s0, 1, "undo")
    s1 = play(s0, ["note 1 1 1", "set 1 1 1", "undo"])
    s2 = update(s1, 1, "undo")
    Str.contains(empty.notice, "Nothing to undo") and
        (List.get(s1.board, 0) ?? 9) == 0 and
        (List.get(s1.notes, 0) ?? []) == [1] and
        (List.get(s2.notes, 0) ?? [9]) == []
}

# 24. Hint fills a blank cell with verified solution digit and reports id-cage-sudoku candidates.
expect {
    s = update(init(0), 1, "hint")
    s.hints_used == 1 and
        (List.get(s.board, 0) ?? 0) == 1 and
        Str.contains(s.notice, "cands:")
}

# 25. Hint corrects a mistaken placement on the board.
expect {
    s = play(init(0), ["set 1 1 4", "hint"])
    s.hints_used == 1 and (List.get(s.board, 0) ?? 0) == 1 and Str.contains(s.notice, "fixed")
}

# 26. Completing Puzzle 1 via `set` commands marks solved, phase="won", puzzles_solved=1.
expect {
    s = solve_via_cmds(init(0), puzzle_1_kenken)
    s.solved and s.phase == "won" and List.len(s.solved_ids) == 1 and
        Str.contains(records(s), "\"puzzles_solved\":1") and
        Str.contains(view(s), "[SOLVED]")
}

# 27. Completing all 4 puzzles in one session increments puzzles_solved to 4.
expect {
    s1 = solve_via_cmds(init(0), puzzle_1_kenken)
    s2 = solve_via_cmds(update(s1, 1, "puzzle 2"), puzzle_2_killer)
    s3 = solve_via_cmds(update(s2, 1, "puzzle 3"), puzzle_3_classic)
    s4 = solve_via_cmds(update(s3, 1, "puzzle 4"), puzzle_4_cage)
    List.len(s4.solved_ids) == 4 and score_of(s4) == 4810 and Str.contains(s4.notice, "Campaign complete")
}

# 28. `mode` aliases switch across all 4 puzzles; invalid puzzle id warns cleanly.
expect {
    s = init(0)
    update(s, 1, "mode killer").puzzle_id == 2 and
        update(s, 1, "mode classic").puzzle_id == 3 and
        update(s, 1, "mode cage").puzzle_id == 4 and
        update(s, 1, "mode kenken").puzzle_id == 1 and
        Str.contains(update(s, 1, "puzzle 9").notice, "Usage:")
}

# 29. Invalid coordinates, digits, and unknown commands fail gracefully without crashing.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "set 5 1 1")
    s2 = update(s0, 1, "set 1 1 9")
    s3 = update(s0, 1, "clear 0 1")
    s4 = update(s0, 1, "note 1 2 0")
    s5 = update(s0, 1, "teleport")
    s1.moves == 0 and s2.moves == 0 and s3.moves == 0 and s4.moves == 0 and
        Str.contains(s5.notice, "Unknown")
}

# 30. Canonical CS1: snapshot/restore round-trips initial and active states identically.
expect {
    s0 = init(7)
    s1 = play(init(0), ["set 1 1 1", "note 1 2 2", "hint", "puzzle 2", "set 1 1 2"])
    Str.starts_with(snapshot(s0), "CS1:7:0:") and
        Str.starts_with(snapshot(s1), "CS1:0:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 31. Malformed CS1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("CS2:0:0:"), init(0)) and
        same_model(restore("CS1:01:0:"), init(0)) and
        same_model(restore("CS1:0:2:hint"), init(0)) and
        same_model(restore("CS1:0:0:extra"), init(0)) and
        same_model(restore("CS1:1000000:0:"), init(0)) and
        same_model(restore("CS1:0:1:"), init(0))
}

# 32. `records` JSON contains app_result completion schema and required telemetry fields.
expect {
    s = play(init(0), ["set 1 1 1", "hint"])
    rec = records(s)
    Str.contains(rec, "\"app_id\":\"cage-sudoku\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"puzzles_solved\":0") and
        Str.contains(rec, "\"hints_used\":1") and
        Str.contains(rec, "\"moves\":2")
}

# 33. `stdio_program` toggles JSON records output on "records" and restores view on next command.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS")
}

# 34. All views (4 puzzles + conflict + notes + help + cages) are 0x1B-free and <= 78 cols.
expect {
    v1 = view(play(init(0), ["set 1 1 2", "set 1 2 2", "note 2 1 3", "note 2 1 4"]))
    v2 = view(init(1))
    v3 = view(init(2))
    v4 = view(init(3))
    vh = view(update(init(3), 1, "help"))
    vc = view(update(init(3), 1, "cages"))
    vn = view(play(init(0), ["note 1 1 1", "notes"]))
    all_lines_fit(v1, 78) and
        all_lines_fit(v2, 78) and
        all_lines_fit(v3, 78) and
        all_lines_fit(v4, 78) and
        all_lines_fit(vh, 78) and
        all_lines_fit(vc, 78) and
        all_lines_fit(vn, 78) and
        layout(init(0), 80, 24) == view(init(0)) and
        Str.starts_with(wants(init(0)), "{")
}

# 35. Records carry the whole board, so a screen can draw it without parsing text.
expect {
    m = play(init(0), ["set 1 1 2", "set 1 2 2", "note 2 1 3", "note 2 1 4"])
    r = records(m)
    p = puzzle_by_id(m.puzzle_id)
    Str.contains(r, "\"cells\":\"22") and Str.contains(r, "\"clashes\":[0,1") and Str.contains(r, "\"34\"") and
        List.all(p.cages, |c| Str.contains(r, "{\"goal\":\"${cage_tag(c)}\",\"cells\":["))
}

# Lane RL: next advances the campaign keeping solved/score; score is live in
# the header and the button row is shown.
expect {
    m0 = init(0)
    m1 = update(m0, 1, "next")
    m1.puzzle_id == (m0.puzzle_id % 4) + 1 and m1.solved_ids == m0.solved_ids and
        Str.contains(view(m1), "[Hint] [Undo] [Check] [Next] [Reset]") and
        Str.contains(view(m1), "Score ${score_of(m1).to_str()}") and
        restore(snapshot(m1)) == m1
}

# Lane WC: lose to completion -- five wrong digits spend all 4x4 lives, the
# board locks (set/undo/check cannot resurrect it), reset retries the same
# puzzle and the retry can still be played through to a win.
expect {
    lost = play(init(0), ["set 1 1 2", "set 1 2 1", "set 1 3 1", "set 1 4 1", "set 2 1 1"])
    locked = play(lost, ["set 2 2 4", "undo", "check"])
    retry = update(locked, 1, "reset")
    won = solve_via_cmds(retry, puzzle_1_kenken)
    lost.phase == "lost" and lost.puzzle_mistakes == 5 and
        Str.contains(lost.notice, "last life") and
        locked.phase == "lost" and locked.board == lost.board and
        retry.phase == "in_progress" and retry.puzzle_id == 1 and
        retry.puzzle_mistakes == 0 and retry.mistakes == 5 and
        won.phase == "won" and List.len(won.solved_ids) == 1 and
        same_model(restore(snapshot(won)), won)
}

# Lane WC: hint spam no longer solves the puzzle -- the per-puzzle budget
# (4 on 4x4) blocks the fifth hint and leaves the board untouched.
expect {
    s = play(init(0), ["hint", "hint", "hint", "hint", "hint"])
    s.hints_used == 4 and s.puzzle_hints == 4 and s.phase == "in_progress" and
        (List.get(s.board, 4) ?? 9) == 0 and Str.contains(s.notice, "No hints left")
}

# Lane WC: reset keeps campaign progress and current puzzle (it used to
# drop back to the seed puzzle with solved/score wiped), and the reset is
# on the snapshot tape so restore replays it exactly.
expect {
    s1 = solve_via_cmds(init(0), puzzle_1_kenken)
    s2 = play(s1, ["next", "set 1 1 2", "reset"])
    s2.puzzle_id == 2 and List.len(s2.solved_ids) == 1 and
        s2.phase == "in_progress" and (List.get(s2.board, 0) ?? 9) == 0 and
        Str.contains(s2.notice, "campaign kept") and
        same_model(restore(snapshot(s2)), s2) and
        restore("CS1:0:1:hint").hints_used == 1
}

# Lane WC: declared buttons verbatim, Quake-terminal "/verb", "[verb]" and
# word aliases all drive the same commands; extra arguments are rejected
# instead of silently ignored, and re-setting a digit spends no move/strike.
expect {
    s1 = play(init(0), ["[Hint]", "/undo", "place 1 1 1", "remove 1 1", "clue", "validate"])
    s2 = play(init(0), ["hint now", "set 1 1 1 junk"])
    s3 = play(init(0), ["set 1 1 2", "set 1 1 2"])
    s1.hints_used == 2 and (List.get(s1.board, 0) ?? 0) == 1 and
        Str.contains(s1.notice, "Lives") and
        s2.hints_used == 0 and s2.moves == 0 and Str.contains(s2.notice, "Too many") and
        s3.moves == 1 and s3.mistakes == 1 and Str.contains(s3.notice, "already")
}

# Lane WC: next skips already-solved puzzles; score cannot be farmed by
# clear/re-set, and undo does not refund a strike.
expect {
    s1 = solve_via_cmds(init(0), puzzle_1_kenken)
    s2 = solve_via_cmds(update(s1, 1, "next"), puzzle_2_killer)
    s3 = play(s2, ["puzzle 1", "next"])
    farm = play(init(0), ["set 1 1 1", "clear 1 1", "set 1 1 1"])
    struck = play(init(0), ["set 1 1 2", "undo"])
    s3.puzzle_id == 3 and score_of(farm) == 10 and
        struck.mistakes == 1 and (List.get(struck.board, 0) ?? 9) == 0
}

# Lane WC: a win after one hint grades A in the notice, header and records.
expect {
    s = solve_via_cmds(update(init(0), 1, "hint"), puzzle_1_kenken)
    s.phase == "won" and grade_of(s) == "A" and
        Str.contains(view(s), "[SOLVED] grade A") and
        Str.contains(records(s), "\"grade\":\"A\"") and
        Str.contains(records(s), "\"lives_left\":5")
}

# Lane XZ: declared Buttons row is verbatim and state-aware -- full row in
# play, no dead [Hint]/[Undo] once won/lost; aliases, brackets, case and
# leading zeros canonicalise to one tape form, and a legacy alias tape
# still restores (to the canonical snapshot).
expect {
    lost = play(init(0), ["set 1 1 2", "set 1 2 1", "set 1 3 1", "set 1 4 1", "set 2 1 1"])
    won = solve_via_cmds(init(0), puzzle_1_kenken)
    canon = play(init(0), ["[PUT] 01 01 1", "/Clue", "mode killer"])
    legacy = restore("CS1:0:2:place 1 1 1;clue")
    Str.contains(view(init(0)), "Buttons: [Hint] [Undo] [Check] [Next] [Reset] [Help]") and
        Str.contains(view(update(init(0), 1, "help")), "Buttons: [Hint]") and
        Str.contains(view(lost), "Buttons: [Check] [Next] [Reset] [Help]") and
        !Str.contains(view(lost), "[Hint]") and
        Str.contains(view(won), "Buttons: [Check] [Next] [Reset] [Help]") and
        snapshot(canon) == "CS1:0:3:set 1 1 1;hint;puzzle 2" and
        legacy.hints_used == 1 and snapshot(legacy) == "CS1:0:2:set 1 1 1;hint" and
        same_model(restore(snapshot(canon)), canon)
}

# Lane XZ: reset / puzzle-switch farming is closed -- the hint budget and
# grade spend are cumulative per puzzle for the campaign, so losing,
# resetting and re-solving still grades on every strike and hint spent.
expect {
    hint_farm = play(init(0), ["hint", "hint", "hint", "hint", "reset", "hint"])
    switch_farm = play(hint_farm, ["puzzle 2", "puzzle 1", "hint"])
    lost = play(init(0), ["set 1 1 2", "set 1 2 1", "set 1 3 1", "set 1 4 1", "set 2 1 1"])
    retry_won = solve_via_cmds(play(lost, ["reset", "hint"]), puzzle_1_kenken)
    hint_farm.hints_used == 4 and Str.contains(hint_farm.notice, "No hints left") and
        (List.get(hint_farm.board, 0) ?? 9) == 0 and
        switch_farm.hints_used == 4 and
        lost.phase == "lost" and retry_won.phase == "won" and
        grade_of(retry_won) == "C" and
        Str.contains(records(retry_won), "\"grade\":\"C\"") and
        Str.contains(records(retry_won), "\"hints_by\":[1,0,0,0]") and
        same_model(restore(snapshot(retry_won)), retry_won)
}

# Lane XZ: win to completion through the campaign -- solve, next, solve,
# next, solve, next, solve announces campaign completion at full score.
expect {
    s1 = solve_via_cmds(init(0), puzzle_1_kenken)
    s2 = solve_via_cmds(update(s1, 1, "next"), puzzle_2_killer)
    s3 = solve_via_cmds(update(s2, 1, "next"), puzzle_3_classic)
    s4 = solve_via_cmds(update(s3, 1, "next"), puzzle_4_cage)
    s4.phase == "won" and List.len(s4.solved_ids) == 4 and
        score_of(s4) == 4810 and Str.contains(s4.notice, "Campaign complete") and
        Str.contains(view(s4), "Buttons: [Check] [Next] [Reset] [Help]") and
        same_model(restore(snapshot(s4)), s4)
}

# Lane XZ: a full command tape refuses further moves instead of silently
# diverging from its snapshot; seed escapes to a fresh campaign.
expect {
    full = play(init(0), List.repeat("check", 960))
    blocked = update(full, 1, "set 1 1 1")
    escaped = update(full, 1, "seed 1")
    List.len(full.command_log) == 960 and
        blocked.board == full.board and Str.contains(blocked.notice, "tape full") and
        same_model(restore(snapshot(full)), full) and
        escaped.puzzle_id == 2 and List.len(escaped.command_log) == 0
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
