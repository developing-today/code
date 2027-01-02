import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText
import primitives.Cohort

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
## - Each deal carries a par (twice the dealt Manhattan distance, plus 10 a
##   level) and a move budget (three times par, at least the scramble walk
##   plus 60). Solving grades S/A/B/C/D/F against par, counting each hint as
##   4 extra moves and each undo as 2; running out of budget unsolved fails
##   the deal, from which undo or restart recovers. Par, budget, grade and
##   failure are all derived from seed/level/moves/hints/undos/tiles, so the
##   FIFTEEN1 snapshot needs no new fields.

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
    difficulty : Str,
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

## The dealt frame for a seed/level, without building a model (par reads
## this; going through deal_at would recurse through its message).
dealt_tiles : U64, U64 -> List(U64)
dealt_tiles = |seed, level| List.fold(walk_at(seed, level), solved_tiles, |tiles, cell| slid(tiles, cell))

## Each level won lengthens the scramble walk by 40 steps.
deal_at : U64, U64 -> Model
deal_at = |seed, level| {
    fresh = {
        seed: seed,
        tiles: dealt_tiles(seed, level),
        moves: 0,
        hints: 0,
        undos: 0,
        level: level,
        past: [],
        journal: [],
        steps: 0,
        last_msg: "",
        difficulty: "normal",
    }
    logged = log(fresh, "deal ${U64.to_str(seed)}")
    { ..logged, last_msg: "NEW deal ${U64.to_str(seed)} level ${U64.to_str(level + 1)}: slide the tiles into order 1 to 15 (par ${U64.to_str(par(fresh))}, budget ${U64.to_str(move_budget(fresh))} moves)" }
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
gap_of = |tiles| cell_of(tiles, 0)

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
id_cohort_base_update = |model, _pid, raw| {
    cmd = Line.parse_line(raw)
    result = match cmd.command {
        "" => model
        "move" | "m" => handle_move(model, cmd.args)
        "up" | "u" => handle_direction(model, "up")
        "down" | "d" => handle_direction(model, "down")
        "left" | "l" => handle_direction(model, "left")
        "right" | "r" => handle_direction(model, "right")
        "new" => handle_new(model, cmd.args)
        "hint" | "tip" => handle_hint(model)
        "undo" | "back" => handle_undo(model)
        "next" => handle_next(model)
        "restart" | "reset" | "retry" => restarted(model)
        "status" | "score" => { ..model, last_msg: status_text(model) }
        "help" | "?" => { ..model, last_msg: help_text }
        "quit" | "q" => { ..model, last_msg: "BYE fifteen-puzzle" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { result } else { { ..result, steps: result.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: move <tile> (m) | up | down | left | right (u d l r) | hint (tip) | undo (back) | status (score) | next | new [seed] | restart (reset, retry) | help (?) | quit (q). A direction slides the tile next to the gap that way: up moves the tile below the gap. Hint names the slide that brings tiles closest to home (-50 score, +4 grade moves); undo takes a slide back (-25, +2). Solve within par for grade A or better (S at 3/4 par); the move budget is 3x par - run out unsolved and the deal fails, but undo or restart recovers. next after solving deals a longer scramble; new keeps your level, restart replays the same deal at the same level."

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = if List.is_empty(args) { model.seed % max_seed + 1 } else { RocText.digits_u64_or(arg(args, 0), 12, 0) }
    if seed == 0 or seed > max_seed {
        { ..model, last_msg: "ERROR: invalid_seed 1 to 1000000" }
    } else {
        # A new deal keeps the level won so far; only `next` raises it.
        deal_at(seed, model.level)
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
    } else if failed(model) {
        { ..model, last_msg: out_of_moves_text(model) }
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
    } else if failed(model) {
        { ..model, last_msg: out_of_moves_text(model) }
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
        done = log(logged, "solved in ${U64.to_str(logged.moves)} moves grade ${grade(logged)}")
        { ..done, last_msg: "SOLVED in ${U64.to_str(done.moves)} moves, score ${U64.to_str(score(done))}, grade ${grade(done)} (par ${U64.to_str(par(done))}) - Type 'next' for a longer scramble" }
    } else if failed(logged) {
        done = log(logged, "failed: budget ${U64.to_str(move_budget(logged))} exhausted")
        { ..done, last_msg: "FAILED out of moves (budget ${U64.to_str(move_budget(done))}, par ${U64.to_str(par(done))}) - undo to step back or restart the deal" }
    } else {
        { ..logged, last_msg: "MOVED ${U64.to_str(tile)}${warning_text(logged)}" }
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else if failed(model) {
        { ..model, last_msg: out_of_moves_text(model) }
    } else {
        gap = gap_of(model.tiles)
        best = List.fold(neighbours(gap), { cell: 99, dist: 9999 }, |acc, cell| {
            dist = manhattan(slid(model.tiles, cell))
            if dist < acc.dist { { cell, dist } } else { acc }
        })
        tile = at(model.tiles, best.cell)
        logged = log({ ..model, hints: model.hints + 1 }, "hint ${U64.to_str(tile)}")
        { ..logged, last_msg: "HINT slide ${U64.to_str(tile)} (distance ${U64.to_str(manhattan(model.tiles))} -> ${U64.to_str(best.dist)}, -50 score)${warning_text(logged)}" }
    }
}

handle_undo : Model -> Model
handle_undo = |model| {
    if solved(model) {
        # A solve stands; `next` or `restart` starts the next frame.
        { ..model, last_msg: "ERROR: solved" }
    } else if List.is_empty(model.past) {
        { ..model, last_msg: "ERROR: nothing_to_undo" }
    } else {
        tiles = List.last(model.past) ?? model.tiles
        logged = log({ ..model, tiles, past: List.drop_last(model.past, 1), moves: if model.moves > 0 { model.moves - 1 } else { 0 }, undos: model.undos + 1 }, "undo")
        back = if failed(model) { ", back in play" } else { "" }
        { ..logged, last_msg: "UNDO slide taken back (-25 score), moves=${U64.to_str(logged.moves)}${back}${warning_text(logged)}" }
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

## Par for the deal: twice the dealt frame's Manhattan distance (a lower
## bound on any solution), plus 10 a level as the scramble lengthens.
par : Model -> U64
par = |model| {
    raw = manhattan(dealt_tiles(model.seed, model.level)) * 2 + model.level * 10
    if raw < 20 { 20 } else { raw }
}

## Moves allowed before the deal fails: 3x par, but never less than the
## scramble walk plus 60, so retracing the deal always fits.
move_budget : Model -> U64
move_budget = |model| {
    by_par = par(model) * 3
    floor = walk_length + model.level * 40 + 60
    if by_par > floor { by_par } else { floor }
}

moves_left : Model -> U64
moves_left = |model| if model.moves >= move_budget(model) { 0 } else { move_budget(model) - model.moves }

## Out of budget and not solved. Derived, so a restored over-budget frame
## fails too - and undo (which lowers moves) or restart recovers it.
failed : Model -> Bool
failed = |model| !solved(model) and model.moves >= move_budget(model)

out_of_moves_text : Model -> Str
out_of_moves_text = |model| "ERROR: out_of_moves budget ${U64.to_str(move_budget(model))} exhausted - undo to step back or restart"

## Moves as the grade counts them: hints and undos cost extra.
effective_moves : Model -> U64
effective_moves = |model| model.moves + model.hints * 4 + model.undos * 2

## Grade against par. While playing this is the pace grade: effective moves
## plus the Manhattan distance still to cover, a best-case finish. A failed
## deal grades F; a solved one grades its actual effective moves.
grade : Model -> Str
grade = |model| {
    projected = effective_moves(model) + manhattan(model.tiles)
    p = par(model)
    if failed(model) {
        "F"
    } else if projected * 4 <= p * 3 {
        "S"
    } else if projected <= p {
        "A"
    } else if projected * 4 <= p * 5 {
        "B"
    } else if projected * 2 <= p * 3 {
        "C"
    } else if projected <= p * 2 {
        "D"
    } else {
        "F"
    }
}

add_warn : Str, Bool, Str -> Str
add_warn = |acc, cond, text| if cond { "${acc} | ${text}" } else { acc }

## Feedback suffix for a move/hint/undo message: close to solved, over par,
## or nearly out of budget. Empty when none apply (or the deal is over).
warning_text : Model -> Str
warning_text = |model| {
    if solved(model) or failed(model) {
        ""
    } else {
        close = add_warn("", manhattan(model.tiles) <= 8, "CLOSE distance=${U64.to_str(manhattan(model.tiles))} (${U64.to_str(in_place(model))}/15 home)")
        over_text = if model.moves > par(model) { "OVER PAR by ${U64.to_str(model.moves - par(model))}" } else { "" }
        over = add_warn(close, model.moves > par(model), over_text)
        add_warn(over, moves_left(model) <= 25, "DANGER ${U64.to_str(moves_left(model))} moves left in budget")
    }
}

status_text : Model -> Str
status_text = |model| "STATUS ${status_line(model)}${warning_text(model)}"

status_line : Model -> Str
status_line = |model| {
    state = if solved(model) { "solved" } else if failed(model) { "failed" } else { "playing" }
    grade_label = if solved(model) or failed(model) { "grade" } else { "pace" }
    "FIFTEEN deal=${U64.to_str(model.seed)} level=${U64.to_str(model.level + 1)} moves=${U64.to_str(model.moves)} in_place=${U64.to_str(in_place(model))}/15 distance=${U64.to_str(manhattan(model.tiles))} par=${U64.to_str(par(model))} budget=${U64.to_str(move_budget(model))} left=${U64.to_str(moves_left(model))} ${grade_label}=${grade(model)} score=${U64.to_str(score(model))} ${state}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

## The browser needs a fixed semantic/1 tree. Emit just this shape without
## linking recursive support for the entire UI vocabulary. The reference
## renderer below checks the exact wire bytes, including empty lists.
quoted_text : Str -> Str
quoted_text = |text| Line.json_quote(Line.sanitize(text))

panel_json : Str, Str, List(Str) -> Str
panel_json = |title, kind, items| {
    children = if List.is_empty(items) {
        ""
    } else {
        entries = List.map(items, |text| "{\"kind\":\"item\",\"text\":${quoted_text(text)}}")
        ",\"children\":[${Str.join_with(entries, ",")}]"
    }
    list_json = "{\"kind\":\"list\",\"attrs\":{\"kind\":${quoted_text(kind)}}${children}}"
    "{\"kind\":\"panel\",\"attrs\":{\"title\":${quoted_text(title)}},\"children\":[${list_json}]}"
}

layout : Model, U64, U64 -> Str
layout = |model, width_px, height| {
    w = if width_px == 0 { 80 } else { width_px }
    h = if height == 0 { 24 } else { height }
    level = if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }
    goal = par(model)
    warning = warning_text(model)
    status = "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"
    nodes = [
        "{\"kind\":\"heading\",\"attrs\":{\"level\":1},\"text\":\"Fifteen Puzzle deal ${U64.to_str(model.seed)}\"}",
        "{\"kind\":\"alert\",\"attrs\":{\"kind\":\"${level}\"},\"text\":${quoted_text(model.last_msg)}}",
        panel_json("Frame", "unordered", rows_text(model.tiles)),
        panel_json("Goal", "unordered", [
            "Solve within par ${U64.to_str(goal)} for grade A (S at ${U64.to_str(goal * 3 / 4)}); budget ${U64.to_str(move_budget(model))} moves, ${U64.to_str(moves_left(model))} left",
            if warning == "" { "distance ${U64.to_str(manhattan(model.tiles))}, ${U64.to_str(in_place(model))}/15 home" } else { warning },
        ]),
        panel_json("Journal", "ordered", List.take_last(model.journal, 12)),
        "{\"kind\":\"status-bar\",\"attrs\":{\"title\":\"fifteen-puzzle\"},\"text\":${quoted_text(status)}}",
    ]
    page = "{\"kind\":\"page\",\"attrs\":{\"title\":\"Fifteen Puzzle\"},\"children\":[${Str.join_with(nodes, ",")}]}"
    root = "{\"kind\":\"document\",\"attrs\":{\"version\":\"1\"},\"children\":[${page}]}"
    slides = if solved(model) or failed(model) {
        []
    } else {
        List.map(neighbours(gap_of(model.tiles)), |cell| {
            tile = U64.to_str(at(model.tiles, cell))
            "{\"id\":\"move-${tile}\",\"action\":\"move ${tile}\",\"label\":\"Slide ${tile}\"}"
        })
    }
    actions = Str.join_with(List.concat(slides, [
        "{\"id\":\"up\",\"action\":\"up\",\"label\":\"Up\"}",
        "{\"id\":\"down\",\"action\":\"down\",\"label\":\"Down\"}",
        "{\"id\":\"left\",\"action\":\"left\",\"label\":\"Left\"}",
        "{\"id\":\"right\",\"action\":\"right\",\"label\":\"Right\"}",
        "{\"id\":\"hint\",\"action\":\"hint\",\"label\":\"Hint\"}",
        "{\"id\":\"undo\",\"action\":\"undo\",\"label\":\"Undo\"}",
        "{\"id\":\"status\",\"action\":\"status\",\"label\":\"Status\"}",
        "{\"id\":\"next\",\"action\":\"next\",\"label\":\"Next deal\"}",
        "{\"id\":\"new\",\"action\":\"new\",\"label\":\"New deal\"}",
        "{\"id\":\"restart\",\"action\":\"restart\",\"label\":\"Restart\"}",
        "{\"id\":\"help\",\"action\":\"help\",\"label\":\"Help\"}",
    ]), ",")
    "{\"kind\":\"semantic\",\"version\":1,\"title\":\"Fifteen Puzzle\",\"root\":${root},\"actions\":[${actions}]}"
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(rows_text(model.tiles), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore -------------------------------------------------

## Both wire formats have fixed nesting (at most three containers).
## Keep the generic JSON byte limit and quote strings without applying
## the screen's sanitation, which would change the saved journal.
bounded_json : List(Str) -> Str
bounded_json = |fields| {
    text = "{${Str.join_with(fields, ",")}}"
    if Str.count_utf8_bytes(text) <= RocJson.max_output_bytes { text } else { "{}" }
}

frame_json : List(U64) -> Str
frame_json = |tiles| "[${Str.join_with(List.map(tiles, |tile| U64.to_str(tile)), ",")}]"

strings_json : List(Str) -> Str
strings_json = |lines| "[${Str.join_with(List.map(lines, Line.json_quote), ",")}]"

counts_json : Model -> Str
counts_json = |m| "\"moves\":${U64.to_str(m.moves)},\"hints\":${U64.to_str(m.hints)},\"undos\":${U64.to_str(m.undos)}"

journal_json : Model -> Str
journal_json = |m| "\"journal\":${strings_json(m.journal)},\"steps\":${U64.to_str(m.steps)},\"last_msg\":${Line.json_quote(m.last_msg)}"

## The puzzle has no hidden information: records show the whole frame.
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
    home = U64.to_str(in_place(model))
    goal = U64.to_str(par(model))
    rank = grade(model)
    won = solved(model)
    lost = failed(model)
    outcome = if won { "solved" } else if lost { "failed" } else { "in_progress" }
    summary = "${home} of 15 tiles in place after ${U64.to_str(model.moves)} moves (par ${goal}, grade ${rank})"
    bounded_json([
        "\"app_id\":\"fifteen-puzzle\"",
        "\"deal\":${U64.to_str(model.seed)}",
        "\"tiles\":${frame_json(model.tiles)}",
        "\"rows\":${strings_json(rows_text(model.tiles))}",
        counts_json(model),
        "\"in_place\":${home}",
        "\"distance\":${U64.to_str(manhattan(model.tiles))}",
        "\"par\":${goal}",
        "\"budget\":${U64.to_str(move_budget(model))}",
        "\"moves_left\":${U64.to_str(moves_left(model))}",
        "\"grade\":${Line.json_quote(rank)}",
        "\"score\":${U64.to_str(score(model))}",
        "\"level\":${U64.to_str(model.level + 1)}",
        "\"solved\":${if won { "true" } else { "false" }}",
        "\"failed\":${if lost { "true" } else { "false" }}",
        journal_json(model),
        "\"app_result\":{\"app_id\":\"fifteen-puzzle\",\"result_kind\":\"score\",\"players\":[\"p1\"]",
        "\"outcome\":${Line.json_quote(outcome)}",
        "\"summary\":${Line.json_quote(summary)}}",
    ])
}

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
id_raw_snapshot = |model| bounded_json([
    "\"v\":\"FIFTEEN1\"",
    "\"seed\":${U64.to_str(model.seed)}",
    "\"tiles\":${frame_json(model.tiles)}",
    counts_json(model),
    "\"level\":${U64.to_str(model.level)}",
    "\"past\":[${Str.join_with(List.map(model.past, frame_json), ",")}]",
    journal_json(model),
])

## A restore refuses a frame that does not hold 0 to 15 once each, or that
## cannot be solved, and deals 1 instead.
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
                    difficulty: "normal",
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
    and m.last_msg == "NEW deal 1 level 1: slide the tiles into order 1 to 15 (par 64, budget 192 moves)"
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

# Par is twice the dealt Manhattan distance (+10 a level); budget is 3x par
# with a scramble-plus-60 floor. Seed 1 deals at distance 32.
expect {
    par(init(1)) == 64 and move_budget(init(1)) == 192 and moves_left(init(1)) == 192
    and par(deal_at(1, 1)) == 70 and move_budget(deal_at(1, 1)) == 220
    and List.all(RocList.indices(50), |s| move_budget(init(s + 1)) >= walk_length + 60 and par(init(s + 1)) >= 20)
}

# Grade bands against par 64, and hints/undos counting as extra moves.
expect {
    done = |moves| { ..init(1), tiles: solved_tiles, moves }
    grade(done(48)) == "S" and grade(done(49)) == "A" and grade(done(64)) == "A"
    and grade(done(65)) == "B" and grade(done(80)) == "B" and grade(done(81)) == "C"
    and grade(done(96)) == "C" and grade(done(97)) == "D" and grade(done(128)) == "D"
    and grade(done(129)) == "F"
    and grade({ ..done(60), hints: 1 }) == "A" and grade({ ..done(60), hints: 2 }) == "B"
    and grade({ ..done(60), undos: 2 }) == "A"
    and grade(init(1)) == "S" and grade({ ..init(1), moves: 100 }) == "F" and !failed({ ..init(1), moves: 100 })
}

# Completion carries its grade: retracing the 120-step scramble grades D
# against par 64, a one-slide finish grades S, and solving on the last
# budget move still wins (grading F) instead of failing.
expect {
    done = unwalked(init(1))
    Str.contains(done.last_msg, "grade D (par 64)")
    and Str.contains(records(done), "\"par\":64")
    and play(done, ["undo"]).last_msg == "ERROR: solved"
    and play(done, ["next"]).level == 1
    and play(done, ["next"]).tiles == deal_at(2, 1).tiles
}
expect {
    near = { ..init(1), tiles: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0, 15] }
    Str.contains(warning_text(near), "CLOSE distance=1 (14/15 home)")
    and solved(play(near, ["move 15"]))
    and Str.contains(play(near, ["move 15"]).last_msg, "grade S (par 64)")
    and solved(play({ ..near, moves: 191 }, ["move 15"]))
    and !failed(play({ ..near, moves: 191 }, ["move 15"]))
    and grade(play({ ..near, moves: 191 }, ["move 15"])) == "F"
}

# Over-par and budget-danger warnings, with the danger boundary at 25 left.
expect {
    Str.contains(warning_text({ ..init(1), moves: 65 }), "OVER PAR by 1")
    and !Str.contains(warning_text({ ..init(1), moves: 64 }), "OVER PAR")
    and Str.contains(warning_text({ ..init(1), moves: 182 }), "DANGER 10 moves left")
    and Str.contains(warning_text({ ..init(1), moves: 167 }), "DANGER 25 moves left")
    and !Str.contains(warning_text({ ..init(1), moves: 166 }), "DANGER")
    and warning_text(init(1)) == ""
    and Str.contains(play({ ..init(1), moves: 182 }, ["up"]).last_msg, "DANGER 9 moves left")
}

# Running out of budget fails the deal: slides and hints are refused, the
# records say failed, and undo steps back into play (restart also recovers).
expect {
    out = play({ ..init(1), moves: 191 }, ["up"])
    failed(out) and out.moves == 192 and grade(out) == "F"
    and Str.starts_with(out.last_msg, "FAILED out of moves (budget 192, par 64)")
    and Str.contains(records(out), "\"outcome\":\"failed\"")
    and Str.starts_with(play(out, ["up"]).last_msg, "ERROR: out_of_moves")
    and Str.starts_with(play(out, ["move 9"]).last_msg, "ERROR: out_of_moves")
    and Str.starts_with(play(out, ["hint"]).last_msg, "ERROR: out_of_moves")
    and restore(snapshot(out)) == out
    and !failed(play(out, ["undo"]))
    and Str.contains(play(out, ["undo"]).last_msg, "back in play")
    and failed(play(play(out, ["undo"]), ["up"]))
    and play(out, ["restart"]).moves == 0
    and play(out, ["restart"]).tiles == init(1).tiles
}

# Aliases, the free status command, and the button row: one Slide button per
# slidable tile plus Restart/Status, and no Slide buttons once solved.
expect {
    m = init(1)
    play(m, ["tip"]).hints == 1
    and play(m, ["up", "back"]).undos == 1
    and play(m, ["up", "reset"]).tiles == m.tiles
    and play(m, ["up", "retry"]).tiles == m.tiles
    and play(m, ["q"]).last_msg == "BYE fifteen-puzzle"
    and Str.starts_with(play(m, ["?"]).last_msg, "COMMANDS:")
    and Str.contains(play(m, ["status"]).last_msg, "par=64 budget=192 left=192 pace=S")
    and play(m, ["status"]).moves == 0 and play(m, ["score"]).last_msg == play(m, ["status"]).last_msg
    and Str.contains(view(m), "Slide 9") and Str.contains(view(m), "Restart")
    and Str.contains(view(m), "Status") and Str.contains(view(m), "Goal")
    and !Str.contains(view(unwalked(m)), "Slide ")
}

# `new` and `restart` keep the level won; restart also clears the counters.
expect {
    lvl = deal_at(1, 2)
    play(lvl, ["new 5"]).level == 2
    and play(lvl, ["new 5"]).tiles == deal_at(5, 2).tiles
    and play(lvl, ["up", "hint", "restart"]).level == 2
    and play(lvl, ["up", "hint", "restart"]).tiles == lvl.tiles
    and play(lvl, ["up", "hint", "restart"]).moves == 0
    and play(lvl, ["up", "hint", "restart"]).hints == 0
}

# A pre-par FIFTEEN1 snapshot (past/hints/undos/level, no par fields)
# restores as-is; par/budget/grade derive from what it already held.
expect {
    old = "{\"v\":\"FIFTEEN1\",\"seed\":1,\"tiles\":[1,3,7,11,12,0,6,14,2,9,5,4,10,8,13,15],\"moves\":7,\"hints\":2,\"undos\":1,\"level\":2,\"past\":[[1,3,7,11,12,0,6,14,2,9,5,4,10,8,13,15]],\"journal\":[\"deal 1\"],\"steps\":9,\"last_msg\":\"READY\"}"
    r = restore(old)
    r.moves == 7 and r.hints == 2 and r.undos == 1 and r.level == 2
    and List.len(r.past) == 1 and par(r) == 96 and move_budget(r) == 288
    and !failed(r) and restore(snapshot(r)) == r
}

# Test-only oracle: the general semantic renderer for this screen.
reference_layout : Model, U64, U64 -> Str
reference_layout = |model, width_px, height| {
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
            Ui.panel("Goal", [Ui.list("unordered", [
                Ui.item_text("Solve within par ${U64.to_str(par(model))} for grade A (S at ${U64.to_str(par(model) * 3 / 4)}); budget ${U64.to_str(move_budget(model))} moves, ${U64.to_str(moves_left(model))} left"),
                Ui.item_text(if warning_text(model) == "" { "distance ${U64.to_str(manhattan(model.tiles))}, ${U64.to_str(in_place(model))}/15 home" } else { warning_text(model) }),
            ])]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("fifteen-puzzle", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    # One button per tile that can slide right now, plus the standing row
    # (restart and status were missing from it). No slide buttons once the
    # deal is solved or failed, when sliding is refused anyway.
    slides = if solved(model) or failed(model) {
        []
    } else {
        List.map(neighbours(gap_of(model.tiles)), |cell| {
            tile = at(model.tiles, cell)
            Ui.action("move-${U64.to_str(tile)}", "move ${U64.to_str(tile)}", "Slide ${U64.to_str(tile)}")
        })
    }
    Ui.render_json(Ui.doc("Fifteen Puzzle", root, List.concat(slides, [
        Ui.action("up", "up", "Up"),
        Ui.action("down", "down", "Down"),
        Ui.action("left", "left", "Left"),
        Ui.action("right", "right", "Right"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("status", "status", "Status"),
        Ui.action("next", "next", "Next deal"),
        Ui.action("new", "new", "New deal"),
        Ui.action("restart", "restart", "Restart"),
        Ui.action("help", "help", "Help"),
    ])))
}

expect {
    m = init(1)
    escaped = restore(snapshot({ ..m, journal: ["say \"hi\"", "left\\right"], last_msg: "ERROR: \"bad\" \\ ✓" }))
    states = [
        m,
        play(m, ["move 9", "hint", "undo", "status"]),
        { ..m, journal: [] },
        { ..m, journal: List.append(List.repeat("old", 12), "recent") },
        escaped,
        { ..m, moves: 182 },
        { ..m, moves: 192 },
        { ..m, tiles: solved_tiles },
    ]
    List.all(states, |state| {
        view(state) == reference_layout(state, 80, 24)
        and layout(state, 0, 0) == view(state)
        and layout(state, 41, 17) == reference_layout(state, 41, 17)
    })
}

# Test-only oracles: the original recursive encoders, including member order.
reference_records : Model -> Str
reference_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("fifteen-puzzle") },
    { key: "deal", value: num(model.seed) },
    { key: "tiles", value: RocJson.Array(List.map(model.tiles, num)) },
    { key: "rows", value: RocJson.from_strings(rows_text(model.tiles)) },
    { key: "moves", value: num(model.moves) },
    { key: "hints", value: num(model.hints) },
    { key: "undos", value: num(model.undos) },
    { key: "in_place", value: num(in_place(model)) },
    { key: "distance", value: num(manhattan(model.tiles)) },
    { key: "par", value: num(par(model)) },
    { key: "budget", value: num(move_budget(model)) },
    { key: "moves_left", value: num(moves_left(model)) },
    { key: "grade", value: RocJson.String(grade(model)) },
    { key: "score", value: num(score(model)) },
    { key: "level", value: num(model.level + 1) },
    { key: "solved", value: RocJson.Bool(solved(model)) },
    { key: "failed", value: RocJson.Bool(failed(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("fifteen-puzzle") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if solved(model) { "solved" } else if failed(model) { "failed" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("${U64.to_str(in_place(model))} of 15 tiles in place after ${U64.to_str(model.moves)} moves (par ${U64.to_str(par(model))}, grade ${grade(model)})") },
        ]),
    },
]), "{}")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

reference_snapshot : Model -> Str
reference_snapshot = |model| RocJson.encode_or(RocJson.Object([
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

expect {
    start = init(1)
    moved = play(start, ["move 9", "hint", "left"])
    states = [
        start,
        moved,
        play(moved, ["undo", "status"]),
        deal_at(7, 2),
        { ..start, tiles: solved_tiles },
        { ..start, moves: 192 },
        { ..start, past: [[], [12, 99], solved_tiles], journal: [] },
        { ..start, journal: List.repeat("a\"b\\c\n\t\u(1b) ✓", max_journal), last_msg: "ERROR: \r\u(8)\u(c)" },
    ]
    List.all(states, |m| id_raw_records(m) == reference_records(m) and Str.contains(records(m), "\"board_variant\"") and snapshot(m) == reference_snapshot(m))
}

# The byte limit is inclusive, measured after quoting. A multibyte suffix
# crosses it even though the number of characters still fits.
expect {
    initial = init(1)
    base = { ..initial, last_msg: "" }
    save_room = RocJson.max_output_bytes - Str.count_utf8_bytes(reference_snapshot(base))
    record_room = RocJson.max_output_bytes - Str.count_utf8_bytes(reference_records(base))
    full_save = { ..base, last_msg: Str.repeat("x", save_room) }
    full_record = { ..base, last_msg: Str.repeat("x", record_room) }
    big_save = { ..base, last_msg: Str.concat(Str.repeat("x", save_room - 1), "é") }
    big_record = { ..base, last_msg: Str.concat(Str.repeat("x", record_room - 1), "\"") }
    Str.count_utf8_bytes(snapshot(full_save)) == RocJson.max_output_bytes
    and snapshot(full_save) == reference_snapshot(full_save)
    and Str.count_utf8_bytes(id_raw_records(full_record)) == RocJson.max_output_bytes
    and id_raw_records(full_record) == reference_records(full_record)
    and snapshot(big_save) == "{}" and snapshot(big_save) == reference_snapshot(big_save)
    and id_raw_records(big_record) == "{}" and id_raw_records(big_record) == reference_records(big_record)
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
