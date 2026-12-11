import lib.Ui
import lib.Line
import lib.RocJson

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
        "reveal" => handle_reveal(model)
        "reset" => {
            fresh = init(0)
            { ..fresh, viewer: model.viewer, last_msg: "RESET battleship" }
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
help_text = "COMMANDS: as p1|p2|spectator | place <ship> <A1..J10> h|v | auto <seed> | ready <salt> | fire <A1..J10> | reveal | reset | quit. Ships: carrier 5, battleship 4, cruiser 3, submarine 3, destroyer 2"

handle_as : Model, List(Str) -> Model
handle_as = |model, args| {
    who = arg(args, 0)
    if who == "p1" or who == "p2" or who == "spectator" {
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
        seed = parse_u64_or(arg(args, 0), 1) % 1000000007
        offset = if seat.name == "p1" { 1 } else { 2 }
        start = { seat: { ..seat, ships: [] }, rng: seed * 2654435761 + offset }
        result = List.fold(fleet, start, |acc, spec| auto_place(acc.seat, spec, acc.rng, 0))
        placed = result.seat
        { ..put_seat(model, placed), last_msg: "AUTO ${seat.name} ships=${U64.to_str(List.len(placed.ships))}/5" }
    }
}

## Draw seeded positions until one fits. On a 10 by 10 grid with five ships
## one always fits within a few draws; the bound only guards the recursion.
auto_place : Seat, Spec, U64, U64 -> { seat : Seat, rng : U64 }
auto_place = |seat, spec, rng, tries| {
    next = xorshift(rng)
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
            commit = commitment(salt, layout_string(seat))
            committed = put_seat(model, { ..seat, salt: salt, commit: commit })
            logged = { ..committed, journal: List.append(committed.journal, "${seat.name} committed ${commit}") }
            if List.all(logged.seats, |s| s.commit != "") {
                { ..logged, phase: "play", turn: 0, last_msg: "READY ${seat.name} commit=${short_commit(commit)} PLAY p1 fires first" }
            } else {
                { ..logged, last_msg: "READY ${seat.name} commit=${short_commit(commit)}" }
            }
        }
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
                target = seat_at(model, 1 - model.turn)
                if holds(shooter.shots, cell) {
                    { ..model, last_msg: "ERROR: already_fired ${fmt_coord(cell)}" }
                } else {
                    fired = { ..shooter, shots: List.append(shooter.shots, cell) }
                    after = put_seat(model, fired)
                    outcome = shot_outcome(target, fired.shots, cell)
                    entry = "${shooter.name} fire ${fmt_coord(cell)} ${outcome}"
                    logged = { ..after, journal: List.append(after.journal, entry) }
                    if fleet_sunk(target, fired.shots) {
                        { ..logged, phase: "over", winner: shooter.name, last_msg: "${upper(outcome)} ${fmt_coord(cell)} WIN ${shooter.name}" }
                    } else {
                        { ..logged, turn: 1 - model.turn, last_msg: "${upper(outcome)} ${fmt_coord(cell)}" }
                    }
                }
            }
        }
    }
}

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
        Ok(List.map(seq(size), |i| start + i))
    } else if !horizontal and row + size <= side {
        Ok(List.map(seq(size), |i| start + i * side))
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
        cells = if cell_text == "" { [] } else { List.map(Str.split_on(cell_text, ","), |c| parse_u64_or(c, cell_count)) }
        known = List.any(fleet, |s| s.code == code)
        if known and !(List.is_empty(cells)) and List.all(cells, |c| c < cell_count) { Ok({ code: code, cells: cells }) } else { Err(Invalid) }
    })
}

commitment : Str, Str -> Str
commitment = |salt, layout_text| sha256_hex(Str.to_utf8("${salt}|${layout_text}"))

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
    cells = List.map(seq(side), |col| {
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
    cells = List.map(seq(side), |col| {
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
rows = seq(side)

## The lines a viewer may see. Hidden ships appear only on the viewer's own
## grid, or everywhere after the reveal.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    show_all = model.revealed
    match find_seat(model, viewer) {
        Ok(seat) => {
            other = opponent_of(model, viewer)
            own = List.map(rows, |r| own_row(seat, other.shots, r))
            target = List.map(rows, |r| target_row(other, seat.shots, show_all, r))
            List.concat(grid_section("Your fleet (${seat.name})", own), grid_section("Your shots at ${other.name}", target))
        }
        Err(_) => {
            p1 = seat_at(model, 0)
            p2 = seat_at(model, 1)
            a = List.map(rows, |r| target_row(p2, p1.shots, show_all, r))
            b = List.map(rows, |r| target_row(p1, p2.shots, show_all, r))
            List.concat(grid_section("p1 shots at p2", a), grid_section("p2 shots at p1", b))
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
    "BATTLESHIP viewer=${model.viewer} phase=${model.phase} ${state} shots=${U64.to_str(List.len(p1.shots))}/${U64.to_str(List.len(p2.shots))}"
}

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
        Ui.action("auto", "auto 1", "Auto place"),
        Ui.action("reveal", "reveal", "Reveal"),
        Ui.action("reset", "reset", "New game"),
    ]))
}

stdio_view : Model -> Str
stdio_view = |model| {
    body = List.map(projection(model, model.viewer), |l| "  ${l}")
    Line.format_lines(List.append(List.prepend(body, status_line(model)), model.last_msg))
}

# --- Records, snapshot, restore --------------------------------------------

## Records never carry a hidden placement: only commitments, shots and the
## journal, until the reveal adds the layouts to the journal.
records : Model -> Str
records = |model| encode_json_safe(RocJson.Object([
    { key: "app_id", value: RocJson.String("battleship") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "winner", value: RocJson.String(model.winner) },
    { key: "commits", value: RocJson.Array(List.map(model.seats, |s| RocJson.String(s.commit))) },
    { key: "shots", value: RocJson.Array(List.map(model.seats, |s| RocJson.Number(U64.to_str(List.len(s.shots))))) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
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
]))

snapshot : Model -> Str
snapshot = |model| encode_json_safe(RocJson.Object([
    { key: "v", value: RocJson.String("BSHIP1") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.Number(U64.to_str(model.turn)) },
    { key: "winner", value: RocJson.String(model.winner) },
    { key: "revealed", value: RocJson.Bool(model.revealed) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "last_msg", value: RocJson.String(model.last_msg) },
    { key: "journal", value: RocJson.Array(List.map(model.journal, |e| RocJson.String(e))) },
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
]))

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "BSHIP1" {
            init(0)
        } else {
            seats = List.map(json_array_or(obj, "seats"), restore_seat)
            names = List.map(seats, |s| s.name)
            phase = json_str_or(obj, "phase", "setup")
            viewer = json_str_or(obj, "viewer", "p1")
            if names != seat_names or !(List.any(["setup", "play", "over"], |p| p == phase)) {
                init(0)
            } else {
                {
                    seats: seats,
                    viewer: if viewer == "p1" or viewer == "p2" or viewer == "spectator" { viewer } else { "p1" },
                    phase: phase,
                    turn: if json_u64_or(obj, "turn", 0) == 1 { 1 } else { 0 },
                    winner: json_str_or(obj, "winner", ""),
                    revealed: json_bool_or(obj, "revealed", Bool.False),
                    journal: List.map(json_array_or(obj, "journal"), |v| Line.format_line(json_as_str(v))),
                    steps: json_u64_or(obj, "steps", 0),
                    last_msg: Line.format_line(json_str_or(obj, "last_msg", "READY battleship")),
                }
            }
        }
}

restore_seat : RocJson -> Seat
restore_seat = |item| {
    shots_text = json_str_or(item, "shots", "")
    shots = if shots_text == "" { [] } else { List.keep_if(List.map(Str.split_on(shots_text, ","), |c| parse_u64_or(c, cell_count)), |c| c < cell_count) }
    {
        name: json_str_or(item, "name", ""),
        ships: parse_layout(json_str_or(item, "layout", "")),
        shots: shots,
        salt: json_str_or(item, "salt", ""),
        commit: json_str_or(item, "commit", ""),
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

sha_k : List(U64)
sha_k = [
    1116352408, 1899447441, 3049323471, 3921009573, 961987163, 1508970993, 2453635748, 2870763221,
    3624381080, 310598401, 607225278, 1426881987, 1925078388, 2162078206, 2614888103, 3248222580,
    3835390401, 4022224774, 264347078, 604807628, 770255983, 1249150122, 1555081692, 1996064986,
    2554220882, 2821834349, 2952996808, 3210313671, 3336571891, 3584528711, 113926993, 338241895,
    666307205, 773529912, 1294757372, 1396182291, 1695183700, 1986661051, 2177026350, 2456956037,
    2730485921, 2820302411, 3259730800, 3345764771, 3516065817, 3600352804, 4094571909, 275423344,
    430227734, 506948616, 659060556, 883997877, 958139571, 1322822218, 1537002063, 1747873779,
    1955562222, 2024104815, 2227730452, 2361852424, 2428436474, 2756734187, 3204031479, 3329325298,
]

sha_h0 : List(U64)
sha_h0 = [1779033703, 3144134277, 1013904242, 2773480762, 1359893119, 2600822924, 528734635, 1541459225]

rotr : U64, U8 -> U64
rotr = |x, n| U64.bitwise_and(U64.bitwise_or(U64.shr_zf_wrap(x, n), U64.shl_wrap(x, 32 - n)), mask32)

add32 : U64, U64 -> U64
add32 = |a, b| U64.bitwise_and(a + b, mask32)

xor3 : U64, U64, U64 -> U64
xor3 = |a, b, c| U64.bitwise_xor(U64.bitwise_xor(a, b), c)

## The message padded to a whole number of 64-byte blocks.
sha_pad : List(U8) -> List(U8)
sha_pad = |bytes| {
    len = List.len(bytes)
    r = (len + 1) % 64
    zeros = if r <= 56 { 56 - r } else { 120 - r }
    bits = len * 8
    length_bytes = List.map([56, 48, 40, 32, 24, 16, 8, 0], |s| U64.bitwise_and(U64.shr_zf_wrap(bits, s), 255).to_u8_wrap())
    List.concat(List.concat(List.append(bytes, 128), List.repeat(0, zeros)), length_bytes)
}

word_at : List(U8), U64 -> U64
word_at = |bytes, i| {
    b = |k| (List.get(bytes, i * 4 + k) ?? 0).to_u64()
    b(0) * 16777216 + b(1) * 65536 + b(2) * 256 + b(3)
}

sha_schedule : List(U64) -> List(U64)
sha_schedule = |w| {
    n = List.len(w)
    if n >= 64 {
        w
    } else {
        g = |k| List.get(w, n - k) ?? 0
        w15 = g(15)
        w2 = g(2)
        s0 = xor3(rotr(w15, 7), rotr(w15, 18), U64.shr_zf_wrap(w15, 3))
        s1 = xor3(rotr(w2, 17), rotr(w2, 19), U64.shr_zf_wrap(w2, 10))
        sha_schedule(List.append(w, add32(add32(g(16), s0), add32(g(7), s1))))
    }
}

ShaState : { a : U64, b : U64, c : U64, d : U64, e : U64, f : U64, g : U64, h : U64 }

sha_round : ShaState, List(U64), U64 -> ShaState
sha_round = |st, w, i| {
    if i >= 64 {
        st
    } else {
        big_s1 = xor3(rotr(st.e, 6), rotr(st.e, 11), rotr(st.e, 25))
        ch = U64.bitwise_xor(U64.bitwise_and(st.e, st.f), U64.bitwise_and(U64.bitwise_xor(st.e, mask32), st.g))
        t1 = add32(add32(add32(st.h, big_s1), add32(ch, List.get(sha_k, i) ?? 0)), List.get(w, i) ?? 0)
        big_s0 = xor3(rotr(st.a, 2), rotr(st.a, 13), rotr(st.a, 22))
        maj = xor3(U64.bitwise_and(st.a, st.b), U64.bitwise_and(st.a, st.c), U64.bitwise_and(st.b, st.c))
        t2 = add32(big_s0, maj)
        next = { a: add32(t1, t2), b: st.a, c: st.b, d: st.c, e: add32(st.d, t1), f: st.e, g: st.f, h: st.g }
        sha_round(next, w, i + 1)
    }
}

sha_block : List(U64), List(U8) -> List(U64)
sha_block = |hs, block| {
    w = sha_schedule(List.map(seq(16), |i| word_at(block, i)))
    hv = |k| List.get(hs, k) ?? 0
    start = { a: hv(0), b: hv(1), c: hv(2), d: hv(3), e: hv(4), f: hv(5), g: hv(6), h: hv(7) }
    out = sha_round(start, w, 0)
    [
        add32(hv(0), out.a),
        add32(hv(1), out.b),
        add32(hv(2), out.c),
        add32(hv(3), out.d),
        add32(hv(4), out.e),
        add32(hv(5), out.f),
        add32(hv(6), out.g),
        add32(hv(7), out.h),
    ]
}

sha_blocks : List(U64), List(U8), U64 -> List(U64)
sha_blocks = |hs, padded, offset| {
    if offset >= List.len(padded) {
        hs
    } else {
        sha_blocks(sha_block(hs, List.sublist(padded, { start: offset, len: 64 })), padded, offset + 64)
    }
}

hex_digits : List(U8)
hex_digits = Str.to_utf8("0123456789abcdef")

word_hex : U64 -> List(U8)
word_hex = |word| List.map([28, 24, 20, 16, 12, 8, 4, 0], |s| List.get(hex_digits, U64.bitwise_and(U64.shr_zf_wrap(word, s), 15)) ?? 48)

sha256_hex : List(U8) -> Str
sha256_hex = |bytes| {
    hs = sha_blocks(sha_h0, sha_pad(bytes), 0)
    bytes_to_str(List.fold(hs, [], |acc, w| List.concat(acc, word_hex(w))))
}

# --- Formatting and parsing helpers ----------------------------------------

row_letter : U64 -> Str
row_letter = |row| bytes_to_str([(65 + row).to_u8_wrap()])

lower : Str -> Str
lower = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

upper : Str -> Str
upper = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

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

xorshift : U64 -> U64
xorshift = |s| {
    x = if s == 0 { 88172645463325252 } else { s }
    a = U64.bitwise_xor(x, U64.shl_wrap(x, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}



# --- Small list helpers ----------------------------------------------------

holds : List(U64), U64 -> Bool
holds = |list, value| List.any(list, |x| x == value)

## The numbers 0 to n - 1.
seq : U64 -> List(U64)
seq = |n| seq_into([], n)

seq_into : List(U64), U64 -> List(U64)
seq_into = |acc, n| {
    i = List.len(acc)
    if i >= n { acc } else { seq_into(List.append(acc, i), n) }
}

keep_oks : List(a), (a -> Try(b, e)) -> List(b)
keep_oks = |list, f| List.fold(list, [], |acc, x| match f(x) {
    Ok(v) => List.append(acc, v)
    Err(_) => acc
})

short_commit : Str -> Str
short_commit = |commit| bytes_to_str(List.take_first(Str.to_utf8(commit), 16))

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

parse_u64_or : Str, U64 -> U64
parse_u64_or = |text, fallback| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len == 0 or len > 19 {
        fallback
    } else {
        parsed = digits(bytes, 0, len)
        if parsed.ok { parsed.value } else { fallback }
    }
}

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_bool_or : RocJson, Str, Bool -> Bool
json_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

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
play_lines = List.fold(seq(17), [], |acc, i| {
    shot = ["as p1", "fire ${fmt_coord(List.get(p2_cells, i) ?? 0)}"]
    answer = if i < 16 { ["as p2", "fire ${fmt_coord(List.get(miss_cells, i) ?? 0)}"] } else { [] }
    List.concat(List.concat(acc, shot), answer)
})

finished : Model
finished = run(both_ready, play_lines)

line_at : List(Str), U64 -> Str
line_at = |lines, idx| List.get(lines, idx) ?? ""

# SHA-256 matches the FIPS 180-2 vectors, including a two-block message.
expect sha256_hex(Str.to_utf8("abc")) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
expect sha256_hex([]) == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
expect sha256_hex(Str.to_utf8("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")) == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"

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
    and p1.commit == sha256_hex(Str.to_utf8("salt-one-11|C:0,1,2,3,4;B:20,21,22,23;R:40,41,42;S:60,61,62;D:80,81"))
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
    and List.all(seq(17), |i| List.count_if(cells, |c| c == (List.get(cells, i) ?? 100)) == 1)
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
