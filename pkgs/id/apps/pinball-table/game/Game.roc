import midway.HistorySave
import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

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
## it locks, you get the next one free. A plunge too weak to leave the
## plunger lane rolls back and is served again free; once a ball has entered
## the table, draining costs a ball wherever it goes. Scores are times the
## multiplier. Three balls make a game. Reach the table goal (2500 on
## table 1, then 3500, 5000, 7000, ...: each step up costs 500 more than
## the last) before they run out to win; an extra ball is awarded at three
## fifths of the goal. Higher tables also tilt on fewer nudges (2 from
## table 3) and launch with wider sideways spin. A win grades S/A/B by
## balls left, a loss C/D/F by how close the score came. After a win or a
## loss, `rematch` replays the same table and `next` moves to the next,
## harder table; `restart` also keeps the current table and seed (only
## `new <seed>` goes back to table 1).

Ball : { id : U64, x : I64, y : I64, vx : I64, vy : I64 }

Model : {
    difficulty : Str,
    refused_caps : List(Str),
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
    table : U64,
    start_table : U64,
    target : U64,
    notice : Str,
    plunge : Bool,
    legacy : Bool,
    paused : Bool,
    endless_mode : Bool,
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
    stdio_program = { init, update: |st, ev| update(st, 1, ev), view }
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
## 4 to 12 launch with power 1 to 9; 13 nudge right, 14 nudge left.
modulus : U64
modulus = 2147483648

lcg : U64 -> U64
lcg = |x| (x % modulus * 1103515245 + 12345) % modulus

roll : U64, U64 -> I64
roll = |seed, i| (lcg(U64.bitwise_xor(lcg(seed % modulus), i)) / 65536).to_i64_wrap()

## The goal escalates by table, each step 500 dearer than the last; the
## extra ball sits at three fifths of it, so it can still save a run that
## is short of the goal. From table 3 the table tilts on the second nudge
## instead of the third, and the launch spin widens a step a table.
target_for : U64 -> U64
target_for = |table| if table <= 1 { 2500 } else { 2500 + (table - 1) * 1000 + (table - 1) * (table - 2) * 250 }

extra_for : U64 -> U64
extra_for = |target| target * 3 / 5

tilt_for : U64 -> U64
tilt_for = |table| if table >= 3 { 2 } else { 3 }

spin_width_for : U64 -> I64
spin_width_for = |table| if table >= 5 { 129 } else { 65 + (table - 1).to_i64_wrap() * 16 }

## A game restored from a legacy snapshot keeps the rules it was saved
## under (goal +1000 a table, three nudges, narrow spin, a weak plunge
## drains) until restart/rematch/next starts a current-rules table.
tilt_of : Model -> U64
tilt_of = |m| if m.legacy { 3 } else { tilt_for(m.table) }

legacy_target_for : U64 -> U64
legacy_target_for = |table| 2500 + (table - 1) * 1000

## The final grade: a win by balls to spare, a loss by closeness.
grade_of : Model -> Str
grade_of = |m| {
    if m.phase == "won" {
        if m.balls_left >= 3 { "S" } else if m.balls_left == 2 { "A" } else { "B" }
    } else if m.phase == "over" {
        if m.score * 100 >= m.target * 90 { "C" } else if m.score * 100 >= m.target * 60 { "D" } else { "F" }
    } else {
        "-"
    }
}

init_table : U64, U64 -> Model
init_table = |seed, table| {
    target = target_for(table)
    { difficulty: "normal", refused_caps: [], seed: seed, tick: 0, balls: [], next_ball: 0, left: 0, right: 0, lanes: [Bool.False, Bool.False, Bool.False], mult: 1, locks: 0, balls_left: 3, score: 0, phase: "serve", log: [], nudges: 0, extra: Bool.False, table: table, start_table: table, target: target, notice: "Table ${table.to_str()}: reach ${target.to_str()} before the balls run out. Extra ball at ${extra_for(target).to_str()}; ${tilt_for(table).to_str()} nudges tilt.", plunge: Bool.False, legacy: Bool.False, paused: Bool.False, endless_mode: Bool.False }
}

init : U64 -> Model
init = |seed| init_table(seed, 1)

## Restart/rematch keep the table (and its goal); next escalates it.
fresh : Model -> Model
fresh = |m| { ..init_table(m.seed, m.table), difficulty: m.difficulty, refused_caps: m.refused_caps }

next_table : Model -> Model
next_table = |m| { ..init_table(m.seed + 1, m.table + 1), difficulty: m.difficulty, refused_caps: m.refused_caps }

with_notice : Model, Str -> Model
with_notice = |m, notice| { ..m, notice: notice }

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
    projection = (cx - ax) * ex + (cy - ay) * ey
    if projection <= 0 {
        { x: ax, y: ay, num: 0, len2: len2 }
    } else if projection >= len2 {
        { x: bx, y: by, num: len2, len2: len2 }
    } else {
        { x: ax + tdiv(ex * projection, len2), y: ay + tdiv(ey * projection, len2), num: projection, len2: len2 }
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

Fate : [Stays, Locked, Drained, Returned]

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
    fate = if hx * hx + hy * hy <= lock_hole.r * lock_hole.r { Locked } else if b6.y > table_h { if m.plunge and !(m.legacy) and b6.x >= 28800 { Returned } else { Drained } } else { Stays }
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
            # A weak plunge that never left its lane is served again free.
            Returned => { m: next, locked: acc.locked, drained: acc.drained }
        }
        when_fate
    })
    locked_m = List.fold(RocList.range(0, moved.locked), moved.m, |m, _k| lock(m))
    # The plunge ends once a ball is out of the lane (or gone entirely):
    # from then on, draining costs a ball wherever it happens.
    plunging = locked_m.plunge and !(List.is_empty(locked_m.balls)) and List.all(locked_m.balls, |b| b.x >= 28800)
    m1 = { ..award_extra(locked_m), plunge: plunging }
    if List.is_empty(m1.balls) and m1.phase == "play" {
        if moved.drained > 0 {
            left = m1.balls_left - 1
            { ..m1, balls_left: left, mult: 1, nudges: 0, plunge: Bool.False, phase: if left == 0 { "over" } else { "serve" } }
        } else {
            { ..m1, phase: "serve", nudges: 0, plunge: Bool.False }
        }
    } else if moved.drained > 0 and m1.phase == "play" and m1.nudges >= tilt_of(m1) {
        # One multiball drained under a tilt: the flippers come back, but
        # the next nudge tilts again.
        { ..m1, nudges: tilt_of(m1) - 1 }
    } else {
        m1
    }
}

## An extra ball at three fifths of the goal, once a game.
award_extra : Model -> Model
award_extra = |m| if m.score >= extra_for(m.target) and !(m.extra) { { ..m, extra: Bool.True, balls_left: m.balls_left + 1 } } else { m }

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
        # Launch is 4-12 only: 13 is nudge and must not spawn a ball.
        if action >= 4 and action <= 12 {
            power = (action - 3).to_i64_wrap()
            width = if m1.legacy { 65 } else { spin_width_for(m1.table) }
            spin = roll(m1.seed, m1.next_ball) % width - width / 2
            ball = { id: m1.next_ball, x: plunger.x, y: plunger.y, vx: spin, vy: 0 - (400 + 24 * power) }
            { ..m1, balls: List.append(m1.balls, ball), next_ball: m1.next_ball + 1, phase: "play", plunge: Bool.True }
        } else {
            m1
        }
    m3 = if action == 13 or action == 14 {
        # Nudge: shove every ball sideways (13 right, 14 left); the last
        # allowed nudge tilts the table and the flippers die until a ball
        # drains.
        shove = if action == 14 { -96 } else { 96 }
        { ..m2, nudges: m2.nudges + 1, balls: List.map(m2.balls, |b| { ..b, vx: cap(b.vx + shove) }) }
    } else {
        m2
    }
    tilted = m3.nudges >= tilt_of(m3)
    hold_l = (action == 1 or action == 3) and !(tilted)
    hold_r = (action == 2 or action == 3) and !(tilted)
    after = List.fold(RocList.range(0, 4), m3, |m, _s| {
        rise_l = hold_l and m.left < 4
        rise_r = hold_r and m.right < 4
        l = if rise_l { m.left + 1 } else if hold_l { m.left } else if m.left > 0 { m.left - 1 } else { 0 }
        r = if rise_r { m.right + 1 } else if hold_r { m.right } else if m.right > 0 { m.right - 1 } else { 0 }
        moved = { ..m, left: l, right: r }
        # "won" also substeps: live input is blocked once won (see allowed),
        # but replaying a legacy log that crossed the goal mid-game must
        # keep its physics, tick and score instead of freezing.
        if moved.phase == "play" or moved.phase == "won" { substep(moved, rise_l, rise_r) } else { moved }
    })
    ticked = { ..after, tick: after.tick + 1 }
    won = ticked.score >= ticked.target and ticked.phase != "won"
    settled = if won and ticked.endless_mode {
        next_t = ticked.table + 1
        { ..ticked, table: next_t, target: ticked.target + target_for(next_t), notice: "Table ${next_t.to_str()}! Endless escalation: score ${ticked.score.to_str()} & ${ticked.balls_left.to_str()} balls kept, faster tempo." }
    } else if won {
        { ..ticked, phase: "won" }
    } else {
        ticked
    }
    if won and ticked.endless_mode { settled } else { { ..settled, notice: act_notice(m0, settled, action) } }
}

## What just happened, in words. Derived from the before/after models, so
## replaying the log reproduces it exactly.
act_notice : Model, Model, U64 -> Str
act_notice = |before, after, action| {
    if after.phase == "won" and before.phase != "won" {
        "WIN! Grade ${grade_of(after)} - table ${after.table.to_str()} cleared, ${after.score.to_str()}/${after.target.to_str()} - next for table ${(after.table + 1).to_str()} (goal ${target_for(after.table + 1).to_str()}), rematch to replay this table."
    } else if after.phase == "over" and before.phase != "over" {
        "Game over, grade ${grade_of(after)}, ${after.score.to_str()}/${after.target.to_str()} - rematch to retry table ${after.table.to_str()}, next for table ${(after.table + 1).to_str()} (goal ${target_for(after.table + 1).to_str()})."
    } else if after.nudges >= tilt_of(after) and before.nudges < tilt_of(before) {
        "TILT! The flippers are dead until a ball drains."
    } else if after.extra and !(before.extra) {
        "Extra ball! ${after.balls_left.to_str()} balls left, goal ${after.target.to_str()}."
    } else if before.locks == 1 and after.locks == 0 and List.len(after.balls) > List.len(before.balls) {
        "MULTIBALL! Both locked balls are out - goal ${after.target.to_str()}."
    } else if after.locks > before.locks {
        "Locked. One more lock starts multiball; the next ball is free."
    } else if after.balls_left < before.balls_left {
        if after.balls_left == 1 {
            "Drained - DANGER: last ball, multiplier reset. Goal ${after.target.to_str()}."
        } else {
            "Drained - ${after.balls_left.to_str()} balls left, multiplier reset."
        }
    } else if before.phase == "play" and after.phase == "serve" and after.locks == before.locks {
        "Too weak - the ball rolled back to the plunger, no ball lost. Launch harder (6-9 reaches the table)."
    } else if before.phase == "play" and after.phase == "serve" {
        "Ball held - launch the next one free."
    } else if List.len(after.balls) < List.len(before.balls) and after.phase == "play" {
        if before.nudges >= tilt_of(before) {
            "Ball drained - flippers back, but DANGER: one more nudge tilts. ${List.len(after.balls).to_str()} in play, goal ${after.target.to_str()}."
        } else {
            "Ball drained - ${List.len(after.balls).to_str()} still in play, keep it alive. Goal ${after.target.to_str()}."
        }
    } else if (action == 13 or action == 14) and after.nudges + 1 >= tilt_of(after) {
        "DANGER: one more nudge tilts the table."
    } else if action == 13 or action == 14 {
        "Nudged (${after.nudges.to_str()} of ${tilt_of(after).to_str()} before a tilt)."
    } else if after.mult > before.mult {
        "All lanes lit! Multiplier x${after.mult.to_str()} - ${after.score.to_str()}/${after.target.to_str()}."
    } else if after.score > before.score {
        "+${(after.score - before.score).to_str()} - ${after.score.to_str()}/${after.target.to_str()} at x${after.mult.to_str()}."
    } else if action >= 4 and action <= 12 {
        "Launched at power ${(action - 3).to_str()} - reach ${after.target.to_str()}."
    } else {
        before.notice
    }
}

## Whether an action can be taken now.
allowed : Model, U64 -> Bool
allowed = |m, action| if m.phase == "over" or m.phase == "won" { Bool.False } else if action == 13 or action == 14 { m.phase == "play" } else if action >= 4 { m.phase == "serve" and action <= 12 } else { m.phase == "play" }

## Why a well-formed action cannot be taken now (never silent).
blocked_notice : Model, U64 -> Str
blocked_notice = |m, action| {
    if m.phase == "won" {
        "Already won - next for table ${(m.table + 1).to_str()}, rematch to replay, or new <seed>."
    } else if m.phase == "over" {
        "Game over - rematch to retry, next for table ${(m.table + 1).to_str()}, restart, or new <seed>."
    } else if action == 13 or action == 14 {
        # Before the launch branch: 13/14 are nudges, not launch powers,
        # so checking action >= 4 first would make this notice unreachable.
        "Nudge needs a ball in play - launch first."
    } else if action >= 4 {
        "A ball is already in play - l/r/b hold the flippers, nudge shoves it, . waits."
    } else {
        "Launch first - the flippers and wait need a ball in play."
    }
}

## ---- input ---------------------------------------------------------------------

action_of : List(Str) -> U64
action_of = |args| {
    word = RocText.lowercase(List.get(args, 0) ?? "")
    second = RocText.lowercase(List.get(args, 1) ?? "")
    count = List.len(args)
    if count == 1 and (word == "." or word == "wait" or word == "hold" or word == "pass") {
        0
    } else if count == 1 and (word == "l" or word == "a" or word == "left") {
        1
    } else if count == 1 and (word == "r" or word == "d" or word == "right") {
        2
    } else if count == 1 and (word == "b" or word == "both") {
        3
    } else if count == 2 and word == "flip" and second == "left" {
        1
    } else if count == 2 and word == "flip" and second == "right" {
        2
    } else if count == 2 and word == "flip" and second == "both" {
        3
    } else if count == 1 and (word == "n" or word == "nudge" or word == "shake" or word == "nr") {
        13
    } else if count == 1 and word == "nl" {
        14
    } else if count == 2 and (word == "nudge" or word == "shake") and second == "right" {
        13
    } else if count == 2 and (word == "nudge" or word == "shake") and second == "left" {
        14
    } else if count == 1 and (word == "launch" or word == "plunge" or word == "shoot" or word == "fire") {
        12
    } else if count == 2 and (word == "launch" or word == "plunge" or word == "shoot" or word == "fire") {
        match U64.from_str(List.get(args, 1) ?? "") {
            Ok(n) => if n >= 1 and n <= 9 { n + 3 } else { 99 }
            Err(_) => 99
        }
    } else {
        99
    }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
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
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
        }
    } else {
        match id_parse_diff_cmd(ev) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps, difficulty: m.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    text = Str.trim(raw)
    if Str.contains(text, "{") {
        update_event(model, text)
    } else {
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        command = RocText.lowercase(List.get(args, 0) ?? "")
        action = action_of(args)
        if List.len(args) == 1 and (command == "restart" or command == "reset" or command == "rematch" or command == "again" or command == "retry") {
            fresh(model)
        } else if Cohort.is_endless_cmd(text) {
            if model.phase == "won" {
                { ..next_table(model), endless_mode: Bool.True, notice: "Endless mode active: tables escalate forever preserving score & balls!" }
            } else if model.phase == "over" {
                with_notice(model, blocked_notice(model, 0))
            } else {
                { ..model, endless_mode: Bool.True, notice: "Endless mode active: tables escalate forever preserving score & balls!" }
            }
        } else if List.len(args) == 1 and (command == "p" or command == "pause" or command == "resume") {
            if model.phase == "won" or model.phase == "over" {
                with_notice(model, blocked_notice(model, 0))
            } else if command == "resume" or model.paused {
                with_notice({ ..model, paused: Bool.False }, "Resumed.")
            } else {
                with_notice({ ..model, paused: Bool.True }, "PAUSED - press [p] or resume to continue.")
            }
        } else if List.len(args) == 1 and (command == "help" or command == "status" or command == "goal" or command == "score" or command == "grade") {
            with_notice(model, status_line(model))
        } else if model.paused {
            with_notice(model, "PAUSED - press [p] or resume to continue.")
        } else if action != 99 {
            if allowed(model, action) { act(model, action) } else { with_notice(model, blocked_notice(model, action)) }
        } else if List.len(args) == 1 and (command == "next" or command == "continue") {
            if model.phase == "over" or model.phase == "won" {
                next_table(model)
            } else {
                with_notice(model, "Finish this table first (goal ${model.target.to_str()}) - next unlocks after a win or a loss; restart replays it.")
            }
        } else if List.len(args) == 2 and command == "new" {
            match U64.from_str(List.get(args, 1) ?? "") {
                Ok(seed) => if seed < 1000000 { init(seed) } else { with_notice(model, "new <seed> needs a seed under 1000000.") }
                Err(_) => with_notice(model, "new <seed> needs a number, e.g. new 5.")
            }
        } else if command == "new" {
            with_notice(model, "Usage: new <seed> starts table 1 with that seed.")
        } else if command == "launch" or command == "plunge" or command == "shoot" or command == "fire" {
            with_notice(model, "Launch power is 1-9, e.g. launch 9 (or plain launch for full power).")
        } else if text == "" {
            with_notice(model, "Commands: launch <1-9>, l/r/b flippers, nudge [left|right], . wait, p pause, help, restart, rematch, next, new <seed>.")
        } else {
            with_notice(model, "Unknown command '${text}'. Try launch, l, r, b, nudge, ., p, help, restart, rematch, next, new <seed>.")
        }
    }
}

## A host tick holds nothing, and only runs while a ball is in play. While a
## ball waits, a primary click on the table launches it at full power; in
## play, a primary click on the left half of the table holds the left
## flipper and on the right half the right one, and a secondary click holds
## both. The declared button row is the last view line (button_y) and is
## state-aware: every [label] is the verbatim command it sends, so the
## button deck, the text box and the terminal all drive the same commands,
## and a button that cannot act now is not offered. Each label is also
## clickable exactly where it is drawn:
##   serve:    Buttons: [launch 6] [launch 9] [help] [restart]
##     x                9-18       20-29      31-36  38-46
##   play:     Buttons: [left] [right] [both] [wait] [nudge]
##     x                9-14   16-22   24-29  31-36  38-44
##   won/over: Buttons: [rematch] [next] [help]
##     x                9-17      19-24  26-31
## A tap between buttons says what to tap instead of doing something else.
button_y : U64
button_y = 35

button_click : Model, U64 -> Model
button_click = |model, x| {
    if model.phase == "won" or model.phase == "over" {
        if x >= 9 and x <= 17 {
            fresh(model)
        } else if x >= 19 and x <= 24 {
            next_table(model)
        } else if x >= 26 and x <= 31 {
            with_notice(model, status_line(model))
        } else {
            with_notice(model, "Tap a button: [rematch], [next] or [help].")
        }
    } else if model.phase == "serve" {
        if x >= 9 and x <= 18 {
            act(model, 9)
        } else if x >= 20 and x <= 29 {
            act(model, 12)
        } else if x >= 31 and x <= 36 {
            with_notice(model, status_line(model))
        } else if x >= 38 and x <= 46 {
            fresh(model)
        } else {
            with_notice(model, "Tap a button: [launch 6], [launch 9], [help] or [restart].")
        }
    } else {
        action =
            if x >= 9 and x <= 14 {
                1
            } else if x >= 16 and x <= 22 {
                2
            } else if x >= 24 and x <= 29 {
                3
            } else if x >= 31 and x <= 36 {
                0
            } else if x >= 38 and x <= 44 {
                13
            } else {
                99
            }
        if action == 99 {
            with_notice(model, "Tap a button: [left], [right], [both], [wait] or [nudge].")
        } else if allowed(model, action) {
            act(model, action)
        } else {
            with_notice(model, blocked_notice(model, action))
        }
    }
}

update_event : Model, Str -> Model
update_event = |model, raw| match RocJson.decode(raw) {
    Ok(doc) => {
        if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
            if model.phase == "play" and !model.paused { act(model, 0) } else { model }
        } else if model.paused {
            model
        } else {
            tap = Pointer.read(doc)
            if !(tap.release) {
                model
            } else if tap.y >= button_y {
                if tap.button == "primary" { button_click(model, tap.x) } else { with_notice(model, "Buttons take a primary click.") }
            } else if tap.y > rows {
                with_notice(model, "Tap the table, or a button on the Buttons row (last line).")
            } else if tap.x >= cols {
                with_notice(model, "That is off the table - tap a button on the Buttons row (last line).")
            } else if model.phase == "won" or model.phase == "over" {
                with_notice(model, blocked_notice(model, 0))
            } else if model.phase == "serve" {
                if tap.button == "primary" { act(model, 12) } else { with_notice(model, "A primary click (or [launch 9]) launches the ball.") }
            } else if tap.button == "secondary" {
                act(model, 3)
            } else if tap.button != "primary" {
                with_notice(model, "Primary click holds a flipper; secondary holds both.")
            } else if tap.x < cols / 2 {
                act(model, 1)
            } else {
                act(model, 2)
            }
        }
    }
    Err(_) => with_notice(model, "Unreadable tap - use a button on the Buttons row, or type a command (help lists them).")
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

## One line of goal/danger/feedback, always shown above the help. Danger
## (tilt, a ball about to drain, the last ball) outranks the last notice.
status_line : Model -> Str
status_line = |m| {
    low = List.any(m.balls, |b| b.y > 44000 and b.vy > 0 and b.x < 28800)
    lit = List.len(List.keep_if(m.lanes, |on| on))
    next_mult = if m.mult >= 5 { 5 } else { m.mult + 1 }
    msg =
        if m.phase == "won" {
            "WIN, grade ${grade_of(m)} - rematch, next or new <seed>"
        } else if m.phase == "over" {
            "GAME OVER, grade ${grade_of(m)} - rematch, next or new <seed>"
        } else if m.phase == "play" and m.nudges >= tilt_of(m) {
            "DANGER: TILT - flippers dead until a ball drains"
        } else if m.phase == "play" and m.nudges > 0 and m.nudges + 1 >= tilt_of(m) {
            "DANGER: one more nudge tilts the table"
        } else if m.phase == "play" and low {
            "DANGER: ball low - flip now"
        } else if m.phase == "play" and m.balls_left == 1 {
            "DANGER: last ball"
        } else if List.len(m.balls) > 1 {
            "MULTIBALL - keep both alive"
        } else if m.locks == 1 {
            "One lock from multiball"
        } else if lit == 2 {
            "One lane from the bonus and x${next_mult.to_str()}"
        } else if !(m.extra) and m.score + 300 >= extra_for(m.target) {
            "Extra ball at ${extra_for(m.target).to_str()} - close"
        } else if m.notice != "" {
            m.notice
        } else if m.phase == "serve" {
            "Launch when ready"
        } else {
            "Keep it alive"
        }
    "GOAL ${m.score.to_str()}/${m.target.to_str()} (table ${m.table.to_str()}) - ${msg}"
}

view : Model -> Str
view = |m| {
    pause_tag = if m.paused { " [PAUSED]" } else { "" }
    endless_tag = if m.endless_mode { " [ENDLESS]" } else { "" }
    head = "PINBALL table ${m.table.to_str()}${endless_tag} - ${m.phase}, score ${m.score.to_str()}/${m.target.to_str()}, balls left ${m.balls_left.to_str()}, x${m.mult.to_str()}, locked ${m.locks.to_str()}, nudges ${m.nudges.to_str()}/${tilt_of(m).to_str()}, tick ${m.tick.to_str()}${pause_tag}"
    help =
        if m.paused {
            "PAUSED - press [p]/resume to continue, restart replays table\nButtons: [resume] [help] [restart]"
        } else if m.phase == "serve" {
            "launch <1-9> (6-9 reaches the table; a weak plunge rolls back free), p pause, help, restart, new <seed> - extra ball at ${extra_for(m.target).to_str()}, ${tilt_of(m).to_str()} nudges tilt\nButtons: [launch 6] [launch 9] [help] [restart]"
        } else if m.phase == "play" {
            "l/a left, r/d right, b both, flip left/right, nudge [left|right] (${tilt_of(m).to_str()} tilts!), ./wait, p pause, help, restart, new <seed>\nButtons: [left] [right] [both] [wait] [nudge]"
        } else if m.phase == "won" {
            "WIN, grade ${grade_of(m)}! next = table ${(m.table + 1).to_str()} (goal ${target_for(m.table + 1).to_str()}), rematch = replay table ${m.table.to_str()}, new <seed>\nButtons: [rematch] [next] [help]"
        } else {
            "Grade ${grade_of(m)}. rematch = retry table ${m.table.to_str()}, next = table ${(m.table + 1).to_str()} (goal ${target_for(m.table + 1).to_str()}), new <seed>\nButtons: [rematch] [next] [help]"
        }
    Str.join_with(List.concat(List.prepend(table_rows(m), head), [status_line(m), help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

table_tick_ms : Model -> U64
table_tick_ms = |m| {
    drop = if m.endless_mode and m.table > 1 { (m.table - 1) * 4 } else { 0 }
    base = if drop >= 20 { 30 } else { 50 - drop }
    if m.difficulty == "easy" { base + 10 }
    else if m.difficulty == "hard" { if base > 30 { base - 6 } else { 24 } }
    else if m.difficulty == "insane" { if base > 32 { base - 12 } else { 20 } }
    else { base }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| if m.phase == "play" and !m.paused { "{\"v\":1,\"subscribe\":[\"time.tick:${table_tick_ms(m).to_str()}\"],\"requests\":[]}" } else { "{}" }

## ---- records, snapshot and restore ---------------------------------------------

num : I64 -> RocJson
num = |n| RocJson.Number(n.to_str())

unum : U64 -> RocJson
unum = |n| RocJson.Number(n.to_str())

outcome : Model -> Str
outcome = |m| if m.phase == "won" { "won" } else if m.phase == "over" { "finished" } else { "in_progress" }

records : Model -> Str
records = |m| Cohort.inject_endless_json(Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty)), m.endless_mode, m.table)

id_raw_records : Model -> Str
id_raw_records = |m| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("pinball-table") },
        { key: "seed", value: unum(m.seed) },
        { key: "tick", value: unum(m.tick) },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "score", value: unum(m.score) },
        { key: "table", value: unum(m.table) },
        { key: "target", value: unum(m.target) },
        { key: "notice", value: RocJson.String(m.notice) },
        { key: "balls_left", value: unum(m.balls_left) },
        { key: "mult", value: unum(m.mult) },
        { key: "locks", value: unum(m.locks) },
        { key: "nudges", value: unum(m.nudges) },
        { key: "grade", value: RocJson.String(grade_of(m)) },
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
                { key: "grade", value: RocJson.String(grade_of(m)) },
                { key: "summary", value: RocJson.String("score ${m.score.to_str()}/${m.target.to_str()} on table ${m.table.to_str()}, ${m.balls_left.to_str()} balls left, grade ${grade_of(m)} (${m.phase})") },
            ]),
        },
    ]),
    "{}",
)

## Actions as characters: 0-3 for flippers, a-i for launch power 1-9,
## n/m for a nudge right/left.
action_char : U64 -> Str
action_char = |a| List.get(["0", "1", "2", "3", "a", "b", "c", "d", "e", "f", "g", "h", "i", "n", "m"], a) ?? "?"

char_action : U8 -> U64
char_action = |b| if b >= 48 and b <= 51 { b.to_u64() - 48 } else if b >= 97 and b <= 105 { b.to_u64() - 97 + 4 } else if b == 110 { 13 } else if b == 109 { 14 } else { 99 }

## A snapshot is the seed, the table and the actions; restore replays them
## and checks every field the snapshot carries, so a state the replay
## cannot reach (an edited score, phase, grade or ball count, an action
## that could not be taken then, a missing tick/score) restores a fresh
## game instead. Phase, balls_left, grade and rules are additive: legacy
## snapshots without them (or without a table key, restoring as table 1)
## still restore exactly as before. (A notice set by invalid input is
## feedback, not game state, and is not in the log; every other notice is
## re-derived by replay.)
snapshot_body : Model -> Str
snapshot_body = |m| {
    base_fields = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: unum(m.seed) },
        { key: "table", value: unum(m.table) },
        { key: "actions", value: RocJson.String(Str.join_with(List.map(m.log, action_char), "")) },
        { key: "tick", value: unum(m.tick) },
        { key: "score", value: unum(m.score) },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "balls_left", value: unum(m.balls_left) },
        { key: "grade", value: RocJson.String(grade_of(m)) },
        { key: "rules", value: RocJson.String(if m.legacy { "legacy" } else { "current" }) },
    ]
    with_endless = if m.endless_mode { List.append(base_fields, { key: "endless_mode", value: RocJson.Bool(Bool.True) }) } else { base_fields }
    with_start = if m.start_table != m.table { List.append(with_endless, { key: "start_table", value: unum(m.start_table) }) } else { with_endless }
    with_diff = if m.difficulty != "normal" { List.append(with_start, { key: "difficulty", value: RocJson.String(m.difficulty) }) } else { with_start }
    RocJson.encode_or(RocJson.Object(with_diff), "{}")
}

restore_body : Str -> Model
restore_body = |text| match RocJson.decode(text) {
    Ok(doc) => {
        table = RocJson.get_number_u64_or(doc, "table", 1)
        start_table = RocJson.get_number_u64_or(doc, "start_table", table)
        endless_mode = RocJson.get_bool_or(doc, "endless_mode", Bool.False)
        difficulty = match Cohort.parse_difficulty(RocJson.get_string_or(doc, "difficulty", "normal")) {
            Ok(d) => d
            Err(_) => "normal"
        }
        actions = RocJson.get_string_or(doc, "actions", "")
        phase = RocJson.get_string_or(doc, "phase", "")
        grade = RocJson.get_string_or(doc, "grade", "")
        ok = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "tick") and RocJson.has_number_u64(doc, "score") and table >= 1 and table <= 999 and start_table >= 1 and start_table <= table and List.len(Str.to_utf8(actions)) <= 100000
        # A current-rules snapshot is strict: no action may follow the
        # win. A legacy one (no phase, or rules=legacy from a restored
        # legacy game) replays under the rules it was saved with, and may
        # run on past a goal it crossed before wins existed.
        legacy = phase == "" or RocJson.get_string_or(doc, "rules", "") == "legacy"
        replayed = if ok { replay_table_mode(RocJson.get_number_u64_or(doc, "seed", 0), start_table, actions, !(legacy), legacy, endless_mode) } else { Err(Bad) }
        match replayed {
            Ok(m) => {
                checks = m.table == table and m.tick == RocJson.get_number_u64_or(doc, "tick", 0) and m.score == RocJson.get_number_u64_or(doc, "score", 0) and (phase == "" or phase == m.phase) and (grade == "" or grade == grade_of(m)) and (!(RocJson.has_number_u64(doc, "balls_left")) or RocJson.get_number_u64_or(doc, "balls_left", 0) == m.balls_left)
                if checks { { ..m, difficulty: difficulty } } else { init(0) }
            }
            Err(_) => init(0)
        }
    }
    Err(_) => init(0)
}

## The notice line rides along in the snapshot, so a world host that restores
## the snapshot publishes the same records (#32066). Older snapshots without
## it restore as before, and a refused one still restores the fresh game.
snapshot_raw : Model -> Str
snapshot_raw = |model| HistorySave.with_note(snapshot_body(model), "notice", model.notice)

snapshot : Model -> Str
snapshot = |model| {
    s0 = snapshot_raw(model)
    if model.paused { "${s0}|paused" } else { s0 }
}

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    core = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    rebuilt = HistorySave.keep_note(core, "notice", restore_body(core), |m| m.notice, |m, note| { ..m, notice: note }, snapshot_raw)
    if was_paused and (rebuilt.phase == "play" or rebuilt.phase == "serve") {
        { ..rebuilt, paused: Bool.True }
    } else {
        rebuilt
    }
}

## Plays a string of action characters from a fresh game; Err if one is not
## an action or cannot be taken at that point. Strict replay also rejects
## any action after the winning tick; permissive replay is for legacy logs.
replay : U64, Str -> Try(Model, [Bad])
replay = |seed, chars| replay_table(seed, 1, chars, Bool.False, Bool.True)

replay_table : U64, U64, Str, Bool, Bool -> Try(Model, [Bad])
replay_table = |seed, table, chars, strict, legacy| replay_table_mode(seed, table, chars, strict, legacy, Bool.False)

replay_table_mode : U64, U64, Str, Bool, Bool, Bool -> Try(Model, [Bad])
replay_table_mode = |seed, table, chars, strict, legacy, endless| {
    fresh_game = { ..init_table(seed, table), endless_mode: endless }
    start =
        if legacy {
            target = legacy_target_for(table)
            { ..fresh_game, legacy: Bool.True, target: target, notice: "Table ${table.to_str()}: reach ${target.to_str()} before the balls run out. Extra ball at ${extra_for(target).to_str()}; 3 nudges tilt." }
        } else {
            fresh_game
        }
    List.fold(Str.to_utf8(chars), Ok(start), |acc, b| {
        match acc {
            Ok(m) => {
                a = char_action(b)
                # A legacy log may run on past the goal it crossed, and
                # may hold a flipper or wait before launching; replay it
                # as it was played rather than rejecting a snapshot that
                # was valid when written.
                legacy_ok = !(strict) and (m.phase == "won" or (m.phase == "serve" and a <= 3))
                if a != 99 and (allowed(m, a) or legacy_ok) { Ok(act(m, a)) } else { Err(Bad) }
            }
            Err(e) => Err(e)
        }
    })
}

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

## Action characters as the verbatim commands the Buttons row sends, so a
## whole game can be replayed button-only.
button_moves : Str -> List(Str)
button_moves = |chars| List.map(Str.to_utf8(chars), |b| if b == 105 { "launch 9" } else if b == 49 { "left" } else if b == 50 { "right" } else if b == 51 { "both" } else { "wait" })

## Whole games by the reference bot, which flips when a falling ball is over
## the outer part of a flipper and always launches at power 9.
bot_games : List({ seed : U64, actions : Str, score : U64, tick : U64, served : U64 })
bot_games = [
    { seed: 0, actions: "i0000000000000000000000000000000000000000000000000000000000000000000000000001000000000000000000000000000000000000000000000000000000000000000000000222222200000000000000000000000000020000000000000000000000000000000000000100000000000000022220000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001100000000000000000000000000000000000000000020000000000000000000000000000000200000000000000000000000000000000000000000000000000000000000000022200i00000000000000000000000000000000000000000000000000000000000000000000000000011222000000i000000000000000000000000000000000000000000000000000000000000i00000000000000000000000000000000000000000000000000000000000000000000000000011222000000", score: 850, tick: 741, served: 4 },
    { seed: 5, actions: "i0000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000100000000000000000000000000000001110i00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000001111122220000i00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000001122000", score: 600, tick: 584, served: 3 },
]

## A whole winning game by the same bot (seed 1: 3000 in 429 ticks).
win_actions : Str
win_actions = "i0000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000000011100000000111111111100000001000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000002220000000000000000000000000000000000000000000000000000010000000000000000000000000000011122000i000000000000000000000000000000000000000"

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
    up = play(init(0), ["launch 9", "l"])
    down = play(up, ["."])
    both = play(init(0), ["launch 9", "b", "r"])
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
    m.log == [6, 2, 3, 0, 0, 0, 1, 2, 3]
}
expect {
    m = play(init(0), [Pointer.click("secondary", 5, 5), Pointer.click("primary", 5, 5)])
    m.log == [12] and m.phase == "play"
}
expect {
    over = run(5, "i0000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000100000000000000000000000000000001110i00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000001111122220000i00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000010000000000000000000000000000001122000")
    # Intentionally changed: input after game over now answers with a notice
    # (tick/score/log untouched) instead of silently returning the model.
    blocked = update(over, 0, "l")
    blocked.tick == over.tick and blocked.log == over.log and Str.contains(blocked.notice, "rematch") and Str.contains(update(over, 0, "launch").notice, "next") and (wants(over) == "{}") and Str.contains(wants(play(init(0), ["launch"])), "time.tick") and (wants(init(0)) == "{}")
}
expect play(init(0), ["new 5"]) == init(5) and play(play(init(5), ["l"]), ["restart"]) == init(5)
# Intentionally changed: invalid input is no longer silent - it sets a
# notice and consumes no tick, ball or log entry.
expect {
    m = play(init(0), ["dance", "new x", "new 2000000", "restart", "launch 0", "launch 10", "l l"])
    m.tick == 0 and m.log == [] and m.phase == "serve" and m.score == 0 and Str.contains(m.notice, "Unknown command")
}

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
expect Str.contains(view(init(0)), "Buttons: [launch 6] [launch 9] [help] [restart]") and Str.contains(view(play(init(0), ["launch 9"])), "Buttons: [left] [right] [both] [wait] [nudge]")

# Arcade-quarter second pass: goal/win, lose, buttons, aliases, danger,
# rematch/next escalation, legacy snapshots.

## Win to completion: a bumper at 2400 crosses the 2500 goal. The win is
## terminal for live input, rematch replays table 1, next escalates to
## table 2 (goal 3500) and snapshots/restarts keep that table.
expect {
    m = { ..init(0), phase: "play", score: 2400, balls: [{ id: 0, x: 11200, y: 12400, vx: 0, vy: 200 }] }
    won = act(m, 0)
    blocked = update(won, 0, "l")
    next = update(won, 0, "next")
    launched_next = play(next, ["launch", "."])
    won.phase == "won" and won.score >= 2500 and Str.contains(won.notice, "WIN! Grade S") and
    Str.contains(view(won), "Buttons: [rematch] [next] [help]") and
    Str.contains(records(won), "\"outcome\":\"won\"") and Str.contains(records(won), "\"grade\":\"S\"") and
    blocked.tick == won.tick and Str.contains(blocked.notice, "Already won") and
    update(won, 0, "rematch") == init(0) and
    next.table == 2 and next.target == 3500 and next.phase == "serve" and next.score == 0 and
    restore(snapshot(next)) == next and
    restore(snapshot(launched_next)) == launched_next and
    play(launched_next, ["restart"]).table == 2 and
    play(launched_next, ["rematch"]).target == 3500
}

## Lose to completion: the last ball drains, and rematch/next (by word and
## by the drawn buttons) both leave the dead end.
expect {
    m = { ..init(0), phase: "play", balls_left: 1, balls: [{ id: 0, x: 16000, y: 51100, vx: 0, vy: 300 }] }
    over = act(m, 0)
    Str.contains(view(m), "DANGER") and
    over.phase == "over" and over.balls_left == 0 and Str.contains(over.notice, "Game over, grade F") and
    Str.contains(view(over), "Buttons: [rematch] [next] [help]") and
    update(over, 0, "rematch") == init(0) and
    update(over, 0, "next").table == 2 and
    update(over, 0, Pointer.click("primary", 21, 35)).target == 3500 and
    update(over, 0, Pointer.click("primary", 12, 35)) == init(0) and
    update(over, 0, Pointer.click("primary", 28, 35)).tick == over.tick and
    Str.contains(update(over, 0, Pointer.click("primary", 28, 35)).notice, "GOAL")
}

## Every drawn button does what its label says, where it is drawn (last
## view line, y=35), in the phase that offers it; a tap between buttons
## says what to tap and spends no tick.
expect {
    soft = update(init(0), 0, Pointer.click("primary", 13, 35))
    helped = update(init(0), 0, Pointer.click("primary", 33, 35))
    restarted = update(init(0), 0, Pointer.click("primary", 42, 35))
    launched = update(init(0), 0, Pointer.click("primary", 24, 35))
    left = update(launched, 0, Pointer.click("primary", 11, 35))
    right = update(left, 0, Pointer.click("primary", 19, 35))
    both = update(right, 0, Pointer.click("primary", 26, 35))
    waited = update(both, 0, Pointer.click("primary", 33, 35))
    nudged = update(waited, 0, Pointer.click("primary", 41, 35))
    gap = update(init(0), 0, Pointer.click("primary", 19, 35))
    play_gap = update(launched, 0, Pointer.click("primary", 15, 35))
    soft.log == [9] and soft.phase == "play" and
    helped.tick == 0 and Str.contains(helped.notice, "GOAL") and
    restarted == init(0) and
    launched.log == [12] and launched.phase == "play" and
    nudged.log == [12, 1, 2, 3, 0, 13] and nudged.nudges == 1 and
    gap.tick == 0 and Str.contains(gap.notice, "Tap a button: [launch 6]") and
    play_gap.tick == launched.tick and Str.contains(play_gap.notice, "Tap a button: [left]") and
    restore(snapshot(nudged)) == nudged
}

## Text aliases are real actions; help/invalid/next-too-early answer
## without spending a tick.
expect {
    m = play(init(0), ["fire 9", "d", "shake left", "hold", "flip left"])
    helped = update(m, 0, "help")
    bad_power = update(init(0), 0, "launch 99")
    early_next = update(m, 0, "next")
    m.log == [12, 2, 14, 0, 1] and
    helped.tick == m.tick and Str.contains(helped.notice, "GOAL") and
    bad_power.tick == 0 and Str.contains(bad_power.notice, "Launch power is 1-9") and
    early_next.tick == m.tick and Str.contains(early_next.notice, "Finish this table first") and
    Str.contains(view(init(0)), "GOAL 0/2500")
}

## Danger feedback: two nudges warn, the third tilts and kills the
## flippers; the extra ball lands at 1500, before the goal.
expect {
    warned = play(init(0), ["launch", "n", "n"])
    raised = update(warned, 0, "b")
    tilted = update(raised, 0, "n")
    dead = update(tilted, 0, "l")
    rich = { ..init(0), phase: "play", score: 1400, balls: [{ id: 0, x: 11200, y: 12400, vx: 0, vy: 200 }] }
    extra = act(rich, 0)
    warned.nudges == 2 and List.len(warned.balls) == 1 and Str.contains(view(warned), "DANGER: one more nudge") and
    raised.left == 4 and Str.contains(tilted.notice, "TILT") and dead.left == 0 and
    extra.extra and extra.balls_left == 4 and extra.phase == "play" and
    Str.contains(extra.notice, "Extra ball")
}

## A legacy snapshot (no table key) restores as table 1, unchanged.
expect restore("{\"version\":1,\"seed\":0,\"actions\":\"i00\",\"tick\":3,\"score\":0}") == run(0, "i00")

# Arcade-quarter third pass: verbatim Buttons row, grades, escalation,
# weak-plunge return, directional nudge, stricter snapshots.

## Whole games button-only, win and lose: every move is a command the
## Buttons row declares, and the end buttons leave the dead end.
expect {
    won = play(init(1), button_moves(win_actions))
    next = update(won, 0, "next")
    forged_phase = Str.join_with(Str.split_on(snapshot(won), "\"phase\":\"won\""), "\"phase\":\"over\"")
    past_win = Str.join_with(Str.split_on(snapshot(won), "\",\"tick\":429"), "0\",\"tick\":430")
    won.phase == "won" and won.score == 3000 and won.tick == 429 and grade_of(won) == "S" and
    Str.contains(view(won), "Buttons: [rematch] [next] [help]") and
    restore(snapshot(won)) == won and restore(forged_phase) == init(0) and restore(past_win) == init(0) and
    next.table == 2 and next.target == 3500 and play(next, ["launch 6", "wait"]).phase == "play" and
    update(won, 0, "rematch") == init(1)
}
expect {
    over = match List.get(bot_games, 1) {
        Ok(g) => play(init(g.seed), button_moves(g.actions))
        Err(_) => init(999)
    }
    over.phase == "over" and over.score == 600 and grade_of(over) == "F" and
    Str.contains(view(over), "Buttons: [rematch] [next] [help]") and
    update(over, 0, "rematch") == init(5) and update(over, 0, "next").target == 3500
}

## A weak plunge rolls back free instead of costing a ball; flippers,
## wait and nudge before the launch answer without spending a tick; a
## left nudge logs and snapshots like a right one.
expect {
    weak = play(init(0), List.concat(["launch 1"], List.repeat("wait", 71)))
    early = play(init(0), ["left", "wait", "nudge"])
    left_nudge = play(init(0), ["launch 9", "nudge left"])
    weak.phase == "serve" and weak.balls_left == 3 and weak.score == 0 and weak.tick == 72 and
    Str.contains(weak.notice, "Too weak") and play(weak, ["launch 9"]).phase == "play" and
    early.tick == 0 and early.log == [] and Str.contains(early.notice, "launch first") and
    left_nudge.log == [12, 14] and left_nudge.nudges == 1 and restore(snapshot(left_nudge)) == left_nudge
}

## Escalation is more than the goal: steps cost 1000, 1500, 2000, ...,
## table 3 tilts on the second nudge, and grades grade both endings.
expect {
    table3 = update({ ..init_table(0, 2), phase: "won", score: 3500 }, 0, "next")
    tilted = play(table3, ["launch 9", "nudge", "nudge"])
    target_for(1) == 2500 and target_for(2) == 3500 and target_for(3) == 5000 and target_for(4) == 7000 and
    tilt_for(2) == 3 and tilt_for(3) == 2 and spin_width_for(1) == 65 and spin_width_for(5) == 129 and
    table3.table == 3 and table3.target == 5000 and Str.contains(view(table3), "2 nudges tilt") and
    Str.contains(tilted.notice, "TILT") and play(tilted, ["left"]).left == 0 and
    grade_of({ ..init(0), phase: "won", balls_left: 1 }) == "B" and
    grade_of({ ..init(0), phase: "over", score: 2300 }) == "C" and
    grade_of({ ..init(0), phase: "over", score: 1600 }) == "D"
}

## One multiball draining under a tilt revives the flippers (one nudge
## from tilting again) and says so; scoring and unreadable taps answer too.
expect {
    m = { ..init(0), phase: "play", nudges: 3, balls: [{ id: 0, x: 16000, y: 51100, vx: 0, vy: 300 }, { id: 1, x: 16000, y: 16000, vx: 0, vy: 0 }] }
    after = act(m, 0)
    scored = act({ ..init(0), phase: "play", balls: [{ id: 0, x: 11200, y: 12400, vx: 0, vy: 200 }] }, 0)
    bad_tap = update(init(0), 0, "{bad")
    List.len(after.balls) == 1 and after.nudges == 2 and after.phase == "play" and
    Str.contains(after.notice, "flippers back") and play(after, ["left"]).left == 4 and
    Str.contains(scored.notice, "+") and bad_tap.tick == 0 and Str.contains(bad_tap.notice, "Unreadable")
}

## Forged additive snapshot fields (phase, grade, balls_left) and a
## missing tick all restore a fresh game; the honest snapshot restores.
expect {
    m = run(0, "i00")
    good = snapshot(m)
    phase = Str.join_with(Str.split_on(good, "\"phase\":\"play\""), "\"phase\":\"serve\"")
    grade = Str.join_with(Str.split_on(good, "\"grade\":\"-\""), "\"grade\":\"S\"")
    balls = Str.join_with(Str.split_on(good, "\"balls_left\":3"), "\"balls_left\":2")
    no_tick = Str.join_with(Str.split_on(good, ",\"tick\":3"), "")
    restore(good) == m and restore(phase) == init(0) and restore(grade) == init(0) and
    restore(balls) == init(0) and restore(no_tick) == init(0)
}

## Legacy snapshots replay under legacy rules exactly: table 3 keeps its
## old 4500 goal, a weak plunge still drains, a serve flipper still logs,
## and the restored game snapshots and restores again unchanged.
expect {
    table3 = restore("{\"version\":1,\"seed\":0,\"table\":3,\"actions\":\"i00\",\"tick\":3,\"score\":0}")
    weak_actions = Str.join_with(List.concat(["a"], List.repeat("0", 71)), "")
    weak = restore("{\"version\":1,\"seed\":0,\"actions\":\"${weak_actions}\",\"tick\":72,\"score\":0}")
    serve_flip = restore("{\"version\":1,\"seed\":0,\"actions\":\"1i0\",\"tick\":3,\"score\":0}")
    table3.legacy and table3.target == 4500 and tilt_of(table3) == 3 and
    restore(snapshot(table3)) == table3 and
    weak.phase == "serve" and weak.balls_left == 2 and
    serve_flip.log == [1, 12, 0] and serve_flip.phase == "play"
}

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    launched = update(init(0), 1, "launch 9")
    paused = update(launched, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":50,\"now\":50}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":50,\"now\":100}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.tick == paused.tick
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.tick == resumed.tick + 1
}

# Genuine in-loop endless escalation: crossing target advances table 1 -> 2 preserving score & balls_left with faster tick tempo.
expect {
    em = update(update(init(0), 1, "endless"), 1, "launch 9")
    near_win = { ..em, score: em.target, balls_left: 3 }
    table2 = act(near_win, 0)
    table2.phase == "play"
    and table2.table == 2
    and table2.score >= em.target
    and table2.balls_left >= 3
    and table2.target > em.target
    and table_tick_ms(table2) < table_tick_ms(em)
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:100 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = init(1)
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Regression (P4-I2): endless_mode & difficulty persist across snapshot/restore, and difficulty scales tick tempo.
expect {
    em = update(update(update(init(0), 1, "difficulty hard"), 1, "endless"), 1, "launch 9")
    restored = restore(snapshot(em))
    restored.endless_mode
        and restored.difficulty == "hard"
        and restored.tick == em.tick
        and table_tick_ms(em) < table_tick_ms(update(init(0), 1, "launch 9"))
}

# Regression (P4-I3): sending "endless" after winning escalates cleanly to table 2 and round-trips through restore(snapshot(m)).
expect {
    won1 = { ..init(3), phase: "won", score: 2600, difficulty: "hard" }
    after_endless = update(won1, 1, "endless")
    restored = restore(snapshot(after_endless))
    after_endless.phase == "serve"
        and after_endless.table == 2
        and after_endless.endless_mode
        and restored.phase == "serve"
        and restored.table == 2
        and restored.endless_mode
        and restored.difficulty == "hard"
        and restored.seed == after_endless.seed
}

