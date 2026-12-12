# Assemble a ship, captain and crew. Any two remaining dice are cargo.
Model : {
    seed : U64, rng : U64, dice : List(U64), pos : U64, held : U64, rolls : U64,
    voyages : U64, ships : U64, score : U64, phase : Str, last : Str, path : Str,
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

slots : List(U64)
slots = [0, 1, 2, 3, 4]

bit : U64 -> U64
bit = |i| if i == 0 { 1 } else if i == 1 { 2 } else if i == 2 { 4 } else if i == 3 { 8 } else { 16 }

held : U64, U64 -> Bool
held = |mask, i| (mask / bit(i)) % 2 == 1

# Roll left to right. Only free slots advance the dice stream.
roll : Model -> Model
roll = |m| {
    rolled = List.fold(slots, m, |acc, i| {
        if held(acc.held, i) {
            acc
        } else {
            rng = advance(acc.rng)
            match List.set(acc.dice, i, face(rng)) {
                Ok(dice) => { ..acc, dice: dice, rng: rng }
                Err(_) => acc
            }
        }
    })
    { ..rolled, rolls: m.rolls + 1 }
}

init : U64 -> Model
init = |seed| roll({
    seed: seed % 6000, rng: seed % 6000, dice: [0, 0, 0, 0, 0], pos: 0, held: 0, rolls: 0,
    voyages: 0, ships: 0, score: 0, phase: "in_progress", last: "Three rolls per voyage.", path: "",
})

aboard : Model, U64 -> Bool
aboard = |m, die| List.any(m.dice, |n| n == die)

cargo : Model -> U64
cargo = |m|
    if aboard(m, 6) and aboard(m, 5) and aboard(m, 4) {
        List.fold(m.dice, 0, |sum, n| sum + n) - 15
    } else { 0 }

land : Model -> Model
land = |m| {
    points = cargo(m)
    score = m.score + points
    voyages = m.voyages + 1
    ships = if points > 0 { m.ships + 1 } else { m.ships }
    phase =
        if voyages < 3 { "in_progress" }
        else if score >= 14 { "delivered" }
        else { "short" }
    hand = List.fold(m.dice, "", |s, n| "${s}${n.to_str()}")
    landed = {
        ..m, voyages: voyages, score: score, ships: ships, phase: phase, held: 0, pos: 0,
        last: "Voyage ${voyages.to_str()}  ${hand}  Cargo +${points.to_str()}",
    }
    if voyages == 3 { landed } else { roll({ ..landed, rolls: 0 }) }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "a" { { ..m, pos: (m.pos + 4) % 5 } }
    else if key == "d" { { ..m, pos: (m.pos + 1) % 5 } }
    else if key == "x" {
        flag = bit(m.pos)
        mask = if held(m.held, m.pos) { m.held - flag } else { m.held + flag }
        { ..m, held: mask }
    }
    else if key == "b" and cargo(m) > 0 { land({ ..m, path: "${m.path}200" }) }
    else if key == "z" and m.held < 31 {
        code = 100 + m.held
        rolled = roll({ ..m, path: "${m.path}${code.to_str()}" })
        if rolled.rolls == 3 { land(rolled) } else { rolled }
    }
    else { m }

view : Model -> Str
view = |m| {
    current = if m.voyages == 3 { 3 } else { m.voyages + 1 }
    title = "FLEET FIVE    Cargo ${m.score.to_str()}/14"
    leg = "Voyage ${current.to_str()}/3   Roll ${m.rolls.to_str()}/3"
    hand = List.fold(List.map_with_index(m.dice, |die, i|
        if m.pos == i { " [${die.to_str()}] " } else { "  ${die.to_str()}  " }
    ), "", |s, mark| "${s}${mark}")
    flags = List.fold(slots, "", |s, i|
        if held(m.held, i) { "${s} HOLD" } else { "${s}  .  " }
    )
    marker = |die| if aboard(m, die) { "+" } else { "-" }
    roles = "${marker(6)} Ship 6  ${marker(5)} Captain 5  ${marker(4)} Crew 4"
    advice =
        if m.phase == "delivered" { "Cargo landed!  reset to replay" }
        else if m.phase == "short" { "Short delivery.  reset to retry" }
        else if cargo(m) > 0 and m.held == 31 { "All held. Bank ${cargo(m).to_str()} or release." }
        else if cargo(m) > 0 { "Bank ${cargo(m).to_str()} cargo or risk a roll." }
        else if m.held == 31 { "Release a die to roll again." }
        else { "Get 6 5 4. Extras become cargo." }
    "${title}\n${leg}\n${hand}\n${flags}\n${roles}\n${m.last}\n${advice}\nA D move  X hold  Z roll  B bank"
}

records : Model -> Str
records = |m| {
    summary = "Fleet Five ${m.phase}, ${m.score.to_str()} cargo from ${m.ships.to_str()} ships"
    result = "{\"app_id\":\"fleet-five\",\"result_kind\":\"completion\",\"players\":[\"skipper\"],\"score\":${m.score.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    "{\"voyages\":${m.voyages.to_str()},\"ships\":${m.ships.to_str()},\"score\":${m.score.to_str()},\"cargo\":${cargo(m).to_str()},\"roll\":${m.rolls.to_str()},\"app_result\":${result}}"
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

# F1, four seed digits, at most two actions per voyage, then the
# pending cursor and holds. Bank actions discard transient holds.
snapshot : Model -> Str
snapshot = |m| "F1${(m.seed + 1000).to_str()}${m.path}${m.pos.to_str()}${(m.held + 100).to_str()}"

arrange : Model, U64, U64 -> Model
arrange = |m, pos, code|
    if m.phase == "in_progress" and pos < 5 and code >= 100 and code <= 131 {
        { ..m, pos: pos, held: code - 100 }
    } else { m }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 10 or n > 28 or n % 3 != 1 {
        init(0)
    } else {
        seed = (number(bytes, 2, 4) + 5000) % 6000
        played = List.fold([6, 9, 12, 15, 18, 21], init(seed), |m, i| {
            if i >= n - 4 { m }
            else {
                code = number(bytes, i, 3)
                if code == 200 { update(m, 1, "b") }
                else { update(arrange(m, 0, code), 1, "z") }
            }
        })
        result = arrange(played, number(bytes, n - 4, 1), number(bytes, n - 3, 3))
        if snapshot(result) == text { result } else { init(0) }
    }
}

expect init(0).dice == [2, 5, 3, 5, 5] and play(init(0), "b?") == init(0)
expect {
    locked = play(init(0), "xdxdxdxdx")
    locked.held == 31 and play(locked, "z") == locked and restore(snapshot(locked)) == locked
}
expect {
    ready = play(init(0), "dxz")
    ready.dice == [2, 5, 6, 4, 1] and cargo(ready) == 3 and ready.held == 2 and restore(snapshot(ready)) == ready
}
expect {
    start = init(0)
    lost = land({ ..start, voyages: 2 })
    lost.phase == "short" and lost.score == 0 and lost.ships == 0
}
flotilla = play(init(0), "dxzbdxdxzzddxdxzdxz")
expect flotilla.phase == "delivered" and flotilla.score == 15 and flotilla.ships == 3 and flotilla.voyages == 3
expect restore(snapshot(flotilla)) == flotilla and play(flotilla, "dxzb") == flotilla
expect Str.contains(records(flotilla), "\"score\":15") and update(flotilla, 1, "reset") == init(0)
expect update(play(init(7000), "xz"), 1, "reset") == init(7000)
expect restore("F110012000100") == init(0) and restore("F110015100") == init(0)
