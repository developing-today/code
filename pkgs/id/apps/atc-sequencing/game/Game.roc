import lib.RocJson
import lib.RocText

# A compact, deterministic single-runway sequencing puzzle across three
# escalating shifts (waves). Fuel is a landing deadline measured in ticks;
# the runway needs two full ticks between accepted landings. Clearing a
# shift banks a bonus and starts the next, busier schedule; clearing the
# third shift wins the game.
Plane : { name : Str, arrival : U64, fuel : U64, landed : Bool }
Model : {
    seed : U64,
    wave : U64,
    ticks : U64,
    runway_free : U64,
    planes : List(Plane),
    landed : U64,
    points : U64,
    tape : Str,
    outcome : Str,
    paused : Bool,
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

# The schedule for a shift. `s` (seed % 3) shifts every fuel deadline by
# the same amount, so the landing order a schedule demands never changes
# with the seed. Shift 1 is the gentle three-plane opener; shift 2 adds
# two planes with more slack; shift 3 has seven planes on tight fuel.
planes_for : U64, U64 -> List(Plane)
planes_for = |wave, s|
    if wave == 2 {
        [
            { name: "A", arrival: 2, fuel: 9 + s, landed: Bool.False },
            { name: "B", arrival: 0, fuel: 3 + s, landed: Bool.False },
            { name: "C", arrival: 4, fuel: 11 + s, landed: Bool.False },
            { name: "D", arrival: 1, fuel: 5 + s, landed: Bool.False },
            { name: "E", arrival: 6, fuel: 13 + s, landed: Bool.False },
        ]
    } else if wave == 3 {
        [
            { name: "A", arrival: 3, fuel: 6 + s, landed: Bool.False },
            { name: "B", arrival: 0, fuel: 2 + s, landed: Bool.False },
            { name: "C", arrival: 7, fuel: 10 + s, landed: Bool.False },
            { name: "D", arrival: 1, fuel: 4 + s, landed: Bool.False },
            { name: "E", arrival: 9, fuel: 12 + s, landed: Bool.False },
            { name: "F", arrival: 5, fuel: 8 + s, landed: Bool.False },
            { name: "G", arrival: 11, fuel: 14 + s, landed: Bool.False },
        ]
    } else {
        [
            { name: "A", arrival: 1, fuel: 6 + s, landed: Bool.False },
            { name: "B", arrival: 0, fuel: 2 + s, landed: Bool.False },
            { name: "C", arrival: 2, fuel: 8 + s, landed: Bool.False },
        ]
    }

init : U64 -> Model
init = |seed| {
    # A save holds two digits of the seed, so the deadlines use only those:
    # they shift without changing order. B is deliberately the most urgent
    # arrival in the opening schedule.
    kept = seed % 100
    {
        seed: kept,
        wave: 1,
        ticks: 0,
        runway_free: 0,
        planes: planes_for(1, kept % 3),
        landed: 0,
        points: 0,
        tape: "",
        outcome: "in_progress",
        paused: Bool.False,
    }
}

key : U64 -> Str
key = |i|
    if i == 0 { "a" }
    else if i == 1 { "b" }
    else if i == 2 { "c" }
    else if i == 3 { "d" }
    else if i == 4 { "e" }
    else if i == 5 { "f" }
    else if i == 6 { "g" }
    else { "?" }

land : Model, U64 -> Model
land = |m, i|
    if m.outcome != "in_progress" or i >= List.len(m.planes) {
        m
    } else {
        plane = at(m.planes, i)
        if plane.landed or m.ticks < plane.arrival or m.ticks < m.runway_free or m.ticks >= plane.fuel {
            m
        } else {
            planes = put(m.planes, i, { ..plane, landed: Bool.True })
            landed = m.landed + 1
            # ticks < fuel here, so the subtraction cannot underflow.
            # Landing with two or fewer ticks of fuel to spare is a
            # close call and earns a flat 5-point urgent bonus.
            remaining = plane.fuel - m.ticks
            landing_points = remaining + (if remaining <= 2 { 5 } else { 0 })
            cleared = landed == List.len(m.planes)
            bonus = if cleared { 25 * m.wave } else { 0 }
            score = m.points + landing_points + bonus
            tape = "${m.tape}${key(i)}"
            if cleared and m.wave != 3 {
                # Next shift: fresh schedule and clock, score and tape
                # carry over.
                { ..m, wave: m.wave + 1, ticks: 0, runway_free: 0,
                    planes: planes_for(m.wave + 1, m.seed % 3), landed: 0,
                    points: score, tape: tape, outcome: "in_progress" }
            } else {
                outcome = if cleared { "won" } else { "in_progress" }
                { ..m, planes: planes, landed: landed, points: score,
                    runway_free: m.ticks + 2, tape: tape, outcome: outcome }
            }
        }
    }

tick : Model -> Model
tick = |m|
    if m.outcome != "in_progress" or m.paused { m }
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
    else if event == "help" or event == "?" { m }
    else if event == "n" and player > 0 and m.outcome == "won" {
        { ..m, wave: 4, ticks: 0, runway_free: 0, planes: planes_for(3, m.seed % 3),
            landed: 0, tape: "${m.tape}n", outcome: "in_progress", paused: Bool.False }
    }
    else if event == "tick" or clock(event) { tick(m) }
    else if player == 0 or m.outcome != "in_progress" { m }
    else if event == "pause" or event == "p" or event == "P" { { ..m, paused: !m.paused } }
    else if m.paused { m }
    else if event == "a" { land(m, 0) }
    else if event == "b" { land(m, 1) }
    else if event == "c" { land(m, 2) }
    else if event == "d" { land(m, 3) }
    else if event == "e" { land(m, 4) }
    else if event == "f" { land(m, 5) }
    else if event == "g" { land(m, 6) }
    else { m }

help_text : Str -> Str
help_text = |last_key| "Help (?/help): a-${last_key} land arrived plane (2-tick runway cooldown; <=2 fuel gives +5 bonus) | p/P/pause freeze clock | tick step | n endless after win | reset restart"

view : Model -> Str
view = |m| {
    rows = List.map_with_index(m.planes, |plane, i| {
        status = if plane.landed { "LANDED" } else if m.ticks >= plane.fuel { "FUEL OUT" } else { "FUEL ${ (plane.fuel - m.ticks).to_str() }" }
        urgent = if plane.landed or m.ticks < plane.arrival or m.ticks >= plane.fuel { "" } else if plane.fuel - m.ticks <= 2 { " !! " } else { "" }
        "${key(i)}  ARRIVES ${plane.arrival.to_str()}  ${status}${urgent}"
    })
    last_key = key(if List.len(m.planes) > 0 { List.len(m.planes) - 1 } else { 0 })
    tower = if m.ticks < m.runway_free { "Runway clear in ${ (m.runway_free - m.ticks).to_str() } ticks" } else { "Runway available" }
    controls = "Controls: a-${last_key} land  p/pause  reset  tick advances clock"
    paused_tag = if m.paused { "  PAUSED" } else { "" }
    result =
        if m.outcome == "won" { "All shifts cleared! You won. N endless tower, reset to play again." }
        else if m.outcome == "lost" { "Fuel exhausted on shift ${m.wave.to_str()}/3. Reset to retry." }
        else if m.paused { "PAUSED — p/pause resume  reset restart" }
        else if m.landed == 0 and m.wave > 1 and m.ticks == 0 { "Shift cleared! ${controls}" }
        else { controls }
    "TOWER CONTROL  Shift ${m.wave.to_str()}${if m.wave <= 3 { "/3" } else { " endless" }}${paused_tag}\nTick ${m.ticks.to_str()}   Score ${m.points.to_str()}   Landed ${m.landed.to_str()}/${(List.len(m.planes)).to_str()}\n${Str.join_with(rows, "\n")}\n${tower}\n${result}\n${help_text(last_key)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |m| {
    # The clock speeds up each shift: 1000, then 800, then 600 ms.
    speed = if m.wave == 1 { "1000" } else if m.wave == 2 { "800" } else if m.wave >= 9 { "300" } else { (600 - 50 * (m.wave - 3)).to_str() }
    if m.outcome == "in_progress" and !m.paused { "{\"v\":1,\"subscribe\":[\"time.tick:${speed}\"],\"requests\":[]}" }
    else { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" }
}

records : Model -> Str
records = |m| {
    paused_json = if m.paused { "true" } else { "false" }
    last_key = key(if List.len(m.planes) > 0 { List.len(m.planes) - 1 } else { 0 })
    summary = "Tower Control shift ${m.wave.to_str()}/3 ${m.outcome} / ${m.landed.to_str()} arrivals / ${m.points.to_str()} points"
    "{\"ticks\":${m.ticks.to_str()},\"wave\":${m.wave.to_str()},\"landed\":${m.landed.to_str()},\"score\":${m.points.to_str()},\"paused\":${paused_json},\"help\":\"${help_text(last_key)}\",\"app_result\":{\"app_id\":\"atc-sequencing\",\"result_kind\":\"completion\",\"players\":[\"tower\"],\"outcome\":\"${m.outcome}\",\"score\":${m.points.to_str()},\"summary\":\"${summary}\"}}"
}

snapshot : Model -> Str
snapshot = |m| {
    suffix = if m.paused { "P" } else { "" }
    "A1${RocText.zero_pad(m.seed, 2)}${m.tape}${suffix}"
}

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
    is_paused = size >= 5 and (List.get(bytes, size - 1) ?? 0) == 80
    body = if is_paused { List.drop_last(bytes, 1) } else { bytes }
    body_size = List.len(body)
    if body_size < 4 or body_size > 240 or as_text(List.sublist(body, { start: 0, len: 2 })) != "A1" {
        init(0)
    } else {
        seed = number(body, 2)
        if seed >= 100 { init(0) }
        else {
            replayed = play(init(seed), as_text(List.drop_first(body, 4)))
            resumed = if is_paused and replayed.outcome == "in_progress" { { ..replayed, paused: Bool.True } } else { replayed }
            if snapshot(resumed) == text { resumed } else { init(0) }
        }
    }
}

# Seed 0, shift 1: land B at tick 0 (fuel 2, close call: 2 + 5), A at
# tick 2 (fuel 6: 4), C at tick 4 (fuel 8: 4), plus the 25-point shift
# bonus = 40 points, and shift 2 begins. Invalid commands and
# out-of-order events do not alter the tape.
play_events : Model, List(Str) -> Model
play_events = |m, events| List.fold(events, m, |state, event| update(state, 1, event))
solution : Model
solution = play_events(init(0), ["b", "tick", "tick", "a", "tick", "tick", "c"])
# Shift 2 from its start: B at 0 (fuel 3: 3), D at 2 (fuel 5: 3), A at 4
# (fuel 9: 5), C at 6 (fuel 11: 5), E at 8 (fuel 13: 5), plus the
# 50-point shift bonus = 71 more, 111 cumulative, and shift 3 begins.
shift2_cleared : Model
shift2_cleared = play_events(solution, ["b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "c", "tick", "tick", "e"])
# Shift 3: every landing is a close call with exactly 2 ticks to spare
# (2 + 5 = 7 each, seven planes = 49), plus the final 75-point shift
# bonus: 111 + 49 + 75 = 235 points and the game is won.
campaign : Model
campaign = play_events(shift2_cleared, ["b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "f", "tick", "tick", "c", "tick", "tick", "e", "tick", "tick", "g"])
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
    opening.wave == 1 and opening.ticks == 0 and opening.landed == 0
    and at(opening.planes, 1).fuel == 2 and List.len(opening.planes) == 3
    and update(opening, 0, "b") == opening
    and update(opening, 0, "{\"cap\":\"time.tick\"}").ticks == 1
    and update(opening, 1, "?") == opening
    and update(opening, 1, "h") == opening
    and update(opening, 1, "a") == opening
    and update(opening, 1, "c") == opening
    and Str.contains(view(opening), "TOWER CONTROL  Shift 1/3")
    and Str.contains(view(opening), "b  ARRIVES 0  FUEL 2 !! ")
}

expect {
    first = update(init(0), 1, "b")
    first.landed == 1 and first.points == 7 and first.runway_free == 2
    and update(first, 1, "a") == first
    and update(first, 1, "tick").ticks == 1
    and update(first, 1, "tick").tape == "b."
}

expect {
    solution.outcome == "in_progress" and solution.wave == 2
    and solution.ticks == 0 and solution.landed == 0
    and solution.points == 40 and List.len(solution.planes) == 5
    and at(solution.planes, 3).fuel == 5 and at(solution.planes, 4).arrival == 6
    and Str.contains(view(solution), "Shift cleared!")
    and tick(tick(init(0))).outcome == "lost"
}

expect snapshot(checkpoint) == "A100b..a"
expect restore(snapshot(checkpoint)) == checkpoint
expect play(restore(snapshot(checkpoint)), "..c") == solution
expect records(play(restore(snapshot(checkpoint)), "..c")) == records(solution)
expect restore("junk") == init(0)
expect restore("A199b") == update(init(99), 1, "b")
expect restore("A100a") == update(init(0), 1, "a")
expect restore("A100z") == init(0) and restore("A100h") == init(0)

expect {
    shift2_cleared.outcome == "in_progress" and shift2_cleared.wave == 3
    and shift2_cleared.ticks == 0 and shift2_cleared.landed == 0
    and shift2_cleared.points == 111 and List.len(shift2_cleared.planes) == 7
    and at(shift2_cleared.planes, 6).arrival == 11
    and at(shift2_cleared.planes, 6).fuel == 14
}

expect {
    campaign.outcome == "won" and campaign.wave == 3
    and campaign.ticks == 12 and campaign.landed == 7
    and campaign.points == 235
    and at(campaign.planes, 0).landed and at(campaign.planes, 6).landed
    and update(campaign, 1, "tick") == campaign
    and Str.contains(records(campaign), "\"outcome\":\"won\"")
    and Str.contains(records(campaign), "\"wave\":3")
    and Str.contains(records(campaign), "shift 3/3")
    and Str.contains(view(campaign), "All shifts cleared!")
}

expect {
    Str.contains(wants(init(0)), "time.tick:1000")
    and Str.contains(wants(solution), "time.tick:800")
    and Str.contains(wants(shift2_cleared), "time.tick:600")
    and Str.contains(wants(campaign), "time.tick") == Bool.False
}

expect {
    idle = play_events(solution, ["tick", "tick", "tick"])
    idle.outcome == "lost" and idle.wave == 2 and idle.ticks == 3
    and Str.contains(view(idle), "Fuel exhausted on shift 2/3")
}

expect snapshot(campaign) == "A100b..a..cb..d..a..c..eb..d..a..f..c..e..g"
expect restore(snapshot(campaign)) == campaign

expect {
    seeded = init(5)
    repeated = play_events(seeded, ["b", "tick", "tick", "a", "tick", "tick", "c"])
    repeated_again = play_events(seeded, ["b", "tick", "tick", "a", "tick", "tick", "c"])
    repeated.outcome == "in_progress" and repeated.wave == 2
    and repeated.points == 41 and restore(snapshot(repeated)) == repeated
    and snapshot(repeated) == snapshot(repeated_again)
    and layout(init(0), 320, 400) == view(init(0))
}

# Oracle: controls legend accurately names per-shift accepted commands and pause/reset.
expect {
    v1 = view(init(0))
    v2 = view(solution)
    v3 = view(shift2_cleared)
    Str.contains(v1, "Controls: a-c land  p/pause  reset  tick advances clock")
    and Str.contains(v2, "Controls: a-e land  p/pause  reset  tick advances clock")
    and Str.contains(v3, "Controls: a-g land  p/pause  reset  tick advances clock")
    and !Str.contains(v1, "\u(001b)")
}

# Oracle: pause/resume state machine — freezes ticks, host time.tick, and landings;
# drops wants subscription while paused; resumes cleanly; ignores player 0 and post-game.
expect {
    opening = init(0)
    paused = update(opening, 1, "pause")
    resumed = update(paused, 1, "p")
    re_paused = update(resumed, 1, "P")
    paused.paused
    and !resumed.paused
    and re_paused.paused
    and resumed == opening
    and update(opening, 0, "p") == opening
    and update(paused, 1, "tick") == paused
    and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
    and update(paused, 1, "b") == paused
    and Str.contains(wants(paused), "time.tick") == Bool.False
    and Str.contains(wants(resumed), "time.tick:1000")
    and Str.contains(view(paused), "PAUSED")
    and Str.contains(view(paused), "p/pause resume")
    and Str.contains(records(paused), "\"paused\":true")
    and update(paused, 1, "reset") == opening
    and update(resumed, 1, "tick").ticks == 1
    and update(campaign, 1, "pause") == campaign
}

# Oracle: paused snapshots round-trip cleanly and malformed double-P fails closed.
expect {
    paused_mid = update(checkpoint, 1, "p")
    paused_zero = update(init(0), 1, "pause")
    snapshot(paused_mid) == "A100b..aP"
    and restore(snapshot(paused_mid)) == paused_mid
    and restore("A100P") == paused_zero
    and restore("A100b..aPP") == init(0)
    and restore("A100P").paused
    and !restore(snapshot(campaign)).paused
}

# Oracle: unrecognized inputs are safe no-ops without mutating state.
expect {
    m0 = init(7)
    update(m0, 1, "?") == m0
    and update(m0, 1, "invalid") == m0
    and update(m0, 1, "h") == m0
    and update(m0, 1, "") == m0
}

# Oracle: help and ? are non-mutating across opening, paused, and won states,
# and expose accurate shift-specific guidance in view and records.
expect {
    opening = init(0)
    paused = update(opening, 1, "p")
    v1 = view(opening)
    v2 = view(solution)
    v3 = view(shift2_cleared)
    update(opening, 1, "help") == opening
    and update(opening, 1, "?") == opening
    and update(paused, 1, "help") == paused
    and update(paused, 1, "?") == paused
    and update(campaign, 1, "help") == campaign
    and snapshot(update(checkpoint, 1, "help")) == snapshot(checkpoint)
    and Str.contains(v1, "Help (?/help): a-c land")
    and Str.contains(v1, "2-tick runway cooldown")
    and Str.contains(v2, "a-e land")
    and Str.contains(v3, "a-g land")
    and Str.contains(records(opening), "\"help\":\"Help (?/help): a-c land")
}

# Oracle (multi-seed invariant): pause + K ticks + resume + restore matches direct play.
expect List.all([0, 1, 2, 17, 57, 99], |seed| {
    mid = play_events(init(seed), ["b", "tick"])
    paused = update(mid, 1, "p")
    frozen = play_events(paused, ["tick", "{\"cap\":\"time.tick\"}", "a", "c"])
    restored = restore(snapshot(frozen))
    resumed = update(restored, 1, "pause")
    frozen == paused
    and restored == paused
    and update(resumed, 1, "tick") == update(mid, 1, "tick")
})

# Endless tower: N after the win opens shift 4 (550 ms clock);
# clearing it banks 49 + 100 and opens shift 5.
expect {
    endless = update(campaign, 1, "n")
    cleared4 = play_events(endless, ["b", "tick", "tick", "d", "tick", "tick", "a", "tick", "tick", "f", "tick", "tick", "c", "tick", "tick", "e", "tick", "tick", "g"])
    endless.wave == 4 and endless.points == 235 and endless.outcome == "in_progress"
    and Str.contains(wants(endless), "time.tick:550")
    and cleared4.wave == 5 and cleared4.points == 384
    and restore(snapshot(cleared4)) == cleared4
}
