import lib.RocNum
import lib.RocCap
import lib.RocText
import kit.Tape
import rng.Rng
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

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
    seed : U64, difficulty : U64, campaign : U64, rocks : List(U64), towers : List(Tower),
    cursor : U64, gold : U64, lives : U64, wave : U64, launched : U64,
    spawned : U64, foes : List(Foe), beat : U64, kills : U64, running : Bool,
    dist : List(U64), phase : Str, notice : Str, path : Str,
    paused : Bool, show_help : Bool, hints : U64, hint_cell : U64,
    debt : U64, penalty : U64,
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

## Hint and mid-run-reset debt: each paid hint and each abandonment of a
## started run adds 5 debt. Debt is subtracted from the score and, up to
## `penalty_cap`, from the starting gold of the next attempt, and it
## survives reset, quit, next, level changes, and snapshot restore, so
## hint-then-reset is not a free oracle. The caps keep a fresh attempt
## playable (at least 10 starting gold) and bound forged snapshots.
debt_cap : U64
debt_cap = 90

penalty_cap : U64
penalty_cap = 20

add_debt : U64, U64 -> U64
add_debt = |debt, amount| if debt + amount > debt_cap { debt_cap } else { debt + amount }

penalty_for : U64 -> U64
penalty_for = |debt| if debt > penalty_cap { penalty_cap } else { debt }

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

## A fresh field at an explicit difficulty (1-3) and rematch campaign
## (0-2). Each campaign step adds one walker per wave and one hit point
## per walker, so `next` after a finished run is a harder rematch on a
## new field at the same chosen difficulty until the campaign caps.
start_at : U64, U64, U64 -> Model
start_at = |seed, difficulty, campaign| {
    s = seed % seed_count
    rocks = place_rocks(s + 1, [])
    lives = if difficulty == 3 { 5 } else { 10 }
    rematch = if campaign == 0 { "" } else { " Rematch ${campaign.to_str()}: waves carry ${campaign.to_str()} extra walker(s) with +${campaign.to_str()} hp." }
    {
        seed: s, difficulty, campaign, rocks, towers: [], cursor: start_cursor, gold: start_gold, lives,
        wave: 0, launched: 0, spawned: 0, foes: [], beat: 0, kills: 0, running: Bool.False,
        dist: field(rocks), phase: "in_progress",
        notice: "Build towers (X) beside the route (:), then F sends wave 1.${rematch}", path: "",
        paused: Bool.False, show_help: Bool.False, hints: 0, hint_cell: far,
        debt: 0, penalty: 0,
        refused_caps: [],
    }
}

## Snapshot header code: difficulty + 3 * campaign, one digit 1-9.
## Legacy TD1/TD2 saves carry codes 1-3, which decode to campaign 0, so
## old snapshots restore byte-identically; codes 4-9 are the additive
## rematch campaigns.
level_code : Model -> U64
level_code = |m| m.difficulty + 3 * m.campaign

start : U64, U64 -> Model
start = |seed, code| start_at(seed, 1 + (code - 1) % 3, (code - 1) / 3)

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

near : U64, U64, U64 -> Bool
near = |a, b, r| RocNum.abs_diff(a % columns, b % columns) <= r and RocNum.abs_diff(a / columns, b / columns) <= r

tower_slot : Model, U64 -> U64
tower_slot = |m, c| List.fold(RocList.indices(List.len(m.towers)), missing, |found, i| {
    t = List.get(m.towers, i) ?? { cell: far, level: 0 }
    if found == missing and t.cell == c { i } else { found }
})

points : Model -> U64
points = |m| {
    bonus = if m.phase == "won" { 20 * m.lives + m.gold } else { 0 }
    earned = 10 * m.kills + bonus
    if m.debt >= earned { 0 } else { earned - m.debt }
}

## Walkers in the current wave, rematch campaign included.
foes_in_wave : Model -> U64
foes_in_wave = |m| wave_size(m.wave) + m.campaign

grade : Model -> Str
grade = |m|
    if m.phase == "lost" { "F" }
    else if m.phase != "won" { "-" }
    else if points(m) >= 650 { "S" }
    else if points(m) >= 550 { "A" }
    else if points(m) >= 450 { "B" }
    else if points(m) >= 350 { "C" }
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
    arrives = m.spawned < foes_in_wave(m) and beat == m.launched + 1 + 2 * m.spawned
    entered = if arrives { List.append(walked.foes, { cell: entry_cell, hp: health(m.difficulty, m.wave) + m.campaign }) } else { walked.foes }
    spawned = if arrives { m.spawned + 1 } else { m.spawned }
    lives = if walked.leaks >= m.lives { 0 } else { m.lives - walked.leaks }
    volley = List.fold(m.towers, { foes: entered, gold: m.gold, kills: m.kills }, |acc, t| shoot(acc, t, beat, m.dist))
    moved = { ..m, beat, foes: volley.foes, gold: volley.gold, kills: volley.kills, spawned, lives, path: "${m.path}." }
    if lives == 0 {
        { ..moved, phase: "lost", notice: "LOSE: the walkers broke through on wave ${m.wave.to_str()}. Grade F (${points(moved).to_str()} pts). Next eases the pressure; Reset retries this field." }
    } else if spawned == foes_in_wave(m) and List.is_empty(volley.foes) {
        pay = 5 + m.wave
        cleared = { ..moved, gold: moved.gold + pay, running: Bool.False }
        if m.wave == wave_count {
            won = { ..cleared, phase: "won" }
            { ..won, notice: "WIN! All six waves held. Grade ${grade(won)} (${points(won).to_str()} pts). Next rematches harder; Reset retries this field." }
        } else {
            { ..cleared, notice: "Wave ${m.wave.to_str()} cleared, ${pay.to_str()} gold bonus. F sends wave ${(m.wave + 1).to_str()}." }
        }
    } else if walked.leaks > 0 {
        { ..moved, notice: "A walker got through. ${lives.to_str()} lives left." }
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
        { ..m, notice: "Wave ${m.wave.to_str()} is already running; build, sell, or wait for it to clear." }
    } else {
        wave = m.wave + 1
        bare = if List.is_empty(m.towers) { " DANGER: no towers built!" } else { "" }
        { ..m, wave, launched: m.beat, spawned: 0, running: Bool.True, notice: "Wave ${wave.to_str()} of 6: ${(wave_size(wave) + m.campaign).to_str()} walkers.${bare}", path: "${m.path}f" }
    }

steer : Model, Str -> Model
steer = |m, key| {
    x = m.cursor % columns
    y = m.cursor / columns
    room = if key == "w" { y > 0 } else if key == "s" { y < rows - 1 } else if key == "a" { x > 0 } else { x < columns - 1 }
    if !room {
        { ..m, notice: "The cursor is already at that edge of the field." }
    } else {
        cursor = if key == "w" { m.cursor - columns } else if key == "s" { m.cursor + columns } else if key == "a" { m.cursor - 1 } else { m.cursor + 1 }
        { ..m, cursor, path: "${m.path}${key}" }
    }
}

## ---- hint ----------------------------------------------------------------------

hint_cost : U64
hint_cost = 5

## Route squares a new level-1 tower on `c` would cover that no standing
## tower already covers.
fresh_coverage : Model, U64 -> U64
fresh_coverage = |m, c|
    List.fold(route(m), 0, |count, r|
        if near(c, r, 1) and !List.any(m.towers, |t| near(t.cell, r, reach(t.level))) { count + 1 } else { count })

## Best build square: most fresh route coverage (off-route squares win
## ties, they do not reroute the walkers), then the lowest square.
best_build : Model -> { cell : U64, cover : U64 }
best_build = |m|
    List.fold(RocList.indices(cells), { cell: far, cover: 0 }, |best, c| {
        is_open = c != entry_cell and c != exit_cell and !List.any(m.rocks, |r| r == c)
            and tower_slot(m, c) == missing and !List.any(m.foes, |f| f.cell == c)
        cover = if is_open { fresh_coverage(m, c) } else { 0 }
        score = cover * 2 + (if List.any(route(m), |r| r == c) { 0 } else { 1 })
        best_score = best.cover * 2 + (if best.cell != far and List.any(route(m), |r| r == best.cell) { 0 } else { 1 })
        blocked = if is_open and cover > 0 {
                dist = field(List.append(blockers(m), c))
                distance(dist, entry_cell) == far or List.any(m.foes, |f| distance(dist, f.cell) == far)
            } else {
                Bool.True
            }
        if is_open and cover > 0 and !blocked and (best.cell == far or score > best_score) { { cell: c, cover } } else { best }
    })

## Cheapest useful upgrade: lowest tower level, then lowest square,
## affordable after paying for the hint itself.
best_upgrade : Model -> U64
best_upgrade = |m|
    List.fold(m.towers, far, |best, t| {
        chosen = List.fold(m.towers, { cell: far, level: 3 }, |acc, other| if other.cell == best { other } else { acc })
        if t.level < 3 and m.gold >= hint_cost + upgrade_cost(t.level)
            and (best == far or t.level < chosen.level or (t.level == chosen.level and t.cell < best)) {
            t.cell
        } else {
            best
        }
    })

place_name : U64 -> Str
place_name = |c| "column ${(c % columns + 1).to_str()}, row ${(c / columns + 1).to_str()}"

## A paid hint (5 gold and 5 debt, on the tape as `h` so replays charge the same)
## moves the cursor to the suggested square. Re-asking about the square
## already shown is free and adds nothing to the tape; a hint with no
## affordable build or upgrade to point at is also free.
hint : Model -> Model
hint = |m| {
    build_pick = best_build(m)
    upgrade_pick = best_upgrade(m)
    can_build = build_pick.cell != far and m.gold >= hint_cost + tower_cost
    suggest_upgrade = upgrade_pick != far and (!can_build or m.gold >= 25)
    if suggest_upgrade {
        t = List.get(m.towers, tower_slot(m, upgrade_pick)) ?? { cell: upgrade_pick, level: 1 }
        if m.hint_cell == upgrade_pick and m.cursor == upgrade_pick {
            { ..m, notice: "Hint already showing: raise this level ${t.level.to_str()} tower for ${upgrade_cost(t.level).to_str()} gold. No charge." }
        } else {
            { ..m, cursor: upgrade_pick, hint_cell: upgrade_pick, hints: m.hints + 1, debt: add_debt(m.debt, hint_cost), gold: m.gold - hint_cost, path: "${m.path}h",
                notice: "Hint (-5 gold, +5 debt): raise the level ${t.level.to_str()} tower at ${place_name(upgrade_pick)} for ${upgrade_cost(t.level).to_str()} gold (X)." }
        }
    } else if can_build {
        if m.hint_cell == build_pick.cell and m.cursor == build_pick.cell {
            { ..m, notice: "Hint already showing: build here, covering ${build_pick.cover.to_str()} route square(s). No charge." }
        } else {
            { ..m, cursor: build_pick.cell, hint_cell: build_pick.cell, hints: m.hints + 1, debt: add_debt(m.debt, hint_cost), gold: m.gold - hint_cost, path: "${m.path}h",
                notice: "Hint (-5 gold, +5 debt): build at ${place_name(build_pick.cell)}, covering ${build_pick.cover.to_str()} route square(s) no tower covers yet (X)." }
        }
    } else if m.gold < hint_cost + tower_cost {
        { ..m, notice: "A hint costs 5 gold plus 10 to build (or an upgrade on top); you have ${m.gold.to_str()} gold. No charge." }
    } else {
        { ..m, notice: "No useful build or upgrade to point at right now. No charge." }
    }
}

## Carry debt into a fresh attempt: the score debt stays whole and the
## starting gold is docked by the capped penalty. With no debt this is
## the identity, so fresh and legacy attempts are unchanged.
carry_debt : Model, U64 -> Model
carry_debt = |fresh, debt| {
    penalty = penalty_for(debt)
    if debt == 0 {
        fresh
    } else {
        # The notice stays the fresh attempt's own (the view's DEBT
        # line carries the explanation), so a snapshot of the new
        # attempt restores to exactly this model.
        { ..fresh, debt, penalty, gold: start_gold - penalty }
    }
}

## Reset retries the same field, but abandoning a started run adds 5
## debt (a fresh or finished field resets free beyond existing debt),
## so replaying a memorised field after hints or a failed defence is
## priced instead of free.
restart : Model -> Model
restart = |m| {
    charge = if m.phase == "in_progress" and m.path != "" { 5 } else { 0 }
    carry_debt(start_at(m.seed, m.difficulty, m.campaign), add_debt(m.debt, charge))
}

## Quit is a forfeit: the run is lost at grade F, debt included. The
## `q` goes on the tape so a snapshot of the forfeit replays as one.
forfeit : Model -> Model
forfeit = |m| {
    lost = { ..m, phase: "lost", running: Bool.False, paused: Bool.False, path: "${m.path}q" }
    { ..lost, notice: "LOSE: forfeited on wave ${m.wave.to_str()}. Grade F (${points(lost).to_str()} pts). Next eases the pressure; Reset retries this field." }
}

## Next after a finished run deals a new field: a win escalates one
## rematch campaign harder (at the campaign cap the difficulty rises,
## and at the very cap the field is redealt at maximum pressure),
## while a loss eases one step (campaign down first, then difficulty,
## floored at Easy campaign 0). Debt carries either way.
next_game : Model -> Model
next_game = |m|
    if m.phase == "won" {
        if m.campaign < 2 {
            carry_debt(start_at(m.seed + 1, m.difficulty, m.campaign + 1), m.debt)
        } else if m.difficulty < 3 {
            carry_debt({ ..start_at(m.seed + 1, m.difficulty + 1, m.campaign),
                notice: "Rematch at maximum campaign: difficulty rises to ${level_name(start_at(m.seed + 1, m.difficulty + 1, m.campaign))}. Build towers (X), then F sends wave 1." }, m.debt)
        } else {
            carry_debt({ ..start_at(m.seed + 1, m.difficulty, m.campaign),
                notice: "Maximum pressure already: a fresh Hard rematch field. Build towers (X), then F sends wave 1." }, m.debt)
        }
    } else if m.campaign > 0 {
        carry_debt({ ..start_at(m.seed + 1, m.difficulty, m.campaign - 1),
            notice: "Loss eases the pressure: rematch campaign drops to ${(m.campaign - 1).to_str()} on a new field. Build towers (X), then F sends wave 1." }, m.debt)
    } else if m.difficulty > 1 {
        carry_debt({ ..start_at(m.seed + 1, m.difficulty - 1, m.campaign),
            notice: "Loss eases the pressure: difficulty drops to ${level_name(start_at(m.seed + 1, m.difficulty - 1, m.campaign))} on a new field. Build towers (X), then F sends wave 1." }, m.debt)
    } else {
        carry_debt({ ..start_at(m.seed + 1, m.difficulty, m.campaign),
            notice: "Already at the easiest pressure: a fresh Easy field. Build towers (X), then F sends wave 1." }, m.debt)
    }

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "LOSE: out of moves. Grade F (${points(m).to_str()} pts). Next eases the pressure; Reset retries this field." } } else { m }

## Typed, tapped, and bracketed commands are the same command: trim,
## lowercase, and strip one pair of brackets, so `Build`, `[Build]`, and
## `build` all build, and `W` steers like `w`. Word commands are matched
## whole, never decomposed into single keys.
normalize : Str -> Str
normalize = |raw| {
    text = RocText.lowercase(RocText.trim(raw))
    bytes = Str.to_utf8(text)
    if List.len(bytes) >= 2 and (List.get(bytes, 0) ?? 0) == 91 and (List.get(bytes, List.len(bytes) - 1) ?? 0) == 93 {
        match Str.from_utf8(List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 })) {
            Ok(inner) => RocText.trim(inner)
            Err(_) => text
        }
    } else {
        text
    }
}

known_command : Str -> Bool
known_command = |key|
    RocCap.is_beat(key)
        or key == "reset" or key == "restart" or key == "retry"
        or key == "help" or key == "?"
        or key == "next" or key == "rematch"
        or key == "quit" or key == "forfeit" or key == "q"
        or key == "pause" or key == "resume" or key == "p"
        or key == "v" or key == "level" or key == "difficulty"
        or key == "w" or key == "up" or key == "a" or key == "left"
        or key == "s" or key == "down" or key == "d" or key == "right"
        or key == "x" or key == "build" or key == "upgrade"
        or key == "z" or key == "sell"
        or key == "f" or key == "wave" or key == "send" or key == "launch"
        or key == "h" or key == "hint"

## Junk input is a loud ERROR and changes nothing but the transient
## notice: no beat, gold, debt, or tape slot is consumed, so the
## snapshot after a typo is byte-identical to the one before it.
## Stale capability beats (JSON) are the one silent case: the host only
## sends them while a wave runs, so one arriving paused or finished is
## protocol noise, not a typed command.
update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, ev), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw|
    if RocCap.is_beat(raw) and Str.starts_with(raw, "{") {
        if m.running and m.phase == "in_progress" and !m.paused { capped(tick(m)) } else { m }
    } else {
        key = normalize(raw)
        if !known_command(key) {
            if key == "" { { ..m, notice: "ERROR: no command given. Try Build, Wave, Hint, or Help." } }
            else if Str.count_utf8_bytes(key) > 24 { { ..m, notice: "ERROR: unknown command. Try Build, Wave, Hint, or Help." } }
            else { { ..m, notice: "ERROR: unknown command '${key}'. Try Build, Wave, Hint, or Help." } }
        }
        else if key == "reset" or key == "restart" or key == "retry" { restart(m) }
        else if key == "help" or key == "?" { { ..m, show_help: !m.show_help } }
        else if key == "quit" or key == "forfeit" or key == "q" {
            if m.phase == "in_progress" { forfeit(m) }
            else { { ..m, notice: "This run is over (${m.phase}). Next deals a new field (harder after a win, easier after a loss); Reset retries this field." } }
        }
        else if key == "next" or key == "rematch" {
            if m.phase != "in_progress" { next_game(m) }
            else { { ..m, notice: "Next unlocks when this run ends; Reset restarts this field now." } }
        }
        else if m.phase != "in_progress" {
            { ..m, notice: "This run is over (${m.phase}). Next deals a new field (harder after a win, easier after a loss); Reset retries this field." }
        }
        else if key == "pause" {
            if m.paused { { ..m, notice: "Already paused. Resume to keep playing." } } else { { ..m, paused: Bool.True } }
        }
        else if key == "resume" {
            if m.paused { { ..m, paused: Bool.False } } else { { ..m, notice: "Not paused; the field is live." } }
        }
        else if key == "p" { { ..m, paused: !m.paused } }
        else if m.paused {
            { ..m, notice: "Paused: Resume to keep playing, Reset to restart, Help for controls." }
        }
        else if RocCap.is_beat(key) {
            if m.running { capped(tick(m)) }
            else { { ..m, notice: "No wave is running; Wave (F) sends the next one." } }
        }
        else if key == "v" or key == "level" or key == "difficulty" {
            if m.path == "" { carry_debt(start_at(m.seed, 1 + m.difficulty % 3, m.campaign), m.debt) }
            else { { ..m, notice: "Level can only change before play begins; Reset, then Level." } }
        }
        else if key == "w" or key == "up" { capped(steer({ ..m, show_help: Bool.False }, "w")) }
        else if key == "a" or key == "left" { capped(steer({ ..m, show_help: Bool.False }, "a")) }
        else if key == "s" or key == "down" { capped(steer({ ..m, show_help: Bool.False }, "s")) }
        else if key == "d" or key == "right" { capped(steer({ ..m, show_help: Bool.False }, "d")) }
        else if key == "x" or key == "build" or key == "upgrade" { capped(build({ ..m, show_help: Bool.False, path: "${m.path}x" })) }
        else if key == "z" or key == "sell" { capped(sell({ ..m, show_help: Bool.False, path: "${m.path}z" })) }
        else if key == "f" or key == "wave" or key == "send" or key == "launch" { capped(launch({ ..m, show_help: Bool.False })) }
        else if key == "h" or key == "hint" { capped(hint({ ..m, show_help: Bool.False })) }
        else if key == "" { { ..m, notice: "ERROR: no command given. Try Build, Wave, Hint, or Help." } }
        else if Str.count_utf8_bytes(key) > 24 { { ..m, notice: "ERROR: unknown command. Try Build, Wave, Hint, or Help." } }
        else { { ..m, notice: "ERROR: unknown command '${key}'. Try Build, Wave, Hint, or Help." } }
    }

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress" and !m.paused, 500)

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

## Would X actually build or raise here right now? The Buttons row
## only offers Build when it would, mirroring `build`'s refusals.
build_available : Model -> Bool
build_available = |m| {
    slot = tower_slot(m, m.cursor)
    if slot != missing {
        t = List.get(m.towers, slot) ?? { cell: m.cursor, level: 3 }
        t.level < 3 and m.gold >= upgrade_cost(t.level)
    } else if m.cursor == entry_cell or m.cursor == exit_cell or List.any(m.rocks, |r| r == m.cursor)
        or m.gold < tower_cost or List.any(m.foes, |f| f.cell == m.cursor) {
        Bool.False
    } else {
        dist = field(List.append(blockers(m), m.cursor))
        distance(dist, entry_cell) != far and !List.any(m.foes, |f| distance(dist, f.cell) == far)
    }
}

## Would H charge for a fresh suggestion right now? Mirrors `hint`:
## an unaffordable, useless, or already-showing hint is not offered.
hint_available : Model -> Bool
hint_available = |m| {
    build_pick = best_build(m)
    upgrade_pick = best_upgrade(m)
    can_build = build_pick.cell != far and m.gold >= hint_cost + tower_cost
    suggest_upgrade = upgrade_pick != far and (!can_build or m.gold >= 25)
    if suggest_upgrade {
        if m.hint_cell == upgrade_pick and m.cursor == upgrade_pick { Bool.False } else { Bool.True }
    } else if can_build {
        if m.hint_cell == build_pick.cell and m.cursor == build_pick.cell { Bool.False } else { Bool.True }
    } else {
        Bool.False
    }
}

view : Model -> Str
view = |m| {
    paused_note = if m.paused { "  PAUSED" } else { "" }
    campaign_note = if m.campaign == 0 { "" } else { "  Rematch ${m.campaign.to_str()}" }
    head = "TOWER DEFENSE  ${level_name(m)}${campaign_note}  ${points(m).to_str()} pts${paused_note}\nWave ${m.wave.to_str()} of 6  Gold ${m.gold.to_str()}  Lives ${m.lives.to_str()}  Walkers ${List.len(m.foes).to_str()}"
    goal = "GOAL: hold all 6 waves (each wave is larger and tougher); a walker through the right gate costs a life, and 0 lives loses."
    debt_note = if m.debt == 0 { "" } else { "  DEBT: ${m.debt.to_str()} pts carried into the next attempt" }
    score_line = "SCORE: ${points(m).to_str()} pts  GRADE: ${grade(m)}${debt_note}"
    status = if m.paused { "PAUSED  [Resume] P/resume  [Reset] reset  [Quit] quit  [Help] ?" } else { m.notice }
    near_exit = List.any(m.foes, |f| distance(m.dist, f.cell) <= 2)
    danger_reason = if m.lives <= 2 { "only ${m.lives.to_str()} lives left" } else { "a walker is about to break through" }
    danger = if m.phase == "in_progress" and (m.lives <= 2 or near_exit) { "\nDANGER: ${danger_reason}!" } else { "" }
    help_line = if m.show_help { "\nHelp: WASD/arrows move cursor, X build/upgrade, Z sell, F send wave, H hint (5 gold + 5 debt), V level before play, P pause, Q quit (forfeit), ? help, reset retries this field (+5 debt mid-run), next deals a new field after the run (harder after a win, easier after a loss). Commands are case-insensitive; [Build] works too." } else { "" }
    up_b = if m.cursor >= columns { "[Up] " } else { "" }
    left_b = if m.cursor % columns > 0 { "[Left] " } else { "" }
    down_b = if m.cursor < cells - columns { "[Down] " } else { "" }
    right_b = if m.cursor % columns < columns - 1 { "[Right] " } else { "" }
    build_b = if build_available(m) { "[Build] " } else { "" }
    sell_b = if tower_slot(m, m.cursor) != missing { "[Sell] " } else { "" }
    wave_b = if m.running { "[Tick] " } else { "[Wave] " }
    level_b = if m.path == "" and !m.running { "[Level] " } else { "" }
    hint_b = if hint_available(m) { "[Hint] " } else { "" }
    buttons = if m.phase != "in_progress" { "Buttons: [Next] [Reset] [Help]" }
        else if m.paused { "Buttons: [Resume] [Reset] [Quit] [Help]" }
        else { "Buttons: ${up_b}${left_b}${down_b}${right_b}${build_b}${sell_b}${wave_b}${level_b}${hint_b}[Pause] [Quit] [Help] [Reset]" }
    "${head}\n${goal}\n${score_line}\n${board(m)}\nCursor on ${under_cursor(m)}.\n${status}${danger}${help_line}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level_name(m)
    ar_pts = points(m).to_str()
    ar_elig_json = if m.hints == 0 and m.debt == 0 and m.penalty == 0 { "true" } else { "false" }
    ar_summary = "Tower Defense ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"tower-defense-grid\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":${ar_elig_json},\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"wave\":${m.wave.to_str()},\"kills\":${m.kills.to_str()},\"ticks\":${m.beat.to_str()},\"hints\":${m.hints.to_str()},\"debt\":${m.debt.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"wave\":${m.wave.to_str()},\"lives\":${m.lives.to_str()},\"kills\":${m.kills.to_str()},\"gold\":${m.gold.to_str()},\"towers\":${List.len(m.towers).to_str()},\"beats\":${m.beat.to_str()},\"campaign\":${m.campaign.to_str()},\"hints\":${m.hints.to_str()},\"debt\":${m.debt.to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the rocks, towers, walkers and score.
# TD2 preserves paused state without altering path. Debt rides in an
# additive `~<debt>.<penalty>` suffix, present only when either is
# nonzero, so fresh snapshots and legacy TD1/TD2 saves are unchanged.
snapshot : Model -> Str
snapshot = |m| {
    base = Tape.write(if m.paused { "TD2" } else { "TD1" }, m.seed, level_code(m), m.path)
    if m.debt == 0 and m.penalty == 0 { base } else { "${base}~${m.debt.to_str()}.${m.penalty.to_str()}" }
}

restore_base : Str -> Model
restore_base = |text|
    if Str.starts_with(text, "TD2") {
        match Tape.replay(text, "TD2", { seeds: seed_count, levels: 9, budget: max_path }, start, tape_key, |m| Tape.write("TD2", m.seed, level_code(m), m.path)) {
            Ok(m) => if m.phase == "in_progress" { { ..m, paused: Bool.True } } else { init(0) }
            Err(_) => init(0)
        }
    } else {
        Tape.replay(text, "TD1", { seeds: seed_count, levels: 9, budget: max_path }, start, tape_key, |m| Tape.write("TD1", m.seed, level_code(m), m.path)) ?? init(0)
    }

DebtSuffix : { debt : U64, penalty : U64, ok : Bool }

## Parse `<debt>.<penalty>` digits, clamping debt to `debt_cap` and
## penalty to `penalty_cap`; anything else is not ok. Accumulation
## stops past three digits so a forged suffix cannot overflow.
parse_debt_suffix : Str -> DebtSuffix
parse_debt_suffix = |text| {
    parsed : { debt : U64, penalty : U64, dot : Bool, digits : U64, penalty_digits : U64, ok : Bool }
    parsed = List.fold(Str.to_utf8(text), { debt: 0, penalty: 0, dot: Bool.False, digits: 0, penalty_digits: 0, ok: Bool.True }, |acc, b|
        if b == 46 {
            if acc.dot or acc.digits == 0 { { ..acc, ok: Bool.False } } else { { ..acc, dot: Bool.True } }
        } else if b >= 48 and b <= 57 {
            if acc.dot {
                if acc.penalty > 100 { { ..acc, ok: Bool.False } } else { { ..acc, penalty: acc.penalty * 10 + (b - 48).to_u64(), penalty_digits: acc.penalty_digits + 1 } }
            } else if acc.debt > 100 {
                { ..acc, ok: Bool.False }
            } else {
                { ..acc, debt: acc.debt * 10 + (b - 48).to_u64(), digits: acc.digits + 1 }
            }
        } else {
            { ..acc, ok: Bool.False }
        })
    {
        debt: if parsed.debt > debt_cap { debt_cap } else { parsed.debt },
        penalty: penalty_for(parsed.penalty),
        ok: parsed.ok and parsed.dot and parsed.digits > 0 and parsed.penalty_digits > 0,
    }
}

## A suffixed snapshot restores its base tape first (tampered bases
## fall back to `init(0)`), then applies the clamped debt: the debt
## can never drop below what the tape's own hints accrued, and the
## penalty only ever docks gold, so forging the suffix cannot gain
## gold, score, or a cleaner record than the tape itself earns.
restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    tilde = List.fold(RocList.indices(List.len(bytes)), missing, |found, i| if found == missing and (List.get(bytes, i) ?? 0) == 126 { i } else { found })
    if tilde == missing {
        restore_base(text)
    } else {
        base = Str.from_utf8(List.sublist(bytes, { start: 0, len: tilde })) ?? ""
        suffix = Str.from_utf8(List.sublist(bytes, { start: tilde + 1, len: List.len(bytes) - tilde - 1 })) ?? ""
        parsed = parse_debt_suffix(suffix)
        m = restore_base(base)
        base_snapshot = Tape.write(if m.paused { "TD2" } else { "TD1" }, m.seed, level_code(m), m.path)
        if !parsed.ok or base_snapshot != base {
            init(0)
        } else {
            debt = if parsed.debt > m.debt { parsed.debt } else { m.debt }
            gold = if parsed.penalty >= m.gold { 0 } else { m.gold - parsed.penalty }
            { ..m, debt, penalty: parsed.penalty, gold }
        }
    }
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
expect update(play(init(0), route_zero), 1, "reset") == init(0) and Str.contains(update(play(init(0), route_zero), 1, "x").notice, "run is over") and update(play(init(0), route_zero), 1, "x").path == route_zero
expect restore(snapshot(play(init(5), "v"))) == play(init(5), "v") and restore("${snapshot(play(init(0), "x"))}!") == init(0)
expect restore("TD1102") == init(0) and snapshot(init(0)) == "TD1102" and restore("TD1102x") == play(init(0), "x") and restore("TD1002") == init(0) and restore("TD1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and wants(init(0)) == RocCap.beat_subscription(Bool.False, 500)

# Quarter fixes: sell refunds half and reopens the square (tape replays),
# arrow words steer canonically, next deals a new field after the run ends.
expect {
    sold = play(init(0), "xz")
    sold.gold == 25 and List.is_empty(sold.towers) and sold.notice == "Tower sold for 5 gold." and restore(snapshot(sold)) == sold
}
expect play(init(0), "xxz").gold == 20 and play(init(0), "z").notice == "No tower here to sell."
expect update(init(0), 1, "up") == update(init(0), 1, "w") and update(init(0), 1, "build") == update(init(0), 1, "x")
expect update(play(init(0), route_zero), 1, "next") == start_at(1, 2, 1) and Str.contains(update(init(0), 1, "next").notice, "Next unlocks") and update(init(0), 1, "next").path == ""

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
        and Str.contains(update(paused, 1, "tick").notice, "Paused")
        and update(paused, 1, "tick").beat == paused.beat
        and update(paused, 1, "{\"cap\":\"time.tick\"}") == paused
        and Str.contains(update(paused, 1, "x").notice, "Paused")
        and update(paused, 1, "x").gold == paused.gold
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
        and update(paused, 1, "reset").debt == 5 and update(paused, 1, "reset").gold == 25
        and Str.contains(update(out, 1, "pause").notice, "run is over") and update(out, 1, "pause").phase == "won"
}

# Arcade-quarter fixes: GOAL + declared Buttons row, grade, DANGER.
expect Str.contains(view(init(0)), "GOAL: hold all 6 waves")
    and Str.contains(view(init(0)), "Buttons: [Up] [Left] [Down] [Right] [Build] [Wave] [Level] [Hint] [Pause] [Quit] [Help] [Reset]")
    and Str.contains(view(play(init(0), "f")), "Buttons: [Up] [Left] [Down] [Right] [Build] [Tick] [Hint] [Pause] [Quit] [Help] [Reset]")
    and Str.contains(view(play(init(0), route_zero)), "Buttons: [Next] [Reset] [Help]")
    and grade(play(init(0), route_zero)) == "A"
    and Str.contains(play(init(0), route_zero).notice, "Grade A (635 pts)")
    and Str.contains(view(play(init(0), "f${dots(18)}")), "DANGER")

# Lose played to completion with no towers: waves leak 4, then 5 (1 life
# left, DANGER), then the third wave breaks through at beat 74.
expect {
    lost = play(init(0), "f${dots(26)}f${dots(28)}f${dots(20)}")
    after_two = play(init(0), "f${dots(26)}f${dots(28)}")
    lost.phase == "lost" and lost.wave == 3 and lost.lives == 0 and lost.beat == 74
        and lost.kills == 0 and lost.gold == 43 and grade(lost) == "F"
        and Str.contains(lost.notice, "LOSE")
        and after_two.lives == 1 and Str.contains(view(after_two), "DANGER: only 1 lives left")
        and restore(snapshot(lost)) == lost
        and Str.contains(view(lost), "Buttons: [Next] [Reset] [Help]")
}

# Every button label is an exact command, in any case, bracketed or not;
# word commands match whole and are never decomposed into keys.
expect update(init(0), 1, "BUILD") == update(init(0), 1, "x")
    and update(init(0), 1, "[Build]") == update(init(0), 1, "x")
    and update(init(0), 1, "W") == update(init(0), 1, "w")
    and update(init(0), 1, "[Up]") == update(init(0), 1, "w")
    and update(init(0), 1, "[Left]") == update(init(0), 1, "a")
    and update(init(0), 1, "[Down]") == update(init(0), 1, "s")
    and update(init(0), 1, "[Right]") == update(init(0), 1, "d")
    and update(init(0), 1, "[Sell]") == update(init(0), 1, "z")
    and update(init(0), 1, "[Wave]").running
    and update(init(0), 1, "[Level]").difficulty == 3
    and update(init(0), 1, "[Hint]").hints == 1
    and update(init(0), 1, "[Pause]").paused
    and !update(update(init(0), 1, "pause"), 1, "[Resume]").paused
    and update(init(0), 1, "[Help]").show_help
    and update(play(init(0), "x"), 1, "[Reset]").debt == 5 and update(play(init(0), "x"), 1, "[Reset]").gold == 25
    and update(play(init(0), "f"), 1, "[Tick]").beat == 1
    and update(play(init(0), route_zero), 1, "[Next]").campaign == 1
    and update(init(0), 1, "build").path == "x"
    and update(init(0), 1, "  Wave  ").running

# Invalid input explains itself and consumes no beat, gold, or tape.
expect {
    bogus = update(init(0), 1, "frobnicate")
    two_words = update(init(0), 1, "build now")
    edge = play(init(0), "aaaaa")
    bumped = update(edge, 1, "a")
    running = play(init(0), "f")
    relaunched = update(running, 1, "wave")
    Str.contains(bogus.notice, "ERROR: unknown command 'frobnicate'")
        and bogus.path == "" and bogus.gold == 30 and bogus.beat == 0 and bogus.cursor == start_cursor
        and restore(snapshot(bogus)) == init(0)
        and Str.contains(two_words.notice, "ERROR: unknown command")
        and Str.contains(update(init(0), 1, "").notice, "ERROR: no command")
        and Str.contains(bumped.notice, "already at that edge") and bumped.path == edge.path and bumped.cursor == edge.cursor
        and Str.contains(relaunched.notice, "already running") and relaunched.path == running.path
        and Str.contains(update(init(0), 1, "tick").notice, "No wave is running")
        and Str.contains(update(play(init(0), "x"), 1, "level").notice, "before play")
        and Str.contains(update(update(init(0), 1, "pause"), 1, "pause").notice, "Already paused")
        and Str.contains(update(init(0), 1, "resume").notice, "Not paused")
        and Str.contains(play(init(0), "f").notice, "DANGER: no towers")
}

# Paid hint: 5 gold on the tape, cursor to the best fresh-coverage
# square (column 2, row 3 on seed 0), repeat free, unaffordable free,
# and an upgrade suggestion once gold is plentiful.
expect {
    hinted = update(init(0), 1, "hint")
    repeat = update(hinted, 1, "hint")
    built = update(hinted, 1, "build")
    poor = play(init(0), "xdxdx")
    poor_hint = update(poor, 1, "hint")
    rich = play(init(0), "xf${dots(26)}")
    upgrade_hint = update(rich, 1, "hint")
    hinted.gold == 25 and hinted.cursor == 23 and hinted.hints == 1 and hinted.path == "h"
        and Str.contains(hinted.notice, "column 2, row 3")
        and restore(snapshot(hinted)) == hinted
        and repeat.gold == 25 and repeat.path == "h" and Str.contains(repeat.notice, "No charge")
        and built.gold == 15 and List.len(built.towers) == 1
        and poor.gold == 0 and poor_hint.gold == 0 and poor_hint.path == poor.path
        and Str.contains(poor_hint.notice, "No charge")
        and rich.gold == 26 and upgrade_hint.gold == 21 and upgrade_hint.cursor == start_cursor
        and Str.contains(upgrade_hint.notice, "raise the level 1 tower")
}

# Next escalates the rematch campaign (extra walker, +1 hp) at the same
# difficulty; Reset preserves seed, difficulty, and campaign; the
# campaign snapshot code is additive over legacy TD1/TD2.
expect {
    rematch = update(play(init(0), route_zero), 1, "next")
    spawned = play(rematch, "f.")
    capped_campaign = update({ ..start_at(0, 2, 2), phase: "won" }, 1, "next")
    maxed = update({ ..start_at(0, 3, 2), phase: "lost" }, 1, "next")
    rematch.campaign == 1 and rematch.difficulty == 2 and rematch.seed == 1
        and snapshot(rematch) == "TD1115" and restore(snapshot(rematch)) == rematch
        and update(rematch, 1, "reset") == rematch
        and update(play(rematch, "x"), 1, "RESET").debt == 5 and update(play(rematch, "x"), 1, "RESET").gold == 25 and update(play(rematch, "x"), 1, "RESET").campaign == 1
        and Str.contains(play(rematch, "f").notice, "5 walkers")
        and spawned.foes == [{ cell: entry_cell, hp: 5 }]
        and capped_campaign.difficulty == 3 and capped_campaign.campaign == 2
        and maxed.difficulty == 3 and maxed.campaign == 1 and maxed.seed == 1
        and Str.contains(maxed.notice, "Loss eases")
        and start(0, 4).difficulty == 1 and start(0, 4).campaign == 1
        and snapshot(start(0, 4)) == "TD1104" and restore("TD1104") == start(0, 4)
        and restore(snapshot(update(rematch, 1, "pause"))) == update(rematch, 1, "pause")
}

# Debt survives hint-then-reset (hint 5 + abandoning a started run 5),
# level changes, and snapshot restore via the additive suffix; legacy
# hint tapes accrue the same debt on replay, and forged suffixes are
# clamped and cannot erase tape-earned debt.
expect {
    hinted = update(init(0), 1, "hint")
    reset = update(hinted, 1, "reset")
    levelled = update(reset, 1, "level")
    forged = restore("TD1102~999.999")
    hinted.debt == 5
        and reset.debt == 10 and reset.penalty == 10 and reset.gold == 20 and reset.path == ""
        and snapshot(reset) == "TD1102~10.10" and restore(snapshot(reset)) == reset
        and levelled.difficulty == 3 and levelled.debt == 10 and levelled.gold == 20
        and restore("TD1102h").debt == 5 and restore("TD1102h").gold == 25
        and restore("TD1102h~0.0").debt == 5 and restore("TD1102h~0.0").gold == 25
        and forged.debt == 90 and forged.penalty == 20 and forged.gold == 10
        and restore("TD1102~5") == init(0) and restore("TD1102~x.5") == init(0)
        and snapshot(init(0)) == "TD1102"
}

# Quit forfeits at grade F on the tape (snapshot round-trips), and the
# next field after a loss eases instead of escalating, floored at Easy.
expect {
    quit = update(play(init(0), "xf"), 1, "[Quit]")
    eased = update(quit, 1, "next")
    floored = update({ ..start_at(0, 1, 0), phase: "lost" }, 1, "next")
    quit.phase == "lost" and grade(quit) == "F" and quit.path == "xfq"
        and Str.contains(quit.notice, "LOSE: forfeited")
        and restore(snapshot(quit)) == quit
        and eased.difficulty == 1 and eased.campaign == 0 and eased.seed == 1
        and Str.contains(eased.notice, "Loss eases")
        and floored.difficulty == 1 and floored.campaign == 0 and floored.seed == 1
        and Str.contains(update(quit, 1, "quit").notice, "run is over")
        and update(quit, 1, "quit").path == "xfq"
        and Str.contains(view(quit), "GRADE: F")
}

# Junk is a loud ERROR with zero state change (snapshot byte-identical)
# in play, paused, and after the run; Buttons only offer actions that
# would actually work in the current state.
expect {
    built = play(init(0), "x")
    bogus = update(built, 1, "frobnicate!!")
    paused = update(init(0), 1, "pause")
    Str.contains(bogus.notice, "ERROR: unknown command")
        and snapshot(bogus) == snapshot(built) and bogus.path == "x"
        and bogus.gold == 20 and bogus.debt == 0 and List.len(bogus.towers) == 1
        and Str.contains(update(paused, 1, "zzz").notice, "ERROR:")
        and update(paused, 1, "zzz").paused
        and Str.contains(update(play(init(0), route_zero), 1, "zzz").notice, "ERROR:")
        and update(play(init(0), route_zero), 1, "zzz").path == route_zero
        and Str.contains(view(built), "Buttons: [Up] [Left] [Down] [Right] [Build] [Sell] [Wave] [Hint] [Pause] [Quit] [Help] [Reset]")
        and Str.contains(view(play(init(0), "xdxdx")), "Buttons: [Up] [Left] [Down] [Right] [Sell] [Wave] [Pause] [Quit] [Help] [Reset]")
        and Str.contains(view(play(init(0), "aaaaa")), "Buttons: [Up] [Down] [Right] [Wave] [Hint] [Pause] [Quit] [Help] [Reset]")
        and Str.contains(view(paused), "Buttons: [Resume] [Reset] [Quit] [Help]")
        and Str.contains(view(init(0)), "SCORE: 0 pts  GRADE: -")
        and Str.contains(view(play(init(0), route_zero)), "SCORE: 635 pts  GRADE: A")
}

# Debt caps at 90, docks the score (and so the grade), and a finished
# run resets without the abandonment charge but keeps its debt.
expect {
    capped_debt = update({ ..init(0), debt: 88 }, 1, "hint")
    indebted_win = { ..play(init(0), route_zero), debt: 300 }
    finished_reset = update({ ..play(init(0), route_zero), debt: 10 }, 1, "reset")
    capped_debt.debt == 90 and capped_debt.gold == 25
        and points(indebted_win) == 335 and grade(indebted_win) == "D"
        and finished_reset.debt == 10 and finished_reset.penalty == 10 and finished_reset.gold == 20
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = update(init(0), 1, "f")
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:500\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:500\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    ar_hint_rec = records(play(init(0), "h"))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"tower-defense-grid\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_hint_rec, "\"leaderboard_eligible\":false")
}
