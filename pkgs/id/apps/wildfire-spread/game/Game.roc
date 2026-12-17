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
# Easy is 12 by 8 with one fire, 8 breaks and a 40% target, Normal 16 by 10
# with two fires, 12 breaks and 30%, and Hard 20 by 12 with three fires, 16
# breaks and 25%.
Land : { fuel : U64, damp : U64, threshold : U64 }
Model : {
    seed : U64, difficulty : U64, land : List(Land), wind : U64, strength : U64, fires : List(U64),
    state : List(U64), heat : List(U64), cursor : U64, breaks : U64, clock : U64, phase : Str, path : Str,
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

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# Park-Miller states 1..2147483646. Reject the short last block so every
# value is equally likely.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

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
        f = sample(g.rng, 10)
        d = sample(f.rng, 3)
        t = sample(d.rng, 60)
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
        pick = sample(l.rng, w * height(difficulty))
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
    wd = sample(grown.rng, 4)
    ws = sample(wd.rng, 2)
    lit = light(difficulty, grown.land, { rng: ws.rng, fires: [] })
    blank = List.repeat(0, count)
    {
        seed: s, difficulty, land: grown.land, wind: wd.index, strength: ws.index + 1, fires: lit.fires,
        state: List.map_with_index(blank, |_z, c| if List.any(lit.fires, |f| f == c) { 4 } else { 0 }),
        heat: blank, cursor: (height(difficulty) / 2) * width(difficulty) + width(difficulty) / 2,
        breaks: budget(difficulty), clock: 0, phase: "in_progress", path: "",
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
    List.fold(indices(4), 0, |sum, dir| {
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
saved = |m| List.count_if(indices(List.len(m.state)), |c| state_at(m, c) == 0 and fuel_at(m.land, c) > 0)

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
    List.any(indices(List.len(m.state)), |q| {
        qx = q % w
        qy = q / w
        burning(state_at(m, q)) and qx + 2 >= x and x + 2 >= qx and qy + 2 >= y and y + 2 >= qy
    })
}

clear : Model -> Model
clear = |m| {
    c = m.cursor
    s = state_at(m, c)
    if s == firebreak and m.clock == 0 {
        { ..m, state: List.set(m.state, c, 0) ?? m.state, breaks: m.breaks + 1, path: "${m.path}x" }
    } else if s == 0 and fuel_at(m.land, c) > 0 and m.breaks > 0 and !too_close(m, c) {
        { ..m, state: List.set(m.state, c, firebreak) ?? m.state, breaks: m.breaks - 1, path: "${m.path}x" }
    } else { m }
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
    if moved == missing { m } else { { ..m, cursor: moved, path: "${m.path}${key}" } }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path { m }
    else if key == "n" { settle(tick({ ..m, path: "${m.path}n" })) }
    else if key == "g" { settle(burn_out({ ..m, path: "${m.path}g" })) }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "x" { clear(m) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

## The fire out with the target met scores 1000, and every saved square 10.
points : Model -> U64
points = |m|
    if m.phase == "won" { 1000 + 10 * saved(m) }
    else if m.phase == "lost" { 10 * saved(m) }
    else { 0 }

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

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
    Str.join_with(List.map(indices(height(m.difficulty)), |y| Str.join_with(List.map(indices(w), |x| glyph(m, y * w + x)), "")), "\n")
}

wind_text : Model -> Str
wind_text = |m| {
    heading = if m.wind == 0 { "north" } else if m.wind == 1 { "east" } else if m.wind == 2 { "south" } else { "west" }
    force = if m.strength == 1 { "light" } else { "strong" }
    "Wind ${force}, blowing ${heading}"
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "The fire is out and you saved ${saved(m).to_str()} squares!" }
    else if m.phase == "lost" { "The fire is out, but only ${saved(m).to_str()} squares were saved. Reset to retry." }
    else if m.clock == 0 { "Place firebreaks, then N steps a tick or G lets it burn." }
    else { "Breaks can't go within two squares of the flames." }

view : Model -> Str
view = |m| {
    status = "Breaks left ${m.breaks.to_str()}  Saved ${saved(m).to_str()} of ${burnable(m).to_str()}  Target ${target(m).to_str()}  Burnt ${burnt(m).to_str()}"
    hint = if m.phase != "in_progress" { "Reset to retry" } else if m.path == "" { "WASD move  X break  N step  G burn  V level" } else { "WASD move  X break  N step  G burn" }
    "WILDFIRE  ${level(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${wind_text(m)}\n${board(m)}\n${status}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"wildfire-spread\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Wildfire Spread ${m.phase} on ${level(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"saved\":${saved(m).to_str()},\"burnt\":${burnt(m).to_str()},\"ticks\":${m.clock.to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| update(state, 1, as_text([b])))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the map, the breaks and the fire.
snapshot : Model -> Str
snapshot = |m| "WF1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("WF1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play(start(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: the wind blows south, so a wall down column 6 keeps the
## western third.
route_zero : Str
route_zero = "aawwwwwxsxsxsxsxsxsxsxsxsxg"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and saved(out) == 59 and out.clock == 19 and points(out) == 1590 and out.breaks == 2 and restore(snapshot(out)) == out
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
expect play(init(0), "dwx").breaks == 12 and play(init(0), "dwx").path == "dw"
expect {
    toggled = play(init(0), "xxx")
    toggled.breaks == 11 and toggled.path == "xxx" and state_at(toggled, 88) == firebreak
}
expect play(init(0), "nnnx").path == "nnn" and play(init(0), "nnnx").breaks == 12 and List.count_if(play(init(0), "nnnx").state, burning) == 9
expect play(init(0), "xnx").path == "xn" and state_at(play(init(0), "xnx"), 88) == firebreak
expect {
    five = play(init(0), "nnnnn")
    burnt(five) == 8 and saved(five) == 122 and Str.contains(view(five), "\n \" T T \" , , T o>* * * , o . , T\n")
}
expect Str.contains(view(init(0)), "WILDFIRE  Normal  tick 0  0 pts\nWind light, blowing south\n o \" o o \" T , \" \" T , , \" \" \" ,\n")
expect Str.contains(view(init(0)), "\nBreaks left 12  Saved 142 of 144  Target 44  Burnt 0\nPlace firebreaks, then N steps a tick or G lets it burn.\nWASD move  X break  N step  G burn  V level")
expect Str.contains(view(play(init(0), route_zero)), "The fire is out and you saved 59 squares!") and Str.contains(records(play(init(0), route_zero)), "\"p1\":1590")
expect play(init(0), "v").difficulty == 3 and play(init(0), "dv").difficulty == 2 and play(init(0), "vvv") == init(0)
expect update(play(init(0), route_zero), 1, "reset") == init(0) and update(play(init(0), route_zero), 1, "x") == play(init(0), route_zero) and init(95) == init(5)
expect play(init(0), "wwwwwwwwww").cursor == 8 and play(init(0), "wwwwwwwwww").path == "wwwww" and play(init(0), "ddddddddddd").cursor == 95
expect restore(snapshot(play(start(4, 1), "axnn"))) == play(start(4, 1), "axnn") and restore("${snapshot(play(init(0), "ax"))}q") == init(0)
expect restore("WF1104") == init(0) and restore("WF1002") == init(0) and restore("WF1") == init(0) and restore("bad") == init(0)
