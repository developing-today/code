import lib.RocJson
import kit.Commands
import kit.Panel
import graph.RunGraph
import sim.SimSnapshot
import lib.RocList
import primitives.Cohort

## Mini Crossword: fill a five-by-five grid from its across and down clues.
##
## 16 curated 5x5 puzzles (puzzles 1..8 preserved verbatim for test-web.mjs, plus
## 8 new verified grids 9..16). Supports across/down/type/go/turn/check/check-word/
## hint/reveal/erase/puzzle/next, strike/reveal/hint budgets with a real fail
## state, escalating rounds on next-after-solve, anti-farming (undo never
## refunds costs, assisted restarts are tainted, counted grids don't recount),
## clean-solve streak tracking, canonical app_result
## ("completion"), id.run/v1 + RunGraph + auto_saved persistence, safe byte-walk
## legacy MC1 snapshot decoding (fixing the Roc nightly wasm32 Str.split_on bug),
## and lossless v2 JSON snapshots (integrity-tagged; legacy untagged/MC1 still
## restore, sanitized) with ZERO answer leakage.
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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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

# Integrity tag over every snapshot field: hand-edited streak/score/board
# values no longer restore. (Legacy snapshots without a tag still restore,
# but sanitized - see restore_v2_json.)
integrity_of : Model -> Str
integrity_of = |m| {
    way = if m.across { "a" } else { "d" }
    prev_way = if m.prev_across { "a" } else { "d" }
    f_prev = if m.has_prev { "1" } else { "0" }
    f_counted = if m.solved_counted { "1" } else { "0" }
    f_failed = if m.failed { "1" } else { "0" }
    f_tainted = if m.tainted { "1" } else { "0" }
    flags = "${f_prev}${f_counted}${f_failed}${f_tainted}"
    canonical = "mc-v2|${(m.puzzle + 1).to_str()}|${cells_str(m.cells)}|${marks_str(m.marks)}|${m.cursor.to_str()}|${way}|${m.checks.to_str()}|${m.reveals.to_str()}|${m.hints.to_str()}|${flags}|${cells_str(m.prev_cells)}|${marks_str(m.prev_marks)}|${m.prev_cursor.to_str()}|${prev_way}|${m.prev_checks.to_str()}|${m.prev_reveals.to_str()}|${m.prev_hints.to_str()}|${m.streak.to_str()}|${m.total_solved.to_str()}|${m.seed.to_str()}|${m.round.to_str()}|${m.strikes.to_str()}|${m.solved_mask.to_str()}"
    SimSnapshot.hex_u64(SimSnapshot.fnv1a64(Str.to_utf8(canonical)))
}


Clue : { number : U64, across : Bool, text : Str }
Puzzle : { rows : List(Str), clues : List(Clue) }
Entry : { number : U64, across : Bool, start : U64, len : U64 }

Model : {
    difficulty : Str,
    puzzle : U64,
    cells : List(U8),
    marks : List(U8),
    cursor : U64,
    across : Bool,
    checks : U64,
    reveals : U64,
    hints : U64,
    has_prev : Bool,
    prev_cells : List(U8),
    prev_marks : List(U8),
    prev_cursor : U64,
    prev_across : Bool,
    prev_checks : U64,
    prev_reveals : U64,
    prev_hints : U64,
    streak : U64,
    total_solved : U64,
    solved_counted : Bool,
    round : U64,
    strikes : U64,
    failed : Bool,
    tainted : Bool,
    solved_mask : U64,
    seed : U64,
    message : Str,
    ok : Bool,
}

title = "Mini Crossword"
app_id = "mini-crossword"
help = "GOAL: fill every square correctly. DANGER: wrong letters found by check add strikes, and busting the strike/reveal budget fails the grid. Enter across 1 WORD or down 2 WORD to fill an answer (a/d work too), or go 2 1, turn (flip) and type WORD. Arrows up/down/left/right move the cursor. check checks every letter, check-word across 1 checks one entry, hint suggests a clue (-50 pts, capped), reveal 2 3 shows one letter (reveal alone: cursor square, capped), erase/clear 2 3 clears one (alone: cursor square), undo takes back the last move (never refunds checks, reveals, hints or strikes), restart/again/reset replays this grid keeping your round and streak (an assisted retry earns no clean streak), surrender gives up the grid, and next/rematch or puzzle 1 to 16 starts another grid (next after a solve raises the round: tighter budgets, bigger bonus). Buttons: [Hint] [Check] [Undo] [Reveal] [Erase] [Up] [Down] [Left] [Right] [Turn] [Next] [Restart] [Surrender]."

## ---- puzzle bank (1..8 verbatim, 9..16 new verified grids) -----------------

a : U64, Str -> Clue
a = |number, text| { number, across: Bool.True, text }

d : U64, Str -> Clue
d = |number, text| { number, across: Bool.False, text }

bank : List(Puzzle)
bank = [
    # 1..8 preserved verbatim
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
    # 9..16 new verified 5x5 grids
    {
        rows: ["#TED#", "AWARD", "CIGAR", "ENEMY", "#ERA#"],
        clues: [
            a(1, "Talks series, or a bear's name"), a(4, "Trophy or prize"), a(6, "Rolled tobacco smoke"),
            a(7, "Foe or rival"), a(8, "Historic period"),
            d(1, "Sturdy parcel string"), d(2, "Keen and enthusiastic"), d(3, "Stage play genre"),
            d(4, "Top playing card"), d(5, "Not wet"),
        ],
    },
    {
        rows: ["#FAB#", "ALOUD", "CURIO", "TITLE", "#DAD#"],
        clues: [
            a(1, "Marvelous, in slang"), a(4, "Spoken out so others hear"), a(6, "Unusual collectible"),
            a(7, "Book cover name"), a(8, "Father"),
            d(1, "Flowing liquid or gas"), d(2, "Main artery from the heart"), d(3, "Construct a house"),
            d(4, "Stage performance, or law"), d(5, "Female deer"),
        ],
    },
    {
        rows: ["#SPY#", "AWAIT", "DETER", "DAILY", "#ROD#"],
        clues: [
            a(1, "Secret agent"), a(4, "Look forward to"), a(6, "Discourage from acting"),
            a(7, "Happening every morning"), a(8, "Fishing pole"),
            d(1, "Promise solemnly"), d(2, "Backyard stone terrace"), d(3, "Traffic triangle sign"),
            d(4, "Sum two numbers"), d(5, "Make an effort"),
        ],
    },
    {
        rows: ["##SAD", "#SPUR", "POUTY", "EURO#", "APT##"],
        clues: [
            a(1, "Feeling blue or downcast"), a(4, "Rider's boot-heel spike"), a(5, "Sulking with a pushed-out lower lip"),
            a(6, "Currency used in France and Spain"), a(7, "Fitting or well-suited"),
            d(1, "Sudden burst of speed"), d(2, "Motor car, for short"), d(3, "Not damp or wet"),
            d(4, "Warm bowl of broth and veggies"), d(5, "Tiny green vegetable in a pod"),
        ],
    },
    {
        rows: ["##FAN", "#FIRE", "HABIT", "IDEA#", "PER##"],
        clues: [
            a(1, "Cooling blade device, or ardent supporter"), a(4, "Crackling campfire blaze"), a(5, "Regular daily routine"),
            a(6, "Light-bulb thought"), a(7, "For each, as in miles ___ hour"),
            d(1, "Dietary roughage, or optical strand"), d(2, "Solo opera song"), d(3, "Mesh used to catch butterflies"),
            d(4, "Lose brightness gradually"), d(5, "Side of the pelvis, or stylishly trendy"),
        ],
    },
    {
        rows: ["##PAT", "#CLUE", "ARENA", "GOAT#", "OPT##"],
        clues: [
            a(1, "Gentle tap on the back"), a(4, "Hint for a detective or solver"), a(5, "Indoor stadium for concerts or hockey"),
            a(6, "Bearded mountain climber on a farm"), a(7, "Choose or decide"),
            d(1, "Folded fabric crease"), d(2, "Mom's or dad's sister"), d(3, "Hot steeped leaf drink"),
            d(4, "Harvested field of wheat or corn"), d(5, "In the past"),
        ],
    },
    {
        rows: ["#SLAG", "ATOLL", "COCOA", "HOUND", "ELSE#"],
        clues: [
            a(1, "Smelting furnace byproduct"), a(5, "Ring-shaped coral island"), a(6, "Warm winter chocolate drink"),
            a(7, "Scent-tracking hunting dog"), a(8, "Otherwise"),
            d(1, "Backless bar seat"), d(2, "Central point in geometry"), d(3, "By oneself"),
            d(4, "Pleased and cheerful"), d(5, "Dull persistent pain"),
        ],
    },
    {
        rows: ["#CAMP", "ARMOR", "CABLE", "INLAY", "DEER#"],
        clues: [
            a(1, "Pitch tents in the woods"), a(5, "Knight's protective suit"), a(6, "Heavy braided wire"),
            a(7, "Decorative flush woodwork"), a(8, "Antlered forest grazer"),
            d(1, "Tall construction lifter, or wading bird"), d(2, "Stroll at a relaxed pace"),
            d(3, "Flat grinding back tooth"), d(4, "Animal hunted for food"), d(5, "Sour chemical with low pH"),
        ],
    },
]

puzzle_count : U64
puzzle_count = 16

block : U8
block = 35

## ---- small helpers -----------------------------------------------------------

squares : List(U64)
squares = RocList.indices(25)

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

in_line : U64, U64, Bool -> Bool
in_line = |start, i, across| if across { i < 25 and i / 5 == start / 5 } else { i < 25 }

run_from : List(U8), U64, Bool -> List(U64)
run_from = |key, start, across| {
    step = step_of(across)
    List.fold_until(RocList.indices(5), [], |acc, k| {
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
entry_cells = |e| List.map(RocList.indices(e.len), |k| e.start + k * step_of(e.across))

clue_text : Puzzle, Entry -> Str
clue_text = |puzzle, e| match List.find_first(puzzle.clues, |c| c.number == e.number and c.across == e.across) {
    Ok(c) => c.text
    Err(_) => ""
}

direction : Bool -> Str
direction = |across| if across { "Across" } else { "Down" }

## ---- state -------------------------------------------------------------------

Session : { streak : U64, total_solved : U64, seed : U64, round : U64, solved_mask : U64, tainted : Bool }

fresh : U64 -> Model
fresh = |p| fresh_session(p, { streak: 0, total_solved: 0, seed: p, round: 1, solved_mask: 0, tainted: Bool.False }, "")

fresh_session : U64, Session, Str -> Model
fresh_session = |p, session, note| {
    key = key_of(p)
    first = List.find_first(squares, |i| open(key, i)) ?? 0
    {
        difficulty: "normal",
        puzzle: p,
        cells: List.map(key, |c| if c == block { block } else { 0 }),
        marks: List.repeat(0, 25),
        cursor: first,
        across: Bool.True,
        checks: 0,
        reveals: 0,
        hints: 0,
        has_prev: Bool.False,
        prev_cells: List.repeat(0, 25),
        prev_marks: List.repeat(0, 25),
        prev_cursor: 0,
        prev_across: Bool.True,
        prev_checks: 0,
        prev_reveals: 0,
        prev_hints: 0,
        streak: session.streak,
        total_solved: session.total_solved,
        solved_counted: Bool.False,
        round: session.round,
        strikes: 0,
        failed: Bool.False,
        tainted: session.tainted,
        solved_mask: session.solved_mask,
        seed: session.seed,
        message: "${note}Puzzle ${(p + 1).to_str()} of ${puzzle_count.to_str()} (round ${session.round.to_str()}). ${help}",
        ok: Bool.True,
    }
}

init : U64 -> Model
init = |seed| fresh_session(seed % puzzle_count, { streak: 0, total_solved: 0, seed, round: 1, solved_mask: 0, tainted: Bool.False }, "")

solved : Model -> Bool
solved = |m| m.cells == key_of(m.puzzle)

filled_count : Model -> U64
filled_count = |m| List.count_if(m.cells, |c| c != 0 and c != block)

open_count : Model -> U64
open_count = |m| List.count_if(key_of(m.puzzle), |c| c != block)

strike_limit : Model -> U64
strike_limit = |m| if m.round >= 7 { 6 } else { 13 - m.round }

reveal_cap : Model -> U64
reveal_cap = |m| if m.round >= 4 { 2 } else { 6 - m.round }

hint_cap : Model -> U64
hint_cap = |m| if m.round >= 5 { 1 } else if m.round >= 3 { 2 } else { 3 }

bit_of : U64 -> U64
bit_of = |p| List.get([1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768], p) ?? 0

mask_has : U64, U64 -> Bool
mask_has = |mask, p| (mask / bit_of(p)) % 2 == 1

attempted : Model -> Bool
attempted = |m| filled_count(m) > 0 or m.checks > 0 or m.reveals > 0 or m.hints > 0 or m.strikes > 0

# Session carried to another grid (same_puzzle keeps the assisted taint, so a
# restart after checks/reveals/hints can never earn a clean streak or grade).
session_of : Model, Bool -> Session
session_of = |m, same_puzzle| {
    streak: m.streak,
    total_solved: m.total_solved,
    seed: m.seed,
    round: m.round,
    solved_mask: if !same_puzzle and m.solved_mask == 65535 { 0 } else { m.solved_mask },
    tainted: same_puzzle and (m.tainted or m.checks > 0 or m.reveals > 0 or m.hints > 0 or m.strikes > 0),
}

fail : Model, Str -> Model
fail = |m, text| { ..m, ok: Bool.False, message: text }

place : U64 -> Str
place = |i| "row ${(i / 5 + 1).to_str()}, column ${(i % 5 + 1).to_str()}"

solved_message : Model -> Str
solved_message = |m|
    if !m.tainted and m.checks == 0 and m.reveals == 0 and m.hints == 0 { "Solved! A clean solve with no checks or reveals. Enter next for another grid." }
    else if m.hints == 0 { "Solved with ${m.checks.to_str()} letters checked and ${m.reveals.to_str()} revealed. Enter next for another grid." }
    else { "Solved with ${m.checks.to_str()} letters checked, ${m.reveals.to_str()} revealed and ${m.hints.to_str()} hints. Enter next for another grid." }

settle : Model, Str -> Model
settle = |m, text|
    if solved(m) {
        if m.solved_counted {
            { ..m, ok: Bool.True, message: solved_message(m) }
        } else if mask_has(m.solved_mask, m.puzzle) {
            { ..m, solved_counted: Bool.True, ok: Bool.True, message: "${solved_message(m)} (Already counted this tour: no extra streak.)" }
        } else {
            next_streak = if !m.tainted and m.reveals == 0 and m.hints == 0 { m.streak + 1 } else { 0 }
            {
                ..m,
                streak: next_streak,
                total_solved: m.total_solved + 1,
                solved_counted: Bool.True,
                solved_mask: m.solved_mask + bit_of(m.puzzle),
                ok: Bool.True,
                message: solved_message(m),
            }
        }
    } else if filled_count(m) == open_count(m) {
        { ..m, ok: Bool.True, message: "${text} Grid full but not correct yet: check (wrong letters add strikes) or erase a square." }
    } else {
        { ..m, ok: Bool.True, message: text }
    }

score_of : Model -> U64
score_of = |m|
    if solved(m) {
        base = 1000 + m.streak * 100 + (if m.round > 1 { (m.round - 1) * 250 } else { 0 })
        penalty = m.checks * 25 + m.reveals * 100 + m.hints * 50 + m.strikes * 25
        if base > penalty { base - penalty } else { 0 }
    } else {
        base = filled_count(m) * 20
        penalty = m.checks * 5 + m.reveals * 20 + m.hints * 50 + m.strikes * 25
        if base > penalty { base - penalty } else { 0 }
    }

grade_of : Model -> Str
grade_of = |m|
    if !solved(m) { "-" }
    else if !m.tainted and m.checks == 0 and m.reveals == 0 and m.hints == 0 { "A+" }
    else if !m.tainted and m.reveals == 0 and m.hints <= 1 { "A" }
    else if m.reveals <= 2 { "B" }
    else if m.reveals <= 5 { "C" }
    else { "D" }

## ---- writing letters -----------------------------------------------------------

Letters : { ok : Bool, bytes : List(U8) }

letters_of : Str -> Letters
letters_of = |word| {
    raw = Str.to_utf8(word)
    bytes = List.map(raw, |c| if c >= 97 and c <= 122 { c - 32 } else if c == 46 { 0 } else { c })
    good = List.all(bytes, |c| c == 0 or (c >= 65 and c <= 90))
    { ok: good and !List.is_empty(bytes), bytes }
}

Write : { cells : List(U8), marks : List(U8), bad : U64 }

write : Model, List(U64), List(U8) -> Write
write = |m, spots, letters| List.fold(RocList.indices(List.len(spots)), { cells: m.cells, marks: m.marks, bad: 99 }, |acc, k| {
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

square_at : List(Str) -> U64
square_at = |pair| {
    row = number_of(List.get(pair, 0) ?? "")
    col = number_of(List.get(pair, 1) ?? "")
    if row >= 1 and row <= 5 and col >= 1 and col <= 5 { (row - 1) * 5 + col - 1 } else { 99 }
}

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

# A check that busts the strike budget fails (loses) the grid on the spot.
danger : Model, Str -> Model
danger = |m, text|
    if m.strikes >= strike_limit(m) and !solved(m) {
        { ..m, failed: Bool.True, streak: 0, ok: Bool.True, message: "${text} DANGER: strike limit ${strike_limit(m).to_str()} reached, grid FAILED. Press [Restart] to retry or [Next] for another." }
    } else {
        { ..m, ok: Bool.True, message: text }
    }

check_all : Model -> Model
check_all = |m| {
    key = key_of(m.puzzle)
    spots = List.keep_if(squares, |i| open(key, i) and at8(m.cells, i) != 0 and at8(m.marks, i) != 2)
    wrong_cells = List.keep_if(spots, |i| at8(m.cells, i) != at8(key, i))
    if List.is_empty(spots) { fail(m, "Fill some letters first.") }
    else {
        marks = List.map_with_index(m.marks, |mark, i| if mark == 2 { 2 } else if List.any(wrong_cells, |w| w == i) { 1 } else { 0 })
        total = List.len(spots)
        text = if List.is_empty(wrong_cells) { "Checked ${total.to_str()} letters: all correct." } else { "Checked ${total.to_str()} letters: ${List.len(wrong_cells).to_str()} wrong, marked with ! (+${List.len(wrong_cells).to_str()} strikes, ${(m.strikes + List.len(wrong_cells)).to_str()}/${strike_limit(m).to_str()})." }
        danger({ ..m, marks, checks: m.checks + total, strikes: m.strikes + List.len(wrong_cells) }, text)
    }
}

check_word : Model, Bool, Str -> Model
check_word = |m, across, num_word| {
    key = key_of(m.puzzle)
    num = number_of(num_word)
    match List.find_first(entries(key), |e| e.number == num and e.across == across) {
        Err(_) => fail(m, "There is no ${num_word} ${direction(across)} in this grid.")
        Ok(e) => {
            cells_in = entry_cells(e)
            spots = List.keep_if(cells_in, |i| at8(m.cells, i) != 0 and at8(m.marks, i) != 2)
            if List.is_empty(spots) {
                fail(m, "Fill some letters in ${num.to_str()} ${direction(across)} first.")
            } else {
                wrong_cells = List.keep_if(spots, |i| at8(m.cells, i) != at8(key, i))
                marks = List.map_with_index(m.marks, |mark, i|
                    if mark == 2 { 2 }
                    else if List.any(spots, |s| s == i) {
                        if List.any(wrong_cells, |w| w == i) { 1 } else { 0 }
                    } else { mark })
                total = List.len(spots)
                text =
                    if List.is_empty(wrong_cells) {
                        "Checked ${num.to_str()} ${direction(across)} (${total.to_str()} letters): all correct."
                    } else {
                        "Checked ${num.to_str()} ${direction(across)}: ${List.len(wrong_cells).to_str()} wrong, marked with ! (+${List.len(wrong_cells).to_str()} strikes, ${(m.strikes + List.len(wrong_cells)).to_str()}/${strike_limit(m).to_str()})."
                    }
                danger({ ..m, marks, checks: m.checks + total, strikes: m.strikes + List.len(wrong_cells) }, text)
            }
        }
    }
}

hint_next : Model -> Model
hint_next = |m|
    if solved(m) {
        { ..m, ok: Bool.True, message: "This grid is already solved. Enter next for another." }
    } else if m.hints >= hint_cap(m) {
        fail(m, "Hint budget spent (${hint_cap(m).to_str()}/${hint_cap(m).to_str()}): no more hints this grid. Check, reveal carefully, or restart.")
    } else {
        key = key_of(m.puzzle)
        puzzle = puzzle_at(m.puzzle)
        unsolved_entries = List.keep_if(entries(key), |e|
            List.any(entry_cells(e), |i| at8(m.cells, i) != at8(key, i)))
        # Rotate through unsolved entries so repeat hints are not the same clue.
        pick = if List.is_empty(unsolved_entries) { 0 } else { m.hints % List.len(unsolved_entries) }
        unsolved = List.get(unsolved_entries, pick)
        match unsolved {
            Err(_) => { ..m, ok: Bool.True, message: "All entries look complete!" }
            Ok(e) => {
                msg = "Hint (-50 pts): try ${e.number.to_str()} ${direction(e.across)} (${e.len.to_str()} letters) — ${clue_text(puzzle, e)}"
                { ..m, cursor: e.start, across: e.across, hints: m.hints + 1, ok: Bool.True, message: msg }
            }
        }
    }

check_one : Model, U64 -> Model
check_one = |m, pos| {
    key = key_of(m.puzzle)
    if at8(m.cells, pos) == 0 { fail(m, "The square at ${place(pos)} is empty.") }
    else if at8(m.marks, pos) == 2 { fail(m, "The square at ${place(pos)} was revealed.") }
    else if at8(m.cells, pos) == at8(key, pos) { { ..m, marks: put8(m.marks, pos, 0), checks: m.checks + 1, ok: Bool.True, message: "The letter at ${place(pos)} is right." } }
    else { danger({ ..m, marks: put8(m.marks, pos, 1), checks: m.checks + 1, strikes: m.strikes + 1 }, "The letter at ${place(pos)} is wrong, marked with ! (+1 strike, ${(m.strikes + 1).to_str()}/${strike_limit(m).to_str()}).") }
}

reveal_one : Model, U64 -> Model
reveal_one = |m, pos| {
    key = key_of(m.puzzle)
    if at8(m.marks, pos) == 2 { fail(m, "The square at ${place(pos)} is already revealed.") }
    else if m.reveals >= reveal_cap(m) {
        { ..m, failed: Bool.True, streak: 0, ok: Bool.False, message: "DANGER: reveal budget bust (${reveal_cap(m).to_str()}/${reveal_cap(m).to_str()}), grid FAILED and that letter stays hidden. Press [Restart] to retry or [Next] for another." }
    } else {
        shown = { ..m, cells: put8(m.cells, pos, at8(key, pos)), marks: put8(m.marks, pos, 2), reveals: m.reveals + 1 }
        settle(shown, "Revealed the letter at ${place(pos)}.")
    }
}

erase_one : Model, U64 -> Model
erase_one = |m, pos|
    if at8(m.cells, pos) == 0 { fail(m, "The square at ${place(pos)} is already empty: nothing to erase.") }
    else { commit(m, [pos], [0], pos, m.across, "Cleared the square at ${place(pos)}.") }

## ---- commands ----------------------------------------------------------------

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
id_raw_update = |m, _pid, raw| match Commands.read(raw, 200) {
    TooLong => fail(m, "Use at most 200 UTF-8 bytes. Enter help for the commands.")
    Multiline => fail(m, Commands.multiline_message)
    Help => { ..m, ok: Bool.True, message: help }
    Reset => fresh_session(m.puzzle, session_of(m, Bool.True), "")
    Example => fill_entry(fresh_session(0, session_of(m, Bool.False), ""), Bool.True, "1", "crab")
    Submit(words) => apply(m, words)
}

editing : List(Str)
editing = ["across", "a", "down", "d", "type", "erase", "clear", "check", "check-word", "checkword", "reveal", "hint"]

step_pos : U64, Str -> U64
step_pos = |pos, verb|
    if verb == "up" { if pos >= 5 { pos - 5 } else { 99 } }
    else if verb == "down" { if pos < 20 { pos + 5 } else { 99 } }
    else if verb == "left" { if pos % 5 > 0 { pos - 1 } else { 99 } }
    else if pos % 5 < 4 { pos + 1 } else { 99 }

search_cursor : Model, U64, Str, U64 -> U64
search_cursor = |m, pos, verb, left|
    if left == 0 { 99 }
    else {
        next_pos = step_pos(pos, verb)
        if next_pos == 99 { 99 }
        else if open(key_of(m.puzzle), next_pos) { next_pos }
        else { search_cursor(m, next_pos, verb, left - 1) }
    }

undo_model : Model -> Model
undo_model = |m|
    if !m.has_prev {
        fail(m, "Nothing to undo yet. Make a move first.")
    } else {
        swapped = {
            ..m,
            cells: m.prev_cells,
            marks: m.prev_marks,
            cursor: m.prev_cursor,
            across: m.prev_across,
            # Counters never refund: undoing a check/reveal/hint keeps its cost
            # (and its streak/grade damage), so memorize-then-undo cannot farm.
            checks: if m.checks > m.prev_checks { m.checks } else { m.prev_checks },
            reveals: if m.reveals > m.prev_reveals { m.reveals } else { m.prev_reveals },
            hints: if m.hints > m.prev_hints { m.hints } else { m.prev_hints },
            prev_cells: m.cells,
            prev_marks: m.marks,
            prev_cursor: m.cursor,
            prev_across: m.across,
            prev_checks: m.checks,
            prev_reveals: m.reveals,
            prev_hints: m.hints,
        }
        settle(swapped, "Undid the last move. Undo again to redo it.")
    }

# Wrapper records the pre-move board for one-level undo (undo again redoes).
# Cursor-only moves, navigation to another puzzle, and failed commands do
# not replace the undo point.
apply : Model, List(Str) -> Model
apply = |m, words| {
    result = apply_inner(m, words)
    changed = result.puzzle == m.puzzle and
        (result.cells != m.cells or result.marks != m.marks or result.checks != m.checks or
            result.reveals != m.reveals or result.hints != m.hints or result.strikes != m.strikes or
            result.failed != m.failed)
    if changed and result.ok {
        {
            ..result,
            has_prev: Bool.True,
            prev_cells: m.cells,
            prev_marks: m.marks,
            prev_cursor: m.cursor,
            prev_across: m.across,
            prev_checks: m.checks,
            prev_reveals: m.reveals,
            prev_hints: m.hints,
        }
    } else {
        result
    }
}

apply_inner : Model, List(Str) -> Model
apply_inner = |m, words| {
    verb = lower_text(Commands.arg(words, 0))
    rest = List.drop_first(words, 1)
    count = List.len(rest)
    if m.failed and !(verb == "next" or verb == "rematch" or verb == "puzzle" or verb == "restart" or verb == "again") {
        fail(m, "This grid FAILED. Press [Restart] to retry it or [Next] for another grid.")
    } else if (verb == "next" or verb == "rematch") and count == 0 {
        base = session_of(m, Bool.False)
        # Escalation: next after a solve raises the round (tighter budgets,
        # bigger bonus); abandoning an attempted grid breaks the streak.
        session = if solved(m) { { ..base, round: m.round + 1 } } else if attempted(m) and !m.failed { { ..base, streak: 0 } } else { base }
        note = if solved(m) { "Round ${(m.round + 1).to_str()}: tighter budgets, bigger bonus. " } else if attempted(m) and !m.failed { "Streak reset for leaving an unfinished grid. " } else { "" }
        fresh_session((m.puzzle + 1) % puzzle_count, session, note)
    } else if verb == "puzzle" and count == 1 {
        p = number_of(Commands.arg(words, 1))
        if p >= 1 and p <= puzzle_count {
            if p - 1 == m.puzzle {
                fresh_session(m.puzzle, session_of(m, Bool.True), "")
            } else {
                base = session_of(m, Bool.False)
                session = if attempted(m) and !solved(m) and !m.failed { { ..base, streak: 0 } } else { base }
                note = if attempted(m) and !solved(m) and !m.failed { "Streak reset for leaving an unfinished grid. " } else { "" }
                fresh_session(p - 1, session, note)
            }
        } else {
            fail(m, "Choose a puzzle from 1 to ${puzzle_count.to_str()}.")
        }
    } else if (verb == "restart" or verb == "again") and count == 0 {
        session = session_of(m, Bool.True)
        note = if session.tainted { "Assisted retry: no clean streak or top grade on this grid. " } else { "" }
        fresh_session(m.puzzle, session, note)
    } else if (verb == "surrender" or verb == "give-up") and count == 0 {
        if solved(m) { fail(m, "This grid is solved. Enter next for another.") }
        else { { ..m, failed: Bool.True, streak: 0, ok: Bool.True, message: "Surrendered: grid FAILED (answers stay hidden). Press [Restart] to retry or [Next] for another." } }
    } else if verb == "undo" and count == 0 {
        undo_model(m)
    } else if verb == "hint" and count == 0 {
        hint_next(m)
    } else if (verb == "up" or verb == "down" or verb == "left" or verb == "right") and count == 0 {
        pos = search_cursor(m, m.cursor, verb, 4)
        if pos == 99 { fail(m, "No open square that way from ${place(m.cursor)}.") }
        else { { ..m, cursor: pos, ok: Bool.True, message: "Cursor at ${place(pos)}, typing ${lower_text(direction(m.across))}." } }
    } else if (verb == "turn" or verb == "flip") and count == 0 {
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
    } else if verb == "reveal" and count == 0 {
        reveal_one(m, m.cursor)
    } else if (verb == "erase" or verb == "clear") and count == 0 {
        erase_one(m, m.cursor)
    } else if verb == "check" and count == 0 {
        check_all(m)
    } else if (verb == "check-word" or verb == "checkword") and count == 2 {
        dir_w = lower_text(Commands.arg(words, 1))
        if dir_w == "across" or dir_w == "a" {
            check_word(m, Bool.True, Commands.arg(words, 2))
        } else if dir_w == "down" or dir_w == "d" {
            check_word(m, Bool.False, Commands.arg(words, 2))
        } else {
            fail(m, "Use check-word across <num> or check-word down <num>.")
        }
    } else if (verb == "check" or verb == "reveal" or verb == "erase" or verb == "clear") and count == 2 {
        pos = open_square(m, rest)
        if pos == 99 { fail(m, bad_square) }
        else if verb == "check" { check_one(m, pos) }
        else if verb == "reveal" { reveal_one(m, pos) }
        else { erase_one(m, pos) }
    } else {
        fail(m, "Not a command here: \"${Commands.arg(words, 0)}\" (check the spelling and argument count). ${help}")
    }
}

## ---- view & records (ZERO answer leakage!) -----------------------------------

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
    rows = List.map(RocList.indices(5), |r| Str.trim("${(r + 1).to_str()} ${Str.join_with(List.map(RocList.indices(5), |c| cell_text(m, r * 5 + c)), "")}"))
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
    head = "Puzzle ${(m.puzzle + 1).to_str()} of ${puzzle_count.to_str()} (round ${m.round.to_str()}), cursor at ${place(m.cursor)} typing ${lower_text(direction(m.across))}"
    goal = "GOAL: fill every square correctly. DANGER: strikes ${m.strikes.to_str()}/${strike_limit(m).to_str()}, reveals ${m.reveals.to_str()}/${reveal_cap(m).to_str()}, hints ${m.hints.to_str()}/${hint_cap(m).to_str()} - bust a budget and the grid fails."
    tally = "Filled ${filled_count(m).to_str()} of ${open_count(m).to_str()}. Checked ${m.checks.to_str()}, revealed ${m.reveals.to_str()}/${reveal_cap(m).to_str()}, strikes ${m.strikes.to_str()}/${strike_limit(m).to_str()}."
    score_line =
        if m.failed {
            "*** GRID FAILED - Score ${score_of(m).to_str()} pts - press [Restart] or [Next] ***"
        } else if solved(m) {
            "*** SOLVED! Grade ${grade_of(m)} - Score ${score_of(m).to_str()} pts - press [Next] ***"
        } else {
            "Score ${score_of(m).to_str()} pts | Streak ${m.streak.to_str()} | Solved ${m.total_solved.to_str()} | Hints ${m.hints.to_str()}/${hint_cap(m).to_str()} (-50 each)"
        }
    List.concat(
        List.append(List.concat(List.concat(List.concat([head, goal], grid_lines(m)), clue_lines(m, Bool.True)), clue_lines(m, Bool.False)), tally),
        [score_line, "Buttons: [Hint] [Check] [Undo] [Reveal] [Erase] [Up] [Down] [Left] [Right] [Turn] [Next] [Restart] [Surrender]"],
    )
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

state_hash_hex : Model -> Str
state_hash_hex = |m| {
    ch = SimSnapshot.fnv1a64(m.cells)
    mh = SimSnapshot.fnv1a64(m.marks)
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s([ch, mh, m.puzzle, m.checks, m.reveals, m.hints, m.streak, m.total_solved, m.round, m.strikes, m.solved_mask]))
}

graph_proposal_json : Model -> Str
graph_proposal_json = |m| {
    run_id = "mc-s${m.seed.to_str()}-p${(m.puzzle + 1).to_str()}"
    if solved(m) and m.reveals == 0 and m.hints == 0 {
        match RunGraph.plan_leaderboard_entry({
            app_id: "mini-crossword",
            run_id: run_id,
            player_id: "solver",
            cohort: "grid-${(m.puzzle + 1).to_str()}",
            score: score_of(m),
            metric: "clean_solve",
            provenance: "self_reported",
            next_tick_assisted: Bool.False,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    } else {
        match RunGraph.plan_run_header({
            run_id: run_id,
            app_id: "mini-crossword",
            build_sha256: "mc-v2",
            seed: m.seed,
            cohort: "grid-${(m.puzzle + 1).to_str()}",
            offline: Bool.True,
            started_at: m.total_solved,
        }) {
            Ok(plan) => plan
            Err(_) => ""
        }
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    id_ce_d = Cohort.normalize_difficulty(difficulty)
    if id_ce_d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", id_ce_d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |id_ce_rem, id_ce_needle, id_ce_diff, id_ce_acc|
    match Str.split_first(id_ce_rem, id_ce_needle) {
        Err(_) => "${id_ce_acc}${id_ce_rem}"
        Ok(id_ce_parts) => {
            id_ce_after = Str.trim_start(id_ce_parts.after)
            id_ce_bytes = Str.to_utf8(id_ce_after)
            id_ce_parsed = id_scan_u64_digits(id_ce_bytes, 0, 0)
            if id_ce_parsed.digits == 0 {
                id_scale_json_u64_all(id_ce_parts.after, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}")
            } else {
                id_ce_scaled = Cohort.difficulty_score_bonus(id_ce_parsed.value, id_ce_diff)
                id_ce_rest = match Str.from_utf8(List.drop_first(id_ce_bytes, id_ce_parsed.digits)) {
                    Ok(id_ce_s) => id_ce_s
                    Err(_) => ""
                }
                id_scale_json_u64_all(id_ce_rest, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}${U64.to_str(id_ce_scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                id_ce_digit = (b - 48).to_u64()
                id_ce_next = if acc > 1844674407370955160 { acc } else { acc * 10 + id_ce_digit }
                id_scan_u64_digits(bytes, idx + 1, id_ce_next)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    p = panel(m)
    is_solved = solved(m)
    sc = score_of(m)
    res_outcome = if m.failed { "failed" } else if is_solved { "solved" } else { "in_progress" }
    eligible = is_solved and !m.tainted and m.reveals == 0 and m.hints == 0
    encode_or_crash(
        RocJson.Object([
            { key: "app_id", value: RocJson.String(p.app_id) },
            { key: "title", value: RocJson.String(p.title) },
            { key: "lines", value: RocJson.from_strings(p.lines) },
            { key: "message", value: RocJson.String(p.message) },
            { key: "ok", value: RocJson.Bool(p.ok) },
            { key: "run_schema", value: RocJson.String("id.run/v1") },
            { key: "seed", value: RocJson.Number(m.seed.to_str()) },
            { key: "puzzle_index", value: RocJson.Number((m.puzzle + 1).to_str()) },
            { key: "puzzle_count", value: RocJson.Number(puzzle_count.to_str()) },
            { key: "solved", value: RocJson.Bool(is_solved) },
            { key: "filled", value: RocJson.Number(filled_count(m).to_str()) },
            { key: "open", value: RocJson.Number(open_count(m).to_str()) },
            { key: "checks", value: RocJson.Number(m.checks.to_str()) },
            { key: "reveals", value: RocJson.Number(m.reveals.to_str()) },
            { key: "hints", value: RocJson.Number(m.hints.to_str()) },
            { key: "score", value: RocJson.Number(sc.to_str()) },
            { key: "grade", value: RocJson.String(grade_of(m)) },
            { key: "round", value: RocJson.Number(m.round.to_str()) },
            { key: "strikes", value: RocJson.Number(m.strikes.to_str()) },
            { key: "strike_limit", value: RocJson.Number(strike_limit(m).to_str()) },
            { key: "reveal_cap", value: RocJson.Number(reveal_cap(m).to_str()) },
            { key: "hint_cap", value: RocJson.Number(hint_cap(m).to_str()) },
            { key: "failed", value: RocJson.Bool(m.failed) },
            { key: "streak", value: RocJson.Number(m.streak.to_str()) },
            { key: "total_solved", value: RocJson.Number(m.total_solved.to_str()) },
            { key: "persistence_hint", value: RocJson.String("auto_saved") },
            { key: "autosave_milestone", value: RocJson.Bool(is_solved) },
            { key: "state_hash", value: RocJson.String(state_hash_hex(m)) },
            { key: "graph_proposal", value: RocJson.String(graph_proposal_json(m)) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("mini-crossword") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("solver")]) },
                    { key: "score", value: RocJson.Number(sc.to_str()) },
                    { key: "outcome", value: RocJson.String(res_outcome) },
                    { key: "leaderboard_eligible", value: RocJson.Bool(eligible) },
                    { key: "summary", value: RocJson.String("grid ${(m.puzzle + 1).to_str()}/${puzzle_count.to_str()} round ${m.round.to_str()} ${res_outcome} (streak ${m.streak.to_str()}, strikes ${m.strikes.to_str()}/${strike_limit(m).to_str()})") },
                ]),
            },
        ]),
    )
}

## ---- snapshot / restore (v2 JSON + safe byte-walk MC1 parser) ---------------

cells_str : List(U8) -> Str
cells_str = |cells| Str.from_utf8_lossy(List.map(cells, |c| if c == 0 { 46 } else { c }))

marks_str : List(U8) -> Str
marks_str = |marks| Str.from_utf8_lossy(List.map(marks, |k| k + 48))

snapshot_mc1 : Model -> Str
snapshot_mc1 = |m| {
    way = if m.across { "a" } else { "d" }
    "MC1|${(m.puzzle + 1).to_str()}|${cells_str(m.cells)}|${marks_str(m.marks)}|${m.cursor.to_str()}|${way}|${m.checks.to_str()}|${m.reveals.to_str()}"
}

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |id_ce_raw, id_ce_difficulty| {
    id_ce_d = Cohort.normalize_difficulty(id_ce_difficulty)
    if id_ce_d == "normal" {
        id_ce_raw
    } else {
        id_ce_trimmed = Str.trim(id_ce_raw)
        if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
            if Str.contains(id_ce_trimmed, "\"difficulty\":") {
                id_ce_raw
            } else {
                id_ce_prefix = Str.drop_suffix(id_ce_trimmed, "}")
                id_ce_sep = if Str.trim(id_ce_prefix) == "{" { "" } else { "," }
                "${id_ce_prefix}${id_ce_sep}\"difficulty\":\"${id_ce_d}\"}"
            }
        } else if Str.contains(id_ce_raw, "|diff=") {
            id_ce_raw
        } else {
            "${id_ce_raw}|diff=${id_ce_d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(id_ce_parts.after)
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, ",\"difficulty\":\"") {
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Ok(id_ce_rest) => if id_ce_rest.after == "}" { "${id_ce_parts.before}}" } else { id_ce_raw }
                    Err(_) => id_ce_raw
                }
            Err(_) =>
                match Str.split_last(id_ce_trimmed, "{\"difficulty\":\"") {
                    Ok(id_ce_parts) =>
                        if id_ce_parts.before == "" {
                            match Str.split_first(id_ce_parts.after, "\"") {
                                Ok(id_ce_rest) => if id_ce_rest.after == "}" { "{}" } else { id_ce_raw }
                                Err(_) => id_ce_raw
                            }
                        } else {
                            id_ce_raw
                        }
                    Err(_) => id_ce_raw
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => id_ce_raw
            Ok(id_ce_parts) => id_ce_parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("2") },
        { key: "puzzle", value: RocJson.Number((m.puzzle + 1).to_str()) },
        { key: "cells", value: RocJson.String(cells_str(m.cells)) },
        { key: "marks", value: RocJson.String(marks_str(m.marks)) },
        { key: "cursor", value: RocJson.Number(m.cursor.to_str()) },
        { key: "across", value: RocJson.Bool(m.across) },
        { key: "checks", value: RocJson.Number(m.checks.to_str()) },
        { key: "reveals", value: RocJson.Number(m.reveals.to_str()) },
        { key: "hints", value: RocJson.Number(m.hints.to_str()) },
        { key: "has_prev", value: RocJson.Bool(m.has_prev) },
        { key: "prev_cells", value: RocJson.String(cells_str(m.prev_cells)) },
        { key: "prev_marks", value: RocJson.String(marks_str(m.prev_marks)) },
        { key: "prev_cursor", value: RocJson.Number(m.prev_cursor.to_str()) },
        { key: "prev_across", value: RocJson.Bool(m.prev_across) },
        { key: "prev_checks", value: RocJson.Number(m.prev_checks.to_str()) },
        { key: "prev_reveals", value: RocJson.Number(m.prev_reveals.to_str()) },
        { key: "prev_hints", value: RocJson.Number(m.prev_hints.to_str()) },
        { key: "streak", value: RocJson.Number(m.streak.to_str()) },
        { key: "total_solved", value: RocJson.Number(m.total_solved.to_str()) },
        { key: "solved_counted", value: RocJson.Bool(m.solved_counted) },
        { key: "round", value: RocJson.Number(m.round.to_str()) },
        { key: "strikes", value: RocJson.Number(m.strikes.to_str()) },
        { key: "failed", value: RocJson.Bool(m.failed) },
        { key: "tainted", value: RocJson.Bool(m.tainted) },
        { key: "solved_mask", value: RocJson.Number(m.solved_mask.to_str()) },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "integrity", value: RocJson.String(integrity_of(m)) },
    ]),
)

squares_ok_for : List(U8), List(U8), List(U8) -> Bool
squares_ok_for = |cells, marks, key| List.all(squares, |i| {
    c = at8(cells, i)
    k = at8(key, i)
    mark = at8(marks, i)
    shape = if k == block { c == block and mark == 0 } else { c == 0 or (c >= 65 and c <= 90) }
    marked = if mark == 1 { c != 0 and c != k } else if mark == 2 { c == k } else { mark == 0 }
    shape and marked
})

consistent : Model -> Bool
consistent = |m| {
    key = key_of(m.puzzle)
    prev_ok =
        if m.has_prev {
            List.len(m.prev_cells) == 25 and List.len(m.prev_marks) == 25 and
                squares_ok_for(m.prev_cells, m.prev_marks, key) and open(key, m.prev_cursor) and
                m.prev_reveals == List.count_if(m.prev_marks, |k| k == 2) and m.prev_checks <= 10000
        } else {
            m.prev_cells == List.repeat(0, 25) and m.prev_marks == List.repeat(0, 25)
        }
    List.len(m.cells) == 25 and List.len(m.marks) == 25 and squares_ok_for(m.cells, m.marks, key) and open(key, m.cursor) and
        m.reveals == List.count_if(m.marks, |k| k == 2) and m.checks <= 10000 and prev_ok and
        m.round >= 1 and m.round <= 99 and m.strikes <= 100 and m.hints <= 100 and m.solved_mask <= 65535 and
        !(m.failed and solved(m))
}

## Safe single-pass List(U8) byte-walk splitter (avoids Roc nightly wasm32
## List.get >= 2 corruption on Str.split_on output!).
split_pipe_bytes : List(U8) -> List(List(U8))
split_pipe_bytes = |bytes| {
    done = List.fold(bytes, { parts: [], cur: [] }, |acc, b|
        if b == 124 {
            { parts: List.append(acc.parts, acc.cur), cur: [] }
        } else {
            { ..acc, cur: List.append(acc.cur, b) }
        })
    List.append(done.parts, done.cur)
}

bytes_u64 : List(U8) -> Try(U64, {})
bytes_u64 = |bs|
    if List.is_empty(bs) or (List.len(bs) > 1 and (List.first(bs) ?? 0) == 48) {
        Err({})
    } else {
        match Str.from_utf8(bs) {
            Ok(s) =>
                match U64.from_str(s) {
                    Ok(n) => Ok(n)
                    Err(_) => Err({})
                }
            Err(_) => Err({})
        }
    }

restore_mc1_bytes : List(U8) -> Model
restore_mc1_bytes = |raw_bytes|
    if List.len(raw_bytes) > 120 {
        init(0)
    } else {
        parts = split_pipe_bytes(raw_bytes)
        match parts {
            [tag_b, p_b, cells_b, marks_b, cur_b, way_b, chk_b, rev_b] => {
                tag_ok = tag_b == [77, 67, 49] # "MC1"
                way_a = way_b == [97] # "a"
                way_d = way_b == [100] # "d"
                if !tag_ok or (!way_a and !way_d) or List.len(cells_b) != 25 or List.len(marks_b) != 25 {
                    init(0)
                } else {
                    match (bytes_u64(p_b), bytes_u64(cur_b), bytes_u64(chk_b), bytes_u64(rev_b)) {
                        (Ok(p), Ok(cursor), Ok(checks), Ok(reveals)) =>
                            if p < 1 or p > puzzle_count {
                                init(0)
                            } else {
                                cells = List.map(cells_b, |c| if c == 46 { 0 } else { c })
                                marks = List.map(marks_b, |c| if c >= 48 and c <= 50 { c - 48 } else { 9 })
                                candidate = {
                                    difficulty: "normal",
                                    puzzle: p - 1,
                                    cells,
                                    marks,
                                    cursor,
                                    across: way_a,
                                    checks,
                                    reveals,
                                    hints: 0,
                                    has_prev: Bool.False,
                                    prev_cells: List.repeat(0, 25),
                                    prev_marks: List.repeat(0, 25),
                                    prev_cursor: 0,
                                    prev_across: Bool.True,
                                    prev_checks: 0,
                                    prev_reveals: 0,
                                    prev_hints: 0,
                                    streak: 0,
                                    total_solved: 0,
                                    # A restored solved board earns nothing new.
                                    solved_counted: cells == key_of(p - 1),
                                    round: 1,
                                    strikes: 0,
                                    failed: Bool.False,
                                    tainted: reveals > 0,
                                    solved_mask: 0,
                                    seed: 0,
                                    message: "Restored puzzle ${p.to_str()} of ${puzzle_count.to_str()}.",
                                    ok: Bool.True,
                                }
                                if consistent(candidate) and Str.to_utf8(snapshot_mc1(candidate)) == raw_bytes {
                                    settle(candidate, candidate.message)
                                } else {
                                    init(0)
                                }
                            }
                        _ => init(0)
                    }
                }
            }
            _ => init(0)
        }
    }

restore_v2_json : RocJson -> Model
restore_v2_json = |doc|
    if u64_field(doc, "v") != 2 {
        init(0)
    } else {
        p = u64_field(doc, "puzzle")
        if p < 1 or p > puzzle_count {
            init(0)
        } else {
            cells_b = Str.to_utf8(RocJson.get_string_or(doc, "cells", ""))
            marks_b = Str.to_utf8(RocJson.get_string_or(doc, "marks", ""))
            if List.len(cells_b) != 25 or List.len(marks_b) != 25 {
                init(0)
            } else {
                cells = List.map(cells_b, |c| if c == 46 { 0 } else { c })
                marks = List.map(marks_b, |c| if c >= 48 and c <= 50 { c - 48 } else { 9 })
                prev_cells_b = Str.to_utf8(RocJson.get_string_or(doc, "prev_cells", ""))
                prev_marks_b = Str.to_utf8(RocJson.get_string_or(doc, "prev_marks", ""))
                prev_cells = if List.len(prev_cells_b) == 25 { List.map(prev_cells_b, |c| if c == 46 { 0 } else { c }) } else { List.repeat(0, 25) }
                prev_marks = if List.len(prev_marks_b) == 25 { List.map(prev_marks_b, |c| if c >= 48 and c <= 50 { c - 48 } else { 9 }) } else { List.repeat(0, 25) }
                tag = RocJson.get_string_or(doc, "integrity", "")
                round_raw = u64_field(doc, "round")
                reveals_raw = u64_field(doc, "reveals")
                hints_raw = u64_field(doc, "hints")
                streak_raw = u64_field(doc, "streak")
                total_raw = u64_field(doc, "total_solved")
                candidate = {
                    difficulty: "normal",
                    puzzle: p - 1,
                    cells,
                    marks,
                    cursor: u64_field(doc, "cursor"),
                    across: RocJson.get_bool_or(doc, "across", Bool.False),
                    checks: u64_field(doc, "checks"),
                    reveals: reveals_raw,
                    hints: hints_raw,
                    has_prev: RocJson.get_bool_or(doc, "has_prev", Bool.False),
                    prev_cells,
                    prev_marks,
                    prev_cursor: u64_field(doc, "prev_cursor"),
                    prev_across: RocJson.get_bool_or(doc, "prev_across", Bool.True),
                    prev_checks: u64_field(doc, "prev_checks"),
                    prev_reveals: u64_field(doc, "prev_reveals"),
                    prev_hints: u64_field(doc, "prev_hints"),
                    # Untagged (legacy/forged) stats are capped, never trusted raw.
                    streak: if tag == "" and streak_raw > 16 { 16 } else { streak_raw },
                    total_solved: if tag == "" and total_raw > 256 { 256 } else { total_raw },
                    solved_counted: RocJson.get_bool_or(doc, "solved_counted", Bool.False) or (tag == "" and cells == key_of(p - 1)),
                    round: if round_raw == 0 { 1 } else { round_raw },
                    strikes: u64_field(doc, "strikes"),
                    failed: RocJson.get_bool_or(doc, "failed", Bool.False),
                    tainted: RocJson.get_bool_or(doc, "tainted", reveals_raw > 0 or hints_raw > 0),
                    solved_mask: u64_field(doc, "solved_mask"),
                    seed: u64_field(doc, "seed"),
                    message: "Restored puzzle ${p.to_str()} of ${puzzle_count.to_str()}.",
                    ok: Bool.True,
                }
                if consistent(candidate) and (tag == "" or tag == integrity_of(candidate)) {
                    settle(candidate, candidate.message)
                } else {
                    init(0)
                }
            }
        }
    }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    # Single Str.to_utf8 call — never reuse `text` after Str.to_utf8 on wasm32!
    raw_bytes = Str.to_utf8(text)
    if List.len(raw_bytes) > 2048 {
        init(0)
    } else {
        first_b = List.first(raw_bytes) ?? 0
        if first_b == 123 {
            # '{' -> v2 JSON snapshot
            match Str.from_utf8(raw_bytes) {
                Err(_) => init(0)
                Ok(json_str) =>
                    match RocJson.decode(json_str) {
                        Ok(doc) => restore_v2_json(doc)
                        Err(_) => init(0)
                    }
            }
        } else {
            restore_mc1_bytes(raw_bytes)
        }
    }
}

## ---- JSON helpers ------------------------------------------------------------

encode_or_crash : RocJson -> Str
encode_or_crash = |val|
    match RocJson.encode(val) {
        Ok(s) => s
        Err(_) => crash "mini-crossword attempted to encode an invalid JSON value"
    }

u64_field : RocJson, Str -> U64
u64_field = |val, key|
    match RocJson.as_number(RocJson.get_or_null(val, key)) {
        Ok(s) => U64.from_str(s) ?? 0
        Err(_) => 0
    }

## ---- tests -------------------------------------------------------------------

answer : List(U8), Entry -> Str
answer = |key, e| Str.from_utf8_lossy(List.map(entry_cells(e), |i| at8(key, i)))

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
every_puzzle = RocList.indices(16)

# Every one of all 16 grids numbers ten entries, each with a clue, and solves cleanly.
expect List.all(every_puzzle, |p| {
    found = entries(key_of(p))
    List.len(found) == 10 and List.len(puzzle_at(p).clues) == 10 and
        List.all(found, |e| clue_text(puzzle_at(p), e) != "" and e.len >= 3)
})
expect List.all(every_puzzle, |p| List.all(puzzle_at(p).clues, |c| List.any(entries(key_of(p)), |e| e.number == c.number and e.across == c.across)))
expect List.all(every_puzzle, |p| List.len(key_of(p)) == 25)

expect List.all(every_puzzle, |p| {
    by_across = solve_by(p, Bool.True)
    by_down = solve_by(p, Bool.False)
    solved(by_across) and solved(by_down) and by_across.cells == by_down.cells and
        Str.starts_with(by_across.message, "Solved! A clean solve")
})

# ZERO answer leakage in records or snapshot across ALL 16 grids!
expect List.all(every_puzzle, |p| {
    key = key_of(p)
    shown = records(fresh(p))
    snap = snapshot(fresh(p))
    List.all(entries(key), |e| !Str.contains(shown, answer(key, e)) and !Str.contains(snap, answer(key, e)))
})

expect init(17).puzzle == 1 and init(0) == fresh(0) and init(15).puzzle == 15
expect lines(fresh(0)) == [
    "Puzzle 1 of 16 (round 1), cursor at row 1, column 2 typing across",
    "GOAL: fill every square correctly. DANGER: strikes 0/12, reveals 0/5, hints 0/3 - bust a budget and the grid fails.",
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
    "Filled 0 of 23. Checked 0, revealed 0/5, strikes 0/12.",
    "Score 0 pts | Streak 0 | Solved 0 | Hints 0/3 (-50 each)",
    "Buttons: [Hint] [Check] [Undo] [Reveal] [Erase] [Up] [Down] [Left] [Right] [Turn] [Next] [Restart] [Surrender]",
]
expect {
    shown = update(fresh(3), 1, "example")
    shown.message == "Entered CRAB at 1 Across." and List.get(lines(shown), 3) == Ok("1 #  C  R  A  B") and shown.puzzle == 0
}
expect List.map(entries(key_of(7)), |e| e.number) == [1, 1, 2, 3, 4, 4, 5, 5, 6, 7]
expect List.get(clue_lines(fresh(7), Bool.False), 1) == Ok("1. Sink or river valley (5)")

expect {
    typed = play(fresh(0), ["go 2 1", "type white"])
    typed.cursor == 9 and typed.message == "Typed 5 letters across from row 2, column 1." and
        List.get(lines(typed), 4) == Ok("2 W  H  I  T  E")
}
expect {
    down = play(fresh(0), ["go 1 2", "turn", "type chi"])
    down.cursor == 16 and !down.across and down.message == "Typed 3 letters down from row 1, column 2." and
        List.get(lines(down), 5) == Ok("3 _  I  _  _  _")
}
expect play(fresh(0), ["go 1 5", "turn", "type beer"]).cursor == 19
expect play(fresh(0), ["go 5 4", "type s"]).cursor == 23

wrong = play(fresh(0), ["across 1 crag", "check"])
expect wrong.message == "Checked 4 letters: 1 wrong, marked with ! (+1 strikes, 1/12)." and wrong.checks == 4 and wrong.strikes == 1 and List.get(lines(wrong), 3) == Ok("1 #  C  R  A  G!")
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

shown_c = play(fresh(0), ["reveal 1 2"])
expect List.get(lines(shown_c), 3) == Ok("1 #  C* _  _  _") and shown_c.reveals == 1 and shown_c.message == "Revealed the letter at row 1, column 2."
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

started = play(fresh(0), ["across 5 white"])
expect {
    bad = ["across 2 abc", "across 1 crabs", "across 1 cr4b", "go 1 1", "go 6 1", "go 1", "puzzle 17", "puzzle 0",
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

# Snapshots (v2 JSON + legacy MC1 byte-walk parser) & anti-tamper
expect List.all([fresh(2), wrong, shown_c, started, play(fresh(7), ["go 3 1", "turn", "type eat", "check", "reveal 1 3"])], |m| snapshot(restore(snapshot(m))) == snapshot(m))
expect restore(snapshot(wrong)).checks == 4 and restore(snapshot(wrong)).marks == wrong.marks and restore(snapshot(shown_c)).reveals == 1
expect restore("bad") == init(0) and restore("") == init(0) and restore("MC1|17|#.......................#|0000000000000000000000000|1|a|0|0") == init(0)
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

# Hint (no answer leak!), check-word, streak, canonical app_result & RunGraph
expect {
    hinted = update(fresh(0), 1, "hint")
    hinted.ok and Str.starts_with(hinted.message, "Hint (-50 pts): try 1 Across") and hinted.hints == 1 and !Str.contains(hinted.message, "CRAB")
}
expect {
    cw = play(fresh(0), ["across 1 crag", "check-word across 1"])
    cw.ok and cw.checks == 4 and at8(cw.marks, 4) == 1
}
expect {
    clean1 = solve_by(0, Bool.True)
    next_g = update(clean1, 1, "next")
    rec = records(clean1)
    clean1.streak == 1 and clean1.total_solved == 1 and next_g.streak == 1 and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"persistence_hint\":\"auto_saved\"") and
        Str.contains(rec, "\"run_schema\":\"id.run/v1\"") and
        Str.contains(rec, "id.leaderboard/v1")
}

# Full walkthrough restoring after every step
expect {
    steps = ["go 2 1", "type whale", "check", "across 5 white", "turn", "go 1 2", "type chime", "reveal 3 1",
        "across 6 aisle", "across 7 smear", "down 4 beer", "across 8 hens", "down 3 atlas", "down 2 risen"]
    walked = List.fold(steps, { m: fresh(0), ok: Bool.True }, |acc, cmd| {
        next_m = update(acc.m, 1, cmd)
        { m: next_m, ok: acc.ok and next_m.ok and snapshot(restore(snapshot(next_m))) == snapshot(next_m) }
    })
    walked.ok and solved(walked.m) and walked.m.checks == 5 and walked.m.reveals == 1
}

# Independent oracle for Puzzles 12-14 exact grids/Down answers and canonical app_result key
expect {
    down_ans = |p, num| {
        key = key_of(p)
        match List.find_first(entries(key), |e| !e.across and e.number == num) {
            Ok(e) => answer(key, e)
            Err(_) => ""
        }
    }
    solved_p = solve_by(11, Bool.True)
    List.get(puzzle_at(11).rows, 1) == Ok("#SPUR") and
        List.get(puzzle_at(12).rows, 1) == Ok("#FIRE") and
        List.get(puzzle_at(13).rows, 1) == Ok("#CLUE") and
        down_ans(11, 1) == "SPURT" and down_ans(11, 2) == "AUTO" and
        down_ans(12, 1) == "FIBER" and down_ans(12, 2) == "ARIA" and
        down_ans(13, 1) == "PLEAT" and down_ans(13, 2) == "AUNT" and
        Str.contains(records(solved_p), "\"app_result\":{")
}

# Arcade pass: hint cost, undo/redo, arrow + button aliases, restart, legacy restore.
expect {
    hinted = play(fresh(0), ["across 1 crab", "hint"])
    undone = update(hinted, 1, "undo")
    redone = update(undone, 1, "undo")
    hinted.hints == 1 and score_of(hinted) < score_of(play(fresh(0), ["across 1 crab"])) and
        undone.hints == 1 and filled_count(undone) == 4 and redone.hints == 1 and
        !update(fresh(0), 1, "undo").ok
}
expect {
    moved = play(fresh(0), ["Right", "Down"])
    revealed = update(fresh(0), 1, "Reveal")
    erased = play(fresh(0), ["across 1 crab", "go 1 2", "Erase"])
    moved.cursor == 7 and revealed.reveals == 1 and filled_count(erased) == 3
}
expect {
    clean = solve_by(0, Bool.True)
    second = play(clean, ["next", "across 1 raft"])
    restarted = update(second, 1, "restart")
    grade_of(clean) == "A+" and score_of(clean) > 1000 and
        Str.contains(view(clean), "*** SOLVED!") and Str.contains(view(clean), "[Next]") and
        restarted.puzzle == 1 and restarted.streak == 1 and filled_count(restarted) == 0 and
        update(second, 1, "reset").puzzle == 1
}
expect {
    legacy = "{\"v\":2,\"puzzle\":1,\"cells\":\"#.......................#\",\"marks\":\"0000000000000000000000000\",\"cursor\":1,\"across\":true,\"checks\":0,\"reveals\":0,\"streak\":0,\"total_solved\":0,\"solved_counted\":false,\"seed\":0}"
    restored = restore(legacy)
    restored.puzzle == 0 and restored.hints == 0 and !restored.has_prev and
        snapshot(restore(snapshot(restored))) == snapshot(restored)
}
expect {
    hinted = play(fresh(0), ["across 1 crab", "hint"])
    restored = restore(snapshot(hinted))
    snapshot(restored) == snapshot(hinted) and restored.hints == 1 and
        update(restored, 1, "undo").hints == 1
}

# Second pass: budgets, lose paths, escalation, anti-farming, buttons/aliases.
expect {
    # Win to completion, then Next escalates to round 2 with tighter budgets.
    won = solve_by(0, Bool.True)
    round2 = update(won, 1, "Next")
    won.streak == 1 and won.total_solved == 1 and round2.round == 2 and round2.puzzle == 1 and
        reveal_cap(round2) == 4 and strike_limit(round2) == 11 and
        Str.contains(round2.message, "Round 2") and
        Str.contains(view(round2), "Buttons: [Hint] [Check] [Undo] [Reveal] [Erase] [Up] [Down] [Left] [Right] [Turn] [Next] [Restart] [Surrender]")
}
expect {
    # Lose by busting the reveal budget: the 6th reveal fails, letter hidden.
    spent = play(fresh(0), ["reveal 1 2", "reveal 1 3", "reveal 1 4", "reveal 1 5", "reveal 2 1"])
    bust = update(spent, 1, "reveal 2 2")
    spent.reveals == 5 and !spent.failed and bust.failed and !bust.ok and bust.reveals == 5 and
        at8(bust.cells, 6) == 0 and Str.contains(bust.message, "FAILED") and
        !update(bust, 1, "across 5 white").ok and !update(bust, 1, "undo").ok and
        update(bust, 1, "restart").tainted and update(bust, 1, "next").puzzle == 1
}
expect {
    # Lose by strikes: re-checking one wrong letter busts the strike budget.
    struck = play(fresh(0), List.concat(["across 1 crag"], List.repeat("check", 12)))
    struck.failed and struck.strikes == 12 and struck.streak == 0 and
        Str.contains(view(struck), "*** GRID FAILED") and
        Str.contains(records(struck), "\"outcome\":\"failed\"")
}
expect {
    # Surrender loses without leaking answers; restart preserves round/setup.
    gave = play(solve_by(0, Bool.True), ["next", "across 1 raft", "Surrender"])
    retry = update(gave, 1, "Restart")
    gave.failed and gave.streak == 0 and retry.round == 2 and retry.puzzle == 1 and
        filled_count(retry) == 0 and !retry.failed
}
expect {
    # Undo never refunds check/reveal/hint costs (memorize-then-undo farming).
    revealed = play(fresh(0), ["reveal 1 2", "undo"])
    checked = play(fresh(0), ["across 1 crag", "check", "undo"])
    revealed.reveals == 1 and filled_count(revealed) == 0 and
        checked.checks == 4 and checked.strikes == 1
}
expect {
    # Restart after assistance is tainted: solving earns no clean streak/grade.
    assisted = play(fresh(0), ["reveal 1 2", "restart"])
    key = key_of(0)
    done = List.fold(List.keep_if(entries(key), |e| e.across), assisted, |m, e| update(m, 1, "across ${e.number.to_str()} ${answer(key, e)}"))
    assisted.tainted and solved(done) and done.streak == 0 and grade_of(done) == "B"
}
expect {
    # Re-solving an already-counted grid farms no extra streak or total.
    once = solve_by(0, Bool.True)
    twice = play(once, List.concat(["puzzle 1"], List.map(List.keep_if(entries(key_of(0)), |e| e.across), |e| "across ${e.number.to_str()} ${answer(key_of(0), e)}")))
    solved(twice) and twice.streak == 1 and twice.total_solved == 1 and
        Str.contains(twice.message, "Already counted")
}
expect {
    # Hint cap + rotation: the 4th hint is refused, repeat hints move on.
    hinted = play(fresh(0), ["hint", "hint", "hint"])
    refused = update(hinted, 1, "hint")
    hinted.hints == 3 and !refused.ok and refused.hints == 3 and
        Str.contains(refused.message, "Hint budget spent")
}
expect {
    # Every button label works exactly as typed (case-insensitive), plus aliases.
    base = play(fresh(0), ["across 1 crab", "go 1 2"])
    update(base, 1, "Hint").hints == 1 and update(base, 1, "Check").checks == 4 and
        filled_count(update(base, 1, "Undo")) == 0 and update(fresh(0), 1, "Reveal").reveals == 1 and
        filled_count(update(base, 1, "Erase")) == 3 and update(base, 1, "Right").cursor == 2 and
        update(base, 1, "Down").cursor == 6 and update(play(base, ["Right"]), 1, "Left").cursor == 1 and
        update(play(base, ["Down"]), 1, "Up").cursor == 1 and !update(base, 1, "Turn").across and
        update(base, 1, "Next").puzzle == 1 and filled_count(update(base, 1, "Restart")) == 0 and
        update(base, 1, "Surrender").failed and
        filled_count(play(fresh(0), ["a 1 crab", "d 2 risen"])) == 8 and
        !update(fresh(0), 1, "flip").across and filled_count(play(base, ["clear"])) == 3 and
        update(play(fresh(0), ["across 1 crag"]), 1, "checkword across 1").strikes == 1 and
        update(solve_by(0, Bool.True), 1, "rematch").round == 2
}
expect {
    # Invalid input is always a named rejection, never silent, state untouched.
    base = play(fresh(0), ["across 1 crab"])
    bad = ["hint now", "reveal 1", "puzzle two", "across x crab", "go a b", "check-word sideways 1", "erase 3 3", "surrender now", "next next"]
    List.all(bad, |cmd| {
        after = update(base, 1, cmd)
        !after.ok and after.cells == base.cells and after.hints == base.hints and after.message != base.message
    }) and Str.contains(update(base, 1, "bogus").message, "Not a command here")
}
expect {
    # A full-but-wrong grid says so instead of sitting silent.
    key = key_of(0)
    wrong_full = List.fold(List.keep_if(entries(key), |e| e.across), fresh(0), |m, e|
        if e.number == 1 { update(m, 1, "across 1 crag") } else { update(m, 1, "across ${e.number.to_str()} ${answer(key, e)}") })
    !solved(wrong_full) and filled_count(wrong_full) == open_count(wrong_full) and
        Str.contains(wrong_full.message, "Grid full but not correct yet")
}
expect {
    # Snapshot forgery: bad integrity tag rejected; untagged stats capped and
    # a restored solved board grants no streak/total.
    forged_tag = "{\"v\":2,\"puzzle\":1,\"cells\":\"#.......................#\",\"marks\":\"0000000000000000000000000\",\"cursor\":1,\"across\":true,\"checks\":0,\"reveals\":0,\"streak\":99,\"total_solved\":99,\"solved_counted\":false,\"seed\":0,\"integrity\":\"deadbeef\"}"
    forged_solved = "{\"v\":2,\"puzzle\":1,\"cells\":\"#CRABWHITEAISLESMEARHENS#\",\"marks\":\"0000000000000000000000000\",\"cursor\":1,\"across\":true,\"checks\":0,\"reveals\":0,\"streak\":99,\"total_solved\":99,\"solved_counted\":false,\"seed\":0}"
    restored = restore(forged_solved)
    restore(forged_tag) == init(0) and solved(restored) and restored.streak == 16 and
        restored.total_solved == 99 and restored.solved_counted
}
expect {
    # Abandoning an attempted grid breaks the streak; failed state round-trips.
    clean = solve_by(0, Bool.True)
    abandoned = play(clean, ["next", "across 1 raft", "next"])
    failed = update(fresh(0), 1, "surrender")
    abandoned.streak == 0 and abandoned.round == 2 and
        snapshot(restore(snapshot(failed))) == snapshot(failed) and restore(snapshot(failed)).failed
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
    id_ce_sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(id_ce_sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(id_ce_sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(id_ce_sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
