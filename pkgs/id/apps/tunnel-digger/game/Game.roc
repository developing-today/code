import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList

## Tunnel Digger: dig through soil, pump up the burrowers, drop apples.
##
## The field is 16 by 12 cells; row 0 is open ground and the rest is soil.
## Each level hides burrowers (two on level 1, three on level 2, four on
## level 3) in short tunnels, and four apples sit in the soil.
##
## Every action is one tick: a move (which digs), a pump, or a wait. Within
## a tick, in order:
##
## 1. The digger acts. A move turns to face that way and steps unless an
##    apple or an inflated burrower is in the way. A pump reaches up to three
##    open cells ahead and inflates the first burrower it meets; the fourth
##    pump pops it (200 points, plus 50 per three rows of depth).
## 2. Walking into a burrower that is not inflated loses a life.
## 3. Apples, bottom row first and then left to right: an apple with an open
##    cell below it (and the digger not standing there) wobbles for two ticks,
##    then falls one cell per tick, crushing burrowers and the digger. When it
##    lands it breaks; crushing burrowers with one apple scores 500, 1000,
##    2000, 4000 or 8000 for one to five of them.
## 4. On even ticks each burrower that is not inflated steps one cell closer
##    to the digger through open cells, if it can (up, left, down, right
##    breaks ties). Meeting the digger loses a life.
## 5. Every third tick, burrowers that were not pumped this tick deflate by one.
##
## Losing a life sends the digger and the burrowers back to their starts.
## Clearing every burrower moves on to the next level; clearing level 3 wins.
##
## Each level also has a tick clock (240, then 210, then 180 ticks): running
## it out loses a life, so waiting safely on the surface cannot stall a run
## forever. Every command answers in the view's Notice line -- blocked moves,
## missed pumps, unknown words and out-of-range seeds included -- and the
## view always shows the GOAL, a DANGER line, a Hint and a state-aware
## `Buttons: [...]` row whose labels work exactly as typed (case-insensitive,
## bracketed or not, plus word/symbol aliases). Score is finite (kills only),
## so there is nothing to farm; the final grade is S/A/B/C/D by score.

Enemy : { id : U64, x : U64, y : U64, home_x : U64, home_y : U64, inflate : U64 }

Apple : { id : U64, x : U64, y : U64, state : U64, wob : U64, fell : U64, crushed : U64 }

Model : {
    seed : U64,
    level : U64,
    tick : U64,
    soil : List(Bool),
    enemies : List(Enemy),
    apples : List(Apple),
    px : U64,
    py : U64,
    face : U64,
    lives : U64,
    score : U64,
    phase : Str,
    log : List(U64),
    level_tick : U64,
    notice : Str,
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
    stdio_program : { init : U64 -> Model, update : Model, Str -> Model, view : Model -> Str }
    stdio_program = { init, update: |m, line| update(m, 0, line), view }
}

width : U64
width = 16
height : U64
height = 12
start_x : U64
start_x = 8
up : U64
up = 0
down : U64
down = 2

Level : { soil : List(Bool), enemies : List(Enemy), apples : List(Apple) }
Point : { x : U64, y : U64 }
point : U64, U64 -> Point
point = |x, y| { x, y }
cell : U64, U64 -> U64
cell = |x, y| y * width + x

neighbor : U64, U64, U64 -> Try(Point, [Edge])
neighbor = |x, y, d| {
    if d == 0 and y > 0 { Ok(point(x, y - 1)) }
    else if d == 1 and x > 0 { Ok(point(x - 1, y)) }
    else if d == 2 and y + 1 < height { Ok(point(x, y + 1)) }
    else if d == 3 and x + 1 < width { Ok(point(x + 1, y)) }
    else { Err(Edge) }
}

randomize : U64 -> U64
randomize = |v| (((v % 2147483648) * 1103515245) + 12345) % 2147483648
roll : U64, U64, U64 -> U64
roll = |seed, lv, i| randomize(U64.bitwise_xor(randomize(U64.bitwise_xor(randomize(seed), lv)), i)) / 65536

distance : U64, U64 -> U64
distance = |a, b| if a < b { b - a } else { a - b }

soil_solid : List(Bool), U64, U64 -> Bool
soil_solid = |soil, x, y| List.get(soil, cell(x, y)) ?? Bool.True

dir_name : U64 -> Str
dir_name = |d| List.get(["Up", "Left", "Down", "Right"], d) ?? "that way"

## Tick clock per level: later levels have more burrowers and less time.
level_clock : U64 -> U64
level_clock = |lv| if lv == 1 { 240 } else if lv == 2 { 210 } else { 180 }

ticks_left : Model -> U64
ticks_left = |m| if m.level_tick >= level_clock(m.level) { 0 } else { level_clock(m.level) - m.level_tick }

grade_for : U64 -> Str
grade_for = |score| if score >= 3200 { "S" } else if score >= 2600 { "A" } else if score >= 2000 { "B" } else if score >= 1200 { "C" } else { "D" }

nearest_enemy_dist : Model -> U64
nearest_enemy_dist = |m| List.fold(m.enemies, 999, |best, e| {
    d = distance(e.x, m.px) + distance(e.y, m.py)
    if d < best { d } else { best }
})

level_layout : U64, U64 -> Level
level_layout = |seed, lv| {
    soil = List.map(RocList.range(0, width * height), |i| i >= width)
    caves = List.fold(RocList.range(0, lv + 1), { soil, enemies: [] }, |acc, e| {
        r = roll(seed, lv, e)
        y = List.get([9.U64, 5, 7, 3], e) ?? 0
        x0 = r % (width - 5)
        x = x0 + 1 + (r / 128) % 2
        tunnel = List.fold(RocList.range(x0, x0 + 4), acc.soil, |current, tx| set_bool(current, cell(tx, y), Bool.False))
        { soil: tunnel, enemies: List.append(acc.enemies, { id: e, x, y, home_x: x, home_y: y, inflate: 0 }) }
    })
    apples = List.fold(RocList.range(0, 200), [], |acc, k| {
        r = roll(seed, lv, 100 + k)
        x = r % width
        y = 2 + (r / 16) % 7
        if List.len(acc) < 4 and soil_solid(caves.soil, x, y) and soil_solid(caves.soil, x, y + 1) and
            soil_solid(caves.soil, x, y - 1) and List.all(acc, |a| distance(a.x, x) + distance(a.y, y) > 1) {
            List.append(acc, { id: List.len(acc), x, y, state: 0, wob: 0, fell: 0, crushed: 0 })
        } else { acc }
    })
    { soil: caves.soil, enemies: caves.enemies, apples }
}

init : U64 -> Model
init = |seed| {
    safe = seed % 1000000
    map = level_layout(safe, 1)
    { seed: safe, level: 1, tick: 0, soil: map.soil, enemies: map.enemies, apples: map.apples,
      px: start_x, py: 0, face: down, lives: 3, score: 0, phase: "play", log: [],
      level_tick: 0, notice: "Dig toward a burrower, get within 3 open cells in a straight line, then Pump four times." }
}

apple_at : Model, U64, U64 -> Bool
apple_at = |m, x, y| List.any(m.apples, |a| a.x == x and a.y == y)
enemy_at : Model, U64, U64 -> Bool
enemy_at = |m, x, y| List.any(m.enemies, |e| e.x == x and e.y == y)
caught : Model -> Bool
caught = |m| List.any(m.enemies, |e| e.x == m.px and e.y == m.py and e.inflate == 0)

die : Model -> Model
die = |m| {
    lives = if m.lives == 0 { 0 } else { m.lives - 1 }
    { ..m, lives, px: start_x, py: 0, face: down, level_tick: 0, phase: if lives == 0 { "over" } else { m.phase },
      enemies: List.map(m.enemies, |e| { ..e, x: e.home_x, y: e.home_y, inflate: 0 }) }
}

pump_target : Model, U64, U64, U64 -> Try(Enemy, [NoHit])
pump_target = |m, x, y, remaining| {
    if remaining == 0 { Err(NoHit) }
    else { match neighbor(x, y, m.face) {
        Err(_) => Err(NoHit)
        Ok(p) => if soil_solid(m.soil, p.x, p.y) or apple_at(m, p.x, p.y) {
            Err(NoHit)
        } else {
            match List.get(List.keep_if(m.enemies, |e| e.x == p.x and e.y == p.y), 0) {
                Ok(hit) => Ok(hit)
                Err(_) => pump_target(m, p.x, p.y, remaining - 1)
            }
        }
    } }
}

hint_text : Model -> Str
hint_text = |m| {
    if m.phase == "won" { "Hint: press [Next] for a new field, or [Reset] to replay seed ${m.seed.to_str()} for a better grade." }
    else if m.phase == "over" { "Hint: press [Reset] to retry seed ${m.seed.to_str()}, or [Next] for a new field." }
    else {
        match pump_target(m, m.px, m.py, 3) {
            Ok(hit) => "Hint: Pump now -- a burrower is in range ahead at inflate ${hit.inflate.to_str()}/3; ${(4 - hit.inflate).to_str()} more pump(s) pop it. Keep pumping: unpumped burrowers deflate every 3rd tick."
            Err(_) => match List.get(m.enemies, 0) {
                Err(_) => "Hint: no burrowers left on this level."
                Ok(first) => {
                    near = List.fold(m.enemies, { x: first.x, y: first.y, d: distance(first.x, m.px) + distance(first.y, m.py) }, |best, e| {
                        d = distance(e.x, m.px) + distance(e.y, m.py)
                        if d < best.d { { x: e.x, y: e.y, d } } else { best }
                    })
                    dir = if near.x > m.px and distance(near.x, m.px) >= distance(near.y, m.py) { "Right" }
                        else if near.x < m.px and distance(near.x, m.px) >= distance(near.y, m.py) { "Left" }
                        else if near.y > m.py { "Down" } else { "Up" }
                    "Hint: dig ${dir} toward the nearest burrower (${near.d.to_str()} cells away); line up within 3 open cells and Pump x4, or dig under an apple and step aside to drop it for 500+."
                }
            }
        }
    }
}

player_action : Model, U64 -> { model : Model, pumped : U64, notice : Str }
player_action = |m, action| {
    if action < 4 {
        turned = { ..m, face: action }
        match neighbor(m.px, m.py, action) {
            Err(_) => { model: turned, pumped: 999, notice: "Blocked: the field edge is ${dir_name(action)} -- you turned that way and the tick passed." }
            Ok(p) => if apple_at(m, p.x, p.y) {
                { model: turned, pumped: 999, notice: "Blocked: an apple is ${dir_name(action)} and cannot be dug through -- dig under it and step aside to drop it. Tick passed." }
            } else if List.any(m.enemies, |e| e.x == p.x and e.y == p.y and e.inflate > 0) {
                { model: turned, pumped: 999, notice: "Blocked: an inflated burrower is ${dir_name(action)} -- Pump it instead of walking into it. Tick passed." }
            } else {
                dug = soil_solid(m.soil, p.x, p.y)
                { model: { ..turned, px: p.x, py: p.y, soil: set_bool(m.soil, cell(p.x, p.y), Bool.False) }, pumped: 999,
                  notice: if dug { "Dug ${dir_name(action)}." } else { "Stepped ${dir_name(action)}." } }
            }
        }
    } else if action == 4 {
        match pump_target(m, m.px, m.py, 3) {
            Err(_) => { model: m, pumped: 999, notice: "Pump missed: no burrower within 3 open cells ${dir_name(m.face)} (soil and apples block the pump). Tick passed." }
            Ok(hit) => if hit.inflate == 3 {
                points = 200 + 50 * (hit.y / 3)
                { model: { ..m, enemies: List.keep_if(m.enemies, |e| e.id != hit.id), score: m.score + points }, pumped: hit.id,
                  notice: "Popped a burrower for +${points.to_str()} points!" }
            } else {
                { model: { ..m, enemies: List.map(m.enemies, |e| if e.id == hit.id { { ..e, inflate: e.inflate + 1 } } else { e }) }, pumped: hit.id,
                  notice: "Pumped a burrower to inflate ${(hit.inflate + 1).to_str()}/3 -- ${(3 - hit.inflate).to_str()} more pump(s) pop it; do not let it deflate." }
            }
        }
    } else if action == 5 {
        { model: m, pumped: 999, notice: "Waited a tick." }
    } else { { model: m, pumped: 999, notice: "Unknown action -- no tick used. Try the Buttons row." } }
}

replace_apple : Model, Apple -> Model
replace_apple = |m, next| { ..m, apples: List.map(m.apples, |a| if a.id == next.id { next } else { a }) }
remove_apple : Model, Apple, U64 -> Model
remove_apple = |m, apple, bonus| { ..m, apples: List.keep_if(m.apples, |a| a.id != apple.id), score: m.score + bonus }
bonus_for : U64 -> U64
bonus_for = |n| List.get([0.U64, 500, 1000, 2000, 4000, 8000], if n > 5 { 5 } else { n }) ?? 0

apple_tick : Model, Apple -> { model : Model, killed : Bool }
apple_tick = |m, a| {
    by = a.y + 1
    clear = by < height and !soil_solid(m.soil, a.x, by) and !apple_at(m, a.x, by)
    player = m.px == a.x and m.py == by
    if a.state == 0 {
        { model: if clear and !player { replace_apple(m, { ..a, state: 1, wob: 2 }) } else { m }, killed: Bool.False }
    } else if a.state == 1 {
        { model: replace_apple(m, { ..a, wob: a.wob - 1, state: if a.wob == 1 { 2 } else { 1 } }), killed: Bool.False }
    } else if clear {
        left = List.keep_if(m.enemies, |e| e.x != a.x or e.y != by)
        moved = { ..a, y: by, fell: a.fell + 1, crushed: a.crushed + List.len(m.enemies) - List.len(left) }
        next = { ..m, enemies: left }
        { model: if player { remove_apple(next, moved, bonus_for(moved.crushed)) } else { replace_apple(next, moved) }, killed: player }
    } else {
        { model: remove_apple(m, a, if a.fell > 0 { bonus_for(a.crushed) } else { 0 }), killed: Bool.False }
    }
}

apples_stage : Model -> { model : Model, killed : Bool }
apples_stage = |m| {
    order = List.fold(RocList.range(0, height), [], |all, row| {
        y = height - 1 - row
        List.fold(RocList.range(0, width), all, |acc, x|
            List.concat(acc, List.keep_if(m.apples, |a| a.x == x and a.y == y)))
    })
    List.fold(order, { model: m, killed: Bool.False }, |acc, a| if acc.killed { acc } else { apple_tick(acc.model, a) })
}

Dist : { values : List(U64), queue : List(Point) }
distances : Model -> List(U64)
distances = |m| {
    start = point(m.px, m.py)
    values = RocList.replace_at(List.repeat(999, width * height), cell(start.x, start.y), 0)
    walk(m, { values, queue: [start] }, 0)
}

walk : Model, Dist, U64 -> List(U64)
walk = |m, search, cursor| match List.get(search.queue, cursor) {
    Err(_) => search.values
    Ok(p) => {
        base = List.get(search.values, cell(p.x, p.y)) ?? 999
        next = List.fold([0.U64, 1, 2, 3], search, |acc, d| match neighbor(p.x, p.y, d) {
            Err(_) => acc
            Ok(n) => {
                idx = cell(n.x, n.y)
                if (List.get(acc.values, idx) ?? 999) == 999 and !soil_solid(m.soil, n.x, n.y) and !apple_at(m, n.x, n.y) {
                    { values: RocList.replace_at(acc.values, idx, base + 1), queue: List.append(acc.queue, n) }
                } else { acc }
            }
        })
        walk(m, next, cursor + 1)
    }
}

chase : Model -> Model
chase = |m| {
    dist = distances(m)
    List.fold(m.enemies, m, |state, e| {
        if e.inflate > 0 { state }
        else {
            here = List.get(dist, cell(e.x, e.y)) ?? 999
            best = List.fold([0.U64, 1, 2, 3], { x: e.x, y: e.y, steps: here }, |choice, d|
                match neighbor(e.x, e.y, d) {
                    Err(_) => choice
                    Ok(n) => {
                        next = List.get(dist, cell(n.x, n.y)) ?? 999
                        if next < choice.steps and !enemy_at(state, n.x, n.y) { { x: n.x, y: n.y, steps: next } }
                        else { choice }
                    }
                })
            { ..state, enemies: List.map(state.enemies, |cur| if cur.id == e.id { { ..cur, x: best.x, y: best.y } } else { cur }) }
        }
    })
}

finish_step : Model, Model, U64 -> Model
finish_step = |before, current, a| { ..current, tick: before.tick + 1, level_tick: before.level_tick + 1, log: List.append(before.log, a) }

act : Model, U64 -> Model
act = |m, action| {
    if m.phase != "play" {
        { ..m, notice: "Run ended (${m.phase}) -- that command used no tick. Press [Next] for a new field or [Reset] to replay seed ${m.seed.to_str()}." }
    } else if action > 5 {
        { ..m, notice: "Unknown action -- no tick used. Try the Buttons row." }
    } else {
        aimed = player_action(m, action)
        if caught(aimed.model) {
            dead_model = die(aimed.model)
            { ..finish_step(m, dead_model, action), level_tick: 0,
              notice: "Caught: you walked into a burrower. Life lost, ${dead_model.lives.to_str()} left; digger and burrowers reset, dug tunnels and score kept." }
        } else {
            falling = apples_stage(aimed.model)
            if falling.killed {
                dead_model = die(falling.model)
                { ..finish_step(m, dead_model, action), level_tick: 0,
                  notice: "Crushed by a falling apple. Life lost, ${dead_model.lives.to_str()} left; digger and burrowers reset, dug tunnels and score kept." }
            } else {
                chased = if m.tick % 2 == 0 { chase(falling.model) } else { falling.model }
                if m.tick % 2 == 0 and caught(chased) {
                    dead_model = die(chased)
                    { ..finish_step(m, dead_model, action), level_tick: 0,
                      notice: "Caught: a burrower reached you. Life lost, ${dead_model.lives.to_str()} left; digger and burrowers reset, dug tunnels and score kept." }
                } else {
                    deflated = m.tick % 3 == 2 and List.any(chased.enemies, |e| e.id != aimed.pumped and e.inflate > 0)
                    state = if m.tick % 3 == 2 {
                        { ..chased, enemies: List.map(chased.enemies, |e| if e.id != aimed.pumped and e.inflate > 0 { { ..e, inflate: e.inflate - 1 } } else { e }) }
                    } else { chased }
                    crush_note = if falling.model.score > aimed.model.score {
                        " Apple drop bonus +${(falling.model.score - aimed.model.score).to_str()}."
                    } else { "" }
                    deflate_note = if deflated { " Unpumped burrowers deflated by one." } else { "" }
                    after = { ..finish_step(m, state, action), notice: "${aimed.notice}${crush_note}${deflate_note}" }
                    if !List.is_empty(after.enemies) {
                        if after.level_tick >= level_clock(after.level) {
                            timed = die(after)
                            { ..timed, level_tick: 0,
                              notice: "Clock ran out on level ${after.level.to_str()} (${level_clock(after.level).to_str()} ticks). Life lost, ${timed.lives.to_str()} left; digger and burrowers reset, dug tunnels and score kept." }
                        } else { after }
                    } else if after.level == 3 {
                        { ..after, phase: "won", level_tick: 0,
                          notice: "${after.notice} YOU WIN! All 3 levels cleared -- score ${after.score.to_str()}, grade ${grade_for(after.score)}, ${after.lives.to_str()} lives left. [Next] new field, [Reset] replay seed ${after.seed.to_str()}." }
                    } else {
                        level = after.level + 1
                        field_next = level_layout(after.seed, level)
                        { ..after, level, level_tick: 0, px: start_x, py: 0, face: down,
                          soil: field_next.soil, enemies: field_next.enemies, apples: field_next.apples,
                          notice: "${after.notice} Level ${after.level.to_str()} cleared! Level ${level.to_str()}: ${List.len(field_next.enemies).to_str()} burrowers, clock ${level_clock(level).to_str()} ticks." }
                    }
                }
            }
        }
    }
}

pointer : Model, RocJson -> Model
pointer = |m, value| {
    x = RocJson.get_number_u64_or(value, "x", 0)
    y = RocJson.get_number_u64_or(value, "y", 0)
    button = RocJson.get_string_or(value, "button", "")
    if RocJson.get_string_or(value, "event", "") != "release" {
        m
    } else if !RocJson.has_number_u64(value, "x") or !RocJson.has_number_u64(value, "y") or x >= width or y >= height {
        { ..m, notice: "Click ignored: that cell is off the ${width.to_str()}x${height.to_str()} field -- no tick used." }
    } else if button == "secondary" or (button == "primary" and x == m.px and y == m.py) { act(m, 4) }
    else if button == "primary" {
        d = if distance(x, m.px) >= distance(y, m.py) { if x > m.px { 3 } else { 1 } }
            else { if y > m.py { 2 } else { 0 } }
        act(m, d)
    } else { { ..m, notice: "Click ignored: unknown button \"${button}\" -- use primary to dig/step, secondary (or clicking the digger) to Pump. No tick used." } }
}

update : Model, U64, Str -> Model
update = |m, _seat, raw| {
    if raw == " " {
        act(m, 4)
    } else {
        text = RocText.lowercase(Str.trim(raw))
        match text {
            "w" | "up" | "[up]" | "^" | "[^]" | "north" | "\u(1b)[a" => act(m, 0)
            "a" | "left" | "[left]" | "<" | "[<]" | "west" | "\u(1b)[d" => act(m, 1)
            "s" | "down" | "[down]" | "v" | "[v]" | "south" | "\u(1b)[b" => act(m, 2)
            "d" | "right" | "[right]" | ">" | "[>]" | "east" | "\u(1b)[c" => act(m, 3)
            "p" | "pump" | "[pump]" | "fire" | "shoot" => act(m, 4)
            "." | "wait" | "[wait]" | "stay" | "hold" => act(m, 5)
            "hint" | "[hint]" | "help" | "?" => { ..m, notice: hint_text(m) }
            "restart" | "reset" | "[reset]" | "r" | "retry" | "replay" => init(m.seed)
            "next" | "[next]" | "continue" | "new game" => if m.phase == "play" {
                { ..m, notice: "Next is only for after a run ends -- finish level ${m.level.to_str()} first, or [Reset] to replay seed ${m.seed.to_str()}. No tick used." }
            } else { init((m.seed + 1) % 1000000) }
            "new" => { ..m, notice: "Usage: new <seed> with a seed from 0 to 999999 (for example: new 5). No tick used." }
            "" => { ..m, notice: "Empty command -- no tick used. Try the Buttons row, or Hint." }
            _ => match Str.split_on(text, " ") {
                ["new", seed_text] => match U64.from_str(seed_text) {
                    Ok(seed) => if seed < 1000000 { init(seed) } else {
                        { ..m, notice: "Seed ${seed.to_str()} is out of range: use 0 to 999999. No tick used." }
                    }
                    Err(_) => { ..m, notice: "\"${seed_text}\" is not a seed number: use new <seed> with 0 to 999999. No tick used." }
                }
                _ => match RocJson.decode(text) {
                    Ok(value) => if RocJson.get_string_or(value, "type", "") == "pointer" { pointer(m, value) }
                        else if RocJson.get_string_or(value, "cap", "") == "time.tick" {
                            if m.phase == "play" { act(m, 5) } else { m }
                        } else { { ..m, notice: "Unknown command -- no tick used. Try the Buttons row, or Hint." } }
                    Err(_) => { ..m, notice: "Unknown command \"${text}\" -- no tick used. Try Up/Left/Down/Right, Pump, Wait, Hint or Reset." }
                }
            }
        }
    }
}

rows_text : Model -> List(Str)
rows_text = |m| {
    dirt = List.map(m.soil, |s| if s { "#" } else { " " })
    fruit = List.fold(m.apples, dirt, |grid, a| set_str(grid, cell(a.x, a.y), if a.state == 0 { "a" } else { "A" }))
    monsters = List.fold(m.enemies, fruit, |grid, e| set_str(grid, cell(e.x, e.y), if e.inflate == 0 { "e" } else { e.inflate.to_str() }))
    grid = set_str(monsters, cell(m.px, m.py), "@")
    List.map(RocList.range(0, height), |y| Str.join_with(List.sublist(grid, { start: y * width, len: width }), ""))
}

view : Model -> Str
view = |m| {
    banner = if m.phase == "won" { "YOU WIN! All 3 levels cleared -- score ${m.score.to_str()}, grade ${grade_for(m.score)}, ${m.lives.to_str()} lives left." }
        else if m.phase == "over" { "GAME OVER -- score ${m.score.to_str()}, grade ${grade_for(m.score)}, reached level ${m.level.to_str()}." }
        else { "Level ${m.level.to_str()}: pop all ${List.len(m.enemies).to_str()} burrowers before the clock or your lives run out." }
    buttons = if m.phase == "play" { "Buttons: [Up] [Left] [Down] [Right] [Pump] [Wait] [Hint] [Reset]" }
        else { "Buttons: [Next] [Reset] [Hint]" }
    wobbling = List.len(List.keep_if(m.apples, |a| a.state != 0))
    nearest = if List.is_empty(m.enemies) { "none left" } else { "${nearest_enemy_dist(m).to_str()} cells away" }
    danger = if m.phase == "play" {
        "DANGER: burrowers chase through open tunnels every 2nd tick (nearest ${nearest}), unpumped ones deflate every 3rd tick, ${wobbling.to_str()} apple(s) wobbling/falling can crush you, and the level clock has ${ticks_left(m).to_str()} ticks left."
    } else { "DANGER: none -- the run has ended. [Next] new field, [Reset] replay seed ${m.seed.to_str()}." }
    Str.join_with(List.concat(
        ["TUNNEL DIGGER \u(b7) level ${m.level.to_str()}/3 \u(b7) score ${m.score.to_str()} (grade ${grade_for(m.score)}) \u(b7) lives ${m.lives.to_str()} \u(b7) burrowers ${List.len(m.enemies).to_str()} \u(b7) clock ${ticks_left(m).to_str()}",
         "GOAL: clear all 3 levels -- pop every burrower (Pump x4 within 3 open cells, or drop an apple on them for 500+) before your 3 lives or the level clock run out. Grade S at 3200+."],
        List.concat(rows_text(m), [banner, danger, hint_text(m), "Notice: ${m.notice}", buttons])), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

numbers : List(U64) -> RocJson
numbers = |vals| RocJson.Array(List.map(vals, |v| RocJson.Number(v.to_str())))

records : Model -> Str
records = |m| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("tunnel-digger") },
    { key: "tick", value: RocJson.Number(m.tick.to_str()) },
    { key: "level", value: RocJson.Number(m.level.to_str()) },
    { key: "score", value: RocJson.Number(m.score.to_str()) },
    { key: "lives", value: RocJson.Number(m.lives.to_str()) },
    { key: "phase", value: RocJson.String(m.phase) },
    { key: "notice", value: RocJson.String(m.notice) },
    { key: "level_tick", value: RocJson.Number(m.level_tick.to_str()) },
    { key: "ticks_left", value: RocJson.Number(ticks_left(m).to_str()) },
    { key: "grade", value: RocJson.String(grade_for(m.score)) },
    { key: "rows", value: RocJson.from_strings(rows_text(m)) },
    { key: "digger", value: numbers([m.px, m.py, m.face]) },
    { key: "enemies", value: RocJson.Array(List.map(m.enemies, |e| numbers([e.id, e.x, e.y, e.inflate]))) },
    { key: "apples", value: RocJson.Array(List.map(m.apples, |a| numbers([a.id, a.x, a.y, a.state, a.wob, a.fell, a.crushed]))) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("tunnel-digger") },
        { key: "result_kind", value: RocJson.String("score") },
        { key: "players", value: RocJson.Array([RocJson.String("player")]) },
        { key: "score", value: RocJson.Number(m.score.to_str()) },
        { key: "outcome", value: RocJson.String(if m.phase == "play" { "in_progress" } else if m.phase == "won" { "won" } else { "lost" }) },
        { key: "summary", value: RocJson.String("level ${m.level.to_str()} · tick ${m.tick.to_str()}") },
    ]) },
]), "{}")

wants : Model -> Str
wants = |m| if m.phase == "play" { "{\"subscribe\":[\"time.tick:400\"]}" } else { "{\"subscribe\":[]}" }

snapshot : Model -> Str
snapshot = |m| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(m.seed.to_str()) },
    { key: "tick", value: RocJson.Number(m.tick.to_str()) },
    { key: "score", value: RocJson.Number(m.score.to_str()) },
    { key: "actions", value: RocJson.String(Str.join_with(List.map(m.log, |a| a.to_str()), "")) },
]), "{}")

restore : Str -> Model

restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        ok = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.get_number_u64_or(doc, "seed", 0) < 1000000
        replayed = if ok { replay(RocJson.get_number_u64_or(doc, "seed", 0), RocJson.get_string_or(doc, "actions", "")) } else { Err(Bad) }
        match replayed {
            Ok(m) => if m.tick == RocJson.get_number_u64_or(doc, "tick", 0) and m.score == RocJson.get_number_u64_or(doc, "score", 0) { m } else { init(0) }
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
        Ok(m) => if m.phase == "play" and b >= 48 and b <= 53 { Ok(act(m, b.to_u64() - 48)) } else { Err(Bad) }
        Err(e) => Err(e)
    }
})

## ---- helpers -------------------------------------------------------------------

set_bool : List(Bool), U64, Bool -> List(Bool)
set_bool = |list, i, v| match List.set(list, i, v) {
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

winning_runs : List({ seed : U64, actions : Str, score : U64, lives : U64 })
winning_runs = [
    { seed: 3, actions: "111111122222222111111122444422233333333444422222222234444001001114444121111222244442222444422224444014444000014444", score: 2500, lives: 1 },
    { seed: 6, actions: "12222222244440003344442222444422232234444001114444111111122222222111111122444422234444223333444400003334444", score: 2550, lives: 2 },
    { seed: 7, actions: "2222222444422222244442222234444222444401111144441122222111224444222222444401144440000333334444", score: 2650, lives: 1 },
]

## Seed 0's first level, as the reference model lays it out.
expect rows_text(init(0)) == [
    "        @       ",
    "################",
    "####a###########",
    "#a############a#",
    "################",
    "####  e ########",
    "################",
    "################",
    "########a#######",
    "# e  ###########",
    "################",
    "################",
]

## Every level of the first 20 seeds has its burrowers on open cells and four
## apples resting on soil with soil above and below.
expect List.all(RocList.range(0, 20), |seed| List.all(RocList.range(1, 4), |level| {
    lay = level_layout(seed, level)
    solid = |x, y| List.get(lay.soil, y * width + x) ?? Bool.False
    List.len(lay.enemies) == level + 1 and List.len(lay.apples) == 4 and List.all(lay.enemies, |e| !(solid(e.x, e.y))) and List.all(lay.apples, |a| solid(a.x, a.y) and solid(a.x, a.y - 1) and solid(a.x, a.y + 1))
}))

## Digging down then pumping inflates the burrower below; the fourth pump
## pops it for 250 points (row 5).
expect {
    m = run(0, "22112244")
    List.map(m.enemies, |e| e.inflate) == [0, 2] and m.score == 0
}
expect {
    m = run(0, "2211224444")
    List.len(m.enemies) == 1 and m.score == 250 and m.lives == 3 and m.tick == 10
}

## An inflated burrower stays put and deflates by one every third tick.
expect {
    m = run(0, "221122455")
    List.map(m.enemies, |e| e.inflate) == [0, 0] and List.map(m.enemies, |e| e.y) == [9, 5]
}

## Digging under an apple and stepping aside drops it on the burrower.
expect {
    m = run(0, "11122212551104")
    m.score == 500 and m.lives == 3 and List.len(m.enemies) == 1 and List.len(m.apples) == 3 and m.px == 2 and m.py == 3
}

## The digger cannot walk into an apple.
expect {
    m = run(0, "11122210")
    m.px == 4 and m.py == 3 and m.face == up
}

## Waiting in the burrower's path costs a life and resets the field.
expect {
    m = run(0, "1112221233555555")
    m.lives == 2 and m.px == start_x and m.py == 0 and m.tick == 16 and List.map(m.enemies, |e| e.x) == [2, 6]
}

## The reference bot's runs clear all three levels.
expect List.all(winning_runs, |w| {
    m = run(w.seed, w.actions)
    m.phase == "won" and m.score == w.score and m.lives == w.lives and m.level == 3 and Str.contains(records(m), "\"outcome\":\"won\"")
})

## A snapshot mid-run restores to the same game, and both go on identically.
expect {
    m = run(6, "22112244441")
    back = restore(snapshot(m))
    back == m and records(act(back, down)) == records(act(m, down))
}

## A snapshot whose score or actions were changed restores a fresh game.
expect {
    m = run(0, "2211224444")
    good = snapshot(m)
    forged = Str.join_with(Str.split_on(good, "\"score\":250"), "\"score\":900")
    bad_action = Str.join_with(Str.split_on(good, "2211224444"), "2211224449")
    restore(good) == m and restore(forged) == init(0) and restore(bad_action) == init(0)
}

## Text commands, host ticks and clicks are actions; the digger ignores
## clicks off the field and input once the game is over.
expect {
    typed = play(init(0), ["s", "down", "a", "LEFT", "pump", "."])
    typed.log == [2, 2, 1, 1, 4, 5] and typed.px == 6 and typed.py == 2
}
expect {
    arrows = play(init(0), ["\u(1b)[B", "\u(1b)[D", "\u(1b)[C", "\u(1b)[A", " "])
    arrows.log == [2, 1, 3, 0, 4] and arrows.px == 8 and arrows.py == 0
}
expect {
    m = play(init(0), [Pointer.click("primary", 8, 5), Pointer.click("primary", 2, 2), Pointer.click("secondary", 0, 0), "{\"v\":1,\"cap\":\"time.tick\"}", Pointer.click("primary", 30, 2)])
    m.log == [2, 1, 4, 5] and m.px == 7 and m.py == 1
}
expect {
    over = run(0, "1112221233555555")
    dead = { ..over, lives: 1 }
    gone = die(dead)
    refused = update(gone, 0, "s")
    gone.phase == "over" and refused.tick == gone.tick and refused.log == gone.log and Str.contains(refused.notice, "[Next]") and Str.contains(wants(gone), "[]") and Str.contains(wants(init(0)), "time.tick")
}
expect play(init(0), ["new 5"]) == init(5) and play(run(5, "22"), ["restart"]) == init(5)
expect {
    dance = play(init(0), ["dance"])
    bad_seed = play(init(0), ["new x"])
    big_seed = play(init(0), ["new 2000000"])
    bare_new = play(init(0), ["new"])
    empty_cmd = play(init(0), [""])
    dance.tick == 0 and dance.log == [] and Str.contains(dance.notice, "Unknown command") and
        Str.contains(bad_seed.notice, "not a seed") and Str.contains(big_seed.notice, "out of range") and
        Str.contains(bare_new.notice, "Usage: new <seed>") and Str.contains(empty_cmd.notice, "Empty command") and
        bad_seed.tick == 0 and big_seed.tick == 0
}
# Quarter fixes: goal/buttons in view, R restarts, next only after the run ends.
expect Str.contains(view(init(0)), "burrowers 2") and Str.contains(view(init(0)), "[Pump]") and play(run(5, "22"), ["r"]) == init(5)
expect {
    early_next = play(init(0), ["next"])
    early_next.tick == 0 and early_next.log == [] and Str.contains(early_next.notice, "only for after a run ends") and
        play({ ..init(0), phase: "won" }, ["next"]) == init(1) and Str.contains(view({ ..init(0), phase: "over" }), "GAME OVER")
}

## Arcade view: GOAL, DANGER, Hint, Notice and a verbatim state-aware
## Buttons row in play, won and over states.
expect {
    fresh_view = view(init(0))
    won_view = view({ ..init(0), phase: "won" })
    over_view = view({ ..init(0), phase: "over" })
    Str.contains(fresh_view, "GOAL:") and Str.contains(fresh_view, "DANGER:") and
        Str.contains(fresh_view, "Hint:") and Str.contains(fresh_view, "Notice:") and
        Str.contains(fresh_view, "Buttons: [Up] [Left] [Down] [Right] [Pump] [Wait] [Hint] [Reset]") and
        Str.contains(won_view, "Buttons: [Next] [Reset] [Hint]") and
        Str.contains(over_view, "Buttons: [Next] [Reset] [Hint]") and
        Str.contains(fresh_view, "clock 240")
}

## Every Buttons label works exactly as typed; Hint uses no tick and Reset
## preserves the seed.
expect {
    btns = play(init(0), ["Up", "Left", "Down", "Right", "Pump", "Wait", "Hint"])
    btns.log == [0, 1, 2, 3, 4, 5] and btns.tick == 6 and Str.contains(btns.notice, "Hint:") and
        play(btns, ["Reset"]) == init(0) and
        play({ ..init(3), phase: "won" }, ["Next"]) == init(4) and
        play({ ..init(3), phase: "over" }, ["Reset"]) == init(3)
}

## Bracketed, symbol, capitalised and word aliases drive the same commands.
expect {
    aliased = play(init(0), ["[up]", "<", "[^]", "v", "[>]", "[Pump]", "[Wait]", "[Hint]"])
    caps = play(init(0), ["PUMP", "WaIt", "NORTH", "south"])
    aliased.log == [0, 1, 0, 2, 3, 4, 5] and aliased.lives == 3 and
        caps.log == [4, 5, 0, 2] and play(caps, ["RESET"]) == init(0)
}

## Blocked moves and missed pumps explain themselves (and still cost a tick).
expect {
    edge_bump = play(init(0), ["Up"])
    pump_miss = play(init(0), ["Pump"])
    apple_bump = run(0, "11122210")
    Str.contains(edge_bump.notice, "field edge") and edge_bump.tick == 1 and
        Str.contains(pump_miss.notice, "Pump missed") and pump_miss.tick == 1 and
        Str.contains(apple_bump.notice, "an apple is Up")
}

## Hint uses no tick; an off-field click is refused with a notice.
expect {
    hinted = play(run(0, "22"), ["Hint"])
    off_field = play(init(0), [Pointer.click("primary", 30, 2)])
    hinted.tick == 2 and hinted.log == [2, 2] and Str.contains(hinted.notice, "Hint:") and
        off_field.tick == 0 and off_field.log == [] and Str.contains(off_field.notice, "off the")
}

## The level clock escalates and grade bands are by score.
expect [level_clock(1), level_clock(2), level_clock(3)] == [240, 210, 180] and
    [grade_for(3200), grade_for(2600), grade_for(2000), grade_for(1200), grade_for(0)] == ["S", "A", "B", "C", "D"]

## Waiting safely on the surface cannot stall forever: the clock takes a
## life at 240 ticks and the third timeout ends the run (lose to completion).
expect {
    first_timeout = List.fold(List.repeat(5.U64, 240), init(0), |acc_m, wait_a| act(acc_m, wait_a))
    first_timeout.lives == 2 and first_timeout.phase == "play" and first_timeout.level_tick == 0 and
        Str.contains(first_timeout.notice, "Clock ran out")
}
expect {
    lost = List.fold(List.repeat(5.U64, 720), init(0), |acc_m, wait_a| act(acc_m, wait_a))
    lost.phase == "over" and lost.lives == 0 and lost.tick == 720 and lost.score == 0 and
        Str.contains(view(lost), "GAME OVER") and Str.contains(view(lost), "grade D") and
        Str.contains(view(lost), "Buttons: [Next] [Reset] [Hint]") and
        play(lost, ["Next"]) == init(1) and play(lost, ["Reset"]) == init(0)
}

## A bot winning run ends won with grade/buttons, and Next/Reset preserve
## the seed setup (next field is seed+1, reset replays the same seed).
expect {
    won_game = run(3, "111111122222222111111122444422233333333444422222222234444001001114444121111222244442222444422224444014444000014444")
    won_game.phase == "won" and won_game.score == 2500 and Str.contains(view(won_game), "YOU WIN!") and
        Str.contains(view(won_game), "grade B") and
        Str.contains(view(won_game), "Buttons: [Next] [Reset] [Hint]") and
        play(won_game, ["Next"]) == init(4) and play(won_game, ["Reset"]) == init(3)
}

## Snapshot format is unchanged: a snapshot taken after a refused command
## still restores the same tick/score/log (the transient Notice is not saved).
expect {
    refused_snap = play(run(0, "22"), ["dance"])
    restored_snap = restore(snapshot(refused_snap))
    restored_snap.tick == refused_snap.tick and restored_snap.score == refused_snap.score and
        restored_snap.log == refused_snap.log and Str.contains(snapshot(refused_snap), "\"actions\":\"22\"")
}
