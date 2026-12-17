import lib.RocJson

# Tangram: fit the seven tans (two large triangles, a medium triangle, two
# small triangles, a square and a parallelogram) into a seeded silhouette.
# Pieces move a unit at a time in eight directions, turn in 45-degree steps and
# flip. Geometry is exact: every coordinate is a + b*sqrt(2) with integer a and
# b, so coverage and overlap are decided with integer arithmetic only.

Command : [
    Reset,
    NewPuzzle,
    Hint,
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

Model : {
    seed : U64,
    puzzle : U64,
    target : List(Pose),
    poses : List(Pose),
    moves : U64,
    hints : U64,
    solved : Bool,
    message : Str,
    history : List(Str),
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
help_line = "L1 L2 M S1 S2 Q P, then e/ne/n/nw/w/sw/s/se [1-12], turn [cw], or flip; hint, new, reset"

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
pose = |rot, flip, where| { rot: rot, flip: flip, at: where }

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
    next = xorshift(rng)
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
    next = set_at(poses, i, pose(rot, r2.value, at(x, y)))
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
## near the board's corner.
silhouette : U64 -> List(Pose)
silhouette = |puzzle| {
    begin = { poses: square, rng: U64.bitwise_xor(puzzle, 7046029254386353131) }
    moved = List.fold(seq(8), begin, |g, _round| {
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
init = |seed| new_puzzle(seed, seed)

new_puzzle : U64, U64 -> Model
new_puzzle = |seed, puzzle| {
    seed: seed,
    puzzle: puzzle,
    target: silhouette(puzzle),
    poses: tray,
    moves: 0,
    hints: 0,
    solved: Bool.False,
    message: "Fit all seven pieces into the outline.",
    history: [],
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
update = |model, _player, raw| {
    command = parse_command(raw)
    next = apply(model, command)
    if next == model {
        model
    } else {
        match command {
            Reset => next
            _ => { ..next, history: List.append(model.history, canonical(command)) }
        }
    }
}

settle : Model, List(Pose), Str -> Model
settle = |model, poses, message| {
    moved = { ..model, poses: poses, moves: model.moves + 1, message: message }
    p = progress(moved)
    if p.inside == 7 and p.overlaps == 0 {
        tail = if model.hints == 0 { "" } else if model.hints == 1 { " with 1 hint" } else { " with ${model.hints.to_str()} hints" }
        { ..moved, solved: Bool.True, message: "Solved in ${moved.moves.to_str()} moves${tail}." }
    } else {
        moved
    }
}

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset => init(model.seed)
    NewPuzzle => new_puzzle(model.seed, xorshift(model.puzzle))
    Invalid => model
    _ => if model.solved { model } else { play(model, command) }
}

play : Model, Command -> Model
play = |model, command| match command {
    Hint => {
        wrong = List.keep_if(seq(7), |k| pose_at(model.poses, k) != pose_at(model.target, k))
        match List.first(wrong) {
            Ok(i) => {
                hinted = { ..model, hints: model.hints + 1 }
                settle(hinted, set_at(model.poses, i, pose_at(model.target, i)), "Hint: ${name_at(names, i)} is in place.")
            }
            Err(_) => model
        }
    }
    Move(i, d, n) => {
        old = pose_at(model.poses, i)
        moved = List.fold(seq(n), old.at, |p, _k| padd(p, step_of(d)))
        placed = { ..old, at: moved }
        shift(model, i, placed, "moved")
    }
    Turn(i, by) => {
        old = pose_at(model.poses, i)
        placed = { ..old, rot: (old.rot + by) % 8 }
        shift(model, i, placed, "turned")
    }
    Flip(i) => {
        old = pose_at(model.poses, i)
        placed = { ..old, flip: 1 - old.flip }
        shift(model, i, placed, "flipped")
    }
    _ => model
}

shift : Model, U64, Pose, Str -> Model
shift = |model, i, next, verb| if fits(corners(i, next)) { settle(model, set_at(model.poses, i, next), "${name_at(names, i)} ${verb}.") } else { model }

name_at : List(Str), U64 -> Str
name_at = |list, i| List.get(list, i) ?? ""

canonical : Command -> Str
canonical = |command| match command {
    Reset => "reset"
    NewPuzzle => "new"
    Hint => "hint"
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
        words = List.keep_if(Str.split_on(lower_ascii(raw), " "), |w| w != "")
        n = List.len(words)
        head = name_at(words, 0)
        verb = name_at(words, 1)
        extra = name_at(words, 2)
        piece = index_of(names, head)
        d = direction(verb)
        if n == 1 and head == "hint" {
            Hint
        } else if n == 1 and head == "new" {
            NewPuzzle
        } else if n == 1 and head == "reset" {
            Reset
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
    mine = shapes_of(model.poses)
    goal = shapes_of(model.target)
    rows = (board_h / 4).to_u64_wrap()
    cols = (board_w / 2).to_u64_wrap()
    List.map(seq(rows), |k| {
        r = rows - 1 - k
        cells = List.map(seq(cols), |c| {
            sample = pt(2 * c.to_i64_wrap() + 1, 4 * r.to_i64_wrap() + 2)
            hits = List.keep_if(seq(7), |i| in_poly(poly_at(mine, i), sample))
            match List.first(hits) {
                Ok(i) => name_at(glyphs, i)
                Err(_) => if List.any(goal, |g| in_poly(g, sample)) { "." } else { " " }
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

view : Model -> Str
view = |model| {
    p = progress(model)
    state = if model.solved { "solved" } else { "playing" }
    lines = List.concat(
        ["TANGRAM  seed=${model.seed.to_str()}  puzzle ${model.puzzle.to_str()}  ${state}"],
        board_lines(model),
    )
    Str.join_with(List.concat(lines, [
        "Inside the outline ${p.inside.to_str()}/7 · Overlaps ${p.overlaps.to_str()} · Moves ${model.moves.to_str()} · Hints ${model.hints.to_str()}",
        model.message,
        help_line,
    ]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

pose_words : List(Pose) -> List(U64)
pose_words = |poses| List.fold(poses, [], |acc, p| List.concat(acc, [p.rot, p.flip, p.at.x.a.to_u64_wrap(), p.at.x.b.to_u64_wrap(), p.at.y.a.to_u64_wrap(), p.at.y.b.to_u64_wrap()]))

## A deterministic digest of the puzzle and every piece.
hash : Model -> U64
hash = |model| {
    solved_flag = if model.solved { 1 } else { 0 }
    words = List.concat(List.concat(List.append(pose_words(model.poses), 999), pose_words(model.target)), [model.moves, model.hints, solved_flag])
    List.fold(words, xorshift(U64.bitwise_xor(model.puzzle, 6364136223846793005)), |h, w| xorshift(U64.bitwise_xor(h, w)))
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

json_strings : List(Str) -> RocJson
json_strings = |items| RocJson.Array(List.map(items, |item| RocJson.String(item)))

## Public records: every piece's position, how many fit, the board and a hash.
records : Model -> Str
records = |model| {
    p = progress(model)
    outcome = if model.solved { "finished" } else { "in_progress" }
    encode(RocJson.Object([
        { key: "app_id", value: RocJson.String("tangram") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "puzzle", value: RocJson.String(model.puzzle.to_str()) },
        { key: "pieces", value: json_strings(List.map_with_index(model.poses, |x, i| pose_text(i, x))) },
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
            { key: "summary", value: RocJson.String("${p.inside.to_str()} of 7 pieces inside in ${model.moves.to_str()} moves") },
        ]) },
    ]))
}

## Canonical complete state: the seed and every accepted command, plus the
## hash, which must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| encode(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: json_strings(model.history) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
]))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "hash"], |key| has_field(doc, key))
        numbers_valid = has_numeric_field(doc, "version") and has_numeric_field(doc, "seed")
        history = strings_field(doc, "history")
        replay = List.fold(history, { model: init(number_field(doc, "seed")), ok: Bool.True }, |acc, entry| {
            next = update(acc.model, 0, entry)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and number_field(doc, "version") == 1 and replay.ok and rebuilt.history == history and hash(rebuilt).to_str() == string_field(doc, "hash")
        if valid { rebuilt } else { init(0) }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------------

xorshift : U64 -> U64
xorshift = |state| {
    s = if state == 0 { 88172645463325252 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

encode = |json| match RocJson.encode(json) { Ok(text) => text Err(_) => "{}" }
field = |json, key| match RocJson.get(json, key) { Ok(value) => value Err(_) => RocJson.Null }
has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
string_value = |json| match RocJson.as_string(json) { Ok(value) => value Err(_) => "" }
string_field = |json, key| string_value(field(json, key))
bool_field = |json, key| match RocJson.as_bool(field(json, key)) { Ok(value) => value Err(_) => Bool.False }
has_numeric_field = |json, key| match RocJson.as_number(field(json, key)) {
    Ok(text) => match U64.from_str(text) { Ok(_) => Bool.True Err(_) => Bool.False }
    Err(_) => Bool.False
}
has_array_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }
number_field = |json, key| number_value(field(json, key))
strings_field = |json, key| match RocJson.as_array(field(json, key)) { Ok(values) => List.map(values, string_value) Err(_) => [] }



# --- tests -------------------------------------------------------------------------

run : U64, List(Str) -> Model
run = |seed, steps| List.fold(steps, init(seed), |m, entry| update(m, 0, entry))

line_at : Model, U64 -> Str
line_at = |model, i| List.get(Str.split_on(view(model), "\n"), i) ?? ""

hints_all : List(Str)
hints_all = List.repeat("hint", 7)


## List.set reports an index out of range; every index here is in range.
set_at : List(a), U64, a -> List(a)
set_at = |items, index, item| List.set(items, index, item) ?? items

expect hash(init(0)) == 5890363579250891761

expect hash(init(7)) == 9956125218897978925

expect line_at(init(0), 0) == "TANGRAM  seed=0  puzzle 0  playing"

expect line_at(init(0), 7) == "                                            LLLLL       lllll        MMMMMM"

expect line_at(init(0), 20) == "     .............."

expect line_at(init(0), 23) == "Inside the outline 0/7 · Overlaps 0 · Moves 0 · Hints 0"

expect pose_text(2, pose_at(init(0).poses, 2)) == "M turn 1 flip 0 at 144,56"

expect {
    m = run(0, ["L1 w 3", "l1 turn", "L1 TURN cw", "p flip", "m sw 2", "q down", "s1 e 12", "s1 e 13", "hint"])
    p = progress(m)
    hash(m) == 8591330974828399832 and p.inside == 1 and m.moves == 7 and m.hints == 1 and m.history == ["L1 w 3", "L1 turn", "L1 turn cw", "P flip", "M sw 2", "Q s", "hint"] and pose_text(2, pose_at(m.poses, 2)) == "M turn 1 flip 0 at 144-8r2,56-8r2"
}

expect {
    m = run(0, hints_all)
    hash(m) == 4257150089900890125 and m.solved and m.message == "Solved in 7 moves with 7 hints." and update(m, 0, "hint") == m and update(m, 0, "L1 e") == m
}

expect {
    m = run(0, ["S2 w 2"])
    hash(m) == 11497494827562104952 and progress(m).overlaps == 1
}

expect {
    m = run(0, ["new"])
    m.puzzle == 8748534153485358512 and hash(m) == 14479080610925918183 and m.history == ["new"]
}

expect {
    m = init(0)
    bad = ["", "L3 e", "L1", "L1 e 0", "L1 e 13", "L1 up up", "L1 turn left", "L1 flip x", "fly", "hint now", "L1 e 3 4", "L1 e x", "P s 3", "L1 constructor", Str.repeat("x", 201)]
    List.all(bad, |entry| update(m, 0, entry) == m)
}

expect {
    m = run(0, ["L1 w 3", "hint", "new", "Q e"])
    back = restore(snapshot(m))
    back == m and hash(restore("{\"version\":1,\"seed\":0,\"history\":[\"L1 w 9\"],\"hash\":\"1\"}")) == hash(init(0))
}

expect run(0, ["L1 w 3", "reset"]) == init(0)

expect {
    exact = List.all(seq(7), |i| area2(corners(i, pose_at(tray, i))) == area2(corners(i, pose_at(square, i))))
    total = List.fold(seq(7), num(0), |s, i| add(s, area2(corners(i, pose_at(square, i)))))
    exact and total == num(1024) and connected(shapes_of(square))
}
