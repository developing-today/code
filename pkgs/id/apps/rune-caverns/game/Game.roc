# Two-floor dungeon. A deterministic seed chooses gates, wells, key rooms
# and orientation. All commands consume one lantern turn except invalid
# moves, setup and reset. No real-time clock or host randomness is needed.
Foe : { pos : U64, hp : U64, ogre : Bool }
Model : {
    seed : U64, difficulty : U64, depth : U64, tiles : List(Str), pos : U64,
    hp : U64, gold : U64, bounty : U64, key : Bool, foes : List(Foe),
    tonics : U64, runes : U64, freeze : U64, turns : U64,
    phase : Str, notice : Str, path : Str,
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

entry : U64
entry = 14

stairs : U64
stairs = 102

vitality : U64 -> U64
vitality = |level| 18 - 3 * level

# Cells 1..11 x 1..7 have an unbroken outer wall. Odd rows form long
# galleries. Every pair of galleries has a guaranteed dry crossing.
gate : U64, U64, U64 -> U64
gate = |seed, depth, y| {
    if seed == 0 { 11 }
    else { 1 + 2 * (((seed * 48271 + 7919 * y + depth * 4421) % 65521) % 6) }
}

key_room : U64, U64 -> U64
key_room = |seed, depth| {
    room = (seed * depth + seed / 7) % 4
    if room == 0 { 24 } else if room == 1 { 44 } else if room == 2 { 68 } else { 98 }
}

terrain : U64, U64, U64 -> Str
terrain = |seed, depth, pos| {
    x = pos % 13
    y = pos / 13
    if y == 0 or y == 8 or x == 0 or x == 12 { "#" }
    else if pos == stairs { ">" }
    else if pos == key_room(seed, depth) { "k" }
    else if pos == 40 { "!" }
    else if pos == 74 { "*" }
    else if pos == 16 or pos == 48 or pos == 92 or pos == 96 { "$" }
    else if y % 2 == 1 or x == gate(seed, depth, y) { "." }
    else if x % 2 == 0 { "#" }
    else {
        pick = ((seed * 97 + pos * 71 + depth * 59) * 48271 % 65521) % 7
        if pick < 2 { "." } else if pick < 4 { "~" } else { "#" }
    }
}

generate : U64, U64 -> List(Str)
generate = |seed, depth| List.map_with_index(List.repeat("", 117), |_v, i| terrain(seed, depth, i))

residents : U64 -> List(Foe)
residents = |depth| [
    { pos: 66, hp: 1, ogre: Bool.False },
    { pos: 70, hp: 2, ogre: Bool.True },
    { pos: 94, hp: depth, ogre: depth == 2 },
]

init : U64 -> Model
init = |seed| {
    id = seed % 1000000
    {
        seed: id, difficulty: 2, depth: 1, tiles: generate(id, 1), pos: entry,
        hp: vitality(2), gold: 0, bounty: 0, key: Bool.False, foes: residents(1),
        tonics: 1, runes: 1, freeze: 0, turns: 0,
        phase: "in_progress", notice: "Find k to open >. Water costs 1 HP.", path: "",
    }
}

tile : Model, U64 -> Str
tile = |m, pos| match List.get(m.tiles, pos) {
    Ok(cell) => cell
    Err(_) => "#"
}

# Reflect display and input together. Enemies and inventory stay in
# logical map coordinates, and the second floor reverses the first.
mirrored : Model -> Bool
mirrored = |m| (m.seed + m.depth) % 2 == 0

display_index : Model, U64 -> U64
display_index = |m, pos| if mirrored(m) { pos / 13 * 13 + 12 - pos % 13 } else { pos }

target : Model, Str -> U64
target = |m, key|
    if key == "w" { m.pos - 13 }
    else if key == "s" { m.pos + 13 }
    else if (key == "a" and !mirrored(m)) or (key == "d" and mirrored(m)) { m.pos - 1 }
    else { m.pos + 1 }

occupied : List(Foe), U64 -> Bool
occupied = |foes, pos| List.any(foes, |f| f.pos == pos)

delta : U64, U64 -> U64
delta = |a, b| if a > b { a - b } else { b - a }

distance : U64, U64 -> U64
distance = |a, b| delta(a % 13, b % 13) + delta(a / 13, b / 13)

# Simultaneous patrols. Reject both original positions and new reservations,
# so two enemies can never share a cell or move through one another.
pursue : Model, List(Foe), Foe -> U64
pursue = |m, moved, f| {
    options = [f.pos - 13, f.pos + 13, f.pos - 1, f.pos + 1]
    List.fold(options, f.pos, |best, pos| {
        cell = tile(m, pos)
        if distance(pos, m.pos) >= distance(best, m.pos) { best }
        else if cell == "#" or cell == ">" or (cell == "~" and f.ogre) { best }
        else if occupied(m.foes, pos) or occupied(moved, pos) { best }
        else { pos }
    })
}

enemies : Model -> Model
enemies = |m|
    if m.freeze > 0 { { ..m, freeze: m.freeze - 1 } }
    else if m.difficulty == 1 and m.turns % 2 == 1 { m }
    else {
        vision = if m.difficulty == 3 { 6 } else { m.difficulty + 1 }
        batch = List.fold(m.foes, { moved: [], harm: 0 }, |acc, f| {
            d = distance(f.pos, m.pos)
            harm = if d != 1 { 0 } else if f.ogre { 2 } else { 1 }
            pos = if d > vision or d <= 1 { f.pos } else { pursue(m, acc.moved, f) }
            { moved: List.append(acc.moved, { ..f, pos: pos }), harm: acc.harm + harm }
        })
        hp = if batch.harm >= m.hp { 0 } else { m.hp - batch.harm }
        notice = if batch.harm == 0 { m.notice } else { "${m.notice} -${batch.harm.to_str()} HP" }
        { ..m, foes: batch.moved, hp: hp, notice: notice }
    }

strike : Model, U64 -> Model
strike = |m, pos| {
    foes = List.map(m.foes, |f| if f.pos == pos { { ..f, hp: f.hp - 1 } } else { f })
    ogre = List.any(foes, |f| f.pos == pos and f.ogre)
    down = List.any(foes, |f| f.hp == 0)
    gain = if !down { 0 } else if ogre { 30 } else { 15 }
    notice = if down { "Foe down! +${gain.to_str()}" } else { "Ogre wounded. Strike again!" }
    { ..m, foes: List.keep_if(foes, |f| f.hp > 0), bounty: m.bounty + gain, notice: notice }
}

descend : Model -> Model
descend = |m|
    if !m.key { m }
    else if m.depth == 2 { { ..m, pos: stairs, phase: "won", notice: "You escaped both caves!" } }
    else {
        {
            ..m, key: Bool.False, depth: 2, pos: entry, freeze: 0, tiles: generate(m.seed, 2),
            foes: residents(2), notice: "Deeper now. Find the second k.",
        }
    }

explore : Model, U64 -> Model
explore = |m, pos| {
    cell = tile(m, pos)
    if cell == "#" { m }
    else if occupied(m.foes, pos) { strike(m, pos) }
    else if cell == ">" { descend(m) }
    else {
        tiles = match List.set(m.tiles, pos, ".") {
            Ok(changed) => changed
            Err(_) => m.tiles
        }
        landed = { ..m, tiles: tiles, pos: pos }
        if cell == "$" { { ..landed, gold: m.gold + 1, notice: "Found gold! +25" } }
        else if cell == "k" { { ..landed, key: Bool.True, notice: "Key found. Go to >." } }
        else if cell == "!" { { ..landed, tonics: m.tonics + 1, notice: "Tonic +1. Z restores 6 HP." } }
        else if cell == "*" { { ..landed, runes: m.runes + 1, notice: "Frost +1. F stops foes." } }
        else if cell == "~" { { ..m, pos: pos, hp: m.hp - 1, notice: "Cold water! -1 HP" } }
        else { { ..landed, notice: "Bump g or O to strike." } }
    }
}

act : Model, Str -> Model
act = |m, key|
    if key == "a" or key == "s" or key == "d" or key == "w" { explore(m, target(m, key)) }
    else if key == "x" { { ..m, notice: "Waiting." } }
    else if key == "f" and m.runes > 0 and m.freeze == 0 {
        { ..m, runes: m.runes - 1, freeze: 6, notice: "Foes frozen for 5 turns." }
    }
    else if key == "z" and m.tonics > 0 and m.hp < vitality(m.difficulty) {
        cap = vitality(m.difficulty)
        hp = if m.hp + 6 > cap { cap } else { m.hp + 6 }
        { ..m, tonics: m.tonics - 1, hp: hp, notice: "Tonic! +${(hp - m.hp).to_str()} HP" }
    } else { m }

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "v" and m.turns == 0 {
        level = m.difficulty % 3 + 1
        { ..m, difficulty: level, hp: vitality(level) }
    }
    else {
        step = act(m, key)
        if key != "x" and step == m { m }
        else {
            advanced = { ..step, turns: m.turns + 1, path: "${m.path}${key}" }
            next =
                if advanced.phase == "won" or advanced.depth != m.depth or advanced.hp == 0 { advanced }
                else { enemies(advanced) }
            if next.phase == "won" { next }
            else if next.hp == 0 { { ..next, phase: "lost", notice: "You fell in the caves." } }
            else if next.turns == 120 { { ..next, phase: "lost", notice: "Your lantern went dark." } }
            else { next }
        }
    }

score : Model -> U64
score = |m| {
    stairs_bonus = if m.depth == 2 { 100 } else { 0 }
    escape = if m.phase == "won" { 200 + m.hp * 3 + 120 - m.turns } else { 0 }
    m.gold * 25 + m.bounty + stairs_bonus + escape
}

glyph : Model, U64 -> Str
glyph = |m, screen| {
    pos = display_index(m, screen)
    if m.pos == pos { "@" }
    else if List.any(m.foes, |f| f.pos == pos and f.ogre) { "O" }
    else if occupied(m.foes, pos) { "g" }
    else { tile(m, pos) }
}

row : Model, U64 -> Str
row = |m, y| {
    cells = List.map_with_index(List.repeat("", 13), |_v, x| glyph(m, y * 13 + x))
    Str.join_with(cells, "")
}

view : Model -> Str
view = |m| {
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    title = "RUNE CAVERNS  ${m.depth.to_str()}/2  ${level}"
    stats = "HP ${m.hp.to_str()}/${vitality(m.difficulty).to_str()}  Light ${(120 - m.turns).to_str()}  Pts ${score(m).to_str()}"
    key = if m.key { "yes" } else { "no" }
    bag = "k ${key}  ! ${m.tonics.to_str()}  * ${m.runes.to_str()}  Ice ${m.freeze.to_str()}  $ ${m.gold.to_str()}"
    board = Str.join_with(List.map([0, 1, 2, 3, 4, 5, 6, 7, 8], |y| row(m, y)), "\n")
    hint =
        if m.phase != "in_progress" { "${m.phase}  /  reset to retry" }
        else if m.turns == 0 { "V level   WASD step or hit\nX wait   Z heal   F freeze" }
        else { "WASD step/hit   X wait\nZ heal   F freeze   k opens >" }
    "${title}\n${stats}\n${bag}\n${board}\n${m.notice}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    points = score(m).to_str()
    summary = "Rune Caverns ${m.phase}, floor ${m.depth.to_str()}, ${points} points"
    result = "{\"app_id\":\"rune-caverns\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${points},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    table = "\"humans\":1,\"seat\":1,\"cpu\":false,\"difficulty\":${m.difficulty.to_str()},\"p1\":${points}"
    "{${table},\"score\":${points},\"depth\":${m.depth.to_str()},\"turns\":${m.turns.to_str()},\"hp\":${m.hp.to_str()},\"gold\":${m.gold.to_str()},\"app_result\":${result}}"
}

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(as_text(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

play : Model, Str -> Model
play = |start, tape| List.fold(Str.to_utf8(tape), start, |m, c| update(m, 1, as_text([c])))

# Two-byte version, seven seed digits and one level digit. Invalid inputs
# and events past the finish cannot become part of the canonical replay.
snapshot : Model -> Str
snapshot = |m| "R1${(1000000 + m.seed).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 10 or n > 130 { init(0) }
    else {
        seed = number(bytes, 2, 7)
        level = number(bytes, 9, 1)
        if level < 1 or level > 3 { init(0) }
        else {
            start = { ..init(seed), difficulty: level, hp: vitality(level) }
            replay = play(start, as_text(List.drop_first(bytes, 10)))
            if snapshot(replay) == s { replay } else { init(0) }
        }
    }
}

# Oracles: every gallery has a dry link, walls enclose the map, the key,
# stairs and entry are reachable on the same network of odd-row passages.
expect List.all([0, 1, 13, 71, 999999], |seed| List.all([1, 2], |depth| {
    key = key_room(seed, depth)
    terrain(seed, depth, key) == "k" and terrain(seed, depth, stairs) == ">" and
        terrain(seed, depth, entry) == "." and List.all([2, 4, 6], |y| {
            x = gate(seed, depth, y)
            x >= 1 and x <= 11 and terrain(seed, depth, y * 13 + x) == "."
        })
}))
expect generate(3, 1) != generate(4, 1) and tile(init(0), 500) == "#"
expect row(init(0), 0) == "#############" and row(init(0), 1) == "#@.$.......k#"
expect glyph(init(0), 66) == "g" and glyph(init(0), 70) == "O"
expect List.all([0, 14, 88, 102, 116], |i| display_index(init(1), display_index(init(1), i)) == i)
expect play(init(0), "awz?vvv") == init(0) and play(init(0), "vf").hp == 9
expect update(init(0), 1, "tick") == init(0) and play(init(0), "dv") == play(init(0), "d")
expect {
    gold = play(init(0), "ddad")
    with_key = play(gold, "dddddddd")
    gold.gold == 1 and score(gold) == 25 and with_key.key and tile(with_key, 24) == "." and
        explore(init(0), stairs) == init(0) and restore(snapshot(with_key)) == with_key
}

# Inventory caps, healing and frost timing.
expect {
    start = init(7)
    stash = explore(explore(start, 40), 74)
    hurt = { ..stash, hp: 9 }
    healed = play(hurt, "z")
    frozen = play(healed, "ff")
    stash.tonics == 2 and stash.runes == 2 and healed.hp == 12 and healed.tonics == 1 and
        frozen.freeze == 5 and frozen.runes == 1 and play(frozen, "xxxxx").freeze == 0
}
expect {
    water = { ..init(0), tiles: List.repeat("~", 117), hp: 1 }
    drowned = play(water, "d")
    drowned.hp == 0 and drowned.phase == "lost" and tile(drowned, 15) == "~"
}

# Enemy reach, reservation, damage and scoring.
expect {
    ogre = { pos: 15, hp: 2, ogre: Bool.True }
    start = { ..init(0), foes: [ogre] }
    hurt = play(start, "d")
    cleared = play(hurt, "d")
    hurt.hp == 10 and hurt.pos == entry and cleared.foes == [] and score(cleared) == 30 and
        play(start, "fdd").hp == 12 and play({ ..start, hp: 2 }, "x").phase == "lost"
}
expect {
    foe = { pos: 16, hp: 1, ogre: Bool.False }
    start = { ..init(0), foes: [foe] }
    next = enemies(start)
    distance(entry, 16) == 2 and occupied(next.foes, 15) and !occupied(next.foes, entry) and
        pursue(start, [{ ..foe, pos: 15 }], foe) == 16 and strike(next, 15).bounty == 15
}
expect {
    near = { ..init(0), foes: [{ pos: 18, hp: 1, ogre: Bool.False }] }
    enemies(near) == near and occupied(enemies({ ..near, difficulty: 3 }).foes, 17) and
        play({ ..near, difficulty: 1, pos: 17 }, "x").hp == near.hp
}

# End-to-end fixture, exact score, lantern timeout and canonical save.
lower = play(init(0), "ddddddddddssssss")
escaped = play(lower, "aaaaaaaaaassssss")
expect lower.depth == 2 and !lower.key and mirrored(lower) and lower.turns == 16 and lower.pos == entry
expect restore(snapshot(lower)) == lower and restore(snapshot(escaped)) == escaped
expect escaped.phase == "won" and escaped.turns == 32 and score(escaped) == 474 and escaped.gold == 2
expect Str.contains(records(escaped), "\"p1\":474") and Str.contains(records(escaped), "\"outcome\":\"won\"")
expect play(escaped, "wasdxvzf") == escaped and update(escaped, 1, "reset") == init(0)
expect layout(escaped, 320, 640) == view(escaped) and Str.contains(wants(escaped), "subscribe")
expect restore("${snapshot(escaped)}x") == init(0) and restore("garbage") == init(0)
expect restore("R110000010") == init(0) and restore("R110000012?") == init(0)
expect restore(snapshot(play(init(999999), "vvax"))) == play(init(999999), "vvax")
expect {
    dark = List.fold(List.repeat("x", 120), init(0), |m, key| update(m, 1, key))
    dark.phase == "lost" and dark.hp == 12 and List.len(Str.to_utf8(snapshot(dark))) == 130 and
        restore(snapshot(dark)) == dark and play(dark, "x") == dark
}
