import lib.RocJson
import lib.Pointer
import rng.Rng
import lib.RocList
import midway.HistorySave
import primitives.Cohort

# Hashi Bridges: a seeded 7x7 Hashiwokakero. The seed grows a network of
# islands, each new island one to four empty cells from an old one along a row
# or column, joined by one or two bridges, then adds a few more bridges between
# neighbouring islands where no bridge would cross. Each island shows how many
# bridges its network gave it. The player wins with any set of bridges that
# meets every number, crosses nowhere and links all the islands, whatever the
# hidden network says. Score is live: points for bridge ends an island still
# needs and for islands met exactly, a win bonus, less 150 per hint and 25 per
# refused attempt; solving banks the score into a running total carried to the
# next puzzle.

Undo : { from : U64, dir : U64, n : U64 }

Command : [
    Reset,
    NewPuzzle,
    NextPuzzle,
    Hint,
    Restart,
    Pick(U64),
    Choose(U64),
    Deselect,
    Cycle(U64, U64),
    SetBridge(U64, U64, U64),
    UndoLast,
    Invalid,
    Ignore,
]

Model : {
    difficulty : Str,
    seed : U64,
    puzzle : U64,
    numbers : List(U64),
    answer_right : List(U64),
    answer_down : List(U64),
    right : List(U64),
    down : List(U64),
    selected : U64,
    undo : List(Undo),
    moves : U64,
    hints : U64,
    mistakes : U64,
    banked : U64,
    level : U64,
    restarts : U64,
    lost : Bool,
    won : Bool,
    message : Str,
    history : List(Str),
}

Slot : { from : U64, dir : U64, to : U64 }

HintSlot : { from : U64, dir : U64, to : U64, n : U64 }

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

help_line : Str
help_line = "A1 then A5 (or a click on each) cycles a bridge · bridge A1 A5 2 · clear A1 A5 · select A1 · deselect · hint (-150, capped) · undo · restart (same puzzle, -100) · next (after solving) · new · reset"

goal_line : Str
goal_line = "GOAL: every island gets exactly its number of bridges, bridges never cross, and all islands link into one network before the move budget runs out."

## Verbatim, state-aware buttons: every label is exactly a typed command.
button_line : Model -> Str
button_line = |model| {
    if model.won {
        "Buttons: [next] [restart] [new] [reset]"
    } else if model.lost {
        "Buttons: [restart] [new] [reset]"
    } else if model.selected != no_cell {
        "Buttons: [hint] [undo] [deselect] [restart] [new] [reset]"
    } else {
        "Buttons: [hint] [undo] [restart] [new] [reset]"
    }
}

intro : Str
intro = "Join the islands with bridges in rows and columns, at most two between a pair and never crossing, so each island has its number of bridges and every island links up."

count_to : U64 -> List(U64)
count_to = |n| List.map_with_index(List.repeat(0, n), |_zero, i| i)

all_cells : List(U64)
all_cells = count_to(cell_count)

lines : List(U64)
lines = count_to(side)

# --- the network -----------------------------------------------------------------

init : U64 -> Model
init = |seed| puzzle_model(seed, seed)

puzzle_model : U64, U64 -> Model
puzzle_model = |seed, puzzle| {
    made = generate(puzzle)
    {
        difficulty: "normal",
        seed: seed,
        puzzle: puzzle,
        numbers: made.numbers,
        answer_right: made.right,
        answer_down: made.down,
        right: List.repeat(0, cell_count),
        down: List.repeat(0, cell_count),
        selected: no_cell,
        undo: [],
        moves: 0,
        hints: 0,
        mistakes: 0,
        banked: 0,
        level: 1,
        restarts: 0,
        lost: Bool.False,
        won: Bool.False,
        message: intro,
        history: [],
    }
}

at = |items, index| List.get(items, index) ?? 0

is_island : List(Bool), U64 -> Bool
is_island = |isl, c| List.get(isl, c) ?? Bool.False

## The cell one step from c in direction dir (0 right, 1 down, 2 left, 3 up),
## or no_cell off the grid.
step : U64, U64 -> U64
step = |c, dir| {
    x = c % side
    y = c / side
    if c >= cell_count {
        no_cell
    } else if dir == 0 {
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

## The cells from c stepping len times in dir, ending at no_cell if the walk
## leaves the grid.
path : U64, U64, U64 -> List(U64)
path = |c, dir, len| {
    out = List.fold(count_to(len), { at: c, cells: [] }, |acc, _i| {
        n = step(acc.at, dir)
        { at: n, cells: List.append(acc.cells, n) }
    })
    out.cells
}

## The nearest island from c in direction dir, or no_cell.
next_island : List(Bool), U64, U64 -> U64
next_island = |isl, c, dir| {
    n = step(c, dir)
    if n == no_cell or is_island(isl, n) { n } else { next_island(isl, n, dir) }
}

## The cells strictly between a and its neighbour b to the right (dir 0) or below (dir 1).
between : U64, U64, U64 -> List(U64)
between = |a, b, dir| {
    gap = if dir == 0 { 1 } else { side }
    if b == no_cell or b <= a + gap {
        []
    } else {
        List.map(count_to((b - a) / gap - 1), |i| a + (i + 1) * gap)
    }
}

## 0 free, 1 under a horizontal bridge, 2 under a vertical one.
occupied : List(Bool), List(U64), List(U64) -> List(U8)
occupied = |isl, right, down| List.fold(all_cells, List.repeat(0, cell_count), |occ, c| {
    if !is_island(isl, c) {
        occ
    } else {
        across = if at(right, c) > 0 { List.fold(between(c, next_island(isl, c, 0), 0), occ, |o, k| RocList.replace_at(o, k, 1)) } else { occ }
        if at(down, c) > 0 { List.fold(between(c, next_island(isl, c, 1), 1), across, |o, k| RocList.replace_at(o, k, 2)) } else { across }
    }
})

add_at : List(U64), U64, U64 -> List(U64)
add_at = |items, index, amount| RocList.replace_at(items, index, at(items, index) + amount)

degrees : List(Bool), List(U64), List(U64) -> List(U64)
degrees = |isl, right, down| List.fold(all_cells, List.repeat(0, cell_count), |deg, c| {
    if !is_island(isl, c) {
        deg
    } else {
        r = at(right, c)
        d = at(down, c)
        across = if r > 0 { add_at(add_at(deg, c, r), next_island(isl, c, 0), r) } else { deg }
        if d > 0 { add_at(add_at(across, c, d), next_island(isl, c, 1), d) } else { across }
    }
})

## The islands that c reaches over one bridge.
linked : List(Bool), List(U64), List(U64), U64 -> List(U64)
linked = |isl, right, down, c| {
    to_right = if at(right, c) > 0 { [next_island(isl, c, 0)] } else { [] }
    to_down = if at(down, c) > 0 { [next_island(isl, c, 1)] } else { [] }
    left = next_island(isl, c, 2)
    up = next_island(isl, c, 3)
    from_left = if left != no_cell and at(right, left) > 0 { [left] } else { [] }
    from_up = if up != no_cell and at(down, up) > 0 { [up] } else { [] }
    List.concat(List.concat(to_right, to_down), List.concat(from_left, from_up))
}

spread : List(U64), List(Bool), (U64 -> List(U64)) -> List(Bool)
spread = |frontier, seen, links| {
    if List.len(frontier) == 0 {
        seen
    } else {
        out = List.fold(frontier, { seen: seen, next: [] }, |acc, c|
            List.fold(links(c), acc, |a, n| {
                fresh = !(List.get(a.seen, n) ?? Bool.True)
                grown = { seen: RocList.replace_at(a.seen, n, Bool.True), next: List.append(a.next, n) }
                if fresh { grown } else { a }
            }))
        spread(out.next, out.seen, links)
    }
}

## How many separate pieces the islands form through bridges.
pieces : List(Bool), List(U64), List(U64) -> U64
pieces = |isl, right, down| {
    out = List.fold(all_cells, { seen: List.repeat(Bool.False, cell_count), count: 0 }, |acc, c| {
        if is_island(isl, c) and !(List.get(acc.seen, c) ?? Bool.True) {
            grown = spread([c], RocList.replace_at(acc.seen, c, Bool.True), |k| linked(isl, right, down, k))
            { seen: grown, count: acc.count + 1 }
        } else {
            acc
        }
    })
    out.count
}

Grow : { isl : List(Bool), right : List(U64), down : List(U64), count : U64, r : U64 }

generate : U64 -> { numbers : List(U64), right : List(U64), down : List(U64) }
generate = |puzzle| {
    r1 = Rng.step(U64.bitwise_xor(puzzle, 11400714819323198485))
    target = 8 + r1 % 5
    r2 = Rng.step(r1)
    start = { isl: RocList.replace_at(List.repeat(Bool.False, cell_count), r2 % cell_count, Bool.True), right: List.repeat(0, cell_count), down: List.repeat(0, cell_count), count: 1, r: r2 }
    grown = List.fold(count_to(200), start, |acc, _k| grow(acc, target))
    extra = List.fold(all_cells, grown, |acc, c| List.fold([0, 1], acc, |a, dir| loop_bridge(a, c, dir)))
    deg = degrees(extra.isl, extra.right, extra.down)
    numbers = List.map(all_cells, |c| if is_island(extra.isl, c) { at(deg, c) } else { 0 })
    { numbers: numbers, right: extra.right, down: extra.down }
}

## One try at a new island: from a random island, a random direction and
## distance, joined by one or two bridges when the way is clear.
grow : Grow, U64 -> Grow
grow = |acc, target| {
    if acc.count >= target {
        acc
    } else {
        islands = List.keep_if(all_cells, |c| is_island(acc.isl, c))
        ra = Rng.step(acc.r)
        a = at(islands, ra % List.len(islands))
        rd = Rng.step(ra)
        dir = rd % 4
        rl = Rng.step(rd)
        len = 2 + rl % 4
        rn = Rng.step(rl)
        n = 1 + rn % 2
        cells = path(a, dir, len)
        occ = occupied(acc.isl, acc.right, acc.down)
        blocked = List.any(cells, |c| c == no_cell or is_island(acc.isl, c) or (List.get(occ, c) ?? 0) > 0)
        if blocked {
            { ..acc, r: rn }
        } else {
            b = List.last(cells) ?? no_cell
            isl = RocList.replace_at(acc.isl, b, Bool.True)
            right = if dir == 0 { RocList.replace_at(acc.right, a, n) } else if dir == 2 { RocList.replace_at(acc.right, b, n) } else { acc.right }
            down = if dir == 1 { RocList.replace_at(acc.down, a, n) } else if dir == 3 { RocList.replace_at(acc.down, b, n) } else { acc.down }
            { isl: isl, right: right, down: down, count: acc.count + 1, r: rn }
        }
    }
}

## Sometimes adds a bridge from island c to its neighbour right or below when
## none is there and it would cross nothing.
loop_bridge : Grow, U64, U64 -> Grow
loop_bridge = |acc, c, dir| {
    if !is_island(acc.isl, c) {
        acc
    } else {
        r = Rng.step(acc.r)
        roll = r % 6
        nb = next_island(acc.isl, c, dir)
        have = if dir == 0 { at(acc.right, c) } else { at(acc.down, c) }
        occ = occupied(acc.isl, acc.right, acc.down)
        crossing = List.any(between(c, nb, dir), |k| (List.get(occ, k) ?? 0) > 0)
        if roll >= 2 or nb == no_cell or have > 0 or crossing {
            { ..acc, r: r }
        } else if dir == 0 {
            { ..acc, right: RocList.replace_at(acc.right, c, roll + 1), r: r }
        } else {
            { ..acc, down: RocList.replace_at(acc.down, c, roll + 1), r: r }
        }
    }
}

# --- the player's bridges ------------------------------------------------------------

islands_of : Model -> List(Bool)
islands_of = |model| List.map(model.numbers, |v| v > 0)

degrees_of : Model -> List(U64)
degrees_of = |model| degrees(islands_of(model), model.right, model.down)

island_count : Model -> U64
island_count = |model| List.count_if(model.numbers, |v| v > 0)

done_count : Model -> U64
done_count = |model| {
    deg = degrees_of(model)
    List.count_if(all_cells, |c| at(model.numbers, c) > 0 and at(deg, c) == at(model.numbers, c))
}

bridge_count : Model -> U64
bridge_count = |model| List.fold(List.concat(model.right, model.down), 0, |sum, n| sum + n)

pieces_of : Model -> U64
pieces_of = |model| pieces(islands_of(model), model.right, model.down)

solved : Model -> Bool
solved = |model| done_count(model) == island_count(model) and pieces_of(model) == 1

## Live score: 10 per bridge end an island still needs (an island over its
## number earns no more), 50 per island met exactly and 500 for solving, less
## 150 per hint and 25 per refused attempt, never below zero. It reads only
## what the player can see, never the hidden network.
score : Model -> U64
score = |model| {
    deg = degrees_of(model)
    progress = List.fold(all_cells, 0, |sum, c| {
        v = at(model.numbers, c)
        d = at(deg, c)
        if v == 0 { sum } else if d < v { sum + d * 10 } else { sum + v * 10 }
    })
    earned = progress + done_count(model) * 50 + (if model.won { 500 } else { 0 })
    penalty = model.hints * 150 + model.mistakes * 25 + model.restarts * 100
    if earned > penalty { earned - penalty } else { 0 }
}

## Points banked from solved puzzles, plus this puzzle's score once solved.
total_score : Model -> U64
total_score = |model| model.banked + (if model.won { score(model) } else { 0 })

## Bridge pairs in the hidden network: the par move count.
par_slots : Model -> U64
par_slots = |model| List.count_if(List.concat(model.answer_right, model.answer_down), |n| n > 0)

## Escalation: each level dealt shrinks the slack over par (14 down to 4)
## and tightens the hint cap, so later puzzles punish wandering and oracles.
move_budget : Model -> U64
move_budget = |model| par_slots(model) + (if model.level >= 6 { 4 } else { 16 - model.level * 2 })

hint_cap : Model -> U64
hint_cap = |model| if model.level >= 6 { 1 } else if model.level >= 3 { 2 } else { 3 }

moves_left : Model -> U64
moves_left = |model| if move_budget(model) > model.moves { move_budget(model) - model.moves } else { 0 }

max_score : Model -> U64
max_score = |model| List.fold(model.numbers, 0, |sum, v| sum + v * 10) + island_count(model) * 50 + 500

## S needs a clean solve (no hint, mistake or restart) near par score.
grade : Model -> Str
grade = |model| {
    pct = if max_score(model) == 0 { 0 } else { score(model) * 100 / max_score(model) }
    if model.lost or !model.won {
        "F"
    } else if pct >= 90 and model.hints == 0 and model.mistakes == 0 and model.restarts == 0 {
        "S"
    } else if pct >= 85 {
        "A"
    } else if pct >= 70 {
        "B"
    } else if pct >= 55 {
        "C"
    } else if pct >= 40 {
        "D"
    } else if pct >= 25 {
        "E"
    } else {
        "F"
    }
}

danger_line : Model -> Str
danger_line = |model| "DANGER: level ${model.level.to_str()} · ${moves_left(model).to_str()} of ${move_budget(model).to_str()} moves left (par ${par_slots(model).to_str()}) · hints ${model.hints.to_str()}/${hint_cap(model).to_str()} used · run out of moves and the puzzle is lost (grade F); restart keeps this puzzle for -100."

## The bridge slot joining a and b, read from the lower-numbered one, or to
## equal to no_cell when they are not neighbouring islands.
slot : Model, U64, U64 -> Slot
slot = |model, a, b| {
    lo = if a < b { a } else { b }
    hi = if a < b { b } else { a }
    isl = islands_of(model)
    none = { from: lo, dir: 0, to: no_cell }
    if lo == hi or !is_island(isl, lo) or !is_island(isl, hi) {
        none
    } else if next_island(isl, lo, 0) == hi and lo / side == hi / side {
        { from: lo, dir: 0, to: hi }
    } else if next_island(isl, lo, 1) == hi {
        { from: lo, dir: 1, to: hi }
    } else {
        none
    }
}

bridge_at : Model, Slot -> U64
bridge_at = |model, s| if s.dir == 0 { at(model.right, s.from) } else { at(model.down, s.from) }

bridge_word : U64 -> Str
bridge_word = |n| if n == 0 { "no bridge" } else if n == 1 { "1 bridge" } else { "2 bridges" }

## A refused or pointless command still answers, so nothing fails silently.
feedback : Model, Str -> Model
feedback = |model, message| { ..model, message: "NOTICE: ${message}" }

## A rule-breaking attempt also costs 25 points.
mistake : Model, Str -> Model
mistake = |model, message| { ..model, mistakes: model.mistakes + 1, message: "ERROR: ${message}" }

solved_note : Str
solved_note = "Already solved — type next for the next puzzle, restart to replay it, or new to skip ahead."

lost_note : Str
lost_note = "Out of moves — this puzzle is lost (grade F). Type restart to retry the same puzzle, new to skip it, or reset to start over."

## Whether a bridge along s would cross a bridge already placed.
crossing_blocked : Model, Slot -> Bool
crossing_blocked = |model, s| {
    occ = occupied(islands_of(model), model.right, model.down)
    List.any(between(s.from, s.to, s.dir), |k| {
        o = List.get(occ, k) ?? 0
        o > 0 and o.to_u64() != s.dir + 1
    })
}

set_bridge : Model, Slot, U64 -> Model
set_bridge = |model, s, n| {
    old = bridge_at(model, s)
    if model.won {
        feedback(model, solved_note)
    } else if model.lost {
        feedback(model, lost_note)
    } else if s.to == no_cell {
        mistake(model, "Those islands are not neighbours, so no bridge can join them. (-25)")
    } else if n > 2 {
        mistake(model, "A pair of islands takes at most 2 bridges. (-25)")
    } else if n == old {
        feedback(model, "${cell_name(s.from)} to ${cell_name(s.to)} already has ${bridge_word(n)}.")
    } else if n > 0 and crossing_blocked(model, s) {
        mistake(model, "${cell_name(s.from)} to ${cell_name(s.to)} would cross another bridge, so it was not placed. (-25)")
    } else {
        right = if s.dir == 0 { RocList.replace_at(model.right, s.from, n) } else { model.right }
        down = if s.dir == 1 { RocList.replace_at(model.down, s.from, n) } else { model.down }
        placed = { ..model, right: right, down: down, selected: no_cell, undo: List.append(model.undo, { from: s.from, dir: s.dir, n: old }), moves: model.moves + 1 }
        if solved(placed) {
            won_model = { ..placed, won: Bool.True }
            { ..won_model, message: "NOTICE: Solved in ${placed.moves.to_str()} moves! Score ${score(won_model).to_str()} · Grade ${grade(won_model)}. Type next for the next puzzle." }
        } else if placed.moves >= move_budget(model) {
            lost_model = { ..placed, lost: Bool.True }
            { ..lost_model, message: "ERROR: Out of moves (${move_budget(model).to_str()} used) and the network is not solved — puzzle lost, grade F. Type restart to retry the same puzzle (-100), new to skip it, or reset." }
        } else {
            deg = degrees_of(placed)
            over = |c| at(deg, c) > at(placed.numbers, c)
            warning = if over(s.from) {
                " Warning: ${cell_name(s.from)} now has ${at(deg, s.from).to_str()} bridges, over its ${at(placed.numbers, s.from).to_str()}."
            } else if over(s.to) {
                " Warning: ${cell_name(s.to)} now has ${at(deg, s.to).to_str()} bridges, over its ${at(placed.numbers, s.to).to_str()}."
            } else if done_count(placed) == island_count(placed) {
                " Every island has its number, but the network is in ${pieces_of(placed).to_str()} separate pieces — they must all link into one."
            } else {
                ""
            }
            { ..placed, message: "NOTICE: ${cell_name(s.from)} to ${cell_name(s.to)} now has ${bridge_word(n)}.${warning}" }
        }
    }
}

choose : Model, U64 -> Model
choose = |model, c| {
    if model.won {
        feedback(model, solved_note)
    } else if model.lost {
        feedback(model, lost_note)
    } else if at(model.numbers, c) == 0 {
        feedback(model, "${cell_name(c)} is open water — pick a numbered island.")
    } else if model.selected == c {
        feedback(model, "${cell_name(c)} is already selected.")
    } else {
        { ..model, selected: c, message: "NOTICE: ${cell_name(c)} selected." }
    }
}

deselect : Model -> Model
deselect = |model| {
    if model.won {
        feedback(model, solved_note)
    } else if model.lost {
        feedback(model, lost_note)
    } else if model.selected == no_cell {
        feedback(model, "Nothing is selected.")
    } else {
        { ..model, selected: no_cell, message: "NOTICE: Selection cleared." }
    }
}

## A pick selects an island, cycles the bridge to it from the selected island,
## or clears the selection on the same island or open water.
pick : Model, U64 -> Model
pick = |model, c| {
    if model.won {
        feedback(model, solved_note)
    } else if model.lost {
        feedback(model, lost_note)
    } else if model.selected == no_cell {
        choose(model, c)
    } else if model.selected == c or at(model.numbers, c) == 0 {
        deselect(model)
    } else {
        s = slot(model, model.selected, c)
        if s.to == no_cell {
            choose(model, c)
        } else {
            set_bridge(model, s, (bridge_at(model, s) + 1) % 3)
        }
    }
}

## The first bridge, in reading order, that differs from the hidden network
## and can be set without crossing, or to equal to no_cell when there is none.
hint_candidate : Model, U64, U64 -> HintSlot
hint_candidate = |model, c, dir| {
    isl = islands_of(model)
    nb = if is_island(isl, c) { next_island(isl, c, dir) } else { no_cell }
    none = { from: c, dir: dir, to: no_cell, n: 0 }
    if nb == no_cell {
        none
    } else {
        s = { from: c, dir: dir, to: nb }
        want = if dir == 0 { at(model.answer_right, c) } else { at(model.answer_down, c) }
        if want == bridge_at(model, s) or (want > 0 and crossing_blocked(model, s)) {
            none
        } else {
            { from: c, dir: dir, to: nb, n: want }
        }
    }
}

find_hint : Model -> HintSlot
find_hint = |model| List.fold(all_cells, { from: 0, dir: 0, to: no_cell, n: 0 }, |found, c| {
    if found.to != no_cell {
        found
    } else {
        across = hint_candidate(model, c, 0)
        if across.to != no_cell { across } else { hint_candidate(model, c, 1) }
    }
})

## Places one bridge from the hidden network for 150 points. The charge stands
## even if the bridge is undone; no charge when nothing can be placed.
hint : Model -> Model
hint = |model| {
    if model.won {
        feedback(model, solved_note)
    } else if model.lost {
        feedback(model, lost_note)
    } else if model.hints >= hint_cap(model) {
        feedback(model, "Hint cap reached (${hint_cap(model).to_str()} at level ${model.level.to_str()}) — no charge, solve the rest yourself or restart.")
    } else {
        found = find_hint(model)
        if found.to == no_cell {
            feedback(model, "No hint can be placed without crossing a bridge you have — remove the crossing bridge first. No charge.")
        } else {
            placed = set_bridge(model, { from: found.from, dir: found.dir, to: found.to }, found.n)
            charged = { ..placed, hints: model.hints + 1 }
            if charged.won {
                { ..charged, message: "NOTICE: Hint placed the last bridge. Solved in ${charged.moves.to_str()} moves! Score ${score(charged).to_str()} · Grade ${grade(charged)}. Type next for the next puzzle." }
            } else if charged.lost {
                charged
            } else {
                { ..charged, message: "NOTICE: Hint (-150): ${cell_name(found.from)} to ${cell_name(found.to)} now has ${bridge_word(found.n)} in the hidden network. Score ${score(charged).to_str()}." }
            }
        }
    }
}

# --- commands --------------------------------------------------------------------

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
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
        Ok(d) => { ..m, difficulty: d }
        Err(_) => {
            next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and next.difficulty == "normal" {
                { ..next, difficulty: m.difficulty }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        model
    } else {
        match command {
            Reset => next
            _ => { ..next, history: List.append(model.history, canonical(model, command, next)) }
        }
    }
}

## The next seeded puzzle, banking this puzzle's score when it was solved.
deal_next : Model, Str -> Model
deal_next = |model, label| {
    fresh = puzzle_model(model.seed, Rng.step(model.puzzle))
    banked = total_score(model)
    dealt = { ..fresh, banked: banked, level: model.level + 1 }
    { ..dealt, message: "NOTICE: ${label} Level ${dealt.level.to_str()} · ${move_budget(dealt).to_str()} moves (par ${par_slots(dealt).to_str()}) · hint cap ${hint_cap(dealt).to_str()}. Banked total ${banked.to_str()} points." }
}

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset => init(model.seed)
    NewPuzzle => deal_next(model, "New puzzle.")
    NextPuzzle =>
        if model.won {
            deal_next(model, "Next puzzle.")
        } else {
            feedback(model, (if model.lost { lost_note } else { "Solve this puzzle first — or type new to skip it." }))
        }
    Hint => hint(model)
    Restart =>
        if model.moves == 0 and model.hints == 0 and model.mistakes == 0 and !model.won and !model.lost {
            feedback(model, "Already at the start of this puzzle — nothing to restart.")
        } else {
            fresh = puzzle_model(model.seed, model.puzzle)
            { ..fresh, banked: model.banked, level: model.level, restarts: model.restarts + 1, message: "NOTICE: Restarted the same puzzle at level ${model.level.to_str()} (-100, banked total kept). ${move_budget(model).to_str()} moves, hint cap ${hint_cap(model).to_str()}." }
        }
    Pick(c) => pick(model, c)
    Choose(c) => choose(model, c)
    Deselect => deselect(model)
    Cycle(a, b) => {
        s = slot(model, a, b)
        if s.to == no_cell and !model.won and !model.lost {
            mistake(model, "${cell_name(a)} and ${cell_name(b)} are not neighbouring islands, so no bridge can join them. (-25)")
        } else {
            set_bridge(model, s, (bridge_at(model, s) + 1) % 3)
        }
    }
    SetBridge(a, b, n) => {
        s = slot(model, a, b)
        if s.to == no_cell and !model.won and !model.lost {
            mistake(model, "${cell_name(a)} and ${cell_name(b)} are not neighbouring islands, so no bridge can join them. (-25)")
        } else {
            set_bridge(model, s, n)
        }
    }
    UndoLast =>
        if model.won {
            feedback(model, solved_note)
        } else if model.lost {
            feedback(model, lost_note)
        } else {
            match List.last(model.undo) {
                Ok(entry) => {
                    right = if entry.dir == 0 { RocList.replace_at(model.right, entry.from, entry.n) } else { model.right }
                    down = if entry.dir == 1 { RocList.replace_at(model.down, entry.from, entry.n) } else { model.down }
                    to = next_island(islands_of(model), entry.from, entry.dir)
                    { ..model, right: right, down: down, selected: no_cell, undo: List.drop_last(model.undo, 1), message: "NOTICE: Undid the change to ${cell_name(entry.from)} to ${cell_name(to)}. Hint and mistake charges stand." }
                }
                Err(_) => feedback(model, "Nothing to undo.")
            }
        }
    Invalid =>
        if model.won {
            feedback(model, solved_note)
        } else if model.lost {
            feedback(model, lost_note)
        } else {
            mistake(model, "I don't understand that. Try a cell like A1, bridge A1 A5 2, hint, undo or next. (-25)")
        }
    Ignore => model
}

## The bridge a successful change just made, as a replayable command.
last_bridge_text : Model -> Str
last_bridge_text = |next| match List.last(next.undo) {
    Ok(entry) => {
        to = next_island(islands_of(next), entry.from, entry.dir)
        n = if entry.dir == 0 { at(next.right, entry.from) } else { at(next.down, entry.from) }
        "bridge ${cell_name(entry.from)} ${cell_name(to)} ${n.to_str()}"
    }
    Err(_) => ""
}

## What a command did, in a form that replays the same way from any selection.
## A refused attempt records the attempt itself, so replaying it reproduces the
## same feedback and charge; "mistake" is the replay form of garbled input.
canonical : Model, Command, Model -> Str
canonical = |before, command, next| match command {
    NewPuzzle => "new"
    NextPuzzle => "next"
    Hint => "hint"
    Restart => "restart"
    UndoLast => "undo"
    Reset => "reset"
    Invalid => "mistake"
    Ignore => ""
    Cycle(a, b) =>
        if next.moves == before.moves { "${cell_name(a)} ${cell_name(b)}" } else { last_bridge_text(next) }
    SetBridge(a, b, n) =>
        if next.moves == before.moves { "bridge ${cell_name(a)} ${cell_name(b)} ${n.to_str()}" } else { last_bridge_text(next) }
    Pick(c) =>
        if next.moves != before.moves {
            last_bridge_text(next)
        } else if next.selected != before.selected and next.selected != no_cell {
            "select ${cell_name(next.selected)}"
        } else if next.selected != before.selected {
            "deselect"
        } else {
            cell_name(c)
        }
    Choose(c) => "select ${cell_name(c)}"
    Deselect => "deselect"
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

## 0, 1 or 2 as a bridge count, and 3 for any other word.
count_code : Str -> U64
count_code = |word| if word == "0" { 0 } else if word == "1" { 1 } else if word == "2" { 2 } else { 3 }

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 200 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        count = List.len(args)
        word = |i| List.get(args, i) ?? ""
        cell = |i| parse_cell(word(i))
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "" {
            Ignore
        } else if text == "reset" {
            Reset
        } else if text == "new" {
            NewPuzzle
        } else if text == "next" {
            NextPuzzle
        } else if text == "hint" {
            Hint
        } else if text == "restart" {
            Restart
        } else if text == "mistake" {
            Invalid
        } else if text == "undo" {
            UndoLast
        } else if text == "deselect" {
            Deselect
        } else if count == 1 and cell(0) != no_cell {
            Pick(cell(0))
        } else if count == 2 and word(0) == "select" and cell(1) != no_cell {
            Choose(cell(1))
        } else if count == 2 and cell(0) != no_cell and cell(1) != no_cell {
            Cycle(cell(0), cell(1))
        } else if count == 3 and word(0) == "clear" and cell(1) != no_cell and cell(2) != no_cell {
            SetBridge(cell(1), cell(2), 0)
        } else if count == 4 and word(0) == "bridge" and cell(1) != no_cell and cell(2) != no_cell and count_code(word(3)) <= 2 {
            SetBridge(cell(1), cell(2), count_code(word(3)))
        } else {
            Invalid
        }
    }
}

## A primary click on a cell of the text view picks it.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => {
        tap = Pointer.read(doc)
        valid = tap.release and tap.button == "primary" and tap.is_click
        x = tap.x
        y = tap.y
        if valid and x >= 3 and y >= 1 and (x - 3) / 3 < side and y - 1 < side {
            Pick((y - 1) * side + (x - 3) / 3)
        } else {
            Ignore
        }
    }
    Err(_) => Ignore
}

# --- views and records ---------------------------------------------------------------

## The island that starts the bridge over c, walking back by gap.
bridge_start : Model, U64, U64 -> U64
bridge_start = |model, c, gap| if c < gap or at(model.numbers, c) > 0 { c } else { bridge_start(model, c - gap, gap) }

## Three characters per cell: [n] selected, !n! over its count, (n) met,
## n otherwise; --- or === under a horizontal bridge, | or H under a vertical
## one, and . for open water.
cell_text : Model, U64, List(U8), List(U64) -> Str
cell_text = |model, c, occ, deg| {
    v = at(model.numbers, c)
    o = List.get(occ, c) ?? 0
    if v > 0 {
        d = at(deg, c)
        if model.selected == c { "[${v.to_str()}]" } else if d > v { "!${v.to_str()}!" } else if d == v { "(${v.to_str()})" } else { " ${v.to_str()} " }
    } else if o == 1 {
        if at(model.right, bridge_start(model, c, 1)) == 2 { "===" } else { "---" }
    } else if o == 2 {
        if at(model.down, bridge_start(model, c, side)) == 2 { " H " } else { " | " }
    } else {
        " . "
    }
}

grid_lines : Model -> List(Str)
grid_lines = |model| {
    occ = occupied(islands_of(model), model.right, model.down)
    deg = degrees_of(model)
    header = "   ${Str.join_with(List.map(lines, |col| "  ${(col + 1).to_str()}"), "")}"
    rows = List.map(lines, |row| {
        letter = bytes_to_str([(row + 65).to_u8_wrap()], "?")
        "${letter}  ${Str.join_with(List.map(lines, |col| cell_text(model, row * side + col, occ, deg)), "")}"
    })
    List.concat([header], rows)
}

status_line : Model -> Str
status_line = |model| {
    total = if model.banked > 0 or model.won { " · Total ${total_score(model).to_str()}" } else { "" }
    grade_text = if model.won or model.lost { " · Grade ${grade(model)}" } else { "" }
    "Level ${model.level.to_str()} · Islands done ${done_count(model).to_str()}/${island_count(model).to_str()} · Bridges ${bridge_count(model).to_str()} · Pieces ${pieces_of(model).to_str()} · Moves ${model.moves.to_str()}/${move_budget(model).to_str()} · Score ${score(model).to_str()}${total}${grade_text}"
}

## Title and grid keep their rows so pointer clicks still land on the same
## cells; the goal, buttons and help sit below the grid.
view : Model -> Str
view = |model| {
    state = if model.won { "solved" } else if model.lost { "lost" } else { "solving" }
    title = "HASHI BRIDGES 7x7  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"
    "${title}\n${Str.join_with(grid_lines(model), "\n")}\n${status_line(model)}\n${goal_line}\n${danger_line(model)}\n${model.message}\n${button_line(model)}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

## A deterministic digest of the puzzle, the player's bridges and the selection.
hash : Model -> U64
hash = |model| {
    won_flag = if model.won { 1 } else { 0 }
    words = List.concat(List.concat(model.right, model.down), [model.selected, won_flag])
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 3935559000370003845)), |h, w| Rng.step(U64.bitwise_xor(h, w)))
}

number_text : Model -> Str
number_text = |model| Str.join_with(List.map(model.numbers, |n| n.to_str()), "")

bridge_text : List(U64), List(U64) -> Str
bridge_text = |right, down| "${Str.join_with(List.map(right, |n| n.to_str()), "")}/${Str.join_with(List.map(down, |n| n.to_str()), "")}"

## Public records hold the numbers and the player's bridges, never the hidden network.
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
    selected = if model.selected == no_cell { "" } else { cell_name(model.selected) }
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("hashi-bridges") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "numbers", value: RocJson.String(number_text(model)) },
        { key: "bridges", value: RocJson.String(bridge_text(model.right, model.down)) },
        { key: "selected", value: RocJson.String(selected) },
        { key: "islands", value: RocJson.Number(island_count(model).to_str()) },
        { key: "islands_done", value: RocJson.Number(done_count(model).to_str()) },
        { key: "bridge_count", value: RocJson.Number(bridge_count(model).to_str()) },
        { key: "pieces", value: RocJson.Number(pieces_of(model).to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "total_score", value: RocJson.Number(total_score(model).to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "mistakes", value: RocJson.Number(model.mistakes.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "move_budget", value: RocJson.Number(move_budget(model).to_str()) },
        { key: "moves_left", value: RocJson.Number(moves_left(model).to_str()) },
        { key: "hint_cap", value: RocJson.Number(hint_cap(model).to_str()) },
        { key: "restarts", value: RocJson.Number(model.restarts.to_str()) },
        { key: "grade", value: RocJson.String(if model.won or model.lost { grade(model) } else { "" }) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "board", value: RocJson.String(Str.join_with(grid_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("hashi-bridges") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("${score(model).to_str()} points, ${bridge_count(model).to_str()} bridges, ${model.moves.to_str()} moves") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands. The hash formula is
## unchanged from before score, hints and mistakes existed, and those fields
## are rebuilt by replaying the history, so snapshots taken before them still
## restore to the same bridges with zero charges.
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

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)

# --- small helpers -------------------------------------------------------------------

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")


# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## Every bridge of the hidden network, set in reading order.
solve_commands : Model -> List(Str)
solve_commands = |model| {
    isl = islands_of(model)
    List.join(List.map(all_cells, |c| {
        r = at(model.answer_right, c)
        d = at(model.answer_down, c)
        across = if r > 0 { ["bridge ${cell_name(c)} ${cell_name(next_island(isl, c, 0))} ${r.to_str()}"] } else { [] }
        below = if d > 0 { ["bridge ${cell_name(c)} ${cell_name(next_island(isl, c, 1))} ${d.to_str()}"] } else { [] }
        List.concat(across, below)
    }))
}

answer_text : Model -> Str
answer_text = |model| bridge_text(model.answer_right, model.answer_down)

## List.set reports an index out of range; out-of-range writes are ignored.

expect number_text(init(0)) == "2000404004020000000003070005002000000000003050003"
expect answer_text(init(0)) == "2000200002000000000002020000000000000000002020000/0000002002000000000001010001001000000000000000000"
expect number_text(init(7)) == "4040040001000000000004070430000000000002000032020"
expect answer_text(init(7)) == "2020000000000000000002020000000000000000000011000/2000020001000000000000020210000000000000000000000"

# Every seeded network solves: setting its hidden bridges wins.
expect List.all([0, 1, 2, 5, 42, 2026, 7919], |seed| play(seed, solve_commands(init(seed))).won)

expect List.map([1, 2, 5, 42, 2026], |seed| island_count(init(seed))) == [11, 8, 11, 11, 7]

expect hash(init(0)) == 12145813144923878291 and status_line(init(0)) == "Level 1 · Islands done 0/12 · Bridges 0 · Pieces 12 · Moves 0/27 · Score 0"

expect {
    m = play(0, solve_commands(init(0)))
    m.won and m.moves == 13 and score(m) == 1540 and total_score(m) == 1540 and m.message == "NOTICE: Solved in 13 moves! Score 1540 · Grade S. Type next for the next puzzle." and hash(m) == 15977245388242525177 and List.len(m.history) == 13 and update(m, 0, "a1 a5").message == "NOTICE: ${solved_note}" and update(m, 0, "undo").message == "NOTICE: ${solved_note}" and update(m, 0, "a1").message == "NOTICE: ${solved_note}" and hash(update(m, 0, "undo")) == hash(m)
}

expect grid_lines(play(0, solve_commands(init(0)))) == ["     1  2  3  4  5  6  7", "A  (2)=========(4)===(4)", "B   .  . (4)===(2) .  H ", "C   .  .  H  .  .  .  H ", "D  (3)===(7)=========(5)", "E   |  . (2) .  .  .  | ", "F   |  .  |  .  .  .  | ", "G  (3)===(5)=========(3)"]

# Picks, clicks, selection and undo replay as canonical commands.
expect {
    click_a1 = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":3,\"y\":1}"
    click_a5 = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":15,\"y\":1}"
    m = play(0, ["a1", "a5", click_a1, click_a5, "a1", "d1", "select d1", "deselect", "a1 a5", "bridge a1 d1 2", "undo", "clear a1 a5", "a1", "b3"])
    m.history == ["select A1", "bridge A1 A5 1", "select A1", "bridge A1 A5 2", "select A1", "bridge A1 D1 1", "select D1", "deselect", "bridge A1 A5 0", "bridge A1 D1 2", "undo", "bridge A1 A5 0", "select A1", "select B3"] and m.message == "NOTICE: B3 selected." and hash(m) == 2424712414301749508 and m.selected == 9 and m.moves == 5
}

# Bridges never cross, and only neighbouring islands join.
expect {
    m = play(0, ["bridge d3 d7 1", "bridge b3 e3 1", "bridge b3 d3 1", "b5 a5", "b5 a5", "b5 a5"])
    m.history == ["bridge D3 D7 1", "bridge B3 E3 1", "bridge B3 D3 1", "bridge A5 B5 1", "bridge A5 B5 2", "bridge A5 B5 0"] and m.mistakes == 1 and m.message == "NOTICE: A5 to B5 now has no bridge." and hash(m) == 11808642911336894095 and status_line(m) == "Level 1 · Islands done 0/12 · Bridges 2 · Pieces 10 · Moves 5/27 · Score 15"
}

expect grid_lines(play(0, ["bridge d3 d7 1", "bridge b3 d3 1"])) == ["     1  2  3  4  5  6  7", "A   2  .  .  .  4  .  4 ", "B   .  .  4  .  2  .  . ", "C   .  .  |  .  .  .  . ", "D   3  .  7 --------- 5 ", "E   .  .  2  .  .  .  . ", "F   .  .  .  .  .  .  . ", "G   3  .  5  .  .  .  3 "]

expect {
    m = play(0, ["new"])
    m.puzzle == 8748534153485358512 and number_text(m) == "0000000010000330500200000004000000000300042000010" and answer_text(m) == "0000000010000020200000000000000000000200001000000/0000000000000210100000000002000000000000000000000" and hash(m) == 11982091484113169562 and update(m, 0, "reset") == init(0)
}

# The public records never carry the hidden network.
expect {
    text = records(init(0))
    !Str.contains(text, answer_text(init(0))) and Str.contains(text, "\"numbers\":\"2000404004020000000003070005002000000000003050003\"") and Str.contains(text, "\"pieces\":12") and Str.contains(text, "\"score\":0") and Str.contains(text, "\"total_score\":0") and Str.contains(text, "\"hints\":0") and Str.contains(text, "\"mistakes\":0")
}

# Snapshots replay to the same bridges and refuse tampering.
expect {
    m = play(3, ["a1", "new", "select a1", "undo"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "hash", value: RocJson.String("1") },
    ]), "{}")
    full = play(0, ["a1", "a5", "a1 d1", "bridge d3 d7 2", "a1"])
    m.history == ["select A1", "new", "select A1", "undo"] and hash(m) == 12126919310639008335 and restore(text) == m and restore(forged) == init(0) and restore("{}") == init(0) and restore(snapshot(full)) == full
}

# Empty input, clicks off the grid and resetting a fresh puzzle are no-ops;
# every other rejected command answers without touching the bridges.
expect {
    m = init(0)
    List.all(["", "reset", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":2,\"y\":1}"], |bad| update(m, 0, bad) == m) and List.all(["h1", "a8", "bridge", "bridge a1 a5 3", "bridge a1 a5", "clear a1 a5", "a1 a2", "a1 d3", "a1 a1", "undo", "fly", "deselect", "select a2", "b3 g3", "a2"], |bad| {
        next = update(m, 0, bad)
        next.moves == 0 and bridge_count(next) == 0 and next.message != m.message
    }) and update(m, 0, "fly").mistakes == 1 and update(m, 0, "undo").mistakes == 0 and update(m, 0, "undo").message == "NOTICE: Nothing to undo." and update(m, 0, "clear a1 a5").message == "NOTICE: A1 to A5 already has no bridge."
}

# A hint places a hidden-network bridge for 150 points, and undoing the bridge
# does not refund the charge. A hint after solving is refused free.
expect {
    before = play(0, ["bridge a1 a5 2"])
    m = update(before, 0, "hint")
    undone = update(m, 0, "undo")
    fresh = update(init(0), 0, "hint")
    solved_model = play(0, solve_commands(init(0)))
    score(before) == 90 and m.hints == 1 and m.moves == 2 and score(m) == 30 and m.message == "NOTICE: Hint (-150): A5 to A7 now has 2 bridges in the hidden network. Score 30." and m.history == ["bridge A1 A5 2", "hint"] and restore(snapshot(m)) == m and undone.hints == 1 and score(undone) == 0 and bridge_count(undone) == 2 and fresh.hints == 1 and bridge_count(fresh) == 2 and update(solved_model, 0, "hint").hints == 0 and update(solved_model, 0, "hint").message == "NOTICE: ${solved_note}"
}

# A bridge to open water is refused out loud and costs 25 points: G5 is no
# island on seed 0 (the G row holds G1, G3 and G7), so B5 to G5 is not a
# neighbouring pair at all, let alone a crossing one.
expect {
    before = play(0, ["bridge a1 a5 2", "bridge d3 d7 1"])
    m = update(before, 0, "bridge b5 g5 1")
    score(before) == 110 and m.mistakes == 1 and m.moves == 2 and bridge_count(m) == 3 and score(m) == 85 and m.message == "ERROR: B5 and G5 are not neighbouring islands, so no bridge can join them. (-25)" and restore(snapshot(m)) == m
}

# Garbled input and non-neighbour pairs cost 25 each and replay from a snapshot.
expect {
    m = play(0, ["fly", "a1 d3"])
    m.mistakes == 2 and m.moves == 0 and bridge_count(m) == 0 and m.history == ["mistake", "A1 D3"] and m.message == "ERROR: A1 and D3 are not neighbouring islands, so no bridge can join them. (-25)" and restore(snapshot(m)) == m
}

# Going over an island's number warns at once.
expect play(0, ["bridge a1 a5 2", "bridge a1 d1 1"]).message == "NOTICE: A1 to D1 now has 1 bridge. Warning: A1 now has 3 bridges, over its 2."

# Next is refused before solving, then deals the next puzzle banking the score;
# solving that one banks on top.
expect {
    early = update(init(0), 0, "next")
    solved_model = play(0, solve_commands(init(0)))
    nxt = update(solved_model, 0, "next")
    second = List.fold(solve_commands(nxt), nxt, |m, command| update(m, 0, command))
    early.puzzle == 0 and early.message == "NOTICE: Solve this puzzle first — or type new to skip it." and nxt.puzzle == 8748534153485358512 and nxt.banked == 1540 and nxt.moves == 0 and score(nxt) == 0 and total_score(nxt) == 1540 and Str.contains(nxt.message, "NOTICE: Next puzzle. Level 2") and Str.contains(nxt.message, "Banked total 1540 points.") and nxt.level == 2 and List.len(nxt.history) == 14 and restore(snapshot(nxt)) == nxt and second.won and score(second) == 1280 and total_score(second) == 2820
}

# The view declares its buttons, goal and live score below the grid.
expect {
    text = view(play(0, ["bridge a1 a5 2"]))
    Str.contains(text, "Buttons: [hint] [undo] [restart] [new] [reset]") and Str.contains(text, goal_line) and Str.contains(text, "DANGER: level 1") and Str.contains(text, "Score 90") and Str.contains(text, "hint (-150")
}

# Snapshots written before score and hints existed still restore: the hash
# formula is unchanged and the charges replay to zero.
expect {
    old_fresh = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings([]) },
        { key: "hash", value: RocJson.String("12145813144923878291") },
    ]), "{}")
    old_solved = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(solve_commands(init(0))) },
        { key: "hash", value: RocJson.String("15977245388242525177") },
    ]), "{}")
    restored = restore(old_solved)
    restore(old_fresh) == init(0) and restored.won and restored.hints == 0 and restored.mistakes == 0 and score(restored) == 1540
}

# Win to completion: clean solve grades S, buttons switch to next/restart,
# garbled input after solving is a free NOTICE (no charge, no bridge change).
expect {
    m = play(0, solve_commands(init(0)))
    after = update(m, 0, "fly")
    m.won and grade(m) == "S" and button_line(m) == "Buttons: [next] [restart] [new] [reset]" and after.mistakes == 0 and hash(after) == hash(m) and Str.contains(view(m), "Grade S")
}

# Lose to completion: cycling one bridge burns the 27-move budget (par 13 +
# 14 slack at level 1); the puzzle locks at grade F, further bridges change
# nothing, and restart retries the SAME puzzle/level for -100 (grade capped
# below S), replaying exactly from a snapshot.
expect {
    m = List.fold(List.repeat("a1 a5", 27), init(0), |acc, command| update(acc, 0, command))
    refused = update(m, 0, "bridge a1 d1 1")
    retried = update(m, 0, "restart")
    resolved = List.fold(solve_commands(retried), retried, |acc, command| update(acc, 0, command))
    m.lost and !m.won and m.moves == 27 and grade(m) == "F" and Str.starts_with(m.message, "ERROR: Out of moves") and button_line(m) == "Buttons: [restart] [new] [reset]" and refused.moves == 27 and hash(refused) == hash(m) and retried.puzzle == m.puzzle and retried.level == 1 and retried.moves == 0 and retried.restarts == 1 and !retried.lost and restore(snapshot(retried)) == retried and resolved.won and score(resolved) == 1440 and grade(resolved) == "A"
}

# Hints are capped (3 at level 1) so the oracle cannot solve the puzzle:
# the fourth hint is refused with no charge and no move. Invalid input is an
# ERROR that touches no bridges or moves.
expect {
    m = play(0, ["hint", "hint", "hint", "hint"])
    bad = update(init(0), 0, "fly")
    m.hints == 3 and m.moves == 3 and Str.contains(m.message, "Hint cap reached") and bad.mistakes == 1 and bad.moves == 0 and bridge_count(bad) == 0 and Str.starts_with(bad.message, "ERROR:")
}

# Escalation + restart preserving setup: next deals level 2 with tighter
# slack; restart there keeps puzzle, level and banked total.
expect {
    nxt = update(play(0, solve_commands(init(0))), 0, "next")
    moved = update(nxt, 0, "hint")
    retried = update(moved, 0, "restart")
    nxt.level == 2 and move_budget(nxt) == par_slots(nxt) + 12 and retried.puzzle == nxt.puzzle and retried.level == 2 and retried.banked == 1540 and retried.restarts == 1 and retried.hints == 0 and restore(snapshot(retried)) == retried and update(init(0), 0, "restart").restarts == 0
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
