# Tide Merge. Ranks 1..6 are shells. 9 is solid reef.
import lib.RocText
import kit.Tape
import primitives.Cohort

Model : {
    board : List(U64), seed : U64, difficulty : U64, inlet : U64,
    slides : U64, surges : U64, tide : U64, points : U64,
    path : Str, outcome : Str, voyage : U64, notice : Str,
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

axis : List(U64)
axis = [0, 1, 2, 3, 4]

directions : List(Str)
directions = ["a", "w", "s", "d"]

at : List(U64), U64 -> U64
at = |items, i| match List.get(items, i) {
    Ok(v) => v
    Err(_) => 0
}

put : List(U64), U64, U64 -> List(U64)
put = |items, i, v| match List.set(items, i, v) {
    Ok(updated) => updated
    Err(_) => items
}

goal : Model -> U64
goal = |m| if m.difficulty == 3 { m.inlet + 3 } else { m.inlet + 2 }

# Later voyages trim one slide each (at most six, never below
# nine), so Next always escalates even at the difficulty cap.
budget : Model -> U64
budget = |m| {
    base = if m.difficulty == 1 { 36 } else if m.difficulty == 2 { 24 } else { 15 }
    trim = if m.voyage <= 1 { 0 } else if m.voyage - 1 > 6 { 6 } else { m.voyage - 1 }
    if base - trim < 9 { 9 } else { base - trim }
}

# Hints ride the tape as `h`, so the tally replays from snapshots.
hints_used : Model -> U64
hints_used = |m| List.len(List.keep_if(Str.to_utf8(m.path), |b| b == 104))

# Grade rank 0 (S) to 5 (F). A win grades on spare slides, a loss
# on beacons lit, and a live voyage on projected finish vs budget.
# Each hint drops the grade one step: advice is never free.
grade : Model -> Str
grade = |m| {
    base = if m.outcome == "won" {
        spare = budget(m) - m.slides
        if spare * 2 >= budget(m) { 0 } else if spare * 4 >= budget(m) { 1 } else { 2 }
    } else if m.outcome == "lost" {
        if m.inlet == 3 { 3 } else if m.inlet == 2 { 4 } else { 5 }
    } else {
        projected = m.slides + (4 - m.inlet) * (budget(m) / 3)
        if projected * 4 <= budget(m) * 3 { 0 }
        else if projected * 8 <= budget(m) * 7 { 1 }
        else if projected <= budget(m) { 2 }
        else if projected <= budget(m) + budget(m) / 4 { 3 }
        else { 4 }
    }
    rank = if base + hints_used(m) > 5 { 5 } else { base + hints_used(m) }
    match List.get(["S", "A", "B", "C", "D", "F"], rank) {
        Ok(letter) => letter
        Err(_) => "F"
    }
}

# Fresh inlets alternate the axis of the puzzle. The last one
# separates the two halves of the lighthouse shell with a reef.
chart : U64, U64, U64 -> List(U64)
chart = |inlet, level, seed| {
    base = if inlet == 1 {
        [
            0,0,0,0,0,
            0,0,0,0,0,
            0,0,0,0,0,
            0,0,0,0,0,
            1,1,0,2,0,
        ]
    } else if inlet == 2 {
        [
            1,0,0,0,0,
            1,0,0,0,0,
            0,0,9,0,0,
            2,0,0,0,0,
            3,0,0,0,0,
        ]
    } else {
        [
            4,0,0,0,0,
            0,9,0,0,0,
            0,0,9,0,0,
            0,0,0,9,0,
            1,1,0,2,3,
        ]
    }
    # Mirror inlet charts with the seed. A different tide can
    # still approach two identical reefs from opposite shores.
    List.map_with_index(base, |_shell, i| {
        x = if seed / 4 % 2 == 0 { i % 5 } else { 4 - i % 5 }
        y = if seed / 8 % 2 == 0 { i / 5 } else { 4 - i / 5 }
        tile = at(base, y * 5 + x)
        if level == 3 and tile != 0 and tile != 9 { tile + 1 } else { tile }
    })
}

start_voyage : U64, U64, U64 -> Model
start_voyage = |seed, level, voyage| {
    board: chart(1, level, seed), seed: seed, difficulty: level, inlet: 1,
    slides: 0, surges: 4 - level, tide: seed % 4, points: 0,
    path: "", outcome: "in_progress", voyage: voyage, notice: "",
}

start : U64, U64 -> Model
start = |seed, level| start_voyage(seed, level, 1)

# A rejection is free: it only explains itself in the notice.
note : Model, Str -> Model
note = |m, why| { ..m, notice: why }

init : U64 -> Model
init = |seed| start(seed % 96, 2)

# Fold a lane toward the edge being pressed. A completed pair
# goes straight into output and cannot merge again this slide.
Lane : { tiles : List(U64), held : U64, gain : U64 }

flush : Lane, U64 -> Lane
flush = |lane, width| {
    tiles = if lane.held == 0 { lane.tiles } else { List.append(lane.tiles, lane.held) }
    zeros = List.repeat(0, width - List.len(tiles))
    { ..lane, tiles: List.concat(tiles, zeros), held: 0 }
}

compress : List(U64) -> Lane
compress = |row| {
    fresh = { tiles: [], held: 0, gain: 0 }
    folded = List.fold(axis, fresh, |lane, i| {
        shell = at(row, i)
        if shell == 0 { lane }
        else if shell == 9 {
            edge = flush(lane, i)
            { ..edge, tiles: List.append(edge.tiles, 9) }
        }
        else if lane.held == 0 { { ..lane, held: shell } }
        else if lane.held == shell {
            raised = shell + 1
            { tiles: List.append(lane.tiles, raised), held: 0, gain: lane.gain + raised * raised }
        }
        else { { ..lane, tiles: List.append(lane.tiles, lane.held), held: shell } }
    })
    flush(folded, 5)
}

index : Str, U64, U64 -> U64
index = |key, lane, depth|
    if key == "a" { lane * 5 + depth }
    else if key == "d" { lane * 5 + 4 - depth }
    else if key == "w" { depth * 5 + lane }
    else { (4 - depth) * 5 + lane }

Shift : { board : List(U64), gain : U64 }

shift : List(U64), Str -> Shift
shift = |board, key|
    List.fold(axis, { board: board, gain: 0 }, |acc, lane| {
        row = List.map(axis, |depth| at(board, index(key, lane, depth)))
        packed = compress(row)
        moved = List.fold(axis, acc.board, |cells, depth|
            put(cells, index(key, lane, depth), at(packed.tiles, depth)))
        { board: moved, gain: acc.gain + packed.gain }
    })

mobile : List(U64) -> Bool
mobile = |board| List.any(directions, |key| shift(board, key).board != board)

# Try the indicated buoy first. If the slide filled it, follow
# the row-major current until a free square appears.
buoy : U64 -> U64
buoy = |tide| at([14, 22, 10, 2], tide)

berth : List(U64), U64, U64 -> U64
berth = |board, i, left|
    if left == 0 { 25 }
    else if at(board, i) == 0 { i }
    else { berth(board, (i + 1) % 25, left - 1) }

incoming : Model -> U64
incoming = |m|
    if (m.seed + m.tide + m.slides) % 5 == 4 { 2 } else { 1 }

arrive : Model -> Model
arrive = |m| {
    spot = berth(m.board, buoy(m.tide), 25)
    board = put(m.board, spot, incoming(m))
    status = if m.slides >= budget(m) or !mobile(board) { "lost" } else { "in_progress" }
    { ..m, board: board, outcome: status, tide: (m.tide + 1) % 4 }
}

advance : Model -> Model
advance = |m| {
    points = m.points + m.inlet * 100
    if m.inlet == 3 {
        { ..m, points: points + (budget(m) - m.slides) * 5, outcome: "won" }
    } else if m.slides >= budget(m) {
        { ..m, points: points, outcome: "lost" }
    } else {
        next = m.inlet + 1
        { ..m, board: chart(next, m.difficulty, m.seed), points: points, inlet: next, tide: m.seed % 4 }
    }
}

slide : Model, Str -> Model
slide = |m, key| {
    moved = shift(m.board, key)
    if moved.board == m.board { note(m, "That slide moves nothing - no slide spent.") }
    else {
        next = {
            ..m, board: moved.board, slides: m.slides + 1,
            points: m.points + moved.gain, path: "${m.path}${key}", notice: "",
        }
        if List.any(next.board, |cell| cell == goal(m)) { advance(next) }
        else { arrive(next) }
    }
}

# Button labels, typed words and the Quake terminal all land
# here: brackets, spaces, dashes and capitals are stripped, then
# aliases canonicalise to the tape keys, so the path and snapshot
# replay are unchanged. Whole words only - "west please" is an
# unknown command, not a slide.
clean : Str -> Str
clean = |raw| {
    bytes = List.keep_if(Str.to_utf8(raw), |b| b != 32 and b != 9 and b != 91 and b != 93 and b != 45 and b != 95)
    lowered = List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(lowered) {
        Ok(word) => word
        Err(_) => "?"
    }
}

canonical : Str -> Str
canonical = |key|
    if key == "w" or key == "up" or key == "north" or key == "^" { "w" }
    else if key == "s" or key == "down" or key == "south" { "s" }
    else if key == "a" or key == "left" or key == "west" or key == "<" { "a" }
    else if key == "d" or key == "right" or key == "east" or key == ">" { "d" }
    else if key == "x" or key == "surge" { "x" }
    else if key == "v" or key == "difficulty" or key == "level" { "v" }
    else if key == "h" or key == "hint" { "hint" }
    else if key == "g" or key == "giveup" or key == "surrender" { "giveup" }
    else if key == "reset" or key == "restart" or key == "retry" or key == "r" { "reset" }
    else if key == "next" or key == "new" or key == "n" { "next" }
    else if key == "help" or key == "?" { "help" }
    else { key }

# The slide that merges the most right now, for the hint line.
hint : Model -> Str
hint = |m| {
    best = List.fold(directions, { key: "", gain: 0 }, |acc, dir| {
        moved = shift(m.board, dir)
        if moved.board != m.board and moved.gain > acc.gain { { key: dir, gain: moved.gain } } else { acc }
    })
    name = if best.key == "w" { "north" } else if best.key == "s" { "south" } else if best.key == "a" { "west" } else { "east" }
    if best.gain > 0 { "Hint: slide ${name} (+${best.gain.to_str()})" } else { "Hint: slide to line up equal shells" }
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    key = canonical(clean(raw))
    if pid == 0 or key == "" { m }
    else if key == "help" {
        note(m, "Goal: build the rank shown to light 3 beacons before the slides run out. Slide West/North/South/East, Surge turns the tide, Hint costs 1 grade.")
    }
    else if key == "reset" { start_voyage(m.seed, m.difficulty, m.voyage) }
    else if key == "next" {
        if m.outcome == "in_progress" {
            note(m, "Next opens after this voyage ends - finish it, Give Up, or Reset.")
        } else {
            level = if m.outcome == "won" and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }
            voyage = if m.voyage < 99 { m.voyage + 1 } else { 99 }
            start_voyage((m.seed + 1) % 96, level, voyage)
        }
    }
    else if m.outcome != "in_progress" {
        note(m, "Voyage over - Next for a harder voyage or Reset to retry this one.")
    }
    else if key == "giveup" {
        { ..m, outcome: "lost", path: "${m.path}g", notice: "You strike the sails. The tide keeps the beacons." }
    }
    else if key == "hint" {
        if hints_used(m) >= 3 { note(m, "No hints left this voyage (3 used).") }
        else {
            left = 2 - hints_used(m)
            { ..m, path: "${m.path}h", notice: "${hint(m)} - grade drops one step, ${left.to_str()} hints left." }
        }
    }
    else if key == "v" {
        if m.path == "" { start_voyage(m.seed, m.difficulty % 3 + 1, m.voyage) }
        else { note(m, "Difficulty is locked once the voyage starts - Reset to change it.") }
    }
    else if key == "x" {
        if m.surges > 0 {
            { ..m, surges: m.surges - 1, tide: (m.tide + 1) % 4, path: "${m.path}x", notice: "" }
        } else { note(m, "No surge charges left.") }
    }
    else if List.any(directions, |dir| dir == key) { slide(m, key) }
    else { note(m, "Unknown command - use the Buttons row, or type Help.") }
}

shore : U64 -> Str
shore = |tide|
    if tide == 0 { "East" } else if tide == 1 { "South" }
    else if tide == 2 { "West" } else { "North" }

# A direction button only appears when that slide actually moves
# a shell, so the deck never offers a dead press.
button : Model, Str, Str -> Str
button = |m, key, label|
    if shift(m.board, key).board != m.board { "[${label}] " } else { "" }

view : Model -> Str
view = |m| {
    title = "TIDE MERGE   Inlet ${m.inlet.to_str()}/3   Voyage ${m.voyage.to_str()}"
    stats = "Score ${m.points.to_str()}   Slides ${m.slides.to_str()}/${budget(m).to_str()}"
    live = m.outcome == "in_progress"
    preferred = if live { berth(m.board, buoy(m.tide), 25) } else { 25 }
    grid = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |s, col| {
            i = row * 5 + col
            shell = at(m.board, i)
            symbol = if shell == 9 { "#" } else if shell == 0 { "." } else { shell.to_str() }
            if preferred == i { "${s}[.]" } else { "${s} ${symbol} " }
        })
        "${acc}\n${cells}"
    })
    level = if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }
    pace = if live { "grade pace ${grade(m)}; Hint costs 1 grade" } else { "grade ${grade(m)}" }
    info = "GOAL: build rank ${goal(m).to_str()} to light beacon ${m.inlet.to_str()}/3 (${level}); ${pace}"
    left = budget(m) - m.slides
    danger = if m.outcome == "won" { "DANGER: none - all three beacons lit" }
        else if m.outcome == "lost" { "DANGER: stranded on inlet ${m.inlet.to_str()}/3" }
        else if left <= 3 { "DANGER: ${left.to_str()} slides left - light this beacon or strand" }
        else { "DANGER: tide out in ${left.to_str()} slides; a locked board strands you" }
    next = incoming({ ..m, slides: m.slides + 1 })
    tide = "${shore(m.tide)} tide: ${next.to_str()}   Surges ${m.surges.to_str()}"
    help = if m.outcome == "won" { "Three beacons lit! Grade ${grade(m)} - Next starts a harder voyage, Reset retries this one." }
        else if m.outcome == "lost" { "Stranded. Grade ${grade(m)} - Next starts a harder voyage, Reset retries this one." }
        else { tide }
    notice = if m.notice == "" { "" } else { "\nNotice: ${m.notice}" }
    buttons = if !live { "Buttons: [Next] [Reset] [Help]" }
        else {
            surge = if m.surges > 0 { "[Surge] " } else { "" }
            select = if m.path == "" { "[Difficulty] " } else { "" }
            hinted = if hints_used(m) < 3 { "[Hint] " } else { "" }
            "Buttons: ${button(m, "a", "West")}${button(m, "w", "North")}${button(m, "s", "South")}${button(m, "d", "East")}${surge}${select}${hinted}[Give Up] [Reset] [Help]"
        }
    "${title}\n${stats}${grid}\n${info}\n${danger}\n${help}${notice}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    summary = "Tide Merge ${m.outcome} / inlet ${m.inlet.to_str()} / ${m.points.to_str()} points"
    result = "{\"app_id\":\"tide-merge\",\"result_kind\":\"match\",\"players\":[\"p1\"],\"score\":${m.points.to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    stats = "\"inlet\":${m.inlet.to_str()},\"goal\":${goal(m).to_str()},\"slides\":${m.slides.to_str()},\"surges\":${m.surges.to_str()},\"grade\":\"${grade(m)}\",\"voyage\":${m.voyage.to_str()},\"hints\":${hints_used(m).to_str()}"
    "{${stats},\"humans\":1,\"seat\":1,\"cpu\":false,\"difficulty\":${m.difficulty.to_str()},\"p1\":${m.points.to_str()},\"score\":${m.points.to_str()},\"app_result\":${result}}"
}

# Two header digits per field, then successful actions only
# (slides, surges, hints, give-up). Voyage 1 keeps the legacy T1
# encoding byte for byte; later voyages use additive T2, which
# inserts the two-digit voyage before the tape.
snapshot : Model -> Str
snapshot = |m|
    if m.voyage <= 1 {
        "T1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.difficulty, 2)}${m.path}"
    } else {
        "T2${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.difficulty, 2)}${RocText.zero_pad(m.voyage, 2)}${m.path}"
    }

number : List(U8), U64 -> U64
number = |bytes, i| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: i, len: 2 }))) {
    Ok(n) => n
    Err(_) => 99
}

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, byte| update(state, 1, byte))

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    tag = RocText.text_of(List.sublist(bytes, { start: 0, len: 2 }))
    if size < 6 or size > 51 or (tag != "T1" and tag != "T2") or (tag == "T2" and size < 8) {
        init(0)
    } else {
        seed = number(bytes, 2)
        level = number(bytes, 4)
        voyage = if tag == "T2" { number(bytes, 6) } else { 1 }
        header = if tag == "T2" { 8 } else { 6 }
        if seed >= 96 or level < 1 or level > 3 or voyage < 1 { init(0) }
        else {
            resumed = play(start_voyage(seed, level, voyage), RocText.text_of(List.drop_first(bytes, header)))
            if snapshot(resumed) == text { resumed } else { init(0) }
        }
    }
}

# Each pair combines only once, never through a reef.
expect compress([1, 1, 2, 0, 0]) == { tiles: [2, 2, 0, 0, 0], gain: 4, held: 0 }
expect compress([1, 1, 1, 1, 1]).tiles == [2, 2, 1, 0, 0]
expect compress([2, 0, 9, 0, 2]).tiles == [2, 0, 9, 2, 0]
expect compress([2, 2, 9, 3, 3]).gain == 25
expect compress([9, 9, 9, 9, 9]).tiles == [9, 9, 9, 9, 9]

# Reverse the same lane on each axis. Reefs stay fixed.
expect {
    board = chart(3, 2, 0)
    List.all(directions, |dir| {
        moved = shift(board, dir)
        List.all([6, 12, 18], |i| at(moved.board, i) == 9)
    })
    and at(shift(board, "a").board, 20) == 2
    and at(shift(board, "d").board, 22) == 2
    and index("w", 2, 0) == 2 and index("s", 2, 0) == 22
}

expect {
    m = init(0)
    moved = play(m, "a")
    play(m, "s").slides == 0 and play(m, "s").notice != "" and play(m, "?c").path == ""
    and update(m, 0, "a") == m and update(m, 1, "") == m
    and moved.points == 4 and moved.slides == 1 and at(moved.board, 14) == 1
    and play(moved, "v").notice != "" and play(moved, "v").difficulty == 2
    and play(m, "xxx").path == "xx" and play(m, "xxx").notice != ""
    and play(m, "x").tide == 1 and play(m, "x").surges == 1
    and shore(play(m, "x").tide) == "South"
    and restore(snapshot(play(m, "xa"))) == play(m, "xa")
}

expect {
    m = init(0)
    hard = play(m, "v")
    easy = play(m, "vv")
    budget(easy) == 36 and budget(m) == 24 and budget(hard) == 15
    and goal(hard) == 4 and hard.surges == 1 and easy.surges == 3
    and play(easy, "v") == m and restore(snapshot(hard)) == hard
    and List.all([0,4,8,12,95], |seed| restore(snapshot(play(init(seed), "vxa"))) == play(init(seed), "vxa"))
}

# Three beacons pay 600, nine merges pay 96, 15 spare slides pay 75.
expect {
    m = init(0)
    first = play(m, "aa")
    second = play(first, "www")
    won = play(second, "aaxaw")
    first.inlet == 2 and first.points == 113 and second.inlet == 3 and second.points == 342
    and won.outcome == "won" and won.slides == 9 and won.points == 771
    and Str.contains(records(won), "\"score\":771") and Str.contains(view(won), "beacons")
    and restore(snapshot(won)) == won and restore("${snapshot(won)}x") == init(0)
    and play(won, "x").notice != "" and play(won, "xvawsd").points == won.points
    and update(won, 1, "reset") == m
}

expect {
    m = init(0)
    last = play(m, "aawwwaaxa")
    won = play({ ..last, slides: 23 }, "w")
    lost = play({ ..m, slides: 23 }, "a")
    locked = List.map_with_index(List.repeat(1, 25), |_v, i| i % 2 + 1)
    won.outcome == "won" and lost.outcome == "lost" and Str.contains(view(lost), "Stranded")
    and !mobile(locked) and mobile(put(locked, 0, 0))
    and berth(locked, 2, 25) == 25 and berth(put(locked, 0, 0), 2, 25) == 0
    and play({ ..m, slides: 22 }, "aa").outcome == "lost"
}

expect {
    m = init(0)
    restore("junk") == m and restore("T19602") == m and restore("T10100") == m
    and restore("T10104") == m and restore("T10102?") == m and restore("T10102xxx") == m
    and restore("T10102s") == m and restore("XX0102") == m
    and restore("T10102aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa") == m
    and layout(m, 320, 400) == view(m) and Str.starts_with(wants(m), "{")
}

# Lane SL: aliases, difficulty-preserving reset, next voyage, hint/buttons.
expect {
    m = init(0)
    hard = play(m, "v")
    won = play(play(play(m, "aa"), "www"), "aaxaw")
    update(m, 1, "west") == update(m, 1, "a")
    and update(m, 1, "surge") == update(m, 1, "x")
    and update(hard, 1, "reset") == hard
    and update(won, 1, "next") == start_voyage(1, 3, 2)
    and update(m, 1, "next").notice != "" and update(m, 1, "next").slides == 0
    and Str.contains(view(m), "Buttons: [West] [North] [East] [Surge] [Difficulty] [Hint] [Give Up] [Reset] [Help]")
    and Str.contains(view(m), "GOAL: build rank 3") and Str.contains(view(m), "grade pace B")
    and Str.contains(update(m, 1, "hint").notice, "Hint: slide west (+4)")
    and Str.contains(view({ ..m, slides: 22 }), "DANGER: 2 slides left")
    and update(m, 1, "[WEST]") == update(m, 1, "west")
    and update(m, 1, "west please").notice != "" and update(m, 1, "west please").slides == 0
}

# Button-only win to completion, then Next escalates: seed +1,
# difficulty up after a win, voyage +1 trimming the budget.
# Legacy T1 snapshots restore unchanged; T2 carries the voyage.
expect {
    m = init(0)
    labels = ["West", "West", "North", "North", "North", "West", "West", "Surge", "West", "North"]
    won = List.fold(labels, m, |state, label| update(state, 1, label))
    next = update(won, 1, "Next")
    won.outcome == "won" and won.points == 771 and grade(won) == "S"
    and Str.contains(view(won), "Buttons: [Next] [Reset] [Help]")
    and Str.contains(view(won), "DANGER: none") and Str.contains(records(won), "\"grade\":\"S\"")
    and next == start_voyage(1, 3, 2) and budget(next) == 14 and goal(next) == 4 and next.surges == 1
    and snapshot(next) == "T2010302" and restore(snapshot(next)) == next
    and update(next, 1, "Reset") == next
    and restore("T10002aawwwaaxaw") == won and restore("T2000201") == init(0)
}

# Button-only loss to completion: North/South burns all 24 slides
# on inlet 3. Next after a loss keeps difficulty but still trims.
# Give Up is a recorded loss, not a free escape hatch.
expect {
    m = init(0)
    labels = [
        "North", "South", "North", "South", "North", "South",
        "North", "South", "North", "South", "North", "South",
        "North", "South", "North", "South", "North", "South",
        "North", "South", "North", "South", "North", "South",
    ]
    lost = List.fold(labels, m, |state, label| update(state, 1, label))
    next = update(lost, 1, "next")
    struck = update(m, 1, "Give Up")
    lost.outcome == "lost" and lost.slides == 24 and lost.inlet == 3
    and lost.points == 371 and grade(lost) == "C"
    and Str.contains(view(lost), "Buttons: [Next] [Reset] [Help]")
    and next == start_voyage(1, 2, 2) and budget(next) == 23
    and struck.outcome == "lost" and grade(struck) == "F"
    and restore(snapshot(struck)) == struck
}

# Hints cost a grade step each, cap at three, and ride the tape;
# every rejection is free and explains itself.
expect {
    m = init(0)
    hinted = update(m, 1, "Hint")
    capped = play(m, "hhhh")
    hinted.path == "h" and hinted.slides == 0 and hinted.points == 0
    and grade(m) == "B" and grade(hinted) == "C" and grade(play(m, "hhh")) == "F"
    and capped.path == "hhh" and capped.notice != ""
    and restore(snapshot(hinted)) == hinted and restore("T10002hhhh") == init(0)
    and !Str.contains(view(play(m, "hhh")), "[Hint]")
    and update(play(m, "xx"), 1, "surge").notice != ""
    and update(play(m, "a"), 1, "difficulty").notice != ""
    and update(m, 1, "help").notice != "" and update(m, 1, "help").path == ""
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}
