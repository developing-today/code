import lib.RocJson
import lib.RocText

# A compact, deterministic single-runway sequencing puzzle. Fuel is a
# landing deadline measured in ticks; the runway needs two full ticks
# between accepted landings.
Plane : { name : Str, arrival : U64, fuel : U64, landed : Bool }
Model : {
    seed : U64,
    ticks : U64,
    runway_free : U64,
    planes : List(Plane),
    landed : U64,
    points : U64,
    tape : Str,
    outcome : Str,
}

Game := {}. {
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

at : List(Plane), U64 -> Plane
at = |items, i| match List.get(items, i) {
    Ok(plane) => plane
    Err(_) => { name: "?", arrival: 0, fuel: 0, landed: Bool.True }
}

put : List(Plane), U64, Plane -> List(Plane)
put = |items, i, plane| match List.set(items, i, plane) {
    Ok(updated) => updated
    Err(_) => items
}

init : U64 -> Model
init = |seed| {
    # A save holds two digits of the seed, so the deadlines use only those:
    # they shift without changing order. B is deliberately the most urgent
    # arrival in the reference schedule.
    kept = seed % 100
    {
        seed: kept,
        ticks: 0,
        runway_free: 0,
        planes: [
            { name: "A", arrival: 1, fuel: 6 + kept % 3, landed: Bool.False },
            { name: "B", arrival: 0, fuel: 2 + kept % 3, landed: Bool.False },
            { name: "C", arrival: 2, fuel: 8 + kept % 3, landed: Bool.False },
        ],
        landed: 0,
        points: 0,
        tape: "",
        outcome: "in_progress",
    }
}

land : Model, U64 -> Model
land = |m, i|
    if m.outcome != "in_progress" or i >= 3 {
        m
    } else {
        plane = at(m.planes, i)
        if plane.landed or m.ticks < plane.arrival or m.ticks < m.runway_free or m.ticks >= plane.fuel {
            m
        } else {
            planes = put(m.planes, i, { ..plane, landed: Bool.True })
            landed = m.landed + 1
            score = m.points + plane.fuel - m.ticks
            outcome = if landed == 3 { "won" } else { "in_progress" }
            { ..m, planes: planes, landed: landed, points: score,
                runway_free: m.ticks + 2, tape: "${m.tape}${key(i)}", outcome: outcome }
        }
    }

key : U64 -> Str
key = |i| if i == 0 { "a" } else if i == 1 { "b" } else { "c" }

tick : Model -> Model
tick = |m|
    if m.outcome != "in_progress" { m }
    else {
        ticks = m.ticks + 1
        expired = List.any(m.planes, |plane| !plane.landed and ticks >= plane.fuel)
        outcome = if expired { "lost" } else { "in_progress" }
        { ..m, ticks: ticks, tape: "${m.tape}.", outcome: outcome }
    }

clock : Str -> Bool
clock = |event|
    match RocJson.decode(event) {
        Ok(doc) =>
            match RocJson.get(doc, "cap") {
                Ok(cap) =>
                    match RocJson.as_string(cap) {
                        Ok(name) => name == "time.tick"
                        Err(_) => Bool.False
                    }
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }

update : Model, U64, Str -> Model
update = |m, player, event|
    if event == "reset" and player > 0 { init(m.seed) }
    else if event == "tick" or clock(event) { tick(m) }
    else if player == 0 or m.outcome != "in_progress" { m }
    else if event == "a" { land(m, 0) }
    else if event == "b" { land(m, 1) }
    else if event == "c" { land(m, 2) }
    else { m }

view : Model -> Str
view = |m| {
    rows = List.map_with_index(m.planes, |plane, i| {
        status = if plane.landed { "LANDED" } else if m.ticks >= plane.fuel { "FUEL OUT" } else { "FUEL ${ (plane.fuel - m.ticks).to_str() }" }
        "${key(i)}  ARRIVES ${plane.arrival.to_str()}  ${status}"
    })
    tower = if m.ticks < m.runway_free { "Runway clear in ${ (m.runway_free - m.ticks).to_str() } ticks" } else { "Runway available" }
    result = if m.outcome == "won" { "All three arrivals sequenced!" } else if m.outcome == "lost" { "Fuel exhausted. Reset to retry." } else { "A/B/C land   wait for time ticks" }
    "TOWER CONTROL\nTick ${m.ticks.to_str()}   Score ${m.points.to_str()}\n${Str.join_with(rows, "\n")}\n${tower}\n${result}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m|
    if m.outcome == "in_progress" { "{\"v\":1,\"subscribe\":[\"time.tick:1000\"],\"requests\":[]}" }
    else { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" }

records : Model -> Str
records = |m| {
    summary = "Tower Control ${m.outcome} / ${m.landed.to_str()} arrivals / ${m.points.to_str()} points"
    "{\"ticks\":${m.ticks.to_str()},\"landed\":${m.landed.to_str()},\"score\":${m.points.to_str()},\"app_result\":{\"app_id\":\"atc-sequencing\",\"result_kind\":\"completion\",\"players\":[\"tower\"],\"outcome\":\"${m.outcome}\",\"score\":${m.points.to_str()},\"summary\":\"${summary}\"}}"
}

pair : U64 -> Str
pair = |n| RocText.zero_pad(n, 2)

snapshot : Model -> Str
snapshot = |m| "A1${pair(m.seed)}${m.tape}"

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => ""
}

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(as_text(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 999
}

play : Model, Str -> Model
play = |m, events| List.fold(Str.to_utf8(events), m, |state, byte| {
    event = as_text([byte])
    update(state, 1, if event == "." { "tick" } else { event })
})

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    if size < 4 or size > 64 or as_text(List.sublist(bytes, { start: 0, len: 2 })) != "A1" {
        init(0)
    } else {
        seed = number(bytes, 2)
        if seed >= 100 { init(0) }
        else {
            resumed = play(init(seed), as_text(List.drop_first(bytes, 4)))
            if snapshot(resumed) == text { resumed } else { init(0) }
        }
    }
}

# The only winning sequence lands B at tick 0, A at tick 2, and C at
# tick 4. Invalid commands and out-of-order events do not alter the tape.
play_events : Model, List(Str) -> Model
play_events = |m, events| List.fold(events, m, |state, event| update(state, 1, event))
solution : Model
solution = play_events(init(0), ["b", "tick", "tick", "a", "tick", "tick", "c"])
# A clock-sized seed keeps its deadlines after a reload: 1766560023757 is 1
# more than a multiple of 3, but its last two digits, 57, are not.
expect {
    waiting = play_events(init(1766560023757), ["b", "tick", "tick"])
    restore(snapshot(waiting)) == waiting and init(1766560023757) == init(57)
}
checkpoint : Model
checkpoint = play_events(init(0), ["b", "tick", "tick", "a"])

expect {
    opening = init(0)
    opening.ticks == 0 and opening.landed == 0 and at(opening.planes, 1).fuel == 2
    and update(opening, 0, "b") == opening
    and update(opening, 0, "{\"cap\":\"time.tick\"}").ticks == 1
    and update(opening, 1, "?") == opening
    and update(opening, 1, "a") == opening
    and update(opening, 1, "c") == opening
}

expect {
    first = update(init(0), 1, "b")
    first.landed == 1 and first.points == 2 and first.runway_free == 2
    and update(first, 1, "a") == first
    and update(first, 1, "tick").ticks == 1
    and update(first, 1, "tick").tape == "b."
}

expect {
    solution.outcome == "won" and solution.ticks == 4 and solution.landed == 3
    and solution.points == 10 and at(solution.planes, 0).landed
    and at(solution.planes, 1).landed and at(solution.planes, 2).landed
    and update(solution, 1, "tick") == solution
    and tick(tick(init(0))).outcome == "lost"
}

expect snapshot(checkpoint) == "A100b..a"
expect restore(snapshot(checkpoint)) == checkpoint
expect play(restore(snapshot(checkpoint)), "..c") == solution
expect records(play(restore(snapshot(checkpoint)), "..c")) == records(solution)
expect restore("junk") == init(0)
expect restore("A199b") == update(init(99), 1, "b")
expect restore("A100a") == update(init(0), 1, "a")
expect restore("A100z") == init(0)

expect {
    seeded = init(5)
    repeated = play_events(seeded, ["b", "tick", "tick", "a", "tick", "tick", "c"])
    repeated_again = play_events(seeded, ["b", "tick", "tick", "a", "tick", "tick", "c"])
    repeated.outcome == "won" and restore(snapshot(repeated)) == repeated
    and snapshot(repeated) == snapshot(repeated_again)
    and Str.contains(wants(init(0)), "time.tick")
    and layout(init(0), 320, 400) == view(init(0))
    and Str.contains(records(solution), "\"outcome\":\"won\"")
}
