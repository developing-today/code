import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave
import primitives.Cohort

# Akari (Light Up): a seeded 7x7 lighting puzzle. The seed scatters walls in a
# symmetric pattern, lights the board with bulbs placed in a shuffled order and
# numbers every wall with its count of neighbouring bulbs. A solver counts the
# answers and the next number in the seed's chain is tried until a puzzle has
# exactly one. The player wins when every white cell is lit, no bulb shines on
# another and every wall touches its number of bulbs, within the move budget:
# par is the answer's bulb count plus four, and the budget's slack shrinks as
# the level rises. Next after a win deals a fresh puzzle one level harder;
# Next after running out of moves retries the same puzzle one level easier;
# Reset restarts the current puzzle at the current level. A cursor (arrow
# buttons, WASD, or direction words) can be moved and toggled/marked/cleared,
# and every rejected press answers with a notice instead of silence.

Puzzle : {
    number : U64,
    black : List(Bool),
    clues : List(U8),
    rays : List(List(U64)),
    bulbs : List(Bool),
}

Undo : { cell : U64, mark : U8 }

Command : [
    Reset,
    NewPuzzle,
    NextPuzzle,
    SetMark(U64, U8),
    Toggle(U64),
    ToggleCursor,
    MarkCursor(U8),
    MoveCursor(U8),
    CursorTo(U64),
    UndoLast,
    Hint,
    HintRefused,
    Help,
    Status,
    Invalid,
    Silent,
]

Model : {
    seed : U64,
    puzzle : U64,
    black : List(Bool),
    clues : List(U8),
    rays : List(List(U64)),
    bulbs : List(Bool),
    marks : List(U8),
    undo : List(Undo),
    moves : U64,
    won : Bool,
    lost : Bool,
    level : U64,
    cursor : U64,
    message : Str,
    history : List(Str),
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
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

side : U64
side = 7

cell_count : U64
cell_count = 49

no_cell : U64
no_cell = 49

## The button row follows the state: no dead Hint/arrows once solved, and
## only the recovery buttons once out of moves.
help_line : Model -> Str
help_line = |model| {
    buttons =
        if model.won {
            "[Next] [Reset] [Undo]"
        } else if model.lost {
            "[Undo] [Next] [Reset]"
        } else {
            "[<] [^] [v] [>] [Bulb] [Mark] [Clear] [Hint] [Undo] [Next] [Reset]"
        }
    "bulb B3, mark B3 or clear B3 sets a cell, B3 toggles, arrows/WASD move the cursor, bulb/mark/clear alone act on it, hint, undo, next, reset, help\nButtons: ${buttons}"
}

intro : Str
intro = "Light every white cell: bulbs shine along rows and columns to the walls, never on another bulb, and each wall's number counts its bulbs."

all_cells : List(U64)
all_cells = List.map_with_index(List.repeat(0, cell_count), |_zero, i| i)

# --- the puzzle ------------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed, 1)

puzzle_model : U64, U64, U64 -> Model
puzzle_model = |seed, wanted, level| {
    made = unique_puzzle(wanted, 0)
    first_white = List.first(List.keep_if(all_cells, |c| !(List.get(made.black, c) ?? Bool.True))) ?? 0
    {
        seed: seed,
        puzzle: made.number,
        black: made.black,
        clues: made.clues,
        rays: made.rays,
        bulbs: made.bulbs,
        marks: List.repeat(0, cell_count),
        undo: [],
        moves: 0,
        won: Bool.False,
        lost: Bool.False,
        level: level,
        cursor: first_white,
        message: intro,
        history: [],
        difficulty: "normal",
    }
}

## The orthogonal neighbours of a cell: right, down, left, up.
neighbours : U64 -> List(U64)
neighbours = |c| {
    x = c % side
    y = c / side
    right = if x + 1 < side { [c + 1] } else { [] }
    down = if y + 1 < side { [c + side] } else { [] }
    left = if x > 0 { [c - 1] } else { [] }
    up = if y > 0 { [c - side] } else { [] }
    List.concat(List.concat(right, down), List.concat(left, up))
}

## One step right (0), down (1), left (2) or up (3), or no_cell off the grid.
step : U64, U8 -> U64
step = |c, dir| {
    x = c % side
    y = c / side
    if dir == 0 {
        if x + 1 < side { c + 1 } else { no_cell }
    } else if dir == 1 {
        if y + 1 < side { c + side } else { no_cell }
    } else if dir == 2 {
        if x > 0 { c - 1 } else { no_cell }
    } else if y > 0 {
        c - side
    } else {
        no_cell
    }
}

walk : List(Bool), U64, U8, List(U64) -> List(U64)
walk = |black, c, dir, acc| {
    next = step(c, dir)
    if next == no_cell or (List.get(black, next) ?? Bool.True) { acc } else { walk(black, next, dir, List.append(acc, next)) }
}

## The cells a bulb at c lights: right, down, left and up to the walls.
rays_from : List(Bool), U64 -> List(U64)
rays_from = |black, c| List.concat(List.concat(walk(black, c, 0, []), walk(black, c, 1, [])), List.concat(walk(black, c, 2, []), walk(black, c, 3, [])))

## A Fisher-Yates shuffle of 0..n-1 driven by xorshift.
shuffle : U64, U64 -> { order : List(U64), r : U64 }
shuffle = |n, start| {
    steps = List.map_with_index(List.repeat(0, n - 1), |_zero, k| n - 1 - k)
    List.fold(steps, { order: List.map_with_index(List.repeat(0, n), |_zero, i| i), r: start }, |acc, i| {
        r = Rng.step(acc.r)
        j = r % (i + 1)
        a = List.get(acc.order, i) ?? 0
        b = List.get(acc.order, j) ?? 0
        { order: RocList.replace_at(RocList.replace_at(acc.order, i, b), j, a), r: r }
    })
}

## Walls with a one in four chance, mirrored through the centre; bulbs on each
## still-dark white cell in a shuffled order; every wall numbered.
make_puzzle : U64 -> Puzzle
make_puzzle = |number| {
    walls = List.fold(List.map_with_index(List.repeat(0, 25), |_zero, i| i), { black: List.repeat(Bool.False, cell_count), r: U64.bitwise_xor(number, 7046029254386353131) }, |acc, c| {
        r = Rng.step(acc.r)
        if r % 4 == 0 { { black: RocList.replace_at(RocList.replace_at(acc.black, c, Bool.True), 48 - c, Bool.True), r: r } } else { { black: acc.black, r: r } }
    })
    black = walls.black
    rays = List.map(all_cells, |c| if List.get(black, c) ?? Bool.True { [] } else { rays_from(black, c) })
    order = shuffle(cell_count, walls.r)
    lighting = List.fold(order.order, { bulbs: List.repeat(Bool.False, cell_count), lit: List.repeat(Bool.False, cell_count) }, |acc, c| {
        dark = !(List.get(black, c) ?? Bool.True) and !(List.get(acc.lit, c) ?? Bool.True)
        if dark {
            shone = List.fold(List.get(rays, c) ?? [], RocList.replace_at(acc.lit, c, Bool.True), |lit, k| RocList.replace_at(lit, k, Bool.True))
            { bulbs: RocList.replace_at(acc.bulbs, c, Bool.True), lit: shone }
        } else {
            acc
        }
    })
    bulbs = lighting.bulbs
    clues = List.map(all_cells, |c| if List.get(black, c) ?? Bool.False { List.count_if(neighbours(c), |n| List.get(bulbs, n) ?? Bool.False).to_u8_wrap() } else { 255 })
    { number: number, black: black, clues: clues, rays: rays, bulbs: bulbs }
}

## Tries the next number in the chain until a puzzle has exactly one answer,
## keeping the fortieth try whatever happens.
unique_puzzle : U64, U64 -> Puzzle
unique_puzzle = |number, tries| {
    made = make_puzzle(number)
    if tries >= 39 or solution_count(made) == 1 { made } else { unique_puzzle(Rng.step(number), tries + 1) }
}

## Counts the answers up to two, deciding the white cells in index order as a
## bulb (1) first, then as empty (2).
solution_count : Puzzle -> U64
solution_count = |made| {
    white = List.keep_if(all_cells, |c| !(List.get(made.black, c) ?? Bool.True))
    count_from(made, white, List.repeat(0, cell_count), 0, 0)
}

count_from : Puzzle, List(U64), List(U8), U64, U64 -> U64
count_from = |made, white, state, i, found| {
    if found >= 2 {
        found
    } else {
        match List.get(white, i) {
            Err(_) => found + 1
            Ok(c) => {
                seen = List.any(List.get(made.rays, c) ?? [], |k| (List.get(state, k) ?? 0) == 1)
                with_bulb =
                    if seen {
                        found
                    } else {
                        lit_state = RocList.replace_at(state, c, 1)
                        if feasible(made, white, lit_state, i + 1) { count_from(made, white, lit_state, i + 1, found) } else { found }
                    }
                empty_state = RocList.replace_at(state, c, 2)
                if feasible(made, white, empty_state, i + 1) { count_from(made, white, empty_state, i + 1, with_bulb) } else { with_bulb }
            }
        }
    }
}

## No wall has too many or too few possible bulbs, and every cell decided
## empty is lit or can still be lit by an undecided cell in its rays.
feasible : Puzzle, List(U64), List(U8), U64 -> Bool
feasible = |made, white, state, decided| {
    walls_ok = List.all(all_cells, |c| {
        if List.get(made.black, c) ?? Bool.False {
            around = List.keep_if(neighbours(c), |n| !(List.get(made.black, n) ?? Bool.True))
            bulbs = List.count_if(around, |n| (List.get(state, n) ?? 0) == 1)
            open = List.count_if(around, |n| (List.get(state, n) ?? 0) == 0)
            clue = (List.get(made.clues, c) ?? 0).to_u64()
            bulbs <= clue and bulbs + open >= clue
        } else {
            Bool.True
        }
    })
    walls_ok and List.all(List.take_first(white, decided), |c| {
        if (List.get(state, c) ?? 0) == 2 {
            List.any(List.get(made.rays, c) ?? [], |k| (List.get(state, k) ?? 0) != 2)
        } else {
            Bool.True
        }
    })
}

# --- the player's grid -------------------------------------------------------------

mark_at : Model, U64 -> U8
mark_at = |model, c| List.get(model.marks, c) ?? 0

is_wall : Model, U64 -> Bool
is_wall = |model, c| List.get(model.black, c) ?? Bool.False

is_bulb : Model, U64 -> Bool
is_bulb = |model, c| mark_at(model, c) == 1

rays_of : Model, U64 -> List(U64)
rays_of = |model, c| List.get(model.rays, c) ?? []

is_lit : Model, U64 -> Bool
is_lit = |model, c| !is_wall(model, c) and (is_bulb(model, c) or List.any(rays_of(model, c), |k| is_bulb(model, k)))

glares : Model, U64 -> Bool
glares = |model, c| is_bulb(model, c) and List.any(rays_of(model, c), |k| is_bulb(model, k))

white_count : Model -> U64
white_count = |model| List.count_if(model.black, |b| !b)

lit_count : Model -> U64
lit_count = |model| List.count_if(all_cells, |c| is_lit(model, c))

glare_count : Model -> U64
glare_count = |model| List.count_if(all_cells, |c| glares(model, c))

wall_cells : Model -> List(U64)
wall_cells = |model| List.keep_if(all_cells, |c| is_wall(model, c))

clue_at : Model, U64 -> U8
clue_at = |model, c| List.get(model.clues, c) ?? 0

walls_right : Model -> U64
walls_right = |model| List.count_if(wall_cells(model), |c| List.count_if(neighbours(c), |n| is_bulb(model, n)) == clue_at(model, c).to_u64())

solved : Model -> Bool
solved = |model| lit_count(model) == white_count(model) and glare_count(model) == 0 and walls_right(model) == List.len(wall_cells(model))

# --- goal, par, budget, danger -----------------------------------------------------

## Par: the answer's bulbs plus four spare changes for marks and corrections.
par : Model -> U64
par = |model| List.count_if(model.bulbs, |b| b) + 4

## The move budget: par plus slack that shrinks two per level (18 at level 1,
## floor 6 from level 7). Solving must land on or before the budget move.
budget : Model -> U64
budget = |model| par(model) + (if model.level >= 7 { 6 } else { 20 - model.level * 2 })

moves_left : Model -> U64
moves_left = |model| if model.moves < budget(model) { budget(model) - model.moves } else { 0 }

wall_bulbs : Model, U64 -> U64
wall_bulbs = |model, c| List.count_if(neighbours(c), |n| is_bulb(model, n))

## Walls already over their clue.
overfull_walls : Model -> List(U64)
overfull_walls = |model| List.keep_if(wall_cells(model), |c| wall_bulbs(model, c) > clue_at(model, c).to_u64())

## Walls that can no longer reach their clue: every open neighbour is a
## white cell with no mark yet.
starved_walls : Model -> List(U64)
starved_walls = |model| List.keep_if(wall_cells(model), |c| {
    open = List.count_if(neighbours(c), |n| !is_wall(model, n) and mark_at(model, n) == 0)
    wall_bulbs(model, c) + open < clue_at(model, c).to_u64()
})

## Dark cells nothing can light any more: the cell and everything in its
## rays is marked no-bulb (a bulb there would have lit it).
stranded_dark : Model -> List(U64)
stranded_dark = |model| List.keep_if(all_cells, |c| {
    !is_wall(model, c) and !is_lit(model, c) and mark_at(model, c) != 0 and List.all(rays_of(model, c), |k| mark_at(model, k) != 0)
})

## Human-readable reasons the position is in trouble, empty when on track.
danger_reasons : Model -> List(Str)
danger_reasons = |model| {
    glare = if glare_count(model) > 0 { ["${glare_count(model).to_str()} bulb(s) shining on another bulb (!)"] } else { [] }
    over = List.map(overfull_walls(model), |c| "wall ${cell_name(c)} has ${wall_bulbs(model, c).to_str()} bulbs, clue ${clue_at(model, c).to_str()}")
    starved = List.map(starved_walls(model), |c| "wall ${cell_name(c)} can no longer reach clue ${clue_at(model, c).to_str()}")
    stranded = List.map(stranded_dark(model), |c| "${cell_name(c)} is dark with nowhere left to light it from")
    clock = if !model.won and !model.lost and moves_left(model) <= 3 { ["only ${moves_left(model).to_str()} move(s) left"] } else { [] }
    List.concat(List.concat(glare, over), List.concat(List.concat(starved, stranded), clock))
}

cell_description : Model, U64 -> Str
cell_description = |model, c| {
    mark = mark_at(model, c)
    if is_wall(model, c) {
        "a wall, clue ${clue_at(model, c).to_str()} (${wall_bulbs(model, c).to_str()} bulb(s) touching)"
    } else if mark == 1 and glares(model, c) {
        "a bulb shining on another bulb"
    } else if mark == 1 {
        "a bulb"
    } else if mark == 2 {
        "marked no-bulb${if is_lit(model, c) { ", lit" } else { ", dark" }}"
    } else if is_lit(model, c) {
        "empty and lit"
    } else {
        "empty and dark"
    }
}

# --- commands --------------------------------------------------------------------

## Every state-changing command — including notices for rejected presses and
## cursor moves — is recorded in history under a canonical spelling that
## replays to the same state, so snapshots stay seed+history+hash. Only a
## truly identical result (empty input, a non-click pointer event, repeating
## the notice already on screen) records nothing.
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
id_cohort_base_update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        model
    } else {
        { ..next, history: List.append(model.history, canonical(model, next, command)) }
    }
}

## Cells already named by a paid hint in the current puzzle attempt, derived
## by simulating the marks from history since the last new/next/reset
## boundary. History keeps the legacy bare "hint" spelling (so old snapshots
## replay exactly), yet re-asking about a cell already named is free, and
## hints bought on earlier puzzles no longer tax this one.
hinted_cells : Model -> List(U64)
hinted_cells = |model| {
    fresh = { marks: List.repeat(0, cell_count), undo: [], moves: 0, hinted: [] }
    end = List.fold(model.history, fresh, |acc, entry| {
        if entry == "new" or entry == "next" or entry == "skip" {
            fresh
        } else if entry == "reset" {
            { ..fresh, hinted: acc.hinted }
        } else if entry == "hint" {
            wrong = List.keep_if(all_cells, |c| !is_wall(model, c) and ((List.get(acc.marks, c) ?? 0) == 1) != (List.get(model.bulbs, c) ?? Bool.False))
            cell = List.first(wrong) ?? no_cell
            if cell == no_cell or List.any(acc.hinted, |seen| seen == cell) or List.len(acc.hinted) >= 3 {
                acc
            } else {
                { ..acc, hinted: List.append(acc.hinted, cell), moves: acc.moves + 1 }
            }
        } else if entry == "undo" {
            match List.last(acc.undo) {
                Ok(change) => { ..acc, marks: RocList.replace_at(acc.marks, change.cell, change.mark), undo: List.drop_last(acc.undo, 1), moves: if acc.moves > 0 { acc.moves - 1 } else { 0 } }
                Err(_) => acc
            }
        } else {
            words = Str.split_on(lower_ascii(entry), " ")
            code = mark_code(List.get(words, 0) ?? "")
            cell = parse_cell(List.get(words, 1) ?? "")
            old = List.get(acc.marks, cell) ?? 0
            frozen = acc.moves > budget(model) or (solved({ ..model, marks: acc.marks }) and acc.moves <= budget(model) and acc.moves > 0)
            if List.len(words) == 2 and code <= 2 and cell != no_cell and !is_wall(model, cell) and old != code and !frozen {
                { ..acc, marks: RocList.replace_at(acc.marks, cell, code), undo: List.append(acc.undo, { cell: cell, mark: old }), moves: acc.moves + 1 }
            } else {
                acc
            }
        }
    })
    end.hinted
}

## Live score: lit cells pay, moves and hints cost, solving banks a bonus
## that grows with the level.
skip_count : Model -> U64
skip_count = |model| List.count_if(model.history, |entry| entry == "skip")

## Resets of the current puzzle since it was dealt (grade penalty).
reset_count : Model -> U64
reset_count = |model| {
    end = List.fold(model.history, 0, |acc, entry| if entry == "new" or entry == "next" or entry == "skip" { 0 } else if entry == "reset" { acc + 1 } else { acc })
    end
}

score : Model -> U64
score = |model| {
    hints = List.len(hinted_cells(model))
    earned = lit_count(model) * 10 + walls_right(model) * 15 + (if model.won { 500 + (model.level - 1) * 100 } else { 0 })
    spent = model.moves * 2 + hints * 50 + glare_count(model) * 25 + skip_count(model) * 100
    if earned > spent { earned - spent } else { 0 }
}

## S-F grade for a win: spare moves past the answer's bulb count, plus
## two per hint, one per reset of this puzzle, two per skipped puzzle.
## S is reachable (bulbs only, at most one spare move, no hints/resets/skips).
grade : Model -> Str
grade = |model| {
    if !model.won {
        "-"
    } else {
        bulbs = List.count_if(model.bulbs, |b| b)
        spare = if model.moves > bulbs { model.moves - bulbs } else { 0 }
        penalty = spare + List.len(hinted_cells(model)) * 2 + reset_count(model) + skip_count(model) * 2
        if penalty <= 1 { "S" } else if penalty <= 4 { "A" } else if penalty <= 8 { "B" } else if penalty <= 12 { "C" } else if penalty <= 16 { "D" } else { "F" }
    }
}

## First cell where the player's mark disagrees with the unique answer:
## a missing bulb, or a bulb that should not be there. Naming it costs score.
hint_cell : Model -> U64
hint_cell = |model| {
    wrong = List.keep_if(all_cells, |c| !is_wall(model, c) and is_bulb(model, c) != (List.get(model.bulbs, c) ?? Bool.False))
    List.first(wrong) ?? no_cell
}

## Why the hinted cell is wrong, in board terms the player can check.
hint_reason : Model, U64 -> Str
hint_reason = |model, cell| {
    name = cell_name(cell)
    if List.get(model.bulbs, cell) ?? Bool.False {
        dark = List.count_if(List.append(rays_of(model, cell), cell), |k| !is_lit(model, k))
        hungry = List.keep_if(neighbours(cell), |n| is_wall(model, n) and wall_bulbs(model, n) < clue_at(model, n).to_u64())
        wall_note = match List.first(hungry) {
            Ok(w) => "; wall ${cell_name(w)} still needs ${(clue_at(model, w).to_u64() - wall_bulbs(model, w)).to_str()} bulb(s)"
            Err(_) => ""
        }
        marked_note = if mark_at(model, cell) == 2 { " (clear its x mark first)" } else { "" }
        "${name} wants a bulb${marked_note} — it would light ${dark.to_str()} dark cell(s)${wall_note}."
    } else if glares(model, cell) {
        "the bulb at ${name} shines on another bulb; the answer leaves ${name} empty."
    } else {
        over = List.keep_if(neighbours(cell), |n| is_wall(model, n) and wall_bulbs(model, n) > clue_at(model, n).to_u64())
        match List.first(over) {
            Ok(w) => "the bulb at ${name} overfills wall ${cell_name(w)} (clue ${clue_at(model, w).to_str()}); remove it."
            Err(_) => "the bulb at ${name} is wrong — no dark cell or wall needs it; the answer leaves ${name} empty."
        }
    }
}

## A fresh attempt at a puzzle, keeping seed and history (update appends the
## canonical command); the caller sets the message.
fresh_attempt : Model, U64, U64 -> Model
fresh_attempt = |model, wanted, level| {
    fresh = puzzle_model(model.seed, wanted, level)
    { ..fresh, history: model.history }
}

is_fresh : Model -> Bool
is_fresh = |model| model.moves == 0 and List.is_empty(model.undo) and !model.won and !model.lost and List.all(model.marks, |m| m == 0) and List.is_empty(hinted_cells(model))

## Next/New: after a win, a fresh puzzle one level harder (cap 9); after
## running out of moves, the same puzzle one level easier (floor 1); mid-game,
## a skip to a fresh puzzle at the same level.
advance : Model -> Model
advance = |model| {
    if model.won {
        level = if model.level < 9 { model.level + 1 } else { 9 }
        fresh = fresh_attempt(model, Rng.step(model.puzzle), level)
        { ..fresh, message: "Level ${level.to_str()} — fresh puzzle, budget ${budget(fresh).to_str()} moves (par ${par(fresh).to_str()}). ${intro}" }
    } else if model.lost {
        level = if model.level > 1 { model.level - 1 } else { 1 }
        fresh = fresh_attempt(model, model.puzzle, level)
        { ..fresh, message: "Retry at level ${level.to_str()} — same puzzle, budget ${budget(fresh).to_str()} moves (par ${par(fresh).to_str()})." }
    } else {
        fresh = fresh_attempt(model, Rng.step(model.puzzle), model.level)
        { ..fresh, message: "Skipped (-100 score, grade penalty) — fresh puzzle at level ${model.level.to_str()}, budget ${budget(fresh).to_str()} moves (par ${par(fresh).to_str()})." }
    }
}

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset =>
        if is_fresh(model) {
            { ..model, message: "Already a fresh attempt at level ${model.level.to_str()} — budget ${budget(model).to_str()} moves, par ${par(model).to_str()}." }
        } else {
            fresh = fresh_attempt(model, model.puzzle, model.level)
            { ..fresh, message: "Restarted this puzzle at level ${model.level.to_str()} — budget ${budget(fresh).to_str()} moves, par ${par(fresh).to_str()}." }
        }
    NewPuzzle => advance(model)
    NextPuzzle => advance(model)
    SetMark(cell, mark) => set_mark(model, cell, mark)
    Toggle(cell) => {
        mark = if is_bulb(model, cell) { 0 } else { 1 }
        set_mark(model, cell, mark)
    }
    ToggleCursor => {
        mark = if is_bulb(model, model.cursor) { 0 } else { 1 }
        set_mark(model, model.cursor, mark)
    }
    MarkCursor(mark) => set_mark(model, model.cursor, mark)
    MoveCursor(dir) => {
        cell = wrapped_step(model.cursor, dir)
        { ..model, cursor: cell, message: "Cursor ${cell_name(cell)}: ${cell_description(model, cell)}." }
    }
    CursorTo(cell) => { ..model, cursor: cell, message: "Cursor ${cell_name(cell)}: ${cell_description(model, cell)}." }
    UndoLast =>
        match List.last(model.undo) {
            Ok(entry) => {
                marks = RocList.replace_at(model.marks, entry.cell, entry.mark)
                moves = if model.moves > 0 { model.moves - 1 } else { 0 }
                reopened = if model.won { " Puzzle reopened." } else if model.lost { " Back within budget." } else { "" }
                { ..model, marks: marks, undo: List.drop_last(model.undo, 1), moves: moves, won: Bool.False, lost: Bool.False, cursor: entry.cell, message: "Undid the change to ${cell_name(entry.cell)}.${reopened}" }
            }
            Err(_) => { ..model, message: "ERROR: nothing to undo." }
        }
    Hint =>
        if model.won {
            { ..model, message: "Already solved — Next for level ${(if model.level < 9 { model.level + 1 } else { 9 }).to_str()}, Reset to replay, Undo to reopen." }
        } else if model.lost {
            { ..model, message: "Out of moves — Undo to recover, Next to retry easier, Reset to restart." }
        } else {
            cell = hint_cell(model)
            if cell == no_cell {
                { ..model, message: "Every bulb is right — the board should be solved; check the no-bulb marks." }
            } else if !List.any(hinted_cells(model), |seen| seen == cell) and List.len(hinted_cells(model)) >= 3 {
                { ..model, message: "ERROR: hint limit reached (3 per puzzle, resets do not refund) — no hint given, nothing charged." }
            } else {
                paid = List.any(hinted_cells(model), |seen| seen == cell)
                if paid {
                    { ..model, cursor: cell, message: "Hint (already paid): ${hint_reason(model, cell)}" }
                } else {
                    charged = { ..model, cursor: cell, moves: model.moves + 1 }
                    if charged.moves > budget(charged) {
                        { ..charged, lost: Bool.True, message: "Hint (-50, +1 move): ${hint_reason(model, cell)} Out of moves (${charged.moves.to_str()}/${budget(charged).to_str()}). Undo to recover, Next to retry this puzzle easier, Reset to restart." }
                    } else {
                        { ..charged, message: "Hint (-50, +1 move, ${(3 - List.len(hinted_cells(model)) - 1).to_str()} left): ${hint_reason(model, cell)}" }
                    }
                }
            }
        }
    HintRefused =>
        if model.won or model.lost or hint_cell(model) == no_cell or (!List.any(hinted_cells(model), |seen| seen == hint_cell(model)) and List.len(hinted_cells(model)) >= 3) {
            apply(model, Hint)
        } else {
            { ..model, message: "Hints are available — press Hint (-50, +1 move) or type hint." }
        }
    Help => { ..model, message: "Light every white cell within ${budget(model).to_str()} moves (par ${par(model).to_str()}): bulbs shine to the walls, never on another bulb, each wall's number counts its bulbs. bulb/mark/clear B3, B3 toggles, arrows move the cursor, hint (-50, +1 move, max 3)/undo/next/reset. Win grades S-F: spare moves, hints, resets and skips all count against you." }
    Status => { ..model, message: status_line(model) }
    Invalid => { ..model, message: "ERROR: not understood — try bulb B3, mark B3, B3, arrows, hint, undo, next, reset, or help." }
    Silent => model
}

## One cursor step, wrapping around the edges so no arrow press is dead.
## Directions: 0 right, 1 down, 2 left, 3 up.
wrapped_step : U64, U8 -> U64
wrapped_step = |c, dir| {
    x = c % side
    y = c / side
    if dir == 0 {
        y * side + (if x + 1 < side { x + 1 } else { 0 })
    } else if dir == 1 {
        (if y + 1 < side { y + 1 } else { 0 }) * side + x
    } else if dir == 2 {
        y * side + (if x > 0 { x - 1 } else { side - 1 })
    } else {
        (if y > 0 { y - 1 } else { side - 1 }) * side + x
    }
}

## Sets a white cell to empty (0), a bulb (1) or a no-bulb mark (2). Every
## refusal answers with a notice and moves the cursor to the cell in question;
## a change that solves on or before the budget move wins, and any change
## past the budget loses (Undo recovers, Next retries easier).
set_mark : Model, U64, U8 -> Model
set_mark = |model, cell, mark| {
    old = mark_at(model, cell)
    name = cell_name(cell)
    if model.won {
        { ..model, cursor: cell, message: "Already solved — Next for level ${(if model.level < 9 { model.level + 1 } else { 9 }).to_str()}, Reset to replay, Undo to reopen." }
    } else if model.lost {
        { ..model, cursor: cell, message: "Out of moves — Undo to recover, Next to retry easier, Reset to restart." }
    } else if is_wall(model, cell) {
        { ..model, cursor: cell, message: "ERROR: ${name} is a wall (clue ${clue_at(model, cell).to_str()}) — bulbs and marks go on white cells." }
    } else if old == mark {
        already = if mark == 1 { "already has a bulb" } else if mark == 2 { "is already marked no-bulb" } else { "is already clear" }
        { ..model, cursor: cell, message: "ERROR: ${name} ${already}." }
    } else {
        marked = { ..model, marks: RocList.replace_at(model.marks, cell, mark), undo: List.append(model.undo, { cell: cell, mark: old }), moves: model.moves + 1, cursor: cell }
        if solved(marked) and marked.moves <= budget(marked) {
            won_model = { ..marked, won: Bool.True }
            { ..won_model, message: "Solved in ${marked.moves.to_str()} moves (par ${par(marked).to_str()}) — grade ${grade(won_model)}, score ${score(won_model).to_str()}. Next deals level ${(if model.level < 9 { model.level + 1 } else { 9 }).to_str()}." }
        } else if marked.moves > budget(marked) {
            { ..marked, lost: Bool.True, message: "Out of moves (${marked.moves.to_str()}/${budget(marked).to_str()})${if solved(marked) { " — lit, but over budget" } else { "" }}. Undo to recover, Next to retry this puzzle easier, Reset to restart." }
        } else if mark == 1 and glares(marked, cell) {
            { ..marked, message: "The bulb at ${name} shines on another bulb." }
        } else if mark == 1 {
            over = List.keep_if(neighbours(cell), |n| is_wall(marked, n) and wall_bulbs(marked, n) > clue_at(marked, n).to_u64())
            match List.first(over) {
                Ok(w) => { ..marked, message: "Bulb at ${name} — DANGER: wall ${cell_name(w)} now has ${wall_bulbs(marked, w).to_str()} bulbs, clue ${clue_at(marked, w).to_str()}." }
                Err(_) => { ..marked, message: "Bulb at ${name} — lit ${lit_count(marked).to_str()}/${white_count(marked).to_str()}, ${(white_count(marked) - lit_count(marked)).to_str()} dark left, ${moves_left(marked).to_str()} move(s) left." }
            }
        } else if mark == 2 {
            { ..marked, message: "${name} is marked as no bulb." }
        } else {
            { ..marked, message: "Cleared ${name}." }
        }
    }
}

mark_word : U8 -> Str
mark_word = |mark| if mark == 1 { "bulb" } else if mark == 2 { "mark" } else { "clear" }

direction_word : U8 -> Str
direction_word = |dir| if dir == 0 { "right" } else if dir == 1 { "down" } else if dir == 2 { "left" } else { "up" }

## The canonical spelling recorded in history. Each one replays to the same
## state from the same position: a refused toggle records the bare cell (which
## toggles and is refused again), a refused set records the attempted set, a
## paid hint keeps the legacy bare spelling (hinted_cells derives repeats), and a
## refused hint records hint-refused so it is never charged.
canonical : Model, Model, Command -> Str
canonical = |model, next, command| match command {
    Reset => "reset"
    NewPuzzle => if model.won or model.lost { "new" } else { "skip" }
    NextPuzzle => if model.won or model.lost { "next" } else { "skip" }
    SetMark(cell, mark) => "${mark_word(mark)} ${cell_name(cell)}"
    Toggle(cell) =>
        if model.won or model.lost or is_wall(model, cell) {
            cell_name(cell)
        } else {
            "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
        }
    ToggleCursor =>
        if model.won or model.lost or is_wall(model, model.cursor) {
            cell_name(model.cursor)
        } else {
            "${mark_word(mark_at(next, model.cursor))} ${cell_name(model.cursor)}"
        }
    MarkCursor(mark) => "${mark_word(mark)} ${cell_name(model.cursor)}"
    MoveCursor(dir) => direction_word(dir)
    CursorTo(cell) => "cursor ${cell_name(cell)}"
    UndoLast => "undo"
    Hint =>
        if model.won or model.lost or hint_cell(model) == no_cell or (!List.any(hinted_cells(model), |seen| seen == hint_cell(model)) and List.len(hinted_cells(model)) >= 3) {
            "hint-refused"
        } else {
            "hint"
        }
    HintRefused => "hint-refused"
    Help => "help"
    Status => "status"
    Invalid => "invalid"
    Silent => ""
}

## clear, bulb or mark as 0, 1 or 2, and 3 for any other word.
mark_code : Str -> U8
mark_code = |word| if word == "clear" { 0 } else if word == "bulb" { 1 } else if word == "mark" { 2 } else { 3 }

cell_char : Model, U64 -> Str
cell_char = |model, c| {
    mark = mark_at(model, c)
    if is_wall(model, c) {
        clue_at(model, c).to_str()
    } else if mark == 1 and glares(model, c) {
        "!"
    } else if mark == 1 {
        "@"
    } else if mark == 2 {
        "x"
    } else if is_lit(model, c) {
        "+"
    } else {
        "."
    }
}

wall_texts : Model -> List(Str)
wall_texts = |model| List.map(wall_cells(model), |c| "${cell_name(c)} ${clue_at(model, c).to_str()}")

## One-line verdict: solved, out of moves, DANGER with reasons, or on track.
status_line : Model -> Str
status_line = |model| {
    if model.won {
        "Status: SOLVED in ${model.moves.to_str()} moves (par ${par(model).to_str()}) — grade ${grade(model)}, score ${score(model).to_str()}. Next escalates to level ${(if model.level < 9 { model.level + 1 } else { 9 }).to_str()}, Reset replays, Undo reopens."
    } else if model.lost {
        "Status: OUT OF MOVES (${model.moves.to_str()}/${budget(model).to_str()}) — Undo recovers, Next retries this puzzle easier, Reset restarts."
    } else {
        danger = danger_reasons(model)
        if List.is_empty(danger) {
            dark = white_count(model) - lit_count(model)
            walls_off = List.len(wall_cells(model)) - walls_right(model)
            "Status: on track — ${dark.to_str()} dark, ${walls_off.to_str()} wall(s) to fix, ${moves_left(model).to_str()} move(s) left."
        } else {
            "Status: DANGER — ${Str.join_with(danger, "; ")}."
        }
    }
}

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else if model.lost { "out of moves" } else { "solving" }
    title = "AKARI 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  level ${model.level.to_str()}  ${state}"
    goal = "Goal: light all ${white_count(model).to_str()} white cells, no glare, every wall exact · Par ${par(model).to_str()} · Budget ${budget(model).to_str()} · Moves left ${moves_left(model).to_str()}"
    stats = "Lit ${lit_count(model).to_str()}/${white_count(model).to_str()} · Glare ${glare_count(model).to_str()} · Walls right ${walls_right(model).to_str()}/${List.len(wall_cells(model)).to_str()} · Moves ${model.moves.to_str()} · Cursor ${cell_name(model.cursor)} · Hints ${List.len(hinted_cells(model)).to_str()}/3 · Skips ${skip_count(model).to_str()} · Score ${score(model).to_str()}${if model.won { " · Grade ${grade(model)}" } else { "" }}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${goal}\n${stats}\n${status_line(model)}\n${model.message}\n${help_line(model)}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## A deterministic digest of the puzzle and the player's marks. Deliberately
## unchanged by level/cursor/lost: legacy snapshots verify against this hash
## and replay derives the rest from history.
hash : Model -> U64
hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.append(model.marks, won_flag)
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| Rng.step(U64.bitwise_xor(h, w.to_u64())))
}

## Public records hold the walls and the player's marks, never the answer.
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
    outcome = if model.won { "won" } else if model.lost { "lost" } else { "in_progress" }
    cells = Str.join_with(List.map(all_cells, |c| cell_char(model, c)), "")
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("akari-lightup") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "walls", value: RocJson.from_strings(wall_texts(model)) },
        { key: "cells", value: RocJson.String(cells) },
        { key: "lit", value: RocJson.Number(lit_count(model).to_str()) },
        { key: "white", value: RocJson.Number(white_count(model).to_str()) },
        { key: "glare", value: RocJson.Number(glare_count(model).to_str()) },
        { key: "walls_right", value: RocJson.Number(walls_right(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "par", value: RocJson.Number(par(model).to_str()) },
        { key: "budget", value: RocJson.Number(budget(model).to_str()) },
        { key: "moves_left", value: RocJson.Number(moves_left(model).to_str()) },
        { key: "cursor", value: RocJson.String(cell_name(model.cursor)) },
        { key: "hints_used", value: RocJson.Number(List.len(hinted_cells(model)).to_str()) },
        { key: "hints_left", value: RocJson.Number((3 - List.len(hinted_cells(model))).to_str()) },
        { key: "skips", value: RocJson.Number(skip_count(model).to_str()) },
        { key: "resets", value: RocJson.Number(reset_count(model).to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("akari-lightup") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${lit_count(model).to_str()} of ${white_count(model).to_str()} cells lit, ${model.moves.to_str()} moves") },
        ]) },
    ]), "{}")
}

cell_name : U64 -> Str
cell_name = |cell| {
    letter = bytes_to_str([(cell / side + 65).to_u8_wrap()], "?")
    "${letter}${(cell % side + 1).to_str()}"
}

## A cell name such as b3: row letter a-g, then column 1-7.
parse_cell : Str -> U64
parse_cell = |word| {
    bytes = Str.to_utf8(word)
    letter = List.get(bytes, 0) ?? 0
    digit = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and letter >= 97 and letter <= 103 and digit >= 49 and digit <= 55 {
        (letter - 97).to_u64() * side + (digit - 49).to_u64()
    } else {
        no_cell
    }
}

## Direction words and button glyphs as 0 right, 1 down, 2 left, 3 up,
## and 4 for anything else. The [<] [^] [v] [>] deck buttons send their
## glyph (or the word); WASD works too.
direction_code : Str -> U8
direction_code = |word| {
    if word == "right" or word == ">" or word == "d" or word == "east" or word == "arrowright" {
        0
    } else if word == "down" or word == "v" or word == "s" or word == "south" or word == "arrowdown" {
        1
    } else if word == "left" or word == "<" or word == "a" or word == "west" or word == "arrowleft" {
        2
    } else if word == "up" or word == "^" or word == "w" or word == "north" or word == "arrowup" {
        3
    } else {
        4
    }
}

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 200 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        count = List.len(args)
        first = List.get(args, 0) ?? ""
        second = List.get(args, 1) ?? ""
        if text == "" {
            Silent
        } else if Str.starts_with(text, "{") {
            event(raw)
        } else if count == 2 and mark_code(first) <= 2 and parse_cell(second) != no_cell {
            SetMark(parse_cell(second), mark_code(first))
        } else if count == 2 and (first == "toggle" or first == "select" or first == "press") and parse_cell(second) != no_cell {
            Toggle(parse_cell(second))
        } else if count == 2 and (first == "cursor" or first == "go" or first == "goto") and parse_cell(second) != no_cell {
            CursorTo(parse_cell(second))
        } else if count == 2 and first == "hint" {
            Invalid
        } else if count != 1 {
            Invalid
        } else if first == "reset" or first == "restart" or first == "again" {
            Reset
        } else if first == "new" or first == "deal" {
            NewPuzzle
        } else if first == "next" or first == "skip" or first == "continue" {
            NextPuzzle
        } else if first == "undo" or first == "u" or first == "takeback" {
            UndoLast
        } else if first == "hint" {
            Hint
        } else if first == "hint-refused" {
            HintRefused
        } else if first == "help" or first == "?" or first == "rules" {
            Help
        } else if first == "status" or first == "score" or first == "goal" or first == "par" {
            Status
        } else if first == "invalid" {
            Invalid
        } else if direction_code(first) <= 3 {
            MoveCursor(direction_code(first))
        } else if first == "toggle" or first == "place" or first == "bulb" or first == "space" or first == "enter" or first == "press" or first == "select" {
            ToggleCursor
        } else if first == "mark" or first == "x" {
            MarkCursor(2)
        } else if first == "clear" or first == "erase" {
            MarkCursor(0)
        } else if parse_cell(first) != no_cell {
            Toggle(parse_cell(first))
        } else {
            Invalid
        }
    }
}

## A primary click on a cell of the text view toggles a bulb there; a click
## off the grid gets a notice, while non-click pointer traffic (presses,
## moves) stays silent so it cannot spam the history.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        valid = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        if !valid {
            Silent
        } else if x >= 4 and y >= 1 and (x - 4) / 2 < side and y - 1 < side {
            Toggle((y - 1) * side + (x - 4) / 2)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    columns = List.map_with_index(List.repeat(0, side), |_zero, i| i)
    header = "   ${Str.join_with(List.map(columns, |col| " ${(col + 1).to_str()}"), "")}"
    rows = List.map(columns, |row| {
        letter = bytes_to_str([(row + 65).to_u8_wrap()], "?")
        "${letter}  ${Str.join_with(List.map(columns, |col| " ${cell_char(model, row * side + col)}"), "")}"
    })
    List.concat([header], rows)
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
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
id_raw_snapshot = |model| HistorySave.write(model.seed, model.history, hash(model))

## Replay restore, tolerant of legacy spellings: a pre-YL snapshot records a
## mid-game skip as "new"/"next" where today it canonicalises to "skip", so
## history spelling is not required to match — every entry must still change
## the game and the replayed hash must match the saved hash.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        history = save_strings(doc, "history")
        replay = List.fold(history, { model: init(save_number(doc, "seed")), ok: Bool.True }, |acc, line| {
            next = update(acc.model, 0, line)
            { model: next, ok: acc.ok and next != acc.model }
        })
        valid = save_number(doc, "version") == 1 and replay.ok and hash(replay.model).to_str() == save_string(doc, "hash")
        if valid { replay.model } else { init(0) }
    }
    Err(_) => init(0)
}

save_field : RocJson, Str -> RocJson
save_field = |json, key| match RocJson.get(json, key) {
    Ok(value) => value
    Err(_) => RocJson.Null
}

save_number : RocJson, Str -> U64
save_number = |json, key| match RocJson.as_number(save_field(json, key)) {
    Ok(text) => match U64.from_str(text) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

save_string : RocJson, Str -> Str
save_string = |json, key| match RocJson.as_string(save_field(json, key)) {
    Ok(value) => value
    Err(_) => ""
}

save_strings : RocJson, Str -> List(Str)
save_strings = |json, key| match RocJson.as_array(save_field(json, key)) {
    Ok(values) => List.map(values, |value| match RocJson.as_string(value) {
        Ok(text) => text
        Err(_) => ""
    })
    Err(_) => []
}

# --- small helpers -------------------------------------------------------------------

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")


# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## Every bulb of the hidden answer placed in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |c| List.get(model.bulbs, c) ?? Bool.False), |c| "bulb ${cell_name(c)}")

answer_text : Model -> Str
answer_text = |model| Str.join_with(List.map(model.bulbs, |b| if b { "@" } else { "." }), "")

## List.set reports an index out of range; every index here is in range.

expect {
    m = init(0)
    m.puzzle == 8748534153485358512 and wall_texts(m) == ["A2 0", "A4 0", "A5 1", "A7 1", "B7 0", "C4 2", "C6 1", "D3 3", "D5 2", "E2 3", "E4 2", "F1 1", "G1 1", "G3 1", "G4 0", "G6 0"] and answer_text(m) == ".....@...@........@...@.@..@@.@..@.....@...@....."
}

expect {
    m = init(7)
    m.puzzle == 7 and wall_texts(m) == ["A2 1", "A3 1", "B5 3", "C1 0", "C3 1", "E5 0", "E7 2", "F3 2", "G5 1", "G6 0"] and answer_text(m) == "@...@....@..@.....@........@..@.....@....@...@..."
}

# The first try for seed 0 has two answers, so the chain moves on; the kept
# puzzles have exactly one, and placing the answer's bulbs wins.
expect solution_count(make_puzzle(0)) == 2
expect List.all(List.map_with_index(List.repeat(0, 8), |_zero, i| i * 7919), |seed| {
    m = init(seed)
    made = { number: m.puzzle, black: m.black, clues: m.clues, rays: m.rays, bulbs: m.bulbs }
    solution_count(made) == 1 and play(seed, solve_commands(m)).won
})

expect hash(init(0)) == 18020022201095432539

expect {
    m = play(0, solve_commands(init(0)))
    refused = update(m, 0, "mark a1")
    reopened = update(m, 0, "undo")
    m.won and m.moves == 11 and par(m) == 15 and budget(m) == 33 and Str.starts_with(m.message, "Solved in 11 moves") and hash(m) == 12344094889902994748 and List.len(m.history) == 11 and refused.marks == m.marks and Str.contains(refused.message, "Already solved") and !reopened.won and reopened.moves == 10
}

expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":6,\"y\":3}"
    m = play(0, ["b3", "b3", "mark a1", "bulb a2", "undo", "clear a1", click])
    m.history == ["bulb B3", "clear B3", "mark A1", "bulb A2", "undo", "clear A1", "bulb C2"] and Str.starts_with(m.message, "Bulb at C2 — lit 5/") and hash(m) == 4942409421829827757 and lit_count(m) == 5 and restore(snapshot(m)) == m
}

expect {
    m = play(0, ["bulb a1", "bulb c1", "mark b1"])
    glare_count(m) == 2 and lit_count(m) == 7 and m.message == "B1 is marked as no bulb." and hash(m) == 9242550192108437378 and grid_lines(m) == ["    1 2 3 4 5 6 7", "A   ! 0 . 0 1 . 1", "B   x . . . . . 0", "C   ! + + 2 . 1 .", "D   + . 3 . 2 . .", "E   + 3 . 2 . . .", "F   1 . . . . . .", "G   1 . 1 0 . 0 ."]
}

expect {
    m = play(0, ["bulb a1", "bulb c1"])
    m.message == "The bulb at C1 shines on another bulb."
}

expect {
    m = play(0, ["new"])
    m.puzzle == 3040900993826735515 and wall_texts(m) == ["A1 1", "A5 0", "B1 1", "B3 0", "C4 0", "C7 3", "D2 1", "D6 2", "E1 0", "E4 1", "F5 2", "F7 1", "G3 1", "G7 0"] and answer_text(m) == ".@...........@@....@...@...@....@...@...@.@..@..." and hash(m) == 17227544844449740936 and m.history == ["skip"] and update(m, 0, "reset").puzzle == m.puzzle and update(m, 0, "reset").level == 1
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["bulb a1", "b2", "b2", "undo", "new", "d4", "mark e5"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    m.history == ["bulb A1", "bulb B2", "clear B2", "undo", "skip", "bulb D4", "mark E5"] and hash(m) == 2933067739660022559 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected presses answer with a notice and change no marks or moves; only
# empty input and non-click pointer traffic stay silent. Every notice
# snapshots and restores exactly.
expect {
    m = init(0)
    press = "{\"type\":\"pointer\",\"event\":\"press\",\"button\":\"primary\",\"is_click\":false,\"x\":6,\"y\":3}"
    List.all(["h1", "a8", "a2", "bulb a2", "clear a1", "lamp a1", "bulb a1 b1", "undo", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":1}"], |bad| {
        after = update(m, 0, bad)
        after.marks == m.marks and after.moves == 0 and after.message != m.message and restore(snapshot(after)) == after
    }) and update(m, 0, "") == m and update(m, 0, press) == m and Str.contains(update(m, 0, "bulb a2").message, "is a wall") and Str.contains(update(m, 0, "undo").message, "ERROR: nothing to undo") and Str.contains(update(m, 0, "reset").message, "Already a fresh attempt")
}

# Lane RF: hint names a wrong cell and costs score; score is live; Next deals
# a fresh puzzle; button row declared for the default-controls deck.
expect {
    m0 = init(3)
    hinted = update(m0, 0, "hint")
    cell = hint_cell(m0)
    cell != no_cell and Str.contains(hinted.message, "Hint (-50, +1 move") and
        Str.contains(view(m0), "[Hint]") and Str.contains(view(m0), "Score ")
}
expect {
    m0 = init(3)
    cell = hint_cell(m0)
    placed = update(m0, 0, "bulb ${cell_name(cell)}")
    score(placed) > 0 and update(placed, 0, "next").moves == 0 and
        restore(snapshot(update(m0, 0, "hint"))) == update(m0, 0, "hint")
}

# Lane VO: win escalates, reset keeps puzzle+level, cursor/buttons/aliases,
# goal/DANGER lines, state-sensitive button row.
expect {
    won = play(0, solve_commands(init(0)))
    next = update(won, 0, "next")
    restarted = update(next, 0, "bulb ${cell_name(next.cursor)}")
    reset = update(restarted, 0, "reset")
    won.won and Str.contains(view(won), "Status: SOLVED") and Str.contains(view(won), "[Next] [Reset] [Undo]") and
        !Str.contains(view(won), "[Hint]") and next.level == 2 and next.puzzle != won.puzzle and next.moves == 0 and
        budget(next) - par(next) == 16 and reset.puzzle == next.puzzle and reset.level == 2 and reset.moves == 0 and
        List.all(reset.marks, |mark| mark == 0) and restore(snapshot(reset)) == reset
}
expect {
    m0 = init(0)
    right = update(m0, 0, ">")
    down = update(right, 0, "v")
    wrapped = update(m0, 0, "<")
    toggled = update(m0, 0, "bulb")
    marked = update(m0, 0, "x")
    m0.cursor == 0 and cell_name(right.cursor) == "A2" and Str.contains(right.message, "a wall") and
        cell_name(down.cursor) == "B2" and cell_name(wrapped.cursor) == "A7" and is_bulb(toggled, 0) and
        mark_at(marked, 0) == 2 and cell_name(update(m0, 0, "go c3").cursor) == "C3" and
        Str.contains(view(m0), "Goal: light all 33 white cells") and Str.contains(view(m0), "Par 15 · Budget 33 · Moves left 33") and
        restore(snapshot(down)) == down
}
expect {
    glare = play(0, ["bulb a1", "bulb c1"])
    Str.contains(view(glare), "Status: DANGER") and Str.contains(view(glare), "shining on another bulb") and
        Str.contains(update(init(0), 0, "help").message, "within 33 moves") and
        Str.contains(update(init(0), 0, "status").message, "on track")
}

# Lane VO: losing by budget, recovery, and Next retrying easier. Toggling the
# cursor cell burns one move per press without ever solving.
expect {
    m0 = init(0)
    lost = List.fold(List.repeat("toggle", budget(m0) + 1), m0, |m, command| update(m, 0, command))
    refused = update(lost, 0, "bulb b1")
    recovered = update(lost, 0, "undo")
    retry = update(lost, 0, "next")
    lost.lost and !lost.won and lost.moves == budget(m0) + 1 and moves_left(lost) == 0 and
        Str.contains(view(lost), "Status: OUT OF MOVES") and Str.contains(view(lost), "[Undo] [Next] [Reset]") and
        refused.marks == lost.marks and Str.contains(refused.message, "Out of moves") and
        !recovered.lost and recovered.moves == budget(m0) and
        retry.puzzle == lost.puzzle and retry.level == 1 and retry.moves == 0 and !retry.lost and
        restore(snapshot(lost)) == lost and restore(snapshot(retry)) == retry
}
expect {
    won = play(0, solve_commands(init(0)))
    level2 = update(won, 0, "next")
    lost = List.fold(List.repeat("toggle", budget(level2) + 1), level2, |m, command| update(m, 0, command))
    retry = update(lost, 0, "next")
    lost.lost and lost.level == 2 and retry.level == 1 and retry.puzzle == lost.puzzle and
        budget(retry) - par(retry) == 18 and Str.contains(retry.message, "Retry at level 1")
}

# Lane VO: hints explain themselves, a repeat ask about the same cell is
# free, and hint cost does not leak into the next puzzle.
expect {
    m0 = init(0)
    hinted = update(m0, 0, "hint")
    wandered = update(update(hinted, 0, "mark g7"), 0, "undo")
    again = update(wandered, 0, "hint")
    fresh = update(hinted, 0, "next")
    Str.contains(hinted.message, "Hint (-50, +1 move, 2 left):") and Str.contains(hinted.message, "wants a bulb") and
        List.len(hinted_cells(hinted)) == 1 and Str.contains(again.message, "already paid") and
        List.len(hinted_cells(again)) == 1 and score(again) == score(hinted) and
        List.len(hinted_cells(fresh)) == 0 and restore(snapshot(again)) == again
}

# Lane VO: a legacy snapshot (bare "hint" history, pre-level hash) restores.
expect {
    hinted = update(init(0), 0, "hint")
    legacy = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(["hint"]) },
        { key: "hash", value: RocJson.String(hash(hinted).to_str()) },
    ]), "{}")
    hinted.history == ["hint"] and restore(legacy) == hinted
}

# Lane YL: grade, verbatim Buttons, hint cap/debt, skip debt, loud junk.
expect {
    won = play(0, solve_commands(init(0)))
    grade(won) == "S" and Str.contains(won.message, "grade S") and
        Str.contains(view(init(0)), "Buttons: [<] [^] [v] [>] [Bulb] [Mark] [Clear] [Hint] [Undo] [Next] [Reset]") and
        Str.contains(view(won), "Buttons: [Next] [Reset] [Undo]")
}
expect {
    # Hint costs a move; reset of same puzzle does not refund hint debt.
    hinted = update(init(0), 0, "hint")
    reset = update(hinted, 0, "reset")
    again = update(reset, 0, "hint")
    hinted.moves == 1 and List.len(hinted_cells(reset)) == 1 and
        Str.contains(again.message, "already paid") and again.moves == 0 and
        restore(snapshot(again)) == again
}
expect {
    # Three distinct hints max: fix each hinted cell, fourth is refused free.
    hint_step = |m| {
        h = update(m, 0, "hint")
        cell = hint_cell(m)
        if List.get(m.bulbs, cell) ?? Bool.False { update(h, 0, "bulb ${cell_name(cell)}") } else { update(h, 0, "clear ${cell_name(cell)}") }
    }
    three = hint_step(hint_step(hint_step(init(0))))
    fourth = update(three, 0, "hint")
    List.len(hinted_cells(three)) == 3 and Str.contains(fourth.message, "ERROR: hint limit") and
        fourth.moves == three.moves and fourth.marks == three.marks and
        restore(snapshot(fourth)) == fourth
}
expect {
    skipped = update(init(0), 0, "next")
    junk = update(init(0), 0, "hint b3")
    skipped.history == ["skip"] and skip_count(skipped) == 1 and
        Str.contains(skipped.message, "-100 score") and
        Str.contains(junk.message, "ERROR:") and junk.marks == init(0).marks and junk.moves == 0 and
        Str.contains(update(init(0), 0, "FLY").message, "ERROR:") and
        restore(snapshot(skipped)) == skipped
}
expect {
    # Legacy mid-game "new" (now canonical "skip") still restores.
    skipped = update(init(0), 0, "next")
    legacy = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(["new"]) },
        { key: "hash", value: RocJson.String(hash(skipped).to_str()) },
    ]), "{}")
    restore(legacy) == skipped and restore("{}") == init(0)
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
