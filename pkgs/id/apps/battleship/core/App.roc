import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import hash.Blake3
import kit.Panel
import primitives.Cohort
import hidden.HiddenView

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
##   during setup returns p2 to a human. Without `cpu`, the two-player
##   flow is unchanged.
##
## Arcade layer: every view carries GOAL, DANGER and SCORE lines plus a
## state-aware `Buttons:` row whose labels are exactly the commands to
## type (the suggested `fire` cell is worked out only from the shooter's
## own shot outcomes, never from hidden cells). Winning a cpu game and
## typing `next` banks the match score and raises the level: from level
## 2 the CPU hunts by neighbour density, and from level 3 it also opens
## with a salvo of level-2 shots (capped at 4) before p1 fires. Losing
## and typing `next` retries the same level with a fresh CPU seed; in
## two-player games `next` raises the level and swaps who fires first.
## `reset` keeps both placed fleets (uncommitted) and advances the CPU
## seed, so a revealed fleet can never be farmed again; resetting a
## cpu game in play is a forfeit and records a loss. Match score and an
## S-F grade are derived from hits, sunk ships, misses and survival.
## Junk input (wrong arity, non-numeric seeds) is a loud ERROR and
## changes nothing but the message. Restored snapshots are validated
## against the board rules, so a forged winner, reveal, layout or shot
## list is rejected instead of trusted.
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
    level : U64,
    wins : U64,
    losses : U64,
    banked : U64,
    seed : U64,
    starter : U64,
    difficulty : Str,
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
init = |seed| {
    seats: List.map(seat_names, blank_seat),
    viewer: "p1",
    phase: "setup",
    turn: 0,
    winner: "",
    revealed: Bool.False,
    journal: [],
    steps: 0,
    last_msg: if seed == 0 { "READY battleship viewer=p1 phase=setup" } else { "READY battleship viewer=p1 phase=setup seed=${U64.to_str(seed % 1000000007)}" },
    cpu: Bool.False,
    cpu_seed: 0,
    level: 1,
    wins: 0,
    losses: 0,
    banked: 0,
    seed: seed % 1000000007,
    starter: 0,
    difficulty: "normal",
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |model, _pid, raw_ev| {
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
        "reveal" => handle_reveal(model, cmd.args)
        "reset" => handle_reset(model, cmd.args)
        "next" => handle_next(model, cmd.args)
        "clear" => handle_clear(model, cmd.args)
        "help" => if List.is_empty(cmd.args) { { ..model, last_msg: help_text } } else { { ..model, last_msg: "ERROR: usage help" } }
        "quit" => if List.is_empty(cmd.args) { { ..model, last_msg: "BYE battleship" } } else { { ..model, last_msg: "ERROR: usage quit" } }
        _ => { ..model, last_msg: "ERROR: unknown_command ${cmd.command} (try help)" }
    }
    # Junk input is loud and free: an ERROR changes only the message,
    # never the board, the score or even the step counter.
    if cmd.command == "" or Str.starts_with(next.last_msg, "ERROR") {
        next
    } else {
        { ..next, steps: next.steps + 1 }
    }
}

help_text : Str
help_text = "GOAL: sink all 17 enemy cells before yours sink. COMMANDS: cpu [seed]|solo [seed]|cpu off | as p1|p2|spectator | place <ship> <A1..J10> h|v | auto [seed] | clear | ready <salt> | fire <A1..J10> | reveal | next | reset | quit. Ships: carrier 5, battleship 4, cruiser 3, submarine 3, destroyer 2. Win a cpu game then next to bank score and level up"

handle_as : Model, List(Str) -> Model
handle_as = |model, args| {
    who = arg(args, 0)
    if List.len(args) != 1 {
        { ..model, last_msg: "ERROR: usage as p1|p2|spectator" }
    } else if who == "p2" and model.cpu {
        { ..model, last_msg: "ERROR: cpu_seat p2 is the CPU" }
    } else if who == "p1" or who == "p2" or who == "spectator" {
        { ..model, viewer: who, last_msg: "VIEWER ${who}" }
    } else {
        { ..model, last_msg: "ERROR: invalid_viewer use as p1|p2|spectator" }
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
handle_place = |model, args| if List.len(args) != 3 {
    { ..model, last_msg: "ERROR: usage place <ship> <A1..J10> h|v" }
} else {
    match setup_seat(model) {
        Err(reason) => { ..model, last_msg: "ERROR: ${reason}" }
        Ok(seat) =>
            match find_spec(arg(args, 0)) {
                Err(_) => { ..model, last_msg: "ERROR: unknown_ship" }
                Ok(spec) =>
                    match parse_coord(arg(args, 1)) {
                        Err(_) => { ..model, last_msg: "ERROR: invalid_coord" }
                        Ok(start) => {
                            dir = lower(arg(args, 2))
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
}

handle_auto : Model, List(Str) -> Model
handle_auto = |model, args| if List.len(args) > 1 {
    { ..model, last_msg: "ERROR: usage auto [seed]" }
} else {
    match setup_seat(model) {
        Err(reason) => { ..model, last_msg: "ERROR: ${reason}" }
        Ok(seat) =>
            match auto_seed_arg(model, args) {
                Err(_) => { ..model, last_msg: "ERROR: invalid_seed use auto [0-999999999]" }
                Ok(seed) => {
                    placed = auto_fleet(seat, seed)
                    { ..put_seat(model, placed), last_msg: "AUTO ${seat.name} seed=${U64.to_str(seed)} ships=${U64.to_str(List.len(placed.ships))}/5" }
                }
            }
    }
}

## An explicit seed must be plain digits; no seed re-rolls from the
## game seed, level and step count, so pressing auto again differs.
auto_seed_arg : Model, List(Str) -> Try(U64, [Invalid])
auto_seed_arg = |model, args| if List.is_empty(args) { Ok(auto_seed_for(model)) } else { parse_seed(arg(args, 0)) }

auto_seed_for : Model -> U64
auto_seed_for = |model| ((if model.seed == 0 { 3 } else { model.seed }) + model.steps + (model.level - 1) * 100) % 1000000000

cpu_seed_for : Model -> U64
cpu_seed_for = |model| if model.seed == 0 { 1 } else { model.seed % 1000000000 }

parse_seed : Str -> Try(U64, [Invalid])
parse_seed = |text| {
    bytes = Str.to_utf8(text)
    parsed = digits(bytes, 0, List.len(bytes))
    if List.len(bytes) >= 1 and List.len(bytes) <= 9 and parsed.ok { Ok(parsed.value) } else { Err(Invalid) }
}

handle_clear : Model, List(Str) -> Model
handle_clear = |model, args| if !(List.is_empty(args)) {
    { ..model, last_msg: "ERROR: usage clear" }
} else {
    match setup_seat(model) {
        Err(reason) => { ..model, last_msg: "ERROR: ${reason}" }
        Ok(seat) => { ..put_seat(model, { ..seat, ships: [] }), last_msg: "CLEARED ${seat.name} ships=0/5" }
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
handle_ready = |model, args| if List.len(args) != 1 {
    { ..model, last_msg: "ERROR: usage ready <salt>" }
} else {
    match setup_seat(model) {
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
                    first = List.get(seat_names, result.model.starter) ?? "p1"
                    { ..result.model, last_msg: "READY ${seat.name} commit=${short_commit(result.commit)} PLAY ${first} fires first${opening_note(result.model)}" }
                } else {
                    { ..result.model, last_msg: "READY ${seat.name} commit=${short_commit(result.commit)} waiting for the other seat" }
                }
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
        started = { ..logged, phase: "play", turn: logged.starter }
        { model: cpu_opening(started, opening_salvo(started)), commit: commit }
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
    if List.len(args) > 1 {
        { ..model, last_msg: "ERROR: usage cpu [seed]|cpu off" }
    } else if arg(args, 0) == "off" {
        handle_cpu_off(model)
    } else if model.cpu {
        { ..model, last_msg: "ERROR: cpu_already_on" }
    } else if model.phase != "setup" {
        { ..model, last_msg: "ERROR: not_setup" }
    } else if seat_at(model, 1).commit != "" {
        { ..model, last_msg: "ERROR: already_ready" }
    } else {
        match cpu_seed_arg(model, args) {
            Err(_) => { ..model, last_msg: "ERROR: invalid_seed use cpu [0-999999999]|cpu off" }
            Ok(seed) => {
                placed = auto_fleet({ ..seat_at(model, 1), ships: [], shots: [], salt: "", commit: "" }, seed)
                result = apply_commit({ ..model, cpu: Bool.True, cpu_seed: seed, viewer: "p1", starter: 0 }, placed, "cpu-salt-${U64.to_str(seed)}")
                if result.model.phase == "play" {
                    { ..result.model, last_msg: "CPU READY commit=${short_commit(result.commit)} level=${U64.to_str(model.level)} PLAY p1 fires first${opening_note(result.model)}" }
                } else {
                    { ..result.model, last_msg: "CPU READY commit=${short_commit(result.commit)} level=${U64.to_str(model.level)} place your fleet, then ready <salt>" }
                }
            }
        }
    }
}

cpu_seed_arg : Model, List(Str) -> Try(U64, [Invalid])
cpu_seed_arg = |model, args| if List.is_empty(args) { Ok(cpu_seed_for(model)) } else { parse_seed(arg(args, 0)) }

## From level 3 the CPU opens with a salvo before p1's first shot.
opening_salvo : Model -> U64
opening_salvo = |model| if model.cpu and model.level >= 3 {
    if model.level - 2 > 4 { 4 } else { model.level - 2 }
} else {
    0
}

cpu_opening : Model, U64 -> Model
cpu_opening = |model, shots_left| if shots_left == 0 {
    model
} else {
    result = apply_shot(model, 1, cpu_choose(model))
    cpu_opening({ ..result.model, turn: 0 }, shots_left - 1)
}

opening_note : Model -> Str
opening_note = |model| if model.cpu and model.phase == "play" and List.is_empty(seat_at(model, 0).shots) and !(List.is_empty(seat_at(model, 1).shots)) {
    " CPU OPENING shots=${U64.to_str(List.len(seat_at(model, 1).shots))} hits=${U64.to_str(hits_count(seat_at(model, 1), seat_at(model, 0)))}"
} else {
    ""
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
    if List.len(args) != 1 {
        { ..model, last_msg: "ERROR: usage fire <A1..J10>" }
    } else if model.phase != "play" {
        { ..model, last_msg: "ERROR: not_playing" }
    } else if model.viewer != shooter_name {
        { ..model, last_msg: "ERROR: not_your_turn ${shooter_name} to fire" }
    } else {
        match parse_coord(arg(args, 0)) {
            Err(_) => { ..model, last_msg: "ERROR: invalid_coord" }
            Ok(cell) => {
                shooter = seat_at(model, model.turn)
                if List.contains(shooter.shots, cell) {
                    { ..model, last_msg: "ERROR: already_fired ${fmt_coord(cell)}" }
                } else {
                    result = apply_shot(model, model.turn, cell)
                    if result.won {
                        { ..result.model, last_msg: "${upper(result.outcome)} ${fmt_coord(cell)} WIN ${shooter.name} score=${U64.to_str(points_for(result.model, model.turn))} grade=${grade_for(result.model, model.turn)}" }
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
        counted = if logged.cpu and shooter.name == "p1" {
            { ..logged, wins: logged.wins + 1 }
        } else if logged.cpu {
            { ..logged, losses: logged.losses + 1 }
        } else {
            logged
        }
        { model: { ..counted, phase: "over", winner: shooter.name }, outcome: outcome, won: Bool.True }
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
        { ..result.model, last_msg: "${base} WIN p2 score=${U64.to_str(points_for(result.model, 0))} grade=${grade_for(result.model, 0)}" }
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
        parity = List.keep_if(RocList.indices(cell_count), |cell| !List.contains(cpu.shots, cell) and (cell / side + cell % side) % 2 == 0)
        unknown = List.keep_if(RocList.indices(cell_count), |cell| !List.contains(cpu.shots, cell))
        pool = if model.level >= 2 and !(List.is_empty(parity)) {
            # Level 2+ hunts the parity cells with the most unknown
            # neighbours, where a ship is likeliest to be hiding.
            best = List.fold(parity, 0, |acc, cell| {
                score = List.count_if(neighbour_cells(cell), |n| !List.contains(cpu.shots, n))
                if score > acc { score } else { acc }
            })
            List.keep_if(parity, |cell| List.count_if(neighbour_cells(cell), |n| !List.contains(cpu.shots, n)) == best)
        } else if List.is_empty(parity) {
            unknown
        } else {
            parity
        }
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
    horiz = if col + 1 < side and List.contains(open_cells, cell + 1) {
        List.concat(if col > 0 { [cell - 1] } else { [] }, if col + 2 < side { [cell + 2] } else { [] })
    } else {
        []
    }
    vert = if row + 1 < side and List.contains(open_cells, cell + side) {
        List.concat(if row > 0 { [cell - side] } else { [] }, if row + 2 < side { [cell + 2 * side] } else { [] })
    } else {
        []
    }
    List.concat(List.concat(acc, horiz), vert)
})

## On-board candidates the shooter has not tried yet, de-duplicated in order.
fresh_cells : List(U64), List(U64) -> List(U64)
fresh_cells = |candidates, shots| List.fold(candidates, [], |acc, cell| {
    if cell < cell_count and !List.contains(shots, cell) and !List.contains(acc, cell) {
        List.append(acc, cell)
    } else {
        acc
    }
})

handle_reveal : Model, List(Str) -> Model
handle_reveal = |model, args| {
    if !(List.is_empty(args)) {
        { ..model, last_msg: "ERROR: usage reveal" }
    } else if model.phase != "over" {
        { ..model, last_msg: "ERROR: not_over" }
    } else if model.revealed {
        { ..model, last_msg: "NOTICE: already revealed" }
    } else {
        checks = List.map(model.seats, |s| {
            ok = HiddenView.legacy_battleship_verify(s.commit, s.salt, layout_string(s), Blake3.hash_bytes)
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

## Reset keeps both placed fleets (shots, salts and commitments cleared)
## so setup work is never wiped, and advances the CPU seed so a fleet
## that has been seen can never be farmed again. Resetting a cpu game
## in play is a forfeit: the loss is recorded, so it cannot dodge one.
## An unbanked win score is lost on reset; `next` is how it is banked.
handle_reset : Model, List(Str) -> Model
handle_reset = |model, args| {
    if !(List.is_empty(args)) {
        { ..model, last_msg: "ERROR: usage reset" }
    } else {
        forfeit = model.phase == "play"
        kept = List.map(model.seats, |seat| { ..seat, shots: [], salt: "", commit: "" })
        fresh = {
            ..model,
            seats: kept,
            phase: "setup",
            turn: model.starter,
            winner: "",
            revealed: Bool.False,
            journal: [],
            losses: if model.cpu and forfeit { model.losses + 1 } else { model.losses },
            viewer: if model.cpu { "p1" } else { model.viewer },
        }
        if model.cpu {
            seed = (model.cpu_seed + 1) % 1000000007
            placed = auto_fleet(blank_seat("p2"), seed)
            result = apply_commit({ ..fresh, cpu_seed: seed, starter: 0, turn: 0 }, placed, "cpu-salt-${U64.to_str(seed)}")
            note = if forfeit { "FORFEIT loss recorded " } else { "" }
            { ..result.model, last_msg: "RESET battleship ${note}CPU READY commit=${short_commit(result.commit)} level=${U64.to_str(model.level)} your fleet kept" }
        } else {
            note = if forfeit { " FORFEIT game abandoned" } else { "" }
            { ..fresh, last_msg: "RESET battleship${note} fleets kept" }
        }
    }
}

## Next is the escalating step after a finished game. A cpu win banks
## the match score and raises the level (denser CPU hunting from level
## 2, an opening salvo from level 3); a cpu loss retries the level with
## a fresh CPU seed. Two-player next raises the level and swaps who
## fires first. Fleets are kept either way; both seats ready again.
handle_next : Model, List(Str) -> Model
handle_next = |model, args| {
    if !(List.is_empty(args)) {
        { ..model, last_msg: "ERROR: usage next" }
    } else if model.phase != "over" {
        { ..model, last_msg: "ERROR: not_over next needs a finished game" }
    } else if model.cpu {
        won = model.winner == "p1"
        level = if won and model.level < 9 { model.level + 1 } else { model.level }
        banked = if won { model.banked + points_for(model, 0) } else { model.banked }
        seed = (model.cpu_seed + 1) % 1000000007
        kept_p1 = { ..seat_at(model, 0), shots: [], salt: "", commit: "" }
        fresh = {
            ..model,
            seats: [kept_p1, blank_seat("p2")],
            viewer: "p1",
            phase: "setup",
            turn: 0,
            winner: "",
            revealed: Bool.False,
            journal: [],
            level: level,
            banked: banked,
            cpu_seed: seed,
            starter: 0,
        }
        placed = auto_fleet(blank_seat("p2"), seed)
        result = apply_commit(fresh, placed, "cpu-salt-${U64.to_str(seed)}")
        { ..result.model, last_msg: "NEXT level=${U64.to_str(level)} banked=${U64.to_str(banked)} CPU READY commit=${short_commit(result.commit)} your fleet kept, ready to start" }
    } else {
        level = if model.level < 9 { model.level + 1 } else { model.level }
        starter = 1 - model.starter
        kept = List.map(model.seats, |seat| { ..seat, shots: [], salt: "", commit: "" })
        {
            ..model,
            seats: kept,
            viewer: List.get(seat_names, starter) ?? "p1",
            phase: "setup",
            turn: starter,
            winner: "",
            revealed: Bool.False,
            journal: [],
            level: level,
            starter: starter,
            last_msg: "NEXT level=${U64.to_str(level)} starter=${starter_name(starter)} fleets kept, both ready again",
        }
    }
}

# --- Board rules -----------------------------------------------------------

find_spec : Str -> Try(Spec, [NotFound])
find_spec = |word| List.find_first(fleet, |s| s.name == lower(word) or lower(s.code) == lower(word))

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
overlaps = |seat, code, cells| List.any(seat.ships, |ship| ship.code != code and List.any(ship.cells, |c| List.contains(cells, c)))

## Place or replace a ship, keeping the fleet in its fixed order.
put_ship : Seat, Ship -> Seat
put_ship = |seat, ship| {
    others = List.keep_if(seat.ships, |s| s.code != ship.code)
    combined = List.append(others, ship)
    ordered = keep_oks(fleet, |spec| List.find_first(combined, |s| s.code == spec.code))
    { ..seat, ships: ordered }
}

ship_at : Seat, U64 -> Try(Ship, [NotFound])
ship_at = |seat, cell| List.find_first(seat.ships, |ship| List.contains(ship.cells, cell))

ship_sunk : Ship, List(U64) -> Bool
ship_sunk = |ship, shots| List.all(ship.cells, |c| List.contains(shots, c))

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
commitment = |salt, layout_text| HiddenView.legacy_battleship_commit(salt, layout_text, Blake3.hash_bytes) ?? ""

valid_salt : Str -> Bool
valid_salt = HiddenView.legacy_battleship_valid_salt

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
        shot = List.contains(incoming, cell)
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
    columns = RocList.indices(side)
    # Visibility is determined only by public shot coordinates or the
    # verified reveal state, never by the presence of a hidden ship.
    mask = List.map(columns, |col| show_all or List.contains(shots, row * side + col))
    values = List.map(columns, |col| {
        cell = row * side + col
        shot = List.contains(shots, cell)
        match ship_at(target, cell) {
            Ok(ship) =>
                if shot and ship_sunk(ship, shots) {
                    ship.code
                } else if shot {
                    "X"
                } else {
                    lower(ship.code)
                }
            Err(_) => if shot { "o" } else { "." }
        }
    })
    slots = List.get(HiddenView.by_card_visibility(0, [mask], [values]), 0) ?? []
    cells = List.map(slots, |slot| match slot {
        FaceUp(value) => value
        FaceDown => "."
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
    "BATTLESHIP viewer=${model.viewer} phase=${model.phase} ${state} shots=${U64.to_str(List.len(p1.shots))}/${U64.to_str(List.len(p2.shots))}${cpu_part} level=${U64.to_str(model.level)} points=p1:${U64.to_str(points_for(model, 0))} p2:${U64.to_str(points_for(model, 1))}"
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

# --- Scoring ---------------------------------------------------------------

sunk_count : Seat, Seat -> U64
sunk_count = |shooter, target| List.count_if(target.ships, |ship| ship_sunk(ship, shooter.shots))

afloat_count : Seat, List(U64) -> U64
afloat_count = |seat, incoming| List.count_if(seat.ships, |ship| !ship_sunk(ship, incoming))

## Match points from outcomes both sides already know: hits, sunk ships
## and (for the winner) ships still afloat plus the level bonus, minus
## a small miss penalty. Nothing hidden is consulted.
points_for : Model, U64 -> U64
points_for = |model, idx| {
    seat = seat_at(model, idx)
    other = seat_at(model, 1 - idx)
    hits = hits_count(seat, other)
    misses = List.len(seat.shots) - hits
    win_bonus = if model.phase == "over" and model.winner == seat.name {
        afloat_count(seat, other.shots) * 150 + (model.level - 1) * 200
    } else {
        0
    }
    gains = hits * 100 + sunk_count(seat, other) * 250 + win_bonus
    if gains > misses * 15 { gains - misses * 15 } else { 0 }
}

## S-F grade. A winner is graded on shot efficiency and surviving
## cells; a loser can reach at most D, by how close the fleet came to
## sinking. Mid-game the grade is a projection from accuracy so far.
grade_for : Model, U64 -> Str
grade_for = |model, idx| {
    seat = seat_at(model, idx)
    other = seat_at(model, 1 - idx)
    hits = hits_count(seat, other)
    shots = List.len(seat.shots)
    if model.phase == "over" and model.winner == seat.name {
        efficiency = if shots == 0 { 0 } else { 1020 / shots }
        survival = (17 - hits_count(other, seat)) * 40 / 17
        grade_band(efficiency + survival)
    } else if model.phase == "over" {
        if hits >= 14 { "D" } else if hits >= 10 { "E" } else { "F" }
    } else if shots == 0 {
        "-"
    } else {
        accuracy = hits * 100 / shots
        if accuracy >= 60 { "S" } else if accuracy >= 50 { "A" } else if accuracy >= 40 { "B" } else if accuracy >= 30 { "C" } else if accuracy >= 20 { "D" } else if accuracy >= 10 { "E" } else { "F" }
    }
}

grade_band : U64 -> Str
grade_band = |score| if score >= 85 { "S" } else if score >= 70 { "A" } else if score >= 55 { "B" } else if score >= 40 { "C" } else if score >= 25 { "D" } else if score >= 10 { "E" } else { "F" }

# --- Goal, danger, buttons -------------------------------------------------

## The shot a button suggests, worked out only from the shooter's own
## outcomes: finish unsunk hits first, then hunt the checkerboard.
suggested_cell : Model, U64 -> U64
suggested_cell = |model, idx| {
    shooter = seat_at(model, idx)
    target = seat_at(model, 1 - idx)
    open_cells = open_hits(target, shooter.shots)
    neighbours = List.fold(open_cells, [], |acc, cell| List.concat(acc, neighbour_cells(cell)))
    targeted = fresh_cells(List.concat(line_extensions(open_cells), neighbours), shooter.shots)
    parity = first_cell(shooter.shots, |cell| !List.contains(shooter.shots, cell) and (cell / side + cell % side) % 2 == 0)
    sweep = first_cell(shooter.shots, |cell| !List.contains(shooter.shots, cell))
    if !(List.is_empty(targeted)) {
        List.get(targeted, 0) ?? sweep
    } else if parity < cell_count {
        parity
    } else {
        sweep
    }
}

first_cell : List(U64), (U64 -> Bool) -> U64
first_cell = |_shots, pred| List.fold(RocList.indices(cell_count), cell_count, |acc, cell| {
    if acc != cell_count { acc } else if pred(cell) { cell } else { acc }
})

## State-aware buttons: every label is exactly a command to type, and
## every button is valid in the state it is offered in.
buttons : Model -> List(Str)
buttons = |model| match model.phase {
    "setup" => setup_buttons(model)
    "play" => play_buttons(model)
    _ => List.concat(["next"], List.concat(if model.revealed { [] } else { ["reveal"] }, List.concat(if model.cpu { [] } else { ["as p1", "as p2"] }, ["reset"])))
}

setup_buttons : Model -> List(Str)
setup_buttons = |model| match find_seat(model, model.viewer) {
    Err(_) => List.concat(["as p1"], List.concat(if model.cpu { [] } else { ["as p2"] }, ["reset"]))
    Ok(seat) => {
        main = if seat.commit != "" {
            []
        } else if List.len(seat.ships) < List.len(fleet) {
            ["auto ${U64.to_str(auto_seed_for(model))}"]
        } else {
            ["ready salt-one-11", "auto ${U64.to_str(auto_seed_for(model))}"]
        }
        cpu_btn = if !model.cpu and model.viewer == "p1" and seat_at(model, 1).commit == "" { ["cpu ${U64.to_str(cpu_seed_for(model))}"] } else { [] }
        clear_btn = if seat.commit == "" and !(List.is_empty(seat.ships)) { ["clear"] } else { [] }
        switch = if model.cpu { ["as spectator"] } else { ["as ${opponent_of(model, model.viewer).name}", "as spectator"] }
        List.concat(List.concat(cpu_btn, main), List.concat(clear_btn, List.concat(switch, ["reset"])))
    }
}

play_buttons : Model -> List(Str)
play_buttons = |model| {
    shooter_name = List.get(seat_names, model.turn) ?? "p1"
    if model.viewer != shooter_name {
        ["as ${shooter_name}", "reset"]
    } else {
        suggested = suggested_cell(model, model.turn)
        sweep = first_cell(seat_at(model, model.turn).shots, |cell| !List.contains(seat_at(model, model.turn).shots, cell))
        fire_btns = if sweep != suggested and sweep < cell_count {
            ["fire ${fmt_coord(suggested)}", "fire ${fmt_coord(sweep)}"]
        } else {
            ["fire ${fmt_coord(suggested)}"]
        }
        switch = if model.cpu { [] } else { ["as ${opponent_of(model, model.viewer).name}"] }
        List.concat(fire_btns, List.concat(switch, ["reset"]))
    }
}

starter_name : U64 -> Str
starter_name = |idx| List.get(seat_names, idx) ?? "p1"

goal_line : Model -> Str
goal_line = |model| {
    p1 = seat_at(model, 0)
    p2 = seat_at(model, 1)
    next_level = if model.level < 9 { model.level + 1 } else { model.level }
    match model.phase {
        "setup" =>
            if model.cpu {
                "GOAL: place 5 ships and ready, then sink the cpu fleet (17 cells) at level ${U64.to_str(model.level)} before it sinks yours; win, then next to bank score and level up"
            } else {
                "GOAL: both seats place 5 ships and ready; first to sink all 17 enemy cells wins"
            }
        "play" =>
            if model.cpu {
                "GOAL: sink the cpu fleet, ${U64.to_str(17 - hits_count(p1, p2))} cells left at level ${U64.to_str(model.level)}; win, then next to bank score and level up"
            } else {
                "GOAL: ${starter_name(model.turn)} to fire; first to sink all 17 enemy cells wins (p1 needs ${U64.to_str(17 - hits_count(p1, p2))}, p2 needs ${U64.to_str(17 - hits_count(p2, p1))})"
            }
        _ =>
            if model.cpu and model.winner == "p1" and model.level < 9 {
                "GOAL: you win; reveal to verify the commitments, next to bank ${U64.to_str(points_for(model, 0))} points and start level ${U64.to_str(model.level + 1)}, or reset to replay level ${U64.to_str(model.level)} unbanked"
            } else if model.cpu {
                "GOAL: cpu wins; reveal to verify the commitments, next to retry level ${U64.to_str(model.level)} with a fresh cpu fleet, or reset"
            } else {
                "GOAL: ${model.winner} wins; reveal to verify the commitments, next for level ${U64.to_str(next_level)} with the other seat firing first, or reset"
            }
    }
}

danger_line : Model -> Str
danger_line = |model| {
    p1 = seat_at(model, 0)
    p2 = seat_at(model, 1)
    match find_seat(model, model.viewer) {
        Ok(seat) => {
            other = opponent_of(model, model.viewer)
            other_label = if model.cpu and other.name == "p2" { "cpu" } else { other.name }
            if model.phase == "setup" {
                "DANGER: none yet, no shots fired; your fleet is ${U64.to_str(List.len(seat.ships))}/5 ships placed"
            } else {
                "DANGER: ${other_label} has hit ${U64.to_str(hits_count(other, seat))}/17 of your cells, ${U64.to_str(afloat_count(seat, other.shots))}/5 of your ships afloat"
            }
        }
        Err(_) => {
            p2_label = if model.cpu { "cpu" } else { "p2" }
            "DANGER: p1 has hit ${U64.to_str(hits_count(p1, p2))}/17 cells, ${p2_label} has hit ${U64.to_str(hits_count(p2, p1))}/17 cells"
        }
    }
}

score_line : Model -> Str
score_line = |model| {
    kind = if model.phase == "over" { "final" } else { "projected" }
    if model.cpu {
        "SCORE: points=${U64.to_str(points_for(model, 0))} grade=${grade_for(model, 0)} (${kind}) level=${U64.to_str(model.level)} wins=${U64.to_str(model.wins)} losses=${U64.to_str(model.losses)} banked=${U64.to_str(model.banked)}"
    } else {
        "SCORE: p1 points=${U64.to_str(points_for(model, 0))} grade=${grade_for(model, 0)} p2 points=${U64.to_str(points_for(model, 1))} grade=${grade_for(model, 1)} (${kind}) level=${U64.to_str(model.level)}"
    }
}

hud_lines : Model -> List(Str)
hud_lines = |model| [goal_line(model), danger_line(model), score_line(model), "Buttons: ${Str.join_with(buttons(model), " | ")}"]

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
            Ui.panel("Goal and controls", [Ui.list("unordered", List.map(hud_lines(model), Ui.item_text))]),
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("battleship", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]),
    ])
    actions = List.fold(buttons(model), { n: 0, items: [] }, |acc, cmd| {
        { n: acc.n + 1, items: List.append(acc.items, Ui.action("b${U64.to_str(acc.n)}", cmd, cmd)) }
    })
    Ui.render_json(Ui.doc("Battleship", root, actions.items))
}

stdio_view : Model -> Str
stdio_view = |model| Str.join_with(List.concat([Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)], hud_lines(model)), "\n")

# --- Records, snapshot, restore --------------------------------------------

## Records never carry a hidden placement: only commitments, shots and the
## journal, until the reveal adds the layouts to the journal.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"points\":", d, "")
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
id_raw_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("battleship") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "winner", value: RocJson.String(model.winner) },
    { key: "commits", value: RocJson.Array(List.map(model.seats, |s| RocJson.String(s.commit))) },
    { key: "shots", value: RocJson.Array(List.map(model.seats, |s| RocJson.Number(U64.to_str(List.len(s.shots))))) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "level", value: RocJson.Number(U64.to_str(model.level)) },
    { key: "points", value: RocJson.Number(U64.to_str(points_for(model, 0))) },
    { key: "grade", value: RocJson.String(grade_for(model, 0)) },
    { key: "wins", value: RocJson.Number(U64.to_str(model.wins)) },
    { key: "losses", value: RocJson.Number(U64.to_str(model.losses)) },
    { key: "banked", value: RocJson.Number(U64.to_str(model.banked)) },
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
id_raw_snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("BSHIP1") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.Number(U64.to_str(model.turn)) },
    { key: "winner", value: RocJson.String(model.winner) },
    { key: "revealed", value: RocJson.Bool(model.revealed) },
    { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "cpu_seed", value: RocJson.Number(U64.to_str(model.cpu_seed)) },
    { key: "level", value: RocJson.Number(U64.to_str(model.level)) },
    { key: "wins", value: RocJson.Number(U64.to_str(model.wins)) },
    { key: "losses", value: RocJson.Number(U64.to_str(model.losses)) },
    { key: "banked", value: RocJson.Number(U64.to_str(model.banked)) },
    { key: "seed", value: RocJson.Number(U64.to_str(model.seed)) },
    { key: "starter", value: RocJson.Number(U64.to_str(model.starter)) },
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

## Snapshots are validated against the board rules before they are
## trusted: layouts must be legal fleets, a commitment must recompute
## from its salt and layout, shot counts must match the phase, turn
## and starter, and a winner or reveal must be earned by the shots.
## Anything forged restores as a fresh game with a loud ERROR instead
## of a free win, an early reveal or an inflated level. Legacy BSHIP1
## snapshots without the campaign fields restore at level 1.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| match RocJson.decode(raw) {
    Err(_) => invalid_snapshot
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "BSHIP1" {
            invalid_snapshot
        } else {
            seats = List.map(json_array_or(obj, "seats"), restore_seat)
            names = List.map(seats, |s| s.name)
            phase = RocJson.get_string_or(obj, "phase", "setup")
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            cpu = RocJson.get_bool_or(obj, "cpu", Bool.False)
            if names != seat_names or !(List.any(["setup", "play", "over"], |p| p == phase)) {
                invalid_snapshot
            } else {
                candidate = {
                    seats: seats,
                    viewer: if cpu and viewer == "p2" { "p1" } else if viewer == "p1" or viewer == "p2" or viewer == "spectator" { viewer } else { "p1" },
                    phase: phase,
                    # A cpu turn is transient (the reply is immediate), so a
                    # restored cpu game in play is always p1 to fire.
                    turn: if cpu and phase == "play" { 0 } else if RocJson.get_digits_u64_or(obj, "turn", 19, 0) == 1 { 1 } else { 0 },
                    winner: RocJson.get_string_or(obj, "winner", ""),
                    revealed: RocJson.get_bool_or(obj, "revealed", Bool.False),
                    journal: List.map(json_array_or(obj, "journal"), |v| Line.format_line(json_as_str(v))),
                    steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                    cpu: cpu,
                    cpu_seed: RocJson.get_digits_u64_or(obj, "cpu_seed", 19, 0),
                    level: RocJson.get_digits_u64_or(obj, "level", 19, 1),
                    wins: RocJson.get_digits_u64_or(obj, "wins", 19, 0),
                    losses: RocJson.get_digits_u64_or(obj, "losses", 19, 0),
                    banked: RocJson.get_digits_u64_or(obj, "banked", 19, 0),
                    seed: RocJson.get_digits_u64_or(obj, "seed", 19, 0),
                    starter: RocJson.get_digits_u64_or(obj, "starter", 19, 0),
                    last_msg: Line.format_line(RocJson.get_string_or(obj, "last_msg", "READY battleship")),
                    difficulty: "normal",
                }
                if valid_restored(candidate) { candidate } else { invalid_snapshot }
            }
        }
}

invalid_snapshot : Model
invalid_snapshot = { ..init(0), last_msg: "ERROR: invalid_snapshot restored a fresh game" }

valid_restored : Model -> Bool
valid_restored = |model| {
    p1 = seat_at(model, 0)
    p2 = seat_at(model, 1)
    campaign_ok = model.level >= 1 and model.level <= 9 and model.starter <= 1 and model.wins <= 100000 and model.losses <= 100000 and model.banked <= 100000000 and model.steps <= 1000000 and model.seed <= 1000000007 and model.cpu_seed <= 1000000007 and List.len(model.journal) <= 300 and (!model.cpu or model.starter == 0)
    seats_ok = List.all(model.seats, valid_seat)
    both_committed = p1.commit != "" and p2.commit != ""
    sunk_p1 = fleet_sunk(p1, p2.shots)
    sunk_p2 = fleet_sunk(p2, p1.shots)
    salvo = opening_salvo(model)
    first_shots = List.len(seat_at(model, model.starter).shots)
    second_shots = List.len(seat_at(model, 1 - model.starter).shots)
    phase_ok = match model.phase {
        "setup" =>
            List.is_empty(p1.shots) and List.is_empty(p2.shots) and model.winner == "" and !model.revealed and !both_committed and model.turn == model.starter and (!model.cpu or (p2.commit != "" and p1.commit == ""))
        "play" =>
            both_committed and model.winner == "" and !model.revealed and !sunk_p1 and !sunk_p2 and (if model.cpu {
                model.turn == 0 and List.len(p2.shots) == List.len(p1.shots) + salvo
            } else {
                (model.turn == model.starter and first_shots == second_shots) or (model.turn != model.starter and first_shots == second_shots + 1)
            })
        _ =>
            both_committed and (sunk_p1 != sunk_p2) and model.winner == (if sunk_p2 { "p1" } else { "p2" }) and model.turn == (if sunk_p2 { 0 } else { 1 }) and (if model.cpu {
                if sunk_p2 { List.len(p2.shots) + 1 == List.len(p1.shots) + salvo } else { List.len(p2.shots) == List.len(p1.shots) + salvo }
            } else if model.winner == (List.get(seat_names, model.starter) ?? "p1") {
                first_shots == second_shots + 1
            } else {
                first_shots == second_shots
            })
    }
    campaign_ok and seats_ok and phase_ok
}

## One seat as the game itself could have produced it: legal ships, no
## overlaps or repeats, and either uncommitted or committed to exactly
## this layout under a valid salt.
valid_seat : Seat -> Bool
valid_seat = |seat| {
    cells = List.fold(seat.ships, [], |acc, ship| List.concat(acc, ship.cells))
    codes_ok = List.all(seat.ships, |ship| List.count_if(seat.ships, |other| other.code == ship.code) == 1)
    commit_ok = if seat.commit == "" {
        seat.salt == ""
    } else {
        List.len(seat.ships) == List.len(fleet) and HiddenView.legacy_battleship_verify(seat.commit, seat.salt, layout_string(seat), Blake3.hash_bytes)
    }
    codes_ok and List.all(seat.ships, valid_ship) and unique_cells(cells) and unique_cells(seat.shots) and List.all(seat.shots, |c| c < cell_count) and commit_ok
}

valid_ship : Ship -> Bool
valid_ship = |ship| match List.find_first(fleet, |spec| spec.code == ship.code) {
    Err(_) => Bool.False
    Ok(spec) => {
        start = List.fold(ship.cells, cell_count, |acc, cell| if cell < acc { cell } else { acc })
        horiz = List.map(RocList.indices(spec.size), |i| start + i)
        vert = List.map(RocList.indices(spec.size), |i| start + i * side)
        List.len(ship.cells) == spec.size and unique_cells(ship.cells) and List.all(ship.cells, |c| c < cell_count) and ((start % side + spec.size <= side and List.all(horiz, |c| List.contains(ship.cells, c))) or (start / side + spec.size <= side and List.all(vert, |c| List.contains(ship.cells, c))))
    }
}

unique_cells : List(U64) -> Bool
unique_cells = |cells| List.all(RocList.indices(List.len(cells)), |i| List.count_if(cells, |c| c == (List.get(cells, i) ?? cell_count)) == 1)

restore_seat : RocJson -> Seat
restore_seat = |item| {
    shots_text = RocJson.get_string_or(item, "shots", "")
    shots = if shots_text == "" { [] } else { List.map(Str.split_on(shots_text, ","), |c| RocText.digits_u64_or(c, 19, cell_count)) }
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
expect Blake3.hash_bytes(Str.to_utf8("abc")) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
expect Blake3.hash_bytes([]) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
expect Blake3.hash_bytes(Str.to_utf8("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")) == "c19012cc2aaf0dc3d8e5c45a1b79114d2df42abb2a410bf54be09e891af06ff8"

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
    and p1.commit == Blake3.hash_bytes(Str.to_utf8("salt-one-11|C:0,1,2,3,4;B:20,21,22,23;R:40,41,42;S:60,61,62;D:80,81"))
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

# #26103: two distinct legal opponent placements with identical public
# shot history produce identical shooter and spectator projections. Turning
# on full disclosure deliberately widens the view and must distinguish them.
expect {
    alt_layout = ["as p2", "place carrier A1 v", "place battleship A4 v", "place cruiser A6 v", "place submarine A8 v", "place destroyer A10 v"]
    other = run(init(0), List.concat(List.concat(List.append(p1_layout, "ready salt-one-11"), alt_layout), ["ready salt-two-22"]))
    a = run(both_ready, ["as p1", "fire A1"])
    b = run(other, ["as p1", "fire A1"])
    a.last_msg == "HIT A1"
    and b.last_msg == "HIT A1"
    and layout_string(seat_at(a, 1)) != layout_string(seat_at(b, 1))
    and projection(a, "p1") == projection(b, "p1")
    and projection(a, "spectator") == projection(b, "spectator")
    and projection({ ..a, revealed: Bool.True }, "p1") != projection({ ..b, revealed: Bool.True }, "p1")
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
    and finished.last_msg == "SUNK DESTROYER B9 WIN p1 score=3700 grade=S"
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

# A malformed salt or empty commitment cannot verify as a historical
# opening, while valid committed snapshots remain byte-identical.
expect {
    p1 = seat_at(finished, 0)
    malformed = put_seat(finished, { ..p1, salt: "salt|one-11", commit: "" })
    run(malformed, ["reveal"]).last_msg == "REVEAL p1=mismatch p2=ok"
    and snapshot(restore(snapshot(both_ready))) == snapshot(both_ready)
}

# Auto placement is seeded, fills the fleet and never overlaps.
expect {
    m = run(init(0), ["auto 7"])
    cells = List.fold(seat_at(m, 0).ships, [], |acc, ship| List.concat(acc, ship.cells))
    m.last_msg == "AUTO p1 seed=7 ships=5/5"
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

# Reset keeps the viewer and both placed fleets, uncommitted.
expect {
    m = run(finished, ["as p2", "reset"])
    m.phase == "setup" and m.viewer == "p2" and m.last_msg == "RESET battleship fleets kept"
    and List.len(seat_at(m, 0).ships) == 5 and List.len(seat_at(m, 1).ships) == 5
    and seat_at(m, 0).commit == "" and List.is_empty(seat_at(m, 0).shots)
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
    misses = List.take_first(List.keep_if(RocList.indices(cell_count), |c| !List.contains(cpu_cells, c)), 20)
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
    and m.last_msg == "SUNK DESTROYER B9 WIN p1 score=3700 grade=S"
    and List.is_empty(seat_at(m, 1).shots)
}

# A cpu snapshot restores as a cpu game; reset in play forfeits (the
# loss is recorded), starts a fresh cpu game with the next seed, and
# keeps the human fleet ready to ready again.
expect {
    m = run(cpu_game, ["fire A1"])
    back = restore(snapshot(m))
    back.cpu and stdio_view(back) == stdio_view(m) and records(back) == records(m) and snapshot(back) == snapshot(m)
}
expect {
    m = run(cpu_game, ["reset"])
    m.cpu and m.cpu_seed == 8 and m.phase == "setup" and m.viewer == "p1" and m.losses == 1
    and seat_at(m, 1).commit != "" and List.len(seat_at(m, 0).ships) == 5
    and Str.starts_with(m.last_msg, "RESET battleship FORFEIT loss recorded CPU READY commit=")
    and run(m, ["ready salt-one-11"]).phase == "play"
    and run(m, ["auto 3", "ready salt-one-11"]).phase == "play"
}

# Two-player games carry no cpu state or status segment.
expect !both_ready.cpu and !Str.contains(status_line(both_ready), "mode=cpu")

# --- Arcade layer: buttons, score, levels, strict input -------------------

buttons_of : Model -> List(Str)
buttons_of = |model| {
    lines = Str.split_on(stdio_view(model), "\n")
    line = match List.find_first(lines, |l| Str.starts_with(l, "Buttons: ")) {
        Ok(found) => found
        Err(_) => ""
    }
    text = List.get(Str.split_on(line, "Buttons: "), 1) ?? ""
    if text == "" { [] } else { Str.split_on(text, " | ") }
}

## Press a button by its exact label, as the deck or text box would.
press : Model, Str -> Model
press = |model, label| if List.contains(buttons_of(model), label) {
    update(model, 1, label)
} else {
    { ..model, last_msg: "ERROR: no such button ${label}" }
}

press_fire : Model, U64 -> Model
press_fire = |model, idx| {
    fire_btns = List.keep_if(buttons_of(model), |b| Str.starts_with(b, "fire "))
    if List.is_empty(fire_btns) {
        model
    } else {
        label = List.get(fire_btns, idx) ?? (List.get(fire_btns, List.len(fire_btns) - 1) ?? "")
        press(model, label)
    }
}

## Button-only two-player duel: the strong seat presses the suggested
## fire button, the weak seat the sweep button, switching viewer with
## the as button. Fuel only guards the recursion.
button_duel : Model, U64, Bool -> Model
button_duel = |model, fuel, p1_strong| if model.phase == "over" or fuel == 0 {
    model
} else {
    shooter = List.get(seat_names, model.turn) ?? "p1"
    if model.viewer != shooter {
        button_duel(press(model, "as ${shooter}"), fuel - 1, p1_strong)
    } else {
        strong = (model.turn == 0) == p1_strong
        button_duel(press_fire(model, if strong { 0 } else { 1 }), fuel - 1, p1_strong)
    }
}

cpu_button_loop : Model, U64 -> Model
cpu_button_loop = |model, fuel| if model.phase == "over" or fuel == 0 {
    model
} else {
    cpu_button_loop(press_fire(model, 0), fuel - 1)
}

## The same fleets with seats swapped, for the button-only loss.
swapped_ready : Model
swapped_ready = run(init(0), ["as p1", "place carrier A1 v", "place battleship A3 v", "place cruiser A5 v", "place submarine A7 v", "place destroyer A9 v", "ready salt-one-11", "as p2", "place carrier A1 h", "place battleship C1 h", "place cruiser E1 h", "place submarine G1 h", "place destroyer I1 h", "ready salt-two-22"])

# Every view carries GOAL, DANGER, SCORE and a verbatim Buttons row,
# and the buttons are exactly the commands valid in that state.
expect {
    text = stdio_view(init(0))
    Str.contains(text, "GOAL:") and Str.contains(text, "DANGER:") and Str.contains(text, "SCORE:")
    and Str.contains(text, "Buttons: cpu 1 | auto 3 | as p2 | as spectator | reset")
    and Str.contains(view(init(0)), "Buttons:")
    and buttons_of(init(0)) == ["cpu 1", "auto 3", "as p2", "as spectator", "reset"]
}
expect buttons_of(run(both_ready, ["as p1"])) == ["fire A1", "as p2", "reset"]
expect buttons_of(finished) == ["next", "reveal", "as p1", "as p2", "reset"]
expect {
    m = run(cpu_game, ["fire A1"])
    Str.contains(stdio_view(m), "GOAL: sink the cpu fleet")
    and Str.contains(stdio_view(m), "DANGER: cpu has hit")
    and Str.contains(stdio_view(m), "Buttons: fire ")
}

# Junk is loud and changes nothing but the message, steps included.
expect {
    m = run(init(0), ["auto xyz"])
    Str.starts_with(m.last_msg, "ERROR: invalid_seed") and List.is_empty(seat_at(m, 0).ships) and m.steps == 0
}
expect run(both_ready, ["as p1", "fire A1 junk"]).last_msg == "ERROR: usage fire <A1..J10>"
expect run(init(0), ["cpu xyz"]).last_msg == "ERROR: invalid_seed use cpu [0-999999999]|cpu off"
expect run(init(0), ["reset junk"]).last_msg == "ERROR: usage reset"
expect run(init(0), ["place carrier A1"]).last_msg == "ERROR: usage place <ship> <A1..J10> h|v"
expect Str.contains(run(init(0), ["dance"]).last_msg, "try help")

# Button-only solo game: cpu, auto and ready buttons start play, then
# the suggested fire button plays it to completion, win or lose.
expect {
    m1 = press(init(0), "cpu 1")
    m2 = press(m1, List.get(buttons_of(m1), 0) ?? "")
    m3 = press(m2, "ready salt-one-11")
    m3.phase == "play" and cpu_button_loop(m3, 300).phase == "over"
}

# Button-only win and loss against the known fleets: suggested fire
# sinks the vertical fleet in 22 shots for an A; sweeping while the
# other seat plays suggested loses.
expect {
    m = button_duel(both_ready, 200, Bool.True)
    m.phase == "over" and m.winner == "p1" and List.len(seat_at(m, 0).shots) == 22
    and Str.contains(m.last_msg, "grade=A")
}
expect {
    m = button_duel(swapped_ready, 200, Bool.False)
    m.phase == "over" and m.winner == "p2"
}

# Score and grade: a perfect win is 3700 points and an S, the shut-out
# loser scores nothing and grades F, and accuracy projects mid-game.
expect points_for(finished, 0) == 3700 and grade_for(finished, 0) == "S"
expect points_for(finished, 1) == 0 and grade_for(finished, 1) == "F"
expect Str.contains(score_line(run(both_ready, ["as p1", "fire A1"])), "grade=") and Str.contains(score_line(run(both_ready, ["as p1", "fire A1"])), "(projected)")

# Next after a cpu win banks the score and raises the level, keeping
# the human fleet; next in play is refused.
expect {
    base = { ..both_ready, cpu: Bool.True, cpu_seed: 7 }
    seeded = put_seat(base, { ..seat_at(base, 0), shots: List.take_first(p2_cells, 16) })
    won = run(seeded, ["as p1", "fire B9"])
    m = run(won, ["next"])
    m.level == 2 and m.banked == 3700 and m.wins == 1 and m.phase == "setup"
    and seat_at(m, 1).commit != "" and List.len(seat_at(m, 0).ships) == 5
    and Str.starts_with(m.last_msg, "NEXT level=2 banked=3700")
    and run(m, ["ready salt-one-11"]).phase == "play"
    and run(cpu_game, ["next"]).last_msg == "ERROR: not_over next needs a finished game"
}

# Next after a cpu loss retries the same level with nothing banked.
expect {
    base = { ..both_ready, cpu: Bool.True, cpu_seed: 7 }
    seeded = put_seat(base, { ..seat_at(base, 1), shots: [0, 1, 2, 3, 4, 20, 21, 22, 23, 40, 41, 42, 60, 61, 62, 70, 80, 90] })
    lost = run(seeded, ["as p1", "fire A10"])
    m = run(lost, ["next"])
    lost.winner == "p2" and lost.losses == 1 and Str.contains(lost.last_msg, "WIN p2")
    and m.level == 1 and m.banked == 0 and m.phase == "setup" and seat_at(m, 1).commit != ""
}

# Level 2 CPU hunts dense parity cells; level 3 opens with a salvo
# before p1 fires, and that state restores cleanly.
expect {
    base = { ..both_ready, cpu: Bool.True, cpu_seed: 7, level: 2 }
    m = run(base, ["as p1", "fire A2"])
    cell = List.get(seat_at(m, 1).shots, 0) ?? cell_count
    List.len(seat_at(m, 1).shots) == 1 and (cell / side + cell % side) % 2 == 0
    and cell / side >= 1 and cell / side <= 8 and cell % side >= 1 and cell % side <= 8
}
expect {
    setup = { ..run(init(0), ["cpu 7", "auto 3"]), level: 3 }
    m = run(setup, ["ready salt-one-11"])
    back = restore(snapshot(m))
    m.phase == "play" and m.turn == 0 and List.len(seat_at(m, 1).shots) == 1
    and Str.contains(m.last_msg, "CPU OPENING shots=1")
    and back.phase == "play" and List.len(seat_at(back, 1).shots) == 1 and back.level == 3
}

# Two-player next swaps who fires first and keeps both fleets.
expect {
    m = run(finished, ["next"])
    started = run(m, ["ready salt-two-22", "as p1", "ready salt-one-11"])
    m.level == 2 and m.starter == 1 and m.viewer == "p2" and List.len(seat_at(m, 0).ships) == 5
    and started.phase == "play" and started.turn == 1
    and Str.ends_with(started.last_msg, " PLAY p2 fires first")
}

# Reset in setup is no forfeit; clear empties a fleet; ship names and
# directions are case-insensitive; a second reveal changes nothing.
expect {
    m = run(init(0), ["cpu 7", "reset"])
    m.losses == 0 and m.cpu_seed == 8 and m.phase == "setup"
}
expect {
    m = run(init(0), ["place Carrier A1 H", "clear"])
    m.last_msg == "CLEARED p1 ships=0/5" and List.is_empty(seat_at(m, 0).ships)
    and run(init(0), List.concat(List.append(p1_layout, "ready salt-one-11"), ["clear"])).last_msg == "ERROR: already_ready"
}
expect {
    m = run(finished, ["reveal", "reveal"])
    m.last_msg == "NOTICE: already revealed" and List.len(m.journal) == List.len(run(finished, ["reveal"]).journal)
}

# The init seed drives cpu and auto defaults, and auto re-rolls.
expect run(init(42), ["cpu"]).cpu_seed == 42
expect {
    m = run(init(42), ["auto", "auto"])
    List.len(seat_at(m, 0).ships) == 5 and Str.contains(m.last_msg, "seed=43")
}

# Legacy snapshots restore at level 1; forged winners, levels and
# overlapping layouts are rejected loudly instead of trusted.
expect {
    legacy = "{\"v\":\"BSHIP1\",\"viewer\":\"p1\",\"phase\":\"setup\",\"turn\":0,\"winner\":\"\",\"revealed\":false,\"steps\":0,\"cpu\":false,\"cpu_seed\":0,\"last_msg\":\"READY\",\"journal\":[],\"seats\":[{\"name\":\"p1\",\"layout\":\"C:;B:;R:;S:;D:\",\"shots\":\"\",\"salt\":\"\",\"commit\":\"\"},{\"name\":\"p2\",\"layout\":\"C:;B:;R:;S:;D:\",\"shots\":\"\",\"salt\":\"\",\"commit\":\"\"}]}"
    back = restore(legacy)
    back.phase == "setup" and back.level == 1 and back.banked == 0
}
expect {
    forged = "{\"v\":\"BSHIP1\",\"viewer\":\"p1\",\"phase\":\"over\",\"turn\":0,\"winner\":\"p1\",\"revealed\":true,\"steps\":0,\"cpu\":false,\"cpu_seed\":0,\"level\":99,\"last_msg\":\"WIN\",\"journal\":[],\"seats\":[{\"name\":\"p1\",\"layout\":\"C:0,1,2,3,4;B:0,1,2,3;R:40,41,42;S:60,61,62;D:80,81\",\"shots\":\"\",\"salt\":\"\",\"commit\":\"\"},{\"name\":\"p2\",\"layout\":\"C:;B:;R:;S:;D:\",\"shots\":\"\",\"salt\":\"\",\"commit\":\"\"}]}"
    back = restore(forged)
    back.phase == "setup" and back.winner == "" and !back.revealed and back.level == 1
    and Str.starts_with(back.last_msg, "ERROR: invalid_snapshot")
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"points\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"points\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"points\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"points\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
