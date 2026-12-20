import kit.Commands
import kit.Panel

## Mini Crossword: fill a five-by-five grid from its across and down clues.
##
## Cells are row-major indices 0 to 24; commands use 1-based rows and
## columns. A cell holds 35 (#) for a block, 0 when empty, or an uppercase
## letter. A mark is 0 for none, 1 for a letter that a check found wrong,
## or 2 for a revealed letter, which can no longer change. The seed picks a
## puzzle from the bank. The puzzle is solved when every cell matches the
## answer key. The key never appears in the view or the records.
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

Clue : { number : U64, across : Bool, text : Str }
Puzzle : { rows : List(Str), clues : List(Clue) }
Entry : { number : U64, across : Bool, start : U64, len : U64 }

Model : {
    puzzle : U64,
    cells : List(U8),
    marks : List(U8),
    cursor : U64,
    across : Bool,
    checks : U64,
    reveals : U64,
    message : Str,
    ok : Bool,
}

title = "Mini Crossword"
app_id = "mini-crossword"
help = "Enter across 1 WORD or down 2 WORD to fill an answer, or go 2 1, turn and type WORD to type from a square. check checks every letter, check 2 3 one letter, reveal 2 3 shows one, and erase 2 3 clears one. A dot in an answer clears that square. next or puzzle 1 to 8 starts another grid."

## ---- puzzle bank -----------------------------------------------------------

a : U64, Str -> Clue
a = |number, text| { number, across: Bool.True, text }

d : U64, Str -> Clue
d = |number, text| { number, across: Bool.False, text }

bank : List(Puzzle)
bank = [
    {
        rows: ["#CRAB", "WHITE", "AISLE", "SMEAR", "HENS#"],
        clues: [
            a(1, "Sideways-walking shellfish"), a(5, "Color of fresh snow"), a(6, "Walkway between rows of seats"),
            a(7, "Smudge, as wet paint"), a(8, "Egg layers in a coop"),
            d(1, "Ring like a doorbell"), d(2, "Up, as bread dough or the sun"), d(3, "Book of maps"),
            d(4, "Pub pint, often"), d(5, "Clean with soap and water"),
        ],
    },
    {
        rows: ["#RAFT", "HELLO", "OTTER", "GREEN", "SORT#"],
        clues: [
            a(1, "Log float for a river trip"), a(5, "Friendly greeting"), a(6, "River swimmer that floats on its back"),
            a(7, "Color of grass"), a(8, "Put in order"),
            d(1, "Old-fashioned in style, on purpose"), d(2, "Change, as a hem"), d(3, "Group of ships"),
            d(4, "Ripped"), d(5, "Pigs, or keeps all to oneself"),
        ],
    },
    {
        rows: ["#PEST", "COACH", "ALGAE", "RALLY", "TREE#"],
        clues: [
            a(1, "Annoying insect or person"), a(5, "Team leader on the sidelines"), a(6, "Green growth on a pond"),
            a(7, "Big gathering, or a comeback"), a(8, "Oak or maple"),
            d(1, "Like a bear on Arctic ice"), d(2, "Bird on many national seals"), d(3, "Fish covering, or a bathroom weigher"),
            d(4, "Those people"), d(5, "Shopping ___"),
        ],
    },
    {
        rows: ["DEEP#", "INLET", "EVADE", "TOTAL", "#YELL"],
        clues: [
            a(1, "Like the ocean floor"), a(5, "Narrow arm of the sea"), a(7, "Dodge"), a(8, "Sum"), a(9, "Shout"),
            d(1, "Eating plan"), d(2, "Diplomatic messenger"), d(3, "Fill with joy"), d(4, "Bike part pushed by a foot"),
            d(6, "Say, or a poker giveaway"),
        ],
    },
    {
        rows: ["GEAR#", "RADAR", "ATONE", "MERGE", "#NEED"],
        clues: [
            a(1, "Camping equipment"), a(5, "Speed trap device"), a(7, "Make amends"), a(8, "Combine, as two lanes"),
            a(9, "Must have"),
            d(1, "Metric weight unit"), d(2, "Consumed"), d(3, "Love dearly"), d(4, "Kitchen stove, or mountain chain"),
            d(6, "Marsh grass, or clarinet part"),
        ],
    },
    {
        rows: ["#FLU#", "GRAND", "AUDIO", "PILOT", "#TEN#"],
        clues: [
            a(1, "Winter bug"), a(4, "Magnificent, or a thousand dollars"), a(6, "Sound part of a video"),
            a(7, "Cockpit occupant"), a(8, "Number of fingers"),
            d(1, "Apple or orange"), d(2, "Soup server"), d(3, "Joining together"), d(4, "Opening or space"),
            d(5, "Period, in an email address"),
        ],
    },
    {
        rows: ["#VAT#", "TALON", "ALIKE", "RIVET", "#DEN#"],
        clues: [
            a(1, "Large tank for wine"), a(4, "Hawk's claw"), a(6, "Similar"), a(7, "Metal fastener on jeans"),
            a(8, "Lion's home"),
            d(1, "Legitimate"), d(2, "Living"), d(3, "Arcade coin"), d(4, "Road-paving goo"), d(5, "Tennis court divider"),
        ],
    },
    {
        rows: ["##BAG", "#CAGE", "EASEL", "AVID#", "TEN##"],
        clues: [
            a(1, "Grocery sack"), a(4, "Bird's home"), a(5, "Painter's stand"), a(6, "Keen"), a(7, "Perfect score, sometimes"),
            d(1, "Sink or river valley"), d(2, "Grown old"), d(3, "Hair product"), d(4, "Bat's home"), d(5, "Have a meal"),
        ],
    },
]

puzzle_count : U64
puzzle_count = 8

block : U8
block = 35

## ---- small helpers -----------------------------------------------------------

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

squares : List(U64)
squares = indices(25)

at8 : List(U8), U64 -> U8
at8 = |items, i| List.get(items, i) ?? 0

put8 : List(U8), U64, U8 -> List(U8)
put8 = |items, i, value_now| List.set(items, i, value_now) ?? items

lower : List(U8) -> List(U8)
lower = |bytes| List.map(bytes, |c| if c >= 65 and c <= 90 { c + 32 } else { c })

lower_text : Str -> Str
lower_text = |text| Str.from_utf8_lossy(lower(Str.to_utf8(text)))

number_of : Str -> U64
number_of = |word| U64.from_str(word) ?? 0

no_puzzle : Puzzle
no_puzzle = { rows: [], clues: [] }

puzzle_at : U64 -> Puzzle
puzzle_at = |p| List.get(bank, p) ?? no_puzzle

key_of : U64 -> List(U8)
key_of = |p| List.fold(puzzle_at(p).rows, [], |acc, row| List.concat(acc, Str.to_utf8(row)))

open : List(U8), U64 -> Bool
open = |key, i| i < 25 and at8(key, i) != block and at8(key, i) != 0

## ---- entries -----------------------------------------------------------------

step_of : Bool -> U64
step_of = |across| if across { 1 } else { 5 }

## True when cell `i` is in the same row (across) or still on the grid (down)
## as an entry that starts at `start`.
in_line : U64, U64, Bool -> Bool
in_line = |start, i, across| if across { i < 25 and i / 5 == start / 5 } else { i < 25 }

## The open cells from `start` onward in one direction, up to a block or the edge.
run_from : List(U8), U64, Bool -> List(U64)
run_from = |key, start, across| {
    step = step_of(across)
    List.fold_until(indices(5), [], |acc, k| {
        i = start + k * step
        if in_line(start, i, across) and open(key, i) { Continue(List.append(acc, i)) } else { Break(acc) }
    })
}

left_closed : List(U8), U64 -> Bool
left_closed = |key, i| if i % 5 == 0 { Bool.True } else { !open(key, i - 1) }

top_closed : List(U8), U64 -> Bool
top_closed = |key, i| if i < 5 { Bool.True } else { !open(key, i - 5) }

starts : List(U8), U64, Bool -> Bool
starts = |key, i, across|
    if !open(key, i) { Bool.False }
    else if across { left_closed(key, i) and List.len(run_from(key, i, Bool.True)) >= 2 }
    else { top_closed(key, i) and List.len(run_from(key, i, Bool.False)) >= 2 }

Numbering : { n : U64, out : List(Entry) }

## Entries in standard crossword numbering: reading order, one number for
## each square that starts an across or a down entry.
entries : List(U8) -> List(Entry)
entries = |key| {
    numbered = List.fold(squares, { n: 0, out: [] }, |acc, i| {
        sa = starts(key, i, Bool.True)
        sd = starts(key, i, Bool.False)
        if sa or sd {
            num = acc.n + 1
            with_across = if sa { List.append(acc.out, { number: num, across: Bool.True, start: i, len: List.len(run_from(key, i, Bool.True)) }) } else { acc.out }
            with_down = if sd { List.append(with_across, { number: num, across: Bool.False, start: i, len: List.len(run_from(key, i, Bool.False)) }) } else { with_across }
            { n: num, out: with_down }
        } else {
            acc
        }
    })
    numbered.out
}

entry_cells : Entry -> List(U64)
entry_cells = |e| List.map(indices(e.len), |k| e.start + k * step_of(e.across))

clue_text : Puzzle, Entry -> Str
clue_text = |puzzle, e| match List.find_first(puzzle.clues, |c| c.number == e.number and c.across == e.across) {
    Ok(c) => c.text
    Err(_) => ""
}

direction : Bool -> Str
direction = |across| if across { "Across" } else { "Down" }

## ---- state -------------------------------------------------------------------

fresh : U64 -> Model
fresh = |p| {
    key = key_of(p)
    first = List.find_first(squares, |i| open(key, i)) ?? 0
    {
        puzzle: p,
        cells: List.map(key, |c| if c == block { block } else { 0 }),
        marks: List.repeat(0, 25),
        cursor: first,
        across: Bool.True,
        checks: 0,
        reveals: 0,
        message: "Puzzle ${(p + 1).to_str()} of 8. ${help}",
        ok: Bool.True,
    }
}

init : U64 -> Model
init = |seed| fresh(seed % puzzle_count)

solved : Model -> Bool
solved = |m| m.cells == key_of(m.puzzle)

filled_count : Model -> U64
filled_count = |m| List.count_if(m.cells, |c| c != 0 and c != block)

open_count : Model -> U64
open_count = |m| List.count_if(key_of(m.puzzle), |c| c != block)

fail : Model, Str -> Model
fail = |m, text| { ..m, ok: Bool.False, message: text }

place : U64 -> Str
place = |i| "row ${(i / 5 + 1).to_str()}, column ${(i % 5 + 1).to_str()}"

solved_message : Model -> Str
solved_message = |m|
    if m.checks == 0 and m.reveals == 0 { "Solved! A clean solve with no checks or reveals. Enter next for another grid." }
    else { "Solved with ${m.checks.to_str()} letters checked and ${m.reveals.to_str()} revealed. Enter next for another grid." }

## After a change: announce a solve, or keep the given message.
settle : Model, Str -> Model
settle = |m, text| if solved(m) { { ..m, ok: Bool.True, message: solved_message(m) } } else { { ..m, ok: Bool.True, message: text } }

## ---- writing letters -----------------------------------------------------------

Letters : { ok : Bool, bytes : List(U8) }

## Letters A to Z in either case, or a dot that clears the square.
letters_of : Str -> Letters
letters_of = |word| {
    raw = Str.to_utf8(word)
    bytes = List.map(raw, |c| if c >= 97 and c <= 122 { c - 32 } else if c == 46 { 0 } else { c })
    good = List.all(bytes, |c| c == 0 or (c >= 65 and c <= 90))
    { ok: good and !List.is_empty(bytes), bytes }
}

Write : { cells : List(U8), marks : List(U8), bad : U64 }

## Writes letters into squares. A revealed square keeps its letter; any
## other letter there makes `bad` that square.
write : Model, List(U64), List(U8) -> Write
write = |m, spots, letters| List.fold(indices(List.len(spots)), { cells: m.cells, marks: m.marks, bad: 99 }, |acc, k| {
    pos = List.get(spots, k) ?? 0
    ch = at8(letters, k)
    old = at8(acc.cells, pos)
    if acc.bad != 99 {
        acc
    } else if at8(acc.marks, pos) == 2 {
        if ch == old { acc } else { { ..acc, bad: pos } }
    } else if ch == old {
        acc
    } else {
        { cells: put8(acc.cells, pos, ch), marks: put8(acc.marks, pos, 0), bad: 99 }
    }
})

revealed_text : Model, U64 -> Str
revealed_text = |m, pos| "The square at ${place(pos)} was revealed as ${Str.from_utf8_lossy([at8(key_of(m.puzzle), pos)])} and can't change."

commit : Model, List(U64), List(U8), U64, Bool, Str -> Model
commit = |m, spots, letters, cursor, across, text| {
    w = write(m, spots, letters)
    if w.bad != 99 { fail(m, revealed_text(m, w.bad)) }
    else { settle({ ..m, cells: w.cells, marks: w.marks, cursor, across }, text) }
}

fill_entry : Model, Bool, Str, Str -> Model
fill_entry = |m, across, num_word, word| {
    key = key_of(m.puzzle)
    num = number_of(num_word)
    found = List.find_first(entries(key), |e| e.number == num and e.across == across)
    match found {
        Ok(e) => {
            letters = letters_of(word)
            if !letters.ok { fail(m, "Use only the letters A to Z, or a dot to clear a square.") }
            else if List.len(letters.bytes) != e.len { fail(m, "${num.to_str()} ${direction(across)} has ${e.len.to_str()} squares.") }
            else {
                typed = Str.from_utf8_lossy(List.map(letters.bytes, |c| if c == 0 { 46 } else { c }))
                commit(m, entry_cells(e), letters.bytes, e.start, across, "Entered ${typed} at ${num.to_str()} ${direction(across)}.")
            }
        }
        Err(_) => fail(m, "There is no ${num_word} ${direction(across)} in this grid.")
    }
}

## The square at a 1-based row and column, or 99.
square_at : List(Str) -> U64
square_at = |pair| {
    row = number_of(List.get(pair, 0) ?? "")
    col = number_of(List.get(pair, 1) ?? "")
    if row >= 1 and row <= 5 and col >= 1 and col <= 5 { (row - 1) * 5 + col - 1 } else { 99 }
}

## The square named by two words, when it is open.
open_square : Model, List(Str) -> U64
open_square = |m, pair| {
    pos = square_at(pair)
    if pos == 99 or !open(key_of(m.puzzle), pos) { 99 } else { pos }
}

bad_square : Str
bad_square = "Name an open square by row and column, each 1 to 5, such as 2 1."

type_letters : Model, Str -> Model
type_letters = |m, word| {
    letters = letters_of(word)
    run = run_from(key_of(m.puzzle), m.cursor, m.across)
    n = List.len(letters.bytes)
    if !letters.ok { fail(m, "Use only the letters A to Z, or a dot to clear a square.") }
    else if n > List.len(run) { fail(m, "Only ${List.len(run).to_str()} squares remain ${lower_text(direction(m.across))} from ${place(m.cursor)}.") }
    else {
        spots = List.take_first(run, n)
        landing = List.get(run, n) ?? (List.get(run, n - 1) ?? m.cursor)
        noun = if n == 1 { "letter" } else { "letters" }
        commit(m, spots, letters.bytes, landing, m.across, "Typed ${n.to_str()} ${noun} ${lower_text(direction(m.across))} from ${place(m.cursor)}.")
    }
}

check_all : Model -> Model
check_all = |m| {
    key = key_of(m.puzzle)
    spots = List.keep_if(squares, |i| open(key, i) and at8(m.cells, i) != 0 and at8(m.marks, i) != 2)
    wrong = List.keep_if(spots, |i| at8(m.cells, i) != at8(key, i))
    if List.is_empty(spots) { fail(m, "Fill some letters first.") }
    else {
        marks = List.map_with_index(m.marks, |mark, i| if mark == 2 { 2 } else if List.any(wrong, |w| w == i) { 1 } else { 0 })
        total = List.len(spots)
        text = if List.is_empty(wrong) { "Checked ${total.to_str()} letters: all correct." } else { "Checked ${total.to_str()} letters: ${List.len(wrong).to_str()} wrong, marked with !." }
        { ..m, marks, checks: m.checks + total, ok: Bool.True, message: text }
    }
}

check_one : Model, U64 -> Model
check_one = |m, pos| {
    key = key_of(m.puzzle)
    if at8(m.cells, pos) == 0 { fail(m, "The square at ${place(pos)} is empty.") }
    else if at8(m.marks, pos) == 2 { fail(m, "The square at ${place(pos)} was revealed.") }
    else if at8(m.cells, pos) == at8(key, pos) { { ..m, marks: put8(m.marks, pos, 0), checks: m.checks + 1, ok: Bool.True, message: "The letter at ${place(pos)} is right." } }
    else { { ..m, marks: put8(m.marks, pos, 1), checks: m.checks + 1, ok: Bool.True, message: "The letter at ${place(pos)} is wrong, marked with !." } }
}

reveal_one : Model, U64 -> Model
reveal_one = |m, pos| {
    key = key_of(m.puzzle)
    if at8(m.marks, pos) == 2 { fail(m, "The square at ${place(pos)} is already revealed.") }
    else {
        shown = { ..m, cells: put8(m.cells, pos, at8(key, pos)), marks: put8(m.marks, pos, 2), reveals: m.reveals + 1 }
        settle(shown, "Revealed the letter at ${place(pos)}.")
    }
}

## ---- commands ----------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, _pid, raw| match Commands.read(raw, 200) {
    TooLong => fail(m, "Use at most 200 UTF-8 bytes. Enter help for the commands.")
    Multiline => fail(m, Commands.multiline_message)
    Help => { ..m, ok: Bool.True, message: help }
    Reset => init(0)
    Example => fill_entry(fresh(0), Bool.True, "1", "crab")
    Submit(words) => apply(m, words)
}

editing : List(Str)
editing = ["across", "a", "down", "d", "type", "erase", "check", "reveal"]

apply : Model, List(Str) -> Model
apply = |m, words| {
    verb = lower_text(Commands.arg(words, 0))
    rest = List.drop_first(words, 1)
    count = List.len(rest)
    if verb == "next" and count == 0 {
        fresh((m.puzzle + 1) % puzzle_count)
    } else if verb == "puzzle" and count == 1 {
        p = number_of(Commands.arg(words, 1))
        if p >= 1 and p <= puzzle_count { fresh(p - 1) } else { fail(m, "Choose a puzzle from 1 to 8.") }
    } else if verb == "turn" and count == 0 {
        flipped = !m.across
        { ..m, across: flipped, ok: Bool.True, message: "Typing ${lower_text(direction(flipped))} from ${place(m.cursor)}." }
    } else if verb == "go" and count == 2 {
        pos = open_square(m, rest)
        if pos == 99 { fail(m, bad_square) } else { { ..m, cursor: pos, ok: Bool.True, message: "Cursor at ${place(pos)}, typing ${lower_text(direction(m.across))}." } }
    } else if List.any(editing, |e| e == verb) and solved(m) {
        fail(m, "This grid is solved. Enter next for another.")
    } else if (verb == "across" or verb == "a") and count == 2 {
        fill_entry(m, Bool.True, Commands.arg(words, 1), Commands.arg(words, 2))
    } else if (verb == "down" or verb == "d") and count == 2 {
        fill_entry(m, Bool.False, Commands.arg(words, 1), Commands.arg(words, 2))
    } else if verb == "type" and count == 1 {
        type_letters(m, Commands.arg(words, 1))
    } else if verb == "check" and count == 0 {
        check_all(m)
    } else if (verb == "check" or verb == "reveal" or verb == "erase") and count == 2 {
        pos = open_square(m, rest)
        if pos == 99 { fail(m, bad_square) }
        else if verb == "check" { check_one(m, pos) }
        else if verb == "reveal" { reveal_one(m, pos) }
        else { commit(m, [pos], [0], pos, m.across, "Cleared the square at ${place(pos)}.") }
    } else {
        fail(m, "Unknown command. ${help}")
    }
}

## ---- view --------------------------------------------------------------------

cell_text : Model, U64 -> Str
cell_text = |m, i| {
    c = at8(m.cells, i)
    shown = if c == 0 { "_" } else { Str.from_utf8_lossy([c]) }
    mark = at8(m.marks, i)
    suffix = if mark == 1 { "!" } else if mark == 2 { "*" } else { " " }
    "${shown}${suffix} "
}

grid_lines : Model -> List(Str)
grid_lines = |m| {
    rows = List.map(indices(5), |r| Str.trim("${(r + 1).to_str()} ${Str.join_with(List.map(indices(5), |c| cell_text(m, r * 5 + c)), "")}"))
    List.prepend(rows, "  1  2  3  4  5")
}

clue_lines : Model, Bool -> List(Str)
clue_lines = |m, across| {
    puzzle = puzzle_at(m.puzzle)
    picked = List.keep_if(entries(key_of(m.puzzle)), |e| e.across == across)
    List.prepend(List.map(picked, |e| "${e.number.to_str()}. ${clue_text(puzzle, e)} (${e.len.to_str()})"), direction(across))
}

lines : Model -> List(Str)
lines = |m| {
    head = "Puzzle ${(m.puzzle + 1).to_str()} of 8, cursor at ${place(m.cursor)} typing ${lower_text(direction(m.across))}"
    tally = "Filled ${filled_count(m).to_str()} of ${open_count(m).to_str()}. Checked ${m.checks.to_str()}, revealed ${m.reveals.to_str()}."
    List.append(List.concat(List.concat(List.prepend(grid_lines(m), head), clue_lines(m, Bool.True)), clue_lines(m, Bool.False)), tally)
}

wants : Model -> Str
wants = |_m| "{}"

panel : Model -> Panel.Data
panel = |m| { app_id, title, lines: lines(m), message: m.message, ok: m.ok }

view : Model -> Str
view = |m| layout(m, 80, 24)

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| Panel.with_help(panel(m), "Try an example")

stdio_view : Model -> Str
stdio_view = |m| Panel.text(panel(m))

records : Model -> Str
records = |m| Panel.records(panel(m))

## ---- snapshot ----------------------------------------------------------------

## MC1|puzzle|cells|marks|cursor|direction|checks|reveals, with # for a
## block and . for an empty square.
snapshot : Model -> Str
snapshot = |m| {
    cells = Str.from_utf8_lossy(List.map(m.cells, |c| if c == 0 { 46 } else { c }))
    marks = Str.from_utf8_lossy(List.map(m.marks, |k| k + 48))
    way = if m.across { "a" } else { "d" }
    "MC1|${(m.puzzle + 1).to_str()}|${cells}|${marks}|${m.cursor.to_str()}|${way}|${m.checks.to_str()}|${m.reveals.to_str()}"
}

part : List(Str), U64 -> Str
part = |parts, i| List.get(parts, i) ?? ""

## Every square agrees with the key's blocks, a wrong mark sits on a wrong
## letter, a revealed square holds the key's letter, and the reveal count
## matches the revealed squares.
consistent : Model -> Bool
consistent = |m| {
    key = key_of(m.puzzle)
    squares_ok = List.all(squares, |i| {
        c = at8(m.cells, i)
        k = at8(key, i)
        mark = at8(m.marks, i)
        shape = if k == block { c == block and mark == 0 } else { c == 0 or (c >= 65 and c <= 90) }
        marked = if mark == 1 { c != 0 and c != k } else if mark == 2 { c == k } else { mark == 0 }
        shape and marked
    })
    List.len(m.cells) == 25 and List.len(m.marks) == 25 and squares_ok and open(key, m.cursor) and
        m.reveals == List.count_if(m.marks, |k| k == 2) and m.checks <= 10000
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "|")
    p = number_of(part(parts, 1))
    if List.len(parts) != 8 or part(parts, 0) != "MC1" or p < 1 or p > puzzle_count or Str.count_utf8_bytes(text) > 120 {
        init(0)
    } else {
        cells = List.map(Str.to_utf8(part(parts, 2)), |c| if c == 46 { 0 } else { c })
        marks = List.map(Str.to_utf8(part(parts, 3)), |c| if c >= 48 and c <= 50 { c - 48 } else { 9 })
        way = part(parts, 5)
        candidate = {
            puzzle: p - 1,
            cells,
            marks,
            cursor: number_of(part(parts, 4)),
            across: way == "a",
            checks: number_of(part(parts, 6)),
            reveals: number_of(part(parts, 7)),
            message: "Restored puzzle ${p.to_str()} of 8.",
            ok: Bool.True,
        }
        if (way == "a" or way == "d") and consistent(candidate) and snapshot(candidate) == text {
            settle(candidate, candidate.message)
        } else {
            init(0)
        }
    }
}

## ---- tests -------------------------------------------------------------------

answer : List(U8), Entry -> Str
answer = |key, e| Str.from_utf8_lossy(List.map(entry_cells(e), |i| at8(key, i)))

## Fills one direction's answers from the key, one command each.
solve_by : U64, Bool -> Model
solve_by = |p, across| {
    key = key_of(p)
    verb = if across { "across" } else { "down" }
    picked = List.keep_if(entries(key), |e| e.across == across)
    List.fold(picked, fresh(p), |m, e| update(m, 1, "${verb} ${e.number.to_str()} ${answer(key, e)}"))
}

play : Model, List(Str) -> Model
play = |m, cmds| List.fold(cmds, m, |acc, cmd| update(acc, 1, cmd))

every_puzzle : List(U64)
every_puzzle = indices(8)

# Every grid numbers ten entries, each with a clue, and every answer is a
# real word of two or more letters.
expect List.all(every_puzzle, |p| {
    found = entries(key_of(p))
    List.len(found) == 10 and List.len(puzzle_at(p).clues) == 10 and
        List.all(found, |e| clue_text(puzzle_at(p), e) != "" and e.len >= 3)
})
expect List.all(every_puzzle, |p| List.all(puzzle_at(p).clues, |c| List.any(entries(key_of(p)), |e| e.number == c.number and e.across == c.across)))
expect List.all(every_puzzle, |p| List.len(key_of(p)) == 25)
# Answering every across clue, or every down clue, solves each grid cleanly.
expect List.all(every_puzzle, |p| {
    by_across = solve_by(p, Bool.True)
    by_down = solve_by(p, Bool.False)
    solved(by_across) and solved(by_down) and by_across.cells == by_down.cells and
        Str.starts_with(by_across.message, "Solved! A clean solve")
})
# The key never shows before it is entered.
expect List.all(every_puzzle, |p| {
    key = key_of(p)
    shown = records(fresh(p))
    List.all(entries(key), |e| !Str.contains(shown, answer(key, e)))
})
expect init(9).puzzle == 1 and init(0) == fresh(0) and init(7).puzzle == 7
expect lines(fresh(0)) == [
    "Puzzle 1 of 8, cursor at row 1, column 2 typing across",
    "  1  2  3  4  5",
    "1 #  _  _  _  _",
    "2 _  _  _  _  _",
    "3 _  _  _  _  _",
    "4 _  _  _  _  _",
    "5 _  _  _  _  #",
    "Across",
    "1. Sideways-walking shellfish (4)",
    "5. Color of fresh snow (5)",
    "6. Walkway between rows of seats (5)",
    "7. Smudge, as wet paint (5)",
    "8. Egg layers in a coop (4)",
    "Down",
    "1. Ring like a doorbell (5)",
    "2. Up, as bread dough or the sun (5)",
    "3. Book of maps (5)",
    "4. Pub pint, often (4)",
    "5. Clean with soap and water (4)",
    "Filled 0 of 23. Checked 0, revealed 0.",
]
expect {
    shown = update(fresh(3), 1, "example")
    shown.message == "Entered CRAB at 1 Across." and List.get(lines(shown), 2) == Ok("1 #  C  R  A  B") and shown.puzzle == 0
}
expect List.map(entries(key_of(7)), |e| e.number) == [1, 1, 2, 3, 4, 4, 5, 5, 6, 7]
expect List.get(clue_lines(fresh(7), Bool.False), 1) == Ok("1. Sink or river valley (5)")
# Typing from the cursor, turning and moving.
expect {
    typed = play(fresh(0), ["go 2 1", "type white"])
    typed.cursor == 9 and typed.message == "Typed 5 letters across from row 2, column 1." and
        List.get(lines(typed), 3) == Ok("2 W  H  I  T  E")
}
expect {
    down = play(fresh(0), ["go 1 2", "turn", "type chi"])
    down.cursor == 16 and !down.across and down.message == "Typed 3 letters down from row 1, column 2." and
        List.get(lines(down), 4) == Ok("3 _  I  _  _  _")
}
expect play(fresh(0), ["go 1 5", "turn", "type beer"]).cursor == 19
expect play(fresh(0), ["go 5 4", "type s"]).cursor == 23
# Checks mark wrong letters and count; a correct entry clears the mark.
wrong = play(fresh(0), ["across 1 crag", "check"])
expect wrong.message == "Checked 4 letters: 1 wrong, marked with !." and wrong.checks == 4 and List.get(lines(wrong), 2) == Ok("1 #  C  R  A  G!")
expect {
    again = play(wrong, ["check 1 5", "check 1 2"])
    again.checks == 6 and again.message == "The letter at row 1, column 2 is right." and at8(again.marks, 4) == 1
}
expect {
    fixed = play(wrong, ["across 1 crab"])
    at8(fixed.marks, 4) == 0 and play(fixed, ["check"]).message == "Checked 4 letters: all correct."
}
expect play(fresh(0), ["across 1 c.ab"]).cells == play(fresh(0), ["across 1 crab", "erase 1 3"]).cells
expect filled_count(play(fresh(0), ["across 1 c.ab"])) == 3
# A revealed letter is fixed; solving with help says so.
shown_c = play(fresh(0), ["reveal 1 2"])
expect List.get(lines(shown_c), 2) == Ok("1 #  C* _  _  _") and shown_c.reveals == 1 and shown_c.message == "Revealed the letter at row 1, column 2."
expect {
    refused = update(shown_c, 1, "across 1 drab")
    !refused.ok and refused.message == "The square at row 1, column 2 was revealed as C and can't change." and refused.cells == shown_c.cells
}
expect !update(shown_c, 1, "erase 1 2").ok and !update(shown_c, 1, "reveal 1 2").ok and !update(shown_c, 1, "check 1 2").ok
expect update(shown_c, 1, "across 1 crab").ok
expect {
    key = key_of(0)
    done = List.fold(List.keep_if(entries(key), |e| e.across), shown_c, |m, e| update(m, 1, "across ${e.number.to_str()} ${answer(key, e)}"))
    solved(done) and done.message == "Solved with 0 letters checked and 1 revealed. Enter next for another grid." and
        !update(done, 1, "across 1 crab").ok and !update(done, 1, "check").ok and update(done, 1, "next").puzzle == 1 and
        update(done, 1, "go 2 2").ok and restore(snapshot(done)).message == done.message
}
expect solved(play(fresh(5), ["reveal 1 2", "reveal 1 3", "reveal 1 4", "across 4 grand", "across 6 audio", "across 7 pilot", "across 8 ten"]))
# Malformed and impossible commands are typed errors that change nothing.
started = play(fresh(0), ["across 5 white"])
expect {
    bad = ["across 2 abc", "across 1 crabs", "across 1 cr4b", "go 1 1", "go 6 1", "go 1", "puzzle 9", "puzzle 0",
        "type crabsx", "check 5 5", "reveal 0 2", "erase 1 1", "turn now", "next please", "down 9 abc", "fly", "across 1"]
    List.all(bad, |cmd| {
        after = update(started, 1, cmd)
        !after.ok and after.cells == started.cells and after.marks == started.marks and after.cursor == started.cursor
    })
}
expect update(started, 1, "across 2 abc").message == "There is no 2 Across in this grid."
expect update(started, 1, "across 1 crabs").message == "1 Across has 4 squares."
expect update(started, 1, "type crabsx").message == "Only 5 squares remain across from row 2, column 1."
expect update(fresh(0), 1, "check").message == "Fill some letters first." and update(fresh(0), 1, "check 1 2").message == "The square at row 1, column 2 is empty."
expect !update(fresh(0), 1, Str.from_utf8_lossy(List.repeat(97, 201))).ok and !update(fresh(0), 1, "across 1\ncrab").ok
expect update(started, 1, "help").message == help and update(started, 1, "reset") == init(0) and update(started, 1, "puzzle 4").puzzle == 3
# Snapshots hold the whole board and restore exactly.
expect snapshot(fresh(0)) == "MC1|1|#.......................#|0000000000000000000000000|1|a|0|0"
expect List.all([fresh(2), wrong, shown_c, started, play(fresh(7), ["go 3 1", "turn", "type eat", "check", "reveal 1 3"])], |m| snapshot(restore(snapshot(m))) == snapshot(m))
expect restore(snapshot(wrong)).checks == 4 and restore(snapshot(wrong)).marks == wrong.marks and restore(snapshot(shown_c)).reveals == 1
expect restore("bad") == init(0) and restore("") == init(0) and restore("MC1|9|#.......................#|0000000000000000000000000|1|a|0|0") == init(0)
expect {
    tampered = [
        "MC1|1|..........................|0000000000000000000000000|1|a|0|0",
        "MC1|1|#.......................#|0000000000000000000000000|0|a|0|0",
        "MC1|1|#.......................#|0000000000000000000000000|1|x|0|0",
        "MC1|1|#.......................#|0000000000000000000000000|1|a|0|1",
        "MC1|1|#X......................#|0200000000000000000000000|1|a|0|1",
        "MC1|1|#C......................#|0100000000000000000000000|1|a|1|0",
        "MC1|1|#c......................#|0000000000000000000000000|1|a|0|0",
        "MC1|1|#.......................#|0000000000000000000000000|01|a|0|0",
        "MC1|1|#.......................#|0000000000000000000000000|1|a|0|0|",
    ]
    List.all(tampered, |t| restore(t) == init(0))
}
expect restore("MC1|1|#C......................#|0200000000000000000000000|1|a|0|1").reveals == 1
# A full game, restoring after every command, finishes the same way.
expect {
    steps = ["go 2 1", "type whale", "check", "across 5 white", "turn", "go 1 2", "type chime", "reveal 3 1",
        "across 6 aisle", "across 7 smear", "down 4 beer", "across 8 hens", "down 3 atlas", "down 2 risen"]
    walked = List.fold(steps, { m: fresh(0), ok: Bool.True }, |acc, cmd| {
        next_m = update(acc.m, 1, cmd)
        { m: next_m, ok: acc.ok and next_m.ok and snapshot(restore(snapshot(next_m))) == snapshot(next_m) }
    })
    walked.ok and solved(walked.m) and walked.m.checks == 5 and walked.m.reveals == 1
}
