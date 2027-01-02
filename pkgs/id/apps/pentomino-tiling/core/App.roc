import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Panel
import primitives.Cohort

## pentomino-tiling: cover a rectangle with all twelve pentominoes, each
## used once, turned and flipped as you like.
##
## Pure and deterministic: each puzzle's rectangle comes from the match
## seed and the puzzle number, never from a clock, so the same commands
## give the same puzzle on every platform.
##
## - The twelve pieces are named F I L N P T U V W X Y Z. `show <piece>`
##   lists a piece's orientations, numbered from 0, as rows of `#` and `.`
##   separated by slashes.
## - `place <piece> <orientation> <row> <col>` puts the top-left corner of
##   that orientation's box on a cell. Rows and columns count from 0. A
##   piece already in use, a cell off the board or an overlap is refused.
## - `remove <piece>` takes a piece back to the tray; `undo` takes back
##   the piece placed last.
## - `hint` follows one known tiling of the rectangle: it takes back the
##   first placed piece that does not match it, or else places the piece
##   that covers the first empty cell. Hints are counted.
## - The rectangle is tiled when all twelve pieces are placed. Any tiling
##   counts, not only the one hints follow. `next` deals the next puzzle.
## - Arcade pressure: each puzzle has a move budget (48 on puzzle 1,
##   shrinking to 30) counting accepted place/remove/undo/hint moves.
##   Running out before tiling loses the puzzle; `retry` redeals the same
##   puzzle (seed, viewer and tally kept) and `next` skips to a new one.
##   Hints are capped per puzzle (12, then 9, 6, 4, then 3) and their
##   score cost rises by 50 a puzzle, so hint-spam stops working.
## - Views and records show the board, the tray and the tally, never the
##   tiling that hints follow.

Cell : { r : U64, c : U64 }

Placed : { piece : U8, cells : List(U64) }

Model : {
    difficulty : Str,
    seed : U64,
    puzzle : U64,
    rows : U64,
    cols : U64,
    solution : List(U8),
    placed : List(Placed),
    phase : Str,
    solved : U64,
    hints : U64,
    puzzle_hints : U64,
    puzzle_moves : U64,
    spent : U64,
    lost : U64,
    viewer : Str,
    moves : List(Str),
    journal : List(Str),
    steps : U64,
    last_msg : Str,
}

App := {}.{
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

max_journal : U64
max_journal = 40

max_moves : U64
max_moves = 5000

viewers : List(Str)
viewers = ["p1", "spectator"]

## The piece names, in the order the tray lists them.
names : List(U8)
names = Str.to_utf8("FILNPTUVWXYZ")

## Each piece in its first orientation.
piece_rows : U8 -> List(Str)
piece_rows = |p| match p {
    70 => [".##", "##.", ".#."]
    73 => ["#####"]
    76 => ["####", "#..."]
    78 => ["##..", ".###"]
    80 => ["##", "##", "#."]
    84 => ["###", ".#.", ".#."]
    85 => ["#.#", "###"]
    86 => ["#..", "#..", "###"]
    87 => ["#..", "##.", ".##"]
    88 => [".#.", "###", ".#."]
    89 => [".#..", "####"]
    90 => ["##.", ".#.", ".##"]
    _ => []
}

## One tiling of each rectangle; hints follow it, turned by the seed.
boards : List(List(Str))
boards = [
    ["FIIIIILVVV", "FFFLLLLZZV", "YFNNNUUUZV", "YNNWTUXUZZ", "YYWWTXXXPP", "YWWTTTXPPP"],
    ["FIIIIINNVVVL", "FFFXTTTNNNVL", "PFXXXTZZWWVL", "PPUXUTZWWYLL", "PPUUUZZWYYYY"],
    ["FIIIIILLLLNNWZZ", "FFFPPTLXNNNWWZV", "UFUPPTXXXYWWZZV", "UUUPTTTXYYYYVVV"],
]

init : U64 -> Model
init = |seed| new_match(if seed == 0 { 1 } else { seed % 1000000007 }, "p1")

new_match : U64, Str -> Model
new_match = |seed, viewer| {
    blank = {
        difficulty: "normal",
        seed: seed,
        puzzle: 0,
        rows: 0,
        cols: 0,
        solution: [],
        placed: [],
        phase: "tile",
        solved: 0,
        hints: 0,
        puzzle_hints: 0,
        puzzle_moves: 0,
        spent: 0,
        lost: 0,
        viewer: viewer,
        moves: [],
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Pieces --------------------------------------------------------------------

## A shape's cells in reading order inside its box.
canon : List(Cell) -> List(Cell)
canon = |shape_cells| {
    h = List.fold(shape_cells, 0, |acc, x| if x.r + 1 > acc { x.r + 1 } else { acc })
    w = List.fold(shape_cells, 0, |acc, x| if x.c + 1 > acc { x.c + 1 } else { acc })
    flat_map(RocList.indices(h), |r| List.keep_if(List.map(RocList.indices(w), |c| { r: r, c: c }), |x| List.any(shape_cells, |y| y == x)))
}

## A quarter turn clockwise.
turn : List(Cell) -> List(Cell)
turn = |shape_cells| {
    h = List.fold(shape_cells, 0, |acc, x| if x.r + 1 > acc { x.r + 1 } else { acc })
    canon(List.map(shape_cells, |x| { r: x.c, c: h - 1 - x.r }))
}

## A mirror image, left to right.
mirror : List(Cell) -> List(Cell)
mirror = |shape_cells| {
    w = List.fold(shape_cells, 0, |acc, x| if x.c + 1 > acc { x.c + 1 } else { acc })
    canon(List.map(shape_cells, |x| { r: x.r, c: w - 1 - x.c }))
}

base_cells : U8 -> List(Cell)
base_cells = |p| {
    lines = piece_rows(p)
    flat_map(RocList.indices(List.len(lines)), |r| {
        bytes = Str.to_utf8(List.get(lines, r) ?? "")
        List.map(List.keep_if(RocList.indices(List.len(bytes)), |c| (List.get(bytes, c) ?? 46) == 35), |c| { r: r, c: c })
    })
}

## Every distinct orientation of a piece: the four turns, then the four
## turns of its mirror image.
orientations : U8 -> List(List(Cell))
orientations = |p| {
    first = base_cells(p)
    other = mirror(first)
    four = |s| [s, turn(s), turn(turn(s)), turn(turn(turn(s)))]
    List.fold(List.concat(four(first), four(other)), [], |acc, s| if List.any(acc, |t| t == s) { acc } else { List.append(acc, s) })
}

## An orientation drawn as rows of `#` and `.` joined by slashes.
shape_text : List(Cell) -> Str
shape_text = |shape_cells| {
    h = List.fold(shape_cells, 0, |acc, x| if x.r + 1 > acc { x.r + 1 } else { acc })
    w = List.fold(shape_cells, 0, |acc, x| if x.c + 1 > acc { x.c + 1 } else { acc })
    Str.join_with(List.map(RocList.indices(h), |r| RocText.text_of(List.map(RocList.indices(w), |c| if List.any(shape_cells, |x| x == { r: r, c: c }) { 35 } else { 46 }))), "/")
}

is_digits : Str -> Bool
is_digits = |text| {
    bytes = Str.to_utf8(text)
    !(List.is_empty(bytes)) and List.all(bytes, |b| b >= 48 and b <= 57)
}

letter : U8 -> Str
letter = |p| RocText.text_of([p])

## A piece name typed in either case, or 0.
piece_of : Str -> U8
piece_of = |text| {
    bytes = Str.to_utf8(text)
    b = List.first(bytes) ?? 0
    up = if b >= 97 and b <= 122 { b - 32 } else { b }
    if List.len(bytes) == 1 and List.any(names, |n| n == up) { up } else { 0 }
}

# --- Puzzles -------------------------------------------------------------------

## Deal the next puzzle: the rectangle comes from the seed and the puzzle
## number, and the tiling hints follow is turned or flipped by the seed.
deal : Model -> Model
deal = |model| {
    puzzle = model.puzzle + 1
    lines = List.get(boards, (model.seed + puzzle) % List.len(boards)) ?? []
    variant = (Rng.step(model.seed * 2654435761 + puzzle * 40503 + 7) / 1024) % 4
    across = if variant % 2 == 1 { List.map(lines, |l| RocText.text_of(backwards(Str.to_utf8(l)))) } else { lines }
    turned = if variant >= 2 { backwards(across) } else { across }
    height = List.len(turned)
    width = List.len(Str.to_utf8(List.first(turned) ?? ""))
    dealt = log(
        {
            ..model,
            puzzle: puzzle,
            rows: height,
            cols: width,
            solution: flat_map(turned, Str.to_utf8),
            placed: [],
            phase: "tile",
            puzzle_hints: 0,
            puzzle_moves: 0,
        },
        "puzzle ${U64.to_str(puzzle)}: ${U64.to_str(height)} by ${U64.to_str(width)}",
    )
    { ..dealt, last_msg: "DEAL puzzle ${U64.to_str(puzzle)} ${U64.to_str(height)}x${U64.to_str(width)} goal: tile it within ${U64.to_str(budget(puzzle))} moves, at most ${U64.to_str(hint_cap(puzzle))} hints" }
}

## Accepted place/remove/undo/hint moves allowed on a puzzle: 48 at
## first, two fewer a puzzle, never under 30.
budget : U64 -> U64
budget = |puzzle| if puzzle >= 10 { 30 } else { 50 - puzzle * 2 }

## Hints allowed on a puzzle; the first puzzle may be hint-tiled whole,
## later ones may not.
hint_cap : U64 -> U64
hint_cap = |puzzle| if puzzle <= 1 { 12 } else if puzzle == 2 { 9 } else if puzzle == 3 { 6 } else if puzzle == 4 { 4 } else { 3 }

## Score one hint costs on a puzzle.
hint_cost : U64 -> U64
hint_cost = |puzzle| 150 + (if puzzle == 0 { 0 } else { puzzle - 1 }) * 50

# --- Command dispatch --------------------------------------------------------

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    if cmd.command == "reset" {
        if List.is_empty(cmd.args) {
            fresh = new_match(model.seed, model.viewer)
            { ..fresh, last_msg: "RESET match, viewer ${model.viewer} kept; ${fresh.last_msg}" }
        } else {
            fail(model, "usage_reset_takes_no_arguments")
        }
    } else {
        next = match cmd.command {
            "" => model
            "as" => if List.len(cmd.args) == 1 { handle_as(model, RocText.lowercase(arg(cmd.args, 0))) } else { fail(model, "usage_as_p1_or_spectator") }
            "show" => if List.len(cmd.args) == 1 { handle_show(model, arg(cmd.args, 0)) } else { fail(model, "usage_show_piece") }
            "place" => act(model, Str.join_with(List.prepend(cmd.args, "place"), " "))
            "remove" => act(model, Str.join_with(List.prepend(cmd.args, "remove"), " "))
            "undo" => act(model, Str.join_with(List.prepend(cmd.args, "undo"), " "))
            "hint" => act(model, Str.join_with(List.prepend(cmd.args, "hint"), " "))
            "next" => act(model, Str.join_with(List.prepend(cmd.args, "next"), " "))
            "retry" => act(model, Str.join_with(List.prepend(cmd.args, "retry"), " "))
            "new" => if List.len(cmd.args) == 1 { handle_new(model, arg(cmd.args, 0)) } else { fail(model, "usage_new_seed") }
            "help" => if List.is_empty(cmd.args) { { ..model, last_msg: help_text } } else { fail(model, "usage_help_takes_no_arguments") }
            "usage" => if List.is_empty(cmd.args) { { ..model, last_msg: help_text } } else { fail(model, "usage_help_takes_no_arguments") }
            "quit" => if List.is_empty(cmd.args) { { ..model, last_msg: "BYE pentomino-tiling" } } else { fail(model, "usage_quit_takes_no_arguments") }
            _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
        }
        if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
    }
}

help_text : Str
help_text = "COMMANDS: as p1|spectator | show <piece> | place <piece> <orientation> <row> <col> | remove <piece> | undo | hint | next | retry | new <seed> | reset | help | usage | quit. Pieces are F I L N P T U V W X Y Z; rows and columns count from 0; tile within the move budget or the puzzle is lost"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if List.any(viewers, |v| v == who) {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_show : Model, Str -> Model
handle_show = |model, text| {
    p = piece_of(text)
    if p == 0 {
        fail(model, "unknown_piece")
    } else {
        listed = List.map_with_index(orientations(p), |s, i| "${U64.to_str(i)} ${shape_text(s)}")
        { ..model, last_msg: "SHOW ${letter(p)}: ${Str.join_with(listed, "; ")}" }
    }
}

handle_new : Model, Str -> Model
handle_new = |model, seed_text| {
    seed = RocText.digits_u64_or(seed_text, 12, 0)
    if seed == 0 or seed % 1000000007 == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else {
        fresh = new_match(seed % 1000000007, model.viewer)
        { ..fresh, last_msg: "NEW match ${fresh.last_msg}" }
    }
}

fail : Model, Str -> Model
fail = |model, why| { ..model, last_msg: "ERROR: ${why}" }

## One move by the solver, written the way it is kept in the move list. An
## accepted move is appended to the list, so a snapshot can replay it.
act : Model, Str -> Model
act = |model, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    if model.viewer != "p1" {
        fail(model, "only_p1_tiles")
    } else if List.len(model.moves) >= max_moves {
        fail(model, "match_too_long")
    } else {
        moved = match arg(words, 0) {
            "place" => if List.len(words) == 5 { do_place(model, arg(words, 1), arg(words, 2), arg(words, 3), arg(words, 4)) } else { fail(model, "usage_place_piece_orientation_row_col") }
            "remove" => if List.len(words) == 2 { do_remove(model, arg(words, 1)) } else { fail(model, "usage_remove_piece") }
            "undo" => if List.len(words) == 1 { do_undo(model) } else { fail(model, "usage_undo_takes_no_arguments") }
            "hint" => if List.len(words) == 1 { do_hint(model) } else { fail(model, "usage_hint_takes_no_arguments") }
            "next" => if List.len(words) == 1 { do_next(model) } else { fail(model, "usage_next_takes_no_arguments") }
            "retry" => if List.len(words) == 1 { do_retry(model) } else { fail(model, "usage_retry_takes_no_arguments") }
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else {
            counted = if List.contains(["place", "remove", "undo", "hint"], arg(words, 0)) {
                used = moved.puzzle_moves + 1
                left = if budget(moved.puzzle) > used { budget(moved.puzzle) - used } else { 0 }
                if moved.phase == "tile" and left == 0 {
                    lost = log({ ..moved, puzzle_moves: used, phase: "lost", lost: moved.lost + 1 }, "puzzle ${U64.to_str(moved.puzzle)} lost: move budget spent")
                    { ..lost, last_msg: "${moved.last_msg} LOST puzzle ${U64.to_str(moved.puzzle)}: ${U64.to_str(budget(moved.puzzle))}-move budget spent with ${U64.to_str(List.len(covered(moved)))} of 60 cells covered; say retry to redeal it or next to skip it" }
                } else if moved.phase == "tile" and left <= 6 {
                    { ..moved, puzzle_moves: used, last_msg: "${moved.last_msg} (${U64.to_str(left)} moves left)" }
                } else {
                    { ..moved, puzzle_moves: used }
                }
            } else {
                moved
            }
            { ..counted, moves: List.append(model.moves, Str.join_with(words, " ")) }
        }
    }
}

## Why a tiling move is refused right now, or "" while tiling.
phase_block : Model -> Str
phase_block = |model| if model.phase == "done" { "tiled_say_next" } else if model.phase == "lost" { "lost_say_retry_or_next" } else { "" }

covered : Model -> List(U64)
covered = |model| flat_map(model.placed, |pl| pl.cells)

in_use : Model, U8 -> Bool
in_use = |model, p| List.any(model.placed, |pl| pl.piece == p)

## Put a piece on a set of cells and see whether the board is full.
put : Model, U8, List(U64), Str -> Model
put = |model, p, spots, said| {
    grown = { ..model, placed: List.append(model.placed, { piece: p, cells: spots }) }
    if List.len(grown.placed) == List.len(names) {
        done = log({ ..grown, phase: "done", solved: grown.solved + 1 }, "puzzle ${U64.to_str(grown.puzzle)} tiled")
        { ..done, last_msg: "${said} TILED puzzle ${U64.to_str(grown.puzzle)} in ${U64.to_str(grown.puzzle_moves + 1)} of ${U64.to_str(budget(grown.puzzle))} moves score=${U64.to_str(score(done))} grade=${grade(done)} say next" }
    } else {
        { ..grown, last_msg: said }
    }
}

do_place : Model, Str, Str, Str, Str -> Model
do_place = |model, piece_text, orient_text, row_text, col_text| {
    p = piece_of(piece_text)
    shapes = orientations(p)
    o = RocText.digits_u64_or(orient_text, 12, 99)
    row = RocText.digits_u64_or(row_text, 12, 9999)
    col = RocText.digits_u64_or(col_text, 12, 9999)
    chosen = List.get(shapes, o) ?? []
    fits = List.all(chosen, |x| x.r + row < model.rows and x.c + col < model.cols)
    spots = List.map(chosen, |x| (x.r + row) * model.cols + x.c + col)
    taken = covered(model)
    if !(is_digits(orient_text) and is_digits(row_text) and is_digits(col_text)) {
        fail(model, "invalid_number_orientation_row_col_must_be_digits")
    } else if phase_block(model) != "" {
        fail(model, phase_block(model))
    } else if p == 0 {
        fail(model, "unknown_piece")
    } else if in_use(model, p) {
        fail(model, "piece_in_use")
    } else if o >= List.len(shapes) {
        fail(model, "bad_orientation")
    } else if !(fits) {
        fail(model, "off_board")
    } else if List.any(spots, |i| List.contains(taken, i)) {
        fail(model, "overlap")
    } else {
        put(model, p, spots, "PLACE ${letter(p)} ${U64.to_str(o)} at row ${U64.to_str(row)} col ${U64.to_str(col)}")
    }
}

take_back : Model, U8, Str -> Model
take_back = |model, p, said| { ..model, placed: List.keep_if(model.placed, |pl| pl.piece != p), last_msg: said }

do_remove : Model, Str -> Model
do_remove = |model, piece_text| {
    p = piece_of(piece_text)
    if phase_block(model) != "" {
        fail(model, phase_block(model))
    } else if p == 0 {
        fail(model, "unknown_piece")
    } else if !(in_use(model, p)) {
        fail(model, "not_placed")
    } else {
        take_back(model, p, "REMOVE ${letter(p)}")
    }
}

do_undo : Model -> Model
do_undo = |model| {
    when_last = List.last(model.placed)
    if phase_block(model) != "" {
        fail(model, phase_block(model))
    } else {
        match when_last {
            Ok(pl) => take_back(model, pl.piece, "UNDO ${letter(pl.piece)}")
            Err(_) => fail(model, "nothing_to_undo")
        }
    }
}

## The solution letter of a cell.
wanted_at : Model, U64 -> U8
wanted_at = |model, i| List.get(model.solution, i) ?? 0

do_hint : Model -> Model
do_hint = |model| {
    wrong = List.keep_if(model.placed, |pl| List.any(pl.cells, |i| wanted_at(model, i) != pl.piece))
    taken = covered(model)
    empty = List.keep_if(RocList.indices(model.rows * model.cols), |i| !(List.contains(taken, i)))
    if phase_block(model) != "" {
        fail(model, phase_block(model))
    } else if model.puzzle_hints >= hint_cap(model.puzzle) {
        fail(model, "hint_limit_${U64.to_str(hint_cap(model.puzzle))}_reached_place_by_hand_or_retry")
    } else {
        cost = hint_cost(model.puzzle)
        charged = { ..model, hints: model.hints + 1, puzzle_hints: model.puzzle_hints + 1, spent: model.spent + cost }
        match List.first(wrong) {
            Ok(pl) => {
                back = take_back(charged, pl.piece, "HINT remove ${letter(pl.piece)} (-${U64.to_str(cost)}, ${U64.to_str(hint_cap(model.puzzle) - charged.puzzle_hints)} hints left)")
                log(back, "hint: remove ${letter(pl.piece)}")
            }
            Err(_) => {
                p = wanted_at(model, List.first(empty) ?? 0)
                spots = List.keep_if(RocList.indices(model.rows * model.cols), |i| wanted_at(model, i) == p)
                hinted = log(charged, "hint: place ${letter(p)}")
                put(hinted, p, spots, "HINT place ${letter(p)} (-${U64.to_str(cost)}, ${U64.to_str(hint_cap(model.puzzle) - charged.puzzle_hints)} hints left)")
            }
        }
    }
}

do_next : Model -> Model
do_next = |model| if model.phase == "tile" { fail(model, "puzzle_in_progress_finish_lose_or_retry_it_first") } else { deal(model) }

## Redeal the same puzzle with a fresh board and move budget. Seed,
## viewer, tally, hints already spent and their score cost are kept, so
## retrying cannot launder a hint-bought grade.
do_retry : Model -> Model
do_retry = |model| {
    if model.phase == "done" {
        fail(model, "tiled_say_next")
    } else {
        fresh = log({ ..model, placed: [], phase: "tile", puzzle_moves: 0 }, "puzzle ${U64.to_str(model.puzzle)} retried")
        { ..fresh, last_msg: "RETRY puzzle ${U64.to_str(model.puzzle)} ${U64.to_str(model.rows)}x${U64.to_str(model.cols)}: board cleared, ${U64.to_str(budget(model.puzzle))} moves, ${U64.to_str(hint_cap(model.puzzle) - model.puzzle_hints)} hints left" }
    }
}

## Live arcade score, kept across puzzles: 500 a tiled puzzle, 10 a
## covered cell and 50 a placed piece on the current board, minus every
## hint's cost (150 on puzzle 1, 50 more a puzzle after that).
score : Model -> U64
score = |model| {
    gain = model.solved * 500 + if model.phase == "done" { 0 } else { List.len(covered(model)) * 10 + List.len(model.placed) * 50 }
    if gain > model.spent { gain - model.spent } else { 0 }
}

## Grade for the current puzzle, by hints taken on it (retry keeps them).
grade : Model -> Str
grade = |model| if model.puzzle_hints == 0 { "S" } else if model.puzzle_hints <= 2 { "A" } else if model.puzzle_hints <= 5 { "B" } else { "C" }

# --- Projection ----------------------------------------------------------------

## The piece on a cell, or a dot.
owner : Model, U64 -> Str
owner = |model, i| {
    found = List.keep_if(model.placed, |pl| List.contains(pl.cells, i))
    match List.first(found) {
        Ok(pl) => letter(pl.piece)
        Err(_) => "."
    }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = Str.join_with(List.map(RocList.indices(model.cols), |c| RocText.pad_left(U64.to_str(c), 2)), " ")
    lines = List.map(RocList.indices(model.rows), |r| "${RocText.pad_left(U64.to_str(r), 2)}  ${Str.join_with(List.map(RocList.indices(model.cols), |c| RocText.pad_left(owner(model, r * model.cols + c), 2)), " ")}")
    List.prepend(lines, "   ${header}")
}

tray : Model -> Str
tray = |model| {
    left = List.keep_if(names, |p| !(in_use(model, p)))
    if List.is_empty(left) { "empty" } else { Str.join_with(List.map(left, letter), " ") }
}

tally : Model -> Str
tally = |model| "tiled ${U64.to_str(model.solved)}, lost ${U64.to_str(model.lost)}, hints ${U64.to_str(model.hints)}"

## The lines anyone may see: the board, the tray and the tally.
projection : Model -> List(Str)
projection = |model| {
    cover = "${U64.to_str(List.len(covered(model)))} of ${U64.to_str(model.rows * model.cols)} cells covered"
    state = if model.phase == "done" { "tiled; say next for another puzzle" } else if model.phase == "lost" { "lost, budget spent; say retry to redeal it or next to skip it" } else { cover }
    goal = "goal: tile the ${U64.to_str(model.rows)}x${U64.to_str(model.cols)} rectangle within ${U64.to_str(budget(model.puzzle))} moves; moves ${U64.to_str(model.puzzle_moves)}/${U64.to_str(budget(model.puzzle))}, hints ${U64.to_str(model.puzzle_hints)}/${U64.to_str(hint_cap(model.puzzle))} at ${U64.to_str(hint_cost(model.puzzle))} score each"
    List.concat(["puzzle ${U64.to_str(model.puzzle)}: ${state}", goal, "tray: ${tray(model)}", "tally: ${tally(model)} score=${U64.to_str(score(model))}", "Buttons: [hint] [undo] [next] [retry] [reset] [help]"], grid_lines(model))
}

status_line : Model -> Str
status_line = |model| "PENTOMINO viewer=${model.viewer} puzzle=${U64.to_str(model.puzzle)} board=${U64.to_str(model.rows)}x${U64.to_str(model.cols)} phase=${model.phase} tiled=${U64.to_str(model.solved)} lost=${U64.to_str(model.lost)} hints=${U64.to_str(model.hints)} moves=${U64.to_str(model.puzzle_moves)}/${U64.to_str(budget(model.puzzle))} score=${U64.to_str(score(model))}"

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    root = Ui.document([
        Ui.page("Pentomino Tiling", [
            Ui.heading(1, "Pentomino Tiling as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Board", [Ui.list("unordered", List.map(projection(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("pentomino-tiling", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Pentomino Tiling", root, [
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("next", "next", "Next puzzle"),
        Ui.action("retry", "retry", "Retry puzzle"),
        Ui.action("new", "new 1", "New match"),
        Ui.action("reset", "reset", "Reset match"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## Records carry the board, the tray, the tally and the journal, never the
## tiling that hints follow.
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
id_raw_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("pentomino-tiling") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "puzzle", value: num(model.puzzle) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "rows", value: num(model.rows) },
    { key: "cols", value: num(model.cols) },
    { key: "board", value: RocJson.Array(List.map(RocList.indices(model.rows), |r| RocJson.String(Str.join_with(List.map(RocList.indices(model.cols), |c| owner(model, r * model.cols + c)), "")))) },
    { key: "tray", value: RocJson.String(tray(model)) },
    { key: "covered", value: num(List.len(covered(model))) },
    { key: "solved", value: num(model.solved) },
    { key: "hints", value: num(model.hints) },
    { key: "puzzle_hints", value: num(model.puzzle_hints) },
    { key: "hint_cap", value: num(hint_cap(model.puzzle)) },
    { key: "puzzle_moves", value: num(model.puzzle_moves) },
    { key: "budget", value: num(budget(model.puzzle)) },
    { key: "lost", value: num(model.lost) },
    { key: "score", value: num(score(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("pentomino-tiling") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if model.phase == "done" { "tiled" } else if model.phase == "lost" { "lost" } else { "in_progress" }) },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed and the accepted moves; restore replays them, so
## every puzzle is the one the seed dealt. A move list that does not replay
## is refused.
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
    { key: "v", value: RocJson.String("PENTOMINO-1") },
    { key: "seed", value: num(model.seed) },
    { key: "moves", value: RocJson.from_strings(model.moves) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

replay : Model, Str -> Model
replay = |model, line| if Str.starts_with(model.last_msg, "ERROR") { model } else { act(model, line) }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "PENTOMINO-1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            moves = RocJson.get_strings_or(obj, "moves", [])
            steps = RocJson.get_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or List.len(moves) > max_moves or !(List.any(viewers, |v| v == viewer)) {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, "p1"), replay)
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) {
                    init(0)
                } else {
                    { ..played, viewer: viewer, steps: steps, last_msg: RocJson.get_string_or(obj, "last_msg", "") }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

flat_map : List(a), (a -> List(b)) -> List(b)
flat_map = |list, f| List.fold(list, [], |acc, x| List.concat(acc, f(x)))

backwards : List(a) -> List(a)
backwards = |list| List.fold(list, [], |acc, x| List.prepend(acc, x))
arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

has_text : Str, Str -> Bool
has_text = |hay, needle| List.len(Str.split_on(hay, needle)) > 1

## The twelve hints that tile a fresh puzzle.
all_hints : List(Str)
all_hints = List.repeat("hint", 12)

## A place command that puts piece `p` where the hint tiling has it.
place_line : Model, U8 -> Str
place_line = |model, p| {
    spots = List.keep_if(RocList.indices(model.rows * model.cols), |i| wanted_at(model, i) == p)
    top = List.fold(spots, 9999, |acc, i| if i / model.cols < acc { i / model.cols } else { acc })
    left = List.fold(spots, 9999, |acc, i| if i % model.cols < acc { i % model.cols } else { acc })
    shape = canon(List.map(spots, |i| { r: i / model.cols - top, c: i % model.cols - left }))
    o = List.fold(List.map_with_index(orientations(p), |s, k| { s: s, k: k }), 99, |acc, x| if acc == 99 and x.s == shape { x.k } else { acc })
    "place ${letter(p)} ${U64.to_str(o)} ${U64.to_str(top)} ${U64.to_str(left)}"
}

## Every board is a full tiling with each piece on five connected cells in
## a shape the piece can take.
good_board : List(Str) -> Bool
good_board = |lines| {
    m = init(1)
    w = List.len(Str.to_utf8(List.first(lines) ?? ""))
    b = { ..m, rows: List.len(lines), cols: w, solution: flat_map(lines, Str.to_utf8) }
    List.len(b.solution) == 60 and List.all(names, |p| {
        line = place_line(b, p)
        !(has_text(line, " 99 ")) and List.len(List.keep_if(b.solution, |x| x == p)) == 5
    })
}

# Pieces: twelve shapes of five cells and their distinct orientations.
expect List.all(names, |p| List.len(base_cells(p)) == 5)
expect List.map(names, |p| List.len(orientations(p))) == [8, 2, 8, 8, 8, 4, 4, 4, 4, 1, 8, 4]
expect List.all(names, |p| List.all(orientations(p), |s| List.len(s) == 5 and canon(s) == s))
expect turn(turn(turn(turn(base_cells(70))))) == base_cells(70) and mirror(mirror(base_cells(89))) == base_cells(89)
expect shape_text(base_cells(85)) == "#.#/###" and piece_of("f") == 70 and piece_of("Z") == 90 and piece_of("Q") == 0 and piece_of("FF") == 0

# Boards: each stored tiling is sound.
expect List.all(boards, good_board)

# Deals: the same seed deals the same puzzle, and seeds reach every size.
expect {
    m = init(42)
    m.puzzle == 1 and m.phase == "tile" and init(42).solution == m.solution and Str.starts_with(m.last_msg, "DEAL puzzle 1")
    and m.rows * m.cols == 60 and m.placed == []
    and List.len(List.keep_if(RocList.indices(30), |s| init(s + 1).rows == 6)) > 0
    and List.len(List.keep_if(RocList.indices(30), |s| init(s + 1).rows == 5)) > 0
    and List.len(List.keep_if(RocList.indices(30), |s| init(s + 1).rows == 4)) > 0
    and List.all(RocList.indices(20), |s| good_board(List.map(RocList.indices(init(s + 1).rows), |r| RocText.text_of(List.sublist(init(s + 1).solution, { start: r * init(s + 1).cols, len: init(s + 1).cols })))))
}

# Placing, removing and undoing.
expect {
    m = init(5)
    a = run(m, ["place I 0 0 0"])
    b = run(a, ["place l 1 1 0"])
    c = run(b, ["remove I"])
    d = run(c, ["undo"])
    List.len(a.placed) == 1 and a.last_msg == "PLACE I 0 at row 0 col 0" and List.len(covered(a)) == 5
    and List.len(b.placed) == 2 and has_text(stdio_view(b), "tray: F N P T U V W X Y Z")
    and c.placed == List.drop_first(b.placed, 1) and c.last_msg == "REMOVE I"
    and d.placed == [] and d.last_msg == "UNDO L" and List.len(d.moves) == 4
}

# Refusals leave the puzzle as it was.
expect {
    m = init(5)
    p = run(m, ["place I 0 0 0"])
    run(m, ["place Q 0 0 0"]).last_msg == "ERROR: unknown_piece"
    and run(p, ["place I 1 1 0"]).last_msg == "ERROR: piece_in_use"
    and run(m, ["place X 1 0 0"]).last_msg == "ERROR: bad_orientation"
    and run(m, ["place I 0 0 99"]).last_msg == "ERROR: off_board"
    and run(m, ["place I 1 9 0"]).last_msg == "ERROR: off_board"
    and run(p, ["place L 0 0 2"]).last_msg == "ERROR: overlap"
    and run(m, ["remove I"]).last_msg == "ERROR: not_placed"
    and run(m, ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and Str.starts_with(run(m, ["next"]).last_msg, "ERROR: puzzle_in_progress")
    and run(m, ["as spectator", "place I 0 0 0"]).last_msg == "ERROR: only_p1_tiles"
    and run(m, ["as bob"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and run(m, ["frob"]).last_msg == "ERROR: unknown_command frob"
    and run(m, ["show Q"]).last_msg == "ERROR: unknown_piece"
    and run(m, ["place Q 0 0 0", "undo", "next"]).moves == []
}

# Show lists every orientation and changes nothing else.
expect {
    m = init(5)
    s = run(m, ["as spectator", "show x"])
    s.last_msg == "SHOW X: 0 .#./###/.#." and s.placed == [] and s.moves == []
    and has_text(run(m, ["show I"]).last_msg, "0 #####; 1 #/#/#/#/#")
}

# Hints alone tile the board, and next deals another puzzle.
expect {
    m = init(7)
    t = run(m, all_hints)
    nxt = run(t, ["next"])
    t.phase == "done" and t.solved == 1 and t.hints == 12 and has_text(t.last_msg, "TILED puzzle 1")
    and run(t, ["place I 0 0 0"]).last_msg == "ERROR: tiled_say_next"
    and run(t, ["hint"]).last_msg == "ERROR: tiled_say_next"
    and run(t, ["undo"]).last_msg == "ERROR: tiled_say_next"
    and nxt.puzzle == 2 and nxt.phase == "tile" and nxt.placed == [] and nxt.solved == 1
}

# A wrong piece is taken back by a hint.
expect {
    m = init(9)
    first = wanted_at(m, 0)
    other = List.first(List.keep_if(names, |p| p != first and !(Str.starts_with(run(m, ["place ${letter(p)} 0 0 0"]).last_msg, "ERROR")))) ?? 73
    wrong = run(m, ["place ${letter(other)} 0 0 0"])
    h = run(wrong, ["hint"])
    h.placed == [] and Str.starts_with(h.last_msg, "HINT remove ${letter(other)} (-150") and h.hints == 1 and h.puzzle_hints == 1 and h.spent == 150
}

# Placing every piece by hand tiles the board, in any order.
expect {
    m = init(11)
    by_hand = run(m, List.map(backwards(names), |p| place_line(m, p)))
    by_hand.phase == "done" and by_hand.hints == 0 and List.len(by_hand.placed) == 12
}

# Any tiling counts, not only the one hints follow.
expect {
    m = init(11)
    other = { ..m, solution: List.repeat(0, List.len(m.solution)) }
    run(other, List.map(names, |p| place_line(m, p))).phase == "done"
}

# Records and views show the board, never the hint tiling.
expect {
    m = run(init(13), ["hint", "hint"])
    r = records(m)
    has_text(r, "\"app_id\":\"pentomino-tiling\"") and has_text(r, "\"board\"") and has_text(r, "\"covered\"")
    and !(has_text(r, "solution")) and !(has_text(r, RocText.text_of(List.sublist(m.solution, { start: 0, len: m.cols }))))
    and has_text(view(m), "Pentomino Tiling") and has_text(stdio_view(m), "PENTOMINO viewer=p1 puzzle=1")
    and has_text(stdio_view(m), "10 of 60 cells covered")
}

# Snapshots restore at every step and the restored puzzle finishes.
expect {
    m = init(23)
    lines = ["place I 0 0 0", "hint", "remove I", "show F", "place Q 0 0 0", "as spectator", "as p1", "hint", "undo", "hint", "hint"]
    walked = List.fold(lines, { model: m, ok: Bool.True }, |acc, line| {
        nxt = run(acc.model, [line])
        { model: nxt, ok: acc.ok and restore(snapshot(nxt)) == nxt }
    })
    back = restore(snapshot(walked.model))
    done = run(back, List.map(List.keep_if(names, |p| !(in_use(back, p))), |p| place_line(back, p)))
    walked.ok and back.seed == 23 and done.phase == "done" and run(done, ["next"]).puzzle == 2
}

# A bad snapshot gives a fresh match.
expect restore("junk") == init(0) and restore("junk").seed == 1
expect restore("{\"v\":\"PENTOMINO-1\",\"seed\":5,\"moves\":[\"undo\"],\"viewer\":\"p1\"}") == init(0)
expect restore("{\"v\":\"PENTOMINO-1\",\"seed\":5,\"moves\":[],\"viewer\":\"bob\"}") == init(0)

# Commands: help, quit, new.
expect {
    m = init(3)
    has_text(run(m, ["help"]).last_msg, "COMMANDS") and run(m, ["quit"]).last_msg == "BYE pentomino-tiling"
    and run(m, ["new 77"]).seed == 77 and Str.starts_with(run(m, ["new 77"]).last_msg, "NEW match DEAL")
    and run(m, ["", "help"]).steps == 1
    and run(m, ["usage"]).last_msg == run(m, ["help"]).last_msg
    and Str.contains(run(m, ["help"]).last_msg, "reset")
    and update(run(m, ["hint"]), 1, "reset") == { ..m, last_msg: "RESET match, viewer p1 kept; ${m.last_msg}" }
    and run(m, ["as spectator", "reset"]).viewer == "spectator"
    and run(m, ["as spectator", "reset"]).seed == m.seed
    and Str.starts_with(run(m, ["bogus"]).last_msg, "ERROR:")
    and Str.contains(view(m), "\"reset\"")
}

# Arcade layer: live score and button row (undo/next already existed).
expect {
    m = init(13)
    h = run(m, ["hint"])
    score(m) == 0
    and score(h) == 0
    and List.any(projection(m), |l| l == "Buttons: [hint] [undo] [next] [retry] [reset] [help]")
    and has_text(status_line(h), "score=")
    and has_text(stdio_view(m), "goal: tile")
    and has_text(stdio_view(m), "moves 0/48")
}

# Win to completion by hand: budget, grade and score all report, and the
# score survives into the next puzzle.
expect {
    m = init(11)
    won = run(m, List.map(names, |p| place_line(m, p)))
    nxt = run(won, ["next"])
    won.phase == "done" and won.puzzle_moves == 12 and has_text(won.last_msg, "in 12 of 48 moves")
    and has_text(won.last_msg, "grade=S") and score(won) == 500
    and nxt.puzzle == 2 and nxt.puzzle_moves == 0 and nxt.puzzle_hints == 0 and score(nxt) == 500
    and budget(nxt.puzzle) == 46 and hint_cap(nxt.puzzle) == 9 and hint_cost(nxt.puzzle) == 200
}

# Lose to completion: spending the whole budget untiled loses the puzzle,
# tiling moves are refused with a notice, retry redeals the same puzzle
# keeping seed/viewer/tally, and the retry can be won and advanced.
expect {
    m = init(5)
    churn = flat_map(RocList.indices(24), |_| ["place I 0 0 0", "remove I"])
    lost = run(m, churn)
    warned = run(m, List.take_first(churn, 45))
    refused = run(lost, ["place I 0 0 0"])
    retried = run(lost, ["retry"])
    won = run(retried, List.map(names, |p| place_line(retried, p)))
    has_text(warned.last_msg, "moves left")
    and lost.phase == "lost" and lost.lost == 1 and lost.puzzle_moves == 48
    and has_text(lost.last_msg, "LOST puzzle 1")
    and refused.last_msg == "ERROR: lost_say_retry_or_next" and refused.placed == lost.placed
    and run(lost, ["hint"]).last_msg == "ERROR: lost_say_retry_or_next"
    and retried.phase == "tile" and retried.puzzle == 1 and retried.placed == []
    and retried.puzzle_moves == 0 and retried.seed == m.seed and retried.viewer == "p1"
    and retried.lost == 1 and Str.starts_with(retried.last_msg, "RETRY puzzle 1")
    and won.phase == "done" and run(won, ["next"]).puzzle == 2
    and run(lost, ["next"]).puzzle == 2
    and restore(snapshot(lost)) == lost and restore(snapshot(retried)) == retried
}

# Escalation: budgets and hint caps shrink, hint cost rises, all floored.
expect budget(1) == 48 and budget(2) == 46 and budget(9) == 32 and budget(10) == 30 and budget(40) == 30
expect hint_cap(1) == 12 and hint_cap(2) == 9 and hint_cap(3) == 6 and hint_cap(4) == 4 and hint_cap(5) == 3 and hint_cap(40) == 3
expect hint_cost(1) == 150 and hint_cost(2) == 200 and hint_cost(5) == 350

# The hint cap bites on later puzzles and says so; retry does not refund
# hints already spent on the puzzle.
expect {
    capped = { ..init(7), puzzle: 5, puzzle_hints: 3, hints: 3, spent: 1050 }
    h = run(capped, ["hint"])
    r = run(capped, ["retry"])
    Str.starts_with(h.last_msg, "ERROR: hint_limit_3_reached") and h.placed == [] and h.hints == 3
    and r.puzzle_hints == 3 and r.spent == 1050 and has_text(r.last_msg, "0 hints left")
}

# Every button label is an exact command, in any case, from any surface.
expect {
    m = init(13)
    !(Str.starts_with(run(m, ["hint"]).last_msg, "ERROR"))
    and run(m, ["HINT"]).placed == run(m, ["hint"]).placed
    and run(m, ["hint", "Undo"]).placed == []
    and Str.starts_with(run(m, ["NEXT"]).last_msg, "ERROR: puzzle_in_progress")
    and Str.starts_with(run(m, ["Retry"]).last_msg, "RETRY puzzle 1")
    and Str.starts_with(run(m, ["RESET"]).last_msg, "RESET match")
    and has_text(run(m, ["Help"]).last_msg, "COMMANDS")
    and run(m, ["as SPECTATOR"]).viewer == "spectator"
    and run(m, ["as spectator", "as P1"]).viewer == "p1"
    and !(Str.starts_with(run(m, ["PLACE i 0 0 0"]).last_msg, "ERROR"))
}

# Invalid input is refused with a notice and changes nothing.
expect {
    m = init(5)
    Str.starts_with(run(m, ["place I 0 0"]).last_msg, "ERROR: usage_place")
    and Str.starts_with(run(m, ["place I 0 0 0 extra"]).last_msg, "ERROR: usage_place")
    and Str.starts_with(run(m, ["place I x 0 0"]).last_msg, "ERROR: invalid_number")
    and Str.starts_with(run(m, ["place I 0 -1 0"]).last_msg, "ERROR: invalid_number")
    and Str.starts_with(run(m, ["remove"]).last_msg, "ERROR: usage_remove")
    and Str.starts_with(run(m, ["remove I J"]).last_msg, "ERROR: usage_remove")
    and Str.starts_with(run(m, ["hint now"]).last_msg, "ERROR: usage_hint")
    and Str.starts_with(run(m, ["undo I"]).last_msg, "ERROR: usage_undo")
    and Str.starts_with(run(m, ["next please"]).last_msg, "ERROR: usage_next")
    and Str.starts_with(run(m, ["retry now"]).last_msg, "ERROR: usage_retry")
    and Str.starts_with(run(m, ["show"]).last_msg, "ERROR: usage_show")
    and Str.starts_with(run(m, ["as"]).last_msg, "ERROR: usage_as")
    and Str.starts_with(run(m, ["new"]).last_msg, "ERROR: usage_new")
    and Str.starts_with(run(m, ["new abc"]).last_msg, "ERROR: invalid_seed")
    and Str.starts_with(run(m, ["new 1000000007"]).last_msg, "ERROR: invalid_seed")
    and Str.starts_with(run(m, ["reset now"]).last_msg, "ERROR: usage_reset")
    and Str.starts_with(run(m, ["help me"]).last_msg, "ERROR: usage_help")
    and Str.starts_with(run(m, ["quit now"]).last_msg, "ERROR: usage_quit")
    and run(m, ["place I x 0 0", "hint now", "bogus"]).moves == []
    and run(m, ["place I x 0 0"]).placed == []
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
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
