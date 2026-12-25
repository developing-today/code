import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Sha256
import kit.Panel

## battleship: two-player Battleship with per-viewer views and committed
## placements.
##
## Hidden-information game suite, first app (#21455). Pure and
## deterministic: the app never reads a clock or a random source, and the
## same commands give the same game on every platform.
##
## - Each seat places five ships on a 10 by 10 grid, by hand or with a
##   seeded `auto` placement.
## - `ready <salt>` commits the seat's placement as the SHA-256 of
##   `salt|layout`. Play starts once both seats have committed, and a
##   committed placement can no longer change.
## - Every view is a projection for one viewer. A seat sees its own fleet
##   and the shots fired at it, plus only the results of its own shots on
##   the other grid. A spectator sees shot results only. Hidden ships never
##   reach another viewer's view, records or stdio lines before the reveal.
## - When a fleet is sunk the game ends and `reveal` recomputes both
##   commitments from the stored salts and layouts. A placement that no
##   longer matches its commitment is reported as a mismatch.
## - Every commit, shot and reveal goes into a journal that all viewers see.
## - `cpu [seed]` (alias `solo`) gives seat p2 to a deterministic CPU for
##   one-player games: it auto-places, commits, and fires back after every
##   human shot that does not end the game, hunting on a checkerboard and
##   targeting neighbours of its unsunk hits, never repeating a shot. The
##   human stays p1 and cannot take the p2 view in cpu mode, so the CPU
##   fleet stays hidden exactly as a human opponent's would. `cpu off`
##   during setup returns p2 to a human; `reset` in cpu mode starts a fresh
##   cpu game with the next seed. Without `cpu`, the two-player flow is
##   unchanged.
##
## The SHA-256 here is a plain implementation over 32-bit words held in
## U64, checked against the FIPS 180-2 test vectors below.

Ship : { code : Str, cells : List(U64) }

Seat : {
    name : Str,
    ships : List(Ship),
    shots : List(U64),
    salt : Str,
    commit : Str,
}

Model : {
    seats : List(Seat),
    viewer : Str,
    phase : Str,
    turn : U64,
    winner : Str,
    revealed : Bool,
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    cpu : Bool,
    cpu_seed : U64,
}

Spec : { code : Str, name : Str, size : U64 }

App := {}.{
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

fleet : List(Spec)
fleet = [
    { code: "C", name: "carrier", size: 5 },
    { code: "B", name: "battleship", size: 4 },
    { code: "R", name: "cruiser", size: 3 },
    { code: "S", name: "submarine", size: 3 },
    { code: "D", name: "destroyer", size: 2 },
]

side : U64
side = 10

cell_count : U64
cell_count = 100

seat_names : List(Str)
seat_names = ["p1", "p2"]

blank_seat : Str -> Seat
blank_seat = |name| { name: name, ships: [], shots: [], salt: "", commit: "" }

init : U64 -> Model
init = |_seed| {
    seats: List.map(seat_names, blank_seat),
    viewer: "p1",
    phase: "setup",
    turn: 0,
    winner: "",
    revealed: Bool.False,
    journal: [],
    steps: 0,
    last_msg: "READY battleship viewer=p1 phase=setup",
    cpu: Bool.False,
    cpu_seed: 0,
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    next = match cmd.command {
        "" => model
        "as" => handle_as(model, cmd.args)
        "place" => handle_place(model, cmd.args)
        "auto" => handle_auto(model, cmd.args)
        "ready" => handle_ready(model, cmd.args)
        "fire" => handle_fire(model, cmd.args)
        "cpu" => handle_cpu(model, cmd.args)
        "solo" => handle_cpu(model, cmd.args)
        "reveal" => handle_reveal(model)
        "reset" => {
            fresh = init(0)
            if model.cpu {
                restarted = handle_cpu({ ..fresh, viewer: "p1" }, [U64.to_str(model.cpu_seed + 1)])
                { ..restarted, last_msg: "RESET battleship ${restarted.last_msg}" }
            } else {
                { ..fresh, viewer: model.viewer, last_msg: "RESET battleship" }
            }
        }
        "help" => { ..model, last_msg: help_text }
        "quit" => { ..model, last_msg: "BYE battleship" }
        _ => { ..model, last_msg: "ERROR: unknown_command ${cmd.command}" }
    }
    if cmd.command == "" {
        next
    } else {
        { ..next, steps: next.steps + 1 }
    }
}

help_text : Str
help_text = "COMMANDS: cpu [seed]|solo [seed]|cpu off | as p1|p2|spectator | place <ship> <A1..J10> h|v | auto <seed> | ready <salt> | fire <A1..J10> | reveal | reset | quit. Ships: carrier 5, battleship 4, cruiser 3, submarine 3, destroyer 2"

handle_as : Model, List(Str) -> Model
handle_as = |model, args| {
    who = arg(args, 0)
    if who == "p2" and model.cpu {
        { ..model, last_msg: "ERROR: cpu_seat p2 is the CPU" }
    } else if who == "p1" or who == "p2" or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer" }
    }
}

## The seat the current viewer may act for during setup.
setup_seat : Model -> Try(Seat, Str)
setup_seat = |model| {
    if model.phase != "setup" {
        Err("not_setup")
    } else if model.cpu and model.viewer == "p2" {
        Err("cpu_seat")
    } else {
        match find_seat(model, model.viewer) {
            Err(_) => Err("spectator_cannot_act")
            Ok(seat) => if seat.commit != "" { Err("already_ready") } else { Ok(seat) }
        }
    }
}

handle_place : Model, List(Str) -> Model
handle_place = |model, args| match setup_seat(model) {
    Err(reason) => { ..model, last_msg: "ERROR: ${reason}" }
    Ok(seat) =>
        match find_spec(arg(args, 0)) {
            Err(_) => { ..model, last_msg: "ERROR: unknown_ship" }
            Ok(spec) =>
                match parse_coord(arg(args, 1)) {
                    Err(_) => { ..model, last_msg: "ERROR: invalid_coord" }
                    Ok(start) => {
                        dir = arg(args, 2)
                        if dir != "h" and dir != "v" {
                            { ..model, last_msg: "ERROR: invalid_direction" }
                        } else {
                            match ship_cells(start, spec.size, dir == "h") {
                                Err(_) => { ..model, last_msg: "ERROR: off_board" }
                                Ok(cells) =>
                                    if overlaps(seat, spec.code, cells) {
                                        { ..model, last_msg: "ERROR: overlap" }
                                    } else {
                                        placed = put_ship(seat, { code: spec.code, cells: cells })
                                        {
                                            ..put_seat(model, placed),
                                            last_msg: "PLACED ${seat.name} ${spec.name} at ${fmt_coord(start)} ${dir} ships=${U64.to_str(List.len(placed.ships))}/5",
                                        }
                                    }
                            }
                        }
                    }
                }
        }
}

handle_auto : Model, List(Str) -> Model
handle_auto = |model, args| match setup_seat(model) {
    Err(reason) => { ..model, last_msg: "ERROR: ${reason}" }
    Ok(seat) => {
        seed = RocText.digits_u64_or(arg(args, 0), 19, 1) % 1000000007
        placed = auto_fleet(seat, seed)
        { ..put_seat(model, placed), last_msg: "AUTO ${seat.name} ships=${U64.to_str(List.len(placed.ships))}/5" }
    }
}

## Seeded auto placement for one seat, shared by `auto` and the CPU.
auto_fleet : Seat, U64 -> Seat
auto_fleet = |seat, seed| {
    offset = if seat.name == "p1" { 1 } else { 2 }
    start = { seat: { ..seat, ships: [] }, rng: seed * 2654435761 + offset }
    result = List.fold(fleet, start, |acc, spec| auto_place(acc.seat, spec, acc.rng, 0))
    result.seat
}

## Draw seeded positions until one fits. On a 10 by 10 grid with five ships
## one always fits within a few draws; the bound only guards the recursion.
auto_place : Seat, Spec, U64, U64 -> { seat : Seat, rng : U64 }
auto_place = |seat, spec, rng, tries| {
    next = Rng.step(rng)
    if tries >= 400 {
        { seat, rng: next }
    } else {
        row = next % side
        col = (next / 256) % side
        horizontal = (next / 65536) % 2 == 0
        match ship_cells(row * side + col, spec.size, horizontal) {
            Ok(cells) =>
                if overlaps(seat, spec.code, cells) {
                    auto_place(seat, spec, next, tries + 1)
                } else {
                    { seat: put_ship(seat, { code: spec.code, cells: cells }), rng: next }
                }
            Err(_) => auto_place(seat, spec, next, tries + 1)
        }
    }
}

handle_ready : Model, List(Str) -> Model
handle_ready = |model, args| match setup_seat(model) {
    Err(reason) => { ..model, last_msg: "ERROR: ${reason}" }
    Ok(seat) => {
        salt = arg(args, 0)
        if List.len(seat.ships) != List.len(fleet) {
            { ..model, last_msg: "ERROR: fleet_incomplete" }
        } else if !valid_salt(salt) {
            { ..model, last_msg: "ERROR: invalid_salt" }
        } else {
            result = apply_commit(model, seat, salt)
            if result.model.phase == "play" {
                { ..result.model, last_msg: "READY ${seat.name} commit=${short_commit(result.commit)} PLAY p1 fires first" }
            } else {
                { ..result.model, last_msg: "READY ${seat.name} commit=${short_commit(result.commit)}" }
            }
        }
    }
}

## Commit a seat's placement, journal it, and start play once both seats
## have committed. Shared by `ready` and the CPU; the caller sets last_msg.
apply_commit : Model, Seat, Str -> { model : Model, commit : Str }
apply_commit = |model, seat, salt| {
    commit = commitment(salt, layout_string(seat))
    committed = put_seat(model, { ..seat, salt: salt, commit: commit })
    logged = { ..committed, journal: List.append(committed.journal, "${seat.name} committed ${commit}") }
    if List.all(logged.seats, |s| s.commit != "") {
        { model: { ..logged, phase: "play", turn: 0 }, commit: commit }
    } else {
        { model: logged, commit: commit }
    }
}

## Solo mode: the CPU takes seat p2, auto-places from the seed and commits
## at once, so the human only has to place (or `auto`) and `ready`. Works
## in either order: before the human readies, or after. Refused once a
## human p2 has committed, so it can never overwrite a two-player game.
handle_cpu : Model, List(Str) -> Model
handle_cpu = |model, args| {
    if arg(args, 0) == "off" {
        handle_cpu_off(model)
    } else if model.cpu {
        { ..model, last_msg: "ERROR: cpu_already_on" }
    } else if model.phase != "setup" {
        { ..model, last_msg: "ERROR: not_setup" }
    } else if seat_at(model, 1).commit != "" {
        { ..model, last_msg: "ERROR: already_ready" }
    } else {
        seed = RocText.digits_u64_or(arg(args, 0), 19, 1) % 1000000007
        placed = auto_fleet({ ..seat_at(model, 1), ships: [], shots: [], salt: "", commit: "" }, seed)
        result = apply_commit({ ..model, cpu: Bool.True, cpu_seed: seed, viewer: "p1" }, placed, "cpu-salt-${U64.to_str(seed)}")
        if result.model.phase == "play" {
            { ..result.model, last_msg: "CPU READY commit=${short_commit(result.commit)} PLAY p1 fires first" }
        } else {
            { ..result.model, last_msg: "CPU READY commit=${short_commit(result.commit)} place your fleet, then ready <salt>" }
        }
    }
}

handle_cpu_off : Model -> Model
handle_cpu_off = |model| {
    if !model.cpu {
        { ..model, last_msg: "ERROR: cpu_not_on" }
    } else if model.phase != "setup" {
        { ..model, last_msg: "ERROR: not_setup" }
    } else {
        cleared = put_seat(model, blank_seat("p2"))
        { ..cleared, cpu: Bool.False, cpu_seed: 0, viewer: "p1", last_msg: "CPU OFF two-player setup" }
    }
}

handle_fire : Model, List(Str) -> Model
handle_fire = |model, args| {
    shooter_name = List.get(seat_names, model.turn) ?? "p1"
    if model.phase != "play" {
        { ..model, last_msg: "ERROR: not_playing" }
    } else if model.viewer != shooter_name {
        { ..model, last_msg: "ERROR: not_your_turn ${shooter_name} to fire" }
    } else {
        match parse_coord(arg(args, 0)) {
            Err(_) => { ..model, last_msg: "ERROR: invalid_coord" }
            Ok(cell) => {
                shooter = seat_at(model, model.turn)
                if holds(shooter.shots, cell) {
                    { ..model, last_msg: "ERROR: already_fired ${fmt_coord(cell)}" }
                } else {
                    result = apply_shot(model, model.turn, cell)
                    if result.won {
                        { ..result.model, last_msg: "${upper(result.outcome)} ${fmt_coord(cell)} WIN ${shooter.name}" }
                    } else if model.cpu and model.turn == 0 {
                        cpu_fire(result.model, "${upper(result.outcome)} ${fmt_coord(cell)}")
                    } else {
                        { ..result.model, last_msg: "${upper(result.outcome)} ${fmt_coord(cell)}" }
                    }
                }
            }
        }
    }
}

## Record one shot, journal its outcome, and pass the turn or end the game.
## The caller sets last_msg. Used for human and CPU shots alike, so both go
## through the same journal, sunk and win rules.
apply_shot : Model, U64, U64 -> { model : Model, outcome : Str, won : Bool }
apply_shot = |model, idx, cell| {
    shooter = seat_at(model, idx)
    target = seat_at(model, 1 - idx)
    fired = { ..shooter, shots: List.append(shooter.shots, cell) }
    after = put_seat(model, fired)
    outcome = shot_outcome(target, fired.shots, cell)
    entry = "${shooter.name} fire ${fmt_coord(cell)} ${outcome}"
    logged = { ..after, journal: List.append(after.journal, entry) }
    if fleet_sunk(target, fired.shots) {
        { model: { ..logged, phase: "over", winner: shooter.name }, outcome: outcome, won: Bool.True }
    } else {
        { model: { ..logged, turn: 1 - idx }, outcome: outcome, won: Bool.False }
    }
}

## The CPU's reply to a human shot that did not end the game. The turn
## comes straight back to p1 unless the CPU sinks the human fleet.
cpu_fire : Model, Str -> Model
cpu_fire = |model, prefix| {
    cell = cpu_choose(model)
    result = apply_shot(model, 1, cell)
    base = "${prefix} CPU ${upper(result.outcome)} ${fmt_coord(cell)}"
    if result.won {
        { ..result.model, last_msg: "${base} WIN p2" }
    } else {
        { ..result.model, last_msg: base }
    }
}

## Pick the CPU's next shot from what it may legitimately know: its own
## shot outcomes. Target mode first: line extensions and neighbours of
## hits on ships not yet sunk. Otherwise hunt on a checkerboard (every
## ship covers a parity cell), seeded by the cpu seed and shot count.
## Candidates are always cells the CPU has not fired at, so it never
## repeats a shot; unshot human ship cells are never consulted.
cpu_choose : Model -> U64
cpu_choose = |model| {
    cpu = seat_at(model, 1)
    target = seat_at(model, 0)
    open_cells = open_hits(target, cpu.shots)
    neighbours = List.fold(open_cells, [], |acc, cell| List.concat(acc, neighbour_cells(cell)))
    targeted = fresh_cells(List.concat(line_extensions(open_cells), neighbours), cpu.shots)
    if !(List.is_empty(targeted)) {
        List.get(targeted, 0) ?? 0
    } else {
        parity = List.keep_if(RocList.indices(cell_count), |cell| !holds(cpu.shots, cell) and (cell / side + cell % side) % 2 == 0)
        unknown = List.keep_if(RocList.indices(cell_count), |cell| !holds(cpu.shots, cell))
        pool = if List.is_empty(parity) { unknown } else { parity }
        if List.is_empty(pool) {
            0
        } else {
            pick = Rng.step(model.cpu_seed + List.len(cpu.shots) * 2654435761 + 97) % List.len(pool)
            List.get(pool, pick) ?? 0
        }
    }
}

## The CPU's hits on ships not yet sunk: the only ship information its
## targeting may use, and exactly what the shot outcomes already told it.
open_hits : Seat, List(U64) -> List(U64)
open_hits = |target, shots| List.keep_if(shots, |cell| {
    match ship_at(target, cell) {
        Ok(ship) => !ship_sunk(ship, shots)
        Err(_) => Bool.False
    }
})

neighbour_cells : U64 -> List(U64)
neighbour_cells = |cell| {
    row = cell / side
    col = cell % side
    up = if row > 0 { [cell - side] } else { [] }
    left = if col > 0 { [cell - 1] } else { [] }
    right = if col + 1 < side { [cell + 1] } else { [] }
    down = if row + 1 < side { [cell + side] } else { [] }
    List.concat(List.concat(up, left), List.concat(right, down))
}

## Cells continuing a run of two or more adjacent open hits.
line_extensions : List(U64) -> List(U64)
line_extensions = |open_cells| List.fold(open_cells, [], |acc, cell| {
    row = cell / side
    col = cell % side
    horiz = if col + 1 < side and holds(open_cells, cell + 1) {
        List.concat(if col > 0 { [cell - 1] } else { [] }, if col + 2 < side { [cell + 2] } else { [] })
    } else {
        []
    }
    vert = if row + 1 < side and holds(open_cells, cell + side) {
        List.concat(if row > 0 { [cell - side] } else { [] }, if row + 2 < side { [cell + 2 * side] } else { [] })
    } else {
        []
    }
    List.concat(List.concat(acc, horiz), vert)
})

## On-board candidates the shooter has not tried yet, de-duplicated in order.
fresh_cells : List(U64), List(U64) -> List(U64)
fresh_cells = |candidates, shots| List.fold(candidates, [], |acc, cell| {
    if cell < cell_count and !holds(shots, cell) and !holds(acc, cell) {
        List.append(acc, cell)
    } else {
        acc
    }
})

handle_reveal : Model -> Model
handle_reveal = |model| {
    if model.phase != "over" {
        { ..model, last_msg: "ERROR: not_over" }
    } else {
        checks = List.map(model.seats, |s| {
            ok = commitment(s.salt, layout_string(s)) == s.commit
            verdict = if ok { "ok" } else { "mismatch" }
            { name: s.name, verdict: verdict, line: "${s.name} reveal salt=${s.salt} layout=${layout_string(s)} ${verdict}" }
        })
        summary = Str.join_with(List.map(checks, |c| "${c.name}=${c.verdict}"), " ")
        {
            ..model,
            revealed: Bool.True,
            journal: List.concat(model.journal, List.map(checks, |c| c.line)),
            last_msg: "REVEAL ${summary}",
        }
    }
}

# --- Board rules -----------------------------------------------------------

find_spec : Str -> Try(Spec, [NotFound])
find_spec = |word| List.find_first(fleet, |s| s.name == word or s.code == word)

ship_cells : U64, U64, Bool -> Try(List(U64), [OffBoard])
ship_cells = |start, size, horizontal| {
    row = start / side
    col = start % side
    if horizontal and col + size <= side {
        Ok(List.map(RocList.indices(size), |i| start + i))
    } else if !horizontal and row + size <= side {
        Ok(List.map(RocList.indices(size), |i| start + i * side))
    } else {
        Err(OffBoard)
    }
}

overlaps : Seat, Str, List(U64) -> Bool
overlaps = |seat, code, cells| List.any(seat.ships, |ship| ship.code != code and List.any(ship.cells, |c| holds(cells, c)))

## Place or replace a ship, keeping the fleet in its fixed order.
put_ship : Seat, Ship -> Seat
put_ship = |seat, ship| {
    others = List.keep_if(seat.ships, |s| s.code != ship.code)
    combined = List.append(others, ship)
    ordered = keep_oks(fleet, |spec| List.find_first(combined, |s| s.code == spec.code))
    { ..seat, ships: ordered }
}

ship_at : Seat, U64 -> Try(Ship, [NotFound])
ship_at = |seat, cell| List.find_first(seat.ships, |ship| holds(ship.cells, cell))

ship_sunk : Ship, List(U64) -> Bool
ship_sunk = |ship, shots| List.all(ship.cells, |c| holds(shots, c))

fleet_sunk : Seat, List(U64) -> Bool
fleet_sunk = |seat, shots| !(List.is_empty(seat.ships)) and List.all(seat.ships, |ship| ship_sunk(ship, shots))

shot_outcome : Seat, List(U64), U64 -> Str
shot_outcome = |target, shots, cell| match ship_at(target, cell) {
    Err(_) => "miss"
    Ok(ship) => if ship_sunk(ship, shots) { "sunk ${spec_name(ship.code)}" } else { "hit" }
}

spec_name : Str -> Str
spec_name = |code| match List.find_first(fleet, |s| s.code == code) {
    Ok(spec) => spec.name
    Err(_) => code
}

## The placement in fixed fleet order: `C:0,1,2,3,4;B:...`. This exact text
## is what a seat commits to.
layout_string : Seat -> Str
layout_string = |seat| Str.join_with(List.map(fleet, |spec| {
    cells = match List.find_first(seat.ships, |s| s.code == spec.code) {
        Ok(ship) => Str.join_with(List.map(ship.cells, U64.to_str), ",")
        Err(_) => ""
    }
    "${spec.code}:${cells}"
}), ";")

parse_layout : Str -> List(Ship)
parse_layout = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, ";") }
    keep_oks(parts, |part| {
        pieces = Str.split_on(part, ":")
        code = List.get(pieces, 0) ?? ""
        cell_text = List.get(pieces, 1) ?? ""
        cells = if cell_text == "" { [] } else { List.map(Str.split_on(cell_text, ","), |c| RocText.digits_u64_or(c, 19, cell_count)) }
        known = List.any(fleet, |s| s.code == code)
        if known and !(List.is_empty(cells)) and List.all(cells, |c| c < cell_count) { Ok({ code: code, cells: cells }) } else { Err(Invalid) }
    })
}

commitment : Str, Str -> Str
commitment = |salt, layout_text| Sha256.hash_bytes(Str.to_utf8("${salt}|${layout_text}"))

valid_salt : Str -> Bool
valid_salt = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    len >= 8 and len <= 64 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95)
}

# --- Seats -----------------------------------------------------------------

find_seat : Model, Str -> Try(Seat, [NotFound])
find_seat = |model, name| List.find_first(model.seats, |s| s.name == name)

seat_at : Model, U64 -> Seat
seat_at = |model, idx| List.get(model.seats, idx) ?? blank_seat("p1")

put_seat : Model, Seat -> Model
put_seat = |model, seat| { ..model, seats: List.map(model.seats, |s| if s.name == seat.name { seat } else { s }) }

opponent_of : Model, Str -> Seat
opponent_of = |model, name| if name == "p1" { seat_at(model, 1) } else { seat_at(model, 0) }

# --- Projection ------------------------------------------------------------

## One viewer's picture of a seat's own grid: its ships, and the shots the
## opponent fired at it.
own_row : Seat, List(U64), U64 -> Str
own_row = |seat, incoming, row| {
    cells = List.map(RocList.indices(side), |col| {
        cell = row * side + col
        shot = holds(incoming, cell)
        match ship_at(seat, cell) {
            Ok(ship) => if shot { "*" } else { ship.code }
            Err(_) => if shot { "o" } else { "." }
        }
    })
    "${row_letter(row)} ${Str.join_with(cells, " ")}"
}

## A shooter's picture of the other grid: hits, misses and sunk ships only,
## unless the game is over and revealed.
target_row : Seat, List(U64), Bool, U64 -> Str
target_row = |target, shots, show_all, row| {
    cells = List.map(RocList.indices(side), |col| {
        cell = row * side + col
        shot = holds(shots, cell)
        match ship_at(target, cell) {
            Ok(ship) =>
                if shot and ship_sunk(ship, shots) {
                    ship.code
                } else if shot {
                    "X"
                } else if show_all {
                    lower(ship.code)
                } else {
                    "."
                }
            Err(_) => if shot { "o" } else { "." }
        }
    })
    "${row_letter(row)} ${Str.join_with(cells, " ")}"
}

grid_header : Str
grid_header = "  1 2 3 4 5 6 7 8 9 0"

rows : List(U64)
rows = RocList.indices(side)

## The lines a viewer may see. Hidden ships appear only on the viewer's own
## grid, or everywhere after the reveal.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    show_all = model.revealed
    match find_seat(model, viewer) {
        Ok(seat) => {
            other = opponent_of(model, viewer)
            other_label = if model.cpu and other.name == "p2" { "cpu (p2)" } else { other.name }
            own = List.map(rows, |r| own_row(seat, other.shots, r))
            target = List.map(rows, |r| target_row(other, seat.shots, show_all, r))
            List.concat(grid_section("Your fleet (${seat.name})", own), grid_section("Your shots at ${other_label}", target))
        }
        Err(_) => {
            p1 = seat_at(model, 0)
            p2 = seat_at(model, 1)
            p2_label = if model.cpu { "cpu (p2)" } else { "p2" }
            a = List.map(rows, |r| target_row(p2, p1.shots, show_all, r))
            b = List.map(rows, |r| target_row(p1, p2.shots, show_all, r))
            List.concat(grid_section("p1 shots at ${p2_label}", a), grid_section("${p2_label} shots at p1", b))
        }
    }
}

grid_section : Str, List(Str) -> List(Str)
grid_section = |title, grid| List.concat([title, grid_header], grid)

status_line : Model -> Str
status_line = |model| {
    p1 = seat_at(model, 0)
    p2 = seat_at(model, 1)
    turn = List.get(seat_names, model.turn) ?? "p1"
    state = match model.phase {
        "setup" => "ready=${ready_mark(p1)}${ready_mark(p2)}"
        "play" => "turn=${turn}"
        _ => "winner=${model.winner}"
    }
    cpu_part = if model.cpu {
        " mode=cpu score=p1:${U64.to_str(hits_count(p1, p2))}/${U64.to_str(List.len(p1.shots))} cpu:${U64.to_str(hits_count(p2, p1))}/${U64.to_str(List.len(p2.shots))}"
    } else {
        ""
    }
    "BATTLESHIP viewer=${model.viewer} phase=${model.phase} ${state} shots=${U64.to_str(List.len(p1.shots))}/${U64.to_str(List.len(p2.shots))}${cpu_part}"
}

## Shots that hit, from outcomes both sides already know; no hidden cells.
hits_count : Seat, Seat -> U64
hits_count = |shooter, target| List.count_if(shooter.shots, |cell| {
    match ship_at(target, cell) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
})

ready_mark : Seat -> Str
ready_mark = |seat| if seat.commit != "" { "R" } else { "-" }

# --- Views -----------------------------------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    lines = projection(model, model.viewer)
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    root = Ui.document([
        Ui.page("Battleship", [
            Ui.heading(1, "Battleship as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Grids", [Ui.list("unordered", List.map(lines, Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("battleship", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    Ui.render_json(Ui.doc("Battleship", root, [
        Ui.action("cpu", "cpu 1", "Play CPU"),
        Ui.action("auto", "auto 1", "Auto place"),
        Ui.action("reveal", "reveal", "Reveal"),
        Ui.action("reset", "reset", "New game"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore --------------------------------------------

## Records never carry a hidden placement: only commitments, shots and the
## journal, until the reveal adds the layouts to the journal.
records : Model -> Str
records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("battleship") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "winner", value: RocJson.String(model.winner) },
    { key: "commits", value: RocJson.Array(List.map(model.seats, |s| RocJson.String(s.commit))) },
    { key: "shots", value: RocJson.Array(List.map(model.seats, |s| RocJson.Number(U64.to_str(List.len(s.shots))))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("battleship") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array([RocJson.String("p1"), RocJson.String("p2")]) },
            { key: "outcome", value: RocJson.String(if model.winner == "" { "in_progress" } else { model.winner }) },
        ]),
    },
]), "{}")

snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("BSHIP1") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.Number(U64.to_str(model.turn)) },
    { key: "winner", value: RocJson.String(model.winner) },
    { key: "revealed", value: RocJson.Bool(model.revealed) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "cpu_seed", value: RocJson.Number(U64.to_str(model.cpu_seed)) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    {
        key: "seats",
        value: RocJson.Array(List.map(model.seats, |s| RocJson.Object([
            { key: "name", value: RocJson.String(s.name) },
            { key: "layout", value: RocJson.String(layout_string(s)) },
            { key: "shots", value: RocJson.String(Str.join_with(List.map(s.shots, U64.to_str), ",")) },
            { key: "salt", value: RocJson.String(s.salt) },
            { key: "commit", value: RocJson.String(s.commit) },
        ]))),
    },
]), "{}")

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "BSHIP1" {
            init(0)
        } else {
            seats = List.map(json_array_or(obj, "seats"), restore_seat)
            names = List.map(seats, |s| s.name)
            phase = RocJson.get_string_or(obj, "phase", "setup")
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            cpu = RocJson.get_bool_or(obj, "cpu", Bool.False)
            if names != seat_names or !(List.any(["setup", "play", "over"], |p| p == phase)) {
                init(0)
            } else {
                {
                    seats: seats,
                    viewer: if cpu and viewer == "p2" { "p1" } else if viewer == "p1" or viewer == "p2" or viewer == "spectator" { viewer } else { "p1" },
                    phase: phase,
                    # A cpu turn is transient (the reply is immediate), so a
                    # restored cpu game in play is always p1 to fire.
                    turn: if cpu and phase == "play" { 0 } else if json_u64_or(obj, "turn", 0) == 1 { 1 } else { 0 },
                    winner: RocJson.get_string_or(obj, "winner", ""),
                    revealed: RocJson.get_bool_or(obj, "revealed", Bool.False),
                    journal: List.map(json_array_or(obj, "journal"), |v| Line.format_line(json_as_str(v))),
                    steps: json_u64_or(obj, "steps", 0),
                    cpu: cpu,
                    cpu_seed: json_u64_or(obj, "cpu_seed", 0),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY battleship")),
                }
            }
        }
}

restore_seat : RocJson -> Seat
restore_seat = |item| {
    shots_text = RocJson.get_string_or(item, "shots", "")
    shots = if shots_text == "" { [] } else { List.keep_if(List.map(Str.split_on(shots_text, ","), |c| RocText.digits_u64_or(c, 19, cell_count)), |c| c < cell_count) }
    {
        name: RocJson.get_string_or(item, "name", ""),
        ships: parse_layout(RocJson.get_string_or(item, "layout", "")),
        shots: shots,
        salt: RocJson.get_string_or(item, "salt", ""),
        commit: RocJson.get_string_or(item, "commit", ""),
    }
}

json_as_str : RocJson -> Str
json_as_str = |v| match RocJson.as_string(v) {
    Ok(s) => s
    Err(_) => ""
}

# --- SHA-256 ---------------------------------------------------------------

mask32 : U64
mask32 = 4294967295

xor3 : U64, U64, U64 -> U64
xor3 = |a, b, c| U64.bitwise_xor(U64.bitwise_xor(a, b), c)

## The message padded to a whole number of 64-byte blocks.

# --- Formatting and parsing helpers ----------------------------------------

row_letter : U64 -> Str
row_letter = |row| RocText.text_of([(65 + row).to_u8_wrap()])

lower : Str -> Str
lower = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

upper : Str -> Str
upper = |text| RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

fmt_coord : U64 -> Str
fmt_coord = |cell| "${row_letter(cell / side)}${U64.to_str(cell % side + 1)}"

## `A1` to `J10`, letters for rows and numbers for columns, either case.
parse_coord : Str -> Try(U64, [Invalid])
parse_coord = |text| {
    bytes = Str.to_utf8(text)
    letter = List.get(bytes, 0) ?? 0
    row = if letter >= 65 and letter <= 74 {
        (letter - 65).to_u64()
    } else if letter >= 97 and letter <= 106 {
        (letter - 97).to_u64()
    } else {
        side
    }
    rest = List.drop_first(bytes, 1)
    num = digits(rest, 0, List.len(rest))
    if row < side and List.len(rest) >= 1 and List.len(rest) <= 2 and num.ok and num.value >= 1 and num.value <= side {
        Ok(row * side + num.value - 1)
    } else {
        Err(Invalid)
    }
}



# --- Small list helpers ----------------------------------------------------

holds : List(U64), U64 -> Bool
holds = |list, value| List.any(list, |x| x == value)

keep_oks : List(a), (a -> Try(b, e)) -> List(b)
keep_oks = |list, f| List.fold(list, [], |acc, x| match f(x) {
    Ok(v) => List.append(acc, v)
    Err(_) => acc
})

short_commit : Str -> Str
short_commit = |commit| RocText.text_of(List.take_first(Str.to_utf8(commit), 16))

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

digits : List(U8), U64, U64 -> { ok : Bool, value : U64 }
digits = |bytes, start, count| {
    if count > 19 or start + count > List.len(bytes) {
        { ok: Bool.False, value: 0 }
    } else {
        List.fold(List.sublist(bytes, { start: start, len: count }), { ok: Bool.True, value: 0 }, |acc, b| {
            if acc.ok and b >= 48 and b <= 57 {
                { ok: Bool.True, value: acc.value * 10 + (b - 48).to_u64() }
            } else {
                { ok: Bool.False, value: 0 }
            }
        })
    }
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| RocJson.get_digits_u64_or(obj, key, 19, fallback)

json_array_or : RocJson, Str -> List(RocJson)
json_array_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

# --- Tests -----------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |acc, line| update(acc, 1, line))

p1_layout : List(Str)
p1_layout = ["as p1", "place carrier A1 h", "place battleship C1 h", "place cruiser E1 h", "place submarine G1 h", "place destroyer I1 h"]

p2_layout : List(Str)
p2_layout = ["as p2", "place carrier A1 v", "place battleship A3 v", "place cruiser A5 v", "place submarine A7 v", "place destroyer A9 v"]

both_ready : Model
both_ready = run(init(0), List.concat(List.concat(List.append(p1_layout, "ready salt-one-11"), p2_layout), ["ready salt-two-22"]))

## Every p2 ship cell, in an order that sinks the destroyer last.
p2_cells : List(U64)
p2_cells = [0, 10, 20, 30, 40, 2, 12, 22, 32, 4, 14, 24, 6, 16, 26, 8, 18]

## Water on p1's side, rows B and D.
miss_cells : List(U64)
miss_cells = [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 30, 31, 32, 33, 34, 35]

## p1 fires at every p2 ship cell while p2 misses in between.
play_lines : List(Str)
play_lines = List.fold(RocList.indices(17), [], |acc, i| {
    shot = ["as p1", "fire ${fmt_coord(List.get(p2_cells, i) ?? 0)}"]
    answer = if i < 16 { ["as p2", "fire ${fmt_coord(List.get(miss_cells, i) ?? 0)}"] } else { [] }
    List.concat(List.concat(acc, shot), answer)
})

finished : Model
finished = run(both_ready, play_lines)

line_at : List(Str), U64 -> Str
line_at = |lines, idx| List.get(lines, idx) ?? ""

# SHA-256 matches the FIPS 180-2 vectors, including a two-block message.
expect Sha256.hash_bytes(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect Sha256.hash_bytes([]) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
expect Sha256.hash_bytes(Str.to_utf8("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")) == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"

# Coordinates are row letters and column numbers.
expect parse_coord("A1") == Ok(0) and parse_coord("j10") == Ok(99) and parse_coord("C4") == Ok(23)
expect parse_coord("K1") == Err(Invalid) and parse_coord("A11") == Err(Invalid) and parse_coord("A0") == Err(Invalid) and parse_coord("") == Err(Invalid)
expect fmt_coord(99) == "J10" and fmt_coord(18) == "B9"

# Placement refuses overlaps, ships off the board and spectators.
expect {
    m = run(init(0), ["place carrier A1 h", "place battleship A1 v"])
    m.last_msg == "ERROR: overlap"
}
expect run(init(0), ["place carrier A8 h"]).last_msg == "ERROR: off_board"
expect run(init(0), ["place carrier J1 v"]).last_msg == "ERROR: off_board"
expect run(init(0), ["as spectator", "place carrier A1 h"]).last_msg == "ERROR: spectator_cannot_act"
expect run(init(0), ["place carrier A1 h"]).last_msg == "PLACED p1 carrier at A1 h ships=1/5"
expect run(init(0), ["place carrier A1 h", "ready salt-one-11"]).last_msg == "ERROR: fleet_incomplete"
expect run(init(0), List.append(p1_layout, "ready short")).last_msg == "ERROR: invalid_salt"

# Moving a ship replaces it rather than adding a second one.
expect {
    m = run(init(0), ["place carrier A1 h", "place carrier B1 h"])
    layout_string(seat_at(m, 0)) == "C:10,11,12,13,14;B:;R:;S:;D:"
}

# Both seats commit to SHA-256(salt|layout), and play starts with p1.
expect {
    p1 = seat_at(both_ready, 0)
    both_ready.phase == "play"
    and both_ready.turn == 0
    and layout_string(p1) == "C:0,1,2,3,4;B:20,21,22,23;R:40,41,42;S:60,61,62;D:80,81"
    and p1.commit == Sha256.hash_bytes(Str.to_utf8("salt-one-11|C:0,1,2,3,4;B:20,21,22,23;R:40,41,42;S:60,61,62;D:80,81"))
    and Str.starts_with(both_ready.last_msg, "READY p2 commit=")
    and Str.ends_with(both_ready.last_msg, " PLAY p1 fires first")
}

# A committed placement cannot change, and only the seat on turn may fire.
expect run(both_ready, ["as p1", "place carrier B1 h"]).last_msg == "ERROR: not_setup"
expect run(both_ready, ["fire A1"]).last_msg == "ERROR: not_your_turn p1 to fire"
expect run(both_ready, ["as spectator", "fire A1"]).last_msg == "ERROR: not_your_turn p1 to fire"

# Before any shot, p2 sees its own fleet and nothing of p1's.
expect {
    lines = projection(both_ready, "p2")
    line_at(lines, 0) == "Your fleet (p2)"
    and line_at(lines, 2) == "A C . B . R . S . D ."
    and line_at(lines, 12) == "Your shots at p1"
    and List.all(List.drop_first(lines, 14), |l| Str.ends_with(l, ". . . . . . . . . ."))
}

# A hit shows to the shooter as X and to the target as *, and turns pass.
expect {
    m = run(both_ready, ["as p1", "fire A1"])
    m.last_msg == "HIT A1"
    and m.turn == 1
    and line_at(projection(m, "p1"), 14) == "A X . . . . . . . . ."
    and line_at(projection(m, "p2"), 2) == "A * . B . R . S . D ."
    and line_at(projection(m, "spectator"), 2) == "A X . . . . . . . . ."
}
expect run(both_ready, ["as p1", "fire A2"]).last_msg == "MISS A2"
expect run(both_ready, ["as p1", "fire A2", "as p2", "fire B1", "as p1", "fire A2"]).last_msg == "ERROR: already_fired A2"

# The full game: carrier sunk on the fifth hit, then the destroyer ends it.
expect {
    finished.phase == "over"
    and finished.winner == "p1"
    and finished.last_msg == "SUNK DESTROYER B9 WIN p1"
    and List.any(finished.journal, |e| e == "p1 fire E1 sunk carrier")
    and run(finished, ["as p2", "fire C1"]).last_msg == "ERROR: not_playing"
}

# A sunk ship shows its letter to the shooter; others stay hidden until the reveal.
expect {
    m = run(both_ready, List.take_first(play_lines, 18))
    line_at(projection(m, "p1"), 14) == "A C . . . . . . . . ."
    and line_at(projection(m, "p1"), 16) == "C C . . . . . . . . ."
}

# The reveal checks both commitments, and shows every ship afterwards.
expect {
    m = run(finished, ["reveal"])
    m.last_msg == "REVEAL p1=ok p2=ok"
    and m.revealed
    and line_at(projection(m, "p2"), 14) == "A c c c c c . . . . ."
}
expect run(both_ready, ["reveal"]).last_msg == "ERROR: not_over"

# A placement changed after the commit is reported as a mismatch.
expect {
    p1 = seat_at(finished, 0)
    tampered = put_seat(finished, { ..p1, ships: List.drop_last(p1.ships, 1) })
    run(tampered, ["reveal"]).last_msg == "REVEAL p1=mismatch p2=ok"
}

# Auto placement is seeded, fills the fleet and never overlaps.
expect {
    m = run(init(0), ["auto 7"])
    cells = List.fold(seat_at(m, 0).ships, [], |acc, ship| List.concat(acc, ship.cells))
    m.last_msg == "AUTO p1 ships=5/5"
    and List.len(cells) == 17
    and List.all(RocList.indices(17), |i| List.count_if(cells, |c| c == (List.get(cells, i) ?? 100)) == 1)
    and layout_string(seat_at(m, 0)) == layout_string(seat_at(run(init(0), ["auto 7"]), 0))
}

# Records carry commitments and shot counts but no placement.
expect {
    rec = records(both_ready)
    !(Str.contains(rec, "C:0,1,2,3,4")) and Str.contains(rec, seat_at(both_ready, 0).commit)
}

# A snapshot restores the same game.
expect {
    m = run(both_ready, List.take_first(play_lines, 12))
    back = restore(snapshot(m))
    stdio_view(back) == stdio_view(m) and records(back) == records(m) and snapshot(back) == snapshot(m)
}
expect restore("not json").phase == "setup"

# Reset keeps the viewer and clears the game.
expect {
    m = run(finished, ["as p2", "reset"])
    m.phase == "setup" and m.viewer == "p2" and m.last_msg == "RESET battleship"
}

# --- Solo CPU mode ---------------------------------------------------------

cpu_game : Model
cpu_game = run(init(0), ["cpu 7", "auto 3", "ready salt-one-11"])

# CPU setup auto-places and commits p2; the human readying starts play.
expect {
    cpu_game.cpu
    and cpu_game.phase == "play"
    and cpu_game.turn == 0
    and cpu_game.viewer == "p1"
    and List.len(seat_at(cpu_game, 1).ships) == 5
    and seat_at(cpu_game, 1).commit != ""
    and Str.contains(status_line(cpu_game), "mode=cpu score=p1:0/0 cpu:0/0")
}
# Either order works, and `solo` is the same command.
expect {
    m = run(init(0), List.concat(List.append(p1_layout, "ready salt-one-11"), ["solo 7"]))
    m.cpu and m.phase == "play" and m.viewer == "p1"
    and Str.starts_with(m.last_msg, "CPU READY commit=")
    and Str.ends_with(m.last_msg, " PLAY p1 fires first")
}
# CPU cannot take over a committed human p2 or a game already in play, and
# `cpu off` in setup hands p2 back empty.
expect run(both_ready, ["cpu 7"]).last_msg == "ERROR: not_setup" and !run(both_ready, ["cpu 7"]).cpu
expect run(init(0), List.concat(List.append(p2_layout, "ready salt-two-22"), ["cpu 7"])).last_msg == "ERROR: already_ready"
expect {
    m = run(init(0), ["cpu 7", "cpu off"])
    !m.cpu and m.phase == "setup" and seat_at(m, 1).commit == "" and List.is_empty(seat_at(m, 1).ships)
    and run(m, ["cpu off"]).last_msg == "ERROR: cpu_not_on"
}
# The human cannot take the CPU seat's view in cpu mode.
expect {
    m = run(cpu_game, ["as p2"])
    m.viewer == "p1" and m.last_msg == "ERROR: cpu_seat p2 is the CPU"
}

# Hidden information: before any shot, p1's target grid is all unknown, and
# neither the CPU layout nor its salt appears in p1's view or the records
# (only its commitment does).
expect {
    lines = projection(cpu_game, "p1")
    cpu_layout = layout_string(seat_at(cpu_game, 1))
    line_at(lines, 12) == "Your shots at cpu (p2)"
    and List.all(List.drop_first(lines, 14), |l| Str.ends_with(l, ". . . . . . . . . ."))
    and !Str.contains(stdio_view(cpu_game), cpu_layout)
    and !Str.contains(view(cpu_game), cpu_layout)
    and !Str.contains(records(cpu_game), cpu_layout)
    and !Str.contains(records(cpu_game), seat_at(cpu_game, 1).salt)
    and Str.contains(records(cpu_game), seat_at(cpu_game, 1).commit)
}

# A human shot that does not end the game triggers exactly one CPU shot,
# and the turn comes back to p1.
expect {
    m = run(cpu_game, ["fire A1"])
    List.len(seat_at(m, 0).shots) == 1
    and List.len(seat_at(m, 1).shots) == 1
    and m.turn == 0
    and m.phase == "play"
    and Str.contains(m.last_msg, " CPU ")
    and Str.starts_with(List.get(m.journal, List.len(m.journal) - 1) ?? "", "p2 fire ")
    and Str.contains(status_line(m), "shots=1/1")
}

# Twenty human misses draw twenty CPU replies (or fewer only if the CPU
# sinks p1 first, which itself takes at least seventeen shots), and the
# CPU never repeats a shot.
expect {
    cpu_cells = List.fold(seat_at(cpu_game, 1).ships, [], |acc, ship| List.concat(acc, ship.cells))
    misses = List.take_first(List.keep_if(RocList.indices(cell_count), |c| !holds(cpu_cells, c)), 20)
    m = List.fold(misses, cpu_game, |acc, cell| update(acc, 1, "fire ${fmt_coord(cell)}"))
    cpu_shots = seat_at(m, 1).shots
    List.len(cpu_shots) >= 17
    and List.all(RocList.indices(List.len(cpu_shots)), |i| List.count_if(cpu_shots, |c| c == (List.get(cpu_shots, i) ?? cell_count)) == 1)
}

# Target mode: with an unsunk hit at A1 the CPU fires at a neighbour, and
# with hits at A1 A2 it extends the line to A3. Scores count known hits.
expect {
    base = { ..both_ready, cpu: Bool.True, cpu_seed: 7 }
    seeded = put_seat(base, { ..seat_at(base, 1), shots: [0] })
    m = run(seeded, ["as p1", "fire A2"])
    seat_at(m, 1).shots == [0, 1]
    and Str.starts_with(m.last_msg, "MISS A2 CPU HIT A2")
    and Str.contains(status_line(m), "score=p1:0/1 cpu:2/2")
}
expect {
    base = { ..both_ready, cpu: Bool.True, cpu_seed: 7 }
    seeded = put_seat(base, { ..seat_at(base, 1), shots: [0, 1] })
    m = run(seeded, ["as p1", "fire A3"])
    seat_at(m, 1).shots == [0, 1, 2]
}

# A human shot that wins the game gets no CPU reply.
expect {
    base = { ..both_ready, cpu: Bool.True, cpu_seed: 7 }
    seeded = put_seat(base, { ..seat_at(base, 0), shots: List.take_first(p2_cells, 16) })
    m = run(seeded, ["as p1", "fire B9"])
    m.phase == "over" and m.winner == "p1"
    and m.last_msg == "SUNK DESTROYER B9 WIN p1"
    and List.is_empty(seat_at(m, 1).shots)
}

# A cpu snapshot restores as a cpu game; reset starts a fresh cpu game
# with the next seed, ready for the human to place and ready again.
expect {
    m = run(cpu_game, ["fire A1"])
    back = restore(snapshot(m))
    back.cpu and stdio_view(back) == stdio_view(m) and records(back) == records(m) and snapshot(back) == snapshot(m)
}
expect {
    m = run(cpu_game, ["reset"])
    m.cpu and m.cpu_seed == 8 and m.phase == "setup" and m.viewer == "p1"
    and seat_at(m, 1).commit != "" and List.is_empty(seat_at(m, 0).ships)
    and Str.starts_with(m.last_msg, "RESET battleship CPU READY commit=")
    and run(m, ["auto 3", "ready salt-one-11"]).phase == "play"
}

# Two-player games carry no cpu state or status segment.
expect !both_ready.cpu and !Str.contains(status_line(both_ready), "mode=cpu")
