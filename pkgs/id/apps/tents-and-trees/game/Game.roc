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
import kit.Record
import kit.Tape
import lib.RocText
import lib.RocList

Model : {
    seed : U64, difficulty : U64, plan : List(U8), marks : List(U64),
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
    { seed: s, difficulty, plan, marks: List.repeat(0, List.len(plan)), cx: 0, cy: 0, presses: 0, phase: "in_progress", path: "" }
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

## X puts up or takes down a tent; F lays or lifts a grass mark.
toggle : Model, Str -> Model
toggle = |m, key| {
    i = m.cy * side(m.difficulty) + m.cx
    if (List.get(m.plan, i) ?? 46) == tree_byte {
        m
    } else {
        wanted = if key == "x" { 1 } else { 2 }
        value = if mark_at(m, i) == wanted { 0 } else { wanted }
        marks = List.set(m.marks, i, value) ?? m.marks
        marked = { ..m, marks, presses: m.presses + 1, path: "${m.path}${key}" }
        if solved(marked) { { ..marked, phase: "won" } } else { marked }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Hint: move the cursor onto the first solution tent not yet placed.
hint_step : Model -> Model
hint_step = |m| {
    n = side(m.difficulty)
    missing = List.keep_if(RocList.indices(n * n), |i| (List.get(m.plan, i) ?? 46) == tent_byte and mark_at(m, i) != 1)
    match List.first(missing) {
        Ok(i) => capped({ ..m, cx: i % n, cy: i / n, path: "${m.path}h" })
        Err(_) => m
    }
}

## Undo replays the tape minus its last accepted input.
undo_step : Model -> Model
undo_step = |m| {
    keys = Str.to_utf8(m.path)
    if List.is_empty(keys) {
        m
    } else {
        keep = List.take_first(keys, List.len(keys) - 1)
        # A leading v already chose the difficulty; replaying it would cycle again.
        apply_keys = if List.first(keep) == Ok(118) { List.drop_first(keep, 1) } else { keep }
        replayed = List.fold(apply_keys, start(m.seed, m.difficulty), |state, b| update(state, 1, RocText.text_of([b])))
        { ..replayed, path: RocText.text_of(keep) }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if key == "next" and m.phase == "won" { start(m.seed + 1, m.difficulty) }
    else if key == "undo" or key == "u" { undo_step(m) }
    else if m.phase != "in_progress" { m }
    else if key == "hint" or key == "h" { hint_step(m) }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "up" { capped(step(m, "w")) }
    else if key == "down" { capped(step(m, "s")) }
    else if key == "left" { capped(step(m, "a")) }
    else if key == "right" { capped(step(m, "d")) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { capped(step(m, key)) }
    else if key == "x" or key == "f" { capped(toggle(m, key)) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

points : Model -> U64
points = |m| {
    par = 2 * trees(m)
    if m.phase == "won" {
        if m.presses >= par { 500 } else { 500 + 10 * (par - m.presses) }
    } else {
        n = side(m.difficulty)
        correct = List.count_if(RocList.indices(n * n), |i| mark_at(m, i) == 1 and (List.get(m.plan, i) ?? 46) == tent_byte)
        wrong = List.count_if(RocList.indices(n * n), |i| mark_at(m, i) == 1 and (List.get(m.plan, i) ?? 46) != tent_byte)
        base = correct * 50
        if base > wrong * 25 { base - wrong * 25 } else { 0 }
    }
}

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

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m| {
    i = m.cy * side(m.difficulty) + m.cx
    if m.phase == "won" { "Every tree has its tent!" }
    else if m.phase == "lost" { "Out of moves. Reset to retry." }
    else if any_wrong(m) { "A tally is over, or a tent marked ! breaks a rule." }
    else if m.path == "" { "Put one tent beside each tree. The numbers count tents in each row and column." }
    else if (List.get(m.plan, i) ?? 46) == tree_byte { "Trees stay where they are." }
    else { "Tents never touch, not even corner to corner." }
}

view : Model -> Str
view = |m| {
    placed = List.count_if(m.marks, |v| v == 1)
    hint = if m.phase == "won" { "[Next] next puzzle  [Reset] replay" } else if m.path == "" { "[^][<][v][>] WASD/arrows move  [Tent X]  [Grass F]  [Hint H]  [Undo U]  V level before play" } else { "[^][<][v][>] WASD/arrows move  [Tent X]  [Grass F]  [Hint H]  [Undo U]" }
    "TENTS AND TREES  ${level(m)}  ${points(m).to_str()} pts\n${board(m)}\nTents ${placed.to_str()} of ${trees(m).to_str()}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "tents-and-trees", title: "Tents and Trees", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "presses", value: m.presses }, { name: "trees", value: trees(m) }],
})

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the layout, the cursor and every mark.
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
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero)
expect init(95) == init(5) and restore(snapshot(play(init(5), "vxd"))) == play(init(5), "vxd")
expect restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("TT1104") == init(0) and restore("TT1002") == init(0) and restore("TT1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(view(play(init(0), route_zero)), "Every tree has its tent!")
expect {
    hinted = update(init(0), 1, "hint")
    placed = update(hinted, 1, "x")
    hinted.cx == 0 and hinted.cy == 0 and points(placed) == 50 and update(placed, 1, "undo") == hinted and update(init(0), 1, "down").cy == 1 and Str.contains(view(init(0)), "[Tent X]")
}
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    nxt.phase == "in_progress" and nxt.seed == 1 and nxt.difficulty == won.difficulty and restore(snapshot(update(init(0), 1, "hint"))) == update(init(0), 1, "hint")
}
