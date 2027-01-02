# Tents and Trees: put one tent beside each tree.
#
# Every tree gets its own tent on a square directly above, below, left or
# right of it. Tents never touch each other, not even corner to corner, and
# the numbers beside each row and under each column count its tents. Easy is
# 6 by 6, Normal 8 by 8 and Hard 10 by 10. Each level has a bank of twelve
# layouts with exactly one solution, and the seed picks a layout plus one of
# eight symmetries (transpose, flip rows, flip columns), which keep the rules
# and the single solution. The bank keeps each solution's tents as A, so the
# tallies and the win check come straight from it.
#
# A tally shows = once its tents are all placed and ! once it has too many. A
# tent that touches another tent, or has no tree beside it, shows as !.
#
# Presses are the budget: every tent/grass press and every hint costs one of
# six presses per tree, and running out unsolved loses. Hints are capped at
# three and cost 75 points each; undo restores the board but never refunds a
# press or a hint. Reset retries the same seed at the same difficulty; Next
# (after a win or a loss) moves to the next seed one difficulty harder.
import kit.Record
import kit.Tape
import lib.RocText
import lib.RocList
import primitives.Cohort

Model : {
    seed : U64, difficulty : U64, plan : List(U8), marks : List(U64),
    cx : U64, cy : U64, presses : U64, hints : U64, phase : Str, path : Str,
    hist : List(U64), msg : Str,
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
}

max_path : U64
max_path = 900

seed_count : U64
seed_count = 90

## Bytes of the bank text.
tree_byte : U8
tree_byte = 84

tent_byte : U8
tent_byte = 65

easy_bank : List(Str)
easy_bank = [
    "....A..A.TT..T.ATA......A.AT.TT....A",
    "..A.....T.A....TT.TA.A..T....AATA..T",
    "...ATA...T..ATT.TA..A......T.A...A.T",
    "..ATATA....TT....A...AT.......TATA..",
    "...TA.ATA.....T...AT.ATTT....AA.....",
    "TA.AT.......A..ATAT...TTT...A.A.....",
    "A..AT.T.....TA.T.....A..TA..TA..TA..",
    "..TATA.....T.AT..AT..A..A..T...TA...",
    "A....AT.AT.TT.....A...A.....T.ATTA..",
    ".T...A.A.A.T...T.T...ATAAT......TA..",
    "....TAAT.AT......A..ATTT....A.AT....",
    "...ATT...T.AA..A..T.....ATA..T..T..A",
]

normal_bank : List(Str)
normal_bank = [
    "A.A...A.T.T.A.T.A...T.TAT.......TA....TAT...T...A...A.T..TA...A.",
    ".....ATAAT.AT..T.....T.......A...A..T.TA.T..A...T......TATATA..A",
    ".ATA..TA.T.T.......A.T..A....A..T..A..TA...T.....ATA.A.A.T...T.T",
    "......TAA....AT.T.....TAT..TA...A.A.......TT...ATA.A.T.T.....ATA",
    "...A.ATAT..T...TA..T..AT...A..T.......A.T..AT...A...T..A.TA.A..T",
    "AT.A..TA...T...TAT.....A.T..AT...A.....T.....A.AATA..T..T....TA.",
    "TA...A...T.T.T.A.A.A.ATT..T.......A.AT..A.....TAT...AT.......TA.",
    "AT..AT.A.......T.A.......T..AT..T.T...A.A.ATA.T..T.T.....A.A..TA",
    "A..A..ATT..T....AT.TA...T.AT..TAA....AT..........T.TA.AT.A......",
    "...TA.TAAT.........T.....A.A.ATT.T...T.AATAT.A......T.TA....A...",
    "..ATTA........TA...A.T.T.ATT.A.A........AT.T..A..T.A..T..A..TA..",
    "A..T.AT.T..A....A....A..T..ATT........ATATA.....T....ATAAT...T..",
]

hard_bank : List(Str)
hard_bank = [
    "...T...A.A...A...T.TTA...TA..A...A.....T.A.T..TATA.T....T.T....TA.A.A...A.........TTTATA.A.ATA.....T",
    "..TA.A.AT.T..T.T....A..A.AT..T.......A.A.....A.T.T..A.TTT..AA.T.A.A..TT........A.TA.A....T....T.AT.A",
    ".A.T....ATTT.ATA....A........T..AT...A.A....TA.TT.........A......ATT..A.A..T.A.AT.T..A...TATTA..TA..",
    "....T...TATA..A.A..T......T..A.TA...AT..T...A..TA.ATA.T.A.........T..T..AT.TTA.A.....A....ATTA....TA",
    "..ATAT.ATA.........T.A..A.A..A.T..T.T..T...AT.A.........T.......ATAT.A..ATT....T..T.A..T..ATA....ATA",
    "...A.AT..T...T...ATAT.AT...T.TA....ATA.A..AT......A..T.AT.ATT..A..........T.AT...AT.A...TA.....TA...",
    ".T..ATATA..A......T..T.....TA..A.A..A......T..T...ATA.A..A....T.T..T.A.ATTA....T.T.T..T..A.A.A..A..T",
    "....AT...A.A..T.TA.T.TT.A....T..A..TA..AAT.......T..TTA....AATA...A.........T....T.T.ATT.A.A.A...A.T",
    "..A..TA...A.TTA..TA.T.A.........T....AT.A..AT....AT...TA.A.T.ATAT..T..........TAA..ATTA..TT........A",
    "A.TA..AT.TT........AA...ATA...T.ATTT.........A...A.A.T..TA.T.T.A...T......TA.A.TTA.AT....A......AT..",
    "A.AT..AT..T....T.TTA.A...A.A.T.TTA...T.A.......A...AT.ATT..A......A.TT...T....A.T..A....T.A....AT.A.",
    "TA......T.....A.A.A.....T.T....ATA..A..T.T....T..A.TA.........T...T.T.A.A.ATA.A.T.T...T..TATATA.A..A",
]

side : U64 -> U64
side = |difficulty| if difficulty == 1 { 6 } else if difficulty == 2 { 8 } else { 10 }

## Lays out bank entry `seed % 12` under symmetry `(seed / 12 + seed) % 8`.
deal : U64, U64 -> List(U8)
deal = |seed, difficulty| {
    n = side(difficulty)
    bank = if difficulty == 1 { easy_bank } else if difficulty == 2 { normal_bank } else { hard_bank }
    text = Str.to_utf8(List.get(bank, seed % 12) ?? "")
    variant = (seed / 12 + seed) % 8
    List.map(RocList.indices(n * n), |i| {
        r0 = i / n
        c0 = i % n
        r1 = if variant % 2 == 1 { c0 } else { r0 }
        c1 = if variant % 2 == 1 { r0 } else { c0 }
        r2 = if (variant / 2) % 2 == 1 { n - 1 - r1 } else { r1 }
        c2 = if (variant / 4) % 2 == 1 { n - 1 - c1 } else { c1 }
        List.get(text, r2 * n + c2) ?? 46
    })
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    plan = deal(s, difficulty)
    { seed: s, difficulty, plan, marks: List.repeat(0, List.len(plan)), cx: 0, cy: 0, presses: 0, hints: 0, phase: "in_progress", path: "", hist: [], msg: "" }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- rules -----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## Marks: 0 blank, 1 tent, 2 grass.
mark_at : Model, U64 -> U64
mark_at = |m, i| List.get(m.marks, i) ?? 0

## Rows and columns are passed as I64 so a neighbour off the edge is simply
## outside the board.
inside : Model, I64, I64 -> Bool
inside = |m, r, c| {
    n = side(m.difficulty).to_i64_wrap()
    r >= 0 and c >= 0 and r < n and c < n
}

spot : Model, I64, I64 -> U64
spot = |m, r, c| r.to_u64_wrap() * side(m.difficulty) + c.to_u64_wrap()

tent_on : Model, I64, I64 -> Bool
tent_on = |m, r, c| inside(m, r, c) and mark_at(m, spot(m, r, c)) == 1

tree_on : Model, I64, I64 -> Bool
tree_on = |m, r, c| inside(m, r, c) and (List.get(m.plan, spot(m, r, c)) ?? 46) == tree_byte

Offset : { dr : I64, dc : I64 }

ring : List(Offset)
ring = [
    { dr: -1, dc: -1 }, { dr: -1, dc: 0 }, { dr: -1, dc: 1 }, { dr: 0, dc: -1 },
    { dr: 0, dc: 1 }, { dr: 1, dc: -1 }, { dr: 1, dc: 0 }, { dr: 1, dc: 1 },
]

sides : List(Offset)
sides = [{ dr: -1, dc: 0 }, { dr: 1, dc: 0 }, { dr: 0, dc: -1 }, { dr: 0, dc: 1 }]

## A tent that touches another tent or has no tree beside it.
tent_wrong : Model, U64, U64 -> Bool
tent_wrong = |m, row, col| {
    r = row.to_i64_wrap()
    c = col.to_i64_wrap()
    touching = List.any(ring, |d| tent_on(m, r + d.dr, c + d.dc))
    beside = List.any(sides, |d| tree_on(m, r + d.dr, c + d.dc))
    touching or !beside
}

want_row : Model, U64 -> U64
want_row = |m, r| {
    n = side(m.difficulty)
    List.count_if(RocList.indices(n), |c| (List.get(m.plan, r * n + c) ?? 46) == tent_byte)
}

want_col : Model, U64 -> U64
want_col = |m, c| {
    n = side(m.difficulty)
    List.count_if(RocList.indices(n), |r| (List.get(m.plan, r * n + c) ?? 46) == tent_byte)
}

have_row : Model, U64 -> U64
have_row = |m, r| {
    n = side(m.difficulty)
    List.count_if(RocList.indices(n), |c| mark_at(m, r * n + c) == 1)
}

have_col : Model, U64 -> U64
have_col = |m, c| {
    n = side(m.difficulty)
    List.count_if(RocList.indices(n), |r| mark_at(m, r * n + c) == 1)
}

any_wrong : Model -> Bool
any_wrong = |m| {
    n = side(m.difficulty)
    over_row = List.any(RocList.indices(n), |r| have_row(m, r) > want_row(m, r))
    over_col = List.any(RocList.indices(n), |c| have_col(m, c) > want_col(m, c))
    bad_tent = List.any(RocList.indices(n * n), |i| mark_at(m, i) == 1 and tent_wrong(m, i / n, i % n))
    over_row or over_col or bad_tent
}

## The layout has one solution, so the tents must sit exactly on its A squares.
solved : Model -> Bool
solved = |m| List.all(RocList.indices(List.len(m.plan)), |i| (mark_at(m, i) == 1) == ((List.get(m.plan, i) ?? 46) == tent_byte))

trees : Model -> U64
trees = |m| List.count_if(m.plan, |b| b == tree_byte)

## Press budget: six tent/grass/hint presses per tree. Generous for honest
## play (par is two per tree), finite enough that spam loses.
press_budget : Model -> U64
press_budget = |m| 6 * trees(m)

hint_cap : U64
hint_cap = 3

hint_cost : U64
hint_cost = 75

## A junk or refused command: only the notice changes, never the game.
refuse : Model, Str -> Model
refuse = |m, text| { ..m, msg: text }

## Remember how to undo one accepted action: the cursor before it, plus the
## cell it changed and that cell's old mark (cell 100 means cursor only).
push_hist : Model, U64, U64 -> List(U64)
push_hist = |m, cell, old_mark| List.append(m.hist, (m.cy * 16 + m.cx) + 256 * (cell * 3 + old_mark))

## ---- play ----------------------------------------------------------------------

step : Model, Str -> Model
step = |m, key| {
    n = side(m.difficulty)
    room = if key == "w" { m.cy > 0 } else if key == "s" { m.cy < n - 1 } else if key == "a" { m.cx > 0 } else { m.cx < n - 1 }
    if !room {
        refuse(m, "Edge of the board: the cursor cannot move that way.")
    } else {
        cx = if key == "a" { m.cx - 1 } else if key == "d" { m.cx + 1 } else { m.cx }
        cy = if key == "w" { m.cy - 1 } else if key == "s" { m.cy + 1 } else { m.cy }
        { ..m, cx, cy, hist: push_hist(m, 100, 0), msg: "", path: "${m.path}${key}" }
    }
}

## X puts up or takes down a tent; F lays or lifts a grass mark.
toggle : Model, Str -> Model
toggle = |m, key| {
    i = m.cy * side(m.difficulty) + m.cx
    if (List.get(m.plan, i) ?? 46) == tree_byte {
        refuse(m, "Trees stay where they are: no tent or grass on a tree.")
    } else {
        wanted = if key == "x" { 1 } else { 2 }
        value = if mark_at(m, i) == wanted { 0 } else { wanted }
        marks = List.set(m.marks, i, value) ?? m.marks
        marked = { ..m, marks, presses: m.presses + 1, hist: push_hist(m, i, mark_at(m, i)), msg: "", path: "${m.path}${key}" }
        if solved(marked) { { ..marked, phase: "won" } }
        else if marked.presses >= press_budget(marked) { { ..marked, phase: "lost" } }
        else { marked }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Hint: move the cursor onto the first solution tent not yet placed. A hint
## is paid for, never free: one press, 75 points, at most three per puzzle,
## and undo does not refund it.
hint_step : Model -> Model
hint_step = |m| {
    n = side(m.difficulty)
    missing = List.keep_if(RocList.indices(n * n), |i| (List.get(m.plan, i) ?? 46) == tent_byte and mark_at(m, i) != 1)
    if m.hints >= hint_cap {
        refuse(m, "No hints left: all ${hint_cap.to_str()} used. Undo, reset or solve it unaided.")
    } else {
        match List.first(missing) {
            Ok(i) => {
                hinted = { ..m, cx: i % n, cy: i / n, presses: m.presses + 1, hints: m.hints + 1, hist: push_hist(m, 100, 0), msg: "", path: "${m.path}h" }
                if hinted.presses >= press_budget(hinted) { { ..hinted, phase: "lost" } } else { capped(hinted) }
            }
            Err(_) => refuse(m, "No hint needed: every solution tent is already placed.")
        }
    }
}

## Undo restores the cursor and cell from before the last accepted action.
## Presses and hints already spent stay spent, and the u joins the tape, so a
## snapshot replays to exactly this state.
undo_step : Model -> Model
undo_step = |m| {
    if List.is_empty(m.hist) {
        refuse(m, "Nothing to undo yet.")
    } else {
        code = List.get(m.hist, List.len(m.hist) - 1) ?? 0
        cell = (code / 256) / 3
        marks = if cell < 100 { List.set(m.marks, cell, (code / 256) % 3) ?? m.marks } else { m.marks }
        capped({ ..m, marks, cx: (code % 256) % 16, cy: (code % 256) / 16, hist: List.take_first(m.hist, List.len(m.hist) - 1), msg: "", path: "${m.path}u" })
    }
}

## Typed commands match the Buttons row verbatim; brackets and case are
## forgiven ("[Hint]" is "hint"), and arrows plus h/u stay as aliases.
command : Str -> Str
command = |key| RocText.trim(RocText.drop_suffix(RocText.drop_prefix(RocText.lowercase(RocText.trim(key)), "["), "]"))

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = command(raw_key)
    if key == "help" { refuse(m, "Commands: w/a/s/d or arrows move, x tent, f grass, hint (max ${hint_cap.to_str()}, -${hint_cost.to_str()} pts), undo, v level before play, reset retries this puzzle, next after a win or loss.") }
    else if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "next" and m.phase != "in_progress" { start(m.seed + 1, (if m.difficulty < 3 { m.difficulty + 1 } else { 3 })) }
    else if key == "next" { refuse(m, "Next unlocks after a win or a loss: finish this puzzle first.") }
    else if m.phase == "won" { refuse(m, "Puzzle won: next for a harder puzzle, reset to replay this one.") }
    else if m.phase == "lost" { refuse(m, "Puzzle lost: reset to retry this puzzle, next for a harder one.") }
    else if key == "undo" or key == "u" { undo_step(m) }
    else if key == "hint" or key == "h" { hint_step(m) }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "v" { refuse(m, "Level is locked once play starts: reset, then v before moving.") }
    else if key == "up" { capped(step(m, "w")) }
    else if key == "down" { capped(step(m, "s")) }
    else if key == "left" { capped(step(m, "a")) }
    else if key == "right" { capped(step(m, "d")) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(step(m, key)) }
    else if key == "x" or key == "f" { capped(toggle(m, key)) }
    else { refuse(m, "Unknown command: type help, or use the Buttons row exactly as shown.") }
}

wants : Model -> Str
wants = |_m| "{}"

## Score never leaks the solution: mid-game it counts only tents placed
## (visible on the board), never whether they are right. Winning pays 500
## plus 10 per press under par (two per tree); each hint costs 75.
points : Model -> U64
points = |m| {
    par = 2 * trees(m)
    placed = List.count_if(m.marks, |v| v == 1)
    capped_placed = if placed > trees(m) { trees(m) } else { placed }
    gross = if m.phase == "won" {
        if m.presses >= par { 500 } else { 500 + 10 * (par - m.presses) }
    } else {
        capped_placed * 25
    }
    net = if gross > hint_cost * m.hints { gross - hint_cost * m.hints } else { 0 }
    if m.phase == "won" and net < 100 { 100 } else { net }
}

## Letter grade: presses and hints both count; a loss is an F.
grade : Model -> Str
grade = |m|
    if m.phase == "lost" { "F" }
    else if m.phase != "won" { "-" }
    else if m.hints == 0 and m.presses <= trees(m) + 2 { "S" }
    else if m.hints <= 1 and m.presses <= 2 * trees(m) { "A" }
    else if m.presses <= 3 * trees(m) { "B" }
    else if m.presses <= 4 * trees(m) { "C" }
    else { "D" }

## ---- view ----------------------------------------------------------------------

tally : U64, U64 -> Str
tally = |want, have| {
    flag = if have > want { "!" } else if have == want { "=" } else { " " }
    "${want.to_str()}${flag}"
}

glyph : Model, U64, U64 -> Str
glyph = |m, r, c| {
    i = r * side(m.difficulty) + c
    mk = mark_at(m, i)
    if (List.get(m.plan, i) ?? 46) == tree_byte { "T" }
    else if mk == 1 and tent_wrong(m, r, c) { "!" }
    else if mk == 1 { "A" }
    else if mk == 2 { "-" }
    else { "." }
}

board : Model -> Str
board = |m| {
    n = side(m.difficulty)
    lines = List.map(RocList.indices(n), |r| {
        cells = Str.join_with(List.map(RocList.indices(n), |c| if c == m.cx and r == m.cy { "[${glyph(m, r, c)}]" } else { " ${glyph(m, r, c)} " }), "")
        "${cells} ${tally(want_row(m, r), have_row(m, r))}"
    })
    footer = Str.join_with(List.map(RocList.indices(n), |c| " ${tally(want_col(m, c), have_col(m, c))}"), "")
    Str.join_with(List.append(lines, footer), "\n")
}

## The last accepted input, for notices a replay must reproduce.
last_key : Model -> U8
last_key = |m| {
    keys = Str.to_utf8(m.path)
    if List.is_empty(keys) { 0 } else { List.get(keys, List.len(keys) - 1) ?? 0 }
}

## The message line is worked out from the state, so a replay shows the same.
## A refused command's notice rides in msg and changes nothing else.
notice : Model -> Str
notice = |m| {
    i = m.cy * side(m.difficulty) + m.cx
    if m.msg != "" { m.msg }
    else if m.phase == "won" { "Every tree has its tent! Grade ${grade(m)}." }
    else if m.phase == "lost" { "Out of presses. Reset to retry this puzzle, next for a harder one." }
    else if last_key(m) == 104 { "Hint ${m.hints.to_str()}/${hint_cap.to_str()} (-${hint_cost.to_str()} pts): the cursor sits on a square that needs a tent." }
    else if last_key(m) == 117 { "Undone. Presses and hints already spent are not refunded." }
    else if any_wrong(m) { "A tally is over, or a tent marked ! breaks a rule." }
    else if m.path == "" { "Put one tent beside each tree. The numbers count tents in each row and column." }
    else if (List.get(m.plan, i) ?? 46) == tree_byte { "Trees stay where they are." }
    else { "Tents never touch, not even corner to corner." }
}

danger : Model -> Str
danger = |m| {
    left = if press_budget(m) > m.presses { press_budget(m) - m.presses } else { 0 }
    if m.phase == "lost" { "DANGER: puzzle lost, grade F. Reset retries this seed and level; next escalates." }
    else if m.phase == "won" { "DANGER: none, puzzle won. Next escalates one level; reset replays this one." }
    else if left <= trees(m) { "DANGER: only ${left.to_str()} presses left of ${press_budget(m).to_str()}; running out unsolved loses." }
    else if any_wrong(m) { "DANGER: a tally is over or a tent marked ! breaks a rule; ${left.to_str()} presses left." }
    else { "DANGER: tents never touch, even corner to corner; ${left.to_str()} presses left before the puzzle is lost." }
}

## State-aware button row: every label is the exact command to type.
buttons : Model -> Str
buttons = |m|
    if m.phase != "in_progress" { "Buttons: [next] [reset] [help]" }
    else if m.path == "" { "Buttons: [w] [a] [s] [d] [x] [f] [hint] [v] [reset] [help]" }
    else { "Buttons: [w] [a] [s] [d] [x] [f] [hint] [undo] [reset] [help]" }

view : Model -> Str
view = |m| {
    placed = List.count_if(m.marks, |v| v == 1)
    "TENTS AND TREES  ${level(m)}  ${points(m).to_str()} pts  Grade: ${grade(m)}\nGOAL: one tent beside each tree, tents never touching, row/column numbers exact; solve within ${press_budget(m).to_str()} presses (x, f and hint each cost one; hints max ${hint_cap.to_str()} at -${hint_cost.to_str()} pts).\n${board(m)}\nTents ${placed.to_str()} of ${trees(m).to_str()}  Presses ${m.presses.to_str()}/${press_budget(m).to_str()}  Hints ${m.hints.to_str()}/${hint_cap.to_str()}\n${danger(m)}\n${notice(m)}\n${buttons(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = points(m).to_str()
    ar_elig_json = if m.hints == 0 { "true" } else { "false" }
    ar_summary = "Tents and Trees ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"tents-and-trees\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"moves\":${m.presses.to_str()},\"hints\":${m.hints.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"presses\":${m.presses.to_str()},\"trees\":${trees(m).to_str()},\"hints\":${m.hints.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input (undo joins it as u, refused commands never do), so restore rebuilds
# the layout, cursor, marks, presses, hints and undo history. The TT1 format
# is unchanged, so older snapshots still restore; replay must save back to
# the same text, so edited or forged tapes are refused.
snapshot : Model -> Str
snapshot = |m| Tape.write("TT1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "TT1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal, one tent at a time.
route_zero : Str
route_zero = "xddxddddxaasxaaaasxdddddddxaaaaaassxddddddxaaaaaaassxddddxddsxaaaax"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.presses == 12 and points(out) == 620 and restore(snapshot(out)) == out
}
expect RocText.text_of(deal(0, 2)) == "A.A...A.T.T.A.T.A...T.TAT.......TA....TAT...T...A...A.T..TA...A."
expect RocText.text_of(List.take_first(deal(5, 3), 20)) == "TATA.T..A..T...A..T." and RocText.text_of(deal(7, 1)) == "...ATA.....T.TA..AA..T.TT..A...AT..."
expect trees(init(0)) == 12 and List.map(RocList.indices(8), |r| want_row(init(0), r)) == [3, 1, 2, 0, 2, 0, 2, 2]
expect Str.contains(view(init(0)), "[.] .  .  .  .  .  .  .  3 \n T  .  T  .  .  .  T  .  1 \n")
expect Str.contains(view(init(0)), "\n 3  1  2  0= 2  0= 2  2 \n")
expect Str.contains(view(play(init(0), "dddx")), " .  .  . [!] .  .  .  .  3 \n") and any_wrong(play(init(0), "dddx"))
expect Str.contains(view(play(init(0), "xdx")), " ! [!] .  .  .  .  .  .  3 \n")
expect Str.contains(view(play(init(0), "xddxddx")), " A  .  A  . [!] .  .  .  3=\n") and Str.contains(view(play(init(0), "xddxddxdx")), "3!\n")
expect !any_wrong(play(init(0), "x")) and play(init(0), "fdx").marks == List.concat([2, 1], List.repeat(0, 62))
expect play(init(0), "xx").marks == init(0).marks and play(init(0), "xx").presses == 2 and play(init(0), "sx").path == "s"
expect play(init(0), "wa").path == "" and play(init(0), "dddddddddd").cx == 7
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and List.len(harder.plan) == 100 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x").marks == play(init(0), route_zero).marks and update(play(init(0), route_zero), 1, "x").path == route_zero and Str.contains(view(update(play(init(0), route_zero), 1, "x")), "Puzzle won")
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxd"))) == play(init(5), "vxd")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("TT1104") == init(0) and restore("TT1002") == init(0) and restore("TT1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(view(play(init(0), route_zero)), "Every tree has its tent!")
expect {
    hinted = update(init(0), 1, "[Hint]")
    placed = update(hinted, 1, "x")
    undone = update(placed, 1, "undo")
    hinted.cx == 0 and hinted.cy == 0 and hinted.hints == 1 and hinted.presses == 1 and points(placed) == 0 and undone.marks == hinted.marks and undone.presses == 2 and undone.hints == 1 and undone.path == "hxu" and restore(snapshot(undone)) == undone and update(init(0), 1, "down").cy == 1 and Str.contains(view(init(0)), "Buttons: [w] [a] [s] [d] [x] [f] [hint] [v] [reset] [help]") and Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:")
}
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    grade(won) == "S" and Str.contains(view(won), "Grade: S") and Str.contains(view(won), "Buttons: [next] [reset] [help]") and nxt.phase == "in_progress" and nxt.seed == 1 and nxt.difficulty == 3 and restore(snapshot(nxt)) == nxt and restore(snapshot(update(init(0), 1, "hint"))) == update(init(0), 1, "hint")
}

# Losing to completion: 72 presses (six per tree) unsolved loses, grade F;
# undo cannot un-lose, reset preserves seed and level, next escalates.
expect {
    lost = play(init(0), Str.repeat("x", 72))
    retried = update(lost, 1, "reset")
    lost.phase == "lost" and lost.presses == 72 and grade(lost) == "F" and Str.contains(view(lost), "DANGER: puzzle lost") and Str.contains(view(lost), "Buttons: [next] [reset] [help]") and update(lost, 1, "undo").phase == "lost" and update(lost, 1, "undo").marks == lost.marks and retried == init(0) and update(lost, 1, "next").difficulty == 3 and update(lost, 1, "next").seed == 1 and restore(snapshot(lost)) == lost
}

# Reset preserves the chosen level; next and v refuse mid-game with a notice
# and zero game-state change, as does junk input.
expect {
    hard = play(init(0), "vx")
    junk = update(init(0), 1, "bogus")
    update(hard, 1, "reset").difficulty == 3 and update(hard, 1, "reset").seed == 0 and update(hard, 1, "next").marks == hard.marks and Str.contains(view(update(hard, 1, "next")), "Next unlocks") and Str.contains(view(update(hard, 1, "v")), "Level is locked") and junk.marks == init(0).marks and junk.path == "" and junk.presses == 0 and snapshot(junk) == snapshot(init(0)) and Str.contains(view(junk), "Unknown command") and Str.contains(view(update(init(0), 1, "w")), "Edge of the board") and Str.contains(view(play(init(0), "sx")), "no tent or grass on a tree")
}

# Hints are capped and paid: three hint-and-place rounds spend six presses,
# the fourth hint refuses, and mid-game score cannot tell right from wrong.
expect {
    hinted = play(init(0), "hxhxhx")
    refused = update(hinted, 1, "hint")
    hinted.hints == 3 and hinted.presses == 6 and refused.hints == 3 and refused.path == hinted.path and Str.contains(view(refused), "No hints left") and points(play(init(0), "x")) == points(play(init(0), "dx")) and restore("TT1102u") == init(0)
}

# Every seed at every level deals a full board with matching tree counts.
expect List.all(RocList.indices(90), |seed| trees(start(seed, 1)) == 7 and trees(start(seed, 2)) == 12 and trees(start(seed, 3)) == 19)

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records(play(init(0), "h"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"tents-and-trees\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
