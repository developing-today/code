import lib.RocNum
import lib.RocJson
import graph.Graph
import lib.RocList
import lib.RocText

## Falling Sand Lab: an element sandbox on a 40x20 grid.
##
## Elements: sand, water, oil, fire, wood, acid, wall, and the smoke that
## fire leaves behind. Each tick scans the grid once, bottom row first and
## then upward; within a row the scan runs left to right on even ticks and
## right to left on odd ticks. A cell moved or changed earlier in the same
## tick is skipped, so nothing moves twice.
##
## - Sand falls, or slides down a diagonal; it sinks through liquids.
## - Water, acid and oil fall, slide down diagonals and spread sideways;
##   water and acid sink below oil.
## - Acid next to sand or wood dissolves it, using itself up (one chance in
##   four per tick).
## - Fire burns down from its life count and turns to smoke. It ignites
##   neighbouring oil at once and neighbouring wood one time in two, goes
##   out next to water. It does not move.
## - Smoke rises and fades. Wood and wall stay put.
##
## Every random choice comes from the seed, the tick and the cell index,
## so the same seed and the same inputs always give the same grid.
##
## Arcade layer: each level is a collector contract. Deliver the level's
## target element into the collector (columns 28-39, rows 17-18) by
## dropping it in from above before the tick deadline; painting straight
## into the collector does not count, only net arrivals during ticks do.
## Deliveries score live, winning adds a time bonus reduced by painting
## (and by clearing), quotas rise and deadlines shrink per level, and a
## win unlocks the next level while running out of ticks loses the level.
## `hint` gives a contextual next move and `help` the full command list;
## while either (or blueprints/graph) is open the host clock is held, so
## reading never burns the deadline. Delivered cells must stay in the
## collector to keep their credit: editing it (paint, rect, clear,
## blueprint load) or letting cells drain or pass through during ticks
## clamps progress and its points back, so the same cells cannot be
## delivered twice. Invalid commands change nothing but show a NOTICE
## (which does not hold the clock) instead of failing silently.

Blueprint : {
    name : Str,
    seed : U64,
    tick : U64,
    hash : U64,
    grid : List(U64),
}

## status: 0 playing, 1 won, 2 lost. start_score is the score when the
## current level began, so restarting a level rolls its points back.
Model : {
    seed : U64,
    tick : U64,
    grid : List(U64),
    element : U64,
    brush : U64,
    blueprints : List(Blueprint),
    inspect : Str,
    level : U64,
    score : U64,
    progress : U64,
    ticks_left : U64,
    status : U64,
    paints : U64,
    start_score : U64,
}

Scan : { g : List(U64), moved : List(Bool) }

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

## ---- elements ------------------------------------------------------------------

width : U64
width = 40

height : U64
height = 20

empty : U64
empty = 0

sand : U64
sand = 1

water : U64
water = 2

oil : U64
oil = 3

fire : U64
fire = 4

wood : U64
wood = 5

acid : U64
acid = 6

wall : U64
wall = 7

smoke : U64
smoke = 8

## A cell is its element plus 16 times its life (fire and smoke only).
element_of : U64 -> U64
element_of = |c| c % 16

life_of : U64 -> U64
life_of = |c| c / 16

with_life : U64, U64 -> U64
with_life = |e, l| e + 16 * l

names : List(Str)
names = ["erase", "sand", "water", "oil", "fire", "wood", "acid", "wall", "smoke"]

glyphs : List(Str)
glyphs = [" ", ":", "~", "o", "^", "#", "%", "X", "'"]

## Density for falling: a particle moves down into a cell of lower
## density. Fire and smoke count as empty; solids are 9.
density : U64 -> U64
density = |e| {
    if e == empty or e == smoke or e == fire {
        0
    } else if e == oil {
        1
    } else if e == water or e == acid {
        2
    } else if e == sand {
        3
    } else {
        9
    }
}

is_falling : U64 -> Bool
is_falling = |e| e == sand or e == water or e == oil or e == acid

## ---- randomness ----------------------------------------------------------------

modulus : U64
modulus = 2147483648

lcg : U64 -> U64
lcg = |x| (x % modulus * 1103515245 + 12345) % modulus

## The random number for one cell on one tick: the top 15 bits of a
## chained linear congruential generator (its low bits cycle too fast).
roll : U64, U64, U64 -> U64
roll = |seed, t, i| lcg(U64.bitwise_xor(lcg(U64.bitwise_xor(lcg(seed % modulus), t % modulus)), i)) / 65536

## ---- scenes --------------------------------------------------------------------

Rect : { e : U64, x0 : U64, y0 : U64, x1 : U64, y1 : U64 }

## Three starting scenes; the seed picks one. Every scene has a wall floor.
scenes : List(List(Rect))
scenes = [
    [
        { e: wood, x0: 6, y0: 14, x1: 17, y1: 14 },
        { e: fire, x0: 6, y0: 13, x1: 6, y1: 13 },
        { e: sand, x0: 9, y0: 2, x1: 13, y1: 6 },
        { e: wall, x0: 24, y0: 12, x1: 24, y1: 18 },
        { e: wall, x0: 35, y0: 12, x1: 35, y1: 18 },
        { e: oil, x0: 26, y0: 4, x1: 33, y1: 6 },
        { e: water, x0: 25, y0: 14, x1: 34, y1: 18 },
    ],
    [
        { e: wall, x0: 4, y0: 8, x1: 15, y1: 8 },
        { e: sand, x0: 6, y0: 1, x1: 13, y1: 7 },
        { e: wall, x0: 22, y0: 13, x1: 22, y1: 18 },
        { e: wall, x0: 37, y0: 13, x1: 37, y1: 18 },
        { e: water, x0: 24, y0: 2, x1: 35, y1: 6 },
        { e: wood, x0: 28, y0: 17, x1: 31, y1: 18 },
    ],
    [
        { e: wall, x0: 8, y0: 10, x1: 8, y1: 18 },
        { e: wall, x0: 31, y0: 10, x1: 31, y1: 18 },
        { e: acid, x0: 9, y0: 15, x1: 30, y1: 18 },
        { e: wood, x0: 14, y0: 6, x1: 25, y1: 7 },
        { e: sand, x0: 16, y0: 1, x1: 23, y1: 4 },
        { e: wall, x0: 0, y0: 12, x1: 0, y1: 18 },
        { e: wall, x0: 7, y0: 12, x1: 7, y1: 18 },
        { e: oil, x0: 1, y0: 13, x1: 6, y1: 18 },
        { e: fire, x0: 3, y0: 12, x1: 3, y1: 12 },
    ],
]

fresh_life : U64 -> U64
fresh_life = |e| if e == fire { 10 } else if e == smoke { 6 } else { 0 }

fill_rect : List(U64), Rect -> List(U64)
fill_rect = |grid, r| List.fold(RocList.range(r.y0, r.y1 + 1), grid, |g, y| List.fold(RocList.range(r.x0, r.x1 + 1), g, |h, x| {
    if x < width and y < height { RocList.replace_at(h, y * width + x, with_life(r.e, fresh_life(r.e))) } else { h }
}))

scene_grid : U64 -> List(U64)
scene_grid = |n| {
    floor = { e: wall, x0: 0, y0: height - 1, x1: width - 1, y1: height - 1 }
    List.fold(List.concat([floor], List.get(scenes, n) ?? []), List.repeat(empty, width * height), fill_rect)
}

init : U64 -> Model
init = |seed| { seed: seed, tick: 0, grid: scene_grid(seed % List.len(scenes)), element: sand, brush: 1, blueprints: [], inspect: "", level: 1, score: 0, progress: 0, ticks_left: deadline_of(1), status: 0, paints: 0, start_score: 0 }

## ---- arcade contracts ----------------------------------------------------------



## Target element per level, cycling sand, oil, acid, water.
target_of : U64 -> U64
target_of = |level| List.get([sand, oil, acid, water], RocNum.sub_floor(level, 1) % 4) ?? sand

## Cells to deliver: 8 on level 1, two more per level, capped at 22
## (the collector holds 24).
quota_of : U64 -> U64
quota_of = |level| RocNum.min_u64(6 + 2 * RocNum.min_u64(level, 100), 22)

## Tick deadline: 600 on level 1 (60 s on the host clock), 40 fewer per
## level, floored at 240.
deadline_of : U64 -> U64
deadline_of = |level| {
    cut = 40 * RocNum.sub_floor(RocNum.min_u64(level, 100), 1)
    if cut >= 360 { 240 } else { 600 - cut }
}

## Target cells currently inside the collector (x 28-39, rows 17-18).
collector_count : List(U64), U64 -> U64
collector_count = |grid, target| List.fold(RocList.range(17, 19), 0.U64, |acc, y| List.fold(RocList.range(28, 40), acc, |row_acc, x| {
    if element_of(List.get(grid, y * width + x) ?? empty) == target { row_acc + 1 } else { row_acc }
}))

status_name : U64 -> Str
status_name = |status| if status == 1 { "won" } else if status == 2 { "lost" } else { "playing" }

## Restart the current contract: same seed, scene and level, score rolled
## back to the level start; tools and blueprints are kept.
restart_level : Model -> Model
restart_level = |model| { ..init(model.seed), level: model.level, score: model.start_score, start_score: model.start_score, ticks_left: deadline_of(model.level), element: model.element, brush: model.brush, blueprints: model.blueprints }

## Advance to the next contract (only meaningful after a win): next seed
## and scene, score carried over, tools and blueprints kept.
next_level : Model -> Model
next_level = |model| {
    next_seed = if model.seed >= 999999 { 0 } else { model.seed + 1 }
    next_lvl = model.level + 1
    { ..init(next_seed), level: next_lvl, score: model.score, start_score: model.score, ticks_left: deadline_of(next_lvl), element: model.element, brush: model.brush, blueprints: model.blueprints }
}

## Does a painted rectangle touch the collector (x 28-39, rows 17-18)?
touches_collector : U64, U64, U64, U64 -> Bool
touches_collector = |x0, y0, x1, y1| x1 >= 28 and x0 <= 39 and y1 >= 17 and y0 <= 18

## Credit only for delivered cells still in the collector. Applied after
## edits that touch the collector (and after clear / blueprint load) and
## after every tick, so erasing, clearing, reloading, draining the
## collector through its floor or gate, or dropping cells straight
## through it cannot bank progress and then deliver the same cells
## twice; the 25 points per lost cell roll back too, never below the
## score the level started with.
clamp_progress : Model -> Model
clamp_progress = |model| {
    kept = RocNum.min_u64(model.progress, collector_count(model.grid, target_of(model.level)))
    rolled = RocNum.sub_floor(model.score, 25 * RocNum.sub_floor(model.progress, kept))
    { ..model, progress: kept, score: if rolled < model.start_score { model.start_score } else { rolled } }
}

## ---- the tick ------------------------------------------------------------------

## The scan order: rows from the bottom up, alternating direction by tick.
scan_order : U64 -> List(U64)
scan_order = |t| {
    xs = if t % 2 == 0 { RocList.range(0, width) } else { List.map(RocList.range(0, width), |k| width - 1 - k) }
    List.fold(List.map(RocList.range(0, height), |k| height - 1 - k), [], |acc, y| List.concat(acc, List.map(xs, |x| y * width + x)))
}

step_grid : List(U64), U64, U64 -> List(U64)
step_grid = |grid, seed, t| {
    done = List.fold(scan_order(t), { g: grid, moved: List.repeat(Bool.False, width * height) }, |st, i| {
        if List.get(st.moved, i) ?? Bool.True { st } else { act(st, seed, t, i) }
    })
    done.g
}

## The neighbour at an offset (dx and dy given plus 1), or Err off the grid.
neighbour : U64, U64, U64 -> Try(U64, [Off])
neighbour = |i, dx, dy| {
    x = i % width + dx
    y = i / width + dy
    if x >= 1 and x <= width and y >= 1 and y <= height { Ok((y - 1) * width + x - 1) } else { Err(Off) }
}

cell_at : Scan, U64 -> U64
cell_at = |st, i| List.get(st.g, i) ?? wall

put : Scan, U64, U64 -> Scan
put = |st, i, c| { g: RocList.replace_at(st.g, i, c), moved: set_flag(st.moved, i) }

swap : Scan, U64, U64 -> Scan
swap = |st, a, b| {
    ca = cell_at(st, a)
    cb = cell_at(st, b)
    put(put(st, a, cb), b, ca)
}

## Below, left, right and above, as offsets plus 1.
sides : List({ dx : U64, dy : U64 })
sides = [{ dx: 1, dy: 2 }, { dx: 0, dy: 1 }, { dx: 2, dy: 1 }, { dx: 1, dy: 0 }]

act : Scan, U64, U64, U64 -> Scan
act = |st, seed, t, i| {
    c = cell_at(st, i)
    e = element_of(c)
    r = roll(seed, t, i)
    if e == acid {
        target = first_side(st, i, |n| n == sand or n == wood)
        if target < width * height and r % 4 == 0 {
            put(put(st, target, empty), i, empty)
        } else {
            fall(st, i, e, r)
        }
    } else if is_falling(e) {
        fall(st, i, e, r)
    } else if e == fire {
        burn(st, seed, t, i, life_of(c))
    } else if e == smoke {
        drift(st, i, life_of(c), r)
    } else {
        st
    }
}

## The first neighbour (below, left, right, above) whose element passes,
## or width * height when none does.
first_side : Scan, U64, (U64 -> Bool) -> U64
first_side = |st, i, wanted| List.fold(sides, width * height, |found, d| {
    if found < width * height {
        found
    } else {
        match neighbour(i, d.dx, d.dy) {
            Ok(j) => if wanted(element_of(cell_at(st, j))) { j } else { found }
            Err(_) => found
        }
    }
})

## Down, then the two lower diagonals (the roll picks which first), then
## for liquids the two sides into empty space or smoke.
fall : Scan, U64, U64, U64 -> Scan
fall = |st, i, e, r| {
    first = if r % 2 == 0 { 0 } else { 2 }
    second = 2 - first
    downs = [{ dx: 1, dy: 2 }, { dx: first, dy: 2 }, { dx: second, dy: 2 }]
    level = if e == sand { [] } else { [{ dx: first, dy: 1 }, { dx: second, dy: 1 }] }
    d = density(e)
    target = List.fold(List.concat(downs, level), width * height, |found, off| {
        if found < width * height {
            found
        } else {
            match neighbour(i, off.dx, off.dy) {
                Ok(j) => {
                    there = element_of(cell_at(st, j))
                    open = if off.dy == 1 { there == empty or there == smoke } else { density(there) < d }
                    if open { j } else { found }
                }
                Err(_) => found
            }
        }
    })
    if target < width * height { swap(st, i, target) } else { st }
}

## Fire ignites oil and (one time in two) wood around it, goes out next
## to water or when its life runs out. It does not move.
burn : Scan, U64, U64, U64, U64 -> Scan
burn = |st, seed, t, i, l| {
    lit = List.fold(sides, { st: st, quench: Bool.False }, |acc, d| { match neighbour(i, d.dx, d.dy) {
        Ok(j) => {
            n = element_of(cell_at(acc.st, j))
            if n == water {
                { st: acc.st, quench: Bool.True }
            } else if n == oil {
                { st: put(acc.st, j, with_life(fire, 6)), quench: acc.quench }
            } else if n == wood and roll(seed, t, j) % 2 == 0 {
                { st: put(acc.st, j, with_life(fire, 12)), quench: acc.quench }
            } else {
                acc
            }
        }
        Err(_) => acc
    } })
    if lit.quench or l <= 1 {
        put(lit.st, i, with_life(smoke, 6))
    } else {
        put(lit.st, i, with_life(fire, l - 1))
    }
}

## Smoke fades and rises straight up or up a diagonal into empty space.
drift : Scan, U64, U64, U64 -> Scan
drift = |st, i, l, r| {
    if l <= 1 {
        put(st, i, empty)
    } else {
        aged = put(st, i, with_life(smoke, l - 1))
        first = if r % 2 == 0 { 0 } else { 2 }
        target = List.fold([{ dx: 1, dy: 0 }, { dx: first, dy: 0 }, { dx: 2 - first, dy: 0 }], width * height, |found, off| {
            if found < width * height {
                found
            } else {
                match neighbour(i, off.dx, off.dy) {
                    Ok(j) => if element_of(cell_at(aged, j)) == empty { j } else { found }
                    Err(_) => found
                }
            }
        })
        if target < width * height { swap(aged, i, target) } else { aged }
    }
}

## A target cell in the collector only counts as delivered once it has
## come to rest: every cell below it in its column, down to the first
## non-target cell, must be filled (or the column reaches the grid's
## bottom row). A blob falling straight through the collector is not
## settled - the cell below it is empty - so it transits without
## winning and its credit clamps back as it leaves.
collector_settled : List(U64), U64 -> Bool
collector_settled = |grid, target| List.all(RocList.range(17, 19), |y| List.all(RocList.range(28, 40), |x| {
    cell = List.get(grid, y * width + x) ?? empty
    element_of(cell) != target or settled_below(grid, target, x, y)
}))

settled_below : List(U64), U64, U64, U64 -> Bool
settled_below = |grid, target, x, y| {
    if y + 1 >= height {
        Bool.True
    } else {
        below = element_of(List.get(grid, (y + 1) * width + x) ?? wall)
        if below == target {
            settled_below(grid, target, x, y + 1)
        } else {
            below != empty
        }
    }
}

## One tick of physics plus contract bookkeeping. Only net arrivals of
## the target element in the collector during the tick count as
## deliveries (25 points each, capped at the quota), so painting the
## collector full scores nothing, and progress is then clamped to the
## target cells still in the collector (points rolled back with it), so
## cells that drain out or pass straight through keep no credit and
## cannot be delivered again. Meeting the quota wins at once, even on
## the final tick, and adds a bonus of ticks_left / 5 reduced by the
## cells painted this level (clearing counts as 20). Running out of
## ticks loses. A finished level is frozen until restart or next.
advance_one : Model -> Model
advance_one = |model| {
    if model.status != 0 {
        model
    } else {
        target = target_of(model.level)
        quota = quota_of(model.level)
        before = collector_count(model.grid, target)
        grid = step_grid(model.grid, model.seed, model.tick)
        gained = RocNum.min_u64(RocNum.sub_floor(collector_count(grid, target), before), RocNum.sub_floor(quota, model.progress))
        raw_progress = model.progress + gained
        left = RocNum.sub_floor(model.ticks_left, 1)
        progress = RocNum.min_u64(raw_progress, collector_count(grid, target))
        rolled = RocNum.sub_floor(model.score + 25 * gained, 25 * RocNum.sub_floor(raw_progress, progress))
        delivered_score = if rolled < model.start_score { model.start_score } else { rolled }
        if progress >= quota and collector_settled(grid, target) {
            bonus = RocNum.sub_floor(left / 5, model.paints)
            { ..model, tick: model.tick + 1, grid, progress, ticks_left: left, score: delivered_score + bonus, status: 1 }
        } else if left == 0 {
            { ..model, tick: model.tick + 1, grid, progress, ticks_left: left, score: delivered_score, status: 2 }
        } else {
            { ..model, tick: model.tick + 1, grid, progress, ticks_left: left, score: delivered_score }
        }
    }
}

advance : Model, U64 -> Model
advance = |model, n| List.fold(RocList.range(0, n), model, |m, _k| advance_one(m))

## ---- input ---------------------------------------------------------------------

## Plain-word aliases canonicalise to the existing command tokens, so
## button taps, typed words and old tapes all drive the same commands:
## step/play/go/wait -> tick, retry/again -> restart, continue -> next,
## eraser -> erase (then picked like any element name); hint/help are
## their own toggle commands. Element names on
## their own (sand, water, ...) canonicalise to pick <element>, and a
## bare brush cycles the brush size.
canonical : Str -> Str
canonical = |word| {
    if word == "step" or word == "play" or word == "go" or word == "wait" {
        "tick"
    } else if word == "retry" or word == "again" {
        "restart"
    } else if word == "continue" {
        "next"
    } else if word == "eraser" {
        "erase"
    } else {
        word
    }
}

## An invalid or currently-dead command (unknown word, bad argument,
## Next before a win, editing a finished level, picking the element
## already in hand) changes no game state, but says so in a NOTICE
## over the normal view instead of failing silently. The notice does
## not hold the host clock (see update_event), so it cannot be farmed
## as a pause, and inspect is not part of snapshots or records.
reject : Model, Str -> Model
reject = |model, message| { ..model, inspect: "error:${message}" }

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    text = Str.trim(raw)
    if Str.contains(text, "{") {
        update_event(model, text)
    } else {
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        command = canonical(RocText.lowercase(List.get(args, 0) ?? ""))
        nums = List.map(List.drop_first(args, 1), |a| match U64.from_str(a) { Ok(v) => v Err(_) => 1000000 })
        arg = |k| List.get(nums, k) ?? 1000000
        count = List.len(args)
        playing = model.status == 0
        if command == "tick" and count == 1 and playing {
            { ..advance(model, 1), inspect: "" }
        } else if command == "tick" and count == 2 and arg(0) >= 1 and arg(0) <= 500 and playing {
            { ..advance(model, arg(0)), inspect: "" }
        } else if command == "tick" {
            tick_message = if playing { "Tick takes no argument or a count from 1 to 500." } else { "This level is ${status_name(model.status)} and frozen - press [Restart] to retry it, or [Next] after a win." }
            reject(model, tick_message)
        } else if command == "pick" and count == 2 {
            k = element_index(RocText.lowercase(List.get(args, 1) ?? ""))
            if k < 8 and k != model.element {
                { ..model, element: k, inspect: "" }
            } else if k < 8 {
                reject(model, "Already painting ${List.get(names, k) ?? "?"} - tap a different element, or paint with it.")
            } else {
                reject(model, "Pick sand, water, oil, fire, wood, acid, wall or erase - smoke cannot be picked.")
            }
        } else if count == 1 and element_index(command) < 8 {
            k = element_index(command)
            if k != model.element { { ..model, element: k, inspect: "" } } else { reject(model, "Already painting ${List.get(names, k) ?? "?"} - tap a different element, or paint with it.") }
        } else if command == "brush" and count == 1 {
            { ..model, brush: model.brush % 3 + 1, inspect: "" }
        } else if command == "brush" and count == 2 and arg(0) >= 1 and arg(0) <= 3 and arg(0) != model.brush {
            { ..model, brush: arg(0), inspect: "" }
        } else if command == "brush" {
            brush_message = if count == 2 and arg(0) == model.brush { "Brush is already size ${model.brush.to_str()} - bare brush cycles 1, 2, 3." } else { "Brush takes no argument (cycle) or a size from 1 to 3." }
            reject(model, brush_message)
        } else if command == "paint" and count == 3 and arg(0) < width and arg(1) < height and playing {
            { ..paint(model, arg(0), arg(1), model.element), inspect: "" }
        } else if command == "rect" and count == 5 and arg(0) <= arg(2) and arg(1) <= arg(3) and arg(2) < width and arg(3) < height and playing {
            changed = fill_rect(model.grid, { e: model.element, x0: arg(0), y0: arg(1), x1: arg(2), y1: arg(3) })
            edited = { ..model, grid: changed, paints: model.paints + (arg(2) - arg(0) + 1) * (arg(3) - arg(1) + 1), inspect: "" }
            if touches_collector(arg(0), arg(1), arg(2), arg(3)) { clamp_progress(edited) } else { edited }
        } else if command == "clear" and count == 1 and playing {
            clamp_progress({ ..model, grid: List.repeat(empty, width * height), paints: model.paints + 20, inspect: "" })
        } else if command == "paint" or command == "rect" or command == "clear" {
            edit_message = if playing { "Use paint x y with x 0-39 and y 0-19, rect x0 y0 x1 y1 in bounds with x0<=x1 and y0<=y1, or clear on its own." } else { "This level is ${status_name(model.status)} and frozen - press [Restart] to retry it, or [Next] after a win." }
            reject(model, edit_message)
        } else if (command == "restart" or command == "reset") and count == 1 {
            restart_level(model)
        } else if command == "restart" or command == "reset" {
            reject(model, "Restart takes no argument - it retries this level with the score rolled back.")
        } else if command == "next" and count == 1 and model.status == 1 {
            next_level(model)
        } else if command == "next" {
            next_message = if model.status == 2 { "Next unlocks only after a win, and this level was lost - press [Restart] to retry it." } else { "Next unlocks only after a win - deliver ${RocNum.sub_floor(quota_of(model.level), model.progress).to_str()} more ${List.get(names, target_of(model.level)) ?? "?"} into the collector first, or press [Hint]." }
            reject(model, next_message)
        } else if command == "new" and count == 2 and arg(0) < 1000000 {
            { ..init(arg(0)), blueprints: model.blueprints }
        } else if command == "new" {
            reject(model, "New takes a seed from 0 to 999999, as in new 2.")
        } else if command == "hint" and count == 1 {
            { ..model, inspect: if model.inspect == "hint" { "" } else { "hint" } }
        } else if command == "graph" and count == 1 {
            { ..model, inspect: if model.inspect == "graph" { "" } else { "graph" } }
        } else if command == "blueprints" and count == 1 {
            { ..model, inspect: if model.inspect == "blueprints" { "" } else { "blueprints" } }
        } else if command == "help" and count == 1 {
            { ..model, inspect: if model.inspect == "help" { "" } else { "help" } }
        } else if command == "blueprint" {
            handle_blueprint(model, List.drop_first(args, 1))
        } else if text == "" {
            model
        } else {
            reject(model, "Unknown or invalid command - nothing changed. Press [Help] for the command list, or [Hint] for the next move.")
        }
    }
}

max_blueprints : U64
max_blueprints = 16

## Cells that differ between two grids. Loading a blueprint counts
## these against the win bonus like painting them, so a contraption
## prepared in an earlier level (blueprints survive restart, next and
## new) cannot be dropped in for a free maximum bonus; loading back a
## scene you just saved on this level costs only what changed since.
count_diff : List(U64), List(U64) -> U64
count_diff = |a, b| List.len(List.keep_if(RocList.range(0, width * height), |i| (List.get(a, i) ?? empty) != (List.get(b, i) ?? empty)))

handle_blueprint : Model, List(Str) -> Model
handle_blueprint = |model, args| {
    sub = RocText.lowercase(List.get(args, 0) ?? "")
    name = Str.trim(Str.join_with(List.drop_first(args, 1), " "))
    if sub == "list" and List.len(args) == 1 {
        { ..model, inspect: if model.inspect == "blueprints" { "" } else { "blueprints" } }
    } else if sub == "export" {
        if name == "" {
            { ..model, inspect: "graph" }
        } else if List.any(model.blueprints, |bp| bp.name == name) {
            { ..model, inspect: "graph:${name}" }
        } else {
            reject(model, "No blueprint with that name to export - blueprint list shows the saved names.")
        }
    } else if sub == "save" and name != "" {
        bp : Blueprint
        bp = { name: name, seed: model.seed, tick: model.tick, hash: grid_hash(model.grid), grid: model.grid }
        kept = List.keep_if(model.blueprints, |existing| existing.name != name)
        updated = List.append(kept, bp)
        capped = if List.len(updated) > max_blueprints {
            List.drop_first(updated, List.len(updated) - max_blueprints)
        } else {
            updated
        }
        { ..model, blueprints: capped, inspect: "" }
    } else if sub == "load" and name != "" and model.status == 0 {
        match List.find_first(model.blueprints, |bp| bp.name == name) {
            Ok(bp) => clamp_progress({ ..model, grid: bp.grid, tick: bp.tick, paints: model.paints + count_diff(model.grid, bp.grid), inspect: "" })
            Err(_) => reject(model, "No blueprint with that name to load - blueprint list shows the saved names.")
        }
    } else if sub == "load" {
        load_message = if model.status == 0 { "Blueprint load takes a saved name - blueprint list shows them." } else { "This level is ${status_name(model.status)} and frozen, so blueprints cannot be loaded - press [Restart], or [Next] after a win." }
        reject(model, load_message)
    } else if sub == "delete" and name != "" {
        next_bps = List.keep_if(model.blueprints, |bp| bp.name != name)
        if List.len(next_bps) == List.len(model.blueprints) { reject(model, "No blueprint with that name to delete - blueprint list shows the saved names.") } else { { ..model, blueprints: next_bps, inspect: "" } }
    } else {
        reject(model, "Use blueprint save <name>, load <name>, list, export [name] or delete <name>.")
    }
}

## The element for a name, or 8 when unknown (smoke cannot be picked).
element_index : Str -> U64
element_index = |name| List.fold(RocList.range(0, 8), 8, |found, k| if found == 8 and (List.get(names, k) ?? "") == name { k } else { found })

## Host ticks advance one step, except while an inspection view (hint,
## help, blueprints, graph) is open: the clock is held so reading never
## burns the deadline or makes the view vanish. An invalid-command
## NOTICE does not hold the clock - the next host tick advances and
## clears it, so it cannot be farmed as a pause. A typed tick/play
## still advances and closes any view. A primary click, press or drag
## paints with the current element and brush; a secondary one erases.
## x and y are the grid column and row.
update_event : Model, Str -> Model
update_event = |model, raw| match RocJson.decode(raw) {
    Ok(doc) => {
        if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
            if model.status == 0 and (model.inspect == "" or Str.starts_with(model.inspect, "error:")) {
                { ..advance(model, 1), inspect: "" }
            } else {
                model
            }
        } else {
            event = RocJson.get_string_or(doc, "event", "")
            button = RocJson.get_string_or(doc, "button", "")
            valid = RocJson.get_string_or(doc, "type", "") == "pointer" and (event == "release" or event == "press" or event == "drag") and RocJson.has_number_u64(doc, "x") and RocJson.has_number_u64(doc, "y") and (button == "primary" or button == "secondary")
            x = RocJson.get_number_u64_or(doc, "x", 0)
            y = RocJson.get_number_u64_or(doc, "y", 0)
            if valid and x < width and y < height and model.status == 0 {
                { ..paint(model, x, y, if button == "primary" { model.element } else { empty }), inspect: "" }
            } else if valid and x < width and y < height {
                reject(model, "This level is ${status_name(model.status)} and frozen - press [Restart] to retry it, or [Next] after a win.")
            } else {
                model
            }
        }
    }
    Err(_) => model
}

## Paint a square of side 1, 3 or 5 (brush 1, 2 or 3) centred on x, y,
## clipped to the grid. Painted cells count against the win bonus.
paint : Model, U64, U64, U64 -> Model
paint = |model, x, y, e| {
    reach = model.brush - 1
    x0 = if x >= reach { x - reach } else { 0 }
    y0 = if y >= reach { y - reach } else { 0 }
    x1 = RocNum.min_u64(width - 1, x + reach)
    y1 = RocNum.min_u64(height - 1, y + reach)
    edited = { ..model, grid: fill_rect(model.grid, { e, x0, y0, x1, y1 }), paints: model.paints + (x1 - x0 + 1) * (y1 - y0 + 1) }
    if touches_collector(x0, y0, x1, y1) { clamp_progress(edited) } else { edited }
}

## ---- views -----------------------------------------------------------------------

count_of : List(U64), U64 -> U64
count_of = |grid, e| List.len(List.keep_if(grid, |c| element_of(c) == e))

rows_text : List(U64) -> List(Str)
rows_text = |grid| List.map(RocList.range(0, height), |y| Str.join_with(List.map(RocList.range(0, width), |x| List.get(glyphs, element_of(List.get(grid, y * width + x) ?? 0)) ?? "?"), ""))

## A 32-bit FNV-1a hash of the cells, for replay checks.
grid_hash : List(U64) -> U64
grid_hash = |grid| List.fold(grid, 2166136261, |h, c| U64.bitwise_xor(h, c) * 16777619 % 4294967296)

counts_json : List(U64) -> RocJson
counts_json = |grid| RocJson.Object(List.map(RocList.range(1, 9), |e| { key: List.get(names, e) ?? "?", value: RocJson.Number(count_of(grid, e).to_str()) }))

blueprint_json : Blueprint -> RocJson
blueprint_json = |bp| RocJson.Object([
    { key: "schema", value: RocJson.String("id.sand-blueprint/v1") },
    { key: "name", value: RocJson.String(bp.name) },
    { key: "seed", value: RocJson.Number(bp.seed.to_str()) },
    { key: "tick", value: RocJson.Number(bp.tick.to_str()) },
    { key: "width", value: RocJson.Number(width.to_str()) },
    { key: "height", value: RocJson.Number(height.to_str()) },
    { key: "hash", value: RocJson.Number(bp.hash.to_str()) },
    { key: "counts", value: counts_json(bp.grid) },
    { key: "rows", value: RocJson.from_strings(rows_text(bp.grid)) },
    { key: "grid", value: RocJson.from_strings(hex_rows(bp.grid)) },
])

blueprint_ops : Blueprint, U64 -> List(Graph.Operation)
blueprint_ops = |bp, base_idx| {
    ref = "$${base_idx.to_str()}"
    doc_json = RocJson.encode_or(blueprint_json(bp), "{}")
    base = [
        Document("falling-sand-lab:blueprint:${bp.name}", doc_json),
        TextProperty(ref, "schema", "id.sand-blueprint/v1"),
        TextProperty(ref, "app_id", "falling-sand-lab"),
        TextProperty(ref, "name", bp.name),
        IntProperty(ref, "seed", U64.to_i64_wrap(bp.seed)),
        IntProperty(ref, "tick", U64.to_i64_wrap(bp.tick)),
        IntProperty(ref, "hash", U64.to_i64_wrap(bp.hash)),
        Link(ref, "created_by", "falling-sand-lab", "sand-blueprint", Bool.False),
    ]
    List.fold(RocList.range(1, 9), base, |acc, e| {
        n = count_of(bp.grid, e)
        if n > 0 {
            ename = List.get(names, e) ?? "unknown"
            List.append(acc, Link(ref, "uses_element", "element:${ename}", n.to_str(), Bool.False))
        } else {
            acc
        }
    })
}

export_targets : Model, Str -> List(Blueprint)
export_targets = |model, target_name| {
    if target_name != "" {
        List.keep_if(model.blueprints, |bp| bp.name == target_name)
    } else if List.is_empty(model.blueprints) {
        [{ name: "current", seed: model.seed, tick: model.tick, hash: grid_hash(model.grid), grid: model.grid }]
    } else {
        model.blueprints
    }
}

graph_records_json : Model, Str -> Str
graph_records_json = |model, target_name| {
    bps = export_targets(model, target_name)
    ops = List.fold(bps, [], |acc, bp| List.concat(acc, blueprint_ops(bp, List.len(acc))))
    match Graph.plan(ops) {
        Ok(json) => json
        Err(_) => "{\"operations\":[]}"
    }
}

blueprints_view : Model -> Str
blueprints_view = |model| {
    head = "BLUEPRINTS (${List.len(model.blueprints).to_str()}/${max_blueprints.to_str()})"
    items =
        if List.is_empty(model.blueprints) {
            ["  (none saved yet)"]
        } else {
            List.map(model.blueprints, |bp| {
                cells = List.fold(RocList.range(1, 9), 0.U64, |acc, e| acc + count_of(bp.grid, e))
                "  ${bp.name}  seed=${bp.seed.to_str()} tick=${bp.tick.to_str()} hash=${bp.hash.to_str()} cells=${cells.to_str()}"
            })
        }
    help = "blueprint save <name>, blueprint load <name> (changed cells count against the win bonus), blueprint export [name], blueprint delete <name>, graph. Type blueprints again to close; the host clock is held while this is open."
    buttons = "Buttons: [Tick] [Sand] [Water] [Oil] [Fire] [Wood] [Acid] [Wall] [Erase] [Brush] [Clear] [Restart] [Next] [Hint] [Help]"
    Str.join_with(List.concat([head], List.concat(items, [help, buttons])), "\n")
}

## Contextual next move for the current contract. Shown while the host
## clock is held (inspect == "hint"); hint again, or tick/play, resumes.
hint_view : Model -> Str
hint_view = |model| {
    target = target_of(model.level)
    target_name = List.get(names, target) ?? "?"
    need = RocNum.sub_floor(quota_of(model.level), model.progress)
    drop_x1 = 27 + RocNum.min_u64(need, 8)
    tip =
        if target == sand {
            "Sand sinks through water, oil and acid, so drop it straight through the basin."
        } else if target == oil {
            "Oil floats on water and catches fire at once - keep fire away from the drop zone."
        } else if target == acid {
            "Acid dissolves sand and wood (and itself), so clear a clean fall line first."
        } else {
            "Water sinks below oil and puts out fire, so douse flames before they spread."
        }
    collector_target = collector_count(model.grid, target)
    collector_blocked = List.fold(RocList.range(17, 19), 0.U64, |acc, y| List.fold(RocList.range(28, 40), acc, |row_acc, x| {
        c = element_of(List.get(model.grid, y * width + x) ?? empty)
        blocked = if target == sand { c == wood or c == wall } else { c != empty and c != target }
        if blocked { row_acc + 1 } else { row_acc }
    }))
    collector_note =
        if model.status == 0 and collector_target > model.progress {
            "Collector already holds ${collector_target.to_str()} ${target_name} but progress is only ${model.progress.to_str()}: only net arrivals during ticks count, so erase the collector first (pick erase, then rect 28 17 39 18), then drop fresh ${target_name} in from above."
        } else if model.status == 0 and collector_blocked > 0 {
            "Collector has ${collector_blocked.to_str()} cells that are not ${target_name} in the way - erase them (pick erase, then rect 28 17 39 18; erasing the collector gives back credit for delivered cells there) or drop around them. Delivered cells must stay in the collector to keep credit."
        } else {
            "Delivered ${target_name} must stay in the collector (rows 17-18) to keep credit, so contain liquids with a wall at x27 and a floor at row 19; draining or passing straight through gives the credit back."
        }
    move_line =
        if model.status == 1 {
            "Level won. Press [Next] (next/continue) for level ${(model.level + 1).to_str()}, or [Restart] to replay for a better bonus."
        } else if model.status == 2 {
            "Time up at ${model.progress.to_str()}/${quota_of(model.level).to_str()}. Press [Restart] (restart/retry), then drop ${target_name} from above the collector right away."
        } else if model.ticks_left <= 30 {
            "DANGER: ${model.ticks_left.to_str()} ticks left. Drop now: pick ${target_name}, then rect 28 8 ${drop_x1.to_str()} 8, then tick - painting straight into rows 17-18 scores nothing."
        } else if model.progress == 0 {
            "Nothing delivered yet. Try: pick ${target_name}, then rect 28 8 ${drop_x1.to_str()} 8, then tick 40 and watch it fall into the collector (x28-39, rows 17-18)."
        } else {
            "${need.to_str()} more ${target_name} to go. Drop the next batch above the collector: rect 28 8 ${drop_x1.to_str()} 8, then tick. Erasing or clearing the collector gives the credit back."
        }
    Str.join_with([
        "HINT level ${model.level.to_str()}: deliver ${quota_of(model.level).to_str()} ${target_name} into the collector (x28-39, rows 17-18). Progress ${model.progress.to_str()}/${quota_of(model.level).to_str()}  score ${model.score.to_str()}  ticks-left ${model.ticks_left.to_str()}  ${target_name} on grid ${count_of(model.grid, target).to_str()}",
        move_line,
        collector_note,
        tip,
        "Deliveries score 25 each; the win bonus is ticks-left/5 minus cells painted (clear counts 20), so using material already in the scene scores best.",
        "PAUSED: the host clock is held while this is open. Type hint again to close, or tick/play to resume.",
        "Buttons: [Tick] [Sand] [Water] [Oil] [Fire] [Wood] [Acid] [Wall] [Erase] [Brush] [Clear] [Restart] [Next] [Hint] [Help]",
    ], "\n")
}

## Full command list. Shown while the host clock is held
## (inspect == "help"); help again, or tick/play, resumes.
help_view : Model -> Str
help_view = |model| {
    target_name = List.get(names, target_of(model.level)) ?? "?"
    Str.join_with([
        "HELP - Falling Sand Lab, level ${model.level.to_str()}",
        "GOAL: deliver ${quota_of(model.level).to_str()} ${target_name} into the collector (x28-39, rows 17-18) before the ticks run out. Drop it in from above; painting straight in does not count. Progress ${model.progress.to_str()}/${quota_of(model.level).to_str()}  score ${model.score.to_str()}  ticks-left ${model.ticks_left.to_str()}",
        "tick/step/play/go/wait [n] - advance the simulation (typed ticks also close this view)",
        "pick <sand|water|oil|fire|wood|acid|wall|erase>, or just the element name - choose what to paint; brush [1-3] cycles or sets the brush",
        "paint x y, rect x0 y0 x1 y1 - paint cells (counted against the win bonus); clear empties the grid (counts 20, gives back collector credit). Delivered cells must stay in the collector: draining or passing through gives progress and points back",
        "hint - a contextual next move; help - this list; both hold the host clock while open. Invalid or dead commands (Next before a win, editing a finished level) show a NOTICE, change nothing, and do not hold the clock",
        "restart/retry/again/reset - retry this level, score rolled back; next/continue - next level, only after a win; new <seed> - fresh level 1, blueprints kept",
        "blueprint save|load|list|export|delete <name>, blueprints, graph - saved contraptions and ID-graph export (loading cannot bank collector credit, and cells it changes count against the win bonus like painting them)",
        "PAUSED: the host clock is held while this is open. Type help again to close, or tick/play to resume.",
        "Buttons: [Tick] [Sand] [Water] [Oil] [Fire] [Wood] [Acid] [Wall] [Erase] [Brush] [Clear] [Restart] [Next] [Hint] [Help]",
    ], "\n")
}

view : Model -> Str
view = |model| {
    if Str.starts_with(model.inspect, "error:") {
        notice = match Str.from_utf8(List.drop_first(Str.to_utf8(model.inspect), 6)) {
            Ok(s) => s
            Err(_) => ""
        }
        main_view(model, notice)
    } else if model.inspect == "hint" {
        hint_view(model)
    } else if model.inspect == "help" {
        help_view(model)
    } else if model.inspect == "blueprints" {
        blueprints_view(model)
    } else if model.inspect == "graph" {
        graph_records_json(model, "")
    } else if Str.starts_with(model.inspect, "graph:") {
        target = match Str.from_utf8(List.drop_first(Str.to_utf8(model.inspect), 6)) {
            Ok(s) => s
            Err(_) => ""
        }
        graph_records_json(model, target)
    } else {
        main_view(model, "")
    }
}

## The grid view, with an invalid-command NOTICE line when one is set.
main_view : Model, Str -> Str
main_view = |model, notice| {
    head = "FALLING SAND LAB seed=${model.seed.to_str()} tick=${model.tick.to_str()} - painting ${List.get(names, model.element) ?? "?"}, brush ${model.brush.to_str()}"
    target_name = List.get(names, target_of(model.level)) ?? "?"
    goal = "GOAL level ${model.level.to_str()}: deliver ${quota_of(model.level).to_str()} ${target_name} into the collector (x28-39, rows 17-18) - drop it in from above, painting straight in does not count, and delivered cells must stay there. Progress ${model.progress.to_str()}/${quota_of(model.level).to_str()}  score ${model.score.to_str()}  ticks-left ${model.ticks_left.to_str()}"
    edge = "+${Str.join_with(List.repeat("-", width), "")}+"
    body = List.map(rows_text(model.grid), |row| "|${row}|")
    tally = Str.join_with(List.map(RocList.range(1, 9), |e| "${List.get(glyphs, e) ?? "?"} ${List.get(names, e) ?? "?"} ${count_of(model.grid, e).to_str()}"), "  ")
    status_line =
        if model.status == 1 {
            "YOU WIN level ${model.level.to_str()}! Score ${model.score.to_str()}. Press [Next] (or type next/continue) for level ${(model.level + 1).to_str()}, or [Restart] to replay this level."
        } else if model.status == 2 {
            "TIME UP - level ${model.level.to_str()} failed at ${model.progress.to_str()}/${quota_of(model.level).to_str()} ${target_name} delivered. Press [Restart] (or type restart/retry) to try again."
        } else if model.ticks_left <= 30 {
            "DANGER: only ${model.ticks_left.to_str()} ticks left - drop ${RocNum.sub_floor(quota_of(model.level), model.progress).to_str()} more ${target_name} above the collector NOW (see [Hint]), or [Restart]."
        } else if model.ticks_left <= 100 {
            "WARNING: only ${model.ticks_left.to_str()} ticks left - deliver ${RocNum.sub_floor(quota_of(model.level), model.progress).to_str()} more ${target_name} into the collector, or [Restart]."
        } else {
            "Deliveries score 25 each and must stay in the collector to keep credit; winning adds ticks-left/5 minus cells painted (clear counts 20), so drop the ${target_name} you already have. [Hint] suggests a move; [Next] unlocks on a win."
        }
    buttons = "Buttons: [Tick] [Sand] [Water] [Oil] [Fire] [Wood] [Acid] [Wall] [Erase] [Brush] [Clear] [Restart] [Next] [Hint] [Help]"
    help = "hint, help, tick/step/play [n], pick <sand|water|oil|fire|wood|acid|wall|erase> or just the element name, brush [1-3], paint x y, rect x0 y0 x1 y1, blueprint <save|load|list|export|delete>, graph, clear, restart/retry/reset, next/continue, new <seed>"
    foot = if notice == "" { [edge, tally, status_line, buttons, help] } else { [edge, tally, "NOTICE: ${notice}", status_line, buttons, help] }
    Str.join_with(List.concat(List.concat([head, goal, edge], body), foot), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## The lab runs on the host's tick clock.
wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    graph_val = match RocJson.decode(graph_records_json(model, "")) {
        Ok(v) => v
        Err(_) => RocJson.Object([{ key: "operations", value: RocJson.Array([]) }])
    }
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("falling-sand-lab") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "tick", value: RocJson.Number(model.tick.to_str()) },
            { key: "width", value: RocJson.Number(width.to_str()) },
            { key: "height", value: RocJson.Number(height.to_str()) },
            { key: "element", value: RocJson.String(List.get(names, model.element) ?? "?") },
            { key: "brush", value: RocJson.Number(model.brush.to_str()) },
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "progress", value: RocJson.Number(model.progress.to_str()) },
            { key: "quota", value: RocJson.Number(quota_of(model.level).to_str()) },
            { key: "target", value: RocJson.String(List.get(names, target_of(model.level)) ?? "?") },
            { key: "ticks_left", value: RocJson.Number(model.ticks_left.to_str()) },
            { key: "status", value: RocJson.String(status_name(model.status)) },
            { key: "paints", value: RocJson.Number(model.paints.to_str()) },
            { key: "counts", value: counts_json(model.grid) },
            { key: "hash", value: RocJson.Number(grid_hash(model.grid).to_str()) },
            { key: "rows", value: RocJson.from_strings(rows_text(model.grid)) },
            { key: "blueprints", value: RocJson.Array(List.map(model.blueprints, blueprint_json)) },
            { key: "graph_records", value: graph_val },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("falling-sand-lab") },
                    { key: "result_kind", value: RocJson.String("sandbox") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String(if model.status == 1 { "won" } else if model.status == 2 { "lost" } else { "in_progress" }) },
                    { key: "summary", value: RocJson.String("tick ${model.tick.to_str()}, ${count_of(model.grid, sand).to_str()} sand, ${count_of(model.grid, water).to_str()} water, level ${model.level.to_str()} score ${model.score.to_str()} progress ${model.progress.to_str()}/${quota_of(model.level).to_str()}") },
                ]),
            },
        ]),
        "{}",
    )
}

## ---- snapshot and restore ------------------------------------------------------

hex_digits : List(U8)
hex_digits = Str.to_utf8("0123456789abcdef")

hex_cell : U64 -> List(U8)
hex_cell = |c| [List.get(hex_digits, c / 16 % 16) ?? 48, List.get(hex_digits, c % 16) ?? 48]

hex_rows : List(U64) -> List(Str)
hex_rows = |grid| List.map(RocList.range(0, height), |y| { match Str.from_utf8(List.fold(RocList.range(0, width), [], |acc, x| List.concat(acc, hex_cell(List.get(grid, y * width + x) ?? 0)))) {
    Ok(t) => t
    Err(_) => ""
} })

hex_value : U8 -> U64
hex_value = |b| if b >= 48 and b <= 57 { b.to_u64() - 48 } else if b >= 97 and b <= 102 { b.to_u64() - 87 } else { 99 }

## Cells from hex rows, or Err when the text is not a valid grid.
grid_from_hex : List(Str) -> Try(List(U64), [Bad])
grid_from_hex = |rows| {
    bytes = List.fold(rows, [], |acc, row| List.concat(acc, Str.to_utf8(row)))
    if List.len(rows) != height or List.len(bytes) != width * height * 2 {
        Err(Bad)
    } else {
        cells = List.map(RocList.range(0, width * height), |i| hex_value(List.get(bytes, 2 * i) ?? 0) * 16 + hex_value(List.get(bytes, 2 * i + 1) ?? 0))
        if List.all(cells, |c| c < 256 and element_of(c) <= smoke and (life_of(c) == 0 or element_of(c) == fire or element_of(c) == smoke)) { Ok(cells) } else { Err(Bad) }
    }
}

## The complete state: seed, tick, brush, element and every cell, with the
## grid hash as a check. Arcade fields and blueprints are appended only
## when non-default/non-empty so legacy snapshots keep their exact
## canonical encoding; restore derives a fresh level-1 contract (clock
## from the saved tick) when the arcade fields are absent.
snapshot : Model -> Str
snapshot = |model| {
    base = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "element", value: RocJson.Number(model.element.to_str()) },
        { key: "brush", value: RocJson.Number(model.brush.to_str()) },
        { key: "grid", value: RocJson.from_strings(hex_rows(model.grid)) },
        { key: "hash", value: RocJson.Number(grid_hash(model.grid).to_str()) },
    ]
    arcade_default = model.level == 1 and model.score == 0 and model.progress == 0 and model.ticks_left == deadline_of(1) and model.status == 0 and model.paints == 0 and model.start_score == 0
    with_arcade = if arcade_default {
        base
    } else {
        List.concat(base, [
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "score", value: RocJson.Number(model.score.to_str()) },
            { key: "progress", value: RocJson.Number(model.progress.to_str()) },
            { key: "ticks_left", value: RocJson.Number(model.ticks_left.to_str()) },
            { key: "status", value: RocJson.Number(model.status.to_str()) },
            { key: "paints", value: RocJson.Number(model.paints.to_str()) },
            { key: "start_score", value: RocJson.Number(model.start_score.to_str()) },
        ])
    }
    fields = if List.is_empty(model.blueprints) {
        with_arcade
    } else {
        List.append(with_arcade, { key: "blueprints", value: RocJson.Array(List.map(model.blueprints, blueprint_json)) })
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

decode_blueprints : RocJson -> List(Blueprint)
decode_blueprints = |doc| match RocJson.as_array(RocJson.get_or_null(doc, "blueprints")) {
    Ok(items) => List.fold(items, [], |acc, item| {
        name = RocJson.get_string_or(item, "name", "")
        match grid_from_hex(RocJson.get_strings_or(item, "grid", [])) {
            Ok(g) =>
                if name != "" and grid_hash(g) == RocJson.get_number_u64_or(item, "hash", 0) {
                    List.append(acc, { name: name, seed: RocJson.get_number_u64_or(item, "seed", 0), tick: RocJson.get_number_u64_or(item, "tick", 0), hash: grid_hash(g), grid: g })
                } else {
                    acc
                }
            Err(_) => acc
        }
    })
    Err(_) => []
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        element = RocJson.get_number_u64_or(doc, "element", 0)
        brush = RocJson.get_number_u64_or(doc, "brush", 0)
        saved_tick = RocJson.get_number_u64_or(doc, "tick", 0)
        has_arcade = RocJson.has_number_u64(doc, "level")
        level = if has_arcade { RocJson.get_number_u64_or(doc, "level", 0) } else { 1 }
        score = RocJson.get_number_u64_or(doc, "score", 0)
        progress = RocJson.get_number_u64_or(doc, "progress", 0)
        ticks_left = if has_arcade { RocJson.get_number_u64_or(doc, "ticks_left", 0) } else { RocNum.sub_floor(deadline_of(1), saved_tick) }
        status = if has_arcade { RocJson.get_number_u64_or(doc, "status", 0) } else if saved_tick >= deadline_of(1) { 2 } else { 0 }
        paints = RocJson.get_number_u64_or(doc, "paints", 0)
        start_score = RocJson.get_number_u64_or(doc, "start_score", 0)
        arcade_ok =
            if has_arcade {
                level >= 1 and level <= 1000 and progress <= quota_of(level) and ticks_left <= deadline_of(level) and status <= 2 and paints <= 1000000 and start_score <= score and RocJson.has_number_u64(doc, "score") and RocJson.has_number_u64(doc, "progress") and RocJson.has_number_u64(doc, "ticks_left") and RocJson.has_number_u64(doc, "status") and RocJson.has_number_u64(doc, "paints") and RocJson.has_number_u64(doc, "start_score")
            } else {
                Bool.True
            }
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "tick") and element < 8 and brush >= 1 and brush <= 3 and arcade_ok
        match grid_from_hex(RocJson.get_strings_or(doc, "grid", [])) {
            Ok(grid) =>
                if well_formed and grid_hash(grid) == RocJson.get_number_u64_or(doc, "hash", 0) {
                    { seed: RocJson.get_number_u64_or(doc, "seed", 0), tick: saved_tick, grid, element, brush, blueprints: decode_blueprints(doc), inspect: "", level, score, progress, ticks_left, status, paints, start_score }
                } else {
                    init(0)
                }
            Err(_) => init(0)
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

set_flag : List(Bool), U64 -> List(Bool)
set_flag = |list, i| match List.set(list, i, Bool.True) {
    Ok(next) => next
    Err(_) => list
}

## ---- deterministic test oracle -------------------------------------------------

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

click : Str, Str, U64, U64 -> Str
click = |button, event, x, y| "{\"type\":\"pointer\",\"event\":\"${event}\",\"button\":\"${button}\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

host_tick : Str
host_tick = "{\"cap\":\"time.tick\"}"

hash_at : U64, U64 -> U64
hash_at = |seed, ticks| grid_hash(advance(init(seed), ticks).grid)

## Grid hashes match an independent reference simulation of the same rules
## (the Python model this app was designed against).
expect hash_at(0, 0) == 3585495984 and hash_at(1, 0) == 3458627909 and hash_at(2, 0) == 2725731301
expect hash_at(0, 1) == 2907724413
expect hash_at(0, 10) == 2922710592
expect hash_at(0, 40) == 548005838 and hash_at(0, 60) == 1405485328
expect hash_at(2, 40) == 3665180538
expect hash_at(1, 60) == 758519125

## The same seed and inputs give the same state; ticks by command and by
## host event agree.
expect init(5) == init(5) and advance(init(5), 12) == advance(init(5), 12)
expect play(init(1), ["tick 3"]) == play(init(1), [host_tick, host_tick, "tick"])

## Without fire or acid, sand and water are conserved.
expect {
    m = advance(init(1), 60)
    count_of(m.grid, sand) == 56 and count_of(m.grid, water) == 60 and count_of(m.grid, wall) == 64
}

## Sand falls through water; fire burns wood and oil and leaves smoke;
## acid dissolves sand.
expect {
    m0 = play(init(0), ["clear", "pick water", "rect 10 15 12 19", "pick sand", "paint 11 14"])
    m = advance(m0, 5)
    element_of(List.get(m.grid, 19 * width + 11) ?? 0) == sand and count_of(m.grid, water) == 15
}
expect {
    m0 = play(init(0), ["clear", "pick wall", "rect 0 19 39 19", "pick wood", "rect 5 18 30 18", "pick fire", "paint 5 17"])
    m = advance(m0, 120)
    count_of(m0.grid, wood) == 26 and count_of(m.grid, wood) == 0 and count_of(m.grid, fire) == 0
}
expect {
    m0 = play(init(0), ["clear", "pick wall", "rect 2 15 2 19", "rect 9 15 9 19", "rect 2 19 9 19", "pick oil", "rect 3 16 8 18", "pick fire", "paint 3 15"])
    m1 = advance(m0, 1)
    m = advance(m0, 40)
    count_of(m1.grid, smoke) + count_of(m1.grid, fire) > 1 and count_of(m.grid, oil) == 0
}
expect {
    m0 = play(init(0), ["clear", "pick wall", "rect 0 19 39 19", "pick acid", "rect 10 15 20 18", "pick sand", "rect 12 5 18 8"])
    m = advance(m0, 80)
    count_of(m0.grid, sand) == 28 and count_of(m.grid, sand) < 28 and count_of(m.grid, acid) < 44
}

## Water next to fire puts it out.
expect {
    m0 = play(init(0), ["clear", "pick wall", "rect 0 19 39 19", "pick fire", "paint 10 18", "pick water", "paint 11 18"])
    m = advance(m0, 1)
    element_of(List.get(m.grid, 18 * width + 10) ?? 0) == smoke
}

## Brushes and pointer painting.
expect {
    m = play(init(0), ["clear", "brush 2", "pick wood", "paint 0 0"])
    count_of(m.grid, wood) == 4
}
expect {
    m = play(init(0), ["clear", "brush 3", "pick wall"])
    painted = update(m, 0, click("primary", "drag", 20, 10))
    erased = update(painted, 0, click("secondary", "release", 20, 10))
    count_of(painted.grid, wall) == 25 and count_of(erased.grid, wall) == 0
}

## Illegal input changes no game state but is no longer silent: typed
## mistakes show a NOTICE over the grid (with the button row), an empty
## line and malformed host events stay quiet no-ops, and the notice
## does not hold the host clock.
expect {
    m = init(2)
    buttons = "Buttons: [Tick] [Sand] [Water] [Oil] [Fire] [Wood] [Acid] [Wall] [Erase] [Brush] [Clear] [Restart] [Next] [Hint] [Help]"
    List.all(["tick 0", "tick 501", "pick smoke", "pick sand", "brush 4", "brush 1", "paint 40 0", "paint 0 20", "rect 5 5 4 6", "new x", "fly"], |bad| {
        next_m = update(m, 0, bad)
        next_m.grid == m.grid and next_m.tick == m.tick and next_m.score == m.score and
            next_m.element == m.element and next_m.brush == m.brush and
            Str.contains(view(next_m), "NOTICE:") and Str.contains(view(next_m), buttons)
    }) and
        Str.contains(view(update(m, 0, "fly")), "Unknown or invalid command") and
        update(m, 0, "") == m and
        List.all([click("middle", "release", 1, 1), click("primary", "release", 40, 1), click("primary", "hover", 1, 1), "{bad"], |bad| update(m, 0, bad) == m) and
        (play(m, ["fly", host_tick])).tick == 1 and (play(m, ["fly", host_tick])).inspect == ""
}

## Snapshot and restore round-trip, and a restored lab continues exactly.
expect {
    m = play(init(2), ["tick 25", "pick fire", "brush 2", "paint 20 9"])
    back = restore(snapshot(m))
    back == m and advance(back, 30) == advance(m, 30) and snapshot(advance(back, 30)) == snapshot(advance(m, 30))
}
expect restore("{}") == init(0)
expect {
    m = advance(init(1), 5)
    doc = |h| RocJson.encode_or(
        RocJson.Object([
            { key: "version", value: RocJson.Number("1") },
            { key: "seed", value: RocJson.Number("1") },
            { key: "tick", value: RocJson.Number("5") },
            { key: "element", value: RocJson.Number("1") },
            { key: "brush", value: RocJson.Number("1") },
            { key: "grid", value: RocJson.from_strings(hex_rows(m.grid)) },
            { key: "hash", value: RocJson.Number(h.to_str()) },
        ]),
        "{}",
    )
    restore(doc(grid_hash(m.grid) + 1)) == init(0) and restore(doc(grid_hash(m.grid))) == m
}

## The view frames the grid and tallies the elements.
expect {
    v = view(init(1))
    Str.contains(v, "FALLING SAND LAB seed=1 tick=0") and Str.contains(v, ": sand 56") and Str.contains(v, "~ water 60") and Str.contains(v, "|XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX|")
}

## Blueprint save/load/list/delete and ID-graph triple export.
expect {
    m0 = play(init(0), ["clear", "pick sand", "rect 5 5 6 6", "blueprint save pile\"1"])
    m1 = play(m0, ["clear", "blueprint load pile\"1"])
    exported = view(update(m0, 0, "blueprint export pile\"1"))
    listed = view(update(m0, 0, "blueprint list"))
    rec = records(m0)
    deleted = update(m0, 0, "blueprint delete pile\"1")
    List.len(m0.blueprints) == 1 and
        count_of(m1.grid, sand) == 4 and
        Str.contains(listed, "BLUEPRINTS (1/16)") and
        Str.contains(exported, "\"op\":\"document\"") and
        Str.contains(exported, "\"op\":\"link\"") and
        Str.contains(exported, "uses_element") and
        Str.contains(exported, "pile\\\"1") and
        Str.contains(rec, "\"blueprints\":[") and
        Str.contains(rec, "\"graph_records\":{\"operations\":[") and
        List.is_empty(deleted.blueprints)
}
expect {
    m0 = play(init(1), ["blueprint save demo", "tick 3"])
    back = restore(snapshot(m0))
    List.len(back.blueprints) == 1 and back.tick == m0.tick and grid_hash(back.grid) == grid_hash(m0.grid)
}
expect {
    gview = view(update(init(1), 0, "graph"))
    Str.contains(gview, "falling-sand-lab:blueprint:current") and Str.contains(gview, "id.sand-blueprint/v1")
}

## Arcade contracts: quotas rise, deadlines shrink, targets cycle.
expect quota_of(1) == 8 and quota_of(2) == 10 and quota_of(9) == 22 and deadline_of(1) == 600 and deadline_of(2) == 560 and deadline_of(20) == 240
expect target_of(1) == sand and target_of(2) == oil and target_of(3) == acid and target_of(4) == water and target_of(5) == sand

## Play to completion: drop 8 sand above the collector, they sink
## through the basin water into it, the level is won and scored, the
## finished level is frozen, and next starts level 2 with score kept.
expect {
    won = play(init(0), ["rect 28 8 35 8", "tick 40"])
    next_m = update(won, 0, "next")
    won.status == 1 and won.progress == 8 and won.score > 200 and
        Str.contains(view(won), "YOU WIN level 1") and
        (update(won, 0, "paint 0 0")).grid == won.grid and Str.contains(view(update(won, 0, "paint 0 0")), "NOTICE: This level is won and frozen") and
        (update(won, 0, "tick")).tick == won.tick and Str.contains(view(update(won, 0, "tick")), "NOTICE:") and
        next_m.level == 2 and next_m.seed == 1 and next_m.status == 0 and
        next_m.progress == 0 and next_m.ticks_left == 560 and
        next_m.score == won.score and next_m.start_score == won.score and
        target_of(next_m.level) == oil and quota_of(next_m.level) == 10
}

## Painting straight into the collector scores nothing; only arrivals
## during ticks count.
expect {
    m = play(init(0), ["rect 28 17 31 18", "tick 5"])
    m.progress == 0 and m.score == 0 and m.status == 0
}

## Running out of ticks loses (with a warning first); the level freezes
## and restart/retry starts the same contract over.
expect {
    warned = play(init(0), ["tick 500"])
    lost = play(warned, ["tick 100"])
    retried = update(lost, 0, "again")
    warned.status == 0 and warned.ticks_left == 100 and Str.contains(view(warned), "WARNING: only 100 ticks left") and
        lost.status == 2 and lost.ticks_left == 0 and Str.contains(view(lost), "TIME UP") and
        (update(lost, 0, "tick")).tick == lost.tick and Str.contains(view(update(lost, 0, "tick")), "NOTICE: This level is lost and frozen") and
        (update(lost, 0, "next")).level == lost.level and Str.contains(view(update(lost, 0, "next")), "Next unlocks only after a win") and
        retried.status == 0 and retried.level == 1 and retried.tick == 0 and retried.ticks_left == 600 and retried.grid == (init(0)).grid
}

## Restart rolls the score back to the level start and keeps tools and
## blueprints; next before a win is a no-op.
expect {
    won = play(init(0), ["rect 28 8 35 8", "tick 40"])
    level2 = play(won, ["continue", "blueprint save keep", "water", "brush", "rect 28 8 31 8", "step 5"])
    restarted = update(level2, 0, "retry")
    (update(init(0), 0, "next")).level == 1 and Str.contains(view(update(init(0), 0, "next")), "Next unlocks only after a win") and
        level2.level == 2 and level2.element == water and level2.brush == 2 and
        restarted.level == 2 and restarted.seed == 1 and restarted.score == won.score and
        restarted.progress == 0 and restarted.element == water and restarted.brush == 2 and
        List.len(restarted.blueprints) == 1 and restarted.grid == (init(1)).grid
}

## Button words and plain aliases canonicalise to the existing commands,
## and the view declares the button row and the goal.
expect {
    m = play(init(0), ["Water", "Brush", "Erase", "step"])
    v = view(init(0))
    m.element == empty and m.brush == 2 and m.tick == 1 and
        play(init(0), ["go 3"]) == play(init(0), ["tick 3"]) and
        Str.contains(v, "GOAL level 1: deliver 8 sand into the collector") and
        Str.contains(v, "Buttons: [Tick] [Sand] [Water] [Oil] [Fire] [Wood] [Acid] [Wall] [Erase] [Brush] [Clear] [Restart] [Next] [Hint] [Help]")
}

## Arcade state survives a snapshot round-trip mid-level and after a
## win; a fresh level keeps the exact legacy snapshot encoding.
expect {
    mid = play(init(0), ["rect 28 8 31 8", "tick 20"])
    won = play(init(0), ["rect 28 8 35 8", "tick 40"])
    restore(snapshot(mid)) == mid and restore(snapshot(won)) == won and
        Str.contains(snapshot(init(0)), "\"level\"") == Bool.False and
        Str.contains(snapshot(won), "\"level\":1") and
        Str.contains(records(won), "\"status\":\"won\"") and
        Str.contains(records(won), "\"outcome\":\"won\"")
}


## Hint/help are real views (help used to just clear the inspection),
## and while any inspection view is open the host clock is held, so
## reading never burns the deadline; a typed play resumes and the
## level can still be played to a win.
expect {
    hinted = play(init(0), ["hint", host_tick, host_tick])
    helped = play(hinted, ["help", host_tick])
    closed = update(helped, 0, "help")
    won = play(closed, ["rect 28 8 35 8", "tick 40"])
    hinted.inspect == "hint" and hinted.tick == 0 and hinted.ticks_left == 600 and
        Str.contains(view(hinted), "HINT level 1: deliver 8 sand") and
        Str.contains(view(hinted), "rect 28 8 35 8") and
        Str.contains(view(hinted), "PAUSED") and
        helped.inspect == "help" and helped.tick == 0 and
        Str.contains(view(helped), "HELP - Falling Sand Lab") and
        closed.inspect == "" and
        won.status == 1 and won.progress == 8 and won.score > 200
}

## The last 30 ticks escalate WARNING to DANGER, running out loses,
## and restart/retry starts the same contract over.
expect {
    danger = play(init(0), ["tick 500", "tick 70"])
    lost = play(danger, ["tick 30"])
    retried = update(lost, 0, "retry")
    danger.ticks_left == 30 and Str.contains(view(danger), "DANGER: only 30 ticks left") and
        Str.contains(view(update(danger, 0, "hint")), "DANGER: 30 ticks left. Drop now") and
        lost.status == 2 and lost.ticks_left == 0 and Str.contains(view(lost), "TIME UP") and
        retried.status == 0 and retried.level == 1 and retried.ticks_left == 600 and retried.grid == (init(0)).grid
}

## Collector credit cannot be banked: delivering, then clearing or
## reloading a blueprint taken before the delivery, gives the progress
## and its points back - and the level can still be won honestly.
expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    reloaded = update(saved, 0, "blueprint load start")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    saved.progress == 4 and saved.score == 100 and
        cleared.progress == 0 and cleared.score == 0 and
        reloaded.progress == 0 and reloaded.score == 0 and reloaded.ticks_left == saved.ticks_left and
        won.status == 1 and won.progress == 8
}

## A fresh seed keeps saved blueprints (like restart/next do), and
## hint toggles closed again.
expect {
    m = play(init(0), ["blueprint save keep", "new 2"])
    toggled = play(m, ["hint", "hint"])
    m.level == 1 and m.seed == 2 and m.tick == 0 and List.len(m.blueprints) == 1 and
        toggled.inspect == "" and toggled.tick == 0
}

## Dropping the target straight through the collector (no floor under
## it) banks nothing: credit is clamped back as the cells leave during
## ticks. Building a floor and dropping again wins to completion.
expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    won = play(through, ["pick erase", "rect 28 19 39 19", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 35 15", "tick 5"])
    through.progress == 0 and through.score == 0 and through.status == 0 and
        collector_count(through.grid, sand) == 0 and count_of(through.grid, sand) == 8 and
        won.status == 1 and won.progress == 8 and won.score > 200 and
        Str.contains(view(won), "YOU WIN level 1")
}

## Draining delivered cells out through the collector floor (an edit
## that never touches rows 17-18) also gives progress and points back
## on the next tick; running the clock out then loses to completion,
## and restart starts the same contract over.
expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 20 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    drained = play(delivered, ["pick erase", "rect 28 19 39 19", "tick 3"])
    lost = play(drained, ["tick 500", "tick 92"])
    retried = update(lost, 0, "restart")
    delivered.progress == 4 and delivered.score == 100 and
        drained.progress == 0 and drained.score == 0 and drained.status == 0 and
        lost.status == 2 and lost.ticks_left == 0 and lost.progress == 0 and
        Str.contains(view(lost), "TIME UP") and
        retried.status == 0 and retried.level == 1 and retried.ticks_left == 600 and retried.grid == (init(0)).grid
}

## Dead and capitalised buttons answer instead of sitting silent:
## Next before a win explains itself (and does not pause the clock),
## NEXT/HINT work after a win, and blueprints toggles closed again
## like hint/help, declaring the same button row while open.
expect {
    early = update(init(0), 0, "Next")
    resumed = update(early, 0, host_tick)
    boards = play(init(0), ["blueprints", host_tick])
    closed = play(boards, ["blueprints", host_tick])
    won = play(init(0), ["rect 28 8 35 8", "tick 40"])
    level2 = update(won, 0, "NEXT")
    early.level == 1 and Str.contains(view(early), "NOTICE: Next unlocks only after a win") and
        resumed.tick == 1 and resumed.inspect == "" and
        boards.inspect == "blueprints" and boards.tick == 0 and
        Str.contains(view(boards), "Buttons: [Tick] [Sand] [Water] [Oil] [Fire] [Wood] [Acid] [Wall] [Erase] [Brush] [Clear] [Restart] [Next] [Hint] [Help]") and
        closed.inspect == "" and closed.tick == 1 and
        level2.level == 2 and level2.status == 0 and
        (update(init(0), 0, "HINT")).inspect == "hint"
}

## Blueprint loading is not free material: cells it changes count
## against the win bonus like painting them. Reloading this level's
## own drop after a restart costs exactly the 8 painted cells and
## still wins; a rig prepared on a cleared grid costs every cell it
## changes, wiping the bonus instead of farming a maximum one.
expect {
    reloaded = play(init(0), ["rect 28 8 35 8", "blueprint save drop", "restart", "blueprint load drop"])
    won = play(reloaded, ["tick 40"])
    rigged = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 35 15", "blueprint save rig", "restart", "blueprint load rig", "tick 5"])
    reloaded.paints == 8 and won.status == 1 and won.progress == 8 and won.score > 200 and
        rigged.status == 1 and rigged.progress == 8 and rigged.paints > 112 and rigged.score == 200
}

## The hint names a collector that cannot score as-is: one pre-filled
## with the target (only net arrivals count, so it must be emptied
## first) and one blocked by wood, instead of repeating a drop that
## would deliver nothing.
expect {
    filled = play(init(0), ["rect 28 17 35 18", "hint"])
    blocked = update(init(1), 0, "hint")
    filled.progress == 0 and
        Str.contains(view(filled), "Collector already holds 16 sand") and
        Str.contains(view(filled), "erase the collector first") and
        Str.contains(view(blocked), "Collector has 10 cells that are not sand")
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    through.progress == 0 and through.score == 0 and through.status == 0
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    collector_count(through.grid, sand) == 0
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    count_of(through.grid, sand) == 8
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    won = play(through, ["pick erase", "rect 28 19 39 19", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 35 15", "tick 5"])
    won.status == 1
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    won = play(through, ["pick erase", "rect 28 19 39 19", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 35 15", "tick 5"])
    won.progress == 8
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    won = play(through, ["pick erase", "rect 28 19 39 19", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 35 15", "tick 5"])
    won.score > 200 and Str.contains(view(won), "YOU WIN level 1")
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    delivered.progress == 4 and delivered.score == 100
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    drained = play(delivered, ["pick erase", "rect 28 19 39 19", "tick 3"])
    drained.progress == 0 and drained.score == 0 and drained.status == 0
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    drained = play(delivered, ["pick erase", "rect 28 19 39 19", "tick 3"])
    lost = play(drained, ["tick 500", "tick 92"])
    lost.status == 2 and lost.ticks_left == 0 and lost.progress == 0
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    drained = play(delivered, ["pick erase", "rect 28 19 39 19", "tick 3"])
    lost = play(drained, ["tick 500", "tick 92"])
    retried = update(lost, 0, "restart")
    Str.contains(view(lost), "TIME UP") and retried.status == 0 and retried.level == 1 and retried.ticks_left == 600 and retried.grid == (init(0)).grid
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    through.progress == 0
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    through.score == 0
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    through.status == 0
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    collector_count(through.grid, sand) == 2
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    collector_count(through.grid, sand) == 4
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    collector_count(through.grid, sand) == 8
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    delivered.progress == 4
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    delivered.score == 100
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    collector_count(delivered.grid, sand) == 4
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    collector_count(delivered.grid, sand) == 0
}

expect {
    through = play(init(0), ["clear", "rect 28 15 35 15", "tick 10"])
    through.status == 1 and through.progress == 8
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    collector_count(delivered.grid, sand) == 1
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    collector_count(delivered.grid, sand) == 2
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    collector_count(delivered.grid, sand) == 3
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    delivered.progress == 3 and delivered.score == 75
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 10"])
    collector_count(delivered.grid, sand) == 4 and delivered.progress == 4
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    count_of(delivered.grid, sand) == 4
}

expect {
    delivered = play(init(0), ["clear", "pick wall", "rect 28 19 39 19", "pick sand", "rect 28 15 31 15", "tick 5"])
    count_of(delivered.grid, sand) == 3
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    won.status == 1
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    won.progress == 8
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    w10 = play(cleared, ["rect 28 8 35 8", "tick 10"])
    collector_count(w10.grid, sand) == 8 and collector_settled(w10.grid, sand)
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    w10 = play(cleared, ["rect 28 8 35 8", "tick 10"])
    w10.progress == 8
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    saved.progress == 4 and saved.score == 100
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    cleared.progress == 0 and cleared.score == 0
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    reloaded = update(saved, 0, "blueprint load start")
    reloaded.progress == 0 and reloaded.score == 0
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    reloaded = update(saved, 0, "blueprint load start")
    reloaded.ticks_left == saved.ticks_left
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    count_of(cleared.grid, sand) == 4
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    count_of(won.grid, sand) == 12
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    collector_count(won.grid, sand) == 8
}

expect element_of(List.get(init(0).grid, 19 * width + 30) ?? 0) == wall

expect element_of(List.get(init(0).grid, 19 * width + 34) ?? 0) == wall

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    count_of(cleared.grid, sand) == 0
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    count_of(won.grid, sand) == 8
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    count_of(won.grid, sand) == 4
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    collector_count(won.grid, sand) == 4
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    collector_count(won.grid, sand) == 0
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    List.count_if(List.sublist(won.grid, { start: 720, len: 40 }), |c| element_of(c) == sand) == 8
}

expect {
    saved = play(init(0), ["blueprint save start", "rect 28 8 31 8", "tick 20"])
    cleared = update(saved, 0, "clear")
    won = play(cleared, ["rect 28 8 35 8", "tick 40"])
    List.count_if(List.sublist(won.grid, { start: 760, len: 40 }), |c| element_of(c) == sand) == 8
}
