# Cistern Keep. The distributor can pass six units per night, split
# evenly. Unused shares stay upstream, where only two units can wait.
import lib.RocText

Model : {
    shift : U64,
    pos : U64,
    gates : U64,
    tanks : List(U64),
    basin : U64,
    night : U64,
    rain : U64,
    spilled : U64,
    drawn : U64,
    phase : Str,
    dry : Str,
    journal : Str,
    show_help : Bool,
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

init : U64 -> Model
init = |seed| {
    shift: seed % 4, pos: 0, gates: 0, tanks: [4, 4, 4, 4],
    basin: 0, night: 0, rain: 0, spilled: 0, drawn: 0,
    phase: "in_progress", dry: "", journal: "", show_help: Bool.False,
}

sites : List(U64)
sites = [0, 1, 2, 3]

name : U64 -> Str
name = |p| if p == 0 { "Mill" } else if p == 1 { "Port" } else if p == 2 { "Hall" } else { "Farm" }

amount : List(U64), U64 -> U64
amount = |values, p| match List.get(values, p) {
    Ok(n) => n
    Err(_) => 0
}

total : List(U64) -> U64
total = |values| List.fold(values, 0, |acc, v| acc + v)

least : U64, U64 -> U64
least = |a, b| if a < b { a } else { b }

bit : U64 -> U64
bit = |p| if p == 0 { 1 } else if p == 1 { 2 } else if p == 2 { 4 } else { 8 }

opened : U64, U64 -> Bool
opened = |gates, p| (gates / bit(p)) % 2 == 1

# The extra ration travels clockwise. Every district sees it once
# during the four-night drought, irrespective of the starting seed.
busy : U64, U64 -> U64
busy = |shift, night| amount([1, 3, 2, 0], (shift + night) % 4)

need : Model, U64 -> U64
need = |m, p|
    if m.phase != "in_progress" { 0 }
    else if p == busy(m.shift, m.night) { 2 }
    else { 1 }

weather : Model -> U64
weather = |m|
    if m.phase != "in_progress" or m.night >= 8 { 0 }
    else if m.night % 2 == 0 { 8 }
    else { 4 }

# All transfers use the same pre-flow levels. A blocked outlet
# leaves its share in the basin instead of favoring a later site.
route : Model -> List(U64)
route = |m| {
    count = List.fold(sites, 0, |n, p| if opened(m.gates, p) { n + 1 } else { n })
    share = if count == 0 { 0 } else { least(6, m.basin) / count }
    List.map(sites, |p|
        if opened(m.gates, p) { least(share, 9 - amount(m.tanks, p)) } else { 0 }
    )
}

mask_text : U64 -> Str
mask_text = |n| RocText.zero_pad(n, 2)

# At sundown rain enters, the gates route water, the basin spills,
# then all districts draw together, even on the losing night.
advance : Model -> Model
advance = |m| {
    rain = weather(m)
    supply = m.basin + rain
    flow = route({ ..m, basin: supply })
    left = supply - total(flow)
    basin = least(2, left)
    levels = List.map(sites, |p| amount(m.tanks, p) + amount(flow, p))
    draws = List.map(sites, |p| least(need(m, p), amount(levels, p)))
    tanks = List.map(sites, |p| amount(levels, p) - amount(draws, p))
    dry = List.fold(sites, "", |first, p|
        if first == "" and amount(draws, p) < need(m, p) { name(p) } else { first }
    )
    night = m.night + 1
    phase = if dry != "" { "dry" } else if night == 12 { "survived" } else { "in_progress" }
    {
        ..m,
        tanks: tanks, basin: basin, night: night, rain: m.rain + rain,
        spilled: m.spilled + (left - basin), drawn: m.drawn + total(draws),
        dry: dry, phase: phase, journal: "${m.journal}${mask_text(m.gates)}",
    }
}

# Arrow glyphs / words from on-screen buttons normalize to tape keys.
normalize : Str -> Str
normalize = |key|
    if key == "^" or key == "up" { "w" }
    else if key == "<" or key == "left" { "a" }
    else if key == "v" or key == "down" { "s" }
    else if key == ">" or key == "right" { "d" }
    else if key == "gate" or key == "toggle" or key == "enter" or key == " " { "x" }
    else if key == "night" or key == "advance" { "z" }
    else { key }

score : Model -> U64
score = |m| 10 * m.night + (if m.phase == "survived" { 100 + total(m.tanks) + m.basin } else { 0 })

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize(raw_key)
    if key == "reset" { init(m.shift) }
    else if key == "help" or key == "?" { { ..m, show_help: !m.show_help } }
    else if key == "next" and m.phase == "survived" { init(m.shift + 1) }
    else if m.phase != "in_progress" { m }
    else if key == "w" and m.pos >= 2 { { ..m, pos: m.pos - 2, show_help: Bool.False } }
    else if key == "s" and m.pos < 2 { { ..m, pos: m.pos + 2, show_help: Bool.False } }
    else if key == "a" and m.pos % 2 == 1 { { ..m, pos: m.pos - 1, show_help: Bool.False } }
    else if key == "d" and m.pos % 2 == 0 { { ..m, pos: m.pos + 1, show_help: Bool.False } }
    else if key == "x" {
        gates = if opened(m.gates, m.pos) { m.gates - bit(m.pos) } else { m.gates + bit(m.pos) }
        { ..m, gates: gates, show_help: Bool.False }
    }
    else if key == "z" { { ..advance(m), show_help: Bool.False } }
    else { m }
}

gate : Model, List(U64), U64 -> Str
gate = |m, flow, p| {
    symbol = if opened(m.gates, p) { "v" } else { "-" }
    mark = if p == m.pos { "[${symbol}]" } else { " ${symbol} " }
    "${mark} ${name(p)} +${amount(flow, p).to_str()} -${need(m, p).to_str()}"
}

gauge : U64 -> Str
gauge = |n| {
    bar = List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8], "", |s, i|
        if i < n { "${s}~" } else { "${s}." }
    )
    "    ${bar} ${n.to_str()}"
}

view : Model -> Str
view = |m| {
    rain = weather(m)
    flow = if m.phase == "in_progress" { route({ ..m, basin: m.basin + rain }) } else { [0, 0, 0, 0] }
    title = "CISTERN KEEP   ${m.night.to_str()}/12 nights   SCORE ${score(m).to_str()}"
    header = "Rain +${rain.to_str()}   Basin ${m.basin.to_str()}/2   Spill ${m.spilled.to_str()}"
    row = |p| {
        gates = "${gate(m, flow, p)}    ${gate(m, flow, p + 1)}"
        bars = "${gauge(amount(m.tanks, p))}   ${gauge(amount(m.tanks, p + 1))}"
        "${gates}\n${bars}"
    }
    danger = List.fold(sites, "", |first, p|
        if first == "" and amount(m.tanks, p) + amount(flow, p) < need(m, p) { name(p) } else { first }
    )
    report =
        if m.show_help { "Help: turn-based puzzle. Rain enters, open gates split up to 6 evenly, basin holds 2. Send ? to close." }
        else if m.phase == "dry" { "${m.dry} went dry!  [reset] to retry" }
        else if m.phase == "survived" { "Keep saved!  [next] new schedule  [reset] replay" }
        else if danger != "" { "DANGER: ${danger} goes dry tonight - open its gate!" }
        else if m.night == 11 { "Final night! Pay all four draws." }
        else {
            next = name(busy(m.shift, m.night + 1))
            "Next double draw at ${next}"
        }
    rules = "+in -draw   v open   - shut\nSplit up to 6 evenly. Tanks hold 9.\nStock 5 each for nights 9-12."
    controls = "Controls: WASD/arrows select  X gate  Z next night  ? help  reset"
    "${title}\n${header}\n${row(0)}\n${row(2)}\n${report}\n${rules}\n${controls}\n[^][<][v][>] select   [X gate]   [Z next night]   [Help]   [reset]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    pts = score(m)
    summary = "Cistern Keep ${m.phase} after ${m.night.to_str()} nights, ${m.drawn.to_str()} drawn"
    result = "{\"app_id\":\"cistern-keep\",\"result_kind\":\"completion\",\"players\":[\"keeper\"],\"score\":${pts.to_str()},\"outcome\":\"${m.phase}\",\"summary\":\"${summary}\"}"
    levels = "\"mill\":${amount(m.tanks, 0).to_str()},\"port\":${amount(m.tanks, 1).to_str()},\"hall\":${amount(m.tanks, 2).to_str()},\"farm\":${amount(m.tanks, 3).to_str()}"
    ledger = "\"basin\":${m.basin.to_str()},\"rain\":${m.rain.to_str()},\"spilled\":${m.spilled.to_str()},\"drawn\":${m.drawn.to_str()}"
    "{\"night\":${m.night.to_str()},\"gates\":${m.gates.to_str()},\"dry\":\"${m.dry}\",${levels},${ledger},\"app_result\":${result}}"
}

# C1, weather offset, cursor, two digits per committed mask and the
# pending setting. Cursor movement and toggles never grow the save.
snapshot : Model -> Str
snapshot = |m| "C1${m.shift.to_str()}${m.pos.to_str()}${m.journal}${mask_text(m.gates)}"

number : List(U8), U64, U64 -> U64
number = |bytes, start, len|
    match Str.from_utf8(List.sublist(bytes, { start: start, len: len })) {
        Ok(s) => match U64.from_str(s) {
            Ok(n) => n
            Err(_) => 0
        }
        Err(_) => 0
    }

set_gates : Model, U64 -> Model
set_gates = |m, gates|
    if gates <= 15 and m.phase == "in_progress" { { ..m, gates: gates } } else { m }

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    if n < 6 or n > 30 or n % 2 != 0 {
        init(0)
    } else {
        start = init(number(bytes, 2, 1))
        cursor = number(bytes, 3, 1) % 4
        offsets = List.map_with_index(bytes, |_byte, i| i)
        played = List.fold(offsets, { ..start, pos: cursor }, |m, i|
            if i >= 4 and i % 2 == 0 and i + 2 < n {
                update(set_gates(m, number(bytes, i, 2)), 1, "z")
            } else {
                m
            }
        )
        result = set_gates(played, number(bytes, n - 2, 2))
        if snapshot(result) == text { result } else { init(0) }
    }
}

play : Model, Str -> Model
play = |start, keys|
    List.fold(Str.to_utf8(keys), start, |m, byte|
        match Str.from_utf8([byte]) {
            Ok(k) => update(m, 1, k)
            Err(_) => m
        }
    )

balanced : Model -> Bool
balanced = |m| 16 + m.rain == m.basin + total(m.tanks) + m.spilled + m.drawn

# Before rainfall, overflow or demand, shut gates never transfer
# water. A full tank leaves its share upstream, too.
expect {
    start = init(0)
    held = { ..start, basin: 2 }
    flow = route(held)
    flow == [0, 0, 0, 0] and total(held.tanks) + held.basin - total(flow) == 18
}
expect {
    start = init(0)
    high = { ..start, basin: 8, gates: 3, tanks: [9, 7, 3, 2] }
    route(high) == [0, 2, 0, 0]
}
expect play(init(0), "awxxq") == init(0)
expect update(init(0), 0, "{\"cap\":\"time.tick\"}") == init(0)
expect play(init(0), "ddss").pos == 3
expect List.all([0, 1, 2, 3], |seed| {
    start = init(seed)
    List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |mask| {
        wet = advance({ ..start, gates: mask })
        balanced(wet) and wet.basin <= 2 and wet.drawn == 5 and restore(snapshot(wet)) == wet
    })
})
expect {
    shut = play(init(0), "zzzz")
    shut.phase == "dry" and shut.dry == "Mill" and shut.night == 4 and shut.drawn == 16 and shut.spilled == 22 and balanced(shut) and restore(snapshot(shut)) == shut
}
expect {
    every_gate = play(init(0), "xdxsxaxzzzzzzzzzz")
    every_gate.phase == "dry" and every_gate.night == 10 and every_gate.dry == "Port" and balanced(every_gate)
}

# Leave one district resting each night. The double draw hits the
# next district clockwise. By the drought all four tanks hold six.
first_rain = play(init(0), "dxsxaxwz")
fourth = play(first_rain, "xdxzxsxzxaxz")
drought = play(fourth, "xwxzxdxzxsxzxaxz")
saved = play(drought, "zzzz")

expect first_rain.tanks == [3, 4, 5, 5] and first_rain.basin == 2 and first_rain.spilled == 0
expect fourth.night == 4 and fourth.tanks == [5, 5, 5, 5] and fourth.basin == 0
expect drought.night == 8 and drought.tanks == [6, 6, 6, 6] and drought.rain == 48
expect saved.night == 12 and saved.phase == "survived" and saved.tanks == [1, 1, 1, 1]
expect saved.drawn == 60 and saved.spilled == 0 and saved.basin == 0 and balanced(saved)
expect Str.contains(records(saved), "\"score\":224")
expect play(saved, "dzx") == saved and update(saved, 1, "reset") == init(0)
expect update(play(init(7), "xsz"), 1, "reset") == init(3)
expect {
    pending = play(fourth, "xwx")
    restore(snapshot(pending)) == pending and play(restore(snapshot(pending)), "zxdxzxsxzxaxzzzzz") == saved
}
expect List.len(Str.to_utf8(snapshot(saved))) == 30 and restore(snapshot(saved)) == saved
expect play(init(0), ">x") == play(init(0), "dx") and update(init(0), 1, "gate") == play(init(0), "x")
expect update(saved, 1, "next") == init(1) and Str.contains(view(saved), "[next]")
expect Str.contains(view({ ..init(0), tanks: [0, 4, 4, 4] }), "DANGER: Mill") and Str.contains(view(saved), "SCORE 224")
expect restore("C21100") == init(0) and restore("C11400") == init(0) and restore("C11116") == init(0)
expect restore("C1110") == init(0) and restore("C1110!") == init(0)
expect restore("${snapshot(saved)}00") == init(0)
expect {
    lost = play(init(0), "zzzz")
    restore("${snapshot(lost)}00") == init(0)
}

# Oracle: help toggles without mutating puzzle state, clears on next action,
# and view exposes Controls: legend and [Help] button.
expect {
    helped = update(init(0), 1, "help")
    closed = update(helped, 1, "?")
    moved = update(helped, 1, "d")
    helped.show_help
        and helped.gates == 0
        and closed == init(0)
        and !moved.show_help
        and moved.pos == 1
        and Str.contains(view(helped), "Help: turn-based puzzle")
        and Str.contains(view(init(0)), "Controls: WASD/arrows select")
        and Str.contains(view(init(0)), "[Help]")
}
