app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Lantern Trail. One plain-language order installs a shift of Loomdeep
# instructions, then runs the existing worker VM and its seasonal upkeep.
Model : {
    hall : Game.Hall, seed : U64, day : U64, stage : U64, region : U64,
    start : U64, goal : U64, since : U64, next : U64, find : U64,
    falls : U64, medals : U64, relics : List(U64), streak : U64, best : U64,
}

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |seed| {
    h = (Game.rules.start)(Game.rules.builder)
    {
        hall: { ..h, ore: 9 }, seed: seed % 2147483647, day: 0, stage: 1, region: 0,
        start: 0, goal: 3, since: 0, next: 1, find: 0, falls: 0, medals: 0,
        relics: List.repeat(0, 15), streak: 0, best: 0,
    }
}

roll : U64 -> U64
roll = |v| (v * 48271 + 31) % 2147483647

cap : U64, U64 -> U64
cap = |n, limit| if n > limit { limit } else { n }

sub : U64, U64 -> U64
sub = |n, fee| if n > fee { n - fee } else { 0 }

fee : Game.Hall -> U64
fee = |h| if h.depth < 3 { 6 } else { 9 }

due : Game.Hall -> U64
due = |h| if h.works == 0 { 6 } else if h.works == 1 { 18 } else { 36 }

# A permanent work turns the interpreter's V instruction into an upgrade.
available : Model, Str -> Bool
available = |m, order| {
    h = m.hall
    if h.depth == m.goal { order == "left" or order == "right" }
    else if m.find > 0 { order == "take" or order == "share" }
    else if order == "dig" { h.ore >= fee(h) }
    else if order == "delve" { h.depth >= 3 and m.goal - h.depth >= 2 and h.ore >= 18 and h.hp > 3 }
    else if order == "mend" { h.ore >= 3 and h.hp < 20 }
    else if order == "build" { h.works < 3 and h.depth >= due(h) and h.ore >= 10 and h.food >= 10 }
    else { order == "mine" or order == "farm" }
}

# Slots 0, 6 and 3 are the workers' starting cells. Dig pairs a
# builder with a miner. A double descent trades safety for speed.
shift : Str -> Str
shift = |order|
    if order == "dig" { "BNNNNNMNNNNN" }
    else if order == "delve" { "BNNNNNBNNNNN" }
    else if order == "farm" { "FNNFNNFNNNNN" }
    else if order == "mine" { "MNNMNNMNNNNN" }
    else if order == "build" { "VNNNNNMNNNNN" }
    else { "GNNNNNFNNNNN" }

rescue : Game.Hall -> Game.Hall
rescue = |h| { ..h, food: 14, ore: 9, hp: 14 }

# A setback costs the current streak. No lost floors, erased village
# works or unwinnable positions, even if a player ignores hunger.
survive : Model, Game.Hall -> Model
survive = |m, h| if h.hp == 0 {
    { ..m, hall: rescue(h), falls: m.falls + 1, streak: 0 }
} else { { ..m, hall: h } }

run : Model, Str -> Model
run = |m, order| {
    base = m.hall
    code = shift(order)
    h = { ..base, a: 0, b: 6, c: 3, plan: code, ram: code }
    own = (Game.rules.work)(h, h, m.day)
    tomorrow = m.day + 1
    worked = (Game.rules.commit)(own, own, tomorrow)
    meals = if m.region == 0 and order == "dig" { 1 }
        else if m.region == 3 and order == "farm" { 5 } else { 0 }
    metal = if m.region == 1 and order == "mine" { 3 } else { 0 }
    heal = if m.region == 4 and order == "mend" { 4 } else { 0 }
    risk = if order != "delve" { 0 } else if m.region == 2 { 1 } else { 3 }
    gained = {
        ..worked, food: cap(worked.food + meals, 48), ore: cap(worked.ore + metal, 48),
        hp: sub(cap(worked.hp + heal, 20), risk),
    }
    moved = survive({ ..m, day: tomorrow }, gained)
    if gained.depth >= m.next and gained.depth < m.goal {
        found = if m.stage == 1 { 1 } else { m.region * 3 + 1 + m.seed % 3 }
        { ..moved, find: found }
    } else { moved }
}

# A discovery is a free decision between a keepsake and supplies.
# The first rescue gives mine supplies, so the opening cannot stall.
discovery : Model, Str -> Model
discovery = |m, order| {
    h = m.hall
    s = roll(m.seed)
    progress = { ..m, find: 0, next: h.depth + 2 + s % 3, seed: s }
    if order == "take" {
        index = m.find - 1
        count = match List.get(m.relics, index) {
            Ok(v) => v
            Err(_) => 0
        }
        relics = match List.set(m.relics, index, count + 1) {
            Ok(xs) => xs
            Err(_) => m.relics
        }
        paid = if h.food >= 4 { { ..h, food: h.food - 4 } } else { { ..h, hp: sub(h.hp, 3) } }
        saved = if m.stage == 1 { { ..paid, ore: cap(paid.ore + 3, 48) } } else { paid }
        survive({ ..progress, relics: relics }, saved)
    } else {
        bonus = if m.find % 3 == 1 { { ..h, ore: cap(h.ore + 9, 48) } }
            else if m.find % 3 == 2 { { ..h, food: cap(h.food + 14, 48) } }
            else { { ..h, hp: cap(h.hp + 8, 20), ore: cap(h.ore + 3, 48) } }
        { ..progress, hall: bonus }
    }
}

# Never offer the current biome twice. The longer route is worth
# another medal. A par score is optional and never locks an exit.
route : Model, Str -> U64
route = |m, order| {
    a = m.seed % 4
    b = (a + 1 + roll(m.seed) % 3) % 4
    (m.region + 1 + (if order == "left" { a } else { b })) % 5
}

length : Model, Str -> U64
length = |m, order| {
    base = 4 + cap(m.stage / 3, 4) + roll(m.seed) % 3
    if order == "left" { base } else { base + 3 }
}

par : Model -> U64
par = |m| (m.goal - m.start) * 2 + 1

# Optional requests change which resources are worth bringing to the
# gate. A late or empty-handed crew can always leave.
request : Model -> U64
request = |m| if m.stage <= 2 { 0 } else { 1 + (m.stage * 3 + m.region) % 5 }

fulfilled : Model -> U64
fulfilled = |m| {
    h = m.hall
    task = request(m)
    if (task == 1 and h.food >= 18) or (task == 2 and h.ore >= 18)
        or (task == 3 and h.hp >= 18) or (task == 4 and h.food >= 12 and h.ore >= 12)
        or (task == 5 and m.day - m.since + 3 <= par(m)) { 1 } else { 0 }
}

reward : Model -> U64
reward = |m| {
    route_bonus = if m.goal - m.start >= 7 + cap((m.stage - 1) / 3, 4) { 1 } else { 0 }
    time_bonus = if m.day - m.since <= par(m) { 1 } else { 0 }
    1 + route_bonus + time_bonus + fulfilled(m)
}

travel : Model, Str -> Model
travel = |m, order| {
    h = m.hall
    s = roll(roll(m.seed))
    streak = m.streak + 1
    supply = { ..h, hp: cap(h.hp + 4, 20), food: cap(h.food + 4, 48) }
    {
        ..m, hall: supply, stage: m.stage + 1, region: route(m, order), seed: s,
        start: m.goal, goal: m.goal + length(m, order), since: m.day,
        next: m.goal + 1 + s % 3, medals: m.medals + reward(m),
        streak: streak, best: if streak > m.best { streak } else { m.best },
    }
}

update : Model, U64, Str -> Model
update = |m, pid, order|
    if pid != 1 or !available(m, order) { m }
    else if m.hall.depth == m.goal { travel(m, order) }
    else if m.find > 0 { discovery(m, order) }
    else { run(m, order) }

# No random draw occurs during presentation. The game itself computes
# previews by running each allowed action against an immutable copy.
preview : Model, Str -> Str
preview = |m, key| {
    next = update(m, 1, key)
    h = next.hall
    "\"${key}\":{\"depth\":${h.depth.to_str()},\"food\":${h.food.to_str()},\"ore\":${h.ore.to_str()},\"hp\":${h.hp.to_str()},\"region\":${next.region.to_str()},\"goal\":${next.goal.to_str()},\"falls\":${next.falls.to_str()}}"
}

choices : List(Str)
choices = ["dig", "mine", "farm", "mend", "delve", "build", "take", "share", "left", "right"]

counts : Model -> Str
counts = |m| Str.join_with(List.map(m.relics, |v| v.to_str()), ",")

records : Model -> Str
records = |m| {
    h = m.hall
    lines = List.fold(choices, [], |acc, key|
        if available(m, key) { List.append(acc, preview(m, key)) } else { acc }
    )
    moves = Str.join_with(lines, ",")
    zero : U64
    zero = 0
    total = List.fold(m.relics, zero, |acc, n| acc + n)
    "{\"day\":${m.day.to_str()},\"stage\":${m.stage.to_str()},\"region\":${m.region.to_str()},\"start\":${m.start.to_str()},\"goal\":${m.goal.to_str()},\"since\":${m.since.to_str()},\"par\":${par(m).to_str()},\"reward\":${reward(m).to_str()},\"task\":${request(m).to_str()},\"met\":${fulfilled(m).to_str()},\"find\":${m.find.to_str()},\"falls\":${m.falls.to_str()},\"medals\":${m.medals.to_str()},\"streak\":${m.streak.to_str()},\"best\":${m.best.to_str()},\"depth\":${h.depth.to_str()},\"food\":${h.food.to_str()},\"ore\":${h.ore.to_str()},\"hp\":${h.hp.to_str()},\"works\":${h.works.to_str()},\"crew\":${(Game.rules.crew)(h).to_str()},\"treasures\":${total.to_str()},\"relics\":[${counts(m)}],\"moves\":{${moves}}}"
}

snapshot : Model -> Str
snapshot = |m| Str.join_with([
    "LT1", (Game.rules.pack)(m.hall), m.seed.to_str(), m.day.to_str(), m.stage.to_str(),
    m.region.to_str(), m.start.to_str(), m.goal.to_str(), m.since.to_str(), m.next.to_str(),
    m.find.to_str(), m.falls.to_str(), m.medals.to_str(), m.streak.to_str(), m.best.to_str(), counts(m),
], "|")

restore : Str -> Model
restore = |raw| if List.len(Str.to_utf8(raw)) > 1024 { init(0) } else {
    parts = Str.split_on(raw, "|")
    num = Game.rules.num
    counts_raw = Str.split_on((Game.rules.at)(parts, 15), ",")
    relics = List.map(counts_raw, |s| match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    })
    m = {
        hall: (Game.rules.unpack)((Game.rules.at)(parts, 1)),
        seed: num(parts, 2), day: num(parts, 3), stage: num(parts, 4), region: num(parts, 5),
        start: num(parts, 6), goal: num(parts, 7), since: num(parts, 8), next: num(parts, 9),
        find: num(parts, 10), falls: num(parts, 11), medals: num(parts, 12), streak: num(parts, 13),
        best: num(parts, 14), relics: relics,
    }
    h = m.hall
    if m.seed < 2147483647 and m.day < 100000000000000 and m.stage >= 1 and m.stage <= m.day + 1
        and m.region < 5 and m.goal <= 300000000000020 and m.start <= h.depth and h.depth <= m.goal and m.start < m.goal
        and m.goal - m.start <= 13 and m.since <= m.day and m.next <= m.goal + 4
        and m.find <= 15 and (m.find == 0 or (h.depth >= m.next and h.depth < m.goal))
        and m.falls <= m.day and m.medals <= m.stage * 4 and m.streak <= m.best and m.best < m.stage
        and h.hp > 0 and h.owner == 0 and h.ready == 0 and h.cursor == 0 and (Game.rules.sane)(h, m.day)
        and List.len(relics) == 15 and List.all(relics, |v| v <= m.day)
        and snapshot(m) == raw { m } else { init(0) }
}

view : Model -> Str
view = |m| "Lantern Trail · Cave ${m.stage.to_str()} · Floor ${m.hall.depth.to_str()}"

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# Hand-calculated first shifts, forced decisions and a portable fork.
first = update(init(7), 1, "dig")
expect first.hall.ore == 6 and first.hall.depth == 1 and first.hall.food == 17 and first.find == 1
expect update(first, 1, "mine") == first and update(first, 0, "take") == first
expect {
    kept = update(first, 1, "take")
    paid = update(first, 1, "share")
    kept.hall.food == 13 and kept.hall.ore == 9 and paid.hall.ore == 15
    and restore(snapshot(kept)) == kept
}
expect {
    second = update(update(first, 1, "take"), 1, "dig")
    end = update(second, 1, "dig")
    left = update(end, 1, "left")
    right = update(end, 1, "right")
    end.hall.depth == 3 and end.hall.ore == 3 and end.stage == 1 and reward(end) == 2
    and left.stage == 2 and right.stage == 2 and left.region != right.region and left.region != end.region
    and right.goal == left.goal + 3 and restore(snapshot(right)) == right
}
expect restore("invalid") == init(0)
expect {
    early = init(7)
    h = early.hall
    # Same exit, same time, only the extra supplies change.
    gate = { ..early, stage: 5, start: 18, goal: 23, day: 50, since: 45, hall: { ..h, depth: 23 } }
    prepared = { ..gate, hall: { ..h, depth: 23, food: 18 } }
    request(gate) == 1 and fulfilled(gate) == 0 and fulfilled(prepared) == 1
    and travel(prepared, "left").medals == travel(gate, "left").medals + 1
}
