import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList

## Peg Solitaire on the 33-hole English cross board. A peg jumps
## orthogonally over a neighbouring peg into the empty hole beyond, and the
## jumped peg is removed. The game ends when no jump is left; one peg left
## in the centre is a perfect finish. `next` deals the next start hole
## (seed + 1), and the view warns when jumps run dangerously low.
##
## Cells are row-major indices on a 7x7 square whose four 2x2 corners are
## off the board; text commands use 1-based `row,col` coordinates. The seed
## picks the hole that starts empty: seed 0 (and every multiple of 33) is
## the classic centre start, the others are the remaining holes in reading
## order.
##
## Every move is a pure transition. An illegal move (off the board, not a
## jump, no peg to jump, a full target, or any jump once none is left)
## returns the state unchanged. Undo takes back the last jump.

Model : {
    seed : U64,
    start : U64,
    pegs : List(Bool),
    selected : U64,
    history : List(Str),
    hint : Str,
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
        seed,
        start,
        pegs: List.map(RocList.range(0, 49), |i| on_board(i) and i != start),
        selected: none,
        history: [],
        hint: "",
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

## Arcade score: 100 a peg removed, plus a finish bonus by tier.
score : Model -> U64
score = |model| {
    removed = 32 - peg_count(model)
    bonus =
        if !(over(model)) { 0 }
        else if perfect(model) { 5000 }
        else if peg_count(model) == 1 { 3000 }
        else if peg_count(model) <= 3 { 1500 }
        else if peg_count(model) <= 5 { 500 }
        else { 0 }
    removed * 100 + bonus
}

goal_line : Str
goal_line = "Goal: finish with 1 peg in the centre (4,4); 2-3 pegs is excellent, 4-5 is good."

## Dead-end feedback: no moves left, every jump ending the game badly, or
## only a jump or two left while many pegs remain. Empty when play is safe
## (including a perfect or one-peg finish).
warning : Model -> Str
warning = |model| {
    js = all_jumps(model)
    n = peg_count(model)
    if List.is_empty(js) {
        if n <= 1 { "" } else { "No moves left - undo to backtrack, reset to retry this seed, or next for a new start hole." }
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

## The next board: the next seed, so the empty hole moves on from the
## centre start to the other holes in reading order and back.
next_board : Model -> Model
next_board = |model| deal(if model.seed >= 18446744073709551615 { 0 } else { model.seed + 1 })

## The jump that leaves the most jumps open, as a hint: select its peg
## and name it, so a stuck player has a way forward.
hinted : Model -> Model
hinted = |model| {
    best = List.fold(all_jumps(model), { jump: { from: none, over: none, to: none }, open: 0 }, |acc, j| {
        after = jump_move({ ..model, hint: "" }, j.from, j.to)
        open = List.len(all_jumps(after))
        if acc.jump.from == none or open > acc.open { { jump: j, open } } else { acc }
    })
    if best.jump.from == none {
        { ..model, hint: "No jumps left - undo or reset." }
    } else {
        { ..model, selected: best.jump.from, hint: "Hint: jump ${spot(best.jump.from)} ${spot(best.jump.to)}" }
    }
}

## ---- moves -------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    args = List.keep_if(Str.split_on(Str.trim(raw), " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "reset" and List.len(args) == 1 {
        if List.is_empty(model.history) { model } else { deal(model.seed) }
    } else if command == "undo" and List.len(args) == 1 {
        undo(model)
    } else if command == "hint" and List.len(args) == 1 {
        hinted(model)
    } else if command == "next" and List.len(args) == 1 {
        next_board(model)
    } else if command == "new" and List.len(args) == 2 {
        match U64.from_str(List.get(args, 1) ?? "") {
            Ok(seed) => deal(seed)
            Err(_) => model
        }
    } else if command == "" {
        model
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if command == "jump" and List.len(args) == 3 {
        jump_move(model, cell_arg(List.get(args, 1) ?? ""), cell_arg(List.get(args, 2) ?? ""))
    } else {
        model
    }
}

## Make a legal jump and record it in canonical form.
jump_move : Model, U64, U64 -> Model
jump_move = |model, from, to| match jump_between(from, to) {
    Ok(j) =>
        if legal(model, j) {
            pegs = List.map_with_index(model.pegs, |p, i| if i == j.from or i == j.over { Bool.False } else if i == j.to { Bool.True } else { p })
            { ..model, pegs, selected: none, hint: "", history: List.append(model.history, "jump ${spot(from)} ${spot(to)}") }
        } else {
            model
        }
    Err(_) => model
}

undo : Model -> Model
undo = |model| {
    if List.is_empty(model.history) {
        model
    } else {
        replay(deal(model.seed), List.drop_last(model.history, 1))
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
## deselects it. A secondary click anywhere undoes the last jump. x is the column
## and y the row, both 0-based.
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
            undo(model)
        } else if y >= side {
            # The declared button row under the board, one 7-wide band per
            # button: [Undo] [Hint] [Next] [Reset]. Clicks past the row
            # are ignored rather than resetting the game.
            if x <= 6 { undo(model) }
            else if x <= 13 { hinted(model) }
            else if x <= 20 { next_board(model) }
            else if x <= 27 {
                if List.is_empty(model.history) { model } else { deal(model.seed) }
            } else { model }
        } else if x >= side or !(on_board(y * side + x)) {
            model
        } else {
            i = y * side + x
            pointer_at(model, button, i)
        }
    }
    Err(_) => model
}

pointer_at : Model, Str, U64 -> Model
pointer_at = |model, button, i| {
        if button == "secondary" {
            undo(model)
        } else if i == model.selected {
            { ..model, selected: none, hint: "" }
        } else if peg_at(model, i) and !(List.is_empty(jumps_from(model, i))) {
            { ..model, selected: i, hint: "" }
        } else if model.selected != none {
            jump_move(model, model.selected, i)
        } else {
            model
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

view : Model -> Str
view = |model| {
    numbers = "    ${Str.join_with(List.map(RocList.range(0, side), |c| " ${(c + 1).to_str()}"), "")}"
    line = |r| "${(r + 1).to_str()}   ${Str.join_with(List.map(RocList.range(0, side), |c| " ${cell_char(model, r * side + c)}"), "")}"
    title = "PEG SOLITAIRE seed=${model.seed.to_str()} start=${spot(model.start)}"
    status =
        if over(model) {
            "GAME OVER: ${tier(model)} - score ${score(model).to_str()}"
        } else {
            "Score ${score(model).to_str()} - pegs ${peg_count(model).to_str()} - jumps ${List.len(all_jumps(model)).to_str()} - moves ${List.len(model.history).to_str()}${if model.hint == "" { "" } else { " - ${model.hint}" }}"
        }
    help = "jump <row,col> <row,col>, hint, undo, reset, next, new <seed>\n[Undo] [Hint] [Next] [Reset]"
    warn = warning(model)
    tail = List.concat(if warn == "" { [status] } else { [status, warn] }, [goal_line, help])
    Str.join_with(List.concat(List.concat([title, numbers], List.map(RocList.range(0, side), line)), tail), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |model| RocJson.encode_or(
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
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "warning", value: RocJson.String(warning(model)) },
        { key: "next_seed", value: RocJson.Number((next_board(model).seed).to_str()) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("peg-solitaire") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "outcome", value: RocJson.String(if !(over(model)) { "in_progress" } else if peg_count(model) == 1 { "won" } else { "finished" }) },
                { key: "summary", value: RocJson.String(tier(model)) },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed fixes the start, the history replays
## the jumps, and the board and selection are kept as checks.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "hint", value: RocJson.String(model.hint) },
        { key: "board", value: RocJson.from_strings(board_rows({ ..model, selected: none })) },
    ]),
    "{}",
)

## Re-deal and replay; a jump that does not apply, a board that disagrees,
## or a selection that is not a peg with a jump restores a fresh seed-zero
## game.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !(RocJson.has_number_u64(doc, "seed")) or !(RocJson.has_number_u64(doc, "selected")) {
            init(0)
        } else {
            base = deal(RocJson.get_number_u64_or(doc, "seed", 0))
            replayed = List.fold(RocJson.get_strings_or(doc, "history", []), { model: base, ok: Bool.True }, |acc, move| {
                next = update(acc.model, 0, move)
                { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 }
            })
            m = replayed.model
            sel = RocJson.get_number_u64_or(doc, "selected", 0)
            sel_ok = sel == none or (sel < 49 and peg_at(m, sel) and !(List.is_empty(jumps_from(m, sel))))
            if replayed.ok and sel_ok and RocJson.get_strings_or(doc, "board", []) == board_rows(m) { { ..m, selected: sel, hint: RocJson.get_string_or(doc, "hint", "") } } else { init(0) }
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

## Illegal moves leave the state unchanged.
expect {
    g = init(0)
    List.all(
        ["jump 4,4 4,2", "jump 4,1 4,4", "jump 1,1 1,3", "jump 4,2 4,4 x", "jump 2,4 4,6", "jump 0,4 2,4", "jump 4,6 4,4,", "undo", "reset", "new x", "fly", "{\"type\":\"pointer\"}"],
        |bad| update(g, 0, bad) == g,
    )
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
    and update(a, 0, "JUMP 4,2 4,4") == a
    and undo(b) == a
    and undo(a) == g
    and update(b, 0, "reset") == g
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
    and Str.contains(records(done), "\"outcome\":\"won\"")
    and Str.contains(view(done), "GAME OVER: perfect")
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
    and update(g, 0, Pointer.click("primary", 0, 0)) == g
    and update(g, 0, Pointer.click("primary", 3, 0)) == g
    and update(g, 0, Pointer.click("primary", 7, 3)) == g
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
expect Str.contains(view(init(0)), "PEG SOLITAIRE seed=0 start=4,4")
expect Str.contains(records(init(0)), "\"jumps\":4")

# Arcade score, hint and buttons (lane QS).
expect score(init(0)) == 0
expect score(play(init(0), ["jump 4,2 4,4"])) == 100
expect {
    h = update(init(0), 0, "hint")
    h.hint != "" and h.selected != none and !(List.is_empty(jumps_from(h, h.selected)))
}
expect restore(snapshot(update(init(0), 0, "hint"))) == update(init(0), 0, "hint")
expect Str.contains(view(init(0)), "[Undo] [Hint] [Next] [Reset]")

# Second pass (lane UZ): goal/grade, DANGER and dead-end feedback, next
# board, bounded button row, stale-hint clearing, play to completion.
expect Str.contains(view(init(0)), "Goal: finish with 1 peg in the centre")
expect warning(init(0)) == "" and Str.contains(records(init(0)), "\"next_seed\":1")
expect update(init(0), 0, "next") == init(1) and update(init(32), 0, "next").start == centre
expect {
    done = play(init(0), solution)
    back = update(done, 0, "undo")
    warning(done) == ""
    and peg_count(back) == 2 and !(over(back))
    and update(back, 0, "jump 2,4 4,4") == done
    and update(done, 0, "next") == init(1)
    and update(done, 0, "reset") == init(0)
}
expect {
    # Six jumps that strand 26 pegs: a real dead end, with guidance out.
    dead = play(init(0), ["jump 4,2 4,4", "jump 4,5 4,3", "jump 2,4 4,4", "jump 5,4 3,4", "jump 7,4 5,4", "jump 4,7 4,5"])
    over(dead) and peg_count(dead) == 26 and score(dead) == 600
    and Str.contains(view(dead), "No moves left")
    and Str.contains(records(dead), "No moves left")
    and !(over(update(dead, 0, "undo")))
    and update(dead, 0, "next") == init(1)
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
    update(init(0), 0, Pointer.click("primary", 14, 7)) == init(1)
    and update(g, 0, Pointer.click("primary", 21, 7)) == init(0)
    and update(g, 0, Pointer.click("primary", 28, 7)) == g
    and update(g, 0, Pointer.click("primary", 0, 7)) == init(0)
    and update(init(0), 0, Pointer.click("primary", 7, 7)).selected != none
}
expect {
    h = update(init(0), 0, "hint")
    off = update(h, 0, Pointer.click("primary", h.selected % side, h.selected / side))
    off.selected == none and off.hint == ""
}
