import lib.Ui
import lib.Line
import lib.RocJson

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
## - Views and records show the board, the tray and the tally, never the
##   tiling that hints follow.

Cell : { r : U64, c : U64 }

Placed : { piece : U8, cells : List(U64) }

Model : {
    seed : U64,
    puzzle : U64,
    rows : U64,
    cols : U64,
    solution : List(U8),
    placed : List(Placed),
    phase : Str,
    solved : U64,
    hints : U64,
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
        seed: seed,
        puzzle: 0,
        rows: 0,
        cols: 0,
        solution: [],
        placed: [],
        phase: "tile",
        solved: 0,
        hints: 0,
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
    flat_map(seq(h), |r| List.keep_if(List.map(seq(w), |c| { r: r, c: c }), |x| List.any(shape_cells, |y| y == x)))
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
    flat_map(seq(List.len(lines)), |r| {
        bytes = Str.to_utf8(List.get(lines, r) ?? "")
        List.map(List.keep_if(seq(List.len(bytes)), |c| (List.get(bytes, c) ?? 46) == 35), |c| { r: r, c: c })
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
    Str.join_with(List.map(seq(h), |r| bytes_to_str(List.map(seq(w), |c| if List.any(shape_cells, |x| x == { r: r, c: c }) { 35 } else { 46 }))), "/")
}

letter : U8 -> Str
letter = |p| bytes_to_str([p])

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
    variant = (xorshift(model.seed * 2654435761 + puzzle * 40503 + 7) / 1024) % 4
    across = if variant % 2 == 1 { List.map(lines, |l| bytes_to_str(backwards(Str.to_utf8(l)))) } else { lines }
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
        },
        "puzzle ${U64.to_str(puzzle)}: ${U64.to_str(height)} by ${U64.to_str(width)}",
    )
    { ..dealt, last_msg: "DEAL puzzle ${U64.to_str(puzzle)} ${U64.to_str(height)}x${U64.to_str(width)}" }
}

# --- Command dispatch --------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, arg(cmd.args, 0))
        "show" => handle_show(model, arg(cmd.args, 0))
        "place" => act(model, Str.join_with(List.prepend(cmd.args, "place"), " "))
        "remove" => act(model, Str.join_with(List.prepend(cmd.args, "remove"), " "))
        "undo" => act(model, Str.join_with(List.prepend(cmd.args, "undo"), " "))
        "hint" => act(model, Str.join_with(List.prepend(cmd.args, "hint"), " "))
        "next" => act(model, Str.join_with(List.prepend(cmd.args, "next"), " "))
        "new" => handle_new(model, arg(cmd.args, 0))
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE pentomino-tiling" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1|spectator | show <piece> | place <piece> <orientation> <row> <col> | remove <piece> | undo | hint | next | new <seed> | quit. Pieces are F I L N P T U V W X Y Z; rows and columns count from 0"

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
    seed = parse_u64_or(seed_text, 0)
    if seed == 0 {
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
            "place" => do_place(model, arg(words, 1), arg(words, 2), arg(words, 3), arg(words, 4))
            "remove" => do_remove(model, arg(words, 1))
            "undo" => do_undo(model)
            "hint" => do_hint(model)
            "next" => do_next(model)
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else {
            { ..moved, moves: List.append(model.moves, Str.join_with(words, " ")) }
        }
    }
}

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
        { ..done, last_msg: "${said} TILED puzzle ${U64.to_str(grown.puzzle)}" }
    } else {
        { ..grown, last_msg: said }
    }
}

do_place : Model, Str, Str, Str, Str -> Model
do_place = |model, piece_text, orient_text, row_text, col_text| {
    p = piece_of(piece_text)
    shapes = orientations(p)
    o = parse_u64_or(orient_text, 99)
    row = parse_u64_or(row_text, 9999)
    col = parse_u64_or(col_text, 9999)
    chosen = List.get(shapes, o) ?? []
    fits = List.all(chosen, |x| x.r + row < model.rows and x.c + col < model.cols)
    spots = List.map(chosen, |x| (x.r + row) * model.cols + x.c + col)
    taken = covered(model)
    if model.phase != "tile" {
        fail(model, "tiled_say_next")
    } else if p == 0 {
        fail(model, "unknown_piece")
    } else if in_use(model, p) {
        fail(model, "piece_in_use")
    } else if o >= List.len(shapes) {
        fail(model, "bad_orientation")
    } else if !(fits) {
        fail(model, "off_board")
    } else if List.any(spots, |i| holds(taken, i)) {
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
    if model.phase != "tile" {
        fail(model, "tiled_say_next")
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
    if model.phase != "tile" {
        fail(model, "tiled_say_next")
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
    empty = List.keep_if(seq(model.rows * model.cols), |i| !(holds(taken, i)))
    if model.phase != "tile" {
        fail(model, "tiled_say_next")
    } else {
        match List.first(wrong) {
            Ok(pl) => {
                back = take_back(model, pl.piece, "HINT remove ${letter(pl.piece)}")
                log({ ..back, hints: model.hints + 1 }, "hint: remove ${letter(pl.piece)}")
            }
            Err(_) => {
                p = wanted_at(model, List.first(empty) ?? 0)
                spots = List.keep_if(seq(model.rows * model.cols), |i| wanted_at(model, i) == p)
                hinted = log({ ..model, hints: model.hints + 1 }, "hint: place ${letter(p)}")
                put(hinted, p, spots, "HINT place ${letter(p)}")
            }
        }
    }
}

do_next : Model -> Model
do_next = |model| if model.phase == "tile" { fail(model, "puzzle_in_progress") } else { deal(model) }

# --- Projection ----------------------------------------------------------------

pad : Str, U64 -> Str
pad = |text, width| {
    n = List.len(Str.to_utf8(text))
    if n >= width { text } else { "${spaces(width - n)}${text}" }
}

## The piece on a cell, or a dot.
owner : Model, U64 -> Str
owner = |model, i| {
    found = List.keep_if(model.placed, |pl| holds(pl.cells, i))
    match List.first(found) {
        Ok(pl) => letter(pl.piece)
        Err(_) => "."
    }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = Str.join_with(List.map(seq(model.cols), |c| pad(U64.to_str(c), 2)), " ")
    lines = List.map(seq(model.rows), |r| "${pad(U64.to_str(r), 2)}  ${Str.join_with(List.map(seq(model.cols), |c| pad(owner(model, r * model.cols + c), 2)), " ")}")
    List.prepend(lines, "   ${header}")
}

tray : Model -> Str
tray = |model| {
    left = List.keep_if(names, |p| !(in_use(model, p)))
    if List.is_empty(left) { "empty" } else { Str.join_with(List.map(left, letter), " ") }
}

tally : Model -> Str
tally = |model| "tiled ${U64.to_str(model.solved)}, hints ${U64.to_str(model.hints)}"

## The lines anyone may see: the board, the tray and the tally.
projection : Model -> List(Str)
projection = |model| {
    cover = "${U64.to_str(List.len(covered(model)))} of ${U64.to_str(model.rows * model.cols)} cells covered"
    state = if model.phase == "done" { "tiled; say next for another puzzle" } else { cover }
    List.concat(["puzzle ${U64.to_str(model.puzzle)}: ${state}", "tray: ${tray(model)}", "tally: ${tally(model)}"], grid_lines(model))
}

status_line : Model -> Str
status_line = |model| "PENTOMINO viewer=${model.viewer} puzzle=${U64.to_str(model.puzzle)} board=${U64.to_str(model.rows)}x${U64.to_str(model.cols)} phase=${model.phase} tiled=${U64.to_str(model.solved)} hints=${U64.to_str(model.hints)}"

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
        Ui.action("new", "new 1", "New match"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore ------------------------------------------------

## Records carry the board, the tray, the tally and the journal, never the
## tiling that hints follow.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("pentomino-tiling") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "puzzle", value: num(model.puzzle) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "rows", value: num(model.rows) },
    { key: "cols", value: num(model.cols) },
    { key: "board", value: RocJson.Array(List.map(seq(model.rows), |r| RocJson.String(Str.join_with(List.map(seq(model.cols), |c| owner(model, r * model.cols + c)), "")))) },
    { key: "tray", value: RocJson.String(tray(model)) },
    { key: "covered", value: num(List.len(covered(model))) },
    { key: "solved", value: num(model.solved) },
    { key: "hints", value: num(model.hints) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("pentomino-tiling") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if model.phase == "done" { "tiled" } else { "in_progress" }) },
        ]),
    },
]))

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed and the accepted moves; restore replays them, so
## every puzzle is the one the seed dealt. A move list that does not replay
## is refused.
snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("PENTOMINO-1") },
    { key: "seed", value: num(model.seed) },
    { key: "moves", value: RocJson.Array(List.map(model.moves, |m| RocJson.String(m))) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]))

replay : Model, Str -> Model
replay = |model, line| if Str.starts_with(model.last_msg, "ERROR") { model } else { act(model, line) }

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "PENTOMINO-1" {
            init(0)
        } else {
            seed = json_u64_or(obj, "seed", 0)
            viewer = json_str_or(obj, "viewer", "p1")
            moves = List.map(json_array(obj, "moves"), json_as_str)
            steps = json_u64_or(obj, "steps", 0)
            if seed == 0 or seed >= 1000000007 or List.len(moves) > max_moves or !(List.any(viewers, |v| v == viewer)) {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, "p1"), replay)
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) {
                    init(0)
                } else {
                    { ..played, viewer: viewer, steps: steps, last_msg: json_str_or(obj, "last_msg", "") }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

spaces : U64 -> Str
spaces = |n| Str.join_with(List.repeat(" ", n), "")

flat_map : List(a), (a -> List(b)) -> List(b)
flat_map = |list, f| List.fold(list, [], |acc, x| List.concat(acc, f(x)))

holds : List(U64), U64 -> Bool
holds = |list, value| List.any(list, |x| x == value)

backwards : List(a) -> List(a)
backwards = |list| List.fold(list, [], |acc, x| List.prepend(acc, x))
## The numbers 0 to n - 1.
seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

xorshift : U64 -> U64
xorshift = |s| {
    x = if s == 0 { 88172645463325252 } else { s }
    a = U64.bitwise_xor(x, U64.shl_wrap(x, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
digits = |bytes, start, count| {
    if count > 18 or start + count > List.len(bytes) {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
            if acc.ok and b >= 48 and b <= 57 {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            } else {
                { ok: Bool.False, value: 0 }
            }
        })
    }
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 12 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
    }
}

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => json_as_str_or(v, fallback)
    Err(_) => fallback
}

json_as_str : RocJson -> Str
json_as_str = |v| json_as_str_or(v, "")

json_as_str_or : RocJson, Str -> Str
json_as_str_or = |v, fallback| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_array : RocJson, Str -> List(RocJson)
json_array = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}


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
    spots = List.keep_if(seq(model.rows * model.cols), |i| wanted_at(model, i) == p)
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
    and List.len(List.keep_if(seq(30), |s| init(s + 1).rows == 6)) > 0
    and List.len(List.keep_if(seq(30), |s| init(s + 1).rows == 5)) > 0
    and List.len(List.keep_if(seq(30), |s| init(s + 1).rows == 4)) > 0
    and List.all(seq(20), |s| good_board(List.map(seq(init(s + 1).rows), |r| bytes_to_str(List.sublist(init(s + 1).solution, { start: r * init(s + 1).cols, len: init(s + 1).cols })))))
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
    and run(m, ["next"]).last_msg == "ERROR: puzzle_in_progress"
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
    h.placed == [] and h.last_msg == "HINT remove ${letter(other)}" and h.hints == 1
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
    and !(has_text(r, "solution")) and !(has_text(r, bytes_to_str(List.sublist(m.solution, { start: 0, len: m.cols }))))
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
    done = run(back, List.repeat("hint", 24))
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
}
