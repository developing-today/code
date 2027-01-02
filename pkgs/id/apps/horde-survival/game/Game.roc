import lib.RocCap
import rng.Rng
import lib.RocList
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Horde Survival: last 480 beats in an arena that fills with monsters.
#
# The arena is 24 columns by 12 rows. W, A, S and D set the way you walk, one
# cell a beat, and X stops. Monsters come in from the edges: one every 6 beats
# at first, then faster every 80 beats down to every beat, in groups that grow
# by one every 160 beats. Bats walk every beat; from beat 120 some zombies
# (3 hit points) walk every second beat, and from beat 300 some brutes
# (6 hit points) every third. Each monster steps straight at you, along the
# longer gap first, and one that reaches you bites for 1 hit point and is gone.
#
# Your weapons fire on their own. The wand hits the nearest monster within 6
# steps, more often and harder as it levels. The whip hits everything next to
# you every third beat. Garlic stings everything within its level in steps
# every second beat. A slain monster leaves a gem worth 1, 2 or 3; gems within
# the magnet's reach roll toward you. Every 5 times your level in gems is a
# level up, which pauses the beat and offers three upgrades drawn from the
# run's stream: a weapon level (up to 5), a heart (3 more hit points, healed)
# or a stronger magnet (up to 6). Keys 1-3 take one.
#
# Spawns, monster kinds and offers all come from one xorshift stream seeded by
# the run, so a seed and the keys pressed replay exactly.
#
# Arcade meta, carried on the tape itself so snapshots need no new format:
# `hint` tapes `h` and adds 50 score debt (cap 300); debt survives reset,
# quit and restore because reset/next re-tape the `h`s. `quit` tapes `q` and
# forfeits the run. Winning then taking `next` tapes one more `+` difficulty
# tier (cap +3: faster, larger, earlier spawns, +250 score a tier); losing a
# run that lasted 60+ beats then taking `next` tapes one `-` tier instead
# (cap -2: slower, smaller, later spawns). Reset keeps the current tier and
# debt, so it neither farms ease nor sheds debt. A run with no debt and tier
# 0 snapshots byte-identically to the legacy HS1 form.
Foe : { x : I64, y : I64, hp : I64, kind : U64 }
Gem : { x : I64, y : I64, v : U64 }

Model : {
    difficulty : Str,
    refused_caps : List(Str),
    seed : U64, rng : U64, beat : U64, hp : U64, max_hp : U64, level : U64, xp : U64, kills : U64,
    px : I64, py : I64, dx : I64, dy : I64,
    wand : U64, whip : U64, garlic : U64, magnet : U64,
    enemies : List(Foe), gems : List(Gem), offer : List(Str),
    phase : Str, path : Str, event : Str,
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

width : I64
width = 24

height : I64
height = 12

goal : U64
goal = 480

max_path : U64
max_path = 3000

seed_count : U64
seed_count = 90

upgrades : List(Str)
upgrades = ["wand", "whip", "garlic", "heart", "magnet"]

## Bats, zombies and brutes: hit points, gem value, beats per step, glyph.
kind_hp : U64 -> I64
kind_hp = |kind| if kind == 2 { 6 } else if kind == 1 { 3 } else { 1 }

kind_gem : U64 -> U64
kind_gem = |kind| kind + 1

kind_pace : U64 -> U64
kind_pace = |kind| kind + 1

kind_glyph : U64 -> Str
kind_glyph = |kind| if kind == 2 { "B" } else if kind == 1 { "z" } else { "b" }

clamp : I64, I64, I64 -> I64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

sign : I64 -> I64
sign = |v| if v > 0 { 1 } else if v < 0 { -1 } else { 0 }

steps : I64, I64, I64, I64 -> I64
steps = |ax, ay, bx, by| I64.abs(ax - bx) + I64.abs(ay - by)

reach : I64, I64, I64, I64 -> I64
reach = |ax, ay, bx, by| {
    h = I64.abs(ax - bx)
    v = I64.abs(ay - by)
    if h > v { h } else { v }
}

Spot : { x : I64, y : I64 }

## One step toward the target along the longer gap, sideways first on a tie.
toward : I64, I64, I64, I64 -> Spot
toward = |x, y, tx, ty| {
    gx = tx - x
    gy = ty - y
    if gx == 0 and gy == 0 {
        { x, y }
    } else if I64.abs(gx) >= I64.abs(gy) {
        { x: x + sign(gx), y }
    } else {
        { x, y: y + sign(gy) }
    }
}

start : U64 -> Model
start = |seed| {
    s = seed % seed_count
    {
        difficulty: "normal",
        refused_caps: [],
        seed: s, rng: Rng.initialize(s + 1), beat: 0, hp: 10, max_hp: 10, level: 1, xp: 0, kills: 0,
        px: 12, py: 6, dx: 0, dy: 0, wand: 1, whip: 0, garlic: 0, magnet: 2,
        enemies: [], gems: [], offer: [], phase: "in_progress", path: "", event: "",
    }
}

init : U64 -> Model
init = |seed| start(seed)

## ---- arcade meta: hint debt and difficulty tier, derived from the tape ----

hint_price : U64
hint_price = 50

debt_cap : U64
debt_cap = 300

count_byte : Model, U8 -> U64
count_byte = |m, byte| List.len(List.keep_if(Str.to_utf8(m.path), |b| b == byte))

hints_used : Model -> U64
hints_used = |m| count_byte(m, 104)

debt : Model -> U64
debt = |m| if hints_used(m) * hint_price > debt_cap { debt_cap } else { hints_used(m) * hint_price }

tier_up : Model -> U64
tier_up = |m| count_byte(m, 43)

tier_down : Model -> U64
tier_down = |m| count_byte(m, 45)

tier : Model -> I64
tier = |m| U64.to_i64_wrap(tier_up(m)) - U64.to_i64_wrap(tier_down(m))

tier_pos : Model -> U64
tier_pos = |m| if tier_up(m) > tier_down(m) { tier_up(m) - tier_down(m) } else { 0 }

tier_neg : Model -> U64
tier_neg = |m| if tier_down(m) > tier_up(m) { tier_down(m) - tier_up(m) } else { 0 }

tier_label : Model -> Str
tier_label = |m| if tier(m) > 0 { "+${tier(m).to_str()}" } else { tier(m).to_str() }

## The beat clock starts on the first walk/stop key, not on hint/pause/meta.
started : Model -> Bool
started = |m| List.any(Str.to_utf8(m.path), |b| b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 46)

## ---- the horde -----------------------------------------------------------------

gap : Model, U64 -> U64
gap = |m, beat| {
    base = if beat / 80 >= 5 { 1 } else { 6 - beat / 80 }
    if tier_pos(m) > 0 {
        if base > tier_pos(m) { base - tier_pos(m) } else { 1 }
    } else if base + tier_neg(m) > 8 {
        8
    } else {
        base + tier_neg(m)
    }
}

swarm : Model, U64 -> U64
swarm = |m, beat| {
    base = 1 + beat / 160
    raw = if tier_pos(m) >= 2 { base + 1 } else if tier_neg(m) >= 2 and base > 1 { base - 1 } else { base }
    if raw > 8 { 8 } else { raw }
}

## Draw one monster at an edge cell; none lands on the player.
spawn_one : Model, U64 -> Model
spawn_one = |m, beat| {
    rng = Rng.step(m.rng)
    r = rng / 256
    pos = r / 4
    k = rng / 65536
    zombie_at = if tier_pos(m) > 0 { 120 - 20 * tier_pos(m) } else { 120 + 20 * tier_neg(m) }
    brute_at = if tier_pos(m) > 0 { 300 - 30 * tier_pos(m) } else { 300 + 30 * tier_neg(m) }
    kind = if beat >= brute_at and k % 5 == 0 { 2 } else if beat >= zombie_at and k % 3 == 0 { 1 } else { 0 }
    across = U64.to_i64_wrap(pos % 24)
    down = U64.to_i64_wrap(pos % 12)
    edge = r % 4
    spot = if edge == 0 { { x: across, y: 0 } } else if edge == 1 { { x: across, y: height - 1 } } else if edge == 2 { { x: 0, y: down } } else { { x: width - 1, y: down } }
    if spot.x == m.px and spot.y == m.py {
        { ..m, rng }
    } else {
        { ..m, rng, enemies: List.append(m.enemies, { x: spot.x, y: spot.y, hp: kind_hp(kind), kind }) }
    }
}

spawn : Model, U64 -> Model
spawn = |m, beat| if beat % gap(m, beat) == 0 { List.fold(RocList.indices(swarm(m, beat)), m, |acc, _| spawn_one(acc, beat)) } else { m }

Stride : { foes : List(Foe), hp : U64 }

## Monsters on their pace step at the player; one that arrives bites and goes.
march : Model, U64 -> Model
march = |m, beat| {
    went = List.fold(m.enemies, { foes: [], hp: m.hp }, |acc, e|
        if beat % kind_pace(e.kind) == 0 {
            next = toward(e.x, e.y, m.px, m.py)
            if next.x == m.px and next.y == m.py {
                { ..acc, hp: if acc.hp > 0 { acc.hp - 1 } else { 0 } }
            } else {
                { ..acc, foes: List.append(acc.foes, { ..e, x: next.x, y: next.y }) }
            }
        } else {
            { ..acc, foes: List.append(acc.foes, e) }
        })
    { ..m, enemies: went.foes, hp: went.hp }
}

## The slain leave gems where they fell.
reap : Model -> Model
reap = |m| List.fold(m.enemies, { ..m, enemies: [] }, |acc, e|
    if e.hp <= 0 {
        { ..acc, gems: List.append(acc.gems, { x: e.x, y: e.y, v: kind_gem(e.kind) }), kills: acc.kills + 1 }
    } else {
        { ..acc, enemies: List.append(acc.enemies, e) }
    })

Aim : { best : I64, at : U64, found : Bool }

wand : Model, U64 -> Model
wand = |m, beat| {
    lvl = m.wand
    every = if lvl >= 3 { 1 } else { 4 - lvl }
    if lvl == 0 or beat % every != 0 {
        m
    } else {
        aim = List.fold_with_index(m.enemies, { best: 0, at: 0, found: Bool.False }, |acc, e, i| {
            d = steps(e.x, e.y, m.px, m.py)
            if d <= 6 and (!acc.found or d < acc.best) { { best: d, at: i, found: Bool.True } } else { acc }
        })
        if aim.found {
            hurt = 1 + U64.to_i64_wrap(lvl / 2)
            reap({ ..m, enemies: List.map_with_index(m.enemies, |e, i| if i == aim.at { { ..e, hp: e.hp - hurt } } else { e }) })
        } else {
            m
        }
    }
}

whip : Model, U64 -> Model
whip = |m, beat|
    if m.whip == 0 or beat % 3 != 0 {
        m
    } else {
        hurt = U64.to_i64_wrap(m.whip)
        reap({ ..m, enemies: List.map(m.enemies, |e| if reach(e.x, e.y, m.px, m.py) <= 1 { { ..e, hp: e.hp - hurt } } else { e }) })
    }

garlic : Model, U64 -> Model
garlic = |m, beat|
    if m.garlic == 0 or beat % 2 != 0 {
        m
    } else {
        ring = U64.to_i64_wrap(m.garlic)
        reap({ ..m, enemies: List.map(m.enemies, |e| if steps(e.x, e.y, m.px, m.py) <= ring { { ..e, hp: e.hp - 1 } } else { e }) })
    }

## Gems in the magnet's reach roll one cell closer; those that reach you count.
gather : Model -> Model
gather = |m| {
    pull = U64.to_i64_wrap(m.magnet)
    List.fold(m.gems, { ..m, gems: [] }, |acc, g| {
        spot = if steps(g.x, g.y, m.px, m.py) <= pull { toward(g.x, g.y, m.px, m.py) } else { { x: g.x, y: g.y } }
        if spot.x == m.px and spot.y == m.py {
            { ..acc, xp: acc.xp + g.v }
        } else {
            { ..acc, gems: List.append(acc.gems, { ..g, x: spot.x, y: spot.y }) }
        }
    })
}

## ---- level ups -------------------------------------------------------------------

open_upgrade : Model, Str -> Bool
open_upgrade = |m, name|
    if name == "wand" { m.wand < 5 }
    else if name == "whip" { m.whip < 5 }
    else if name == "garlic" { m.garlic < 5 }
    else if name == "magnet" { m.magnet < 6 }
    else { Bool.True }

swap : List(Str), U64, U64 -> List(Str)
swap = |items, i, j| {
    a = List.get(items, i) ?? ""
    b = List.get(items, j) ?? ""
    when_set(when_set(items, i, b), j, a)
}

when_set : List(Str), U64, Str -> List(Str)
when_set = |items, index, value|
    match List.set(items, index, value) {
        Ok(updated) => updated
        Err(_) => items
    }

## Up to three distinct upgrades: the front of a partial Fisher-Yates shuffle.
draw_offer : Model -> Model
draw_offer = |m| {
    avail = List.keep_if(upgrades, |u| open_upgrade(m, u))
    n = List.len(avail)
    picks = if n < 3 { n } else { 3 }
    drawn = List.fold(RocList.indices(picks), { rng: m.rng, items: avail }, |acc, i| {
        rng = Rng.step(acc.rng)
        j = i + (rng / 256) % (n - i)
        { rng, items: swap(acc.items, i, j) }
    })
    { ..m, rng: drawn.rng, offer: List.take_first(drawn.items, picks) }
}

take : Model, Str -> Model
take = |m, name|
    if name == "wand" { { ..m, wand: m.wand + 1 } }
    else if name == "whip" { { ..m, whip: m.whip + 1 } }
    else if name == "garlic" { { ..m, garlic: m.garlic + 1 } }
    else if name == "magnet" { { ..m, magnet: m.magnet + 1 } }
    else { { ..m, max_hp: m.max_hp + 3, hp: if m.hp + 3 > m.max_hp + 3 { m.max_hp + 3 } else { m.hp + 3 } } }

## ---- play ----------------------------------------------------------------------

tick : Model -> Model
tick = |m| {
    beat = m.beat + 1
    moved = { ..m, beat, path: "${m.path}.", event: "", px: clamp(m.px + m.dx, 0, width - 1), py: clamp(m.py + m.dy, 0, height - 1) }
    fought = gather(garlic(whip(wand(march(spawn(moved, beat), beat), beat), beat), beat))
    need = 5 * fought.level
    if fought.hp == 0 {
        { ..fought, phase: "lost", event: "The horde overran you." }
    } else {
        leveled = if fought.xp >= need { draw_offer({ ..fought, xp: fought.xp - need, level: fought.level + 1, event: "Level up!" }) } else { fought }
        if beat >= goal and beat % goal == 0 and List.is_empty(leveled.offer) {
            cycle = beat / goal + 1
            { ..leveled, event: "MILESTONE! Beat ${beat.to_str()} outlasted - Horde Overclock C${cycle.to_str()}!" }
        } else {
            leveled
        }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", event: "Out of moves." } } else { m }

walk : Model, I64, I64, Str -> Model
walk = |m, dx, dy, key| capped({ ..m, dx, dy, path: "${m.path}${key}", event: if key == "x" { "NOTICE: stopped." } else { "NOTICE: heading ${key}." } })

## Invalid input: ERROR feedback only, zero game-state/path change (not taped).
err : Model, Str -> Model
err = |m, msg| { ..m, event: "ERROR: ${msg}" }

pick : Model, Str -> Model
pick = |m, key| {
    n = U64.from_str(key) ?? 0
    if List.len(m.offer) == 0 {
        err(m, "no upgrade on offer; walk with w/a/s/d, x stops.")
    } else if n == 0 {
        err(m, "pick 1, 2 or 3.")
    } else {
        match List.get(m.offer, n - 1) {
            Ok(name) => capped({ ..take(m, name), offer: [], path: "${m.path}${key}", event: "NOTICE: took the ${name}." })
            Err(_) => err(m, "that upgrade is not on offer; pick ${offer_line(m)}.")
        }
    }
}


Near : { best : I64, dx : I64, dy : I64, found : Bool }

## Priced advice: nearest foe and the heading away from it (or the offer).
## Tapes `h`; at the debt cap it is a loud ERROR with zero change, so a
## forged tape with a seventh `h` fails canonical restore outright.
hint : Model -> Model
hint = |m|
    if debt(m) >= debt_cap {
        err(m, "hint debt is capped at ${debt_cap.to_str()}; no more hints.")
    } else {
        owed = debt(m) + hint_price
        advice = if List.len(m.offer) > 0 {
            if m.hp <= 3 { "take the heart if offered (${offer_line(m)}), else a weapon." } else { "take a weapon (${offer_line(m)}); heart only when hurt." }
        } else {
            near = List.fold(m.enemies, { best: 0, dx: 0, dy: 0, found: Bool.False }, |acc, e| {
                d = steps(e.x, e.y, m.px, m.py)
                if !acc.found or d < acc.best { { best: d, dx: e.x - m.px, dy: e.y - m.py, found: Bool.True } } else { acc }
            })
            if near.found {
                away = if I64.abs(near.dx) >= I64.abs(near.dy) { if near.dx > 0 { "a" } else { "d" } } else if near.dy > 0 { "w" } else { "s" }
                "nearest foe ${near.best.to_str()} steps away; head ${away} and keep kiting through gems."
            } else if List.len(m.gems) > 0 {
                "no foe close; sweep the gems (*) before the next spawn wave."
            } else {
                "stay near the centre, keep moving, and let the wand work; zombies at 120, brutes at 300."
            }
        }
        capped({ ..m, path: "${m.path}h", event: "HINT: ${advice} Debt ${owed.to_str()}/${debt_cap.to_str()} off your score." })
    }

## Forfeit: a loss on the record, debt kept, no win bonus.
quit : Model -> Model
quit = |m|
    if !started(m) {
        err(m, "nothing to forfeit yet; w/a/s/d or x starts the run.")
    } else {
        { ..m, path: "${m.path}q", phase: "lost", event: "Forfeited." }
    }

## A fresh run carrying debt (`h`s) and a tier (`+`/`-`s), built by replaying
## the prefix so restore(snapshot(carried)) is the same model exactly.
carry : U64, U64, I64 -> Model
carry = |seed, hints, new_tier| {
    marks = if new_tier >= 3 { "+++" } else if new_tier == 2 { "++" } else if new_tier == 1 { "+" } else if new_tier == -1 { "-" } else if new_tier <= -2 { "--" } else { "" }
    play(start(seed), "${Str.join_with(List.repeat("h", hints), "")}${marks}")
}

## Reset: same seed, same tier, debt kept. Next: seed+1, win escalates,
## a 60+ beat loss eases (an instant quit/reset cannot farm ease).
restart : Model -> Model
restart = |m| carry(m.seed, hints_used(m), tier(m))

advance : Model -> Model
advance = |m| {
    shift = if m.phase == "won" or m.beat >= goal { 1 } else if m.beat >= 60 { -1 } else { 0 }
    raw = tier(m) + shift
    clamped = if raw > 3 { 3 } else if raw < -2 { -2 } else { raw }
    carry(m.seed + 1, hints_used(m), clamped)
}

## Arrow escapes, direction words and space map onto the tape keys, so
## buttons/keyboard/text all record identically. Pause is tape parity:
## an odd count of p in the path means paused (snapshot-safe, no field).
canon : Str -> Str
canon = |key|
    if key == "W" { "w" }
    else if key == "A" { "a" }
    else if key == "S" { "s" }
    else if key == "D" { "d" }
    else if key == "X" { "x" }
    else if key == "P" { "p" }
    else if key == "up" or key == "\u(1b)[A" { "w" }
    else if key == "left" or key == "\u(1b)[D" { "a" }
    else if key == "down" or key == "\u(1b)[B" { "s" }
    else if key == "right" or key == "\u(1b)[C" { "d" }
    else if key == " " or key == "space" { "x" }
    else { key }

paused : Model -> Bool
paused = |m| List.len(List.keep_if(Str.to_utf8(m.path), |b| b == 112)) % 2 == 1

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
        }
    } else {
        match id_parse_diff_cmd(ev) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps, difficulty: m.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    key = canon(raw)
    if key == "reset" { restart(m) }
    else if key == "help" { { ..m, event: "NOTICE: GOAL survive ${goal.to_str()} beats. w/a/s/d walk, x stop, p pause, 1/2/3 take an upgrade, hint costs ${hint_price.to_str()} score debt (cap ${debt_cap.to_str()}, kept on reset), quit forfeits, reset restarts this seed." } }
    else if key == "next" and (m.phase != "in_progress" or m.beat >= goal) { advance(m) }
    else if key == "next" { err(m, "next is only after the run ends; reset restarts this seed.") }
    else if m.phase != "in_progress" { err(m, "run over; type next for a new seed or reset to retry this seed.") }
    else if key == "hint" { hint(m) }
    else if key == "quit" { quit(m) }
    else if List.len(m.offer) > 0 and !(key == "1" or key == "2" or key == "3") { err(m, "level up paused the horde; pick ${offer_line(m)}.") }
    else if key == "p" or key == "pause" { capped({ ..m, path: "${m.path}p", event: if paused(m) { "NOTICE: resumed." } else { "NOTICE: paused." } }) }
    else if paused(m) { err(m, "paused; p resumes, reset restarts.") }
    else if RocCap.is_beat(key) { if !started(m) { err(m, "press w/a/s/d or x to start the beat clock.") } else { capped(tick(m)) } }
    else if key == "w" { walk(m, 0, -1, key) }
    else if key == "s" { walk(m, 0, 1, key) }
    else if key == "a" { walk(m, -1, 0, key) }
    else if key == "d" { walk(m, 1, 0, key) }
    else if key == "x" or key == "stop" { walk(m, 0, 0, "x") }
    else if key == "1" or key == "2" or key == "3" { pick(m, key) }
    else { err(m, "unknown command; type help.") }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress" and List.len(m.offer) == 0 and !(paused(m)), 250)

## ---- view ----------------------------------------------------------------------

square : Model, I64, I64 -> Str
square = |m, row, col|
    if m.px == col and m.py == row {
        if m.phase == "lost" { "X" } else { "@" }
    } else {
        match List.first(List.keep_if(m.enemies, |e| e.x == col and e.y == row)) {
            Ok(e) => kind_glyph(e.kind)
            Err(_) => if List.any(m.gems, |g| g.x == col and g.y == row) { "*" } else { "." }
        }
    }

board_rows : Model -> List(Str)
board_rows = |m| List.map(RocList.indices(12), |r| Str.join_with(List.map(RocList.indices(24), |c| square(m, U64.to_i64_wrap(r), U64.to_i64_wrap(c))), ""))

offer_line : Model -> Str
offer_line = |m| Str.join_with(List.map_with_index(m.offer, |name, i| "${(i + 1).to_str()} ${name}"), "  ")

## Kills and survival, plus a win bonus scaled by remaining HP and a tier
## bonus for escalated runs, minus hint debt (never below zero).
points : Model -> U64
points = |m| {
    milestones = (m.beat / goal) * 500
    hp_bonus = if m.phase == "won" or m.beat >= goal { m.hp * 20 } else { 0 }
    gross = m.kills * 10 + m.beat + milestones + hp_bonus + tier_pos(m) * 250
    if gross > debt(m) { gross - debt(m) } else { 0 }
}

grade : Model -> Str
grade = |m| {
    pts = points(m)
    if pts >= 5500 { "S" } else if pts >= 4500 { "A" } else if pts >= 3500 { "B" } else if pts >= 2500 { "C" } else if pts >= 1500 { "D" } else { "F" }
}

hint_button : Model -> Str
hint_button = |m| if debt(m) >= debt_cap { "" } else { " [hint]" }

buttons : Model -> Str
buttons = |m|
    if m.phase != "in_progress" { "Buttons: [next] [reset] [help]" }
    else if List.len(m.offer) == 1 { "Buttons: [1]${hint_button(m)} [quit] [reset] [help]" }
    else if List.len(m.offer) == 2 { "Buttons: [1] [2]${hint_button(m)} [quit] [reset] [help]" }
    else if List.len(m.offer) >= 3 { "Buttons: [1] [2] [3]${hint_button(m)} [quit] [reset] [help]" }
    else if paused(m) and started(m) { "Buttons: [p]${hint_button(m)} [quit] [reset] [help]" }
    else if paused(m) { "Buttons: [p]${hint_button(m)} [reset] [help]" }
    else if started(m) { "Buttons: [w] [a] [s] [d] [x] [p]${hint_button(m)} [quit] [reset] [help]" }
    else { "Buttons: [w] [a] [s] [d] [x] [p]${hint_button(m)} [reset] [help]" }

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if Str.starts_with(m.event, "ERROR") { m.event }
    else if m.phase == "won" { "YOU WIN - you outlasted the horde! Grade ${grade(m)}, score ${points(m).to_str()}. next or reset." }
    else if m.phase == "lost" and m.event == "Out of moves." { "GAME OVER - out of moves. Grade ${grade(m)}, score ${points(m).to_str()}. next or reset." }
    else if m.phase == "lost" and m.event == "Forfeited." { "GAME OVER - forfeited. Grade ${grade(m)}, score ${points(m).to_str()}. next or reset." }
    else if m.phase == "lost" { "GAME OVER - the horde overran you. Grade ${grade(m)}, score ${points(m).to_str()}. next or reset." }
    else if Str.starts_with(m.event, "MILESTONE") { m.event }
    else if Str.starts_with(m.event, "HINT") { m.event }
    else if Str.starts_with(m.event, "NOTICE: GOAL") { m.event }
    else if paused(m) { "PAUSED. p resumes." }
    else if List.len(m.offer) > 0 { "Level up! Pick: ${offer_line(m)}" }
    else if m.hp <= 3 { "DANGER: HP low - keep away from the horde!" }
    else if List.len(m.enemies) >= 15 { "DANGER: ${List.len(m.enemies).to_str()} foes closing in - keep moving!" }
    else if m.event != "" { m.event }
    else if !started(m) { "w a s d walk, x stops. Your weapons fire on their own. Last ${goal.to_str()} beats." }
    else { "Keep moving and gather the gems." }

view : Model -> Str
view = |m| {
    head = "HORDE SURVIVAL  Beat ${m.beat.to_str()} of ${goal.to_str()}  HP ${m.hp.to_str()}/${m.max_hp.to_str()}  Level ${m.level.to_str()}  XP ${m.xp.to_str()}/${(5 * m.level).to_str()}  Kills ${m.kills.to_str()}"
    gear = "Wand ${m.wand.to_str()}  Whip ${m.whip.to_str()}  Garlic ${m.garlic.to_str()}  Magnet ${m.magnet.to_str()}  Foes ${List.len(m.enemies).to_str()}"
    zombie_at = if tier_pos(m) > 0 { 120 - 20 * tier_pos(m) } else { 120 + 20 * tier_neg(m) }
    brute_at = if tier_pos(m) > 0 { 300 - 30 * tier_pos(m) } else { 300 + 30 * tier_neg(m) }
    kinds = if m.beat >= brute_at { "bats+zombies+brutes" } else if m.beat >= zombie_at { "bats+zombies (brutes at ${brute_at.to_str()})" } else { "bats (zombies at ${zombie_at.to_str()}, brutes at ${brute_at.to_str()})" }
    goal_line = "GOAL: survive ${goal.to_str()} beats; quit forfeits, hint costs ${hint_price.to_str()} debt."
    danger_line = "DANGER: tier ${tier_label(m)} - ${swarm(m, m.beat).to_str()} foe(s) every ${gap(m, m.beat).to_str()} beat(s), ${kinds}; a bite costs 1 HP."
    score_line = "SCORE: ${points(m).to_str()}  GRADE: ${grade(m)}  Debt ${debt(m).to_str()}/${debt_cap.to_str()}  Tier ${tier_label(m)}"
    controls_line = "Controls: w/a/s/d walk, x stop, p pause, 1/2/3 upgrade, hint, quit, reset"
    "${head}\n${goal_line}\n${danger_line}\n${Str.join_with(board_rows(m), "\n")}\n${gear}\n${score_line}\n${notice(m)}\n${buttons(m)}\n${controls_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

quoted : Str -> Str
quoted = |s| "\"${s}\""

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
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"horde-survival\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Horde Survival ${m.phase} at beat ${m.beat.to_str()}, ${m.kills.to_str()} kills\"}"
    board = Str.join_with(List.map(board_rows(m), quoted), ",")
    offer = Str.join_with(List.map(m.offer, quoted), ",")
    gear = "\"wand\":${m.wand.to_str()},\"whip\":${m.whip.to_str()},\"garlic\":${m.garlic.to_str()},\"magnet\":${m.magnet.to_str()}"
    "{\"seat\":1,\"humans\":1,\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"beat\":${m.beat.to_str()},\"hp\":${m.hp.to_str()},\"max_hp\":${m.max_hp.to_str()},\"level\":${m.level.to_str()},\"xp\":${m.xp.to_str()},\"kills\":${m.kills.to_str()},${gear},\"grade\":\"${grade(m)}\",\"debt\":${debt(m).to_str()},\"hints\":${hints_used(m).to_str()},\"tier\":${tier(m).to_str()},\"offer\":[${offer}],\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick; `h`/`q` are hint/quit, and `+`/`-`
## are difficulty-tier prefix marks. Typed `h`/`q`/`+`/`-` are junk ERRORs:
## the marks are only reachable through reset/next carry or a snapshot, and
## restore bounds them (same-sign prefix, at most +3/-2, before the run
## starts) or canonical equality rejects the whole save.
step_key : Model, Str -> Model
step_key = |m, key|
    if key == "." { update(m, 1, "tick") }
    else if key == "h" { update(m, 1, "hint") }
    else if key == "q" { update(m, 1, "quit") }
    else if key == "+" or key == "-" { mark(m, key) }
    else { update(m, 1, key) }

mark : Model, Str -> Model
mark = |m, key| {
    prefix_only = List.all(Str.to_utf8(m.path), |b| b == 104 or b == 43 or b == 45)
    same_sign = if key == "+" { tier_down(m) == 0 and tier_up(m) < 3 } else { tier_up(m) == 0 and tier_down(m) < 2 }
    if prefix_only and same_sign and m.phase == "in_progress" {
        marked = { ..m, path: "${m.path}${key}", event: "" }
        { ..marked, event: "NOTICE: difficulty tier ${tier_label(marked)} for this run." }
    } else {
        err(m, "unknown command; type help.")
    }
}

# The header holds the seed; the tape holds every accepted input, so restore
# rebuilds the whole run.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| Tape.write_seed("HS1", m.seed, m.path)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| Tape.replay_seed(text, "HS1", { seeds: seed_count, budget: max_path }, start, step_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 5: a full run to beat 480 with 449 kills and every weapon at level 5.
route_five : Str
route_five = "x...................w..s...x.......s..w..s.w..2x..........................................................................................................................s..x.................d.a..w...x.1.d.w.d.x.....................................................................s..2.x.....d.x.1..................s..x..................................a.s.a.x.w.a.w.x.2w..d.s.d..w.x..w..1s.x.d.w.x....a.w..a.w.1x.........a.w.a.w...d.3w.s.x....w.....a.w..2d.w........s.x.s.x..a..s.x.....d.a.d.x.2..s.d.x..............d.x.3.w.x...s.x.w.a.w.x.2s.x.a.x.s.x...........s.d.x.2.a..w.d.x.....a.w..s.x.2s...."

## Seed 0: standing still, always taking the first offer, falls at beat 220.
idle_zero : Str
idle_zero = "x...............................................................................................................................................................................1............................................."

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

foe : I64, I64, I64, U64 -> Foe
foe = |x, y, hp, kind| { x, y, hp, kind }

expect {
    out = play(init(5), route_five)
    out.phase == "in_progress" and out.beat == 480 and out.hp == 7 and out.level == 15 and out.kills == 449
    and out.wand == 5 and out.whip == 5 and out.garlic == 5 and out.magnet == 2
    and restore(snapshot(out)) == out and Str.contains(view(out), "MILESTONE! Beat 480 outlasted")
}
expect {
    idle = play(init(0), idle_zero)
    idle.phase == "lost" and idle.beat == 220 and idle.kills == 39 and idle.level == 2 and idle.max_hp == 13 and idle.hp == 0
    and Str.contains(view(idle), "GAME OVER") and Str.contains(view(idle), "Grade F") and restore(snapshot(idle)) == idle
}

# Beats wait for the first key; walking stops at the wall.
expect play(init(0), "....").beat == 0 and play(init(0), "....").path == "" and Str.contains(view(play(init(0), ".")), "ERROR") and init(0).rng == 1 and init(95) == init(5)
expect {
    walked = play(init(0), "d..")
    walked.px == 14 and walked.py == 6 and walked.beat == 2
}
expect {
    up = play(init(0), "w${dots(12)}")
    up.px == 12 and up.py == 0 and up.kills == 1 and up.enemies == [foe(20, 0, 1, 0)] and up.gems == [{ x: 15, y: 0, v: 1 }]
}

# The first bat spawns on beat 6 from the shared stream and the wand drops it.
expect {
    first = play(init(0), "x${dots(10)}")
    first.rng == Rng.step(1) and first.kills == 1 and first.enemies == [] and first.gems == [{ x: 15, y: 3, v: 1 }]
}

# A monster that reaches you bites for 1 and is gone.
expect {
    bit = tick({ ..init(0), beat: 1, enemies: [foe(13, 6, 1, 0), foe(12, 4, 3, 1)] })
    bit.hp == 9 and bit.enemies == [foe(12, 5, 3, 1)] and bit.kills == 0
}

# Whip and garlic on beat 6: a zombie and a bat fall, their gems roll in.
expect {
    hit = tick({ ..init(0), beat: 5, wand: 0, whip: 2, garlic: 2, enemies: [foe(14, 7, 3, 1), foe(12, 9, 1, 0), foe(0, 0, 6, 2)] })
    hit.kills == 2 and hit.enemies == [foe(1, 0, 6, 2), foe(16, 1, 1, 0)] and hit.gems == [{ x: 12, y: 7, v: 2 }, { x: 12, y: 7, v: 1 }]
}

# Level ups pause the beat and offer up to three open upgrades.
expect {
    up = tick({ ..init(0), xp: 4, gems: [{ x: 13, y: 6, v: 1 }] })
    up.level == 2 and up.xp == 0 and up.offer == ["whip", "wand", "heart"] and update(up, 1, "tick").path == up.path and Str.contains(view(update(up, 1, "tick")), "ERROR")
    and (wants(up) == "{}") and Str.contains(view(up), "1 whip  2 wand  3 heart")
}
expect draw_offer({ ..init(0), wand: 5, whip: 5, garlic: 5 }).offer == ["heart", "magnet"]
expect draw_offer({ ..init(0), wand: 5, whip: 5, garlic: 5, magnet: 6 }).offer == ["heart"]
expect {
    up = tick({ ..init(0), xp: 4, gems: [{ x: 13, y: 6, v: 1 }] })
    took = update(up, 1, "1")
    took.whip == 1 and took.offer == [] and update(up, 1, "4").offer == up.offer and Str.contains(view(update(up, 1, "4")), "ERROR") and Str.contains(view(update(up, 1, "w")), "ERROR") and update(up, 1, "w").path == up.path
    and update({ ..up, hp: 9 }, 1, "3").hp == 12 and update({ ..up, hp: 9 }, 1, "3").max_hp == 13
}

expect {
    out = play(init(5), route_five)
    after = update(out, 1, "d")
    after.phase == "in_progress" and after.beat == 480 and update(out, 1, "reset") == init(5) and
    Str.contains(view(out), "MILESTONE") and grade(out) == "S"
}
expect restore(snapshot(play(init(7), "dd.w..x."))) == play(init(7), "dd.w..x.")
expect restore("${snapshot(play(init(0), "d."))}z") == init(0)
expect restore("HS1") == init(0) and restore("HS100d.") == init(0) and restore("bad") == init(0) and restore("HS199") == init(89)
expect Str.contains(records(play(init(5), route_five)), "\"outcome\":\"in_progress\"") and Str.contains(records(init(0)), "\"board\":[\"")
expect Str.contains(wants(play(init(0), "d")), "time.tick:250") and !Str.contains(wants(init(0)), "time.tick")

expect update(init(0), 1, "\u(1b)[C") == update(init(0), 1, "d") and update(init(0), 1, " ") == update(init(0), 1, "x")
expect {
    held = play(init(0), "dp")
    paused(held) and update(held, 1, "tick").beat == held.beat and Str.contains(view(update(held, 1, "tick")), "ERROR") and Str.contains(view(held), "Buttons: [p] [hint] [quit] [reset] [help]") and !(paused(play(held, "p"))) and restore(snapshot(held)) == held
}
expect {
    idle = play(init(0), idle_zero)
    tier(update(idle, 1, "next")) == -1 and Str.contains(view(idle), "Buttons: [next] [reset] [help]") and Str.contains(view(init(0)), "Buttons: [w] [a] [s] [d] [x] [p] [hint] [reset] [help]") and Str.contains(view(init(0)), "GOAL: survive 480 beats") and Str.contains(view({ ..init(0), hp: 2, path: "d" }), "DANGER")
}

# Arcade pass: button-label-only routes (w/a/s/d/x/1/2/3; dots are host beats)
# survive endlessly past beat 480 or lose to completion; invalid input errors with zero game change.
expect {
    out = play(init(5), route_five)
    idle = play(init(0), idle_zero)
    out.phase == "in_progress" and out.beat == 480 and idle.phase == "lost"
    and Str.contains(records(out), "\"grade\":\"S\"") and Str.contains(records(idle), "\"grade\":\"F\"")
}
expect {
    m = play(init(0), "d..")
    bad = update(m, 1, "jump")
    bad.path == m.path and bad.beat == m.beat and bad.hp == m.hp and bad.enemies == m.enemies
    and Str.contains(view(bad), "ERROR") and Str.contains(view(update(m, 1, "1")), "ERROR")
    and Str.contains(view(update(m, 1, "next")), "ERROR") and Str.contains(view(update(m, 1, "help")), "NOTICE: GOAL")
    and update(m, 1, "help").path == m.path and update(m, 1, "W") == update(m, 1, "w")
}
expect {
    up = tick({ ..init(0), xp: 4, gems: [{ x: 13, y: 6, v: 1 }] })
    Str.contains(view(up), "Buttons: [1] [2] [3] [hint] [quit] [reset] [help]")
    and update(up, 1, "p").path == up.path and Str.contains(view(update(up, 1, "p")), "ERROR")
}

# Second pass: hint debt is priced, capped, and survives reset/restore;
# it never starts the beat clock.
expect {
    hinted = update(init(0), 1, "hint")
    capped_hints = play(init(0), "hhhhhh")
    hinted.path == "h" and debt(hinted) == 50 and Str.contains(view(hinted), "HINT:")
    and update(hinted, 1, "tick").beat == 0 and update(hinted, 1, "tick").path == "h"
    and update(hinted, 1, "reset") == hinted and restore(snapshot(hinted)) == hinted
    and debt(capped_hints) == 300 and update(capped_hints, 1, "hint").path == capped_hints.path
    and Str.contains(view(update(capped_hints, 1, "hint")), "ERROR") and !Str.contains(view(capped_hints), "[hint]")
    and restore(snapshot(capped_hints)) == capped_hints
    and points({ ..init(0), kills: 10, path: "h" }) == 50
    and Str.contains(records(hinted), "\"debt\":50")
}

# Quit forfeits (a recorded loss, debt kept); typed tape marks are junk.
expect {
    m = play(init(0), "d..")
    gone = update(m, 1, "quit")
    gone.phase == "lost" and gone.path == "d..q" and Str.contains(view(gone), "GAME OVER - forfeited")
    and Str.contains(view(gone), "Buttons: [next] [reset] [help]") and restore(snapshot(gone)) == gone
    and update(gone, 1, "hint").path == gone.path and Str.contains(view(update(gone, 1, "hint")), "ERROR")
    and update(init(0), 1, "quit").path == "" and Str.contains(view(update(init(0), 1, "quit")), "ERROR")
    and update(m, 1, "q").path == m.path and update(m, 1, "h").path == m.path
    and update(m, 1, "+").path == m.path and update(m, 1, "-").path == m.path
    and Str.contains(view(update(m, 1, "q")), "ERROR")
    and update(gone, 1, "next") == start(1)
}

# Win escalates and a long loss eases on next; reset keeps tier and debt.
expect {
    out = play(init(5), route_five)
    idle = play(init(0), idle_zero)
    harder = update(out, 1, "next")
    easier = update(idle, 1, "next")
    tier(harder) == 1 and harder.seed == 6 and harder.path == "+" and gap(harder, 0) == 5
    and points(harder) == 250 and restore(snapshot(harder)) == harder
    and update(harder, 1, "reset") == harder
    and tier(easier) == -1 and easier.seed == 1 and easier.path == "-" and gap(easier, 0) == 7
    and restore(snapshot(easier)) == easier and Str.contains(view(easier), "DANGER: tier -1")
    and debt(update({ ..out, path: "${out.path}h" }, 1, "next")) == 50
    and tier(update({ ..out, path: "${out.path}h" }, 1, "next")) == 1
}

# Legacy snapshots are byte-identical with no meta; forged marks are bounded.
expect {
    snapshot(init(0)) == "HS110" and snapshot(play(init(0), "d.")) == "HS110d."
    and restore("HS110d.") == play(init(0), "d.")
    and restore("HS110----") == init(0) and restore("HS110++++") == init(0)
    and restore("HS110hhhhhhh") == init(0) and restore("HS110q") == init(0)
    and restore("HS110+-") == init(0) and restore("HS110d+") == init(0)
    and tier(restore("HS110h-")) == -1 and debt(restore("HS110h-")) == 50
}

# Pause/resume alone never starts the clock; rows and score lines are verbatim.
expect {
    pp = play(init(0), "pp")
    active = play(init(0), "d..")
    !Str.contains(wants(pp), "time.tick") and update(pp, 1, "tick").beat == 0
    and Str.contains(view(active), "Buttons: [w] [a] [s] [d] [x] [p] [hint] [quit] [reset] [help]")
    and Str.contains(view(active), "SCORE: ") and Str.contains(view(active), "GRADE: ")
    and Str.contains(view(active), "GOAL: survive 480 beats") and Str.contains(view(active), "DANGER: tier 0")
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:150 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:150\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
