import lib.RocJson
import rng.Rng
import lib.RocList
import midway.HistorySave
import primitives.Cohort

# Tangram: fit the seven tans (two large triangles, a medium triangle, two
# small triangles, a square and a parallelogram) into a seeded silhouette
# before the move budget runs out. Pieces move a unit at a time in eight
# directions, turn in 45-degree steps and flip. Solving raises the level
# (more scrambled silhouette, fewer moves); losing lowers it. Hints are
# capped and, like undo, reset and skipping, add debt that survives every
# reset, undo and next puzzle, so no shortcut can be farmed for score or
# grade. Geometry is exact: every coordinate is a + b*sqrt(2) with integer
# a and b, so coverage and overlap are decided with integer arithmetic only.

Command : [
    Reset,
    NewPuzzle,
    Hint,
    Undo,
    Focus(U64),
    Move(U64, U64, U64),
    Turn(U64, U64),
    Flip(U64),
    Invalid,
]

## a + b*sqrt(2)
Q : { a : I64, b : I64 }

Pt : { x : Q, y : Q }

Pose : { rot : U64, flip : U64, at : Pt }

## A clipped vertex with the line (a point on it and its direction) of the
## edge arriving at it.
Corner : { v : Pt, p : Pt, d : Pt }

## What undo restores. Hints and debt are deliberately not in the frame:
## undoing a hinted piece never refunds the hint or its debt.
UndoFrame : { poses : List(Pose), moves : U64 }

Model : {
    seed : U64,
    puzzle : U64,
    target : List(Pose),
    poses : List(Pose),
    moves : U64,
    hints : U64,
    solved : Bool,
    failed : Bool,
    level : U64,
    debt : U64,
    focus : U64,
    past : List(UndoFrame),
    notice : Str,
    message : Str,
    history : List(Str),
    difficulty : Str,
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

## One unit (the small triangle's leg) in coordinate steps.
unit : I64
unit = 8

## The board is 20 units across and 11 high.
board_w : I64
board_w = 160

board_h : I64
board_h = 88

names : List(Str)
names = ["L1", "L2", "M", "S1", "S2", "Q", "P"]

glyphs : List(Str)
glyphs = ["L", "l", "M", "S", "s", "Q", "P"]

dir_names : List(Str)
dir_names = ["e", "ne", "n", "nw", "w", "sw", "s", "se"]

help_line : Str
help_line = "Send a Buttons command exactly as shown, or type: <piece> e/ne/n/nw/w/sw/s/se [1-12], <piece> turn [cw], <piece> flip, hint, undo, new, reset. A bare piece name focuses it; its one-step moves fill the second Buttons row."

## Hints place a piece exactly, so they are a capped, escalating oracle:
## at most three per puzzle, ever, however often undo or reset is used.
max_hints : U64
max_hints = 3

max_level : U64
max_level = 8

max_debt : U64
max_debt = 9999

## Move budget: 36 at level 1, two fewer per level, 22 at level 8. Running
## out without solving loses the puzzle; there is no silent dead end, the
## Buttons row then offers only [new] (ease a level) and [reset] (retry).
budget_for : U64 -> U64
budget_for = |level| if level <= 1 { 36 } else if level >= max_level { 22 } else { 38 - 2 * level }

budget : Model -> U64
budget = |model| budget_for(model.level)

## Saturating debt: every shortcut pays into it and nothing but solving
## (a small relief in settle) ever pays it down. It survives undo, reset,
## skipping and losing, and it is replayed from the snapshot history.
add_debt : U64, U64 -> U64
add_debt = |debt, charge| if debt + charge > max_debt { max_debt } else { debt + charge }

hint_charge : U64 -> U64
hint_charge = |hints| if hints == 0 { 50 } else if hints == 1 { 100 } else { 200 }

## S-F grade. Debt and hints cap it hard: a hint-carried or shortcut-funded
## solve can finish the puzzle but can never grade well, and a loss is F.
## "-" while the puzzle is still live.
grade : Model -> Str
grade = |model| {
    if model.failed {
        "F"
    } else if !model.solved {
        "-"
    } else if model.hints == 0 and model.moves <= 16 and model.debt == 0 {
        "S"
    } else if model.hints <= 1 and model.moves <= 22 and model.debt < 50 {
        "A"
    } else if model.hints <= 2 and model.moves <= 28 and model.debt < 150 {
        "B"
    } else if model.hints <= max_hints and model.moves <= budget(model) and model.debt < 300 {
        "C"
    } else {
        "D"
    }
}

## Loud refusal: the notice is the only thing that changes. Poses, moves,
## hints, debt, level and history are untouched, so junk can neither mutate
## state nor be farmed, and it is never recorded in the snapshot history.
refuse : Model, Str -> Model
refuse = |model, notice| { ..model, notice: notice }

record : Model, Command -> Model
record = |model, command| { ..model, notice: "", history: List.append(model.history, canonical(command)) }

# --- exact numbers a + b*sqrt(2) ----------------------------------------------------

num : I64 -> Q
num = |a| { a: a, b: 0 }

root : I64 -> Q
root = |b| { a: 0, b: b }

add : Q, Q -> Q
add = |x, y| { a: x.a + y.a, b: x.b + y.b }

sub : Q, Q -> Q
sub = |x, y| { a: x.a - y.a, b: x.b - y.b }

mul : Q, Q -> Q
mul = |x, y| { a: x.a * y.a + 2 * x.b * y.b, b: x.a * y.b + x.b * y.a }

neg : Q -> Q
neg = |x| { a: 0 - x.a, b: 0 - x.b }

## Exact halving; callers only halve even numbers.
half : Q -> Q
half = |x| { a: x.a / 2, b: x.b / 2 }

is_zero : Q -> Bool
is_zero = |x| x.a == 0 and x.b == 0

## The sign of a + b*sqrt(2): -1, 0 or 1, decided by comparing a*a with 2*b*b.
sign : Q -> I64
sign = |x| {
    aa = x.a * x.a
    bb = 2 * x.b * x.b
    if x.a >= 0 and x.b >= 0 {
        if x.a == 0 and x.b == 0 { 0 } else { 1 }
    } else if x.a <= 0 and x.b <= 0 {
        -1
    } else if x.a > 0 {
        if aa > bb { 1 } else { -1 }
    } else if bb > aa {
        1
    } else {
        -1
    }
}

isqrt_from : I64, I64 -> I64
isqrt_from = |r, n| if (r + 1) * (r + 1) <= n { isqrt_from(r + 1, n) } else { r }

## floor(a + b*sqrt(2))
qfloor : Q -> I64
qfloor = |x| {
    s = isqrt_from(0, 2 * x.b * x.b)
    if x.b == 0 {
        x.a
    } else if x.b > 0 {
        x.a + s
    } else {
        x.a - s - 1
    }
}

floor_div : I64, I64 -> I64
floor_div = |a, n| if a >= 0 { a / n } else { 0 - ((0 - a + n - 1) / n) }

# --- points -------------------------------------------------------------------------

pt : I64, I64 -> Pt
pt = |x, y| { x: num(x), y: num(y) }

at : I64, I64 -> Pt
at = |x, y| pt(unit * x, unit * y)

padd : Pt, Pt -> Pt
padd = |p, r| { x: add(p.x, r.x), y: add(p.y, r.y) }

psub : Pt, Pt -> Pt
psub = |p, r| { x: sub(p.x, r.x), y: sub(p.y, r.y) }

cross : Pt, Pt -> Q
cross = |u, v| sub(mul(u.x, v.y), mul(u.y, v.x))

## z / sqrt(2) = b + (a/2)*sqrt(2); only used where a is even.
div_root : Q -> Q
div_root = |z| { a: z.b, b: z.a / 2 }

## A quarter turn's half: 45 degrees counterclockwise about the origin.
rot45 : Pt -> Pt
rot45 = |p| { x: div_root(sub(p.x, p.y)), y: div_root(add(p.x, p.y)) }

mirror : Pt -> Pt
mirror = |p| { x: neg(p.x), y: p.y }

## The integer direction of an edge, one of eight.
dir_of : Pt -> Pt
dir_of = |w| pt(sign(w.x), sign(w.y))

# --- pieces -------------------------------------------------------------------------

## Corners of each piece's shape in its home position, counterclockwise.
shape : U64 -> List(Pt)
shape = |i| {
    if i <= 1 {
        [pt(0, 0), pt(16, 0), pt(0, 16)]
    } else if i == 2 {
        [pt(0, 0), { x: root(8), y: num(0) }, { x: num(0), y: root(8) }]
    } else if i <= 4 {
        [pt(0, 0), pt(8, 0), pt(0, 8)]
    } else if i == 5 {
        [pt(0, 0), pt(8, 0), pt(8, 8), pt(0, 8)]
    } else {
        [pt(0, 0), pt(8, 0), pt(16, 8), pt(8, 8)]
    }
}

## One unit in each of the eight directions, counterclockwise from east.
step_of : U64 -> Pt
step_of = |d| {
    pairs = [
        { x: num(8), y: num(0) },
        { x: root(4), y: root(4) },
        { x: num(0), y: num(8) },
        { x: root(-4), y: root(4) },
        { x: num(-8), y: num(0) },
        { x: root(-4), y: root(-4) },
        { x: num(0), y: num(-8) },
        { x: root(4), y: root(-4) },
    ]
    List.get(pairs, d) ?? pt(0, 0)
}

turned : List(Pt), U64 -> List(Pt)
turned = |pts, k| if k == 0 { pts } else { turned(List.map(pts, rot45), k - 1) }

reversed : List(Pt) -> List(Pt)
reversed = |pts| List.fold(pts, [], |acc, p| List.prepend(acc, p))

corners : U64, Pose -> List(Pt)
corners = |i, placed| {
    base = shape(i)
    flipped = if placed.flip == 1 { reversed(List.map(base, mirror)) } else { base }
    List.map(turned(flipped, placed.rot), |p| padd(p, placed.at))
}

shapes_of : List(Pose) -> List(List(Pt))
shapes_of = |poses| List.map_with_index(poses, |placed, i| corners(i, placed))

corner_at : List(Pt), U64 -> Pt
corner_at = |poly, i| List.get(poly, i % List.len(poly)) ?? pt(0, 0)

## Twice the signed area of a polygon.
area2 : List(Pt) -> Q
area2 = |poly| List.fold(seq(List.len(poly)), num(0), |s, i| add(s, cross(corner_at(poly, i), corner_at(poly, i + 1))))

seq : U64 -> List(U64)
seq = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

# --- exact convex clipping ----------------------------------------------------------

with_lines : List(Pt) -> List(Corner)
with_lines = |poly| {
    n = List.len(poly)
    List.map_with_index(poly, |v, i| {
        prev = corner_at(poly, i + n - 1)
        { v: v, p: prev, d: dir_of(psub(v, prev)) }
    })
}

## Where the line through lp along ld meets the line through cq along cd.
## The divisor is 1 or 2 in size, and the numerator is always even when it
## is 2, so the result stays exact.
meet : Pt, Pt, Pt, Pt -> Pt
meet = |lp, ld, cq, cd| {
    den = cross(ld, cd).a
    top = cross(psub(cq, lp), cd)
    t = if den == 1 { top } else if den == -1 { neg(top) } else if den == 2 { half(top) } else { neg(half(top)) }
    padd(lp, { x: mul(t, ld.x), y: mul(t, ld.y) })
}

inside_line : Pt, Pt, Pt -> Bool
inside_line = |cq, cd, v| sign(cross(cd, psub(v, cq))) >= 0

clip_by : List(Corner), Pt, Pt -> List(Corner)
clip_by = |subject, cq, cd| {
    n = List.len(subject)
    List.fold(seq(n), [], |out, i| {
        cur = List.get(subject, i) ?? { v: pt(0, 0), p: pt(0, 0), d: pt(0, 0) }
        nxt = List.get(subject, (i + 1) % n) ?? cur
        ci = inside_line(cq, cd, cur.v)
        ni = inside_line(cq, cd, nxt.v)
        if ci and ni {
            List.append(out, nxt)
        } else if ci {
            List.append(out, { v: meet(nxt.p, nxt.d, cq, cd), p: nxt.p, d: nxt.d })
        } else if ni {
            List.append(List.append(out, { v: meet(nxt.p, nxt.d, cq, cd), p: cq, d: cd }), nxt)
        } else {
            out
        }
    })
}

## Twice the area shared by two convex polygons.
overlap2 : List(Pt), List(Pt) -> Q
overlap2 = |a, b| {
    clipped = List.fold(seq(List.len(b)), with_lines(a), |s, i| {
        if List.len(s) == 0 {
            s
        } else {
            cq = corner_at(b, i)
            clip_by(s, cq, dir_of(psub(corner_at(b, i + 1), cq)))
        }
    })
    if List.len(clipped) < 3 { num(0) } else { area2(List.map(clipped, |c| c.v)) }
}

dot : Pt, Pt -> Q
dot = |d, v| add(mul(d.x, v.x), mul(d.y, v.y))

## Whether two polygons share a stretch of edge, not just a corner.
touches : List(Pt), List(Pt) -> Bool
touches = |a, b| List.any(seq(List.len(a)), |i| {
    a1 = corner_at(a, i)
    b1 = corner_at(a, i + 1)
    d = dir_of(psub(b1, a1))
    List.any(seq(List.len(b)), |j| {
        a2 = corner_at(b, j)
        b2 = corner_at(b, j + 1)
        e = dir_of(psub(b2, a2))
        if e.x.a != 0 - d.x.a or e.y.a != 0 - d.y.a or !is_zero(cross(d, psub(a2, a1))) {
            Bool.False
        } else {
            s1 = dot(d, psub(b1, a1))
            sa = dot(d, psub(a2, a1))
            sb = dot(d, psub(b2, a1))
            lo = if sign(sb) > 0 { sb } else { num(0) }
            hi = if sign(sub(s1, sa)) < 0 { s1 } else { sa }
            sign(sub(hi, lo)) > 0
        }
    })
})

connected : List(List(Pt)) -> Bool
connected = |polys| {
    n = List.len(polys)
    reach = List.fold(seq(n), [0], |found, _pass| List.keep_if(seq(n), |i| List.contains(found, i) or List.any(found, |j| touches(poly_at(polys, i), poly_at(polys, j)))))
    List.len(reach) == n
}

poly_at : List(List(Pt)), U64 -> List(Pt)
poly_at = |polys, i| List.get(polys, i) ?? []

fits : List(Pt) -> Bool
fits = |poly| List.all(poly, |p| sign(p.x) >= 0 and sign(sub(num(board_w), p.x)) >= 0 and sign(p.y) >= 0 and sign(sub(num(board_h), p.y)) >= 0)

# --- puzzles ------------------------------------------------------------------------

pose : U64, U64, Pt -> Pose
pose = |rot, flip, spot| { rot: rot, flip: flip, at: spot }

## The classic square as a diamond, placed well away from the origin so that
## generation stays in positive numbers.
square : List(Pose)
square = [
    pose(4, 0, at(14, 14)),
    pose(2, 0, at(14, 14)),
    pose(3, 0, at(16, 14)),
    pose(6, 0, at(14, 13)),
    pose(0, 0, at(14, 14)),
    pose(0, 0, at(14, 13)),
    pose(2, 0, at(15, 14)),
]

## Where the pieces wait at the start, right of the outline.
tray : List(Pose)
tray = [
    pose(0, 0, at(11, 7)),
    pose(0, 0, at(14, 7)),
    pose(1, 0, at(18, 7)),
    pose(0, 0, at(11, 2)),
    pose(0, 0, at(13, 2)),
    pose(0, 0, at(15, 2)),
    pose(0, 0, at(17, 2)),
]

Bounds : { x0 : I64, y0 : I64, x1 : I64, y1 : I64 }

bounds : List(List(Pt)) -> Bounds
bounds = |polys| {
    floors = List.map(List.join(polys), |p| { fx: qfloor(p.x), fy: qfloor(p.y) })
    first = List.first(floors) ?? { fx: 0, fy: 0 }
    start = { x0: first.fx, y0: first.fy, x1: first.fx, y1: first.fy }
    List.fold(floors, start, |b, f| { x0: imin(f.fx, b.x0), y0: imin(f.fy, b.y0), x1: imax(f.fx, b.x1), y1: imax(f.fy, b.y1) })
}

imin : I64, I64 -> I64
imin = |a, b| if a < b { a } else { b }

imax : I64, I64 -> I64
imax = |a, b| if a > b { a } else { b }

roll : U64, U64 -> { value : U64, rng : U64 }
roll = |rng, n| {
    next = Rng.step(rng)
    { value: next % n, rng: next }
}

## One try at moving piece i to a random spot touching the rest; the poses
## stay as they are when the spot overlaps, spreads the figure wider than six
## units, or leaves it in pieces.
relocate : List(Pose), U64, U64 -> { poses : List(Pose), rng : U64, done : Bool }
relocate = |poses, i, rng0| {
    b = bounds(shapes_of(poses))
    r1 = roll(rng0, 4)
    rot = if i == 2 { 2 * r1.value + 1 } else { 2 * r1.value }
    unflipped = { value: 0, rng: r1.rng }
    r2 = if i == 6 { roll(r1.rng, 2) } else { unflipped }
    ux = floor_div(b.x0, unit)
    uy = floor_div(b.y0, unit)
    span_x = (floor_div(b.x1, unit) - ux + 5).to_u64_wrap()
    span_y = (floor_div(b.y1, unit) - uy + 5).to_u64_wrap()
    r3 = roll(r2.rng, span_x)
    r4 = roll(r3.rng, span_y)
    x = ux - 2 + r3.value.to_i64_wrap()
    y = uy - 2 + r4.value.to_i64_wrap()
    next = RocList.replace_at(poses, i, pose(rot, r2.value, at(x, y)))
    polys = shapes_of(next)
    nb = bounds(polys)
    moved = poly_at(polys, i)
    clear = List.all(seq(7), |k| k == i or is_zero(overlap2(moved, poly_at(polys, k))))
    ok = nb.x1 - nb.x0 <= 6 * unit and nb.y1 - nb.y0 <= 6 * unit and clear and connected(polys)
    accepted = { poses: next, rng: r4.rng, done: Bool.True }
    refused = { poses: poses, rng: r4.rng, done: Bool.False }
    if ok { accepted } else { refused }
}

## The seeded silhouette: the square with pieces moved one at a time to new
## spots touching the rest, then turned and flipped as a whole and moved
## near the board's corner. Higher levels relocate more pieces (7 + level
## rounds), so escalation is a genuinely more scrambled outline, not just a
## new number. Level 1 keeps the legacy 8 rounds, so level-1 silhouettes,
## hashes and snapshots are unchanged.
silhouette : U64, U64 -> List(Pose)
silhouette = |puzzle, level| {
    begin = { poses: square, rng: U64.bitwise_xor(puzzle, 7046029254386353131) }
    moved = List.fold(seq(7 + level), begin, |g, _round| {
        pick = roll(g.rng, 7)
        fresh = { poses: g.poses, rng: pick.rng, done: Bool.False }
        tried = List.fold(seq(24), fresh, |acc, _try| if acc.done { acc } else { relocate(acc.poses, pick.value, acc.rng) })
        { poses: tried.poses, rng: tried.rng }
    })
    g_roll = roll(moved.rng, 8)
    f_roll = roll(g_roll.rng, 2)
    g = g_roll.value
    gf = f_roll.value
    whole = List.map(moved.poses, |p| {
        start = if gf == 1 { mirror(p.at) } else { p.at }
        rot = if gf == 1 { (g + 8 - p.rot) % 8 } else { (g + p.rot) % 8 }
        flip = if p.flip == gf { 0 } else { 1 }
        { rot: rot, flip: flip, at: List.first(turned([start], g)) ?? start }
    })
    b = bounds(shapes_of(whole))
    offset = pt(unit - unit * floor_div(b.x0, unit), unit - unit * floor_div(b.y0, unit))
    List.map(whole, |p| { ..p, at: padd(p.at, offset) })
}

init : U64 -> Model
init = |seed| fresh_puzzle(seed, seed, 1, 0, [], "Fit all seven pieces into the outline.")

## A fresh tray for one puzzle. Level, debt and history are carried in by
## the caller: dealing, resetting or retrying never launders them away.
fresh_puzzle : U64, U64, U64, U64, List(Str), Str -> Model
fresh_puzzle = |seed, puzzle, level, debt, history, message| { difficulty: "normal",
    seed: seed,
    puzzle: puzzle,
    target: silhouette(puzzle, level),
    poses: tray,
    moves: 0,
    hints: 0,
    solved: Bool.False,
    failed: Bool.False,
    level: level,
    debt: debt,
    focus: 0,
    past: [],
    notice: "",
    message: message,
    history: history,
}

pose_at : List(Pose), U64 -> Pose
pose_at = |poses, i| List.get(poses, i) ?? pose(0, 0, pt(0, 0))

## How many pieces lie wholly inside the outline, and how many pairs of
## pieces overlap.
progress : Model -> { inside : U64, overlaps : U64 }
progress = |model| {
    mine = shapes_of(model.poses)
    goal = shapes_of(model.target)
    inside = List.count_if(mine, |p| is_zero(sub(List.fold(goal, num(0), |s, g| add(s, overlap2(p, g))), area2(p))))
    overlaps = List.fold(seq(7), 0, |count, i| count + List.count_if(seq(7), |j| j > i and !is_zero(overlap2(poly_at(mine, i), poly_at(mine, j)))))
    { inside: inside, overlaps: overlaps }
}

# --- commands -----------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| apply(model, parse_command(raw))

## Every accepted piece placement lands here: it costs one move, pushes an
## undo frame, and then either solves, loses on the budget, or plays on.
## Solving pays down a little debt; losing adds to it. Neither outcome is a
## dead end: the Buttons row offers [new] and [reset] from both.
settle : Model, List(Pose), Str -> Model
settle = |model, poses, message| {
    moved = { ..model, poses: poses, moves: model.moves + 1, message: message, notice: "", past: List.append(model.past, { poses: model.poses, moves: model.moves }) }
    p = progress(moved)
    if p.inside == 7 and p.overlaps == 0 {
        relieved = if moved.debt > 40 { moved.debt - 40 } else { 0 }
        done = { ..moved, solved: Bool.True, debt: relieved }
        tail = if model.hints == 0 { "" } else if model.hints == 1 { " with 1 hint" } else { " with ${model.hints.to_str()} hints" }
        { ..done, message: "Solved in ${moved.moves.to_str()} moves${tail}. Grade ${grade(done)}." }
    } else if moved.moves >= budget(model) {
        lost = { ..moved, failed: Bool.True, debt: add_debt(moved.debt, 50) }
        { ..lost, message: "Out of moves (${budget(model).to_str()}) - puzzle lost. Grade F, debt now ${lost.debt.to_str()}. [reset] retries this puzzle, [new] drops a level." }
    } else {
        moved
    }
}

over : Model -> Bool
over = |model| model.solved or model.failed

started : Model -> Bool
started = |model| model.moves > 0 or model.hints > 0 or !List.is_empty(model.past)

apply : Model, Command -> Model
apply = |model, command| match command {
    Invalid => refuse(model, "ERROR: unknown command - nothing changed. Send a Buttons command exactly as shown, e.g. [${name_at(names, model.focus)} e] or [hint].")
    Reset => reset_puzzle(model)
    Undo => undo_move(model)
    NewPuzzle => next_puzzle(model)
    Focus(i) => focus_piece(model, i)
    _ => if over(model) {
        refuse(model, "ERROR: this puzzle is over - nothing changed. Use [new] or [reset].")
    } else {
        play(model, command)
    }
}

## Reset restarts the same puzzle at the same level (it used to flee back
## to the seed puzzle, a memorised layout). Progress, hints and a solve all
## cost debt, so retrying for a clean grade is never free; retrying after a
## loss is cheap. Level, debt and history survive, and "reset" itself is
## recorded so a snapshot replay reproduces the debt exactly.
reset_puzzle : Model -> Model
reset_puzzle = |model| {
    if !over(model) and !started(model) {
        refuse(model, "ERROR: already at the start of this puzzle - nothing changed.")
    } else {
        charge = if model.solved { 60 } else if model.failed { 10 } else { 20 + 10 * model.hints }
        debt = add_debt(model.debt, charge)
        fresh_puzzle(model.seed, model.puzzle, model.level, debt, List.append(model.history, "reset"), "Reset: same puzzle, same level, debt +${charge.to_str()} (now ${debt.to_str()}). Fit all seven pieces into the outline.")
    }
}

## Undo restores poses and the move count only. Hints stay spent, debt
## grows by 15, and "undo" is recorded, so hint-undo-hint cannot launder
## the oracle and a snapshot replay lands on the same debt.
undo_move : Model -> Model
undo_move = |model| {
    if over(model) {
        refuse(model, "ERROR: this puzzle is over - undo cannot reopen it. Use [new] or [reset].")
    } else if List.is_empty(model.past) {
        refuse(model, "ERROR: nothing to undo - nothing changed.")
    } else {
        match List.get(model.past, List.len(model.past) - 1) {
            Ok(frame) => {
                debt = add_debt(model.debt, 15)
                { ..model, poses: frame.poses, moves: frame.moves, past: List.drop_last(model.past, 1), debt: debt, notice: "", message: "Undone. Debt +15 (now ${debt.to_str()}); hints and debt are not refunded.", history: List.append(model.history, "undo") }
            }
            Err(_) => refuse(model, "ERROR: nothing to undo - nothing changed.")
        }
    }
}

## [new] is the progression step, not a free reroll: after a solve it
## raises the level, after a loss it eases one, and skipping a live puzzle
## keeps the level and charges debt, so fishing for an easy or memorised
## silhouette costs score and grade every time.
next_puzzle : Model -> Model
next_puzzle = |model| {
    level = if model.solved {
        if model.level >= max_level { max_level } else { model.level + 1 }
    } else if model.failed {
        if model.level <= 1 { 1 } else { model.level - 1 }
    } else {
        model.level
    }
    charge = if over(model) { 0 } else { 60 }
    debt = add_debt(model.debt, charge)
    message = if model.solved {
        "Level ${level.to_str()}: more scrambled silhouette, ${budget_for(level).to_str()} moves. Fit all seven pieces into the outline."
    } else if model.failed {
        "Level ${level.to_str()}: eased silhouette, ${budget_for(level).to_str()} moves. Fit all seven pieces into the outline."
    } else {
        "Skipped: debt +60 (now ${debt.to_str()}), level unchanged. Fit all seven pieces into the outline."
    }
    fresh_puzzle(model.seed, Rng.step(model.puzzle), level, debt, List.append(model.history, "new"), message)
}

focus_piece : Model, U64 -> Model
focus_piece = |model, i| {
    if over(model) {
        refuse(model, "ERROR: this puzzle is over - nothing changed. Use [new] or [reset].")
    } else if i == model.focus {
        refuse(model, "ERROR: ${name_at(names, i)} is already focused - nothing changed.")
    } else {
        { ..record(model, Focus(i)), focus: i, message: "Focused ${name_at(names, i)} - its moves are in the second Buttons row." }
    }
}

play : Model, Command -> Model
play = |model, command| match command {
    Hint => {
        if model.hints >= max_hints {
            refuse(model, "ERROR: hints exhausted (${max_hints.to_str()}/${max_hints.to_str()}) - nothing changed. Finish by hand, or [reset]/[new] at a debt cost.")
        } else {
            wrong = List.keep_if(seq(7), |k| pose_at(model.poses, k) != pose_at(model.target, k))
            match List.first(wrong) {
                Ok(i) => {
                    charge = hint_charge(model.hints)
                    hinted = { ..record(model, Hint), hints: model.hints + 1, debt: add_debt(model.debt, charge), focus: i }
                    settle(hinted, RocList.replace_at(model.poses, i, pose_at(model.target, i)), "Hint: ${name_at(names, i)} is in place. Debt +${charge.to_str()} (now ${hinted.debt.to_str()}).")
                }
                Err(_) => refuse(model, "ERROR: every piece already matches the outline - nothing changed.")
            }
        }
    }
    Move(i, d, n) => {
        old = pose_at(model.poses, i)
        moved = List.fold(seq(n), old.at, |p, _k| padd(p, step_of(d)))
        shift(model, command, i, { ..old, at: moved }, "moved")
    }
    Turn(i, by) => {
        old = pose_at(model.poses, i)
        shift(model, command, i, { ..old, rot: (old.rot + by) % 8 }, "turned")
    }
    Flip(i) => {
        old = pose_at(model.poses, i)
        shift(model, command, i, { ..old, flip: 1 - old.flip }, "flipped")
    }
    _ => refuse(model, "ERROR: unknown command - nothing changed.")
}

## A placement that would leave the board is refused loudly with zero
## state change; it costs no move, no debt and no history entry.
shift : Model, Command, U64, Pose, Str -> Model
shift = |model, command, i, next, verb| {
    if fits(corners(i, next)) {
        settle({ ..record(model, command), focus: i }, RocList.replace_at(model.poses, i, next), "${name_at(names, i)} ${verb}.")
    } else {
        refuse(model, "ERROR: ${canonical(command)} would leave the board - nothing changed, no move spent.")
    }
}

name_at : List(Str), U64 -> Str
name_at = |list, i| List.get(list, i) ?? ""

canonical : Command -> Str
canonical = |command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    Hint => "hint"
    Undo => "undo"
    Focus(i) => name_at(names, i)
    Move(i, d, n) => if n > 1 { "${name_at(names, i)} ${name_at(dir_names, d)} ${n.to_str()}" } else { "${name_at(names, i)} ${name_at(dir_names, d)}" }
    Turn(i, by) => if by == 7 { "${name_at(names, i)} turn cw" } else { "${name_at(names, i)} turn" }
    Flip(i) => "${name_at(names, i)} flip"
    Invalid => ""
}

index_of : List(Str), Str -> U64
index_of = |list, word| List.fold(seq(List.len(list)), 99, |found, i| if found == 99 and lower_ascii(name_at(list, i)) == word { i } else { found })

direction : Str -> U64
direction = |w| if w == "right" { 0 } else if w == "up" { 2 } else if w == "left" { 4 } else if w == "down" { 6 } else { index_of(dir_names, w) }

## A count from 1 to 12 written with one or two digits, or 0.
count_word : Str -> U64
count_word = |w| {
    bytes = Str.to_utf8(w)
    digits_ok = List.len(bytes) >= 1 and List.len(bytes) <= 2 and List.all(bytes, |b| b >= 48 and b <= 57)
    value = if digits_ok { List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()) } else { 0 }
    if value >= 1 and value <= 12 { value } else { 0 }
}

parse_command : Str -> Command
parse_command = |raw| {
    if List.len(Str.to_utf8(raw)) > 200 {
        Invalid
    } else {
        words = List.keep_if(Str.split_on(normalize_ascii(raw), " "), |w| w != "")
        n = List.len(words)
        head = name_at(words, 0)
        verb = name_at(words, 1)
        extra = name_at(words, 2)
        piece = index_of(names, head)
        d = direction(verb)
        if n == 1 and head == "hint" {
            Hint
        } else if n == 1 and head == "undo" {
            Undo
        } else if n == 1 and (head == "new" or head == "next") {
            NewPuzzle
        } else if n == 1 and head == "reset" {
            Reset
        } else if n == 1 and piece != 99 {
            Focus(piece)
        } else if piece == 99 or n < 2 or n > 3 {
            Invalid
        } else if verb == "flip" and n == 2 {
            Flip(piece)
        } else if verb == "turn" and (n == 2 or extra == "ccw") {
            Turn(piece, 1)
        } else if verb == "turn" and extra == "cw" {
            Turn(piece, 7)
        } else if d != 99 {
            times = if n == 3 { count_word(extra) } else { 1 }
            if times == 0 { Invalid } else { Move(piece, d, times) }
        } else {
            Invalid
        }
    }
}

# --- views and records --------------------------------------------------------------

in_poly : List(Pt), Pt -> Bool
in_poly = |poly, p| List.all(seq(List.len(poly)), |i| {
    a = corner_at(poly, i)
    sign(cross(psub(corner_at(poly, i + 1), a), psub(p, a))) >= 0
})

## One character per quarter unit across and half a unit down, sampled at
## points that never lie on an edge.
board_lines : Model -> List(Str)
board_lines = |model| {
    ## Pieces precede the outline, with lower piece indexes on top.
    ## All samples have integer coordinates, so flooring the extrema
    ## cannot discard a hit. Keep the exact polygon test at the edges.
    mine = List.map_with_index(shapes_of(model.poses), |poly, i| { poly, box: bounds([poly]), glyph: name_at(glyphs, i) })
    goal = List.map(shapes_of(model.target), |poly| { poly, box: bounds([poly]), glyph: "." })
    layers = List.concat(mine, goal)
    rows = (board_h / 4).to_u64_wrap()
    cols = seq((board_w / 2).to_u64_wrap())
    List.map(seq(rows), |k| {
        y = 4 * (rows - 1 - k).to_i64_wrap() + 2
        row = List.keep_if(layers, |layer| layer.box.y0 <= y and y <= layer.box.y1)
        cells = List.map(cols, |c| {
            x = 2 * c.to_i64_wrap() + 1
            hit = List.find_first(row, |layer| layer.box.x0 <= x and x <= layer.box.x1 and in_poly(layer.poly, pt(x, y)))
            match hit {
                Ok(layer) => layer.glyph
                Err(_) => " "
            }
        })
        trim_end(Str.join_with(cells, ""))
    })
}

trim_end : Str -> Str
trim_end = |text| {
    bytes = Str.to_utf8(text)
    keep = List.fold(seq(List.len(bytes)), 0, |last, i| if (List.get(bytes, i) ?? 32) != 32 { i + 1 } else { last })
    bytes_to_str(List.take_first(bytes, keep), "")
}

## Arcade score: 100 per piece inside, a solve bonus and a small level
## bonus, minus overlaps, hints and the whole accumulated debt. Debt is in
## the score at all times, so resetting or skipping can never present a
## clean score again until solves have paid it down.
score : Model -> U64
score = |model| {
    p = progress(model)
    level_bonus = if model.level > 1 { (model.level - 1) * 50 } else { 0 }
    base = p.inside * 100 + (if model.solved { 500 } else { 0 }) + level_bonus
    penalty = p.overlaps * 25 + model.hints * 50 + model.debt
    if base > penalty { base - penalty } else { 0 }
}

moves_left : Model -> U64
moves_left = |model| if model.moves >= budget(model) { 0 } else { budget(model) - model.moves }

goal_line : Model -> Str
goal_line = |model| "GOAL: fit all 7 pieces inside the outline with no overlaps within ${budget(model).to_str()} moves. Solve, then [new] raises the level; run out and [new] eases it. Hints, undo, reset and skipping all add debt."

danger_line : Model -> Str
danger_line = |model| {
    p = progress(model)
    if model.failed {
        "DANGER: out of moves - [reset] retries this puzzle (debt +10), [new] drops a level. Debt ${model.debt.to_str()} carries either way."
    } else if model.solved {
        "DANGER: none - solved, grade ${grade(model)}. [new] raises the level; [reset] retrying for a better grade costs debt +60."
    } else if moves_left(model) <= 5 {
        "DANGER: ${moves_left(model).to_str()} moves left before this puzzle is lost (grade F, debt +50)."
    } else if p.overlaps > 0 {
        "DANGER: ${p.overlaps.to_str()} overlapping pair(s) - a solve needs zero overlaps, and each pair costs score."
    } else if model.hints >= max_hints {
        "DANGER: hints exhausted (${max_hints.to_str()}/${max_hints.to_str()}) - finish by hand, or pay debt to [reset]/[new]."
    } else {
        "DANGER: none yet - [hint] costs escalating debt (50/100/200, max ${max_hints.to_str()}), [undo] +15, skipping with [new] +60."
    }
}

buttons_row : List(Str) -> Str
buttons_row = |commands| "Buttons: ${Str.join_with(List.map(commands, |command| "[${command}]"), " ")}"

## The exact commands valid in this state, verbatim: the deck, the text box
## and the terminal all send these strings unchanged. While playing, row
## one focuses any other piece and lists only the controls that would do
## something (no dead [undo]/[reset]/[hint]); row two is every one-step
## move, turn and flip of the focused piece that stays on the board, so a
## whole puzzle is playable button-only. Solved and failed list only the
## two ways onward.
buttons : Model -> Str
buttons = |model| {
    if over(model) {
        buttons_row(["new", "reset"])
    } else {
        focus_name = name_at(names, model.focus)
        old = pose_at(model.poses, model.focus)
        focus_cmds = List.keep_if(names, |name| name != focus_name)
        hint_cmds = if model.hints < max_hints { ["hint"] } else { [] }
        undo_cmds = if List.is_empty(model.past) { [] } else { ["undo"] }
        reset_cmds = if started(model) { ["reset"] } else { [] }
        controls = List.concat(List.concat(List.concat(focus_cmds, hint_cmds), undo_cmds), List.concat(["new"], reset_cmds))
        step_cmds = List.map(List.keep_if(seq(8), |d| fits(corners(model.focus, { ..old, at: padd(old.at, step_of(d)) }))), |d| "${focus_name} ${name_at(dir_names, d)}")
        turn_cmds = if fits(corners(model.focus, { ..old, rot: (old.rot + 1) % 8 })) { ["${focus_name} turn"] } else { [] }
        cw_cmds = if fits(corners(model.focus, { ..old, rot: (old.rot + 7) % 8 })) { ["${focus_name} turn cw"] } else { [] }
        flip_cmds = if fits(corners(model.focus, { ..old, flip: 1 - old.flip })) { ["${focus_name} flip"] } else { [] }
        piece_cmds = List.concat(List.concat(step_cmds, turn_cmds), List.concat(cw_cmds, flip_cmds))
        "${buttons_row(controls)}\n${buttons_row(piece_cmds)}"
    }
}

## The view never shows the seed or puzzle number: either one regenerates
## the silhouette offline and leaks the solution. Level and debt are the
## public progression state.
view : Model -> Str
view = |model| {
    p = progress(model)
    state = if model.solved { "solved" } else if model.failed { "failed" } else { "playing" }
    lines = List.concat(
        ["TANGRAM  Level ${model.level.to_str()}  ${state}", goal_line(model)],
        board_lines(model),
    )
    notice_lines = if model.notice == "" { [] } else { [model.notice] }
    Str.join_with(List.concat(List.concat(lines, [
        "Score ${score(model).to_str()} · Grade ${grade(model)} · Inside the outline ${p.inside.to_str()}/7 · Overlaps ${p.overlaps.to_str()} · Moves ${model.moves.to_str()}/${budget(model).to_str()} · Hints ${model.hints.to_str()}/${max_hints.to_str()} · Debt ${model.debt.to_str()} · Focus ${name_at(names, model.focus)}",
        model.message,
    ]), List.concat(notice_lines, [
        danger_line(model),
        buttons(model),
        help_line,
    ])), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

pose_words : List(Pose) -> List(U64)
pose_words = |poses| List.fold(poses, [], |acc, p| List.concat(acc, [p.rot, p.flip, p.at.x.a.to_u64_wrap(), p.at.x.b.to_u64_wrap(), p.at.y.a.to_u64_wrap(), p.at.y.b.to_u64_wrap()]))

## A deterministic digest of the puzzle and every piece. The formula is
## deliberately the legacy one: level, debt, failed and focus are all
## derived by replaying the snapshot history, so they need no hash words of
## their own, and a legacy snapshot (pure moves, at most three hints, a
## skip) still encodes byte-identically and restores to the same board.
hash : Model -> U64
hash = |model| {
    solved_flag = if model.solved { 1 } else { 0 }
    words = List.concat(List.concat(List.append(pose_words(model.poses), 999), pose_words(model.target)), [model.moves, model.hints, solved_flag])
    List.fold(words, Rng.step(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| Rng.step(U64.bitwise_xor(h, w)))
}

q_text : Q -> Str
q_text = |x| {
    sign_text = if x.b > 0 { "+" } else { "" }
    if x.b == 0 {
        x.a.to_str()
    } else if x.a == 0 {
        "${x.b.to_str()}r2"
    } else {
        "${x.a.to_str()}${sign_text}${x.b.to_str()}r2"
    }
}

pose_text : U64, Pose -> Str
pose_text = |i, p| "${name_at(names, i)} turn ${p.rot.to_str()} flip ${p.flip.to_str()} at ${q_text(p.at.x)},${q_text(p.at.y)}"

## Public records: every piece's own position, how many fit, the board, a
## hash and the progression state. No seed and no puzzle number: either
## regenerates the silhouette and leaks the solution, so they stay inside
## the private snapshot only. Target poses are never recorded.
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
    p = progress(model)
    outcome = if model.solved { "finished" } else if model.failed { "failed" } else { "in_progress" }
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("tangram") },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "budget", value: RocJson.Number(budget(model).to_str()) },
        { key: "moves_left", value: RocJson.Number(moves_left(model).to_str()) },
        { key: "focus", value: RocJson.String(name_at(names, model.focus)) },
        { key: "failed", value: RocJson.Bool(model.failed) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "pieces", value: RocJson.from_strings(List.map_with_index(model.poses, |x, i| pose_text(i, x))) },
        { key: "inside", value: RocJson.Number(p.inside.to_str()) },
        { key: "overlaps", value: RocJson.Number(p.overlaps.to_str()) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "solved", value: RocJson.Bool(model.solved) },
        { key: "message", value: RocJson.String(model.message) },
        { key: "view_board", value: RocJson.String(Str.join_with(board_lines(model), "\n")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "history_length", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("tangram") },
            { key: "result_kind", value: RocJson.String("puzzle") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome) },
            { key: "summary", value: RocJson.String("level ${model.level.to_str()}: ${p.inside.to_str()} of 7 pieces inside in ${model.moves.to_str()}/${budget(model).to_str()} moves, grade ${grade(model)}, debt ${model.debt.to_str()}") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command (now
## including focus, undo and reset, so debt and level replay exactly), plus
## the hash, which must agree with a replay of the commands. The encode is
## unchanged, so a state reached by legacy commands alone snapshots
## byte-identically to before.
snapshot_body : Model -> Str
snapshot_body = |model| HistorySave.write(model.seed, model.history, hash(model))

## Restore is bounded before and after the replay: oversized text is
## refused outright, and a replayed state outside the game's own invariants
## (level, hints, moves against budget, debt, focus, piece counts, history
## length) is refused back to that seed's start with a loud notice instead
## of being trusted. HistorySave itself refuses a hash mismatch the same
## way, so a forged history cannot smuggle in debt-free progress.
restore_body : Str -> Model
restore_body = |text| {
    if List.len(Str.to_utf8(text)) > 262144 {
        refuse(init(0), "ERROR: snapshot too large - refused, fresh puzzle dealt.")
    } else {
        restored = HistorySave.restore(text, init, |m, line| update(m, 0, line), |m| m.history, hash)
        sane = restored.level >= 1 and restored.level <= max_level and restored.hints <= max_hints and restored.moves <= budget(restored) and restored.debt <= max_debt and restored.focus < 7 and List.len(restored.poses) == 7 and List.len(restored.target) == 7 and List.len(restored.history) <= 10000 and !(restored.solved and restored.failed)
        if sane {
            restored
        } else {
            refuse(init(restored.seed), "ERROR: snapshot out of bounds - refused, fresh puzzle dealt.")
        }
    }
}

## The notice line rides along in the snapshot, so a world host that restores
## the snapshot publishes the same records (#32066). Older snapshots without
## it restore as before, and a refused one still restores the fresh game.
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
id_raw_snapshot = |model| HistorySave.with_note(snapshot_body(model), "notice", model.notice)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| HistorySave.keep_note(text, "notice", restore_body(text), |m| m.notice, |m, note| { ..m, notice: note }, snapshot)


# --- small helpers -------------------------------------------------------------------

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")
normalize_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else if b == 9 { 32 } else { b }), "")


# --- tests -------------------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, steps| List.fold(steps, init(seed), |m, entry| update(m, 0, entry))

line_at : Model, U64 -> Str
line_at = |model, i| List.get(Str.split_on(view(model), "\n"), i) ?? ""

hints_all : List(Str)
hints_all = List.repeat("hint", 7)

## Play a sequence checking every command was offered verbatim in the
## Buttons rows of the state it was sent from: button-only play, proven.
play_buttons : Model, List(Str) -> { model : Model, ok : Bool }
play_buttons = |start, steps| List.fold(steps, { model: start, ok: Bool.True }, |acc, command| { model: update(acc.model, 0, command), ok: acc.ok and Str.contains(view(acc.model), "[${command}]") })

## List.set reports an index out of range; every index here is in range.

# Legacy level-1 silhouettes and hashes are unchanged.
expect hash(init(0)) == 5890363579250891761

expect hash(init(7)) == 9956125218897978925

# No seed or puzzle number in the view: either would leak the silhouette.
expect line_at(init(0), 0) == "TANGRAM  Level 1  playing"

expect line_at(init(0), 8) == "                                            LLLLL       lllll        MMMMMM"

expect line_at(init(0), 21) == "     .............."

expect line_at(init(0), 24) == "Score 0 · Grade - · Inside the outline 0/7 · Overlaps 0 · Moves 0/36 · Hints 0/3 · Debt 0 · Focus L1"

expect pose_text(2, pose_at(init(0).poses, 2)) == "M turn 1 flip 0 at 144,56"

expect {
    m = run(0, ["L1 w 3", "l1 turn", "L1 TURN cw", "p flip", "m sw 2", "q down", "s1 e 12", "s1 e 13", "hint"])
    p = progress(m)
    hash(m) == 8591330974828399832 and p.inside == 1 and m.moves == 7 and m.hints == 1 and m.debt == 50 and m.history == ["L1 w 3", "L1 turn", "L1 turn cw", "P flip", "M sw 2", "Q s", "hint"] and pose_text(2, pose_at(m.poses, 2)) == "M turn 1 flip 0 at 144-8r2,56-8r2"
}

# Hint spam no longer solves: three capped, escalating hints land, the
# rest are loud refusals, and the debt is on the score from the start.
expect {
    m = run(0, hints_all)
    !m.solved and !m.failed and m.hints == 3 and m.moves == 3 and m.debt == 350 and m.history == ["hint", "hint", "hint"] and Str.contains(m.notice, "ERROR: hints exhausted") and score(m) == 0 and grade(m) == "-"
}

expect {
    m = run(0, ["S2 w 2"])
    hash(m) == 11497494827562104952 and progress(m).overlaps == 1 and Str.contains(view(m), "DANGER: 1 overlapping pair(s)")
}

# S2 exactly covers S1. The first containing piece still owns every sample.
expect {
    board = Str.join_with(board_lines(run(0, ["S2 w 2"])), "\n")
    Str.contains(board, "S") and !Str.contains(board, "s")
}

# Skipping is not a free reroll: same level, debt charged, legacy puzzle
# sequence and hash preserved.
expect {
    m = run(0, ["new"])
    m.puzzle == 8748534153485358512 and hash(m) == 14479080610925918183 and m.history == ["new"] and m.level == 1 and m.debt == 60
}

# Junk and off-board moves are loud and change nothing but the notice.
expect {
    m = init(0)
    bad = ["", "L3 e", "L1 e 0", "L1 e 13", "L1 up up", "L1 turn left", "L1 flip x", "fly", "hint now", "L1 e 3 4", "L1 e x", "P s 3", "L1 constructor", Str.repeat("x", 201)]
    List.all(bad, |entry| {
        x = update(m, 0, entry)
        x.poses == m.poses and x.moves == 0 and x.hints == 0 and x.debt == 0 and x.history == [] and hash(x) == hash(m) and Str.contains(x.notice, "ERROR")
    })
}

expect {
    m = run(0, ["L1 w 3", "hint", "new", "Q e"])
    back = restore(snapshot(m))
    back == m and hash(restore("{\"version\":1,\"seed\":0,\"history\":[\"L1 w 9\"],\"hash\":\"1\"}")) == hash(init(0))
}

# Reset restarts the same puzzle and the debt survives it; a pristine
# reset is a dead button and is refused instead.
expect {
    m = run(0, ["L1 w 3", "reset"])
    pristine = update(init(0), 0, "reset")
    m.poses == tray and m.puzzle == 0 and m.moves == 0 and m.debt == 20 and m.history == ["L1 w 3", "reset"] and hash(m) == hash(init(0)) and Str.contains(pristine.notice, "ERROR") and pristine.history == []
}

# Undo restores the board but refunds neither hint nor debt.
expect {
    m = run(0, ["L1 w 3", "hint"])
    back = update(m, 0, "undo")
    empty = update(init(0), 0, "undo")
    back.poses == run(0, ["L1 w 3"]).poses and back.moves == 1 and back.hints == 1 and back.debt == 65 and back.history == ["L1 w 3", "hint", "undo"] and Str.contains(empty.notice, "ERROR: nothing to undo") and empty.history == []
}

expect {
    exact = List.all(seq(7), |i| area2(corners(i, pose_at(tray, i))) == area2(corners(i, pose_at(square, i))))
    total = List.fold(seq(7), num(0), |s, i| add(s, area2(corners(i, pose_at(square, i)))))
    exact and total == num(1024) and connected(shapes_of(square))
}

# State-aware verbatim Buttons: no dead undo/reset at the start, the
# focused piece is not re-offered, its exact one-step commands are row two.
expect {
    v = view(init(0))
    Str.contains(v, "GOAL: fit all 7 pieces") and Str.contains(v, "DANGER: none yet") and Str.contains(v, "Buttons: [L2] [M] [S1] [S2] [Q] [P] [hint] [new]") and Str.contains(v, "Buttons: [L1 e] [L1 ne] [L1 n] [L1 nw] [L1 w] [L1 sw] [L1 s] [L1 se] [L1 turn] [L1 turn cw] [L1 flip]") and !Str.contains(v, "[Hint]") and !Str.contains(v, "seed=")
}

# Focus is a real command, recorded for snapshots; refocusing is refused,
# and tab-separated typing works like the Buttons text.
expect {
    m = update(init(0), 0, "L2")
    again = update(m, 0, "L2")
    tabbed = update(init(0), 0, "q\te")
    m.focus == 1 and m.history == ["L2"] and Str.contains(view(m), "[L2 e]") and !Str.contains(view(m), "[L2]") and Str.contains(again.notice, "ERROR") and again.history == ["L2"] and tabbed.moves == 1 and tabbed.focus == 5
}

# Win to completion, button-only: every piece starts two units east of its
# outline spot and is clicked west twice, focusing each in turn. Grade S,
# then [new] escalates to level 2 with a tighter budget.
expect {
    base = init(0)
    near = { ..base, poses: List.map(base.target, |p| { ..p, at: padd(p.at, pt(16, 0)) }) }
    steps = ["L1 w", "L1 w", "L2", "L2 w", "L2 w", "M", "M w", "M w", "S1", "S1 w", "S1 w", "S2", "S2 w", "S2 w", "Q", "Q w", "Q w", "P", "P w", "P w"]
    played = play_buttons(near, steps)
    won = played.model
    next = update(won, 0, "new")
    played.ok and won.solved and !won.failed and won.moves == 14 and won.hints == 0 and won.debt == 0 and grade(won) == "S" and score(won) == 1200 and Str.contains(view(won), "Buttons: [new] [reset]") and Str.contains(update(won, 0, "L1 e").notice, "ERROR: this puzzle is over") and Str.contains(update(won, 0, "undo").notice, "ERROR") and next.level == 2 and next.moves == 0 and next.debt == 0 and Str.contains(view(next), "Moves 0/34")
}

# Lose to completion, button-only: rocking L1 east/west burns the whole
# budget. Grade F, debt charged, terminal but not a dead end: [new] eases
# (floored at level 1 here) and [reset] retries the same puzzle.
expect {
    steps = List.fold(seq(18), [], |acc, _round| List.concat(acc, ["L1 e", "L1 w"]))
    played = play_buttons(init(0), steps)
    lost = played.model
    eased = update(lost, 0, "new")
    retried = update(lost, 0, "reset")
    played.ok and lost.failed and !lost.solved and lost.moves == 36 and lost.debt == 50 and grade(lost) == "F" and Str.contains(lost.message, "Out of moves") and Str.contains(view(lost), "Buttons: [new] [reset]") and Str.contains(view(lost), "DANGER: out of moves") and Str.contains(update(lost, 0, "L1 e").notice, "ERROR: this puzzle is over") and eased.level == 1 and eased.debt == 50 and !eased.failed and retried.puzzle == lost.puzzle and retried.debt == 60 and retried.moves == 0 and !retried.failed
}

# Escalation and easing away from the floor, and a live skip holding level.
expect {
    won = update({ ..init(0), level: 3, solved: Bool.True }, 0, "new")
    lost = update({ ..init(0), level: 3, failed: Bool.True }, 0, "new")
    skipped = update({ ..init(0), level: 3 }, 0, "new")
    won.level == 4 and Str.contains(view(won), "Moves 0/30") and lost.level == 2 and skipped.level == 3 and skipped.debt == 60
}

# The hint cap and its debt survive undo and reset: no oracle laundering.
expect {
    m = run(0, ["hint", "hint", "hint", "undo"])
    refused = update(m, 0, "hint")
    reset = update(m, 0, "reset")
    m.hints == 3 and m.moves == 2 and m.debt == 365 and Str.contains(refused.notice, "ERROR: hints exhausted") and refused.poses == m.poses and reset.hints == 0 and reset.debt == 415 and reset.poses == tray
}

# Debt, undo and reset all replay through a snapshot; oversized snapshots
# are refused loudly instead of trusted.
expect {
    m = run(0, ["hint", "undo", "reset"])
    huge = restore(Str.repeat("x", 300000))
    m.debt == 95 and restore(snapshot(m)) == m and Str.contains(huge.notice, "ERROR: snapshot too large") and huge.history == []
}

# Records carry progression, never the seed/puzzle oracle.
expect {
    r = records(init(0))
    Str.contains(r, "\"level\"") and Str.contains(r, "\"debt\"") and Str.contains(r, "\"grade\"") and !Str.contains(r, "\"seed\":") and !Str.contains(r, "\"puzzle\":")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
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
