# Shikaku: split the grid into rectangles.
#
# Every rectangle holds exactly one number, and that number is the count of
# its squares. Easy is 5 by 5, Normal 7 by 7 and Hard 9 by 9, with numbers
# from 2 to 9. Each level has a bank of twelve puzzles with exactly one
# solution, and the seed picks a puzzle plus one of eight symmetries
# (transpose, flip rows, flip columns), which keep the rules and the single
# solution.
#
# X marks one corner and X again marks the opposite corner, which draws the
# rectangle between them and clears any rectangle it overlaps. F drops a
# marked corner, or removes the rectangle under the cursor. A rectangle that
# breaks the rule is drawn with #; a good one with its own letter. The puzzle
# is solved when the rectangles cover the grid and none shows #.
#
# Word aliases (up/down/left/right, mark/corner, drop/remove, difficulty,
# hint) are normalized to the canonical path keys w/a/s/d/x/f/v/h before
# anything is recorded, so a snapshot only ever holds canonical keys. H is a
# hint: it jumps the cursor to the first cell of the first bad rectangle, or
# to the first uncovered square, and each hint in the path costs 25 points.
# After a win or a loss, `next` starts seed + 1 at the same difficulty; like
# `reset` it is not recorded in the path, it starts a fresh model.
#
# Score is live, not just on a solve: 10 points per cell in a good
# rectangle, -5 per cell in a bad (#) rectangle and -25 per hint, with that
# live part clamped at 0. Solving adds the old bonus on top: 500, plus 10
# for every x/f press under three times the count of numbers.
import lib.RocNum
import kit.Record
import kit.Tape
import lib.RocText
import lib.RocList
import primitives.Cohort

Rect : { r0 : U64, c0 : U64, r1 : U64, c1 : U64 }

Model : {
    seed : U64, difficulty : U64, clues : List(U64), rects : List(Rect),
    marking : Bool, ar : U64, ac : U64,
    cx : U64, cy : U64, presses : U64, phase : Str, path : Str,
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

letters : List(U8)
letters = Str.to_utf8("abcdefghijklmnopqrstuvwxyz")

easy_bank : List(Str)
easy_bank = [
    ".....2522.3.6...........5",
    ".8.......48..........2.3.",
    "..4....4.5......9......3.",
    ".84.........333....2.2...",
    "..6...3...3...32.4..4....",
    "...5..5.........8....4..3",
    "....5....4.9...3....2..2.",
    "....3...6.6....22..4...2.",
    "..5....4..6......2..4...4",
    "..8..2...22...2...4..23..",
    "5..3..5..2..3.3.......22.",
    "8...........9.......2.222",
]

normal_bank : List(Str)
normal_bank = [
    ".8.3.....2.5........3...3.4...4..32.4..2.2.2.2...",
    "...23.....3..7.8.............252...22........247.",
    "...82.4.............2.......8...9.3...4.3.2.2..2.",
    ".8.4..............48...2.....3..............659..",
    "2...4......3..4...4.....6..522.....4.22.52....2..",
    "....2.2...9.......5.......8..8.4..........7....22",
    "......4.8..6......2..6...8...23.........532......",
    "...2...6......6...637........3..43..3.....4....2.",
    "..6..7....63..6.2...3....3........2......2.43.2..",
    ".6.....2...836........3..6..9...........2.....22.",
    ".4....4..5..8........3.........2....5..3342.4..2.",
    "..5.......2..4.6........445..6......3..4...3....3",
]

hard_bank : List(Str)
hard_bank = [
    "...5...3......8.............9....2363....5................8......9.2..5...5...5.3",
    "4...8.....5...4.2....6.............5...2.....3.........24..5.7.2.2.7.5.2....4.2..",
    ".....4...28..7...7.........4..8...........87...............2...28..2..62.4.......",
    "9................8..8.2....2.2..4.....63....2.....4..2......8..4.3.6.2.22.....2..",
    "....9..........9...9......2......8......3...2.......6.6...222....9.2.....22...2.4",
    ".3.....9..3..4.......4.......5.324.6..........8...64...........4..3..4..2.2.2...3",
    "2...2.3....6...3.3....4.47...9..2.......3.........6.......2.......4....6..9...6..",
    "....5..3..4...8.4.36.5.........6......4.....6.........3.......2.......9.2.3.4.2.2",
    "......7...4..4..8..6..........2.88..4.........8..............6.....52.4..5.......",
    ".....9....6.....3.........4..64....2...2........22.6..3....2...2.43....4.5.3..36.",
    "...5.......2..2..9.4...............6....4....7.28.9....53....3.2...3.3......2..2.",
    "..........29..9.................8...95.....6....2.2..7...9......2.....32.....33..",
]

side : U64 -> U64
side = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 7 } else { 9 }

## Lays out puzzle `seed % 12` under symmetry `(seed / 12 + seed) % 8`.
deal : U64, U64 -> List(U64)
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
        ch = List.get(text, r2 * n + c2) ?? 46
        if ch >= 49 and ch <= 57 { (ch - 48).to_u64() } else { 0 }
    })
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    {
        seed: s, difficulty, clues: deal(s, difficulty), rects: [], marking: Bool.False, ar: 0, ac: 0,
        cx: 0, cy: 0, presses: 0, phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- rules -----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

holds : Rect, U64, U64 -> Bool
holds = |q, r, c| r >= q.r0 and r <= q.r1 and c >= q.c0 and c <= q.c1

area : Rect -> U64
area = |q| (q.r1 - q.r0 + 1) * (q.c1 - q.c0 + 1)

overlaps : Rect, Rect -> Bool
overlaps = |a, b| !(a.r1 < b.r0 or b.r1 < a.r0 or a.c1 < b.c0 or b.c1 < a.c0)

## Exactly one number inside, equal to the area.
rect_ok : Model, Rect -> Bool
rect_ok = |m, q| {
    n = side(m.difficulty)
    found = List.keep_if(List.map(RocList.indices(n * n), |i| if holds(q, i / n, i % n) { List.get(m.clues, i) ?? 0 } else { 0 }), |v| v != 0)
    List.len(found) == 1 and (List.first(found) ?? 0) == area(q)
}

covered : Model -> U64
covered = |m| List.fold(m.rects, 0, |acc, q| acc + area(q))

solved : Model -> Bool
solved = |m| {
    n = side(m.difficulty)
    covered(m) == n * n and List.all(m.rects, |q| rect_ok(m, q))
}

missing : U64
missing = 999

## Index of the rectangle covering a square, or `missing`.
owner : Model, U64, U64 -> U64
owner = |m, r, c| {
    hits = List.keep_if(List.map_with_index(m.rects, |q, k| if holds(q, r, c) { k + 1 } else { 0 }), |k| k != 0)
    (List.first(hits) ?? (missing + 1)) - 1
}

clue_count : Model -> U64
clue_count = |m| List.count_if(m.clues, |v| v != 0)

## How many numbers a rectangle holds, good or bad.
rect_clue_count : Model, Rect -> U64
rect_clue_count = |m, q| {
    n = side(m.difficulty)
    List.count_if(RocList.indices(n * n), |i| holds(q, i / n, i % n) and (List.get(m.clues, i) ?? 0) != 0)
}

## Cells in rectangles that obey the rule, and cells in # rectangles.
good_cells : Model -> U64
good_cells = |m| List.fold(m.rects, 0, |acc, q| if rect_ok(m, q) { acc + area(q) } else { acc })

bad_cells : Model -> U64
bad_cells = |m| List.fold(m.rects, 0, |acc, q| if rect_ok(m, q) { acc } else { acc + area(q) })

bad_count : Model -> U64
bad_count = |m| List.count_if(m.rects, |q| !rect_ok(m, q))

## Hints taken, counted from the canonical `h` keys in the path (104 is
## `h`), so the cost replays from a snapshot with no extra state.
hints : Model -> U64
hints = |m| List.count_if(Str.to_utf8(m.path), |b| b == 104)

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

## The first X marks a corner; the second draws the rectangle.
corner : Model -> Model
corner = |m| {
    pressed = { ..m, presses: m.presses + 1, path: "${m.path}x" }
    if !m.marking {
        { ..pressed, marking: Bool.True, ar: m.cy, ac: m.cx }
    } else {
        fresh = { r0: RocNum.min_u64(m.ar, m.cy), c0: RocNum.min_u64(m.ac, m.cx), r1: RocNum.max_u64(m.ar, m.cy), c1: RocNum.max_u64(m.ac, m.cx) }
        rects = List.append(List.keep_if(m.rects, |q| !overlaps(q, fresh)), fresh)
        drawn = { ..pressed, rects, marking: Bool.False }
        if solved(drawn) { { ..drawn, phase: "won" } } else { drawn }
    }
}

## F drops a marked corner, or removes the rectangle under the cursor.
erase : Model -> Model
erase = |m| {
    pressed = { ..m, presses: m.presses + 1, path: "${m.path}f" }
    if m.marking {
        { ..pressed, marking: Bool.False }
    } else {
        k = owner(m, m.cy, m.cx)
        if k == missing {
            m
        } else {
            kept = List.keep_if(List.map_with_index(m.rects, |q, j| { q, j }), |e| e.j != k)
            { ..pressed, rects: List.map(kept, |e| e.q) }
        }
    }
}

## Index of the first bad rectangle, or `missing`.
first_bad : Model -> U64
first_bad = |m| {
    hits = List.keep_if(List.map_with_index(m.rects, |q, k| if rect_ok(m, q) { 0 } else { k + 1 }), |k| k != 0)
    (List.first(hits) ?? (missing + 1)) - 1
}

## First uncovered square in reading order, or `missing`.
first_uncovered : Model -> U64
first_uncovered = |m| {
    n = side(m.difficulty)
    hits = List.keep_if(RocList.indices(n * n), |i| owner(m, i / n, i % n) == missing)
    List.first(hits) ?? missing
}

## H jumps to the problem: the first cell of the first bad rectangle if
## there is one, else the first uncovered square. It records the canonical
## `h` in the path (so it counts toward max_path and can cap the run as
## lost, like any other recorded key, and its 25-point cost is the count of
## `h` keys on replay). A marked corner is left standing.
hint_move : Model -> Model
hint_move = |m| {
    n = side(m.difficulty)
    k = first_bad(m)
    i = first_uncovered(m)
    if k != missing {
        q = List.get(m.rects, k) ?? { r0: 0, c0: 0, r1: 0, c1: 0 }
        { ..m, cx: q.c0, cy: q.r0, path: "${m.path}h" }
    } else if i != missing {
        { ..m, cx: i % n, cy: i / n, path: "${m.path}h" }
    } else {
        m
    }
}

## Word aliases fold onto the canonical path keys before anything is
## recorded, so the path (and therefore every snapshot) only ever holds
## w/a/s/d/x/f/h. Reset and next are commands, never path keys.
canonical : Str -> Str
canonical = |key|
    if key == "up" { "w" }
    else if key == "down" { "s" }
    else if key == "left" { "a" }
    else if key == "right" { "d" }
    else if key == "mark" or key == "corner" { "x" }
    else if key == "drop" or key == "remove" { "f" }
    else if key == "difficulty" { "v" }
    else if key == "hint" { "h" }
    else { key }

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    k = canonical(key)
    if k == "reset" { init(m.seed) }
    else if k == "next" {
        # Like reset, next is not recorded: after a win or a loss it starts
        # a fresh model at seed + 1 (wrapping in start) and the same
        # difficulty. Mid-game it is refused.
        if m.phase == "in_progress" { m } else { start(m.seed + 1, m.difficulty) }
    }
    else if m.phase != "in_progress" { m }
    else if k == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if k == "w" or k == "a" or k == "s" or k == "d" { capped(step(m, k)) }
    else if k == "x" { capped(corner(m)) }
    else if k == "f" { capped(erase(m)) }
    else if k == "h" { capped(hint_move(m)) }
    else { m }
}

wants : Model -> Str
wants = |_m| "{}"

## Live score, shown and recorded during play: 10 per cell in a good
## rectangle, -5 per cell in a bad one, -25 per hint, clamped at 0. A solve
## adds the old bonus on top of that live part: 500, plus 10 for every x/f
## press under par (three times the count of numbers). So a clean Normal
## solve is 49 * 10 + 500 + 10 * (par - presses), less any hint costs.
points : Model -> U64
points = |m| {
    par = 3 * clue_count(m)
    earned = 10 * good_cells(m)
    penalty = 5 * bad_cells(m) + 25 * hints(m)
    live = if earned > penalty { earned - penalty } else { 0 }
    bonus = if m.phase != "won" { 0 } else if m.presses >= par { 500 } else { 500 + 10 * (par - m.presses) }
    live + bonus
}

## ---- view ----------------------------------------------------------------------

glyph : Model, U64, U64 -> Str
glyph = |m, r, c| {
    v = List.get(m.clues, r * side(m.difficulty) + c) ?? 0
    if v != 0 {
        v.to_str()
    } else if m.marking and m.ar == r and m.ac == c {
        "+"
    } else {
        k = owner(m, r, c)
        if k == missing {
            "."
        } else {
            q = List.get(m.rects, k) ?? { r0: 0, c0: 0, r1: 0, c1: 0 }
            if rect_ok(m, q) { RocText.text_of([List.get(letters, k % 26) ?? 97]) } else { "#" }
        }
    }
}

board : Model -> Str
board = |m| {
    n = side(m.difficulty)
    Str.join_with(List.map(RocList.indices(n), |r| Str.join_with(List.map(RocList.indices(n), |c| if c == m.cx and r == m.cy { "[${glyph(m, r, c)}]" } else { " ${glyph(m, r, c)} " }), "")), "\n")
}

## What a hint just landed on, named from the state: the bad rectangle's
## size and number count, or the uncovered square.
hint_notice : Model -> Str
hint_notice = |m| {
    k = owner(m, m.cy, m.cx)
    if k == missing {
        "Hint (-25 pts): this square is uncovered. Cover it with a rectangle holding exactly one number, equal to its size."
    } else {
        q = List.get(m.rects, k) ?? { r0: 0, c0: 0, r1: 0, c1: 0 }
        if rect_ok(m, q) {
            "Hint (-25 pts): this rectangle is already good."
        } else {
            "Hint (-25 pts): bad # rectangle here, size ${area(q).to_str()} holding ${rect_clue_count(m, q).to_str()} number(s). It needs exactly one number, equal to its size."
        }
    }
}

## The message line is worked out from the state, so a replay shows the same.
## A path ending in `h` means the last input was a hint, so its problem is
## named until the next recorded key.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "Every square is in a rectangle with its number! Type next for the next puzzle." }
    else if m.phase == "lost" { "Out of moves. Reset to retry, or type next for the next puzzle." }
    else if Str.ends_with(m.path, "h") { hint_notice(m) }
    else if m.marking { "Corner set. Move to the opposite corner and press X." }
    else if bad_count(m) > 0 { "A # rectangle needs exactly one number, equal to its size. H jumps to it (-25 pts)." }
    else if m.path == "" { "Split the grid into rectangles. Each holds one number equal to its size." }
    else { "X marks a corner. F removes the rectangle under the cursor." }

view : Model -> Str
view = |m| {
    n = side(m.difficulty)
    help = if m.path == "" { "WASD/arrows move  X/mark corner  F/drop remove  H/hint -25  V/difficulty level before play  next after win/loss" } else { "WASD/arrows move  X/mark corner  F/drop remove  H/hint -25  next after win/loss" }
    warning = if m.phase == "in_progress" and bad_count(m) > 0 { "!! DANGER: ${bad_count(m).to_str()} bad # rectangle(s), ${bad_cells(m).to_str()} cell(s) at -5 pts each -- F removes one, H hint jumps there.\n" } else { "" }
    "SHIKAKU  ${level(m)}  ${points(m).to_str()} pts\n${board(m)}\nCovered ${covered(m).to_str()} of ${(n * n).to_str()}  Good ${good_cells(m).to_str()}  Bad ${bad_cells(m).to_str()}  Hints ${hints(m).to_str()}\n${warning}${notice(m)}\n[^][<][v][>] [Mark x] [Drop f] [Hint h] [Next] [Reset]\n${help}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = points(m).to_str()
    ar_hints = hints(m)
    ar_elig_json = if ar_hints == 0 { "true" } else { "false" }
    ar_summary = "Shikaku ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"shikaku\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"moves\":${m.presses.to_str()},\"hints\":${ar_hints.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"presses\":${m.presses.to_str()},\"clues\":${clue_count(m).to_str()},\"hints\":${ar_hints.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the puzzle, the cursor and every rectangle.
# The tape only ever holds canonical keys (aliases are folded in update),
# including `h` for a hint, which restore replays through update like any
# other key; reset and next start fresh models and are never on the tape.
snapshot : Model -> Str
snapshot = |m| Tape.write("SK1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "SK1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal, one rectangle at a time.
route_zero : Str
route_zero = "xdsssxdwwwxsxdwxssxdwwxssssxdwwwwxsssxdwwwxssxaaaaxsssxdwwxssxdddwwxsxaaaaaaxdsxddddwxssxawxsxddwxsxaaaaaaxdxdxdx"

expect {
    out = play(init(0), route_zero)
    # 49 good cells * 10 live, plus the 500 + 10 * (45 - 30) solve bonus.
    out.phase == "won" and out.presses == 30 and points(out) == 1140 and restore(snapshot(out)) == out
}
expect List.take_first(deal(5, 3), 20) == [0, 0, 0, 6, 0, 0, 0, 0, 3, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] and List.fold(deal(7, 1), 0, |a, v| a + v) == 25
expect clue_count(init(0)) == 15 and List.len(start(0, 3).clues) == 81 and List.len(start(0, 1).clues) == 25
expect Str.contains(view(init(0)), "[.] 8  .  3  .  .  . \n .  .  2  .  5  .  . \n .  .  .  .  .  .  3 \n")
expect Str.contains(view(play(init(0), "x")), "[+] 8  .  3  .  .  . \n") and play(init(0), "x").marking
expect Str.contains(view(play(init(0), "xdx")), " # [8] .  3  .  .  . \n") and play(init(0), "xdx").rects == [{ r0: 0, c0: 0, r1: 0, c1: 1 }]
expect Str.contains(view(play(init(0), "xdsssx")), " a  8  .  3  .  .  . \n a  a  2  .  5  .  . \n a  a  .  .  .  .  3 \n a [a] .  3  .  4  . \n")
expect play(init(0), "xdsxf").rects == [] and play(init(0), "xdsxsf").path == "xdsxs" and play(init(0), "xxf").rects == [] and play(init(0), "xf").marking == Bool.False
expect play(init(0), "xdsxxx").rects == [{ r0: 1, c0: 1, r1: 1, c1: 1 }]
expect play(init(0), "wa").path == "" and play(init(0), "dddddddd").cx == 6
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxd"))) == play(init(5), "vxd")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("SK1104") == init(0) and restore("SK1002") == init(0) and restore("SK1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(view(play(init(0), route_zero)), "Every square is in a rectangle")
expect {
    # Word aliases land on exactly the canonical model and path.
    aliased = update(update(update(update(init(0), 1, "right"), 1, "mark"), 1, "down"), 1, "corner")
    aliased == play(init(0), "dxsx") and aliased.path == "dxsx" and update(play(init(0), "ds"), 1, "up") == play(init(0), "dsw") and update(play(init(0), "ds"), 1, "left") == play(init(0), "dsa")
}
expect update(init(0), 1, "difficulty") == play(init(0), "v") and update(play(init(0), "x"), 1, "drop") == play(init(0), "xf") and update(play(init(0), "xdx"), 1, "remove") == play(init(0), "xdxf") and update(init(0), 1, "hint") == play(init(0), "h") and snapshot(update(init(0), 1, "right")) == snapshot(play(init(0), "d"))
expect {
    # Live score mid-game: one good 8-cell rectangle is 80, in view and
    # records; a bad 2-cell rectangle is -10, clamped to 0.
    mid = play(init(0), "xdsssx")
    points(mid) == 80 and points(mid) > 0 and Str.contains(view(mid), "80 pts") and Str.contains(records(mid), "\"score\":80") and points(play(init(0), "xdx")) == 0 and bad_cells(play(init(0), "xdx")) == 2
}
expect {
    # Hint jumps to the first uncovered square after a good rectangle and
    # costs 25 (80 -> 55); with a bad rectangle it jumps to its first cell
    # and names the size and number count, under a DANGER warning.
    after_hint = play(init(0), "xdsssxh")
    after_hint.cx == 2 and after_hint.cy == 0 and points(after_hint) == 55 and hints(after_hint) == 1 and Str.contains(view(after_hint), "uncovered")
}
expect {
    bad_hint = play(init(0), "xdxh")
    bad_hint.cx == 0 and bad_hint.cy == 0 and points(bad_hint) == 0 and Str.contains(view(bad_hint), "bad # rectangle here, size 2 holding 1 number(s)") and Str.contains(view(bad_hint), "DANGER") and !Str.contains(view(play(init(0), "xdsssx")), "DANGER")
}
expect {
    # Next is refused mid-game; after a win or a loss it starts seed + 1
    # (wrapping past 89) at the same difficulty, unrecorded like reset.
    won = play(init(0), route_zero)
    update(won, 1, "next") == start(1, 2) and update({ ..won, difficulty: 3 }, 1, "next") == start(1, 3) and update({ ..won, seed: 89 }, 1, "next") == start(0, 2) and update({ ..init(0), phase: "lost" }, 1, "next") == start(1, 2) and update(init(0), 1, "next") == init(0) and update(play(init(0), "d"), 1, "next") == play(init(0), "d")
}
expect {
    # A snapshot whose path holds hints round-trips exactly, and the view
    # carries the button row and help line.
    after_hint = play(init(0), "xdsssxh")
    restore(snapshot(after_hint)) == after_hint and restore(snapshot(play(init(0), "xdxh"))) == play(init(0), "xdxh") and Str.contains(view(init(0)), "[^][<][v][>] [Mark x] [Drop f] [Hint h] [Next] [Reset]") and Str.contains(view(init(0)), "WASD/arrows move")
}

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
    and Str.contains(ar_init_rec, "\"app_id\":\"shikaku\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
