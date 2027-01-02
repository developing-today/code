import lib.RocJson
import lib.RocText
import lib.RocList
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

# Ant Colony: pheromone foraging on a 24 by 12 grid.
#
# Twelve ants leave the nest and wander until they find one of three food
# sources placed from the seed. A searching ant marks the way home; an ant
# carrying food marks the way to the food, and each follows the other
# kind of trail. Trails evaporate a little every tick. Each season the
# colony must store a goal before the clock runs out; winning escalates
# to a higher goal on a shorter clock, losing retries the season on a
# fresh placement. Scent lures are capped and costed: each one (and each
# lost season) adds scent debt that survives reset and season changes
# and shrinks the next charge refill. Every number is a whole number, ants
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
    attempts : U64,
    debt : U64,
    refused_caps : List(Str),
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
init = |seed| init_season(seed, 1, 0, 0, 0, 0)

## Scent charges a season starts with: 5, minus carried debt (capped
## at -3, so a colony in debt always keeps at least 2 charges).
charges_for : U64 -> U64
charges_for = |debt| 5 - (if debt > 3 { 3 } else { debt })

## Debt right now: what was carried into this season plus one per
## scent already spent in it. Reset/next carry this forward, so spent
## charges are never refunded by restarting.
debt_now : Model -> U64
debt_now = |model| model.debt + List.len(model.scent_log)

## A fresh season from the base seed. Season 1 attempt 0 placement is
## byte-identical to the legacy init (seed 0 included); later seasons
## and post-loss attempts derive a fresh placement from the same base
## seed so replay of a season/attempt is deterministic.
init_season : U64, U64, U64, U64, U64, U64 -> Model
init_season = |seed, season, wins, campaign, attempts, debt| {
    s = if season == 0 { 1 } else { season }
    derived = seed + 7919 * (s - 1) + 104729 * attempts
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
        scents: charges_for(debt),
        scent_log: [],
        season: s,
        goal: goal_for(s),
        season_len: len_for(s),
        paused: Bool.False,
        notice: "",
        wins,
        campaign,
        attempts,
        debt,
        refused_caps: [],
        difficulty: "normal",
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

## Canonicalise a typed command: trim, strip one pair of surrounding
## brackets (so a copied [button] label works verbatim), lowercase, and
## collapse runs of spaces/tabs. The text box, a Quake-style terminal,
## and the Buttons deck all speak exactly these commands.
canon : Str -> Str
canon = |ev| {
    bytes = Str.to_utf8(RocText.trim(ev))
    inner = if List.len(bytes) >= 2 and List.first(bytes) == Ok(91) and List.last(bytes) == Ok(93) {
        List.take_first(List.drop_first(bytes, 1), List.len(bytes) - 2)
    } else {
        bytes
    }
    folded = List.fold(inner, { out: [], space: Bool.True }, |acc, b| {
        c = if b >= 65 and b <= 90 { b + 32 } else { b }
        if c == 32 or c == 9 {
            if acc.space { acc } else { { out: List.append(acc.out, 32), space: Bool.True } }
        } else {
            { out: List.append(acc.out, c), space: Bool.False }
        }
    })
    trimmed_out = if List.last(folded.out) == Ok(32) { List.take_first(folded.out, List.len(folded.out) - 1) } else { folded.out }
    match Str.from_utf8(trimmed_out) {
        Ok(text) => text
        Err(_) => RocText.trim(ev)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev| {
    trimmed = canon(ev)
    if trimmed == "reset" or trimmed == "retry" or trimmed == "again" or trimmed == "r" {
        ## Reset restarts the *current* season/attempt on the same
        ## placement; it must not drop the player to season 1, rotate
        ## to a shopped-for placement, or refund scent debt.
        debt = debt_now(model)
        fresh = init_season(model.seed, model.season, model.wins, model.campaign, model.attempts, debt)
        { ..fresh, outcome: "reset", notice: "Season ${model.season.to_str()} attempt ${(model.attempts + 1).to_str()} restarted on the same placement. Goal ${model.goal.to_str()} in ${model.season_len.to_str()} ticks. Scent debt ${debt.to_str()} survives: ${fresh.scents.to_str()} charges." }
    } else if trimmed == "next" or trimmed == "next season" or trimmed == "continue" or trimmed == "n" {
        next_season(model)
    } else if trimmed == "pause" or trimmed == "resume" or trimmed == "p" {
        if over(model) {
            refuse(model, "The season is over — [next season] to move on or [reset] to retry it.")
        } else if trimmed == "pause" and model.paused {
            refuse(model, "Already paused. [resume] restarts the host clock; [tick] single-steps.")
        } else if trimmed == "resume" and !model.paused {
            refuse(model, "Not paused — the host clock is already ticking. [pause] stops it.")
        } else if model.paused {
            { ..model, paused: Bool.False, outcome: "resumed", notice: "Resumed. The host clock is ticking again." }
        } else {
            { ..model, paused: Bool.True, outcome: "paused", notice: "Paused. [tick] and step N still single-step; [resume] restarts the clock." }
        }
    } else if trimmed == "help" or trimmed == "h" or trimmed == "?" {
        { ..model, outcome: "help", notice: "Commands (Buttons labels are exact): tick (t) · step N (1-1000) · scent [ne|nw|se|sw] (s, lure; capped charges, each adds scent debt) · pause/resume (p toggles) · next season (n, once the goal is banked or time is out; a loss retries on a fresh placement) · reset (r, same season/placement, debt survives) · help. Case and [brackets] are ignored." }
    } else if trimmed == "scent" or trimmed == "s" or trimmed == "lure" or Str.starts_with(trimmed, "scent ") or Str.starts_with(trimmed, "lure ") or Str.starts_with(trimmed, "s ") {
        arg = if trimmed == "scent" or trimmed == "s" or trimmed == "lure" {
            "auto"
        } else if Str.starts_with(trimmed, "scent ") {
            Str.join_with(List.drop_first(Str.split_on(trimmed, " "), 1), " ")
        } else if Str.starts_with(trimmed, "lure ") {
            Str.join_with(List.drop_first(Str.split_on(trimmed, " "), 1), " ")
        } else {
            Str.join_with(List.drop_first(Str.split_on(trimmed, " "), 1), " ")
        }
        scent(model, arg)
    } else if trimmed == "tick" or trimmed == "t" or trimmed == "advance" or trimmed == "wait" {
        advance(model, 1)
    } else if Str.starts_with(trimmed, "step") {
        rest = canon(Str.join_with(List.drop_first(Str.split_on(trimmed, "step"), 1), "step"))
        count = digits(Str.to_utf8(rest))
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
                if string_field(doc, "cap") == "time.tick" or string_field(doc, "kind") == "tick" {
                    if model.paused {
                        { ..model, outcome: "paused" }
                    } else {
                        advance(model, 1)
                    }
                } else {
                    refuse(model, "That host event is not a clock tick, so nothing advanced.")
                }

            Err(_) => refuse(model, "Unknown command \"${trimmed}\". Try tick, step 50, scent ne, pause, next season, reset, or help. Nothing changed.")
        }
    }
}

## Bank a won season and escalate (higher goal, shorter clock, fresh
## placement, charges refilled minus scent debt), or retry a lost
## season at the same goal/clock on a fresh placement with +1 debt.
## A loss banks nothing, so campaign/wins cannot be farmed by losing.
## Refused mid-season so it cannot farm charges or skip a losing clock.
next_season : Model -> Model
next_season = |model| {
    if !(over(model) or won(model)) {
        refuse(model, "Season ${model.season.to_str()} is not banked yet: ${need(model).to_str()} more food to the goal, ${ticks_left(model).to_str()} ticks left. Reach the goal or run out the clock, then take [next season].")
    } else if won(model) {
        season = model.season + 1
        debt = debt_now(model)
        fresh = init_season(model.seed, season, model.wins + 1, model.campaign + model.stored, 0, debt)
        { ..fresh, outcome: "next-season", notice: "Season ${model.season.to_str()} won with ${model.stored.to_str()} stored (grade ${grade(model)}), banked. Season ${season.to_str()}: goal ${fresh.goal.to_str()} in ${fresh.season_len.to_str()} ticks, ${fresh.scents.to_str()} scent charges (debt ${debt.to_str()}). Campaign total ${fresh.campaign.to_str()}, seasons won ${fresh.wins.to_str()}." }
    } else {
        debt = debt_now(model) + 1
        fresh = init_season(model.seed, model.season, model.wins, model.campaign, model.attempts + 1, debt)
        { ..fresh, outcome: "next-season", notice: "Season ${model.season.to_str()} lost with ${model.stored.to_str()} stored (grade ${grade(model)}); nothing banked. Retrying season ${model.season.to_str()} attempt ${(model.attempts + 2).to_str()} on a fresh placement: goal ${fresh.goal.to_str()} in ${fresh.season_len.to_str()} ticks, ${fresh.scents.to_str()} scent charges (debt ${debt.to_str()})." }
    }
}

## Drop a pheromone lure: scent (auto = richest food source, the
## costed hint) or scent ne|nw|se|sw for a quadrant. Charges are
## capped per season and every use adds scent debt (see debt_now), so
## reset/next never refund them. Each use is logged for replay.
scent : Model, Str -> Model
scent = |model, arg| {
    code = if arg == "auto" or arg == "ne" or arg == "nw" or arg == "se" or arg == "sw" {
        arg
    } else if arg == "northeast" or arg == "north-east" { "ne" }
    else if arg == "northwest" or arg == "north-west" { "nw" }
    else if arg == "southeast" or arg == "south-east" { "se" }
    else if arg == "southwest" or arg == "south-west" { "sw" }
    else { "" }
    if code == "" {
        refuse(model, "scent takes no argument (richest source) or one quadrant: scent ne, scent nw, scent se, scent sw. No charge spent, no debt added.")
    } else if over(model) {
        refuse(model, "The season is over — scent cannot change it. Take [next season] or [reset].")
    } else if model.scents == 0 {
        refuse(model, "No scent charges left this season. Charges refill next season/attempt minus scent debt (now ${debt_now(model).to_str()}); [reset] does not refund them.")
    } else {
        target = scent_target(model, code)
        cells = List.join(List.map(RocList.indices(5), |dy| List.map(RocList.indices(5), |dx| { x: target.x + dx, y: target.y + dy })))
        trail = List.fold(cells, model.to_food, |t, c| if c.x < width and c.y < height { lay_strong(t, c.y * width + c.x) } else { t })
        spent = { ..model, to_food: trail, scents: model.scents - 1, scent_log: List.append(model.scent_log, "${model.ticks.to_str()}:${code}"), outcome: "scented" }
        { ..spent, notice: "Scent lure dropped (${code}). ${spent.scents.to_str()} charges left, scent debt now ${debt_now(spent).to_str()}." }
    }
}

lay_strong : List(U64), U64 -> List(U64)
lay_strong = |trail, index| List.set(trail, index, trail_cap) ?? trail

scent_target : Model, Str -> { x : U64, y : U64 }
scent_target = |model, code| {
    if code == "nw" { { x: 4, y: 1 } }
    else if code == "sw" { { x: 4, y: 7 } }
    else if code == "ne" { { x: 16, y: 1 } }
    else if code == "se" { { x: 16, y: 7 } }
    else {
        richest = List.fold(model.food, { x: 16, y: 4, left: 0 }, |best, fd| if fd.left > best.left { fd } else { best })
        { x: if richest.x > 2 { richest.x - 2 } else { 0 }, y: if richest.y > 2 { richest.y - 2 } else { 0 } }
    }
}

## Grades scale with the season goal (season 1: S 120, A 90, B 60,
## C 35, D 20, E 5, F below 5).
grade : Model -> Str
grade = |model| {
    if model.stored >= total_food { "S" }
    else if model.stored >= model.goal + 30 { "A" }
    else if model.stored >= model.goal { "B" }
    else if model.stored + 25 >= model.goal { "C" }
    else if model.stored + 40 >= model.goal { "D" }
    else if model.stored + 55 >= model.goal { "E" }
    else { "F" }
}

advance : Model, U64 -> Model
advance = |model, count| {
    if over(model) {
        refuse(model, "The season is over — ticks no longer advance it. Take [next season] to move on or [reset] to retry.")
    } else {
        ran = List.fold(RocList.indices(count), model, |m, _i| tick(m))
        { ..ran, outcome: if over(ran) { "done" } else { "ticked" }, notice: if over(ran) { "Season over: ${ran.stored.to_str()} stored, grade ${grade(ran)}. [next season] ${if won(ran) { "escalates" } else { "retries on a fresh placement" }}; [reset] replays this placement." } else { "" } }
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
        "All food stored after ${model.ticks.to_str()} ticks — grade ${grade(model)}. [next season] for a harder goal, [reset] to replay season ${model.season.to_str()}."
    } else if model.ticks >= model.season_len {
        if won(model) {
            "Season ${model.season.to_str()} won: ${model.stored.to_str()}/${total_food.to_str()} stored (goal ${model.goal.to_str()}) — grade ${grade(model)}. [next season] raises the goal; [reset] replays this placement."
        } else {
            "Season ${model.season.to_str()} lost: ${model.stored.to_str()}/${model.goal.to_str()} goal — grade ${grade(model)}. [next season] retries on a fresh placement (debt +1, nothing banked); [reset] replays this placement — scent earlier."
        }
    } else if won(model) {
        "Goal banked: ${model.stored.to_str()}/${model.goal.to_str()} with ${ticks_left(model).to_str()} ticks left — keep going for grade/all food, or [next season] now. Scent charges ${model.scents.to_str()}, debt ${debt_now(model).to_str()}."
    } else if danger(model) {
        "DANGER: ${ticks_left(model).to_str()} ticks left, need ${need(model).to_str()} more (${required_per_100(model).to_str()}/100 ticks required, pace ${pace_per_100(model).to_str()}/100) — scent now or step and watch the trails. Charges ${model.scents.to_str()}."
    } else {
        "${carrying(model).to_str()} ants carrying · season ${model.season.to_str()} goal ${model.goal.to_str()} by tick ${model.season_len.to_str()} (${ticks_left(model).to_str()} left, need ${need(model).to_str()}, pace ${pace_per_100(model).to_str()}/100, need ${required_per_100(model).to_str()}/100) · scent charges ${model.scents.to_str()}${if model.paused { " · PAUSED" } else { "" }}"
    }
}

## State-aware Buttons deck: every label is exactly a typed command.
buttons : Model -> Str
buttons = |model| {
    scent_buttons = if model.scents > 0 { " [scent] [scent ne] [scent nw] [scent se] [scent sw]" } else { "" }
    if over(model) {
        "Buttons: [next season] [reset] [help]"
    } else if model.paused {
        "Buttons: [resume] [tick] [step 50]${scent_buttons} [reset] [help]"
    } else if won(model) {
        "Buttons: [tick] [step 50]${scent_buttons} [pause] [next season] [reset] [help]"
    } else {
        "Buttons: [tick] [step 50]${scent_buttons} [pause] [reset] [help]"
    }
}

view : Model -> Str
view = |model| {
    header = "Ant Colony  season ${model.season.to_str()}  tick ${model.ticks.to_str()}/${model.season_len.to_str()}  stored ${model.stored.to_str()}/${total_food.to_str()} (goal ${model.goal.to_str()})  food left ${food_left(model).to_str()}  wins ${model.wins.to_str()}  campaign ${model.campaign.to_str()}${if model.paused { "  PAUSED" } else { "" }}"
    goal_line = "GOAL: store ${model.goal.to_str()} food by tick ${model.season_len.to_str()} (need ${need(model).to_str()}, ${ticks_left(model).to_str()} ticks left) · attempt ${(model.attempts + 1).to_str()} · scent charges ${model.scents.to_str()} · scent debt ${debt_now(model).to_str()} · grade if ended now ${grade(model)} (S all ${total_food.to_str()}, A goal+30, B goal, C/D/E/F below)"
    border = "+${Str.join_with(List.repeat("-", width), "")}+"
    grid = List.map(RocList.indices(height), |y| "|${Str.join_with(List.map(RocList.indices(width), |x| cell_char(model, x, y)), "")}|")
    notice_lines = if model.notice == "" { [] } else if model.outcome == "refused" { ["! ERROR: ${model.notice}"] } else { ["! NOTICE: ${model.notice}"] }
    lines = List.concat(List.concat(List.concat([header, goal_line, border], grid), [border, status(model)]), List.concat(notice_lines, ["N nest  * food  a ant  A ant with food  : food trail  . home trail", buttons(model)]))
    Str.join_with(lines, "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## The ants move on the host's tick clock; "tick" and "step N" also work.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants = |model| if over(model) or model.paused { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:200\"],\"requests\":[]}" }

num : U64 -> RocJson
num = |n| RocJson.Number(n.to_str())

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
id_scale_json_u64_all = |id_ce_rem, id_ce_needle, id_ce_diff, id_ce_acc|
    match Str.split_first(id_ce_rem, id_ce_needle) {
        Err(_) => "${id_ce_acc}${id_ce_rem}"
        Ok(id_ce_parts) => {
            id_ce_after = Str.trim_start(id_ce_parts.after)
            id_ce_bytes = Str.to_utf8(id_ce_after)
            id_ce_parsed = id_scan_u64_digits(id_ce_bytes, 0, 0)
            if id_ce_parsed.digits == 0 {
                id_scale_json_u64_all(id_ce_parts.after, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}")
            } else {
                id_ce_scaled = Cohort.difficulty_score_bonus(id_ce_parsed.value, id_ce_diff)
                id_ce_rest = match Str.from_utf8(List.drop_first(id_ce_bytes, id_ce_parsed.digits)) {
                    Ok(id_ce_s) => id_ce_s
                    Err(_) => ""
                }
                id_scale_json_u64_all(id_ce_rest, id_ce_needle, id_ce_diff, "${id_ce_acc}${id_ce_parts.before}${id_ce_needle}${U64.to_str(id_ce_scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                id_ce_digit = (b - 48).to_u64()
                id_ce_next = if acc > 1844674407370955160 { acc } else { acc * 10 + id_ce_digit }
                id_scan_u64_digits(bytes, idx + 1, id_ce_next)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| encode_or_crash(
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
        { key: "attempt", value: num(model.attempts + 1) },
        { key: "scent_debt", value: num(debt_now(model)) },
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

## The run depends only on the base seed, season, attempt, carried
## scent debt and tick count (plus scent events), so a snapshot holds
## just those and restore replays. v4 adds attempts/debt; v3
## (season/wins/campaign) and v1/v2 legacy snapshots still restore
## with attempt 0 and no carried debt. Pause is transient and
## deliberately not snapshotted: a restore comes back unpaused.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |id_ce_raw, id_ce_difficulty| {
    id_ce_d = Cohort.normalize_difficulty(id_ce_difficulty)
    if id_ce_d == "normal" {
        id_ce_raw
    } else {
        id_ce_trimmed = Str.trim(id_ce_raw)
        if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
            if Str.contains(id_ce_trimmed, "\"difficulty\":") {
                id_ce_raw
            } else {
                id_ce_prefix = Str.drop_suffix(id_ce_trimmed, "}")
                id_ce_sep = if Str.trim(id_ce_prefix) == "{" { "" } else { "," }
                "${id_ce_prefix}${id_ce_sep}\"difficulty\":\"${id_ce_d}\"}"
            }
        } else if Str.contains(id_ce_raw, "|diff=") {
            id_ce_raw
        } else {
            "${id_ce_raw}|diff=${id_ce_d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => "normal"
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(id_ce_parts.after)
                    Ok(id_ce_val) => Cohort.normalize_difficulty(id_ce_val.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |id_ce_raw| {
    id_ce_trimmed = Str.trim(id_ce_raw)
    if Str.starts_with(id_ce_trimmed, "{") and Str.ends_with(id_ce_trimmed, "}") {
        match Str.split_last(id_ce_trimmed, ",\"difficulty\":\"") {
            Ok(id_ce_parts) =>
                match Str.split_first(id_ce_parts.after, "\"") {
                    Ok(id_ce_rest) => if id_ce_rest.after == "}" { "${id_ce_parts.before}}" } else { id_ce_raw }
                    Err(_) => id_ce_raw
                }
            Err(_) =>
                match Str.split_last(id_ce_trimmed, "{\"difficulty\":\"") {
                    Ok(id_ce_parts) =>
                        if id_ce_parts.before == "" {
                            match Str.split_first(id_ce_parts.after, "\"") {
                                Ok(id_ce_rest) => if id_ce_rest.after == "}" { "{}" } else { id_ce_raw }
                                Err(_) => id_ce_raw
                            }
                        } else {
                            id_ce_raw
                        }
                    Err(_) => id_ce_raw
                }
        }
    } else {
        match Str.split_last(id_ce_raw, "|diff=") {
            Err(_) => id_ce_raw
            Ok(id_ce_parts) => id_ce_parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| "ant-colony v4 seed ${model.seed.to_str()} season ${model.season.to_str()} tick ${model.ticks.to_str()} wins ${model.wins.to_str()} campaign ${model.campaign.to_str()} attempts ${model.attempts.to_str()} debt ${model.debt.to_str()} scents ${if List.is_empty(model.scent_log) { "none" } else { Str.join_with(model.scent_log, ",") }}"

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    words = Str.split_on(RocText.trim(text), " ")
    v1 = List.len(words) == 6 and List.get(words, 1) == Ok("v1")
    v2 = List.len(words) == 8 and List.get(words, 1) == Ok("v2") and List.get(words, 6) == Ok("scents")
    v3 = List.len(words) == 14 and List.get(words, 1) == Ok("v3") and List.get(words, 4) == Ok("season") and List.get(words, 6) == Ok("tick") and List.get(words, 8) == Ok("wins") and List.get(words, 10) == Ok("campaign") and List.get(words, 12) == Ok("scents")
    v4 = List.len(words) == 18 and List.get(words, 1) == Ok("v4") and List.get(words, 4) == Ok("season") and List.get(words, 6) == Ok("tick") and List.get(words, 8) == Ok("wins") and List.get(words, 10) == Ok("campaign") and List.get(words, 12) == Ok("attempts") and List.get(words, 14) == Ok("debt") and List.get(words, 16) == Ok("scents")
    legacy_shape = (v1 or v2) and List.get(words, 0) == Ok("ant-colony") and List.get(words, 2) == Ok("seed") and List.get(words, 4) == Ok("tick")
    v34_shape = (v3 or v4) and List.get(words, 0) == Ok("ant-colony") and List.get(words, 2) == Ok("seed")
    seed = digits_any(List.get(words, 3) ?? "")
    season = if v3 or v4 { digits_any(List.get(words, 5) ?? "") } else { { ok: Bool.True, value: 1 } }
    ticks = digits_any(List.get(words, if v3 or v4 { 7 } else { 5 }) ?? "")
    wins = if v3 or v4 { digits_any(List.get(words, 9) ?? "") } else { { ok: Bool.True, value: 0 } }
    campaign = if v3 or v4 { digits_any(List.get(words, 11) ?? "") } else { { ok: Bool.True, value: 0 } }
    attempts = if v4 { digits_any(List.get(words, 13) ?? "") } else { { ok: Bool.True, value: 0 } }
    debt = if v4 { digits_any(List.get(words, 15) ?? "") } else { { ok: Bool.True, value: 0 } }
    ## Bounds keep replay finite and reject unreachable states: season
    ## count, wins no more than seasons finished, campaign no more
    ## than a perfect 120 per banked win (v4; v3 losses also banked,
    ## so v3 keeps the looser per-season bound), ticks within the
    ## season clock, attempts/debt/seed bounded so placement maths
    ## cannot overflow. Scent events are checked by replay below:
    ## charges granted shrink with debt, so a log longer than the
    ## charges that debt allows never replays and is rejected.
    campaign_cap = if v4 { 120 * wins.value } else { 120 * (if season.value == 0 { 0 } else { season.value - 1 }) }
    sane = seed.ok and seed.value < 10000000000000000000 and season.ok and season.value >= 1 and season.value <= 1000 and wins.ok and wins.value < season.value and campaign.ok and campaign.value <= campaign_cap and attempts.ok and attempts.value <= 100000 and debt.ok and debt.value <= 1000000 and ticks.ok and ticks.value <= len_for(season.value) and ticks.value <= tick_cap
    if (legacy_shape or v34_shape) and sane {
        events = if v1 { [] } else { List.keep_if(Str.split_on(List.get(words, if v4 { 17 } else if v3 { 13 } else { 7 }) ?? "", ","), |e| e != "" and e != "none") }
        ## At most the 5 charges a season grants; more means tampering.
        if List.len(events) > 5 {
            init(0)
        } else {
            replayed = List.fold(RocList.indices(ticks.value + 1), init_season(seed.value, season.value, wins.value, campaign.value, attempts.value, debt.value), |m, t| {
                scented = List.fold(events, m, |acc, e| {
                    parts = Str.split_on(e, ":")
                    at = digits_any(List.get(parts, 0) ?? "")
                    code = List.get(parts, 1) ?? "auto"
                    if at.ok and at.value == t and List.len(parts) == 2 { scent(acc, code) } else { acc }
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
expect snapshot(hundred) == "ant-colony v4 seed 0 season 1 tick 100 wins 0 campaign 0 attempts 0 debt 0 scents none"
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
        Str.contains(view(seed0), "Buttons: [tick] [step 50] [scent] [scent ne]") and Str.contains(view(seed0), "GOAL: store 60 food by tick 3000")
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
# Lose to completion via button labels: clock runs out short of the
# goal; [next season] retries the SAME season on a fresh placement
# (seed rotation), banks nothing, adds debt; [reset] then replays
# that attempt's placement.
expect {
    lost = update({ ..seed0, stored: 10, ticks: 2999 }, 1, "[tick]")
    next = update(lost, 1, "[next season]")
    retry = update(next, 1, "[reset]")
    over(lost) and !won(lost) and Str.contains(view(lost), "Season 1 lost") and
        Str.contains(view(lost), "Buttons: [next season] [reset] [help]") and
        next.season == 1 and next.attempts == 1 and next.wins == 0 and
        next.campaign == 0 and next.goal == 60 and next.food != seed0.food and
        next.debt == 1 and next.scents == 4 and
        retry.attempts == 1 and retry.food == next.food and retry.scents == 4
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
        wants(paused) == "{}" and
        Str.contains(view(paused), "Buttons: [resume] [tick] [step 50]")
}
# Invalid input is loud and free: bad scent quadrant spends no charge,
# unknown/empty/bad-step commands explain themselves in the notice.
expect {
    bad_scent = update(seed0, 1, "scent middle")
    bad_scent.scents == 5 and bad_scent.outcome == "refused" and
        Str.contains(view(bad_scent), "! ERROR: scent takes") and debt_now(bad_scent) == 0 and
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
# Snapshot v4 carries the campaign; tampered bounds restore to init(0),
# and legacy v1/v2 above still restore as season 1.
expect {
    season2 = update(update({ ..seed0, stored: 70, ticks: 3000 }, 1, "next"), 1, "scent se")
    played2 = update(season2, 1, "step 50")
    restore(snapshot(played2)) == { ..played2, outcome: "", notice: "" } and
        restore("ant-colony v3 seed 0 season 2 tick 10 wins 5 campaign 0 scents none") == init(0) and
        restore("ant-colony v3 seed 0 season 1 tick 3001 wins 0 campaign 0 scents none") == init(0) and
        restore("ant-colony v3 seed 0 season 1 tick 10 wins 0 campaign 0 scents 0:ne,1:ne,2:ne,3:ne,4:ne,5:ne") == init(0)
}


# Lane YV/HR: canonicalisation — case, brackets, extra spaces, aliases
# all reach the same commands; refusals consume nothing.
expect update(seed0, 1, "[Tick]").ticks == 1 and update(seed0, 1, "  STEP   50 ").ticks == 50 and update(seed0, 1, "step50").ticks == 50
expect update(seed0, 1, "Scent NE").scents == 4 and update(seed0, 1, "lure southwest").scent_log == ["0:sw"] and canon("[ Next   Season ]") == "next season"
expect {
    refused = update(seed0, 1, "STEP lots")
    refused.outcome == "refused" and refused.ticks == 0 and refused.scents == 5 and
        Str.contains(view(refused), "! ERROR: step needs")
}
# Pause/resume are strict (resume while running used to pause).
expect update(seed0, 1, "resume").outcome == "refused" and !update(seed0, 1, "resume").paused and update(update(seed0, 1, "pause"), 1, "pause").outcome == "refused"
# Scent debt survives reset and a won season change: no charge refund.
expect {
    spent = update(update(seed0, 1, "scent ne"), 1, "scent sw")
    reset = update(spent, 1, "reset")
    debt_now(spent) == 2 and reset.scents == 3 and reset.debt == 2 and
        reset.food == seed0.food and reset.ticks == 0 and
        Str.contains(view(reset), "scent debt 2")
}
expect {
    banked = update({ ..seed0, stored: 70, ticks: 3000, debt: 2, scent_log: ["0:ne"] }, 1, "next season")
    banked.season == 2 and banked.debt == 3 and banked.scents == 2 and banked.attempts == 0
}
expect charges_for(0) == 5 and charges_for(3) == 2 and charges_for(99) == 2
# Grades run S-F; F is a near-empty store.
expect grade({ ..seed0, stored: 120 }) == "S" and grade({ ..seed0, stored: 20 }) == "D" and grade({ ..seed0, stored: 5 }) == "E" and grade({ ..seed0, stored: 4 }) == "F"
# Buttons are state-aware: no [next season] mid-season, no [scent]
# with no charges, [next season] appears once the goal is banked.
expect !Str.contains(view(seed0), "[next season]") and !Str.contains(view({ ..seed0, scents: 0 }), "[scent]") and Str.contains(view({ ..seed0, stored: 61, ticks: 10 }), "[next season]")
# Win to completion through button labels only, then escalate.
expect {
    banked = update({ ..seed0, stored: 60, ticks: 2999 }, 1, "[tick]")
    next = update(banked, 1, "[next season]")
    over(banked) and won(banked) and next.season == 2 and next.wins == 1 and
        next.campaign == 60 and Str.contains(view(next), "GOAL: store 75 food by tick 2800")
}
# Snapshot v4 forgery: campaign beyond banked wins, a scent log longer
# than debt-shrunk charges allow, and legacy v3 still restoring.
expect restore("ant-colony v4 seed 0 season 2 tick 10 wins 0 campaign 50 attempts 0 debt 0 scents none") == init(0)
expect restore("ant-colony v4 seed 0 season 1 tick 10 wins 0 campaign 0 attempts 0 debt 3 scents 0:ne,1:ne,2:ne") == init(0)
expect restore("ant-colony v3 seed 0 season 1 tick 100 wins 0 campaign 0 scents none") == { ..hundred, outcome: "" }
expect {
    retry = update(update({ ..seed0, stored: 10, ticks: 3000 }, 1, "next season"), 1, "scent ne")
    restore(snapshot(retry)) == { ..retry, outcome: "", notice: "" } and retry.attempts == 1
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

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    id_ce_sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(id_ce_sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(id_ce_sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(id_ce_sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
