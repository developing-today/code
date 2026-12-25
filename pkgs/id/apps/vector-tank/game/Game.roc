import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList

## Vector Tank: a first-person wireframe tank duel in a walled arena.
##
## The arena is 4000 units square, with up to eight square blocks laid out
## by the seed. You drive one tank against three; one shell kills an enemy,
## and you can take three. Headings come in 32 steps; heading 0 points east
## and each step to the right turns clockwise on the radar.
##
## Every action is one tick, and the host clock ticks while you wait. In a
## tick, in order:
##
## 1. You act: turn a step, move 50 units forward or back (if the way is
##    clear of walls, blocks and tanks), fire (eight ticks to reload) or wait.
## 2. Each enemy, in turn: if you are within 2500 units and nothing blocks
##    the line between you, it attacks. It fires if it is within one step of
##    aiming at you and loaded (14 ticks to reload), turns a step toward you,
##    and on even ticks closes in while farther than 1200 units and nearly
##    aimed. Otherwise it patrols: every 16 ticks (tick 8, 24, ...) it turns
##    to face you, and on other even ticks drives forward, turning four steps
##    right when blocked.
## 3. Shells, oldest first, fly 150 units in three hops of 50, ending at a
##    wall or block or on the first tank they come within 90 units of (never
##    the tank that fired). Shells last 16 ticks.
## 4. Reloads count down.
##
## You win by destroying all three enemies (100 points each) and lose when
## your hits run out.

Tank : { id : U64, x : I64, y : I64, h : U64, hp : U64, reload : U64, attack : Bool }

Shell : { id : U64, x : I64, y : I64, h : U64, owner : U64, life : U64 }

Block : { cx : I64, cy : I64, half : I64 }

Model : {
    seed : U64,
    tick : U64,
    blocks : List(Block),
    player : Tank,
    enemies : List(Tank),
    shells : List(Shell),
    next_shell : U64,
    score : U64,
    phase : Str,
    log : List(U64),
    round : U64,
    paused : Bool,
    show_help : Bool,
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

## ---- the arena -----------------------------------------------------------------

arena : I64
arena = 4000

radius : I64
radius = 80

headings : U64
headings = 32

## Actions, as logged for replay.
forward : U64
forward = 0

back : U64
back = 1

turn_left : U64
turn_left = 2

turn_right : U64
turn_right = 3

fire_shell : U64
fire_shell = 4

wait : U64
wait = 5

## Continue after a win into the next, harder round.
continue_round : U64
continue_round = 6

## Snap turns: four heading steps (45 degrees) in one tick. A plain
## turn is 1/32 of a circle per 200 ms tick, so a full turn took
## 6.4 seconds — unplayable in a duel.
snap_left : U64
snap_left = 7

snap_right : U64
snap_right = 8

## cos and sin of each heading times 1024, and one 50-unit hop.
cos_table : List(I64)
cos_table = [1024, 1004, 946, 851, 724, 569, 392, 200, 0, -200, -392, -569, -724, -851, -946, -1004, -1024, -1004, -946, -851, -724, -569, -392, -200, 0, 200, 392, 569, 724, 851, 946, 1004]

sin_table : List(I64)
sin_table = [0, 200, 392, 569, 724, 851, 946, 1004, 1024, 1004, 946, 851, 724, 569, 392, 200, 0, -200, -392, -569, -724, -851, -946, -1004, -1024, -1004, -946, -851, -724, -569, -392, -200]

step_x : List(I64)
step_x = [50, 49, 46, 42, 35, 28, 19, 10, 0, -10, -19, -28, -35, -42, -46, -49, -50, -49, -46, -42, -35, -28, -19, -10, 0, 10, 19, 28, 35, 42, 46, 49]

step_y : List(I64)
step_y = [0, 10, 19, 28, 35, 42, 46, 49, 50, 49, 46, 42, 35, 28, 19, 10, 0, -10, -19, -28, -35, -42, -46, -49, -50, -49, -46, -42, -35, -28, -19, -10]

table : List(I64), U64 -> I64
table = |list, h| List.get(list, h) ?? 0

modulus : U64
modulus = 2147483648

lcg : U64 -> U64
lcg = |x| (x % modulus * 1103515245 + 12345) % modulus

roll : U64, U64 -> I64
roll = |seed, i| (lcg(U64.bitwise_xor(lcg(seed % modulus), i)) / 65536).to_i64_wrap()

abs_i : I64 -> I64
abs_i = |v| if v < 0 { 0 - v } else { v }

spawns : List({ x : I64, y : I64, h : U64 })
spawns = [{ x: 2000, y: 3600, h: 24 }, { x: 600, y: 600, h: 8 }, { x: 2000, y: 400, h: 8 }, { x: 3400, y: 600, h: 8 }]

## Up to eight blocks from 100 seeded tries, each kept clear of the spawns
## and of the blocks before it.
blocks_for : U64 -> List(Block)
blocks_for = |seed| List.fold(RocList.range(0, 100), [], |acc, k| {
    cx = 400 + roll(seed, 3 * k) % 3200
    cy = 400 + roll(seed, 3 * k + 1) % 3200
    half = 100 + roll(seed, 3 * k + 2) % 3 * 50
    away = List.all(spawns, |s| abs_i(cx - s.x) > half + 500 or abs_i(cy - s.y) > half + 500)
    apart = List.all(acc, |b| abs_i(cx - b.cx) > half + b.half + 200 or abs_i(cy - b.cy) > half + b.half + 200)
    if List.len(acc) < 8 and away and apart { List.append(acc, { cx: cx, cy: cy, half: half }) } else { acc }
})

init : U64 -> Model
init = |seed| {
    tanks = List.map_with_index(spawns, |s, i| { id: i, x: s.x, y: s.y, h: s.h, hp: if i == 0 { 3 } else { 1 }, reload: if i == 0 { 0 } else { 2 + 4 * i }, attack: Bool.False })
    player = List.first(tanks) ?? { id: 0, x: 2000, y: 3600, h: 24, hp: 3, reload: 0, attack: Bool.False }
    { seed: seed, tick: 0, blocks: blocks_for(seed), player: player, enemies: List.drop_first(tanks, 1), shells: [], next_shell: 0, score: 0, phase: "play", log: [], round: 1, paused: Bool.False, show_help: Bool.False }
}

## ---- geometry ------------------------------------------------------------------

in_block : Model, I64, I64, I64 -> Bool
in_block = |m, x, y, pad| List.any(m.blocks, |b| abs_i(x - b.cx) <= b.half + pad and abs_i(y - b.cy) <= b.half + pad)

tanks_of : Model -> List(Tank)
tanks_of = |m| List.concat([m.player], m.enemies)

## Whether tank `id` may stand at (x, y).
room : Model, U64, I64, I64 -> Bool
room = |m, id, x, y| {
    inside = x >= radius and y >= radius and x <= arena - radius and y <= arena - radius
    inside and !(in_block(m, x, y, radius)) and List.all(tanks_of(m), |o| o.id == id or (o.x - x) * (o.x - x) + (o.y - y) * (o.y - y) >= 4 * radius * radius)
}

## The tank one hop forward (sign 1) or back (-1), and whether it moved.
hop : Model, Tank, I64 -> { tank : Tank, moved : Bool }
hop = |m, t, sign| {
    nx = t.x + sign * table(step_x, t.h)
    ny = t.y + sign * table(step_y, t.h)
    if room(m, t.id, nx, ny) { { tank: { ..t, x: nx, y: ny }, moved: Bool.True } } else { { tank: t, moved: Bool.False } }
}

## The heading that points most nearly along (dx, dy); the first wins ties.
bearing : I64, I64 -> U64
bearing = |dx, dy| {
    best = List.fold(RocList.range(0, headings), { h: 0, v: 0, any: Bool.False }, |b, k| {
        v = dx * table(cos_table, k) + dy * table(sin_table, k)
        if !b.any or v > b.v { { h: k, v: v, any: Bool.True } } else { b }
    })
    best.h
}

turn_toward : U64, U64 -> U64
turn_toward = |h, want| {
    d = (want + headings - h) % headings
    if d == 0 { h } else if d <= 16 { (h + 1) % headings } else { (h + headings - 1) % headings }
}

apart_by : U64, U64 -> U64
apart_by = |a, b| {
    d = (a + headings - b) % headings
    if d < headings - d { d } else { headings - d }
}

## Nothing blocks the straight line between two points (31 samples).
clear : Model, I64, I64, I64, I64 -> Bool
clear = |m, ax, ay, bx, by| List.all(RocList.range(1, 32), |k| {
    i = k.to_i64_wrap()
    !(in_block(m, (ax * (32 - i) + bx * i) / 32, (ay * (32 - i) + by * i) / 32, 0))
})

## ---- the tick ------------------------------------------------------------------

set_enemy : Model, Tank -> Model
set_enemy = |m, e| { ..m, enemies: List.map(m.enemies, |o| if o.id == e.id { e } else { o }) }

set_tank : Model, Tank -> Model
set_tank = |m, t| if t.id == 0 { { ..m, player: t } } else { set_enemy(m, t) }

fire : Model, Tank -> Model
fire = |m, t| {
    shell = { id: m.next_shell, x: t.x + 2 * table(step_x, t.h), y: t.y + 2 * table(step_y, t.h), h: t.h, owner: t.id, life: 16 }
    { ..m, shells: List.append(m.shells, shell), next_shell: m.next_shell + 1 }
}

## Deal the next round: fresh blocks, repaired player (max five hits),
## tougher tanks (an extra hit per round past the first, capped at
## three), a fourth tank from round 3, and faster enemy reloads.
next_round : Model -> Model
next_round = |m0| {
    round = m0.round + 1
    hp = if round >= 3 { 3 } else { round }
    spots = if round >= 3 {
        List.append(spawns, { x: 600, y: 3400, h: 8 })
    } else {
        spawns
    }
    tanks = List.map_with_index(spots, |sp, i| {
        id: i,
        x: sp.x,
        y: sp.y,
        h: sp.h,
        hp: if i == 0 { if m0.player.hp < 5 { m0.player.hp + 1 } else { m0.player.hp } } else { hp },
        reload: if i == 0 { 0 } else { 2 + 4 * i },
        attack: Bool.False,
    })
    player = List.first(tanks) ?? m0.player
    {
        ..m0,
        round,
        blocks: blocks_for(m0.seed + round * 7919),
        player,
        enemies: List.drop_first(tanks, 1),
        shells: [],
        phase: "play",
        log: List.append(m0.log, continue_round),
        paused: Bool.False,
        show_help: Bool.False,
    }
}

act : Model, U64 -> Model
act = |m0, action| {
    t = m0.tick
    m1 = { ..m0, log: List.append(m0.log, action), show_help: Bool.False }
    p = m1.player
    m2 =
        if action == turn_left {
            { ..m1, player: { ..p, h: (p.h + headings - 1) % headings } }
        } else if action == turn_right {
            { ..m1, player: { ..p, h: (p.h + 1) % headings } }
        } else if action == snap_left {
            { ..m1, player: { ..p, h: (p.h + headings - 4) % headings } }
        } else if action == snap_right {
            { ..m1, player: { ..p, h: (p.h + 4) % headings } }
        } else if action == forward {
            { ..m1, player: hop(m1, p, 1).tank }
        } else if action == back {
            { ..m1, player: hop(m1, p, -1).tank }
        } else if action == fire_shell and p.reload == 0 {
            fired = fire(m1, p)
            { ..fired, player: { ..p, reload: 8 } }
        } else {
            m1
        }
    m3 = List.fold(List.map(m2.enemies, |e| e.id), m2, |m, id| enemy_turn(m, id, t))
    m4 = List.fold(List.map(m3.shells, |s| s.id), m3, |m, id| fly(m, id))
    down = |o| if o.reload > 0 { { ..o, reload: o.reload - 1 } } else { o }
    pl = m4.player
    m5 = { ..m4, player: down(pl), enemies: List.map(m4.enemies, down), tick: t + 1 }
    if m5.player.hp == 0 {
        { ..m5, phase: "lost" }
    } else if List.is_empty(m5.enemies) {
        { ..m5, phase: "won" }
    } else {
        m5
    }
}

enemy_turn : Model, U64, U64 -> Model
enemy_turn = |m, id, t| match List.first(List.keep_if(m.enemies, |o| o.id == id)) {
    Err(_) => m
    Ok(e0) => {
        p = m.player
        dx = p.x - e0.x
        dy = p.y - e0.y
        d2 = dx * dx + dy * dy
        sees = d2 <= 2500 * 2500 and clear(m, e0.x, e0.y, p.x, p.y)
        e = { ..e0, attack: sees }
        if sees {
            want = bearing(dx, dy)
            shot = if apart_by(e.h, want) <= 1 and e.reload == 0 { { m: fire(m, e), reload: if m.round >= 4 { 8 } else { 16 - 2 * m.round } } } else { { m: m, reload: e.reload } }
            turned = { ..e, reload: shot.reload, h: turn_toward(e.h, want) }
            if t % 2 == 0 and d2 > 1200 * 1200 and apart_by(turned.h, want) <= 2 {
                set_enemy(shot.m, hop(shot.m, turned, 1).tank)
            } else {
                set_enemy(shot.m, turned)
            }
        } else if t % 16 == 8 {
            set_enemy(m, { ..e, h: bearing(dx, dy) })
        } else if t % 2 == 0 {
            moved = hop(m, e, 1)
            if moved.moved { set_enemy(m, moved.tank) } else { set_enemy(m, { ..e, h: (e.h + 4) % headings }) }
        } else {
            set_enemy(m, e)
        }
    }
}

## One shell's flight this tick: three hops, stopping at a wall, a block or
## the first tank it reaches.
fly : Model, U64 -> Model
fly = |m, id| match List.first(List.keep_if(m.shells, |s| s.id == id)) {
    Err(_) => m
    Ok(s0) => {
        flight = List.fold(RocList.range(0, 3), { m: m, s: s0, gone: Bool.False }, |acc, _k| {
            if acc.gone {
                acc
            } else {
                prev = acc.s
                s = { ..prev, x: prev.x + table(step_x, prev.h), y: prev.y + table(step_y, prev.h) }
                if s.x < 0 or s.y < 0 or s.x > arena or s.y > arena or in_block(acc.m, s.x, s.y, 0) {
                    { m: acc.m, s: s, gone: Bool.True }
                } else {
                    struck = List.keep_if(tanks_of(acc.m), |o| o.id != s.owner and o.hp > 0 and (o.x - s.x) * (o.x - s.x) + (o.y - s.y) * (o.y - s.y) <= 8100)
                    match List.first(struck) {
                        Ok(o) => { m: hit(acc.m, o, s.owner), s: s, gone: Bool.True }
                        Err(_) => { m: acc.m, s: s, gone: Bool.False }
                    }
                }
            }
        })
        left = flight.s.life - 1
        fm = flight.m
        if flight.gone or left == 0 {
            { ..fm, shells: List.keep_if(fm.shells, |o| o.id != id) }
        } else {
            sh = flight.s
            { ..fm, shells: List.map(fm.shells, |o| if o.id == id { { ..sh, life: left } } else { o }) }
        }
    }
}

hit : Model, Tank, U64 -> Model
hit = |m, o, owner| {
    hurt = { ..o, hp: o.hp - 1 }
    if o.id != 0 and hurt.hp == 0 {
        { ..m, enemies: List.keep_if(m.enemies, |e| e.id != o.id), score: if owner == 0 { m.score + 100 * m.round } else { m.score } }
    } else {
        set_tank(m, hurt)
    }
}

## ---- input ---------------------------------------------------------------------

action_of : Str -> U64
action_of = |word| {
    if word == "w" or word == "f" or word == "fwd" or word == "forward" or word == "\u(1b)[a" {
        forward
    } else if word == "s" or word == "b" or word == "back" or word == "\u(1b)[b" {
        back
    } else if word == "a" or word == "l" or word == "left" or word == "\u(1b)[d" {
        turn_left
    } else if word == "d" or word == "r" or word == "right" or word == "\u(1b)[c" {
        turn_right
    } else if word == "x" or word == "fire" {
        fire_shell
    } else if word == "q" or word == "snap-left" {
        snap_left
    } else if word == "e" or word == "snap-right" {
        snap_right
    } else if word == "." or word == "wait" {
        wait
    } else {
        99
    }
}

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    if raw == " " and model.phase == "play" and !model.paused {
        act(model, fire_shell)
    } else {
        text = Str.trim(raw)
        if Str.contains(text, "{") {
            update_event(model, text)
        } else {
            args = List.keep_if(Str.split_on(text, " "), |part| part != "")
            command = RocText.lowercase(List.get(args, 0) ?? "")
            count = List.len(args)
            action = action_of(command)
            if count == 1 and (command == "help" or command == "?") {
                { ..model, show_help: !model.show_help }
            } else if count == 1 and command == "pause" and model.phase == "play" {
                { ..model, paused: Bool.True, show_help: Bool.False }
            } else if count == 1 and command == "resume" and model.phase == "play" {
                { ..model, paused: Bool.False, show_help: Bool.False }
            } else if count == 1 and command == "p" and model.phase == "play" {
                { ..model, paused: !model.paused, show_help: Bool.False }
            } else if count == 1 and (command == "c" or command == "continue") and model.phase == "won" {
                next_round(model)
            } else if count == 1 and action != 99 and model.phase == "play" and !model.paused {
                act(model, action)
            } else if count == 1 and command == "restart" and (model.tick > 0 or model.paused) {
                init(model.seed)
            } else if count == 2 and command == "new" {
                match U64.from_str(List.get(args, 1) ?? "") {
                    Ok(seed) => if seed < 1000000 { init(seed) } else { model }
                    Err(_) => model
                }
            } else {
                model
            }
        }
    }
}

## A host tick waits. A click on the view's left third turns left, on its
## right third turns right; in the middle third a click above the horizon
## drives forward, below it backs up and on it fires. A secondary click fires.
update_event : Model, Str -> Model
update_event = |model, raw| match RocJson.decode(raw) {
    Ok(doc) => {
        if model.phase != "play" or model.paused {
            model
        } else if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
            act(model, wait)
        } else {
            tap = Pointer.read(doc)
            button = tap.button
            valid = tap.release
            x = tap.x
            y = tap.y
            if !valid or x >= screen_width or y >= screen_height {
                model
            } else if button == "secondary" {
                act(model, fire_shell)
            } else if button != "primary" {
                model
            } else if x < 14 {
                act(model, turn_left)
            } else if x > 26 {
                act(model, turn_right)
            } else if y < horizon {
                act(model, forward)
            } else if y > horizon {
                act(model, back)
            } else {
                act(model, fire_shell)
            }
        }
    }
    Err(_) => model
}

## ---- the view ------------------------------------------------------------------

screen_width : U64
screen_width = 41

screen_height : U64
screen_height = 13

horizon : U64
horizon = 6

## Posts every 500 units along the arena walls.
posts : List({ x : I64, y : I64 })
posts = [
    { x: 0, y: 0 },
    { x: 500, y: 0 },
    { x: 1000, y: 0 },
    { x: 1500, y: 0 },
    { x: 2000, y: 0 },
    { x: 2500, y: 0 },
    { x: 3000, y: 0 },
    { x: 3500, y: 0 },
    { x: 4000, y: 0 },
    { x: 0, y: 4000 },
    { x: 500, y: 4000 },
    { x: 1000, y: 4000 },
    { x: 1500, y: 4000 },
    { x: 2000, y: 4000 },
    { x: 2500, y: 4000 },
    { x: 3000, y: 4000 },
    { x: 3500, y: 4000 },
    { x: 4000, y: 4000 },
    { x: 0, y: 500 },
    { x: 0, y: 1000 },
    { x: 0, y: 1500 },
    { x: 0, y: 2000 },
    { x: 0, y: 2500 },
    { x: 0, y: 3000 },
    { x: 0, y: 3500 },
    { x: 4000, y: 500 },
    { x: 4000, y: 1000 },
    { x: 4000, y: 1500 },
    { x: 4000, y: 2000 },
    { x: 4000, y: 2500 },
    { x: 4000, y: 3000 },
    { x: 4000, y: 3500 },
]

Mark : { x : I64, y : I64, glyph : Str, kind : U64 }

## A point in front of the tank: its depth (times 1024), screen column and
## half height in rows.
Seen : { depth : I64, col : U64, half : U64, glyph : Str, kind : U64, order : U64 }

project : Model, Mark, U64 -> List(Seen)
project = |m, mark, order| {
    p = m.player
    dx = mark.x - p.x
    dy = mark.y - p.y
    f = dx * table(cos_table, p.h) + dy * table(sin_table, p.h)
    s = dy * table(cos_table, p.h) - dx * table(sin_table, p.h)
    if f < 100 * 1024 or abs_i(s) > f {
        []
    } else {
        off = (abs_i(s) * 20 / f).to_u64_wrap()
        col = if s >= 0 { 20 + off } else { 20 - off }
        tall = (1200 * 1024 / f).to_u64_wrap()
        [{ depth: f, col: col, half: if tall > horizon { horizon } else { tall }, glyph: mark.glyph, kind: mark.kind, order: order }]
    }
}

## The first-person view: block corners as posts of `|`, wall posts as `:`,
## enemies as their number and shells as `*`. Each cell shows the nearest
## mark covering it; between marks at the same depth, the later one.

far : I64
far = 1000000000000
screen : Model -> List(Str)
screen = |m| {
    corners = flatten(List.map(m.blocks, |b| [
        { x: b.cx - b.half, y: b.cy - b.half, glyph: "|", kind: 0 },
        { x: b.cx + b.half, y: b.cy - b.half, glyph: "|", kind: 0 },
        { x: b.cx + b.half, y: b.cy + b.half, glyph: "|", kind: 0 },
        { x: b.cx - b.half, y: b.cy + b.half, glyph: "|", kind: 0 },
    ]))
    walls = List.map(posts, |q| { x: q.x, y: q.y, glyph: ":", kind: 1 })
    foes = List.map(m.enemies, |e| { x: e.x, y: e.y, glyph: e.id.to_str(), kind: 2 })
    shots = List.map(m.shells, |s| { x: s.x, y: s.y, glyph: "*", kind: 3 })
    marks = List.concat(List.concat(corners, walls), List.concat(foes, shots))
    seen = flatten(List.map_with_index(marks, |mark, i| project(m, mark, i)))
    blank = List.map(RocList.range(0, screen_width * screen_height), |i| { glyph: if i / screen_width == horizon { "-" } else { " " }, depth: far })
    drawn = List.fold(seen, blank, |cells, v| {
        span =
            if v.kind == 0 {
                { lo: horizon - v.half, hi: horizon + v.half }
            } else if v.kind == 1 {
                { lo: horizon - v.half / 3, hi: horizon }
            } else if v.kind == 2 {
                { lo: horizon - v.half / 2, hi: horizon + v.half / 2 }
            } else {
                { lo: horizon, hi: horizon }
            }
        List.fold(RocList.range(span.lo, span.hi + 1), cells, |c, r| {
            i = r * screen_width + v.col
            match List.get(c, i) {
                Ok(old) => if v.depth <= old.depth { set_cell(c, i, { glyph: v.glyph, depth: v.depth }) } else { c }
                Err(_) => c
            }
        })
    })
    glyphs = List.map(drawn, |c| c.glyph)
    List.map(RocList.range(0, screen_height), |r| Str.join_with(List.sublist(glyphs, { start: r * screen_width, len: screen_width }), ""))
}

## The radar: 16 by 16 cells of 250 units, north up.
radar : Model -> List(Str)
radar = |m| {
    cell = |v| (v / 250).to_u64_wrap()
    base = List.map(RocList.range(0, 256), |i| {
        cx = (i % 16).to_i64_wrap() * 250 + 125
        cy = (i / 16).to_i64_wrap() * 250 + 125
        if in_block(m, cx, cy, 0) { "#" } else { "." }
    })
    shots = List.fold(m.shells, base, |c, s| if s.x < arena and s.y < arena { set_str(c, cell(s.y) * 16 + cell(s.x), "*") } else { c })
    foes = List.fold(m.enemies, shots, |c, e| set_str(c, cell(e.y) * 16 + cell(e.x), e.id.to_str()))
    p = m.player
    drawn = set_str(foes, cell(p.y) * 16 + cell(p.x), "@")
    List.map(RocList.range(0, 16), |r| Str.join_with(List.sublist(drawn, { start: r * 16, len: 16 }), ""))
}

view : Model -> Str
view = |m| {
    p = m.player
    paused_tag = if m.paused { "  PAUSED" } else { "" }
    head = "VECTOR TANK seed=${m.seed.to_str()} round ${m.round.to_str()} - ${m.phase}${paused_tag}, score ${m.score.to_str()}, hits left ${p.hp.to_str()}, enemies ${List.len(m.enemies).to_str()}, tick ${m.tick.to_str()}, heading ${p.h.to_str()}/32, reload ${p.reload.to_str()}"
    edge = "+${Str.join_with(List.repeat("-", screen_width), "")}+"
    help =
        if m.show_help { "Controls: w/s drive, a/d turn, q/e snap-turn 45deg, x/space fire, p/pause freeze clock, . wait, restart, new <seed> (? closes help)" }
        else if m.paused { "PAUSED - p/pause resume, restart, new <seed>, ? help" }
        else if m.phase == "play" { "Controls: w forward, s back, a/d turn, q/e snap-turn 45deg, x fire, p pause, . wait, ? help, restart, new <seed>" }
        else if m.phase == "won" { "Controls: c continue to next round, ? help, restart, new <seed>" }
        else { "Controls: restart, new <seed>, ? help" }
    body = List.map(screen(m), |row| "|${row}|")
    Str.join_with(List.concat(List.concat(List.concat([head, edge], body), [edge, "radar:"]), List.append(radar(m), help)), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |m| if m.phase == "play" and !m.paused { "{\"v\":1,\"subscribe\":[\"time.tick:200\"],\"requests\":[]}" } else { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" }

## ---- records, snapshot and restore ---------------------------------------------

num : I64 -> RocJson
num = |n| RocJson.Number(n.to_str())

unum : U64 -> RocJson
unum = |n| RocJson.Number(n.to_str())

tank_json : Tank -> RocJson
tank_json = |t| RocJson.Array([unum(t.id), num(t.x), num(t.y), unum(t.h), unum(t.hp), unum(t.reload), unum(if t.attack { 1 } else { 0 })])

outcome : Model -> Str
outcome = |m| if m.phase == "won" { "won" } else if m.phase == "lost" { "lost" } else { "in_progress" }

records : Model -> Str
records = |m| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("vector-tank") },
        { key: "seed", value: unum(m.seed) },
        { key: "tick", value: unum(m.tick) },
        { key: "phase", value: RocJson.String(m.phase) },
        { key: "paused", value: RocJson.Bool(m.paused) },
        { key: "score", value: unum(m.score) },
        { key: "round", value: unum(m.round) },
        { key: "tank", value: tank_json(m.player) },
        { key: "enemies", value: RocJson.Array(List.map(m.enemies, tank_json)) },
        { key: "shells", value: RocJson.Array(List.map(m.shells, |s| RocJson.Array([unum(s.id), num(s.x), num(s.y), unum(s.h), unum(s.owner), unum(s.life)]))) },
        { key: "blocks", value: RocJson.Array(List.map(m.blocks, |b| RocJson.Array([num(b.cx), num(b.cy), num(b.half)]))) },
        { key: "screen", value: RocJson.from_strings(screen(m)) },
        { key: "radar", value: RocJson.from_strings(radar(m)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("vector-tank") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("tank")]) },
                { key: "score", value: unum(m.score) },
                { key: "outcome", value: RocJson.String(outcome(m)) },
                { key: "summary", value: RocJson.String("round ${m.round.to_str()}, score ${m.score.to_str()}, ${List.len(m.enemies).to_str()} enemies left, ${m.player.hp.to_str()} hits left (${m.phase})") },
            ]),
        },
    ]),
    "{}",
)

## A snapshot is the seed and the actions as digits; restore replays them.
snapshot : Model -> Str
snapshot = |m| {
    base = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: unum(m.seed) },
        { key: "actions", value: RocJson.String(Str.join_with(List.map(m.log, |a| a.to_str()), "")) },
        { key: "tick", value: unum(m.tick) },
        { key: "score", value: unum(m.score) },
    ]
    fields = if m.paused { List.append(base, { key: "paused", value: RocJson.Bool(Bool.True) }) } else { base }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        ok = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed")
        paused_ok = !RocJson.has_key(doc, "paused") or match RocJson.get_bool(doc, "paused") {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        is_paused = RocJson.get_bool_or(doc, "paused", Bool.False)
        replayed = if ok and paused_ok { replay(RocJson.get_number_u64_or(doc, "seed", 0), RocJson.get_string_or(doc, "actions", "")) } else { Err(Bad) }
        match replayed {
            Ok(m) =>
                if m.tick == RocJson.get_number_u64_or(doc, "tick", 0)
                    and m.score == RocJson.get_number_u64_or(doc, "score", 0)
                    and (!is_paused or m.phase == "play")
                {
                    { ..m, paused: is_paused }
                } else {
                    init(0)
                }
            Err(_) => init(0)
        }
    }
    Err(_) => init(0)
}

## Plays a string of action digits from a fresh game; Err if a character is
## not an action or the game ended before the actions ran out.
replay : U64, Str -> Try(Model, [Bad])
replay = |seed, digits| List.fold(Str.to_utf8(digits), Ok(init(seed)), |acc, b| {
    match acc {
        Ok(m) =>
            if m.phase == "won" and b == 54 { Ok(next_round(m)) }
            else if m.phase == "play" and b >= 48 and b <= 56 { Ok(act(m, b.to_u64() - 48)) }
            else { Err(Bad) }
        Err(e) => Err(e)
    }
})

## ---- helpers -------------------------------------------------------------------

flatten : List(List(a)) -> List(a)
flatten = |lists| List.fold(lists, [], |acc, l| List.concat(acc, l))

set_cell : List({ glyph : Str, depth : I64 }), U64, { glyph : Str, depth : I64 } -> List({ glyph : Str, depth : I64 })
set_cell = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

set_str : List(Str), U64, Str -> List(Str)
set_str = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}


## ---- deterministic test oracle -------------------------------------------------

run : U64, Str -> Model
run = |seed, digits| match replay(seed, digits) {
    Ok(m) => m
    Err(_) => init(999999)
}

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

## Runs by the reference bot: three wins and a loss.
bot_runs : List({ seed : U64, actions : Str, phase : Str, score : U64, hp : U64 })
bot_runs = [
    { seed: 0, actions: "45555555455555554555555545555555000000000000000000000000300000003000000003333455552222222222000200032232323232323232323232323232323232322323232323232323232323232323232323223232323223232323232232322222245", phase: "won", score: 300, hp: 1 },
    { seed: 5, actions: "0000000003333032323232323232323232323232323232323232323232323232323233323232323232323323232322323232323232323232222222323232232323222222433333333332222323232322323222224333333232222224", phase: "won", score: 300, hp: 1 },
    { seed: 9, actions: "0000000000033333232323232323232323232323232323232323232323232323232222323232323232323232323323232323232323232322323223232323232323232322323232222224533333333332222323223232323222222450333333333232232232323232323232322323232222224", phase: "won", score: 300, hp: 2 },
    { seed: 1, actions: "000000000000000000000000000000000002455555200000200022222455555554555", phase: "lost", score: 100, hp: 0 },
]

## Seed 0's blocks, as the reference model lays them out.
expect List.map(init(0).blocks, |b| [b.cx, b.cy, b.half]) == [[2668, 1829, 200], [2738, 1285, 100], [850, 3212, 100], [921, 1799, 200], [2707, 2637, 200], [3546, 1325, 200], [1741, 1670, 150], [1267, 428, 100]]

## No seed's blocks overlap a spawn or each other.
expect List.all(RocList.range(0, 40), |seed| {
    m = init(seed)
    List.all(tanks_of(m), |t| room(m, t.id, t.x, t.y))
})

expect bearing(1, 0) == 0 and bearing(0, 1) == 8 and bearing(-5, 0) == 16 and bearing(0, -1) == 24 and bearing(100, 100) == 4
expect turn_toward(0, 20) == 31 and turn_toward(0, 16) == 1 and turn_toward(5, 5) == 5 and apart_by(0, 31) == 1 and apart_by(3, 19) == 16
expect clear(init(0), 2668, 1000, 2668, 2600) == Bool.False and clear(init(0), 100, 100, 3900, 100)

## The opening view from seed 0: the three enemies ahead, blocks around them.
expect screen(init(0)) == [
    "                                         ",
    "                                         ",
    "                                         ",
    "                                         ",
    "                                         ",
    "                            |    | |     ",
    "-:---|--|:|1|--|||:|2-:-|||||3|||||||--:-",
    "                            |    | |     ",
    "                                         ",
    "                                         ",
    "                                         ",
    "                                         ",
    "                                         ",
]
expect List.get(radar(init(0)), 14) == Ok("........@.......") and List.get(radar(init(0)), 1) == Ok("........2.......")

## Turning four steps left and driving ten hops.
expect screen(run(0, "22220000000000")) == [
    "                                         ",
    "                                         ",
    "                                         ",
    "                                         ",
    "       |                                 ",
    "      ||                              |  ",
    "------||-----:----:-:-|:-|:1|:|--||-|-|--",
    "      ||                              |  ",
    "       |                                 ",
    "                                         ",
    "                                         ",
    "                                         ",
    "                                         ",
]

expect List.all(bot_runs, |r| {
    m = run(r.seed, r.actions)
    m.phase == r.phase and m.score == r.score and m.player.hp == r.hp and m.tick == Str.count_utf8_bytes(r.actions) and Str.contains(records(m), "\"outcome\":\"${r.phase}\"")
})

## A snapshot mid-battle restores to the same game, which plays on the same.
expect {
    m = run(0, "45555555455555554555555545555555000000000000000000")
    again = restore(snapshot(m))
    again == m and records(act(again, fire_shell)) == records(act(m, fire_shell))
}

## Edited snapshots restore a fresh game.
expect {
    m = run(0, "45555555455555554555555545555555000000000000000000")
    good = snapshot(m)
    forged = Str.join_with(Str.split_on(good, "\"tick\":50"), "\"tick\":51")
    bad = Str.join_with(Str.split_on(good, "\"actions\":\""), "\"actions\":\"9")
    restore(good) == m and restore(forged) == init(0) and restore(bad) == init(0)
}
## A browser seeds the game with the clock, so a save must take any seed.
expect {
    m = run(1766560007919, "455")
    m.tick == 3 and restore(snapshot(m)) == m
}

## Words, host ticks and clicks are actions; nothing else is.
expect {
    typed = play(init(0), ["a", "LEFT", "w", "fwd", "x", "fire", ".", "d", "back"])
    typed.log == [2, 2, 0, 0, 4, 4, 5, 3, 1] and typed.player.h == 23 and List.len(typed.shells) == 1
}
expect {
    arrows = play(init(0), ["\u(1b)[D", "\u(1b)[A", " ", "\u(1b)[C", "\u(1b)[B"])
    arrows.log == [2, 0, 4, 3, 1] and arrows.player.h == 24 and List.len(arrows.shells) == 1
}
expect {
    m = play(init(0), [Pointer.click("primary", 3, 2), Pointer.click("primary", 30, 9), Pointer.click("primary", 20, 2), Pointer.click("primary", 20, 9), Pointer.click("primary", 20, 6), Pointer.click("secondary", 0, 0), "{\"v\":1,\"cap\":\"time.tick\"}", Pointer.click("primary", 41, 2), Pointer.click("middle", 20, 6)])
    m.log == [2, 3, 0, 1, 4, 4, 5]
}
expect {
    over = run(1, "000000000000000000000000000000000002455555200000200022222455555554555")
    over.phase == "lost" and update(over, 0, "x") == over and Str.contains(wants(over), "[]") and Str.contains(wants(init(0)), "time.tick")
}
expect play(init(0), ["new 5"]) == init(5) and play(run(5, "00"), ["restart"]) == init(5) and play(init(0), ["dance", "new x", "new 2000000", "restart"]) == init(0)

## Snap turns swing 45 degrees in one tick; continue deals a harder
## round and the snapshot log replays through the win into round 2.
expect {
    snapped = update(init(0), 0, "q")
    snapped.player.h == 20 and update(init(0), 0, "e").player.h == 28
    and update(snapped, 0, "e").player.h == 24
}
expect {
    bot = List.get(bot_runs, 0) ?? { seed: 0, actions: "", phase: "", score: 0, hp: 0 }
    won = match replay(bot.seed, bot.actions) { Ok(m) => m, Err(_) => init(0) }
    cont = update(won, 0, "c")
    won.phase == "won"
    and cont.phase == "play" and cont.round == 2 and List.len(cont.enemies) == 3
    and List.all(cont.enemies, |e| e.hp == 2)
    and cont.player.hp == won.player.hp + 1 and cont.score == won.score
    and restore(snapshot(cont)) == cont
    and Str.contains(view(won), "c continue")
}

# Oracle: pause freezes ticks, host time.tick, actions, and clicks; drops
# time.tick subscription; resumes cleanly; persists in snapshot/restore.
expect {
    active = run(0, "00")
    paused = update(active, 0, "pause")
    resumed = update(paused, 0, "resume")
    toggled = update(resumed, 0, "P")
    untoggled = update(toggled, 0, "p")
    over = run(1, "000000000000000000000000000000000002455555200000200022222455555554555")
    paused_snap = snapshot(paused)
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 0, ".") == paused
        and update(paused, 0, "{\"v\":1,\"cap\":\"time.tick\"}") == paused
        and update(paused, 0, "x") == paused
        and update(paused, 0, " ") == paused
        and Str.contains(wants(paused), "[]")
        and Str.contains(wants(active), "time.tick")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(records(paused), "\"paused\":true")
        and restore(paused_snap) == paused
        and update(paused, 0, "restart") == init(0)
        and update(over, 0, "pause") == over
        and restore(Str.replace_first(snapshot(over), "\"score\":100}", "\"score\":100,\"paused\":true}")) == init(0)
        and restore(Str.replace_first(paused_snap, "\"paused\":true", "\"paused\":false")) == active
        and restore(Str.replace_first(paused_snap, ",\"paused\":true", "")) == active
        and restore(Str.replace_first(paused_snap, "\"paused\":true", "\"paused\":123")) == init(0)
        and restore(Str.replace_first(paused_snap, "\"paused\":true", "\"paused\":\"true\"")) == init(0)
        and restore(Str.replace_first(paused_snap, "\"paused\":true", "\"paused\":null")) == init(0)
}

# Oracle: help toggles without mutating duel state and clears on next action.
expect {
    active = run(0, "0")
    helped = update(active, 0, "help")
    closed = update(helped, 0, "?")
    acted = update(helped, 0, "x")
    helped.show_help
        and helped.tick == active.tick
        and closed == active
        and !acted.show_help
        and acted.tick == active.tick + 1
        and Str.contains(view(helped), "(? closes help)")
        and Str.contains(view(active), "Controls: w forward")
}
