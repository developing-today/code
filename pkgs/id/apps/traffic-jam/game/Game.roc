import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList
import primitives.Cohort

## Traffic Jam: slide the red car X out of a gridlocked 6x6 lot.
##
## Every vehicle is two or three cells long and slides only along its own
## axis: a horizontal vehicle moves left or right, a vertical one up or
## down. A vehicle can slide any number of cells in one move as long as
## every cell it passes through is empty and it stays on the lot. The exit
## gate is on the right edge of row 3; the episode is cleared when X reaches
## it.
##
## The seed picks the starting episode from a bank of eight, graded by the
## minimum number of moves that clears each one (its par). `episode <k>`
## switches episode, `undo` takes back the last move, `restart` lays the lot
## out again and the best (fewest moves) for each episode is kept for the
## rest of the session.
##
## Arcade rules: each attempt has a fuel budget (slides) sized from par and
## tightened on every loop after the last episode; running out of fuel
## before X is out loses the attempt. Hints cost score, undo never refunds
## fuel or hint debt, and `next` after a clear banks the score and advances
## (looping past Gridlock to a tighter, richer rematch). Invalid commands
## explain themselves in a notice and consume no move, fuel or history.
##
## Every command is a pure transition. Words work in any case, with or
## without brackets: `[Hint]`, `HINT` and `hint` are the same command.

Car : { id : U8, horiz : Bool, len : U64, pos : U64 }

Level : { name : Str, par : U64, rows : List(Str) }

Snap : { cars : List(Car), moves : U64 }

Model : {
    seed : U64,
    episode : U64,
    cars : List(Car),
    selected : U8,
    moves : U64,
    undo : List(Snap),
    history : List(Str),
    best : List(U64),
    won : Bool,
    notice : Str,
    hints : U64,
    fuel : U64,
    lost : Bool,
    loop : U64,
    banked : U64,
    difficulty : Str,
}

Slide : { id : U8, dir : Str, n : U64 }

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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

## ---- episodes ------------------------------------------------------------------

## The lot is six cells wide and six tall.
size : U64
size = 6

## X leaves through the gate on the right edge of this row (zero-based).
exit_row : U64
exit_row = 2

## `.` is an empty cell; each letter is one vehicle and `X` is the red car.
## Every episode is original. Par is the fewest moves that clear it, found
## by breadth-first search over every reachable lot; the test oracle below
## replays a par-length solution for each, and the browser test checks par
## with an independent solver.
episodes : List(Level)
episodes = [
    { name: "Side Street", par: 3, rows: [".AA.BB", "......", "XX...C", "DDEE.C", "FFFGGH", ".II..H"] },
    { name: "Corner Lot", par: 6, rows: [".AA..B", "CDDEEB", "C.XXFG", "C.HHFG", ".IJKK.", ".IJ.LL"] },
    { name: "Loading Zone", par: 9, rows: ["AAABB.", "CCDD.E", "XX.FGE", "HI.FG.", "HIJJJ.", "KKKLLL"] },
    { name: "School Run", par: 12, rows: ["ABBCC.", "ADDEFF", "XX.EGH", ".IIEGH", ".JJJKK", "..LL.."] },
    { name: "Market Day", par: 15, rows: ["AA.B..", "C..BDE", "CXX.DE", ".FG.DE", ".FGHII", "...HJJ"] },
    { name: "Stadium Exit", par: 17, rows: ["AAA.B.", "CD..BE", "CDXXBE", "FFG..H", "I.GJJH", "I.KKLL"] },
    { name: "Rush Hour", par: 21, rows: [".AAAB.", "CCD.BE", "XXD..E", "...FFG", "HIJJKG", "HILLK."] },
    { name: "Gridlock", par: 23, rows: ["....A.", "BBB.A.", "CXX.D.", "C.EED.", ".FGHH.", ".FG..."] },
]

episode_count : U64
episode_count = List.len(episodes)

level_of : U64 -> Level
level_of = |ep| List.get(episodes, ep) ?? { name: "", par: 0, rows: [] }

## Par 1-6 is a beginner lot, 7-12 intermediate, 13-18 advanced and the
## rest expert.
grade : U64 -> Str
grade = |par| if par <= 6 { "beginner" } else if par <= 12 { "intermediate" } else if par <= 18 { "advanced" } else { "expert" }

## Every row of a level's lot, one byte per cell, row after row.
lot_bytes : Level -> List(U8)
lot_bytes = |level| List.fold(level.rows, [], |acc, row| List.concat(acc, Str.to_utf8(row)))

## ---- setup ---------------------------------------------------------------------

## The seed picks the starting episode; no score is recorded yet.
init : U64 -> Model
init = |seed| {
    blank = { difficulty: "normal",
        seed,
        episode: 0,
        cars: [],
        selected: 0,
        moves: 0,
        undo: [],
        history: [],
        best: List.repeat(0, episode_count),
        won: Bool.False,
        notice: "",
        hints: 0,
        fuel: 0,
        lost: Bool.False,
        loop: 0,
        banked: 0,
    }
    board(blank, seed % episode_count)
}

## Lay out episode `ep` and clear the counters and the selection, keeping
## the seed, history and best scores.
board : Model, U64 -> Model
board = |model, ep| {
    cells = lot_bytes(level_of(ep))
    cars = List.fold(RocList.range(0, size * size), [], |acc, i| {
        b = List.get(cells, i) ?? 46
        if b == 46 or List.any(acc, |c| c.id == b) {
            acc
        } else {
            horiz = i % size + 1 < size and (List.get(cells, i + 1) ?? 46) == b
            List.append(acc, { id: b, horiz, len: List.count_if(cells, |other| other == b), pos: i })
        }
    })
    { ..model, episode: ep, cars, selected: 0, moves: 0, undo: [], won: Bool.False, lost: Bool.False, fuel: fuel_max(ep, model.loop) }
}

## Slides allowed per attempt: par plus slack, tightened by two per loop
## (never below par + 2), so rematches escalate instead of repeating.
fuel_max : U64, U64 -> U64
fuel_max = |ep, loop| {
    par = (level_of(ep)).par
    slack = 6 + par / 2
    cut = loop * 2
    room = if slack > cut + 2 { slack - cut } else { 2 }
    par + room
}

noted : Model, Str -> Model
noted = |model, text| { ..model, notice: text }

## ---- lot helpers ---------------------------------------------------------------

## The cells a vehicle covers.
covers : Car, U64 -> Bool
covers = |car, cell| {
    row = car.pos / size
    col = car.pos % size
    if car.horiz {
        cell / size == row and cell % size >= col and cell % size < col + car.len
    } else {
        cell % size == col and cell / size >= row and cell / size < row + car.len
    }
}

occupant : Model, U64 -> Try(Car, [Empty])
occupant = |model, cell| match List.find_first(model.cars, |car| covers(car, cell)) {
    Ok(car) => Ok(car)
    Err(_) => Err(Empty)
}

is_empty : Model, U64 -> Bool
is_empty = |model, cell| !(List.any(model.cars, |car| covers(car, cell)))

car_of : Model, U8 -> Try(Car, [Missing])
car_of = |model, id| match List.find_first(model.cars, |car| car.id == id) {
    Ok(car) => Ok(car)
    Err(_) => Err(Missing)
}

## X has reached the gate: it fills the last cells of the exit row.
cleared : List(Car) -> Bool
cleared = |cars| List.any(cars, |car| car.id == 88 and car.horiz and car.pos == exit_row * size + size - car.len)

## The cells a slide passes through, and the vehicle's new top-left cell, or
## an error when the slide crosses the vehicle's axis or leaves the lot.
path_of : Car, Str, U64 -> Try({ cells : List(U64), pos : U64 }, [Illegal])
path_of = |car, dir, n| {
    row = car.pos / size
    col = car.pos % size
    steps = RocList.range(0, n)
    if n == 0 {
        Err(Illegal)
    } else if car.horiz and dir == "r" and col + car.len + n <= size {
        Ok({ cells: List.map(steps, |k| car.pos + car.len + k), pos: car.pos + n })
    } else if car.horiz and dir == "l" and col >= n {
        Ok({ cells: List.map(steps, |k| car.pos - k - 1), pos: car.pos - n })
    } else if !(car.horiz) and dir == "d" and row + car.len + n <= size {
        Ok({ cells: List.map(steps, |k| car.pos + (car.len + k) * size), pos: car.pos + n * size })
    } else if !(car.horiz) and dir == "u" and row >= n {
        Ok({ cells: List.map(steps, |k| car.pos - (k + 1) * size), pos: car.pos - n * size })
    } else {
        Err(Illegal)
    }
}

## ---- moves -------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    trimmed = Str.trim(ev)
    if Str.starts_with(trimmed, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d, notice: "Difficulty: ${d}" }
            Err(_) => m
        }
    } else {
        { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    text = unbracket(Str.trim(raw))
    args = List.keep_if(Str.split_on(text, " "), |part| part != "")
    command = RocText.lowercase(List.get(args, 0) ?? "")
    if command == "" {
        noted(model, "Type a slide like Bl2 or b left 2, or hint, undo, restart, next, help.")
    } else if Str.contains(raw, "{") {
        update_pointer(model, raw)
    } else if command == "new" {
        if List.len(args) == 2 {
            match U64.from_str(List.get(args, 1) ?? "") {
                Ok(seed) => init(seed)
                Err(_) => noted(model, "new needs a numeric seed, like new 6. Nothing changed.")
            }
        } else {
            noted(model, "new needs exactly one numeric seed, like new 6. Nothing changed.")
        }
    } else {
        match canonical(args) {
            Ok(cmd) => {
                if cmd == "help" {
                    noted(model, "Commands: <car><u|d|l|r>[cells] like Bl2, Bleft or b left 2; select <car>; hint (-50 score); undo (no fuel refund); restart/reset (same episode, loop and banked score); next (after a clear: bank and advance; after a loss: retry); episode <1-${episode_count.to_str()}>; new <seed>. Words work in any case, bracketed or not.")
                } else if cmd == "next" and !(model.won) and !(model.lost) {
                    noted(model, "Next is locked until X is out (or the attempt is lost) - no skipping lots. Clear this one first; hint costs 50 score if stuck.")
                } else if cmd == "next" and model.lost {
                    apply(model, "restart")
                } else {
                    apply(model, cmd)
                }
            }
            Err(_) => noted(model, "Unknown command '${text}'. Try a slide like Bl2 or b left 2, select <car>, hint, undo, restart, next, episode <1-${episode_count.to_str()}>, or help. Nothing changed and no fuel was spent.")
        }
    }
}

## `[Hint]` and `Hint` are the same command: strip one bracket pair.
unbracket : Str -> Str
unbracket = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) >= 2 and (List.first(bytes) ?? 0) == 91 and (List.last(bytes) ?? 0) == 93 {
        match Str.from_utf8(List.drop_last(List.drop_first(bytes, 1), 1)) {
            Ok(inner) => Str.trim(inner)
            Err(_) => text
        }
    } else {
        text
    }
}

## The canonical text of a typed command: `undo`, `restart`, `hint`, `next`,
## `help`, `episode <k>`, `select <ID>`, or a slide such as `Bl2` (vehicle,
## direction, cells). Aliases and any casing fold to the canonical form, so
## the recorded history (and snapshot replay) is unchanged in shape.
canonical : List(Str) -> Try(Str, [Unknown])
canonical = |args| {
    first = RocText.lowercase(List.get(args, 0) ?? "")
    count = List.len(args)
    if count == 1 and (first == "undo" or first == "back") {
        Ok("undo")
    } else if count == 1 and (first == "restart" or first == "reset" or first == "retry") {
        Ok("restart")
    } else if count == 1 and (first == "hint" or first == "next" or first == "continue") {
        Ok(if first == "continue" { "next" } else { first })
    } else if count == 1 and (first == "help" or first == "?" or first == "h") {
        Ok("help")
    } else if count == 2 and (first == "episode" or first == "level") {
        k = List.get(args, 1) ?? ""
        Ok("episode ${k}")
    } else if count == 2 and first == "select" {
        match vehicle_id(List.get(args, 1) ?? "") {
            Ok(id) => Ok("select ${byte_str(id)}")
            Err(_) => Err(Unknown)
        }
    } else if count == 1 {
        match parse_slide(List.get(args, 0) ?? "") {
            Ok(s) => Ok(slide_text(s))
            Err(_) => Err(Unknown)
        }
    } else if count == 2 or count == 3 {
        id = vehicle_id(List.get(args, 0) ?? "")
        dir = direction(RocText.lowercase(List.get(args, 1) ?? ""))
        n = if count == 3 { U64.from_str(List.get(args, 2) ?? "") } else { Ok(1) }
        match (id, dir, n) {
            (Ok(i), Ok(d), Ok(k)) => Ok(slide_text({ id: i, dir: d, n: k }))
            _ => Err(Unknown)
        }
    } else {
        Err(Unknown)
    }
}

## A single letter names a vehicle, in either case.
vehicle_id : Str -> Try(U8, [Bad])
vehicle_id = |text| match Str.to_utf8(text) {
    [b] => {
        if b >= 65 and b <= 90 {
            Ok(b)
        } else if b >= 97 and b <= 122 {
            Ok(b - 32)
        } else {
            Err(Bad)
        }
    }
    _ => Err(Bad)
}

direction : Str -> Try(Str, [Bad])
direction = |word| {
    if word == "u" or word == "up" {
        Ok("u")
    } else if word == "d" or word == "down" {
        Ok("d")
    } else if word == "l" or word == "left" {
        Ok("l")
    } else if word == "r" or word == "right" {
        Ok("r")
    } else {
        Err(Bad)
    }
}

## `bl`, `Bl2`, `xr4` or the word form `Bleft` / `Cup2`: a vehicle letter,
## a direction (letter or word) and an optional count of cells (one when
## left out).
parse_slide : Str -> Try(Slide, [Bad])
parse_slide = |text| {
    bytes = Str.to_utf8(text)
    lower = RocText.lowercase(text)
    word = List.find_first(["up", "down", "left", "right"], |w| {
        tail = List.drop_first(Str.to_utf8(lower), 1)
        head = List.take_first(tail, List.len(Str.to_utf8(w)))
        head == Str.to_utf8(w)
    })
    match word {
        Ok(w) => {
            rest = List.drop_first(bytes, 1 + List.len(Str.to_utf8(w)))
            n =
                if List.is_empty(rest) {
                    Ok(1)
                } else if List.all(rest, |b| b >= 48 and b <= 57) and List.len(rest) <= 2 {
                    Ok(List.fold(rest, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
                } else {
                    Err(Bad)
                }
            match (vehicle_id(byte_str(List.get(bytes, 0) ?? 0)), direction(w), n) {
                (Ok(i), Ok(d), Ok(k)) => Ok({ id: i, dir: d, n: k })
                _ => Err(Bad)
            }
        }
        Err(_) => {
            if List.len(bytes) < 2 {
                Err(Bad)
            } else {
        id = vehicle_id(byte_str(List.get(bytes, 0) ?? 0))
        dir = direction(RocText.lowercase(byte_str(List.get(bytes, 1) ?? 0)))
        rest = List.drop_first(bytes, 2)
        n =
            if List.is_empty(rest) {
                Ok(1)
            } else if List.all(rest, |b| b >= 48 and b <= 57) and List.len(rest) <= 2 {
                Ok(List.fold(rest, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
            } else {
                Err(Bad)
            }
                match (id, dir, n) {
                    (Ok(i), Ok(d), Ok(k)) => Ok({ id: i, dir: d, n: k })
                    _ => Err(Bad)
                }
            }
        }
    }
}

slide_text : Slide -> Str
slide_text = |s| "${byte_str(s.id)}${s.dir}${s.n.to_str()}"

## Apply a canonical command and record it. A refused command appends no
## history and spends no fuel; it only sets an explanatory notice.
## `enforce` is Bool.False only when replaying a legacy (pre-fuel) snapshot,
## so an old long wander still restores instead of losing mid-replay.
apply : Model, Str -> Model
apply = |model, command| apply_mode(model, command, Bool.True)

apply_mode : Model, Str, Bool -> Model
apply_mode = |model, command, enforce| {
    args = Str.split_on(command, " ")
    head = List.get(args, 0) ?? ""
    if command == "undo" {
        if model.won {
            noted(model, "X is already out - undo is closed. Next banks the score, restart replays the lot.")
        } else if model.lost {
            noted(model, "Out of fuel - undo cannot resurrect a lost attempt. Restart or next retries the same lot.")
        } else {
            match List.last(model.undo) {
                Ok(prev) => { ..model, cars: prev.cars, moves: prev.moves, undo: List.drop_last(model.undo, 1), history: List.append(model.history, "undo"), notice: "Undone. Fuel and hint debt are not refunded." }
                Err(_) => noted(model, "Nothing to undo yet - slide a vehicle first.")
            }
        }
    } else if command == "next" {
        if model.won {
            banked = model.banked + score(model)
            if model.episode + 1 < episode_count {
                fresh = board({ ..model, banked }, model.episode + 1)
                { ..fresh, hints: 0, notice: "Banked ${score(model).to_str()}. Next lot, same loop ${model.loop.to_str()}.", history: List.append(model.history, "next") }
            } else {
                looped = { ..model, banked, loop: model.loop + 1 }
                fresh = board(looped, 0)
                { ..fresh, hints: 0, notice: "Banked ${score(model).to_str()}. Loop ${(model.loop + 1).to_str()}: tighter fuel, richer clears.", history: List.append(model.history, "next") }
            }
        } else if model.lost {
            apply_mode(model, "restart", enforce)
        } else if enforce {
            noted(model, "Next is locked until X is out (or the attempt is lost) - no skipping lots.")
        } else if model.episode + 1 < episode_count {
            # Legacy snapshots could record a mid-play next; replay it as-is.
            fresh = board(model, model.episode + 1)
            { ..fresh, hints: 0, notice: "", history: List.append(model.history, "next") }
        } else {
            noted(model, "Next is locked until X is out - this is the last lot of the loop.")
        }
    } else if command == "hint" {
        if model.won {
            noted(model, "X is already out - no hint needed and none charged. Next banks the score.")
        } else if model.lost {
            noted(model, "Out of fuel - restart or next retries the lot; no hint charged.")
        } else {
            hints = model.hints + 1
            { ..model, hints, notice: "Hint ${hints.to_str()} charged: -50 score (debt ${(hints * 50).to_str()}).", history: List.append(model.history, "hint") }
        }
    } else if command == "restart" {
        if model.moves == 0 and List.is_empty(model.undo) and !(model.lost) and !(model.won) {
            noted(model, "Already a fresh lot - slide a vehicle, or hint if stuck (-50 score).")
        } else {
            fresh = board(model, model.episode)
            { ..fresh, notice: "Lot reset: same episode, loop ${model.loop.to_str()}, banked ${model.banked.to_str()} and best scores kept; hint debt kept.", history: List.append(model.history, "restart") }
        }
    } else if List.len(args) == 2 and head == "episode" {
        match U64.from_str(List.get(args, 1) ?? "") {
            Ok(k) => {
                if k < 1 or k > episode_count {
                    noted(model, "Episodes run 1-${episode_count.to_str()}; ${k.to_str()} is off the map. Nothing changed.")
                } else if k - 1 == model.episode and model.moves == 0 and List.is_empty(model.undo) and !(model.lost) and !(model.won) {
                    noted(model, "Already on episode ${k.to_str()}, fresh. Slide a vehicle to begin.")
                } else {
                    fresh = board(model, k - 1)
                    { ..fresh, hints: 0, notice: "Episode ${k.to_str()} laid out; loop, banked score and best scores kept.", history: List.append(model.history, "episode ${k.to_str()}") }
                }
            }
            Err(_) => noted(model, "episode needs a number 1-${episode_count.to_str()}, like episode 5. Nothing changed.")
        }
    } else if List.len(args) == 2 and head == "select" {
        match vehicle_id(List.get(args, 1) ?? "") {
            Ok(id) => {
                if model.won {
                    noted(model, "X is already out - next banks the score, restart replays the lot.")
                } else if model.lost {
                    noted(model, "Out of fuel - restart or next retries the lot.")
                } else if id == model.selected {
                    noted(model, "${byte_str(id)} is already selected - click an empty cell in line, or slide it by name.")
                } else {
                    match car_of(model, id) {
                        Ok(_) => { ..model, selected: id, notice: "", history: List.append(model.history, "select ${byte_str(id)}") }
                        Err(_) => noted(model, "No vehicle ${byte_str(id)} on this lot. Letters on the grid are the vehicles.")
                    }
                }
            }
            Err(_) => noted(model, "select needs one vehicle letter, like select B.")
        }
    } else if List.len(args) == 1 {
        match parse_slide(command) {
            Ok(s) => slide(model, s, enforce)
            Err(_) => noted(model, "Unknown command '${command}'. Try Bl2, b left 2, hint, undo, restart, next, or help.")
        }
    } else {
        noted(model, "Unknown command '${command}'. Try Bl2, b left 2, hint, undo, restart, next, or help.")
    }
}

## Slide one vehicle along its axis through empty cells, as one move and
## one fuel. Refusals name the reason and spend nothing. Spending the last
## fuel without clearing loses the attempt.
slide : Model, Slide, Bool -> Model
slide = |model, s, enforce| {
    if model.won {
        noted(model, "X is already out - next banks the score, restart replays the lot.")
    } else if model.lost and enforce {
        noted(model, "Out of fuel - restart or next retries the lot. No slide spent.")
    } else if s.n == 0 {
        noted(model, "Slide at least one cell, like ${byte_str(s.id)}${s.dir}1. Nothing spent.")
    } else {
        match car_of(model, s.id) {
            Ok(car) => match path_of(car, s.dir, s.n) {
                Ok(path) => {
                    if List.all(path.cells, |cell| is_empty(model, cell)) {
                        cars = List.map(model.cars, |c| if c.id == s.id { { ..c, pos: path.pos } } else { c })
                        moves = model.moves + 1
                        fuel = if model.fuel > 0 { model.fuel - 1 } else { 0 }
                        next = {
                            ..model,
                            cars,
                            moves,
                            fuel,
                            notice: "",
                            undo: List.append(model.undo, { cars: model.cars, moves: model.moves }),
                            history: List.append(model.history, slide_text(s)),
                        }
                        if cleared(cars) {
                            old = List.get(model.best, model.episode) ?? 0
                            record = if old == 0 or moves < old { moves } else { old }
                            { ..next, won: Bool.True, best: set_u64(model.best, model.episode, record) }
                        } else if enforce and fuel == 0 {
                            { ..next, lost: Bool.True, notice: "Out of fuel with X still in the lot." }
                        } else {
                            next
                        }
                    } else {
                        noted(model, "${byte_str(s.id)} is blocked that way - every cell it passes through must be empty. Nothing spent.")
                    }
                }
                Err(_) => {
                    axis = if car.horiz { "left/right" } else { "up/down" }
                    noted(model, "${byte_str(s.id)} only slides ${axis} and must stay on the lot. Nothing spent.")
                }
            }
            Err(_) => noted(model, "No vehicle ${byte_str(s.id)} on this lot. Letters on the grid are the vehicles; nothing spent.")
        }
    }
}

## A click on a vehicle selects it; a click on an empty cell in line with
## the selected vehicle slides it there.
update_pointer : Model, Str -> Model
update_pointer = |model, raw| match RocJson.decode(raw) {
    Ok(event) => {
        tap = Pointer.read(event)
        valid = tap.release and tap.is_click and tap.button == "primary"
        x = tap.x
        y = tap.y
        if !valid {
            model
        } else if x >= size or y >= size {
            noted(model, "That click is off the lot - the grid is 6x6.")
        } else {
            target = y * size + x
            match occupant(model, target) {
                Ok(car) => apply(model, "select ${byte_str(car.id)}")
                Err(_) => match car_of(model, model.selected) {
                    Ok(car) => match toward(car, x, y) {
                        Ok(s) => apply(model, slide_text(s))
                        Err(_) => noted(model, "Click an empty cell in line with the selected vehicle to slide it there.")
                    }
                    Err(_) => noted(model, "Select a vehicle first - click it, or type select <car>.")
                }
            }
        }
    }
    Err(_) => noted(model, "That pointer event could not be read. Nothing changed.")
}

## The slide that brings a vehicle's nearer end onto column `x`, row `y`.
toward : Car, U64, U64 -> Try(Slide, [Off])
toward = |car, x, y| {
    row = car.pos / size
    col = car.pos % size
    if car.horiz and y == row and x >= col + car.len {
        Ok({ id: car.id, dir: "r", n: x + 1 - col - car.len })
    } else if car.horiz and y == row and x < col {
        Ok({ id: car.id, dir: "l", n: col - x })
    } else if !(car.horiz) and x == col and y >= row + car.len {
        Ok({ id: car.id, dir: "d", n: y + 1 - row - car.len })
    } else if !(car.horiz) and x == col and y < row {
        Ok({ id: car.id, dir: "u", n: row - y })
    } else {
        Err(Off)
    }
}

## ---- views -------------------------------------------------------------------

grid_rows : Model -> List(Str)
grid_rows = |model| List.map(RocList.range(0, size), |y| Str.join_with(List.map(RocList.range(0, size), |x| cell_char(model, y * size + x)), ""))

cell_char : Model, U64 -> Str
cell_char = |model, cell| match occupant(model, cell) {
    Ok(car) => byte_str(car.id)
    Err(_) => "."
}

## Arcade score: clearing pays by par and loop; over-par moves and hint
## debt come off the top. A loss scores nothing for the attempt.
score : Model -> U64
score = |model| {
    level = level_of(model.episode)
    if model.won {
        base = 500 + level.par * 50 + model.loop * 250
        over = if model.moves > level.par { (model.moves - level.par) * 25 } else { 0 }
        penalty = over + model.hints * 50
        if base > penalty + 100 { base - penalty } else { 100 }
    } else {
        0
    }
}

## S at par with no hints, then A/B/C by slack used; F for a loss.
grade_letter : Model -> Str
grade_letter = |model| {
    par = (level_of(model.episode)).par
    if model.lost {
        "F"
    } else if !(model.won) {
        "-"
    } else if model.moves <= par and model.hints == 0 {
        "S"
    } else if model.moves <= par + 2 {
        "A"
    } else if model.moves <= par + 6 {
        "B"
    } else {
        "C"
    }
}

## Hint names what blocks X's exit row, or says the way is clear.
hint_text : Model -> Str
hint_text = |model| {
    blockers = List.keep_if(model.cars, |car| car.id != 88 and List.any(RocList.range(0, size), |x| covers(car, exit_row * size + x)))
    match List.first(blockers) {
        Ok(car) => "Hint: ${byte_str(car.id)} blocks X's exit row - move it first."
        Err(_) => "Hint: X's exit row is clear - slide X right."
    }
}

best_text : U64 -> Str
best_text = |v| if v == 0 { "-" } else { v.to_str() }

view : Model -> Str
view = |model| {
    level = level_of(model.episode)
    title = "TRAFFIC JAM episode ${(model.episode + 1).to_str()}/${episode_count.to_str()} ${level.name} (${grade(level.par)}, par ${level.par.to_str()}) loop ${model.loop.to_str()} seed=${model.seed.to_str()}"
    goal = "GOAL: slide red car X out the right gate in par ${level.par.to_str()} before fuel (${fuel_max(model.episode, model.loop).to_str()} slides) runs out. Hints -50 score; undo refunds no fuel."
    lot = List.map_with_index(grid_rows(model), |row, y| if y == exit_row { "|${row} => EXIT" } else { "|${row}|" })
    edge = "+------+"
    chosen = if model.selected == 0 { "" } else { " - selected ${byte_str(model.selected)}" }
    counts = "Score ${score(model).to_str()} banked ${model.banked.to_str()} - Moves ${model.moves.to_str()} - par ${level.par.to_str()} - Fuel ${model.fuel.to_str()} - Hints ${model.hints.to_str()}${chosen}"
    bests = "Best moves: ${Str.join_with(List.map_with_index(model.best, |v, i| "${(i + 1).to_str()}:${best_text(v)}"), " ")}"
    status =
        if model.won {
            rating = if model.moves == level.par { " That is par." } else { " Par is ${level.par.to_str()}." }
            if model.episode + 1 < episode_count {
                "YOU WIN - X IS OUT in ${model.moves.to_str()} moves.${rating} Grade ${grade_letter(model)}, score ${score(model).to_str()}. Next banks it and opens episode ${(model.episode + 2).to_str()}; restart replays this lot."
            } else {
                "YOU WIN - X IS OUT in ${model.moves.to_str()} moves.${rating} Grade ${grade_letter(model)}, score ${score(model).to_str()}. That was the last lot - next banks it and starts loop ${(model.loop + 1).to_str()} with tighter fuel."
            }
        } else if model.lost {
            "YOU LOSE - out of fuel in ${model.moves.to_str()} moves with X still in the lot. Grade F. Restart or next retries episode ${(model.episode + 1).to_str()} (loop, banked score and best kept)."
        } else if model.fuel <= 3 {
            "DANGER: ${model.fuel.to_str()} fuel left - X must be out within ${model.fuel.to_str()} slides or the attempt is lost. Undo refunds no fuel."
        } else {
            "Slide the red car X out through the gate on the right."
        }
    help = "<car><u|d|l|r>[cells] like Bl2, Bleft or b left 2, select <car>, hint, undo, restart, next, episode <1-${episode_count.to_str()}>, new <seed>, help"
    buttons =
        if model.won or model.lost {
            "Buttons: [Next] [Restart] [Help]"
        } else {
            "Buttons: [Hint] [Undo] [Restart] [Next] [Help]"
        }
    last = List.last(model.history) ?? ""
    hint_line = if last == "hint" and !(model.won) and !(model.lost) { [hint_text(model)] } else { [] }
    notice_line = if model.notice == "" { [] } else { [model.notice] }
    Str.join_with(List.concat(List.concat(List.concat([title, goal, edge], lot), [edge, counts, bests, status]), List.concat(notice_line, List.concat(hint_line, [help, buttons]))), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

wants : Model -> Str
wants = |_model| "{}"

car_json : Car -> RocJson
car_json = |car| RocJson.Object([
    { key: "id", value: RocJson.String(byte_str(car.id)) },
    { key: "horizontal", value: RocJson.Bool(car.horiz) },
    { key: "length", value: RocJson.Number(car.len.to_str()) },
    { key: "row", value: RocJson.Number((car.pos / size).to_str()) },
    { key: "col", value: RocJson.Number((car.pos % size).to_str()) },
])

## The public projection. Traffic Jam has no hidden information: the whole
## lot is shown.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |model| {
    level = level_of(model.episode)
    chosen = if model.selected == 0 { "" } else { byte_str(model.selected) }
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("traffic-jam") },
            { key: "seed", value: RocJson.Number(model.seed.to_str()) },
            { key: "episode", value: RocJson.Number((model.episode + 1).to_str()) },
            { key: "episodes", value: RocJson.Number(episode_count.to_str()) },
            { key: "name", value: RocJson.String(level.name) },
            { key: "grade", value: RocJson.String(grade(level.par)) },
            { key: "par", value: RocJson.Number(level.par.to_str()) },
            { key: "exit_row", value: RocJson.Number(exit_row.to_str()) },
            { key: "rows", value: RocJson.from_strings(grid_rows(model)) },
            { key: "cars", value: RocJson.Array(List.map(model.cars, car_json)) },
            { key: "selected", value: RocJson.String(chosen) },
            { key: "moves", value: RocJson.Number(model.moves.to_str()) },
            { key: "score", value: RocJson.Number(score(model).to_str()) },
            { key: "best", value: RocJson.Array(List.map(model.best, |v| RocJson.Number(v.to_str()))) },
            { key: "won", value: RocJson.Bool(model.won) },
            { key: "lost", value: RocJson.Bool(model.lost) },
            { key: "fuel", value: RocJson.Number(model.fuel.to_str()) },
            { key: "hints", value: RocJson.Number(model.hints.to_str()) },
            { key: "loop", value: RocJson.Number(model.loop.to_str()) },
            { key: "banked", value: RocJson.Number(model.banked.to_str()) },
            { key: "grade_letter", value: RocJson.String(grade_letter(model)) },
            { key: "notice", value: RocJson.String(model.notice) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("traffic-jam") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                    { key: "outcome", value: RocJson.String(if model.won { "won" } else if model.lost { "lost" } else { "in_progress" }) },
                    { key: "summary", value: RocJson.String("episode ${(model.episode + 1).to_str()} in ${model.moves.to_str()} moves, par ${level.par.to_str()}") },
                ]),
            },
        ]),
        "{}",
    )
}

## ---- snapshot and restore ------------------------------------------------------

## Canonical complete state: the seed fixes the start, and the history
## replays every slide, selection, undo, restart and episode change. The
## rest is kept as a check on the replay. The arcade fields are additive:
## a legacy version-1 snapshot without them still restores (replayed
## without fuel enforcement, then handed at least one fuel), while a new
## snapshot must match the enforced replay exactly, so fuel, hints, loop
## and banked score cannot be forged. The notice is cosmetic text only.
snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |model| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "episode", value: RocJson.Number((model.episode + 1).to_str()) },
        { key: "rows", value: RocJson.from_strings(grid_rows(model)) },
        { key: "moves", value: RocJson.Number(model.moves.to_str()) },
        { key: "won", value: RocJson.Bool(model.won) },
        { key: "lost", value: RocJson.Bool(model.lost) },
        { key: "fuel", value: RocJson.Number(model.fuel.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "loop", value: RocJson.Number(model.loop.to_str()) },
        { key: "banked", value: RocJson.Number(model.banked.to_str()) },
        { key: "notice", value: RocJson.String(model.notice) },
    ]),
    "{}",
)

replay : U64, List(Str), Bool -> { model : Model, ok : Bool }
replay = |seed, history, enforce| List.fold(history, { model: init(seed), ok: Bool.True }, |acc, command| {
    next = apply_mode(acc.model, command, enforce)
    { model: next, ok: acc.ok and List.len(next.history) == List.len(acc.model.history) + 1 and List.last(next.history) == Ok(command) }
})

## Replay from the seed; any command that does not apply, or a field that
## disagrees with the replay, restores a fresh seed-zero game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        if RocJson.get_number_u64_or(doc, "version", 0) != 1 or !(RocJson.has_number_u64(doc, "seed")) {
            init(0)
        } else {
            seed = RocJson.get_number_u64_or(doc, "seed", 0)
            history = RocJson.get_strings_or(doc, "history", [])
            legacy = !(RocJson.has_number_u64(doc, "fuel"))
            replayed = replay(seed, history, !(legacy))
            m = replayed.model
            base_ok = replayed.ok and RocJson.get_number_u64_or(doc, "episode", 0) == m.episode + 1 and RocJson.get_strings_or(doc, "rows", []) == grid_rows(m) and RocJson.get_number_u64_or(doc, "moves", 0) == m.moves and RocJson.get_bool_or(doc, "won", Bool.False) == m.won
            notice = RocJson.get_string_or(doc, "notice", "")
            arcade_ok = legacy or (RocJson.get_bool_or(doc, "lost", Bool.False) == m.lost and RocJson.get_number_u64_or(doc, "fuel", 0) == m.fuel and RocJson.get_number_u64_or(doc, "hints", 0) == m.hints and RocJson.get_number_u64_or(doc, "loop", 0) == m.loop and RocJson.get_number_u64_or(doc, "banked", 0) == m.banked and List.len(Str.to_utf8(notice)) <= 1024)
            if base_ok and arcade_ok {
                if legacy and !(m.won) and m.fuel == 0 {
                    { ..m, fuel: 1, notice }
                } else {
                    { ..m, notice }
                }
            } else {
                init(0)
            }
        }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

byte_str : U8 -> Str
byte_str = |b| match Str.from_utf8([b]) {
    Ok(t) => t
    Err(_) => ""
}

set_u64 : List(U64), U64, U64 -> List(U64)
set_u64 = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}

## ---- deterministic test oracle -------------------------------------------------

## A par-length solution for each episode, found by breadth-first search.
solutions : List(Str)
solutions = [
    "Bl1 Cu2 Xr4",
    "Cd1 Dl1 El1 Fu2 Gd1 Xr2",
    "Br1 Ed2 Dr2 Fu2 Xr2 Iu1 Jl1 Gd1 Xr2",
    "Jl1 Ll1 Ed2 Xr1 Ad2 Bl1 Cl1 Dl1 Fl2 Gu2 Hu2 Xr3",
    "Bd1 Ar4 Bu1 Cu1 Xr1 Fu3 Xl2 Gu3 Hu2 Il3 Hd1 Jl2 Dd2 Ed2 Xr4",
    "Bd1 Ar3 Cu1 Du1 Xl2 Gu3 Fr1 Iu1 Jl1 Kl2 Ll2 Bd2 Xr3 Gd1 Al1 Eu1 Xr1",
    "Fl3 Bd2 Ar2 Dd1 Cr3 Du2 Fr2 Xr2 Hu4 Iu4 Fl2 Jl2 Xl2 Dd3 Cl1 Xr2 Id1 Al2 Bu2 Eu1 Xr2",
    "Br1 Cu2 El2 Xl1 Gu2 Hl1 Dd2 Ad2 Br2 Gu2 Er2 Xr2 Fu4 El2 Hl2 Xl2 Gd4 Er2 Xr2 Fd2 Bl2 Au2 Xr2",
]

start_of : U64 -> Model
start_of = |ep| init(ep)

play : Model, List(Str) -> Model
play = |model, commands| List.fold(commands, model, |m, command| update(m, 0, command))

moves_of : U64 -> List(Str)
moves_of = |ep| Str.split_on(List.get(solutions, ep) ?? "", " ")

click : U64, U64 -> Str
click = |x, y| "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":${x.to_str()},\"y\":${y.to_str()}}"

## Every episode lays out a lot whose vehicles are two or three cells long,
## never overlap, include exactly one horizontal X on the exit row, and are
## cleared by their solution in exactly par moves.
expect List.all(RocList.range(0, episode_count), |ep| {
    g = start_of(ep)
    level = level_of(ep)
    filled = List.count_if(lot_bytes(level), |b| b != 46)
    lengths_ok = List.all(g.cars, |c| c.len == 2 or c.len == 3)
    no_overlap = List.fold(g.cars, 0, |acc, c| acc + c.len) == filled
    x_ok = List.count_if(g.cars, |c| c.id == 88 and c.horiz and c.pos / size == exit_row) == 1
    done = play(g, moves_of(ep))
    lengths_ok and no_overlap and x_ok and grid_rows(g) == level.rows and done.won and done.moves == level.par and List.len(moves_of(ep)) == level.par
})

## No episode starts cleared, the bank is graded by par, and dropping the
## last move of a solution leaves X in the lot.
expect List.all(RocList.range(0, episode_count), |ep| {
    g = start_of(ep)
    !(g.won) and !(play(g, List.drop_last(moves_of(ep), 1)).won)
})
expect List.map(episodes, |l| l.par) == [3, 6, 9, 12, 15, 17, 21, 23]
expect List.map(episodes, |l| grade(l.par)) == ["beginner", "beginner", "intermediate", "intermediate", "advanced", "advanced", "expert", "expert"]

## Deal determinism: the seed picks the episode.
expect init(3) == init(3) and init(3).episode == 3 and init(10).episode == 2 and init(8).episode == 0
expect init(0).history == [] and init(0).best == List.repeat(0, 8) and init(0).selected == 0

## Slides move one vehicle along its axis as one move, however far.
expect {
    g = start_of(0)
    a = update(g, 0, "bl")
    a.moves == 1 and a.history == ["Bl1"] and grid_rows(a) == [".AABB.", "......", "XX...C", "DDEE.C", "FFFGGH", ".II..H"]
}
expect {
    g = start_of(0)
    update(g, 0, "b l 1") == update(g, 0, "Bl1") and update(g, 0, "B LEFT") == update(g, 0, "bl1") and update(g, 0, "a left") == update(g, 0, "Al1") and update(g, 0, "Al1").history == ["Al1"]
}
expect {
    g = play(start_of(0), ["Bl1", "Cu2"])
    far = update(g, 0, "Xr3")
    update(start_of(0), 0, "Cu2").moves == 0 and update(start_of(0), 0, "Cu2").notice != "" and far.moves == 3 and grid_rows(far) == [".AABBC", ".....C", "...XX.", "DDEE..", "FFFGGH", ".II..H"]
}

## Illegal commands explain themselves and spend nothing: across the
## axis, into another vehicle, off the lot, unknown vehicles and words.
## Cars, moves, fuel and history are untouched; only the notice changes.
expect {
    g = start_of(0)
    List.all(["Bu1", "Bd1", "Br1", "Xr4", "Xl1", "Cd1", "Cu3", "Zl1", "Bl0", "Bl999", "bx", "b", "undo", "restart", "episode 1", "episode 0", "episode 9", "episode x", "select Z", "new", "new x", "jump", "b l 2 3", "next", "[Next]"], |bad| {
        r = update(g, 0, bad)
        r.cars == g.cars and r.moves == g.moves and r.fuel == g.fuel and r.history == g.history and r.notice != ""
    })
}

## Undo, restart and episode select.
expect {
    g = start_of(1)
    a = play(g, ["Cd1", "Dl1"])
    b = update(a, 0, "undo")
    b.cars == update(g, 0, "Cd1").cars and b.moves == 1 and b.history == ["Cd1", "Dl1", "undo"]
}
expect {
    g = play(start_of(1), ["Cd1", "select D", "Dl1"])
    r = update(g, 0, "restart")
    r.cars == start_of(1).cars and r.moves == 0 and r.undo == [] and r.selected == 0 and List.last(r.history) == Ok("restart")
}
expect {
    g = update(start_of(0), 0, "episode 5")
    g.episode == 4 and g.history == ["episode 5"] and grid_rows(g) == grid_rows(start_of(4))
}

## Best scores: clearing records the move count, keeps the fewest, and
## survives episode changes; moves after the clear are refused.
expect {
    slow = play(start_of(0), ["Bl1", "Br1", "Bl1", "Cu2", "Xr4"])
    fast = play(slow, ["restart", "Bl1", "Cu2", "Xr4"])
    again = play(fast, ["restart", "Al1", "Bl1", "Cu2", "Xr4"])
    away = update(again, 0, "episode 2")
    again.won and again.moves == 4 and slow.won and slow.moves == 5 and slow.best == [5, 0, 0, 0, 0, 0, 0, 0] and fast.best == [3, 0, 0, 0, 0, 0, 0, 0] and again.best == [3, 0, 0, 0, 0, 0, 0, 0] and away.best == again.best and !(away.won) and List.all(["undo", "Xl1", "select A", "hint"], |bad| { r = update(slow, 0, bad) r.moves == slow.moves and r.history == slow.history and r.hints == slow.hints and r.notice != "" })
}

## Pointer clicks select a vehicle, then slide it to an empty cell in line.
expect {
    g = start_of(0)
    picked = update(g, 0, click(4, 0))
    slid = update(picked, 0, click(3, 0))
    picked.selected == 66 and picked.history == ["select B"] and slid == play(g, ["select B", "Bl1"]) and List.all([click(0, 1), click(4, 1)], |bad| { r = update(picked, 0, bad) r.moves == picked.moves and r.history == picked.history and r.notice != "" })
}
expect {
    g = play(start_of(0), ["Bl1", "Cu2", "select X"])
    out = update(g, 0, click(5, 2))
    out.won and out.moves == 3 and List.last(out.history) == Ok("Xr4")
}
expect {
    g = start_of(0)
    List.all([click(0, 0), click(9, 1)], |bad| { r = update(g, 0, bad) r.moves == 0 and r.history == [] and r.notice != "" }) and update(g, 0, click(5, 2)).selected == 67 and update(update(g, 0, click(5, 2)), 0, click(5, 2)).notice != "" and update(update(g, 0, click(5, 2)), 0, click(0, 1)).moves == 0
}

## Snapshot and restore round-trip at every step, and a restored game
## finishes the same way.
expect {
    g = start_of(6)
    commands = List.concat(["Fl3", "undo", "select B", "Fl3", "restart", "episode 8", "Br1", "episode 7"], moves_of(6))
    steps = List.fold(commands, [g], |acc, command| List.append(acc, update(List.last(acc) ?? g, 0, command)))
    List.all(steps, |s| restore(snapshot(s)) == s) and (List.last(steps) ?? g).won
}
expect {
    g = start_of(7)
    sol = moves_of(7)
    half = play(g, List.take_first(sol, 11))
    rest = List.drop_first(sol, 11)
    play(restore(snapshot(half)), rest) == play(half, rest) and play(half, rest).won
}
expect restore("not json") == init(0)
expect {
    g = update(start_of(4), 0, "Bd1")
    tampered = Str.join_with(Str.split_on(snapshot(g), "\"moves\":1"), "\"moves\":2")
    restore(tampered) == init(0)
}
expect restore("{\"version\":1,\"seed\":0,\"history\":[\"Bu1\"],\"episode\":1,\"rows\":[],\"moves\":1,\"won\":false}") == init(0)
expect restore("{\"version\":1,\"seed\":0,\"history\":[\"bl\"],\"episode\":1,\"rows\":[\".AABB.\",\"......\",\"XX...C\",\"DDEE.C\",\"FFFGGH\",\".II..H\"],\"moves\":1,\"won\":false}") == init(0)
expect update(update(start_of(4), 0, "Bd1"), 0, "new 6") == init(6)

## The view and records show the lot, the gate and the scores.
expect Str.contains(view(start_of(0)), "TRAFFIC JAM episode 1/8 Side Street (beginner, par 3) loop 0 seed=0") and Str.contains(view(start_of(0)), "GOAL: slide red car X out") and Str.contains(view(start_of(0)), "Buttons: [Hint] [Undo] [Restart] [Next] [Help]")
expect Str.contains(view(start_of(0)), "|XX...C => EXIT")
expect Str.contains(view(play(start_of(0), moves_of(0))), "X IS OUT in 3 moves. That is par.")
expect Str.contains(records(play(start_of(0), moves_of(0))), "\"outcome\":\"won\"")
expect Str.contains(records(start_of(0)), "\"rows\":[\".AA.BB\",\"......\",\"XX...C\",\"DDEE.C\",\"FFFGGH\",\".II..H\"]")
expect Str.contains(records(start_of(0)), "{\"id\":\"X\",\"horizontal\":true,\"length\":2,\"row\":2,\"col\":0}")

expect {
    g = update(start_of(0), 0, "hint")
    Str.contains(view(g), "blocks X's exit row") and Str.contains(view(g), "Buttons: [Hint] [Undo] [Restart] [Next] [Help]") and g.hints == 1 and restore(snapshot(g)) == g
}
expect {
    won = play(start_of(0), moves_of(0))
    score(won) == 650 and update(won, 0, "next").episode == 1 and restore(snapshot(update(won, 0, "next"))) == update(won, 0, "next")
}

## Buttons, capitals, brackets and word forms are one command set.
expect {
    g = start_of(0)
    update(g, 0, "[Hint]") == update(g, 0, "HINT") and update(g, 0, "hint").hints == 1 and update(g, 0, "Bleft") == update(g, 0, "Bl1") and update(g, 0, "b LEFT 1") == update(g, 0, "Bl1") and Str.contains(update(g, 0, "[Help]").notice, "Commands:") and update(update(g, 0, "Bl1"), 0, "[Undo]").moves == 0 and List.last(update(update(g, 0, "Bl1"), 0, "Reset").history) == Ok("restart")
}

## Lose to completion: ten wasted slides burn episode 1 fuel (par 3 + 7),
## DANGER shows at three fuel, and a loss is terminal until retry.
expect {
    g = start_of(0)
    waste = ["Bl1", "Br1", "Bl1", "Br1", "Bl1", "Br1", "Bl1", "Br1", "Bl1", "Br1"]
    danger = play(g, List.take_first(waste, 7))
    lost = play(g, waste)
    retry = update(lost, 0, "next")
    g.fuel == 10 and danger.fuel == 3 and Str.contains(view(danger), "DANGER: 3 fuel left") and lost.lost and lost.moves == 10 and lost.fuel == 0 and grade_letter(lost) == "F" and score(lost) == 0 and Str.contains(view(lost), "YOU LOSE") and Str.contains(view(lost), "Buttons: [Next] [Restart] [Help]") and update(lost, 0, "Bl1").history == lost.history and update(lost, 0, "undo").notice != "" and !(retry.lost) and retry.moves == 0 and retry.fuel == 10 and retry.episode == 0 and restore(snapshot(lost)) == lost
}

## Undo refunds no fuel; hints charge score every time and the debt
## survives restart, so hint-then-reset cannot farm a clean clear.
expect {
    g = start_of(0)
    undone = play(g, ["Bl1", "undo"])
    hinted = play(g, ["hint", "hint", "Bl1", "Cu2", "Xr4"])
    reset = play(g, ["hint", "Bl1", "restart"])
    undone.moves == 0 and undone.fuel == 9 and hinted.won and hinted.hints == 2 and score(hinted) == 550 and grade_letter(hinted) == "A" and reset.hints == 1 and reset.fuel == 10 and update(hinted, 0, "hint").hints == 2
}

## Win the last lot, bank it, and loop: tighter fuel, richer clears, and
## restart preserves episode, loop, banked score and best.
expect {
    won = play(start_of(7), moves_of(7))
    looped = update(won, 0, "[Next]")
    reset = play(looped, ["Bl1", "restart"])
    won.won and score(won) == 1650 and grade_letter(won) == "S" and looped.episode == 0 and looped.loop == 1 and looped.banked == 1650 and looped.fuel == 8 and reset.episode == 0 and reset.loop == 1 and reset.banked == 1650 and reset.fuel == 8 and reset.best == looped.best and restore(snapshot(looped)) == looped and Str.contains(records(won), "\"grade_letter\":\"S\"")
}

## Legacy version-1 snapshots (no arcade fields) still restore, including
## a mid-play next and a wander longer than today's fuel budget; forged
## arcade fields in a new snapshot do not.
expect restore("{\"version\":1,\"seed\":0,\"history\":[\"Bl1\"],\"episode\":1,\"rows\":[\".AABB.\",\"......\",\"XX...C\",\"DDEE.C\",\"FFFGGH\",\".II..H\"],\"moves\":1,\"won\":false}") == update(start_of(0), 0, "Bl1")
expect {
    m = restore("{\"version\":1,\"seed\":0,\"history\":[\"next\"],\"episode\":2,\"rows\":[\".AA..B\",\"CDDEEB\",\"C.XXFG\",\"C.HHFG\",\".IJKK.\",\".IJ.LL\"],\"moves\":0,\"won\":false}")
    m.episode == 1 and m.history == ["next"]
}
expect {
    m = restore("{\"version\":1,\"seed\":0,\"history\":[\"Bl1\",\"Br1\",\"Bl1\",\"Br1\",\"Bl1\",\"Br1\",\"Bl1\",\"Br1\",\"Bl1\",\"Br1\",\"Bl1\",\"Br1\"],\"episode\":1,\"rows\":[\".AA.BB\",\"......\",\"XX...C\",\"DDEE.C\",\"FFFGGH\",\".II..H\"],\"moves\":12,\"won\":false}")
    m.moves == 12 and !(m.lost) and m.fuel == 1
}
expect {
    g = update(start_of(0), 0, "Bl1")
    forged = Str.join_with(Str.split_on(snapshot(g), "\"fuel\":9"), "\"fuel\":99")
    restore(forged) == init(0) and restore(snapshot(update(g, 0, "jump"))) == update(g, 0, "jump")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
