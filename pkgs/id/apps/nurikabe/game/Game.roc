import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave
import primitives.Cohort

# Nurikabe: a seeded 7x7 island puzzle. The seed grows a hidden layout of
# islands that never touch orthogonally, keeps the sea between them one piece
# and breaks every 2x2 block of sea, then shows each island's size at its first
# cell. The player paints sea cells and wins when the sea is one connected
# piece with no 2x2 block, and every other region holds exactly one number and
# that many cells, whatever the hidden layout says.

Grow : { owner : List(U8), sizes : List(U64) }

Undo : { cell : U64, mark : U8 }

Command : [
    Reset,
    NewPuzzle,
    Mark(U64, U8),
    Cycle(U64),
    UndoLast,
    Hint,
    Check,
    Help,
    Invalid,
]

Model : {
    difficulty : Str,
    seed : U64,
    puzzle : U64,
    level : U64,
    bank : U64,
    owner : List(U8),
    clues : List(U8),
    marks : List(U8),
    undo : List(Undo),
    moves : U64,
    hints : U64,
    strikes : U64,
    debt : U64,
    attempt : U64,
    losses : U64,
    won : Bool,
    lost : Bool,
    message : Str,
    history : List(Str),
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

sea_owner : U8
sea_owner = 255

max_island : U64
max_island = 8

help_line : Str
help_line = "sea B3, dot B3 or clear B3 marks a cell, B3 alone cycles it; check, undo, hint, next, reset, help"

intro : Str
intro = "Paint the sea: each island holds one number and that many cells, the sea is one piece, and no 2x2 block is all sea."

## Budgets tighten as the level rises, so Next after a solve is a real
## escalation even though the grid stays 7x7. A loss or a forfeit eases
## the level back down instead of raising it.
strike_budget : U64 -> U64
strike_budget = |level| if level >= 3 { 3 } else { 6 - level }

hint_cap : U64 -> U64
hint_cap = |level| if level >= 3 { 1 } else { 4 - level }

move_budget : U64 -> U64
move_budget = |level| if level >= 10 { 38 } else { 85 - 5 * level }

max_level : U64
max_level = 12

max_attempt : U64
max_attempt = 999

max_debt : U64
max_debt = 999999

max_bank : U64
max_bank = 9999999

## Every price is debt: it is deducted from the live score, survives
## reset, forfeit and restore, and is only paid off out of a banked
## solve. Probing with strikes or hints and then resetting therefore
## cannot launder a clean, full-price replay.
hint_cost : U64
hint_cost = 30

strike_cost : U64
strike_cost = 15

undo_cost : U64
undo_cost = 5

reset_cost : U64
reset_cost = 25

forfeit_cost : U64
forfeit_cost = 50

loss_cost : U64
loss_cost = 50

add_debt : U64, U64 -> U64
add_debt = |debt, amount| if debt + amount > max_debt { max_debt } else { debt + amount }

bump : U64 -> U64
bump = |n| if n >= max_debt { max_debt } else { n + 1 }

level_up : U64 -> U64
level_up = |level| if level >= max_level { max_level } else { level + 1 }

level_down : U64 -> U64
level_down = |level| if level > 1 { level - 1 } else { 1 }

all_cells : List(U64)
all_cells = List.map_with_index(List.repeat(0, cell_count), |_zero, i| i)

# --- the puzzle ------------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed, 1, 0, 0, 0, 0)

## Attempt 0 is the legacy board for the puzzle seed. A reset deals the
## next attempt: the same puzzle seed salted by the attempt number, so
## cells learned from strikes or hints on one attempt do not transfer.
puzzle_model : U64, U64, U64, U64, U64, U64, U64 -> Model
puzzle_model = |seed, puzzle, level, bank, debt, attempt, losses| {
    salted = if attempt == 0 { puzzle } else { U64.bitwise_xor(puzzle, Rng.step(attempt * 2654435761 + 97)) }
    made = generate(salted)
    {
        difficulty: "normal",
        seed: seed,
        puzzle: puzzle,
        level: level,
        bank: bank,
        owner: made.owner,
        clues: made.clues,
        marks: List.repeat(0, cell_count),
        undo: [],
        moves: 0,
        hints: 0,
        strikes: 0,
        debt: debt,
        attempt: attempt,
        losses: losses,
        won: Bool.False,
        lost: Bool.False,
        message: intro,
        history: [],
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

## Every cell reachable from start through cells that pass ok, in index order.
component : U64, (U64 -> Bool) -> List(U64)
component = |start, ok| {
    seen = flood([start], RocList.replace_at(List.repeat(Bool.False, cell_count), start, Bool.True), ok)
    List.keep_if(all_cells, |c| List.get(seen, c) ?? Bool.False)
}

flood : List(U64), List(Bool), (U64 -> Bool) -> List(Bool)
flood = |frontier, seen, ok| {
    if list_empty(frontier) {
        seen
    } else {
        out = List.fold(frontier, { seen: seen, next: [] }, |acc, c|
            List.fold(neighbours(c), acc, |a, n| {
                fresh = ok(n) and !(List.get(a.seen, n) ?? Bool.True)
                if fresh { { seen: RocList.replace_at(a.seen, n, Bool.True), next: List.append(a.next, n) } } else { a }
            }))
        flood(out.next, out.seen, ok)
    }
}

## The top-left cells of the 2x2 blocks that contain a cell.
blocks_of : U64 -> List(U64)
blocks_of = |c| {
    x = c % side
    y = c / side
    here = if x + 1 < side and y + 1 < side { [c] } else { [] }
    left = if x > 0 and y + 1 < side { [c - 1] } else { [] }
    above = if x + 1 < side and y > 0 { [c - side] } else { [] }
    corner = if x > 0 and y > 0 { [c - side - 1] } else { [] }
    List.concat(List.concat(here, left), List.concat(above, corner))
}

block_all : U64, (U64 -> Bool) -> Bool
block_all = |b, ok| ok(b) and ok(b + 1) and ok(b + side) and ok(b + side + 1)

owner_of : List(U8), U64 -> U8
owner_of = |owner, c| List.get(owner, c) ?? 0

## Cells of the growing layout that sit in a 2x2 block of sea.
pool_cells : List(U8) -> List(U64)
pool_cells = |owner| {
    sea = |k| owner_of(owner, k) == sea_owner
    List.keep_if(all_cells, |c| List.any(blocks_of(c), |b| block_all(b, sea)))
}

sea_connected : List(U8) -> Bool
sea_connected = |owner| {
    sea = List.keep_if(all_cells, |c| owner_of(owner, c) == sea_owner)
    match List.first(sea) {
        Ok(start) => List.len(component(start, |k| owner_of(owner, k) == sea_owner)) == List.len(sea)
        Err(_) => Bool.False
    }
}

## The distinct islands next to a cell, in neighbour order.
adjacent_islands : List(U8), U64 -> List(U8)
adjacent_islands = |owner, c| List.fold(neighbours(c), [], |found, n| {
    o = owner_of(owner, n)
    if o != sea_owner and !List.contains(found, o) { List.append(found, o) } else { found }
})

## Turns a sea cell into land: a new island when it touches none, part of the
## one island it touches otherwise, never when it would join two islands, grow
## one past the largest size or cut the sea in two.
try_land : Grow, U64 -> { ok : Bool, grow : Grow }
try_land = |state, c| {
    adj = adjacent_islands(state.owner, c)
    joined = List.first(adj) ?? sea_owner
    joined_size = List.get(state.sizes, joined.to_u64()) ?? 0
    blocked = owner_of(state.owner, c) != sea_owner or List.len(adj) >= 2 or (List.len(adj) == 1 and joined_size >= max_island)
    if blocked {
        { ok: Bool.False, grow: state }
    } else {
        id = if List.len(adj) == 1 { joined } else { List.len(state.sizes).to_u8_wrap() }
        owner = RocList.replace_at(state.owner, c, id)
        if sea_connected(owner) {
            sizes = if List.len(adj) == 1 { RocList.replace_at(state.sizes, joined.to_u64(), joined_size + 1) } else { List.append(state.sizes, 1) }
            { ok: Bool.True, grow: { owner: owner, sizes: sizes } }
        } else {
            { ok: Bool.False, grow: state }
        }
    }
}

fresh_grow : Grow
fresh_grow = { owner: List.repeat(sea_owner, cell_count), sizes: [] }

generate : U64 -> { owner : List(U8), clues : List(U8) }
generate = |puzzle| generate_depth(puzzle, 0)

generate_depth : U64, U64 -> { owner : List(U8), clues : List(U8) }
generate_depth = |puzzle, depth| {
    outcome = attempts(U64.bitwise_xor(puzzle, 11400714819323198485), 0)
    if outcome.done or depth >= 3 {
        finish(outcome.grow)
    } else {
        generate_depth(Rng.step(puzzle), depth + 1)
    }
}

## Up to sixteen tries, each seeding islands and then breaking the pools.
attempts : U64, U64 -> { done : Bool, grow : Grow, r : U64 }
attempts = |r, k| {
    seeded = seed_islands(r)
    broken = break_pools(seeded.grow, seeded.r, 0)
    if broken.done or k + 1 >= 16 { broken } else { attempts(broken.r, k + 1) }
}

## Six tries at a new island, each grown toward two to five cells.
seed_islands : U64 -> { grow : Grow, r : U64 }
seed_islands = |start_r| List.fold(List.repeat(0, 6), { grow: fresh_grow, r: start_r }, |acc, _k| {
    r1 = Rng.step(acc.r)
    start = r1 % cell_count
    if owner_of(acc.grow.owner, start) != sea_owner or !list_empty(adjacent_islands(acc.grow.owner, start)) {
        { grow: acc.grow, r: r1 }
    } else {
        placed = try_land(acc.grow, start)
        if !placed.ok {
            { grow: acc.grow, r: r1 }
        } else {
            id = (List.len(placed.grow.sizes) - 1).to_u8_wrap()
            r2 = Rng.step(r1)
            target = 2 + r2 % 4
            List.fold(List.repeat(0, 12), { grow: placed.grow, r: r2 }, |g, _step| {
                size = List.get(g.grow.sizes, id.to_u64()) ?? 0
                candidates = List.fold(all_cells, [], |found, c|
                    if owner_of(g.grow.owner, c) == id {
                        List.fold(neighbours(c), found, |f, n| if owner_of(g.grow.owner, n) == sea_owner and !List.contains(f, n) { List.append(f, n) } else { f })
                    } else {
                        found
                    })
                if size >= target or list_empty(candidates) {
                    g
                } else {
                    r3 = Rng.step(g.r)
                    pick = List.get(candidates, r3 % List.len(candidates)) ?? 0
                    tried = try_land(g.grow, pick)
                    { grow: tried.grow, r: r3 }
                }
            })
        }
    }
})

## Lands one pool cell at a time, preferring cells that extend a small island,
## until no 2x2 block of sea is left or 200 picks have been made.
break_pools : Grow, U64, U64 -> { done : Bool, grow : Grow, r : U64 }
break_pools = |state, r, tries| {
    pooled = pool_cells(state.owner)
    if list_empty(pooled) {
        { done: Bool.True, grow: state, r: r }
    } else if tries >= 200 {
        { done: Bool.False, grow: state, r: r }
    } else {
        extend = List.keep_if(pooled, |c| {
            adj = adjacent_islands(state.owner, c)
            small = (List.get(state.sizes, (List.first(adj) ?? 0).to_u64()) ?? 0) < 4
            List.len(adj) == 1 and small
        })
        choices = if list_empty(extend) { pooled } else { extend }
        r1 = Rng.step(r)
        pick = List.get(choices, r1 % List.len(choices)) ?? 0
        tried = try_land(state, pick)
        break_pools(tried.grow, r1, tries + 1)
    }
}

## Each island's size goes on its lowest-numbered cell.
finish : Grow -> { owner : List(U8), clues : List(U8) }
finish = |state| {
    clues = List.map_with_index(state.owner, |o, c| {
        first = List.fold(all_cells, no_cell, |found, k| if found == no_cell and owner_of(state.owner, k) == o { k } else { found })
        if o != sea_owner and first == c { (List.get(state.sizes, o.to_u64()) ?? 0).to_u8_wrap() } else { 0 }
    })
    { owner: state.owner, clues: clues }
}

# --- the player's grid -------------------------------------------------------------

mark_at : Model, U64 -> U8
mark_at = |model, c| List.get(model.marks, c) ?? 0

clue_at : Model, U64 -> U8
clue_at = |model, c| List.get(model.clues, c) ?? 0

is_sea : Model, U64 -> Bool
is_sea = |model, c| mark_at(model, c) == 1

sea_count : Model -> U64
sea_count = |model| List.count_if(model.marks, |m| m == 1)

sea_parts : Model -> U64
sea_parts = |model| {
    out = List.fold(all_cells, { seen: [], parts: 0 }, |acc, c|
        if is_sea(model, c) and !List.contains(acc.seen, c) {
            { seen: List.concat(acc.seen, component(c, |k| is_sea(model, k))), parts: acc.parts + 1 }
        } else {
            acc
        })
    out.parts
}

pools : Model -> U64
pools = |model| List.count_if(all_cells, |b| b % side + 1 < side and b / side + 1 < side and block_all(b, |k| is_sea(model, k)))

clue_cells : Model -> List(U64)
clue_cells = |model| List.keep_if(all_cells, |c| clue_at(model, c) > 0)

## The cells joined to a numbered cell through numbers and island marks.
island_size : Model, U64 -> U64
island_size = |model, c| List.len(component(c, |k| clue_at(model, k) > 0 or mark_at(model, k) == 2))

solved : Model -> Bool
solved = |model| {
    if sea_count(model) == 0 or sea_parts(model) != 1 or pools(model) != 0 {
        Bool.False
    } else {
        checked = List.fold(all_cells, { seen: [], ok: Bool.True }, |acc, c|
            if !acc.ok or is_sea(model, c) or List.contains(acc.seen, c) {
                acc
            } else {
                region = component(c, |k| !is_sea(model, k))
                numbered = List.keep_if(region, |k| clue_at(model, k) > 0)
                size_ok = (List.first(numbered) ?? no_cell) != no_cell and clue_at(model, List.first(numbered) ?? 0).to_u64() == List.len(region)
                { seen: List.concat(acc.seen, region), ok: List.len(numbered) == 1 and size_ok }
            })
        checked.ok
    }
}

## Live arcade score: correct sea and completed islands pay, wrong
## sea, pools and split sea cost. Derived, so replay needs no field.
islands_complete : Model -> U64
islands_complete = |model| List.count_if(clue_cells(model), |c| List.len(component(c, |k| !is_sea(model, k))) == clue_at(model, c).to_u64())

overfilled : Model -> Bool
overfilled = |model| List.any(clue_cells(model), |c| island_size(model, c) > clue_at(model, c).to_u64())

## Gross is what this puzzle earned before debt; the live score is gross
## minus outstanding debt (hint, strike, undo, reset and forfeit prices
## all land in debt, so nothing is charged twice).
gross_score : Model -> U64
gross_score = |model| {
    correct = List.count_if(all_cells, |c| is_sea(model, c) and owner_of(model.owner, c) == sea_owner)
    wrong = sea_count(model) - correct
    earned = correct * 10 + islands_complete(model) * 50 + (if model.won { 200 } else { 0 })
    owed = wrong * 15 + pools(model) * 20 + (if sea_parts(model) > 1 { (sea_parts(model) - 1) * 10 } else { 0 })
    if earned > owed { earned - owed } else { 0 }
}

score : Model -> U64
score = |model| {
    gross = gross_score(model)
    if gross > model.debt { gross - model.debt } else { 0 }
}

## Letter grade for a finished puzzle: moves, hints and strikes all count.
grade : Model -> Str
grade = |model| {
    points = model.moves + model.hints * 5 + model.strikes * 5
    if model.lost { "F" }
    else if !model.won { "-" }
    else if points <= 32 { "S" }
    else if points <= 42 { "A" }
    else if points <= 55 { "B" }
    else if points <= 70 { "C" }
    else { "D" }
}

# --- commands --------------------------------------------------------------------

## Only commands that change the puzzle are taped into history (the snapshot
## tape). Notices -- invalid input, help, check, refusals -- change only the
## message, consume no move, and are never taped, so replay stays exact.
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
id_raw_update = |model, _player, raw| {
    result = apply(model, parse_command(model, raw))
    if result.tape == "" {
        result.model
    } else {
        { ..result.model, history: List.concat(model.history, [result.tape]) }
    }
}

notice : Model, Str -> { model : Model, tape : Str }
notice = |model, text| { model: { ..model, message: text }, tape: "" }

## The first true sea cell not yet painted sea, or no_cell. The Buttons
## row only offers hint while this exists and the cap allows it.
hint_target : Model -> U64
hint_target = |model| List.fold(all_cells, no_cell, |found, c| {
    if found == no_cell and owner_of(model.owner, c) == sea_owner and mark_at(model, c) != 1 { c } else { found }
})

apply : Model, Command -> { model : Model, tape : Str }
apply = |model, command| match command {
    Reset =>
        if !model.won and !model.lost and model.moves == 0 {
            notice(model, "ERROR: nothing to reset yet - this attempt is untouched. Play a mark, or next to forfeit.")
        } else if model.attempt >= max_attempt {
            notice(model, "ERROR: attempt cap reached for this puzzle. Next moves on.")
        } else {
            forfeited = !model.won and !model.lost
            debt = add_debt(model.debt, reset_cost)
            fresh = puzzle_model(model.seed, model.puzzle, model.level, model.bank, debt, model.attempt + 1, if forfeited { bump(model.losses) } else { model.losses })
            text = "Reset: attempt ${(model.attempt + 2).to_str()} on a variant board at level ${model.level.to_str()}, bank ${model.bank.to_str()} kept, debt ${debt.to_str()} (+${reset_cost.to_str()})${if model.won { " - unbanked score given up" } else if forfeited { " - abandoned attempt recorded as a loss" } else { "" }}."
            { model: { ..fresh, history: model.history, message: text }, tape: "reset" }
        }
    NewPuzzle => {
        gross = if model.won { gross_score(model) } else { 0 }
        paid = if model.debt < gross { model.debt } else { gross }
        banked = gross - paid
        bank = if model.bank + banked > max_bank { max_bank } else { model.bank + banked }
        level = if model.won { level_up(model.level) } else { level_down(model.level) }
        debt = if model.won { model.debt - paid } else if model.lost { model.debt } else { add_debt(model.debt, forfeit_cost) }
        losses = if model.won or model.lost { model.losses } else { bump(model.losses) }
        fresh = puzzle_model(model.seed, Rng.step(model.puzzle), level, bank, debt, 0, losses)
        text = if model.won {
            "Banked ${banked.to_str()}${if paid > 0 { " after paying ${paid.to_str()} debt" } else { "" }}. Level ${level.to_str()}: strikes ${strike_budget(level).to_str()}, hints ${hint_cap(level).to_str()}, moves ${move_budget(level).to_str()}."
        } else if model.lost {
            "Lost puzzle left behind, no score banked, debt ${debt.to_str()} stands. Level ${level.to_str()} (eased): strikes ${strike_budget(level).to_str()}, hints ${hint_cap(level).to_str()}, moves ${move_budget(level).to_str()}."
        } else {
            "Forfeit recorded as a loss, no score banked, debt ${debt.to_str()} (+${forfeit_cost.to_str()}). Level ${level.to_str()} (eased): strikes ${strike_budget(level).to_str()}, hints ${hint_cap(level).to_str()}, moves ${move_budget(level).to_str()}."
        }
        { model: { ..fresh, history: model.history, message: text }, tape: "new" }
    }
    Mark(cell, mark) => {
        next = set_mark(model, cell, mark)
        if next.marks == model.marks { { model: next, tape: "" } } else { { model: next, tape: canonical(next, command) } }
    }
    Cycle(cell) => {
        next = set_mark(model, cell, (mark_at(model, cell) + 1) % 3)
        if next.marks == model.marks { { model: next, tape: "" } } else { { model: next, tape: canonical(next, command) } }
    }
    Hint =>
        if model.won {
            notice(model, "ERROR: Already solved. Next banks the score, Reset deals a variant board.")
        } else if model.lost {
            notice(model, "ERROR: Puzzle lost. Reset deals a variant board, Next moves on eased.")
        } else if model.hints >= hint_cap(model.level) {
            notice(model, "ERROR: No hints left at level ${model.level.to_str()} (cap ${hint_cap(model.level).to_str()}). Check, Undo or Reset.")
        } else {
            target = hint_target(model)
            if target == no_cell {
                notice(model, "ERROR: every true sea cell is already painted; Check for pools or wrong sea.")
            } else {
                painted = set_mark(model, target, 1)
                marked = { ..painted, hints: model.hints + 1, debt: add_debt(painted.debt, hint_cost) }
                text = if marked.won {
                    "Solved in ${marked.moves.to_str()} moves. Grade ${grade(marked)} - Next banks ${score(marked).to_str()}."
                } else if marked.lost {
                    marked.message
                } else {
                    "Hint ${(model.hints + 1).to_str()}/${hint_cap(model.level).to_str()} (debt +${hint_cost.to_str()}): ${cell_name(target)} is sea."
                }
                { model: { ..marked, message: text }, tape: "hint" }
            }
        }
    UndoLast =>
        if model.won {
            notice(model, "ERROR: Already solved. Next banks the score, Reset deals a variant board.")
        } else if model.lost {
            notice(model, "ERROR: Puzzle lost. Reset deals a variant board, Next moves on eased.")
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    marks = RocList.replace_at(model.marks, entry.cell, entry.mark)
                    { model: { ..model, marks: marks, undo: List.drop_last(model.undo, 1), debt: add_debt(model.debt, undo_cost), message: "Undid the change to ${cell_name(entry.cell)} (debt +${undo_cost.to_str()})." }, tape: "undo" }
                }
                Err(_) => notice(model, "ERROR: Nothing to undo.")
            }
        }
    Check => notice(model, check_text(model))
    Help => notice(model, help_line)
    Invalid => notice(model, "ERROR: Not understood. Try help, or sea B3, dot B3, clear B3, B3 alone.")
}

check_text : Model -> Str
check_text = |model| {
    overfull = List.count_if(clue_cells(model), |c| island_size(model, c) > clue_at(model, c).to_u64())
    if model.won {
        "Check: solved, grade ${grade(model)}. Next banks ${score(model).to_str()}."
    } else if model.lost {
        "Check: lost, grade F. Reset deals a variant board, Next moves on eased."
    } else {
        "Check: sea parts ${sea_parts(model).to_str()}, pools ${pools(model).to_str()}, overfull islands ${overfull.to_str()}, islands complete ${islands_complete(model).to_str()}/${List.len(clue_cells(model)).to_str()}, sea cells ${sea_count(model).to_str()}."
    }
}

## Marks a cell as unknown (0), sea (1) or island (2). Refusals (finished
## puzzle, numbered cell, same mark) are loud ERROR notices that change
## nothing but the message. A wrong sea/island mark is a strike and adds
## debt; reaching the strike budget, or passing the move budget without
## solving, loses the puzzle, records the loss and adds loss debt. Undo
## and reset refund neither strikes nor debt, so probing is never free.
set_mark : Model, U64, U8 -> Model
set_mark = |model, cell, mark| {
    old = mark_at(model, cell)
    if model.won {
        { ..model, message: "ERROR: Already solved. Next banks the score, Reset deals a variant board." }
    } else if model.lost {
        { ..model, message: "ERROR: Puzzle lost. Reset deals a variant board, Next moves on eased." }
    } else if clue_at(model, cell) > 0 {
        { ..model, message: "ERROR: ${cell_name(cell)} is numbered and cannot be marked." }
    } else if old == mark {
        { ..model, message: "ERROR: ${cell_name(cell)} is already ${if mark == 1 { "sea" } else if mark == 2 { "marked as island" } else { "clear" }}." }
    } else {
        wrong = (mark == 1 and owner_of(model.owner, cell) != sea_owner) or (mark == 2 and owner_of(model.owner, cell) == sea_owner)
        strikes = model.strikes + (if wrong { 1 } else { 0 })
        debt = if wrong { add_debt(model.debt, strike_cost) } else { model.debt }
        marked = { ..model, marks: RocList.replace_at(model.marks, cell, mark), undo: List.concat(model.undo, [{ cell: cell, mark: old }]), moves: model.moves + 1, strikes: strikes, debt: debt }
        if solved(marked) {
            done = { ..marked, won: Bool.True }
            { ..done, message: "Solved in ${done.moves.to_str()} moves. Grade ${grade(done)} - Next banks ${score(done).to_str()}." }
        } else if strikes >= strike_budget(model.level) {
            { ..marked, lost: Bool.True, losses: bump(model.losses), debt: add_debt(debt, loss_cost), message: "Strike ${strikes.to_str()}/${strike_budget(model.level).to_str()}: puzzle lost, grade F, loss recorded (debt +${loss_cost.to_str()}). Reset deals a variant board, Next moves on eased." }
        } else if marked.moves > move_budget(model.level) {
            { ..marked, lost: Bool.True, losses: bump(model.losses), debt: add_debt(debt, loss_cost), message: "Out of moves (${move_budget(model.level).to_str()}): puzzle lost, grade F, loss recorded (debt +${loss_cost.to_str()}). Reset deals a variant board, Next moves on eased." }
        } else if wrong {
            { ..marked, message: "Strike ${strikes.to_str()}/${strike_budget(model.level).to_str()}: ${cell_name(cell)} is ${if mark == 1 { "not sea" } else { "sea, not island" }}." }
        } else if pools(marked) > 0 {
            { ..marked, message: "Pool! A 2x2 block of sea at ${cell_name(cell)}." }
        } else if overfilled(marked) {
            { ..marked, message: "An island is overfull after ${cell_name(cell)}." }
        } else if mark == 1 {
            { ..marked, message: "${cell_name(cell)} is sea." }
        } else if mark == 2 {
            { ..marked, message: "${cell_name(cell)} is marked as island." }
        } else {
            { ..marked, message: "Cleared ${cell_name(cell)}." }
        }
    }
}

mark_word : U8 -> Str
mark_word = |mark| if mark == 1 { "sea" } else if mark == 2 { "dot" } else { "clear" }

## The tape form of a command. Aliases, case and brackets are canonicalised
## here, before anything reaches history or a snapshot. Legacy tapes used
## "sea <cell>" for a hint; that still replays as an ordinary sea mark.
canonical : Model, Command -> Str
canonical = |next, command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    Mark(cell, _mark) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    Cycle(cell) => "${mark_word(mark_at(next, cell))} ${cell_name(cell)}"
    UndoLast => "undo"
    Hint => "hint"
    Check => ""
    Help => ""
    Invalid => ""
}

cell_name : U64 -> Str
cell_name = |cell| {
    letter = bytes_to_str([(cell / side + 65).to_u8_wrap()], "?")
    "${letter}${(cell % side + 1).to_str()}"
}

## A cell name such as b3 (or 3b): row letter a-g and column 1-7.
parse_cell : Str -> U64
parse_cell = |word| {
    bytes = Str.to_utf8(word)
    first = List.get(bytes, 0) ?? 0
    second = List.get(bytes, 1) ?? 0
    if List.len(bytes) == 2 and first >= 97 and first <= 103 and second >= 49 and second <= 55 {
        (first - 97).to_u64() * side + (second - 49).to_u64()
    } else if List.len(bytes) == 2 and first >= 49 and first <= 55 and second >= 97 and second <= 103 {
        (second - 97).to_u64() * side + (first - 49).to_u64()
    } else {
        no_cell
    }
}

## clear, sea or dot (with word aliases) as 0, 1 or 2, and 3 otherwise.
mark_code : Str -> U8
mark_code = |word|
    if List.contains(["clear", "erase", "blank", "remove"], word) { 0 }
    else if List.contains(["sea", "water", "flood"], word) { 1 }
    else if List.contains(["dot", "island", "land"], word) { 2 }
    else { 3 }

## A bracketed button label such as [hint] unwraps to the bare word.
unbracket : Str -> Str
unbracket = |word|
    if Str.starts_with(word, "[") and Str.ends_with(word, "]") and Str.count_utf8_bytes(word) > 2 {
        Str.drop_suffix(Str.drop_prefix(word, "["), "]")
    } else {
        word
    }

## Case-insensitive, bracketed labels and word aliases all parse; anything
## else, including extra words, is Invalid and gets a visible notice.
parse_command : Model, Str -> Command
parse_command = |model, raw| {
    if Str.count_utf8_bytes(raw) > 200 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        args = List.map(List.keep_if(Str.split_on(text, " "), |part| part != ""), unbracket)
        count = List.len(args)
        first = List.get(args, 0) ?? ""
        second = List.get(args, 1) ?? ""
        if Str.starts_with(text, "{") {
            event(model, raw)
        } else if count == 1 and List.contains(["reset", "restart", "retry"], first) {
            Reset
        } else if count == 1 and List.contains(["new", "next", "skip"], first) {
            NewPuzzle
        } else if count == 1 and List.contains(["undo", "back"], first) {
            UndoLast
        } else if count == 1 and List.contains(["hint", "h"], first) {
            Hint
        } else if count == 1 and List.contains(["check", "verify", "status"], first) {
            Check
        } else if count == 1 and List.contains(["help", "?", "commands"], first) {
            Help
        } else if count == 1 and parse_cell(first) != no_cell {
            Cycle(parse_cell(first))
        } else if count == 2 and mark_code(first) <= 2 and parse_cell(second) != no_cell {
            Mark(parse_cell(second), mark_code(first))
        } else {
            Invalid
        }
    }
}

## The declared button row lists verbatim commands, exactly as the text
## box or terminal can send them, and only ones that work right now: no
## hint at the cap or with no sea left to reveal, no undo with an empty
## undo stack, no reset on an untouched attempt.
button_labels : Model -> List(Str)
button_labels = |model|
    if model.won {
        ["next", "reset", "help"]
    } else if model.lost {
        ["reset", "next", "help"]
    } else {
        hint = if model.hints < hint_cap(model.level) and hint_target(model) != no_cell { ["hint"] } else { [] }
        undo = if list_empty(model.undo) { [] } else { ["undo"] }
        reset = if model.moves == 0 { [] } else { ["reset"] }
        List.concat(List.concat(hint, ["check"]), List.concat(undo, List.concat(["next"], List.concat(reset, ["help"]))))
    }

buttons_line : Model -> Str
buttons_line = |model| "Buttons: ${Str.join_with(button_labels(model), " ")}"

label_command : Str -> Command
label_command = |label|
    if label == "hint" { Hint }
    else if label == "check" { Check }
    else if label == "undo" { UndoLast }
    else if label == "next" { NewPuzzle }
    else if label == "reset" { Reset }
    else if label == "help" { Help }
    else { Invalid }

## A tap on the button row, by the column ranges the printed labels
## actually occupy ("Buttons: " is nine columns, labels are separated
## by one space).
button_command : Model, U64 -> Command
button_command = |model, x| {
    out = List.fold(button_labels(model), { pos: 9, command: Invalid }, |acc, label| {
        width = Str.count_utf8_bytes(label)
        hit = x >= acc.pos and x < acc.pos + width
        { pos: acc.pos + width + 1, command: if hit { label_command(label) } else { acc.command } }
    })
    out.command
}

## A primary click on a cell of the text view cycles its mark; a click on
## the Buttons row (view line 15) presses it. Row y=8 is grid row G and
## cycles cells like every other grid row.
event : Model, Str -> Command
event = |model, raw| match RocJson.decode(raw) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        valid = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        if valid and y == 15 {
            button_command(model, x)
        } else if valid and x >= 4 and y >= 1 and (x - 4) / 2 < side and y - 1 < side {
            Cycle((y - 1) * side + (x - 4) / 2)
        } else {
            Invalid
        }
    }
    Err(_) => Invalid
}

# --- views and records ---------------------------------------------------------------

cell_char : Model, U64 -> Str
cell_char = |model, c| {
    clue = clue_at(model, c)
    mark = mark_at(model, c)
    if clue > 0 { clue.to_str() } else if mark == 1 { "#" } else if mark == 2 { "*" } else { "." }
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

island_texts : Model -> List(Str)
island_texts = |model| List.map(clue_cells(model), |c| "${cell_name(c)} ${island_size(model, c).to_str()}/${clue_at(model, c).to_str()}${if island_size(model, c) > clue_at(model, c).to_u64() { "!" } else { "" }}")

goal_line : Model -> Str
goal_line = |model| "GOAL: paint the one-piece sea with no 2x2 pool; every island holds its number of cells. Solve within ${move_budget(model.level).to_str()} moves and ${strike_budget(model.level).to_str()} strikes to bank score and raise the level; next on an unsolved puzzle forfeits it as a recorded loss (debt +${forfeit_cost.to_str()}) and eases the level, reset deals a variant board (debt +${reset_cost.to_str()})."

## Always present (so the Buttons row never moves), escalating in wording
## when one strike or a few moves from losing.
danger_line : Model -> Str
danger_line = |model|
    if model.won {
        "DANGER: none - solved, GRADE: ${grade(model)} - next banks ${score(model).to_str()} and raises the level."
    } else if model.lost {
        "DANGER: puzzle lost, GRADE: F - reset deals a variant board, next moves on eased."
    } else if model.strikes + 1 >= strike_budget(model.level) {
        "DANGER: one more strike loses this puzzle (strikes ${model.strikes.to_str()}/${strike_budget(model.level).to_str()})."
    } else if model.moves + 10 >= move_budget(model.level) {
        "DANGER: ${(move_budget(model.level) - model.moves).to_str()} moves left (moves ${model.moves.to_str()}/${move_budget(model.level).to_str()})."
    } else {
        "DANGER: strikes ${model.strikes.to_str()}/${strike_budget(model.level).to_str()} - moves ${model.moves.to_str()}/${move_budget(model.level).to_str()} - hints ${model.hints.to_str()}/${hint_cap(model.level).to_str()} - debt ${model.debt.to_str()} is deducted from the score."
    }

view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else if model.lost { "lost" } else { "solving" }
    title = "NURIKABE 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  level ${model.level.to_str()}  ${state}"
    islands = "Islands: ${Str.join_with(island_texts(model), ", ")}"
    status = "SCORE: ${score(model).to_str()} · GRADE: ${grade(model)} · Sea ${sea_count(model).to_str()} · Sea parts ${sea_parts(model).to_str()} · Pools ${pools(model).to_str()} · Moves ${model.moves.to_str()}/${move_budget(model.level).to_str()} · Bank ${model.bank.to_str()} · Debt ${model.debt.to_str()} · Losses ${model.losses.to_str()} · Attempt ${(model.attempt + 1).to_str()} · Strikes ${model.strikes.to_str()}/${strike_budget(model.level).to_str()} · Hints ${model.hints.to_str()}/${hint_cap(model.level).to_str()} · Islands ${islands_complete(model).to_str()}/${List.len(clue_cells(model)).to_str()}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${islands}\n${status}\n${goal_line(model)}\n${danger_line(model)}\n${model.message}\n${help_line}\n${buttons_line(model)}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## A deterministic digest of the puzzle and the player's marks. This is the
## legacy formula, kept so snapshots written before levels existed verify.
legacy_hash : Model -> U64
legacy_hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.concat(model.marks, [won_flag])
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| Rng.step(U64.bitwise_xor(h, w.to_u64())))
}

## The current hash also binds the campaign state (level, bank, hints,
## lost, debt, attempt, losses), so a tape edited to swap a hint for a
## free sea mark, drop a reset, or claim a banked score no longer
## verifies. Every added term is zero in a clean, debt-free, first
## attempt, so clean snapshots stay byte-identical to the previous
## format. Strikes and moves are not mixed in: both are re-derived by
## replaying the tape, which restore already requires. All bound fields
## are capped (level, attempt, debt, losses, bank), so the products
## cannot overflow however long a forged tape is.
hash : Model -> U64
hash = |model| {
    campaign = (if model.level > 0 { model.level - 1 } else { 0 }) * 1000003 + model.bank * 1000033 + model.hints * 1000037 + (if model.lost { 1000081 } else { 0 }) + model.debt * 1000039 + model.attempt * 1000061 + model.losses * 1000063
    U64.bitwise_xor(legacy_hash(model), campaign)
}

## Public records hold the numbers and the player's marks, never the layout.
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
        { key: "app_id", value: RocJson.String("nurikabe") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "clues", value: RocJson.Array(List.map(clue_cells(model), |c| RocJson.String("${cell_name(c)} ${clue_at(model, c).to_str()}"))) },
        { key: "cells", value: RocJson.String(cells) },
        { key: "islands", value: RocJson.from_strings(island_texts(model)) },
        { key: "sea", value: RocJson.Number(sea_count(model).to_str()) },
        { key: "sea_parts", value: RocJson.Number(sea_parts(model).to_str()) },
        { key: "pools", value: RocJson.Number(pools(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "bank", value: RocJson.Number(model.bank.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "strikes", value: RocJson.Number(model.strikes.to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "attempt", value: RocJson.Number((model.attempt + 1).to_str()) },
        { key: "losses", value: RocJson.Number(model.losses.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "total_score", value: RocJson.Number((model.bank + score(model)).to_str()) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("nurikabe") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "score", value: RocJson.Number((model.bank + score(model)).to_str()) },
            { key: "summary", value: RocJson.String("${sea_count(model).to_str()} sea cells, ${model.moves.to_str()} moves, level ${model.level.to_str()}") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot_body : Model -> Str
snapshot_body = |model| HistorySave.write(model.seed, model.history, hash(model))

## Current snapshots verify against hash. If that fails, a legacy snapshot
## (written before levels, hints taped as plain sea marks, reset untaped)
## still restores by verifying against legacy_hash; its campaign state is
## whatever replaying its tape derives. Anything else falls back to init(0).
restore_body : Str -> Model
restore_body = |text| {
    if Str.count_utf8_bytes(text) > 1048576 {
        init(0)
    } else {
        rebuilt = HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)
        if rebuilt != init(0) or text == snapshot(init(0)) {
            rebuilt
        } else {
            HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, legacy_hash)
        }
    }
}

## The message line rides along in the snapshot, so a world host that restores
## the snapshot publishes the same records (#32066). Older snapshots without
## it restore as before, and a refused one still restores the fresh game.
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
id_raw_snapshot = |model| HistorySave.with_note(snapshot_body(model), "message", model.message)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    model = restore_body(text)
    message = RocJson.string_field_or(text, "message", model.message)
    kept = { ..model, message: message }
    # A refused snapshot restores the fresh game as it is, and an
    # over-long forged message never rides along.
    if Str.count_utf8_bytes(message) <= 240 and snapshot(kept) == text { kept } else { model }
}


# --- small helpers -------------------------------------------------------------------

list_empty = |items| List.len(items) == 0

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")


# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## Every sea cell of the hidden layout painted in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| List.map(List.keep_if(all_cells, |c| owner_of(model.owner, c) == sea_owner), |c| "sea ${cell_name(c)}")

layout_text : Model -> Str
layout_text = |model| Str.join_with(List.map(model.owner, |o| if o == sea_owner { "#" } else { "." }), "")

clue_texts : Model -> List(Str)
clue_texts = |model| List.map(clue_cells(model), |c| "${cell_name(c)} ${clue_at(model, c).to_str()}")

## Waste moves toggling a true sea cell, for grade-band checks.
toggle_commands : U64 -> List(Str)
toggle_commands = |n| if n == 0 { [] } else { List.concat(["sea a1", "clear a1"], toggle_commands(n - 1)) }

## Sea marks on hidden land (never numbered), for strike-loss checks.
wrong_sea_commands : Model, U64 -> List(Str)
wrong_sea_commands = |model, count| List.map(List.take_first(List.keep_if(all_cells, |c| owner_of(model.owner, c) != sea_owner and clue_at(model, c) == 0), count), |c| "sea ${cell_name(c)}")

## List.set reports an index out of range; every index here is in range.

expect clue_texts(init(0)) == ["A4 5", "B2 4", "C5 2", "D7 4", "E2 7"]
expect layout_text(init(0)) == "###....#..###.#..#.######.#.#...##.#...#..#.#####"
expect clue_texts(init(7)) == ["A1 3", "A5 5", "C2 4", "E4 4", "F2 4", "G7 1"]
expect layout_text(init(7)) == "...#.######..##..#..##..#######...##..#.###..###."

# Every seeded layout solves: painting its sea wins.
expect List.all(List.map_with_index(List.repeat(0, 12), |_zero, i| i * 7919), |seed| {
    m = init(seed)
    play(seed, solve_commands(m)).won
})

expect hash(init(0)) == 2704935493458550918

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 27 and m.message == "Solved in 27 moves. Grade S - Next banks 720." and grade(m) == "S" and hash(m) == 6186193437530171382 and List.len(m.history) == 27 and update(m, 0, "dot a1").history == m.history and update(m, 0, "dot a1").marks == m.marks and Str.contains(update(m, 0, "undo").message, "Already solved")
}

expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":6,\"y\":3}"
    m = play(0, ["b3", "b3", "sea a1", "dot a2", "undo", "clear a1", click])
    m.history == ["sea B3", "dot B3", "sea A1", "dot A2", "undo", "clear A1", "sea C2"] and m.message == "Strike 3/5: C2 is not sea." and m.strikes == 3 and m.debt == 50
}

expect {
    m = play(0, ["sea f6", "sea f7", "sea g6", "sea g7", "sea a1"])
    pools(m) == 1 and sea_parts(m) == 2 and sea_count(m) == 5 and m.strikes == 2 and m.debt == 30 and !m.won
}

expect {
    m = play(0, ["dot a5", "dot a6"])
    island_texts(m) == ["A4 3/5", "B2 1/4", "C5 1/2", "D7 1/4", "E2 1/7"] and m.message == "A6 is marked as island."
}

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and m.level == 1 and m.bank == 0 and m.debt == 50 and m.losses == 1 and clue_texts(m) == ["A2 6", "A4 4", "C7 4", "E1 4", "E4 5"] and layout_text(m) == "#.#....#.######....#.######...#..#...##.#.###..##" and m.history == ["new"] and Str.contains(update(m, 0, "reset").message, "ERROR:") and update(m, 0, "reset").history == m.history and update(m, 0, "reset").marks == List.repeat(0, cell_count)
}

expect {
    rows = grid_lines(play(0, ["sea b3"]))
    rows == ["    1 2 3 4 5 6 7", "A   . . . 5 . . .", "B   . 4 # . . . .", "C   . . . . 2 . .", "D   . . . . . . 4", "E   . 7 . . . . .", "F   . . . . . . .", "G   . . . . . . ."]
}

# Snapshots replay to the same grid and refuse tampering.
expect {
    m = play(3, ["sea a1", "b2", "b2", "undo", "new", "d4", "dot e5"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    m.history == ["sea B2", "dot B2", "undo", "new", "sea D4", "dot E5"] and m.level == 1 and m.losses == 1 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0)
}

# Rejected commands change nothing but the message: a visible notice,
# no move spent, nothing taped.
expect {
    m = init(0)
    List.all(["", "h1", "a8", "a4", "sea a4", "clear a1", "sea", "paint a1", "sea a1 b1", "undo", "fly", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":1}"], |bad| {
        u = update(m, 0, bad)
        u.marks == m.marks and u.moves == m.moves and u.history == m.history and u.debt == m.debt and u.attempt == m.attempt and u.losses == m.losses and Str.starts_with(u.message, "ERROR:")
    })
}

expect {
    m = update(init(0), 0, "hint")
    m.history == ["hint"] and m.hints == 1 and m.debt == 30 and score(m) == 0 and Str.contains(m.message, "Hint 1/3 (debt +30): A1 is sea.") and restore(snapshot(m)) == m
}
expect {
    click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":10,\"y\":15}"
    grid_click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":10,\"y\":7}"
    update(init(0), 0, click).history == ["hint"] and update(init(0), 0, grid_click).history == ["sea G4"] and Str.contains(view(init(0)), "Buttons: hint check next help") and Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:") and Str.contains(view(init(0)), "SCORE:") and Str.contains(view(init(0)), "GRADE:")
}
expect {
    m = play(0, solve_commands(init(0)))
    m.won and score(m) > 200 and islands_complete(m) == List.len(clue_cells(m))
}

# Every declared button works typed (bracketed, any case), aliases and
# reversed cells canonicalise before the tape, help/check are not taped.
expect {
    m = play(0, ["[Help]", "[Check]", "SEA A1", "[Undo]", "water a1", "island a5", "3b"])
    m.history == ["sea A1", "undo", "sea A1", "dot A5", "sea B3"] and m.moves == 4 and m.debt == 20 and Str.contains(update(init(0), 0, "[Check]").message, "Check:") and Str.contains(update(init(0), 0, "[Help]").message, "sea B3") and update(init(0), 0, "[Next]").losses == 1 and Str.starts_with(update(init(0), 0, "[Reset]").message, "ERROR:") and update(init(0), 0, "[Hint]").hints == 1
}

# Winning to completion: grade shown, Next banks the score and escalates.
expect {
    m = play(0, solve_commands(init(0)))
    n = update(m, 0, "[Next]")
    Str.contains(view(m), "Buttons: next reset help") and Str.contains(view(m), "GRADE: S") and n.level == 2 and n.bank == 720 and n.debt == 0 and n.attempt == 0 and n.puzzle != m.puzzle and strike_budget(n.level) == 4 and hint_cap(n.level) == 2 and move_budget(n.level) == 75 and restore(snapshot(n)) == n
}

# Losing to completion: five wrong seas at level 1, then only Reset/Next.
expect {
    m = play(0, ["sea a5", "sea a6", "sea a7", "sea b3", "sea b7"])
    r = update(m, 0, "[Reset]")
    m.lost and m.strikes == 5 and m.debt == 125 and m.losses == 1 and grade(m) == "F" and Str.contains(view(m), "DANGER: puzzle lost") and Str.contains(view(m), "Buttons: reset next help") and update(m, 0, "sea a1").marks == m.marks and Str.contains(update(m, 0, "sea a1").message, "Puzzle lost") and r.puzzle == m.puzzle and r.level == 1 and r.bank == 0 and r.strikes == 0 and r.debt == 150 and r.losses == 1 and r.attempt == 1 and clue_texts(r) == ["B1 6", "B6 5", "D4 4", "F1 4", "G5 1"] and !r.lost and r.marks == List.repeat(0, cell_count) and restore(snapshot(r)) == r
}

# DANGER before the last strike; hints are capped, not spam-solve.
expect {
    danger = play(0, ["sea a5", "sea a6", "sea a7", "sea b3"])
    hinted = play(0, ["hint", "hint", "hint", "hint"])
    Str.contains(view(danger), "DANGER: one more strike") and hinted.hints == 3 and hinted.debt == 90 and List.len(hinted.history) == 3 and hinted.moves == 3 and Str.contains(hinted.message, "No hints left") and button_labels(hinted) == ["check", "undo", "next", "reset", "help"]
}

# Unknown and extra-word input is refused with a notice, spending nothing.
expect {
    m = play(0, ["sea a1"])
    List.all(["sea a2 please", "[Fly]", "next please", "hint hint"], |bad| {
        u = update(m, 0, bad)
        u.history == m.history and u.moves == m.moves and u.marks == m.marks and u.debt == m.debt and Str.starts_with(u.message, "ERROR:") and Str.contains(u.message, "Not understood")
    })
}

# A legacy snapshot (old hash, pre-level tape) still restores.
expect {
    legacy_history = ["sea B2", "dot B2", "undo", "new", "sea D4", "dot E5"]
    legacy = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(legacy_history) },
        { key: "hash", value: RocJson.String("2933067739660022559") },
    ]), "{}")
    restore(legacy) == play(3, legacy_history) and restore(legacy).level == 1 and restore(legacy).losses == 1
}

# Reset deals a variant board, preserving level, bank and debt.
expect {
    n = update(play(0, solve_commands(init(0))), 0, "next")
    played = update(n, 0, "hint")
    r = update(played, 0, "reset")
    r.puzzle == n.puzzle and r.level == 2 and r.bank == 720 and r.hints == 0 and r.debt == 55 and r.losses == 1 and r.attempt == 1 and layout_text(r) != layout_text(n) and r.marks == List.repeat(0, cell_count) and restore(snapshot(r)) == r
}

# Check and Help report without spending a move or entering the tape.
expect {
    m = play(0, ["check", "help"])
    m.history == [] and m.moves == 0 and Str.contains(update(init(0), 0, "check").message, "islands complete 0/5")
}

# Every grade band S-F is reachable: waste moves to land in each band.
expect {
    solve = solve_commands(init(0))
    grade(play(0, solve)) == "S" and grade(play(0, List.concat(toggle_commands(5), solve))) == "A" and grade(play(0, List.concat(toggle_commands(10), solve))) == "B" and grade(play(0, List.concat(toggle_commands(15), solve))) == "C" and play(0, List.concat(toggle_commands(25), solve)).won and grade(play(0, List.concat(toggle_commands(25), solve))) == "D" and grade(play(0, ["sea a5", "sea a6", "sea a7", "sea b3", "sea b7"])) == "F"
}

# Losing on the move budget records the loss and its debt; next after a
# loss adds no second forfeit and eases instead of escalating.
expect {
    m = play(0, List.concat(toggle_commands(40), ["sea a1"]))
    n = update(m, 0, "next")
    m.lost and m.moves == 81 and grade(m) == "F" and m.losses == 1 and m.debt == 50 and n.level == 1 and n.debt == 50 and n.losses == 1 and n.attempt == 0 and restore(snapshot(n)) == n
}

# A loss or forfeit at level 2 eases back to level 1; the bank stands.
expect {
    n = update(play(0, solve_commands(init(0))), 0, "next")
    lost = List.fold(wrong_sea_commands(n, 4), n, |m, command| update(m, 0, command))
    eased = update(lost, 0, "next")
    forfeited = update(n, 0, "next")
    n.level == 2 and lost.lost and lost.losses == 1 and lost.debt == 110 and eased.level == 1 and eased.bank == 720 and eased.debt == 110 and forfeited.level == 1 and forfeited.bank == 720 and forfeited.debt == 50 and forfeited.losses == 1
}

# Hint debt survives reset, reset deals the salted variant board (the
# learned cells do not transfer), and a pristine reset is a loud refusal.
expect {
    m = play(0, ["hint", "reset"])
    pristine = update(init(0), 0, "reset")
    m.attempt == 1 and m.debt == 55 and m.losses == 1 and m.hints == 0 and clue_texts(m) == ["B1 6", "B6 5", "D4 4", "F1 4", "G5 1"] and layout_text(m) != layout_text(init(0)) and restore(snapshot(m)) == m and Str.starts_with(pristine.message, "ERROR:") and pristine.history == [] and pristine.debt == 0 and pristine.attempt == 0
}

# Forfeiting repeatedly cannot farm: debt and losses pile up, level
# stays eased at 1, and nothing banks.
expect {
    m = play(0, ["next", "next", "skip"])
    m.level == 1 and m.bank == 0 and m.debt == 150 and m.losses == 3 and restore(snapshot(m)) == m
}

# A hinted solve banks net of debt and clears it; undoing a hint refunds
# neither the hint nor its price, and undo itself is priced.
expect {
    m = play(0, List.concat(["hint"], solve_commands(init(0))))
    n = update(m, 0, "next")
    undone = play(0, ["hint", "undo"])
    m.won and score(m) == 690 and m.debt == 30 and n.bank == 690 and n.debt == 0 and n.level == 2 and undone.marks == List.repeat(0, cell_count) and undone.hints == 1 and undone.debt == 35 and button_labels(undone) == ["hint", "check", "next", "reset", "help"]
}

# Buttons are verbatim and state-aware: no dead hint/undo/reset, and
# pointer taps land on the labels actually printed.
expect {
    fresh = init(0)
    marked = play(0, ["sea a1"])
    undo_click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":21,\"y\":15}"
    reset_click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":31,\"y\":15}"
    check_click = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":14,\"y\":15}"
    button_labels(fresh) == ["hint", "check", "next", "help"] and button_labels(marked) == ["hint", "check", "undo", "next", "reset", "help"] and button_labels(play(0, solve_commands(fresh))) == ["next", "reset", "help"] and update(fresh, 0, "hint").hints == 1 and Str.contains(update(fresh, 0, "check").message, "Check:") and update(fresh, 0, "next").losses == 1 and Str.contains(update(fresh, 0, "help").message, "sea B3") and update(marked, 0, undo_click).marks == List.repeat(0, cell_count) and update(marked, 0, reset_click).attempt == 1 and Str.contains(update(fresh, 0, check_click).message, "Check:") and update(fresh, 0, check_click).history == []
}

# Junk and refused repeats are loud ERRORs with zero state change.
expect {
    m = play(0, ["sea a1"])
    List.all(["fly", "sea a1", "undo undo", "[hint] please", "sea z9", "next next"], |bad| {
        u = update(m, 0, bad)
        u.marks == m.marks and u.moves == m.moves and u.history == m.history and u.debt == m.debt and u.attempt == m.attempt and u.losses == m.losses and u.bank == m.bank and u.level == m.level and Str.starts_with(u.message, "ERROR:")
    })
}

# Snapshot forgery: swapping a hint for a free sea mark, or dropping a
# reset from the tape, no longer verifies. A clean snapshot keeps the
# legacy hash, so it stays byte-identical to the previous format.
expect {
    hinted = play(0, ["hint"])
    reset = play(0, ["sea a1", "reset"])
    swap = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(["sea A1"]) },
        { key: "hash", value: RocJson.String(hash(hinted).to_str()) },
        { key: "message", value: RocJson.String(hinted.message) },
    ]), "{}")
    dropped = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(["sea A1"]) },
        { key: "hash", value: RocJson.String(hash(reset).to_str()) },
        { key: "message", value: RocJson.String(reset.message) },
    ]), "{}")
    restore(swap) == init(0) and restore(dropped) == init(0) and hash(init(0)) == legacy_hash(init(0)) and restore(snapshot(init(0))) == init(0) and restore(snapshot(reset)) == reset
}

# Budgets keep tightening past level 7 and the level itself is capped,
# so a long winning campaign cannot overflow or stall at one difficulty.
expect move_budget(7) == 50 and move_budget(8) == 45 and move_budget(10) == 38 and move_budget(12) == 38 and level_up(12) == 12 and level_down(1) == 1 and strike_budget(12) == 3 and hint_cap(12) == 1

# Records carry the campaign state and wants matches the manifest doc.
expect Str.contains(records(play(0, ["hint"])), "\"debt\"") and Str.contains(records(play(0, ["hint"])), "\"attempt\"") and Str.contains(records(play(0, ["hint"])), "\"losses\"") and wants(init(0)) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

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
