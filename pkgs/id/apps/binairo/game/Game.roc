# Binairo: fill a grid with 0s and 1s.
#
# Every row and column holds as many 0s as 1s, no line has three equal
# squares side by side, and no two full rows (or two full columns) are the
# same. Easy and Normal are 6 by 6 with 18 and 12 givens; Hard is 8 by 8 with
# 24 givens. Each level has a bank of twelve puzzles with exactly one
# solution, and the seed picks a puzzle plus one of sixteen symmetries
# (transpose, flip rows, flip columns, swap 0 and 1), all of which keep the
# rules and the single solution.
#
# Squares are 0 for blank, 1 for a 0 and 2 for a 1. A line that breaks a rule
# is marked with ! as soon as it does. The puzzle is solved when every square
# is filled and no line is marked.
import kit.Record
import kit.Tape
import lib.RocList

Model : {
    seed : U64, difficulty : U64, givens : List(U64), board : List(U64),
    cx : U64, cy : U64, marks : U64, phase : Str, path : Str,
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

easy_bank : List(Str)
easy_bank = [
    "1.1..1.1.0.....1.01..1.1.11..0100.10", "00.10.1.1.0.01.0..1.1.100....11....0",
    "1.01.00010..0...0..10.0.1.1.1.0..1..", "110.1.1.1....0...1..001...0..0001.11",
    "..01.01.0.1000.1..10...101....0...01", "11.01011010.0..0...0..00.1..1....1..",
    "....0.0.....11010.0.01.1..1.10.0.110", "11..100.1.1.10..0...0.10....0100..0.",
    "...0.01.0.1..0.1..011.01.0011.0..1..", "...01.0011.101.0.110...0....10.0...1",
    "1..10.11.....01..10.1.1.100..100.0..", "011..0..0..1.01.0.1.101...0.0.1.0.0.",
]

normal_bank : List(Str)
normal_bank = [
    "...0.0.01.01..100..1...0.....0......", "0....101.01.....00..1...0.00........",
    ".01..........00...010..0....0.1.0.0.", "0..10.......1...1.0.1....10....11.1.",
    "......10.11..0...0....0..100.0....0.", ".1...........0110.0..1.0....1..10..1",
    ".11..011......0...0..01.1.01........", "..00....1..1....1......0.10..100..1.",
    "1.1.....1.0..0..1....0100.11........", "0......01.1....1...0.1.1...01..1...1",
    "0..1..1.0....1.0...1..0.....0..110..", ".1.....1.0..0....1....11...10..011..",
]

hard_bank : List(Str)
hard_bank = [
    "......0..01..11...01.1..00.0...1....0.1001.1.1.....0.10...1..0..",
    "....010........1...0.101...1...001.1....1100...10..10....01....1",
    "...0110.01.0..0..10......01.1..1...1.11....0.0...1....0.1...1.1.",
    "..0..101..0...0..1...110..01....1.1...01....01..1..1..1.0....11.",
    "1..110.....11.0.01..0...0..01...1.....0....0......10..0.00.1..10",
    ".01.1.1.1......01......00.0.1....1.00.1..0....110..11.0.1......0",
    "11....1..1....10.....1..1..10....1..110...1..1..1.11...00..1..01",
    "...11......0.1.110..01..1.....1.0...1.110.1.........0.10.10.10..",
    "01.00..011..11...0.......0.1..1.1.0..001.....0...01.0....11.....",
    ".....110.0..0....00..0...11011..10......0...1.0..1..1.1.110.....",
    "..1.0.0.1.0..0.....1.1.0.0..0...0..01.1...00....00.101..0.....1.",
    "...0.0..10....1..110...11....1.....1...1..1...100..1.1..00.1.1.0",
]

side : U64 -> U64
side = |difficulty| if difficulty == 3 { 8 } else { 6 }

## The puzzle text for a level and seed, with '.' blank.
puzzle_text : U64, U64 -> List(U8)
puzzle_text = |seed, difficulty| {
    bank = if difficulty == 1 { easy_bank } else if difficulty == 2 { normal_bank } else { hard_bank }
    Str.to_utf8(List.get(bank, seed % 12) ?? "")
}

## Lays out puzzle `seed % 12` under symmetry `(seed / 12 + seed) % 16`.
deal : U64, U64 -> List(U64)
deal = |seed, difficulty| {
    n = side(difficulty)
    text = puzzle_text(seed, difficulty)
    variant = (seed / 12 + seed) % 16
    List.map(RocList.indices(n * n), |i| {
        r0 = i / n
        c0 = i % n
        r1 = if variant % 2 == 1 { c0 } else { r0 }
        c1 = if variant % 2 == 1 { r0 } else { c0 }
        r2 = if (variant / 2) % 2 == 1 { n - 1 - r1 } else { r1 }
        c2 = if (variant / 4) % 2 == 1 { n - 1 - c1 } else { c1 }
        ch = List.get(text, r2 * n + c2) ?? 46
        raw = if ch == 48 { 1 } else if ch == 49 { 2 } else { 0 }
        if variant >= 8 and raw != 0 { 3 - raw } else { raw }
    })
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    givens = deal(s, difficulty)
    { seed: s, difficulty, givens, board: givens, cx: 0, cy: 0, marks: 0, phase: "in_progress", path: "" }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- rules -----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

square_at : Model, U64 -> U64
square_at = |m, i| List.get(m.board, i) ?? 0

row_line : Model, U64 -> List(U64)
row_line = |m, r| {
    n = side(m.difficulty)
    List.map(RocList.indices(n), |c| square_at(m, r * n + c))
}

col_line : Model, U64 -> List(U64)
col_line = |m, c| {
    n = side(m.difficulty)
    List.map(RocList.indices(n), |r| square_at(m, r * n + c))
}

## Three equal squares in a row, or more than half of one symbol.
broken : List(U64), U64 -> Bool
broken = |line, n| {
    triple = List.any(RocList.indices(n - 2), |k| {
        a = List.get(line, k) ?? 0
        a != 0 and (List.get(line, k + 1) ?? 0) == a and (List.get(line, k + 2) ?? 0) == a
    })
    zeros = List.count_if(line, |v| v == 1)
    ones = List.count_if(line, |v| v == 2)
    triple or zeros > n / 2 or ones > n / 2
}

## A full line that matches another full line in the same direction.
twin : List(List(U64)), U64 -> Bool
twin = |lines, i| {
    line = List.get(lines, i) ?? []
    full = !List.any(line, |v| v == 0)
    full and List.any(List.map_with_index(lines, |other, j| j != i and other == line), |same| same)
}

bad_rows : Model -> List(Bool)
bad_rows = |m| {
    n = side(m.difficulty)
    lines = List.map(RocList.indices(n), |r| row_line(m, r))
    List.map(RocList.indices(n), |i| broken(List.get(lines, i) ?? [], n) or twin(lines, i))
}

bad_cols : Model -> List(Bool)
bad_cols = |m| {
    n = side(m.difficulty)
    lines = List.map(RocList.indices(n), |c| col_line(m, c))
    List.map(RocList.indices(n), |i| broken(List.get(lines, i) ?? [], n) or twin(lines, i))
}

any_bad : Model -> Bool
any_bad = |m| List.any(bad_rows(m), |b| b) or List.any(bad_cols(m), |b| b)

solved : Model -> Bool
solved = |m| !List.any(m.board, |v| v == 0) and !any_bad(m)

blanks : Model -> U64
blanks = |m| List.count_if(m.givens, |v| v == 0)

## ---- play ----------------------------------------------------------------------

step : Model, Str -> Model
step = |m, key| {
    n = side(m.difficulty)
    room = if key == "w" { m.cy > 0 } else if key == "s" { m.cy < n - 1 } else if key == "a" { m.cx > 0 } else { m.cx < n - 1 }
    if !room {
        m
    } else {
        cx = if key == "a" { m.cx - 1 } else if key == "d" { m.cx + 1 } else { m.cx }
        cy = if key == "w" { m.cy - 1 } else if key == "s" { m.cy + 1 } else { m.cy }
        { ..m, cx, cy, path: "${m.path}${key}" }
    }
}

## X cycles blank, 0, 1 on a square that is not a given; 0, 1 and C
## (clear) set it directly, so a known square costs one press, not three.
## Setting a square to the value it already holds is not a mark.
mark_value : Model, U64, Str -> Model
mark_value = |m, value, key| {
    i = m.cy * side(m.difficulty) + m.cx
    if (List.get(m.givens, i) ?? 0) != 0 or square_at(m, i) == value {
        m
    } else {
        board = List.set(m.board, i, value) ?? m.board
        marked = { ..m, board, marks: m.marks + 1, path: "${m.path}${key}" }
        if solved(marked) { { ..marked, phase: "won" } } else { marked }
    }
}

mark : Model -> Model
mark = |m| mark_value(m, (square_at(m, m.cy * side(m.difficulty) + m.cx) + 1) % 3, "x")

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(step(m, key)) }
    else if key == "x" { capped(mark(m)) }
    else if key == "0" { capped(mark_value(m, 1, "0")) }
    else if key == "1" { capped(mark_value(m, 2, "1")) }
    else if key == "c" { capped(mark_value(m, 0, "c")) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## Live arcade score: every filled blank earns, every broken line costs,
## so the score moves on every press instead of only appearing at the win.
## The win bonus still rewards finishing under par marks.
points : Model -> U64
points = |m| {
    par = 2 * blanks(m)
    if m.phase == "won" {
        if m.marks >= par { 500 } else { 500 + 10 * (par - m.marks) }
    } else {
        filled = blanks(m) - List.count_if(m.board, |v| v == 0)
        bad = List.count_if(bad_rows(m), |b| b) + List.count_if(bad_cols(m), |b| b)
        earned = filled * 10
        fined = bad * 25
        if earned > fined { earned - fined } else { 0 }
    }
}

## Rows and columns that are full and break no rule: progress to cheer.
clean_lines : Model -> U64
clean_lines = |m| {
    n = side(m.difficulty)
    rows = List.count_if(RocList.indices(n), |r| !List.any(row_line(m, r), |v| v == 0) and !(List.get(bad_rows(m), r) ?? Bool.False))
    cols = List.count_if(RocList.indices(n), |c| !List.any(col_line(m, c), |v| v == 0) and !(List.get(bad_cols(m), c) ?? Bool.False))
    rows + cols
}

## ---- view ----------------------------------------------------------------------

glyph : U64 -> Str
glyph = |v| if v == 1 { "0" } else if v == 2 { "1" } else { "." }

cell_text : Model, U64, U64 -> Str
cell_text = |m, r, c| {
    i = r * side(m.difficulty) + c
    v = glyph(square_at(m, i))
    if c == m.cx and r == m.cy { "[${v}]" }
    else if (List.get(m.givens, i) ?? 0) != 0 { "(${v})" }
    else { " ${v} " }
}

board : Model -> Str
board = |m| {
    n = side(m.difficulty)
    rows = bad_rows(m)
    cols = bad_cols(m)
    lines = List.map(RocList.indices(n), |r| {
        cells = Str.join_with(List.map(RocList.indices(n), |c| cell_text(m, r, c)), "")
        if (List.get(rows, r) ?? Bool.False) { "${cells} !" } else { cells }
    })
    footer = Str.join_with(List.map(cols, |b| if b { " ! " } else { "   " }), "")
    Str.join_with(List.append(lines, footer), "\n")
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m| {
    i = m.cy * side(m.difficulty) + m.cx
    if m.phase == "won" { "Solved! Every row and column balances." }
    else if m.phase == "lost" { "Out of moves. Reset to retry." }
    else if any_bad(m) { "A rule is broken where ! shows." }
    else if clean_lines(m) > 0 { "${clean_lines(m).to_str()} line(s) complete and clean. Keep going!" }
    else if m.path == "" { "Fill every square with 0 or 1. X cycles the square under the cursor." }
    else if (List.get(m.givens, i) ?? 0) != 0 { "That square is part of the puzzle." }
    else { "No three alike in a line, equal counts, no twin lines." }
}

view : Model -> Str
view = |m| {
    left = List.count_if(m.board, |v| v == 0)
    hint = if m.path == "" { "WASD move  0/1 set  X cycle  C clear  V level before play" } else { "WASD move  0/1 set  X cycle  C clear" }
    "BINAIRO  ${level(m)}  ${points(m).to_str()} pts\n${board(m)}\nBlank ${left.to_str()}  Marks ${m.marks.to_str()}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "binairo", title: "Binairo", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "marks", value: m.marks }, { name: "blanks", value: blanks(m) }],
})

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the deal, the cursor and every mark.
snapshot : Model -> Str
snapshot = |m| Tape.write("BN1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "BN1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal, solved square by square.
route_zero : Str
route_zero = "xxdxxdxddxxasxxaaaxsxxdxddddxxasxxaxxaxaaxsxxdxdxxdxdxxdsxxaxaxxaxaxxax"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.marks == 38 and points(out) == 600 and restore(snapshot(out)) == out
}
expect deal(0, 2) == [0, 0, 0, 1, 0, 1, 0, 1, 2, 0, 1, 2, 0, 0, 2, 1, 1, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]
expect List.take_first(deal(5, 3), 16) == [0, 1, 1, 0, 0, 2, 0, 1, 2, 0, 0, 0, 2, 2, 1, 0] and List.fold(deal(5, 3), 0, |a, v| a + v) == 37
expect List.fold(deal(7, 1), 0, |a, v| a + v) == 26 and blanks(start(0, 3)) == 40 and blanks(start(0, 1)) == 18 and blanks(init(0)) == 24
expect Str.contains(view(init(0)), "[.] .  . (0) . (0)\n . (0)(1) . (0)(1)\n .  . (1)(0)(0) . \n . (1) .  .  . (0)\n .  .  .  .  . (0)\n .  .  .  .  .  . \n                  \n")
expect {
    over_full = play(init(0), "xdx")
    bad_rows(over_full) == [Bool.True, Bool.False, Bool.False, Bool.False, Bool.False, Bool.False] and !List.any(bad_cols(over_full), |b| b) and Str.contains(view(over_full), " 0 [0] . (0) . (0) !\n")
}
expect play(init(0), "xxx").board == init(0).board and play(init(0), "xxx").marks == 3
expect play(init(0), "dddx").path == "ddd" and play(init(0), "wa").path == "" and play(init(0), "dddddddd").cx == 5
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and List.len(harder.board) == 64 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxd"))) == play(init(5), "vxd")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("BN1104") == init(0) and restore("BN1002") == init(0) and restore("BN1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(view(play(init(0), route_zero)), "Solved!")
# Direct entry, live score and clean-line feedback.
expect (List.get(play(init(0), "1").board, 0) ?? 0) == 2 and play(init(0), "11").marks == 1 and play(init(0), "10").marks == 2
expect play(init(0), "1c").board == init(0).board and restore(snapshot(play(init(0), "10dc"))) == play(init(0), "10dc")
expect points(init(0)) == 0 and points(play(init(0), "x")) == 10 and clean_lines(init(0)) == 0
expect clean_lines(play(init(0), route_zero)) == 12 and points(play(init(0), "xdx")) == 0
