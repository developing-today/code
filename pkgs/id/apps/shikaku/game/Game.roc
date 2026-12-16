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

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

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
    List.map(indices(n * n), |i| {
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
level = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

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
    found = List.keep_if(List.map(indices(n * n), |i| if holds(q, i / n, i % n) { List.get(m.clues, i) ?? 0 } else { 0 }), |v| v != 0)
    List.len(found) == 1 and (List.first(found) ?? 0) == area(q)
}

covered : Model -> U64
covered = |m| List.fold(m.rects, 0, |acc, q| acc + area(q))

solved : Model -> Bool
solved = |m| {
    n = side(m.difficulty)
    covered(m) == n * n and List.all(m.rects, |q| rect_ok(m, q))
}

## Index of the rectangle covering a square, if any.
owner : Model, U64, U64 -> Result(U64, [None])
owner = |m, r, c| {
    hits = List.keep_if(List.map_with_index(m.rects, |q, k| if holds(q, r, c) { k + 1 } else { 0 }), |k| k != 0)
    match List.first(hits) {
        Ok(k) => Ok(k - 1)
        Err(_) => Err(None)
    }
}

clue_count : Model -> U64
clue_count = |m| List.count_if(m.clues, |v| v != 0)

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

lesser : U64, U64 -> U64
lesser = |a, b| if a < b { a } else { b }

greater : U64, U64 -> U64
greater = |a, b| if a > b { a } else { b }

## The first X marks a corner; the second draws the rectangle.
corner : Model -> Model
corner = |m| {
    pressed = { ..m, presses: m.presses + 1, path: "${m.path}x" }
    if !m.marking {
        { ..pressed, marking: Bool.True, ar: m.cy, ac: m.cx }
    } else {
        fresh = { r0: lesser(m.ar, m.cy), c0: lesser(m.ac, m.cx), r1: greater(m.ar, m.cy), c1: greater(m.ac, m.cx) }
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
        match owner(m, m.cy, m.cx) {
            Ok(k) => {
                kept = List.keep_if(List.map_with_index(m.rects, |q, j| { q, j }), |e| e.j != k)
                { ..pressed, rects: List.map(kept, |e| e.q) }
            }
            Err(_) => m
        }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost" } } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(step(m, key)) }
    else if key == "x" { capped(corner(m)) }
    else if key == "f" { capped(erase(m)) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

points : Model -> U64
points = |m| {
    par = 3 * clue_count(m)
    if m.phase != "won" { 0 } else if m.presses >= par { 500 } else { 500 + 10 * (par - m.presses) }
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
        match owner(m, r, c) {
            Ok(k) => {
                q = List.get(m.rects, k) ?? { r0: 0, c0: 0, r1: 0, c1: 0 }
                if rect_ok(m, q) { as_text([List.get(letters, k % 26) ?? 97]) } else { "#" }
            }
            Err(_) => "."
        }
    }
}

board : Model -> Str
board = |m| {
    n = side(m.difficulty)
    Str.join_with(List.map(indices(n), |r| Str.join_with(List.map(indices(n), |c| if c == m.cx and r == m.cy { "[${glyph(m, r, c)}]" } else { " ${glyph(m, r, c)} " }), "")), "\n")
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "Every square is in a rectangle with its number!" }
    else if m.phase == "lost" { "Out of moves. Reset to retry." }
    else if m.marking { "Corner set. Move to the opposite corner and press X." }
    else if List.any(m.rects, |q| !rect_ok(m, q)) { "A # rectangle needs exactly one number, equal to its size." }
    else if m.path == "" { "Split the grid into rectangles. Each holds one number equal to its size." }
    else { "X marks a corner. F removes the rectangle under the cursor." }

view : Model -> Str
view = |m| {
    n = side(m.difficulty)
    hint = if m.path == "" { "WASD move  X corner  F remove  V level before play" } else { "WASD move  X corner  F remove" }
    "SHIKAKU  ${level(m)}  ${points(m).to_str()} pts\n${board(m)}\nCovered ${covered(m).to_str()} of ${(n * n).to_str()}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"shikaku\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Shikaku ${m.phase} on ${level(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"presses\":${m.presses.to_str()},\"clues\":${clue_count(m).to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| update(state, 1, as_text([b])))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the puzzle, the cursor and every rectangle.
snapshot : Model -> Str
snapshot = |m| "SK1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("SK1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play(start(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal, one rectangle at a time.
route_zero : Str
route_zero = "xdsssxdwwwxsxdwxssxdwwxssssxdwwwwxsssxdwwwxssxaaaaxsssxdwwxssxdddwwxsxaaaaaaxdsxddddwxssxawxsxddwxsxaaaaaaxdxdxdx"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.presses == 30 and points(out) == 650 and restore(snapshot(out)) == out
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
