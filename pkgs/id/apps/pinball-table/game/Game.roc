import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList

## Pinball Table: one table in fixed-point physics.
##
## The table is 2000 by 3200 units, kept in sixteenths of a unit so every
## position and velocity is an integer. It has two flippers, three bumpers,
## three rollover lanes at the top, a ramp on the right and a lock hole on
## the left; the plunger lane runs up the right side.
##
## A tick is four substeps. In each, the flippers move a fifth of their swing
## toward up (while held) or down, then every ball in play, in order:
##
## 1. gains 3 of downward speed and moves; speeds are capped at 608 per axis;
## 2. bounces off the walls, then the left and right flippers, then the
##    bumpers, keeping half its speed into the surface. A flipper rising this
##    substep under the ball adds 120 to 420 of speed, more toward its tip; a
##    bumper adds 200 and scores 100;
## 3. lights a rollover lane it is over (50); lighting all three scores 1000
##    and raises the multiplier, up to 5;
## 4. takes the ramp if it is moving up fast through the ramp mouth (500,
##    and it comes out at the top left);
## 5. drops into the lock hole, or drains below the flippers.
##
## Balls that locked or drained leave after the substep. The first lock holds
## its ball; the second sends both locked balls back out at once (multiball).
## When the last ball in play drains you lose a ball and the multiplier; when
## it locks, you get the next one free. Scores are times the multiplier.
## Three balls make a game.

Ball : { id : U64, x : I64, y : I64, vx : I64, vy : I64 }

Model : {
    seed : U64,
    tick : U64,
    balls : List(Ball),
    next_ball : U64,
    left : U64,
    right : U64,
    lanes : List(Bool),
    mult : U64,
    locks : U64,
    balls_left : U64,
    score : U64,
    phase : Str,
    log : List(U64),
    nudges : U64,
    extra : Bool,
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

## ---- the table (sixteenths of a unit) ------------------------------------------

table_w : I64
table_w = 32000

table_h : I64
table_h = 51200

ball_r : I64
ball_r = 640

bumper_r : I64
bumper_r = 1440

gravity : I64
gravity = 3

top_speed : I64
top_speed = 608

## Bounces keep half the speed into the surface (512 of 1024).
keep : I64
keep = 512

walls : List({ ax : I64, ay : I64, bx : I64, by : I64 })
walls = [
    { ax: 0, ay: 4800, bx: 0, by: 41600 },
    { ax: 0, ay: 4800, bx: 4800, by: 0 },
    { ax: 4800, ay: 0, bx: 27200, by: 0 },
    { ax: 27200, ay: 0, bx: 32000, by: 4800 },
    { ax: 32000, ay: 4800, bx: 32000, by: 51200 },
    { ax: 28800, ay: 11200, bx: 28800, by: 51200 },
    { ax: 0, ay: 41600, bx: 8960, by: 46080 },
    { ax: 28800, ay: 41600, bx: 23040, by: 46080 },
    { ax: 24000, ay: 20000, bx: 28000, by: 18400 },
]

left_tips : List({ x : I64, y : I64 })
left_tips = [{ x: 14034, y: 48960 }, { x: 14546, y: 47725 }, { x: 14720, y: 46400 }, { x: 14546, y: 45075 }, { x: 14034, y: 43840 }]

right_tips : List({ x : I64, y : I64 })
right_tips = [{ x: 17966, y: 48960 }, { x: 17454, y: 47725 }, { x: 17280, y: 46400 }, { x: 17454, y: 45075 }, { x: 17966, y: 43840 }]

bumpers : List({ x : I64, y : I64 })
bumpers = [{ x: 11200, y: 14400 }, { x: 17600, y: 14400 }, { x: 14400, y: 20000 }]

left_pivot : { x : I64, y : I64 }
left_pivot = { x: 9600, y: 46400 }

right_pivot : { x : I64, y : I64 }
right_pivot = { x: 22400, y: 46400 }

lane_xs : List(I64)
lane_xs = [8000, 14400, 20800]

lock_hole : { x : I64, y : I64, r : I64 }
lock_hole = { x: 4000, y: 24000, r: 1120 }

plunger : { x : I64, y : I64 }
plunger = { x: 30400, y: 48800 }

## Actions, as logged for replay: 0 none held, 1 left, 2 right, 3 both;
## 4 to 12 launch with power 1 to 9.
modulus : U64
modulus = 2147483648

lcg : U64 -> U64
lcg = |x| (x % modulus * 1103515245 + 12345) % modulus

roll : U64, U64 -> I64
roll = |seed, i| (lcg(U64.bitwise_xor(lcg(seed % modulus), i)) / 65536).to_i64_wrap()

init : U64 -> Model
init = |seed| { seed: seed, tick: 0, balls: [], next_ball: 0, left: 0, right: 0, lanes: [Bool.False, Bool.False, Bool.False], mult: 1, locks: 0, balls_left: 3, score: 0, phase: "serve", log: [], nudges: 0, extra: Bool.False }

## ---- arithmetic ------------------------------------------------------------------

## Division that rounds toward zero, for a positive divisor.
tdiv : I64, I64 -> I64
tdiv = |a, b| if a >= 0 { a / b } else { 0 - (0 - a) / b }

abs_i : I64 -> I64
abs_i = |v| if v < 0 { 0 - v } else { v }

cap : I64 -> I64
cap = |v| if v > top_speed { top_speed } else if v < 0 - top_speed { 0 - top_speed } else { v }

## Integer square root by Newton's method.
isqrt : I64 -> I64
isqrt = |n| {
    if n <= 0 {
        0
    } else {
        done = List.fold(RocList.range(0, 64), { x: n, y: (n + 1) / 2, stop: Bool.False }, |s, _k| {
            if s.stop or s.y >= s.x { { x: s.x, y: s.y, stop: Bool.True } } else { { x: s.y, y: (s.y + n / s.y) / 2, stop: Bool.False } }
        })
        done.x
    }
}

## The point of segment a-b closest to c, with the projection's numerator
## and the segment's squared length.
Near : { x : I64, y : I64, num : I64, len2 : I64 }

closest : I64, I64, I64, I64, I64, I64 -> Near
closest = |ax, ay, bx, by, cx, cy| {
    ex = bx - ax
    ey = by - ay
    len2 = ex * ex + ey * ey
    along = (cx - ax) * ex + (cy - ay) * ey
    if along <= 0 {
        { x: ax, y: ay, num: 0, len2: len2 }
    } else if along >= len2 {
        { x: bx, y: by, num: len2, len2: len2 }
    } else {
        { x: ax + tdiv(ex * along, len2), y: ay + tdiv(ey * along, len2), num: along, len2: len2 }
    }
}

## Pushes a ball out of a circle of `reach` around (px, py) and reflects it;
## Err when it does not touch. Ok holds the ball and the normal (x1024).
Touch : { ball : Ball, nx : I64, ny : I64 }

bounce : Ball, I64, I64, I64, I64 -> Try(Touch, [Apart])
bounce = |b, px, py, reach, kick| {
    dx = b.x - px
    dy = b.y - py
    d2 = dx * dx + dy * dy
    if d2 >= reach * reach {
        Err(Apart)
    } else {
        d = isqrt(d2)
        nx = if d == 0 { 0 } else { tdiv(dx * 1024, d) }
        ny = if d == 0 { -1024 } else { tdiv(dy * 1024, d) }
        vn = tdiv(b.vx * nx + b.vy * ny, 1024)
        j = if vn < 0 { tdiv(vn * (1024 + keep), 1024) } else { 0 }
        out = {
            id: b.id,
            x: px + tdiv(nx * reach, 1024),
            y: py + tdiv(ny * reach, 1024),
            vx: b.vx - tdiv(nx * j, 1024) + tdiv(nx * kick, 1024),
            vy: b.vy - tdiv(ny * j, 1024) + tdiv(ny * kick, 1024),
        }
        Ok({ ball: out, nx: nx, ny: ny })
    }
}

## ---- the substep -----------------------------------------------------------------

## A ball against one flipper: rising (and the ball above it) adds a kick.
flip : Ball, { x : I64, y : I64 }, { x : I64, y : I64 }, Bool -> Ball
flip = |b, pivot, tip, rising| {
    near = closest(pivot.x, pivot.y, tip.x, tip.y, b.x, b.y)
    match bounce(b, near.x, near.y, ball_r, 0) {
        Ok(t) => {
            if rising and t.ny < 0 {
                k = 120 + tdiv(300 * near.num, near.len2)
                tb = t.ball
                { ..tb, vx: tb.vx + tdiv(t.nx * k, 1024), vy: tb.vy + tdiv(t.ny * k, 1024) }
            } else {
                t.ball
            }
        }
        Err(_) => b
    }
}

Fate : [Stays, Locked, Drained]

## One ball's substep: its new state, points scored, lanes lit and fate.
Moved : { ball : Ball, score : U64, lanes : List(Bool), mult : U64, fate : Fate }

move_ball : Model, Ball, Bool, Bool -> Moved
move_ball = |m, b0, rise_l, rise_r| {
    vy0 = cap(b0.vy + gravity)
    vx0 = cap(b0.vx)
    b1 = { ..b0, vx: vx0, vy: vy0, x: b0.x + vx0, y: b0.y + vy0 }
    b2 = List.fold(walls, b1, |b, w| {
        near = closest(w.ax, w.ay, w.bx, w.by, b.x, b.y)
        match bounce(b, near.x, near.y, ball_r, 0) {
            Ok(t) => t.ball
            Err(_) => b
        }
    })
    b3 = flip(b2, left_pivot, List.get(left_tips, m.left) ?? left_pivot, rise_l)
    b4 = flip(b3, right_pivot, List.get(right_tips, m.right) ?? right_pivot, rise_r)
    bumped = List.fold(bumpers, { ball: b4, hits: 0 }, |acc, p| {
        match bounce(acc.ball, p.x, p.y, ball_r + bumper_r, 200) {
            Ok(t) => { ball: t.ball, hits: acc.hits + 1 }
            Err(_) => acc
        }
    })
    bb = bumped.ball
    b5 = { ..bb, vx: cap(bb.vx), vy: cap(bb.vy) }
    gained = 100 * m.mult * bumped.hits
    ## Rollover lanes.
    lit =
        if b5.y >= 3200 and b5.y <= 6400 {
            List.map_with_index(m.lanes, |on, i| on or abs_i(b5.x - (List.get(lane_xs, i) ?? 0)) <= 960)
        } else {
            m.lanes
        }
    newly = List.len(List.keep_if(List.map_with_index(lit, |on, i| on and !(List.get(m.lanes, i) ?? Bool.True)), |v| v))
    full = List.all(lit, |v| v)
    bonus = if full { 1000 * m.mult } else { 0 }
    lane_score = 50 * m.mult * newly + bonus
    lanes = if full { [Bool.False, Bool.False, Bool.False] } else { lit }
    mult = if full { if m.mult >= 5 { 5 } else { m.mult + 1 } } else { m.mult }
    ## The ramp mouth.
    ramp = b5.x >= 24000 and b5.x <= 28000 and b5.y >= 16800 and b5.y <= 18400 and b5.vy < -160
    b6 = if ramp { { ..b5, x: 2400, y: 8000, vx: 96, vy: 0 } } else { b5 }
    ramp_score = if ramp { 500 * mult } else { 0 }
    hx = b6.x - lock_hole.x
    hy = b6.y - lock_hole.y
    fate = if hx * hx + hy * hy <= lock_hole.r * lock_hole.r { Locked } else if b6.y > table_h { Drained } else { Stays }
    { ball: b6, score: gained + lane_score + ramp_score, lanes: lanes, mult: mult, fate: fate }
}

substep : Model, Bool, Bool -> Model
substep = |m0, rise_l, rise_r| {
    moved = List.fold(m0.balls, { m: { ..m0, balls: [] }, locked: 0, drained: 0 }, |acc, b| {
        cur = acc.m
        r = move_ball(cur, b, rise_l, rise_r)
        next = { ..cur, score: cur.score + r.score, lanes: r.lanes, mult: r.mult }
        when_fate = match r.fate {
            Stays => { m: { ..next, balls: List.append(next.balls, r.ball) }, locked: acc.locked, drained: acc.drained }
            Locked => { m: next, locked: acc.locked + 1, drained: acc.drained }
            Drained => { m: next, locked: acc.locked, drained: acc.drained + 1 }
        }
        when_fate
    })
    locked_m = List.fold(RocList.range(0, moved.locked), moved.m, |m, _k| lock(m))
    m1 = award_extra(locked_m)
    if List.is_empty(m1.balls) and m1.phase == "play" {
        if moved.drained > 0 {
            left = m1.balls_left - 1
            { ..m1, balls_left: left, mult: 1, nudges: 0, phase: if left == 0 { "over" } else { "serve" } }
        } else {
            { ..m1, phase: "serve", nudges: 0 }
        }
    } else {
        m1
    }
}

## An extra ball at 5000, once a game.
award_extra : Model -> Model
award_extra = |m| if m.score >= 5000 and !(m.extra) { { ..m, extra: Bool.True, balls_left: m.balls_left + 1 } } else { m }

## The first lock holds the ball; the second releases both.
lock : Model -> Model
lock = |m| {
    if m.locks == 0 {
        { ..m, locks: 1 }
    } else {
        out = [
            { id: m.next_ball, x: lock_hole.x + 3 * ball_r, y: lock_hole.y - 2 * ball_r, vx: 240, vy: -160 },
            { id: m.next_ball + 1, x: lock_hole.x + 6 * ball_r, y: lock_hole.y - 2 * ball_r, vx: 160, vy: -320 },
        ]
        { ..m, locks: 0, balls: List.concat(m.balls, out), next_ball: m.next_ball + 2 }
    }
}

## ---- the tick ------------------------------------------------------------------

act : Model, U64 -> Model
act = |m0, action| {
    m1 = { ..m0, log: List.append(m0.log, action) }
    m2 =
        if action >= 4 {
            power = (action - 3).to_i64_wrap()
            spin = roll(m1.seed, m1.next_ball) % 65 - 32
            ball = { id: m1.next_ball, x: plunger.x, y: plunger.y, vx: spin, vy: 0 - (400 + 24 * power) }
            { ..m1, balls: List.append(m1.balls, ball), next_ball: m1.next_ball + 1, phase: "play" }
        } else {
            m1
        }
    m3 = if action == 13 {
        # Nudge: shove every ball sideways; the third nudge on one ball
        # tilts the table and the flippers die until it drains.
        { ..m2, nudges: m2.nudges + 1, balls: List.map(m2.balls, |b| { ..b, vx: cap(b.vx + 96) }) }
    } else {
        m2
    }
    tilted = m3.nudges >= 3
    hold_l = (action == 1 or action == 3) and !(tilted)
    hold_r = (action == 2 or action == 3) and !(tilted)
    after = List.fold(RocList.range(0, 4), m3, |m, _s| {
        rise_l = hold_l and m.left < 4
        rise_r = hold_r and m.right < 4
        l = if rise_l { m.left + 1 } else if hold_l { m.left } else if m.left > 0 { m.left - 1 } else { 0 }
        r = if rise_r { m.right + 1 } else if hold_r { m.right } else if m.right > 0 { m.right - 1 } else { 0 }
        moved = { ..m, left: l, right: r }
        if moved.phase == "play" { substep(moved, rise_l, rise_r) } else { moved }
    })
    { ..after, tick: after.tick + 1 }
}

## Whether an action can be taken now.
allowed : Model, U64 -> Bool
allowed = |m, action| if m.phase == "over" { Bool.False } else if action == 13 { m.phase == "play" } else if action >= 4 { m.phase == "serve" and action <= 12 } else { Bool.True }

## ---- input ---------------------------------------------------------------------

action_of : List(Str) -> U64
action_of = |args| {
    word = RocText.lowercase(List.get(args, 0) ?? "")
    count = List.len(args)
    if count == 1 and (word == "." or word == "wait") {
        0
    } else if count == 1 and (word == "l" or word == "left") {
        1
    } else if count == 1 and (word == "r" or word == "right") {
        2
    } else if count == 1 and (word == "b" or word == "both") {
        3
    } else if count == 1 and (word == "n" or word == "nudge") {
        13
    } else if count == 1 and (word == "launch" or word == "plunge") {
        12
    } else if count == 2 and (word == "launch" or word == "plunge") {
        match U64.from_str(List.get(args, 1) ?? "") {
            Ok(n) => if n >= 1 and n <= 9 { n + 3 } else { 99 }
            Err(_) => 99
        }
    } else {
        99
    }
}

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    text = Str.trim(raw)
    if Str.contains(text, "{") {
        update_event(model, text)
    } else {
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        command = RocText.lowercase(List.get(args, 0) ?? "")
        action = action_of(args)
        if action != 99 and allowed(model, action) {
            act(model, action)
        } else if List.len(args) == 1 and command == "restart" and model.tick > 0 {
            init(model.seed)
        } else if List.len(args) == 2 and command == "new" {
            match U64.from_str(List.get(args, 1) ?? "") {
                Ok(seed) => if seed < 1000000 { init(seed) } else { model }
                Err(_) => model
            }
        } else {
            model
        }
    }
}

## A host tick holds nothing. While a ball waits, a primary click launches it
## at full power; in play, a primary click on the left half of the table
## holds the left flipper and on the right half the right one, and a
## secondary click holds both.
update_event : Model, Str -> Model
update_event = |model, raw| match RocJson.decode(raw) {
    Ok(doc) => {
        if model.phase == "over" {
            model
        } else if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
            act(model, 0)
        } else {
            tap = Pointer.read(doc)
            button = tap.button
            valid = tap.release
            x = tap.x
            y = tap.y
            if !valid or x >= cols {
                model
            } else if y >= rows {
                # The button row under the table:
                # [Launch] [Left] [Both] [Right] [Nudge]
                if model.phase == "serve" { act(model, 12) }
                else if x < 4 { act(model, 1) }
                else if x < 8 { act(model, 3) }
                else if x < 12 { act(model, 2) }
                else { act(model, 13) }
            } else if model.phase == "serve" {
                if button == "primary" { act(model, 12) } else { model }
            } else if button == "secondary" {
                act(model, 3)
            } else if button != "primary" {
                model
            } else if x < cols / 2 {
                act(model, 1)
            } else {
                act(model, 2)
            }
        }
    }
    Err(_) => model
}

## ---- the view ------------------------------------------------------------------

cols : U64
cols = 20

rows : U64
rows = 32

## Cells are 100 units (1600 sixteenths) square.
mark : List(Str), I64, I64, Str -> List(Str)
mark = |cells, x, y, glyph| {
    if x >= 0 and y >= 0 and x < table_w and y < table_h {
        set_str(cells, (y / 1600).to_u64_wrap() * cols + (x / 1600).to_u64_wrap(), glyph)
    } else {
        cells
    }
}

## Points along a segment: n + 1 of them, evenly spaced.
along : I64, I64, I64, I64, I64 -> List({ x : I64, y : I64 })
along = |ax, ay, bx, by, n| List.map(RocList.range(0, n.to_u64_wrap() + 1), |k| {
    i = k.to_i64_wrap()
    { x: ax + tdiv((bx - ax) * i, n), y: ay + tdiv((by - ay) * i, n) }
})

## `#` walls, `^` rollover lanes (`*` lit), `U` the lock hole, `R` the ramp
## mouth, `O` bumpers, the flippers as `\`, `-` or `/` by angle, `o` balls.
table_rows : Model -> List(Str)
table_rows = |m| {
    blank = List.repeat(".", cols * rows)
    with_walls = List.fold(walls, blank, |c, w| List.fold(along(w.ax, w.ay, w.bx, w.by, 32), c, |cc, p| mark(cc, p.x, p.y, "#")))
    with_lanes = List.fold(RocList.range(0, 3), with_walls, |c, i| mark(c, List.get(lane_xs, i) ?? 0, 4800, if List.get(m.lanes, i) ?? Bool.False { "*" } else { "^" }))
    with_marks = mark(mark(with_lanes, lock_hole.x, lock_hole.y, "U"), 26000, 17600, "R")
    with_bumpers = List.fold(bumpers, with_marks, |c, b| mark(c, b.x, b.y, "O"))
    left_glyph = if m.left < 2 { "\\" } else if m.left == 2 { "-" } else { "/" }
    right_glyph = if m.right < 2 { "/" } else if m.right == 2 { "-" } else { "\\" }
    lt = List.get(left_tips, m.left) ?? left_pivot
    rt = List.get(right_tips, m.right) ?? right_pivot
    with_left = List.fold(along(left_pivot.x, left_pivot.y, lt.x, lt.y, 8), with_bumpers, |c, p| mark(c, p.x, p.y, left_glyph))
    with_right = List.fold(along(right_pivot.x, right_pivot.y, rt.x, rt.y, 8), with_left, |c, p| mark(c, p.x, p.y, right_glyph))
    drawn = List.fold(m.balls, with_right, |c, b| mark(c, b.x, b.y, "o"))
    List.map(RocList.range(0, rows), |r| Str.join_with(List.sublist(drawn, { start: r * cols, len: cols }), ""))
}

view : Model -> Str
view = |m| {
    head = "PINBALL seed=${m.seed.to_str()} - ${m.phase}, score ${m.score.to_str()}, balls left ${m.balls_left.to_str()}, x${m.mult.to_str()}, locked ${m.locks.to_str()}, tick ${m.tick.to_str()}"
    help =
        if m.phase == "serve" {
            "launch <1-9> (or launch for full power), restart, new <seed> - extra ball at 5000\n[Launch] [Left] [Both] [Right] [Nudge]"
        } else if m.phase == "play" {
            "l left flipper, r right, b both, n nudge (3 tilts!), . wait, restart, new <seed>\n[Launch] [Left] [Both] [Right] [Nudge]"
        } else {
            "restart, new <seed>"
        }
    Str.join_with(List.concat(List.prepend(table_rows(m), head), [help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |m| if m.phase == "play" { "{\"v\":1,\"subscribe\":[\"time.tick:50\"],\"requests\":[]}" } else { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" }

## ---- records, snapshot and restore ---------------------------------------------

num : I64 -> RocJson
num = |n| RocJson.Number(n.to_str())

unum : U64 -> RocJson
unum = |n| RocJson.Number(n.to_str())

outcome : Model -> Str
outcome = |m| if m.phase == "over" { "finished" } else { "in_progress" }

records : Model -> Str
records = |m| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("pinball-table") },
        { key: "seed", value: unum(m.seed) },
        { key: "tick", value: unum(m.tick) },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "score", value: unum(m.score) },
        { key: "balls_left", value: unum(m.balls_left) },
        { key: "mult", value: unum(m.mult) },
        { key: "locks", value: unum(m.locks) },
        { key: "flippers", value: RocJson.Array([unum(m.left), unum(m.right)]) },
        { key: "lanes", value: RocJson.Array(List.map(m.lanes, |on| RocJson.Bool(on))) },
        { key: "balls", value: RocJson.Array(List.map(m.balls, |b| RocJson.Array([unum(b.id), num(b.x), num(b.y), num(b.vx), num(b.vy)]))) },
        { key: "rows", value: RocJson.from_strings(table_rows(m)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("pinball-table") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "score", value: unum(m.score) },
                { key: "outcome", value: RocJson.String(outcome(m)) },
                { key: "summary", value: RocJson.String("score ${m.score.to_str()}, ${m.balls_left.to_str()} balls left (${m.phase})") },
            ]),
        },
    ]),
    "{}",
)

## Actions as characters: 0-3 for flippers, a-i for launch power 1-9.
action_char : U64 -> Str
action_char = |a| List.get(["0", "1", "2", "3", "a", "b", "c", "d", "e", "f", "g", "h", "i", "n"], a) ?? "?"

char_action : U8 -> U64
char_action = |b| if b >= 48 and b <= 51 { b.to_u64() - 48 } else if b >= 97 and b <= 105 { b.to_u64() - 97 + 4 } else if b == 110 { 13 } else { 99 }

## A snapshot is the seed and the actions; restore replays them.
snapshot : Model -> Str
snapshot = |m| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: unum(m.seed) },
        { key: "actions", value: RocJson.String(Str.join_with(List.map(m.log, action_char), "")) },
        { key: "tick", value: unum(m.tick) },
        { key: "score", value: unum(m.score) },
    ]),
    "{}",
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        ok = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed")
        replayed = if ok { replay(RocJson.get_number_u64_or(doc, "seed", 0), RocJson.get_string_or(doc, "actions", "")) } else { Err(Bad) }
        match replayed {
            Ok(m) => if m.tick == RocJson.get_number_u64_or(doc, "tick", 0) and m.score == RocJson.get_number_u64_or(doc, "score", 0) { m } else { init(0) }
            Err(_) => init(0)
        }
    }
    Err(_) => init(0)
}

## Plays a string of action characters from a fresh game; Err if one is not
## an action or cannot be taken at that point.
replay : U64, Str -> Try(Model, [Bad])
replay = |seed, chars| List.fold(Str.to_utf8(chars), Ok(init(seed)), |acc, b| {
    match acc {
        Ok(m) => {
            a = char_action(b)
            if a != 99 and allowed(m, a) { Ok(act(m, a)) } else { Err(Bad) }
        }
        Err(e) => Err(e)
    }
})

## ---- helpers -------------------------------------------------------------------

set_str : List(Str), U64, Str -> List(Str)
set_str = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}


## ---- deterministic test oracle -------------------------------------------------

run : U64, Str -> Model
run = |seed, chars| match replay(seed, chars) {
    Ok(m) => m
    Err(_) => init(999999)
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Whole games by the reference bot, which flips when a falling ball is over
## the outer part of a flipper and always launches at power 9.
bot_games : List({ seed : U64, actions : Str, score : U64, tick : U64, served : U64 })
bot_games = [
    { seed: 0, actions: "i0000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000000000000000000000000000000000000000000000222222200000000000000000000000000020000000000000000000000000000000000000100000000000000022220000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001100000000000000000000000000000000000000000020000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000022200i00000000000000000000000000000000000000000000000000000000000000000000000000011222000000i000000000000000000000000000000000000000000000000000000000000i00000000000000000000000000000000000000000000000000000000000000000000000000011222000000", score: 850, tick: 741, served: 4 },
    { seed: 5, actions: "i0000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000100000000000000000000000000000001110i00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000001111122220000i00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000001122000", score: 600, tick: 584, served: 3 },
]

expect isqrt(0) == 0 and isqrt(1) == 1 and isqrt(15) == 3 and isqrt(16) == 4 and isqrt(4326399) == 2079 and isqrt(4326400) == 2080
expect tdiv(7, 2) == 3 and tdiv(-7, 2) == -3 and tdiv(-1, 1024) == 0

expect table_rows(init(0)) == [
    "..################..",
    ".#................#.",
    "#..................#",
    "#....^...^...^......",
    "#...................",
    "#...................",
    "#...................",
    "#.................#.",
    "#.................#.",
    "#......O...O......#.",
    "#.................#.",
    "#...............R##.",
    "#........O.....##.#.",
    "#.................#.",
    "#.................#.",
    "#.U...............#.",
    "#.................#.",
    "#.................#.",
    "#.................#.",
    "#.................#.",
    "#.................#.",
    "#.................#.",
    "#.................#.",
    "#.................#.",
    "#.................#.",
    "#.................#.",
    "##..............###.",
    "..##...........##.#.",
    "....##........##..#.",
    "......\\\\....///...#.",
    ".......\\\\..//.....#.",
    "..................#.",
]

## A full-power launch climbs the plunger lane.
expect {
    m = play(init(0), ["launch 9", ".", ".", ".", ".", ".", ".", ".", ".", "."])
    List.map(m.balls, |b| [b.x, b.y, b.vx, b.vy]) == [[29840, 26820, -14, -491]] and m.tick == 10 and m.phase == "play"
}

## A ball moving up fast through the ramp mouth takes the ramp.
expect {
    m = { ..init(0), phase: "play", balls: [{ id: 0, x: 26000, y: 17800, vx: 0, vy: -400 }] }
    after = act(m, 0)
    after.score == 500 and List.map(after.balls, |b| b.x < 8000) == [Bool.True]
}

## Lighting the last rollover lane pays 1000 and raises the multiplier; the
## ball, still over the middle lane, lights it again at double value.
expect {
    m = { ..init(0), phase: "play", lanes: [Bool.True, Bool.False, Bool.True], balls: [{ id: 0, x: 14400, y: 4000, vx: 0, vy: 0 }] }
    after = act(m, 0)
    after.score == 1150 and after.mult == 2 and after.lanes == [Bool.False, Bool.True, Bool.False]
}

## A bumper kicks the ball away and scores, times the multiplier.
expect {
    m = { ..init(0), phase: "play", mult: 3, balls: [{ id: 0, x: 11200, y: 12400, vx: 0, vy: 200 }] }
    after = act(m, 0)
    after.score >= 300 and after.score % 300 == 0 and List.all(after.balls, |b| b.vy < 0)
}

## A held flipper rises a step a substep and stays up; released, it falls.
expect {
    up = play(init(0), ["l"])
    down = play(up, ["."])
    both = play(init(0), ["b", "r"])
    up.left == 4 and up.right == 0 and down.left == 0 and both.left == 0 and both.right == 4
}

## The second lock starts multiball: seed 3's bot locks at tick 62 and again
## at tick 123, and both balls come back out.
expect {
    m = run(3, "i0000000000000000000000000000000000000000000000000000000000000i000000000000000000000000000000000000000000000000000000000000")
    List.map(m.balls, |b| [b.id.to_i64_wrap(), b.x, b.y, b.vx, b.vy]) == [[2, 5920, 22720, 240, -160], [3, 7840, 22720, 160, -320]] and m.locks == 0 and m.score == 50 and m.balls_left == 3
}

expect List.all(bot_games, |g| {
    m = run(g.seed, g.actions)
    m.phase == "over" and m.score == g.score and m.tick == g.tick and m.next_ball == g.served and m.balls_left == 0 and Str.contains(records(m), "\"outcome\":\"finished\"")
})

## A snapshot mid-game restores to the same game, which plays on the same.
expect {
    m = run(3, "i0000000000000000000000000000000000000000000000000000000000000i000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000011122200000000000000000000000000000000000000000000000010000000000000000000000000000000000100000000000000000000000")
    back = restore(snapshot(m))
    back == m and m.tick == 300 and m.score == 550 and records(act(back, 3)) == records(act(m, 3))
}

## Edited snapshots restore a fresh game; so do actions that could not
## have been taken (a launch with a ball already in play).
expect {
    m = run(3, "i0000000000000000000000000000000000000000000000000000000000000i000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000011122200000000000000000000000000000000000000000000000010000000000000000000000000000000000100000000000000000000000")
    good = snapshot(m)
    forged = Str.join_with(Str.split_on(good, "\"score\":550"), "\"score\":560")
    relaunch = Str.join_with(Str.split_on(good, "\"actions\":\"i0"), "\"actions\":\"ii")
    restore(good) == m and restore(forged) == init(0) and restore(relaunch) == init(0)
}
## A browser seeds the game with the clock, so a save must take any seed.
expect {
    m = run(1766560007919, "i00")
    m.tick == 3 and restore(snapshot(m)) == m
}

## Words, host ticks and clicks are actions; nothing else is.
expect {
    m = play(init(0), ["l", "launch 3", "launch", "RIGHT", "both", ".", "wait", "{\"v\":1,\"cap\":\"time.tick\"}", Pointer.click("primary", 3, 3), Pointer.click("primary", 15, 3), Pointer.click("secondary", 0, 0), Pointer.click("middle", 3, 3), Pointer.click("primary", 20, 3)])
    m.log == [1, 6, 2, 3, 0, 0, 0, 1, 2, 3]
}
expect {
    m = play(init(0), [Pointer.click("secondary", 5, 5), Pointer.click("primary", 5, 5)])
    m.log == [12] and m.phase == "play"
}
expect {
    over = run(5, "i0000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000100000000000000000000000000000001110i00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000001111122220000i00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000001122000")
    update(over, 0, "l") == over and update(over, 0, "launch") == over and Str.contains(wants(over), "[]") and Str.contains(wants(play(init(0), ["launch"])), "time.tick") and Str.contains(wants(init(0)), "[]")
}
expect play(init(0), ["new 5"]) == init(5) and play(play(init(5), ["l"]), ["restart"]) == init(5) and play(init(0), ["dance", "new x", "new 2000000", "restart", "launch 0", "launch 10", "l l"]) == init(0)

# Nudge, tilt, extra ball and buttons (lane QS).
expect {
    launched = play(init(0), ["launch"])
    nudged = update(launched, 0, "nudge")
    nudged.nudges == 1 and restore(snapshot(nudged)) == nudged
}
expect {
    rich = { ..init(0), score: 5100, phase: "play", balls: [{ id: 0, x: 16000, y: 16000, vx: 0, vy: 0 }] }
    after = act(rich, 0)
    after.extra and after.balls_left == 4
}
expect Str.contains(view(init(0)), "[Launch] [Left] [Both] [Right] [Nudge]")
