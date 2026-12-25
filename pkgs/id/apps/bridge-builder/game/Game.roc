import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList
import lib.RocText

# Bridge Builder: brace a deck across a gap, then send the truck over.
#
# The gap is a lattice of joints three rows high. The cliffs on both sides
# and a seeded rock spire on the top row are anchors. The deck along the
# bottom row is already laid. Add beams and cables between neighbouring
# joints, across, up or diagonally, within a budget: a beam costs 3 and
# holds 24, a cable costs 2, holds 16 and can only hang a joint from a
# higher one, and a deck segment holds 14.
#
# Each beat the load settles. Every member weighs 2, shared by its ends, and
# the truck adds its weight where it stands. Each joint is held up by the
# members that lead one step closer to an anchor, and it passes its load
# down those members in equal shares, the farthest joints first. A member
# carrying more than it holds breaks, and the load settles again, up to
# three rounds a beat, so failures cascade. The truck drives a segment every
# other beat; if its segment is gone or its joint is no longer held up, it
# falls.
Model : {
    seed : U64, difficulty : U64, members : List(U64), stress : List(U64), spire : U64, cursor : U64, truck : U64,
    clock : U64, used : U64, running : Bool, phase : Str, path : Str,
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

## A joint no anchor holds up.
adrift : U64
adrift = 99

max_path : U64
max_path = 900

seed_count : U64
seed_count = 90

rows : U64
rows = 3

## Member codes.
nothing : U64
nothing = 0

beam : U64
beam = 1

cable : U64
cable = 2

broken : U64
broken = 3

deck : U64
deck = 4

## ---- the gap -------------------------------------------------------------------

span : U64 -> U64
span = |difficulty| 4 + 2 * difficulty

budget : U64 -> U64
budget = |difficulty| 15 + 15 * difficulty

truck_weight : U64 -> U64
truck_weight = |difficulty| 8 + 2 * difficulty

holds : U64 -> U64
holds = |kind| if kind == beam { 24 } else if kind == cable { 16 } else if kind == deck { 14 } else { 0 }

price : U64 -> U64
price = |kind| if kind == beam { 3 } else if kind == cable { 2 } else { 0 }

live : U64 -> Bool
live = |kind| kind == beam or kind == cable or kind == deck

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    n = span(difficulty)
    joints = (n + 1) * rows
    laid = List.map(RocList.indices(joints * 4), |i| if i / 4 < n and i % 4 == 0 { deck } else { nothing })
    spot = Rng.park_miller_sample(s + 1, n - 3)
    {
        seed: s, difficulty, members: laid, stress: List.repeat(0, joints * 4), spire: (rows - 1) * (n + 1) + spot.index + 2,
        cursor: 1, truck: 0, clock: 0, used: 0, running: Bool.False, phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the lattice ---------------------------------------------------------------

joint_count : Model -> U64
joint_count = |m| (span(m.difficulty) + 1) * rows

column : Model, U64 -> U64
column = |m, j| j % (span(m.difficulty) + 1)

row : Model, U64 -> U64
row = |m, j| j / (span(m.difficulty) + 1)

## Member i joins joint i / 4 to its neighbour: 0 right, 1 up, 2 up-right,
## 3 up-left.
far_end : Model, U64 -> U64
far_end = |m, i| {
    j = i / 4
    k = i % 4
    x = column(m, j)
    y = row(m, j)
    n = span(m.difficulty)
    if y + 1 >= rows and k != 0 { missing }
    else if k == 0 { if x < n { j + 1 } else { missing } }
    else if k == 1 { j + n + 1 }
    else if k == 2 { if x < n { j + n + 2 } else { missing } }
    else if x > 0 { j + n } else { missing }
}

anchored : Model, U64 -> Bool
anchored = |m, j| column(m, j) == 0 or column(m, j) == span(m.difficulty) or j == m.spire

kind_of : Model, U64 -> U64
kind_of = |m, i| List.get(m.members, i) ?? nothing

## Member i lets joint b hold up joint a. A cable only hangs from above.
props : Model, U64, U64, U64 -> Bool
props = |m, i, a, b| {
    kind = kind_of(m, i)
    if kind == cable { row(m, b) > row(m, a) } else { live(kind) }
}

Link : { i : U64, a : U64, b : U64 }

links : Model -> List(Link)
links = |m| {
    all = List.map(RocList.indices(List.len(m.members)), |i| { i, a: i / 4, b: far_end(m, i) })
    List.keep_if(all, |l| l.b != missing and live(kind_of(m, l.i)))
}

at : List(U64), U64 -> U64
at = |list, i| List.get(list, i) ?? adrift

## How many steps each joint is from an anchor along members that hold it.
distances : Model, List(Link) -> List(U64)
distances = |m, ls| {
    first_pass = List.map(RocList.indices(joint_count(m)), |j| if anchored(m, j) { 0 } else { adrift })
    List.fold(RocList.indices(joint_count(m)), first_pass, |dist, d|
        List.fold(ls, dist, |acc, l| {
            one = if at(acc, l.b) == d and at(acc, l.a) == adrift and props(m, l.i, l.a, l.b) { List.set(acc, l.a, d + 1) ?? acc } else { acc }
            if at(one, l.a) == d and at(one, l.b) == adrift and props(m, l.i, l.b, l.a) { List.set(one, l.b, d + 1) ?? one } else { one }
        }))
}

Support : { i : U64, holder : U64 }
Flow : { load : List(U64), stress : List(U64) }

supporters : Model, List(Link), List(U64), U64 -> List(Support)
supporters = |m, ls, dist, j|
    List.fold(ls, [], |acc, l|
        if l.a == j and at(dist, l.b) + 1 == at(dist, j) and props(m, l.i, l.a, l.b) { List.append(acc, { i: l.i, holder: l.b }) }
        else if l.b == j and at(dist, l.a) + 1 == at(dist, j) and props(m, l.i, l.b, l.a) { List.append(acc, { i: l.i, holder: l.a }) }
        else { acc })

add_to : List(U64), U64, U64 -> List(U64)
add_to = |list, i, amount| List.set(list, i, (List.get(list, i) ?? 0) + amount) ?? list

## A joint passes its load down its supporters in equal shares; the first
## ones take the remainder.
pass_down : Model, List(Link), List(U64), Flow, U64 -> Flow
pass_down = |m, ls, dist, flow, j| {
    holders = supporters(m, ls, dist, j)
    k = List.len(holders)
    if k == 0 { flow } else {
        total = List.get(flow.load, j) ?? 0
        List.fold(List.map_with_index(holders, |h, n| { h, n }), flow, |acc, e| {
            amount = total / k + (if e.n < total % k { 1 } else { 0 })
            { load: add_to(acc.load, e.h.holder, amount), stress: add_to(acc.stress, e.h.i, amount) }
        })
    }
}

Solved : { dist : List(U64), stress : List(U64) }

solve : Model -> Solved
solve = |m| {
    ls = links(m)
    dist = distances(m, ls)
    weights = List.fold(ls, List.repeat(0, joint_count(m)), |acc, l| add_to(add_to(acc, l.a, 1), l.b, 1))
    loaded = add_to(weights, m.truck, truck_weight(m.difficulty))
    far = List.fold(dist, 0, |best, d| if d != adrift and d > best { d } else { best })
    flowed = List.fold(RocList.indices(far), { load: loaded, stress: List.repeat(0, List.len(m.members)) }, |flow, step| {
        d = far - step
        List.fold(RocList.indices(joint_count(m)), flow, |acc, j| if at(dist, j) == d { pass_down(m, ls, dist, acc, j) } else { acc })
    })
    { dist, stress: flowed.stress }
}

## Overloaded members break and the load settles again, three rounds at most.
Settled : { model : Model, dist : List(U64) }

settle : Model, U64 -> Settled
settle = |m, round| {
    solved = solve(m)
    snapped = List.map_with_index(m.members, |kind, i| if live(kind) and (List.get(solved.stress, i) ?? 0) > holds(kind) { broken } else { kind })
    next_model = { ..m, stress: solved.stress, members: snapped }
    if snapped == m.members or round >= 3 { { model: next_model, dist: solved.dist } } else { settle(next_model, round + 1) }
}

tick : Model -> Model
tick = |m| {
    settled = settle(m, 1)
    s = settled.model
    stepped =
        if at(settled.dist, s.truck) == adrift { { ..s, phase: "lost" } }
        else if s.clock % 2 == 1 {
            if kind_of(s, s.truck * 4) == deck {
                moved = s.truck + 1
                { ..s, truck: moved, phase: (if moved == span(s.difficulty) { "won" } else { s.phase }) }
            } else { { ..s, phase: "lost" } }
        } else { s }
    { ..stepped, clock: m.clock + 1 }
}

## ---- play ----------------------------------------------------------------------

cost : Model -> U64
cost = |m| List.fold(m.members, 0, |sum, kind| sum + price(kind))

steer : Model, Str -> Model
steer = |m, key| {
    n = span(m.difficulty)
    x = column(m, m.cursor)
    y = row(m, m.cursor)
    moved =
        if key == "w" and y + 1 < rows { m.cursor + n + 1 }
        else if key == "s" and y > 0 { m.cursor - n - 1 }
        else if key == "a" and x > 0 { m.cursor - 1 }
        else if key == "d" and x < n { m.cursor + 1 }
        else { missing }
    if moved == missing { m } else { { ..m, cursor: moved, path: "${m.path}${key}" } }
}

## H, U, R and L cycle the member from the cursor right, up, up-right or
## up-left: none, beam, cable, none.
toggle : Model, U64, Str -> Model
toggle = |m, k, key| {
    i = m.cursor * 4 + k
    o = far_end(m, i)
    kind = kind_of(m, i)
    if o == missing or kind == deck or kind == broken or (anchored(m, m.cursor) and anchored(m, o)) { m }
    else {
        turned = if kind == nothing { beam } else if kind == beam { cable } else { nothing }
        tried = { ..m, members: List.set(m.members, i, turned) ?? m.members }
        if cost(tried) > budget(m.difficulty) { m } else { { ..tried, path: "${m.path}${key}" } }
    }
}

## Buttons, words, arrows and capitals canonicalise to the tape byte.
canon : Str -> Str
canon = |key|
    if key == "W" or key == "up" { "w" }
    else if key == "S" or key == "down" { "s" }
    else if key == "A" or key == "left" { "a" }
    else if key == "D" or key == "right" { "d" }
    else if key == "H" or key == "member-right" { "h" }
    else if key == "U" or key == "member-up" { "u" }
    else if key == "R" or key == "member-up-right" { "r" }
    else if key == "L" or key == "member-up-left" { "l" }
    else if key == "X" or key == "send" or key == "truck" { "x" }
    else if key == "V" or key == "level" { "v" }
    else if key == "[help]" { "help" }
    else { key }

help_text : Str
help_text = "Help (?/help): WASD/arrows move cursor | H/U/R/L cycle right/up/up-right/up-left member (beam cost 3 holds 24, cable cost 2 holds 16) | X/send launch truck | V/level cycle difficulty before building | undo | next (after end) | reset"

## Undo one build input by replaying the tape without its last byte.
undo : Model -> Model
undo = |m|
    if m.running or m.phase != "in_progress" or m.path == "" { m }
    else {
        bytes = Str.to_utf8(m.path)
        kept = RocText.text_of(List.take_first(bytes, List.len(bytes) - 1))
        play(start(m.seed, m.difficulty), kept)
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canon(raw)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "help" or key == "?" { m }
    else if key == "next" and m.phase != "in_progress" { start(m.seed + 1, m.difficulty) }
    else if key == "undo" { undo(m) }
    else if m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path { m }
    else if RocCap.is_beat(key) { if m.running { tick({ ..m, path: "${m.path}." }) } else { m } }
    else if m.running { m }
    else if key == "x" { tick({ ..m, running: Bool.True, used: cost(m), path: "${m.path}x" }) }
    else if key == "v" { if m.path == "" { start(m.seed, 1 + m.difficulty % 3) } else { m } }
    else if key == "h" { toggle(m, 0, key) }
    else if key == "u" { toggle(m, 1, key) }
    else if key == "r" { toggle(m, 2, key) }
    else if key == "l" { toggle(m, 3, key) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { m }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 250)

## A crossing scores 1000 plus 10 for every unit of budget left; otherwise
## 50 for every segment the truck drove.
points : Model -> U64
points = |m| if m.phase == "won" { 1000 + 10 * (budget(m.difficulty) - m.used) } else { 50 * m.truck }

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## A member over three quarters of what it holds shows !.
strained : Model, U64 -> Bool
strained = |m, i| live(kind_of(m, i)) and 4 * (List.get(m.stress, i) ?? 0) > 3 * holds(kind_of(m, i))

## Anchors #, joints o (or . with nothing on them), the cursor @ and the
## truck T. Beams ===, cables ---, broken x.
joint_line : Model, U64 -> Str
joint_line = |m, y| {
    n = span(m.difficulty)
    parts = List.map(RocList.indices(n + 1), |x| {
        j = y * (n + 1) + x
        used = List.any(RocList.indices(4), |k| live(kind_of(m, j * 4 + k))) or (x > 0 and live(kind_of(m, (j - 1) * 4)))
        mark =
            if y == 0 and x == m.truck and m.running { "T" }
            else if j == m.cursor and !m.running { "@" }
            else if anchored(m, j) { "#" }
            else if used { "o" }
            else { "." }
        i = j * 4
        kind = kind_of(m, i)
        bar =
            if x == n { "" }
            else if strained(m, i) { if kind == cable { "-!-" } else { "=!=" } }
            else if kind == beam or kind == deck { "===" }
            else if kind == cable { "---" }
            else if kind == broken { " x " }
            else { "   " }
        "${mark}${bar}"
    })
    Str.join_with(parts, "")
}

upright : Model, U64 -> Str
upright = |m, i| {
    kind = kind_of(m, i)
    if strained(m, i) { "!" } else if kind == beam { "|" } else if kind == cable { ":" } else if kind == broken { "x" } else { " " }
}

## Diagonals between x and x + 1: / up-right from x, \ up-left from x + 1.
slant : Model, U64 -> Str
slant = |m, j| {
    rising = kind_of(m, j * 4 + 2)
    falling = kind_of(m, (j + 1) * 4 + 3)
    if strained(m, j * 4 + 2) or strained(m, (j + 1) * 4 + 3) { " ! " }
    else if live(rising) and live(falling) { " X " }
    else if live(rising) { " / " }
    else if live(falling) { " \\ " }
    else if rising == broken or falling == broken { " x " }
    else { "   " }
}

brace_line : Model, U64 -> Str
brace_line = |m, y| {
    n = span(m.difficulty)
    Str.join_with(List.map(RocList.indices(n + 1), |x| {
        j = y * (n + 1) + x
        if x == n { upright(m, j * 4 + 1) } else { "${upright(m, j * 4 + 1)}${slant(m, j)}" }
    }), "")
}

lattice : Model -> Str
lattice = |m| "${joint_line(m, 2)}\n${brace_line(m, 1)}\n${joint_line(m, 1)}\n${brace_line(m, 0)}\n${joint_line(m, 0)}"

notice : Model -> Str
notice = |m|
    if m.phase == "won" { "The truck made it across!" }
    else if m.phase == "lost" { "The bridge gave way. Reset to try again." }
    else if m.running { "The truck is crossing." }
    else { "Brace the deck, then X sends the truck." }

view : Model -> Str
view = |m| {
    spent = if m.running { m.used } else { cost(m) }
    gone = List.count_if(m.members, |kind| kind == broken)
    status = "Budget ${spent.to_str()} of ${budget(m.difficulty).to_str()}  Truck ${truck_weight(m.difficulty).to_str()} at ${m.truck.to_str()} of ${span(m.difficulty).to_str()}  Broken ${gone.to_str()}"
    hint =
        if m.phase != "in_progress" { "[next] new gap  [reset] retry  [help]" }
        else if m.running { "Watch the truck  [help]" }
        else if m.path == "" { "[<][^][v][>] move  [member-right][member-up][member-up-right][member-up-left]  [send] truck  [undo]  [help]  WASD/HURL/X  V level" }
        else { "[<][^][v][>] move  [member-right][member-up][member-up-right][member-up-left]  [send] truck  [undo]  [help]  WASD/HURL/X" }
    forecast_breaks = List.count_if(RocList.indices(List.len(m.members)), |i|
        live(kind_of(m, i)) and List.any(RocList.indices(span(m.difficulty)), |j|
            (List.get(solve({ ..m, truck: j }).stress, i) ?? 0) > holds(kind_of(m, i))))
    warn = if !m.running and m.phase == "in_progress" and forecast_breaks > 0 { "  WARNING ${forecast_breaks.to_str()} members break under the truck!" } else { "" }
    "BRIDGE BUILDER  ${level(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts${warn}\n${status}\n${lattice(m)}\n${notice(m)}\n${hint}\n${help_text}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "bridge-builder", title: "Bridge Builder", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "progress", value: m.truck }, { name: "spent", value: m.used }, { name: "ticks", value: m.clock }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the bridge and replays the crossing.
snapshot : Model -> Str
snapshot = |m| Tape.write("BB1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "BB1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

beats : U64 -> Str
beats = |n| Str.join_with(List.repeat(".", n), "")

repeat : Str, U64 -> Str
repeat = |text, n| Str.join_with(List.repeat(text, n), "")

## Seed 0 on Normal: cables hang the deck from a short top chord and from
## the spire.
build_zero : Str
build_zero = "llwrrdsllwhdsllwllddsrrdrrwhdsrrwh"

route_zero : Str
route_zero = "${build_zero}x${beats(15)}"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.truck == 8 and out.clock == 16 and out.used == 25 and points(out) == 1200
    and List.count_if(out.members, |kind| kind == broken) == 0 and restore(snapshot(out)) == out
}
## The bare deck snaps under the truck.
expect {
    out = play(init(0), "x..")
    out.phase == "lost" and out.truck == 1 and out.clock == 3 and points(out) == 50
    and List.keep_if(RocList.indices(List.len(out.members)), |i| kind_of(out, i) == broken) == [0, 8, 12, 16, 20, 24, 28]
}
expect {
    out = play(init(0), "x")
    out.truck == 0 and out.clock == 1 and List.take_first(out.stress, 12) == [7, 0, 0, 0, 5, 0, 0, 0, 3, 0, 0, 0]
}
expect {
    out = play(init(0), "${build_zero}x")
    List.take_first(out.stress, 32) == [3, 0, 0, 0, 3, 0, 0, 3, 2, 0, 0, 2, 1, 0, 0, 2, 1, 0, 0, 0, 2, 0, 2, 0, 3, 0, 2, 0, 3, 0, 3, 0]
}
expect init(0).spire == 20 and start(0, 1).spire == 16 and start(0, 3).spire == 29 and init(5).spire == 20 and init(37).spire == 22
expect kind_of(play(init(0), "l"), 7) == beam and cost(play(init(0), "l")) == 3 and kind_of(play(init(0), "ll"), 7) == cable
expect kind_of(play(init(0), "lll"), 7) == nothing and play(init(0), "lll").path == "lll"
## The deck stays, and nothing joins two anchors.
expect play(init(0), "h").path == "" and play(init(0), "awu").path == "aw"
expect cost(play(init(0), repeat("u", 16))) == 3
expect {
    out = play(init(0), "wah${repeat("dh", 7)}wh${repeat("ah", 6)}ah")
    cost(out) == 45 and Str.count_utf8_bytes(out.path) == 32
}
expect play(init(0), "xsh").path == "x" and play(init(0), ".").path == ""
expect play(init(0), "dv").difficulty == 2 and update(init(0), 1, "v").difficulty == 3
expect restore("BB1") == init(0) and restore("BB1994") == init(0) and restore("BB1992") == init(89) and restore("XX1102") == init(0)
expect {
    out = play(init(0), route_zero)
    update(out, 1, "x") == out and update(out, 1, "tick") == out and wants(out) == wants(init(0))
}
expect Str.contains(view(init(0)), "Budget 0 of 45  Truck 12 at 0 of 8  Broken 0")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":1200")
expect update(init(0), 1, "member-up-left") == update(init(0), 1, "l") and update(play(init(0), "ll"), 1, "undo") == play(init(0), "l")
expect {
    done = play(init(0), route_zero)
    nxt = update(done, 1, "next")
    nxt.phase == "in_progress" and nxt.seed == 1 and update(init(0), 1, "next") == init(0) and update(play(start(0, 3), "l"), 1, "reset").difficulty == 3
}
expect Str.contains(view(init(0)), "break under the truck") and Str.contains(view(init(0)), "[send]")

# Oracle: help, ?, and [help] are non-mutating across building, running, and
# finished states (never touching path/undo/snapshot) and show rules in view.
expect {
    m0 = init(0)
    building = play(m0, "ll")
    running = play(m0, "${build_zero}x")
    done = play(m0, route_zero)
    v = view(m0)
    update(m0, 1, "help") == m0
    and update(m0, 1, "?") == m0
    and update(m0, 1, "[help]") == m0
    and update(building, 1, "help") == building
    and update(running, 1, "?") == running
    and update(done, 1, "help") == done
    and snapshot(update(building, 1, "help")) == snapshot(building)
    and update(building, 1, "help").path == "ll"
    and Str.contains(v, "[help]")
    and Str.contains(v, "Help (?/help):")
    and Str.contains(v, "beam cost 3 holds 24")
    and Str.contains(v, "cable cost 2 holds 16")
}
