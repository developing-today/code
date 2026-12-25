import lib.RocJson
import lib.RocText
import lib.RocList
import rng.Rng

# Ant Colony: pheromone foraging on a 24 by 12 grid.
#
# Twelve ants leave the nest and wander until they find one of three food
# sources placed from the seed. A searching ant marks the way home; an ant
# carrying food marks the way to the food, and each follows the other
# kind of trail. Trails evaporate a little every tick. Each season the
# colony must store a goal before the clock runs out; banking a season
# escalates to a higher goal on a shorter clock. Every number is a whole number, ants
# move in a fixed order, and all randomness comes from the seed, so the
# same seed and the same ticks always give the same colony.

Ant : { x : U64, y : U64, heading : U64, carrying : Bool }

Food : { x : U64, y : U64, left : U64 }

## `to_food` is laid by ants carrying food and `to_home` by searching
## ants, one value per cell in thousandths of a deposit.
Model : {
    seed : U64,
    rng : U64,
    ticks : U64,
    stored : U64,
    ants : List(Ant),
    food : List(Food),
    to_food : List(U64),
    to_home : List(U64),
    outcome : Str,
    scents : U64,
    scent_log : List(Str),
    season : U64,
    goal : U64,
    season_len : U64,
    paused : Bool,
    notice : Str,
    wins : U64,
    campaign : U64,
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
    program = { init, update, view, layout, records, wants, snapshot: kept_snapshot, restore: kept_restore }
}

width : U64
width = 24

height : U64
height = 12

cell_count : U64
cell_count = 288

nest_x : U64
nest_x = 2

nest_y : U64
nest_y = 6

ant_count : U64
ant_count = 12

source_count : U64
source_count = 3

food_per_source : U64
food_per_source = 40

total_food : U64
total_food = 120

## One deposit, and the most a cell can hold.
deposit : U64
deposit = 1000

trail_cap : U64
trail_cap = 50000

## Each tick a trail loses this many thousandths, rounded up, so a trail
## nobody renews fades to nothing.
evaporation : U64
evaporation = 40

## Every open move gets this weight, so ants still explore off the trail.
base_weight : U64
base_weight = 50

## A carrying ant favours moves that bring it closer to the nest.
home_bias : U64
home_bias = 600

## The run stops here so a snapshot always replays in bounded time.
tick_cap : U64
tick_cap = 20000

## Season 1 is the original game: store 60 before tick 3000.
season_ticks : U64
season_ticks = 3000

season_goal : U64
season_goal = 60

max_steps : U64
max_steps = 1000

## Escalation: goal 60 -> 75 -> 90 -> 105 -> 110 cap; clock 3000 ->
## 2800 -> ... -> 2000 floor. Season 0 (tampered input) reads as 1.
goal_for : U64 -> U64
goal_for = |season| {
    s = if season == 0 { 1 } else { season }
    raw = season_goal + 15 * (s - 1)
    if raw > 110 { 110 } else { raw }
}

len_for : U64 -> U64
len_for = |season| {
    s = if season == 0 { 1 } else { season }
    cut = 200 * (s - 1)
    if cut >= 1000 { 2000 } else { season_ticks - cut }
}

## The eight headings clockwise from north.
offsets : List({ dx : I64, dy : I64 })
offsets = [
    { dx: 0, dy: -1 },
    { dx: 1, dy: -1 },
    { dx: 1, dy: 0 },
    { dx: 1, dy: 1 },
    { dx: 0, dy: 1 },
    { dx: -1, dy: 1 },
    { dx: -1, dy: 0 },
    { dx: -1, dy: -1 },
]

init : U64 -> Model
init = |seed| init_season(seed, 1, 0, 0)

## A fresh season from the base seed. Season 1 placement is byte-identical
## to the legacy init; later seasons derive a fresh placement from the
## same base seed so reset/replay of a season is deterministic.
init_season : U64, U64, U64, U64 -> Model
init_season = |seed, season, wins, campaign| {
    s = if season == 0 { 1 } else { season }
    derived = seed + 7919 * (s - 1)
    start = derived % 2147483646 + 1
    placed = List.fold(RocList.indices(source_count), { rng: start, food: [] }, |acc, _i| {
        a = sample(acc.rng, 10)
        b = sample(a.rng, 10)
        { rng: b.rng, food: List.append(acc.food, { x: 12 + a.index, y: 1 + b.index, left: food_per_source }) }
    })
    {
        seed,
        rng: placed.rng,
        ticks: 0,
        stored: 0,
        ants: List.map(RocList.indices(ant_count), |i| { x: nest_x, y: nest_y, heading: i % 8, carrying: Bool.False }),
        food: placed.food,
        to_food: List.repeat(0, cell_count),
        to_home: List.repeat(0, cell_count),
        outcome: "",
        scents: 5,
        scent_log: [],
        season: s,
        goal: goal_for(s),
        season_len: len_for(s),
        paused: Bool.False,
        notice: "",
        wins,
        campaign,
    }
}

## Park-Miller MINSTD with rejection, so every index is equally likely.
sample : U64, U64 -> { rng : U64, index : U64 }
sample = |rng, range| {
    drawn = Rng.park_miller_draw(rng, range) ?? { state: rng, index: 0 }
    { rng: drawn.state, index: drawn.index }
}

over : Model -> Bool
over = |model| model.ticks >= model.season_len or model.stored == total_food

won : Model -> Bool
won = |model| model.stored >= model.goal

need : Model -> U64
need = |model| if model.stored >= model.goal { 0 } else { model.goal - model.stored }

ticks_left : Model -> U64
ticks_left = |model| if model.ticks >= model.season_len { 0 } else { model.season_len - model.ticks }

pace_per_100 : Model -> U64
pace_per_100 = |model| if model.ticks == 0 { 0 } else { model.stored * 100 / model.ticks }

required_per_100 : Model -> U64
required_per_100 = |model| {
    left = ticks_left(model)
    if left == 0 or need(model) == 0 { 0 } else { (need(model) * 100 + left - 1) / left }
}

## Danger when the clock is nearly out, or the current pace projects a
## miss before it runs out.
danger : Model -> Bool
danger = |model| {
    if over(model) or won(model) {
        Bool.False
    } else if ticks_left(model) <= 300 {
        Bool.True
    } else {
        model.ticks > 0 and pace_per_100(model) < required_per_100(model)
    }
}

refuse : Model, Str -> Model
refuse = |model, why| { ..model, outcome: "refused", notice: why }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    trimmed = RocText.trim(ev)
    if trimmed == "reset" or trimmed == "r" {
        ## Reset restarts the *current* season from the same base seed;
        ## it must not silently drop the player back to season 1.
        { ..init_season(model.seed, model.season, model.wins, model.campaign), outcome: "reset", notice: "Season ${model.season.to_str()} restarted from the same seed. Goal ${model.goal.to_str()} in ${model.season_len.to_str()} ticks." }
    } else if trimmed == "next" or trimmed == "next season" or trimmed == "season" or trimmed == "n" {
        next_season(model)
    } else if trimmed == "pause" or trimmed == "resume" or trimmed == "p" {
        if over(model) {
            refuse(model, "The season is over — [Next Season] to escalate or [Reset] to retry it.")
        } else if model.paused {
            { ..model, paused: Bool.False, outcome: "resumed", notice: "Resumed. The host clock is ticking again." }
        } else {
            { ..model, paused: Bool.True, outcome: "paused", notice: "Paused. [Tick] and step N still single-step; [Pause] resumes the clock." }
        }
    } else if trimmed == "help" or trimmed == "?" {
        { ..model, outcome: "help", notice: "Commands: tick (t) · step N (1-1000) · scent [ne|nw|se|sw] (s) · pause (p) · next season (n, once the goal is banked or time is out) · reset (r, same season) · help" }
    } else if trimmed == "scent" or trimmed == "s" or Str.starts_with(trimmed, "scent ") {
        scent(model, if trimmed == "s" { "scent" } else { trimmed })
    } else if trimmed == "tick" or trimmed == "t" {
        advance(model, 1)
    } else if Str.starts_with(trimmed, "step ") {
        count = digits(List.drop_first(Str.to_utf8(trimmed), 5))
        if count.ok and count.value >= 1 and count.value <= max_steps {
            advance(model, count.value)
        } else {
            refuse(model, "step needs a whole number from 1 to ${max_steps.to_str()} (for example: step 50). Nothing advanced.")
        }
    } else if trimmed == "" {
        refuse(model, "Empty command. Try tick, step 50, scent, pause, next season, reset, or help.")
    } else {
        match RocJson.decode(trimmed) {
            Ok(doc) =>
                if string_field(doc, "cap") == "time.tick" or string_field(doc, "kind") == "Tick" {
                    if model.paused {
                        { ..model, outcome: "paused" }
                    } else {
                        advance(model, 1)
                    }
                } else {
                    refuse(model, "That host event is not a clock tick, so nothing advanced.")
                }

            Err(_) => refuse(model, "Unknown command. Try tick, step 50, scent ne, pause, next season, reset, or help.")
        }
    }
}

## Bank the finished (or goal-reached) season and escalate: higher goal,
## shorter clock, fresh food placement from the same base seed, scent
## charges refilled. Refused mid-season so it cannot farm charges or
## skip a losing clock.
next_season : Model -> Model
next_season = |model| {
    if !(over(model) or won(model)) {
        refuse(model, "Season ${model.season.to_str()} is not banked yet: ${need(model).to_str()} more food to the goal, ${ticks_left(model).to_str()} ticks left. Reach the goal or run out the clock, then take the next season.")
    } else {
        season = model.season + 1
        fresh = init_season(model.seed, season, model.wins + (if won(model) { 1 } else { 0 }), model.campaign + model.stored)
        verdict = if won(model) { "won" } else { "lost" }
        { ..fresh, outcome: "next-season", notice: "Season ${model.season.to_str()} ${verdict} with ${model.stored.to_str()} stored. Season ${season.to_str()}: goal ${fresh.goal.to_str()} in ${fresh.season_len.to_str()} ticks, 5 scent charges. Campaign total ${fresh.campaign.to_str()}, seasons won ${fresh.wins.to_str()}." }
    }
}

## Drop a pheromone lure in a quadrant (scent ne|nw|se|sw, or scent for the
## richest food source): a strong to-food trail blob ants detour to follow.
## Five charges per season; each use is logged for snapshot replay.
scent : Model, Str -> Model
scent = |model, trimmed| {
    valid = trimmed == "scent" or trimmed == "scent ne" or trimmed == "scent nw" or trimmed == "scent se" or trimmed == "scent sw"
    if !valid {
        refuse(model, "scent takes no argument (richest source) or one quadrant: scent ne, scent nw, scent se, scent sw. No charge spent.")
    } else if over(model) {
        refuse(model, "The season is over — scent cannot change it. Take [Next Season] or [Reset].")
    } else if model.scents == 0 {
        refuse(model, "No scent charges left this season (5 per season). They refill next season; reset restarts this one.")
    } else {
        target = scent_target(model, trimmed)
        cells = List.join(List.map(RocList.indices(5), |dy| List.map(RocList.indices(5), |dx| { x: target.x + dx, y: target.y + dy })))
        trail = List.fold(cells, model.to_food, |t, c| if c.x < width and c.y < height { lay_strong(t, c.y * width + c.x) } else { t })
        { ..model, to_food: trail, scents: model.scents - 1, scent_log: List.append(model.scent_log, "${model.ticks.to_str()}:${scent_code(trimmed)}"), outcome: "scented", notice: "Scent lure dropped (${scent_code(trimmed)}). ${(model.scents - 1).to_str()} charges left." }
    }
}

scent_code : Str -> Str
scent_code = |trimmed| {
    if trimmed == "scent nw" { "nw" }
    else if trimmed == "scent sw" { "sw" }
    else if trimmed == "scent ne" { "ne" }
    else if trimmed == "scent se" { "se" }
    else { "auto" }
}

lay_strong : List(U64), U64 -> List(U64)
lay_strong = |trail, index| List.set(trail, index, trail_cap) ?? trail

scent_target : Model, Str -> { x : U64, y : U64 }
scent_target = |model, trimmed| {
    if trimmed == "scent nw" { { x: 4, y: 1 } }
    else if trimmed == "scent sw" { { x: 4, y: 7 } }
    else if trimmed == "scent ne" { { x: 16, y: 1 } }
    else if trimmed == "scent se" { { x: 16, y: 7 } }
    else {
        richest = List.fold(model.food, { x: 16, y: 4, left: 0 }, |best, fd| if fd.left > best.left { fd } else { best })
        { x: if richest.x > 2 { richest.x - 2 } else { 0 }, y: if richest.y > 2 { richest.y - 2 } else { 0 } }
    }
}

## Grades scale with the season goal (season 1: S 120, A 90, B 60, C 35).
grade : Model -> Str
grade = |model| {
    if model.stored >= total_food { "S" }
    else if model.stored >= model.goal + 30 { "A" }
    else if model.stored >= model.goal { "B" }
    else if model.stored + 25 >= model.goal { "C" }
    else { "D" }
}

advance : Model, U64 -> Model
advance = |model, count| {
    if over(model) {
        refuse(model, "The season is over — ticks no longer advance it. Take [Next Season] to escalate or [Reset] to retry.")
    } else {
        ran = List.fold(RocList.indices(count), model, |m, _i| tick(m))
        { ..ran, outcome: if over(ran) { "done" } else { "ticked" }, notice: if over(ran) { "Season over: ${ran.stored.to_str()} stored, grade ${grade(ran)}. [Next Season] escalates; [Reset] retries this season." } else { "" } }
    }
}

## ASCII digits only, one to seven of them.
digits : List(U8) -> { ok : Bool, value : U64 }
digits = |bytes| {
    if List.is_empty(bytes) or List.len(bytes) > 7 {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

fade : U64 -> U64
fade = |level| level - (level * evaporation + 999) / 1000

lay : List(U64), U64 -> List(U64)
lay = |trail, index| {
    level = List.get(trail, index) ?? 0
    raised = if level + deposit > trail_cap { trail_cap } else { level + deposit }
    List.set(trail, index, raised) ?? trail
}

level_at : List(U64), U64, U64 -> U64
level_at = |trail, x, y| List.get(trail, y * width + x) ?? 0

distance : U64, U64 -> U64
distance = |x, y| {
    dx = if x > nest_x { x - nest_x } else { nest_x - x }
    dy = if y > nest_y { y - nest_y } else { nest_y - y }
    if dx > dy { dx } else { dy }
}

Move : { heading : U64, x : U64, y : U64 }

## The cell one step along a heading, when it is on the grid.
neighbor : U64, U64, U64 -> List(Move)
neighbor = |x, y, heading| {
    off = List.get(offsets, heading) ?? { dx: 0, dy: 0 }
    nx = x.to_i64_wrap() + off.dx
    ny = y.to_i64_wrap() + off.dy
    if nx >= 0 and ny >= 0 and nx < width.to_i64_wrap() and ny < height.to_i64_wrap() {
        [{ heading, x: nx.to_u64_wrap(), y: ny.to_u64_wrap() }]
    } else {
        []
    }
}

## Straight ahead, then half right, then half left.
choices : Ant -> List(Move)
choices = |ant| List.join(List.map([ant.heading, (ant.heading + 1) % 8, (ant.heading + 7) % 8], |h| neighbor(ant.x, ant.y, h)))

food_index : List(Food), U64, U64 -> List(U64)
food_index = |food, x, y| List.keep_if(RocList.indices(List.len(food)), |i| {
    f = List.get(food, i) ?? { x: 0, y: 0, left: 0 }
    f.x == x and f.y == y and f.left > 0
})

Step : { rng : U64, ants : List(Ant), food : List(Food), to_food : List(U64), to_home : List(U64), stored : U64 }

tick : Model -> Model
tick = |model| {
    if over(model) {
        model
    } else {
        start = {
            rng: model.rng,
            ants: [],
            food: model.food,
            to_food: List.map(model.to_food, fade),
            to_home: List.map(model.to_home, fade),
            stored: model.stored,
        }
        done = List.fold(model.ants, start, move_ant)
        { ..model, rng: done.rng, ants: done.ants, food: done.food, to_food: done.to_food, to_home: done.to_home, stored: done.stored, ticks: model.ticks + 1 }
    }
}

move_ant : Step, Ant -> Step
move_ant = |state, ant| {
    here = ant.y * width + ant.x
    marked = if ant.carrying {
        { ..state, to_food: lay(state.to_food, here) }
    } else {
        { ..state, to_home: lay(state.to_home, here) }
    }
    open = choices(ant)
    if List.is_empty(open) {
        { ..marked, ants: List.append(marked.ants, { ..ant, heading: (ant.heading + 4) % 8 }) }
    } else if ant.carrying {
        closer = distance(ant.x, ant.y)
        weights = List.map(open, |m| level_at(marked.to_home, m.x, m.y) + base_weight + (if distance(m.x, m.y) < closer { home_bias } else { 0 }))
        picked = pick(marked.rng, open, weights)
        m = picked.move
        if m.x == nest_x and m.y == nest_y {
            { ..marked, rng: picked.rng, stored: marked.stored + 1, ants: List.append(marked.ants, { x: m.x, y: m.y, heading: (m.heading + 4) % 8, carrying: Bool.False }) }
        } else {
            { ..marked, rng: picked.rng, ants: List.append(marked.ants, { x: m.x, y: m.y, heading: m.heading, carrying: Bool.True }) }
        }
    } else {
        found = List.join(List.map(open, |m| List.map(food_index(marked.food, m.x, m.y), |i| { move: m, source: i })))
        match List.first(found) {
            Ok(hit) => {
                f = List.get(marked.food, hit.source) ?? { x: 0, y: 0, left: 1 }
                food = List.set(marked.food, hit.source, { ..f, left: f.left - 1 }) ?? marked.food
                { ..marked, food, ants: List.append(marked.ants, { x: hit.move.x, y: hit.move.y, heading: (hit.move.heading + 4) % 8, carrying: Bool.True }) }
            }

            Err(_) => {
                weights = List.map(open, |m| level_at(marked.to_food, m.x, m.y) + base_weight)
                picked = pick(marked.rng, open, weights)
                m = picked.move
                { ..marked, rng: picked.rng, ants: List.append(marked.ants, { x: m.x, y: m.y, heading: m.heading, carrying: Bool.False }) }
            }
        }
    }
}

## A move chosen with probability in proportion to its weight.
pick : U64, List(Move), List(U64) -> { rng : U64, move : Move }
pick = |rng, moves, weights| {
    total = List.fold(weights, 0, |acc, w| acc + w)
    drawn = sample(rng, total)
    walked = List.fold(RocList.indices(List.len(moves)), { left: drawn.index, chosen: 0, found: Bool.False }, |acc, i| {
        w = List.get(weights, i) ?? 0
        if acc.found {
            acc
        } else if acc.left < w {
            { ..acc, chosen: i, found: Bool.True }
        } else {
            { ..acc, left: acc.left - w }
        }
    })
    { rng: drawn.rng, move: List.get(moves, walked.chosen) ?? { heading: 0, x: nest_x, y: nest_y } }
}

food_left : Model -> U64
food_left = |model| List.fold(model.food, 0, |acc, f| acc + f.left)

carrying : Model -> U64
carrying = |model| List.len(List.keep_if(model.ants, |a| a.carrying))

## One character per cell: N nest, A an ant with food, a a searching ant,
## * food, : a strong food trail, . a strong home trail.
cell_char : Model, U64, U64 -> Str
cell_char = |model, x, y| {
    ants_here = List.keep_if(model.ants, |a| a.x == x and a.y == y)
    if x == nest_x and y == nest_y {
        "N"
    } else if List.any(ants_here, |a| a.carrying) {
        "A"
    } else if !List.is_empty(ants_here) {
        "a"
    } else if !List.is_empty(food_index(model.food, x, y)) {
        "*"
    } else if level_at(model.to_food, x, y) >= 2000 {
        ":"
    } else if level_at(model.to_home, x, y) >= 2000 {
        "."
    } else {
        " "
    }
}

status : Model -> Str
status = |model| {
    if model.stored == total_food {
        "All food stored after ${model.ticks.to_str()} ticks — grade ${grade(model)}. [Next Season] for a harder goal, [Reset] to replay season ${model.season.to_str()}."
    } else if model.ticks >= model.season_len {
        if won(model) {
            "Season ${model.season.to_str()} won: ${model.stored.to_str()}/${total_food.to_str()} stored (goal ${model.goal.to_str()}) — grade ${grade(model)}. [Next Season] raises the goal; [Reset] retries."
        } else {
            "Season ${model.season.to_str()} lost: ${model.stored.to_str()}/${model.goal.to_str()} goal — grade ${grade(model)}. [Next Season] still escalates; [Reset] retries this season — scent earlier."
        }
    } else if won(model) {
        "Goal banked: ${model.stored.to_str()}/${model.goal.to_str()} with ${ticks_left(model).to_str()} ticks left — keep going for grade/all food, or [Next Season] now. Scent charges ${model.scents.to_str()}."
    } else if danger(model) {
        "DANGER: ${ticks_left(model).to_str()} ticks left, need ${need(model).to_str()} more (${required_per_100(model).to_str()}/100 ticks required, pace ${pace_per_100(model).to_str()}/100) — scent now or step and watch the trails. Charges ${model.scents.to_str()}."
    } else {
        "${carrying(model).to_str()} ants carrying · season ${model.season.to_str()} goal ${model.goal.to_str()} by tick ${model.season_len.to_str()} (${ticks_left(model).to_str()} left, need ${need(model).to_str()}, pace ${pace_per_100(model).to_str()}/100, need ${required_per_100(model).to_str()}/100) · scent charges ${model.scents.to_str()}${if model.paused { " · PAUSED" } else { "" }}"
    }
}

view : Model -> Str
view = |model| {
    header = "Ant Colony  season ${model.season.to_str()}  tick ${model.ticks.to_str()}/${model.season_len.to_str()}  stored ${model.stored.to_str()}/${total_food.to_str()} (goal ${model.goal.to_str()})  food left ${food_left(model).to_str()}  wins ${model.wins.to_str()}  campaign ${model.campaign.to_str()}${if model.paused { "  PAUSED" } else { "" }}"
    border = "+${Str.join_with(List.repeat("-", width), "")}+"
    grid = List.map(RocList.indices(height), |y| "|${Str.join_with(List.map(RocList.indices(width), |x| cell_char(model, x, y)), "")}|")
    notice_lines = if model.notice == "" { [] } else { ["! ${model.notice}"] }
    lines = List.concat(List.concat(List.concat([header, border], grid), [border, status(model)]), List.concat(notice_lines, ["N nest  * food  a ant  A ant with food  : food trail  . home trail", "[Tick] [Step 50] [Scent] [Pause] [Next Season] [Reset]  (scent ne|nw|se|sw; step N; aliases t/s/p/n/r; help lists commands)"]))
    Str.join_with(lines, "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## The ants move on the host's tick clock; "tick" and "step N" also work.
wants : Model -> Str
wants = |model| if over(model) or model.paused { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:200\"],\"requests\":[]}" }

num : U64 -> RocJson
num = |n| RocJson.Number(n.to_str())

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "tick", value: num(model.ticks) },
        { key: "stored", value: num(model.stored) },
        { key: "food_total", value: num(total_food) },
        { key: "food_left", value: num(food_left(model)) },
        { key: "carrying", value: num(carrying(model)) },
        { key: "nest", value: RocJson.Array([num(nest_x), num(nest_y)]) },
        { key: "food", value: RocJson.Array(List.map(model.food, |f| RocJson.Array([num(f.x), num(f.y), num(f.left)]))) },
        { key: "ants", value: RocJson.Array(List.map(model.ants, |a| RocJson.Array([num(a.x), num(a.y), num(a.heading), RocJson.Bool(a.carrying)]))) },
        { key: "outcome", value: RocJson.String(model.outcome) },
        { key: "scents_left", value: num(model.scents) },
        { key: "season", value: num(model.season) },
        { key: "season_goal", value: num(model.goal) },
        { key: "season_ticks", value: num(model.season_len) },
        { key: "ticks_left", value: num(ticks_left(model)) },
        { key: "need", value: num(need(model)) },
        { key: "pace_per_100", value: num(pace_per_100(model)) },
        { key: "required_per_100", value: num(required_per_100(model)) },
        { key: "danger", value: RocJson.Bool(danger(model)) },
        { key: "paused", value: RocJson.Bool(model.paused) },
        { key: "wins", value: num(model.wins) },
        { key: "campaign", value: num(model.campaign) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "grade", value: RocJson.String(grade(model)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("ant-colony-sim") },
                { key: "result_kind", value: RocJson.String("completion") },
                { key: "players", value: RocJson.Array([RocJson.String("observer")]) },
                { key: "score", value: num(model.stored) },
                { key: "outcome", value: RocJson.String(if over(model) { "done" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("Season ${model.season.to_str()}: colony stored ${model.stored.to_str()} of ${total_food.to_str()} food (goal ${model.goal.to_str()}) in ${model.ticks.to_str()} ticks") },
            ]),
        },
    ]),
)

## The run depends only on the base seed, season and tick count (plus
## scent events), so a snapshot holds just those and restore replays.
## v3 adds season/wins/campaign; v1 (seed+tick) and v2 (+scents) legacy
## snapshots still restore as season 1. Pause/notice are transient and
## deliberately not snapshotted: a restore comes back unpaused.
snapshot : Model -> Str
snapshot = |model| "ant-colony v3 seed ${model.seed.to_str()} season ${model.season.to_str()} tick ${model.ticks.to_str()} wins ${model.wins.to_str()} campaign ${model.campaign.to_str()} scents ${if List.is_empty(model.scent_log) { "none" } else { Str.join_with(model.scent_log, ",") }}"

restore : Str -> Model
restore = |text| {
    words = Str.split_on(RocText.trim(text), " ")
    v1 = List.len(words) == 6 and List.get(words, 1) == Ok("v1")
    v2 = List.len(words) == 8 and List.get(words, 1) == Ok("v2") and List.get(words, 6) == Ok("scents")
    v3 = List.len(words) == 14 and List.get(words, 1) == Ok("v3") and List.get(words, 4) == Ok("season") and List.get(words, 6) == Ok("tick") and List.get(words, 8) == Ok("wins") and List.get(words, 10) == Ok("campaign") and List.get(words, 12) == Ok("scents")
    legacy_shape = (v1 or v2) and List.get(words, 0) == Ok("ant-colony") and List.get(words, 2) == Ok("seed") and List.get(words, 4) == Ok("tick")
    v3_shape = v3 and List.get(words, 0) == Ok("ant-colony") and List.get(words, 2) == Ok("seed")
    seed = digits_any(List.get(words, 3) ?? "")
    season = if v3 { digits_any(List.get(words, 5) ?? "") } else { { ok: Bool.True, value: 1 } }
    ticks = digits_any(List.get(words, if v3 { 7 } else { 5 }) ?? "")
    wins = if v3 { digits_any(List.get(words, 9) ?? "") } else { { ok: Bool.True, value: 0 } }
    campaign = if v3 { digits_any(List.get(words, 11) ?? "") } else { { ok: Bool.True, value: 0 } }
    ## Bounds keep replay finite and reject hand-edited nonsense: season
    ## count, wins no more than seasons played, campaign no more than a
    ## perfect 120 per finished season, ticks within the season clock.
    sane = season.ok and season.value >= 1 and season.value <= 1000 and wins.ok and wins.value < season.value and campaign.ok and campaign.value <= 120 * (if season.value == 0 { 0 } else { season.value - 1 }) and ticks.ok and ticks.value <= len_for(season.value) and ticks.value <= tick_cap
    if (legacy_shape or v3_shape) and seed.ok and sane {
        events = if v1 { [] } else { List.keep_if(Str.split_on(List.get(words, if v3 { 13 } else { 7 }) ?? "", ","), |e| e != "" and e != "none") }
        ## At most the 5 charges a season grants; more means tampering.
        if List.len(events) > 5 {
            init(0)
        } else {
            replayed = List.fold(RocList.indices(ticks.value + 1), init_season(seed.value, season.value, wins.value, campaign.value), |m, t| {
                scented = List.fold(events, m, |acc, e| {
                    parts = Str.split_on(e, ":")
                    at = digits_any(List.get(parts, 0) ?? "")
                    code = List.get(parts, 1) ?? "auto"
                    if at.ok and at.value == t { scent(acc, if code == "auto" { "scent" } else { "scent ${code}" }) } else { acc }
                })
                if t < ticks.value { tick(scented) } else { scented }
            })
            if replayed.ticks == ticks.value and List.len(replayed.scent_log) == List.len(events) { { ..replayed, outcome: "", notice: "", paused: Bool.False } } else { init(0) }
        }
    } else {
        init(0)
    }
}

## ASCII digits only, one to twenty of them, no overflow.
digits_any : Str -> { ok : Bool, value : U64 }
digits_any = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 19 {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(bytes, { ok: Bool.True, value: 0 }, |acc, b| {
            if !acc.ok or b < 48 or b > 57 {
                { ok: Bool.False, value: 0 }
            } else {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            }
        })
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "ant-colony-sim attempted to encode an invalid JSON value"
    }

string_field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_string(found) {
                Ok(text) => text
                Err(_) => ""
            }

        Err(_) => ""
    }

# --- tests -----------------------------------------------------------------
# Golden values come from an independent Python model of the same rules.

seed0 : Model
seed0 = init(0)

expect seed0.food == [{ x: 12, y: 4, left: 40 }, { x: 17, y: 7, left: 40 }, { x: 12, y: 3, left: 40 }] and seed0.rng == 407355683
expect List.len(seed0.ants) == 12 and List.all(seed0.ants, |a| a.x == 2 and a.y == 6 and !a.carrying)
expect init(1).food == [{ x: 13, y: 8, left: 40 }, { x: 16, y: 7, left: 40 }, { x: 16, y: 6, left: 40 }]

one : Model
one = update(seed0, 1, "tick")
expect one.ticks == 1 and List.first(one.ants) == Ok({ x: 2, y: 5, heading: 0, carrying: Bool.False })
expect level_at(one.to_home, 2, 6) == 12000

hundred : Model
hundred = update(update(seed0, 1, "step 50"), 1, "step 50")
expect hundred.ticks == 100 and hundred.stored == 7 and food_left(hundred) == 105 and carrying(hundred) == 8
expect List.first(hundred.ants) == Ok({ x: 7, y: 9, heading: 2, carrying: Bool.False })

forty_two : Model
forty_two = List.fold(RocList.indices(4), init(42), |m, _i| update(m, 1, "step 50"))
expect forty_two.stored == 19 and food_left(forty_two) == 92 and carrying(forty_two) == 9
expect List.first(forty_two.ants) == Ok({ x: 3, y: 6, heading: 4, carrying: Bool.True })

# Food is conserved: what is left, carried and stored is all there was.
expect food_left(hundred) + carrying(hundred) + hundred.stored == total_food
expect food_left(forty_two) + carrying(forty_two) + forty_two.stored == total_food

# Host ticks and text ticks are the same step.
expect update(seed0, 1, "{\"v\":1,\"cap\":\"time.tick\"}").ants == one.ants

# Snapshots restore by replay, and the run continues identically.
expect snapshot(hundred) == "ant-colony v3 seed 0 season 1 tick 100 wins 0 campaign 0 scents none"
expect restore("ant-colony v2 seed 0 tick 100 scents none") == { ..hundred, outcome: "" }
expect restore(snapshot(hundred)) == { ..hundred, outcome: "" }
expect update(restore(snapshot(hundred)), 1, "step 7").ants == update(hundred, 1, "step 7").ants
expect restore("ant-colony v1 seed 0 tick 20001") == init(0)
expect restore("ant-colony v2 seed 0 tick 3") == init(0) and restore("nonsense") == init(0) and restore("") == init(0)

# Bad commands change nothing but the outcome.
expect update(hundred, 1, "step 0").outcome == "refused" and update(hundred, 1, "step 1001").ants == hundred.ants
expect update(hundred, 1, "jump").outcome == "refused" and update(hundred, 1, "jump").ticks == 100
expect update(hundred, 1, "reset").ticks == 0 and update(hundred, 1, "reset").food == seed0.food

# Evaporation always reaches zero, and deposits stop at the cap.
expect fade(1) == 0 and fade(1000) == 960 and fade(25) == 24
expect List.get(List.fold(RocList.indices(60), List.repeat(0, 2), |t, _i| lay(t, 1)), 1) == Ok(trail_cap)

expect Str.contains(view(seed0), "Ant Colony  season 1  tick 0/3000  stored 0/120 (goal 60)")
expect Str.contains(view(seed0), "|  N")
expect Str.contains(records(hundred), "\"stored\":7") and Str.contains(records(hundred), "\"app_id\":\"ant-colony-sim\"")
expect wants(seed0) == "{\"v\":1,\"subscribe\":[\"time.tick:200\"],\"requests\":[]}"

# Lane RF: scent lure spends a charge, lays trail, replays via snapshot;
# season ends at season_ticks with a win/lose grade; buttons declared.
expect {
    scented = update(seed0, 1, "scent ne")
    scented.scents == 4 and scented.outcome == "scented" and
        level_at(scented.to_food, 18, 3) == trail_cap and
        Str.contains(view(seed0), "[Scent]")
}
expect {
    played = update(update(seed0, 1, "scent"), 1, "step 50")
    restore(snapshot(played)) == { ..played, outcome: "" } and
        restore("ant-colony v1 seed 0 tick 100") == { ..hundred, outcome: "" }
}
expect {
    season = List.fold(RocList.indices(3), seed0, |m, _i| update(m, 1, "step 1000"))
    season.ticks <= season_ticks and over(season) and
        (Str.contains(view(season), "Season won") or Str.contains(view(season), "Season lost") or Str.contains(view(season), "All food stored"))
}

# Lane VO: next-season escalation, DANGER pace, pause, notices, aliases.
# Win to completion: goal banked at the clock edge, then escalate.
expect {
    banked = update({ ..seed0, stored: 60, ticks: 2999 }, 1, "tick")
    next = update(banked, 1, "next season")
    over(banked) and won(banked) and Str.contains(view(banked), "Season 1 won") and
        next.season == 2 and next.goal == 75 and next.season_len == 2800 and
        next.wins == 1 and next.campaign == banked.stored and next.ticks == 0 and
        next.scents == 5 and next.outcome == "next-season"
}
# Lose to completion: clock runs out short of the goal; next still
# escalates, wins stay put, and reset retries the same season/seed.
expect {
    lost = update({ ..seed0, stored: 10, ticks: 2999 }, 1, "tick")
    next = update(lost, 1, "n")
    retry = update(next, 1, "reset")
    over(lost) and !won(lost) and Str.contains(view(lost), "Season 1 lost") and
        next.season == 2 and next.wins == 0 and next.campaign == lost.stored and
        retry.season == 2 and retry.goal == 75 and retry.seed == seed0.seed and
        retry.food == next.food and retry.campaign == next.campaign
}
# Escalation caps/floors, and next is refused mid-season (no farming
# scent charges or skipping a losing clock).
expect goal_for(1) == 60 and goal_for(2) == 75 and goal_for(4) == 105 and goal_for(9) == 110
expect len_for(1) == 3000 and len_for(2) == 2800 and len_for(9) == 2000
expect {
    refused = update(update(seed0, 1, "scent"), 1, "next")
    refused.season == 1 and refused.scents == 4 and refused.outcome == "refused" and
        Str.contains(refused.notice, "not banked yet")
}
# Goal banked early: next is available without waiting out the clock.
expect {
    early = update({ ..seed0, stored: 61, ticks: 900 }, 1, "next")
    early.season == 2 and early.wins == 1 and Str.contains(view({ ..seed0, stored: 61, ticks: 900 }), "Goal banked")
}
# DANGER pace line: short clock, exact need/required arithmetic.
expect {
    dire = { ..seed0, stored: 10, ticks: 2700 }
    danger(dire) and ticks_left(dire) == 300 and need(dire) == 50 and
        required_per_100(dire) == 17 and pace_per_100(dire) == 0 and
        Str.contains(view(dire), "DANGER: 300 ticks left, need 50 more") and
        Str.contains(records(dire), "\"danger\":true")
}
expect !danger(seed0) and need({ ..seed0, stored: 99 }) == 0
# Pause: host clock stops and unsubscribes; manual tick single-steps.
expect {
    paused = update(seed0, 1, "pause")
    host = update(paused, 1, "{\"v\":1,\"cap\":\"time.tick\"}")
    stepped = update(paused, 1, "tick")
    resumed = update(paused, 1, "p")
    paused.paused and host.ticks == 0 and host.outcome == "paused" and
        stepped.ticks == 1 and stepped.paused and !resumed.paused and
        wants(paused) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}" and
        Str.contains(view(paused), "[Pause] [Next Season]")
}
# Invalid input is loud and free: bad scent quadrant spends no charge,
# unknown/empty/bad-step commands explain themselves in the notice.
expect {
    bad_scent = update(seed0, 1, "scent middle")
    bad_scent.scents == 5 and bad_scent.outcome == "refused" and
        Str.contains(view(bad_scent), "! scent takes") and
        update(seed0, 1, "jump").notice != "" and update(seed0, 1, "").outcome == "refused" and
        Str.contains(update(seed0, 1, "step 0").notice, "step needs") and
        Str.contains(update(seed0, 1, "help").notice, "next season")
}
# Scent charges cannot be farmed: exhausted and post-season scents refuse.
expect {
    spent = update({ ..seed0, scents: 0 }, 1, "scent")
    done = update({ ..seed0, ticks: 3000 }, 1, "scent ne")
    spent.outcome == "refused" and Str.contains(spent.notice, "No scent charges") and
        done.outcome == "refused" and update({ ..seed0, ticks: 3000 }, 1, "tick").outcome == "refused"
}
# Aliases reach the same actions as the buttons.
expect update(seed0, 1, "t").ticks == 1 and update(seed0, 1, "s").scents == 4 and update(seed0, 1, "r").outcome == "reset"
# Snapshot v3 carries the campaign; tampered bounds restore to init(0),
# and legacy v1/v2 above still restore as season 1.
expect {
    season2 = update(update({ ..seed0, stored: 70, ticks: 3000 }, 1, "next"), 1, "scent se")
    played2 = update(season2, 1, "step 50")
    restore(snapshot(played2)) == { ..played2, outcome: "", notice: "" } and
        restore("ant-colony v3 seed 0 season 2 tick 10 wins 5 campaign 0 scents none") == init(0) and
        restore("ant-colony v3 seed 0 season 1 tick 3001 wins 0 campaign 0 scents none") == init(0) and
        restore("ant-colony v3 seed 0 season 1 tick 10 wins 0 campaign 0 scents 0:ne,1:ne,2:ne,3:ne,4:ne,5:ne") == init(0)
}

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry `outcome`, `notice`, so the program's snapshot
## keeps them on marker lines after the app's own snapshot, which is unchanged.
outcome_marker : Str
outcome_marker = "\n#outcome "

notice_marker : Str
notice_marker = "\n#notice "

kept_snapshot : Model -> Str
kept_snapshot = |model| Str.concat(Str.concat(Str.concat(Str.concat(snapshot(model), outcome_marker), model.outcome), notice_marker), model.notice)

kept_restore : Str -> Model
kept_restore = |text| {
    rest0 = text
    split0 = Str.split_on(rest0, notice_marker)
    rest1 = List.first(split0) ?? ""
    notice_value = List.last(split0) ?? ""
    split1 = Str.split_on(rest1, outcome_marker)
    rest2 = List.first(split1) ?? ""
    outcome_value = List.last(split1) ?? ""
    restored = restore(rest2)
    if List.len(split0) == 2 and List.len(split1) == 2 and snapshot(restored) == rest2 {
        { ..restored, notice: notice_value, outcome: outcome_value }
    } else {
        restore(text)
    }
}
