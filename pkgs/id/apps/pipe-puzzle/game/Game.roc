import lib.RocCap
import lib.RocJson
import lib.Pointer
import rng.Rng
import kit.Record
import lib.RocList
import kit.Tape
import lib.RocText

# Pipe Puzzle: rotate tiles on a 7 x 5 grid so water from the source on
# the left edge reaches the drain on the right edge.
#
# A tile is a mask of its open sides: north 1, east 2, south 4, west 8.
# Straights and corners turn clockwise; a cross (15) never needs to. The
# seed draws a monotone route from source to drain first, so every grid
# can be solved by rotation alone, then fills the other squares and turns
# every tile a random number of quarter turns.
#
# After the first real move (cursor, turn, undo or pour; rejected inputs
# and Help do not start it), the water front waits eight beats, then enters
# one square every four, three or two beats (Easy, Normal, Hard). F pours
# one square at once. A filled square is locked. Water that meets a closed
# side, a filled square or the grid edge anywhere but the drain ends the run.
# The view always states the GOAL, or DANGER when the next square will leak.
# U undoes the last turned tile wherever the cursor has wandered. Reset and
# R (rematch) keep seed and level; N after a win advances the seed and
# raises the level (capped at Hard), after a loss it advances the seed at
# the same level. Button labels work as text too (Pour, Next, ...), as do
# arrows and words like rotate/undo/level/help, in any case. Rejected
# inputs are recorded on the tape as one punctuation code, so a snapshot
# replays the same notice; legacy tapes (wasdxf and beats) are unchanged.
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
        notice: "Turn the pipes to join source row ${(grid.source + 1).to_str()} to drain row ${(grid.drain + 1).to_str()}. Water starts after your first move.", path: "",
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

side_name : U64 -> Str
side_name = |side| if side == north { "north" } else if side == east { "east" } else if side == south { "south" } else { "west" }

## Whether the water can enter (and leave) the front square safely.
front_safe : Model -> Bool
front_safe = |m| {
    tile = at(m.tiles, m.front)
    if m.front == 99 or filled_at(m, m.front) or !opens(tile, m.entry) {
        Bool.False
    } else {
        out = if tile == cross { opposite(m.entry) } else { tile - m.entry }
        ahead = beyond(m.front, out)
        ahead != 99 or (out == east and m.front == m.drain * width + width - 1)
    }
}

## The water enters the front square, then either moves on, reaches the
## drain, or leaks.
advance : Model -> Model
advance = |m| {
    pos = m.front
    tile = at(m.tiles, pos)
    if !opens(tile, m.entry) or filled_at(m, pos) {
        { ..m, phase: "lost", notice: "Leak at ${place(pos)}. R rematch this seed, N next seed." }
    } else {
        out = if tile == cross { opposite(m.entry) } else { tile - m.entry }
        filled = List.append(m.filled, pos)
        ahead = beyond(pos, out)
        if ahead != 99 {
            stepped = { ..m, filled, front: ahead, entry: opposite(out) }
            notice = if front_safe(stepped) {
                "Water at ${place(pos)}. Next square ${place(ahead)} is open."
            } else {
                "Water at ${place(pos)}. DANGER: next square ${place(ahead)} will leak - turn it now!"
            }
            { ..stepped, notice }
        } else if out == east and pos == m.drain * width + width - 1 {
            next_diff = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
            { ..m, filled, front: 99, phase: "won", notice: "WIN! The water reached the drain. N next: seed ${((m.seed + 1) % seed_count).to_str()} on ${Record.level_name(next_diff)}; R rematch." }
        } else {
            { ..m, filled, phase: "lost", notice: "Spilled off the grid at ${place(pos)}. R rematch this seed, N next seed." }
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

## The clock runs only once a real move is on the tape; rejected-input
## codes, Help and level picks before play do not start the water.
started : Model -> Bool
started = |m|
    Str.contains(m.path, "w") or Str.contains(m.path, "a") or Str.contains(m.path, "s")
    or Str.contains(m.path, "d") or Str.contains(m.path, "x") or Str.contains(m.path, "u")
    or Str.contains(m.path, "f")

## Notices for recorded non-move codes. Replaying the code in the same
## state reproduces the same notice, so snapshots stay exact.
note_text : Model, Str -> Str
note_text = |m, code|
    if code == "#" { "Edge of the grid: cursor stays at ${place(m.cursor)}. Move inward, X rotate, F pour." }
    else if code == "%" { "Locked: ${place(m.cursor)} is filled with water and cannot turn." }
    else if code == "*" { "Cross at ${place(m.cursor)} opens every side and never needs turning." }
    else if code == "&" { "Undo blocked: the last turned square is filled and locked." }
    else if code == "?" { "Nothing to undo yet: X turns the tile under the cursor first." }
    else if code == "@" { "Level is locked once play starts; Reset, then V level before moving." }
    else if code == "~" { "Next unlocks after a win or loss; finish this run or Reset to retry it." }
    else if code == ";" { "Water waits for your first move: WASD cursor, X rotate, F pour." }
    else if code == "$" { "Run over: N next puzzle, R rematch this seed, H help." }
    else if code == "h" and m.phase != "in_progress" { "Help: N next puzzle (a win raises the level), R rematch this seed at this level." }
    else if code == "h" { "Help: WASD cursor, X rotate, U undo last turn, F pour, V level before play. Join source to drain; DANGER marks the leaking square." }
    else if m.phase != "in_progress" { "Unknown input. N next, R rematch, H help." }
    else { "Unknown input. WASD cursor, X rotate, U undo, F pour, H help." }

## Record a rejected input / Help as its one-character code (within the
## tape budget) instead of silently ignoring it.
note : Model, Str -> Model
note = |m, code| {
    path = if Str.count_utf8_bytes(m.path) < max_path { "${m.path}${code}" } else { m.path }
    { ..m, path, notice: note_text(m, code) }
}

is_marker : Str -> Bool
is_marker = |key|
    key == "#" or key == "%" or key == "*" or key == "&" or key == "?"
    or key == "@" or key == "~" or key == ";" or key == "$" or key == "!"

## The square last turned by X on the tape, or 99. U entries keep it:
## they counter-turned that same square. Legacy undo tapes hold xxx.
last_rotated : Model -> U64
last_rotated = |m| {
    done = List.fold(Str.to_utf8(m.path), { cursor: m.source * width, last: 99 }, |acc, b|
        if b == 119 { { ..acc, cursor: beyond(acc.cursor, north) } }
        else if b == 100 { { ..acc, cursor: beyond(acc.cursor, east) } }
        else if b == 115 { { ..acc, cursor: beyond(acc.cursor, south) } }
        else if b == 97 { { ..acc, cursor: beyond(acc.cursor, west) } }
        else if b == 120 { { ..acc, last: acc.cursor } }
        else { acc })
    done.last
}

act : Model, Str -> Model
act = |m, key| {
    target = move_to(m.cursor, key)
    tile = at(m.tiles, m.cursor)
    if target != 99 {
        { ..m, cursor: target, path: "${m.path}${key}", notice: "Cursor ${place(target)}." }
    } else if key == "w" or key == "a" or key == "s" or key == "d" {
        note(m, "#")
    } else if key == "u" {
        spot = last_rotated(m)
        if spot == 99 {
            note(m, "?")
        } else if filled_at(m, spot) {
            note(m, "&")
        } else {
            tiles = List.set(m.tiles, spot, turned(at(m.tiles, spot), 3)) ?? m.tiles
            { ..m, tiles, cursor: spot, path: "${m.path}u", notice: "Undid the turn at ${place(spot)}; cursor moved there." }
        }
    } else if key == "x" and filled_at(m, m.cursor) {
        note(m, "%")
    } else if key == "x" and tile == cross {
        note(m, "*")
    } else if key == "x" {
        tiles = List.set(m.tiles, m.cursor, turn(tile)) ?? m.tiles
        { ..m, tiles, path: "${m.path}x", notice: "Turned ${place(m.cursor)}." }
    } else if key == "f" {
        poured = { ..m, pours: m.pours + 1, path: "${m.path}f" }
        advance(poured)
    } else {
        note(m, "!")
    }
}

## A run that has used every input slot times out.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", notice: "Out of time. R rematch this seed, N next seed." } } else { m }

## Fresh run keeping the chosen level; Reset/rematch keep seed and
## level, Next advances the seed and (after a win) raises the level.
fresh : U64, U64 -> Model
fresh = |seed, difficulty| { ..init(seed), difficulty }

next_model : Model -> Model
next_model = |m|
    fresh((m.seed + 1) % seed_count, if m.phase == "won" and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty })

## Text aliases for every key and every declared button label, any case
## (update lowercases first). Markers pass through for tape replay.
canonical : Str -> Str
canonical = |text|
    if text == "" { "" }
    else if text == "w" or text == "up" or text == "arrowup" { "w" }
    else if text == "a" or text == "left" or text == "arrowleft" { "a" }
    else if text == "s" or text == "down" or text == "arrowdown" { "s" }
    else if text == "d" or text == "right" or text == "arrowright" { "d" }
    else if text == "x" or text == "rotate" or text == "[rotate]" or text == "turn" { "x" }
    else if text == "u" or text == "undo" or text == "[undo]" { "u" }
    else if text == "f" or text == "pour" or text == "[pour]" { "f" }
    else if text == "v" or text == "level" or text == "[level]" or text == "difficulty" { "v" }
    else if text == "n" or text == "next" or text == "[next]" { "n" }
    else if text == "r" or text == "rematch" or text == "[rematch]" or text == "retry" { "r" }
    else if text == "h" or text == "help" or text == "[help]" { "h" }
    else if text == "reset" or text == "[reset]" or text == "restart" { "reset" }
    else if text == "tick" or text == "." { "tick" }
    else if is_marker(text) { text }
    else { "!" }

## The declared button row (view row 10) for the current state, by the
## exact label spans in `buttons` below; spaces fall to the left button.
button_key : Model, U64 -> Str
button_key = |m, x|
    if m.phase != "in_progress" {
        # [Next] [Rematch] [Help]
        if x <= 5 { "n" } else if x <= 15 { "r" } else if x <= 22 { "h" } else { "!" }
    } else if !started(m) {
        # [Rotate] [Undo] [Pour] [Level] [Reset]
        if x <= 7 { "x" } else if x <= 14 { "u" } else if x <= 21 { "f" } else if x <= 29 { "v" } else if x <= 37 { "reset" } else { "!" }
    } else {
        # [Rotate] [Undo] [Pour] [Reset] [Help]
        if x <= 7 { "x" } else if x <= 14 { "u" } else if x <= 21 { "f" } else if x <= 29 { "reset" } else if x <= 36 { "h" } else { "!" }
    }

## A click rotates the clicked tile (walking the cursor there on the
## tape, so restore replays it); the button row acts as its labels say.
## Board rows are view rows 1-5, tiles three columns wide after the
## source marker; title/timing/goal/notice/hint are rows 0 and 6-9.
pointer = |m, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        if !(tap.release and tap.is_click and tap.button == "primary") {
            m
        } else if tap.y >= 10 {
            update(m, 1, button_key(m, tap.x))
        } else if tap.y >= 1 and tap.y <= height and tap.x >= 1 and tap.x <= width * 3 {
            if m.phase != "in_progress" {
                update(m, 1, "$")
            } else {
                col = (tap.x - 1) / 3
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
            update(m, 1, "!")
        }
    }
    Err(_) => m
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if Str.contains(key, "{") and !(RocCap.is_beat(key)) { pointer(m, key) }
    else if RocCap.is_beat(key) {
        # Host beats are silent before the first move and after the run.
        if m.phase == "in_progress" and started(m) { capped(tick(m)) } else { m }
    } else {
        canon = canonical(RocText.lowercase(Str.trim(key)))
        if canon == "" { m }
        else if canon == "reset" or canon == "r" { fresh(m.seed, m.difficulty) }
        else if canon == "n" {
            if m.phase != "in_progress" { next_model(m) } else { capped(note(m, "~")) }
        }
        else if canon == "h" { capped(note(m, "h")) }
        else if is_marker(canon) { capped(note(m, canon)) }
        else if m.phase != "in_progress" { note(m, "$") }
        else if canon == "tick" {
            if started(m) { capped(tick(m)) } else { capped(note(m, ";")) }
        }
        else if canon == "v" {
            if !started(m) { { ..m, difficulty: 1 + m.difficulty % 3 } } else { capped(note(m, "@")) }
        }
        else { capped(act(m, canon)) }
    }

score : Model -> U64
score = |m| {
    bonus = if m.phase == "won" { 200 + 5 * m.pours } else { 0 }
    10 * List.len(m.filled) + bonus
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress", 500)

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
    else if !started(m) { "Water waits for your first move" }
    else if m.beats < delay { "Water starts in ${(delay - m.beats).to_str()} beats" }
    else { "Water moves every ${period(m).to_str()} beats, next in ${(period(m) - (m.beats - delay) % period(m)).to_str()}  Filled ${List.len(m.filled).to_str()}" }

## Always-on goal, or the exact square that will leak and why.
goal_line : Model -> Str
goal_line = |m|
    if m.phase == "won" { "GOAL reached: filled ${List.len(m.filled).to_str()} squares. N next puzzle, harder; R rematch." }
    else if m.phase == "lost" { "GOAL missed: filled ${List.len(m.filled).to_str()} squares. R rematch this seed, N next seed." }
    else if front_safe(m) { "GOAL: join source row ${(m.source + 1).to_str()} to drain row ${(m.drain + 1).to_str()}; next square ${place(m.front)} is open." }
    else if filled_at(m, m.front) { "DANGER: water will leak at ${place(m.front)} - that square is already filled and locked; R rematch or N after the leak." }
    else if !opens(at(m.tiles, m.front), m.entry) { "DANGER: water will leak at ${place(m.front)} - that square is closed to the ${side_name(m.entry)}; turn it before water arrives." }
    else { "DANGER: water will spill from ${place(m.front)} - its exit leaves the grid away from the drain; turn it before water arrives." }

## Declared controls; every label works as a click (button_key) and as
## typed text (canonical). Level only appears while it can still change.
buttons : Model -> Str
buttons = |m|
    if m.phase != "in_progress" { "[Next] [Rematch] [Help]" }
    else if !started(m) { "[Rotate] [Undo] [Pour] [Level] [Reset]" }
    else { "[Rotate] [Undo] [Pour] [Reset] [Help]" }

view : Model -> Str
view = |m| {
    hint =
        if m.phase != "in_progress" { "N next (a win raises the level)  R rematch  H help" }
        else if !started(m) { "WASD cursor  X rotate  U undo  F pour  V level before play  H help - or click a tile" }
        else { "WASD cursor  X rotate  U undo  F pour  H help - or click a tile" }
    "PIPE PUZZLE  seed ${m.seed.to_str()}  ${level(m)}  ${score(m).to_str()} pts\n${board(m)}\n${timing(m)}\n${goal_line(m)}\n${m.notice}\n${hint}\n${buttons(m)}"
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

# The header holds the seed and level; the tape holds every accepted
# input plus one code per rejected input/Help, so restore recomputes
# the grid, the water, the score and the notice. Legacy tapes replay
# as before (their undo was taped as xxx, which still counter-turns).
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
    out.phase == "lost" and Str.count_utf8_bytes(out.path) == max_path and out.notice == "Out of time. R rematch this seed, N next seed."
}
expect update(play(init(0), "ff"), 1, "reset") == init(0) and update(play(init(0), "ff"), 1, "d").path == "ff$"
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "ff"))}x") == init(0)
expect restore("PP1104") == init(0) and restore("PP1002") == init(0) and restore("PP1") == init(0) and restore("bad") == init(0)
expect Str.contains(view(init(0)), ">") and Str.contains(view(init(0)), "V level before play") and Str.contains(view(init(0)), "GOAL: join source row 1 to drain row 4")
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")

# Click-to-rotate, undo and buttons (lane QS). A click on the first tile
# walks the cursor there and turns it, recorded on the tape.
expect {
    clicked = update(init(0), 1, "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":2,\"y\":1}")
    clicked.cursor == 0 and clicked.tiles != init(0).tiles and restore(snapshot(clicked)) == clicked
}
expect play(init(0), "xu").tiles == init(0).tiles
expect Str.contains(view(init(0)), "[Rotate] [Undo] [Pour] [Level] [Reset]") and Str.contains(view(play(init(0), "d")), "[Rotate] [Undo] [Pour] [Reset] [Help]") and Str.contains(view(play(init(0), "ff")), "[Next] [Rematch] [Help]")

# ---- second pass: buttons, aliases, feedback, next/rematch ----------------

play_keys : Model, List(Str) -> Model
play_keys = |m, keys| List.fold(keys, m, |acc, k| update(acc, 1, k))

click : Model, U64, U64 -> Model
click = |m, x, y| update(m, 1, "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}")

# Every declared label works as typed text, any case; arrows/words too.
expect {
    out = play_keys(init(0), ["RIGHT", "Rotate", "Undo", "Pour"])
    out.pours == 1 and out.tiles == init(0).tiles and out.path == "dxuf" and restore(snapshot(out)) == out
}
expect update(init(0), 1, "Level").difficulty == 3 and update(init(0), 1, "up").path == "#"
expect {
    helped = update(init(0), 1, "help")
    helped.path == "h" and Str.contains(helped.notice, "Help:") and update(helped, 1, "tick").beats == 0 and restore(snapshot(helped)) == helped
}

# Declared button row clicks (view row 10), exact label spans per state.
expect click(init(0), 23, 10).difficulty == 3 and click(init(0), 16, 10).pours == 1
expect {
    turned_click = click(init(0), 0, 10)
    undone_click = click(turned_click, 9, 10)
    turned_click.path == "x" and undone_click.tiles == init(0).tiles and undone_click.path == "xu"
}
expect click(play(init(0), "vd"), 23, 10) == { ..init(0), difficulty: 3 }
expect Str.contains(click(play(init(0), "d"), 31, 10).notice, "Help:")
expect click(play(init(0), "ff"), 0, 10).seed == 1 and click(play(init(0), "ff"), 7, 10) == init(0)
expect click(play(init(0), "ff"), 17, 10).path == "ffh"

# Reset/rematch preserve level; loss-next keeps level, win-next escalates.
expect update(play(init(0), "vd"), 1, "reset") == { ..init(0), difficulty: 3 }
expect {
    lost_hard = play({ ..init(0), difficulty: 3 }, "ff")
    rematch = update(lost_hard, 1, "Rematch")
    nxt = update(lost_hard, 1, "Next")
    lost_hard.phase == "lost" and rematch == { ..init(0), difficulty: 3 }
    and nxt.seed == 1 and nxt.difficulty == 3 and nxt.phase == "in_progress"
    and restore(snapshot(nxt)) == nxt
}
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "n")
    # Play the escalated puzzle to a terminal phase by pouring it out.
    done = play(nxt, "ffffffffffffffffffffffffffffffffffffffff")
    nxt.seed == 1 and nxt.difficulty == 3 and restore(snapshot(nxt)) == nxt
    and done.phase != "in_progress" and restore(snapshot(done)) == done
    and update(won, 1, "r") == init(0)
    and next_model({ ..won, difficulty: 3 }).difficulty == 3
}

# Rejected inputs answer, are taped, replay exactly, and do not start
# the clock or lock the level.
expect {
    bumped = update(init(0), 1, "w")
    bumped.path == "#" and Str.contains(bumped.notice, "Edge of the grid")
    and update(bumped, 1, "tick").beats == 0 and update(bumped, 1, "v").difficulty == 3
    and wants(bumped) == wants(init(0)) and restore(snapshot(bumped)) == bumped
}
expect {
    unknown = update(init(0), 1, "dance")
    unknown.path == "!" and Str.contains(unknown.notice, "Unknown input") and restore(snapshot(unknown)) == unknown
}
expect {
    early_next = update(init(0), 1, "next")
    late_level = play(init(0), "dv")
    early_next.path == "~" and Str.contains(early_next.notice, "Next unlocks")
    and late_level.path == "d@" and late_level.difficulty == 2
    and Str.contains(late_level.notice, "Level is locked") and restore(snapshot(late_level)) == late_level
}
expect {
    locked = play(init(0), "fx")
    over = play(init(0), "ffx")
    locked.path == "f%" and Str.contains(locked.notice, "Locked:")
    and over.path == "ff$" and Str.contains(over.notice, "Run over:")
    and restore(snapshot(locked)) == locked and restore(snapshot(over)) == over
}
expect {
    crossed = update({ ..init(0), tiles: List.set(init(0).tiles, 0, cross) ?? init(0).tiles }, 1, "x")
    crossed.path == "*" and Str.contains(crossed.notice, "Cross at")
}

# Undo counter-turns the last turned tile, not the cursor tile, and
# refuses (with a reason) when there is nothing or it is locked.
expect {
    out = play(init(0), "dxau")
    out.tiles == init(0).tiles and out.cursor == 1 and out.path == "dxau" and restore(snapshot(out)) == out
}
expect {
    none = update(init(0), 1, "u")
    locked_undo = play(init(0), "xxfu")
    none.path == "?" and none.tiles == init(0).tiles
    and locked_undo.path == "xxf&" and Str.contains(locked_undo.notice, "Undo blocked")
    and restore(snapshot(locked_undo)) == locked_undo
}

# GOAL/DANGER feedback names the leaking square before it leaks.
expect {
    poured = play(init(0), "f")
    Str.contains(poured.notice, "DANGER: next square column 2, row 1")
    and Str.contains(view(poured), "DANGER: water will leak at column 2, row 1")
    and Str.contains(view(poured), "closed to the west")
}
