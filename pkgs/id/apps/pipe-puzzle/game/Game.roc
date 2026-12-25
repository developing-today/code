import lib.RocCap
import lib.RocJson
import lib.Pointer
import rng.Rng
import kit.Record
import lib.RocList
import kit.Tape

# Pipe Puzzle: rotate tiles on a 7 x 5 grid so water from the source on
# the left edge reaches the drain on the right edge.
#
# A tile is a mask of its open sides: north 1, east 2, south 4, west 8.
# Straights and corners turn clockwise; a cross (15) never needs to. The
# seed draws a monotone route from source to drain first, so every grid
# can be solved by rotation alone, then fills the other squares and turns
# every tile a random number of quarter turns.
#
# After the first input, the water front waits eight beats, then enters
# one square every four, three or two beats (Easy, Normal, Hard). F pours
# one square at once. A filled square is locked. Water that meets a closed
# side, a filled square or the grid edge anywhere but the drain ends the run.
Model : {
    seed : U64, difficulty : U64, tiles : List(U64), source : U64, drain : U64,
    cursor : U64, front : U64, entry : U64, filled : List(U64),
    beats : U64, pours : U64, phase : Str, notice : Str, path : Str,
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

width : U64
width = 7

height : U64
height = 5

cell_count : U64
cell_count = 35

north : U64
north = 1

east : U64
east = 2

south : U64
south = 4

west : U64
west = 8

cross : U64
cross = 15

delay : U64
delay = 8

## Accepted inputs, beats included, before the run times out.
max_path : U64
max_path = 600

seed_count : U64
seed_count = 90

at : List(U64), U64 -> U64
at = |items, i| List.get(items, i) ?? 0

## ---- tiles ---------------------------------------------------------------------

turn : U64 -> U64
turn = |mask| (mask * 2) % 16 + mask / 8

turned : U64, U64 -> U64
turned = |mask, times| List.fold(RocList.indices(times), mask, |acc, _i| turn(acc))

opposite : U64 -> U64
opposite = |side| turn(turn(side))

opens : U64, U64 -> Bool
opens = |mask, side| (mask / side) % 2 == 1

## The square beyond `pos` through `side`, or 99 off the grid.
beyond : U64, U64 -> U64
beyond = |pos, side| {
    x = pos % width
    y = pos / width
    if side == north and y > 0 { pos - width }
    else if side == east and x < width - 1 { pos + 1 }
    else if side == south and y < height - 1 { pos + width }
    else if side == west and x > 0 { pos - 1 }
    else { 99 }
}

## ---- seeded grid ---------------------------------------------------------------

Route : { rng : U64, y : U64, spots : List(U64), masks : List(U64) }

## The squares of one column, from row `y` to row `target`, entered from
## the west and left to the east.
column : U64, U64, U64 -> { spots : List(U64), masks : List(U64) }
column = |x, y, target| {
    lo = if y < target { y } else { target }
    hi = if y < target { target } else { y }
    rows = List.map(RocList.indices(hi - lo + 1), |k| if y <= target { y + k } else { y - k })
    spots = List.map(rows, |r| r * width + x)
    masks = List.map(rows, |r| {
        into = if r == y { west } else if y < target { north } else { south }
        out = if r == target { east } else if y < target { south } else { north }
        into + out
    })
    { spots, masks }
}

Grid : { tiles : List(U64), source : U64, drain : U64, route : List(U64) }

grid_for : U64 -> Grid
grid_for = |seed| {
    first = Rng.park_miller_sample(seed + 1, height)
    second = Rng.park_miller_sample(first.rng, height)
    walked = List.fold(RocList.indices(width), { rng: second.rng, y: first.index, spots: [], masks: [] }, |acc, x| {
        pick = Rng.park_miller_sample(acc.rng, height)
        target = if x == width - 1 { second.index } else { pick.index }
        part = column(x, acc.y, target)
        { rng: pick.rng, y: target, spots: List.concat(acc.spots, part.spots), masks: List.concat(acc.masks, part.masks) }
    })
    dealt = List.fold(RocList.indices(cell_count), { rng: walked.rng, tiles: [] }, |acc, pos| {
        on_route = List.find_first(RocList.indices(List.len(walked.spots)), |k| at(walked.spots, k) == pos)
        kind = Rng.park_miller_sample(acc.rng, 7)
        base = match on_route {
            Ok(k) => at(walked.masks, k)
            Err(_) => if kind.index < 2 { north + south } else if kind.index < 6 { north + east } else { cross }
        }
        spin = Rng.park_miller_sample(kind.rng, 4)
        { rng: spin.rng, tiles: List.append(acc.tiles, turned(base, spin.index)) }
    })
    { tiles: dealt.tiles, source: first.index, drain: second.index, route: walked.spots }
}

init : U64 -> Model
init = |seed| {
    s = seed % seed_count
    grid = grid_for(s)
    start = grid.source * width
    {
        seed: s, difficulty: 2, tiles: grid.tiles, source: grid.source, drain: grid.drain,
        cursor: start, front: start, entry: west, filled: [],
        beats: 0, pours: 0, phase: "in_progress",
        notice: "Turn the pipes to join > to >. Water starts after your first move.", path: "",
    }
}

## ---- play ----------------------------------------------------------------------

period : Model -> U64
period = |m| if m.difficulty == 1 { 4 } else if m.difficulty == 3 { 2 } else { 3 }

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

place : U64 -> Str
place = |pos| "column ${(pos % width + 1).to_str()}, row ${(pos / width + 1).to_str()}"

filled_at : Model, U64 -> Bool
filled_at = |m, pos| List.any(m.filled, |f| f == pos)

## The water enters the front square, then either moves on, reaches the
## drain, or leaks.
advance : Model -> Model
advance = |m| {
    pos = m.front
    tile = at(m.tiles, pos)
    if !opens(tile, m.entry) or filled_at(m, pos) {
        { ..m, phase: "lost", notice: "Leak at ${place(pos)}. Reset to retry." }
    } else {
        out = if tile == cross { opposite(m.entry) } else { tile - m.entry }
        filled = List.append(m.filled, pos)
        ahead = beyond(pos, out)
        if ahead != 99 {
            { ..m, filled, front: ahead, entry: opposite(out), notice: "Water at ${place(pos)}." }
        } else if out == east and pos == m.drain * width + width - 1 {
            { ..m, filled, front: 99, phase: "won", notice: "WIN! The water reached the drain." }
        } else {
            { ..m, filled, phase: "lost", notice: "Spilled off the grid at ${place(pos)}. Reset to retry." }
        }
    }
}

tick : Model -> Model
tick = |m| {
    beats = m.beats + 1
    stepped = { ..m, beats, path: "${m.path}." }
    if beats >= delay and (beats - delay) % period(m) == 0 { advance(stepped) } else { stepped }
}

move_to : U64, Str -> U64
move_to = |pos, key|
    if key == "w" { beyond(pos, north) }
    else if key == "d" { beyond(pos, east) }
    else if key == "s" { beyond(pos, south) }
    else if key == "a" { beyond(pos, west) }
    else { 99 }

act : Model, Str -> Model
act = |m, key| {
    target = move_to(m.cursor, key)
    tile = at(m.tiles, m.cursor)
    if target != 99 {
        { ..m, cursor: target, path: "${m.path}${key}" }
    } else if key == "u" {
        # Undo a rotation: three more quarter turns put the tile back.
        act(act(act(m, "x"), "x"), "x")
    } else if key == "x" and tile != cross and !filled_at(m, m.cursor) {
        tiles = List.set(m.tiles, m.cursor, turn(tile)) ?? m.tiles
        { ..m, tiles, path: "${m.path}x", notice: "Turned ${place(m.cursor)}." }
    } else if key == "f" {
        poured = { ..m, pours: m.pours + 1, path: "${m.path}f" }
        advance(poured)
    } else {
        m
    }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "Out of time. Reset to retry." } } else { m }

## A click rotates the clicked tile (walking the cursor there on the
## tape, so restore replays it); the button row pours / changes level /
## resets. Board rows are view rows 1-5, tiles three columns wide after
## the source marker.
pointer = |m, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        if !(tap.release and tap.is_click and tap.button == "primary") {
            m
        } else if tap.y >= 9 {
            if tap.x <= 7 { update(m, 1, "f") }
            else if tap.x <= 16 { update(m, 1, "v") }
            else { init(m.seed) }
        } else if m.phase != "in_progress" {
            m
        } else if tap.y >= 1 and tap.y <= height and tap.x >= 1 {
            col = (tap.x - 1) / 3
            if col >= width {
                m
            } else {
                target = (tap.y - 1) * width + col
                walked = List.fold(RocList.indices(height), m, |acc, _i|
                    if acc.cursor / width < target / width { act(acc, "s") }
                    else if acc.cursor / width > target / width { act(acc, "w") }
                    else { acc })
                walked2 = List.fold(RocList.indices(width), walked, |acc, _i|
                    if acc.cursor % width < target % width { act(acc, "d") }
                    else if acc.cursor % width > target % width { act(acc, "a") }
                    else { acc })
                capped(act(walked2, "x"))
            }
        } else {
            m
        }
    }
    Err(_) => m
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if Str.contains(key, "{") and !(RocCap.is_beat(key)) { pointer(m, key) }
    else if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "v" and m.path == "" { { ..m, difficulty: 1 + m.difficulty % 3 } }
    else { capped(act(m, key)) }

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 200 + 5 * m.pours } else { 0 }
    10 * List.len(m.filled) + bonus
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 500)

## ---- view ----------------------------------------------------------------------

glyph : U64, Bool -> Str
glyph = |mask, wet|
    if mask == north + south { if wet { "┃" } else { "│" } }
    else if mask == east + west { if wet { "━" } else { "─" } }
    else if mask == north + east { if wet { "┗" } else { "└" } }
    else if mask == east + south { if wet { "┏" } else { "┌" } }
    else if mask == south + west { if wet { "┓" } else { "┐" } }
    else if mask == west + north { if wet { "┛" } else { "┘" } }
    else if wet { "╋" } else { "┼" }

square : Model, U64 -> Str
square = |m, pos| {
    mark = glyph(at(m.tiles, pos), filled_at(m, pos))
    if pos == m.cursor { "[${mark}]" }
    else if pos == m.front and m.phase == "in_progress" { "(${mark})" }
    else { " ${mark} " }
}

board : Model -> Str
board = |m| {
    rows = List.map(RocList.indices(height), |y| {
        left = if y == m.source { ">" } else { " " }
        right = if y == m.drain { ">" } else { " " }
        cells = Str.join_with(List.map(RocList.indices(width), |x| square(m, y * width + x)), "")
        "${left}${cells}${right}"
    })
    Str.join_with(rows, "\n")
}

timing : Model -> Str
timing = |m|
    if m.phase != "in_progress" { "Filled ${List.len(m.filled).to_str()}  Pours ${m.pours.to_str()}" }
    else if m.path == "" { "Water waits for your first move" }
    else if m.beats < delay { "Water starts in ${(delay - m.beats).to_str()} beats" }
    else { "Water moves every ${period(m).to_str()} beats  Filled ${List.len(m.filled).to_str()}" }

view : Model -> Str
view = |m| {
    hint = if m.path == "" { "WASD cursor  X rotate  U undo  F pour  V level before play - or click a tile\n[Pour] [Level] [Reset]" } else { "WASD cursor  X rotate  U undo  F pour - or click a tile\n[Pour] [Level] [Reset]" }
    "PIPE PUZZLE  ${level(m)}  ${score(m).to_str()} pts\n${board(m)}\n${timing(m)}\n${m.notice}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "pipe-puzzle", title: "Pipe Puzzle", phase: m.phase, level: level(m), difficulty: m.difficulty, score: score(m),
    fields: [{ name: "filled", value: List.len(m.filled) }, { name: "pours", value: m.pours }, { name: "beats", value: m.beats }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick.
step_key : Model, Str -> Model
step_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the starting level; the tape holds every
# accepted input, so restore recomputes the grid, the water and the score.
snapshot : Model -> Str
snapshot = |m| Tape.write("PP1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "PP1", { seeds: seed_count, levels: 3, budget: max_path }, |seed, picked| { ..init(seed), difficulty: picked }, step_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0's route: turn every route tile into place, then pour 18 squares.
route_zero : Str
route_zero = "dxxsxxxdxxwdssxdxxwwxxdxsxsssxxdxxwxffffffffffffffffff"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and List.len(out.filled) == 18 and out.pours == 18 and score(out) == 470 and restore(snapshot(out)) == out
}
expect play({ ..init(0), difficulty: 3 }, route_zero).phase == "won"
expect {
    grid = grid_for(0)
    grid.source == 0 and grid.drain == 3 and List.len(grid.route) == 18 and List.take_first(grid.tiles, 5) == [10, 3, 6, 12, 9]
}
expect List.all(RocList.indices(seed_count), |s| {
    grid = grid_for(s)
    List.len(grid.tiles) == cell_count and List.first(grid.route) == Ok(grid.source * width) and List.last(grid.route) == Ok(grid.drain * width + width - 1)
})
expect turn(north + east) == east + south and turn(west + north) == north + east and turn(cross) == cross and opposite(east) == west
expect {
    leak = play(init(0), "ff")
    leak.phase == "lost" and score(leak) == 10 and Str.contains(leak.notice, "Leak at column 2, row 1")
}
expect play(init(0), "........").beats == 0 and play(init(0), "........").path == ""
expect {
    early = play(init(0), "d........")
    early.phase == "in_progress" and List.len(early.filled) == 1 and early.front == 1
}
expect play(init(0), "d...........").phase == "lost"
expect play(init(0), "fx").tiles == play(init(0), "f").tiles
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "dv").difficulty == 3 and play(init(0), "vvv").difficulty == 2
}
expect {
    tape = List.fold(RocList.indices(300), "", |acc, _i| "${acc}da")
    out = play(init(0), tape)
    out.phase == "lost" and Str.count_utf8_bytes(out.path) == max_path and out.notice == "Out of time. Reset to retry."
}
expect update(play(init(0), "ff"), 1, "reset") == init(0) and update(play(init(0), "ff"), 1, "d") == play(init(0), "ff")
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "ff"))}x") == init(0)
expect restore("PP1104") == init(0) and restore("PP1002") == init(0) and restore("PP1") == init(0) and restore("bad") == init(0)
expect Str.contains(view(init(0)), ">") and Str.contains(view(init(0)), "V level before play")
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")

# Click-to-rotate, undo and buttons (lane QS). A click on the first tile
# walks the cursor there and turns it, recorded on the tape.
expect {
    clicked = update(init(0), 1, "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":2,\"y\":1}")
    clicked.cursor == 0 and clicked.tiles != init(0).tiles and restore(snapshot(clicked)) == clicked
}
expect play(init(0), "xu").tiles == init(0).tiles
expect Str.contains(view(init(0)), "[Pour] [Level] [Reset]")
