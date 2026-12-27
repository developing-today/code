# Wildfire Spread: hold a seeded forest fire back with firebreaks.
#
# Every square of the map has a fuel (rock, grass, brush or forest), a
# moisture level and an ignition threshold, all drawn from the seed. Each
# tick, every unburnt square takes heat from each burning neighbour: 30 from
# grass, 40 from brush and 50 from forest, plus 20 for each point of wind
# strength when the fire is running with the wind, or minus 15 when it is
# running into it. A square catches once its heat passes 20 plus its
# threshold plus 15 for each point of moisture, and then burns for 2, 3 or 4
# ticks by fuel. Heat never fades, so a square beside a long fire catches
# sooner or later. The fires start burning for 4 ticks.
#
# Your only tool is the firebreak: a cleared square that never burns. You
# have a budget of them, and crews won't clear a square within two squares
# of the flames. Breaks can be taken back only before the first tick. Save
# the target share of the burnable land by the time the fire is out.
#
# Buttons and typed words drive the same commands (case and brackets are
# ignored, unknown words are rejected whole with a notice). Hint parks the
# cursor on the nearest legal ring square, costs 50 points and is capped
# at three per forest, so it cannot play the game for free. Every rejected
# input records a one-character tape token, so a restored snapshot shows
# the same notice the player saw.
#
# Easy is 12 by 8 with one fire, 8 breaks and a 40% target, Normal 16 by 10
# with two fires, 12 breaks and 30%, and Hard 20 by 12 with three fires, 16
# breaks and 25%.
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList

Land : { fuel : U64, damp : U64, threshold : U64 }
Model : {
    seed : U64, difficulty : U64, land : List(Land), wind : U64, strength : U64, fires : List(U64),
    state : List(U64), heat : List(U64), cursor : U64, breaks : U64, clock : U64, phase : Str, path : Str, note : Str,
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

missing : U64
missing = 9999

max_path : U64
max_path = 600

seed_count : U64
seed_count = 90

## Square states: 0 unburnt, 1 to 4 ticks of burning left, 8 a firebreak,
## 9 ash.
firebreak : U64
firebreak = 8

ash : U64
ash = 9

## ---- the map -------------------------------------------------------------------

width : U64 -> U64
width = |difficulty| if difficulty == 1 { 12 } else if difficulty == 2 { 16 } else { 20 }

height : U64 -> U64
height = |difficulty| if difficulty == 1 { 8 } else if difficulty == 2 { 10 } else { 12 }

fire_count : U64 -> U64
fire_count = |difficulty| difficulty

budget : U64 -> U64
budget = |difficulty| if difficulty == 1 { 8 } else if difficulty == 2 { 12 } else { 16 }

target_share : U64 -> U64
target_share = |difficulty| if difficulty == 1 { 40 } else if difficulty == 2 { 30 } else { 25 }

emit : U64 -> U64
emit = |fuel| if fuel == 1 { 30 } else if fuel == 2 { 40 } else if fuel == 3 { 50 } else { 0 }

burn_time : U64 -> U64
burn_time = |fuel| if fuel == 1 { 2 } else if fuel == 2 { 3 } else { 4 }

Growing : { rng : U64, land : List(Land) }

grow : U64, Growing -> Growing
grow = |count, g|
    if List.len(g.land) >= count {
        g
    } else {
        f = Rng.park_miller_sample(g.rng, 10)
        d = Rng.park_miller_sample(f.rng, 3)
        t = Rng.park_miller_sample(d.rng, 60)
        fuel = if f.index == 0 { 0 } else if f.index < 4 { 1 } else if f.index < 7 { 2 } else { 3 }
        grow(count, { rng: t.rng, land: List.append(g.land, { fuel, damp: d.index, threshold: t.index }) })
    }

fuel_at : List(Land), U64 -> U64
fuel_at = |land, c| (List.get(land, c) ?? { fuel: 0, damp: 0, threshold: 0 }).fuel

Lighting : { rng : U64, fires : List(U64) }

light : U64, List(Land), Lighting -> Lighting
light = |difficulty, land, l|
    if List.len(l.fires) >= fire_count(difficulty) {
        l
    } else {
        w = width(difficulty)
        pick = Rng.park_miller_sample(l.rng, w * height(difficulty))
        c = pick.index
        x = c % w
        y = c / w
        ok = fuel_at(land, c) > 0 and x >= 2 and x + 2 < w and y >= 2 and y + 2 < height(difficulty) and !List.any(l.fires, |f| f == c)
        light(difficulty, land, { rng: pick.rng, fires: if ok { List.append(l.fires, c) } else { l.fires } })
    }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    count = width(difficulty) * height(difficulty)
    grown = grow(count, { rng: s + 1, land: [] })
    wd = Rng.park_miller_sample(grown.rng, 4)
    ws = Rng.park_miller_sample(wd.rng, 2)
    lit = light(difficulty, grown.land, { rng: ws.rng, fires: [] })
    blank = List.repeat(0, count)
    {
        seed: s, difficulty, land: grown.land, wind: wd.index, strength: ws.index + 1, fires: lit.fires,
        state: List.map_with_index(blank, |_z, c| if List.any(lit.fires, |f| f == c) { 4 } else { 0 }),
        heat: blank, cursor: (height(difficulty) / 2) * width(difficulty) + width(difficulty) / 2,
        breaks: budget(difficulty), clock: 0, phase: "in_progress", path: "", note: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the fire ------------------------------------------------------------------

burning : U64 -> Bool
burning = |s| s >= 1 and s <= 4

state_at : Model, U64 -> U64
state_at = |m, c| List.get(m.state, c) ?? 0

## The neighbour that spreads onto `c` in direction 0 north, 1 east, 2 south
## or 3 west.
source : Model, U64, U64 -> U64
source = |m, c, dir| {
    w = width(m.difficulty)
    x = c % w
    y = c / w
    if dir == 0 { if y + 1 < height(m.difficulty) { c + w } else { missing } }
    else if dir == 1 { if x > 0 { c - 1 } else { missing } }
    else if dir == 2 { if y > 0 { c - w } else { missing } }
    else if x + 1 < w { c + 1 } else { missing }
}

incoming : Model, U64 -> U64
incoming = |m, c|
    List.fold(RocList.indices(4), 0, |sum, dir| {
        q = source(m, c, dir)
        if q == missing or !burning(state_at(m, q)) {
            sum
        } else {
            base = emit(fuel_at(m.land, q))
            if dir == m.wind { sum + base + 20 * m.strength }
            else if dir == (m.wind + 2) % 4 { sum + base - 15 }
            else { sum + base }
        }
    })

tick : Model -> Model
tick = |m| {
    heat = List.map_with_index(m.heat, |hv, c| if state_at(m, c) == 0 and fuel_at(m.land, c) > 0 { hv + incoming(m, c) } else { hv })
    state = List.map_with_index(m.state, |s, c| {
        spot = List.get(m.land, c) ?? { fuel: 0, damp: 0, threshold: 0 }
        if burning(s) { if s == 1 { ash } else { s - 1 } }
        else if s == 0 and spot.fuel > 0 and (List.get(heat, c) ?? 0) > 20 + spot.threshold + 15 * spot.damp { burn_time(spot.fuel) }
        else { s }
    })
    { ..m, heat, state, clock: m.clock + 1 }
}

ablaze : Model -> Bool
ablaze = |m| List.any(m.state, burning)

burn_out : Model -> Model
burn_out = |m| if ablaze(m) { burn_out(tick(m)) } else { m }

burnable : Model -> U64
burnable = |m| List.count_if(m.land, |spot| spot.fuel > 0)

saved : Model -> U64
saved = |m| List.count_if(RocList.indices(List.len(m.state)), |c| state_at(m, c) == 0 and fuel_at(m.land, c) > 0)

burnt : Model -> U64
burnt = |m| List.count_if(m.state, |s| s == ash)

target : Model -> U64
target = |m| (burnable(m) * target_share(m.difficulty) + 99) / 100

settle : Model -> Model
settle = |m|
    if ablaze(m) { m }
    else if saved(m) >= target(m) { { ..m, phase: "won" } }
    else { { ..m, phase: "lost" } }

## ---- play ----------------------------------------------------------------------

## Crews keep two squares clear of the flames.
too_close : Model, U64 -> Bool
too_close = |m, c| {
    w = width(m.difficulty)
    x = c % w
    y = c / w
    List.any(RocList.indices(List.len(m.state)), |q| {
        qx = q % w
        qy = q / w
        burning(state_at(m, q)) and qx + 2 >= x and x + 2 >= qx and qy + 2 >= y and y + 2 >= qy
    })
}

## Rejected inputs still record a tape token, so restore replays the same
## notice. The token characters are not commands: typing one just shows
## its notice, and none of them can move, clear, step or reset anything.
token_note : Str -> Str
token_note = |token|
    if token == "!" { "Unknown command: try Break, Step, Burn, Hint, Level, Next or Reset." }
    else if token == "@" { "Edge of the forest: can't move that way." }
    else if token == "#" { "Too close to the flames: crews won't clear within two squares." }
    else if token == "$" { "Can't clear there: only unburnt grass, brush or forest." }
    else if token == "%" { "Out of firebreaks: Step or Burn to let it play out." }
    else if token == "&" { "Not now: Level is before tick 1, Next after the fire is out." }
    else if token == "*" { "No hints left: three per forest, 50 pts each." }
    else if token == "~" { "Already on the hint square: Break to cut it." }
    else if token == "+" { "Firebreaks lock once the fire ticks: can't take that back." }
    else { "Cut downwind first; breaks lock after tick 1, hints cost 50 pts." }

feedback : Model, Str -> Model
feedback = |m, token|
    if Str.count_utf8_bytes(m.path) >= max_path {
        { ..m, note: "Tape full: Reset to retry this forest." }
    } else {
        { ..m, note: token_note(token), path: "${m.path}${token}" }
    }

clear : Model -> Model
clear = |m| {
    c = m.cursor
    s = state_at(m, c)
    if s == firebreak and m.clock == 0 {
        left = m.breaks + 1
        { ..m, state: List.set(m.state, c, 0) ?? m.state, breaks: left, path: "${m.path}x", note: "Firebreak taken back: ${left.to_str()} left (only before tick 1)." }
    } else if s == firebreak { feedback(m, "+") }
    else if m.breaks == 0 { feedback(m, "%") }
    else if too_close(m, c) { feedback(m, "#") }
    else if s != 0 or fuel_at(m.land, c) == 0 { feedback(m, "$") }
    else {
        left = m.breaks - 1
        { ..m, state: List.set(m.state, c, firebreak) ?? m.state, breaks: left, path: "${m.path}x", note: "Firebreak cleared: ${left.to_str()} left. Step, Burn, or keep cutting." }
    }
}

steer : Model, Str -> Model
steer = |m, key| {
    w = width(m.difficulty)
    x = m.cursor % w
    y = m.cursor / w
    moved =
        if key == "w" and y > 0 { m.cursor - w }
        else if key == "s" and y + 1 < height(m.difficulty) { m.cursor + w }
        else if key == "a" and x > 0 { m.cursor - 1 }
        else if key == "d" and x + 1 < w { m.cursor + 1 }
        else { missing }
    if moved == missing { feedback(m, "@") } else { { ..m, cursor: moved, path: "${m.path}${key}", note: "" } }
}

## Typed words and button labels are canonicalised whole: case, spaces,
## brackets, hyphens and underscores are ignored, so "[Break]", "BREAK"
## and "break" are one command, while "nextplease" is unknown whole and
## never decomposes into letters. "v" stays the level key, so the down
## button is labelled [Down], never [v].
canonical : Str -> Str
canonical = |raw| {
    bytes = List.fold(Str.to_utf8(raw), [], |acc, b| {
        if b == 32 or b == 9 or b == 91 or b == 93 or b == 45 or b == 95 { acc }
        else if b >= 65 and b <= 90 { List.append(acc, b + 32) }
        else { List.append(acc, b) }
    })
    Str.from_utf8(bytes) ?? ""
}

is_token : Str -> Bool
is_token = |key|
    key == "!" or key == "@" or key == "#" or key == "$" or key == "%"
    or key == "&" or key == "*" or key == "~" or key == "+" or key == "?"

command_of : Str -> Str
command_of = |key|
    if key == "w" or key == "up" or key == "north" or key == "^" { "w" }
    else if key == "a" or key == "left" or key == "west" or key == "<" { "a" }
    else if key == "s" or key == "down" or key == "south" { "s" }
    else if key == "d" or key == "right" or key == "east" or key == ">" { "d" }
    else if key == "x" or key == "break" or key == "clear" or key == "firebreak" or key == "cut" { "x" }
    else if key == "n" or key == "step" or key == "tick" or key == "wait" { "n" }
    else if key == "g" or key == "burn" or key == "go" or key == "burnout" { "g" }
    else if key == "h" or key == "hint" { "h" }
    else if key == "v" or key == "level" or key == "difficulty" { "v" }
    else if key == "restart" { "reset" }
    else if key == "help" { "?" }
    else { key }

hints_used : Model -> U64
hints_used = |m| List.count_if(Str.to_utf8(m.path), |b| b == 104)

## Hint parks the cursor on the legal break square nearest the flames
## (highest fuel first): the ring a crew would cut first. Tape token h,
## so a replay parks on the same square.
hint_cell : Model -> U64
hint_cell = |m| {
    w = width(m.difficulty)
    dist = |c| List.fold(RocList.indices(List.len(m.state)), 999, |best, q| {
        qx = q % w
        qy = q / w
        cx = c % w
        cy = c / w
        dx = if qx > cx { qx - cx } else { cx - qx }
        dy = if qy > cy { qy - cy } else { cy - qy }
        d = if dx > dy { dx } else { dy }
        if burning(state_at(m, q)) and d < best { d } else { best }
    })
    List.fold(RocList.indices(List.len(m.state)), missing, |best, c| {
        legal = state_at(m, c) == 0 and fuel_at(m.land, c) > 0 and !too_close(m, c)
        if !legal { best }
        else if best == missing { c }
        else if dist(c) < dist(best) { c }
        else if dist(c) == dist(best) and fuel_at(m.land, c) > fuel_at(m.land, best) { c }
        else { best }
    })
}

grade : Model -> Str
grade = |m|
    if m.phase != "won" { "F" }
    else if saved(m) >= target(m) * 2 { "S" }
    else if saved(m) * 2 >= target(m) * 3 { "A" }
    else if saved(m) * 4 >= target(m) * 5 { "B" }
    else { "C" }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = command_of(canonical(raw))
    cell = hint_cell(m)
    if key == "" { m }
    else if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "next" {
        if m.phase != "in_progress" { start(m.seed + 1, m.difficulty) } else { feedback(m, "&") }
    } else if is_token(key) { feedback(m, key) }
    else if key == "v" {
        ## Level is setup: any time before the first tick, even after
        ## moving, asking for help or mistyping. It keeps the seed.
        if m.clock == 0 and m.phase == "in_progress" { start(m.seed, 1 + m.difficulty % 3) } else { feedback(m, "&") }
    } else if m.phase != "in_progress" { feedback(m, "&") }
    else if Str.count_utf8_bytes(m.path) >= max_path { feedback(m, "&") }
    else if key == "n" {
        stepped = settle(tick({ ..m, path: "${m.path}n", note: "" }))
        if stepped.phase == "in_progress" {
            { ..stepped, note: "Tick ${stepped.clock.to_str()}: fire spreads. Saved ${saved(stepped).to_str()}, target ${target(stepped).to_str()}." }
        } else { stepped }
    } else if key == "g" { settle(burn_out({ ..m, path: "${m.path}g", note: "" })) }
    else if key == "h" {
        if m.breaks == 0 { feedback(m, "%") }
        else if hints_used(m) >= 3 { feedback(m, "*") }
        else if cell == missing { feedback(m, "&") }
        else if cell == m.cursor { feedback(m, "~") }
        else { { ..m, cursor: cell, path: "${m.path}h", note: "Hint (-50 pts): cursor on nearest legal ring square. Break to cut it." } }
    } else if key == "x" { clear(m) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { feedback(m, "!") }
}

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## Live score while it burns: 10 a saved square, less 5 a burnt one. The
## fire out with the target met adds 1000 and 25 an unspent break, so a
## lean defence beats a maximal one. Each hint costs 50, in every phase,
## so hinting the whole wall up is never free.
points : Model -> U64
points = |m| {
    base =
        if m.phase == "won" { 1000 + 10 * saved(m) + 25 * m.breaks }
        else if m.phase == "lost" { 10 * saved(m) }
        else if 10 * saved(m) > 5 * burnt(m) { 10 * saved(m) - 5 * burnt(m) }
        else { 0 }
    cost = 50 * hints_used(m)
    if base > cost { base - cost } else { 0 }
}

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## Rock o, grass , brush " forest T, fire *, ash . and firebreak =. The
## cursor is a > before its square.
glyph : Model, U64 -> Str
glyph = |m, c| {
    s = state_at(m, c)
    fuel = fuel_at(m.land, c)
    mark = if c == m.cursor { ">" } else { " " }
    shown =
        if s == firebreak { "=" }
        else if burning(s) { "*" }
        else if s == ash { "." }
        else if fuel == 0 { "o" }
        else if fuel == 1 { "," }
        else if fuel == 2 { "\"" }
        else { "T" }
    "${mark}${shown}"
}

board : Model -> Str
board = |m| {
    w = width(m.difficulty)
    Str.join_with(List.map(RocList.indices(height(m.difficulty)), |y| Str.join_with(List.map(RocList.indices(w), |x| glyph(m, y * w + x)), "")), "\n")
}

wind_text : Model -> Str
wind_text = |m| {
    heading = if m.wind == 0 { "north" } else if m.wind == 1 { "east" } else if m.wind == 2 { "south" } else { "west" }
    force = if m.strength == 1 { "light" } else { "strong" }
    "Wind ${force}, blowing ${heading}"
}

## The message line is worked out from the state (the recorded note wins),
## so a replay shows the same. GOAL and DANGER ride their own line in the
## view, so feedback can never mask them.
notice : Model -> Str
notice = |m|
    if m.note != "" { m.note }
    else if m.phase == "won" { "The fire is out and you saved ${saved(m).to_str()} squares! Grade ${grade(m)}. Next for a new forest." }
    else if m.phase == "lost" { "The fire is out, but only ${saved(m).to_str()} squares were saved (grade F). Next for a new forest, Reset to retry." }
    else if too_close(m, m.cursor) { "Too close to the flames: crews won't clear here." }
    else if m.breaks == 0 { "Out of breaks. N steps a tick, G lets it burn out." }
    else if m.clock == 0 { "Place firebreaks, then N steps a tick or G lets it burn." }
    else { "Breaks can't go within two squares of the flames." }

goal_line : Model -> Str
goal_line = |m| {
    goal = "GOAL: save at least ${target(m).to_str()} of ${burnable(m).to_str()} burnable squares."
    if m.phase == "in_progress" and saved(m) < target(m) + 10 {
        "${goal} DANGER: only ${saved(m).to_str()} saved squares stand."
    } else { goal }
}

view : Model -> Str
view = |m| {
    status = "Breaks left ${m.breaks.to_str()}  Saved ${saved(m).to_str()} of ${burnable(m).to_str()}  Target ${target(m).to_str()}  Burnt ${burnt(m).to_str()}"
    help_line = if m.phase != "in_progress" { "Next for a new forest  Reset to retry" } else { "WASD/arrows move  X break  N step  G burn  H hint (-50)  V level" }
    buttons = "Buttons: [Up] [Left] [Down] [Right] [Break] [Step] [Burn] [Hint] [Level] [Next] [Reset]"
    "WILDFIRE  ${level(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${wind_text(m)}\n${board(m)}\n${status}\n${goal_line(m)}\n${notice(m)}\n${buttons}\n${help_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "wildfire-spread", title: "Wildfire Spread", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "saved", value: saved(m) }, { name: "burnt", value: burnt(m) }, { name: "ticks", value: m.clock }],
})

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input plus a token per rejected one, so restore rebuilds the map, the
# breaks, the fire and the notice. Legacy tapes replay unchanged.
snapshot : Model -> Str
snapshot = |m| Tape.write("WF1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "WF1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: the wind blows south, so a wall down column 6 keeps the
## western third.
route_zero : Str
route_zero = "aawwwwwxsxsxsxsxsxsxsxsxsxg"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and saved(out) == 59 and out.clock == 19 and points(out) == 1640 and out.breaks == 2 and restore(snapshot(out)) == out
}
expect init(0).wind == 2 and init(0).strength == 1 and init(0).fires == [41, 109] and burnable(init(0)) == 144 and target(init(0)) == 44
expect play(init(0), "g").phase == "lost" and saved(play(init(0), "g")) == 0 and play(init(0), "g").clock == 28
expect {
    easy = start(7, 1)
    easy.wind == 0 and easy.fires == [30] and burnable(easy) == 82 and target(easy) == 33 and easy.cursor == 54
    and play(easy, "g").phase == "lost" and saved(play(easy, "g")) == 5 and play(easy, "g").clock == 20
}
expect {
    hard = start(3, 3)
    hard.wind == 3 and hard.strength == 2 and hard.fires == [189, 65, 73] and target(hard) == 55
    and saved(play(hard, "g")) == 2 and burnt(play(hard, "g")) == 217 and play(hard, "g").clock == 28
}
expect play(init(0), "dwx").breaks == 12 and play(init(0), "dwx").path == "dw#" and Str.contains(play(init(0), "dwx").note, "Too close")
expect {
    toggled = play(init(0), "xxx")
    toggled.breaks == 11 and toggled.path == "xxx" and state_at(toggled, 88) == firebreak
}
expect Str.count_utf8_bytes(play(init(0), "nnnx").path) == 4 and play(init(0), "nnnx").breaks == 12 and play(init(0), "nnnx").note != "" and List.count_if(play(init(0), "nnnx").state, burning) == 9
expect play(init(0), "xnx").path == "xn+" and state_at(play(init(0), "xnx"), 88) == firebreak and Str.contains(play(init(0), "xnx").note, "lock")
expect {
    five = play(init(0), "nnnnn")
    burnt(five) == 8 and saved(five) == 122 and Str.contains(view(five), "\n \" T T \" , , T o>* * * , o . , T\n")
}
expect Str.contains(view(init(0)), "WILDFIRE  Normal  tick 0  1420 pts\nWind light, blowing south\n o \" o o \" T , \" \" T , , \" \" \" ,\n")
expect Str.contains(view(init(0)), "\nBreaks left 12  Saved 142 of 144  Target 44  Burnt 0\nGOAL: save at least 44 of 144 burnable squares.\nPlace firebreaks, then N steps a tick or G lets it burn.\nButtons: [Up] [Left] [Down] [Right] [Break] [Step] [Burn] [Hint] [Level] [Next] [Reset]\nWASD/arrows move  X break  N step  G burn  H hint (-50)  V level")
expect Str.contains(view(play(init(0), route_zero)), "The fire is out and you saved 59 squares!") and Str.contains(records(play(init(0), route_zero)), "\"p1\":1640")
expect play(init(0), "v").difficulty == 3 and play(init(0), "dv").difficulty == 3 and play(init(0), "vvv") == init(0)
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x").phase == "won" and Str.contains(update(play(init(0), route_zero), 1, "x").note, "Not now") and init(95) == init(5)
expect play(init(0), "wwwwwwwwww").cursor == 8 and play(init(0), "wwwwwwwwww").path == "wwwww@@@@@" and play(init(0), "ddddddddddd").cursor == 95 and play(init(0), "ddddddddddd").path == "ddddddd@@@@"
expect restore(snapshot(play(start(4, 1), "axnn"))) == play(start(4, 1), "axnn") and restore("${snapshot(play(init(0), "ax"))}q") == init(0)
expect restore("WF1104") == init(0) and restore("WF1002") == init(0) and restore("WF1") == init(0) and restore("bad") == init(0)
# Buttons/arrows, difficulty-keeping reset, next forest, live score.
expect update(init(0), 1, "Down").cursor == 104 and update(init(0), 1, "Down").difficulty == 2 and update(init(0), 1, "Down").path == "s"
expect update(init(0), 1, "up").path == "w" and update(init(0), 1, "left").path == "a"
expect update(play(init(0), "v"), 1, "reset").difficulty == 3
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    nxt.seed == 1 and nxt.phase == "in_progress" and update(init(0), 1, "next").path == "&" and update(init(0), 1, "next").seed == 0
}
expect points(play(init(0), "nnnnn")) > 0 and points(init(0)) == 1420

# Lane UB: word/button aliases, hint ring, next after a loss, grade.
expect update(init(0), 1, "break") == update(init(0), 1, "x")
    and update(init(0), 1, "step") == update(init(0), 1, "n")
    and update(init(0), 1, "burn") == update(init(0), 1, "g")
    and update(init(0), 1, "level").difficulty == 3
expect {
    hinted = update(init(0), 1, "hint")
    hinted.path == "h" and !too_close(hinted, hinted.cursor)
        and state_at(hinted, hinted.cursor) == 0 and fuel_at(hinted.land, hinted.cursor) > 0
        and restore(snapshot(hinted)) == hinted
        and update(hinted, 1, "break").breaks == 11
}
expect {
    lost = play(init(0), "g")
    lost.phase == "lost" and update(lost, 1, "next").seed == 1
        and update(lost, 1, "next").phase == "in_progress"
        and Str.contains(view(lost), "Next for a new forest")
        and grade(play(init(0), route_zero)) == "B"
}

# Lane WY: exact button labels, canonicalisation, feedback, hint cost/cap.
expect update(init(0), 1, "[Break]") == update(init(0), 1, "x")
    and update(init(0), 1, "BREAK") == update(init(0), 1, "x")
    and update(init(0), 1, "Step") == update(init(0), 1, "n")
    and Str.contains(update(init(0), 1, "Step").note, "Tick 1")
    and update(init(0), 1, "Burn").phase == "lost"
    and update(play(init(0), "d"), 1, "[RESET]") == init(0)
    and update(init(0), 1, "S") == update(init(0), 1, "Down")
    and update(init(0), 1, "^").path == "w" and update(init(0), 1, ">").path == "d"
expect {
    unknown = update(init(0), 1, "Banana")
    unknown.path == "!" and unknown.breaks == 12 and unknown.clock == 0 and unknown.cursor == 88
        and Str.contains(unknown.note, "Unknown command")
        and update(init(0), 1, "nextplease") == unknown
        and update(init(0), 1, "Breaks") == unknown
        and restore(snapshot(unknown)) == unknown
        and update(unknown, 1, "Level").difficulty == 3
}
expect {
    helped = update(init(0), 1, "help")
    helped.path == "?" and Str.contains(helped.note, "downwind")
        and restore(snapshot(helped)) == helped
        and update(init(0), 1, "Next").path == "&"
        and update(play(init(0), "g"), 1, "Next").seed == 1
}
expect {
    once = play(init(0), "h")
    twice = play(init(0), "hh")
    points(once) == 1370 and twice.path == "h~" and twice.cursor == once.cursor
        and points(twice) == 1370 and hints_used(twice) == 1
}
expect {
    capped = play(init(0), "hxhxhxh")
    capped.path == "hxhxhx*" and capped.breaks == 9 and hints_used(capped) == 3
        and points(capped) == 1240 and Str.contains(capped.note, "No hints left")
        and restore(snapshot(capped)) == capped
}
expect play(init(0), "aaaaaaaawwwwwx").path == "aaaaaaaawwwww$"
    and Str.contains(play(init(0), "aaaaaaaawwwwwx").note, "Can't clear there")
expect Str.contains(view(play(init(0), "g")), "GOAL: save at least 44 of 144 burnable squares.")
    and Str.contains(view(play(init(0), "g")), "Buttons: [Up] [Left] [Down] [Right]")
    and Str.contains(view(play(init(0), "g")), "Next for a new forest  Reset to retry")
