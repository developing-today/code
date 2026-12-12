# Each pair is one pitch. A rope links two different trails.
Model : {
    seed : U64, rng : U64, left : U64, right : U64,
    climbs : List(U64), ropes : U64, pitches : U64, phase : Str, path : Str,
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

roll : Model -> Model
roll = |m| {
    first = advance(m.rng)
    second = advance(first)
    { ..m, rng: second, left: face(first), right: face(second) }
}

init : U64 -> Model
init = |seed| roll({
    seed: seed % 6000, rng: seed % 6000, left: 0, right: 0,
    climbs: [0, 0, 0, 0, 0, 0], ropes: 2, pitches: 0, phase: "in_progress", path: "",
})

peaks : List(U64) -> U64
peaks = |climbs| List.fold(climbs, 0, |n, h| if h == 3 { n + 1 } else { n })

steps : List(U64) -> U64
steps = |climbs| List.fold(climbs, 0, |n, h| n + h)

score : Model -> U64
score = |m| {
    bonus = if m.phase == "summited" { (12 - m.pitches) * 2 } else { 0 }
    steps(m.climbs) + 5 * peaks(m.climbs) + bonus
}

update : Model, U64, Str -> Model
update = |m, _pid, key| {
    pair = m.left == m.right
    rope = key == "x" and m.ropes > 0 and !pair
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" or (key != "a" and key != "d" and !rope) { m }
    else {
        climbs = List.map_with_index(m.climbs, |h, i| {
            take_left = m.left == i + 1 and (key == "a" or rope or pair)
            take_right = m.right == i + 1 and (key == "d" or rope or pair)
            if take_left and take_right and h < 2 { h + 2 }
            else if (take_left or take_right) and h < 3 { h + 1 }
            else { h }
        })
        pitches = m.pitches + 1
        phase =
            if peaks(climbs) >= 3 { "summited" }
            else if pitches == 12 { "nightfall" }
            else { "in_progress" }
        moved = {
            ..m, climbs: climbs, ropes: if rope { m.ropes - 1 } else { m.ropes },
            pitches: pitches, phase: phase, path: "${m.path}${key}",
        }
        if phase == "in_progress" { roll(moved) } else { moved }
    }
}

view : Model -> Str
view = |m| {
    dice = "Dice   ${m.left.to_str()}   ${m.right.to_str()}"
    bars = List.fold(m.climbs, "Steps", |s, h| "${s}  ${h.to_str()}")
    state = "Ropes ${m.ropes.to_str()}  Peaks ${peaks(m.climbs).to_str()}/3  Pitches ${m.pitches.to_str()}/12"
    tip =
        if m.phase == "summited" { "Three summits!  reset to replay" }
        else if m.phase == "nightfall" { "Night fell.  reset to retry" }
        else if m.left == m.right { "Doubles! Either die climbs twice." }
        else if m.ropes == 0 { "Out of rope. Pick one trail." }
        else { "A rope climbs both trails." }
    "SUMMIT DICE   Score ${score(m).to_str()}\n${dice}\nTrail  1  2  3  4  5  6\n${bars}\n${state}\n${tip}\n3 steps per peak. Extra steps lost.\nA left die   D right die   X rope"
}

records : Model -> Str
records = |m| {
    points = score(m)
    count = peaks(m.climbs)
    summary = "Summit Dice ${m.phase}, ${count.to_str()} peaks in ${m.pitches.to_str()} pitches"
    result = "{\"app_id\":\"summit-dice\",\"result_kind\":\"completion\",\"players\":[\"climber\"],\"score\":${points.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    "{\"peaks\":${count.to_str()},\"steps\":${steps(m.climbs).to_str()},\"pitches\":${m.pitches.to_str()},\"ropes\":${m.ropes.to_str()},\"score\":${points.to_str()},\"app_result\":${result}}"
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
snapshot = |m| "M1${(m.seed + 1000).to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 6 or n > 18 {
        init(0)
    } else {
        seed = (number(bytes, 2, 4) + 5000) % 6000
        result = play(init(seed), as_text(List.drop_first(bytes, 6)))
        if snapshot(result) == text { result } else { init(0) }
    }
}

expect play(init(9), "zw?") == init(9)
expect {
    split = play(init(0), "xdx")
    split.climbs == [0, 2, 0, 0, 3, 0] and split.ropes == 0 and play(split, "x") == split and restore(snapshot(split)) == split
}
expect {
    twin = init(4415)
    pair = { ..twin, left: 3, right: 3 }
    play(pair, "x") == pair and play(pair, "a").climbs == [0, 0, 2, 0, 0, 0]
}
expect {
    start = init(0)
    late = play({ ..start, pitches: 11 }, "a")
    late.phase == "nightfall" and score(late) == 1
}
summits = play(init(0), "xdxdadaadd")
expect summits.phase == "summited" and summits.pitches == 10 and summits.climbs == [3, 3, 0, 2, 3, 0]
expect score(summits) == 30 and restore(snapshot(summits)) == summits
expect play(summits, "adx") == summits and update(summits, 1, "reset") == init(0)
expect restore("${snapshot(summits)}a") == init(0) and restore("M11001?") == init(0)
expect update(play(init(6101), "a"), 1, "reset") == init(6101)
