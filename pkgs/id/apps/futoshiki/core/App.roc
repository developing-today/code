import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocList
import lib.RocText
import kit.Panel
import primitives.Cohort

## futoshiki: 5x5 Futoshiki with seeded deals that each have one solution.
##
## Pure and deterministic: the seed picks a puzzle from the bank and one of
## sixteen ways to show it (the eight rotations and reflections, each with
## the digits as they are or turned around, 1 for 5 and 2 for 4, which turns
## every sign around too). Each bank puzzle has exactly one solution, checked
## when the bank was built and again by the tests below.
##
## - Fill every cell with a digit from 1 to 5 so that each row and each
##   column holds each digit once.
## - A sign between two cells says which of them holds the larger digit.
## - Given digits stay fixed. Pencil marks note the digits a cell might hold.
## - A placement that breaks a rule is allowed and shown as a conflict; the
##   puzzle is solved when every cell is filled and nothing conflicts.
## - Illegal commands (a given cell, a digit out of range, any change after
##   the puzzle is solved) are refused with a reason and change nothing,
##   not even the step counter. The Buttons row and the default-controls
##   deck list exactly the no-argument commands that are live in the
##   current state, spelled as they are typed.
## - Arcade run: a move budget that tightens as the level rises, at most
##   three hints, a score and an S-F grade. Solving banks the score and
##   levels up; losing eases the level on retry. Restart keeps the hints
##   taken and costs a restart penalty, and `new` abandons the puzzle
##   (banked total kept, level eased, restart penalty carried), so neither
##   replays a seed for a clean grade.

Pair : { big : U64, small : U64 }

Puzzle : { clues : List(Str), solution : Str }

Model : {
    seed : U64,
    puzzle : U64,
    transform : U64,
    givens : List(U64),
    solution : List(U64),
    greater : List(Pair),
    cells : List(U64),
    pencils : List(U64),
    moves : U64,
    hints : U64,
    history : List(Str),
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    level : U64,
    total : U64,
    restarts : U64,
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

size : U64
size = 5

cell_count : U64
cell_count = 25

max_seed : U64
max_seed = 1000000

max_journal : U64
max_journal = 200

max_hints : U64
max_hints = 3

## Caps that keep every reachable state inside the snapshot bounds.
max_level : U64
max_level = 999

max_total : U64
max_total = 10000000

max_restarts : U64
max_restarts = 10000

max_steps : U64
max_steps = 1000000

cap : U64, U64 -> U64
cap = |n, limit| if n > limit { limit } else { n }

## ---- puzzle bank -----------------------------------------------------------

## Each puzzle is nine lines: rows of cells (`.` empty, or a given digit)
## with `<` or `>` between neighbours, and lines between the rows with `v`
## (the upper cell is larger) or `^` (the lower cell is larger) under a
## cell. Every puzzle was made from a random Latin square by dropping
## givens and then signs while an exhaustive search still found exactly one
## solution.
bank : List(Puzzle)
bank = [
    { clues: [".>. . . .", "  v v    ", ". . . . .", "      ^  ", ". . . .<.", "         ", ".<. .<. .", "        ^", ". .<.>.<."], solution: "3245151324132454513224513" },
    { clues: [". . . . .", "  ^   ^  ", ". .<. .<.", "         ", ". . . . .", "  ^ v   v", ". . . . .", "^        ", ". .<.>. ."], solution: "4321514523213543514252431" },
    { clues: [".>. . . .", "        v", ". . .>. .", "^   ^    ", ". . . . .", "^ v ^    ", ". . . . .", "         ", ". . .<. ."], solution: "3124515324234514251354132" },
    { clues: [". . . . .", "  v      ", ". . . .>.", "  ^   ^  ", ". . .>. .", "         ", ". . . .>.", "  ^      ", ". .<. . ."], solution: "2514353421145323125442315" },
    { clues: [". . .>.<.", "      v  ", ".<. . .>.", "    ^    ", ". . . . .", "         ", ".>. . . .", "         ", ". .<. . ."], solution: "1243545321245135314231254" },
    { clues: [".>. . . .", "  v v   ^", ". . . . .", "    v    ", ". .<. . .", "        ^", ". . .>. .", "^ ^      ", ". . . . ."], solution: "4352112453512342431535142" },
    { clues: [".>. . . .", "v        ", ".>. . . .", "    ^    ", ".>. . . .", "    ^    ", ". . . . .", "v        ", ". .<.<. ."], solution: "4152332145542312531413452" },
    { clues: [". .<. . .", "      ^ v", ".>. . . .", "        ^", ". .<. . .", "        ^", ". . . . .", "    v    ", ". . .>. ."], solution: "2451353142312541243545321" },
    { clues: [". . . . .", "v       ^", ".>.>. . .", "      v  ", ".<.<. . .", "      v  ", ".>. . . .", "    v   v", ". . .<.>."], solution: "5341232154245314132515243" },
    { clues: [". . . . .", "         ", ". . . .<.", "  v      ", ". . . . .", "^ v     ^", ".<. . . .", "        ^", ". . .>. ."], solution: "5234145213145322315431425" },
]

## ---- deal --------------------------------------------------------------------

init : U64 -> Model
init = |seed| deal(norm_seed(seed))

## Seeds run from 1 to 1000000; any seed maps onto one of them.
norm_seed : U64 -> U64
norm_seed = |seed| if seed == 0 { 1 } else { (seed - 1) % max_seed + 1 }

## The seed picks the puzzle and how it is shown.
deal : U64 -> Model
deal = |seed| deal_run(seed, 1, 0)

## Deal a seed inside a run: `next` carries the level and banked score in.
deal_run : U64, U64, U64 -> Model
deal_run = |seed, level, total| {
    puzzle = seed % List.len(bank)
    transform = (seed / List.len(bank)) % 16
    fresh = { ..setup(seed, puzzle, transform), level: level, total: total }
    logged = log(fresh, "puzzle ${U64.to_str(puzzle + 1)} view ${U64.to_str(transform + 1)} level ${U64.to_str(level)}")
    { ..logged, last_msg: "NEW puzzle ${U64.to_str(puzzle + 1)}, view ${U64.to_str(transform + 1)} level=${U64.to_str(level)} moves_left=${U64.to_str(move_budget(level))}" }
}

## Moves allowed before the run is lost; each level tightens the budget.
move_budget : U64 -> U64
move_budget = |level| if level >= 7 { 28 } else { 48 - 3 * level }

moves_left : Model -> U64
moves_left = |model| if model.moves >= move_budget(model.level) { 0 } else { move_budget(model.level) - model.moves }

lost : Model -> Bool
lost = |model| !solved(model) and model.moves >= move_budget(model.level)

setup : U64, U64, U64 -> Model
setup = |seed, puzzle, transform| {
    base = List.get(bank, puzzle) ?? { clues: [], solution: "" }
    givens = shown(read_givens(base.clues), transform)
    {
        seed: seed,
        puzzle: puzzle,
        transform: transform,
        givens: givens,
        solution: shown(digits_of(base.solution), transform),
        greater: shown_pairs(read_pairs(base.clues), transform),
        cells: givens,
        pencils: List.map(RocList.indices(cell_count), |_| 0),
        moves: 0,
        hints: 0,
        history: [],
        journal: [],
        steps: 0,
        last_msg: "",
        level: 1,
        total: 0,
        restarts: 0,
        difficulty: "normal",
    }
}

## The given digits of a bank puzzle, 0 for an empty cell.
read_givens : List(Str) -> List(U64)
read_givens = |clues| List.map(RocList.indices(cell_count), |i| digit_value(byte_at(clues, (i / size) * 2, (i % size) * 2)))

## The signs of a bank puzzle as pairs of cells, larger first.
read_pairs : List(Str) -> List(Pair)
read_pairs = |clues| {
    across = List.fold(RocList.indices(cell_count), [], |acc, i| {
        r = i / size
        c = i % size
        b = byte_at(clues, r * 2, c * 2 + 1)
        if c == size - 1 {
            acc
        } else if b == 62 {
            List.append(acc, { big: i, small: i + 1 })
        } else if b == 60 {
            List.append(acc, { big: i + 1, small: i })
        } else {
            acc
        }
    })
    List.fold(RocList.indices(cell_count), across, |acc, i| {
        r = i / size
        c = i % size
        b = byte_at(clues, r * 2 + 1, c * 2)
        if r == size - 1 {
            acc
        } else if b == 118 {
            List.append(acc, { big: i, small: i + size })
        } else if b == 94 {
            List.append(acc, { big: i + size, small: i })
        } else {
            acc
        }
    })
}

byte_at : List(Str), U64, U64 -> U8
byte_at = |lines, row, col| List.get(Str.to_utf8(List.get(lines, row) ?? ""), col) ?? 32

digit_value : U8 -> U64
digit_value = |b| if b >= 49 and b <= 53 { (b - 48).to_u64() } else { 0 }

digits_of : Str -> List(U64)
digits_of = |text| List.map(Str.to_utf8(text), digit_value)

## The source cell shown at cell `j` under symmetry `t` (0 to 7).
source_cell : U64, U64 -> U64
source_cell = |j, t| {
    r = j / size
    c = j % size
    last = size - 1
    src =
        if t == 1 {
            { r: c, c: last - r }
        } else if t == 2 {
            { r: last - r, c: last - c }
        } else if t == 3 {
            { r: last - c, c: r }
        } else if t == 4 {
            { r: r, c: last - c }
        } else if t == 5 {
            { r: last - r, c: c }
        } else if t == 6 {
            { r: c, c: r }
        } else if t == 7 {
            { r: last - c, c: last - r }
        } else {
            { r: r, c: c }
        }
    src.r * size + src.c
}

## The cell where source cell `i` is shown under symmetry `t`.
shown_cell : U64, U64 -> U64
shown_cell = |i, t| List.fold(RocList.indices(cell_count), 0, |found, j| if source_cell(j, t) == i { j } else { found })

## A digit grid under transform `t`: symmetry `t % 8`, and from 8 up each
## digit d turned into 6 - d.
shown : List(U64), U64 -> List(U64)
shown = |grid, t| List.map(RocList.indices(cell_count), |j| {
    d = at(grid, source_cell(j, t % 8))
    if t >= 8 and d > 0 { 6 - d } else { d }
})

## The signs under transform `t`; turning the digits around turns every sign.
shown_pairs : List(Pair), U64 -> List(Pair)
shown_pairs = |pairs, t| List.map(pairs, |p| {
    big = shown_cell(p.big, t % 8)
    small = shown_cell(p.small, t % 8)
    if t >= 8 { { big: small, small: big } } else { { big: big, small: small } }
})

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
    name = unbracket(cmd.command)
    args = cmd.args
    too_many = |limit| List.len(args) > limit
    usage = |text| { ..model, last_msg: "ERROR: usage ${text}" }
    result = match name {
        "" => { ..model, last_msg: "NOTICE: empty_command type help" }
        "set" => if too_many_for(args, 2, 3) { usage("set <row> <col> <digit>") } else { handle_set(model, args) }
        "s" => if too_many_for(args, 2, 3) { usage("set <row> <col> <digit>") } else { handle_set(model, args) }
        "place" => if too_many_for(args, 2, 3) { usage("set <row> <col> <digit>") } else { handle_set(model, args) }
        "put" => if too_many_for(args, 2, 3) { usage("set <row> <col> <digit>") } else { handle_set(model, args) }
        "clear" => if too_many_for(args, 1, 2) { usage("clear <row> <col>") } else { handle_clear(model, args) }
        "erase" => if too_many_for(args, 1, 2) { usage("clear <row> <col>") } else { handle_clear(model, args) }
        "remove" => if too_many_for(args, 1, 2) { usage("clear <row> <col>") } else { handle_clear(model, args) }
        "pencil" => if too_many_for(args, 2, 3) { usage("pencil <row> <col> <digit>") } else { handle_pencil(model, args) }
        "p" => if too_many_for(args, 2, 3) { usage("pencil <row> <col> <digit>") } else { handle_pencil(model, args) }
        "mark" => if too_many_for(args, 2, 3) { usage("pencil <row> <col> <digit>") } else { handle_pencil(model, args) }
        "note" => if too_many_for(args, 2, 3) { usage("pencil <row> <col> <digit>") } else { handle_pencil(model, args) }
        "hint" => if too_many(0) { usage("hint") } else { handle_hint(model) }
        "undo" => if too_many(0) { usage("undo") } else { handle_undo(model) }
        "u" => if too_many(0) { usage("undo") } else { handle_undo(model) }
        "next" => if too_many(1) or (List.len(args) == 1 and lower(arg(args, 0)) != "puzzle") { usage("next") } else { handle_next(model) }
        "check" => if too_many(0) { usage("check") } else { handle_check(model) }
        "new" => if too_many(1) { usage("new [seed]") } else { handle_new(model, args) }
        "restart" => if too_many(0) { usage("restart") } else { restarted(model) }
        "reset" => if too_many(0) { usage("restart") } else { restarted(model) }
        "giveup" => if too_many(0) { usage("giveup") } else { handle_giveup(model) }
        "forfeit" => if too_many(0) { usage("giveup") } else { handle_giveup(model) }
        "help" => if too_many(0) { usage("help") } else { { ..model, last_msg: help_text } }
        "?" => if too_many(0) { usage("help") } else { { ..model, last_msg: help_text } }
        "quit" => if too_many(0) { usage("quit") } else { { ..model, last_msg: "BYE futoshiki" } }
        "exit" => if too_many(0) { usage("quit") } else { { ..model, last_msg: "BYE futoshiki" } }
        "q" => if too_many(0) { usage("quit") } else { { ..model, last_msg: "BYE futoshiki" } }
        _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(cmd.command)}" }
    }
    ## Only an accepted, state-changing command counts as a step: junk,
    ## refusals and pure queries (help/check/quit) change nothing at all
    ## beyond the message.
    query = name == "" or name == "help" or name == "?" or name == "check" or name == "quit" or name == "exit" or name == "q"
    refused = Str.starts_with(result.last_msg, "ERROR") or Str.starts_with(result.last_msg, "NOTICE")
    if query or refused { result } else { { ..result, steps: cap(result.steps + 1, max_steps) } }
}

## A button label typed verbatim, brackets and all, is the same command.
unbracket : Str -> Str
unbracket = |name| {
    bytes = Str.to_utf8(name)
    if List.len(bytes) >= 3 and List.first(bytes) == Ok(91) and List.last(bytes) == Ok(93) {
        Str.from_utf8(List.drop_first(List.take_first(bytes, List.len(bytes) - 1), 1)) ?? ""
    } else {
        name
    }
}

lower : Str -> Str
lower = |text| Str.from_utf8(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) ?? ""

## Too many arguments for the shape used: `set r2c3 4` takes two, the
## spelled-out `set 2 3 4` three; a trailing argument is never ignored.
too_many_for : List(Str), U64, U64 -> Bool
too_many_for = |args, named_limit, plain_limit| {
    limit = if named_cell(arg(args, 0)) != 99 { named_limit } else { plain_limit }
    List.len(args) > limit
}

## A number argument is digits only: `4x`, `+4` and `4.0` are refused
## loudly instead of being read as 4.
digits_only : Str -> Bool
digits_only = |text| List.len(Str.to_utf8(text)) > 0 and List.all(Str.to_utf8(text), |b| b >= 48 and b <= 57)

num_arg : Str -> U64
num_arg = |text| if digits_only(text) { RocText.digits_u64_or(text, 12, 0) } else { 0 }

help_text : Str
help_text = "GOAL: fill the 5x5 grid, each row/column 1-5 once, obeying every sign, inside the move budget; grade S-F by hints+restarts, a loss is F. COMMANDS: set <row> <col> <digit> (or set r<row>c<col> <digit>) | clear <row> <col> | pencil <row> <col> <digit> | hint (max 3, -150 each, undo/restart do not refund) | undo (counts a move) | check | next (only after a solve; banks score, level up, tighter budget, hints reset) | restart (same seed, hints kept, -200; after a loss the level eases by 1) | new [seed] (abandon this puzzle: banked total kept, level eases by 1, a restart penalty is carried; the same seed is a restart) | giveup (lose now, grade F) | help | quit. The Buttons row lists the live no-argument commands; labels work typed verbatim, e.g. [hint]. Rows and columns are 1 to 5, digits 1 to 5."

## `new` abandons the current puzzle rather than wiping the run: the
## banked total is kept, the level eases by one and a restart penalty is
## carried onto the next puzzle, so cycling seeds cannot shed hints or
## penalties for a clean grade. Asking for the seed already in play is a
## restart. A solved puzzle must be banked with `next` first.
handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = if List.is_empty(args) or lower(arg(args, 0)) == "puzzle" { model.seed % max_seed + 1 } else { num_arg(arg(args, 0)) }
    if seed == 0 or seed > max_seed {
        { ..model, last_msg: "ERROR: invalid_seed 1 to 1000000" }
    } else if solved(model) {
        { ..model, last_msg: "ERROR: solved_say_next" }
    } else if seed == model.seed {
        restarted(model)
    } else {
        fresh = deal_run(seed, eased_level(model), model.total)
        kept = { ..fresh, restarts: cap(model.restarts + 1, max_restarts) }
        { ..kept, last_msg: "ABANDONED ${fresh.last_msg} total_kept=${U64.to_str(model.total)} restarts_carried=${U64.to_str(kept.restarts)}" }
    }
}

## Losing eases the run by one level (never below 1, so the move budget
## grows back by three); winning is what tightens it again.
eased_level : Model -> U64
eased_level = |model| if model.level > 1 { model.level - 1 } else { 1 }

## Restart keeps the setup (seed, banked score) and the hints already
## taken, so learning the grid then restarting cannot farm a clean grade;
## each restart also costs 200 points. After a loss the level eases by
## one; a solved puzzle cannot be restarted away, it must be banked.
restarted : Model -> Model
restarted = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved_say_next" }
    } else {
        level = if lost(model) { eased_level(model) } else { model.level }
        fresh = deal_run(model.seed, level, model.total)
        kept = { ..fresh, hints: model.hints, restarts: cap(model.restarts + 1, max_restarts) }
        { ..kept, last_msg: "RESTART ${fresh.last_msg} hints_kept=${U64.to_str(model.hints)} restarts=${U64.to_str(kept.restarts)}" }
    }
}

handle_giveup : Model -> Model
handle_giveup = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved_say_next" }
    } else if lost(model) {
        { ..model, last_msg: "ERROR: game_over_say_restart_or_new" }
    } else {
        spent = { ..model, moves: move_budget(model.level) }
        logged = log(spent, "gave up")
        { ..logged, last_msg: "GAME OVER gave up score=${U64.to_str(score(spent))} total=${U64.to_str(model.total)} grade=${grade(spent)} say restart (level eases) or new" }
    }
}

## The cell named by 1-based row and column arguments (or one r<row>c<col>
## argument), or 99.
cell_arg : List(Str) -> U64
cell_arg = |args| {
    named = named_cell(arg(args, 0))
    r = num_arg(arg(args, 0))
    c = num_arg(arg(args, 1))
    if named != 99 {
        named
    } else if r >= 1 and r <= size and c >= 1 and c <= size {
        (r - 1) * size + c - 1
    } else {
        99
    }
}

named_cell : Str -> U64
named_cell = |text| {
    bytes = Str.to_utf8(lower(text))
    if List.len(bytes) == 4 and List.get(bytes, 0) == Ok(114) and List.get(bytes, 2) == Ok(99) {
        r = digit_value(List.get(bytes, 1) ?? 0)
        c = digit_value(List.get(bytes, 3) ?? 0)
        if r >= 1 and c >= 1 { (r - 1) * size + c - 1 } else { 99 }
    } else {
        99
    }
}

## Where the digit sits: after r<row>c<col> it is the second argument.
digit_arg : List(Str) -> U64
digit_arg = |args| if named_cell(arg(args, 0)) != 99 { num_arg(arg(args, 1)) } else { num_arg(arg(args, 2)) }

## Why a change to cell `i` is refused, or "".
change_refusal : Model, List(Str), U64 -> Str
change_refusal = |model, args, i| {
    if solved(model) {
        "solved"
    } else if lost(model) {
        "game_over_say_restart_or_new"
    } else if arg(args, 1) == "" and named_cell(arg(args, 0)) == 99 {
        "usage <row> <col>"
    } else if i == 99 {
        "invalid_cell"
    } else if at(model.givens, i) != 0 {
        "given_cell ${cell_name(i)}"
    } else {
        ""
    }
}

handle_set : Model, List(Str) -> Model
handle_set = |model, args| {
    i = cell_arg(args)
    d = digit_arg(args)
    refusal = change_refusal(model, args, i)
    if refusal != "" {
        { ..model, last_msg: "ERROR: ${refusal}" }
    } else if d < 1 or d > size {
        { ..model, last_msg: "ERROR: invalid_digit 1 to 5" }
    } else if at(model.cells, i) == d {
        { ..model, last_msg: "ERROR: already ${U64.to_str(d)} at ${cell_name(i)}" }
    } else {
        placed = { ..model, cells: RocList.replace_at(model.cells, i, d), moves: model.moves + 1, history: List.append(model.history, cells_text(model.cells)) }
        logged = log(placed, "${U64.to_str(placed.moves)}. ${cell_name(i)} = ${U64.to_str(d)}")
        finished(logged, "SET ${cell_name(i)} = ${U64.to_str(d)}")
    }
}

handle_clear : Model, List(Str) -> Model
handle_clear = |model, args| {
    i = cell_arg(args)
    refusal = change_refusal(model, args, i)
    if refusal != "" {
        { ..model, last_msg: "ERROR: ${refusal}" }
    } else if at(model.cells, i) == 0 {
        { ..model, last_msg: "ERROR: already_empty ${cell_name(i)}" }
    } else {
        cleared = { ..model, cells: RocList.replace_at(model.cells, i, 0), moves: model.moves + 1, history: List.append(model.history, cells_text(model.cells)) }
        logged = log(cleared, "${U64.to_str(cleared.moves)}. ${cell_name(i)} cleared")
        finished(logged, "CLEARED ${cell_name(i)}")
    }
}

## Pencil marks are bits 1 to 5 of a cell's mark; `pencil` toggles one.
handle_pencil : Model, List(Str) -> Model
handle_pencil = |model, args| {
    i = cell_arg(args)
    d = digit_arg(args)
    refusal = change_refusal(model, args, i)
    if refusal != "" {
        { ..model, last_msg: "ERROR: ${refusal}" }
    } else if d < 1 or d > size {
        { ..model, last_msg: "ERROR: invalid_digit 1 to 5" }
    } else if at(model.cells, i) != 0 {
        { ..model, last_msg: "ERROR: cell_filled ${cell_name(i)}" }
    } else {
        bit = pow2(d)
        marks = at(model.pencils, i)
        toggled = if U64.bitwise_and(marks, bit) == 0 { marks + bit } else { marks - bit }
        marked = { ..model, pencils: RocList.replace_at(model.pencils, i, toggled) }
        { ..marked, last_msg: "PENCIL ${cell_name(i)}: ${marks_text(toggled)}" }
    }
}

## Fill the first cell, row by row, that is empty or wrong.
handle_hint : Model -> Model
handle_hint = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved" }
    } else if lost(model) {
        { ..model, last_msg: "ERROR: game_over_say_restart_or_new" }
    } else if model.hints >= max_hints {
        { ..model, last_msg: "ERROR: hint_limit ${U64.to_str(max_hints)}" }
    } else {
        i = List.fold(RocList.indices(cell_count), 99, |found, j| if found == 99 and at(model.cells, j) != at(model.solution, j) { j } else { found })
        d = at(model.solution, i)
        hinted = { ..model, cells: RocList.replace_at(model.cells, i, d), moves: model.moves + 1, hints: model.hints + 1, history: List.append(model.history, cells_text(model.cells)) }
        logged = log(hinted, "${U64.to_str(hinted.moves)}. hint ${cell_name(i)} = ${U64.to_str(d)}")
        finished(logged, "HINT ${cell_name(i)} = ${U64.to_str(d)} hints_left=${U64.to_str(max_hints - logged.hints)}")
    }
}

## Take back the last set, clear or hint (a hint taken back still counts).
handle_undo : Model -> Model
handle_undo = |model| {
    if solved(model) {
        { ..model, last_msg: "ERROR: solved_say_next" }
    } else if lost(model) {
        { ..model, last_msg: "ERROR: game_over_say_restart_or_new" }
    } else {
        match List.last(model.history) {
            Err(_) => { ..model, last_msg: "ERROR: nothing_to_undo" }
            Ok(prev) => {
                undone = { ..model, cells: List.map(Str.to_utf8(prev), digit_value), moves: model.moves + 1, history: List.take_first(model.history, List.len(model.history) - 1) }
                logged = log(undone, "${U64.to_str(undone.moves)}. undo")
                finished(logged, "UNDO score=${U64.to_str(score(logged))} moves_left=${U64.to_str(moves_left(logged))}")
            }
        }
    }
}

## The next puzzle, once this one is solved.
handle_next : Model -> Model
handle_next = |model| {
    if solved(model) {
        deal_run(model.seed % max_seed + 1, cap(model.level + 1, max_level), banked_total(model))
    } else if lost(model) {
        { ..model, last_msg: "ERROR: game_over_say_restart_or_new" }
    } else {
        { ..model, last_msg: "ERROR: puzzle_in_progress" }
    }
}

## Live arcade score: 100 a filled cell of your own, 50 off a conflict
## cell, 150 off a hint, 200 off a restart, and for the solve 500 plus
## 50 a level plus 10 a move left, so easing down a level after a loss
## pays less than holding the harder budget. Never reads the solution.
score : Model -> U64
score = |model| {
    filled = List.len(List.keep_if(RocList.indices(cell_count), |i| at(model.givens, i) == 0 and at(model.cells, i) != 0))
    gain = filled * 100 + if solved(model) { 500 + model.level * 50 + moves_left(model) * 10 } else { 0 }
    loss = List.len(conflicts(model.cells, model.greater)) * 50 + model.hints * 150 + model.restarts * 200
    if gain > loss { gain - loss } else { 0 }
}

## The banked total after banking this solve, inside the snapshot bound.
banked_total : Model -> U64
banked_total = |model| cap(model.total + score(model), max_total)

## Grade by hints plus restarts; a loss is always F.
grade : Model -> Str
grade = |model| {
    penalty = model.hints + model.restarts
    if lost(model) { "F" } else if penalty == 0 { "S" } else if penalty <= 2 { "A" } else if penalty <= 5 { "B" } else if penalty <= 8 { "C" } else if penalty <= 11 { "D" } else { "F" }
}

handle_check : Model -> Model
handle_check = |model| {
    bad = conflicts(model.cells, model.greater)
    if List.is_empty(bad) {
        { ..model, last_msg: "CHECK no conflicts, ${U64.to_str(empty_count(model))} cells to fill, moves_left=${U64.to_str(moves_left(model))}" }
    } else {
        { ..model, last_msg: "CHECK conflicts at ${Str.join_with(List.map(bad, cell_name), " ")}" }
    }
}

## The message after a change, or the solve once every cell is right.
finished : Model, Str -> Model
finished = |model, msg| {
    if solved(model) {
        logged = log(model, "solved in ${U64.to_str(model.moves)} moves")
        { ..logged, last_msg: "SOLVED in ${U64.to_str(model.moves)} moves score=${U64.to_str(score(model))} total=${U64.to_str(banked_total(model))} grade=${grade(model)} say next" }
    } else if lost(model) {
        logged = log(model, "out of moves")
        { ..logged, last_msg: "GAME OVER out of moves score=${U64.to_str(score(model))} total=${U64.to_str(model.total)} grade=${grade(model)} say restart (level eases) or new" }
    } else {
        { ..model, last_msg: msg }
    }
}

# --- Rules ---------------------------------------------------------------------

## Full and free of conflicts; with one solution, that is the solution.
solved : Model -> Bool
solved = |model| empty_count(model) == 0 and List.is_empty(conflicts(model.cells, model.greater))

empty_count : Model -> U64
empty_count = |model| List.len(List.keep_if(model.cells, |d| d == 0))

## The cells that break a rule: a digit repeated in its row or column, or a
## sign between two filled cells that does not hold.
conflicts : List(U64), List(Pair) -> List(U64)
conflicts = |cells, greater| List.keep_if(RocList.indices(cell_count), |i| {
    d = at(cells, i)
    d != 0 and (List.any(peers(i), |j| at(cells, j) == d) or List.any(greater, |p| broken(cells, p, i)))
})

## The other cells in the row and column of cell `i`.
peers : U64 -> List(U64)
peers = |i| List.keep_if(RocList.indices(cell_count), |j| j != i and (j / size == i / size or j % size == i % size))

## The sign `p` touches cell `i` and does not hold.
broken : List(U64), Pair, U64 -> Bool
broken = |cells, p, i| {
    big = at(cells, p.big)
    small = at(cells, p.small)
    (p.big == i or p.small == i) and big != 0 and small != 0 and big <= small
}

## Digit `d` can go in cell `i` given the filled cells so far.
fits : List(U64), List(Pair), U64, U64 -> Bool
fits = |cells, greater, i, d| {
    trial = RocList.replace_at(cells, i, d)
    !List.any(peers(i), |j| at(cells, j) == d) and !List.any(greater, |p| broken(trial, p, i))
}

## The number of solutions from the givens, counting no further than 2.
count_solutions : List(U64), List(Pair) -> U64
count_solutions = |givens, greater| search(givens, greater, givens, 0, 0)

search : List(U64), List(Pair), List(U64), U64, U64 -> U64
search = |givens, greater, cells, i, found| {
    if found >= 2 {
        found
    } else if i == cell_count {
        found + 1
    } else if at(givens, i) != 0 {
        search(givens, greater, cells, i + 1, found)
    } else {
        List.fold(RocList.indices(size), found, |acc, k| {
            if acc >= 2 or !fits(cells, greater, i, k + 1) {
                acc
            } else {
                search(givens, greater, RocList.replace_at(cells, i, k + 1), i + 1, acc)
            }
        })
    }
}

# --- Views ---------------------------------------------------------------------

cell_name : U64 -> Str
cell_name = |i| "r${U64.to_str(i / size + 1)}c${U64.to_str(i % size + 1)}"

marks_text : U64 -> Str
marks_text = |marks| {
    ds = List.keep_if(List.map(RocList.indices(size), |k| k + 1), |d| U64.bitwise_and(marks, pow2(d)) != 0)
    if List.is_empty(ds) { "none" } else { Str.join_with(List.map(ds, U64.to_str), " ") }
}

pow2 : U64 -> U64
pow2 = |n| List.fold(RocList.indices(n), 1, |acc, _| acc * 2)

sign_between : List(Pair), U64, U64, Str, Str -> Str
sign_between = |greater, a, b, first_big, second_big| {
    if List.any(greater, |p| p.big == a and p.small == b) {
        first_big
    } else if List.any(greater, |p| p.big == b and p.small == a) {
        second_big
    } else {
        " "
    }
}

## The grid as nine lines in the bank's own notation, filled cells as digits.
grid_lines : Model -> List(Str)
grid_lines = |model| List.fold(RocList.indices(size), [], |acc, r| {
    row = Str.join_with(List.map(RocList.indices(size), |c| {
        i = r * size + c
        d = at(model.cells, i)
        digit = if d == 0 { "." } else { U64.to_str(d) }
        if c == size - 1 { digit } else { "${digit}${sign_between(model.greater, i, i + 1, ">", "<")}" }
    }), "")
    under = Str.join_with(List.map(RocList.indices(size), |c| sign_between(model.greater, r * size + c, r * size + c + size, "v", "^")), " ")
    if r == size - 1 { List.append(acc, row) } else { List.concat(acc, [row, under]) }
})

## The live no-argument commands, spelled exactly as typed. This one
## list drives both the Buttons row in the text view and the
## default-controls deck, so a button is never dead, capitalised into a
## different word, or offered in a state where it would be refused:
## `next` only once solved, `new` only once lost, `hint` only while
## hints remain, `undo` only with history to take back. Parameterised
## commands (set/clear/pencil, new <seed>) stay typed, per help.
buttons : Model -> List(Str)
buttons = |model| {
    if solved(model) {
        ["check", "next", "help", "quit"]
    } else if lost(model) {
        ["check", "restart", "new", "help", "quit"]
    } else {
        hint_btn = if model.hints < max_hints { ["hint"] } else { [] }
        undo_btn = if List.is_empty(model.history) { [] } else { ["undo"] }
        List.concat(List.concat(hint_btn, ["check"]), List.concat(undo_btn, ["giveup", "restart", "help", "quit"]))
    }
}

buttons_line : Model -> Str
buttons_line = |model| "Buttons: ${Str.join_with(List.map(buttons(model), |b| "[${b}]"), " ")}"

projection : Model -> List(Str)
projection = |model| {
    bad = conflicts(model.cells, model.greater)
    marked = List.keep_if(RocList.indices(cell_count), |i| at(model.cells, i) == 0 and at(model.pencils, i) != 0)
    marks = List.map(marked, |i| "pencil ${cell_name(i)}: ${marks_text(at(model.pencils, i))}")
    conflict_line = if List.is_empty(bad) { "conflicts: none" } else { "conflicts: ${Str.join_with(List.map(bad, cell_name), " ")}" }
    goal = "GOAL: fill 5x5 (rows/columns 1-5 once, obey signs) within ${U64.to_str(move_budget(model.level))} moves at level ${U64.to_str(model.level)}; max ${U64.to_str(max_hints)} hints (-150 each); solve to bank the score and level up"
    danger = if solved(model) {
        "DANGER: none - solved grade=${grade(model)}; say next to bank ${U64.to_str(score(model))} and level up"
    } else if lost(model) {
        "DANGER: game over grade=F - say restart (same seed, level eases by 1, hints kept, -200) or new (abandon, total kept)"
    } else {
        "DANGER: ${U64.to_str(moves_left(model))} moves left, ${U64.to_str(if model.hints >= max_hints { 0 } else { max_hints - model.hints })} hints left; running out of moves loses (grade F), conflicts cost 50 each, restart/new carry a -200 penalty"
    }
    score_line = "SCORE: score=${U64.to_str(score(model))} total=${U64.to_str(model.total)} grade=${grade(model)} level=${U64.to_str(model.level)} moves_left=${U64.to_str(moves_left(model))} restarts=${U64.to_str(model.restarts)}"
    List.concat(List.concat(List.concat([goal, danger], grid_lines(model)), List.concat([conflict_line], marks)), [score_line, buttons_line(model)])
}

status_line : Model -> Str
status_line = |model| {
    state = if solved(model) { "solved" } else if lost(model) { "lost" } else { "playing" }
    "FUTOSHIKI puzzle=${U64.to_str(model.puzzle + 1)} view=${U64.to_str(model.transform + 1)} level=${U64.to_str(model.level)} moves=${U64.to_str(model.moves)}/${U64.to_str(move_budget(model.level))} empty=${U64.to_str(empty_count(model))} hints=${U64.to_str(model.hints)}/${U64.to_str(max_hints)} restarts=${U64.to_str(model.restarts)} score=${U64.to_str(score(model))} total=${U64.to_str(model.total)} grade=${grade(model)} ${state}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    level = if Str.starts_with(model.last_msg, "ERROR") { "error" } else { "info" }
    root = Ui.document([
        Ui.page("Futoshiki", [
            Ui.heading(1, "Futoshiki puzzle ${U64.to_str(model.puzzle + 1)}"),
            Ui.alert(level, model.last_msg),
            Ui.panel("Grid", [Ui.list("unordered", List.map(projection(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("futoshiki", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Futoshiki", root, List.map(buttons(model), |b| Ui.action(b, b, b))))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model), model.last_msg)

# --- Records, snapshot, restore -------------------------------------------------

## Records show the grid, the marks and the conflicts, never the solution.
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
    { key: "app_id", value: RocJson.String("futoshiki") },
    { key: "puzzle", value: num(model.puzzle + 1) },
    { key: "view", value: num(model.transform + 1) },
    { key: "grid", value: RocJson.from_strings(grid_lines(model)) },
    { key: "cells", value: RocJson.String(cells_text(model.cells)) },
    { key: "givens", value: RocJson.String(cells_text(model.givens)) },
    { key: "pencils", value: RocJson.Array(List.map(model.pencils, num)) },
    { key: "conflicts", value: RocJson.Array(List.map(conflicts(model.cells, model.greater), |i| RocJson.String(cell_name(i)))) },
    { key: "moves", value: num(model.moves) },
    { key: "hints", value: num(model.hints) },
    { key: "score", value: num(score(model)) },
    { key: "level", value: num(model.level) },
    { key: "total", value: num(model.total) },
    { key: "restarts", value: num(model.restarts) },
    { key: "moves_left", value: num(moves_left(model)) },
    { key: "grade", value: RocJson.String(grade(model)) },
    { key: "buttons", value: RocJson.from_strings(buttons(model)) },
    { key: "lost", value: RocJson.Bool(lost(model)) },
    { key: "solved", value: RocJson.Bool(solved(model)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("futoshiki") },
            { key: "result_kind", value: RocJson.String("score") },
            { key: "players", value: RocJson.Array([RocJson.String("p1")]) },
            { key: "outcome", value: RocJson.String(if solved(model) { "solved" } else if lost(model) { "lost" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("${U64.to_str(cell_count - empty_count(model))} of 25 cells filled in ${U64.to_str(model.moves)} moves with ${U64.to_str(model.hints)} hints") },
        ]),
    },
]), "{}")

cells_text : List(U64) -> Str
cells_text = |cells| Str.join_with(List.map(cells, |d| if d == 0 { "." } else { U64.to_str(d) }), "")

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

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
    { key: "v", value: RocJson.String("FUTOSHIKI1") },
    { key: "seed", value: num(model.seed) },
    { key: "puzzle", value: num(model.puzzle) },
    { key: "transform", value: num(model.transform) },
    { key: "cells", value: RocJson.String(cells_text(model.cells)) },
    { key: "pencils", value: RocJson.Array(List.map(model.pencils, num)) },
    { key: "moves", value: num(model.moves) },
    { key: "hints", value: num(model.hints) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "level", value: num(model.level) },
    { key: "total", value: num(model.total) },
    { key: "restarts", value: num(model.restarts) },
]), "{}")

## A restore rebuilds the puzzle from the bank and refuses anything no
## real game could reach: cells that are not digits 1 to 5 or "." or that
## change a given, pencil marks outside bits 1 to 5 or on a given, more
## hints than the cap, more moves than the level budget, fewer moves than
## the cells filled by hand, a history longer than the moves spent, and
## counts outside the caps the game itself enforces. Legacy snapshots
## without level/total/restarts still restore at the run defaults.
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
        if RocJson.get_string_or(obj, "v", "") != "FUTOSHIKI1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            puzzle = RocJson.get_u64_or(obj, "puzzle", 999)
            transform = RocJson.get_u64_or(obj, "transform", 999)
            cell_bytes = Str.to_utf8(RocJson.get_string_or(obj, "cells", ""))
            cells = List.map(cell_bytes, digit_value)
            pencils = List.map(RocJson.get_array_or(obj, "pencils", []), json_num)
            level = RocJson.get_u64_or(obj, "level", 1)
            total = RocJson.get_u64_or(obj, "total", 0)
            restarts = RocJson.get_u64_or(obj, "restarts", 0)
            moves_in = RocJson.get_u64_or(obj, "moves", 0)
            hints_in = RocJson.get_u64_or(obj, "hints", 0)
            steps_in = RocJson.get_u64_or(obj, "steps", 0)
            header_ok = seed >= 1 and seed <= max_seed and puzzle == seed % List.len(bank) and transform == (seed / List.len(bank)) % 16 and level >= 1 and level <= max_level and total <= max_total and restarts <= max_restarts and moves_in <= move_budget(level) and hints_in <= max_hints and steps_in <= max_steps
            if !header_ok {
                init(0)
            } else {
                base = setup(seed, puzzle, transform)
                cells_ok = List.len(cell_bytes) == cell_count and List.all(cell_bytes, |b| b == 46 or digit_value(b) != 0)
                givens_ok = List.all(RocList.indices(cell_count), |i| at(base.givens, i) == 0 or at(base.givens, i) == at(cells, i))
                pencils_ok = List.len(pencils) == cell_count and List.all(pencils, |p| p < 64 and p % 2 == 0) and List.all(RocList.indices(cell_count), |i| at(base.givens, i) == 0 or at(pencils, i) == 0)
                filled_own = List.len(List.keep_if(RocList.indices(cell_count), |i| at(base.givens, i) == 0 and at(cells, i) != 0))
                history_in = RocJson.get_strings_or(obj, "history", [])
                history_ok = List.len(history_in) <= 200 and List.all(history_in, |h| {
                    hb = Str.to_utf8(h)
                    List.len(hb) == cell_count
                    and List.all(hb, |b| b == 46 or digit_value(b) != 0)
                    and List.all(RocList.indices(cell_count), |i| at(base.givens, i) == 0 or at(base.givens, i) == digit_value(List.get(hb, i) ?? 46))
                })
                journal_in = Panel.journal_read(obj, max_journal)
                last_msg_in = Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY futoshiki"))
                state_ok = moves_in >= filled_own and List.len(history_in) <= moves_in and List.all(journal_in, |line| List.len(Str.to_utf8(line)) <= 200) and List.len(Str.to_utf8(last_msg_in)) <= 1000
                if !cells_ok or !givens_ok or !pencils_ok or !history_ok or !state_ok {
                    init(0)
                } else {
                    {
                        ..base,
                        cells: cells,
                        pencils: pencils,
                        moves: moves_in,
                        hints: hints_in,
                        history: history_in,
                        journal: journal_in,
                        steps: steps_in,
                        level: level,
                        total: total,
                        restarts: restarts,
                        last_msg: last_msg_in,
                    }
                }
            }
        }
}

# --- Small helpers -------------------------------------------------------------

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

json_num : RocJson -> U64
json_num = |v| match RocJson.as_number(v) {
    Ok(s) => RocText.digits_u64_or(s, 12, 99)
    Err(_) => 99
}


# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

## The commands that fill every cell from the solution, row by row.
solving : Model -> List(Str)
solving = |model| List.map(RocList.indices(cell_count), |i| "set ${U64.to_str(i / size + 1)} ${U64.to_str(i % size + 1)} ${U64.to_str(at(model.solution, i))}")

all_views : List({ puzzle : U64, transform : U64 })
all_views = List.join(List.map(RocList.indices(List.len(bank)), |p| List.map(RocList.indices(16), |t| { puzzle: p, transform: t })))

# Every puzzle in every view: the solution fills the grid, breaks no rule
# and agrees with the givens.
expect List.all(all_views, |v| {
    m = setup(1, v.puzzle, v.transform)
    List.all(m.solution, |d| d >= 1 and d <= 5)
    and List.is_empty(conflicts(m.solution, m.greater))
    and List.all(RocList.indices(cell_count), |i| at(m.givens, i) == 0 or at(m.givens, i) == at(m.solution, i))
})

# Every puzzle has exactly one solution, and so do its turned and mirrored
# views.
expect List.all(RocList.indices(List.len(bank)), |p| {
    m = setup(1, p, 0)
    count_solutions(m.givens, m.greater) == 1
})

expect List.all([3, 6, 9, 15], |t| {
    m = setup(1, 4, t)
    count_solutions(m.givens, m.greater) == 1
})

# The grid reads back in the bank's own notation.
expect grid_lines(setup(1, 0, 0)) == (List.get(bank, 0) ?? { clues: [], solution: "" }).clues

# The seed picks the puzzle and the view, the same way every time.
expect {
    m = init(25)
    m.puzzle == 5
    and m.transform == 2
    and init(25) == m
    and init(0).seed == 1
    and run(m, ["new 25"]).cells == m.cells
    and run(m, ["new"]).seed == 26
    and run(m, ["new 0"]).last_msg == "ERROR: invalid_seed 1 to 1000000"
}

# Setting, clearing and pencil marks.
expect {
    m = init(3)
    a = run(m, ["set 2 3 4"])
    b = run(a, ["clear 2 3"])
    p = run(m, ["pencil 2 3 4", "p 2 3 1"])
    at(a.cells, 7) == 4
    and a.moves == 1
    and a.last_msg == "SET r2c3 = 4"
    and at(b.cells, 7) == 0
    and b.last_msg == "CLEARED r2c3"
    and at(p.pencils, 7) == 18
    and p.last_msg == "PENCIL r2c3: 1 4"
    and at(run(p, ["pencil 2 3 4"]).pencils, 7) == 2
    and List.any(projection(p), |l| l == "pencil r2c3: 1 4")
}

# Illegal commands are refused with a reason and change nothing else.
expect {
    m0 = init(3)
    sol = at(m0.solution, 0)
    m = { ..m0, givens: RocList.replace_at(m0.givens, 0, sol), cells: RocList.replace_at(m0.cells, 0, sol) }
    quiet = |r| { ..r, last_msg: "", steps: 0 }
    same = |r, msg| r.last_msg == "ERROR: ${msg}" and quiet(r) == quiet(m)
    same(run(m, ["set 1 1 2"]), "given_cell r1c1")
    and same(run(m, ["clear 1 1"]), "given_cell r1c1")
    and same(run(m, ["pencil 1 1 2"]), "given_cell r1c1")
    and same(run(m, ["set 6 1 2"]), "invalid_cell")
    and same(run(m, ["set 2"]), "usage <row> <col>")
    and same(run(m, ["set 2 2 6"]), "invalid_digit 1 to 5")
    and same(run(m, ["set 2 2"]), "invalid_digit 1 to 5")
    and same(run(m, ["clear 2 2"]), "already_empty r2c2")
    and same(run(m, ["pencil 2 2 0"]), "invalid_digit 1 to 5")
    and same(run(m, ["shuffle"]), "unknown_command shuffle")
    and run(run(m, ["set 2 2 3"]), ["set 2 2 3"]).last_msg == "ERROR: already 3 at r2c2"
}

# A repeated digit and a broken sign both show as conflicts.
expect {
    m = init(3)
    twice = run(m, ["set 1 1 1", "set 1 2 1"])
    p = List.first(m.greater) ?? { big: 0, small: 0 }
    wrong = run(m, ["set ${U64.to_str(p.big / 5 + 1)} ${U64.to_str(p.big % 5 + 1)} 1", "set ${U64.to_str(p.small / 5 + 1)} ${U64.to_str(p.small % 5 + 1)} 2"])
    conflicts(twice.cells, twice.greater) == [0, 1]
    and run(twice, ["check"]).last_msg == "CHECK conflicts at r1c1 r1c2"
    and List.len(conflicts(wrong.cells, wrong.greater)) == 2
    and Str.starts_with(run(m, ["check"]).last_msg, "CHECK no conflicts, 25 cells to fill")
}

# Filling in the solution solves the puzzle, and nothing changes after.
expect {
    m = init(7)
    done = run(m, solving(m))
    hinted = run(m, List.map(RocList.indices(4), |_| "hint"))
    solved(done)
    and Str.starts_with(done.last_msg, "SOLVED in 25 moves score=")
    and run(done, ["set 1 1 1"]).last_msg == "ERROR: solved"
    and run(done, ["hint"]).last_msg == "ERROR: solved"
    and hinted.hints == 3
    and Str.starts_with(hinted.last_msg, "ERROR: hint_limit")
    and solved(run(hinted, solving(hinted)))
    and Str.contains(records(done), "\"outcome\":\"solved\"")
}

# Records never carry the solution.
expect {
    m = run(init(9), ["set 1 1 2", "pencil 2 2 3"])
    blind = { ..m, solution: List.map(m.solution, |_| 0) }
    records(blind) == records(m)
    and view(blind) == view(m)
    and !Str.contains(records(m), "solution")
}

# Snapshots round-trip at every step of a scripted game and the restored
# game goes on as the uninterrupted one; a restore refuses bad cells.
expect {
    start = init(13)
    script = List.concat(["set 1 1 3", "pencil 2 2 4", "set 3 3 5", "clear 1 1", "hint", "check"], solving(start))
    finish = run(start, script)
    snap = snapshot(run(start, ["set 1 1 3"]))
    List.all(RocList.indices(List.len(script) + 1), |k| {
        s = run(start, List.take_first(script, k))
        restore(snapshot(s)) == s
    })
    and run(restore(snapshot(run(start, List.take_first(script, 4)))), List.drop_first(script, 4)) == finish
    and solved(finish)
    and restore(Str.join_with(Str.split_on(snap, "\"cells\":\"3"), "\"cells\":\"x")) == init(0)
    and restore(snapshot({ ..start, pencils: RocList.replace_at(start.pencils, 0, 1) })) == init(0)
    and restore(snapshot({ ..start, puzzle: 99 })) == init(0)
    and restore("junk") == init(0)
}

# Arcade layer: live score, undo, next after the solve, button row.
expect {
    m = init(3)
    a = run(m, ["set 2 3 4"])
    u = run(a, ["undo"])
    done = run(m, solving(m))
    score(m) == 0
    and score(done) >= 500
    and u.cells == m.cells
    and run(m, ["undo"]).last_msg == "ERROR: nothing_to_undo"
    and run(m, ["next"]).last_msg == "ERROR: puzzle_in_progress"
    and run(done, ["undo"]).last_msg == "ERROR: solved_say_next"
    and run(done, ["next"]).seed == m.seed % max_seed + 1
    and run(done, ["next"]).level == 2
    and run(done, ["next"]).total == score(done)
    and List.any(projection(m), |l| l == "Buttons: [hint] [check] [giveup] [restart] [help] [quit]")
    and List.any(projection(m), |l| Str.starts_with(l, "GOAL:"))
    and List.any(projection(m), |l| Str.starts_with(l, "DANGER:"))
    and restore(snapshot(a)) == a
}

# Button labels verbatim, case-insensitive words, aliases, cell notation,
# and extra arguments refused instead of silently ignored.
expect {
    m = init(3)
    hinted = run(m, ["[Hint]"])
    checked = run(m, ["[CHECK]"])
    named = run(m, ["SET R2C3 4"])
    hinted.hints == 1
    and Str.starts_with(checked.last_msg, "CHECK")
    and run(hinted, ["[Undo]"]).cells == m.cells
    and run(m, ["Next Puzzle"]).last_msg == "ERROR: puzzle_in_progress"
    and run(m, ["[New]"]).seed == m.seed + 1
    and run(m, ["new puzzle"]).seed == m.seed + 1
    and Str.starts_with(run(m, ["[Help]"]).last_msg, "GOAL:")
    and at(named.cells, 7) == 4
    and run(m, ["place 2 3 4"]).cells == named.cells
    and run(named, ["erase r2c3"]).cells == m.cells
    and run(m, ["hint now"]).last_msg == "ERROR: usage hint"
    and run(m, ["set 1 1 2 3"]).last_msg == "ERROR: usage set <row> <col> <digit>"
    and run(m, ["next please"]).last_msg == "ERROR: usage next"
    and run(named, ["pencil 2 3 1"]).last_msg == "ERROR: cell_filled r2c3"
}

# Win to completion, bank the score, escalate, and win the harder level.
expect {
    m = init(11)
    done = run(m, solving(m))
    level2 = run(done, ["[Next]"])
    done2 = run(level2, solving(level2))
    solved(done)
    and level2.level == 2
    and level2.total == score(done)
    and move_budget(level2.level) < move_budget(m.level)
    and solved(done2)
    and run(done2, ["next"]).level == 3
    and run(done2, ["next"]).total == level2.total + score(done2)
}

# Lose to completion by spending the whole move budget, then restart with
# the setup preserved (hints kept) and win the same puzzle.
expect {
    m = run(init(5), ["hint"])
    spent = run(m, List.map(RocList.indices(move_budget(1) - 1), |k| if k % 2 == 0 { "set 5 5 1" } else { "clear 5 5" }))
    again = run(spent, ["[Restart]"])
    lost(spent)
    and Str.starts_with(spent.last_msg, "GAME OVER")
    and Str.contains(records(spent), "\"outcome\":\"lost\"")
    and run(spent, ["set 1 1 1"]).last_msg == "ERROR: game_over_say_restart_or_new"
    and run(spent, ["hint"]).last_msg == "ERROR: game_over_say_restart_or_new"
    and run(spent, ["undo"]).last_msg == "ERROR: game_over_say_restart_or_new"
    and run(spent, ["next"]).last_msg == "ERROR: game_over_say_restart_or_new"
    and again.seed == m.seed
    and again.level == m.level
    and again.total == m.total
    and again.hints == 1
    and again.restarts == 1
    and again.moves == 0
    and !lost(again)
    and solved(run(again, solving(again)))
    and lost(run(init(5), ["giveup"]))
}

# Hints are limited and undo does not refund them.
expect {
    m = run(init(9), ["hint", "hint", "hint"])
    undone = run(m, ["undo"])
    m.hints == 3
    and run(m, ["hint"]).last_msg == "ERROR: hint_limit 3"
    and undone.hints == 3
    and run(undone, ["hint"]).last_msg == "ERROR: hint_limit 3"
}

# Legacy snapshots (no level/total/restarts) restore with run defaults;
# crafted seed/puzzle mismatch and history changing a given are refused.
expect {
    a = run(init(3), ["set 2 3 4"])
    snap = snapshot(a)
    legacy = Str.join_with([List.first(Str.split_on(snap, ",\"level\":")) ?? "", "}"], "")
    restore(legacy) == a
    and restore(Str.join_with(Str.split_on(snap, "\"puzzle\":3"), "\"puzzle\":4")) == init(0)
    and restore(snapshot({ ..a, history: ["x111111111111111111111111"] })) == init(0)
}

# The Buttons row is state-aware, lowercase and verbatim: no dead `next`
# while playing, no `hint` once spent, no `undo` without history, and
# every label typed in brackets is accepted in that state.
expect {
    m = init(3)
    a = run(m, ["set 2 3 4"])
    hinted = run(m, ["hint", "hint", "hint"])
    done = run(m, solving(m))
    lostm = run(m, ["giveup"])
    buttons(m) == ["hint", "check", "giveup", "restart", "help", "quit"]
    and List.any(projection(a), |l| l == "Buttons: [hint] [check] [undo] [giveup] [restart] [help] [quit]")
    and List.any(projection(hinted), |l| l == "Buttons: [check] [undo] [giveup] [restart] [help] [quit]")
    and List.any(projection(done), |l| l == "Buttons: [check] [next] [help] [quit]")
    and List.any(projection(lostm), |l| l == "Buttons: [check] [restart] [new] [help] [quit]")
    and List.any(projection(m), |l| Str.starts_with(l, "SCORE: score=0 total=0 grade=S"))
    and Str.contains(records(m), "\"grade\":\"S\"")
    and Str.contains(records(m), "\"buttons\":[\"hint\",\"check\"")
    and run(done, ["[next]"]).level == 2
    and Str.starts_with(run(done, ["[check]"]).last_msg, "CHECK")
    and run(m, ["[quit]"]).last_msg == "BYE futoshiki"
    and lost(run(m, ["[giveup]"]))
    and run(lostm, ["[new]"]).seed == m.seed + 1
    and run(lostm, ["[restart]"]).seed == m.seed
}

# Junk is loud and changes nothing at all, step counter included; pure
# queries do not count as steps either.
expect {
    m = init(3)
    same = |r, msg| r.last_msg == msg and { ..r, last_msg: "" } == { ..m, last_msg: "" }
    same(run(m, [""]), "NOTICE: empty_command type help")
    and same(run(m, ["? junk"]), "ERROR: usage help")
    and same(run(m, ["exit junk"]), "ERROR: usage quit")
    and same(run(m, ["q junk"]), "ERROR: usage quit")
    and same(run(m, ["set r2c3 4 5"]), "ERROR: usage set <row> <col> <digit>")
    and same(run(m, ["clear r2c3 junk"]), "ERROR: usage clear <row> <col>")
    and same(run(m, ["pencil r2c3 4 junk"]), "ERROR: usage pencil <row> <col> <digit>")
    and same(run(m, ["set 2x 3 4"]), "ERROR: invalid_cell")
    and same(run(m, ["set 2 3 4x"]), "ERROR: invalid_digit 1 to 5")
    and same(run(m, ["new 12x"]), "ERROR: invalid_seed 1 to 1000000")
    and same(run(m, ["shuffle"]), "ERROR: unknown_command shuffle")
    and run(m, ["help"]).steps == m.steps
    and run(m, ["check"]).steps == m.steps
    and run(m, ["quit"]).steps == m.steps
    and run(m, ["set 2 3 4"]).steps == m.steps + 1
    and run({ ..m, steps: max_steps }, ["pencil 2 3 4"]).steps == max_steps
}

# Seed replay cannot farm a clean grade: `new` on the same seed is a
# restart (hints kept), abandoning to another seed carries a restart
# penalty, and cycling back still cannot reach S. A solved puzzle can
# neither be restarted nor abandoned away. Grades run to D and F.
expect {
    m = init(11)
    hinted = run(m, ["hint"])
    same_seed = run(hinted, ["new 11"])
    abandon = run(hinted, ["new 12"])
    back = run(abandon, ["new 11"])
    done = run(back, solving(back))
    capped = run({ ..done, total: max_total, level: max_level }, ["next"])
    same_seed.seed == 11
    and same_seed.hints == 1
    and same_seed.restarts == 1
    and same_seed.cells == m.cells
    and abandon.seed == 12
    and abandon.hints == 0
    and abandon.restarts == 1
    and abandon.total == m.total
    and back.restarts == 2
    and solved(done)
    and Str.contains(done.last_msg, "grade=A")
    and score(done) == 2850
    and run(done, ["restart"]).last_msg == "ERROR: solved_say_next"
    and run(done, ["restart"]).steps == done.steps
    and run(done, ["new 12"]).last_msg == "ERROR: solved_say_next"
    and run(done, ["new"]).last_msg == "ERROR: solved_say_next"
    and grade(run(m, List.map(RocList.indices(9), |_| "restart"))) == "D"
    and grade(run(m, List.map(RocList.indices(12), |_| "restart"))) == "F"
    and score(run(m, List.map(RocList.indices(12), |_| "restart"))) == 0
    and capped.total == max_total
    and capped.level == max_level
}

# Win twice to level 3, lose, and the retry eases to level 2 with hints
# and banked total kept; winning the retry banks and climbs back.
expect {
    m = init(11)
    l2 = run(run(m, solving(m)), ["next"])
    l3 = run(run(l2, solving(l2)), ["next"])
    gave = run(l3, ["giveup"])
    retry = run(gave, ["restart"])
    hinted_retry = run(run(l3, ["hint", "giveup"]), ["restart"])
    won = run(retry, solving(retry))
    l3.level == 3
    and lost(gave)
    and Str.contains(gave.last_msg, "grade=F")
    and retry.level == 2
    and retry.seed == l3.seed
    and retry.total == l3.total
    and retry.restarts == 1
    and move_budget(retry.level) > move_budget(l3.level)
    and hinted_retry.level == 2
    and hinted_retry.hints == 1
    and run(l3, ["new 99"]).level == 2
    and run(l3, ["new 99"]).restarts == 1
    and run(l3, ["new 99"]).total == l3.total
    and solved(won)
    and Str.contains(won.last_msg, "grade=A")
    and run(won, ["next"]).level == 3
    and run(won, ["next"]).total == retry.total + score(won)
}

# Forged snapshots no real game could reach are refused; a state at
# every cap still round-trips.
expect {
    start = init(13)
    a = run(init(3), ["set 2 3 4"])
    capped = { ..a, total: max_total, level: max_level, restarts: max_restarts, steps: max_steps }
    restore(snapshot({ ..a, hints: 4 })) == init(0)
    and restore(snapshot({ ..a, moves: move_budget(1) + 1 })) == init(0)
    and restore(snapshot({ ..start, cells: start.solution })) == init(0)
    and restore(snapshot({ ..a, history: [cells_text(a.cells), cells_text(a.cells)] })) == init(0)
    and restore(snapshot({ ..a, total: max_total + 1 })) == init(0)
    and restore(snapshot({ ..a, level: max_level + 1 })) == init(0)
    and restore(snapshot({ ..a, restarts: max_restarts + 1 })) == init(0)
    and restore(snapshot({ ..a, steps: max_steps + 1 })) == init(0)
    and restore(snapshot(capped)) == capped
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
