import lib.RocJson

# The barge crosses the dock one row behind its tug. The two channels
# share a clock and a course. Neither skipper sees the other's new state.
Tug : {
    bow : U64,
    stern : U64,
    distance : U64,
    hits : U64,
    snag : Str,
    bursts : U64,
    helm : U8,
}
Model : { a : Tug, b : Tug, tape : List(U8) }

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

moored : Tug
moored = { bow: 2, stern: 2, distance: 0, hits: 0, snag: "", bursts: 2, helm: 64 }

init : U64 -> Model
init = |_seed| { a: moored, b: moored, tape: [] }

over : Model -> Bool
over = |m| m.a.distance == 14 or m.b.distance == 14

winner : Model -> Str
winner = |m|
    if !over(m) { "in_progress" }
    else if m.a.distance == m.b.distance { "draw" }
    else if m.a.distance == 14 { "A" }
    else { "B" }

pile : U64, U64 -> Bool
pile = |row, col|
    if col == 0 { row == 3 or row == 8 or row == 11 }
    else if col == 1 { row == 6 or row == 9 or row == 12 }
    else if col == 2 { row == 4 or row == 7 or row == 10 or row == 13 }
    else if col == 3 { row == 2 or row == 7 }
    else { row == 5 or row == 8 or row == 10 }

# Helm '@' is moored. A/B/C are straight/left/right, D/E/F use
# the winch, G/H/I use a burst. A command only lasts one move.
valid : Tug, U8 -> Bool
valid = |boat, code| code >= 65 and code <= 73 and (code < 71 or boat.bursts > 0)

steer : Tug, Str -> Tug
steer = |boat, key| {
    mode = boat.helm - ((boat.helm - 65) % 3)
    turn = boat.helm - mode
    code =
        if key == "a" or key == "j" { mode + 1 }
        else if key == "d" or key == "l" { mode + 2 }
        else if key == "s" or key == "k" { 68 + turn }
        else if key == "x" or key == "m" { if boat.bursts > 0 { 71 + turn } else { boat.helm } }
        else { 65 }
    { ..boat, helm: code }
}

# A free tow swings toward the outside of a turn, moving at most one
# lane. A winch instead brings it directly into the tug's previous cell.
# Targets use a one-lane offset so both quay walls fit unsigned arithmetic.
inside : U64 -> U64
inside = |target| if target == 0 { 0 } else if target > 5 { 4 } else { target - 1 }

advance : Tug, U8, Bool -> Tug
advance = |boat, turn, winch| {
    left = turn == 1
    right = turn == 2
    front = if left { boat.bow } else if right { boat.bow + 2 } else { boat.bow + 1 }
    outside = if left { boat.bow + 2 } else if right { boat.bow } else { boat.bow + 1 }
    rear =
        if winch { boat.bow + 1 }
        else if outside > boat.stern + 1 { boat.stern + 2 }
        else if outside < boat.stern + 1 { boat.stern }
        else { outside }
    bow = inside(front)
    stern = inside(rear)
    distance = boat.distance + 1
    # A pile already knocked down by the tug can't foul its own tow.
    hull_hit = front == 0 or front == 6 or pile(distance + 1, bow)
    tow_hit = rear == 0 or rear == 6 or (stern != boat.bow and pile(distance, stern))
    snag = if hull_hit { "hull" } else if tow_hit { "tow" } else { "" }
    {
        ..boat,
        bow: bow,
        stern: stern,
        distance: distance,
        hits: if snag == "" { boat.hits } else { boat.hits + 1 },
        snag: snag,
    }
}

sail : Tug, U8 -> Tug
sail = |boat, code|
    if boat.snag != "" {
        { ..boat, snag: "", helm: code }
    } else {
        burst = code >= 71
        bursts = if burst { boat.bursts - 1 } else { boat.bursts }
        ready = { ..boat, helm: 65, bursts: bursts }
        first = advance(ready, (code - 65) % 3, code >= 68 and code < 71)
        if burst and first.snag == "" and first.distance < 14 {
            advance(first, 0, Bool.False)
        } else {
            first
        }
    }

race : Model, U8, U8 -> Model
race = |m, a, b|
    if over(m) or !valid(m.a, a) or !valid(m.b, b) {
        m
    } else {
        {
            a: sail(m.a, a),
            b: sail(m.b, b),
            tape: List.append(List.append(m.tape, a), b),
        }
    }

clock : Str -> Bool
clock = |key|
    if key == "tick" or key == "time.tick" { Bool.True }
    else {
        match RocJson.decode(key) {
            Ok(doc) => match RocJson.get(doc, "cap") {
                Ok(cap) => match RocJson.as_string(cap) {
                    Ok(name) => name == "time.tick"
                    Err(_) => Bool.False
                }
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
    }

# Solo arcade mode: C launches against the CPU tug. Helm 64 ('@', moored)
# on B is the CPU sentinel: each tick the CPU searches every helm code,
# sails it in simulation, and picks the one that gains the most distance
# with the fewest new snags (bursting only when trailing A). The chosen
# code enters the tape like any human command, so replays stay canonical.
cpu_score : Tug, U8 -> U64
cpu_score = |boat, code| {
    next = sail(boat, code)
    gained = next.distance - boat.distance
    snagged = if next.snag == "" { 0 } else { 1 }
    gained * 10 + (1 - snagged) * 5
}

cpu_code : Model -> U8
cpu_code = |m| {
    codes = if m.b.distance + 2 <= m.a.distance and m.b.bursts > 0 {
        [65, 66, 67, 68, 69, 70, 71, 72, 73]
    } else {
        [65, 66, 67, 68, 69, 70]
    }
    List.fold(codes, 65, |best, code|
        if valid(m.b, code) and cpu_score(m.b, code) > cpu_score(m.b, best) { code } else { best })
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(0) }
    else if over(m) or List.len(Str.to_utf8(key)) > 512 { m }
    else if m.a.helm == 64 {
        if key == "w" or key == "i" {
            launched = { ..moored, helm: 65 }
            { ..m, a: launched, b: launched }
        } else if key == "c" {
            { ..m, a: { ..moored, helm: 65 }, b: moored }
        } else { m }
    } else if key == "w" or key == "a" or key == "s" or key == "d" or key == "x" {
        { ..m, a: steer(m.a, key) }
    } else if (key == "i" or key == "j" or key == "k" or key == "l" or key == "m") and m.b.helm != 64 {
        { ..m, b: steer(m.b, key) }
    } else if clock(key) {
        if m.b.helm == 64 {
            next = race(m, m.a.helm, cpu_code(m))
            { ..next, b: { ..next.b, helm: 64 } }
        } else {
            race(m, m.a.helm, m.b.helm)
        }
    } else { m }

channel : Tug, Str, Str, U64 -> Str
channel = |boat, tug, tow, row| {
    cells = List.map([0, 1, 2, 3, 4], |col|
        if row == boat.distance + 1 and col == boat.bow { tug }
        else if row == boat.distance and col == boat.stern { tow }
        else if row >= 14 { "=" }
        else if pile(row, col) { "#" }
        else { "." })
    water = Str.join_with(cells, " ")
    "| ${water} |"
}

panel : Tug, Str -> Str
panel = |boat, name| {
    turn = boat.helm % 3
    heading = if boat.helm == 64 { "-" } else if turn == 0 { "<" } else if turn == 1 { ">" } else { "^" }
    mode = if boat.helm >= 71 { "+" } else if boat.helm >= 68 { "~" } else { " " }
    notice = if boat.snag == "" { "    " } else if boat.snag == "tow" { "tow " } else { boat.snag }
    "${name} ${heading}${mode} x${boat.bursts.to_str()} ${notice}"
}

elapsed : Model -> U64
elapsed = |m| List.len(m.tape) / 2

view : Model -> Str
view = |m| {
    rows = List.map_with_index(List.repeat("", 16), |_z, i| {
        a = channel(m.a, "A", "a", 15 - i)
        b = channel(m.b, "B", "b", 15 - i)
        "  ${a}    ${b}"
    })
    board = Str.join_with(rows, "\n")
    status =
        if over(m) { if winner(m) == "draw" { "Tie! reset to rematch" } else { "${winner(m)} wins! reset to rematch" } }
        else if m.a.helm == 64 { "C solo vs CPU. W/I two-player. Tow to =" }
        else if m.b.helm == 64 { "CPU tug racing. Keep clear of # and |" }
        else { "Keep tug and tow clear of # and |" }
    ticks = elapsed(m).to_str()
    left = panel(m.a, "A")
    right = panel(m.b, "B")
    "DOCKYARD DASH   Tick ${ticks}\n  ${left}     ${right}\n${board}\nAD / JL turn    WI straight\nS/K winch ~     X/M burst +\n${status}"
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |m| if over(m) or m.a.helm == 64 { "{}" } else { "{\"v\":1,\"subscribe\":[\"time.tick:600\"],\"requests\":[]}" }

records : Model -> Str
records = |m| {
    a = m.a.distance.to_str()
    b = m.b.distance.to_str()
    result = winner(m)
    ticks = elapsed(m).to_str()
    "{\"a\":${a},\"b\":${b},\"ticks\":${ticks},\"a_hits\":${m.a.hits.to_str()},\"b_hits\":${m.b.hits.to_str()},\"app_result\":{\"app_id\":\"dockyard-dash\",\"result_kind\":\"match\",\"players\":[\"A\",\"B\"],\"outcome\":\"${result}\",\"summary\":\"${result} after ${ticks} ticks, A ${a}/14, B ${b}/14\"}}"
}

# D1, both queued helms, then one pair per tick. Even with a snag
# after every move both barges cover 14 rows within 28 ticks.
snapshot : Model -> Str
snapshot = |m|
    match Str.from_utf8(List.concat([68, 49, m.a.helm, m.b.helm], m.tape)) {
        Ok(text) => text
        Err(_) => ""
    }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, index| match List.get(bytes, index) {
    Ok(code) => code
    Err(_) => 0
}

pending : Tug, U8 -> Tug
pending = |boat, code| { ..boat, helm: code }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 4 or n > 60 or n % 2 != 0 or byte_at(bytes, 0) != 68 or byte_at(bytes, 1) != 49 {
        init(0)
    } else {
        a = byte_at(bytes, 2)
        b = byte_at(bytes, 3)
        tape = List.drop_first(bytes, 4)
        indices = List.map_with_index(tape, |_z, i| i)
        m = List.fold(indices, init(0), |prior, i|
            if i % 2 == 0 { race(prior, byte_at(tape, i), byte_at(tape, i + 1)) } else { prior })
        candidate = if !(valid(m.a, a) or a == 64) or !(valid(m.b, b) or b == 64) { m } else {
            { ..m, a: pending(m.a, a), b: pending(m.b, b) }
        }
        if snapshot(candidate) == text { candidate } else { init(0) }
    }
}

run : List(Str) -> Model
run = |events| List.fold(events, init(0), |m, ev| update(m, 1, ev))

expect run(["tick", "a", "m"]) == init(0) and wants(init(0)) == "{}"
expect run(["w", "a", "m", "tick"]) == run(["i", "m", "a", "{\"cap\":\"time.tick\"}"])
expect run(["w", "d", "x", "tick"]).a.distance == 1
expect run(["w", "d", "x", "tick"]).a.snag == "hull"
expect run(["w", "x", "tick", "x", "tick"]).a.bursts == 0

# At (row 2, lane 3) a piling catches the stern alone as A turns
# left. Hauling it to the previous bow position prevents the snag.
expect {
    free = run(["w", "tick", "a", "tick"])
    tight = run(["w", "tick", "s", "a", "time.tick"])
    snagged = free.a.bow == 1 and free.a.stern == 3 and free.a.snag == "tow"
    snagged and tight.a.bow == 1 and tight.a.stern == 2 and tight.a.snag == ""
}
expect {
    caught = run(["w", "tick", "a", "tick", "x"])
    next = update(caught, 1, "tick")
    held = next.a.distance == 2 and next.b.distance == 3 and next.a.snag == ""
    held and next.a.helm == 71 and restore(snapshot(caught)) == caught
}

finish : Model
finish = run(List.concat(["w", "x"], List.repeat("tick", 17)))

expect winner(finish) == "A" and finish.a.distance == 14 and finish.b.distance == 13
expect finish.a.hits == 4 and finish.b.hits == 4
expect winner(run(List.concat(["i", "m"], List.repeat("tick", 17)))) == "B"
expect winner(run(List.concat(["w"], List.repeat("tick", 17)))) == "in_progress"
expect winner(run(List.concat(["w"], List.repeat("tick", 18)))) == "draw"
expect update(finish, 2, "tick") == finish and wants(finish) == "{}"
expect update(finish, 2, "reset") == init(0)
expect restore(snapshot(finish)) == finish
expect restore("D2AA") == init(0)
expect restore("D1AAA") == init(0)
expect restore("D1AAGAGAGA") == init(0)
expect restore("${snapshot(finish)}AA") == init(0)

# Solo CPU oracles: C launches a CPU tug that sails itself, avoids the
# opening pilings better than a straight helm, and replays canonically.
solo_dash : Model
solo_dash = run(List.concat(["c"], List.repeat("tick", 18)))
expect solo_dash.b.helm == 64 and solo_dash.b.distance >= 10
expect restore(snapshot(solo_dash)) == solo_dash
expect run(["c", "j", "tick"]).b.helm == 64
expect Str.contains(view(run(["c"])), "CPU tug")
