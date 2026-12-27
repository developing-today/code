# Tide Merge. Ranks 1..6 are shells. 9 is solid reef.
import lib.RocText
import kit.Tape

Model : {
    board : List(U64), seed : U64, difficulty : U64, inlet : U64,
    slides : U64, surges : U64, tide : U64, points : U64,
    path : Str, outcome : Str,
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

budget : Model -> U64
budget = |m| if m.difficulty == 1 { 36 } else if m.difficulty == 2 { 24 } else { 15 }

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

start : U64, U64 -> Model
start = |seed, level| {
    board: chart(1, level, seed), seed: seed, difficulty: level, inlet: 1,
    slides: 0, surges: 4 - level, tide: seed % 4, points: 0,
    path: "", outcome: "in_progress",
}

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
    if moved.board == m.board { m }
    else {
        next = {
            ..m, board: moved.board, slides: m.slides + 1,
            points: m.points + moved.gain, path: "${m.path}${key}",
        }
        if List.any(next.board, |cell| cell == goal(m)) { advance(next) }
        else { arrive(next) }
    }
}

# Word/button aliases canonicalise to the tape keys, so the path
# and snapshot replay are unchanged.
canonical : Str -> Str
canonical = |key|
    if key == "up" or key == "^" or key == "north" { "w" }
    else if key == "down" or key == "south" { "s" }
    else if key == "left" or key == "<" or key == "west" { "a" }
    else if key == "right" or key == ">" or key == "east" { "d" }
    else if key == "surge" { "x" }
    else if key == "difficulty" or key == "level" { "v" }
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
    key = canonical(raw)
    if pid == 0 { m }
    else if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "next" and m.outcome != "in_progress" { start((m.seed + 1) % 96, m.difficulty) }
    else if m.outcome != "in_progress" { m }
    else if key == "v" and m.path == "" { start(m.seed, m.difficulty % 3 + 1) }
    else if key == "x" and m.surges > 0 {
        { ..m, surges: m.surges - 1, tide: (m.tide + 1) % 4, path: "${m.path}x" }
    }
    else if List.any(directions, |dir| dir == key) { slide(m, key) }
    else { m }
}

shore : U64 -> Str
shore = |tide|
    if tide == 0 { "East" } else if tide == 1 { "South" }
    else if tide == 2 { "West" } else { "North" }

view : Model -> Str
view = |m| {
    title = "TIDE MERGE   Inlet ${m.inlet.to_str()}/3"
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
    info = "${level}   Build rank ${goal(m).to_str()}"
    next = incoming({ ..m, slides: m.slides + 1 })
    tide = "${shore(m.tide)} tide: ${next.to_str()}   Surges ${m.surges.to_str()}"
    select = if m.path == "" { "\nV change difficulty" } else { "" }
    danger = if m.outcome == "in_progress" and budget(m) - m.slides <= 3 { "\nDANGER ${(budget(m) - m.slides).to_str()} slides left" } else { "" }
    help = if m.outcome == "won" { "Three beacons lit!  next for a new voyage, reset to retry" }
        else if m.outcome == "lost" { "Stranded.  next for a new voyage, reset to retry" }
        else { "${tide}\nWASD slide   X turn tide${select}\n${hint(m)}${danger}" }
    "${title}\n${stats}${grid}\n${info}\n${help}\n[^ up][< left][v down][> right] [Surge x] [Next next] [Reset reset]"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    summary = "Tide Merge ${m.outcome} / inlet ${m.inlet.to_str()} / ${m.points.to_str()} points"
    result = "{\"app_id\":\"tide-merge\",\"result_kind\":\"match\",\"players\":[\"p1\"],\"score\":${m.points.to_str()},\"outcome\":\"${m.outcome}\",\"summary\":\"${summary}\"}"
    stats = "\"inlet\":${m.inlet.to_str()},\"goal\":${goal(m).to_str()},\"slides\":${m.slides.to_str()},\"surges\":${m.surges.to_str()}"
    "{${stats},\"humans\":1,\"seat\":1,\"cpu\":false,\"difficulty\":${m.difficulty.to_str()},\"p1\":${m.points.to_str()},\"score\":${m.points.to_str()},\"app_result\":${result}}"
}

# Two header digits per field, then successful slides and surges
# only. A complete easy run needs at most 36 + 3 action bytes.
snapshot : Model -> Str
snapshot = |m| "T1${RocText.zero_pad(m.seed, 2)}${RocText.zero_pad(m.difficulty, 2)}${m.path}"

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
    if size < 6 or size > 45 {
        init(0)
    } else {
        seed = number(bytes, 2)
        level = number(bytes, 4)
        if seed >= 96 or level < 1 or level > 3 { init(0) }
        else {
            resumed = play(start(seed, level), RocText.text_of(List.drop_first(bytes, 6)))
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
    play(m, "s?c") == m and update(m, 0, "a") == m
    and moved.points == 4 and moved.slides == 1 and at(moved.board, 14) == 1
    and play(moved, "v") == moved and play(m, "xxx") == play(m, "xx")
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
    and play(won, "xvawsd") == won and update(won, 1, "reset") == m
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
    and layout(m, 320, 400) == view(m) and Str.contains(wants(m), "subscribe")
}

# Lane SL: aliases, difficulty-preserving reset, next voyage, hint/buttons.
expect {
    m = init(0)
    hard = play(m, "v")
    won = play(play(play(m, "aa"), "www"), "aaxaw")
    update(m, 1, "west") == update(m, 1, "a")
    and update(m, 1, "surge") == update(m, 1, "x")
    and update(hard, 1, "reset") == hard
    and update(won, 1, "next") == start(1, 2)
    and update(m, 1, "next") == m
    and Str.contains(view(m), "[Surge x]")
    and Str.contains(view(m), "Hint: slide")
    and Str.contains(view({ ..m, slides: 22 }), "DANGER 2 slides left")
}
