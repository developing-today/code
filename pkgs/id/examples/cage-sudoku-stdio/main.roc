app [program] {
    pf: platform "../roc-stdio/platform.roc",
    sudoku: "../../packages/id-cage-sudoku/package.roc",
}

import sudoku.Grid

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Starts a 4x4 puzzle (ignoring the host `U64` seed/mode code), bounds `CS1`
## checkpoints to 87 UTF-8 bytes / 64 undo entries, and emits plain text from `view`.

Model : { side : U64, board : List(U8), history : List(List(U8)), won : Bool, reply : Str }

program = { init, update, view }

clues : List(U8)
clues = [1, 0, 0, 4, 0, 4, 0, 0, 0, 0, 4, 0, 4, 0, 0, 1]

cage : U64, List(U64) -> Grid.Cage
cage = |target, cells| { target, cells }

cages : List(Grid.Cage)
cages = [cage(3, [0, 1]), cage(7, [2, 3]), cage(7, [4, 5]), cage(3, [6, 7]),
    cage(3, [8, 9]), cage(7, [10, 11]), cage(7, [12, 13]), cage(3, [14, 15])]

nine_solution : List(U8)
nine_solution = List.map_with_index(List.repeat(0.U8, 81), |_, i| {
    row = i / 9
    col = i - row * 9
    shift = row * 3 + row / 3 + col
    U64.to_u8_wrap(shift - (shift / 9) * 9 + 1)
})

nine_clues : List(U8)
nine_clues = List.map_with_index(nine_solution, |digit, i| {
    col = i - (i / 9) * 9
    if i == 0 or col == 1 or col == 4 or col == 6 or col == 8 { 0 } else { digit }
})

nine_cages : List(Grid.Cage)
nine_cages = {
    rows = List.map_with_index(List.repeat(0.U64, 9), |_, i| i)
    groups = [[0.U64, 1], [2, 3, 4], [5, 6], [7, 8]]
    List.fold(rows, [], |all, row| {
        this_row = List.map(groups, |cols| {
            cells = List.map(cols, |col| row * 9 + col)
            target = List.fold(cells, 0.U64, |n, cell| n + U8.to_u64(List.get(nine_solution, cell) ?? 0))
            cage(target, cells)
        })
        List.concat(all, this_row)
    })
}

board_clues : U64 -> List(U8)
board_clues = |side| if side == 9 { nine_clues } else { clues }

board_cages : U64 -> List(Grid.Cage)
board_cages = |side| if side == 9 { nine_cages } else { cages }

start : U64 -> Model
start = |side| {
    intro = if side == 9 { "Fill the 9x9 grid with 1–9. Use cages to see the sums, or help." }
        else { "Fill the grid with 1–4. Use cages to see the sums, or help." }
    { side, board: board_clues(side), history: [], won: Bool.False, reply: intro }
}

init : U64 -> Model
init = |_| start(4)

update : Model, Str -> Model
update = |model, raw| {
    fields = List.keep_if(Str.split_on(Str.trim(raw), " "), |field| field != "")
    match fields {
        ["restart"] => start(model.side)
        ["puzzle", "4"] => start(4)
        ["puzzle", "9"] => start(9)
        ["puzzle", _] => { ..model, reply: "ERROR choose puzzle 4 or puzzle 9" }
        ["quit"] => { ..model, reply: "BYE cage-sudoku" }
        ["help"] => { ..model, reply: "puzzle 4|9; set <cell> <digit>; clear <cell>; candidates <cell>; cages; cage <number>; save; load <checkpoint>; undo; check; restart; quit. * marks a clue." }
        ["check"] => {
            remaining = List.len(List.keep_if(model.board, |digit| digit == 0))
            { ..model, reply: if model.won { "SOLVED" } else { Str.join_with(["EMPTY ", U64.to_str(remaining)], "") } }
        }
        ["cages"] => {
            descriptions = List.map_with_index(board_cages(model.side), |group, i| describe_cage(model.board, group, i))
            { ..model, reply: Str.join_with(descriptions, " | ") }
        }
        ["cage", idx] => match number(idx) {
            Err(_) => { ..model, reply: "ERROR unknown cage" }
            Ok(i) => match List.get(board_cages(model.side), i) {
                Err(_) => { ..model, reply: "ERROR unknown cage" }
                Ok(group) => { ..model, reply: describe_cage(model.board, group, i) }
            }
        }
        ["save"] => { ..model, reply: Str.join_with(["SAVE ", encode(model)], "") }
        ["load", token] => load(model, token)
        ["undo"] => undo(model)
        ["candidates", cell] => { ..model, reply: candidates(model, cell) }
        ["clear", cell] => edit(model, cell, "0")
        ["set", cell, digit] => edit(model, cell, digit)
        [] => model
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

candidates : Model, Str -> Str
candidates = |model, raw| match number(raw) {
    Err(_) => "ERROR expected a cell index"
    Ok(index) => if index >= model.side * model.side { "ERROR cell out of range" }
        else if (List.get(board_clues(model.side), index) ?? 0) != 0 { "ERROR fixed clue" }
        else if (List.get(model.board, index) ?? 0) != 0 { "Clear the cell before previewing candidates." }
        else {
            digits = List.map_with_index(List.repeat(0.U8, model.side), |_, i| U64.to_u8_wrap(i + 1))
            groups = board_cages(model.side)
            allowed = List.keep_if(digits, |digit| {
                trial = List.map_with_index(model.board, |old, i| if i == index { digit } else { old })
                match Grid.check(model.side, groups, trial) {
                    Ok(_) => Bool.True
                    Err(_) => Bool.False
                }
            })
            options = if List.len(allowed) == 0 { "none" } else {
                Str.join_with(List.map(allowed, |digit| U64.to_str(U8.to_u64(digit))), " ")
            }
            Str.join_with(["CANDIDATES ", U64.to_str(index), ": ", options], "")
        }
}

edit : Model, Str, Str -> Model
edit = |model, raw_index, raw_digit| match (number(raw_index), number(raw_digit)) {
    (Ok(index), Ok(digit)) =>
        if index >= model.side * model.side or digit > model.side { { ..model, reply: "ERROR cell or digit out of range" } }
        else if (List.get(board_clues(model.side), index) ?? 0) != 0 { { ..model, reply: "ERROR fixed clue" } }
        else if model.won { { ..model, reply: "Puzzle solved. Use undo or restart." } }
        else {
            value = U64.to_u8_wrap(digit)
            if (List.get(model.board, index) ?? 0) == value { { ..model, reply: "UNCHANGED" } }
            else {
                board = List.map_with_index(model.board, |old, i| if i == index { value } else { old })
                match Grid.check(model.side, board_cages(model.side), board) {
                    Err(Grid.Failure.Duplicate(_)) => { ..model, reply: "ERROR repeated digit in row, column, or box" }
                    Err(Grid.Failure.CageConflict(i)) => { ..model, reply: Str.join_with(["ERROR cage ", U64.to_str(i), " cannot reach its target"], "") }
                    Err(_) => { ..model, reply: "ERROR invalid puzzle" }
                    Ok(progress) => {
                        won = match progress {
                            Grid.Progress.Complete => Bool.True
                            Grid.Progress.Incomplete => Bool.False
                        }
                        history = List.take_last(List.append(model.history, model.board), 64)
                        { ..model, board, history, won, reply: if won { "SOLVED" } else if digit == 0 { "CLEARED" } else { "PLACED" } }
                    }
                }
            }
        }
    _ => { ..model, reply: "ERROR expected cell and digit" }
}

undo : Model -> Model
undo = |model| {
    count = List.len(model.history)
    if count == 0 { { ..model, reply: "Nothing to undo." } }
    else { match List.get(model.history, count - 1) {
        Err(_) => { ..model, reply: "Nothing to undo." }
        Ok(board) => { ..model, board, history: List.take_first(model.history, count - 1), won: Bool.False, reply: "UNDONE" }
    } }
}

describe_cage : List(U8), Grid.Cage, U64 -> Str
describe_cage = |board, group, i| {
    subtotal = List.fold(group.cells, 0.U64, |sum, cell| sum + U8.to_u64(List.get(board, cell) ?? 0))
    cells = Str.join_with(List.map(group.cells, U64.to_str), ",")
    Str.join_with(["CAGE ", U64.to_str(i), " target=", U64.to_str(group.target), " placed=", U64.to_str(subtotal), " cells=", cells], "")
}

view : Model -> Str
view = |model| {
    title = if model.won { "CAGE SUDOKU solved" } else { "CAGE SUDOKU playing" }
    rows = List.map_with_index(List.repeat(0.U8, model.side), |_, row| {
        columns = List.map_with_index(List.repeat(0.U8, model.side), |_, col| {
            index = row * model.side + col
            digit = List.get(model.board, index) ?? 0
            text = if digit == 0 { "." } else { U64.to_str(U8.to_u64(digit)) }
            mark = if (List.get(board_clues(model.side), index) ?? 0) == 0 { "" } else { "*" }
            Str.join_with([U64.to_str(index), ":", text, mark], "")
        })
        Str.join_with(columns, " ")
    })
    Str.join_with(List.append(List.prepend(rows, title), model.reply), "\n")
}

number : Str -> Try(U64, [Bad])
number = |raw| match Str.to_utf8(raw) {
    [a] => if is_digit(a) { Ok(U8.to_u64(a - 48)) } else { Err(Bad) }
    [a, b] => if a > 48 and is_digit(a) and is_digit(b) { Ok(U8.to_u64(a - 48) * 10 + U8.to_u64(b - 48)) } else { Err(Bad) }
    _ => Err(Bad)
}

is_digit : U8 -> Bool
is_digit = |digit| digit >= 48 and digit <= 57

encode : Model -> Str
encode = |model| {
    digits = Str.join_with(List.map(model.board, |digit| U64.to_str(U8.to_u64(digit))), "")
    Str.join_with(["CS1", U64.to_str(model.side), digits], ":")
}

load : Model, Str -> Model
load = |model, token| {
    if List.len(Str.to_utf8(token)) > 87 { refused(model) }
    else { match Str.split_on(token, ":") {
        ["CS1", "4", digits] => restore_board(model, 4, digits)
        ["CS1", "9", digits] => restore_board(model, 9, digits)
        _ => refused(model)
    } }
}

restore_board : Model, U64, Str -> Model
restore_board = |model, side, digits| {
    bytes = Str.to_utf8(digits)
    if List.len(bytes) != side * side or List.any(bytes, |byte| byte < 48 or U8.to_u64(byte) > 48 + side) {
        refused(model)
    } else {
        board = List.map(bytes, |byte| byte - 48)
        fixed = List.map_with_index(board_clues(side), |given, i| given == 0 or (List.get(board, i) ?? 0) == given)
        if !List.all(fixed, |same| same) { refused(model) }
        else { match Grid.check(side, board_cages(side), board) {
            Err(_) => refused(model)
            Ok(progress) => {
                won = match progress {
                    Grid.Progress.Complete => Bool.True
                    Grid.Progress.Incomplete => Bool.False
                }
                { side, board, history: [], won, reply: "RESTORED" }
            }
        } }
    }
}

refused : Model -> Model
refused = |model| { ..model, reply: "ERROR invalid checkpoint" }
