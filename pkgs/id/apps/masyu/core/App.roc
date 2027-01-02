import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Panel
import primitives.Cohort

## masyu: draw one loop through the centres of the cells so that it passes
## every pearl.
##
## - The loop runs between the centres of side-by-side cells, never
##   crosses itself and never branches.
## - It goes straight through a white pearl (`o`) and turns in the cell
##   before or the cell after it, or both.
## - It turns on a black pearl (`*`) and goes straight through the cell
##   before it and the cell after it.
##
## Pure and deterministic: each puzzle comes from the match seed and the
## puzzle number, never from a clock, so the same commands give the same
## puzzle on every platform.
##
## - `link <row> <col> <up|down|left|right>` draws a line from a cell to
##   its neighbour, or erases it if it is there. Rows and columns count
##   from 0. `reset` erases every line.
## - `check` counts the pearls met, the dead ends and the branches.
## - `hint` follows one loop that solves the puzzle: it erases the first
##   line that loop does not use, or else draws the first line it does.
##   Hints are counted. Any loop that meets every rule solves the puzzle.
## - `next` deals the next puzzle once one is solved or lost; later
##   puzzles allow fewer hints and (from puzzle 4) fewer strikes.
## - GOAL: one loop through every pearl. DANGER: drawing a branch or
##   closing a loop that does not solve the puzzle is a strike; strikes
##   and hints are never refunded by undo or reset, and the strike
##   limit loses the puzzle. Hints are limited per puzzle.
## - Commands are case-insensitive, button labels (`[Hint]`, `Next
##   puzzle`, `New match`) work verbatim, and aliases (`h`, `c`, `u`,
##   `n`, `r`, `q`, `draw`, `restart`) drive the same commands.
## - Views and records show the pearls and the lines drawn, never the loop
##   that hints follow.

Model : {
    difficulty : Str,
    seed : U64,
    puzzle : U64,
    rows : U64,
    cols : U64,
    clues : List(U8),
    solution : List(U64),
    right : List(Bool),
    down : List(Bool),
    phase : Str,
    solved : U64,
    hints : U64,
    hints_puzzle : U64,
    strikes : U64,
    lost : U64,
    counted : Bool,
    rules : U64,
    viewer : Str,
    history : List({ right : List(Bool), down : List(Bool) }),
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

## Line bits of a cell: up, right, down, left.
up_bit : U64
up_bit = 1

right_bit : U64
right_bit = 2

down_bit : U64
down_bit = 4

left_bit : U64
left_bit = 8

## The pearls of each puzzle (`o` white, `*` black) and one loop that
## solves it, one hex digit of line bits per cell. A deal flips them by
## the seed.
puzzles : List({ clues : List(Str), loop : List(Str) })
puzzles = [
    {
        clues: ["......", ".*o...", ".o....", "..o...", ".....o", "..o.o."],
        loop: ["0006c0", "06a93c", "050005", "03ac05", "06a905", "03aaa9"],
    },
    {
        clues: ["*o..o.", "....o.", "...o..", "..*o..", "o.....", "*o*..."],
        loop: ["6aaaac", "506aa9", "503aac", "506aa9", "505000", "3a9000"],
    },
    {
        clues: [".*...o.", ".o....o", "..o*...", "...o...", ".......", "......o", "...*.o*"],
        loop: ["06aaaac", "0500005", "03ac005", "0005005", "0005005", "0005005", "0003aa9"],
    },
    {
        clues: [".......", "..*o..o", "..o....", "..*....", ".......", "......o", ".*...o*"],
        loop: ["000006c", "006ac55", "0050395", "6a90005", "3c00005", "0500005", "03aaaa9"],
    },
    {
        clues: ["...o....", "..o....o", "..*o....", "..*o....", "..o.....", "........", "....o..o", "....*.o."],
        loop: ["006aaaac", "00500005", "003ac005", "006a9005", "00500005", "0056c005", "00395005", "00003aa9"],
    },
    {
        clues: ["........", "....oo*.", "*o......", "........", "........", "......o.", "o.......", "*o..o..."],
        loop: ["00000000", "0006aac0", "6aa90050", "50000050", "50000690", "500003ac", "506c0069", "3a93aa90"],
    },
]

## Seeds live in 1..1000000006 so a snapshot seed always restores
## (the old `% 1000000007` could deal seed 0, which restore refuses).
norm_seed : U64 -> U64
norm_seed = |seed| if seed == 0 { 1 } else { (seed - 1) % 1000000006 + 1 }

init : U64 -> Model
init = |seed| new_match(norm_seed(seed), "p1")

new_match : U64, Str -> Model
new_match = |seed, viewer| {
    blank = {
        difficulty: "normal",
        seed: seed,
        puzzle: 0,
        rows: 0,
        cols: 0,
        clues: [],
        solution: [],
        right: [],
        down: [],
        phase: "draw",
        solved: 0,
        hints: 0,
        hints_puzzle: 0,
        strikes: 0,
        lost: 0,
        counted: Bool.False,
        rules: 2,
        viewer: viewer,
        history: [],
        moves: [],
        journal: [],
        steps: 0,
        last_msg: "",
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Puzzles -------------------------------------------------------------------

hex_value : U8 -> U64
hex_value = |b| if b >= 97 { (b - 87).to_u64() } else if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 0 }

## Swap two bits of a cell's line bits.
swap_bits : U64, U64, U64 -> U64
swap_bits = |v, a, b| {
    has_a = U64.bitwise_and(v, a) != 0
    has_b = U64.bitwise_and(v, b) != 0
    rest = U64.bitwise_and(v, 15 - a - b)
    rest + (if has_a { b } else { 0 }) + (if has_b { a } else { 0 })
}

## Deal the next puzzle: which one, and how it is flipped, come from the
## seed and the puzzle number.
deal : Model -> Model
deal = |model| {
    puzzle = model.puzzle + 1
    pick = List.get(puzzles, (model.seed + puzzle) % List.len(puzzles)) ?? { clues: [], loop: [] }
    variant = (Rng.step(model.seed * 2654435761 + puzzle * 40503 + 11) / 1024) % 4
    flip_lr = variant % 2 == 1
    flip_ud = variant >= 2
    turn_rows = |lines| {
        across = if flip_lr { List.map(lines, |l| backwards(Str.to_utf8(l))) } else { List.map(lines, Str.to_utf8) }
        if flip_ud { backwards(across) } else { across }
    }
    clue_rows = turn_rows(pick.clues)
    loop_rows = turn_rows(pick.loop)
    fix = |v| {
        a = if flip_lr { swap_bits(v, right_bit, left_bit) } else { v }
        if flip_ud { swap_bits(a, up_bit, down_bit) } else { a }
    }
    height = List.len(clue_rows)
    width = List.len(List.first(clue_rows) ?? [])
    size = height * width
    dealt = log(
        {
            ..model,
            puzzle: puzzle,
            rows: height,
            cols: width,
            clues: flat_map(clue_rows, |r| r),
            solution: List.map(flat_map(loop_rows, |r| r), |b| fix(hex_value(b))),
            right: List.repeat(Bool.False, size),
            down: List.repeat(Bool.False, size),
            history: [],
            hints_puzzle: 0,
            strikes: 0,
            counted: Bool.False,
            phase: "draw",
        },
        "puzzle ${U64.to_str(puzzle)}: ${U64.to_str(height)} by ${U64.to_str(width)}",
    )
    { ..dealt, last_msg: "DEAL puzzle ${U64.to_str(puzzle)} ${U64.to_str(height)}x${U64.to_str(width)}" }
}

# --- Lines ---------------------------------------------------------------------

## Edges are numbered twice the cell, plus 1 for the line down from it; an
## even number is the line right from it.
has_edge : Model, U64 -> Bool
has_edge = |model, k| if k % 2 == 0 { List.get(model.right, k / 2) ?? Bool.False } else { List.get(model.down, k / 2) ?? Bool.False }

real_edge : Model, U64 -> Bool
real_edge = |model, k| {
    i = k / 2
    if i >= model.rows * model.cols { Bool.False } else if k % 2 == 0 { i % model.cols + 1 < model.cols } else { i / model.cols + 1 < model.rows }
}

all_edges : Model -> List(U64)
all_edges = |model| List.keep_if(RocList.indices(model.rows * model.cols * 2), |k| real_edge(model, k))

wanted_edge : Model, U64 -> Bool
wanted_edge = |model, k| {
    v = List.get(model.solution, k / 2) ?? 0
    U64.bitwise_and(v, if k % 2 == 0 { right_bit } else { down_bit }) != 0
}

flip_edge : Model, U64 -> Model
flip_edge = |model, k| {
    i = k / 2
    if k % 2 == 0 {
        { ..model, right: List.map_with_index(model.right, |x, j| if j == i { !(x) } else { x }) }
    } else {
        { ..model, down: List.map_with_index(model.down, |x, j| if j == i { !(x) } else { x }) }
    }
}

## The line bits of a cell as drawn.
bits : Model, U64 -> U64
bits = |model, i| {
    up = i >= model.cols and has_edge(model, (i - model.cols) * 2 + 1)
    left = i % model.cols > 0 and has_edge(model, (i - 1) * 2)
    (if up { up_bit } else { 0 }) + (if has_edge(model, i * 2) { right_bit } else { 0 }) + (if has_edge(model, i * 2 + 1) { down_bit } else { 0 }) + (if left { left_bit } else { 0 })
}

degree : Model, U64 -> U64
degree = |model, i| {
    v = bits(model, i)
    List.len(List.keep_if([up_bit, right_bit, down_bit, left_bit], |b| U64.bitwise_and(v, b) != 0))
}

## The cells a cell's lines lead to.
linked : Model, U64 -> List(U64)
linked = |model, i| {
    v = bits(model, i)
    steps = [{ b: up_bit, to: i - (if i >= model.cols { model.cols } else { 0 }) }, { b: right_bit, to: i + 1 }, { b: down_bit, to: i + model.cols }, { b: left_bit, to: if i > 0 { i - 1 } else { 0 } }]
    List.map(List.keep_if(steps, |s| U64.bitwise_and(v, s.b) != 0), |s| s.to)
}

straight : Model, U64 -> Bool
straight = |model, i| {
    v = bits(model, i)
    v == up_bit + down_bit or v == right_bit + left_bit
}

cells_of : Model -> List(U64)
cells_of = |model| RocList.indices(model.rows * model.cols)

pearls : Model -> List(U64)
pearls = |model| List.keep_if(cells_of(model), |i| (List.get(model.clues, i) ?? 46) != 46)

## A pearl whose rule holds for the lines drawn around it.
pearl_met : Model, U64 -> Bool
pearl_met = |model, i| {
    next = linked(model, i)
    if degree(model, i) != 2 or List.any(next, |j| degree(model, j) != 2) {
        Bool.False
    } else if (List.get(model.clues, i) ?? 46) == 111 {
        straight(model, i) and List.any(next, |j| !(straight(model, j)))
    } else {
        !(straight(model, i)) and List.all(next, |j| straight(model, j))
    }
}

## How long the loop through a cell is, or 0 if the walk from it does not
## come back. A dead end stops the walk where it is: stepping back along
## the path would "return" to the start of an open path and report a
## loop that is not there.
loop_length : Model, U64 -> U64
loop_length = |model, start| {
    n = model.rows * model.cols
    walked = List.fold(RocList.indices(n), { prev: start, cur: start, back: 0 }, |acc, s| {
        if acc.back > 0 {
            acc
        } else {
            ahead = List.keep_if(linked(model, acc.cur), |j| j != acc.prev or s == 0)
            match List.first(ahead) {
                Ok(to) => { prev: acc.cur, cur: to, back: if to == start { s + 1 } else { 0 } }
                Err(_) => acc
            }
        }
    })
    walked.back
}

## Every rule holds: one loop, no dead end or branch, every pearl met.
solved_now : Model -> Bool
solved_now = |model| {
    used = List.keep_if(cells_of(model), |i| degree(model, i) > 0)
    first = List.first(used) ?? 0
    !(List.is_empty(used))
    and List.all(used, |i| degree(model, i) == 2)
    and loop_length(model, first) == List.len(used)
    and List.all(pearls(model), |i| pearl_met(model, i))
}

# --- Limits, aliases ---------------------------------------------------------

## Escalation: later puzzles allow fewer hints, then fewer strikes.
hint_limit : Model -> U64
hint_limit = |model| if model.rules == 1 { 9999 } else if model.puzzle >= 5 { 3 } else if model.puzzle >= 3 { 4 } else { 5 }

strike_limit : Model -> U64
strike_limit = |model| if model.rules == 1 { 9999 } else if model.puzzle >= 4 { 2 } else { 3 }

branch_count : Model -> U64
branch_count = |model| List.len(List.keep_if(cells_of(model), |i| degree(model, i) > 2))

## Cells sitting on a closed loop. A link strikes for closing a loop
## only when this count grows, so drawing elsewhere while a wrong loop
## stands is not struck again, but closing a second loop is.
loop_cells : Model -> U64
loop_cells = |model| List.len(List.keep_if(cells_of(model), |i| degree(model, i) == 2 and loop_length(model, i) > 0))

lower_text : Str -> Str
lower_text = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## One typed word, lowercased, with button brackets/commas stripped so
## `[Hint]` and `Hint,` drive the same command as `hint`.
clean_word : Str -> Str
clean_word = |word| RocText.text_of(List.keep_if(Str.to_utf8(lower_text(word)), |b| b != 91 and b != 93 and b != 44))

canon_command : Str -> Str
canon_command = |word| match word {
    "h" => "help"
    "?" => "help"
    "q" => "quit"
    "exit" => "quit"
    "c" => "check"
    "u" => "undo"
    "n" => "next"
    "r" => "reset"
    "restart" => "reset"
    "clear" => "reset"
    "line" => "link"
    "draw" => "link"
    "erase" => "link"
    "toggle" => "link"
    _ => word
}

canon_dir : Str -> Str
canon_dir = |word| match word {
    "u" => "up"
    "n" => "up"
    "north" => "up"
    "d" => "down"
    "s" => "down"
    "south" => "down"
    "l" => "left"
    "w" => "left"
    "west" => "left"
    "r" => "right"
    "e" => "right"
    "east" => "right"
    _ => word
}

## Typed words to the canonical command words: button phrases verbatim,
## aliases and case folded, direction folded for `link`.
canon_words : List(Str) -> List(Str)
canon_words = |raw_words| {
    words = List.map(List.keep_if(raw_words, |w| w != ""), clean_word)
    first = arg(words, 0)
    if List.is_empty(words) {
        []
    } else if first == "next" and arg(words, 1) == "puzzle" and List.len(words) == 2 {
        ["next"]
    } else if first == "new" and (arg(words, 1) == "match" or arg(words, 1) == "game") and List.len(words) == 2 {
        ["new", "1"]
    } else if first == "spec" or first == "watch" {
        ["as", "spectator"]
    } else if canon_command(first) == "link" and List.len(words) == 4 {
        ["link", arg(words, 1), arg(words, 2), canon_dir(arg(words, 3))]
    } else {
        List.prepend(List.drop_first(words, 1), canon_command(first))
    }
}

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
    words = canon_words(Str.split_on(raw, " "))
    cmd = Line.parse_line(Str.join_with(words, " "))
    next = match cmd.command {
        "" => { ..model, last_msg: "ERROR: empty_command" }
        "as" => if List.len(cmd.args) > 1 { fail(model, "too_many_args") } else { handle_as(model, arg(cmd.args, 0)) }
        "link" => act(model, Str.join_with(List.prepend(cmd.args, "link"), " "))
        "reset" => act(model, Str.join_with(List.prepend(cmd.args, "reset"), " "))
        "check" => act(model, Str.join_with(List.prepend(cmd.args, "check"), " "))
        "hint" => act(model, Str.join_with(List.prepend(cmd.args, "hint"), " "))
        "undo" => act(model, Str.join_with(List.prepend(cmd.args, "undo"), " "))
        "next" => act(model, Str.join_with(List.prepend(cmd.args, "next"), " "))
        "new" => if List.len(cmd.args) > 1 { fail(model, "too_many_args") } else if List.is_empty(cmd.args) { handle_new(model, "1") } else { handle_new(model, arg(cmd.args, 0)) }
        "help" => if List.is_empty(cmd.args) { { ..model, last_msg: help_text } } else { fail(model, "too_many_args") }
        "quit" => if List.is_empty(cmd.args) { { ..model, last_msg: "BYE masyu" } } else { fail(model, "too_many_args") }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    if cmd.command == "" { next } else { { ..next, steps: next.steps + 1 } }
}

help_text : Str
help_text = "COMMANDS: as p1|spectator | link <row> <col> <up|down|left|right> | reset | check | hint | undo | next | new <seed> | quit. Rows and columns count from 0; o is a white pearl, * a black pearl. GOAL one loop through every pearl; DANGER a branch or a closed wrong loop is a strike and the strike limit loses; hints are limited per puzzle; undo/reset never refund hints or strikes. Case and button labels work: [Hint] [Check] [Undo] [Reset] [Next]; aliases h c u n r q draw restart"

handle_as : Model, Str -> Model
handle_as = |model, who| {
    if List.any(viewers, |v| v == who) {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

handle_new : Model, Str -> Model
handle_new = |model, seed_text| {
    seed = RocText.digits_u64_or(seed_text, 12, 0)
    if model.viewer != "p1" {
        fail(model, "only_p1_draws")
    } else if seed == 0 {
        { ..model, last_msg: "ERROR: invalid_seed" }
    } else {
        fresh = new_match(norm_seed(seed), model.viewer)
        { ..fresh, last_msg: "NEW match ${fresh.last_msg}" }
    }
}

fail : Model, Str -> Model
fail = |model, why| { ..model, last_msg: "ERROR: ${why}" }

## One move by the solver, written the way it is kept in the move list. An
## accepted move is appended to the list, so a snapshot can replay it.
act : Model, Str -> Model
act = |model, text| {
    words = canon_words(Str.split_on(text, " "))
    if model.viewer != "p1" {
        fail(model, "only_p1_draws")
    } else if List.len(model.moves) >= max_moves {
        fail(model, "match_too_long")
    } else if arg(words, 0) != "link" and List.len(words) != 1 {
        fail(model, "too_many_args")
    } else if arg(words, 0) == "link" and List.len(words) > 4 {
        fail(model, "too_many_args")
    } else {
        moved = match arg(words, 0) {
            "link" => do_link(model, arg(words, 1), arg(words, 2), arg(words, 3))
            "reset" => do_reset(model)
            "check" => do_check(model)
            "hint" => do_hint(model)
            "undo" => do_undo(model)
            "next" => do_next(model)
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else if arg(words, 0) == "check" or arg(words, 0) == "next" or arg(words, 0) == "undo" or (arg(words, 0) == "reset" and model.phase != "draw") {
            { ..moved, moves: List.append(model.moves, Str.join_with(words, " ")) }
        } else {
            { ..moved, moves: List.append(model.moves, Str.join_with(words, " ")), history: List.append(model.history, { right: model.right, down: model.down }) }
        }
    }
}

spot : Model, U64 -> Str
spot = |model, i| "row ${U64.to_str(i / model.cols)} col ${U64.to_str(i % model.cols)}"

edge_name : Model, U64 -> Str
edge_name = |model, k| "${spot(model, k / 2)} ${if k % 2 == 0 { "right" } else { "down" }}"

## After a change to the lines: solved when every rule holds.
settle : Model, Str -> Model
settle = |model, said| {
    if solved_now(model) {
        done = log({ ..model, phase: "done", counted: Bool.True, solved: model.solved + (if model.counted { 0 } else { 1 }) }, "puzzle ${U64.to_str(model.puzzle)} solved")
        { ..done, last_msg: "${said} SOLVED puzzle ${U64.to_str(model.puzzle)} score=${U64.to_str(score(done))} grade=${grade(done)} say next" }
    } else {
        { ..model, last_msg: said }
    }
}

## The edge from a cell in a direction, or none.
edge_of : Model, U64, U64, Str -> U64
edge_of = |model, r, c, dir| {
    i = r * model.cols + c
    if r >= model.rows or c >= model.cols {
        9999
    } else {
        k = match dir {
            "right" => i * 2
            "r" => i * 2
            "e" => i * 2
            "east" => i * 2
            "down" => i * 2 + 1
            "d" => i * 2 + 1
            "s" => i * 2 + 1
            "south" => i * 2 + 1
            "left" => if c > 0 { (i - 1) * 2 } else { 9999 }
            "l" => if c > 0 { (i - 1) * 2 } else { 9999 }
            "w" => if c > 0 { (i - 1) * 2 } else { 9999 }
            "west" => if c > 0 { (i - 1) * 2 } else { 9999 }
            "up" => if r > 0 { (i - model.cols) * 2 + 1 } else { 9999 }
            "u" => if r > 0 { (i - model.cols) * 2 + 1 } else { 9999 }
            "n" => if r > 0 { (i - model.cols) * 2 + 1 } else { 9999 }
            "north" => if r > 0 { (i - model.cols) * 2 + 1 } else { 9999 }
            _ => 9998
        }
        if k == 9998 or k == 9999 { k } else if real_edge(model, k) { k } else { 9999 }
    }
}

do_link : Model, Str, Str, Str -> Model
do_link = |model, row_text, col_text, dir| {
    r = RocText.digits_u64_or(row_text, 12, 9999)
    c = RocText.digits_u64_or(col_text, 12, 9999)
    k = edge_of(model, r, c, dir)
    if model.phase == "lost" {
        fail(model, "puzzle_lost_say_reset_or_next")
    } else if model.phase != "draw" {
        fail(model, "solved_say_next")
    } else if r >= model.rows or c >= model.cols {
        fail(model, "not_a_cell")
    } else if k == 9998 {
        fail(model, "bad_direction")
    } else if k == 9999 {
        fail(model, "off_board")
    } else {
        flipped = flip_edge(model, k)
        said = if has_edge(flipped, k) { "LINK ${edge_name(model, k)}" } else { "ERASE ${edge_name(model, k)}" }
        closed = loop_cells(flipped) > loop_cells(model)
        strike = model.rules == 2 and has_edge(flipped, k) and !(solved_now(flipped)) and (branch_count(flipped) > branch_count(model) or closed)
        struck = { ..flipped, strikes: flipped.strikes + (if strike { 1 } else { 0 }) }
        if strike and struck.strikes >= strike_limit(struck) {
            gone = log({ ..struck, phase: "lost", lost: struck.lost + 1 }, "puzzle ${U64.to_str(struck.puzzle)} lost")
            { ..gone, last_msg: "${said} STRIKE ${U64.to_str(gone.strikes)}/${U64.to_str(strike_limit(gone))} LOST puzzle ${U64.to_str(gone.puzzle)} score=${U64.to_str(score(gone))} say reset to retry or next" }
        } else if strike {
            settle(struck, "${said} STRIKE ${U64.to_str(struck.strikes)}/${U64.to_str(strike_limit(struck))} DANGER branch or closed wrong loop")
        } else {
            settle(struck, said)
        }
    }
}

## Erase every line, preserving the setup: same seed, puzzle, pearls,
## tally, hints taken and strikes (no refund). From done/lost it retries
## the same puzzle with strikes cleared; a re-solve is not double-counted.
do_reset = |model| {
    size = model.rows * model.cols
    retry = model.phase != "draw"
    { ..model, right: List.repeat(Bool.False, size), down: List.repeat(Bool.False, size), phase: "draw", strikes: if retry { 0 } else { model.strikes }, last_msg: "RESET" }
}

do_check : Model -> Model
do_check = |model| {
    cells = cells_of(model)
    met = List.len(List.keep_if(pearls(model), |i| pearl_met(model, i)))
    ends = List.len(List.keep_if(cells, |i| degree(model, i) == 1))
    branches = List.len(List.keep_if(cells, |i| degree(model, i) > 2))
    { ..model, last_msg: "CHECK ${U64.to_str(met)} of ${U64.to_str(List.len(pearls(model)))} pearls met; ${U64.to_str(ends)} dead ends; ${U64.to_str(branches)} branches; strikes ${U64.to_str(model.strikes)}/${U64.to_str(strike_limit(model))}; hints ${U64.to_str(model.hints_puzzle)}/${U64.to_str(hint_limit(model))}" }
}

do_hint : Model -> Model
do_hint = |model| {
    edges = all_edges(model)
    extra = List.keep_if(edges, |k| has_edge(model, k) and !(wanted_edge(model, k)))
    missing = List.keep_if(edges, |k| !(has_edge(model, k)) and wanted_edge(model, k))
    if model.phase == "lost" {
        fail(model, "puzzle_lost_say_reset_or_next")
    } else if model.phase != "draw" {
        fail(model, "solved_say_next")
    } else if model.hints_puzzle >= hint_limit(model) {
        fail(model, "hint_limit_reached")
    } else {
        match List.first(extra) {
            Ok(k) => {
                flipped = flip_edge(model, k)
                hinted = log({ ..flipped, hints: model.hints + 1, hints_puzzle: model.hints_puzzle + 1 }, "hint: erase ${edge_name(model, k)}")
                settle(hinted, "HINT erase ${edge_name(model, k)}")
            }
            Err(_) => {
                k = List.first(missing) ?? 0
                flipped = flip_edge(model, k)
                hinted = log({ ..flipped, hints: model.hints + 1, hints_puzzle: model.hints_puzzle + 1 }, "hint: link ${edge_name(model, k)}")
                settle(hinted, "HINT link ${edge_name(model, k)}")
            }
        }
    }
}

do_next : Model -> Model
do_next = |model| if model.phase == "draw" { fail(model, "puzzle_in_progress") } else { deal(model) }

## Take back the last link, reset or hint (a hint still counts).
do_undo : Model -> Model
do_undo = |model| {
    if model.phase == "lost" {
        fail(model, "puzzle_lost_say_reset_or_next")
    } else if model.phase != "draw" {
        fail(model, "solved_say_next")
    } else {
        match List.last(model.history) {
            Err(_) => fail(model, "nothing_to_undo")
            Ok(prev) => {
                undone = { ..model, right: prev.right, down: prev.down, history: List.take_first(model.history, List.len(model.history) - 1) }
                { ..undone, last_msg: "UNDO score=${U64.to_str(score(undone))}" }
            }
        }
    }
}

## Live arcade score: 100 a pearl met, 25 off a dead end, 50 off a
## branch, 150 off a hint this puzzle, 100 off a strike, and a solve
## bonus that escalates with the puzzle number.
score : Model -> U64
score = |model| {
    met = List.len(List.keep_if(pearls(model), |i| pearl_met(model, i)))
    ends = List.len(List.keep_if(cells_of(model), |i| degree(model, i) == 1))
    gain = met * 100 + if model.phase == "done" { 500 + (model.puzzle - 1) * 100 } else { 0 }
    loss = ends * 25 + branch_count(model) * 50 + model.hints_puzzle * 150 + model.strikes * 100
    if gain > loss { gain - loss } else { 0 }
}

grade : Model -> Str
grade = |model| {
    cost = model.hints_puzzle + model.strikes
    if cost == 0 { "S" } else if cost <= 2 { "A" } else if cost <= 5 { "B" } else { "C" }
}


# --- Projection ----------------------------------------------------------------

glyph : Model, U64 -> Str
glyph = |model, i| {
    clue = List.get(model.clues, i) ?? 46
    if clue == 111 { "o" } else if clue == 42 { "*" } else if degree(model, i) > 0 { "+" } else { "." }
}

## A cell and the line to its right.
cell_text : Model, U64 -> Str
cell_text = |model, i| {
    joint = if i % model.cols + 1 < model.cols { if has_edge(model, i * 2) { "--" } else { "  " } } else { "" }
    "${glyph(model, i)}${joint}"
}

## The board at double size: cells with the lines between them.
grid_lines : Model -> List(Str)
grid_lines = |model| {
    header = Str.join_with(List.map(RocList.indices(model.cols), |c| RocText.pad_left(U64.to_str(c), 2)), " ")
    cell_row = |r| "${RocText.pad_left(U64.to_str(r), 2)}  ${Str.join_with(List.map(RocList.indices(model.cols), |col| cell_text(model, r * model.cols + col)), "")}"
    gap_row = |r| "    ${Str.join_with(List.map(RocList.indices(model.cols), |c| if has_edge(model, (r * model.cols + c) * 2 + 1) { "|  " } else { "   " }), "")}"
    rows_drawn = flat_map(RocList.indices(model.rows), |r| if r + 1 < model.rows { [cell_row(r), gap_row(r)] } else { [cell_row(r)] })
    List.prepend(rows_drawn, "   ${header}")
}

tally : Model -> Str
tally = |model| "solved ${U64.to_str(model.solved)}, lost ${U64.to_str(model.lost)}, hints ${U64.to_str(model.hints)} (${U64.to_str(model.hints_puzzle)}/${U64.to_str(hint_limit(model))} this puzzle), strikes ${U64.to_str(model.strikes)}/${U64.to_str(strike_limit(model))}"

## The lines anyone may see: the pearls, the lines drawn and the tally.
projection : Model -> List(Str)
projection = |model| {
    drawn_count = List.len(List.keep_if(all_edges(model), |k| has_edge(model, k)))
    state = if model.phase == "done" { "solved; say next for another puzzle" } else if model.phase == "lost" { "lost; say reset to retry or next to skip" } else { "${U64.to_str(drawn_count)} lines drawn" }
    goal = "GOAL: one loop through every pearl (white o straight with a turn beside it; black * turns with straight runs beside it); solve puzzle ${U64.to_str(model.puzzle)}"
    danger = "DANGER: a branch or a closed wrong loop is a strike (${U64.to_str(model.strikes)}/${U64.to_str(strike_limit(model))} loses); hints ${U64.to_str(model.hints_puzzle)}/${U64.to_str(hint_limit(model))}; undo/reset never refund hints or strikes"
    List.concat(List.concat([goal, danger, "puzzle ${U64.to_str(model.puzzle)}: ${state}", "tally: ${tally(model)} score=${U64.to_str(score(model))}"], grid_lines(model)), ["[Hint] [Check] [Undo] [Reset] [Next]"])
}

status_line : Model -> Str
status_line = |model| "MASYU viewer=${model.viewer} puzzle=${U64.to_str(model.puzzle)} level=${U64.to_str(model.puzzle)} board=${U64.to_str(model.rows)}x${U64.to_str(model.cols)} phase=${model.phase} solved=${U64.to_str(model.solved)} lost=${U64.to_str(model.lost)} hints=${U64.to_str(model.hints)} hints_puzzle=${U64.to_str(model.hints_puzzle)}/${U64.to_str(hint_limit(model))} strikes=${U64.to_str(model.strikes)}/${U64.to_str(strike_limit(model))} score=${U64.to_str(score(model))}"

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    root = Ui.document([
        Ui.page("Masyu", [
            Ui.heading(1, "Masyu as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Board", [Ui.list("unordered", List.map(projection(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("masyu", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Masyu", root, [
        Ui.action("check", "check", "Check"),
        Ui.action("hint", "hint", "Hint"),
        Ui.action("undo", "undo", "Undo"),
        Ui.action("reset", "reset", "Reset"),
        Ui.action("next", "next", "Next"),
        Ui.action("new", "new 1", "New"),
        Ui.action("help", "help", "Help"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

hex_digit : U64 -> U8
hex_digit = |v| List.get(Str.to_utf8("0123456789abcdef"), v) ?? 48

## Records carry the pearls, the lines drawn, the tally and the journal,
## never the loop that hints follow.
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
    { key: "app_id", value: RocJson.String("masyu") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "puzzle", value: num(model.puzzle) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "rows", value: num(model.rows) },
    { key: "cols", value: num(model.cols) },
    { key: "pearls", value: RocJson.Array(List.map(RocList.indices(model.rows), |r| RocJson.String(RocText.text_of(List.sublist(model.clues, { start: r * model.cols, len: model.cols }))))) },
    { key: "lines", value: RocJson.Array(List.map(RocList.indices(model.rows), |r| RocJson.String(RocText.text_of(List.map(RocList.indices(model.cols), |c| hex_digit(bits(model, r * model.cols + c))))))) },
    { key: "solved", value: num(model.solved) },
    { key: "lost", value: num(model.lost) },
    { key: "hints", value: num(model.hints) },
    { key: "hints_puzzle", value: num(model.hints_puzzle) },
    { key: "hint_limit", value: num(hint_limit(model)) },
    { key: "strikes", value: num(model.strikes) },
    { key: "strike_limit", value: num(strike_limit(model)) },
    { key: "score", value: num(score(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("masyu") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if model.phase == "done" { "solved" } else if model.phase == "lost" { "lost" } else { "in_progress" }) },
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
id_raw_snapshot = |model| RocJson.encode_or(RocJson.Object(List.concat([
    { key: "v", value: RocJson.String("MASYU-1") },
    { key: "seed", value: num(model.seed) },
    { key: "moves", value: RocJson.from_strings(model.moves) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
], if model.rules == 2 { [{ key: "rules", value: num(2) }] } else { [] })), "{}")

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
        if RocJson.get_string_or(obj, "v", "") != "MASYU-1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            moves = RocJson.get_strings_or(obj, "moves", [])
            steps = RocJson.get_u64_or(obj, "steps", 0)
            rules = RocJson.get_u64_or(obj, "rules", 1)
            if seed == 0 or seed >= 1000000007 or List.len(moves) > max_moves or !(List.any(viewers, |v| v == viewer)) or (rules != 1 and rules != 2) {
                init(0)
            } else {
                played = List.fold(moves, { ..new_match(seed, "p1"), rules: rules }, replay)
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

## The link commands that draw the loop hints follow.
loop_lines : Model -> List(Str)
loop_lines = |model| List.map(List.keep_if(all_edges(model), |k| wanted_edge(model, k)), |k| {
    i = k / 2
    "link ${U64.to_str(i / model.cols)} ${U64.to_str(i % model.cols)} ${if k % 2 == 0 { "right" } else { "down" }}"
})

## Link commands for the solution lines not yet drawn.
finish_lines : Model -> List(Str)
finish_lines = |model| List.map(List.keep_if(all_edges(model), |k| wanted_edge(model, k) and !(has_edge(model, k))), |k| {
    i = k / 2
    "link ${U64.to_str(i / model.cols)} ${U64.to_str(i % model.cols)} ${if k % 2 == 0 { "right" } else { "down" }}"
})

## A puzzle with its hint loop drawn.
drawn : Model -> Model
drawn = |model| List.fold(all_edges(model), model, |m, k| if wanted_edge(m, k) { flip_edge(m, k) } else { m })

# Every stored puzzle, in every flip, has a loop that meets all its rules,
# and every pearl sits on it.
expect List.all(RocList.indices(24), |s| {
    m = init(s + 1)
    d = drawn(m)
    solved_now(d) and List.all(cells_of(m), |i| bits(d, i) == (List.get(m.solution, i) ?? 99))
    and List.len(pearls(m)) >= 6
})
expect List.len(puzzles) == 6 and List.all(puzzles, |p| List.len(p.clues) == List.len(p.loop))

# Flips swap the line bits with the board.
expect swap_bits(right_bit + down_bit, right_bit, left_bit) == left_bit + down_bit and swap_bits(up_bit, up_bit, down_bit) == down_bit and swap_bits(5, 1, 4) == 5

# Deals: the same seed deals the same puzzle, with no lines drawn.
expect {
    m = init(42)
    m.puzzle == 1 and m.phase == "draw" and init(42).clues == m.clues and init(42).solution == m.solution
    and Str.starts_with(m.last_msg, "DEAL puzzle 1") and List.all(all_edges(m), |k| !(has_edge(m, k)))
    and List.len(List.keep_if(RocList.indices(12), |s| init(s + 1).clues != init(s + 2).clues)) > 0
}

# Linking and erasing lines, and reset.
expect {
    m = init(5)
    a = run(m, ["link 1 1 right"])
    b = run(a, ["link 1 2 l"])
    c = run(a, ["link 1 1 down", "link 2 1 up"])
    d = run(a, ["link 2 2 up", "reset"])
    a.last_msg == "LINK row 1 col 1 right" and has_edge(a, (1 * m.cols + 1) * 2) and degree(a, 1 * m.cols + 2) == 1
    and b.last_msg == "ERASE row 1 col 1 right" and !(has_edge(b, (1 * m.cols + 1) * 2))
    and degree(c, 1 * m.cols + 1) == 1 and List.len(c.moves) == 3
    and d.last_msg == "RESET" and List.all(all_edges(d), |k| !(has_edge(d, k))) and List.len(d.moves) == 3
}

# Refusals leave the puzzle as it was.
expect {
    m = init(5)
    run(m, ["link 0 0 up"]).last_msg == "ERROR: off_board"
    and run(m, ["link 0 0 left"]).last_msg == "ERROR: off_board"
    and run(m, ["link 0 ${U64.to_str(m.cols - 1)} right"]).last_msg == "ERROR: off_board"
    and run(m, ["link ${U64.to_str(m.rows - 1)} 0 down"]).last_msg == "ERROR: off_board"
    and run(m, ["link 0 0 sideways"]).last_msg == "ERROR: bad_direction"
    and run(m, ["link 99 0 down"]).last_msg == "ERROR: not_a_cell"
    and run(m, ["link x 0 down"]).last_msg == "ERROR: not_a_cell"
    and run(m, ["next"]).last_msg == "ERROR: puzzle_in_progress"
    and run(m, ["as spectator", "link 1 1 right"]).last_msg == "ERROR: only_p1_draws"
    and run(m, ["as bob"]).last_msg == "ERROR: invalid_viewer"
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed"
    and run(m, ["frob"]).last_msg == "ERROR: unknown_command frob"
    and run(m, ["link 0 0 up", "next"]).moves == []
}

# Check counts pearls met, dead ends and branches.
expect {
    m = init(7)
    t = run(m, ["link 1 1 right", "link 1 1 down", "link 1 1 left", "check"])
    full = run(drawn(m), ["check"])
    has_text(run(m, ["check"]).last_msg, "CHECK 0 of ${U64.to_str(List.len(pearls(m)))} pearls met; 0 dead ends; 0 branches; strikes 0/3; hints 0/5")
    and has_text(t.last_msg, "3 dead ends; 1 branches")
    and has_text(full.last_msg, "CHECK ${U64.to_str(List.len(pearls(m)))} of ${U64.to_str(List.len(pearls(m)))} pearls met; 0 dead ends; 0 branches")
}

# Drawing the loop by hand solves the puzzle, and next deals another.
expect {
    m = init(9)
    s = run(m, loop_lines(m))
    nxt = run(s, ["next"])
    s.phase == "done" and s.solved == 1 and has_text(s.last_msg, "SOLVED puzzle 1") and s.hints == 0
    and run(s, ["link 0 0 right"]).last_msg == "ERROR: solved_say_next"
    and run(s, ["hint"]).last_msg == "ERROR: solved_say_next"
    and run(s, ["reset"]).phase == "draw"
    and nxt.puzzle == 2 and nxt.phase == "draw" and nxt.solved == 1 and List.all(all_edges(nxt), |k| !(has_edge(nxt, k)))
}

# Solving checks the rules, not the hint loop.
expect {
    m = init(9)
    blind = { ..m, solution: List.repeat(0, List.len(m.solution)) }
    run(blind, loop_lines(m)).phase == "done"
}

# A loop that misses a pearl, or two loops, does not solve.
expect {
    m = init(11)
    box = run({ ..m, clues: List.repeat(46, List.len(m.clues)) }, ["link 0 0 right", "link 0 1 down", "link 1 1 left", "link 1 0 up"])
    two = run({ ..m, clues: List.repeat(46, List.len(m.clues)) }, ["link 0 0 right", "link 0 1 down", "link 1 1 left", "link 3 3 right", "link 3 4 down", "link 4 4 left", "link 4 3 up", "link 1 0 up"])
    box.phase == "done" and two.phase == "draw" and loop_length(two, 0) == 4
    and run(m, ["link 0 0 right", "link 0 1 down", "link 1 1 left", "link 1 0 up"]).phase == "draw"
}

# Hints erase wrong lines first, then draw the rest, and finish the puzzle.
expect {
    m = init(13)
    wrong = List.first(List.keep_if(all_edges(m), |k| !(wanted_edge(m, k)))) ?? 0
    bad = flip_edge(m, wrong)
    h = run(bad, ["hint"])
    capped = run(m, List.repeat("hint", 80))
    finished = run(m, loop_lines(m))
    !(has_edge(h, wrong)) and has_text(h.last_msg, "HINT erase") and h.hints == 1
    and capped.hints_puzzle == 5 and capped.last_msg == "ERROR: hint_limit_reached" and capped.phase == "draw"
    and finished.phase == "done" and finished.hints == 0
}

# Records and views show pearls and lines, never the hint loop.
expect {
    m = run(init(15), ["hint", "hint"])
    r = records(m)
    has_text(r, "\"app_id\":\"masyu\"") and has_text(r, "\"pearls\"") and has_text(r, "\"lines\"") and !(has_text(r, "solution")) and !(has_text(r, "loop"))
    and has_text(view(m), "Masyu") and has_text(stdio_view(m), "MASYU viewer=p1 puzzle=1") and has_text(stdio_view(m), "2 lines drawn")
}

# Snapshots restore at every step and the restored puzzle finishes.
expect {
    m = init(23)
    lines = ["link 1 1 right", "hint", "check", "link 0 0 up", "as spectator", "as p1", "link 1 1 right", "reset", "hint", "hint"]
    walked = List.fold(lines, { model: m, ok: Bool.True }, |acc, line| {
        nxt = run(acc.model, [line])
        { model: nxt, ok: acc.ok and restore(snapshot(nxt)) == nxt }
    })
    back = restore(snapshot(walked.model))
    done = run(back, finish_lines(back))
    walked.ok and back.seed == 23 and done.phase == "done" and run(done, ["next"]).puzzle == 2
}

# A bad snapshot gives a fresh match.
expect restore("junk") == init(0) and restore("junk").seed == 1
expect restore("{\"v\":\"MASYU-1\",\"seed\":5,\"moves\":[\"link 0 0 up\"],\"viewer\":\"p1\"}") == init(0)
expect restore("{\"v\":\"MASYU-1\",\"seed\":5,\"moves\":[],\"viewer\":\"bob\"}") == init(0)

# Commands: help, quit, new.
expect {
    m = init(3)
    has_text(run(m, ["help"]).last_msg, "COMMANDS") and run(m, ["quit"]).last_msg == "BYE masyu"
    and run(m, ["new 77"]).seed == 77 and Str.starts_with(run(m, ["new 77"]).last_msg, "NEW match DEAL")
    and run(m, ["", "help"]).steps == 1
}

# Arcade layer: live score, undo, button row; undo replays from a snapshot.
expect {
    m = init(15)
    h = run(m, ["hint"])
    u = run(h, ["undo"])
    score(m) == 0
    and u.right == m.right
    and u.down == m.down
    and u.hints == 1
    and run(m, ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and List.any(projection(m), |l| l == "[Hint] [Check] [Undo] [Reset] [Next]")
    and restore(snapshot(u)) == u
}

# Button labels verbatim, case, aliases, extra args, spectator gates.
expect {
    m = init(5)
    a = run(m, ["[Hint]"])
    b = run(m, ["LINK 1 1 RIGHT", "link 1 2 West"])
    a.hints == 1 and a.moves == ["hint"]
    and b.last_msg == "ERASE row 1 col 1 right" and b.moves == ["link 1 1 right", "link 1 2 left"]
    and run(m, ["[CHECK]"]).last_msg == run(m, ["c"]).last_msg
    and run(m, ["Next puzzle"]).last_msg == "ERROR: puzzle_in_progress"
    and run(m, ["New match"]).seed == 1
    and run(m, ["new"]).seed == 1
    and has_text(run(m, ["HELP"]).last_msg, "GOAL")
    and run(m, ["q"]).last_msg == "BYE masyu"
    and run(m, ["hint please"]).last_msg == "ERROR: too_many_args"
    and run(m, ["link 1 1 right extra"]).last_msg == "ERROR: too_many_args"
    and run(m, [""]).last_msg == "ERROR: empty_command"
    and run(m, ["as Spectator", "new 9"]).last_msg == "ERROR: only_p1_draws"
    and run(m, ["as Spectator", "as P1", "draw 1 1 east"]).last_msg == "LINK row 1 col 1 right"
    and List.any(projection(m), |l| Str.starts_with(l, "GOAL:"))
    and List.any(projection(m), |l| Str.starts_with(l, "DANGER:"))
}

# Win to completion: grade, escalating bonus/limits, next escalates.
expect {
    m = init(9)
    s = run(m, loop_lines(m))
    nxt = run(s, ["next"])
    s.phase == "done" and has_text(s.last_msg, "grade=S") and score(s) >= 500
    and nxt.puzzle == 2 and nxt.hints_puzzle == 0 and nxt.strikes == 0
    and hint_limit(m) == 5 and hint_limit({ ..m, puzzle: 3 }) == 4 and hint_limit({ ..m, puzzle: 5 }) == 3
    and strike_limit(m) == 3 and strike_limit({ ..m, puzzle: 4 }) == 2
    and run(run(s, ["reset"]), loop_lines(m)).solved == 1
}

# Lose to completion: three branch strikes, no refund, reset/next exits.
expect {
    m = init(5)
    hit = ["link 1 1 right", "link 1 1 down", "link 1 1 left"]
    one = run(m, hit)
    lost = run(one, ["link 1 1 left", "link 1 1 left", "link 1 1 left", "link 1 1 left"])
    retry = run(lost, ["reset"])
    one.strikes == 1 and has_text(one.last_msg, "STRIKE 1/3")
    and run(one, ["reset"]).strikes == 1
    and run(one, ["undo"]).strikes == 1
    and lost.phase == "lost" and lost.lost == 1 and has_text(lost.last_msg, "LOST puzzle 1")
    and run(lost, ["link 0 0 right"]).last_msg == "ERROR: puzzle_lost_say_reset_or_next"
    and run(lost, ["hint"]).last_msg == "ERROR: puzzle_lost_say_reset_or_next"
    and retry.phase == "draw" and retry.puzzle == 1 and retry.clues == m.clues and retry.strikes == 0
    and run(lost, ["next"]).puzzle == 2
    and restore(snapshot(lost)) == lost
}

# Hint cap is not refunded by undo or reset; reset preserves setup.
expect {
    m = init(13)
    capped = run(m, List.repeat("hint", 5))
    capped.hints_puzzle == 5
    and run(capped, ["undo"]).hints_puzzle == 5
    and run(capped, ["reset"]).hints_puzzle == 5
    and run(capped, ["reset"]).clues == m.clues
    and run(capped, ["reset"]).seed == m.seed
    and run(m, ["new 1000000007"]).seed == 1
    and restore(snapshot(run(m, ["new 1000000007"]))).seed == 1
}

# Legacy snapshots (no rules field) replay unlimited and stay legacy;
# new snapshots carry the additive rules field.
expect {
    legacy = restore("{\"v\":\"MASYU-1\",\"seed\":5,\"moves\":[\"hint\",\"hint\",\"hint\",\"hint\",\"hint\",\"hint\",\"hint\",\"hint\"],\"viewer\":\"p1\",\"steps\":8,\"last_msg\":\"x\"}")
    legacy.rules == 1 and legacy.hints == 8 and !(has_text(snapshot(legacy), "rules"))
    and has_text(snapshot(init(5)), "\"rules\":2")
    and restore(snapshot(init(5))) == init(5)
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
