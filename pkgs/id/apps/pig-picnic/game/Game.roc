# Only banked treats are safe. Rolling one empties the active basket.
Model : {
    seed : U64, rng : U64, p1 : U64, p2 : U64, seat : U64,
    basket : U64, die : U64, rolls : U64, phase : Str, notice : Str, path : Str,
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

init : U64 -> Model
init = |seed| {
    seed: seed % 6000, rng: seed % 6000, p1: 0, p2: 0, seat: 1,
    basket: 0, die: 0, rolls: 0, phase: "in_progress",
    notice: "P1 rolls first. Pack to pass.", path: "",
}

# Also settle the basket on reaching 30 or at the picnic's final
# whistle. A one on the last roll still loses the whole basket.
settle : Model, Bool -> Model
settle = |m, bust| {
    points = if bust { 0 } else { m.basket }
    p1 = if m.seat == 1 { m.p1 + points } else { m.p1 }
    p2 = if m.seat == 2 { m.p2 + points } else { m.p2 }
    done = p1 >= 30 or p2 >= 30 or m.rolls == 60
    phase =
        if !done { "in_progress" }
        else if p1 == p2 { "draw" }
        else if p1 > p2 { "p1" }
        else { "p2" }
    seat = if done { m.seat } else { 3 - m.seat }
    notice =
        if phase == "draw" { "Even picnic!  reset to replay" }
        else if done { "${phase} wins!  reset to replay" }
        else if bust { "Pig ate ${m.basket.to_str()}! Pass to P${seat.to_str()}." }
        else { "Packed ${points.to_str()}. Pass to P${seat.to_str()}." }
    { ..m, p1: p1, p2: p2, seat: seat, basket: 0, phase: phase, notice: notice }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if key == "z" and m.basket > 0 { settle({ ..m, path: "${m.path}z" }, Bool.False) }
    else if key == "x" {
        rng = advance(m.rng)
        die = face(rng)
        basket = if die == 1 { m.basket } else { m.basket + die }
        points = if m.seat == 1 { m.p1 } else { m.p2 }
        rolled = {
            ..m, rng: rng, die: die, basket: basket, rolls: m.rolls + 1,
            path: "${m.path}x", notice: "Pack ${basket.to_str()} or risk another roll?",
        }
        if die == 1 or points + basket >= 30 or rolled.rolls == 60 {
            settle(rolled, die == 1)
        } else {
            rolled
        }
    }
    else { m }

view : Model -> Str
view = |m| {
    points = "P1 ${m.p1.to_str()}     P2 ${m.p2.to_str()}"
    turn = "Player ${m.seat.to_str()}   Basket ${m.basket.to_str()}"
    last = "Die ${m.die.to_str()}   Rolls ${m.rolls.to_str()}/60"
    "PIG PICNIC    First to 30\n${points}\n${turn}\n${last}\n${m.notice}\nOne loses the basket and passes.\nRoll 60 ends the picnic.\nX roll   Z pack and pass"
}

records : Model -> Str
records = |m| {
    score = if m.p1 > m.p2 { m.p1 } else { m.p2 }
    summary = "Pig Picnic ${m.phase}, ${m.p1.to_str()} to ${m.p2.to_str()}"
    result = "{\"app_id\":\"pig-picnic\",\"result_kind\":\"match\",\"players\":[\"p1\",\"p2\"],\"score\":${score.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    "{\"p1\":${m.p1.to_str()},\"p2\":${m.p2.to_str()},\"score\":${score.to_str()},\"basket\":${m.basket.to_str()},\"seat\":${m.seat.to_str()},\"rolls\":${m.rolls.to_str()},\"app_result\":${result}}"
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

snapshot : Model -> Str
snapshot = |m| "P1${(m.seed + 1000).to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 6 or n > 126 {
        init(0)
    } else {
        seed = (number(bytes, 2, 4) + 5000) % 6000
        result = play(init(seed), as_text(List.drop_first(bytes, 6)))
        if snapshot(result) == text { result } else { init(0) }
    }
}

expect play(init(2), "z?") == init(2)
expect {
    bust = play(init(2453), "xx")
    bust.p1 == 0 and bust.seat == 2 and bust.die == 1 and bust.basket == 0
}
expect {
    start = init(1356)
    last = update({ ..start, rolls: 59, basket: 9 }, 1, "x")
    last.phase == "draw" and last.p1 == 0
}
expect {
    midway = play(init(0), "xxxxzxxx")
    midway.p1 == 15 and midway.seat == 2 and midway.basket == 13 and restore(snapshot(midway)) == midway
}
picnic = play(init(0), "xxxxzxxxzxzxxxx")
expect picnic.phase == "p1" and picnic.p1 == 30 and picnic.p2 == 13 and picnic.rolls == 12
expect Str.contains(records(picnic), "\"score\":30") and restore(snapshot(picnic)) == picnic
expect play(picnic, "xz") == picnic and update(picnic, 1, "reset") == init(0)
expect restore("${snapshot(picnic)}x") == init(0) and restore("P11001z") == init(0)
expect update(play(init(7145), "xx"), 1, "reset") == init(7145)
