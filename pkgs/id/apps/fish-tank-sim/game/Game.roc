import lib.RocNum
import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

# Fish Tank: keep a small aquarium healthy for eight days.
#
# Goal: keep at least one fish alive through day 8 (beat 240) for a win;
# losing every fish ends the tank early. Score grades the tank S/A/B/C/D,
# or F when every fish is gone. After the tank ends, Next starts a fresh
# tank on the next seed - one level harder after a win, the same level
# after a loss. Hint gives contextual advice, DANGER lines warn before
# dirt or hunger reaches failure, and refused actions explain themselves
# in the note line. The view declares a button row ([Feed] [Clean] ...)
# whose labels, lowercased, are the same commands the text box accepts.
#
# Fish swim back and forth, drift toward the middle of the school and grow
# hungrier every beat. A fish at hunger 40 or more swims to the nearest food
# pellet; a pellet eases its hunger by 40, and a fish that reaches 100
# starves. Fish dirty the water on a fixed schedule; uneaten pellets rot on
# the sand and starved fish foul it more. Plants grow while the water has
# nutrients and clean it as they grow. Very dirty water stresses the fish,
# and well-fed fish in clean water breed. All randomness comes from the
# seed, so the same seed and the same inputs always give the same tank.
Fish : { x : U64, y : U64, dir : U64, hunger : U64 }
Pellet : { x : U64, y : U64, age : U64 }
# note is transient feedback (hint text or why an action was refused).
# It is not part of the snapshot tape: restoring a snapshot rebuilds the
# tank exactly and leaves the note blank.
Model : {
    seed : U64, difficulty : U64, fish : List(Fish), pellets : List(Pellet), plants : List(U64), dirt : U64,
    cleans : U64, feed : U64, cursor : U64, rng : U64, clock : U64, running : Bool, born : U64, died : U64, phase : Str, path : Str, note : Str,
    refused_caps : List(Str),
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

columns : U64
columns = 20

## Rows 0 to 6 are water; row 7 is the sand.
water_rows : U64
water_rows = 7

## Eight days of 30 beats.
last_beat : U64
last_beat = 240

day_length : U64
day_length = 30

cap : U64 -> U64
cap = |v| if v > 100 { 100 } else { v }

days_cap : U64 -> U64
days_cap = |v| if v > 8 { 8 } else { v }

toward : U64, U64 -> U64
toward = |from_value, goal| if goal > from_value { from_value + 1 } else if goal < from_value { from_value - 1 } else { from_value }

## ---- the tank ------------------------------------------------------------------

fish_count : U64 -> U64
fish_count = |difficulty| 2 + 2 * difficulty

## Fish dirty the water every this many beats.
waste_every : U64 -> U64
waste_every = |difficulty| if difficulty == 1 { 12 } else if difficulty == 2 { 10 } else { 8 }

Stocking : { rng : U64, fish : List(Fish), plants : List(U64), placed : U64 }

stock : U64, Stocking -> Stocking
stock = |difficulty, s|
    if List.len(s.fish) < fish_count(difficulty) {
        x = Rng.park_miller_sample(s.rng, columns)
        y = Rng.park_miller_sample(x.rng, water_rows)
        d = Rng.park_miller_sample(y.rng, 2)
        h = Rng.park_miller_sample(d.rng, 30)
        stock(difficulty, { ..s, rng: h.rng, fish: List.append(s.fish, { x: x.index, y: y.index, dir: d.index, hunger: h.index }) })
    } else if s.placed < 2 {
        c = Rng.park_miller_sample(s.rng, columns)
        if (List.get(s.plants, c.index) ?? 1) == 0 {
            stock(difficulty, { ..s, rng: c.rng, plants: List.set(s.plants, c.index, 1) ?? s.plants, placed: s.placed + 1 })
        } else {
            stock(difficulty, { ..s, rng: c.rng })
        }
    } else { s }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    stocked = stock(difficulty, { rng: s + 1, fish: [], plants: List.repeat(0, columns), placed: 0 })
    {
        seed: s, difficulty, fish: stocked.fish, pellets: [], plants: stocked.plants, dirt: 10, cleans: 3, feed: 4 + 2 * difficulty, cursor: columns / 2,
        rng: stocked.rng, clock: 0, running: Bool.False, born: 0, died: 0, phase: "in_progress", path: "", note: "",
        refused_caps: [],
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- a beat --------------------------------------------------------------------

## Pellets sink a row every other beat and rot after 20 beats on the sand.
Sinking : { pellets : List(Pellet), dirt : U64 }

sink : Model -> Model
sink = |m| {
    sunk = List.fold(m.pellets, { pellets: [], dirt: m.dirt }, |acc, p|
        if p.y < water_rows - 1 {
            { ..acc, pellets: List.append(acc.pellets, { ..p, y: (if m.clock % 2 == 0 { p.y + 1 } else { p.y }) }) }
        } else if p.age + 1 >= 20 {
            { ..acc, dirt: cap(acc.dirt + 3) }
        } else {
            { ..acc, pellets: List.append(acc.pellets, { ..p, age: p.age + 1 }) }
        })
    { ..m, pellets: sunk.pellets, dirt: sunk.dirt }
}

Swim : { rng : U64, fish : List(Fish), pellets : List(Pellet), dirt : U64, died : U64 }

nearest : List(Pellet), U64, U64 -> Pellet
nearest = |pellets, x, y| {
    head = List.first(pellets) ?? { x, y, age: 0 }
    List.fold(pellets, head, |best, p| if RocNum.abs_diff(p.x, x) + RocNum.abs_diff(p.y, y) < RocNum.abs_diff(best.x, x) + RocNum.abs_diff(best.y, y) { p } else { best })
}

## The index of the first pellet on x, y, or the length when there is none.
pellet_at : List(Pellet), U64, U64 -> U64
pellet_at = |pellets, x, y| {
    hits = List.keep_if(List.map_with_index(pellets, |p, i| if p.x == x and p.y == y { i } else { List.len(pellets) }), |i| i < List.len(pellets))
    List.first(hits) ?? List.len(pellets)
}

without : List(Pellet), U64 -> List(Pellet)
without = |pellets, k| List.concat(List.take_first(pellets, k), List.drop_first(pellets, k + 1))

swim_one : U64, U64, Swim, Fish, U64 -> Swim
swim_one = |clock, middle, acc, f, i| {
    hunger = f.hunger + 1 + (if acc.dirt >= 80 { 2 } else { 0 })
    if hunger >= 100 {
        { ..acc, dirt: cap(acc.dirt + 10), died: acc.died + 1 }
    } else {
        moved =
            if hunger >= 40 and !List.is_empty(acc.pellets) {
                p = nearest(acc.pellets, f.x, f.y)
                if p.x != f.x { { rng: acc.rng, x: toward(f.x, p.x), y: f.y, dir: f.dir } }
                else { { rng: acc.rng, x: f.x, y: toward(f.y, p.y), dir: f.dir } }
            } else {
                turn = Rng.park_miller_sample(acc.rng, 12)
                dir0 = if turn.index == 0 { 1 - f.dir } else { f.dir }
                across =
                    if (clock + i) % 2 == 0 {
                        if dir0 == 0 {
                            if f.x + 1 < columns { { x: f.x + 1, dir: dir0 } } else { { x: f.x - 1, dir: 1 } }
                        } else {
                            if f.x > 0 { { x: f.x - 1, dir: dir0 } } else { { x: f.x + 1, dir: 0 } }
                        }
                    } else { { x: f.x, dir: dir0 } }
                drift = Rng.park_miller_sample(turn.rng, 4)
                y =
                    if drift.index == 0 { toward(f.y, middle) }
                    else if drift.index == 1 { if f.y > 0 { f.y - 1 } else { f.y + 1 } }
                    else { f.y }
                { rng: drift.rng, x: across.x, y, dir: across.dir }
            }
        k = pellet_at(acc.pellets, moved.x, moved.y)
        ate = k < List.len(acc.pellets)
        fed = if ate { if hunger > 40 { hunger - 40 } else { 0 } } else { hunger }
        {
            ..acc,
            rng: moved.rng,
            pellets: (if ate { without(acc.pellets, k) } else { acc.pellets }),
            fish: List.append(acc.fish, { x: moved.x, y: moved.y, dir: moved.dir, hunger: fed }),
        }
    }
}

swim : Model -> Model
swim = |m| {
    n = List.len(m.fish)
    middle = if n == 0 { 0 } else { List.fold(m.fish, 0, |sum, f| sum + f.y) / n }
    swum = List.fold(
        List.map_with_index(m.fish, |f, i| { f, i }),
        { rng: m.rng, fish: [], pellets: m.pellets, dirt: m.dirt, died: m.died },
        |acc, entry| swim_one(m.clock, middle, acc, entry.f, entry.i),
    )
    { ..m, rng: swum.rng, fish: swum.fish, pellets: swum.pellets, dirt: swum.dirt, died: swum.died }
}

## Waste, plant growth, plant cleaning and breeding, on their schedules.
seasons : Model -> Model
seasons = |m| {
    t = m.clock
    wasted = if t % waste_every(m.difficulty) == 0 { cap(m.dirt + List.len(m.fish) / 2 + 1) } else { m.dirt }
    grown =
        if t % 15 == 0 and wasted >= 5 { List.map(m.plants, |h| if h > 0 and h < 5 { h + 1 } else { h }) }
        else { m.plants }
    green = List.fold(grown, 0, |sum, h| sum + h) / 3
    cleaned = if t % 10 == 0 { if wasted > green { wasted - green } else { 0 } } else { wasted }
    healthy = List.keep_if(m.fish, |f| f.hunger < 30)
    breeds = t % 40 == 0 and t > 0 and List.len(m.fish) < 12 and cleaned < 40 and List.len(healthy) >= 2
    parent = List.first(healthy) ?? { x: 0, y: 0, dir: 0, hunger: 0 }
    {
        ..m,
        dirt: cleaned,
        plants: grown,
        feed: (if t > 0 and t % 10 == 0 and m.feed < 10 { m.feed + 1 } else { m.feed }),
        fish: (if breeds { List.append(m.fish, { x: parent.x, y: parent.y, dir: 0, hunger: 20 }) } else { m.fish }),
        born: (if breeds { m.born + 1 } else { m.born }),
    }
}

tick : Model -> Model
tick = |m| {
    after = seasons(swim(sink(m)))
    stepped = { ..after, clock: m.clock + 1 }
    if stepped.clock >= last_beat or List.is_empty(stepped.fish) { { ..stepped, phase: "ended" } } else { stepped }
}

## ---- play ----------------------------------------------------------------------

plant_count : Model -> U64
plant_count = |m| List.count_if(m.plants, |h| h > 0)

## A win is an ended tank with fish still alive; an ended tank with no
## fish is a loss, whenever it happens.
survived : Model -> Bool
survived = |m| m.phase == "ended" and !List.is_empty(m.fish)

max_hunger : Model -> U64
max_hunger = |m| List.fold(m.fish, 0, |worst, f| if f.hunger > worst { f.hunger } else { worst })

## Beats until the feed tin refills one pellet (the refill lands on the
## tick whose starting clock is a positive multiple of 10).
refill_in : Model -> U64
refill_in = |m| if m.clock == 0 { 11 } else if m.clock % 10 == 0 { 1 } else { 11 - (m.clock % 10) }

## After a win the next tank is one level harder (Hard stays Hard);
## after a loss it retries the same level. Either way it is a fresh
## tank on the next seed, with a fresh tape, so its snapshot is an
## ordinary FT1 header for the new tank.
next_difficulty : Model -> U64
next_difficulty = |m| if survived(m) and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }

next_tank : Model -> Model
next_tank = |m| start(m.seed + 1, next_difficulty(m))

## Contextual advice for the Hint command, most urgent first.
hint_text : Model -> Str
hint_text = |m| {
    hunger = max_hunger(m)
    waits = refill_in(m)
    if survived(m) { "Hint: Next starts a fresh tank one level harder (Hard stays Hard) on the next seed; Reset replays this seed on Normal." }
    else if m.phase == "ended" { "Hint: Next starts a fresh tank at this level on the next seed. Feed fish at hunger 40 before they reach 70, and keep dirt under 80." }
    else if m.path == "" { "Hint: Level changes difficulty before your first move. Plant weeds first - they clean the water and score - feed only hungry fish, then Run." }
    else if m.dirt >= 80 { "Hint: dirt at ${m.dirt.to_str()}% makes hunger rise three times as fast. Clean now if you can; otherwise plant weeds and feed." }
    else if hunger >= 70 { "Hint: a fish at hunger ${hunger.to_str()} starves at 100. Move the feeder over it and Feed; hungry fish swim to pellets." }
    else if m.feed == 0 and hunger >= 40 { "Hint: the tin is empty and refills in ${waits.to_str()} beats. Plant weeds meanwhile and save the next pellet for the hungriest fish." }
    else if m.dirt >= 50 and m.cleans > 0 { "Hint: dirt at ${m.dirt.to_str()}% is heading for the 80% stress line. Clean, or plant more weeds to clean slowly." }
    else if m.dirt >= 50 { "Hint: no water changes left, so plant weeds - every 10 beats they clean a third of their total height." }
    else if m.clock == 0 { "Hint: plant weeds and feed hungry fish while paused, then Run starts the clock." }
    else if plant_count(m) < 4 { "Hint: plant more weeds (up to 8). They clean the water every 10 beats and score 10 per level." }
    else if hunger >= 40 { "Hint: hungry fish (hunger 40 or more) swim to pellets. Feed above them; one pellet eases hunger by 40." }
    else if m.dirt >= 40 { "Hint: breeding needs dirt under 40% and two well-fed fish. Clean or plant to get there." }
    else { "Hint: keep dirt under 40% and fish well fed so fry are born every 40 beats; save water changes for dirt near 80%." }
}

## Contextual advice for the help command.
help_text : Str
help_text = "Help: left/right (a/d) move feeder, feed (f) drop pellet, plant (g) plant weed, clean (c) change water, run/pause (p), step (n) one beat, level (v) before first move, hint (h) contextual advice, next (x) after end, reset replay seed, help (?) commands."

## Commands: the button labels lowercased (left, right, feed, plant,
## clean, run, pause, step, hint, help, next, level, reset), the original
## single keys (a d f g c p n v h x ?, either case), and host beats.
## Word commands record the same single tape letter as their key, so
## the snapshot tape alphabet and format are unchanged. A refused
## action records nothing and explains itself in the note instead.
id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, note: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if key == "help" or key == "usage" or key == "?" { { ..m, note: help_text } }
    else if key == "next" or key == "x" or key == "X" {
        if m.phase == "ended" { next_tank(m) }
        else { { ..m, note: "Next tank unlocks when this tank ends - win by surviving day 8, or lose every fish." } }
    } else if key == "hint" or key == "h" or key == "H" { { ..m, note: hint_text(m) } }
    else if m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path { m }
    else if RocCap.is_beat(key) { if m.running { tick({ ..m, path: "${m.path}." }) } else { m } }
    else if key == "n" or key == "N" or key == "step" {
        if m.running { { ..m, note: "Already running - Pause first, then Step one beat at a time." } }
        else { tick({ ..m, note: "", path: "${m.path}n" }) }
    } else if key == "p" or key == "P" { { ..m, running: !m.running, note: "", path: "${m.path}p" } }
    else if key == "run" {
        if m.running { { ..m, note: "Already running - Pause stops the clock." } }
        else { { ..m, running: Bool.True, note: "", path: "${m.path}p" } }
    } else if key == "pause" {
        if m.running { { ..m, running: Bool.False, note: "", path: "${m.path}p" } }
        else { { ..m, note: "Already paused - Run starts the clock, Step advances one beat." } }
    } else if key == "v" or key == "V" or key == "level" {
        if m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
        else { { ..m, note: "Level only changes before the first move - Reset, then Level." } }
    } else if key == "a" or key == "A" or key == "left" {
        if m.cursor > 0 { { ..m, cursor: m.cursor - 1, note: "", path: "${m.path}a" } }
        else { { ..m, note: "Feeder is already at the left edge." } }
    } else if key == "d" or key == "D" or key == "right" {
        if m.cursor + 1 < columns { { ..m, cursor: m.cursor + 1, note: "", path: "${m.path}d" } }
        else { { ..m, note: "Feeder is already at the right edge." } }
    } else if key == "f" or key == "F" or key == "feed" {
        if List.len(m.pellets) >= 6 { { ..m, note: "Cannot feed: 6 pellets are already in the water - wait for the fish to eat." } }
        else if m.feed == 0 {
            waits = refill_in(m)
            { ..m, note: "Cannot feed: the tin is empty - it refills one pellet in ${waits.to_str()} beats." }
        } else { { ..m, feed: m.feed - 1, pellets: List.append(m.pellets, { x: m.cursor, y: 0, age: 0 }), note: "", path: "${m.path}f" } }
    } else if key == "g" or key == "G" or key == "plant" {
        if (List.get(m.plants, m.cursor) ?? 1) != 0 { { ..m, note: "Cannot plant: a weed already grows below the feeder - move Left or Right." } }
        else if plant_count(m) >= 8 { { ..m, note: "Cannot plant: the tank already has 8 plants." } }
        else { { ..m, plants: List.set(m.plants, m.cursor, 1) ?? m.plants, note: "", path: "${m.path}g" } }
    } else if key == "c" or key == "C" or key == "clean" {
        if m.cleans > 0 { { ..m, dirt: (if m.dirt > 30 { m.dirt - 30 } else { 0 }), cleans: m.cleans - 1, note: "", path: "${m.path}c" } }
        else { { ..m, note: "Cannot clean: no water changes left - plants clean the water slowly." } }
    } else { { ..m, note: "Unknown command - try left, right, feed, plant, clean, run, pause, step, hint, help, next or reset." } }

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 250)

## 100 for every fish, 50 for every fry born, 10 for every plant level and
## a point for every percent of clean water.
points : Model -> U64
points = |m| 100 * List.len(m.fish) + 50 * m.born + 10 * List.fold(m.plants, 0, |sum, h| sum + h) + 100 - m.dirt

## Grade bands scale with the starting school, so Easy and Hard grade
## alike: points per starting fish. Losing every fish is an F.
grade : Model -> Str
grade = |m|
    if List.is_empty(m.fish) { "F" }
    else if points(m) / fish_count(m.difficulty) >= 180 { "S" }
    else if points(m) / fish_count(m.difficulty) >= 150 { "A" }
    else if points(m) / fish_count(m.difficulty) >= 120 { "B" }
    else if points(m) / fish_count(m.difficulty) >= 90 { "C" }
    else { "D" }

warn_add : Str, Bool, Str -> Str
warn_add = |acc, cond, text|
    if cond {
        if acc == "" { text } else { Str.concat(acc, Str.concat("  ", text)) }
    } else { acc }

## Every live threat at once, worst first, so a player who looks away
## still sees dirt, hunger, an empty tin and a lone last fish coming.
danger : Model -> Str
danger = |m|
    if m.phase != "in_progress" { "" }
    else {
        hunger = max_hunger(m)
        waits = refill_in(m)
        d1 = warn_add("", m.dirt >= 80, "DANGER: water is filthy (${m.dirt.to_str()}%) and hunger rises 3x - Clean now.")
        d2 = warn_add(d1, m.dirt >= 60 and m.dirt < 80, "Warning: dirt ${m.dirt.to_str()}% is rising toward the 80% stress line - Clean or plant.")
        d3 = warn_add(d2, hunger >= 85, "DANGER: a fish at hunger ${hunger.to_str()} is about to starve at 100 - Feed now.")
        d4 = warn_add(d3, hunger >= 70 and hunger < 85, "Warning: a fish is starving at hunger ${hunger.to_str()} - Feed it.")
        d5 = warn_add(d4, m.feed == 0 and hunger >= 40, "DANGER: the feed tin is empty while fish are hungry - it refills in ${waits.to_str()} beats.")
        d6 = warn_add(d5, hunger >= 40 and List.is_empty(m.pellets) and m.feed > 0, "Warning: hungry fish (hunger ${hunger.to_str()}) and no pellets in the water - Feed.")
        d7 = warn_add(d6, m.cleans == 0 and m.dirt >= 50, "Warning: no water changes left - plants must clean the water.")
        d8 = warn_add(d7, List.len(m.fish) == 1, "DANGER: only one fish left - lose it and the tank is lost.")
        warn_add(d8, List.any(m.pellets, |p| p.age >= 15), "Warning: pellets are rotting on the sand and will foul the water.")
    }

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## A fish shows the way it swims (> or <), or } when it is hungry; a pellet is
## *. Dirty water shows dots. Plants show their height in the sand.
cell : Model, U64, U64 -> Str
cell = |m, x, y| {
    here = List.keep_if(m.fish, |f| f.x == x and f.y == y)
    when_empty = if m.dirt >= 50 and (x + y) % 3 == 0 { "." } else { " " }
    match List.first(here) {
        Ok(f) => if f.hunger >= 40 { "}" } else if f.dir == 0 { ">" } else { "<" }
        Err(_) => if List.any(m.pellets, |p| p.x == x and p.y == y) { "*" } else { when_empty }
    }
}

tank : Model -> Str
tank = |m| {
    pointer = Str.join_with(List.map(RocList.indices(columns), |x| if x == m.cursor { "v" } else { " " }), "")
    water = List.map(RocList.indices(water_rows), |y| "|${Str.join_with(List.map(RocList.indices(columns), |x| cell(m, x, y)), "")}|")
    sand = Str.join_with(List.map(m.plants, |h| if h == 0 { "_" } else { h.to_str() }), "")
    Str.join_with(List.concat(List.prepend(water, " ${pointer}"), ["|${sand}|"]), "\n")
}

## The goal while playing, and the win/lose verdict with the final
## score and grade once the tank ends. No square brackets here: only
## the declared button row may carry them.
outcome : Model -> Str
outcome = |m| {
    beats_left = if m.clock < last_beat { last_beat - m.clock } else { 0 }
    if survived(m) {
        nd = next_difficulty(m)
        "YOU WIN - the tank survived all 8 days. Final score ${points(m).to_str()} pts, grade ${grade(m)}. Next starts a fresh ${Record.level_name(nd)} tank on the next seed."
    } else if m.phase == "ended" {
        day = days_cap(m.clock / day_length + 1)
        "YOU LOSE - every fish is gone by beat ${m.clock.to_str()} (day ${day.to_str()}). Final score ${points(m).to_str()} pts, grade ${grade(m)}. Next starts a fresh ${level(m)} tank on the next seed."
    } else {
        "Goal: keep at least one fish alive through day 8 (beat 240) - ${beats_left.to_str()} beats left. Score: 100 per fish, 50 per fry, 10 per plant level, plus clean-water points."
    }
}

notice : Model -> Str
notice = |m|
    if m.phase == "ended" {
        if survived(m) { "Tank complete. Next for a harder fresh tank, Reset to replay this seed." }
        else { "Tank lost. Next for a fresh tank at this level, Reset to replay this seed." }
    }
    else if m.running { "The tank is running. Pause stops the clock." }
    else if m.clock == 0 { "Plant weeds, feed hungry fish, then Run starts the clock. Hint gives advice." }
    else { "Paused. Run resumes, Step advances one beat." }

## The declared button row: the host builds its controls from these
## labels, and each label lowercased is a command update accepts.
buttons : Model -> Str
buttons = |m| {
    run_label = if m.running { "Pause" } else { "Run" }
    if m.phase == "ended" { "[Next] [Reset] [Hint]" }
    else if m.path == "" { "[Left] [Right] [Feed] [Plant] [Clean] [${run_label}] [Step] [Hint] [Level] [Reset]" }
    else { "[Left] [Right] [Feed] [Plant] [Clean] [${run_label}] [Step] [Hint] [Reset]" }
}

view : Model -> Str
view = |m| {
    day = days_cap(m.clock / day_length + 1)
    status = "Fish ${List.len(m.fish).to_str()}  Born ${m.born.to_str()}  Lost ${m.died.to_str()}  Dirt ${m.dirt.to_str()}%  Water changes ${m.cleans.to_str()}  Pellets ${List.len(m.pellets).to_str()}  Feed ${m.feed.to_str()}"
    grade_text = if m.phase == "ended" { "grade ${grade(m)}" } else { "grade ${grade(m)} so far" }
    danger_text = danger(m)
    danger_line = if danger_text == "" { "" } else { "${danger_text}\n" }
    note_line = if m.note == "" { "" } else { "${m.note}\n" }
    keys = "Keys: A/D move  F feed  G plant  C clean  P run/pause  N step  V level before first move  H hint  X next after the tank ends"
    "FISH TANK  ${level(m)}  day ${day.to_str()} of 8  tick ${m.clock.to_str()}  ${points(m).to_str()} pts  ${grade_text}\n${outcome(m)}\n${status}\n${tank(m)}\n${danger_line}${note_line}${notice(m)}\n${buttons(m)}\n${keys}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| Record.completion({
    app_id: "fish-tank-sim", title: "Fish Tank", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "fish", value: List.len(m.fish) }, { name: "born", value: m.born }, { name: "lost", value: m.died }, { name: "dirt", value: m.dirt }, { name: "ticks", value: m.clock }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the tank beat by beat. Word commands record
# their single tape letter, hint and refused actions record nothing (the
# note is transient), and Next starts a fresh header and tape, so the
# FT1 format and legacy tapes restore exactly as before.
snapshot : Model -> Str
snapshot = |m| Tape.write("FT1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "FT1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

beats : U64 -> Str
beats = |n| Str.join_with(List.repeat(".", n), "")

repeat : Str, U64 -> Str
repeat = |text, n| Str.join_with(List.repeat(text, n), "")

planted : Model -> List(U64)
planted = |m| List.keep_if(RocList.indices(columns), |c| (List.get(m.plants, c) ?? 0) > 0)

## Seed 0 on Normal: two more plants, then three pellets every 25 beats.
route_zero : Str
route_zero = "aaaagddddddddgp${beats(20)}${repeat("fddfddfaaaa${beats(25)}", 8)}fddfddfaaaa${beats(20)}"

expect {
    out = play(init(0), route_zero)
    out.phase == "ended" and out.clock == 240 and List.len(out.fish) == 7 and out.born == 4 and out.died == 3
    and out.dirt == 4 and points(out) == 1196 and restore(snapshot(out)) == out
}
## Left alone, every fish starves.
expect {
    out = play(init(0), "p${beats(239)}")
    out.phase == "ended" and out.clock == 96 and out.died == 6 and out.dirt == 85 and points(out) == 115
}
expect {
    m = init(0)
    List.len(m.fish) == 6 and List.first(m.fish) == Ok({ x: 10, y: 6, dir: 1, hunger: 6 }) and List.last(m.fish) == Ok({ x: 11, y: 0, dir: 1, hunger: 16 })
    and planted(m) == [7, 16] and m.rng == 2064876628
}
expect List.len(start(0, 1).fish) == 4 and planted(start(0, 1)) == [8, 13] and start(0, 1).rng == 2136927794
expect List.len(start(0, 3).fish) == 8 and planted(start(0, 3)) == [6, 13] and start(0, 3).rng == 1105724094
expect List.first(init(5).fish) == Ok({ x: 5, y: 6, dir: 0, hunger: 6 }) and List.first(init(37).fish) == Ok({ x: 17, y: 3, dir: 1, hunger: 4 })
expect {
    out = play(init(0), "nnnnn")
    List.map(out.fish, |f| f.x) == [11, 2, 13, 8, 11, 13] and List.map(out.fish, |f| f.hunger) == [11, 9, 21, 13, 19, 21]
    and out.dirt == 13 and out.rng == 1444510476
}
expect {
    out = play(init(0), "fn")
    out.pellets == [{ x: 10, y: 1, age: 0 }] and List.first(out.fish) == Ok({ x: 9, y: 6, dir: 1, hunger: 7 })
}
expect play(init(0), "ffffffff").path == "ffffff"
expect planted(play(init(0), "gaaagdddddddddg")) == [7, 10, 16] and play(init(0), "gaaagdddddddddg").path == "gaaaddddddddd"
expect play(init(0), "cccc").dirt == 0 and play(init(0), "cccc").path == "ccc"
expect play(init(0), repeat("d", 15)).cursor == 19 and play(init(0), "pn").clock == 0 and play(init(0), ".").path == ""
expect play(init(0), "dv").difficulty == 2 and update(init(0), 1, "v").difficulty == 3
expect restore("FT1") == init(0) and restore("FT1994") == init(0) and restore("FT1992") == init(89) and restore("XX1102") == init(0)
expect {
    out = play(init(0), route_zero)
    update(out, 1, "f") == out and update(out, 1, "tick") == out and wants(out) == wants(init(0))
}
expect Str.contains(view(init(0)), "Fish 6  Born 0  Lost 0  Dirt 10%")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":1196")

# Food comes from a finite tin: six pellets spend six, an empty tin
# refuses, and the tin refills one pellet every ten beats.
expect {
    m = play(init(0), "ffffff")
    m.feed == 2 and List.len(m.pellets) == 6 and update({ ..m, feed: 0 }, 1, "f").path == m.path
        and play(init(0), repeat("n", 11)).feed == 9 and start(0, 1).feed == 6 and start(0, 3).feed == 10
}

# Win framing: goal and button row while playing, YOU WIN with the final
# grade at the end, and Next escalates Normal to Hard on the next seed
# with a fresh tape that snapshot/restore round-trips.
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    Str.contains(view(init(0)), "Goal: keep at least one fish alive through day 8")
        and Str.contains(view(init(0)), "[Feed]") and Str.contains(view(init(0)), "[Clean]")
        and Str.contains(view(init(0)), "[Hint]") and !Str.contains(view(init(0)), "[Next]")
        and Str.contains(view(won), "YOU WIN") and Str.contains(view(won), "grade S")
        and Str.contains(view(won), "[Next] [Reset] [Hint]") and grade(won) == "S"
        and nxt.difficulty == 3 and nxt.seed == 1 and nxt.clock == 0 and nxt.path == ""
        and nxt.phase == "in_progress" and List.len(nxt.fish) == 8 and restore(snapshot(nxt)) == nxt
}
# Lose framing: YOU LOSE with grade F, and Next retries the same level
# on the next seed. Next during play is refused with an explanation.
expect {
    lost = play(init(0), "p${beats(239)}")
    nxt = update(lost, 1, "x")
    early = update(init(0), 1, "next")
    Str.contains(view(lost), "YOU LOSE") and Str.contains(view(lost), "grade F") and grade(lost) == "F"
        and nxt.difficulty == 2 and nxt.seed == 1 and nxt.clock == 0 and List.len(nxt.fish) == 6
        and restore(snapshot(nxt)) == nxt
        and Str.contains(early.note, "unlocks when this tank ends") and early.path == "" and early.clock == 0
}
# Button-label word commands are exact aliases of the single keys and
# record the same tape letters.
expect {
    running = play(init(0), "p")
    update(init(0), 1, "feed") == update(init(0), 1, "f")
        and update(init(0), 1, "clean") == update(init(0), 1, "c")
        and update(init(0), 1, "plant") == update(init(0), 1, "g")
        and update(init(0), 1, "left") == update(init(0), 1, "a")
        and update(init(0), 1, "right") == update(init(0), 1, "d")
        and update(init(0), 1, "run") == update(init(0), 1, "p")
        and update(init(0), 1, "step") == update(init(0), 1, "n")
        and update(init(0), 1, "level") == update(init(0), 1, "v")
        and update(running, 1, "pause") == update(running, 1, "p")
        and update(init(0), 1, "F") == update(init(0), 1, "f")
}
# Hint is contextual, changes no tank state, and is transient: the
# snapshot is unchanged and restore leaves the note blank.
expect {
    hinted = update(init(0), 1, "hint")
    filthy = update({ ..init(0), dirt: 85, clock: 5, path: "n" }, 1, "hint")
    Str.contains(hinted.note, "Hint:") and hinted.path == "" and hinted.clock == 0
        and snapshot(hinted) == snapshot(init(0)) and restore(snapshot(hinted)).note == ""
        and Str.contains(filthy.note, "Clean now")
}
# Refused actions explain themselves in the note and record nothing:
# empty tin (with the refill wait), full water, no cleans, occupied
# planting spot, feeder at the edge, step while running, unknown word.
expect {
    full = play(init(0), "ffffff")
    edge = play(init(0), repeat("a", 15))
    Str.contains(update({ ..init(0), feed: 0 }, 1, "feed").note, "tin is empty")
        and Str.contains(update({ ..init(0), feed: 0 }, 1, "feed").note, "11 beats")
        and Str.contains(update(full, 1, "feed").note, "6 pellets")
        and Str.contains(update({ ..init(0), cleans: 0 }, 1, "clean").note, "no water changes left")
        and Str.contains(update(play(init(0), "aaa"), 1, "plant").note, "already grows")
        and Str.contains(update(edge, 1, "left").note, "left edge")
        and Str.contains(update(play(init(0), "p"), 1, "step").note, "Pause first")
        and Str.contains(update(init(0), 1, "bogus").note, "Unknown command")
        and update({ ..init(0), feed: 0 }, 1, "feed").path == ""
}
# DANGER lines fire before failure: filthy water, a fish about to
# starve, and a lone last fish all show together; a calm tank has none.
expect {
    dire = { ..init(0), dirt: 85, fish: [{ x: 0, y: 0, dir: 0, hunger: 90 }] }
    Str.contains(view(dire), "DANGER: water is filthy")
        and Str.contains(view(dire), "about to starve")
        and Str.contains(view(dire), "only one fish left")
        and !Str.contains(view(init(0)), "DANGER")
}
# Help command (and aliases usage, ?) lists commands/usage, leaves state
# and tape unchanged, works after the tank ends, and is transient on restore.
expect {
    helped = update(init(0), 1, "help")
    used = update(init(0), 1, "usage")
    qmark = update(init(0), 1, "?")
    ended = play(init(0), route_zero)
    ended_help = update(ended, 1, "help")
    Str.contains(helped.note, "Help:") and Str.contains(helped.note, "feed (f)")
        and Str.contains(helped.note, "reset") and helped.path == "" and helped.clock == 0
        and used.note == helped.note and qmark.note == helped.note
        and snapshot(helped) == snapshot(init(0)) and restore(snapshot(helped)).note == ""
        and ended_help.phase == "ended" and Str.contains(ended_help.note, "Help:")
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

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}
