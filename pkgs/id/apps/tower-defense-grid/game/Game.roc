import lib.RocCap
import lib.RocText
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList

# Tower Defense: hold a grid against six waves of walkers.
#
# The field is 11 columns by 7 rows. Walkers enter at the left gate on the
# middle row and head for the right gate along the shortest open route. Four
# seeded rocks block squares, and so does every tower you build, so each
# build recomputes the route; a build that would cut the gates apart (or
# trap a walker) is refused. Walkers step every two beats (three on Easy).
#
# A tower costs 10 gold. Level 1 hits for 1 every other beat at range 1,
# level 2 (10 gold more) hits for 1 every beat, and level 3 (20 gold more)
# hits for 2 every beat at range 2. Each tower aims at the walker in reach
# that is closest to the exit. A kill pays 3 gold and clearing a wave pays
# 5 plus the wave number. A walker that reaches the right gate costs a life.
Tower : { cell : U64, level : U64 }

Foe : { cell : U64, hp : U64 }

Model : {
    seed : U64, difficulty : U64, rocks : List(U64), towers : List(Tower),
    cursor : U64, gold : U64, lives : U64, wave : U64, launched : U64,
    spawned : U64, foes : List(Foe), beat : U64, kills : U64, running : Bool,
    dist : List(U64), phase : Str, notice : Str, path : Str,
    paused : Bool, show_help : Bool,
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

columns : U64
columns = 11

rows : U64
rows = 7

cells : U64
cells = 77

entry_cell : U64
entry_cell = 33

exit_cell : U64
exit_cell = 43

start_cursor : U64
start_cursor = 16

wave_count : U64
wave_count = 6

start_gold : U64
start_gold = 30

tower_cost : U64
tower_cost = 10

far : U64
far = 999

missing : U64
missing = 999

## Accepted inputs, beats included, before the run times out.
max_path : U64
max_path = 900

seed_count : U64
seed_count = 90

## ---- routing -------------------------------------------------------------------

## Up, right, down, left: the order walkers try their next square in.
neighbors : U64 -> List(U64)
neighbors = |p| {
    x = p % columns
    y = p / columns
    up = if y > 0 { [p - columns] } else { [] }
    right = if x < columns - 1 { [p + 1] } else { [] }
    down = if y < rows - 1 { [p + columns] } else { [] }
    left = if x > 0 { [p - 1] } else { [] }
    List.concat(List.concat(up, right), List.concat(down, left))
}

spread : List(U64), List(U64), U64, List(U64) -> List(U64)
spread = |dist, frontier, step, blocked|
    if List.is_empty(frontier) {
        dist
    } else {
        grown = List.fold(frontier, { dist, fresh: [] }, |acc, p|
            List.fold(neighbors(p), acc, |inner, q|
                if (List.get(inner.dist, q) ?? 0) == far and !List.any(blocked, |b| b == q) {
                    { dist: List.set(inner.dist, q, step) ?? inner.dist, fresh: List.append(inner.fresh, q) }
                } else {
                    inner
                }))
        spread(grown.dist, grown.fresh, step + 1, blocked)
    }

## Steps from every square to the exit gate, avoiding blocked squares.
field : List(U64) -> List(U64)
field = |blocked| spread(List.set(List.repeat(far, cells), exit_cell, 0) ?? [], [exit_cell], 1, blocked)

distance : List(U64), U64 -> U64
distance = |dist, p| List.get(dist, p) ?? far

step_toward : List(U64), U64 -> U64
step_toward = |dist, p|
    List.fold(neighbors(p), p, |chosen, q| if chosen == p and distance(dist, q) < distance(dist, p) { q } else { chosen })

## The squares walkers take from the entry gate to the exit gate.
route_from : List(U64), U64, List(U64) -> List(U64)
route_from = |dist, p, acc| {
    q = step_toward(dist, p)
    if p == exit_cell or q == p or List.len(acc) > cells { acc } else { route_from(dist, q, List.append(acc, q)) }
}

route : Model -> List(U64)
route = |m| route_from(m.dist, entry_cell, [entry_cell])

blockers : Model -> List(U64)
blockers = |m| List.concat(m.rocks, List.map(m.towers, |t| t.cell))

## ---- seeded start --------------------------------------------------------------

place_rocks : U64, List(U64) -> List(U64)
place_rocks = |rng, rocks|
    if List.len(rocks) >= 4 {
        rocks
    } else {
        pick = Rng.park_miller_sample(rng, cells)
        c = pick.index
        cut = distance(field(List.append(rocks, c)), entry_cell) == far
        if c == entry_cell or c == exit_cell or List.any(rocks, |r| r == c) or cut {
            place_rocks(pick.rng, rocks)
        } else {
            place_rocks(pick.rng, List.append(rocks, c))
        }
    }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    rocks = place_rocks(s + 1, [])
    lives = if difficulty == 3 { 5 } else { 10 }
    {
        seed: s, difficulty, rocks, towers: [], cursor: start_cursor, gold: start_gold, lives,
        wave: 0, launched: 0, spawned: 0, foes: [], beat: 0, kills: 0, running: Bool.False,
        dist: field(rocks), phase: "in_progress",
        notice: "Build towers ([Build]/X) beside the route (:), then [Wave]/F sends wave 1. [Level]/V changes difficulty before play.", path: "",
        paused: Bool.False, show_help: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- rules ---------------------------------------------------------------------

level_name : Model -> Str
level_name = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

wave_size : U64 -> U64
wave_size = |wave| 3 + wave

health : U64, U64 -> U64
health = |difficulty, wave| if difficulty == 1 { 1 + wave } else { 2 + 2 * wave }

pace : U64 -> U64
pace = |difficulty| if difficulty == 1 { 3 } else { 2 }

## Gold to raise a tower from `level` to the next one.
upgrade_cost : U64 -> U64
upgrade_cost = |level| if level < 2 { 10 } else { 20 }

reach : U64 -> U64
reach = |level| if level == 3 { 2 } else { 1 }

damage : U64 -> U64
damage = |level| if level == 3 { 2 } else { 1 }

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

near : U64, U64, U64 -> Bool
near = |a, b, r| gap(a % columns, b % columns) <= r and gap(a / columns, b / columns) <= r

tower_slot : Model, U64 -> U64
tower_slot = |m, c| List.fold(RocList.indices(List.len(m.towers)), missing, |found, i| {
    t = List.get(m.towers, i) ?? { cell: far, level: 0 }
    if found == missing and t.cell == c { i } else { found }
})

points : Model -> U64
points = |m| {
    bonus = if m.phase == "won" { 20 * m.lives + m.gold } else { 0 }
    10 * m.kills + bonus
}

## End-of-run grade from the score: a clean hold grades S, a rout grades D.
grade : Model -> Str
grade = |m|
    if points(m) >= 600 { "S" }
    else if points(m) >= 500 { "A" }
    else if points(m) >= 400 { "B" }
    else if points(m) >= 300 { "C" }
    else { "D" }

## ---- building ------------------------------------------------------------------

## Every X goes on the tape, refused or not, so a replay shows the same notice.
build : Model -> Model
build = |m| {
    c = m.cursor
    slot = tower_slot(m, c)
    if c == entry_cell or c == exit_cell or List.any(m.rocks, |r| r == c) {
        { ..m, notice: "Gates and rocks can't hold a tower." }
    } else if slot != missing {
        t = List.get(m.towers, slot) ?? { cell: c, level: 3 }
        price = upgrade_cost(t.level)
        if t.level >= 3 {
            { ..m, notice: "That tower is already level 3." }
        } else if m.gold < price {
            { ..m, notice: "Level ${(t.level + 1).to_str()} needs ${price.to_str()} gold." }
        } else {
            towers = List.set(m.towers, slot, { cell: c, level: t.level + 1 }) ?? m.towers
            { ..m, towers, gold: m.gold - price, notice: "Tower raised to level ${(t.level + 1).to_str()}." }
        }
    } else if m.gold < tower_cost {
        { ..m, notice: "A tower costs 10 gold." }
    } else if List.any(m.foes, |f| f.cell == c) {
        { ..m, notice: "A walker is on that square." }
    } else {
        dist = field(List.append(blockers(m), c))
        trapped = List.any(m.foes, |f| distance(dist, f.cell) == far)
        if distance(dist, entry_cell) == far or trapped {
            { ..m, notice: "That would block the route." }
        } else {
            towers = List.append(m.towers, { cell: c, level: 1 })
            { ..m, towers, dist, gold: m.gold - tower_cost, notice: "Tower built." }
        }
    }
}

## ---- beats ---------------------------------------------------------------------

Volley : { foes : List(Foe), gold : U64, kills : U64 }

shoot : Volley, Tower, U64, List(U64) -> Volley
shoot = |acc, t, beat, dist|
    if t.level == 1 and beat % 2 == 1 {
        acc
    } else {
        aim = List.fold(RocList.indices(List.len(acc.foes)), missing, |best, i| {
            f = List.get(acc.foes, i) ?? { cell: 0, hp: 0 }
            closer = best == missing or distance(dist, f.cell) < distance(dist, (List.get(acc.foes, best) ?? f).cell)
            if near(t.cell, f.cell, reach(t.level)) and closer { i } else { best }
        })
        if aim == missing {
            acc
        } else {
            hit = List.get(acc.foes, aim) ?? { cell: 0, hp: 0 }
            if hit.hp <= damage(t.level) {
                rest = List.fold(RocList.indices(List.len(acc.foes)), [], |kept, i| if i == aim { kept } else { List.append(kept, List.get(acc.foes, i) ?? hit) })
                { foes: rest, gold: acc.gold + 3, kills: acc.kills + 1 }
            } else {
                foes = List.set(acc.foes, aim, { ..hit, hp: hit.hp - damage(t.level) }) ?? acc.foes
                { ..acc, foes }
            }
        }
    }

tick : Model -> Model
tick = |m| {
    beat = m.beat + 1
    still = { foes: m.foes, leaks: 0 }
    walked = if beat % pace(m.difficulty) == 0 {
            List.fold(m.foes, { foes: [], leaks: 0 }, |acc, f| {
                q = step_toward(m.dist, f.cell)
                if q == exit_cell { { ..acc, leaks: acc.leaks + 1 } } else { { ..acc, foes: List.append(acc.foes, { ..f, cell: q }) } }
            })
        } else {
            still
        }
    arrives = m.spawned < wave_size(m.wave) and beat == m.launched + 1 + 2 * m.spawned
    entered = if arrives { List.append(walked.foes, { cell: entry_cell, hp: health(m.difficulty, m.wave) }) } else { walked.foes }
    spawned = if arrives { m.spawned + 1 } else { m.spawned }
    lives = if walked.leaks >= m.lives { 0 } else { m.lives - walked.leaks }
    volley = List.fold(m.towers, { foes: entered, gold: m.gold, kills: m.kills }, |acc, t| shoot(acc, t, beat, m.dist))
    moved = { ..m, beat, foes: volley.foes, gold: volley.gold, kills: volley.kills, spawned, lives, path: "${m.path}." }
    if lives == 0 {
        ended = { ..moved, phase: "lost" }
        { ..ended, notice: "The walkers broke through on wave ${m.wave.to_str()}. Grade ${grade(ended)} (${points(ended).to_str()} pts). [Next] new field, [Reset] retry." }
    } else if spawned == wave_size(m.wave) and List.is_empty(volley.foes) {
        pay = 5 + m.wave
        cleared = { ..moved, gold: moved.gold + pay, running: Bool.False }
        if m.wave == wave_count {
            ended = { ..cleared, phase: "won" }
            { ..ended, notice: "WIN! All six waves held. Grade ${grade(ended)} (${points(ended).to_str()} pts). [Next] new field, [Reset] retry." }
        } else {
            { ..cleared, notice: "Wave ${m.wave.to_str()} cleared, ${pay.to_str()} gold bonus. [Wave]/F sends wave ${(m.wave + 1).to_str()} (${wave_size(m.wave + 1).to_str()} walkers, ${health(m.difficulty, m.wave + 1).to_str()} HP each)." }
        }
    } else if walked.leaks > 0 {
        { ..moved, notice: "A walker got through. ${lives.to_str()} lives left." }
    } else if volley.kills > m.kills {
        { ..moved, notice: "Walker down, +3 gold. ${List.len(volley.foes).to_str()} on the field." }
    } else {
        moved
    }
}

## Sell the tower under the cursor for half its invested gold (5/10/20),
## reopening its square. A mistaken build is no longer permanent.
sell : Model -> Model
sell = |m| {
    slot = tower_slot(m, m.cursor)
    if slot == missing {
        { ..m, notice: "No tower here to sell." }
    } else {
        t = List.get(m.towers, slot) ?? { cell: m.cursor, level: 1 }
        refund = if t.level == 1 { 5 } else if t.level == 2 { 10 } else { 20 }
        towers = List.keep_if(m.towers, |other| other.cell != m.cursor)
        sold = { ..m, towers, gold: m.gold + refund, notice: "Tower sold for ${refund.to_str()} gold." }
        { ..sold, dist: field(blockers(sold)) }
    }
}

launch : Model -> Model
launch = |m|
    if m.running {
        { ..m, notice: "Wave ${m.wave.to_str()} is already running.", path: "${m.path}f" }
    } else {
        wave = m.wave + 1
        { ..m, wave, launched: m.beat, spawned: 0, running: Bool.True, notice: "Wave ${wave.to_str()} of 6: ${wave_size(wave).to_str()} walkers.", path: "${m.path}f" }
    }

steer : Model, Str -> Model
steer = |m, key| {
    x = m.cursor % columns
    y = m.cursor / columns
    room = if key == "w" { y > 0 } else if key == "s" { y < rows - 1 } else if key == "a" { x > 0 } else { x < columns - 1 }
    if !room {
        { ..m, notice: "Edge of the field - the cursor stays put.", path: "${m.path}${key}" }
    } else {
        cursor = if key == "w" { m.cursor - columns } else if key == "s" { m.cursor + columns } else if key == "a" { m.cursor - 1 } else { m.cursor + 1 }
        moved = { ..m, cursor, path: "${m.path}${key}" }
        { ..moved, notice: "Cursor on ${under_cursor(moved)}." }
    }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m|
    if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path {
        ended = { ..m, phase: "lost" }
        { ..ended, notice: "Out of moves. Grade ${grade(ended)} (${points(ended).to_str()} pts). [Next] new field, [Reset] retry." }
    } else {
        m
    }

## A command matches any of its spellings. Input is lowercased first, so
## every Buttons label works exactly as typed, bracketed or not, in any
## case, and the text box / terminal drive the same commands as the deck.
is_cmd : Str, List(Str) -> Bool
is_cmd = |key, names| List.any(names, |name| name == key)

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = RocText.lowercase(Str.trim(raw))
    if is_cmd(key, ["reset", "restart", "retry", "[reset]", "[restart]", "[retry]"]) { start(m.seed, m.difficulty) }
    else if is_cmd(key, ["help", "?", "h", "[help]", "[?]"]) { { ..m, show_help: !m.show_help } }
    else if is_cmd(key, ["hint", "[hint]"]) { { ..m, notice: hint_text(m) } }
    else if is_cmd(key, ["next", "new", "again", "[next]", "[new]"]) {
        if m.phase != "in_progress" { start(m.seed + 1, m.difficulty) }
        else { { ..m, notice: "[Next] unlocks when the run ends. [Reset] restarts this field now." } }
    }
    else if RocCap.is_beat(key) { if m.running and m.phase == "in_progress" and !m.paused { capped(tick(m)) } else { m } }
    else if m.phase != "in_progress" { { ..m, notice: "Run over - [Next] deals a new field at this level, [Reset] retries this one, [Help] lists controls." } }
    else if is_cmd(key, ["p", "[p]"]) { { ..m, paused: !m.paused } }
    else if is_cmd(key, ["pause", "[pause]"]) { { ..m, paused: Bool.True } }
    else if is_cmd(key, ["resume", "[resume]"]) {
        if m.paused { { ..m, paused: Bool.False } } else { { ..m, notice: "Not paused - [Pause]/P pauses." } }
    }
    else if m.paused { { ..m, notice: "Paused - [Resume] to play, [Reset] to restart, [Help] for controls." } }
    else if is_cmd(key, ["v", "level", "difficulty", "[v]", "[level]"]) {
        if m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
        else { { ..m, notice: "Level is locked once play starts - [Reset], then [Level] before moving." } }
    }
    else if is_cmd(key, ["w", "up", "north", "^", "[w]", "[up]"]) { capped(steer({ ..m, show_help: Bool.False }, "w")) }
    else if is_cmd(key, ["a", "left", "west", "<", "[a]", "[left]"]) { capped(steer({ ..m, show_help: Bool.False }, "a")) }
    else if is_cmd(key, ["s", "down", "south", "[s]", "[down]"]) { capped(steer({ ..m, show_help: Bool.False }, "s")) }
    else if is_cmd(key, ["d", "right", "east", ">", "[d]", "[right]"]) { capped(steer({ ..m, show_help: Bool.False }, "d")) }
    else if is_cmd(key, ["x", "build", "upgrade", "[x]", "[build]", "[upgrade]"]) { capped(build({ ..m, show_help: Bool.False, path: "${m.path}x" })) }
    else if is_cmd(key, ["z", "sell", "[z]", "[sell]"]) { capped(sell({ ..m, show_help: Bool.False, path: "${m.path}z" })) }
    else if is_cmd(key, ["f", "wave", "send", "launch", "[f]", "[wave]", "[send]"]) { capped(launch({ ..m, show_help: Bool.False })) }
    else { { ..m, notice: "Unknown command '${key}'. Use the Buttons below, or [Help]." } }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress" and !m.paused, 500)

## ---- view ----------------------------------------------------------------------

## + is the cursor, ^ a rock, 1 to 3 a tower, e a walker, > a gate and : the route.
square : Model, List(U64), U64 -> Str
square = |m, path_cells, p| {
    slot = tower_slot(m, p)
    if p == m.cursor { "+" }
    else if List.any(m.rocks, |r| r == p) { "^" }
    else if slot != missing { (List.get(m.towers, slot) ?? { cell: p, level: 0 }).level.to_str() }
    else if List.any(m.foes, |f| f.cell == p) { "e" }
    else if p == entry_cell or p == exit_cell { ">" }
    else if List.any(path_cells, |c| c == p) { ":" }
    else { "." }
}

board : Model -> Str
board = |m| {
    path_cells = route(m)
    Str.join_with(List.map(RocList.indices(rows), |y| Str.join_with(List.map(RocList.indices(columns), |x| square(m, path_cells, y * columns + x)), "")), "\n")
}

under_cursor : Model -> Str
under_cursor = |m| {
    c = m.cursor
    slot = tower_slot(m, c)
    if c == entry_cell or c == exit_cell { "a gate" }
    else if List.any(m.rocks, |r| r == c) { "a rock" }
    else if slot != missing {
        t = List.get(m.towers, slot) ?? { cell: c, level: 3 }
        if t.level >= 3 { "a level 3 tower, Z sells it for 20 gold" } else { "a level ${t.level.to_str()} tower, X raises it for ${upgrade_cost(t.level).to_str()} gold, Z sells it" }
    }
    else { "open ground, X builds for 10 gold" }
}

## Steps the closest walker still has to the exit gate.
nearest_foe : Model -> U64
nearest_foe = |m| List.fold(m.foes, far, |best, f| {
    d = distance(m.dist, f.cell)
    if d < best { d } else { best }
})

danger_text : Model -> Str
danger_text = |m|
    if m.phase == "won" { "DANGER: none - the field held." }
    else if m.phase == "lost" { "DANGER: the gate fell on wave ${m.wave.to_str()}." }
    else if nearest_foe(m) <= 3 { "DANGER: a walker is ${nearest_foe(m).to_str()} step(s) from the exit and you have ${m.lives.to_str()} lives - build or upgrade beside its route now." }
    else if m.lives <= 3 { "DANGER: only ${m.lives.to_str()} lives left - the next leaks end the run." }
    else if m.running { "DANGER: wave ${m.wave.to_str()} of 6, ${List.len(m.foes).to_str()} walkers on the field, ${(wave_size(m.wave) - m.spawned).to_str()} still to come (${health(m.difficulty, m.wave).to_str()} HP each)." }
    else { "DANGER: wave ${(m.wave + 1).to_str()} of 6 brings ${wave_size(m.wave + 1).to_str()} walkers at ${health(m.difficulty, m.wave + 1).to_str()} HP each - each wave adds a walker and tougher HP." }

hint_text : Model -> Str
hint_text = |m|
    if m.phase != "in_progress" { "[Next] deals a new field at this level; [Reset] retries this seed." }
    else if m.paused { "[Resume] to keep playing; [Reset] restarts this field." }
    else if List.is_empty(m.towers) and m.gold < tower_cost { "No towers and under 10 gold - [Wave]/F anyway: leaks cost lives, but the wave-clear bonus can fund a rebuild." }
    else if List.is_empty(m.towers) { "Build beside the route (:) near the entry gate so towers fire longest - [Build]/X costs 10 gold and you can afford ${(m.gold / tower_cost).to_str()}." }
    else if m.running and nearest_foe(m) <= 3 and m.gold >= tower_cost { "A walker is close to the exit: build or upgrade beside its route, or sell a distant tower ([Sell]/Z) to fund it." }
    else if m.running { "Towers fire on their own and aim at the walker closest to the exit - you can still build, upgrade and sell mid-wave." }
    else if m.gold >= 20 { "Between waves: a level 3 tower hits for 2 at range 2 (20 gold from level 2), then [Wave]/F when ready." }
    else { "Kills pay 3 gold and clearing a wave pays 5 + wave. [Wave]/F when your towers are placed." }

## State-aware deck row: every label works exactly as typed.
buttons : Model -> Str
buttons = |m|
    if m.phase != "in_progress" { "Buttons: [Next] [Reset] [Hint] [Help]" }
    else if m.paused { "Buttons: [Resume] [Reset] [Hint] [Help]" }
    else if m.path == "" { "Buttons: [Up] [Down] [Left] [Right] [Build] [Sell] [Wave] [Level] [Pause] [Hint] [Reset] [Help]" }
    else { "Buttons: [Up] [Down] [Left] [Right] [Build] [Sell] [Wave] [Pause] [Hint] [Reset] [Help]" }

view : Model -> Str
view = |m| {
    paused_note = if m.paused { "  PAUSED" } else { "" }
    grade_note = if m.phase != "in_progress" { "  Grade ${grade(m)}" } else { "" }
    head = "TOWER DEFENSE  ${level_name(m)}  ${points(m).to_str()} pts${grade_note}${paused_note}\nWave ${m.wave.to_str()} of 6  Gold ${m.gold.to_str()}  Lives ${m.lives.to_str()}  Walkers ${List.len(m.foes).to_str()}"
    goal = "GOAL: Hold all 6 waves - a walker through the right gate costs a life and 0 lives loses. Each wave adds a walker and tougher HP; grade S at 600+ pts."
    status = if m.paused { "PAUSED - ${m.notice}" } else { m.notice }
    help_line = if m.show_help { "\nHelp: [Up]/[Down]/[Left]/[Right] or WASD/arrows move cursor, [Build]/X build or upgrade, [Sell]/Z sell for half, [Wave]/F send wave, [Level]/V level before play, [Pause]/P pause, [Hint] advice, [Reset] restart, [Next] new field after the run. Commands are case-insensitive, brackets optional." } else { "" }
    "${head}\n${goal}\n${board(m)}\nCursor on ${under_cursor(m)}.\n${status}${help_line}\n${danger_text(m)}\nHINT: ${hint_text(m)}\n${buttons(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "tower-defense-grid", title: "Tower Defense", phase: m.phase, level: level_name(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "wave", value: m.wave }, { name: "lives", value: m.lives }, { name: "kills", value: m.kills }, { name: "gold", value: m.gold }, { name: "towers", value: List.len(m.towers) }, { name: "beats", value: m.beat }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the rocks, towers, walkers and score.
# TD2 preserves paused state without altering path. Wall bumps and repeat
# wave sends are taped too, so their rejection notices replay; unknown or
# paused/game-over notices are transient and never enter the tape.
snapshot : Model -> Str
snapshot = |m| Tape.write(if m.paused { "TD2" } else { "TD1" }, m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text|
    if Str.starts_with(text, "TD2") {
        match Tape.replay(text, "TD2", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, |m| Tape.write("TD2", m.seed, m.difficulty, m.path)) {
            Ok(m) => if m.phase == "in_progress" { { ..m, paused: Bool.True } } else { init(0) }
            Err(_) => init(0)
        }
    } else {
        Tape.replay(text, "TD1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)
    }

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: three towers raised to level 3 hold all six waves.
route_zero : Str
route_zero = "aaaassxddwxaawxf..............xf................................xf..................ddsxxf...................aasxxf....................f........................"

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and points(out) == 635 and out.lives == 9 and out.kills == 38 and out.gold == 75 and out.beat == 127 and restore(snapshot(out)) == out
}
expect init(0).rocks == [68, 62, 11, 59] and init(5).rocks == [28, 69, 68, 46] and init(95) == init(5)
expect List.take_first(init(0).dist, 12) == [13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, far] and distance(init(0).dist, entry_cell) == 10
expect Str.contains(view(init(0)), "...........\n^....+.....\n...........\n>:::::::::>\n...........\n....^..^...\n..^........")
expect {
    opening = play(init(0), "aaaassxddwxaawxf..............")
    opening.wave == 1 and opening.gold == 18 and opening.kills == 4 and opening.lives == 10 and !opening.running and Str.contains(view(opening), "...........\n^+.........\n:::1.......\n>1::::::::>")
}
expect play(init(0), "....").beat == 0 and play(init(0), "....").path == "" and play(init(0), "f..").beat == 2
expect {
    poor = play(init(0), "xdxdxdx")
    poor.gold == 0 and List.len(poor.towers) == 3 and poor.path == "xdxdxdx" and poor.notice == "A tower costs 10 gold." and restore(snapshot(poor)) == poor
}
expect {
    walled = play(init(0), "aaaaasxsdxasx")
    List.len(walled.towers) == 2 and walled.gold == 10 and walled.path == "aaaaasxsdxasx" and walled.notice == "That would block the route." and distance(walled.dist, entry_cell) == 12
}
expect play(init(0), "aaaaaaaaaaaaaaa").cursor == 11 and play(init(0), "wwwww").cursor == 5 and play(init(0), "aaaaassx").notice == "Gates and rocks can't hold a tower."
expect {
    raised = play(init(0), "xxx")
    (List.get(raised.towers, 0) ?? { cell: 0, level: 0 }).level == 2 and raised.gold == 10 and raised.notice == "Level 3 needs 20 gold."
}
expect {
    open_field = play(init(0), "f${dots(40)}")
    open_field.lives == 6 and open_field.wave == 1 and !open_field.running and open_field.kills == 0 and open_field.beat == 26 and open_field.gold == 36
}
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and harder.lives == 5 and health(3, 2) == 6 and health(1, 2) == 3 and pace(1) == 3 and play(harder, "xv").difficulty == 3 and play(init(0), "vvv") == init(0)
}
expect update(play(init(0), route_zero), 1, "reset") == init(0) and Str.contains(update(play(init(0), route_zero), 1, "x").notice, "[Next]") and update(play(init(0), route_zero), 1, "x").phase == "won"
expect restore(snapshot(play(init(5), "v"))) == play(init(5), "v") and restore("${snapshot(play(init(0), "x"))}q") == init(0)
expect restore("TD1104") == init(0) and restore("TD1002") == init(0) and restore("TD1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and wants(init(0)) == RocCap.beat_subscription(Bool.False, 500)

# Quarter fixes: sell refunds half and reopens the square (tape replays),
# arrow words steer canonically, next deals a new field after the run ends.
expect {
    sold = play(init(0), "xz")
    sold.gold == 25 and List.is_empty(sold.towers) and sold.notice == "Tower sold for 5 gold." and restore(snapshot(sold)) == sold
}
expect play(init(0), "xxz").gold == 20 and play(init(0), "z").notice == "No tower here to sell."
expect update(init(0), 1, "up") == update(init(0), 1, "w") and update(init(0), 1, "build") == update(init(0), 1, "x")
expect update(play(init(0), route_zero), 1, "next") == start(1, 2) and Str.contains(update(init(0), 1, "next").notice, "unlocks") and update(init(0), 1, "next").path == ""

# Oracle: pause freezes ticks/cursor/build/sell/wave and drops time.tick without
# altering path, round-trips via TD2 snapshot, rejects forged won TD2, and help toggles.
expect {
    running = play(init(0), "f.")
    paused = update(running, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    helped = update(paused, 1, "help")
    closed = update(helped, 1, "?")
    out = play(init(0), route_zero)
    forged_won = Tape.write("TD2", out.seed, out.difficulty, out.path)
    paused.paused
        and paused.path == running.path
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 1, "{\"cap\":\"time.tick\"}") == paused
        and Str.contains(update(paused, 1, "x").notice, "Paused")
        and update(paused, 1, "x").path == paused.path
        and Str.contains(update(paused, 1, "a").notice, "Paused")
        and update(paused, 1, "a").cursor == paused.cursor
        and !Str.contains(wants(paused), "time.tick")
        and Str.contains(wants(running), "time.tick:500")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[Resume]")
        and helped.paused and helped.show_help
        and Str.contains(view(helped), "Help:")
        and Str.contains(view(helped), "PAUSED")
        and closed == paused
        and restore(snapshot(paused)) == paused
        and restore(forged_won) == init(0)
        and restore("TD2102q") == init(0)
        and update(paused, 1, "reset") == init(0)
        and Str.contains(update(out, 1, "pause").notice, "Run over")
        and update(out, 1, "pause").phase == "won"
}

# Arcade pass: lose to completion with no towers (leaks drain 10 lives by
# wave 3), grade D, and Next/Reset keep the chosen level.
expect {
    routed = play(init(0), "f${dots(40)}f${dots(40)}f${dots(40)}")
    routed.phase == "lost" and routed.wave == 3 and routed.lives == 0 and routed.kills == 0
        and routed.gold == 43 and routed.beat == 74 and points(routed) == 0 and grade(routed) == "D"
        and Str.contains(view(routed), "Grade D")
        and Str.contains(view(routed), "Buttons: [Next] [Reset] [Hint] [Help]")
        and update(routed, 1, "NEXT") == start(1, 2)
        and restore(snapshot(routed)) == routed
}
expect {
    held = play(init(0), route_zero)
    hard_held = play(start(0, 3), route_zero)
    grade(held) == "S"
        and Str.contains(view(held), "GOAL:")
        and Str.contains(view(held), "DANGER: none")
        and hard_held.phase == "won" and hard_held.lives == 4 and points(hard_held) == 535 and grade(hard_held) == "A"
        and update(hard_held, 1, "[Next]") == start(1, 3)
        and update(play(start(0, 3), "x"), 1, "Reset") == start(0, 3)
}
# Every Buttons label works exactly as typed; capitals, brackets and word
# aliases drive the same commands as the single letters.
expect update(init(0), 1, "[Build]") == update(init(0), 1, "x")
    and update(init(0), 1, "BUILD") == update(init(0), 1, "x")
    and update(init(0), 1, "[Wave]") == update(init(0), 1, "f")
    and update(init(0), 1, "W") == update(init(0), 1, "w")
    and update(init(0), 1, "[Up]") == update(init(0), 1, "w")
    and update(init(0), 1, "Left") == update(init(0), 1, "a")
    and update(init(0), 1, "[Level]") == update(init(0), 1, "v")
    and update(play(init(0), "x"), 1, "[Sell]") == update(play(init(0), "x"), 1, "z")
    and update(init(0), 1, "[Pause]").paused
    and Str.contains(update(init(0), 1, "[Hint]").notice, "Build beside the route")
# No silent rejections: unknown words, wall bumps, double wave, late level
# and stray resume all explain themselves; taped ones replay from snapshot.
expect {
    unknown = update(init(0), 1, "jump")
    bumped = play(init(0), "aaaaaa")
    doubled = play(init(0), "ff")
    Str.contains(unknown.notice, "Unknown command 'jump'")
        and unknown.path == "" and unknown.cursor == init(0).cursor and unknown.gold == start_gold
        and bumped.cursor == 11 and Str.contains(bumped.notice, "Edge of the field")
        and restore(snapshot(bumped)) == bumped
        and Str.contains(doubled.notice, "already running") and doubled.wave == 1
        and restore(snapshot(doubled)) == doubled
        and Str.contains(update(play(init(0), "x"), 1, "Level").notice, "locked")
        and Str.contains(update(init(0), 1, "resume").notice, "Not paused")
}
# State-aware deck and danger/hint lines.
expect Str.contains(view(init(0)), "GOAL:")
    and Str.contains(view(init(0)), "DANGER: wave 1 of 6 brings 4 walkers")
    and Str.contains(view(init(0)), "HINT:")
    and Str.contains(view(init(0)), "Buttons: [Up] [Down] [Left] [Right] [Build] [Sell] [Wave] [Level]")
    and !Str.contains(view(play(init(0), "x")), "[Level]")
    and !Str.contains(view(update(play(init(0), "f."), 1, "pause")), "[Build]")
    and Str.contains(view(play(init(0), "f${dots(20)}")), "DANGER:")
