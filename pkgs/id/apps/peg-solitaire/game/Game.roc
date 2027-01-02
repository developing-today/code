import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList
import primitives.Cohort

## Peg Solitaire on the 33-hole English cross board. A peg jumps
## orthogonally over a neighbouring peg into the empty hole beyond, and the
## jumped peg is removed. The game ends when no jump is left; one peg left
## in the centre is a perfect finish. Finishing with 5 pegs or fewer is a
## WIN and earns `next` (the next seed/start hole at the next level, where
## scores multiply); 6 or more is a LOSE and `reset` retries the same seed.
## There is no seed-shopping command: the seed is set when the run starts.
##
## Cells are row-major indices on a 7x7 square whose four 2x2 corners are
## off the board; text commands use 1-based `row,col` coordinates. The seed
## picks the hole that starts empty: seed 0 (and every multiple of 33) is
## the classic centre start, the others are the remaining holes in reading
## order.
##
## Every move is a pure transition. Junk, extra-argument and illegal input
## is a loud ERROR notice and changes nothing else. Undo takes back the
## last jump. Hints are capped at 5 per run with escalating score debt
## (100/200/300/400/500); hint debt and the attempt count survive reset,
## quit/resume, a loss and snapshot restore, so none of them shed debt.

Model : {
    difficulty : Str,
    seed : U64,
    start : U64,
    pegs : List(Bool),
    selected : U64,
    history : List(Str),
    hint : Str,
    hints : U64,
    debt : U64,
    attempts : U64,
    level : U64,
    quit : U64,
    notice : Str,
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

## ---- board -------------------------------------------------------------------

side : U64
side = 7

centre : U64
centre = 24

## No cell is selected.
none : U64
none = 49

on_board : U64 -> Bool
on_board = |i| {
    r = i / side
    c = i % side
    i < 49 and ((r >= 2 and r <= 4) or (c >= 2 and c <= 4))
}

## The 33 holes, centre first, then the rest in reading order.
holes : List(U64)
holes = List.concat([centre], List.keep_if(RocList.range(0, 49), |i| on_board(i) and i != centre))

init : U64 -> Model
init = |seed| deal(seed)

deal : U64 -> Model
deal = |seed| {
    start = List.get(holes, seed % 33) ?? centre
    {
        difficulty: "normal",
        seed,
        start,
        pegs: List.map(RocList.range(0, 49), |i| on_board(i) and i != start),
        selected: none,
        history: [],
        hint: "",
        hints: 0,
        debt: 0,
        attempts: 0,
        level: 0,
        quit: 0,
        notice: "",
    }
}

peg_at : Model, U64 -> Bool
peg_at = |model, i| List.get(model.pegs, i) ?? Bool.False

peg_count : Model -> U64
peg_count = |model| List.len(List.keep_if(model.pegs, |p| p))

Jump : { from : U64, over : U64, to : U64 }

## The jump from one cell to another two steps away in a row or column, if
## the cells line up.
jump_between : U64, U64 -> Try(Jump, [NotAJump])
jump_between = |from, to| {
    fr = from / side
    fc = from % side
    tr = to / side
    tc = to % side
    if from >= 49 or to >= 49 {
        Err(NotAJump)
    } else if fr == tr and (fc + 2 == tc or tc + 2 == fc) {
        Ok({ from, over: fr * side + (fc + tc) / 2, to })
    } else if fc == tc and (fr + 2 == tr or tr + 2 == fr) {
        Ok({ from, over: ((fr + tr) / 2) * side + fc, to })
    } else {
        Err(NotAJump)
    }
}

legal : Model, Jump -> Bool
legal = |model, j| on_board(j.from) and on_board(j.to) and peg_at(model, j.from) and peg_at(model, j.over) and !(peg_at(model, j.to))

## The legal jumps that start from one cell.
jumps_from : Model, U64 -> List(Jump)
jumps_from = |model, from| {
    r = from / side
    c = from % side
    landings = List.concat(
        List.concat(if r >= 2 { [from - 2 * side] } else { [] }, if r + 2 < side { [from + 2 * side] } else { [] }),
        List.concat(if c >= 2 { [from - 2] } else { [] }, if c + 2 < side { [from + 2] } else { [] }),
    )
    List.fold(landings, [], |acc, to| match jump_between(from, to) {
        Ok(j) => if legal(model, j) { List.append(acc, j) } else { acc }
        Err(_) => acc
    })
}

all_jumps : Model -> List(Jump)
all_jumps = |model| List.fold(RocList.range(0, 49), [], |acc, i| List.concat(acc, jumps_from(model, i)))

over : Model -> Bool
over = |model| List.is_empty(all_jumps(model))

perfect : Model -> Bool
perfect = |model| peg_count(model) == 1 and peg_at(model, centre)

tier : Model -> Str
tier = |model| {
    n = peg_count(model)
    if !(over(model)) {
        "in play"
    } else if perfect(model) {
        "perfect: one peg in the centre"
    } else if n == 1 {
        "one peg left"
    } else if n <= 3 {
        "${n.to_str()} pegs left: excellent"
    } else if n <= 5 {
        "${n.to_str()} pegs left: good"
    } else {
        "${n.to_str()} pegs left"
    }
}

## A finish with 5 pegs or fewer wins and earns `next`; 6 or more loses.
won : Model -> Bool
won = |model| over(model) and peg_count(model) <= 5

## Hints per run, and the escalating debt each one adds: the nth hint
## (1-based) costs n * 100, so 5 hints cost 1500 in total. The debt is
## subtracted from the score and caps the grade.
hint_cap : U64
hint_cap = 5

hint_cost : U64 -> U64
hint_cost = |used| (used + 1) * 100

debt_for : U64 -> U64
debt_for = |hints| hints * (hints + 1) * 50

## Arcade score: 100 a peg removed plus a finish bonus by tier, multiplied
## by the level, minus hint debt (never below zero).
score : Model -> U64
score = |model| {
    removed = if peg_count(model) >= 32 { 0 } else { 32 - peg_count(model) }
    bonus =
        if !(over(model)) { 0 }
        else if perfect(model) { 5000 }
        else if peg_count(model) == 1 { 3000 }
        else if peg_count(model) <= 3 { 1500 }
        else if peg_count(model) <= 5 { 500 }
        else { 0 }
    gross = (removed * 100 + bonus) * (model.level + 1)
    if gross > model.debt { gross - model.debt } else { 0 }
}

## S-F grade for a finished board: S is a clean perfect finish (no hints,
## no restarts this level); hint debt caps the grade, and every band is
## reachable (1 peg A, 2-3 B, 4-5 C, 6-9 D, 10+ F).
grade : Model -> Str
grade = |model| {
    n = peg_count(model)
    if !(over(model)) {
        "-"
    } else if perfect(model) and model.debt == 0 and model.attempts == 0 {
        "S"
    } else if n == 1 and model.debt <= 300 {
        "A"
    } else if n <= 3 and model.debt <= 600 {
        "B"
    } else if n <= 5 {
        "C"
    } else if n <= 9 {
        "D"
    } else {
        "F"
    }
}

goal_line : Str
goal_line = "GOAL: finish with 1 peg in the centre (4,4); WIN with 5 pegs or fewer to earn next, LOSE with 6 or more. Hints: 5 per run, debt 100/200/300/400/500."

## Dead-end feedback: no moves left, every jump ending the game badly, or
## only a jump or two left while many pegs remain. Empty when play is safe
## (including a perfect or one-peg finish).
warning : Model -> Str
warning = |model| {
    js = all_jumps(model)
    n = peg_count(model)
    if List.is_empty(js) {
        if n <= 1 { "" } else { "No moves left - undo to backtrack or reset to retry this seed; next stays locked until a WIN (5 pegs or fewer)." }
    } else if n > 4 and List.all(js, |j| over(jump_move(model, j.from, j.to))) {
        "DANGER: every jump ends the game with ${(n - 1).to_str()} pegs left - undo to backtrack."
    } else if List.len(js) == 1 and n > 2 {
        "DANGER: only 1 jump left with ${n.to_str()} pegs on the board - undo if it strands them."
    } else if List.len(js) <= 2 and n > 5 {
        "Warning: only ${List.len(js).to_str()} jumps left with ${n.to_str()} pegs on the board."
    } else {
        ""
    }
}

## Loud feedback that changes nothing but the notice line.
fail : Model, Str -> Model
fail = |model, message| { ..model, notice: "ERROR: ${message}" }

## Carry the run's hint debt, attempts and level onto a fresh deal, so
## reset, undo and an earned `next` can never shed them.
carry : Model, Model -> Model
carry = |model, fresh| { ..fresh, hints: model.hints, debt: model.debt, attempts: model.attempts, level: model.level }

## Retry the same seed: the attempt count rises and hint debt survives.
restart : Model -> Model
restart = |model| {
    { ..carry(model, deal(model.seed)), attempts: model.attempts + 1, notice: "NOTICE: restarted seed ${model.seed.to_str()} - attempt ${(model.attempts + 1).to_str()}, hint debt ${model.debt.to_str()} carries over" }
}

## The next board, earned only by a WIN: the next seed/start hole at the
## next level (scores multiply by the level). Hint debt survives; the
## per-level attempt count starts again.
next_board : Model -> Model
next_board = |model| {
    fresh = deal(if model.seed >= 18446744073709551615 { 0 } else { model.seed + 1 })
    { ..carry(model, fresh), attempts: 0, level: model.level + 1, notice: "NOTICE: level ${(model.level + 2).to_str()} - seed ${fresh.seed.to_str()}, start ${spot(fresh.start)}; hint debt ${model.debt.to_str()} carries over" }
}

## The jump that leaves the most jumps open (from = none when no jump is
## left). This is the hint oracle: it is only ever revealed through the
## capped, debt-charging `hint` command, never in the view or records.
best_hint : Model -> Jump
best_hint = |model| {
    best = List.fold(all_jumps(model), { jump: { from: none, over: none, to: none }, open: 0 }, |acc, j| {
        after = jump_move({ ..model, hint: "" }, j.from, j.to)
        open = List.len(all_jumps(after))
        if acc.jump.from == none or open > acc.open { { jump: j, open } } else { acc }
    })
    best.jump
}

hint_text : Model -> Str
hint_text = |model| {
    best = best_hint(model)
    if best.from == none { "" } else { "Hint: jump ${spot(best.from)} ${spot(best.to)}" }
}

## Buy a hint: select and name the best jump, charge escalating debt, and
## stop at the per-run cap. Re-asking on the same board charges again.
hinted : Model -> Model
hinted = |model| {
    best = best_hint(model)
    if over(model) {
        suffix = if won(model) { " or next" } else { "" }
        fail(model, "no hints once the game is over - undo, reset${suffix}")
    } else if model.hints >= hint_cap {
        fail(model, "hint cap reached (${hint_cap.to_str()} per run, debt ${model.debt.to_str()}) - undo or reset; debt carries over")
    } else if best.from == none {
        fail(model, "no jumps left to hint - undo or reset")
    } else {
        cost = hint_cost(model.hints)
        { ..model, selected: best.from, hint: hint_text(model), hints: model.hints + 1, debt: model.debt + cost, notice: "NOTICE: hint ${(model.hints + 1).to_str()} of ${hint_cap.to_str()} used - debt +${cost.to_str()} (total ${(model.debt + cost).to_str()})" }
    }
}

## ---- moves -------------------------------------------------------------------

## Every Buttons label is one of these commands verbatim. Junk, unknown
## and extra-argument input is a loud ERROR and changes nothing else;
## `next` is earned by a WIN only, and there is no seed-shopping `new`.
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
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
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
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    argc = List.len(args)
    if command == "" {
        fail(model, "empty command - use a Buttons command exactly as shown")
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if model.quit == 1 {
        if command == "resume" and argc == 1 {
            { ..model, quit: 0, notice: "NOTICE: resumed - hint debt ${model.debt.to_str()} and attempts ${model.attempts.to_str()} unchanged" }
        } else if command == "reset" and argc == 1 {
            restart(model)
        } else if command == "resume" or command == "reset" {
            fail(model, "extra arguments - use exactly resume or reset")
        } else {
            fail(model, "you quit this board - resume or reset; hint debt and attempts carry over either way")
        }
    } else if command == "jump" {
        if argc != 3 {
            fail(model, "usage: jump <row,col> <row,col>")
        } else if over(model) {
            suffix = if won(model) { ", next" } else { "" }
            fail(model, "the game is over - use a Buttons command (undo, reset${suffix})")
        } else {
            try_jump(model, List.get(args, 1) ?? "", List.get(args, 2) ?? "")
        }
    } else if command == "select" {
        if argc != 2 {
            fail(model, "usage: select <row,col>")
        } else {
            try_select(model, List.get(args, 1) ?? "")
        }
    } else if command == "deselect" {
        if argc != 1 {
            fail(model, "extra arguments - use exactly deselect")
        } else if model.selected == none {
            fail(model, "nothing is selected to deselect")
        } else {
            { ..model, selected: none, hint: "", notice: "" }
        }
    } else if command == "hint" {
        if argc != 1 { fail(model, "extra arguments - use exactly hint") } else { hinted(model) }
    } else if command == "undo" {
        if argc != 1 {
            fail(model, "extra arguments - use exactly undo")
        } else if List.is_empty(model.history) {
            fail(model, "nothing to undo yet")
        } else {
            undo(model)
        }
    } else if command == "reset" {
        if argc != 1 {
            fail(model, "extra arguments - use exactly reset")
        } else if List.is_empty(model.history) {
            fail(model, "nothing to reset yet - make a jump first")
        } else {
            restart(model)
        }
    } else if command == "next" {
        if argc != 1 {
            fail(model, "extra arguments - use exactly next")
        } else if !(over(model)) {
            fail(model, "next is locked - WIN by finishing with 5 pegs or fewer first (${peg_count(model).to_str()} pegs, ${List.len(all_jumps(model)).to_str()} jumps left)")
        } else if !(won(model)) {
            fail(model, "next is locked - ${peg_count(model).to_str()} pegs is a LOSE; reset retries this seed or undo to backtrack")
        } else {
            next_board(model)
        }
    } else if command == "quit" {
        if argc != 1 {
            fail(model, "extra arguments - use exactly quit")
        } else {
            { ..model, quit: 1, notice: "NOTICE: quit - resume returns to this board, reset retries the seed; hint debt ${model.debt.to_str()} and attempts ${model.attempts.to_str()} carry over" }
        }
    } else if command == "resume" {
        fail(model, "you have not quit - nothing to resume")
    } else if command == "new" {
        fail(model, "new is not available - the seed is set when the run starts and next must be earned by winning")
    } else {
        fail(model, "unknown command - use a Buttons command exactly as shown")
    }
}

## A text jump, with a loud reason when it is not legal here.
try_jump : Model, Str, Str -> Model
try_jump = |model, from_text, to_text| {
    from = cell_arg(from_text)
    to = cell_arg(to_text)
    if from == none or to == none {
        fail(model, "jump needs two on-board row,col holes, like jump 4,2 4,4")
    } else {
        match jump_between(from, to) {
            Ok(j) =>
                if legal(model, j) {
                    jump_move(model, from, to)
                } else {
                    fail(model, "jump ${spot(from)} ${spot(to)} is not legal here - a peg must jump over a neighbouring peg into an empty hole")
                }
            Err(_) => fail(model, "jump ${spot(from)} ${spot(to)} is not a jump - the holes must be two apart in a row or column")
        }
    }
}

## Select a peg that can jump (the button-only path: select, then jump).
try_select : Model, Str -> Model
try_select = |model, text| {
    i = cell_arg(text)
    if i == none {
        fail(model, "select needs an on-board row,col hole, like select 4,2")
    } else if i == model.selected {
        fail(model, "that peg is already selected - jump, deselect, or select another peg")
    } else if peg_at(model, i) and !(List.is_empty(jumps_from(model, i))) {
        { ..model, selected: i, hint: "", notice: "" }
    } else {
        fail(model, "select needs a peg with a legal jump - that hole has none")
    }
}

## Make a legal jump and record it in canonical form.
jump_move : Model, U64, U64 -> Model
jump_move = |model, from, to| match jump_between(from, to) {
    Ok(j) =>
        if legal(model, j) {
            pegs = List.map_with_index(model.pegs, |p, i| if i == j.from or i == j.over { Bool.False } else if i == j.to { Bool.True } else { p })
            { ..model, pegs, selected: none, hint: "", notice: "", history: List.append(model.history, "jump ${spot(from)} ${spot(to)}") }
        } else {
            model
        }
    Err(_) => model
}

## Undo replays from a fresh deal carrying the run's debt/attempts/level,
## so backtracking never refunds a hint.
undo : Model -> Model
undo = |model| {
    if List.is_empty(model.history) {
        model
    } else {
        replay(carry(model, deal(model.seed)), List.drop_last(model.history, 1))
    }
}

replay : Model, List(Str) -> Model
replay = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## A 1-based `row,col` on the board as a cell index, or 49 when invalid.
cell_arg : Str -> U64
cell_arg = |text| {
    parts = Str.split_on(text, ",")
    r = coord(List.get(parts, 0) ?? "")
    c = coord(List.get(parts, 1) ?? "")
    i = r * side + c
    if List.len(parts) != 2 or r >= side or c >= side or !(on_board(i)) { none } else { i }
}

coord : Str -> U64
coord = |text| match U64.from_str(text) {
    Ok(v) => if v >= 1 and v <= side { v - 1 } else { side }
    Err(_) => side
}

spot : U64 -> Str
spot = |i| "${(i / side + 1).to_str()},${(i % side + 1).to_str()}"

## A primary click on a peg that can jump selects it, and a click on one of
## its target holes makes the jump; clicking the selected peg again
## deselects it. A secondary click anywhere undoes the last jump. x is the
## column and y the row, both 0-based. Non-click pointer events (presses)
## are filtered silently; a real click that does nothing is a loud ERROR.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        button = tap.button
        valid = tap.release and tap.is_click and (button == "primary" or button == "secondary")
        x = tap.x
        y = tap.y
        if !valid {
            model
        } else if button == "secondary" {
            update(model, 0, "undo")
        } else if y >= side {
            # The pointer button row under the board, one 7-wide band per
            # command: undo, hint, next, reset. Each band routes through
            # the text command, so gating, debt and errors all apply;
            # clicks past the row are an ERROR, never a reset.
            if x <= 6 { update(model, 0, "undo") }
            else if x <= 13 { update(model, 0, "hint") }
            else if x <= 20 { update(model, 0, "next") }
            else if x <= 27 { update(model, 0, "reset") }
            else { fail(model, "that click is past the button row - nothing happened") }
        } else if x >= side or !(on_board(y * side + x)) {
            fail(model, "that click is off the board - nothing happened")
        } else {
            pointer_at(model, y * side + x)
        }
    }
    Err(_) => fail(model, "malformed pointer event - nothing happened")
}

pointer_at : Model, U64 -> Model
pointer_at = |model, i| {
    if model.quit == 1 {
        fail(model, "you quit this board - resume or reset; hint debt and attempts carry over either way")
    } else if i == model.selected {
        { ..model, selected: none, hint: "", notice: "" }
    } else if peg_at(model, i) and !(List.is_empty(jumps_from(model, i))) {
        { ..model, selected: i, hint: "", notice: "" }
    } else if model.selected != none {
        match jump_between(model.selected, i) {
            Ok(j) =>
                if legal(model, j) {
                    jump_move(model, model.selected, i)
                } else {
                    fail(model, "that hole is not a landing for the selected peg - click a + hole")
                }
            Err(_) => fail(model, "that hole is not a landing for the selected peg - click a + hole")
        }
    } else {
        fail(model, "that peg has no jump - select a peg that can jump over a neighbour into an empty hole")
    }
}

## ---- views -------------------------------------------------------------------

## Pegs are `o`, empty holes `.`, the selected peg `@`, and the holes it can
## jump into `+`.
cell_char : Model, U64 -> Str
cell_char = |model, i| {
    landings = if model.selected == none { [] } else { List.map(jumps_from(model, model.selected), |j| j.to) }
    if !(on_board(i)) {
        " "
    } else if i == model.selected {
        "@"
    } else if List.contains(landings, i) {
        "+"
    } else if peg_at(model, i) {
        "o"
    } else {
        "."
    }
}

board_rows : Model -> List(Str)
board_rows = |model| List.map(RocList.range(0, side), |r| Str.join_with(List.map(RocList.range(0, side), |c| cell_char(model, r * side + c)), ""))

## Pegs with at least one legal jump, in reading order.
jump_sources : Model -> List(U64)
jump_sources = |model| List.fold(all_jumps(model), [], |acc, j| if List.contains(acc, j.from) { acc } else { List.append(acc, j.from) })

## The live commands for this exact state, each one a string the parser
## accepts verbatim: select a peg, then its jump buttons appear, so
## button-only play can win and lose. Dead commands are never offered:
## no undo/reset before a jump, no hint past the cap or after the end,
## no next until a WIN earns it.
buttons : Model -> List(Str)
buttons = |model| {
    if model.quit == 1 {
        ["resume", "reset"]
    } else if over(model) {
        List.concat(
            if won(model) { ["next"] } else { [] },
            List.concat(if List.is_empty(model.history) { [] } else { ["reset", "undo"] }, ["quit"]),
        )
    } else {
        landings = if model.selected == none { [] } else { List.map(jumps_from(model, model.selected), |j| "jump ${spot(j.from)} ${spot(j.to)}") }
        selects = List.map(List.keep_if(jump_sources(model), |i| i != model.selected), |i| "select ${spot(i)}")
        extras = List.concat(
            if model.hints < hint_cap { ["hint"] } else { [] },
            List.concat(
                if List.is_empty(model.history) { [] } else { ["undo", "reset"] },
                List.concat(if model.selected == none { [] } else { ["deselect"] }, ["quit"]),
            ),
        )
        List.concat(landings, List.concat(selects, extras))
    }
}

buttons_line : Model -> Str
buttons_line = |model| "Buttons: ${Str.join_with(List.map(buttons(model), |b| "[${b}]"), " ")}"

view : Model -> Str
view = |model| {
    numbers = "    ${Str.join_with(List.map(RocList.range(0, side), |c| " ${(c + 1).to_str()}"), "")}"
    line = |r| "${(r + 1).to_str()}   ${Str.join_with(List.map(RocList.range(0, side), |c| " ${cell_char(model, r * side + c)}"), "")}"
    title = "PEG SOLITAIRE level=${(model.level + 1).to_str()} seed=${model.seed.to_str()} start=${spot(model.start)}"
    status =
        if model.quit == 1 {
            "QUIT - pegs ${peg_count(model).to_str()} - moves ${List.len(model.history).to_str()} - score ${score(model).to_str()} - debt ${model.debt.to_str()} - attempts ${model.attempts.to_str()}"
        } else if over(model) {
            outcome = if won(model) { "WIN" } else { "LOSE" }
            "GAME OVER: ${outcome} - ${tier(model)} - grade ${grade(model)} - score ${score(model).to_str()} - debt ${model.debt.to_str()} - attempts ${model.attempts.to_str()}"
        } else {
            hints_left = if model.hints >= hint_cap { 0 } else { hint_cap - model.hints }
            "Score ${score(model).to_str()} - pegs ${peg_count(model).to_str()} - jumps ${List.len(all_jumps(model)).to_str()} - moves ${List.len(model.history).to_str()} - hints left ${hints_left.to_str()} - debt ${model.debt.to_str()} - attempts ${model.attempts.to_str()}"
        }
    help =
        if model.quit == 1 {
            "Quit: resume returns to this board; reset retries the seed. Hint debt and attempts carry over."
        } else if over(model) and won(model) {
            "Won: next deals the next seed/start hole at the next level; reset retries this seed, undo backtracks."
        } else if over(model) {
            "Lost: reset retries this seed (attempts and hint debt carry over), or undo to backtrack. Next stays locked."
        } else {
            "Select a peg that can jump, then jump over a neighbour into the empty hole beyond. Type a Buttons command exactly as shown."
        }
    warn = warning(model)
    danger =
        if warn == "" {
            "DANGER: none yet - stranded pegs cannot jump, so keep a route to the centre open."
        } else if Str.contains(warn, "DANGER:") {
            warn
        } else {
            "DANGER: ${warn}"
        }
    notes = List.concat(
        if model.notice == "" { [] } else { [model.notice] },
        if model.hint == "" { [] } else { [model.hint] },
    )
    tail = List.concat([status], List.concat(notes, [goal_line, danger, help, buttons_line(model)]))
    Str.join_with(List.concat(List.concat([title, numbers], List.map(RocList.range(0, side), line)), tail), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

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
id_raw_records = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("peg-solitaire") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "start", value: RocJson.String(spot(model.start)) },
        { key: "board", value: RocJson.from_strings(board_rows(model)) },
        { key: "pegs", value: RocJson.Number(peg_count(model).to_str()) },
        { key: "jumps", value: RocJson.Number(List.len(all_jumps(model)).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "over", value: RocJson.Bool(over(model)) },
        { key: "perfect", value: RocJson.Bool(over(model) and perfect(model)) },
        { key: "tier", value: RocJson.String(tier(model)) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "level", value: RocJson.Number((model.level + 1).to_str()) },
        { key: "hints_used", value: RocJson.Number(model.hints.to_str()) },
        { key: "hints_left", value: RocJson.Number((if model.hints >= hint_cap { 0 } else { hint_cap - model.hints }).to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "attempts", value: RocJson.Number(model.attempts.to_str()) },
        { key: "quit", value: RocJson.Bool(model.quit == 1) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "warning", value: RocJson.String(warning(model)) },
        { key: "next_earned", value: RocJson.Bool(won(model)) },
        { key: "next_seed", value: RocJson.Number((next_board(model).seed).to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("peg-solitaire") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if !(over(model)) { "in_progress" } else if won(model) { "won" } else { "lost" }) },
                { key: "summary", value: RocJson.String(tier(model)) },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed fixes the start, the history replays
## the jumps, and the board and selection are kept as checks. The run
## fields (hints/debt/attempts/level/quit/notice) are additive and omitted
## at their default/zero values, so a legacy snapshot encodes
## byte-identically and old snapshot strings still restore.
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
id_raw_snapshot = |model| {
    base = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "hint", value: RocJson.String(model.hint) },
        { key: "board", value: RocJson.from_strings(board_rows({ ..model, selected: none })) },
    ]
    extras = List.concat(
        if model.hints > 0 {
            [
                { key: "hints", value: RocJson.Number(model.hints.to_str()) },
                { key: "debt", value: RocJson.Number(model.debt.to_str()) },
            ]
        } else {
            []
        },
        List.concat(
            if model.attempts > 0 { [{ key: "attempts", value: RocJson.Number(model.attempts.to_str()) }] } else { [] },
            List.concat(
                if model.level > 0 { [{ key: "level", value: RocJson.Number(model.level.to_str()) }] } else { [] },
                List.concat(
                    if model.quit > 0 { [{ key: "quit", value: RocJson.Number(model.quit.to_str()) }] } else { [] },
                    if model.notice == "" { [] } else { [{ key: "notice", value: RocJson.String(model.notice) }] },
                ),
            ),
        ),
    )
    RocJson.encode_or(RocJson.Object(List.concat(base, extras)), "{}")
}

## Re-deal and replay, validating to reachable-state bounds: history must
## be canonical jumps that each apply and reproduce the board, the
## selection must be a peg with a jump, a stored hint must be exactly the
## hint this board would sell (and paid for: hints/debt must agree), and
## attempts/level/quit/notice must be in range. Anything else restores a
## fresh seed-zero game. Missing additive fields are the legacy defaults.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !(RocJson.has_number_u64(doc, "seed")) or !(RocJson.has_number_u64(doc, "selected")) {
            init(0)
        } else {
            history = RocJson.get_strings_or(doc, "history", [])
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0))
            replayed = List.fold(history, { model: base, ok: Bool.True }, |acc, move| {
                next = update(acc.model, 0, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            sel = RocJson.get_number_u64_or(doc, "selected", 0)
            sel_ok = sel == none or (sel < 49 and peg_at(m, sel) and !(List.is_empty(jumps_from(m, sel))))
            hints = RocJson.get_number_u64_or(doc, "hints", 0)
            debt = RocJson.get_number_u64_or(doc, "debt", 0)
            attempts = RocJson.get_number_u64_or(doc, "attempts", 0)
            level = RocJson.get_number_u64_or(doc, "level", 0)
            quit = RocJson.get_number_u64_or(doc, "quit", 0)
            notice = RocJson.get_string_or(doc, "notice", "")
            notice_head = List.get(Str.split_on(notice, ": "), 0) ?? ""
            notice_ok = notice == "" or notice_head == "ERROR" or notice_head == "NOTICE"
            hint = RocJson.get_string_or(doc, "hint", "")
            hint_ok = hint == "" or (hints > 0 and hint == hint_text(m) and sel == best_hint(m).from)
            meta_ok = hints <= hint_cap and debt == debt_for(hints) and attempts <= 10000 and level <= 10000 and quit <= 1 and notice_ok and hint_ok
            if replayed.ok and m.history == history and sel_ok and meta_ok and RocJson.get_strings_or(doc, "board", []) == board_rows(m) {
                { ..m, selected: sel, hint, hints, debt, attempts, level, quit, notice }
            } else {
                init(0)
            }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

## ---- deterministic test oracle -------------------------------------------------

## A 31-jump solution from the centre start that ends with one peg in the
## centre (found by an exhaustive search).
solution : List(Str)
solution = List.map(Str.split_on("4,2-4,4 2,3-4,3 3,5-3,3 1,5-3,5 4,5-2,5 3,2-3,4 6,5-4,5 5,7-5,5 4,5-6,5 7,5-5,5 5,4-5,6 1,3-1,5 1,5-3,5 3,5-3,3 5,2-5,4 5,4-3,4 7,3-5,3 3,4-3,2 3,7-5,7 5,7-5,5 3,6-5,6 5,6-5,4 5,4-5,2 5,1-5,3 7,4-5,4 5,4-5,2 3,1-5,1 5,1-5,3 5,3-3,3 3,2-3,4 2,4-4,4", " "), |pair| "jump ${Str.join_with(Str.split_on(pair, "-"), " ")}")

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Button-only play: select the jumping peg, then press its jump button.
button_play : Model, List(Str) -> Model
button_play = |model, moves| List.fold(moves, model, |m, move| {
    parts = Str.split_on(move, " ")
    from = List.get(parts, 1) ?? "0,0"
    update(update(m, 0, "select ${from}"), 0, move)
})

## The board has 33 holes and starts with 32 pegs; the seed picks the
## empty hole.
expect List.len(holes) == 33 and List.len(List.keep_if(RocList.range(0, 49), on_board)) == 33
expect peg_count(init(0)) == 32 and !(peg_at(init(0), centre)) and init(0).start == centre
expect init(33) == deal(33) and init(33).start == centre and init(1).start == 2 and init(32).start == 46
expect List.all(RocList.range(0, 33), |s| peg_count(deal(s)) == 32 and !(peg_at(deal(s), deal(s).start)))
expect deal(7) == deal(7)

## From the centre start exactly four jumps are open, all into the centre.
expect {
    js = all_jumps(init(0))
    List.len(js) == 4 and List.all(js, |j| j.to == centre)
}

## Illegal/junk moves are a loud ERROR and change nothing but the notice;
## a non-click pointer event is filtered silently.
expect {
    g = init(0)
    List.all(
        ["jump 4,4 4,2", "jump 4,1 4,4", "jump 1,1 1,3", "jump 4,2 4,4 x", "jump 2,4 4,6", "jump 0,4 2,4", "jump 4,6 4,4,", "undo", "reset", "new x", "new 5", "next", "hint x", "quit x", "select 1,1", "select 4,4", "deselect", "resume", "", "fly"],
        |bad| {
            after = update(g, 0, bad)
            after.pegs == g.pegs and after.history == g.history and after.selected == g.selected and Str.contains(after.notice, "ERROR:")
        },
    )
    and update(g, 0, "{\"type\":\"pointer\"}") == g
}

## A jump moves the peg, removes the jumped peg, and undo takes it back.
expect {
    g = init(0)
    a = update(g, 0, "jump 4,2 4,4")
    b = update(a, 0, "jump 2,3 4,3")
    peg_count(a) == 31
    and peg_at(a, centre)
    and !(peg_at(a, 22))
    and !(peg_at(a, 23))
    and a.history == ["jump 4,2 4,4"]
    and update(a, 0, "JUMP 4,2 4,4").pegs == a.pegs
    and Str.contains(update(a, 0, "JUMP 4,2 4,4").notice, "ERROR:")
    and undo(b) == a
    and undo(a) == g
    and update(b, 0, "reset").pegs == g.pegs
    and update(b, 0, "reset").attempts == 1
    and update(b, 0, "reset").seed == 0
}

## The solution ends with one peg in the centre: a perfect finish, and no
## move is accepted after it.
expect {
    done = play(init(0), solution)
    List.len(done.history) == 31
    and peg_count(done) == 1
    and over(done)
    and perfect(done)
    and tier(done) == "perfect: one peg in the centre"
    and grade(done) == "S"
    and score(done) == 8100
    and Str.contains(records(done), "\"outcome\":\"won\"")
    and Str.contains(records(done), "\"next_earned\":true")
    and Str.contains(view(done), "GAME OVER: WIN")
    and Str.contains(view(done), "grade S")
    and Str.contains(view(done), "Buttons: [next] [reset] [undo] [quit]")
}

## Pointer: select a peg that can jump, see its landings, jump by clicking a
## target, deselect, and undo with a secondary click.
expect {
    g = init(0)
    a = update(g, 0, Pointer.click("primary", 1, 3))
    b = update(a, 0, Pointer.click("primary", 3, 3))
    c = update(a, 0, Pointer.click("primary", 1, 3))
    d = update(b, 0, Pointer.click("secondary", 0, 0))
    a.selected == 22
    and List.get(board_rows(a), 3) == Ok("o@o+ooo")
    and b == update(g, 0, "jump 4,2 4,4")
    and c.selected == none
    and d == g
    and update(g, 0, Pointer.click("primary", 0, 0)).pegs == g.pegs
    and Str.contains(update(g, 0, Pointer.click("primary", 0, 0)).notice, "ERROR:")
    and Str.contains(update(g, 0, Pointer.click("primary", 3, 0)).notice, "ERROR:")
    and Str.contains(update(g, 0, Pointer.click("primary", 7, 3)).notice, "ERROR:")
    and update(a, 0, Pointer.click("primary", 3, 3)).selected == none
}

## Mid-game: jumps remain, so the game is not over.
expect {
    stuck = play(init(0), ["jump 4,2 4,4", "jump 4,5 4,3", "jump 4,7 4,5"])
    peg_count(stuck) == 29 and !(over(stuck))
}

## Snapshot and restore round-trip at every step, selection included, and a
## restored game finishes the same way.
expect {
    g = init(0)
    steps = List.fold(solution, [g], |acc, move| List.append(acc, update(List.last(acc) ?? g, 0, move)))
    picked = update(g, 0, Pointer.click("primary", 1, 3))
    List.all(steps, |s| restore(snapshot(s)) == s) and restore(snapshot(picked)) == picked
}
expect {
    half = play(init(0), List.take_first(solution, 15))
    rest = List.drop_first(solution, 15)
    play(restore(snapshot(half)), rest) == play(half, rest)
}
expect restore("not json") == init(0)
expect {
    g = update(init(5), 0, "undo")
    tampered = Str.join_with(Str.split_on(snapshot(play(init(0), List.take_first(solution, 1))), "\"selected\":49"), "\"selected\":0")
    restore(tampered) == init(0) and restore(snapshot(g)) == g
}
expect Str.contains(view(init(0)), "PEG SOLITAIRE level=1 seed=0 start=4,4")
expect Str.contains(records(init(0)), "\"jumps\":4")

# Arcade score, hint and buttons (lane QS).
expect score(init(0)) == 0
expect score(play(init(0), ["jump 4,2 4,4"])) == 100
expect {
    h = update(init(0), 0, "hint")
    h.hint == "Hint: jump 2,4 4,4" and h.selected == 10 and h.hints == 1 and h.debt == 100
    and !(List.is_empty(jumps_from(h, h.selected)))
}
expect restore(snapshot(update(init(0), 0, "hint"))) == update(init(0), 0, "hint")
expect Str.contains(view(init(0)), "Buttons: [select 2,4] [select 4,2] [select 4,6] [select 6,4] [hint] [quit]")

# Second pass (lane UZ): goal/grade, DANGER and dead-end feedback, next
# board, bounded button row, stale-hint clearing, play to completion.
expect Str.contains(view(init(0)), "GOAL: finish with 1 peg in the centre")
expect Str.contains(view(init(0)), "DANGER: none yet")
expect warning(init(0)) == "" and Str.contains(records(init(0)), "\"next_seed\":1")
expect Str.contains(records(init(0)), "\"next_earned\":false")
expect {
    locked = update(init(0), 0, "next")
    locked.seed == 0 and locked.history == [] and Str.contains(locked.notice, "ERROR: next is locked")
    and update(init(32), 0, "next").seed == 32
}
expect {
    done = play(init(0), solution)
    back = update(done, 0, "undo")
    warning(done) == ""
    and peg_count(back) == 2 and !(over(back))
    and update(back, 0, "jump 2,4 4,4") == done
    and update(done, 0, "next").seed == 1
    and update(done, 0, "next").level == 1
    and update(done, 0, "next").start == 2
    and update(done, 0, "next").history == []
    and update(done, 0, "reset").seed == 0
    and update(done, 0, "reset").attempts == 1
    and peg_count(update(done, 0, "reset")) == 32
}
expect {
    # Six jumps that strand 26 pegs: a real dead end, with guidance out.
    dead = play(init(0), ["jump 4,2 4,4", "jump 4,5 4,3", "jump 2,4 4,4", "jump 5,4 3,4", "jump 7,4 5,4", "jump 4,7 4,5"])
    over(dead) and peg_count(dead) == 26 and score(dead) == 600
    and grade(dead) == "F"
    and Str.contains(view(dead), "GAME OVER: LOSE")
    and Str.contains(view(dead), "No moves left")
    and Str.contains(view(dead), "Buttons: [reset] [undo] [quit]")
    and Str.contains(records(dead), "No moves left")
    and Str.contains(records(dead), "\"outcome\":\"lost\"")
    and !(over(update(dead, 0, "undo")))
    and update(dead, 0, "next").seed == 0
    and Str.contains(update(dead, 0, "next").notice, "ERROR: next is locked")
    and update(dead, 0, "reset").seed == 0
    and update(dead, 0, "reset").attempts == 1
    and restore(snapshot(dead)) == dead
}
expect {
    # Nineteen jumps leaving 13 pegs and exactly one jump: DANGER.
    tight = play(init(0), ["jump 4,2 4,4", "jump 6,3 4,3", "jump 6,5 6,3", "jump 4,4 6,4", "jump 5,6 5,4", "jump 6,4 4,4", "jump 5,1 5,3", "jump 4,4 4,2", "jump 2,4 4,4", "jump 6,3 4,3", "jump 3,1 5,1", "jump 4,3 4,1", "jump 3,6 5,6", "jump 3,5 5,5", "jump 2,3 4,3", "jump 5,1 3,1", "jump 5,6 5,4", "jump 4,4 4,2", "jump 3,1 3,3"])
    peg_count(tight) == 13 and List.len(all_jumps(tight)) == 1
    and Str.contains(warning(tight), "DANGER: only 1 jump left")
    and Str.contains(view(tight), "DANGER")
}
expect {
    g = play(init(0), ["jump 4,2 4,4"])
    # Pointer bands route through the text commands: next is locked at the
    # start, reset counts an attempt, past-the-row is a loud ERROR.
    update(init(0), 0, Pointer.click("primary", 14, 7)).seed == 0
    and Str.contains(update(init(0), 0, Pointer.click("primary", 14, 7)).notice, "ERROR: next is locked")
    and update(g, 0, Pointer.click("primary", 21, 7)).attempts == 1
    and peg_count(update(g, 0, Pointer.click("primary", 21, 7))) == 32
    and update(g, 0, Pointer.click("primary", 28, 7)).pegs == g.pegs
    and Str.contains(update(g, 0, Pointer.click("primary", 28, 7)).notice, "ERROR:")
    and update(g, 0, Pointer.click("primary", 0, 7)) == init(0)
    and update(init(0), 0, Pointer.click("primary", 7, 7)).selected != none
    and update(init(0), 0, Pointer.click("primary", 7, 7)).debt == 100
}
expect {
    h = update(init(0), 0, "hint")
    off = update(h, 0, Pointer.click("primary", h.selected % side, h.selected / side))
    off.selected == none and off.hint == ""
}

# Third pass (lane ZR): verbatim state-aware Buttons, capped hint debt,
# earned next, quit/resume, grades, junk and forged-snapshot regression.
expect {
    sel = update(init(0), 0, "select 4,2")
    g = update(sel, 0, "jump 4,2 4,4")
    sel.selected == 22
    and Str.contains(view(sel), "Buttons: [jump 4,2 4,4] [select 2,4] [select 4,6] [select 6,4] [hint] [deselect] [quit]")
    and Str.contains(view(g), "Buttons: [select 2,3] [select 4,5] [select 6,3] [hint] [undo] [reset] [quit]")
    and update(sel, 0, "deselect").selected == none
    and Str.contains(update(sel, 0, "select 4,2").notice, "ERROR:")
    and !(Str.contains(view(init(0)), "[next]"))
    and !(Str.contains(view(init(0)), "[undo]"))
    and !(Str.contains(view(init(0)), "Hint: jump"))
    and !(Str.contains(records(init(0)), "Hint: jump"))
}
expect {
    # Every offered button is a live command the parser accepts verbatim.
    done = play(init(0), solution)
    dead = play(init(0), ["jump 4,2 4,4", "jump 4,5 4,3", "jump 2,4 4,4", "jump 5,4 3,4", "jump 7,4 5,4", "jump 4,7 4,5"])
    states = [init(0), update(init(0), 0, "select 4,2"), play(init(0), ["jump 4,2 4,4"]), done, dead, update(done, 0, "quit")]
    List.all(states, |m| List.all(buttons(m), |b| !(Str.contains(update(m, 0, b).notice, "ERROR:"))))
    and List.all(states, |m| Str.contains(view(m), "GOAL:") and Str.contains(view(m), "DANGER") and Str.contains(view(m), "Buttons:"))
}
expect {
    # Button-only play (select, then the offered jump) wins and loses.
    win = button_play(init(0), solution)
    lose_seq = ["jump 4,2 4,4", "jump 4,5 4,3", "jump 2,4 4,4", "jump 5,4 3,4", "jump 7,4 5,4", "jump 4,7 4,5"]
    lose = button_play(init(0), lose_seq)
    perfect(win) and grade(win) == "S"
    and over(lose) and peg_count(lose) == 26 and grade(lose) == "F"
    and Str.contains(view(lose), "GAME OVER: LOSE")
    and !(Str.contains(view(lose), "[next]"))
}
expect {
    # Hints cap at 5 with escalating debt; re-asking charges again.
    h5 = List.fold(RocList.range(0, 5), init(0), |m, _n| update(m, 0, "hint"))
    sixth = update(h5, 0, "hint")
    h5.hints == 5 and h5.debt == 1500
    and sixth.hints == 5 and sixth.debt == 1500
    and Str.contains(sixth.notice, "ERROR: hint cap reached")
    and !(Str.contains(view(h5), "[hint]"))
    and Str.contains(update(play(init(0), solution), 0, "hint").notice, "ERROR:")
}
expect {
    # Debt and attempts survive undo, reset, quit/resume and restore.
    h2 = update(update(init(0), 0, "hint"), 0, "hint")
    a = update(h2, 0, "jump 2,4 4,4")
    r = update(a, 0, "reset")
    q = update(r, 0, "quit")
    h2.debt == 300 and a.debt == 300 and peg_count(a) == 31
    and update(a, 0, "undo").debt == 300 and update(a, 0, "undo").hints == 2
    and r.debt == 300 and r.hints == 2 and r.attempts == 1 and peg_count(r) == 32
    and update(q, 0, "resume").debt == 300 and update(q, 0, "resume").attempts == 1
    and restore(snapshot(q)) == q
    and !(Str.contains(records(h2), "Hint: jump"))
}
expect {
    # One paid hint still finishes perfect, but grade S becomes A.
    done = play(update(init(0), 0, "hint"), solution)
    perfect(done) and grade(done) == "A" and score(done) == 8000 and done.debt == 100
}
expect {
    # Quit locks the board; resume returns, reset retries, debt survives.
    g = play(init(0), ["jump 4,2 4,4"])
    q = update(g, 0, "quit")
    q.quit == 1
    and Str.contains(view(q), "QUIT")
    and Str.contains(view(q), "Buttons: [resume] [reset]")
    and update(q, 0, "jump 2,3 4,3").pegs == g.pegs
    and Str.contains(update(q, 0, "jump 2,3 4,3").notice, "ERROR:")
    and Str.contains(update(q, 0, "next").notice, "ERROR:")
    and update(q, 0, "resume").pegs == g.pegs
    and update(q, 0, "resume").history == g.history
    and update(q, 0, "reset").attempts == 1
    and update(q, 0, "reset").quit == 0
    and peg_count(update(q, 0, "reset")) == 32
}
expect {
    # A non-perfect WIN (4 pegs, grade C) earns next; the level rises,
    # scores multiply, and hint debt carries into the next level.
    seq = ["jump 2,4 4,4", "jump 3,6 3,4", "jump 5,6 3,6", "jump 5,4 5,6", "jump 7,5 5,5", "jump 7,3 7,5", "jump 5,2 5,4", "jump 3,3 5,3", "jump 1,3 3,3", "jump 5,4 7,4", "jump 5,6 5,4", "jump 3,3 3,5", "jump 3,6 3,4", "jump 1,5 3,5", "jump 3,1 3,3", "jump 5,4 5,2", "jump 4,1 4,3", "jump 7,5 7,3", "jump 7,3 5,3", "jump 5,2 5,4", "jump 3,3 5,3", "jump 5,4 5,2", "jump 5,1 5,3", "jump 4,5 4,3", "jump 4,3 6,3", "jump 3,4 3,6", "jump 3,7 3,5", "jump 5,7 3,7"]
    w = play(update(init(0), 0, "hint"), seq)
    nxt = update(w, 0, "next")
    over(w) and peg_count(w) == 4 and won(w) and grade(w) == "C" and score(w) == 3200
    and Str.contains(view(w), "GAME OVER: WIN")
    and nxt.seed == 1 and nxt.level == 1 and nxt.attempts == 0 and nxt.debt == 100 and nxt.hints == 1
    and Str.contains(view(nxt), "level=2")
    and score(update(nxt, 0, "jump 1,5 1,3")) == 100
}
expect {
    # Every grade band is reachable: isolated pegs cannot jump.
    cells = [2, 4, 14, 20, 28, 34, 44, 46, 24, 16]
    mk = |n| { ..init(0), pegs: List.map(RocList.range(0, 49), |i| List.contains(List.take_first(cells, n), i)) }
    List.all(RocList.range(1, 11), |n| over(mk(n)))
    and grade(mk(1)) == "A" and grade(mk(3)) == "B" and grade(mk(5)) == "C"
    and grade(mk(9)) == "D" and grade(mk(10)) == "F"
    and won(mk(5)) and !(won(mk(9)))
}
expect {
    # Junk mid-game: loud ERROR, zero state change beyond the notice.
    g = play(init(0), ["jump 4,2 4,4"])
    List.all(
        ["jump 4,2", "jump 4,2 4,4 extra", "hint now", "next please", "new 3", "fly", "select 1,1", "select 4,1", "undo x", "reset x", "quit x", ""],
        |bad| {
            after = update(g, 0, bad)
            after.pegs == g.pegs and after.history == g.history and after.selected == g.selected
            and after.hints == g.hints and after.debt == g.debt and after.attempts == g.attempts
            and Str.contains(after.notice, "ERROR:")
        },
    )
}
expect {
    # Legacy snapshots encode byte-identically and still restore.
    legacy = "{\"version\":1,\"seed\":0,\"history\":[],\"selected\":49,\"hint\":\"\",\"board\":[\"  ooo  \",\"  ooo  \",\"ooooooo\",\"ooo.ooo\",\"ooooooo\",\"  ooo  \",\"  ooo  \"]}"
    snapshot(init(0)) == legacy and restore(legacy) == init(0)
}
expect {
    # Forged snapshots outside reachable bounds restore a fresh game.
    board = "[\"  ooo  \",\"  ooo  \",\"ooooooo\",\"ooo.ooo\",\"ooooooo\",\"  ooo  \",\"  ooo  \"]"
    forged = [
        "{\"version\":1,\"seed\":0,\"history\":[],\"selected\":49,\"hint\":\"\",\"board\":${board},\"hints\":1,\"debt\":0}",
        "{\"version\":1,\"seed\":0,\"history\":[],\"selected\":49,\"hint\":\"\",\"board\":${board},\"hints\":6,\"debt\":2100}",
        "{\"version\":1,\"seed\":0,\"history\":[],\"selected\":22,\"hint\":\"Hint: jump 4,2 4,4\",\"board\":${board}}",
        "{\"version\":1,\"seed\":0,\"history\":[],\"selected\":49,\"hint\":\"\",\"board\":${board},\"quit\":2}",
        "{\"version\":1,\"seed\":0,\"history\":[],\"selected\":49,\"hint\":\"\",\"board\":${board},\"attempts\":10001}",
        "{\"version\":1,\"seed\":0,\"history\":[],\"selected\":49,\"hint\":\"\",\"board\":${board},\"level\":10001}",
        "{\"version\":1,\"seed\":0,\"history\":[],\"selected\":49,\"hint\":\"\",\"board\":${board},\"notice\":\"hello\"}",
        "{\"version\":1,\"seed\":0,\"history\":[\"hint\"],\"selected\":49,\"hint\":\"\",\"board\":${board}}",
        "{\"version\":1,\"seed\":0,\"history\":[\"JUMP 4,2 4,4\"],\"selected\":49,\"hint\":\"\",\"board\":[\"  ooo  \",\"  ooo  \",\"ooooooo\",\"o..oooo\",\"ooooooo\",\"  ooo  \",\"  ooo  \"]}",
    ]
    List.all(forged, |s| restore(s) == init(0))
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
