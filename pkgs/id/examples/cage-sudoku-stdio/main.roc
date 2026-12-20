app [program] {
    pf: platform "../roc-stdio/platform.roc",
    sudoku: "../../packages/id-cage-sudoku/package.roc",
}

import sudoku.Grid

Model : { board : List(U8), history : List(List(U8)), won : Bool, reply : Str }

program = { init, update, view }

clues : List(U8)
clues = [1, 0, 0, 4, 0, 4, 0, 0, 0, 0, 4, 0, 4, 0, 0, 1]

cage : U64, List(U64) -> Grid.Cage
cage = |target, cells| { target, cells }

cages : List(Grid.Cage)
cages = [cage(3, [0, 1]), cage(7, [2, 3]), cage(7, [4, 5]), cage(3, [6, 7]),
    cage(3, [8, 9]), cage(7, [10, 11]), cage(7, [12, 13]), cage(3, [14, 15])]

init : U64 -> Model
init = |_| { board: clues, history: [], won: Bool.False, reply: "Fill the grid with 1–4. Use cages to see the sums, or help." }

update : Model, Str -> Model
update = |model, raw| {
    fields = List.keep_if(Str.split_on(Str.trim(raw), " "), |field| field != "")
    match fields {
        ["restart"] => init(0)
        ["quit"] => { ..model, reply: "BYE cage-sudoku" }
        ["help"] => { ..model, reply: "set <cell 0–15> <digit 1–4>; clear <cell>; cages; cage <0–7>; undo; check; restart; quit. * marks a clue." }
        ["check"] => {
            remaining = List.len(List.keep_if(model.board, |digit| digit == 0))
            { ..model, reply: if model.won { "SOLVED" } else { Str.join_with(["EMPTY ", U64.to_str(remaining)], "") } }
        }
        ["cages"] => {
            descriptions = List.map_with_index(cages, |group, i| describe_cage(model.board, group, i))
            { ..model, reply: Str.join_with(descriptions, " | ") }
        }
        ["cage", idx] => match number(idx) {
            Err(_) => { ..model, reply: "ERROR expected cage 0–7" }
            Ok(i) => match List.get(cages, i) {
                Err(_) => { ..model, reply: "ERROR expected cage 0–7" }
                Ok(group) => { ..model, reply: describe_cage(model.board, group, i) }
            }
        }
        ["undo"] => undo(model)
        ["clear", cell] => edit(model, cell, "0")
        ["set", cell, digit] => edit(model, cell, digit)
        [] => model
        _ => { ..model, reply: "Unknown command. Type help." }
    }
}

edit : Model, Str, Str -> Model
edit = |model, raw_index, raw_digit| match (number(raw_index), number(raw_digit)) {
    (Ok(index), Ok(digit)) =>
        if index >= 16 or digit > 4 { { ..model, reply: "ERROR expected cell 0–15 and digit 0–4" } }
        else if (List.get(clues, index) ?? 0) != 0 { { ..model, reply: "ERROR fixed clue" } }
        else if model.won { { ..model, reply: "Puzzle solved. Use undo or restart." } }
        else {
            value = U64.to_u8_wrap(digit)
            if (List.get(model.board, index) ?? 0) == value { { ..model, reply: "UNCHANGED" } }
            else {
                board = List.map_with_index(model.board, |old, i| if i == index { value } else { old })
                match Grid.check(4, cages, board) {
                    Err(Grid.Failure.Duplicate(_)) => { ..model, reply: "ERROR repeated digit in row, column, or box" }
                    Err(Grid.Failure.CageConflict(i)) => { ..model, reply: Str.join_with(["ERROR cage ", U64.to_str(i), " cannot reach its target"], "") }
                    Err(_) => { ..model, reply: "ERROR invalid puzzle" }
                    Ok(progress) => {
                        won = match progress {
                            Grid.Progress.Complete => Bool.True
                            Grid.Progress.Incomplete => Bool.False
                        }
                        history = List.take_last(List.append(model.history, model.board), 64)
                        { board, history, won, reply: if won { "SOLVED" } else if digit == 0 { "CLEARED" } else { "PLACED" } }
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
        Ok(board) => { board, history: List.take_first(model.history, count - 1), won: Bool.False, reply: "UNDONE" }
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
    rows = List.map_with_index(List.repeat(0.U8, 4), |_, row| {
        columns = List.map_with_index(List.repeat(0.U8, 4), |_, col| {
            index = row * 4 + col
            digit = List.get(model.board, index) ?? 0
            text = if digit == 0 { "." } else { U64.to_str(U8.to_u64(digit)) }
            mark = if (List.get(clues, index) ?? 0) == 0 { "" } else { "*" }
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
