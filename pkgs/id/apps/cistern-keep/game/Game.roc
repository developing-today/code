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
    # Transient feedback: last-night summary, hint, or a refusal.
    # Never in the snapshot; advance summaries are rebuilt exactly
    # by restore replay, hints/refusals restore blank-ish (the
    # replayed advance summary), like show_help.
    note : Str,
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
    phase: "in_progress", dry: "", journal: "", show_help: Bool.False, note: "",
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
    spilled = left - basin
    note =
        if dry != "" { "Night ${night.to_str()}: rain +${rain.to_str()}, drew ${total(draws).to_str()}, spilled ${spilled.to_str()}. ${dry} went dry." }
        else if phase == "survived" { "Night 12: drew ${total(draws).to_str()}. Every district paid - keep saved!" }
        else { "Night ${night.to_str()} done: rain +${rain.to_str()}, drew ${total(draws).to_str()}, spilled ${spilled.to_str()} (+10 pts). Festival moves to ${name(busy(m.shift, night))}." }
    {
        ..m,
        tanks: tanks, basin: basin, night: night, rain: m.rain + rain,
        spilled: m.spilled + spilled, drawn: m.drawn + total(draws),
        dry: dry, phase: phase, journal: "${m.journal}${mask_text(m.gates)}",
        note: note,
    }
}

# Arrow glyphs / words from on-screen buttons normalize to tape keys.
# Button labels lowercased, text-box words and Quake-terminal commands
# are all the same commands; keys work in either case.
normalize : Str -> Str
normalize = |raw_key| {
    key = RocText.lowercase(Str.trim(raw_key))
    if key == "^" or key == "up" { "w" }
    else if key == "<" or key == "left" { "a" }
    else if key == "v" or key == "down" { "s" }
    else if key == ">" or key == "right" { "d" }
    else if key == "gate" or key == "toggle" or key == "enter" or key == "x gate" or raw_key == " " { "x" }
    else if key == "night" or key == "advance" or key == "commit" or key == "next night" or key == "z next night" { "z" }
    else if key == "hint" or key == "tip" { "hint" }
    else if key == "restart" or key == "retry" { "reset" }
    else if key == "new" { "next" }
    else { key }
}

score : Model -> U64
score = |m| 10 * m.night + (if m.phase == "survived" { 100 + total(m.tanks) + m.basin } else { 0 })

# A surviving town drew 60 of the 64 units that ever exist, so the
# score is 224 minus total spill: 224 is a perfect, zero-spill keep.
grade : Model -> Str
grade = |m|
    if m.phase == "dry" { "F" }
    else if m.spilled == 0 { "S" }
    else if m.spilled == 1 { "A" }
    else if m.spilled == 2 { "B" }
    else if m.spilled == 3 { "C" }
    else { "D" }

open_count : Model -> U64
open_count = |m| List.fold(sites, 0, |n, p| if opened(m.gates, p) { n + 1 } else { n })

# Districts that cannot pay tonight under the pending gate settings.
danger_names : Model -> Str
danger_names = |m| {
    flow = route({ ..m, basin: m.basin + weather(m) })
    List.fold(sites, "", |acc, p|
        if amount(m.tanks, p) + amount(flow, p) < need(m, p) {
            if acc == "" { name(p) } else { "${acc}, ${name(p)}" }
        } else { acc }
    )
}

# Draws a district still owes from tonight through night twelve.
remaining_need : Model, U64 -> U64
remaining_need = |m, p|
    List.fold([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], 0, |acc, n|
        if n >= m.night { acc + (if busy(m.shift, n) == p { 2 } else { 1 }) } else { acc }
    )

hint_text : Model -> Str
hint_text = |m|
    if m.phase == "dry" { "Hint: ${m.dry} went dry on night ${m.night.to_str()}. Reset retries this festival schedule; next tries a new offset. On wet nights open three gates and rest the district just before tonight's festival in the rotation." }
    else if m.phase == "survived" { "Hint: keep saved with grade ${grade(m)}. Next starts a new festival schedule; reset replays this one for a zero-spill 224." }
    else if danger_names(m) != "" { "Hint: ${danger_names(m)} cannot pay tonight. Open that gate and rest another district - fewer open gates means a bigger share each (three open carry 2 each, two open carry 3 each)." }
    else if m.night >= 8 {
        short = List.fold(sites, "", |first, p|
            if first == "" and amount(m.tanks, p) < remaining_need(m, p) { name(p) } else { first }
        )
        if short == "" { "Hint: drought math checks out - every tank covers its remaining draws. Commit the night and ride it out." }
        else if m.basin > 0 { "Hint: ${short} is short for the drought. Open only its gate so the basin's ${m.basin.to_str()} unit(s) route there, then commit." }
        else { "Hint: ${short} cannot cover the remaining drought draws and the basin is empty. This schedule is lost - reset and stock 5+ everywhere by night 9." }
    } else {
        rest = busy(m.shift, m.night + 3)
        if open_count(m) == 3 and !opened(m.gates, rest) { "Hint: textbook setup - three gates open, ${name(rest)} resting before tonight's festival at ${name(busy(m.shift, m.night))}. Commit the night; aim for 5+ in every tank by night 9." }
        else { "Hint: open three gates and rest ${name(rest)}, the district just before tonight's festival at ${name(busy(m.shift, m.night))} in the rotation. Three open gates carry 2 each; four carry only 1 each." }
    }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize(raw_key)
    if key == "reset" { init(m.shift) }
    else if key == "help" or key == "?" { { ..m, show_help: !m.show_help } }
    else if key == "hint" { { ..m, note: hint_text(m), show_help: Bool.False } }
    else if key == "next" and m.phase != "in_progress" { init(m.shift + 1) }
    else if key == "next" { { ..m, note: "Next is for after night 12 or a dry tank - finish this schedule first, or reset to restart it.", show_help: Bool.False } }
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
    mark = if p == m.pos { "*${symbol}*" } else { " ${symbol} " }
    fest = if m.phase == "in_progress" and p == busy(m.shift, m.night) { "*" } else { "" }
    "${mark} ${name(p)}${fest} +${amount(flow, p).to_str()} -${need(m, p).to_str()}"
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
    title = "CISTERN KEEP   ${m.night.to_str()}/12 nights   SCORE ${score(m).to_str()}/224"
    goal = "Goal: pay every district for 12 nights. Rain stops after night 8 - stock 5+ in every tank for the drought. Perfect score 224 (zero spill)."
    festival = if m.phase == "in_progress" { "Festival tonight: ${name(busy(m.shift, m.night))} (draws 2)" } else { "Season over" }
    header = "Rain +${rain.to_str()}   Basin ${m.basin.to_str()}/2   Spilled ${m.spilled.to_str()}   ${festival}"
    row = |p| {
        gates = "${gate(m, flow, p)}    ${gate(m, flow, p + 1)}"
        bars = "${gauge(amount(m.tanks, p))}   ${gauge(amount(m.tanks, p + 1))}"
        "${gates}\n${bars}"
    }
    danger = danger_names(m)
    spill_tonight = {
        left = m.basin + rain - total(flow)
        if left > 2 { left - 2 } else { 0 }
    }
    low_stock = List.fold(sites, "", |first, p|
        if first == "" and amount(m.tanks, p) < 5 { name(p) } else { first }
    )
    report =
        if m.show_help { "Help: turn-based puzzle. Rain enters, open gates split up to 6 evenly, basin holds 2, then districts draw (festival draws 2). Stock 5+ each before the drought. Send ? to close." }
        else if m.phase == "dry" { "YOU LOSE - ${m.dry} went dry on night ${m.night.to_str()}. Final score ${score(m).to_str()}/224, grade ${grade(m)}. Reset retries this schedule; next tries a new festival offset." }
        else if m.phase == "survived" { "YOU WIN - keep saved! Final score ${score(m).to_str()}/224, grade ${grade(m)} (${m.spilled.to_str()} spilled). Next starts a new schedule; reset replays this one." }
        else if danger != "" { "DANGER: ${danger} goes dry tonight - open its gate and rest another district!" }
        else if spill_tonight > 0 { "WARNING: ${spill_tonight.to_str()} unit(s) will spill tonight. Spill is the only thing between you and a perfect 224." }
        else if m.night == 11 { "Final night! Pay all four draws." }
        else if m.night >= 8 { "DROUGHT: no more rain - ${(12 - m.night).to_str()} night(s) left on stored water. Festival tonight at ${name(busy(m.shift, m.night))}." }
        else if m.night >= 6 and low_stock != "" { "WARNING: ${low_stock} is below drought stock (5 by night 9). Wet nights left: ${(8 - m.night).to_str()}. Next double draw at ${name(busy(m.shift, m.night + 1))}." }
        else { "Wet season: rain through night 8, then drought. Next double draw at ${name(busy(m.shift, m.night + 1))}." }
    note_line = if m.note == "" { "" } else { "${m.note}\n" }
    rules = "+in -draw   v open   - shut   * festival (draws 2)   *v* selected\nSplit up to 6 evenly. Tanks hold 9. Three open gates carry 2 each."
    controls = "Controls: WASD/arrows select  X gate  Z next night  hint  ? help  reset  next (after the end)"
    # Declared button row for the host default-controls deck: every
    # label lowercased is a command update accepts, and square
    # brackets appear nowhere else in the view.
    buttons =
        if m.phase == "in_progress" { "[^] [<] [v] [>] [Gate] [Night] [Hint] [Help] [Reset]" }
        else { "[next] [Reset] [Hint] [Help]" }
    "${title}\n${goal}\n${header}\n${row(0)}\n${row(2)}\n${report}\n${note_line}${rules}\n${controls}\n${buttons}"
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

# Arcade loop: win to completion, verdict/grade/button row, then next.
expect {
    won = play(init(0), "dxsxaxwzxdxzxsxzxaxzxwxzxdxzxsxzxaxzzzzz")
    won.phase == "survived" and won.night == 12 and score(won) == 224 and grade(won) == "S"
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Final score 224/224, grade S")
        and Str.contains(view(won), "[next] [Reset] [Hint] [Help]")
        and update(won, 1, "next") == init(1)
        and update(won, 1, "restart") == init(0)
        and restore(snapshot(won)) == won
}

# Arcade loop: lose to completion by button/word commands, then next
# (new schedule) and reset (same schedule) both work after a loss.
expect {
    lost = update(update(update(update(init(0), 1, "Night"), 1, "night"), 1, "commit"), 1, "z next night")
    lost == play(init(0), "zzzz") and lost.phase == "dry" and lost.dry == "Mill" and grade(lost) == "F"
        and Str.contains(view(lost), "YOU LOSE")
        and Str.contains(view(lost), "[next] [Reset] [Hint] [Help]")
        and Str.contains(lost.note, "Mill went dry")
        and update(lost, 1, "next") == init(1)
        and update(lost, 1, "retry") == init(0)
        and restore(snapshot(lost)) == lost
}

# Declared button row: labels lowercased are commands, brackets appear
# only there, word/uppercase/legacy-label commands alias the keys.
expect {
    start = init(0)
    Str.contains(view(start), "Goal: pay every district for 12 nights")
        and Str.contains(view(start), "[^] [<] [v] [>] [Gate] [Night] [Hint] [Help] [Reset]")
        and !Str.contains(view(start), "[next]")
        and update(start, 1, "Gate") == play(start, "x")
        and update(start, 1, "x gate") == play(start, "x")
        and update(start, 1, "Night") == play(start, "z")
        and update(start, 1, "D") == play(start, "d")
        and update(start, 1, "right") == play(start, "d")
        and update(start, 1, " down ") == play(start, "s")
}

# Hint, multi-district DANGER, spill warning, refused next, and the
# transient note: hints/refusals never enter the snapshot, while the
# advance summary is rebuilt exactly by restore replay.
expect {
    start = init(0)
    hinted = update(start, 1, "hint")
    refused = update(start, 1, "next")
    dire = { ..start, tanks: [0, 0, 4, 4] }
    Str.contains(hinted.note, "Hint: open three gates and rest Mill")
        and snapshot(hinted) == snapshot(start)
        and Str.contains(refused.note, "Next is for after night 12")
        and refused.night == 0 and refused.gates == 0
        and snapshot(refused) == snapshot(start)
        and Str.contains(view(dire), "DANGER: Mill, Port")
        and Str.contains(view(start), "WARNING: 6 unit(s) will spill tonight")
        and Str.contains(first_rain.note, "Night 1 done")
        and restore(snapshot(first_rain)) == first_rain
        and Str.contains(update(drought, 1, "hint").note, "drought math checks out")
}
