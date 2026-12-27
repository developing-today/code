# Nine hinged tiles, numbered from one. A bit in either mask
# belongs to exactly one tile. Only the chosen set consumes a turn.
Model : {
    seed : U64, rng : U64, left : U64, right : U64,
    pos : U64, picked : U64, shut : U64, turns : U64, phase : Str, path : Str,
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

# A full-period stream over 6000 states. Each face occupies a
# thousand consecutive states. Held dice never consume a draw.
advance : U64 -> U64
advance = |rng| (61 * rng + 1723) % 6000

face : U64 -> U64
face = |rng| 1 + rng / 1000

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

tiles : List(U64)
tiles = [1, 2, 3, 4, 5, 6, 7, 8, 9]

bit : U64 -> U64
bit = |tile| match List.get([1, 2, 4, 8, 16, 32, 64, 128, 256], tile - 1) {
    Ok(n) => n
    Err(_) => 1
}

marked : U64, U64 -> Bool
marked = |mask, tile| (mask / bit(tile)) % 2 == 1

value : U64 -> U64
value = |mask| List.fold(tiles, 0, |n, tile| if marked(mask, tile) { n + tile } else { n })

# Check for a legal subset only when rolling. Descending through
# the nine tiles bounds the search and prevents reusing a tile.
possible : U64, U64, U64 -> Bool
possible = |shut, tile, target|
    if target == 0 { Bool.True }
    else if tile == 0 { Bool.False }
    else if tile > target or marked(shut, tile) { possible(shut, tile - 1, target) }
    else if possible(shut, tile - 1, target - tile) { Bool.True }
    else { possible(shut, tile - 1, target) }

roll : Model -> Model
roll = |m| {
    first = advance(m.rng)
    one = m.shut >= 448
    rng = if one { first } else { advance(first) }
    left = face(first)
    right = if one { 0 } else { face(rng) }
    phase = if possible(m.shut, 9, left + right) { "in_progress" } else { "blocked" }
    { ..m, rng: rng, left: left, right: right, phase: phase }
}

init : U64 -> Model
init = |seed| roll({
    seed: seed % 6000, rng: seed % 6000, left: 0, right: 0,
    pos: 1, picked: 0, shut: 0, turns: 0, phase: "in_progress", path: "",
})

close : Model -> Model
close = |m| {
    if value(m.picked) != m.left + m.right {
        m
    } else {
        shut = m.shut + m.picked
        code = m.picked + 100
        moved = { ..m, shut: shut, pos: 1, picked: 0, turns: m.turns + 1, path: "${m.path}${code.to_str()}" }
        if shut == 511 { { ..moved, phase: "won" } } else { roll(moved) }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "a" { { ..m, pos: 1 + (m.pos + 7) % 9 } }
    else if key == "d" { { ..m, pos: 1 + m.pos % 9 } }
    else if key == "x" and !marked(m.shut, m.pos) {
        flag = bit(m.pos)
        picked = if marked(m.picked, m.pos) { m.picked - flag } else { m.picked + flag }
        { ..m, picked: picked }
    }
    else if key == "z" { close(m) }
    else { m }

view : Model -> Str
view = |m| {
    target = m.left + m.right
    other = if m.right == 0 { "-" } else { m.right.to_str() }
    dice = "Dice ${m.left.to_str()} ${other}     Target ${target.to_str()}"
    panel = List.fold(tiles, "", |s, tile| {
        ch = if marked(m.shut, tile) { "#" } else { tile.to_str() }
        if m.pos == tile { "${s}[${ch}]" } else { "${s} ${ch} " }
    })
    marks = List.fold(tiles, "", |s, tile|
        if marked(m.picked, tile) { "${s} + " } else { "${s} . " }
    )
    picked = value(m.picked)
    tip =
        if m.phase == "blocked" { "No exact set.  reset to replay" }
        else if m.phase == "won" { "All nine shut!  reset to replay" }
        else if picked == target { "Exact set! Press Z to shut it." }
        else if picked > target { "Too high. Unpick a number." }
        else { "Pick open numbers for the target." }
    "SHUTTER NINE   Score ${value(m.shut).to_str()}/45\n${dice}\n${panel}\n${marks}\nPicked ${picked.to_str()} of ${target.to_str()}    + picked  # shut\n${tip}\nOne die after 7, 8 and 9 shut.\nA D move  X pick/unpick  Z shut"
}

records : Model -> Str
records = |m| {
    points = value(m.shut)
    left = 45 - points
    summary = "Shutter Nine ${m.phase}, ${points.to_str()} of 45 points"
    result = "{\"app_id\":\"shutter-nine\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${points.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    "{\"turns\":${m.turns.to_str()},\"remaining\":${left.to_str()},\"score\":${points.to_str()},\"shut\":${m.shut.to_str()},\"app_result\":${result}}"
}

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len|
    match U64.from_str(as_text(List.sublist(bytes, { start: start, len: len }))) {
        Ok(n) => n
        Err(_) => 0
    }

play : Model, Str -> Model
play = |start, tape|
    List.fold(Str.to_utf8(tape), start, |m, c| update(m, 1, as_text([c])))

# S1, seed, three digits per closed set, cursor and pending set.
# Reject overlaps during replay and require a canonical encoding.
snapshot : Model -> Str
snapshot = |m| "S1${(m.seed + 1000).to_str()}${m.path}${m.pos.to_str()}${(m.picked + 100).to_str()}"

select_set : Model, U64, U64 -> Model
select_set = |m, pos, code|
    if m.phase != "in_progress" or pos < 1 or pos > 9 or code < 100 or code > 611 {
        m
    } else {
        picked = code - 100
        legal = List.all(tiles, |tile| !marked(m.shut, tile) or !marked(picked, tile))
        if legal { { ..m, picked: picked, pos: pos } } else { m }
    }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 10 or n > 37 or n % 3 != 1 {
        init(0)
    } else {
        seed = (number(bytes, 2, 4) + 5000) % 6000
        played = List.fold(tiles, init(seed), |m, tile| {
            offset = 3 + tile * 3
            if offset < n - 4 {
                update(select_set(m, 1, number(bytes, offset, 3)), 1, "z")
            } else { m }
        })
        result = select_set(played, number(bytes, n - 4, 1), number(bytes, n - 3, 3))
        if snapshot(result) == text { result } else { init(0) }
    }
}

expect possible(0, 9, 12) and !possible(510, 9, 2) and possible(510, 9, 1)
expect play(init(0), "zxzx?") == init(0)
expect {
    first = play(init(0), "aaaxz")
    selected = play(first, "aaax")
    first.shut == 64 and selected.picked == 0 and first.left + first.right == 8
}
expect {
    pending = play(init(0), "aaaxzaaxzdxddd")
    pending.picked == 2 and pending.pos == 5 and restore(snapshot(pending)) == pending
}
expect {
    start = init(0)
    final = play({ ..start, shut: 510, left: 1, right: 0 }, "xz")
    final.phase == "won" and value(final.shut) == 45
}
box = play(init(0), "aaaxzaaxzdxdddxzdddxddxzddxzaxz")
expect box.phase == "blocked" and box.turns == 6 and box.left == 3 and box.right == 0
expect value(box.shut) == 44 and Str.contains(records(box), "\"score\":44")
expect restore(snapshot(box)) == box and play(box, "daxz") == box and update(box, 1, "reset") == init(0)
expect restore("S110001641164") == init(0) and restore("S110010612") == init(0)
expect update(play(init(7891), "xd"), 1, "reset") == init(7891)
