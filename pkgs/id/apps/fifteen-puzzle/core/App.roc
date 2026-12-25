import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText

## fifteen-puzzle: the classic sliding puzzle of fifteen tiles in a 4x4 frame.
##
## Pure and deterministic: the seed sets the deal, and the same seed and moves
## give the same game on every surface.
##
## - Fifteen numbered tiles and one gap sit in a 4x4 frame. A tile next to
##   the gap, above, below or to either side, slides into it.
## - Each deal is a random walk of the gap from the solved frame, so every
##   deal can be solved.
## - The puzzle is solved when the tiles read 1 to 15 in rows with the gap
##   last.
## - Illegal commands (a tile not next to the gap, a direction with no tile
##   to slide, any move after the solve) are refused with a reason and change
##   nothing.

Model : {
    seed : U64,
    tiles : List(U64),
    moves : U64,
    hints : U64,
    undos : U64,
    level : U64,
    past : List(List(U64)),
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

width : U64
width = 4

cell_count : U64
cell_count = 16

walk_length : U64
walk_length = 120

max_seed : U64
max_seed = 1000000

max_journal : U64
max_journal = 200

## Tiles 1 to 15 in order with the gap, 0, last.
solved_tiles : List(U64)
solved_tiles = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0]

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(norm_seed(seed))

## Seeds run from 1 to 1000000; any seed maps onto one of them.
norm_seed : U64 -> U64
norm_seed = |seed| if seed == 0 { 1 } else { (seed - 1) % max_seed + 1 }

deal : U64 -> Model
deal = |seed| deal_at(seed, 0)

## Each level won lengthens the scramble walk by 40 steps.
deal_at : U64, U64 -> Model
deal_at = |seed, level| {
    fresh = {
        seed: seed,
        tiles: List.fold(walk_at(seed, level), solved_tiles, |tiles, cell| slid(tiles, cell)),
        moves: 0,
        hints: 0,
        undos: 0,
        level: level,
        past: [],
        journal: [],
        steps: 0,
        last_msg: "",
    }
    logged = log(fresh, "deal ${U64.to_str(seed)}")
    { ..logged, last_msg: "NEW deal ${U64.to_str(seed)} level ${U64.to_str(level + 1)}: slide the tiles into order 1 to 15" }
}

## The cells the gap visits in the deal's random walk from the solved frame.
## The gap never steps straight back to the cell it just left.
walk : U64 -> List(U64)
walk = |seed| walk_at(seed, 0)

walk_at : U64, U64 -> List(U64)
walk_at = |seed, level| {
    done = List.fold(RocList.indices(walk_length + level * 40), { state: seed, gap: cell_count - 1, prev: 99, path: [] }, |acc, _| {
        state = (acc.state * 1103515245 + 12345) % 2147483648
        options = List.keep_if(neighbours(acc.gap), |c| c != acc.prev)
        stepped = List.get(options, (state / 65536) % List.len(options)) ?? acc.gap
        { state: state, gap: stepped, prev: acc.gap, path: List.append(acc.path, stepped) }
    })
    done.path
}

## The cells next to cell `i`: above, below, left, right.
neighbours : U64 -> List(U64)
neighbours = |i| {
    r = i / width
    c = i % width
    above = if r > 0 { [i - width] } else { [] }
    below = if r < width - 1 { [i + width] } else { [] }
    left = if c > 0 { [i - 1] } else { [] }
    right = if c < width - 1 { [i + 1] } else { [] }
    List.concat(List.concat(above, below), List.concat(left, right))
}

## The tiles after the tile in cell `cell` slides into the gap.
slid : List(U64), U64 -> List(U64)
slid = |tiles, cell| {
    gap = gap_of(tiles)
    tile = at(tiles, cell)
    List.map_with_index(tiles, |t, i| if i == gap { tile } else if i == cell { 0 } else { t })
}

gap_of : List(U64) -> U64
gap_of = |tiles| List.fold(RocList.indices(cell_count), 99, |found, i| if at(tiles, i) == 0 { i } else { found })

cell_of : List(U64), U64 -> U64
cell_of = |tiles, tile| List.fold(RocList.indices(cell_count), 99, |found, i| if at(tiles, i) == tile { i } else { found })

## A 4x4 frame can be solved when the inversions among the tiles, plus the
## gap's row counted from the bottom starting at 1, come to an odd number.
solvable : List(U64) -> Bool
solvable = |tiles| {
    placed = List.keep_if(tiles, |t| t != 0)
    inversions = List.sum(List.map_with_index(placed, |t, i| List.len(List.keep_if(List.drop_first(placed, i + 1), |u| u < t))))
    row_from_bottom = width - gap_of(tiles) / width
    (inversions + row_from_bottom) % 2 == 1
}

## Each of 0 to 15 exactly once.
is_frame : List(U64) -> Bool
is_frame = |tiles| List.len(tiles) == cell_count and List.all(RocList.indices(cell_count), |t| List.len(List.keep_if(tiles, |u| u == t)) == 1)

solved : Model -> Bool
solved = |model| model.tiles == solved_tiles

wants : Model -> Str
wants = |_model| "{}"

# --- Commands ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "move" => handle_move(model, cmd.args)
        "m" => handle_move(model, cmd.args)
        "up" => handle_direction(model, "up")
        "u" => handle_direction(model, "up")
        "down" => handle_direction(model, "down")
        "d" => handle_direction(model, "down")
        "left" => handle_direction(model, "left")
        "l" => handle_direction(model, "left")
        "right" => handle_direction(model, "right")
        "r" => handle_direction(model, "right")
        "new" => handle_new(model, cmd.args)
        "hint" => handle_hint(model)
        "undo" => handle_undo(model)
        "next" => handle_next(model)
        "restart" => restarted(model)
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE fifteen-puzzle" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: move <tile> | up | down | left | right | hint | undo | next | new [seed] | restart | quit. A direction slides the tile next to the gap that way: up moves the tile below the gap. Hint names the slide that brings tiles closest to home (-50 score); undo takes a slide back (-25); next after solving deals a longer scramble."

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = if List.is_empty(args) { model.seed % max_seed + 1 } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    if seed == 0 or seed > max_seed {
        { ..model, last_msg: "ERROR: invalid_seed 1 to 1000000" }
    } else {
        deal(seed)
    }
}

restarted : Model -> Model
restarted = |model| {
    fresh = deal_at(model.seed, model.level)
    { ..fresh, last_msg: "RESTART ${fresh.last_msg}" }
}

handle_move : Model, List(Str) -> Model
handle_move = |model, args| {
    tile = RocText.digits_u64_or(arg(args, 0), 12, 0)
    cell = cell_of(model.tiles, tile)
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else if List.is_empty(args) {
        { ..model, last_msg: "ERROR: usage move <tile>" }
    } else if tile == 0 or tile >= cell_count {
        { ..model, last_msg: "ERROR: invalid_tile 1 to 15" }
    } else if !List.any(neighbours(gap_of(model.tiles)), |c| c == cell) {
        { ..model, last_msg: "ERROR: not_next_to_gap ${U64.to_str(tile)}" }
    } else {
        slide_from(model, cell)
    }
}

## A direction names the way the tile moves: `up` slides the tile below the
## gap up into it.
handle_direction : Model, Str -> Model
handle_direction = |model, way| {
    gap = gap_of(model.tiles)
    r = gap / width
    c = gap % width
    source =
        if way == "up" and r < width - 1 {
            gap + width
        } else if way == "down" and r > 0 {
            gap - width
        } else if way == "left" and c < width - 1 {
            gap + 1
        } else if way == "right" and c > 0 {
            gap - 1
        } else {
            99
        }
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else if source == 99 {
        { ..model, last_msg: "ERROR: no_tile to move ${way}" }
    } else {
        slide_from(model, source)
    }
}

slide_from : Model, U64 -> Model
slide_from = |model, cell| {
    tile = at(model.tiles, cell)
    moved = { ..model, tiles: slid(model.tiles, cell), moves: model.moves + 1, past: List.append(model.past, model.tiles) }
    logged = log(moved, "${U64.to_str(moved.moves)}. ${U64.to_str(tile)}")
    if solved(logged) {
        done = log(logged, "solved in ${U64.to_str(logged.moves)} moves")
        { ..done, last_msg: "SOLVED in ${U64.to_str(done.moves)} moves, score ${U64.to_str(score(done))} - Type 'next' for a longer scramble" }
    } else {
        { ..logged, last_msg: "MOVED ${U64.to_str(tile)}" }
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else {
        gap = gap_of(model.tiles)
        best = List.fold(neighbours(gap), { cell: 99, dist: 9999 }, |acc, cell| {
            dist = manhattan(slid(model.tiles, cell))
            if dist < acc.dist { { cell, dist } } else { acc }
        })
        tile = at(model.tiles, best.cell)
        logged = log({ ..model, hints: model.hints + 1 }, "hint ${U64.to_str(tile)}")
        { ..logged, last_msg: "HINT slide ${U64.to_str(tile)} (distance ${U64.to_str(manhattan(model.tiles))} -> ${U64.to_str(best.dist)}, -50 score)" }
    }
}

handle_undo : Model -> Model
handle_undo = |model| {
    if List.is_empty(model.past) {
        { ..model, last_msg: "ERROR: nothing_to_undo" }
    } else {
        tiles = List.last(model.past) ?? model.tiles
        logged = log({ ..model, tiles, past: List.drop_last(model.past, 1), moves: model.moves - 1, undos: model.undos + 1 }, "undo")
        { ..logged, last_msg: "UNDO slide taken back (-25 score), moves=${U64.to_str(logged.moves)}" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if !solved(model) {
        { ..model, last_msg: "ERROR: next needs a solve first" }
    } else {
        deal_at(model.seed % max_seed + 1, model.level + 1)
    }
}

# --- Views ---------------------------------------------------------------------

tile_text : U64 -> Str
tile_text = |t| if t == 0 { ".." } else if t < 10 { " ${U64.to_str(t)}" } else { U64.to_str(t) }

rows_text : List(U64) -> List(Str)
rows_text = |tiles| List.map(RocList.indices(width), |r| Str.join_with(List.map(List.sublist(tiles, { start: r * width, len: width }), tile_text), " "))

## How many tiles already sit in their solved cells.
in_place : Model -> U64
in_place = |model| List.len(List.keep_if(RocList.indices(cell_count - 1), |i| at(model.tiles, i) == i + 1))

## Sum of tile distances from home; the hint minimises it greedily.
manhattan : List(U64) -> U64
manhattan = |tiles| List.sum(List.map_with_index(tiles, |t, i| {
    if t == 0 {
        0
    } else {
        home = t - 1
        dr = if i / width > home / width { i / width - home / width } else { home / width - i / width }
        dc = if i % width > home % width { i % width - home % width } else { home % width - i % width }
        dr + dc
    }
}))

## Live score: tiles home pay, moves/hints/undos cost, solving banks 1000.
score : Model -> U64
score = |model| {
    gross = in_place(model) * 100 + (if solved(model) { 1000 } else { 0 })
    cost = model.moves * 2 + model.hints * 50 + model.undos * 25
    if gross > cost { gross - cost } else { 0 }
}

status_line : Model -> Str
status_line = |model| {
    state = if solved(model) { "solved" } else { "playing" }
    "FIFTEEN deal=${U64.to_str(model.seed)} level=${U64.to_str(model.level + 1)} moves=${U64.to_str(model.moves)} in_place=${U64.to_str(in_place(model))}/15 score=${U64.to_str(score(model))} ${state}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width_px, height| {
    w = if width_px == 0 { 80 } else { width_px }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    level = if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }
    root = Ui.document([
        Ui.page("Fifteen Puzzle", [
            Ui.heading(1, "Fifteen Puzzle deal ${U64.to_str(model.seed)}"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Frame", [Ui.list("unordered", List.map(rows_text(model.tiles), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("fifteen-puzzle", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Fifteen Puzzle", root, [
        Ui.action("up", "up", "Up"),
        Ui.action("down", "down", "Down"),
        Ui.action("left", "left", "Left"),
        Ui.action("right", "right", "Right"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("next", "next", "Next deal"),
        Ui.action("new", "new", "New deal"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(rows_text(model.tiles), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore -------------------------------------------------

## The puzzle has no hidden information: records show the whole frame.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("fifteen-puzzle") },
    { key: "deal", value: num(model.seed) },
    { key: "tiles", value: RocJson.Array(List.map(model.tiles, num)) },
    { key: "rows", value: RocJson.from_strings(rows_text(model.tiles)) },
    { key: "moves", value: num(model.moves) },
    { key: "in_place", value: num(in_place(model)) },
    { key: "score", value: num(score(model)) },
    { key: "level", value: num(model.level + 1) },
    { key: "solved", value: RocJson.Bool(solved(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("fifteen-puzzle") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if solved(model) { "solved" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("${U64.to_str(in_place(model))} of 15 tiles in place after ${U64.to_str(model.moves)} moves") },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("FIFTEEN1") },
    { key: "seed", value: num(model.seed) },
    { key: "tiles", value: RocJson.Array(List.map(model.tiles, num)) },
    { key: "moves", value: num(model.moves) },
    { key: "hints", value: num(model.hints) },
    { key: "undos", value: num(model.undos) },
    { key: "level", value: num(model.level) },
    { key: "past", value: RocJson.Array(List.map(model.past, |tiles| RocJson.Array(List.map(tiles, num)))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
]), "{}")

## A restore refuses a frame that does not hold 0 to 15 once each, or that
## cannot be solved, and deals 1 instead.
restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "FIFTEEN1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            tiles = List.map(RocJson.get_array_or(obj, "tiles", []), json_num)
            if seed < 1 or seed > max_seed or !is_frame(tiles) or !solvable(tiles) {
                init(0)
            } else {
                {
                    seed: seed,
                    tiles: tiles,
                    moves: RocJson.get_u64_or(obj, "moves", 0),
                    hints: RocJson.get_u64_or(obj, "hints", 0),
                    undos: RocJson.get_u64_or(obj, "undos", 0),
                    level: RocJson.get_u64_or(obj, "level", 0),
                    past: List.map(RocJson.get_array_or(obj, "past", []), |frame| match RocJson.as_array(frame) { Ok(cells) => List.map(cells, json_num), Err(_) => [] }),
                    journal: List.take_last(List.map(RocJson.get_array_or(obj, "journal", []), |v| Line.format_line(RocJson.as_string_or(v, ""))), max_journal),
                    steps: RocJson.get_u64_or(obj, "steps", 0),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY fifteen-puzzle")),
                }
            }
        }
}
# --- Small helpers -------------------------------------------------------------

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: List.take_last(List.append(model.journal, Line.format_line(line)), max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 99)
    Err(_) => 99
}



# --- Tests ---------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

## Walk the gap back along the deal's walk, one `move` per step, which solves
## the deal.
unwalked : Model -> Model
unwalked = |model| {
    path = walk(model.seed)
    visited = List.drop_last(List.prepend(path, cell_count - 1), 1)
    backwards = List.fold(visited, [], |acc, cell| List.prepend(acc, cell))
    List.fold(backwards, model, |m, cell| update(m, 1, "move ${U64.to_str(at(m.tiles, cell))}"))
}

# The seed sets the deal, the same way every time.
expect {
    m = init(1)
    m.tiles == [1, 3, 7, 11, 12, 0, 6, 14, 2, 9, 5, 4, 10, 8, 13, 15]
    and init(1) == m
    and init(0).seed == 1
    and init(1000001).seed == 1
    and m.last_msg == "NEW deal 1 level 1: slide the tiles into order 1 to 15"
    and play(m, ["new"]).tiles == init(2).tiles
    and play(m, ["new 7"]).tiles == [5, 3, 15, 2, 14, 9, 1, 8, 10, 13, 11, 6, 4, 0, 12, 7]
    and play(m, ["new 0"]).last_msg == "ERROR: invalid_seed 1 to 1000000"
}

# Every deal holds each tile once, can be solved and is not solved already.
expect List.all(List.map(RocList.indices(200), |s| init(s + 1)), |m| is_frame(m.tiles) and solvable(m.tiles) and !solved(m))

# The parity check: the solved frame can be solved, and swapping two tiles
# makes it impossible.
expect solvable(solved_tiles)
expect !solvable([2, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0])
expect !solvable([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 14, 0])
expect solvable([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0, 15])

# A tile next to the gap slides into it, by number or by direction.
expect {
    m = init(1)
    moved = play(m, ["move 9"])
    moved.tiles == [1, 3, 7, 11, 12, 9, 6, 14, 2, 0, 5, 4, 10, 8, 13, 15]
    and moved.moves == 1
    and moved.last_msg == "MOVED 9"
    and play(m, ["up"]).tiles == moved.tiles
    and play(m, ["u"]).tiles == moved.tiles
    and at(play(m, ["down"]).tiles, 5) == 3
    and at(play(m, ["d"]).tiles, 5) == 3
    and at(play(m, ["left"]).tiles, 5) == 6
    and at(play(m, ["right"]).tiles, 5) == 12
    and at(play(m, ["m 12"]).tiles, 5) == 12
    and play(m, ["move 9", "move 9"]).tiles == m.tiles
    and List.any(rows_text(m.tiles), |l| l == "12 ..  6 14")
}

# Illegal commands are refused with a reason and change nothing else.
expect {
    m = play(init(1), ["down"])
    quiet = |r| { ..r, last_msg: "", steps: 0 }
    same = |r, msg| r.last_msg == "ERROR: ${msg}" and quiet(r) == quiet(m)
    same(play(m, ["move 14"]), "not_next_to_gap 14")
    and same(play(m, ["move 16"]), "invalid_tile 1 to 15")
    and same(play(m, ["move 0"]), "invalid_tile 1 to 15")
    and same(play(m, ["move x"]), "invalid_tile 1 to 15")
    and same(play(m, ["move"]), "usage move <tile>")
    and same(play(m, ["down"]), "no_tile to move down")
    and same(play(m, ["shuffle"]), "unknown_command shuffle")
}

# Walking the gap back solves every deal tried, and nothing moves after.
expect List.all([1, 5, 9, 1000000], |s| {
    done = unwalked(init(s))
    solved(done) and done.moves == 120 and Str.starts_with(done.last_msg, "SOLVED in 120 moves, score 2260")
})

expect {
    done = unwalked(init(1))
    play(done, ["up"]).last_msg == "ERROR: solved"
    and play(done, ["move 15"]).last_msg == "ERROR: solved"
    and Str.contains(records(done), "\"outcome\":\"solved\"")
    and Str.contains(records(init(1)), "\"outcome\":\"in_progress\"")
}

# Snapshots round-trip at every step of a scripted game, and the restored
# game goes on as the uninterrupted one.
expect {
    start = init(3)
    script = ["up", "help", "left", "move 99", "down", "right", "restart", "up", "up", "left"]
    finish = play(start, script)
    List.all(RocList.indices(List.len(script) + 1), |k| {
        s = play(start, List.take_first(script, k))
        restore(snapshot(s)) == s
    })
    and play(restore(snapshot(play(start, List.take_first(script, 4)))), List.drop_first(script, 4)) == finish
    and restore(snapshot(unwalked(start))) == unwalked(start)
}

# A restore refuses a frame that is not 0 to 15 once each, or that cannot be
# solved, and deals 1 instead.
expect {
    start = init(3)
    restore(snapshot({ ..start, tiles: List.append(List.drop_last(start.tiles, 1), 1) })) == init(0)
    and restore(snapshot({ ..start, tiles: List.drop_last(start.tiles, 1) })) == init(0)
    and restore(snapshot({ ..start, tiles: [2, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0] })) == init(0)
    and restore(snapshot({ ..start, seed: 0 })) == init(0)
    and restore("junk") == init(0)
}

# Hint names a distance-reducing slide, undo reverses a slide, both cost
# score and survive snapshot/restore; next needs a solve.
expect {
    m = init(1)
    h = play(m, ["hint"])
    h.hints == 1 and Str.starts_with(h.last_msg, "HINT slide")
    and restore(snapshot(h)) == h
    and play(m, ["next"]).last_msg == "ERROR: next needs a solve first"
    and play(m, ["undo"]).last_msg == "ERROR: nothing_to_undo"
}
expect {
    m = play(init(1), ["up", "undo"])
    m.tiles == init(1).tiles and m.moves == 0 and m.undos == 1
    and restore(snapshot(m)) == m
    and manhattan(solved_tiles) == 0
    and score({ ..init(1), tiles: solved_tiles }) == 2500
}
